//! A small page for the wrist: start and stop sharing, presets, and who may come in.
//!
//! Overlay apps such as XSOverlay can pin a browser window to a hand, but take no buttons from other apps. So the bridge
//! serves its own page, on this PC only. The address holds a secret, and only that address answers. The page can do these
//! three things and nothing else: no toys, no shockers, no settings.

use std::sync::{Arc, Mutex};

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value as Json_};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;

use crate::engine::{Link, Status, Vrc};
use crate::Command;

/// Always the same, so a window the wearer pinned still works tomorrow.
pub const PORT: u16 = 47619;
const PAGE: &str = include_str!("wrist.html");

/// A new secret for the address.
pub fn new_key() -> String {
    (0..4).map(|_| format!("{:08x}", rand::random::<u32>())).collect()
}

pub fn address(key: &str) -> String {
    format!("http://127.0.0.1:{PORT}/{key}/")
}

/// The secret in the address. It can change while the page is up.
pub type Key = Arc<Mutex<String>>;

struct Page {
    key: Key,
    port: u16,
    /// Weak: the page must not keep the bridge running.
    cmd: mpsc::WeakUnboundedSender<Command>,
    status: watch::Receiver<Status>,
}

impl Page {
    /// Only someone who has the address, and only under the address itself: a website that points its own name at this PC
    /// gets nothing.
    fn open(&self, key: &str, headers: &HeaderMap) -> Result<(), StatusCode> {
        if let_in(&self.key.lock().unwrap(), key, self.port, headers) { Ok(()) } else { Err(StatusCode::NOT_FOUND) }
    }
}

pub(crate) fn let_in(mine: &str, key: &str, port: u16, headers: &HeaderMap) -> bool {
    let is = |h: header::HeaderName| headers.get(h).map(|v| v.to_str().unwrap_or("?"));
    let host = format!("127.0.0.1:{port}");
    let same = key.len() == mine.len() && key.bytes().zip(mine.bytes()).fold(0, |d, (a, b)| d | (a ^ b)) == 0;
    let from = is(header::ORIGIN).is_none_or(|o| o == format!("http://{host}"));
    same && !key.is_empty() && from && is(header::HOST) == Some(&host)
}

#[derive(Debug, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
enum Do {
    Share { on: bool },
    Look { id: i64 },
    Answer { viewer: u64, yes: bool },
}

fn view(s: &Status) -> Json_ {
    // While the wearer streams, names stay off everything that may be seen.
    let hide = s.integrations.streaming;
    json!({
        "online": s.link == Link::Connected,
        "vrchat": s.vrchat != Vrc::NotFound,
        "sharing": s.sharing,
        "safe": s.safe_mode,
        "watching": s.viewers.len(),
        "asks": s.asks.iter().map(|a| json!({ "viewer": a.viewer.to_string(), "name": if hide { "Someone" } else { &a.name }, "panel": a.panel })).collect::<Vec<_>>(),
        "looks": s.looks.iter().map(|l| json!({ "id": l.id, "name": l.name })).collect::<Vec<_>>(),
    })
}

pub(crate) fn safe(mut r: Response) -> Response {
    let h = r.headers_mut();
    let set = [
        (header::CONTENT_SECURITY_POLICY, "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; connect-src 'self'; media-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::CACHE_CONTROL, "no-store"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ];
    for (k, v) in set {
        h.insert(k, HeaderValue::from_static(v));
    }
    r
}

async fn page(State(p): State<Arc<Page>>, Path(key): Path<String>, headers: HeaderMap) -> Response {
    safe(match p.open(&key, &headers) {
        Ok(()) => axum::response::Html(PAGE).into_response(),
        Err(e) => e.into_response(),
    })
}

async fn state(State(p): State<Arc<Page>>, Path(key): Path<String>, headers: HeaderMap) -> Response {
    safe(match p.open(&key, &headers) {
        Ok(()) => Json(view(&p.status.borrow())).into_response(),
        Err(e) => e.into_response(),
    })
}

/// The body must say it is JSON, which no other website's page can send here without asking first.
async fn act(State(p): State<Arc<Page>>, Path(key): Path<String>, headers: HeaderMap, body: Result<Json<Do>, JsonRejection>) -> Response {
    if let Err(e) = p.open(&key, &headers) {
        return safe(e.into_response());
    }
    let Ok(Json(what)) = body else { return safe(StatusCode::BAD_REQUEST.into_response()) };
    let cmd = {
        let s = p.status.borrow();
        match what {
            Do::Share { on } => Some(Command::SetSharing(on)),
            Do::Look { id } => s.looks.iter().any(|l| l.id == id).then_some(Command::UseLook(id)),
            Do::Answer { viewer, yes } => s.asks.iter().any(|a| a.viewer == viewer).then_some(Command::AnswerAsk { viewer, admit: yes, always: false }),
        }
    };
    let done = match (cmd, p.cmd.upgrade()) {
        (Some(c), Some(tx)) => tx.send(c).is_ok(),
        _ => false,
    };
    safe(if done { StatusCode::NO_CONTENT } else { StatusCode::GONE }.into_response())
}

/// Serve the page until the task is stopped. An error when another program uses the port.
pub fn serve(port: u16, key: Key, cmd: mpsc::WeakUnboundedSender<Command>, status: watch::Receiver<Status>) -> std::io::Result<(u16, JoinHandle<()>)> {
    let l = std::net::TcpListener::bind(("127.0.0.1", port))?;
    l.set_nonblocking(true)?;
    let port = l.local_addr()?.port();
    let l = tokio::net::TcpListener::from_std(l)?;
    let app = Router::new()
        .route("/{key}/", get(page))
        .route("/{key}/state", get(state))
        .route("/{key}/do", post(act))
        .with_state(Arc::new(Page { key, port, cmd, status }));
    let task = tokio::spawn(async move {
        if let Err(e) = axum::serve(l, app).await {
            tracing::warn!("wrist page stopped: {e}");
        }
    });
    Ok((port, task))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::AskInfo;
    use nyamote_protocol::bridge::LookInfo;

    #[tokio::test]
    async fn only_its_own_address_and_only_three_things() {
        let look = LookInfo { id: 7, name: "Cosy".into(), panel: "Main".into() };
        let mut status = Status { sharing: true, looks: vec![look], asks: vec![AskInfo { viewer: 3, name: "Ash".into(), panel: "Main".into() }], ..Status::default() };
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (st, seen) = watch::channel(status.clone());
        let key = new_key();
        assert_eq!(key.len(), 32);
        let shared = Arc::new(Mutex::new(key.clone()));
        let (port, task) = serve(0, shared.clone(), tx.downgrade(), seen).unwrap();
        let base = format!("http://127.0.0.1:{port}/{key}");
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let act = |body: Json_| http.post(format!("{base}/do")).json(&body).send();

        let r = http.get(format!("{base}/")).send().await.unwrap();
        assert!(r.status().is_success() && r.headers().contains_key("content-security-policy"));
        let v: Json_ = http.get(format!("{base}/state")).send().await.unwrap().json().await.unwrap();
        assert_eq!((&v["asks"][0]["name"], &v["looks"][0]["name"], &v["sharing"]), (&json!("Ash"), &json!("Cosy"), &json!(true)));

        assert_eq!(act(json!({ "do": "share", "on": false })).await.unwrap().status(), 204);
        assert!(matches!(rx.try_recv(), Ok(Command::SetSharing(false))));
        assert_eq!(act(json!({ "do": "look", "id": 7 })).await.unwrap().status(), 204);
        assert!(matches!(rx.try_recv(), Ok(Command::UseLook(7))));
        assert_eq!(act(json!({ "do": "answer", "viewer": 3, "yes": true })).await.unwrap().status(), 204);
        assert!(matches!(rx.try_recv(), Ok(Command::AnswerAsk { viewer: 3, admit: true, always: false })));

        // What isn't there, what it can't do, and who isn't let in.
        assert_eq!(act(json!({ "do": "look", "id": 8 })).await.unwrap().status(), 410);
        assert_eq!(act(json!({ "do": "answer", "viewer": 4, "yes": true })).await.unwrap().status(), 410);
        assert_eq!(act(json!({ "do": "safe", "on": false })).await.unwrap().status(), 400);
        let plain = http.post(format!("{base}/do")).body(r#"{"do":"share","on":true}"#).send().await.unwrap();
        assert_eq!(plain.status(), 400, "another page's form");
        for (k, v) in [("host", "evil.example"), ("origin", "https://evil.example"), ("origin", "null")] {
            assert_eq!(http.get(format!("{base}/state")).header(k, v).send().await.unwrap().status(), 404, "{k} {v}");
        }
        assert_eq!(http.get(format!("http://127.0.0.1:{port}/{}/state", new_key())).send().await.unwrap().status(), 404);
        assert!(rx.try_recv().is_err());

        status.integrations.streaming = true;
        st.send_replace(status);
        let v: Json_ = http.get(format!("{base}/state")).send().await.unwrap().json().await.unwrap();
        assert_eq!(v["asks"][0]["name"], "Someone", "no names while streaming");
        *shared.lock().unwrap() = new_key();
        assert_eq!(http.get(format!("{base}/state")).send().await.unwrap().status(), 404, "the old address is dead");
        task.abort();
    }
}
