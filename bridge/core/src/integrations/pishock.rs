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

/// The share code goes at the end. The old `do.pishock.com/api/apioperate` is gone (404 since 2026).
pub const API: &str = "https://api.pishock.com/Shockers/OperateByShare/";
/// Shocker ids on the wire carry this prefix; the rest is the bridge's own number for the code.
pub const PREFIX: &str = "ps:";
/// Whole seconds, 1–15: longer is refused.
pub const MIN_DURATION_MS: u16 = 1000;
pub const MAX_DURATION_MS: u16 = 15_000;
pub const STEP_MS: u16 = 1000;

/// The account the commands are sent as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    /// Not needed to send; a new account restarts the connection.
    pub username: String,
    pub apikey: String,
}

/// The PiShock API, so tests can use a fake.
pub trait Api: Send + Sync + 'static {
    fn operate(&self, code: &str, cmd: &ShockCmd) -> impl Future<Output = Result<()>> + Send;
}

/// The body of `POST /Shockers/OperateByShare/{code}`.
pub fn body(cmd: &ShockCmd) -> Json {
    let op = match cmd.action {
        ShockAction::Shock => 0,
        ShockAction::Vibrate => 1,
        ShockAction::Beep => 2,
    };
    let ms = (cmd.duration_ms.clamp(MIN_DURATION_MS, MAX_DURATION_MS) + STEP_MS / 2) / STEP_MS * STEP_MS;
    json!({
        "AgentName": "Nyamote",
        "Operation": op,
        "Duration": ms,
        "Intensity": cmd.intensity.clamp(1, 100),
    })
}

/// Where a command for this share code goes; `None` for a code that can't be one.
pub fn url(code: &str) -> Option<String> {
    let code = code.trim();
    (!code.is_empty() && code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')).then(|| format!("{API}{code}"))
}

/// PiShock answers with a status: 2xx went through, the rest is a reason it did not.
pub fn check(status: u16) -> Result<()> {
    Err(anyhow!("{}", match status {
        200..=299 => return Ok(()),
        401 | 403 => "PiShock refused the API key.".to_string(),
        404 => "PiShock doesn't know that share code.".into(),
        405 => "That share code doesn't allow this.".into(),
        406 => "The PiShock needs its V3 firmware.".into(),
        410 => "That share code is locked.".into(),
        412 => "The intensity is over the share code's limit.".into(),
        416 => "The length is over the share code's limit.".into(),
        503 => "The shocker or its share code is paused.".into(),
        s => format!("PiShock answered {s}."),
    }))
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
        let url = url(code).ok_or_else(|| anyhow!("That share code is not valid."))?;
        let resp = self
            .client
            .post(url)
            .header("X-PiShock-Api-Key", &self.account.apikey)
            .json(&body(cmd))
            .send()
            .await
            // The address holds the share code: keep it out of messages.
            .map_err(reqwest::Error::without_url)
            .context("PiShock unreachable")?;
        check(resp.status().as_u16())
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
                return check(401);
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
        let b = body(&cmd("ps:1", ShockAction::Shock, 0, 300));
        assert_eq!((&b["Operation"], &b["Intensity"], &b["Duration"], &b["AgentName"]), (&json!(0), &json!(1), &json!(1000), &json!("Nyamote")));
        let b = body(&cmd("ps:1", ShockAction::Beep, 200, 2600));
        assert_eq!((&b["Operation"], &b["Intensity"], &b["Duration"]), (&json!(2), &json!(100), &json!(3000)));
        assert_eq!(body(&cmd("ps:1", ShockAction::Vibrate, 5, 30_000))["Duration"], 15_000);
    }

    #[test]
    fn a_share_code_cannot_change_the_address() {
        assert_eq!(url(" ABC123 ").unwrap(), "https://api.pishock.com/Shockers/OperateByShare/ABC123");
        for bad in ["", "../Links", "a/b", "a?b", "a b", "%2e"] {
            assert_eq!(url(bad), None, "{bad}");
        }
    }

    #[test]
    fn only_success_is_success() {
        assert!(check(204).is_ok() && check(200).is_ok());
        for bad in [302, 401, 404, 412, 500, 503] {
            assert!(check(bad).is_err(), "{bad}");
        }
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
        assert_eq!(problems, vec![Event::Problem { title: "PiShock".into(), body: "PiShock refused the API key.".into() }]);
    }
}
