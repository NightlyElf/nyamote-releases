//! OpenShock: the wearer's own shockers through the OpenShock web API.
//!
//! The wearer's API token stays on this PC (sealed in the settings file). Viewers never see it;
//! they send a capped request to the server, the engine checks and caps it again with the wearer's
//! limits, and only then does this module call the API.

use std::future::Future;

use anyhow::{anyhow, Context, Result};
use nyamote_protocol::bridge::ShockAction;
use serde_json::{json, Value as Json};
use tokio::sync::mpsc;

use super::Event;

pub const DEFAULT_API: &str = "https://api.openshock.app";
/// The API minimum: OpenShock refuses shorter commands. Not a wearer limit.
pub const MIN_DURATION_MS: u16 = 300;
/// The API maximum.
pub const MAX_DURATION_MS: u16 = 30_000;

/// One command, already checked by the engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShockCmd {
    pub shocker: String,
    pub action: ShockAction,
    pub intensity: u8,
    pub duration_ms: u16,
}

/// The OpenShock API, so tests can use a fake.
pub trait Api: Send + Sync + 'static {
    /// The account's shockers as (id, name).
    fn shockers(&self) -> impl Future<Output = Result<Vec<(String, String)>>> + Send;
    fn control(&self, cmd: &ShockCmd) -> impl Future<Output = Result<()>> + Send;
}

/// The body of `POST /2/shockers/control`.
pub fn control_body(cmd: &ShockCmd) -> Json {
    let kind = match cmd.action {
        ShockAction::Shock => "Shock",
        ShockAction::Vibrate => "Vibrate",
        ShockAction::Beep => "Sound",
    };
    json!({
        "shocks": [{
            "id": cmd.shocker,
            "type": kind,
            "intensity": cmd.intensity.clamp(1, 100),
            "duration": cmd.duration_ms.clamp(MIN_DURATION_MS, MAX_DURATION_MS),
            "exclusive": true,
        }],
        "customName": "Nyamote",
    })
}

/// Shockers from `GET /1/shockers/own`: hubs, each with its shockers.
pub fn parse_own(body: &Json) -> Vec<(String, String)> {
    let hubs = body.get("data").and_then(Json::as_array).cloned().unwrap_or_default();
    hubs.iter()
        .flat_map(|hub| hub.get("shockers").and_then(Json::as_array).cloned().unwrap_or_default())
        .filter_map(|s| {
            let id = s.get("id")?.as_str()?.to_string();
            let name = s.get("name").and_then(Json::as_str).unwrap_or(&id).to_string();
            Some((id, name))
        })
        .collect()
}

pub struct Http {
    client: reqwest::Client,
    base: String,
    token: String,
}

impl Http {
    pub fn new(base: &str, token: &str) -> Self {
        let client = reqwest::Client::builder()
            .user_agent(concat!("Nyamote-Bridge/", env!("CARGO_PKG_VERSION")))
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .unwrap_or_default();
        Self { client, base: base.trim_end_matches('/').to_string(), token: token.to_string() }
    }
}

impl Api for Http {
    async fn shockers(&self) -> Result<Vec<(String, String)>> {
        let resp = self
            .client
            .get(format!("{}/1/shockers/own", self.base))
            .header("OpenShockToken", &self.token)
            .send()
            .await
            .context("OpenShock unreachable")?;
        if !resp.status().is_success() {
            return Err(anyhow!("OpenShock answered {}", resp.status()));
        }
        Ok(parse_own(&resp.json().await?))
    }

    async fn control(&self, cmd: &ShockCmd) -> Result<()> {
        let resp = self
            .client
            .post(format!("{}/2/shockers/control", self.base))
            .header("OpenShockToken", &self.token)
            .json(&control_body(cmd))
            .send()
            .await
            .context("OpenShock unreachable")?;
        if !resp.status().is_success() {
            return Err(anyhow!("OpenShock answered {}", resp.status()));
        }
        Ok(())
    }
}

/// Lists the shockers once, then carries commands until the sender is dropped.
pub async fn run<A: Api>(api: A, mut rx: mpsc::UnboundedReceiver<ShockCmd>, events: mpsc::UnboundedSender<Event>) {
    match api.shockers().await {
        Ok(list) => {
            let _ = events.send(Event::ShockersFound(list));
        }
        Err(e) => {
            let _ = events.send(Event::Problem { title: "OpenShock".into(), body: format!("Could not list shockers: {e:#}") });
        }
    }
    let mut failing = false;
    while let Some(cmd) = rx.recv().await {
        match api.control(&cmd).await {
            Ok(()) => failing = false,
            Err(e) => {
                // One notice per run of failures, not one per press.
                if !failing {
                    let _ = events.send(Event::Problem { title: "OpenShock".into(), body: format!("{e:#}") });
                }
                failing = true;
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    #[derive(Clone, Default)]
    pub struct Fake {
        pub sent: Arc<Mutex<Vec<ShockCmd>>>,
        pub fail: bool,
    }

    impl Api for Fake {
        async fn shockers(&self) -> Result<Vec<(String, String)>> {
            if self.fail {
                return Err(anyhow!("401"));
            }
            Ok(vec![("s1".into(), "Collar".into())])
        }
        async fn control(&self, cmd: &ShockCmd) -> Result<()> {
            if self.fail {
                return Err(anyhow!("401"));
            }
            self.sent.lock().unwrap().push(cmd.clone());
            Ok(())
        }
    }

    fn cmd(action: ShockAction) -> ShockCmd {
        ShockCmd { shocker: "s1".into(), action, intensity: 0, duration_ms: 50 }
    }

    #[test]
    fn body_is_clamped() {
        let b = control_body(&cmd(ShockAction::Beep));
        assert_eq!(b["shocks"][0]["type"], "Sound");
        assert_eq!(b["shocks"][0]["intensity"], 1);
        assert_eq!(b["shocks"][0]["duration"], MIN_DURATION_MS);
        assert_eq!(b["customName"], "Nyamote");
    }

    #[test]
    fn parses_hubs() {
        let body = json!({"data":[{"id":"h","name":"Hub","shockers":[{"id":"a","name":"Left"},{"id":"b"}]},{"id":"h2"}]});
        assert_eq!(parse_own(&body), vec![("a".into(), "Left".into()), ("b".into(), "b".into())]);
        assert!(parse_own(&json!({})).is_empty());
    }

    #[tokio::test]
    async fn runs_commands_and_reports_once() {
        let fake = Fake::default();
        let (tx, rx) = mpsc::unbounded_channel();
        let (etx, mut erx) = mpsc::unbounded_channel();
        tx.send(cmd(ShockAction::Vibrate)).unwrap();
        drop(tx);
        run(fake.clone(), rx, etx).await;
        assert_eq!(erx.recv().await, Some(Event::ShockersFound(vec![("s1".into(), "Collar".into())])));
        assert_eq!(fake.sent.lock().unwrap().len(), 1);

        let bad = Fake { fail: true, ..Fake::default() };
        let (tx, rx) = mpsc::unbounded_channel();
        let (etx, mut erx) = mpsc::unbounded_channel();
        for _ in 0..3 {
            tx.send(cmd(ShockAction::Shock)).unwrap();
        }
        drop(tx);
        run(bad, rx, etx).await;
        let mut problems = 0;
        while let Ok(ev) = erx.try_recv() {
            assert!(matches!(ev, Event::Problem { .. }));
            problems += 1;
        }
        assert_eq!(problems, 2, "one for the list, one for the run of failed commands");
    }
}
