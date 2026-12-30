//! XSOverlay notifications: asks and notices also pop up in VR. XSOverlay listens for a small JSON
//! message on a local UDP port.

use std::net::{SocketAddr, UdpSocket};

use nyamote_protocol::bridge::{LinkKind, NoticeLevel};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::engine::UiEvent;

/// What a notification is about. The wearer can switch each one off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Topic {
    Join,
    Visit,
    Pregnancy,
    Kicks,
    Speech,
    Sps,
    Shocks,
    Toys,
    Estim,
    Vest,
    Vore,
    Kinks,
    Locks,
    HeartRate,
    Music,
    Sleep,
    Leash,
    Counters,
}

impl Topic {
    /// The ones that come often start switched off.
    pub fn usual(self) -> bool {
        !matches!(self, Topic::Visit | Topic::Kicks | Topic::Music | Topic::Leash)
    }
}

pub const ADDR: ([u8; 4], u16) = ([127, 0, 0, 1], 42069);

/// The notification for an event, or `None` for events not worth showing in VR.
pub fn notification(ev: &UiEvent, on: impl Fn(Topic) -> bool) -> Option<Vec<u8>> {
    let mut volume = 0.5;
    let (title, content, timeout) = match ev {
        UiEvent::Ask { .. } if !on(Topic::Join) => return None,
        UiEvent::Meet { .. } if !on(Topic::Join) => return None,
        UiEvent::OpenPanel { .. } | UiEvent::Safeword => return None,
        UiEvent::Came if !on(Topic::Pregnancy) => return None,
        UiEvent::VoreAsk { .. } if !on(Topic::Vore) => return None,
        UiEvent::Vr { quiet, title, body } => {
            if *quiet {
                volume = 0.0;
            }
            (title.clone(), body.clone(), 5.0)
        }
        UiEvent::Ask { name, panel, .. } => {
            (format!("{name} wants to join"), format!("Panel {panel}. Answer in the Nyamote window."), 8.0)
        }
        UiEvent::Came => ("Did they finish inside?".into(), "Answer in the Nyamote window. No answer doesn't count.".into(), 8.0),
        UiEvent::VoreAsk { name, part } => (format!("{name} wants to be eaten"), format!("Into your {part}. Answer in the Nyamote window."), 8.0),
        UiEvent::Meet { name, about: kind } => {
            let who = name.as_deref().unwrap_or("Someone close");
            let title = match (kind, name) {
                (LinkKind::Panel, Some(_)) => format!("{who} wants your panel"),
                (LinkKind::Panel, None) => format!("{who} shares their panel"),
                (LinkKind::Partner, _) => format!("{who} wants to partner up"),
            };
            (title, "Press Yes in your avatar's menu, or answer in the Nyamote window.".into(), 8.0)
        }
        UiEvent::Notice { level: NoticeLevel::Info, .. } => return None,
        UiEvent::Notice { title, body, .. } => (title.clone(), body.clone(), 5.0),
    };
    let msg = json!({
        "messageType": 1,
        "index": 0,
        "timeout": timeout,
        "height": 175.0,
        "opacity": 1.0,
        "volume": volume,
        "audioPath": "default",
        "title": title,
        "content": content,
        "useBase64Icon": false,
        "icon": "default",
        "sourceApp": "Nyamote",
    });
    serde_json::to_vec(&msg).ok()
}

pub struct Notifier {
    sock: UdpSocket,
    to: SocketAddr,
}

impl Notifier {
    pub fn new() -> std::io::Result<Self> {
        Self::to(SocketAddr::from(ADDR))
    }

    pub fn to(to: SocketAddr) -> std::io::Result<Self> {
        let sock = UdpSocket::bind(("127.0.0.1", 0))?;
        sock.set_nonblocking(true)?;
        Ok(Self { sock, to })
    }

    pub fn show(&self, ev: &UiEvent, on: impl Fn(Topic) -> bool) {
        if let Some(bytes) = notification(ev, on) {
            // Nobody listening is fine: XSOverlay may not be running.
            let _ = self.sock.send_to(&bytes, self.to);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_and_warnings_only() {
        let ask = UiEvent::Ask { viewer: 1, name: "Mo".into(), panel: "Main".into() };
        let v: serde_json::Value = serde_json::from_slice(&notification(&ask, |_| true).unwrap()).unwrap();
        assert_eq!(v["messageType"], 1);
        assert_eq!(v["title"], "Mo wants to join");
        assert_eq!(v["sourceApp"], "Nyamote");
        assert!(notification(&ask, |t| t != Topic::Join).is_none());
        assert!(notification(&UiEvent::Came, |_| true).is_some() && notification(&UiEvent::Came, |t| t != Topic::Pregnancy).is_none());
        let quiet = UiEvent::Vr { quiet: true, title: "x".into(), body: "y".into() };
        let v: serde_json::Value = serde_json::from_slice(&notification(&quiet, |_| true).unwrap()).unwrap();
        assert_eq!(v["volume"], 0.0);
        let info = UiEvent::Notice { level: NoticeLevel::Info, title: "x".into(), body: "y".into() };
        assert!(notification(&info, |_| true).is_none());
        let warn = UiEvent::Notice { level: NoticeLevel::Warn, title: "x".into(), body: "y".into() };
        assert!(notification(&warn, |_| true).is_some());
    }

    #[test]
    fn sends_udp() {
        let rx = UdpSocket::bind("127.0.0.1:0").unwrap();
        let n = Notifier::to(rx.local_addr().unwrap()).unwrap();
        n.show(&UiEvent::Ask { viewer: 1, name: "Mo".into(), panel: "Main".into() }, |_| true);
        let mut buf = [0u8; 1024];
        rx.set_read_timeout(Some(std::time::Duration::from_secs(2))).unwrap();
        let (len, _) = rx.recv_from(&mut buf).unwrap();
        assert!(String::from_utf8_lossy(&buf[..len]).contains("Mo wants to join"));
    }
}
