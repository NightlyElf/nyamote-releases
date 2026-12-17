//! Heart rate from the wearer's Pulsoid account, over Pulsoid's real-time WebSocket (API v2).
//!
//! The wearer makes a token on pulsoid.net (Manual Token, scope `data:heart_rate:read`) and pastes it
//! in the window. It is sent only to Pulsoid, in the `Authorization` header, never in a URL or a log.

use std::time::Duration;

use futures_util::StreamExt;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::{HeaderValue, StatusCode};
use tokio_tungstenite::tungstenite::{Error as WsError, Message};

use super::Event;

pub const REAL_TIME_URL: &str = "wss://dev.pulsoid.net/api/v2/data/real_time";
/// Where the wearer makes a token.
pub const TOKEN_PAGE: &str = "https://pulsoid.net/ui/keys";
/// No reading for this long: the monitor is off (Pulsoid sends nothing then).
const STALE: Duration = Duration::from_secs(15);
const FIRST_RETRY: Duration = Duration::from_secs(5);
const MAX_RETRY: Duration = Duration::from_secs(120);

/// The bpm in one real-time message, if it carries one. Messages may carry other types too.
pub fn parse(text: &str) -> Option<u16> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    // v2: {"type":"heart_rate","heartRate":{"bpm":85}}; v1: {"data":{"heart_rate":85}}.
    let bpm = v.pointer("/heartRate/bpm").or_else(|| v.pointer("/data/heart_rate"))?.as_u64()?;
    u16::try_from(bpm).ok().filter(|b| (1..=300).contains(b))
}

enum Failure {
    /// The token was refused or the account cannot use the API: retrying will not help.
    Token(&'static str),
    Other(String),
}

/// Stays connected and sends [`Event::HeartRate`], until the receiver is dropped or the token is
/// refused. Retries with a growing pause when the connection drops.
pub async fn watch(token: String, tx: mpsc::UnboundedSender<Event>) {
    let mut wait = FIRST_RETRY;
    loop {
        let mut got_data = false;
        let result = session(&token, &tx, &mut got_data).await;
        if tx.send(Event::HeartRate(None)).is_err() {
            return;
        }
        match result {
            Ok(()) => return,
            Err(Failure::Token(why)) => {
                let _ = tx.send(Event::Problem { title: "Pulsoid refused the token".into(), body: why.into() });
                return;
            }
            Err(Failure::Other(e)) => tracing::debug!("Pulsoid: {e}"),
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

async fn session(token: &str, tx: &mpsc::UnboundedSender<Event>, got_data: &mut bool) -> Result<(), Failure> {
    let mut req = REAL_TIME_URL.into_client_request().map_err(|e| Failure::Other(e.to_string()))?;
    let auth = HeaderValue::from_str(&format!("Bearer {}", token.trim())).map_err(|_| Failure::Token("The token has characters a token cannot have."))?;
    req.headers_mut().insert("Authorization", auth);
    let connect = tokio::time::timeout(Duration::from_secs(15), tokio_tungstenite::connect_async(req));
    let (ws, _) = match connect.await {
        Err(_) => return Err(Failure::Other("timed out".into())),
        Ok(Err(WsError::Http(res))) => {
            return Err(match res.status() {
                StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Failure::Token("Make a new token on pulsoid.net and paste it again."),
                StatusCode::PAYMENT_REQUIRED => Failure::Token("Pulsoid tokens need a BRO plan or its trial."),
                StatusCode::BAD_REQUEST => Failure::Token("The token cannot read the heart rate. Make one with the data:heart_rate:read scope."),
                s => Failure::Other(format!("HTTP {s}")),
            })
        }
        Ok(Err(e)) => return Err(Failure::Other(e.to_string())),
        Ok(Ok(c)) => c,
    };
    let (_sink, mut stream) = ws.split();
    let mut live = false;
    loop {
        match tokio::time::timeout(STALE, stream.next()).await {
            Err(_) => {
                if std::mem::take(&mut live) && tx.send(Event::HeartRate(None)).is_err() {
                    return Ok(());
                }
                if tx.is_closed() {
                    return Ok(());
                }
            }
            Ok(None) | Ok(Some(Ok(Message::Close(_)))) => return Err(Failure::Other("closed by Pulsoid".into())),
            Ok(Some(Err(e))) => return Err(Failure::Other(e.to_string())),
            Ok(Some(Ok(Message::Text(text)))) => {
                if let Some(bpm) = parse(&text) {
                    *got_data = true;
                    live = true;
                    if tx.send(Event::HeartRate(Some(bpm))).is_err() {
                        return Ok(());
                    }
                }
            }
            Ok(Some(Ok(_))) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_both_message_shapes() {
        assert_eq!(parse(r#"{"type":"heart_rate","timestamp":"2026-10-17T12:00:00.123Z","heartRate":{"bpm":85}}"#), Some(85));
        assert_eq!(parse(r#"{"measured_at":1625310655000,"data":{"heart_rate":72}}"#), Some(72));
        assert_eq!(parse(r#"{"type":"battery_level","batteryLevel":{"percent":67}}"#), None);
        assert_eq!(parse(r#"{"heartRate":{"bpm":0}}"#), None);
        assert_eq!(parse("not json"), None);
    }
}
