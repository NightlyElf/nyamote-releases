//! PiShock: the wearer's own shockers through PiShock's web API, one share code per shocker.
//!
//! The wearer's username, API key and share codes stay on this PC (the key and codes are sealed in
//! the settings file). Viewers and the server only ever see `ps:<n>` ids; the engine checks and caps
//! every command with the wearer's limits before this module turns the id back into a share code.

use std::collections::BTreeMap;
use std::future::Future;

use anyhow::{anyhow, Context, Result};
use nyamote_protocol::bridge::ShockAction;
use serde_json::{json, Value as Json};
use tokio::sync::mpsc;

use super::openshock::ShockCmd;
use super::Event;

pub const API: &str = "https://do.pishock.com/api/apioperate";
/// Shocker ids on the wire carry this prefix; the rest is the bridge's own number for the code.
pub const PREFIX: &str = "ps:";
/// PiShock counts whole seconds, 1–15.
pub const MIN_DURATION_MS: u16 = 1000;
pub const MAX_DURATION_MS: u16 = 15_000;
pub const STEP_MS: u16 = 1000;
/// What PiShock answers when the command went through. Everything else is a reason it did not.
const OK: &str = "Operation Succeeded.";

/// The account the commands are sent as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub username: String,
    pub apikey: String,
}

/// The PiShock API, so tests can use a fake.
pub trait Api: Send + Sync + 'static {
    fn operate(&self, code: &str, cmd: &ShockCmd) -> impl Future<Output = Result<()>> + Send;
}

/// The body of `POST /api/apioperate`. Values are strings, as in PiShock's own examples.
pub fn body(account: &Account, code: &str, cmd: &ShockCmd) -> Json {
    let op = match cmd.action {
        ShockAction::Shock => "0",
        ShockAction::Vibrate => "1",
        ShockAction::Beep => "2",
    };
    let secs = (cmd.duration_ms.clamp(MIN_DURATION_MS, MAX_DURATION_MS) + STEP_MS / 2) / STEP_MS;
    json!({
        "Username": account.username,
        "Apikey": account.apikey,
        "Code": code,
        "Name": "Nyamote",
        "Op": op,
        "Duration": secs.to_string(),
        "Intensity": cmd.intensity.clamp(1, 100).to_string(),
    })
}

/// PiShock answers 200 with a sentence either way.
pub fn check(answer: &str) -> Result<()> {
    let answer = answer.trim();
    if answer == OK {
        Ok(())
    } else if answer.is_empty() {
        Err(anyhow!("PiShock gave no answer"))
    } else {
        Err(anyhow!("{}", answer.chars().take(200).collect::<String>()))
    }
}

pub struct Http {
    client: reqwest::Client,
    account: Account,
}

impl Http {
    pub fn new(account: Account) -> Self {
        let client = reqwest::Client::builder()
            .user_agent(concat!("Nyamote-Bridge/", env!("CARGO_PKG_VERSION")))
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .unwrap_or_default();
        Self { client, account }
    }
}

impl Api for Http {
    async fn operate(&self, code: &str, cmd: &ShockCmd) -> Result<()> {
        let resp = self.client.post(API).json(&body(&self.account, code, cmd)).send().await.context("PiShock unreachable")?;
        if !resp.status().is_success() {
            return Err(anyhow!("PiShock answered {}", resp.status()));
        }
        check(&resp.text().await.unwrap_or_default())
    }
}

/// Carries commands until the sender is dropped. `codes` maps the bridge's ids (without the prefix)
/// to share codes; a command for an id not in it is dropped.
pub async fn run<A: Api>(
    api: A,
    codes: BTreeMap<String, String>,
    mut rx: mpsc::UnboundedReceiver<ShockCmd>,
    events: mpsc::UnboundedSender<Event>,
) {
    let mut failing = false;
    while let Some(cmd) = rx.recv().await {
        let Some(code) = cmd.shocker.strip_prefix(PREFIX).and_then(|id| codes.get(id)) else { continue };
        match api.operate(code, &cmd).await {
            Ok(()) => failing = false,
            Err(e) => {
                // One notice per run of failures, not one per press.
                if !failing {
                    let _ = events.send(Event::Problem { title: "PiShock".into(), body: format!("{e:#}") });
                }
                failing = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    #[derive(Clone, Default)]
    struct Fake {
        sent: Arc<Mutex<Vec<(String, ShockCmd)>>>,
        fail: bool,
    }

    impl Api for Fake {
        async fn operate(&self, code: &str, cmd: &ShockCmd) -> Result<()> {
            if self.fail {
                return check("Not Authorized.");
            }
            self.sent.lock().unwrap().push((code.to_string(), cmd.clone()));
            Ok(())
        }
    }

    fn cmd(id: &str, action: ShockAction, intensity: u8, duration_ms: u16) -> ShockCmd {
        ShockCmd { shocker: id.into(), action, intensity, duration_ms }
    }

    #[test]
    fn body_is_clamped_and_rounded() {
        let acct = Account { username: "elf".into(), apikey: "k".into() };
        let b = body(&acct, "ABC", &cmd("ps:1", ShockAction::Shock, 0, 300));
        assert_eq!(b["Op"], "0");
        assert_eq!(b["Intensity"], "1");
        assert_eq!(b["Duration"], "1");
        assert_eq!(b["Code"], "ABC");
        assert_eq!(b["Name"], "Nyamote");
        let b = body(&acct, "ABC", &cmd("ps:1", ShockAction::Beep, 200, 2600));
        assert_eq!((b["Op"].as_str(), b["Intensity"].as_str(), b["Duration"].as_str()), (Some("2"), Some("100"), Some("3")));
        assert_eq!(body(&acct, "ABC", &cmd("ps:1", ShockAction::Vibrate, 5, 30_000))["Duration"], "15");
    }

    #[test]
    fn only_success_is_success() {
        assert!(check("Operation Succeeded.\n").is_ok());
        assert_eq!(check("Device currently not connected.").unwrap_err().to_string(), "Device currently not connected.");
        assert!(check("").is_err());
    }

    #[tokio::test]
    async fn codes_stay_here_and_failures_report_once() {
        let fake = Fake::default();
        let codes = BTreeMap::from([("1".to_string(), "SECRET".to_string())]);
        let (tx, rx) = mpsc::unbounded_channel();
        let (etx, _erx) = mpsc::unbounded_channel();
        tx.send(cmd("ps:1", ShockAction::Vibrate, 10, 1000)).unwrap();
        tx.send(cmd("ps:2", ShockAction::Vibrate, 10, 1000)).unwrap();
        tx.send(cmd("1", ShockAction::Vibrate, 10, 1000)).unwrap();
        drop(tx);
        run(fake.clone(), codes.clone(), rx, etx).await;
        let sent = fake.sent.lock().unwrap();
        assert_eq!(sent.len(), 1, "unknown ids and ids without the prefix are dropped");
        assert_eq!(sent[0].0, "SECRET");

        let (tx, rx) = mpsc::unbounded_channel();
        let (etx, mut erx) = mpsc::unbounded_channel();
        for _ in 0..3 {
            tx.send(cmd("ps:1", ShockAction::Shock, 10, 1000)).unwrap();
        }
        drop(tx);
        run(Fake { fail: true, ..Fake::default() }, codes, rx, etx).await;
        let mut problems = Vec::new();
        while let Ok(ev) = erx.try_recv() {
            problems.push(ev);
        }
        assert_eq!(problems, vec![Event::Problem { title: "PiShock".into(), body: "Not Authorized.".into() }]);
    }
}
