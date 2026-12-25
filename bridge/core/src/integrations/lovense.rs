//! Lovense toys through the Lovense Remote app's local "game mode" API on this PC or phone on the
//! same network. Nyamote only sends HTTP commands to the app; the app talks to the toys.

use std::collections::{BTreeMap, BTreeSet};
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
/// How soon a stop that got lost is sent again.
const AGAIN: Duration = Duration::from_secs(1);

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

/// Polls the toy list and carries levels until the sender is dropped, then stops every toy. A function that may
/// run is stopped again and again until the app says it did: when a stop gets lost, and when the app or the
/// toy was away, because nobody can send a stop for a toy that isn't listed.
pub async fn run<A: Api>(api: A, mut rx: mpsc::UnboundedReceiver<ToyCmd>, events: mpsc::UnboundedSender<Event>) {
    let mut models: BTreeMap<String, String> = BTreeMap::new();
    let mut poll = tokio::time::interval(POLL);
    let mut again = tokio::time::interval(AGAIN);
    poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    again.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut told = false;
    // What may run now (with the toy's model), and which of it must stop.
    let mut runs: BTreeMap<(String, u8), String> = BTreeMap::new();
    let mut stop: BTreeSet<(String, u8)> = BTreeSet::new();
    loop {
        tokio::select! {
            _ = poll.tick() => {
                match api.send(json!({"command": "GetToys"})).await {
                    Ok(body) => {
                        told = false;
                        let now: BTreeMap<_, _> = parse_toys(&body).into_iter().collect();
                        if now != models {
                            models = now;
                            stop.extend(runs.keys().filter(|(t, _)| !models.contains_key(t)).cloned());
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
                        stop.extend(runs.keys().cloned());
                        if !models.is_empty() {
                            models.clear();
                            let _ = events.send(Event::Toys { source: ToySource::Lovense, toys: Vec::new() });
                        }
                    }
                }
            }
            _ = again.tick(), if !stop.is_empty() => {
                for (toy, function) in stop.clone() {
                    let Some(body) = runs.get(&(toy.clone(), function)).and_then(|m| command(&toy, m, function, 0.0)) else {
                        stop.remove(&(toy, function));
                        continue;
                    };
                    match api.send(body).await {
                        Ok(reply) if done(&reply) => {
                            runs.remove(&(toy.clone(), function));
                            stop.remove(&(toy, function));
                        }
                        Ok(_) => {}
                        // The app is away: the others wait too.
                        Err(_) => break,
                    }
                }
            }
            cmd = rx.recv() => match cmd {
                Some(cmd) => {
                    // The app may be slow. Only the newest level counts, so a stop never waits behind old ones.
                    let mut new = BTreeMap::from([((cmd.toy, cmd.function), cmd.level)]);
                    while let Ok(c) = rx.try_recv() {
                        new.insert((c.toy, c.function), c.level);
                    }
                    let mut new: Vec<_> = new.into_iter().collect();
                    new.sort_by(|a, b| a.1.total_cmp(&b.1));
                    for ((toy, function), level) in new {
                        let Some((model, body)) = models.get(&toy).and_then(|m| Some((m, command(&toy, m, function, level)?))) else { continue };
                        let key = (toy, function);
                        if level > 0.0 {
                            stop.remove(&key);
                            runs.insert(key.clone(), model.clone());
                        }
                        let sent = api.send(body).await;
                        if let Err(e) = &sent {
                            tracing::debug!("Lovense: {e:#}");
                        }
                        if level <= 0.0 {
                            if sent.is_ok_and(|r| done(&r)) {
                                runs.remove(&key);
                                stop.remove(&key);
                            } else {
                                runs.insert(key.clone(), model.clone());
                                stop.insert(key);
                            }
                        }
                    }
                }
                None => {
                    let toys: BTreeSet<String> = models.into_keys().chain(runs.into_keys().map(|(t, _)| t)).collect();
                    for id in toys {
                        let body = json!({"command": "Function", "action": "Stop", "timeSec": 0, "toy": id, "apiVer": 1});
                        if api.send(body.clone()).await.is_err() {
                            let _ = api.send(body).await;
                        }
                    }
                    return;
                }
            },
        }
    }
}

/// The app did it. It answers 200 over HTTP even when the toy is gone, with its own code inside.
fn done(reply: &Json) -> bool {
    reply.get("code").and_then(Json::as_i64).is_none_or(|c| c == 200)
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

    /// The app, with a switch that makes it unreachable, and the step each function runs at.
    #[derive(Clone, Default)]
    struct App {
        down: Arc<std::sync::atomic::AtomicBool>,
        runs: Arc<Mutex<BTreeMap<String, u8>>>,
        moves: Arc<Mutex<u32>>,
    }

    impl Api for App {
        async fn send(&self, body: Json) -> Result<Json> {
            if self.down.load(std::sync::atomic::Ordering::Relaxed) {
                tokio::time::sleep(Duration::from_secs(3)).await;
                return Err(anyhow!("timed out"));
            }
            if let Some((name, step)) = body["action"].as_str().and_then(|a| a.split_once(':')) {
                self.runs.lock().unwrap().insert(name.into(), step.parse().unwrap());
                *self.moves.lock().unwrap() += 1;
            }
            Ok(json!({"code":200,"data":{"toys":{"t1":{"name":"nora","status":1}}}}))
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_toy_is_stopped_after_the_app_was_away() {
        let app = App::default();
        let (tx, rx) = mpsc::unbounded_channel();
        let (etx, mut erx) = mpsc::unbounded_channel();
        tokio::spawn(run(app.clone(), rx, etx));
        erx.recv().await.unwrap();
        let level = |level| tx.send(ToyCmd { toy: "t1".into(), function: 0, level }).unwrap();
        let down = |on| app.down.store(on, std::sync::atomic::Ordering::Relaxed);
        let runs = || app.runs.lock().unwrap()["Vibrate"];
        let wait = |s| tokio::time::sleep(Duration::from_secs(s));

        // The stop gets lost.
        level(1.0);
        wait(1).await;
        assert_eq!(runs(), 20);
        down(true);
        level(0.0);
        wait(4).await;
        down(false);
        wait(6).await;
        assert_eq!(runs(), 0, "the stop is sent again");

        // The bridge sees no toys for a while, so nobody can send the stop.
        level(1.0);
        wait(1).await;
        assert_eq!(runs(), 20);
        down(true);
        wait(30).await;
        down(false);
        wait(12).await;
        assert_eq!(runs(), 0, "it does not run on unseen");

        // A stop does not wait behind old slider moves.
        down(true);
        (1..=20).for_each(|i| level(i as f32 / 20.0));
        level(0.0);
        wait(4).await;
        down(false);
        let before = *app.moves.lock().unwrap();
        wait(8).await;
        assert_eq!(runs(), 0);
        assert!(*app.moves.lock().unwrap() - before <= 2, "old moves are skipped");
    }
}
