//! Two wearers meet in game. One's avatar shows a number for a minute, the other says yes to it, and the
//! first one lets them in: on their panel, or as a partner. The number comes from the server and means
//! nothing by itself. Nothing is sent about an avatar close by until the wearer says yes to it.

use nyamote_protocol::bridge::{BridgeMsg, LinkKind, NoticeLevel, LINK_SECS};
use nyamote_protocol::value::Value;
use serde::{Deserialize, Serialize};

use super::{Action, Engine, UiEvent};
use crate::nearby::{Signal, PARTNER, SHARE, YES};

/// The number is shown again this often, for someone who came late.
const AGAIN: i64 = 8_000;
const LASTS: i64 = LINK_SECS as i64 * 1000;
/// The server gives the number, or its answer, within this.
const PATIENCE: i64 = 10_000;
/// An ask is over after this; the server forgets it too.
const ASK_FOR: i64 = 120_000;
/// A number the wearer said no to isn't shown again for this long.
const REFUSED_FOR: i64 = 120_000;
const MAX_WAITING: usize = 5;

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum MeetCmd {
    /// Show a number for this. `None` stops.
    Offer { kind: Option<LinkKind> },
    /// To an avatar close by that shows one.
    Near { code: u16, yes: bool },
    /// To someone who heard the wearer's.
    Answer { id: u64, yes: bool },
    /// The panel they got last, once more.
    Open,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MeetNear {
    pub code: u16,
    pub kind: LinkKind,
    /// The wearer said yes and waits for theirs.
    pub waits: bool,
    #[serde(skip)]
    at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MeetAsk {
    pub id: u64,
    pub kind: LinkKind,
    pub name: String,
    #[serde(skip)]
    at: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct MeetLive {
    /// What the avatar shows a number for now.
    pub offering: Option<LinkKind>,
    pub near: Vec<MeetNear>,
    pub asks: Vec<MeetAsk>,
    /// Whose panel the wearer got last.
    pub got: Option<String>,
    pub partners: Vec<String>,
}

#[derive(Debug, Default)]
pub(super) struct Meet {
    pub live: MeetLive,
    /// Shown until then, with the number once it is there, and when it is said next.
    offer: Option<(LinkKind, Option<u16>, i64, i64)>,
    refused: Vec<(u16, i64)>,
    /// Link part and pass of the last panel.
    got: Option<(String, String)>,
    now: i64,
}

impl Engine {
    fn meets(&self) -> bool {
        let n = &self.integ.settings.nearby;
        n.enabled && n.meet && self.connected && !self.safe_mode && self.safety == 0
    }

    pub fn meet_command(&mut self, cmd: MeetCmd) -> Vec<Action> {
        let mut out = Vec::new();
        if !self.meets() {
            return out;
        }
        match cmd {
            MeetCmd::Offer { kind } => self.meet_offer(&mut out, kind),
            MeetCmd::Near { code, yes } => self.meet_near(&mut out, code, yes),
            MeetCmd::Answer { id, yes } => {
                let before = self.meet.live.asks.len();
                self.meet.live.asks.retain(|a| a.id != id);
                if before != self.meet.live.asks.len() {
                    self.server(&mut out, BridgeMsg::LinkAnswer { id, yes });
                    if yes {
                        self.meet_stop();
                    }
                }
            }
            MeetCmd::Open => self.meet_open(&mut out),
        }
        out
    }

    fn meet_open(&self, out: &mut Vec<Action>) {
        if let Some((slug, pass)) = self.meet.got.clone() {
            out.push(Action::Ui(UiEvent::OpenPanel { slug, pass }));
        }
    }

    fn meet_stop(&mut self) {
        self.meet.offer = None;
        self.meet.live.offering = None;
    }

    fn meet_offer(&mut self, out: &mut Vec<Action>, kind: Option<LinkKind>) {
        self.meet_stop();
        if kind.is_some() && !self.nearby.live.ready {
            let body = "It needs \"Talk to other avatars\" from our Unity package.".into();
            return self.notice(out, NoticeLevel::Warn, "Not on this avatar".into(), body);
        }
        if let Some(k) = kind {
            self.meet.offer = Some((k, None, self.meet.now + PATIENCE, 0));
            self.meet.live.offering = Some(k);
        }
        self.server(out, BridgeMsg::LinkOffer { kind });
    }

    fn meet_near(&mut self, out: &mut Vec<Action>, code: u16, yes: bool) {
        let now = self.meet.now;
        let Some(i) = self.meet.live.near.iter().position(|n| n.code == code && !n.waits) else { return };
        if yes {
            let n = &mut self.meet.live.near[i];
            (n.waits, n.at) = (true, now);
            let kind = n.kind;
            self.server(out, BridgeMsg::LinkHeard { kind, code });
        } else {
            self.meet.live.near.remove(i);
            self.meet.refused.push((code, now));
        }
    }

    /// The buttons in the avatar's menu.
    pub(super) fn meet_param(&mut self, name: &str, out: &mut Vec<Action>) {
        if !self.meets() {
            return;
        }
        match name {
            SHARE => self.meet_offer(out, Some(LinkKind::Panel)),
            PARTNER => self.meet_offer(out, Some(LinkKind::Partner)),
            YES => {
                let l = &self.meet.live;
                let near: Vec<u16> = l.near.iter().filter(|n| !n.waits).map(|n| n.code).collect();
                let asks: Vec<u64> = l.asks.iter().map(|a| a.id).collect();
                // With more than one question it isn't clear to which.
                match (&near[..], &asks[..]) {
                    ([code], []) => self.meet_near(out, *code, true),
                    ([], [id]) => out.extend(self.meet_command(MeetCmd::Answer { id: *id, yes: true })),
                    ([], []) => {}
                    _ => self.notice(out, NoticeLevel::Warn, "More than one asks".into(), "Pick one in the Nyamote window.".into()),
                }
            }
            _ => {}
        }
    }

    pub(super) fn meet_tick(&mut self, out: &mut Vec<Action>, now: i64) {
        self.meet.now = now;
        let ready = self.nearby.live.ready;
        if !self.meets() {
            let m = &mut self.meet;
            (m.offer, m.live.offering) = (None, None);
            m.live.near.clear();
            m.live.asks.clear();
            return;
        }
        let m = &mut self.meet;
        m.refused.retain(|r| now - r.1 < REFUSED_FOR);
        let unheard = m.live.near.iter().any(|n| n.waits && now - n.at >= ASK_FOR);
        m.live.near.retain(|n| now - n.at < if n.waits { ASK_FOR } else { LASTS });
        m.live.asks.retain(|a| now - a.at < ASK_FOR);
        let offer = m.offer;
        if unheard {
            self.meet_sorry(out);
        }
        let Some((kind, code, until, next)) = offer else { return };
        if now >= until || !ready {
            self.meet_stop();
            if code.is_none() {
                self.notice(out, NoticeLevel::Warn, "No answer from the server".into(), "Try again in a moment.".into());
            }
        } else if let Some(code) = code.filter(|_| now >= next) {
            self.meet.offer = Some((kind, Some(code), until, now + AGAIN));
            self.near_say(match kind {
                LinkKind::Panel => Signal::Share(code),
                LinkKind::Partner => Signal::Partner(code),
            });
        }
    }

    fn meet_sorry(&mut self, out: &mut Vec<Action>) {
        self.notice(out, NoticeLevel::Info, "It didn't work out".into(), "They said no, or didn't answer in time.".into());
    }

    /// An avatar close by shows a number.
    pub(super) fn meet_heard(&mut self, out: &mut Vec<Action>, kind: LinkKind, code: u16) {
        let now = self.meet.now;
        let known = self.meet.refused.iter().any(|r| r.0 == code);
        if !self.meets() || known || code == 0 {
            return;
        }
        if let Some(n) = self.meet.live.near.iter_mut().find(|n| n.code == code) {
            if !n.waits {
                n.at = now;
            }
            return;
        }
        if self.meet.live.near.len() < MAX_WAITING {
            self.meet.live.near.push(MeetNear { code, kind, waits: false, at: now });
            out.push(Action::Ui(UiEvent::Meet { name: None, about: kind }));
        }
    }

    pub(super) fn on_link_code(&mut self, kind: LinkKind, code: u16) {
        if let Some(o) = self.meet.offer.as_mut().filter(|o| o.0 == kind) {
            *o = (kind, Some(code), self.meet.now + LASTS, 0);
        }
    }

    pub(super) fn on_link_ask(&mut self, out: &mut Vec<Action>, id: u64, kind: LinkKind, name: &str) {
        let name = crate::vore::clean_name(name);
        // They heard the wearer's number, so there has to be one, or there was a moment ago.
        if !self.meets() || self.meet.live.asks.len() >= MAX_WAITING || name.is_empty() {
            return self.server(out, BridgeMsg::LinkAnswer { id, yes: false });
        }
        let at = self.meet.now;
        self.meet.live.asks.retain(|a| a.name != name || a.kind != kind);
        self.meet.live.asks.push(MeetAsk { id, kind, name: name.clone(), at });
        out.push(Action::Ui(UiEvent::Meet { name: Some(name), about: kind }));
    }

    pub(super) fn on_link_done(&mut self, out: &mut Vec<Action>, kind: LinkKind, yes: bool, name: &str, panel: Option<String>, pass: Option<String>) {
        let before = self.meet.live.near.len();
        self.meet.live.near.retain(|n| !(n.waits && n.kind == kind));
        let waited = before != self.meet.live.near.len();
        let name = crate::vore::clean_name(name);
        if !yes {
            if waited {
                self.meet_sorry(out);
            } else if self.meet.offer.is_some_and(|o| o.0 == kind && o.1.is_none()) {
                // There is no number for the wearer. The server's own notice says why.
                self.meet_stop();
            }
            return;
        }
        match (kind, panel, pass) {
            // Only what the wearer asked for opens a browser, and only plain links.
            (LinkKind::Panel, Some(slug), Some(pass)) if waited && plain(&slug) && plain(&pass) => {
                self.meet.live.got = Some(name);
                self.meet.got = Some((slug, pass));
                self.meet_open(out);
            }
            (LinkKind::Partner, ..) => self.notice(out, NoticeLevel::Info, "You are partners now".into(), "Find them on the Friends page of the website.".into()),
            _ => {}
        }
    }
}

/// Nothing in it that could change where a link goes.
pub fn plain(part: &str) -> bool {
    !part.is_empty() && part.len() <= 128 && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// What the avatar menu's buttons send.
pub(super) fn pressed(name: &str, before: Option<Value>, value: Value) -> bool {
    [SHARE, PARTNER, YES].contains(&name) && value.as_f32() > 0.5 && before.is_some_and(|b| b.as_f32() <= 0.5)
}

#[cfg(test)]
mod tests {
    use nyamote_protocol::bridge::ServerMsg;
    use nyamote_protocol::value::ParamKind::Bool;
    use std::time::Instant;

    use super::super::tests::{desc_with, ready};
    use super::super::{OscOut, Vrc};
    use super::*;
    use crate::nearby::{Voice, IN, OUT};

    const T0: i64 = 1_790_000_000_000;

    struct Rig {
        e: Engine,
        now: i64,
        /// The avatar next to them.
        other: Voice,
    }

    impl Rig {
        fn new() -> Self {
            let mut e = ready();
            let mut s = e.integrations().clone();
            (s.nearby.enabled, s.nearby.meet) = (true, true);
            e.set_vrchat(Vrc::Files);
            e.set_integrations(s);
            let names: Vec<String> = (0..8).flat_map(|i| [format!("{OUT}{i}"), format!("{IN}{i}")]).chain([SHARE, PARTNER, YES].map(String::from)).collect();
            e.on_avatar(desc_with(&names.iter().map(|n| (n.as_str(), Bool)).collect::<Vec<_>>()));
            for n in [SHARE, PARTNER, YES] {
                e.on_param(n, Value::Bool(false));
            }
            let mut r = Self { e, now: T0, other: Voice::default() };
            r.run(1);
            r
        }

        fn run(&mut self, secs: i64) -> Vec<Action> {
            let mut out = Vec::new();
            for _ in 0..secs * 20 {
                self.now += 50;
                if let Some(b) = self.other.tick(self.now) {
                    for i in 0..8 {
                        self.e.on_param(&format!("{IN}{i}"), Value::Bool(b >> i & 1 == 1));
                    }
                }
                out.extend(self.e.sps_tick(self.now).0);
            }
            out
        }

        fn press(&mut self, name: &str) -> Vec<BridgeMsg> {
            let out = self.e.on_param(name, Value::Bool(true));
            self.e.on_param(name, Value::Bool(false));
            sent(&out)
        }

        fn server(&mut self, m: ServerMsg) -> Vec<Action> {
            self.e.on_server(m, Instant::now())
        }

        fn live(&self) -> &MeetLive {
            &self.e.meet.live
        }
    }

    fn sent(out: &[Action]) -> Vec<BridgeMsg> {
        out.iter().filter_map(|a| if let Action::Server(m @ (BridgeMsg::LinkOffer { .. } | BridgeMsg::LinkHeard { .. } | BridgeMsg::LinkAnswer { .. })) = a { Some(m.clone()) } else { None }).collect()
    }

    fn shows(out: &[Action]) -> bool {
        out.iter().any(|a| matches!(a, Action::Osc(OscOut::Param { name, .. }) if name.starts_with(OUT)))
    }

    #[test]
    fn a_shared_panel_from_the_menu_button_to_the_answer() {
        let mut r = Rig::new();
        assert_eq!(r.press(SHARE), [BridgeMsg::LinkOffer { kind: Some(LinkKind::Panel) }]);
        assert!(!shows(&r.run(2)), "no number yet");
        r.server(ServerMsg::LinkCode { kind: LinkKind::Panel, code: 777 });
        assert!(shows(&r.run(6)));
        r.server(ServerMsg::LinkAsk { id: 5, kind: LinkKind::Panel, name: "Fox".into() });
        assert_eq!(r.live().asks[0].name, "Fox");
        assert_eq!(r.press(YES), [BridgeMsg::LinkAnswer { id: 5, yes: true }]);
        assert!(r.live().asks.is_empty() && r.live().offering.is_none());
        // Alone, it ends after the minute.
        r.press(SHARE);
        r.server(ServerMsg::LinkCode { kind: LinkKind::Panel, code: 778 });
        r.run(40);
        assert!(r.live().offering.is_some());
        r.run(25);
        assert!(r.live().offering.is_none() && !shows(&r.run(20)));
    }

    #[test]
    fn nothing_is_sent_about_someone_close_without_a_yes() {
        let mut r = Rig::new();
        r.other.say(Signal::Share(4242));
        assert!(sent(&r.run(8)).is_empty());
        assert_eq!((r.live().near.len(), r.live().near[0].code), (1, 4242));
        // A panel nobody asked for doesn't open.
        let done = |yes, slug: &str| ServerMsg::LinkDone { kind: LinkKind::Panel, yes, name: "Ash".into(), panel: Some(slug.into()), pass: Some("abc".into()) };
        let opens = |out: &[Action]| out.iter().any(|a| matches!(a, Action::Ui(UiEvent::OpenPanel { .. })));
        let out = r.server(done(true, "p1"));
        assert!(!opens(&out));
        assert_eq!(r.press(YES), [BridgeMsg::LinkHeard { kind: LinkKind::Panel, code: 4242 }]);
        assert!(r.press(YES).is_empty(), "once");
        let out = r.server(done(true, "p1"));
        assert!(opens(&out));
        assert_eq!((r.live().got.as_deref(), r.live().near.len()), (Some("Ash"), 0));
        // No means no for a while, however often it is shown.
        r.other.say(Signal::Share(99));
        r.run(8);
        r.e.meet_command(MeetCmd::Near { code: 99, yes: false });
        r.other.say(Signal::Share(99));
        r.run(20);
        assert!(r.live().near.is_empty());
        // A link that would go elsewhere is dropped.
        r.other.say(Signal::Share(100));
        r.run(8);
        r.press(YES);
        let out = r.server(done(true, "../../evil"));
        assert!(!opens(&out));
    }

    #[test]
    fn whoever_waits_hears_how_it_ended() {
        let says = |out: &[Action]| out.iter().filter_map(|a| if let Action::Ui(UiEvent::Notice { title, .. }) = a { Some(title.clone()) } else { None }).collect::<Vec<_>>();
        let no = || ServerMsg::LinkDone { kind: LinkKind::Panel, yes: false, name: String::new(), panel: None, pass: None };
        // The server has no number for them, and said why.
        let mut r = Rig::new();
        r.press(SHARE);
        r.server(no());
        assert!(r.live().offering.is_none());
        assert!(says(&r.run(20)).is_empty(), "not a second message");
        // Without any answer it says so itself.
        r.press(SHARE);
        assert_eq!(says(&r.run(20)), ["No answer from the server"]);
        // A no to one question leaves the wearer's own number alone.
        r.press(SHARE);
        r.server(ServerMsg::LinkCode { kind: LinkKind::Panel, code: 9 });
        r.server(no());
        assert!(r.live().offering.is_some());
        r.e.meet_command(MeetCmd::Offer { kind: None });
        // Nobody answered the wearer's yes.
        r.other.say(Signal::Share(4242));
        r.run(8);
        r.press(YES);
        r.other = Voice::default();
        assert_eq!(says(&r.run(150)), ["It didn't work out"]);
        assert!(r.live().near.is_empty());
    }

    #[test]
    fn two_questions_need_the_window() {
        let mut r = Rig::new();
        r.server(ServerMsg::LinkAsk { id: 1, kind: LinkKind::Partner, name: "Fox".into() });
        r.server(ServerMsg::LinkAsk { id: 2, kind: LinkKind::Partner, name: "Wolf".into() });
        assert!(r.press(YES).is_empty());
        let out = r.e.meet_command(MeetCmd::Answer { id: 2, yes: true });
        assert_eq!(sent(&out), [BridgeMsg::LinkAnswer { id: 2, yes: true }]);
        assert!(r.e.meet_command(MeetCmd::Answer { id: 2, yes: true }).is_empty());
    }

    #[test]
    fn off_or_in_safety_mode_it_neither_shows_nor_asks() {
        for off in 0..3 {
            let mut r = Rig::new();
            match off {
                0 => {
                    let mut s = r.e.integrations().clone();
                    s.nearby.meet = false;
                    r.e.set_integrations(s);
                }
                1 => {
                    let mut s = r.e.integrations().clone();
                    s.nearby.enabled = false;
                    r.e.set_integrations(s);
                }
                _ => drop(r.e.set_safe_mode(true)),
            }
            assert!(r.press(SHARE).is_empty(), "{off}");
            r.other.say(Signal::Partner(7));
            r.run(8);
            assert!(r.live().near.is_empty(), "{off}");
            let out = r.server(ServerMsg::LinkAsk { id: 1, kind: LinkKind::Panel, name: "Fox".into() });
            assert_eq!(sent(&out), [BridgeMsg::LinkAnswer { id: 1, yes: false }], "{off}");
        }
        assert!(plain("my-panel_1") && !plain("a/b") && !plain("a#b") && !plain("") && !plain("a?b"));
    }
}
