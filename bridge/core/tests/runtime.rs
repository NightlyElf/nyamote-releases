//! The whole runtime against a fake server (WebSocket) and a fake VRChat (OSCQuery + OSC).

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use nyamote_bridge::engine::{Link, Vrc};
use nyamote_bridge::{start, Command, Options, Status};
use nyamote_protocol::bridge::{BridgeMsg, ServerMsg, StopReason};
use nyamote_protocol::oscquery::build_tree;
use nyamote_protocol::Value;
use rosc::{OscMessage, OscPacket, OscType};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::StatusCode;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::WebSocketStream;

const AV1: &str = "avtr_3e1f0c2a-7b31-4d6e-9a0b-1234567890ab";
const AV2: &str = "avtr_9b0c1d2e-3f40-4a5b-8c6d-7e8f90a1b2c3";
const TOKEN: &str = "good-token";
const WAIT: Duration = Duration::from_secs(10);

/// The fake VRChat's OSCQuery tree; the test swaps it on avatar change.
type Tree = Arc<Mutex<serde_json::Value>>;

async fn fake_vrchat() -> (UdpSocket, SocketAddr, Tree) {
    let osc = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let tree: Tree = Arc::new(Mutex::new(build_tree(
        AV1,
        &[("Hat".into(), Value::Bool(false)), ("Tail".into(), Value::Float(0.2)), ("FT/v2/JawOpen".into(), Value::Float(0.0))],
    )));
    let t = tree.clone();
    let app = axum::Router::new().route(
        "/avatar",
        axum::routing::get(move || {
            let t = t.clone();
            async move { axum::Json(t.lock().unwrap().clone()) }
        }),
    );
    let http = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let query = http.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(http, app).await });
    (osc, query, tree)
}

async fn accept(listener: &TcpListener) -> Result<WebSocketStream<TcpStream>, ()> {
    let (tcp, _) = tokio::time::timeout(WAIT, listener.accept()).await.expect("bridge connects").unwrap();
    let check = |req: &Request, res: Response| -> Result<Response, ErrorResponse> {
        let ok = req.headers().get("authorization").and_then(|v| v.to_str().ok()) == Some(&format!("Bearer {TOKEN}"));
        if ok {
            Ok(res)
        } else {
            let mut e = ErrorResponse::new(None);
            *e.status_mut() = StatusCode::UNAUTHORIZED;
            Err(e)
        }
    };
    tokio_tungstenite::accept_hdr_async(tcp, check).await.map_err(|_| ())
}

async fn send(ws: &mut WebSocketStream<TcpStream>, msg: ServerMsg) {
    ws.send(Message::text(serde_json::to_string(&msg).unwrap())).await.unwrap();
}

/// The next bridge message that `pick` accepts; others are skipped.
async fn expect<T>(ws: &mut WebSocketStream<TcpStream>, mut pick: impl FnMut(BridgeMsg) -> Option<T>) -> T {
    tokio::time::timeout(WAIT, async {
        loop {
            match ws.next().await.expect("socket open").unwrap() {
                Message::Text(t) => {
                    if let Some(v) = pick(serde_json::from_str(&t).unwrap()) {
                        return v;
                    }
                }
                _ => continue,
            }
        }
    })
    .await
    .expect("expected message")
}

async fn osc_to(sock: &UdpSocket, to: SocketAddr, addr: &str, arg: OscType) {
    let buf = rosc::encoder::encode(&OscPacket::Message(OscMessage { addr: addr.into(), args: vec![arg] })).unwrap();
    sock.send_to(&buf, to).await.unwrap();
}

async fn osc_from(sock: &UdpSocket) -> OscMessage {
    let mut buf = vec![0; 4096];
    let (n, _) = tokio::time::timeout(WAIT, sock.recv_from(&mut buf)).await.expect("OSC arrives").unwrap();
    match rosc::decoder::decode_udp(&buf[..n]).unwrap().1 {
        OscPacket::Message(m) => m,
        p => panic!("{p:?}"),
    }
}

async fn wait_status(rx: &mut tokio::sync::watch::Receiver<Status>, what: &str, f: impl Fn(&Status) -> bool) {
    tokio::time::timeout(WAIT, rx.wait_for(|s| f(s))).await.unwrap_or_else(|_| panic!("status: {what}")).unwrap();
}

#[tokio::test]
async fn bridge_end_to_end() {
    let (vrc, query, tree) = fake_vrchat().await;
    let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", server.local_addr().unwrap());

    let handle = start(Options {
        server_url: Some(url.clone()),
        token: Some(TOKEN.into()),
        vrchat_osc: vrc.local_addr().unwrap(),
        advertise: false,
        discover: false,
        vrchat_query: Some(query),
        osc_dir: None,
        vrchat_log_dir: None,
        ..Options::default()
    })
    .await
    .unwrap();
    let bridge_osc: SocketAddr = ([127, 0, 0, 1], handle.ports.osc_in).into();
    let mut status = handle.watch_status();

    // Connect: hello, then the snapshot after config, without blocked parameters.
    let mut ws = accept(&server).await.unwrap();
    expect(&mut ws, |m| matches!(m, BridgeMsg::Hello { protocol: 1, .. }).then_some(())).await;
    send(&mut ws, ServerMsg::Welcome { user: "wearer".into(), device: "Desk".into(), latest: None }).await;
    send(&mut ws, ServerMsg::Config { blocklist: vec![], safety_names: vec![] }).await;
    let params = expect(&mut ws, |m| match m {
        BridgeMsg::Avatar { id, params, .. } if id == AV1 => Some(params),
        _ => None,
    })
    .await;
    let names: Vec<_> = params.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["Hat", "Tail"]);
    wait_status(&mut status, "connected with VRChat", |s| {
        s.link == Link::Connected && matches!(s.vrchat, Vrc::OscQuery { .. }) && s.user.as_deref() == Some("wearer")
    })
    .await;

    // Viewer change → VRChat.
    send(&mut ws, ServerMsg::Set { name: "Hat".into(), value: Value::Bool(true) }).await;
    let m = osc_from(&vrc).await;
    assert_eq!((m.addr.as_str(), &m.args[..]), ("/avatar/parameters/Hat", &[OscType::Bool(true)][..]));

    // VRChat change → server, coalesced.
    osc_to(&vrc, bridge_osc, "/avatar/parameters/Tail", OscType::Float(0.5)).await;
    osc_to(&vrc, bridge_osc, "/avatar/parameters/Tail", OscType::Float(0.7)).await;
    osc_to(&vrc, bridge_osc, "/avatar/parameters/FT/v2/JawOpen", OscType::Float(0.9)).await;
    // (The safety locks' values come first, after the config.)
    let changes = expect(&mut ws, |m| match m {
        BridgeMsg::Params { changes } if changes.contains_key("Tail") => Some(changes),
        _ => None,
    })
    .await;
    assert_eq!(changes.get("Tail"), Some(&Value::Float(0.7)));
    assert!(!changes.contains_key("FT/v2/JawOpen"));

    // Avatar change → refetch → new snapshot.
    *tree.lock().unwrap() = build_tree(AV2, &[("Hoodie".into(), Value::Bool(true))]);
    osc_to(&vrc, bridge_osc, "/avatar/change", OscType::String(AV2.into())).await;
    let params = expect(&mut ws, |m| match m {
        BridgeMsg::Avatar { id, params, .. } if id == AV2 => Some(params),
        _ => None,
    })
    .await;
    assert_eq!(params[0].name, "Hoodie");

    // Stop sharing: the server hears it and further sets are refused.
    handle.send(Command::SetSharing(false));
    expect(&mut ws, |m| {
        (m == BridgeMsg::Sharing { on: false, reason: Some(StopReason::Wearer) }).then_some(())
    })
    .await;
    send(&mut ws, ServerMsg::Set { name: "Hoodie".into(), value: Value::Bool(false) }).await;
    send(&mut ws, ServerMsg::Ping { n: 9 }).await;
    expect(&mut ws, |m| (m == BridgeMsg::Pong { n: 9 }).then_some(())).await;
    let mut buf = [0; 512];
    assert!(tokio::time::timeout(Duration::from_millis(300), vrc.recv_from(&mut buf)).await.is_err(), "no OSC while stopped");

    // The server drops: the bridge reconnects and tells it again that sharing is off.
    drop(ws);
    wait_status(&mut status, "reconnecting", |s| s.link == Link::Connecting).await;
    let mut ws = accept(&server).await.unwrap();
    expect(&mut ws, |m| matches!(m, BridgeMsg::Hello { .. }).then_some(())).await;
    expect(&mut ws, |m| (m == BridgeMsg::Sharing { on: false, reason: Some(StopReason::Wearer) }).then_some(())).await;
    wait_status(&mut status, "reconnected", |s| s.link == Link::Connected).await;

    // Quitting stops sharing with the app-closing reason.
    handle.send(Command::SetSharing(true));
    expect(&mut ws, |m| (m == BridgeMsg::Sharing { on: true, reason: None }).then_some(())).await;
    let quit = handle.clone();
    tokio::spawn(async move { quit.shutdown().await });
    expect(&mut ws, |m| (m == BridgeMsg::Sharing { on: false, reason: Some(StopReason::AppClosing) }).then_some(())).await;
}

/// A stream action changes the avatar in the game, and it changes back.
#[tokio::test]
async fn a_stream_action_comes_and_goes() {
    use nyamote_bridge::engine::stream::StreamCmd;
    use nyamote_bridge::stream::{Does, StreamAction};
    let (vrc, query, _tree) = fake_vrchat().await;
    let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut opts = Options {
        server_url: Some(format!("http://{}", server.local_addr().unwrap())),
        token: Some(TOKEN.into()),
        vrchat_osc: vrc.local_addr().unwrap(),
        advertise: false,
        discover: false,
        vrchat_query: Some(query),
        osc_dir: None,
        vrchat_log_dir: None,
        ..Options::default()
    };
    opts.integrations.streaming.enabled = true;
    opts.integrations.streaming.actions = vec![StreamAction { id: 1, does: Does::Control { param: "Hat".into(), value: 1.0, secs: 1 }, ..StreamAction::default() }];
    let handle = start(opts).await.unwrap();
    let mut status = handle.watch_status();
    let mut ws = accept(&server).await.unwrap();
    send(&mut ws, ServerMsg::Welcome { user: "wearer".into(), device: "Desk".into(), latest: None }).await;
    send(&mut ws, ServerMsg::Config { blocklist: vec![], safety_names: vec![] }).await;
    wait_status(&mut status, "ready", |s| s.link == Link::Connected && s.avatar_id.as_deref() == Some(AV1)).await;
    handle.send(Command::SetSharing(true));
    wait_status(&mut status, "sharing", |s| s.sharing).await;
    handle.send(Command::Stream(StreamCmd::Run { id: 1 }));
    for on in [true, false] {
        let m = osc_from(&vrc).await;
        assert_eq!((m.addr.as_str(), &m.args[..]), ("/avatar/parameters/Hat", &[OscType::Bool(on)][..]));
    }
    wait_status(&mut status, "done", |s| s.integrations.show.now.is_none()).await;
    let at = handle.stream_addresses(false).await.unwrap();
    let new = handle.stream_addresses(true).await.unwrap();
    assert!(at.widgets != new.widgets && at.inbox != new.inbox && at.inbox != at.widgets);
}

/// A foot walks up in the game and stands on the wearer: the panel sees it until it lifts. A stream action makes them taller.
#[tokio::test]
async fn a_foot_comes_down_and_a_stream_makes_them_grow() {
    use nyamote_bridge::engine::stream::StreamCmd;
    use nyamote_bridge::integrations::{Stage, StageBy, StageDoes};
    use nyamote_bridge::stream::{Does, StreamAction};
    let (vrc, query, tree) = fake_vrchat().await;
    let sensors = [("Near", Value::Float(0.0)), ("On", Value::Bool(false)), ("Giant", Value::Bool(false))].map(|(n, v)| (format!("Nyamote/Feet/{n}"), v));
    *tree.lock().unwrap() = build_tree(AV1, &[&sensors[..], &[("Nyamote/Feet/TickleL".into(), Value::Float(0.0)), ("Wings".into(), Value::Bool(false)), ("Laugh".into(), Value::Bool(false))]].concat());
    let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut opts = Options {
        server_url: Some(format!("http://{}", server.local_addr().unwrap())),
        token: Some(TOKEN.into()),
        vrchat_osc: vrc.local_addr().unwrap(),
        advertise: false,
        discover: false,
        vrchat_query: Some(query),
        osc_dir: None,
        vrchat_log_dir: None,
        ..Options::default()
    };
    let k = &mut opts.integrations.adult.kink;
    (k.enabled, k.steps.on, k.steps.bigger, k.steps.show) = (true, true, false, true);
    (k.feet.on, k.feet.laugh.param) = (true, "Laugh".into());
    opts.integrations.height.enabled = true;
    opts.integrations.height.stages = [(AV1.to_owned(), vec![Stage { by: StageBy::Height, from: 1.7, up: true, does: StageDoes::Set { param: "Wings".into(), value: 1.0 } }])].into();
    opts.integrations.streaming.enabled = true;
    opts.integrations.streaming.actions = vec![StreamAction { id: 1, does: Does::Grow { smaller: false, steps: 1, per: 0 }, ..StreamAction::default() }];
    let handle = start(opts).await.unwrap();
    let osc_in: SocketAddr = ([127, 0, 0, 1], handle.ports.osc_in).into();
    let mut status = handle.watch_status();
    let mut ws = accept(&server).await.unwrap();
    send(&mut ws, ServerMsg::Welcome { user: "wearer".into(), device: "Desk".into(), latest: None }).await;
    send(&mut ws, ServerMsg::Config { blocklist: vec![], safety_names: vec![] }).await;
    wait_status(&mut status, "ready", |s| s.link == Link::Connected && s.integrations.kink.feet.found).await;
    handle.send(Command::SetSharing(true));
    wait_status(&mut status, "sharing", |s| s.sharing).await;

    let game = |name: &str, v: OscType| (format!("/avatar/parameters/{name}"), v);
    for near in [0.2, 0.35, 0.5, 0.65, 0.8, 0.9] {
        let (a, v) = game("Nyamote/Feet/Near", OscType::Float(near));
        osc_to(&vrc, osc_in, &a, v).await;
        tokio::time::sleep(Duration::from_millis(60)).await;
    }
    let (on, down) = game("Nyamote/Feet/On", OscType::Bool(true));
    osc_to(&vrc, osc_in, &on, down).await;
    let feet = |m: BridgeMsg| match m {
        BridgeMsg::Kinks { status: Some(s) } => s.feet,
        _ => None,
    };
    expect(&mut ws, |m| feet(m).filter(|f| f.stomped == 1 && f.trapped)).await;
    osc_to(&vrc, osc_in, &on, OscType::Bool(false)).await;
    expect(&mut ws, |m| feet(m).filter(|f| f.stomped == 1 && !f.trapped)).await;

    let (a, v) = game("EyeHeightAsMeters", OscType::Float(1.6));
    osc_to(&vrc, osc_in, &a, v).await;
    wait_status(&mut status, "height", |s| s.integrations.height.meters.is_some()).await;
    handle.send(Command::Stream(StreamCmd::Run { id: 1 }));
    let m = osc_from(&vrc).await;
    assert_eq!(m.addr, "/avatar/eyeheight");
    assert!(matches!(m.args[..], [OscType::Float(h)] if h > 1.6 && h < 2.0), "{m:?}");

    // That is past their stage, and back below it the wings go again.
    for (tall, wings) in [(1.8, true), (1.5, false)] {
        osc_to(&vrc, osc_in, "/avatar/parameters/EyeHeightAsMeters", OscType::Float(tall)).await;
        let m = loop {
            let m = osc_from(&vrc).await;
            if m.addr.ends_with("/Wings") {
                break m;
            }
        };
        assert_eq!(m.args, [OscType::Bool(wings)]);
    }

    // Quick fingers on a sole, until they laugh.
    let tickle = async {
        for n in 0.. {
            osc_to(&vrc, osc_in, "/avatar/parameters/Nyamote/Feet/TickleL", OscType::Float(if n % 2 == 0 { 0.4 } else { 0.8 })).await;
            tokio::time::sleep(Duration::from_millis(120)).await;
        }
    };
    let laugh = async {
        loop {
            let m = osc_from(&vrc).await;
            if m.addr.ends_with("/Laugh") {
                break m;
            }
        }
    };
    let m = tokio::select! { m = laugh => m, () = tickle => unreachable!() };
    assert_eq!(m.args, [OscType::Bool(true)]);
    wait_status(&mut status, "laughing", |s| s.integrations.kink.feet.laughs).await;
}

#[tokio::test]
async fn refused_token_stops_retrying() {
    let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let handle = start(Options {
        server_url: Some(format!("http://{}", server.local_addr().unwrap())),
        token: Some("wrong".into()),
        advertise: false,
        discover: false,
        osc_dir: None,
        vrchat_log_dir: None,
        ..Options::default()
    })
    .await
    .unwrap();
    assert!(accept(&server).await.is_err());
    let mut status = handle.watch_status();
    wait_status(&mut status, "rejected", |s| s.link == Link::Rejected).await;
    assert!(tokio::time::timeout(Duration::from_secs(3), server.accept()).await.is_err(), "no retry");

    // Unpairing clears it.
    handle.send(Command::Connect { server_url: None, token: None });
    wait_status(&mut status, "unpaired", |s| s.link == Link::Unpaired).await;
}
