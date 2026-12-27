//! The WebSocket to the Nyamote server: connect with the device token, pass messages both ways and
//! reconnect with backoff when it drops.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use nyamote_protocol::bridge::{BridgeMsg, MaintenanceNotice, ServerMsg, SuspendedNotice, SUSPENDED};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::{HeaderValue, StatusCode};
use tokio_tungstenite::tungstenite::{Error as WsError, Message};

use crate::pair::ws_url;

/// The server pings every 25 s; nothing for this long means the link is dead.
const SILENCE: Duration = Duration::from_secs(70);
const MIN_BACKOFF: Duration = Duration::from_secs(1);
const MAX_BACKOFF: Duration = Duration::from_secs(30);
const MAINT_RETRY: Duration = Duration::from_secs(10);
/// A suspended account looks this often whether it was lifted.
const SUSPENDED_RETRY: Duration = Duration::from_secs(60);

#[derive(Debug)]
pub enum LinkEvent {
    Connecting,
    /// Up; send on this until the matching `Disconnected`.
    Connected(mpsc::UnboundedSender<BridgeMsg>),
    Msg(ServerMsg),
    Disconnected { error: String },
    /// The server is under maintenance; the link keeps trying.
    Maintenance(MaintenanceNotice),
    /// The account is suspended; the link keeps trying, slowly.
    Suspended(SuspendedNotice),
    /// The token was refused (the device was removed). The link stops trying.
    Rejected,
}

/// Run the link until the receiver of `events` is gone or the token is refused.
pub async fn run(server: String, token: String, events: mpsc::UnboundedSender<LinkEvent>) {
    let url = ws_url(&server);
    let mut backoff = MIN_BACKOFF;
    loop {
        if events.send(LinkEvent::Connecting).is_err() {
            return;
        }
        let mut was_up = false;
        let result = session(&url, &token, &events, &mut was_up).await;
        if was_up {
            backoff = MIN_BACKOFF;
        }
        match result {
            Ok(()) => {}
            Err(Failure::Rejected) => {
                let _ = events.send(LinkEvent::Rejected);
                return;
            }
            Err(Failure::Maintenance(note)) => {
                tracing::info!("server link: under maintenance");
                if events.send(LinkEvent::Maintenance(note)).is_err() {
                    return;
                }
                // Check about every 20 s until it is back.
                backoff = MAINT_RETRY;
            }
            Err(Failure::Suspended(note)) => {
                tracing::info!("server link: the account is suspended");
                if events.send(LinkEvent::Suspended(note)).is_err() {
                    return;
                }
                tokio::time::sleep(SUSPENDED_RETRY + Duration::from_millis(rand::random::<u64>() % 5000)).await;
                backoff = MIN_BACKOFF;
                continue;
            }
            Err(Failure::Other(e)) => {
                tracing::info!("server link: {e}");
                if events.send(LinkEvent::Disconnected { error: e }).is_err() {
                    return;
                }
            }
        }
        // Jitter so that many bridges do not come back at the same moment after a server restart.
        let wait = backoff + Duration::from_millis(rand::random::<u64>() % 500);
        tokio::time::sleep(wait).await;
        backoff = (backoff * 2).min(MAX_BACKOFF);
    }
}

enum Failure {
    Rejected,
    Maintenance(MaintenanceNotice),
    Suspended(SuspendedNotice),
    Other(String),
}

/// A 403 that says the account is suspended. Any other 403 (a proxy's, say) is an ordinary failure.
fn suspended_notice(body: Option<&[u8]>) -> Option<SuspendedNotice> {
    body.and_then(|b| serde_json::from_slice::<SuspendedNotice>(b).ok()).filter(|n| n.error == SUSPENDED)
}

/// The notice in a 503's body; older servers send plain text, which gives an empty notice.
fn maintenance_notice(body: Option<&[u8]>) -> MaintenanceNotice {
    body.and_then(|b| serde_json::from_slice(b).ok()).unwrap_or_default()
}

/// One connection. `Ok` means it was up and then closed.
async fn session(
    url: &str,
    token: &str,
    events: &mpsc::UnboundedSender<LinkEvent>,
    was_up: &mut bool,
) -> Result<(), Failure> {
    let mut req = url.into_client_request().map_err(|e| Failure::Other(e.to_string()))?;
    let auth = HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| Failure::Rejected)?;
    req.headers_mut().insert("Authorization", auth);
    let connect = tokio::time::timeout(Duration::from_secs(15), tokio_tungstenite::connect_async(req));
    let (ws, _) = match connect.await {
        Err(_) => return Err(Failure::Other("timed out".into())),
        Ok(Err(WsError::Http(res))) if res.status() == StatusCode::UNAUTHORIZED => return Err(Failure::Rejected),
        Ok(Err(WsError::Http(res))) if res.status() == StatusCode::SERVICE_UNAVAILABLE => {
            return Err(Failure::Maintenance(maintenance_notice(res.body().as_deref())))
        }
        Ok(Err(WsError::Http(res))) if res.status() == StatusCode::FORBIDDEN => {
            return Err(suspended_notice(res.body().as_deref()).map_or_else(|| Failure::Other("refused (403)".into()), Failure::Suspended))
        }
        Ok(Err(e)) => return Err(Failure::Other(e.to_string())),
        Ok(Ok(c)) => c,
    };
    *was_up = true;
    let (mut sink, mut stream) = ws.split();
    let (tx, mut rx) = mpsc::unbounded_channel::<BridgeMsg>();
    if events.send(LinkEvent::Connected(tx)).is_err() {
        return Ok(());
    }
    let result = loop {
        tokio::select! {
            out = rx.recv() => {
                let Some(msg) = out else { break Ok(()) };
                let text = serde_json::to_string(&msg).expect("bridge messages serialise");
                if let Err(e) = sink.send(Message::text(text)).await {
                    break Err(Failure::Other(e.to_string()));
                }
            }
            frame = tokio::time::timeout(SILENCE, stream.next()) => {
                match frame {
                    Err(_) => break Err(Failure::Other("the server went quiet".into())),
                    Ok(None) => break Err(Failure::Other("closed by the server".into())),
                    Ok(Some(Err(e))) => break Err(Failure::Other(e.to_string())),
                    Ok(Some(Ok(Message::Text(text)))) => match serde_json::from_str::<ServerMsg>(&text) {
                        Ok(msg) => {
                            if events.send(LinkEvent::Msg(msg)).is_err() {
                                break Ok(());
                            }
                        }
                        // A newer server may send messages this version does not know.
                        Err(e) => tracing::debug!("unknown server message: {e}"),
                    },
                    Ok(Some(Ok(Message::Close(_)))) => break Err(Failure::Other("closed by the server".into())),
                    Ok(Some(Ok(_))) => {}
                }
            }
        }
    };
    let _ = sink.close().await;
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_own_403_is_a_suspension() {
        let n = suspended_notice(Some(br#"{"error":"suspended","reason":"Spam","since":5}"#)).unwrap();
        assert_eq!((n.reason.as_deref(), n.since), (Some("Spam"), Some(5)));
        for body in [Some(&b"{}"[..]), Some(b"<html>Forbidden</html>"), Some(br#"{"error":"forbidden"}"#), None] {
            assert!(suspended_notice(body).is_none());
        }
    }

    #[test]
    fn reads_the_maintenance_notice() {
        let n = maintenance_notice(Some(br#"{"reason":"manual","message":"New disks","since":5,"until":99}"#));
        assert_eq!(n.message.as_deref(), Some("New disks"));
        assert_eq!(n.until, Some(99));
        // Plain text from an older server, or no body.
        assert_eq!(maintenance_notice(Some(b"Nyamote is under maintenance.")), MaintenanceNotice::default());
        assert_eq!(maintenance_notice(None), MaintenanceNotice::default());
    }
}
