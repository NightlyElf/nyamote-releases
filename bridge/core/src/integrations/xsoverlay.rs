//! XSOverlay notifications: asks and notices also pop up in VR. XSOverlay listens for a small JSON
//! message on a local UDP port.

use std::net::{SocketAddr, UdpSocket};

use nyamote_protocol::bridge::NoticeLevel;
use serde_json::json;

use crate::engine::UiEvent;

pub const ADDR: ([u8; 4], u16) = ([127, 0, 0, 1], 42069);

/// The notification for an event, or `None` for events not worth showing in VR.
pub fn notification(ev: &UiEvent) -> Option<Vec<u8>> {
    let (title, content, timeout) = match ev {
        UiEvent::Ask { name, panel, .. } => {
            (format!("{name} wants to join"), format!("Panel {panel}. Answer in the Nyamote window."), 8.0)
        }
        UiEvent::Came => ("Did they finish inside?".into(), "Answer in the Nyamote window. No answer doesn't count.".into(), 8.0),
        UiEvent::Notice { level: NoticeLevel::Info, .. } => return None,
        UiEvent::Notice { title, body, .. } => (title.clone(), body.clone(), 5.0),
    };
    let msg = json!({
        "messageType": 1,
        "index": 0,
        "timeout": timeout,
        "height": 175.0,
        "opacity": 1.0,
        "volume": 0.5,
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

    pub fn show(&self, ev: &UiEvent) {
        if let Some(bytes) = notification(ev) {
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
        let v: serde_json::Value = serde_json::from_slice(&notification(&ask).unwrap()).unwrap();
        assert_eq!(v["messageType"], 1);
        assert_eq!(v["title"], "Mo wants to join");
        assert_eq!(v["sourceApp"], "Nyamote");
        assert!(notification(&UiEvent::Came).is_some());
        let info = UiEvent::Notice { level: NoticeLevel::Info, title: "x".into(), body: "y".into() };
        assert!(notification(&info).is_none());
        let warn = UiEvent::Notice { level: NoticeLevel::Warn, title: "x".into(), body: "y".into() };
        assert!(notification(&warn).is_some());
    }

    #[test]
    fn sends_udp() {
        let rx = UdpSocket::bind("127.0.0.1:0").unwrap();
        let n = Notifier::to(rx.local_addr().unwrap()).unwrap();
        n.show(&UiEvent::Ask { viewer: 1, name: "Mo".into(), panel: "Main".into() });
        let mut buf = [0u8; 1024];
        rx.set_read_timeout(Some(std::time::Duration::from_secs(2))).unwrap();
        let (len, _) = rx.recv_from(&mut buf).unwrap();
        assert!(String::from_utf8_lossy(&buf[..len]).contains("Mo wants to join"));
    }
}
