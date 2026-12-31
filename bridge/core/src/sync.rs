//! A copy of the wearer's stats on the website (SPEC "Sync to the website"). Off until they turn it on. The files on
//! this PC stay what the bridge works with; whichever of the two was used last replaces the other.
//!
//! This part decides and does the calls. The running bridge says when, and takes over what was fetched.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{bail, ensure, Context, Result};
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

/// Goes up when an older bridge couldn't read the copy any more.
const FORMAT: u32 = 1;
/// The most a copy may be once it is unpacked.
const MAX_BYTES: usize = 32 << 20;
/// No number in the files is anywhere near this. What comes from the server isn't trusted.
const MAX_NUMBER: f64 = 1e15;
const MAX_DEPTH: usize = 40;
/// How long the wearer has to have used the bridge without the website before that counts as newer. Until it is
/// connected, a bridge that just started has always been used for a moment.
const REAL_USE: i64 = 3 * 60_000;
/// How often a copy goes up while the wearer plays, and when only time passed.
const PLAYING: i64 = 5 * 60_000;
const QUIET: i64 = 60 * 60_000;
/// After something went wrong.
const RETRY: i64 = 5 * 60_000;

/// The files that are in the copy. The settings, the taught words and the keys never are.
pub const FILES: [&str; 6] = ["sps", "vore", "pregnancy", "kinks", "close", "bodies"];

/// What is kept about it between runs.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub on: bool,
    /// The account and the copy this PC had last. 0: none.
    pub account: i64,
    pub rev: i64,
    /// What was in it.
    pub hash: String,
    /// The bridge was used since: from when, and until when.
    pub from: Option<i64>,
    pub used: i64,
    /// Changed by the wearer in the window since, however short that was.
    pub meant: bool,
    pub at: Option<i64>,
}

impl State {
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        write(path, &serde_json::to_vec(self)?)
    }

    fn really_used(&self) -> bool {
        self.meant || self.from.is_some_and(|f| self.used - f >= REAL_USE)
    }
}

/// The copy on the website, without what is in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Copy {
    pub rev: i64,
    pub format: u32,
    /// When the bridge that made it was last used, unix ms.
    pub changed_at: i64,
    pub device: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Site {
    pub account: i64,
    pub copy: Option<Copy>,
}

/// What this PC has.
#[derive(Debug, Clone, PartialEq)]
pub struct Local {
    pub files: Map<String, Value>,
    pub hash: String,
    /// Nothing worth keeping yet.
    pub blank: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    Site,
    Pc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Todo {
    Nothing,
    /// In place of this one.
    Upload(i64),
    Download,
    /// Both have something and never met: the wearer picks.
    Ask,
    /// It was deleted on the website.
    Gone,
    /// A newer bridge made it.
    TooNew,
}

pub fn decide(s: &State, pc: &Local, site: &Site, pick: Option<Pick>) -> Todo {
    let known = s.rev > 0 && s.account == site.account;
    let Some(copy) = &site.copy else {
        return match (known, pc.blank) {
            (true, _) => Todo::Gone,
            (_, true) => Todo::Nothing,
            _ => Todo::Upload(0),
        };
    };
    if copy.format > FORMAT {
        return Todo::TooNew;
    }
    if !known {
        return match pick {
            _ if pc.blank => Todo::Download,
            Some(Pick::Site) => Todo::Download,
            Some(Pick::Pc) => Todo::Upload(copy.rev),
            None => Todo::Ask,
        };
    }
    if copy.rev == s.rev {
        return if pc.hash == s.hash { Todo::Nothing } else { Todo::Upload(copy.rev) };
    }
    // Another PC was used in between.
    if s.really_used() && s.used > copy.changed_at {
        Todo::Upload(copy.rev)
    } else {
        Todo::Download
    }
}

fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
    }
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// The lists of who else was there stay on this PC: most of them had nothing to do with it.
fn without_bystanders(v: &mut Value) {
    match v {
        Value::Object(o) => {
            for (k, v) in o.iter_mut() {
                match v {
                    Value::Array(a) if k == "people" => a.clear(),
                    // One list for each try. How many there were stays.
                    Value::Array(a) if k == "tries" => a.iter_mut().filter_map(Value::as_array_mut).for_each(Vec::clear),
                    _ => without_bystanders(v),
                }
            }
        }
        Value::Array(a) => a.iter_mut().for_each(without_bystanders),
        _ => {}
    }
}

fn sane(v: &Value, depth: usize) -> bool {
    depth < MAX_DEPTH
        && match v {
            Value::Number(n) => n.as_f64().is_some_and(|n| n.abs() <= MAX_NUMBER),
            Value::Array(a) => a.iter().all(|v| sane(v, depth + 1)),
            Value::Object(o) => o.values().all(|v| sane(v, depth + 1)),
            _ => true,
        }
}

fn part<T: serde::de::DeserializeOwned>(files: &Map<String, Value>, key: &str) -> Result<Option<T>> {
    files.get(key).map(|v| serde_json::from_value(v.clone()).with_context(|| format!("the {key} part"))).transpose()
}

/// True when all of it is what the bridge can read.
fn check(files: &Map<String, Value>) -> Result<()> {
    ensure!(files.values().all(|v| sane(v, 0)), "numbers out of range");
    part::<crate::spstats::Book>(files, "sps")?;
    part::<crate::vore::Book>(files, "vore")?;
    part::<crate::pregnancy::Book>(files, "pregnancy")?;
    part::<crate::kink::Book>(files, "kinks")?;
    part::<crate::close::Book>(files, "close")?;
    part::<crate::seen::Book>(files, "bodies")?;
    Ok(())
}

fn blank(files: &Map<String, Value>) -> bool {
    let sps: crate::spstats::Book = part(files, "sps").ok().flatten().unwrap_or_default();
    let vore: crate::vore::Book = part(files, "vore").ok().flatten().unwrap_or_default();
    let preg: crate::pregnancy::Book = part(files, "pregnancy").ok().flatten().unwrap_or_default();
    let kink: crate::kink::Book = part(files, "kinks").ok().flatten().unwrap_or_default();
    let close: crate::close::Book = part(files, "close").ok().flatten().unwrap_or_default();
    sps.total == Default::default()
        && sps.sessions.is_empty()
        && sps.now.is_none()
        && vore.inside.is_empty()
        && vore.past.is_empty()
        && vore.sums.values().all(|s| *s == Default::default())
        && vore.me.is_none()
        && vore.me_past.is_empty()
        && preg.slots.values().all(|s| *s == Default::default())
        && preg.others.is_empty()
        && preg.kids.is_empty()
        && preg.persons.is_empty()
        && kink.size == Default::default()
        && kink.milkings + kink.treats + kink.commands + kink.marks + kink.used == 0
        && close.patters.is_empty()
        && close.total == Default::default()
}

pub fn read(paths: &[(&'static str, PathBuf)]) -> Local {
    let mut files = Map::new();
    for (key, path) in paths {
        // One that can't be read is left out here, as the bridge starts it anew too.
        if let Some(mut v) = std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
            without_bystanders(&mut v);
            files.insert((*key).to_owned(), v);
        }
    }
    let hash = Sha256::digest(serde_json::to_vec(&files).unwrap_or_default());
    Local { hash: base64::engine::general_purpose::STANDARD.encode(hash), blank: blank(&files), files }
}

/// Put the copy in the place of the files here. What was here stays beside it, as `….before-sync.json`.
pub fn replace(paths: &[(&'static str, PathBuf)], files: &Map<String, Value>) -> Result<()> {
    check(files)?;
    for (_, path) in paths.iter().filter(|(_, p)| p.exists()) {
        std::fs::copy(path, path.with_extension("before-sync.json"))?;
    }
    for (key, path) in paths {
        match files.get(*key) {
            Some(v) => write(path, &serde_json::to_vec(v)?)?,
            None if path.exists() => std::fs::remove_file(path)?,
            None => {}
        }
    }
    Ok(())
}

fn pack(files: &Map<String, Value>) -> Result<Vec<u8>> {
    let mut z = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    serde_json::to_writer(&mut z, files)?;
    Ok(z.finish()?)
}

fn unpack(bytes: &[u8]) -> Result<Map<String, Value>> {
    use std::io::Read;
    let mut text = Vec::new();
    flate2::read::GzDecoder::new(bytes).take(MAX_BYTES as u64 + 1).read_to_end(&mut text)?;
    ensure!(text.len() <= MAX_BYTES, "too big");
    let files: Map<String, Value> = serde_json::from_slice(&text)?;
    check(&files)?;
    Ok(files.into_iter().filter(|(k, _)| FILES.contains(&k.as_str())).collect())
}

#[derive(Debug)]
pub enum Outcome {
    /// Both are the same now: the account and the copy, and what is in it. `None`: there was nothing to do yet.
    Same { account: i64, rev: i64, hash: String },
    Empty,
    Fetched { account: i64, rev: i64, files: Map<String, Value> },
    Ask(Copy),
    Gone,
    TooNew,
    Failed(String),
}

pub struct Client {
    server: String,
    token: String,
    http: reqwest::Client,
}

impl Client {
    pub fn new(server: &str, token: &str, most: Duration) -> Result<Self> {
        // Never to another address: the stats go along.
        let http = crate::dns::client().timeout(most).redirect(reqwest::redirect::Policy::none()).build()?;
        Ok(Self { server: server.trim_end_matches('/').to_owned(), token: token.to_owned(), http })
    }

    fn call(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        self.http.request(method, format!("{}/api/bridge/stats{path}", self.server)).bearer_auth(&self.token)
    }

    async fn site(&self) -> Result<Site> {
        let r = self.call(reqwest::Method::GET, "").send().await.context("Couldn't reach the website.")?;
        if r.status() == reqwest::StatusCode::NOT_FOUND {
            bail!("The website can't do this yet.");
        }
        ensure!(r.status().is_success(), "The website said {}.", r.status().as_u16());
        r.json().await.context("The website sent something unexpected.")
    }

    async fn upload(&self, pc: &Local, over: i64, changed_at: i64) -> Result<i64> {
        #[derive(Deserialize)]
        struct Saved {
            rev: i64,
        }
        let body = pack(&pc.files)?;
        let r = self
            .call(reqwest::Method::PUT, &format!("?over={over}&format={FORMAT}&changed_at={changed_at}"))
            .header("content-type", "application/octet-stream")
            .body(body)
            .send()
            .await
            .context("Couldn't reach the website.")?;
        match r.status().as_u16() {
            409 => bail!("Another PC saved at the same time."),
            413 => bail!("Too big for the website."),
            _ => {}
        }
        ensure!(r.status().is_success(), "The website said {}.", r.status().as_u16());
        Ok(r.json::<Saved>().await.context("The website sent something unexpected.")?.rev)
    }

    async fn download(&self, rev: i64) -> Result<Map<String, Value>> {
        let mut r = self.call(reqwest::Method::GET, &format!("/copy?rev={rev}")).send().await.context("Couldn't reach the website.")?;
        ensure!(r.status().is_success(), "The website said {}.", r.status().as_u16());
        let mut body = Vec::new();
        while let Some(part) = r.chunk().await.context("The connection broke.")? {
            body.extend_from_slice(&part);
            ensure!(body.len() <= MAX_BYTES, "The copy on the website is too big.");
        }
        unpack(&body).context("The copy on the website can't be read.")
    }

    /// Look at both sides and do what is left to do, except for replacing what is here.
    pub async fn run(&self, s: &State, pc: Local, pick: Option<Pick>, now: i64) -> Outcome {
        self.go(s, pc, pick, now).await.unwrap_or_else(|e| {
            tracing::warn!("syncing the stats: {e:#}");
            Outcome::Failed(e.to_string())
        })
    }

    async fn go(&self, s: &State, pc: Local, pick: Option<Pick>, now: i64) -> Result<Outcome> {
        let site = self.site().await?;
        let account = site.account;
        Ok(match decide(s, &pc, &site, pick) {
            Todo::Nothing => match site.copy {
                Some(c) => Outcome::Same { account, rev: c.rev, hash: pc.hash },
                None => Outcome::Empty,
            },
            Todo::Upload(over) => {
                let used = if s.used > 0 { s.used.min(now) } else { now };
                Outcome::Same { account, rev: self.upload(&pc, over, used).await?, hash: pc.hash }
            }
            Todo::Download => {
                let Some(c) = site.copy else { bail!("The copy is gone.") };
                Outcome::Fetched { account, rev: c.rev, files: self.download(c.rev).await? }
            }
            Todo::Ask => site.copy.map_or(Outcome::Empty, Outcome::Ask),
            Todo::Gone => Outcome::Gone,
            Todo::TooNew => Outcome::TooNew,
        })
    }
}

/// What the window shows.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct View {
    pub on: bool,
    /// When both were last the same, unix ms.
    pub at: Option<i64>,
    pub busy: bool,
    /// The wearer picks: the PC that made the copy, and when.
    pub ask: Option<(String, i64)>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncCmd {
    Set(bool),
    Pick(Pick),
    Now,
}

/// When to look, and what came of it.
#[derive(Debug, Default)]
pub struct Sync {
    pub paths: Vec<(&'static str, PathBuf)>,
    file: Option<PathBuf>,
    pub state: State,
    pub view: View,
    /// Something was saved here since.
    changed: bool,
    /// Look as soon as possible.
    due: bool,
    last: i64,
    written: i64,
    pick: Option<Pick>,
    /// Counts the looks: an answer to an older one says nothing.
    pub turn: u64,
}

impl Sync {
    pub fn new(paths: Vec<(&'static str, PathBuf)>, file: Option<PathBuf>) -> Self {
        let state = file.as_deref().map(State::load).unwrap_or_default();
        let view = View { on: state.on, at: state.at, ..View::default() };
        Self { paths, file, state, view, ..Self::default() }
    }

    pub fn save(&self) {
        if let Some(f) = &self.file {
            if let Err(e) = self.state.save(f) {
                tracing::warn!("saving what is synced: {e:#}");
            }
        }
    }

    pub fn set(&mut self, on: bool) {
        if on == self.state.on {
            return;
        }
        // What this PC had is forgotten: turned on again, the wearer picks again.
        self.state = State { on, ..State::default() };
        self.view = View { on, ..View::default() };
        (self.due, self.turn) = (on, self.turn + 1);
        self.save();
    }

    pub fn pick(&mut self, pick: Pick) {
        if self.view.ask.take().is_some() {
            (self.pick, self.due) = (Some(pick), true);
        }
    }

    /// A new connection, or the wearer wants it now.
    pub fn look(&mut self) {
        self.due = true;
    }

    /// Something was saved. `playing`: not only because time passed. `meant`: the wearer did it in the window.
    pub fn saved(&mut self, now: i64, playing: bool, meant: bool) {
        if !self.state.on {
            return;
        }
        self.changed = true;
        if playing || meant {
            self.state.from.get_or_insert(now);
            self.state.used = now;
            self.state.meant |= meant;
            if meant || !(0..60_000).contains(&(now - self.written)) {
                self.written = now;
                self.save();
            }
        }
    }

    /// Whether to look now, with what the wearer picked. Then it counts as begun.
    pub fn begin(&mut self, now: i64) -> Option<Option<Pick>> {
        if !self.state.on || self.view.busy || (self.view.ask.is_some() && !self.due) {
            return None;
        }
        let since = now - self.last;
        let wait = if self.view.error.is_some() {
            RETRY
        } else if !self.changed {
            i64::MAX
        } else if self.state.from.is_some() {
            PLAYING
        } else {
            QUIET
        };
        if !self.due && (0..wait).contains(&since) {
            return None;
        }
        (self.due, self.changed, self.last, self.view.busy) = (false, false, now, true);
        self.turn += 1;
        Some(self.pick.take())
    }

    /// Whether something is left to send at the end.
    pub fn unsent(&self) -> bool {
        self.state.on && self.state.rev > 0 && self.changed && self.view.ask.is_none()
    }

    /// Another account, maybe: whatever is under way doesn't count.
    pub fn stop(&mut self) {
        if std::mem::take(&mut self.view.busy) {
            (self.changed, self.turn) = (true, self.turn + 1);
        }
    }

    pub fn same(&mut self, account: i64, rev: i64, hash: String, now: i64) {
        self.state = State { on: true, account, rev, hash, at: Some(now), ..State::default() };
        self.view = View { on: true, at: Some(now), ..View::default() };
        self.save();
    }

    pub fn ask(&mut self, copy: Copy) {
        self.view = View { on: true, ask: Some((copy.device, copy.changed_at)), ..View::default() };
    }

    pub fn nothing_yet(&mut self) {
        self.view = View { on: true, ..View::default() };
    }

    pub fn failed(&mut self, error: String) {
        // What was to be sent still is.
        self.changed = true;
        self.view.busy = false;
        self.view.error = Some(error);
    }

    pub fn gone(&mut self) {
        self.set(false);
        self.view.error = Some("The copy was deleted on the website.".into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const NOW: i64 = 1_790_000_000_000;

    fn pc(hash: &str) -> Local {
        Local { files: Map::new(), hash: hash.into(), blank: false }
    }

    fn site(rev: i64, changed_at: i64) -> Site {
        Site { account: 7, copy: Some(Copy { rev, format: FORMAT, changed_at, device: "Laptop".into() }) }
    }

    fn had(rev: i64) -> State {
        State { on: true, account: 7, rev, hash: "a".into(), ..State::default() }
    }

    #[test]
    fn whichever_was_used_last_wins() {
        let s = had(3);
        assert_eq!(decide(&s, &pc("a"), &site(3, NOW), None), Todo::Nothing);
        assert_eq!(decide(&s, &pc("b"), &site(3, NOW), None), Todo::Upload(3), "only this PC changed");
        assert_eq!(decide(&s, &pc("a"), &site(4, NOW), None), Todo::Download, "only the other one did");
        // Both did.
        let used = |from, used| State { from: Some(from), used, ..had(3) };
        let long = used(NOW - 900_000, NOW);
        assert_eq!(decide(&long, &pc("b"), &site(4, NOW - 60_000), None), Todo::Upload(4));
        assert_eq!(decide(&long, &pc("b"), &site(4, NOW + 1), None), Todo::Download);
        // This PC only just started, or only time passed on it: that is not newer.
        assert_eq!(decide(&used(NOW - 20_000, NOW), &pc("b"), &site(4, NOW - 60_000), None), Todo::Download);
        assert_eq!(decide(&s, &pc("b"), &site(4, NOW - 60_000), None), Todo::Download);
        let meant = State { meant: true, ..used(NOW, NOW) };
        assert_eq!(decide(&meant, &pc("b"), &site(4, NOW - 60_000), None), Todo::Upload(4));
    }

    #[test]
    fn the_first_time_nothing_is_lost_unasked() {
        let new = State { on: true, ..State::default() };
        let empty = Local { blank: true, ..pc("x") };
        let none = Site { account: 7, copy: None };
        assert_eq!(decide(&new, &pc("b"), &none, None), Todo::Upload(0));
        assert_eq!(decide(&new, &empty, &none, None), Todo::Nothing);
        assert_eq!(decide(&new, &empty, &site(2, NOW), None), Todo::Download);
        assert_eq!(decide(&new, &pc("b"), &site(2, NOW), None), Todo::Ask);
        assert_eq!(decide(&new, &pc("b"), &site(2, NOW), Some(Pick::Pc)), Todo::Upload(2));
        assert_eq!(decide(&new, &pc("b"), &site(2, NOW), Some(Pick::Site)), Todo::Download);
        // Paired with another account.
        let other = State { account: 8, from: Some(1), used: NOW, ..had(2) };
        assert_eq!(decide(&other, &pc("b"), &site(2, NOW), None), Todo::Ask);
        assert_eq!(decide(&other, &pc("b"), &none, None), Todo::Upload(0));
    }

    #[test]
    fn deleted_on_the_website_stays_deleted() {
        let mut s = had(3);
        assert_eq!(decide(&s, &pc("b"), &Site { account: 7, copy: None }, None), Todo::Gone);
        s.rev = 0;
        let mut newer = site(9, NOW);
        newer.copy.as_mut().unwrap().format = FORMAT + 1;
        assert_eq!(decide(&s, &pc("b"), &newer, Some(Pick::Pc)), Todo::TooNew, "never over a newer bridge's");
    }

    #[test]
    fn bystanders_and_everything_else_stay_here() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("pregnancy.json");
        let mut book = crate::pregnancy::Book::default();
        let wait = crate::pregnancy::Wait {
            since: 1,
            until: 2,
            babies: 1,
            times: 2,
            ml: 5.0,
            tries: vec![vec!["Bystander".into()], vec!["Bystander".into(), "Other".into()]],
            hit: Some(1),
            kinds: Default::default(),
        };
        book.slots.entry(String::new()).or_default().wait = Some(wait);
        book.others.push(crate::pregnancy::Other { at: 1, people: vec!["Bystander".into()], name: Some("Fox".into()), ..Default::default() });
        book.save(&f).unwrap();
        let paths = [("pregnancy", f.clone())];
        let pc = read(&paths);
        let text = serde_json::to_string(&pc.files).unwrap();
        assert!(!text.contains("Bystander") && text.contains("Fox"), "{text}");
        assert!(!pc.blank);
        let mut files = unpack(&pack(&pc.files).unwrap()).unwrap();
        assert_eq!(files, pc.files);
        files.insert("bridge".into(), json!({ "token": "x" }));
        assert_eq!(unpack(&pack(&files).unwrap()).unwrap().len(), 1, "only what belongs in it");

        replace(&paths, &pc.files).unwrap();
        let now = crate::pregnancy::Book::load(&f);
        assert_eq!(now.slots[""].wait.as_ref().unwrap().tries, [Vec::<String>::new(), Vec::new()], "the try that worked is still there to look up");
        assert!(std::fs::read_to_string(dir.path().join("pregnancy.before-sync.json")).unwrap().contains("Bystander"));
    }

    #[test]
    fn a_bad_copy_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("sps-stats.json");
        std::fs::write(&f, r#"{"synced":4}"#).unwrap();
        let paths = [("sps", f.clone())];
        for bad in [json!({ "sps": { "synced": "many" } }), json!({ "sps": { "total": { "ms": 1e300 } } }), json!({ "sps": [1] })] {
            let bad = bad.as_object().unwrap();
            assert!(unpack(&pack(bad).unwrap()).is_err() && replace(&paths, bad).is_err(), "{bad:?}");
        }
        assert!(unpack(b"junk").is_err());
        let mut deep = json!(1);
        (0..60).for_each(|_| deep = json!([deep]));
        assert!(replace(&paths, json!({ "bodies": { "x": deep } }).as_object().unwrap()).is_err());
        assert_eq!(std::fs::read_to_string(&f).unwrap(), r#"{"synced":4}"#);
        assert!(!dir.path().join("sps-stats.before-sync.json").exists());
    }

    #[test]
    fn looks_now_and_then() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("sync.json");
        let mut s = Sync::new(Vec::new(), Some(file.clone()));
        s.look();
        s.saved(NOW, true, false);
        assert!(s.begin(NOW).is_none(), "off until it is turned on");
        s.set(true);
        assert!(s.begin(NOW).is_some() && s.begin(NOW).is_none(), "one at a time");
        s.same(7, 1, "a".into(), NOW);
        assert!(s.begin(NOW + 10 * QUIET).is_none(), "nothing changed");
        s.saved(NOW, false, false);
        assert!(s.begin(NOW + PLAYING).is_none() && s.begin(NOW + QUIET).is_some());
        s.same(7, 2, "b".into(), NOW);
        s.saved(NOW, true, false);
        assert!(s.unsent() && s.begin(NOW + QUIET + PLAYING).is_some());
        s.failed("no".into());
        assert!(s.begin(NOW + QUIET + PLAYING + 1).is_none() && s.begin(NOW + QUIET + PLAYING + RETRY).is_some());
        s.ask(Copy { rev: 5, format: 1, changed_at: 1, device: "Laptop".into() });
        s.saved(NOW, true, true);
        assert!(s.begin(NOW + 10 * QUIET).is_none(), "it waits for the wearer");
        s.pick(Pick::Site);
        assert_eq!(s.begin(NOW + 10 * QUIET), Some(Some(Pick::Site)));
        assert_eq!(Sync::new(Vec::new(), Some(file.clone())).state.rev, 2);
        s.gone();
        assert!(!s.view.on && s.view.error.is_some() && !Sync::new(Vec::new(), Some(file)).state.on);
    }
}
