//! Where the stream's events come from: the wearer's own Twitch and Joystick.tv accounts, read-only, and Streamer.bot on this PC.
//! Everything stays here: the sign-ins are in one file on this PC, and the Nyamote server never sees them or the chat.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use super::Event;
use crate::engine::stream::LinkState;
use crate::stream::{StreamEvent, StreamSettings};

pub mod joystick;
pub mod streamerbot;
pub mod twitch;
#[cfg(test)]
mod tests_fake;

/// Nyamote's apps at the platforms. Both are public clients, so this is no secret. Empty: nobody can sign in there yet.
const TWITCH_CLIENT: &str = "";
const JOYSTICK_CLIENT: &str = "";

const FIRST_RETRY: Duration = Duration::from_secs(3);
const MAX_RETRY: Duration = Duration::from_secs(120);

/// Where the platforms are, and which app we are there. The tests put fakes here.
#[derive(Debug, Clone)]
pub struct Hosts {
    pub twitch_id: String,
    pub twitch_api: String,
    pub twitch_ws: String,
    pub twitch_client: String,
    pub joystick_site: String,
    pub joystick_api: String,
    pub joystick_ws: String,
    pub joystick_client: String,
}

impl Default for Hosts {
    fn default() -> Self {
        Self {
            twitch_id: "https://id.twitch.tv".into(),
            twitch_api: "https://api.twitch.tv".into(),
            twitch_ws: "wss://eventsub.wss.twitch.tv/ws".into(),
            twitch_client: TWITCH_CLIENT.into(),
            joystick_site: "https://joystick.tv".into(),
            joystick_api: "https://api.joystick.tv".into(),
            joystick_ws: "wss://api.joystick.tv/cable".into(),
            joystick_client: JOYSTICK_CLIENT.into(),
        }
    }
}

/// One sign-in.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Login {
    #[serde(with = "crate::secret::opt")]
    pub access: Option<String>,
    /// Works once; every use gives a new one.
    #[serde(with = "crate::secret::opt")]
    pub refresh: Option<String>,
    /// The channel's number and name there.
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Book {
    pub twitch: Option<Login>,
    pub joystick: Option<Login>,
    #[serde(with = "crate::secret::opt")]
    pub bot_password: Option<String>,
    /// The secrets in the address of the widgets and in the one for other tools.
    #[serde(with = "crate::secret::opt")]
    pub widgets: Option<String>,
    #[serde(with = "crate::secret::opt")]
    pub inbox: Option<String>,
}

/// The file with the sign-ins, sealed like the pairing.
#[derive(Debug, Default)]
pub struct Accounts {
    file: Option<PathBuf>,
    book: Mutex<Book>,
}

impl Accounts {
    pub fn load(file: Option<PathBuf>) -> Self {
        let text = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok());
        let book = text.and_then(|t| serde_json::from_str(&t).map_err(|e| tracing::warn!("the sign-ins are unreadable: {e}")).ok());
        Self { file, book: Mutex::new(book.unwrap_or_default()) }
    }

    pub fn get(&self) -> Book {
        self.book.lock().unwrap().clone()
    }

    pub fn change(&self, f: impl FnOnce(&mut Book)) {
        let mut b = self.book.lock().unwrap();
        f(&mut b);
        if let Some(file) = &self.file {
            if let Err(e) = write(file, &b) {
                tracing::warn!("saving the sign-ins: {e:#}");
            }
        }
    }
}

fn write(file: &std::path::Path, b: &Book) -> anyhow::Result<()> {
    let tmp = file.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(b)?)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
    }
    std::fs::rename(&tmp, file)?;
    Ok(())
}

/// Why a connection ended.
#[derive(Debug)]
pub(crate) enum End {
    /// Try again by itself.
    Lost(String),
    /// The sign-in is no good any more.
    SignIn(&'static str),
    /// The bridge doesn't listen any more.
    Closed,
}

impl From<reqwest::Error> for End {
    fn from(e: reqwest::Error) -> Self {
        // Without the address: it may hold a secret.
        End::Lost(e.without_url().to_string())
    }
}

pub(crate) fn lost(e: impl std::fmt::Display) -> End {
    End::Lost(e.to_string())
}

pub(crate) fn http() -> reqwest::Client {
    reqwest::Client::builder().timeout(Duration::from_secs(20)).redirect(reqwest::redirect::Policy::none()).build().unwrap_or_default()
}

/// Tells the engine how a platform is.
#[derive(Clone)]
pub(crate) struct Teller {
    pub service: &'static str,
    pub tx: mpsc::UnboundedSender<Event>,
}

impl Teller {
    pub fn state(&self, state: LinkState) -> Result<(), End> {
        self.tx.send(Event::StreamLink { service: self.service, state: Some(state) }).map_err(|_| End::Closed)
    }

    pub fn event(&self, ev: StreamEvent) -> Result<(), End> {
        self.tx.send(Event::Stream(ev)).map_err(|_| End::Closed)
    }
}

/// Runs `session` again and again with a growing pause, until the sign-in is refused or nobody listens.
pub(crate) async fn keep<F, Fut>(tell: Teller, mut session: F)
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = End>,
{
    let mut wait = FIRST_RETRY;
    loop {
        if tell.state(LinkState::Connecting).is_err() {
            return;
        }
        let began = tokio::time::Instant::now();
        match session().await {
            End::Closed => return,
            End::SignIn(why) => {
                let _ = tell.state(LinkState::Failed { why: why.into() });
                return;
            }
            End::Lost(e) => tracing::debug!("{}: {e}", tell.service),
        }
        if tell.state(LinkState::Lost).is_err() {
            return;
        }
        if began.elapsed() > Duration::from_secs(60) {
            wait = FIRST_RETRY;
        }
        tokio::time::sleep(wait).await;
        wait = (wait * 2).min(MAX_RETRY);
    }
}

pub(crate) fn text(v: &Json, path: &str) -> String {
    v.pointer(path).and_then(Json::as_str).unwrap_or_default().to_owned()
}

/// A number, or a text with one in it.
pub(crate) fn number(v: &Json) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str()?.trim().trim_start_matches(|c: char| !c.is_ascii_digit()).replace(',', "").split(|c: char| !c.is_ascii_digit() && c != '.').next()?.parse().ok()).filter(|n| n.is_finite())
}

pub(crate) fn amount(v: Option<&Json>) -> u32 {
    v.and_then(number).map_or(1, |n| (n as u32).max(1))
}

pub(crate) fn time(s: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(s).ok().map(|t| t.timestamp_millis())
}

/// Random letters for a web address.
pub(crate) fn random_text() -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>())
}

struct Task(JoinHandle<()>);

impl Drop for Task {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// The connections that run now.
pub struct Streams {
    events: mpsc::UnboundedSender<Event>,
    hosts: Hosts,
    pub accounts: Arc<Accounts>,
    twitch: Option<Task>,
    joystick: Option<Task>,
    bot: Option<((u16, Option<String>), Task)>,
}

impl Streams {
    pub fn new(events: mpsc::UnboundedSender<Event>, hosts: Hosts, accounts: Accounts) -> Self {
        Self { events, hosts, accounts: Arc::new(accounts), twitch: None, joystick: None, bot: None }
    }

    /// Which sign-ins this build has an app for.
    pub fn offered(&self) -> [bool; 2] {
        [!self.hosts.twitch_client.is_empty(), !self.hosts.joystick_client.is_empty()]
    }

    fn tell(&self, service: &'static str) -> Teller {
        Teller { service, tx: self.events.clone() }
    }

    pub fn update(&mut self, s: &StreamSettings) {
        let b = self.accounts.get();
        if !s.enabled {
            (self.twitch, self.joystick, self.bot) = (None, None, None);
            return;
        }
        if self.twitch.is_none() && b.twitch.is_some() {
            self.start("twitch");
        }
        if self.joystick.is_none() && b.joystick.is_some() {
            self.start("joystick");
        }
        let want = s.bot.enabled.then(|| (s.bot.port, b.bot_password.clone()));
        if self.bot.as_ref().map(|(k, _)| k) != want.as_ref() {
            self.bot = None;
            match want {
                Some(key) => {
                    let task = tokio::spawn(streamerbot::run(key.0, key.1.clone(), self.tell("bot")));
                    self.bot = Some((key, Task(task)));
                }
                None => self.gone("bot"),
            }
        }
    }

    fn gone(&self, service: &'static str) {
        let _ = self.events.send(Event::StreamLink { service, state: None });
    }

    fn start(&mut self, service: &str) {
        let (hosts, accounts) = (self.hosts.clone(), self.accounts.clone());
        match service {
            "twitch" => self.twitch = Some(Task(tokio::spawn(twitch::run(hosts, accounts, self.tell("twitch"))))),
            "joystick" => self.joystick = Some(Task(tokio::spawn(joystick::run(hosts, accounts, self.tell("joystick"))))),
            _ => {}
        }
    }

    /// Sign in, from the start.
    pub fn connect(&mut self, service: &str) {
        match service {
            "twitch" if self.offered()[0] => self.accounts.change(|b| b.twitch = None),
            "joystick" if self.offered()[1] => self.accounts.change(|b| b.joystick = None),
            _ => return,
        }
        self.start(service);
    }

    /// Forget the sign-in here, and tell the platform it is over.
    pub fn disconnect(&mut self, service: &str) {
        let b = self.accounts.get();
        let (h, client) = (self.hosts.clone(), http());
        match service {
            "twitch" => {
                self.twitch = None;
                self.accounts.change(|b| b.twitch = None);
                self.gone("twitch");
                if let Some(token) = b.twitch.and_then(|l| l.access) {
                    tokio::spawn(client.post(format!("{}/oauth2/revoke", h.twitch_id)).form(&[("client_id", h.twitch_client), ("token", token)]).send());
                }
            }
            "joystick" => {
                self.joystick = None;
                self.accounts.change(|b| b.joystick = None);
                self.gone("joystick");
                if let Some(token) = b.joystick.and_then(|l| l.refresh) {
                    tokio::spawn(client.post(format!("{}/api/oauth/revoke", h.joystick_api)).form(&[("client_id", h.joystick_client), ("token", token)]).send());
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_ins_are_sealed_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("stream.json");
        let a = Accounts::load(Some(file.clone()));
        a.change(|b| b.twitch = Some(Login { access: Some("acc-secret".into()), refresh: Some("ref-secret".into()), id: "7".into(), name: "ash".into() }));
        a.change(|b| b.widgets = Some("widget-secret".into()));
        let raw = std::fs::read_to_string(&file).unwrap();
        assert!(!raw.contains("-secret"), "{raw}");
        assert_eq!(Accounts::load(Some(file.clone())).get(), a.get());
        std::fs::write(&file, "{nope").unwrap();
        assert_eq!(Accounts::load(Some(file)).get(), Book::default());
    }

    #[test]
    fn amounts_in_every_form() {
        for (v, n) in [(serde_json::json!(5), 5), (serde_json::json!(5.99), 5), (serde_json::json!("$1,250.50"), 1250), (serde_json::json!("0.50"), 1), (serde_json::json!("free"), 1), (serde_json::json!(-4), 1)] {
            assert_eq!(amount(Some(&v)), n, "{v}");
        }
        assert_eq!(amount(None), 1);
    }
}
