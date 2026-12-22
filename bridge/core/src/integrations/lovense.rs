//! Lovense toys through the Lovense Remote app's local "game mode" API on this PC or phone on the
//! same network. Nyamote only sends HTTP commands to the app; the app talks to the toys.

use std::collections::BTreeMap;
use std::future::Future;
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use nyamote_protocol::bridge::Toy;
use serde_json::{json, Value as Json};
use tokio::sync::mpsc;

use super::toys::ToyCmd;
use super::{Event, ToySource};

/// Lovense Remote's game mode address on this PC. The app shows the real one under Game Mode.
pub const DEFAULT_URL: &str = "http://127.0.0.1:20010";
const POLL: Duration = Duration::from_secs(10);

/// The functions a toy offers, by model name, with their top step.
pub fn functions(model: &str) -> Vec<(&'static str, u8)> {
    let m = model.to_lowercase();
    let mut f = vec![("Vibrate", 20)];
    if m.contains("nora") {
        f.push(("Rotate", 20));
    }
    if m.contains("max") {
        f.push(("Pump", 3));
    }
    f
}

/// The `Function` command for a level 0..1, or `None` for an unknown function.
pub fn command(toy: &str, model: &str, function: u8, level: f32) -> Option<Json> {
    let (name, top) = *functions(model).get(usize::from(function))?;
    let step = (level.clamp(0.0, 1.0) * f32::from(top)).round() as u8;
    Some(json!({"command": "Function", "action": format!("{name}:{step}"), "timeSec": 0, "toy": toy, "apiVer": 1}))
}

/// Toys from a `GetToys` reply; `data.toys` is a JSON object, sometimes sent as a string.
pub fn parse_toys(body: &Json) -> Vec<(String, String)> {
    let toys = match body.pointer("/data/toys") {
        Some(Json::String(s)) => serde_json::from_str(s).unwrap_or(Json::Null),
        Some(v) => v.clone(),
        None => Json::Null,
    };
    let Some(map) = toys.as_object() else { return Vec::new() };
    map.iter()
        .filter(|(_, t)| t.get("status").map_or(true, |s| s == 1 || s == "1"))
        .map(|(id, t)| {
            let model = t.get("name").and_then(Json::as_str).unwrap_or("Lovense").to_string();
            (id.clone(), model)
        })
        .collect()
}

pub trait Api: Send + Sync + 'static {
    fn send(&self, body: Json) -> impl Future<Output = Result<Json>> + Send;
}

pub struct Http {
    client: reqwest::Client,
    url: String,
}

impl Http {
    pub fn new(url: &str) -> Self {
        let client = reqwest::Client::builder().timeout(Duration::from_secs(3)).build().unwrap_or_default();
        Self { client, url: format!("{}/command", url.trim_end_matches('/')) }
    }
}

impl Api for Http {
    async fn send(&self, body: Json) -> Result<Json> {
        let resp = self.client.post(&self.url).header("X-platform", "Nyamote").json(&body).send().await.context("Lovense Remote unreachable")?;
        if !resp.status().is_success() {
            return Err(anyhow!("Lovense Remote answered {}", resp.status()));
        }
        Ok(resp.json().await.unwrap_or(Json::Null))
    }
}

/// Polls the toy list and carries levels until the sender is dropped, then stops every toy.
pub async fn run<A: Api>(api: A, mut rx: mpsc::UnboundedReceiver<ToyCmd>, events: mpsc::UnboundedSender<Event>) {
    let mut models: BTreeMap<String, String> = BTreeMap::new();
    let mut poll = tokio::time::interval(POLL);
    let mut told = false;
    loop {
        tokio::select! {
            _ = poll.tick() => {
                match api.send(json!({"command": "GetToys"})).await {
                    Ok(body) => {
                        told = false;
                        let now: BTreeMap<_, _> = parse_toys(&body).into_iter().collect();
                        if now != models {
                            models = now;
                            let toys = models
                                .iter()
                                .map(|(id, m)| Toy {
                                    id: format!("{}{id}", ToySource::Lovense.prefix()),
                                    name: format!("Lovense {m}"),
                                    functions: functions(m).iter().map(|(f, _)| f.to_string()).collect(),
                                })
                                .collect();
                            let _ = events.send(Event::Toys { source: ToySource::Lovense, toys });
                        }
                    }
                    Err(e) => {
                        if !told {
                            let _ = events.send(Event::Problem { title: "Lovense Remote".into(), body: format!("{e:#}. Turn on Game Mode in Lovense Remote.") });
                            told = true;
                        }
                        if !models.is_empty() {
                            models.clear();
                            let _ = events.send(Event::Toys { source: ToySource::Lovense, toys: Vec::new() });
                        }
                    }
                }
            }
            cmd = rx.recv() => match cmd {
                Some(cmd) => {
                    if let Some(body) = models.get(&cmd.toy).and_then(|m| command(&cmd.toy, m, cmd.function, cmd.level)) {
                        if let Err(e) = api.send(body).await {
                            tracing::debug!("Lovense: {e:#}");
                        }
                    }
                }
                None => {
                    for id in models.keys() {
                        let _ = api.send(json!({"command": "Function", "action": "Stop", "timeSec": 0, "toy": id, "apiVer": 1})).await;
                    }
                    return;
                }
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    #[derive(Clone, Default)]
    struct Fake(Arc<Mutex<Vec<Json>>>);

    impl Api for Fake {
        async fn send(&self, body: Json) -> Result<Json> {
            self.0.lock().unwrap().push(body.clone());
            Ok(json!({"code":200,"data":{"toys":"{\"t1\":{\"id\":\"t1\",\"name\":\"nora\",\"status\":1}}"}}))
        }
    }

    #[test]
    fn commands() {
        assert_eq!(command("t1", "lush", 0, 0.5).unwrap()["action"], "Vibrate:10");
        assert_eq!(command("t1", "nora", 1, 1.0).unwrap()["action"], "Rotate:20");
        assert_eq!(command("t1", "max", 1, 1.0).unwrap()["action"], "Pump:3");
        assert!(command("t1", "lush", 1, 1.0).is_none());
    }

    #[test]
    fn toy_list_as_string_or_object() {
        let s = json!({"data":{"toys":"{\"a\":{\"name\":\"lush\",\"status\":1},\"b\":{\"name\":\"edge\",\"status\":0}}"}});
        assert_eq!(parse_toys(&s), vec![("a".into(), "lush".into())]);
        let o = json!({"data":{"toys":{"a":{"name":"lush"}}}});
        assert_eq!(parse_toys(&o), vec![("a".into(), "lush".into())]);
        assert!(parse_toys(&json!({})).is_empty());
    }

    #[tokio::test]
    async fn lists_levels_and_stops() {
        let fake = Fake::default();
        let (tx, rx) = mpsc::unbounded_channel();
        let (etx, mut erx) = mpsc::unbounded_channel();
        let task = tokio::spawn(run(fake.clone(), rx, etx));
        let Some(Event::Toys { toys, .. }) = erx.recv().await else { panic!() };
        assert_eq!(toys[0].id, "lv:t1");
        assert_eq!(toys[0].functions, ["Vibrate", "Rotate"]);
        tx.send(ToyCmd { toy: "t1".into(), function: 0, level: 1.0 }).unwrap();
        drop(tx);
        task.await.unwrap();
        let sent = fake.0.lock().unwrap();
        assert_eq!(sent[1]["action"], "Vibrate:20");
        assert_eq!(sent.last().unwrap()["action"], "Stop");
    }
}
