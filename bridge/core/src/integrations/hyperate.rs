//! Heart rate from the wearer's HypeRate device, over HypeRate's WebSocket.
//!
//! HypeRate gives out API keys on request; the wearer pastes their own, and the ID their HypeRate app shows. The key goes
//! only to HypeRate. HypeRate takes it in the address, so the address is never logged.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value as Json};
use tokio::sync::mpsc;
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::http::StatusCode;
use tokio_tungstenite::tungstenite::{Error as WsError, Message};

use super::Event;

pub const SOCKET_URL: &str = "wss://app.hyperate.io/ws/";
/// Where the wearer asks for an API key.
pub const KEY_PAGE: &str = "https://hyperate.io/api";
/// HypeRate wants to hear from us this often.
const PING: Duration = Duration::from_secs(15);
/// No reading for this long: the monitor is off.
const STALE: Duration = Duration::from_secs(20);
const FIRST_RETRY: Duration = Duration::from_secs(5);
const MAX_RETRY: Duration = Duration::from_secs(120);

/// The device ID as the HypeRate app shows it; a pasted link to its page is fine too.
pub fn device_id(text: &str) -> Option<String> {
    let id = text.trim().trim_end_matches('/').rsplit('/').next()?;
    let ok = (2..=32).contains(&id.len()) && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    ok.then(|| id.to_owned())
}

fn escaped(key: &str) -> String {
    key.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

#[derive(Debug, PartialEq)]
enum Heard {
    Bpm(u16),
    /// HypeRate doesn't let us follow this device.
    Refused,
    Other,
}

fn parse(text: &str) -> Heard {
    let Ok(v) = serde_json::from_str::<Json>(text) else { return Heard::Other };
    match v["event"].as_str() {
        Some("hr_update") => {
            let bpm = v.pointer("/payload/hr").and_then(Json::as_u64).and_then(|b| u16::try_from(b).ok());
            bpm.filter(|b| (1..=300).contains(b)).map_or(Heard::Other, Heard::Bpm)
        }
        Some("phx_reply") if v["ref"] == "1" && v.pointer("/payload/status").is_some_and(|s| s == "error") => Heard::Refused,
        _ => Heard::Other,
    }
}

enum Failure {
    /// Trying again will not help.
    Refused(&'static str),
    Other(String),
}

/// Stays connected and sends [`Event::HeartRate`], until the receiver is dropped or HypeRate refuses. Retries with a
/// growing pause when the connection drops.
pub async fn watch(key: String, id: String, tx: mpsc::UnboundedSender<Event>) {
    let mut wait = FIRST_RETRY;
    loop {
        let mut got_data = false;
        let result = session(SOCKET_URL, &key, &id, &tx, &mut got_data).await;
        if tx.send(Event::HeartRate(None)).is_err() {
            return;
        }
        match result {
            Ok(()) => return,
            Err(Failure::Refused(why)) => {
                let _ = tx.send(Event::Problem { title: "HypeRate said no".into(), body: why.into() });
                return;
            }
            Err(Failure::Other(e)) => tracing::debug!("HypeRate: {e}"),
        }
        if got_data {
            wait = FIRST_RETRY;
        }
        tokio::time::sleep(wait).await;
        wait = (wait * 2).min(MAX_RETRY);
        if tx.is_closed() {
            return;
        }
    }
}

async fn session(base: &str, key: &str, id: &str, tx: &mpsc::UnboundedSender<Event>, got_data: &mut bool) -> Result<(), Failure> {
    let url = format!("{base}{id}?token={}", escaped(key));
    let connect = tokio::time::timeout(Duration::from_secs(15), tokio_tungstenite::connect_async(url));
    let ws = match connect.await {
        Err(_) => return Err(Failure::Other("timed out".into())),
        Ok(Err(WsError::Http(res))) => {
            return Err(match res.status() {
                StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Failure::Refused("Check the API key and the device ID."),
                s => Failure::Other(format!("HTTP {s}")),
            })
        }
        // Not the error itself: it may hold the address, and with it the key.
        Ok(Err(WsError::Url(_))) => return Err(Failure::Other("bad address".into())),
        Ok(Err(e)) => return Err(Failure::Other(e.to_string())),
        Ok(Ok((ws, _))) => ws,
    };
    let (mut sink, mut stream) = ws.split();
    let topic = format!("hr:{id}");
    let say = |event: &str, payload: Json, r: &str| Message::Text(json!({ "topic": topic, "event": event, "payload": payload, "ref": r }).to_string().into());
    let gone = |e: WsError| Failure::Other(e.to_string());
    sink.send(say("phx_join", json!({}), "1")).await.map_err(gone)?;
    let mut ping = tokio::time::interval_at(Instant::now() + PING, PING);
    let mut last: Option<Instant> = None;
    loop {
        let stale = last.unwrap_or_else(Instant::now) + STALE;
        tokio::select! {
            _ = ping.tick() => {
                if tx.is_closed() {
                    let _ = sink.send(say("phx_leave", json!({}), "2")).await;
                    return Ok(());
                }
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
                sink.send(Message::Text(json!({ "event": "ping", "payload": { "timestamp": now } }).to_string().into())).await.map_err(gone)?;
            }
            _ = tokio::time::sleep_until(stale), if last.is_some() => {
                last = None;
                if tx.send(Event::HeartRate(None)).is_err() {
                    return Ok(());
                }
            }
            msg = stream.next() => match msg {
                None | Some(Ok(Message::Close(_))) => return Err(Failure::Other("closed by HypeRate".into())),
                Some(Err(e)) => return Err(gone(e)),
                Some(Ok(Message::Text(text))) => match parse(&text) {
                    Heard::Bpm(bpm) => {
                        *got_data = true;
                        last = Some(Instant::now());
                        if tx.send(Event::HeartRate(Some(bpm))).is_err() {
                            return Ok(());
                        }
                    }
                    Heard::Refused => return Err(Failure::Refused("Check the device ID.")),
                    Heard::Other => {}
                },
                Some(Ok(_)) => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_messages_and_ids() {
        assert_eq!(parse(r#"{"topic":"hr:ab12","event":"hr_update","payload":{"hr":75},"ref":null}"#), Heard::Bpm(75));
        assert_eq!(parse(r#"{"event":"hr_update","payload":{"hr":0}}"#), Heard::Other);
        assert_eq!(parse(r#"{"event":"phx_reply","payload":{"status":"ok","response":{}},"ref":"1"}"#), Heard::Other);
        assert_eq!(parse(r#"{"event":"phx_reply","payload":{"status":"error","response":{}},"ref":"1"}"#), Heard::Refused);
        assert_eq!(parse("not json"), Heard::Other);
        assert_eq!(device_id(" 1a2B "), Some("1a2B".into()));
        assert_eq!(device_id("https://app.hyperate.io/internal-testing"), Some("internal-testing".into()));
        assert_eq!(device_id("a?token=x"), None);
        assert_eq!(device_id(""), None);
        assert_eq!(escaped("a+/ b="), "a%2B%2F%20b%3D");
    }

    /// Against a stand-in for HypeRate on this PC.
    #[tokio::test]
    async fn joins_and_hears_the_rate() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("ws://{}/ws/", l.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let (s, _) = l.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(s).await.unwrap();
            let join: Json = serde_json::from_str(ws.next().await.unwrap().unwrap().to_text().unwrap()).unwrap();
            assert_eq!((join["topic"].as_str(), join["event"].as_str()), (Some("hr:ab12"), Some("phx_join")));
            for m in [r#"{"topic":"hr:ab12","event":"phx_reply","payload":{"status":"ok"},"ref":"1"}"#, r#"{"topic":"hr:ab12","event":"hr_update","payload":{"hr":88},"ref":null}"#] {
                ws.send(Message::Text(m.to_string().into())).await.unwrap();
            }
            ws.close(None).await.unwrap();
        });
        let (tx, mut rx) = mpsc::unbounded_channel();
        let mut got = false;
        let end = session(&base, "key", "ab12", &tx, &mut got).await;
        server.await.unwrap();
        assert!(got && matches!(end, Err(Failure::Other(_))));
        assert!(matches!(rx.try_recv(), Ok(Event::HeartRate(Some(88)))));
    }
}
