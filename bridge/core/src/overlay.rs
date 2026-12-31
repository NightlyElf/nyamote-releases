//! The widgets for OBS (SPEC "Streaming"): small pages on this PC with a clear background. They only show; nothing on them can start
//! anything. Next to them, under another secret, is the address where other tools on this PC send events.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use base64::Engine as _;
use serde::Deserialize;
use serde_json::{json, Value as Json_};
use sha2::Digest;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;

use crate::engine::stream::Gave;
use crate::engine::Status;
use crate::integrations::stream::number;
use crate::integrations::Event;
use crate::stream::{chat_kind, is_sound_id, sound_type, Kind, Platform, Sound, StreamEvent};
use crate::wrist::{let_in, safe};

/// Always the same, so the sources in OBS still work tomorrow.
pub const PORT: u16 = 47620;
const PAGE: &str = include_str!("overlay.html");
const MAX_SOUND: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, Default)]
pub struct Keys {
    pub widgets: String,
    /// Empty: no other tool may send anything.
    pub inbox: String,
}

pub fn widgets_address(key: &str) -> String {
    format!("http://127.0.0.1:{PORT}/{key}/")
}

pub fn inbox_address(key: &str) -> String {
    format!("http://127.0.0.1:{PORT}/{key}/event")
}

/// Keep a sound for alerts, given in base64, and give back its name. Only what OBS can play, and not too long.
pub fn keep_sound(dir: &std::path::Path, text: &str) -> Result<String, &'static str> {
    if text.len() > MAX_SOUND.div_ceil(3) * 4 {
        return Err("The sound may be up to 2 MB.");
    }
    let data = base64::engine::general_purpose::STANDARD.decode(text).unwrap_or_default();
    if sound_type(&data).is_none() {
        return Err("Only MP3, OGG and WAV work.");
    }
    let id: String = sha2::Sha256::digest(&data).iter().take(16).map(|b| format!("{b:02x}")).collect();
    let save = || std::fs::create_dir_all(dir).and_then(|()| std::fs::write(dir.join(&id), &data));
    save().map_err(|e| {
        tracing::warn!("saving a sound: {e}");
        "The sound could not be saved."
    })?;
    Ok(id)
}

/// Sounds that are in no list any more.
pub fn tidy_sounds(dir: &std::path::Path, keep: &[Sound]) {
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        if is_sound_id(&name) && !keep.iter().any(|s| s.id == name) {
            let _ = std::fs::remove_file(f.path());
        }
    }
}

struct Page {
    keys: Arc<Mutex<Keys>>,
    port: u16,
    events: mpsc::UnboundedSender<Event>,
    status: watch::Receiver<Status>,
    sounds: Option<PathBuf>,
}

impl Page {
    fn widgets(&self, key: &str, h: &HeaderMap) -> bool {
        let_in(&self.keys.lock().unwrap().widgets, key, self.port, h)
    }

    fn inbox(&self, key: &str, h: &HeaderMap) -> bool {
        let_in(&self.keys.lock().unwrap().inbox, key, self.port, h)
    }
}

/// What a widget gets. Without `adult`, NSFW actions are not in it at all, so a wrong setting in OBS can't show them.
fn view(s: &Status, adult: bool) -> Json_ {
    let (i, l) = (&s.integrations, &s.integrations.show);
    let ok = |nsfw: bool| adult || !nsfw;
    let now = l.now.as_ref().filter(|n| ok(n.nsfw));
    let gave = |g: &Gave| json!({ "who": g.who, "kind": g.kind, "amount": g.amount, "currency": g.currency });
    let mut v = json!({
        "running": l.running,
        "paused": l.paused,
        "volume": l.volume,
        "alerts": l.alerts.iter().map(|a| json!({
            "n": a.n, "kind": a.kind, "amount": a.amount, "currency": a.currency, "who": a.who,
            "action": if ok(a.nsfw) { &a.action } else { "" },
            "sound": a.sound.as_ref().filter(|_| ok(a.nsfw)).or(l.sound.as_ref()),
        })).collect::<Vec<_>>(),
        "menu": l.menu.iter().filter(|m| ok(m.nsfw)).map(|m| json!([m.price, m.name])).collect::<Vec<_>>(),
        "goal": l.target.map(|t| json!({ "title": if ok(l.goal_nsfw) { &l.title } else { "" }, "now": l.goal, "target": t })),
        "now": now.map(|n| json!({ "name": n.name, "started": n.started, "ends": n.ends, "times": n.times })),
        "queue": l.queue.iter().filter(|q| ok(q.nsfw)).map(|q| json!([q.name, q.times])).collect::<Vec<_>>(),
        "vote": if now.is_some() { json!(l.vote) } else { json!([]) },
        "wheel": l.wheel.as_ref().filter(|_| now.is_some()),
        "auction": l.auction.as_ref().filter(|a| ok(a.nsfw)),
        "top": l.top.iter().map(gave).collect::<Vec<_>>(),
        "latest": l.latest.as_ref().map(gave),
        "height": i.height.meters.map(|m| json!({ "now": m, "to": i.height.goal, "min": i.height.min, "max": i.height.max, "next": l.goal_grows && ok(l.goal_nsfw) })),
        "heart": i.heart_rate,
        "music": i.track.as_ref().map(|t| json!({ "title": t.title, "artist": t.artist })),
    });
    if adult {
        v["edge"] = json!(l.edge);
        v["tug"] = json!(l.tug);
        v["guess"] = json!(l.guess);
        v["counted"] = json!({ "thrusts": l.counted.thrusts, "came": l.counted.came, "inside": l.counted.inside, "full": i.sps.full });
        v["belly"] = json!(i.pregnancy.as_ref().filter(|p| p.pregnant).map(|p| json!({ "week": p.week10.map(|w| w / 10), "progress": p.progress, "babies": p.children })));
        // How many, never who.
        v["prey"] = json!(Some(i.vore.inside.len()).filter(|_| !i.vore.ways.is_empty()));
    }
    v
}

async fn sound(State(p): State<Arc<Page>>, Path((key, id)): Path<(String, String)>, h: HeaderMap) -> Response {
    let file = p.sounds.as_ref().filter(|_| p.widgets(&key, &h) && is_sound_id(&id)).map(|d| d.join(&id));
    // At most 2 MB from this PC's own disk.
    let data = file.and_then(|f| std::fs::read(f).ok());
    safe(match data.as_deref().and_then(sound_type) {
        Some(t) => ([(header::CONTENT_TYPE, t)], data.unwrap_or_default()).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    })
}

async fn page(State(p): State<Arc<Page>>, Path(key): Path<String>, h: HeaderMap) -> Response {
    safe(if p.widgets(&key, &h) { axum::response::Html(PAGE).into_response() } else { StatusCode::NOT_FOUND.into_response() })
}

#[derive(Deserialize)]
struct Which {
    #[serde(default)]
    nsfw: String,
}

async fn state(State(p): State<Arc<Page>>, Path(key): Path<String>, Query(w): Query<Which>, h: HeaderMap) -> Response {
    safe(if p.widgets(&key, &h) { Json(view(&p.status.borrow(), w.nsfw == "1")).into_response() } else { StatusCode::NOT_FOUND.into_response() })
}

/// What another tool tells: `kind`, `amount`, `currency`, `text`, `name` and `id`, all but the first optional.
fn read(v: &Json_) -> Option<StreamEvent> {
    let text = |k: &str| match &v[k] {
        Json_::String(s) => s.clone(),
        Json_::Number(n) => n.to_string(),
        _ => String::new(),
    };
    let words = text("text");
    let kind = match serde_json::from_value(v["kind"].clone()).ok()? {
        Kind::Hand => return None,
        Kind::Chat | Kind::Command => chat_kind(&words)?,
        k => k,
    };
    let amount = match &v["amount"] {
        Json_::Null => 1,
        n => number(n).filter(|n| *n > 0.0)? as u32,
    };
    Some(StreamEvent { id: text("id"), platform: Platform::Address, relayed: false, kind, amount: amount.max(1), currency: text("currency"), text: words, who: text("name"), uid: String::new(), sub: false, at: None })
}

fn take(p: &Page, key: &str, h: &HeaderMap, v: Option<Json_>) -> Response {
    if !p.inbox(key, h) {
        return safe(StatusCode::NOT_FOUND.into_response());
    }
    let sent = v.as_ref().and_then(read).map(|e| p.events.send(Event::Stream(e)).is_ok());
    safe(match sent {
        Some(true) => StatusCode::NO_CONTENT,
        Some(false) => StatusCode::GONE,
        None => StatusCode::BAD_REQUEST,
    }
    .into_response())
}

/// Some tools can only open an address, so the event may stand in it.
async fn told(State(p): State<Arc<Page>>, Path(key): Path<String>, Query(q): Query<HashMap<String, String>>, h: HeaderMap) -> Response {
    take(&p, &key, &h, Some(json!(q)))
}

async fn posted(State(p): State<Arc<Page>>, Path(key): Path<String>, h: HeaderMap, body: String) -> Response {
    take(&p, &key, &h, serde_json::from_str(&body).ok())
}

/// Serve the widgets until the task is stopped. An error when another program uses the port.
pub fn serve(port: u16, keys: Arc<Mutex<Keys>>, events: mpsc::UnboundedSender<Event>, status: watch::Receiver<Status>, sounds: Option<PathBuf>) -> std::io::Result<(u16, JoinHandle<()>)> {
    let l = std::net::TcpListener::bind(("127.0.0.1", port))?;
    l.set_nonblocking(true)?;
    let port = l.local_addr()?.port();
    let l = tokio::net::TcpListener::from_std(l)?;
    let app = Router::new()
        .route("/{key}/", get(page))
        .route("/{key}/state", get(state))
        .route("/{key}/sound/{id}", get(sound))
        .route("/{key}/event", get(told).post(posted))
        .layer(DefaultBodyLimit::max(16 * 1024))
        .with_state(Arc::new(Page { keys, port, events, status, sounds }));
    let task = tokio::spawn(async move {
        if let Err(e) = axum::serve(l, app).await {
            tracing::warn!("widgets stopped: {e}");
        }
    });
    Ok((port, task))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::stream::{Alert, Doing, EdgeLive, MenuLine, VoteOption, Waiting, WheelLive};
    use crate::wrist::new_key;

    #[tokio::test]
    async fn widgets_only_show_and_hide_what_is_nsfw() {
        let mut status = Status::default();
        let l = &mut status.integrations.show;
        l.running = true;
        l.menu = vec![MenuLine { price: "Follow".into(), name: "Ears".into(), nsfw: false }, MenuLine { price: "50 tokens".into(), name: "Lewd one".into(), nsfw: true }];
        l.queue = vec![Waiting { id: 2, name: "Lewd two".into(), nsfw: true, times: 1 }];
        l.now = Some(Doing { id: 2, name: "Lewd two".into(), nsfw: true, started: 1, ends: 2, times: 1 });
        l.vote = vec![VoteOption { name: "Lewd look".into(), votes: 1 }];
        l.wheel = Some(WheelLive { names: vec!["Lewd slice".into()], win: 0 });
        (l.target, l.title, l.goal_nsfw) = (Some(5), "Lewd goal".into(), true);
        l.edge = Some(EdgeLive { level: 50, denied: None, times: 1 });
        l.counted.thrusts = 77;
        l.sound = Some("0a".repeat(16));
        l.alerts = vec![Alert { n: 1, platform: Platform::Twitch, kind: Kind::Bits, amount: 100, currency: String::new(), who: String::new(), action: "Lewd two".into(), nsfw: true, sound: Some("0b".repeat(16)) }];
        let (_st, seen) = watch::channel(status);
        let (tx, mut rx) = mpsc::unbounded_channel();
        let keys = Arc::new(Mutex::new(Keys { widgets: new_key(), inbox: String::new() }));
        let dir = tempfile::tempdir().unwrap();
        let wav = b"RIFF\0\0\0\0WAVEfmt ";
        let text = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
        let id = keep_sound(dir.path(), &text(wav)).unwrap();
        let long = [&b"ID3"[..], &vec![0; MAX_SOUND + 1]].concat();
        assert!([text(b"<script>"), text(&long), "?".into()].iter().all(|t| keep_sound(dir.path(), t).is_err()));
        std::fs::write(dir.path().join("0c".repeat(16)), "secret").unwrap();
        let (port, task) = serve(0, keys.clone(), tx, seen, Some(dir.path().to_owned())).unwrap();
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let at = |key: &str, rest: &str| format!("http://127.0.0.1:{port}/{key}/{rest}");
        let widgets = keys.lock().unwrap().widgets.clone();
        let get = |url: String| http.get(url).send();
        assert!(get(at(&widgets, "?show=menu")).await.unwrap().headers().contains_key("content-security-policy"));
        let sfw = get(at(&widgets, "state")).await.unwrap().text().await.unwrap();
        assert!(sfw.contains("Ears") && !sfw.contains("Lewd") && !sfw.contains("lewd"), "{sfw}");
        for not in ["edge", "counted", "belly", "prey", "0b0b"] {
            assert!(!sfw.contains(not), "{not}: {sfw}");
        }
        assert!(sfw.contains("0a0a"));
        let all = get(at(&widgets, "state?nsfw=1")).await.unwrap().text().await.unwrap();
        for has in ["Lewd look", "Lewd slice", "Lewd goal", "0b0b", "77"] {
            assert!(all.contains(has), "{has}: {all}");
        }
        let r = get(at(&widgets, &format!("sound/{id}"))).await.unwrap();
        assert_eq!((r.status().as_u16(), r.headers()["content-type"].to_str().unwrap()), (200, "audio/wav"));
        assert_eq!(r.bytes().await.unwrap(), &wav[..]);
        for no in ["0c".repeat(16), "0d".repeat(16), "..%2fstream.json".into()] {
            assert_eq!(get(at(&widgets, &format!("sound/{no}"))).await.unwrap().status(), 404, "{no}");
        }
        assert_eq!(get(at(&new_key(), &format!("sound/{id}"))).await.unwrap().status(), 404);
        tidy_sounds(dir.path(), &[Sound { id: "0c".repeat(16), name: String::new() }]);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);

        // Nobody else, and the widgets' address starts nothing.
        for (k, v) in [("host", "evil.example"), ("origin", "https://evil.example"), ("origin", "null")] {
            assert_eq!(http.get(at(&widgets, "state")).header(k, v).send().await.unwrap().status(), 404, "{k}");
        }
        let tip = "event?kind=tip&amount=5.00&currency=USD&name=Ash&id=7";
        for key in [widgets.as_str(), &new_key(), "x"] {
            assert_eq!(get(at(key, tip)).await.unwrap().status(), 404);
        }
        let inbox = new_key();
        keys.lock().unwrap().inbox = inbox.clone();
        assert_eq!(get(at(&inbox, "state")).await.unwrap().status(), 404);
        assert_eq!(http.get(at(&inbox, tip)).header("origin", "https://evil.example").send().await.unwrap().status(), 404);
        assert!(rx.try_recv().is_err());

        let mut got = || match rx.try_recv() {
            Ok(Event::Stream(e)) => (e.platform, e.kind, e.amount, e.text, e.who),
            other => panic!("{other:?}"),
        };
        assert_eq!(get(at(&inbox, tip)).await.unwrap().status(), 204);
        assert_eq!(got(), (Platform::Address, Kind::Tip, 5, String::new(), "Ash".into()));
        let post = |b: &'static str| http.post(at(&inbox, "event")).body(b).send();
        assert_eq!(post(r#"{"kind":"command","text":"!ears"}"#).await.unwrap().status(), 204);
        assert_eq!(got(), (Platform::Address, Kind::Command, 1, "!ears".into(), String::new()));
        for bad in ["", "[]", "{}", r#"{"kind":"unlock"}"#, r#"{"kind":"hand"}"#, r#"{"kind":"tip","amount":-5}"#, r#"{"kind":"tip","amount":"lots"}"#, r#"{"kind":"chat","text":"hello all"}"#] {
            assert_eq!(post(bad).await.unwrap().status(), 400, "{bad}");
        }
        assert!(rx.try_recv().is_err());
        task.abort();
    }
}
