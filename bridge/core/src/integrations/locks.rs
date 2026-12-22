//! Timed locks: chastity devices, cuffs and lockboxes kept shut by Chaster or Emlalock. Both services
//! hold the key (a combination, or a connected lockbox) until a timer ends, so they work with any device.
//!
//! Viewers may only change the timer, inside the wearer's limits. No message from the server can unlock,
//! freeze or read a combination. Only the wearer can unlock, with a button in the bridge window
//! ([`Chaster::unlock`]). The wearer's token or key stays on this PC (sealed in the settings file).

use std::future::Future;
use std::hash::{Hash, Hasher};
use std::time::Duration;

use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value as Json};
use tokio::sync::mpsc;

use super::Event;

const CHASTER_API: &str = "https://api.chaster.app";
const EMLALOCK_API: &str = "https://api.emlalock.com";
/// Where the wearer makes a Chaster token.
pub const CHASTER_TOKEN_PAGE: &str = "https://chaster.app/developers";
/// Where the wearer finds their Emlalock user id and API key.
pub const EMLALOCK_KEY_PAGE: &str = "https://www.emlalock.com/";
/// The wearer's locks on Chaster, for a combination kept as a picture.
pub const CHASTER_LOCKS_PAGE: &str = "https://chaster.app/locks";
/// The services are asked this often; a change also reads the lock again.
const REFRESH: Duration = Duration::from_secs(300);
const RETRY: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LockService {
    Chaster,
    Emlalock,
}

impl LockService {
    pub fn name(self) -> &'static str {
        match self {
            LockService::Chaster => "Chaster",
            LockService::Emlalock => "Emlalock",
        }
    }
}

/// An active lock on the wearer's account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LockFound {
    pub service: LockService,
    /// The service's own id. Stays on this PC.
    pub id: String,
    pub title: String,
    /// When the timer ends (unix seconds). `None`: hidden from the wearer too, stopped, or no end.
    pub ends_at: Option<i64>,
    pub frozen: bool,
    /// A practice lock.
    pub test: bool,
    /// The service lets the wearer unlock now.
    pub ready: bool,
    /// The lock was made with emergency unlock on, so the wearer can end it at any time.
    pub emergency: bool,
}

impl LockFound {
    /// The id panels use. It says nothing about the wearer's account.
    pub fn wire_id(&self) -> String {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.id.hash(&mut h);
        format!("{}:{:016x}", if self.service == LockService::Chaster { "ch" } else { "em" }, h.finish())
    }
}

/// Change a lock's timer, already checked by the engine. Below zero takes time off; 0 only reads the locks again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockCmd {
    pub service: LockService,
    pub id: String,
    pub seconds: i32,
}

/// Time viewers added, for the wearer's limit per 24 hours. Kept in a file, so a restart does not reset it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Added {
    pub service: LockService,
    /// Unix seconds.
    pub at: i64,
    pub seconds: u32,
}

pub fn load_added(path: &std::path::Path) -> Vec<Added> {
    std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn save_added(path: &std::path::Path, list: &[Added]) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec(list)?)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// No clear answer came back, so the time may have been added all the same. It keeps counting toward the limit.
#[derive(Debug)]
struct Unsure(String);

impl std::fmt::Display for Unsure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Unsure {}

/// A request that got no answer. The address may hold the key, so it is left out.
fn unreached(service: LockService, e: &reqwest::Error) -> anyhow::Error {
    let text = format!("{} can't be reached.", service.name());
    if e.is_connect() { anyhow!(text) } else { Unsure(text).into() }
}

/// One lock service, so tests can use a fake.
pub trait Api: Send + Sync + 'static {
    fn locks(&self) -> impl Future<Output = Result<Vec<LockFound>>> + Send;
    fn change(&self, id: &str, seconds: i32) -> impl Future<Output = Result<()>> + Send;
}

/// `2026-12-22T17:57:10.797Z` (always UTC in Chaster's answers) as unix seconds.
fn iso_unix(s: &str) -> Option<i64> {
    let n = |a: usize, b: usize| s.get(a..b)?.parse::<i64>().ok();
    let (y, m, d) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    let (h, min, sec) = (n(11, 13)?, n(14, 16)?, n(17, 19)?);
    if !s.ends_with('Z') || !(1..=12).contains(&m) {
        return None;
    }
    // Days since 1970 in the proleptic Gregorian calendar, with the year starting in March.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    Some(days * 86_400 + h * 3600 + min * 60 + sec)
}

/// Active locks from Chaster's `GET /locks`.
pub fn parse_chaster(body: &Json) -> Vec<LockFound> {
    let yes = |l: &Json, k: &str| l.get(k).and_then(Json::as_bool).unwrap_or(false);
    body.as_array()
        .into_iter()
        .flatten()
        .filter(|l| l.get("status").and_then(Json::as_str) == Some("locked"))
        .filter_map(|l| {
            let frozen = yes(l, "isFrozen");
            // What the wearer may not see, viewers don't see either.
            let shown = yes(l, "isAllowedToViewTime") && yes(l, "displayRemainingTime") && !frozen;
            Some(LockFound {
                service: LockService::Chaster,
                id: l.get("_id")?.as_str()?.to_owned(),
                title: l.get("title").and_then(Json::as_str).unwrap_or_default().to_owned(),
                ends_at: l.get("endDate").and_then(Json::as_str).filter(|_| shown).and_then(iso_unix),
                frozen,
                test: yes(l, "isTestLock"),
                ready: yes(l, "isReadyToUnlock") || yes(l, "canBeUnlockedByMaxLimitDate"),
                emergency: l.pointer("/emergencyUnlock/enabled").and_then(Json::as_bool).unwrap_or(false),
            })
        })
        .collect()
}

/// The active session from Emlalock's `info`, if any.
pub fn parse_emlalock(body: &Json) -> Vec<LockFound> {
    // Numbers come as numbers or as text.
    let num = |v: Option<&Json>| v.and_then(|v| v.as_i64().or_else(|| v.as_str()?.parse().ok()));
    let Some(s) = body.get("chastitysession") else { return Vec::new() };
    let Some(id) = s.get("chastitysessionid").and_then(Json::as_str).filter(|i| !i.is_empty()) else { return Vec::new() };
    let shown = num(s.pointer("/displaymode/timeleft")).unwrap_or(0) != 0;
    vec![LockFound {
        service: LockService::Emlalock,
        id: id.to_owned(),
        title: String::new(),
        ends_at: num(s.get("enddate")).filter(|t| shown && *t > 0),
        frozen: false,
        test: num(s.get("testsession")).unwrap_or(0) != 0,
        // Emlalock's API has no way to end a session.
        ready: false,
        emergency: false,
    }]
}

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(concat!("Nyamote-Bridge/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(15))
        .build()
        .unwrap_or_default()
}

pub struct Chaster {
    client: reqwest::Client,
    base: String,
    token: String,
}

impl Chaster {
    pub fn new(token: &str) -> Self {
        Self { client: client(), base: CHASTER_API.into(), token: token.into() }
    }

    async fn ask(&self, req: reqwest::RequestBuilder, refused: &str) -> Result<reqwest::Response> {
        let resp = req.bearer_auth(&self.token).send().await.map_err(|e| unreached(LockService::Chaster, &e))?;
        match resp.status().as_u16() {
            200..=299 => Ok(resp),
            401 => Err(anyhow!("Chaster refused the token. Make a new one and save it again.")),
            403 => Err(anyhow!("{refused}")),
            429 => Err(anyhow!("Chaster asks to slow down. Try again in a minute.")),
            n @ 500.. => Err(Unsure(format!("Chaster answered {n}.")).into()),
            n => Err(anyhow!("Chaster answered {n}.")),
        }
    }
}

/// How the wearer's unlock went. The lock is open in every case.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Unlocked {
    /// The combination, when it is a code. Shown once in the bridge window and never kept, logged or sent.
    pub code: Option<String>,
    /// It is a picture, which the wearer sees on Chaster.
    pub picture: bool,
}

impl Chaster {
    /// The wearer opens their own lock. `emergency` ends it before its time, if the lock was made with that on.
    pub async fn unlock(&self, id: &str, emergency: bool) -> Result<Unlocked> {
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err(anyhow!("That is not a lock."));
        }
        let what = if emergency { "emergency-unlock" } else { "unlock" };
        let req = self.client.post(format!("{}/locks/{id}/{what}", self.base)).json(&json!({}));
        self.ask(req, "Chaster does not let you unlock this one.").await.map_err(|e| match e.to_string().as_str() {
            "Chaster answered 400." if emergency => anyhow!("Chaster says this lock has no emergency unlock."),
            "Chaster answered 400." => anyhow!("Chaster says this lock can't be unlocked yet."),
            _ => e,
        })?;
        // Open now, whatever happens to the combination.
        let combination = async {
            let resp = self.ask(self.client.get(format!("{}/locks/{id}/combination", self.base)), "").await?;
            Ok::<Json, anyhow::Error>(resp.json().await?)
        };
        let c = combination.await.unwrap_or_default();
        Ok(Unlocked {
            code: c.get("code").and_then(Json::as_str).filter(|c| !c.is_empty()).map(str::to_owned),
            picture: c.get("type").and_then(Json::as_str) == Some("image"),
        })
    }
}

impl Api for Chaster {
    async fn locks(&self) -> Result<Vec<LockFound>> {
        let resp = self.ask(self.client.get(format!("{}/locks?status=active", self.base)), "That token may not read your locks.").await?;
        Ok(parse_chaster(&resp.json().await.map_err(|_| anyhow!("Chaster sent an answer I can't read."))?))
    }

    async fn change(&self, id: &str, seconds: i32) -> Result<()> {
        let req = self.client.post(format!("{}/locks/{id}/update-time", self.base)).json(&json!({ "duration": seconds }));
        let refused = if seconds < 0 { "This lock's permissions don't let you take time off." } else { "This lock's permissions don't let you add time." };
        self.ask(req, refused).await.map(drop)
    }
}

pub struct Emlalock {
    client: reqwest::Client,
    base: String,
    user: String,
    key: String,
}

impl Emlalock {
    pub fn new(user: &str, key: &str) -> Self {
        Self { client: client(), base: EMLALOCK_API.into(), user: user.into(), key: key.into() }
    }

    /// The key is part of the address, so an error never shows the address.
    async fn ask(&self, what: &str, more: &[(&str, String)]) -> Result<Json> {
        let mut query = vec![("userid", self.user.clone()), ("apikey", self.key.clone())];
        query.extend_from_slice(more);
        let resp = self.client.get(format!("{}/{what}", self.base)).query(&query).send().await.map_err(|e| unreached(LockService::Emlalock, &e))?;
        let status = resp.status();
        let body: Json = resp.json().await.map_err(|_| Unsure(format!("Emlalock answered {status}.")))?;
        match body.get("error").and_then(Json::as_str) {
            None if status.is_success() => Ok(body),
            None => Err(Unsure(format!("Emlalock answered {status}.")).into()),
            Some("UserNotFound") => Err(anyhow!("Emlalock doesn't know that user id.")),
            Some("WrongAPIKey") => Err(anyhow!("Emlalock refused the API key.")),
            Some("NoActiveSession") if what == "info" => Ok(Json::Null),
            Some("NoActiveSession") => Err(anyhow!("There is no active Emlalock session.")),
            Some(e) => Err(anyhow!("Emlalock says: {}", e.chars().filter(|c| !c.is_control()).take(60).collect::<String>())),
        }
    }
}

impl Api for Emlalock {
    async fn locks(&self) -> Result<Vec<LockFound>> {
        Ok(parse_emlalock(&self.ask("info", &[]).await?))
    }

    async fn change(&self, _id: &str, seconds: i32) -> Result<()> {
        if seconds <= 0 {
            // Taking time off needs the keyholder's own key.
            return Err(anyhow!("On Emlalock only the keyholder takes time off."));
        }
        self.ask("add", &[("value", seconds.to_string()), ("text", "Nyamote".into())]).await.map(drop)
    }
}

/// Reads the locks now and every few minutes, and carries changes until the sender is dropped.
pub async fn run<A: Api>(service: LockService, api: A, mut rx: mpsc::UnboundedReceiver<LockCmd>, events: mpsc::UnboundedSender<Event>) {
    let problem = |body: String| Event::Problem { title: service.name().into(), body };
    let mut failing = false;
    loop {
        let mut wait = REFRESH;
        match api.locks().await {
            Ok(locks) => {
                failing = false;
                let _ = events.send(Event::Locks { service, locks });
            }
            Err(e) => {
                // One notice per run of failures.
                if !failing {
                    let _ = events.send(problem(e.to_string()));
                }
                failing = true;
                wait = RETRY;
                // Nobody can say what the lock does now, so panels stop showing it.
                let _ = events.send(Event::Locks { service, locks: Vec::new() });
            }
        }
        let cmd = tokio::select! {
            cmd = rx.recv() => match cmd {
                Some(c) => c,
                None => return,
            },
            _ = tokio::time::sleep(wait) => continue,
        };
        if cmd.seconds == 0 {
            continue;
        }
        if let Err(e) = api.change(&cmd.id, cmd.seconds).await {
            if !e.is::<Unsure>() {
                let _ = events.send(Event::LockRefused { service, seconds: cmd.seconds });
            }
            let _ = events.send(problem(e.to_string()));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    #[test]
    fn dates() {
        assert_eq!(iso_unix("1970-01-01T00:00:00.000Z"), Some(0));
        assert_eq!(iso_unix("2024-02-29T12:00:00.000Z"), Some(1_709_208_000));
        assert_eq!(iso_unix("2026-12-22T17:57:10Z"), Some(1_797_962_230));
        assert_eq!(iso_unix("soon"), None);
        assert_eq!(iso_unix("2026-12-22T17:57:10+02:00"), None);
    }

    #[test]
    fn chaster_locks() {
        let lock = |more: Json| {
            let mut l = json!({ "_id": "6512", "status": "locked", "title": "Week one", "endDate": "1970-01-02T00:00:00.000Z",
                "isAllowedToViewTime": true, "displayRemainingTime": true, "isFrozen": false, "isTestLock": false, "combination": "1234" });
            l.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            l
        };
        let l = parse_chaster(&json!([lock(json!({})), lock(json!({ "status": "unlocked" }))]));
        assert_eq!(l.len(), 1, "only locked ones");
        assert_eq!((l[0].ends_at, l[0].title.as_str(), l[0].frozen), (Some(86_400), "Week one", false));
        assert!(!l[0].wire_id().contains("6512") && l[0].wire_id().starts_with("ch:"));
        // A timer hidden from the wearer stays hidden, and a frozen one has no end.
        assert_eq!(parse_chaster(&json!([lock(json!({ "isAllowedToViewTime": false }))]))[0].ends_at, None);
        let f = &parse_chaster(&json!([lock(json!({ "isFrozen": true }))]))[0];
        assert_eq!((f.ends_at, f.frozen), (None, true));
        assert!(!f.ready && !f.emergency);
        let u = &parse_chaster(&json!([lock(json!({ "isReadyToUnlock": true, "emergencyUnlock": { "enabled": true, "phrase": "x" } }))]))[0];
        assert!(u.ready && u.emergency);
        assert!(parse_chaster(&json!({ "message": "no" })).is_empty());
    }

    #[test]
    fn emlalock_session() {
        let l = parse_emlalock(&json!({ "user": {}, "chastitysession": { "chastitysessionid": "abc", "enddate": "500", "displaymode": { "timeleft": 1 }, "testsession": 1 } }));
        assert_eq!((l[0].ends_at, l[0].test), (Some(500), true));
        let l = parse_emlalock(&json!({ "chastitysession": { "chastitysessionid": "abc", "enddate": 500, "displaymode": { "timeleft": 0 } } }));
        assert_eq!(l[0].ends_at, None);
        assert!(parse_emlalock(&json!({ "chastitysession": { "error": "NoActiveSession" } })).is_empty());
        assert!(parse_emlalock(&Json::Null).is_empty());
    }

    /// A tiny web server that answers every request the same way and keeps what was asked.
    async fn serve(status: u16, body: Json) -> (String, Arc<Mutex<Vec<String>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        let app = axum::Router::new().fallback(move |req: axum::extract::Request| {
            let (log, body) = (log.clone(), body.clone());
            async move {
                let (p, b) = req.into_parts();
                let auth = p.headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").to_owned();
                let b = axum::body::to_bytes(b, 10_000).await.unwrap();
                log.lock().unwrap().push(format!("{} {} {auth} {}", p.method, p.uri, String::from_utf8_lossy(&b)));
                (axum::http::StatusCode::from_u16(status).unwrap(), axum::Json(body))
            }
        });
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        (format!("http://{addr}"), seen)
    }

    #[tokio::test]
    async fn requests_match_the_services() {
        let (base, seen) = serve(200, json!([])).await;
        let mut c = Chaster::new("tok");
        c.base = base;
        c.locks().await.unwrap();
        c.change("6512", 900).await.unwrap();
        assert_eq!(*seen.lock().unwrap(), ["GET /locks?status=active Bearer tok ", "POST /locks/6512/update-time Bearer tok {\"duration\":900}"]);

        let (base, seen) = serve(200, json!({})).await;
        let mut e = Emlalock::new("me", "k&y");
        e.base = base;
        e.change("s", 300).await.unwrap();
        assert!(e.change("s", -300).await.is_err(), "taking time off never reaches Emlalock");
        assert_eq!(*seen.lock().unwrap(), ["GET /add?userid=me&apikey=k%26y&value=300&text=Nyamote  "]);
    }

    #[tokio::test]
    async fn the_wearer_unlocks_and_gets_the_code() {
        let (base, seen) = serve(200, json!({ "type": "code", "code": "4711" })).await;
        let mut c = Chaster::new("tok");
        c.base = base;
        assert_eq!(c.unlock("6512", true).await.unwrap(), Unlocked { code: Some("4711".into()), picture: false });
        c.unlock("6512", false).await.unwrap();
        assert!(c.unlock("../me", true).await.is_err());
        assert_eq!(*seen.lock().unwrap(), [
            "POST /locks/6512/emergency-unlock Bearer tok {}",
            "GET /locks/6512/combination Bearer tok ",
            "POST /locks/6512/unlock Bearer tok {}",
            "GET /locks/6512/combination Bearer tok ",
        ]);
        let (base, seen) = serve(400, json!({})).await;
        c.base = base;
        assert!(c.unlock("6512", true).await.unwrap_err().to_string().contains("no emergency unlock"));
        assert!(c.unlock("6512", false).await.unwrap_err().to_string().contains("yet"));
        assert_eq!(seen.lock().unwrap().len(), 2, "a lock that stays shut is not asked for its combination");
    }

    #[tokio::test]
    async fn errors_never_show_the_key() {
        let mut e = Emlalock::new("me", "secret-key");
        e.base = "http://127.0.0.1:1".into();
        assert!(!format!("{:#}{:?}", e.locks().await.unwrap_err(), e.locks().await.unwrap_err()).contains("secret-key"));
        let (base, _) = serve(403, json!({})).await;
        let mut c = Chaster::new("tok");
        c.base = base;
        assert!(c.change("x", -60).await.unwrap_err().to_string().contains("take time off"));
        assert!(!c.change("x", 60).await.unwrap_err().is::<Unsure>(), "a refusal gives the time back");
        let (base, _) = serve(502, json!({})).await;
        c.base = base;
        assert!(c.change("x", 60).await.unwrap_err().is::<Unsure>(), "the time may have been added");
        let (base, _) = serve(200, json!({ "error": "NoActiveSession" })).await;
        e.base = base;
        assert!(e.locks().await.unwrap().is_empty(), "no session is not an error");
        assert!(e.change("s", 60).await.is_err());
    }

    #[derive(Clone)]
    struct Fake(Arc<Mutex<(Vec<i32>, bool)>>);

    impl Api for Fake {
        async fn locks(&self) -> Result<Vec<LockFound>> {
            Ok(vec![LockFound { service: LockService::Chaster, id: "a".into(), title: String::new(), ends_at: Some(self.0.lock().unwrap().0.iter().map(|s| i64::from(*s)).sum()), frozen: false, test: false, ready: false, emergency: false }])
        }
        async fn change(&self, _: &str, seconds: i32) -> Result<()> {
            let mut s = self.0.lock().unwrap();
            if s.1 {
                return Err(anyhow!("no"));
            }
            s.0.push(seconds);
            Ok(())
        }
    }

    #[tokio::test]
    async fn a_change_reads_the_lock_again() {
        let fake = Fake(Arc::default());
        let (tx, rx) = mpsc::unbounded_channel();
        let (etx, mut erx) = mpsc::unbounded_channel();
        let task = tokio::spawn(run(LockService::Chaster, fake.clone(), rx, etx));
        assert!(matches!(erx.recv().await, Some(Event::Locks { locks, .. }) if locks[0].ends_at == Some(0)));
        let cmd = LockCmd { service: LockService::Chaster, id: "a".into(), seconds: 600 };
        tx.send(cmd.clone()).unwrap();
        assert!(matches!(erx.recv().await, Some(Event::Locks { locks, .. }) if locks[0].ends_at == Some(600)));
        fake.0.lock().unwrap().1 = true;
        tx.send(cmd).unwrap();
        assert!(matches!(erx.recv().await, Some(Event::LockRefused { seconds: 600, .. })));
        assert!(matches!(erx.recv().await, Some(Event::Problem { .. })));
        drop(tx);
        task.await.unwrap();
    }
}
