//! Fakes for the tests of this folder.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};
use tokio_tungstenite::tungstenite::Message;

use super::{Event, LinkState, StreamEvent, Teller};

/// A website. Returns its address.
pub async fn serve(app: axum::Router) -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, app).await });
    at
}

/// A socket that says these things and stays open. Returns its address and what it hears.
pub async fn socket(says: Vec<String>) -> (String, mpsc::UnboundedReceiver<String>) {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = format!("ws://{}/", l.local_addr().unwrap());
    let (tx, rx) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        while let Ok((s, _)) = l.accept().await {
            #[allow(clippy::result_large_err)]
            let same = |q: &Request, mut r: Response| {
                if let Some(p) = q.headers().get("Sec-WebSocket-Protocol") {
                    r.headers_mut().insert("Sec-WebSocket-Protocol", p.clone());
                }
                Ok(r)
            };
            let mut ws = tokio_tungstenite::accept_hdr_async(s, same).await.unwrap();
            for m in &says {
                ws.send(Message::Text(m.clone().into())).await.unwrap();
            }
            while let Some(Ok(m)) = ws.next().await {
                if let Message::Text(t) = m {
                    let _ = tx.send(t.to_string());
                }
            }
        }
    });
    (at, rx)
}

pub fn teller(service: &'static str) -> (Teller, mpsc::UnboundedReceiver<Event>) {
    let (tx, rx) = mpsc::unbounded_channel();
    (Teller { service, tx }, rx)
}

async fn next(rx: &mut mpsc::UnboundedReceiver<Event>) -> Event {
    tokio::time::timeout(Duration::from_secs(10), rx.recv()).await.expect("nothing came").expect("closed")
}

pub async fn state(rx: &mut mpsc::UnboundedReceiver<Event>) -> LinkState {
    match next(rx).await {
        Event::StreamLink { state: Some(s), .. } => s,
        other => panic!("{other:?}"),
    }
}

pub async fn event(rx: &mut mpsc::UnboundedReceiver<Event>) -> StreamEvent {
    match next(rx).await {
        Event::Stream(e) => e,
        other => panic!("{other:?}"),
    }
}
