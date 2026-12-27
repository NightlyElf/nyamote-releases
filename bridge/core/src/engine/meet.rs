//! Two wearers meet in game. One's avatar shows a number for a minute, the other says yes to it, and the
//! first one lets them in: on their panel, or as a partner. The number comes from the server and means
//! nothing by itself. Nothing is sent about an avatar close by until the wearer says yes to it.

//!
//! "Auto share", a switch in the avatar's menu, is that yes given beforehand, for what and whom the wearer
//! picked. The server keeps the same rule, and brings nobody back who was refused or sent away.

use nyamote_protocol::bridge::{BridgeMsg, LinkKind, LinkWho, NoticeLevel, LINK_SECS, PATTERN_SLOTS};
use nyamote_protocol::value::Value;
use rand::Rng;
use serde::{Deserialize, Serialize};

use super::{Action, Engine, OscOut, UiEvent};
use crate::nearby::{Signal, AUTO, PARTNER, SHARE, YES};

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
/// "Auto share" says its number this often, and never quite at the same time as the avatar next to it.
const AUTO_AGAIN: std::ops::Range<i64> = 12_000..20_000;
/// Then it takes the next number.
const AUTO_NEXT: std::ops::Range<i64> = 1_000..6_000;
/// The server had none, for example without a panel.
const AUTO_LATER: i64 = 300_000;
/// It answers one number at a time, this far apart. The server takes 10 a minute.
const AUTO_GAP: i64 = 8_000;
const MAX_PANELS: usize = 8;

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum MeetCmd {
    /// Show a number for this. `None` stops.
    Offer { kind: Option<LinkKind> },
    /// To an avatar close by that shows one.
    Near { code: u16, yes: bool },
    /// To someone who heard the wearer's.
    Answer { id: u64, yes: bool },
    /// A panel they got, once more.
    Open { id: u32 },
    /// The same switch as in the avatar's menu.
    Auto { on: bool },
    /// Play a saved toy pattern for whoever is close, or stop it.
    Pattern { slot: Option<u8> },
    /// End what someone plays on the wearer's toys.
    PatternStop,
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

/// Someone's panel that the wearer may open.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MeetPanel {
    pub id: u32,
    pub name: String,
    /// Link part and pass.
    #[serde(skip)]
    link: (String, String),
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct MeetLive {
    /// What the avatar shows a number for now.
    pub offering: Option<LinkKind>,
    pub near: Vec<MeetNear>,
    pub asks: Vec<MeetAsk>,
    /// The newest first.
    pub panels: Vec<MeetPanel>,
    pub partners: Vec<String>,
    /// "Auto share" in the avatar's menu. `None`: this avatar doesn't have it.
    pub auto: Option<bool>,
}

#[derive(Debug, Default)]
pub(super) struct Meet {
    pub live: MeetLive,
    /// Shown until then, with the number once it is there, and when it is said next.
    offer: Option<(LinkKind, Option<u16>, i64, i64)>,
    refused: Vec<(u16, i64)>,
    now: i64,
    last_id: u32,
    /// What "Auto share" shows now, like `offer`, and when it takes its next number.
    auto: Option<(LinkKind, Option<u16>, i64, i64)>,
    auto_next: i64,
    auto_partner: bool,
    /// What it said yes to: the number, whether someone pressed a button for it, and when.
    auto_waits: Vec<(LinkKind, u16, bool, i64)>,
    auto_heard: i64,
}

impl Engine {
    fn meets(&self) -> bool {
        let n = &self.integ.settings.nearby;
        n.enabled && n.meet && self.connected && !self.safe_mode && self.safety == 0
    }

    /// Whether "Auto share" does this now, and for whom.
    fn auto_for(&self, kind: LinkKind) -> Option<LinkWho> {
        let n = &self.integ.settings.nearby;
        let picked = match kind {
            LinkKind::Panel => n.auto_panel,
            LinkKind::Partner => n.auto_partner,
        };
        // Nobody gets in by themselves while the wearer sleeps or has locked the panel.
        let on = picked && self.meets() && !self.body_quiet() && self.nearby.live.ready && self.avatar_value(AUTO).is_some_and(|v| v.as_f32() > 0.5);
        on.then_some(n.auto_who)
    }

    fn meet_auto(&mut self, out: &mut Vec<Action>, on: bool) {
        let Some(a) = self.avatar.as_mut().filter(|a| a.params.contains_key(AUTO)) else {
            let body = if self.nearby.live.ready { "Update your avatar with our newest Unity package." } else { "It needs \"Talk to other avatars\" from our Unity package." };
            return self.notice(out, NoticeLevel::Warn, "Not on this avatar".into(), body.into());
        };
        a.values.insert(AUTO.into(), Value::Bool(on));
        self.meet.live.auto = Some(on);
        out.push(Action::Osc(OscOut::Param { name: AUTO.into(), value: Value::Bool(on) }));
    }

    pub fn meet_command(&mut self, cmd: MeetCmd) -> Vec<Action> {
        let mut out = Vec::new();
        // Off always works.
        if let MeetCmd::Auto { on: false } = cmd {
            self.meet_auto(&mut out, false);
            return out;
        }
        match cmd {
            MeetCmd::PatternStop => self.pattern_refuse(&mut out),
            MeetCmd::Pattern { slot } => self.pattern_send(&mut out, slot.filter(|s| (1..=PATTERN_SLOTS).contains(s))),
            _ => {}
        }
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
            MeetCmd::Open { id } => self.meet_open(&mut out, id),
            MeetCmd::Auto { on } => self.meet_auto(&mut out, on),
            MeetCmd::Pattern { .. } | MeetCmd::PatternStop => {}
        }
        out
    }

    fn meet_open(&self, out: &mut Vec<Action>, id: u32) {
        if let Some((slug, pass)) = self.meet.live.panels.iter().find(|p| p.id == id).map(|p| p.link.clone()) {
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
        // The server holds one number for each wearer.
        self.meet.auto = None;
        self.server(out, BridgeMsg::LinkOffer { kind, auto: None });
    }

    fn meet_near(&mut self, out: &mut Vec<Action>, code: u16, yes: bool) {
        let now = self.meet.now;
        let Some(i) = self.meet.live.near.iter().position(|n| n.code == code && !n.waits) else { return };
        if yes {
            let n = &mut self.meet.live.near[i];
            (n.waits, n.at) = (true, now);
            let kind = n.kind;
            self.server(out, BridgeMsg::LinkHeard { kind, code, auto: None });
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
        self.meet.live.auto = self.avatar.as_ref().filter(|a| a.params.contains_key(AUTO)).map(|a| a.values.get(AUTO).is_some_and(|v| v.as_f32() > 0.5));
        self.auto_tick(out);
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

    /// Show a number for what "Auto share" shares, one kind after the other.
    fn auto_tick(&mut self, out: &mut Vec<Action>) {
        let now = self.meet.now;
        // Nobody can use a panel that isn't shared.
        let kinds: Vec<(LinkKind, LinkWho)> = [LinkKind::Panel, LinkKind::Partner]
            .into_iter()
            .filter(|k| *k != LinkKind::Panel || self.sharing)
            .filter_map(|k| Some((k, self.auto_for(k)?)))
            .collect();
        let mut rng = rand::thread_rng();
        let m = &mut self.meet;
        m.auto_waits.retain(|w| now - w.3 < ASK_FOR);
        if let Some((kind, code, until, next)) = m.auto {
            if !kinds.iter().any(|k| k.0 == kind) {
                (m.auto, m.auto_next) = (None, 0);
                self.server(out, BridgeMsg::LinkOffer { kind: None, auto: None });
            } else if now >= until {
                m.auto = None;
                m.auto_next = now + if code.is_some() { rng.gen_range(AUTO_NEXT) } else { AUTO_LATER };
            } else if let Some(code) = code.filter(|_| now >= next) {
                m.auto = Some((kind, Some(code), until, now + rng.gen_range(AUTO_AGAIN)));
                self.near_say(match kind {
                    LinkKind::Panel => Signal::AutoShare(code),
                    LinkKind::Partner => Signal::AutoPartner(code),
                });
            }
        } else if m.offer.is_none() && now >= m.auto_next {
            // The other one than last time, when both are on.
            let last = if m.auto_partner { LinkKind::Partner } else { LinkKind::Panel };
            let Some((kind, who)) = kinds.iter().find(|k| k.0 != last).or(kinds.first()).copied() else { return };
            m.auto_partner = kind == LinkKind::Partner;
            m.auto = Some((kind, None, now + PATIENCE, 0));
            self.server(out, BridgeMsg::LinkOffer { kind: Some(kind), auto: Some(who) });
        }
    }

    fn meet_sorry(&mut self, out: &mut Vec<Action>) {
        self.notice(out, NoticeLevel::Info, "It didn't work out".into(), "They said no, or didn't answer in time.".into());
    }

    /// An avatar close by shows a number. `pressed`: its wearer pressed a button, it isn't their "Auto share".
    pub(super) fn meet_heard(&mut self, out: &mut Vec<Action>, kind: LinkKind, code: u16, pressed: bool) {
        let now = self.meet.now;
        let known = self.meet.refused.iter().any(|r| r.0 == code);
        if !self.meets() || known || code == 0 {
            return;
        }
        if let Some(who) = self.auto_for(kind).filter(|_| self.meet.live.near.iter().all(|n| n.code != code)) {
            // One at a time, so it is clear what an answer is about. The number is said again.
            let m = &mut self.meet;
            let busy = m.auto_waits.iter().any(|w| w.0 == kind) || m.live.near.iter().any(|n| n.waits && n.kind == kind);
            if !busy && now - m.auto_heard >= AUTO_GAP {
                m.auto_heard = now;
                m.auto_waits.push((kind, code, pressed, now));
                m.refused.push((code, now));
                self.server(out, BridgeMsg::LinkHeard { kind, code, auto: Some(who) });
            }
            return;
        }
        if pressed {
            self.meet_prompt(out, kind, code);
        }
    }

    fn meet_prompt(&mut self, out: &mut Vec<Action>, kind: LinkKind, code: u16) {
        let now = self.meet.now;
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
        let m = &mut self.meet;
        if let Some(o) = m.offer.as_mut().or(m.auto.as_mut()).filter(|o| o.0 == kind) {
            *o = (kind, Some(code), m.now + LASTS, 0);
        }
    }

    pub(super) fn on_link_ask(&mut self, out: &mut Vec<Action>, id: u64, kind: LinkKind, name: &str, friend: bool) {
        let name = crate::vore::clean_name(name);
        if !name.is_empty() && self.auto_for(kind).is_some_and(|who| who == LinkWho::Anyone || friend) {
            self.server(out, BridgeMsg::LinkAnswer { id, yes: true });
            // The server ends the number with the first yes.
            self.meet_stop();
            (self.meet.auto, self.meet.auto_next) = (None, self.meet.now + rand::thread_rng().gen_range(AUTO_NEXT));
            if kind == LinkKind::Panel {
                let who = self.meet_name(&name);
                self.notice(out, NoticeLevel::Info, format!("{who} can use your panel now"), "Auto share let them in. Kick them from the Viewers page.".into());
            }
            return;
        }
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
        let at = self.meet.auto_waits.iter().position(|w| w.0 == kind).filter(|_| !waited);
        let auto = at.map(|i| self.meet.auto_waits.remove(i));
        let name = crate::vore::clean_name(name);
        if !yes {
            if waited {
                self.meet_sorry(out);
            } else if let Some((_, code, pressed, _)) = auto {
                // Not one for "Auto share". They pressed a button, so the wearer is asked.
                if pressed {
                    self.meet_prompt(out, kind, code);
                }
            } else if self.meet.auto.is_some_and(|o| o.0 == kind && o.1.is_none()) {
                (self.meet.auto, self.meet.auto_next) = (None, self.meet.now + AUTO_LATER);
            } else if self.meet.offer.is_some_and(|o| o.0 == kind && o.1.is_none()) {
                // There is no number for the wearer. The server's own notice says why.
                self.meet_stop();
            }
            return;
        }
        match (kind, panel, pass) {
            // Only what the wearer asked for opens a browser, and only plain links.
            (LinkKind::Panel, Some(slug), Some(pass)) if (waited || auto.is_some()) && plain(&slug) && plain(&pass) => {
                let m = &mut self.meet;
                m.last_id += 1;
                let id = m.last_id;
                m.live.panels.retain(|p| p.link.0 != slug);
                m.live.panels.insert(0, MeetPanel { id, name: name.clone(), link: (slug, pass) });
                m.live.panels.truncate(MAX_PANELS);
                if waited {
                    self.meet_open(out, id);
                } else {
                    let who = self.meet_name(&name);
                    self.notice(out, NoticeLevel::Info, format!("You can use {who}'s panel now"), "Open it under Avatar Comms.".into());
                }
            }
            (LinkKind::Partner, ..) => self.notice(out, NoticeLevel::Info, "You are partners now".into(), "Find them on the Friends page of the website.".into()),
            _ => {}
        }
    }
}

impl Engine {
    /// Names stay off the screen while the wearer streams.
    pub(super) fn meet_name(&self, name: &str) -> String {
        if self.streaming() || name.is_empty() { "Someone".into() } else { name.into() }
    }

    /// The switch in the avatar's menu went on, but it can't do anything.
    pub(super) fn auto_pressed(&mut self, out: &mut Vec<Action>) {
        let n = &self.integ.settings.nearby;
        let body = if !n.enabled || !n.meet {
            "Turn on \"Share panels and partner up\" under Avatar Comms first."
        } else if !n.auto_panel && !n.auto_partner {
            "Pick what to share under Avatar Comms first."
        } else {
            return;
        };
        self.notice(out, NoticeLevel::Warn, "Auto share does nothing yet".into(), body.into());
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
            let names: Vec<String> = (0..8).flat_map(|i| [format!("{OUT}{i}"), format!("{IN}{i}")]).chain([SHARE, PARTNER, YES, AUTO].map(String::from)).collect();
            e.on_avatar(desc_with(&names.iter().map(|n| (n.as_str(), Bool)).collect::<Vec<_>>()));
            for n in [SHARE, PARTNER, YES, AUTO] {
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
        assert_eq!(r.press(SHARE), [BridgeMsg::LinkOffer { kind: Some(LinkKind::Panel), auto: None }]);
        assert!(!shows(&r.run(2)), "no number yet");
        r.server(ServerMsg::LinkCode { kind: LinkKind::Panel, code: 777 });
        assert!(shows(&r.run(6)));
        r.server(ServerMsg::LinkAsk { id: 5, kind: LinkKind::Panel, name: "Fox".into(), friend: false });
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
        assert_eq!(r.press(YES), [BridgeMsg::LinkHeard { kind: LinkKind::Panel, code: 4242, auto: None }]);
        assert!(r.press(YES).is_empty(), "once");
        let out = r.server(done(true, "p1"));
        assert!(opens(&out));
        assert_eq!((r.live().panels[0].name.as_str(), r.live().near.len()), ("Ash", 0));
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

    /// With "Auto share" on in the menu.
    fn auto(set: impl Fn(&mut crate::nearby::NearbySettings)) -> Rig {
        let mut r = Rig::new();
        let mut s = r.e.integrations().clone();
        set(&mut s.nearby);
        r.e.set_integrations(s);
        r.e.on_param(AUTO, Value::Bool(true));
        r
    }

    fn titles(out: &[Action]) -> Vec<String> {
        out.iter().filter_map(|a| if let Action::Ui(UiEvent::Notice { title, .. }) = a { Some(title.clone()) } else { None }).collect()
    }

    fn done(kind: LinkKind, yes: bool) -> ServerMsg {
        let link = |s: &str| (yes && kind == LinkKind::Panel).then(|| s.to_owned());
        ServerMsg::LinkDone { kind, yes, name: "Ash".into(), panel: link("p1"), pass: link("abc") }
    }

    const FRIENDS: Option<LinkWho> = Some(LinkWho::Friends);

    #[test]
    fn auto_share_shows_the_panel_and_lets_friends_in_by_itself() {
        let mut r = auto(|_| {});
        assert_eq!(sent(&r.run(2)), [BridgeMsg::LinkOffer { kind: Some(LinkKind::Panel), auto: FRIENDS }]);
        r.server(ServerMsg::LinkCode { kind: LinkKind::Panel, code: 777 });
        assert!(shows(&r.run(2)));
        assert!(r.live().offering.is_none(), "the buttons stay as they are");
        let ask = |friend| ServerMsg::LinkAsk { id: 5, kind: LinkKind::Panel, name: "Fox".into(), friend };
        let out = r.server(ask(true));
        assert_eq!(sent(&out), [BridgeMsg::LinkAnswer { id: 5, yes: true }]);
        assert_eq!(titles(&out), ["Fox can use your panel now"], "never without a word");
        // Someone else is a question like any other.
        assert!(sent(&r.server(ask(false))).is_empty());
        assert_eq!(r.live().asks.len(), 1);
        // The next number comes after a moment, and the same kind when only one is picked.
        assert_eq!(sent(&r.run(8)), [BridgeMsg::LinkOffer { kind: Some(LinkKind::Panel), auto: FRIENDS }]);
        // Off in the menu: gone at once, and the server hears it.
        r.server(ServerMsg::LinkCode { kind: LinkKind::Panel, code: 778 });
        r.e.on_param(AUTO, Value::Bool(false));
        assert_eq!(sent(&r.run(1)), [BridgeMsg::LinkOffer { kind: None, auto: None }]);
        assert!(sent(&r.run(90)).is_empty());
        r.server(ask(true));
        assert_eq!(r.live().asks.len(), 1, "asked again");
    }

    #[test]
    fn auto_share_takes_turns_and_waits_when_the_server_has_no_number() {
        let mut r = auto(|n| (n.auto_partner, n.auto_who) = (true, LinkWho::Anyone));
        let mut kinds = Vec::new();
        for i in 0..150 {
            for m in sent(&r.run(1)) {
                let BridgeMsg::LinkOffer { kind: Some(kind), auto: Some(LinkWho::Anyone) } = m else { panic!("{m:?}") };
                kinds.push(kind);
                r.server(ServerMsg::LinkCode { kind, code: 100 + i });
            }
        }
        assert_eq!(kinds, [LinkKind::Partner, LinkKind::Panel, LinkKind::Partner]);
        let mut r = auto(|_| {});
        r.run(1);
        assert!(titles(&r.server(done(LinkKind::Panel, false))).is_empty());
        assert!(sent(&r.run(200)).is_empty(), "not every minute");
        assert_eq!(sent(&r.run(110)).len(), 1);
    }

    #[test]
    fn auto_share_answers_others_and_keeps_their_panels() {
        let mut r = auto(|_| {});
        r.e.set_sharing(false, crate::engine::StopReason::Wearer);
        r.run(1);
        r.other.say(Signal::AutoShare(4242));
        assert_eq!(sent(&r.run(8)), [BridgeMsg::LinkHeard { kind: LinkKind::Panel, code: 4242, auto: FRIENDS }], "no own panel while not sharing");
        assert!(r.live().near.is_empty());
        let out = r.server(done(LinkKind::Panel, true));
        assert!(!out.iter().any(|a| matches!(a, Action::Ui(UiEvent::OpenPanel { .. }))), "no browser by itself");
        assert_eq!(titles(&out), ["You can use Ash's panel now"]);
        let id = r.live().panels[0].id;
        assert!(r.e.meet_command(MeetCmd::Open { id }).iter().any(|a| matches!(a, Action::Ui(UiEvent::OpenPanel { slug, .. }) if slug == "p1")));
        // The same number isn't asked about twice, and a no is no news.
        r.other.say(Signal::AutoShare(4242));
        assert!(sent(&r.run(10)).is_empty());
        r.other.say(Signal::AutoShare(4243));
        assert_eq!(sent(&r.run(10)).len(), 1);
        assert!(titles(&r.server(done(LinkKind::Panel, false))).is_empty() && r.live().near.is_empty());
        // Someone who pressed a button gets asked about when it isn't one for "Auto share".
        r.other.say(Signal::Share(4244));
        assert_eq!(sent(&r.run(10)).len(), 1);
        assert!(r.live().near.is_empty());
        r.server(done(LinkKind::Panel, false));
        assert_eq!(r.live().near[0].code, 4244);
        // What isn't picked isn't taken.
        r.other.say(Signal::AutoPartner(4245));
        assert!(sent(&r.run(10)).is_empty() && r.live().near.len() == 1);
        // A panel that nobody waits for is dropped.
        r.server(done(LinkKind::Panel, true));
        assert_eq!(r.live().panels.len(), 1);
    }

    #[test]
    fn auto_share_is_off_until_the_menu_and_all_switches_say_so() {
        // Someone else's never bothers a wearer without it.
        let mut r = Rig::new();
        r.other.say(Signal::AutoShare(7));
        r.other.say(Signal::AutoPartner(8));
        assert!(sent(&r.run(15)).is_empty() && r.live().near.is_empty() && r.live().auto == Some(false));
        for off in 0..7 {
            let mut r = auto(|n| match off {
                0 => n.meet = false,
                1 => n.enabled = false,
                2 => n.auto_panel = false,
                _ => {}
            });
            match off {
                3 => drop(r.e.set_safe_mode(true)),
                4 => drop(r.e.set_safety(1, true)),
                5 => drop(r.e.on_param(nyamote_protocol::rules::PANEL_LOCK, Value::Bool(true))),
                6 => r.e.preg_vrc_safe(true),
                _ => {}
            }
            r.other.say(Signal::AutoShare(7));
            assert!(sent(&r.run(10)).is_empty(), "{off}");
            let out = r.server(ServerMsg::LinkAsk { id: 1, kind: LinkKind::Panel, name: "Fox".into(), friend: true });
            assert!(!sent(&out).contains(&BridgeMsg::LinkAnswer { id: 1, yes: true }), "{off}");
        }
        // The window's switch is the menu's.
        let mut r = Rig::new();
        let out = r.e.meet_command(MeetCmd::Auto { on: true });
        assert!(out.contains(&Action::Osc(OscOut::Param { name: AUTO.into(), value: Value::Bool(true) })));
        assert_eq!(sent(&r.run(1)).len(), 1);
        r.e.set_safe_mode(true);
        assert!(!r.e.meet_command(MeetCmd::Auto { on: false }).is_empty(), "off always works");
    }

    #[test]
    fn two_questions_need_the_window() {
        let mut r = Rig::new();
        r.server(ServerMsg::LinkAsk { id: 1, kind: LinkKind::Partner, name: "Fox".into(), friend: false });
        r.server(ServerMsg::LinkAsk { id: 2, kind: LinkKind::Partner, name: "Wolf".into(), friend: false });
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
            let out = r.server(ServerMsg::LinkAsk { id: 1, kind: LinkKind::Panel, name: "Fox".into(), friend: false });
            assert_eq!(sent(&out), [BridgeMsg::LinkAnswer { id: 1, yes: false }], "{off}");
        }
        assert!(plain("my-panel_1") && !plain("a/b") && !plain("a#b") && !plain("") && !plain("a?b"));
    }
}
