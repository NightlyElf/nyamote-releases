//! Haptic vests: a bHaptics TactSuit through the bHaptics Player, or an OWO Skin through the OWO app.
//!
//! Everything felt is drawn on one body of 40 spots: 0–19 the front, 20–39 the back, each four across and
//! five down, seen from outside (spot 0 is at the wearer's right shoulder, spot 20 at their left). That is
//! the TactSuit's own layout; an OWO Skin gets it as its muscles.
//!
//! - **bHaptics Player:** a local WebSocket on port 15881, JSON frames of spots with a strength.
//! - **OWO app:** plain text over UDP to port 54020. `ping` gets `okay`, then `0*AUTH*` gets `pong`.
//!
//! Nothing latches: a frame lasts a little longer than the time to the next, so a vest goes quiet by itself
//! when the bridge stops, whatever the reason.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use nyamote_protocol::bridge::VEST_SPOTS;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::net::UdpSocket;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio_tungstenite::tungstenite::Message;

use super::Event;

pub const PLAYER_URL: &str = "ws://127.0.0.1:15881/v2/feedbacks?app_id=nyamote&app_name=Nyamote";
const OWO_PORT: u16 = 54020;

const TICK: Duration = Duration::from_millis(100);
/// One frame, a little longer than a tick so there is no gap.
const FRAME_MS: u32 = 140;
/// A viewer's touch, unless they keep touching.
const TOUCH: Duration = Duration::from_millis(250);
const TAP: Duration = Duration::from_millis(300);
const AGAIN: Duration = Duration::from_secs(5);
const PING_EVERY: Duration = Duration::from_secs(3);

/// The belly, low in front.
const BELLY: [usize; 6] = [9, 10, 13, 14, 17, 18];
/// Below the belly.
const LOW: [usize; 4] = [16, 17, 18, 19];
/// Left of the middle of the chest, on the wearer's side.
const HEART: [usize; 2] = [6, 10];
/// The shoulders, front and back.
const SHOULDERS: [usize; 8] = [0, 1, 2, 3, 20, 21, 22, 23];
const CHEST: [usize; 4] = [1, 2, 5, 6];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum VestKind {
    #[default]
    Bhaptics,
    Owo,
}

impl VestKind {
    pub fn name(self) -> &'static str {
        match self {
            VestKind::Bhaptics => "bHaptics vest",
            VestKind::Owo => "OWO vest",
        }
    }
}

/// What the bridge reaches now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum VestLink {
    /// The vest's own app doesn't answer.
    #[default]
    NoApp,
    /// The app is there, without a vest.
    NoVest,
    Ready,
}

/// Something felt on the vest. Levels are 0–100 of the wearer's max.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VestCmd {
    /// The wearer's max, 0–100.
    Max(u8),
    /// A viewer touches these spots.
    Touch { spots: Vec<u8>, level: u8 },
    /// Beats per minute on the chest; 0 stops it.
    Heart(u16),
    /// Kicks and contractions in the belly, until told otherwise.
    Belly(u8),
    /// How deep something is, until told otherwise.
    Deep(u8),
    Headpat,
    Boop,
    /// A press on one place, for so long.
    Press { at: At, level: u8, ms: u16 },
    /// Viewers' touches end now.
    Quiet,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum At {
    Belly,
    Chest,
    Low,
    All,
}

/// Everything felt at once. The strongest wins on each spot.
#[derive(Debug, Default)]
struct Mix {
    max: u8,
    touch: Vec<(u8, u8, Instant)>,
    heart: u16,
    /// When the next beat comes, and how many ticks ago the last one was.
    beat: Option<Instant>,
    since: u8,
    belly: u8,
    deep: u8,
    pat: Option<Instant>,
    boop: Option<Instant>,
}

type Spots = [u8; VEST_SPOTS];

impl Mix {
    fn take(&mut self, cmd: VestCmd, now: Instant) {
        match cmd {
            VestCmd::Max(m) => self.max = m.min(100),
            VestCmd::Touch { spots, level } => {
                for s in spots.into_iter().filter(|s| usize::from(*s) < VEST_SPOTS) {
                    self.touch.retain(|t| t.0 != s);
                    self.touch.push((s, level.min(100), now + TOUCH));
                }
            }
            VestCmd::Heart(bpm) => {
                self.heart = bpm.min(240);
                if self.heart == 0 {
                    self.beat = None;
                }
            }
            VestCmd::Belly(l) => self.belly = l.min(100),
            VestCmd::Deep(l) => self.deep = l.min(100),
            VestCmd::Press { at, level, ms } => {
                let end = now + Duration::from_millis(ms.min(3_000).into());
                let spots: Vec<usize> = match at {
                    At::Belly => BELLY.into(),
                    At::Chest => CHEST.into(),
                    At::Low => LOW.into(),
                    At::All => (0..VEST_SPOTS).collect(),
                };
                for s in spots {
                    self.touch.retain(|t| usize::from(t.0) != s);
                    self.touch.push((s as u8, level.min(100), end));
                }
            }
            VestCmd::Headpat => self.pat = Some(now + TAP),
            VestCmd::Boop => self.boop = Some(now + TAP),
            VestCmd::Quiet => self.touch.clear(),
        }
    }

    /// The body right now, inside the wearer's max. Called once per tick.
    fn frame(&mut self, now: Instant) -> Spots {
        let mut f = [0u8; VEST_SPOTS];
        let mut put = |spots: &[usize], level: u8| spots.iter().for_each(|s| f[*s] = f[*s].max(level));
        self.touch.retain(|t| t.2 > now);
        for (s, level, _) in &self.touch {
            put(&[usize::from(*s)], *level);
        }
        put(&BELLY, self.belly);
        put(&LOW, self.deep);
        if self.pat.is_some_and(|t| t > now) {
            put(&SHOULDERS, 70);
        }
        if self.boop.is_some_and(|t| t > now) {
            put(&CHEST, 70);
        }
        if self.heart > 0 {
            let next = self.beat.unwrap_or(now);
            self.since = self.since.saturating_add(1);
            if next <= now {
                let gap = Duration::from_millis(60_000 / u64::from(self.heart));
                // From the beat that was due, so the pace holds; from now after a pause.
                self.beat = Some(if now.duration_since(next) > gap { now + gap } else { next + gap });
                self.since = 0;
            }
            match self.since {
                0 => put(&HEART, 80),
                2 => put(&HEART, 45),
                _ => {}
            }
        }
        for l in &mut f {
            *l = (u16::from(*l) * u16::from(self.max)).div_ceil(100) as u8;
        }
        f
    }
}

/// Runs until its sender is gone.
pub async fn run(kind: VestKind, address: String, mut rx: UnboundedReceiver<VestCmd>, events: UnboundedSender<Event>) {
    let mut mix = Mix::default();
    match kind {
        VestKind::Bhaptics => bhaptics(PLAYER_URL, &mut mix, &mut rx, &events).await,
        VestKind::Owo => owo(owo_target(&address), &mut mix, &mut rx, &events).await,
    }
}

/// Tells the engine when the link changes.
struct Told<'a>(&'a UnboundedSender<Event>, VestLink);

impl Told<'_> {
    fn now(&mut self, link: VestLink) {
        if std::mem::replace(&mut self.1, link) != link {
            let _ = self.0.send(Event::Vest(link));
        }
    }
}

// ---- bHaptics ----

/// One frame for the Player: the front and the back, each under its own key so the next replaces it.
fn player_frame(f: &Spots) -> String {
    let side = |key: &str, position: &str, spots: &[u8]| {
        let dots: Vec<_> = spots.iter().enumerate().filter(|(_, l)| **l > 0).map(|(i, l)| json!({ "index": i, "intensity": l })).collect();
        json!({
            "type": "frame",
            "key": key,
            "Frame": { "durationMillis": FRAME_MS, "position": position, "dotPoints": dots, "pathPoints": [] },
        })
    };
    json!({ "Submit": [side("nyamote-front", "VestFront", &f[..20]), side("nyamote-back", "VestBack", &f[20..])] }).to_string()
}

/// Whether the Player says a vest is on, if this message says.
fn player_status(text: &str) -> Option<bool> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let on = v.get("ConnectedPositions")?.as_array()?;
    Some(on.iter().filter_map(|p| p.as_str()).any(|p| p.starts_with("Vest")))
}

async fn bhaptics(url: &str, mix: &mut Mix, rx: &mut UnboundedReceiver<VestCmd>, events: &UnboundedSender<Event>) {
    let mut told = Told(events, VestLink::NoApp);
    loop {
        let connect = tokio::time::timeout(AGAIN, tokio_tungstenite::connect_async(url));
        tokio::pin!(connect);
        let ws = loop {
            tokio::select! {
                r = &mut connect => break r.ok().and_then(Result::ok),
                cmd = rx.recv() => match cmd {
                    Some(c) => mix.take(c, Instant::now()),
                    None => return,
                },
            }
        };
        if let Some((ws, _)) = ws {
            told.now(VestLink::NoVest);
            let (mut sink, mut stream) = ws.split();
            let mut tick = tokio::time::interval(TICK);
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            let mut last = [0u8; VEST_SPOTS];
            loop {
                tokio::select! {
                    cmd = rx.recv() => match cmd {
                        Some(c) => mix.take(c, Instant::now()),
                        None => {
                            let _ = sink.send(Message::Text(player_frame(&[0; VEST_SPOTS]).into())).await;
                            let _ = sink.close().await;
                            return;
                        }
                    },
                    msg = stream.next() => match msg {
                        Some(Ok(Message::Text(t))) => if let Some(on) = player_status(&t) {
                            told.now(if on { VestLink::Ready } else { VestLink::NoVest });
                        },
                        Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                        Some(Ok(_)) => {}
                    },
                    _ = tick.tick() => {
                        let f = mix.frame(Instant::now());
                        if (f != [0; VEST_SPOTS] || last != f) && sink.send(Message::Text(player_frame(&f).into())).await.is_err() {
                            break;
                        }
                        last = f;
                    }
                }
            }
            told.now(VestLink::NoApp);
        }
        if !rest(AGAIN, mix, rx).await {
            return;
        }
    }
}

/// Waits, and keeps up with what is felt. `false`: it ends.
async fn rest(time: Duration, mix: &mut Mix, rx: &mut UnboundedReceiver<VestCmd>) -> bool {
    let end = tokio::time::sleep(time);
    tokio::pin!(end);
    loop {
        tokio::select! {
            _ = &mut end => return true,
            cmd = rx.recv() => match cmd {
                Some(c) => mix.take(c, Instant::now()),
                None => return false,
            },
        }
    }
}

// ---- OWO ----

/// Where to look for the OWO app: the wearer's address, or everywhere on the network.
fn owo_target(address: &str) -> Option<SocketAddr> {
    let a = address.trim();
    a.parse().ok().or_else(|| a.parse::<IpAddr>().ok().map(|ip| SocketAddr::new(ip, OWO_PORT)))
}

/// The strength of each OWO muscle, 0–100, by OWO's numbers: chest R L, belly R L, arms R L, upper back
/// R L, lower back R L. The strongest spot on a muscle counts. Arms have no spots.
fn muscles(f: &Spots) -> [u8; 10] {
    let mut m = [0u8; 10];
    for (i, l) in f.iter().enumerate() {
        let (back, row, right_half) = (i >= 20, i % 20 / 4, i % 4 >= 2);
        // From outside, the front has the wearer's right on the left; the back has their left there.
        let muscle = match (back, row < 3) {
            (false, true) => usize::from(right_half),
            (false, false) => 2 + usize::from(right_half),
            (true, true) => 6 + usize::from(!right_half),
            (true, false) => 8 + usize::from(!right_half),
        };
        m[muscle] = m[muscle].max(*l);
    }
    m
}

/// One sensation: 0.2 s at 100 Hz, as strong as the strongest muscle, the others a share of it.
fn sensation(f: &Spots) -> Option<String> {
    let m = muscles(f);
    let most = *m.iter().max()?;
    if most == 0 {
        return None;
    }
    let share = |l: u8| u32::from(l) * 100 / u32::from(most);
    let on: Vec<String> = m.iter().enumerate().filter(|(_, l)| share(**l) > 0).map(|(i, l)| format!("{i}%{}", share(*l))).collect();
    Some(format!("0*SENSATION*100,2,{most},0,0,0,Nyamote|{}", on.join(",")))
}

async fn owo(target: Option<SocketAddr>, mix: &mut Mix, rx: &mut UnboundedReceiver<VestCmd>, events: &UnboundedSender<Event>) {
    let mut told = Told(events, VestLink::NoApp);
    let sock = loop {
        match UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await {
            Ok(s) if s.set_broadcast(true).is_ok() => break s,
            _ => {}
        }
        if !rest(AGAIN, mix, rx).await {
            return;
        }
    };
    let everywhere = [SocketAddr::from(([127, 0, 0, 1], OWO_PORT)), SocketAddr::from(([255, 255, 255, 255], OWO_PORT))];
    let mut app: Option<SocketAddr> = None;
    let mut ping = tokio::time::interval(PING_EVERY);
    let mut tick = tokio::time::interval(TICK);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut felt = false;
    let mut buf = [0u8; 256];
    loop {
        tokio::select! {
            cmd = rx.recv() => match cmd {
                Some(c) => mix.take(c, Instant::now()),
                None => {
                    if let Some(to) = app {
                        let _ = sock.send_to(b"0*STOP", to).await;
                    }
                    return;
                }
            },
            _ = ping.tick(), if app.is_none() => {
                for to in target.as_ref().map_or(&everywhere[..], std::slice::from_ref) {
                    let _ = sock.send_to(b"ping", to).await;
                }
            }
            got = sock.recv_from(&mut buf) => match got {
                Ok((n, from)) => match std::str::from_utf8(&buf[..n]).unwrap_or("").trim() {
                    "okay" if app.is_none() => {
                        let _ = sock.send_to(b"0*AUTH*", from).await;
                    }
                    "pong" if app.is_none() => {
                        app = Some(from);
                        told.now(VestLink::Ready);
                    }
                    "OWO_Close" if app == Some(from) => {
                        app = None;
                        told.now(VestLink::NoApp);
                    }
                    _ => {}
                },
                // Windows says so here when nobody listens at the address any more.
                Err(_) => {
                    app = None;
                    told.now(VestLink::NoApp);
                    tokio::time::sleep(TICK / 10).await;
                }
            },
            _ = tick.tick(), if app.is_some() => {
                let Some(to) = app else { continue };
                let send = sensation(&mix.frame(Instant::now()));
                let was = std::mem::replace(&mut felt, send.is_some());
                if let Some(text) = send.or_else(|| was.then(|| "0*STOP".into())) {
                    let _ = sock.send_to(text.as_bytes(), to).await;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc::unbounded_channel;

    fn mix(max: u8) -> Mix {
        Mix { max, ..Mix::default() }
    }

    #[test]
    fn touches_stay_under_the_max_and_end_by_themselves() {
        let (mut m, t) = (mix(50), Instant::now());
        m.take(VestCmd::Touch { spots: vec![3, 39, 40, 200], level: 255 }, t);
        let f = m.frame(t);
        assert_eq!((f[3], f[39], f.iter().filter(|l| **l > 0).count()), (50, 50, 2));
        assert_eq!(m.frame(t + TOUCH), [0; VEST_SPOTS]);
        m.take(VestCmd::Touch { spots: vec![3], level: 100 }, t);
        m.take(VestCmd::Quiet, t);
        assert_eq!(m.frame(t), [0; VEST_SPOTS]);
        assert_eq!(mix(0).frame(t), [0; VEST_SPOTS]);
    }

    #[test]
    fn the_strongest_wins_on_a_spot() {
        let (mut m, t) = (mix(100), Instant::now());
        m.take(VestCmd::Belly(40), t);
        m.take(VestCmd::Touch { spots: vec![9], level: 70 }, t);
        m.take(VestCmd::Deep(20), t);
        let f = m.frame(t);
        assert_eq!((f[9], f[10], f[17], f[16]), (70, 40, 40, 20));
        m.take(VestCmd::Belly(0), t);
        m.take(VestCmd::Deep(0), t);
        assert_eq!(m.frame(t + TOUCH), [0; VEST_SPOTS]);
    }

    #[test]
    fn the_heart_beats_at_its_pace() {
        let (mut m, t) = (mix(100), Instant::now());
        m.take(VestCmd::Heart(90), t);
        let beats = (0..600).filter(|i| m.frame(t + TICK * *i)[HEART[0]] == 80).count();
        assert!((89..=91).contains(&beats), "{beats} in a minute");
        m.take(VestCmd::Heart(0), t);
        assert_eq!(m.frame(t + TICK * 601), [0; VEST_SPOTS]);
    }

    #[test]
    fn what_the_player_gets_and_says() {
        let mut f = [0; VEST_SPOTS];
        (f[2], f[25]) = (30, 60);
        let v: serde_json::Value = serde_json::from_str(&player_frame(&f)).unwrap();
        assert_eq!(v["Submit"][0]["Frame"]["position"], "VestFront");
        assert_eq!(v["Submit"][0]["Frame"]["dotPoints"], json!([{ "index": 2, "intensity": 30 }]));
        assert_eq!(v["Submit"][1]["Frame"]["dotPoints"], json!([{ "index": 5, "intensity": 60 }]));
        assert_eq!(player_status(r#"{"ConnectedDeviceCount":1,"ConnectedPositions":["Vest"]}"#), Some(true));
        assert_eq!(player_status(r#"{"ConnectedPositions":["Head"]}"#), Some(false));
        assert_eq!(player_status(r#"{"ActiveKeys":[]}"#), None);
    }

    #[test]
    fn spots_become_owo_muscles() {
        let mut f = [0; VEST_SPOTS];
        // The wearer's right chest, their left upper back and right lower back.
        (f[0], f[20], f[39]) = (50, 25, 10);
        assert_eq!(muscles(&f), [50, 0, 0, 0, 0, 0, 0, 25, 10, 0]);
        assert_eq!(sensation(&f).unwrap(), "0*SENSATION*100,2,50,0,0,0,Nyamote|0%100,7%50,8%20");
        assert_eq!(sensation(&[0; VEST_SPOTS]), None);
        assert_eq!(owo_target(" 192.168.1.5 "), Some("192.168.1.5:54020".parse().unwrap()));
        assert_eq!(owo_target(""), None);
    }

    #[tokio::test]
    async fn plays_through_a_player() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}/v2/feedbacks", listener.local_addr().unwrap());
        let (tx, mut rx) = unbounded_channel();
        let (etx, mut erx) = unbounded_channel();
        let task = tokio::spawn(async move { bhaptics(&url, &mut mix(80), &mut rx, &etx).await });
        let (tcp, _) = listener.accept().await.unwrap();
        let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
        assert_eq!(erx.recv().await, Some(Event::Vest(VestLink::NoVest)));
        ws.send(Message::Text(r#"{"ConnectedPositions":["Vest"]}"#.into())).await.unwrap();
        assert_eq!(erx.recv().await, Some(Event::Vest(VestLink::Ready)));
        tx.send(VestCmd::Touch { spots: vec![5], level: 100 }).unwrap();
        let first = ws.next().await.unwrap().unwrap().into_text().unwrap();
        assert!(first.contains(r#""index":5"#) && first.contains(r#""intensity":80"#), "{first}");
        // It ends with a quiet frame.
        drop(tx);
        let mut last = first;
        while let Some(Ok(Message::Text(t))) = ws.next().await {
            last = t;
        }
        assert!(!last.contains("intensity"), "{last}");
        task.await.unwrap();
    }

    #[tokio::test]
    async fn plays_through_the_owo_app() {
        let app = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let at = app.local_addr().unwrap();
        let (tx, mut rx) = unbounded_channel();
        let (etx, mut erx) = unbounded_channel();
        let task = tokio::spawn(async move { owo(Some(at), &mut mix(40), &mut rx, &etx).await });
        let mut buf = [0u8; 256];
        let (n, from) = app.recv_from(&mut buf).await.unwrap();
        assert_eq!(&buf[..n], b"ping");
        app.send_to(b"okay", from).await.unwrap();
        let (n, _) = app.recv_from(&mut buf).await.unwrap();
        assert_eq!(&buf[..n], b"0*AUTH*");
        app.send_to(b"pong", from).await.unwrap();
        assert_eq!(erx.recv().await, Some(Event::Vest(VestLink::Ready)));
        tx.send(VestCmd::Touch { spots: vec![0], level: 100 }).unwrap();
        let (n, _) = app.recv_from(&mut buf).await.unwrap();
        assert_eq!(std::str::from_utf8(&buf[..n]).unwrap(), "0*SENSATION*100,2,40,0,0,0,Nyamote|0%100");
        // The touch ends, and so does the vest.
        loop {
            let (n, _) = app.recv_from(&mut buf).await.unwrap();
            if &buf[..n] == b"0*STOP" {
                break;
            }
        }
        app.send_to(b"OWO_Close", from).await.unwrap();
        assert_eq!(erx.recv().await, Some(Event::Vest(VestLink::NoApp)));
        drop(tx);
        task.await.unwrap();
    }
}
