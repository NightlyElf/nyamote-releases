//! What the wearer's avatar tells the avatars around it, and what comes of what they say. Every kind has its
//! own switch. Nothing said here starts a shocker or a toy, or touches a lock. A toy pattern needs the server's
//! yes (`pattern.rs`).

use nyamote_protocol::bridge::{LinkKind, VoreKind, VoreStage};
use nyamote_protocol::close::Given;
use nyamote_protocol::value::{ParamKind, Value};
use rand::Rng;
use serde::Serialize;

use super::kink::Near;
use super::{Action, Engine, OscOut};
use crate::depth::{Zone, ZoneKind};
use crate::finish::IN as TOUCH;
use crate::integrations::vest::VestCmd;
use crate::integrations::xsoverlay::Topic;
use crate::nearby::{code, Ear, NearbySettings, Signal, Voice, AT_MOUTH, AUTO, BELLY, DO, HUG, IN, OPEN, OUT, PATTERN, REACH, WIDE};
use crate::vore::End;

/// They were at the mouth, or between the breasts, this long ago at most when they got eaten.
const AT_MOUTH_FOR: i64 = 15_000;
/// VRChat's own: the wearer sits in a seat, as in most vore systems.
const SEATED: &str = "InStation";
/// Someone's plug this deep in the wearer is one that could eat them.
const DEEP: f32 = 0.5;
/// The plug was in someone this long ago at most, for a finish to be in them.
const LATELY: i64 = 30_000;
/// A name goes with what is said this long before or after it.
const NAME_FOR: i64 = 60_000;
/// Once the wearer is in someone, or someone in them, for this long, their avatar says who they are. Not both at the same
/// time: two that talk at once understand nothing.
const TELL_AFTER: [i64; 2] = [5_000, 12_000];
const TELL_LATER: i64 = 3_000;
/// And again after this long, for whoever missed it.
const TELL_AGAIN: i64 = 120_000;
/// A pause this long starts it over, and after this long the names are forgotten.
const PAUSE: i64 = 10_000;
const FORGET: i64 = 120_000;
/// They wait until it was quiet for this long.
const QUIET: i64 = 1_000;
const STRUGGLE_GAP: i64 = 2_000;
const HUG_GAP: i64 = 3_000;
const HUG_LEVEL: u8 = 50;
/// More digestion is told at these.
const TELL_AT: [u8; 4] = [1, 25, 50, 75];

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct NearbyLive {
    /// The avatar can tell others something, and hear them.
    pub ready: bool,
    /// The wearer allows being eaten, in the menu.
    pub open: bool,
    /// Who ate the wearer was told by their avatar.
    pub held: bool,
}

/// Sex with someone, one way round.
#[derive(Debug, Default)]
struct With {
    since: i64,
    last: Option<i64>,
    /// When the wearer's avatar says who they are.
    tell_at: i64,
    said_at: Option<i64>,
    /// Who it is with, as their avatars said. Only in memory.
    names: Vec<String>,
}

impl With {
    fn lately(&self, now: i64) -> bool {
        self.last.is_some_and(|t| now - t <= LATELY)
    }
}

/// The wearer is in someone, or someone is in the wearer.
const IN_THEM: usize = 0;
const IN_ME: usize = 1;

#[derive(Debug, Default)]
pub(super) struct Nearby {
    with: [With; 2],
    voice: Voice,
    ear: Ear,
    /// Hears further, and only [`Signal::Together`].
    wide: Ear,
    pub live: NearbyLive,
    /// Who the wearer ate and told so, and how far they were told that it is.
    prey: Option<(u32, u8)>,
    mouth_at: Option<i64>,
    /// Someone's plug was deep in the wearer.
    deep_at: Option<i64>,
    /// Someone's name, as their avatar said it.
    named: Option<(String, i64)>,
    struggled_at: i64,
    hugged_at: i64,
    shaken_at: i64,
    now: i64,
}

impl Engine {
    fn near_cfg(&self) -> Option<&NearbySettings> {
        Some(&self.integ.settings.nearby).filter(|n| n.enabled)
    }

    fn near_on(&self, name: &str) -> bool {
        self.avatar_value(name).is_some_and(|v| v.as_f32() > 0.5)
    }

    pub(super) fn near_say(&mut self, signal: Signal) {
        if self.rehearse_mutes(signal) {
            return;
        }
        if self.nearby.live.ready && !self.safe_mode && self.safety == 0 {
            self.nearby.voice.say(signal);
        }
    }

    /// Something harmless, to see that it can speak.
    pub(super) fn near_try(&mut self) {
        self.nearby.voice.say(Signal::Struggle);
    }

    /// Something that is said again and again, and only when nothing else is.
    pub(super) fn near_say_once(&mut self, signal: Signal) {
        if !self.rehearse_mutes(signal) && self.nearby.live.ready && !self.safe_mode && self.safety == 0 {
            self.nearby.voice.say_once(signal);
        }
    }

    /// The wearer's avatar or one close to it is saying something.
    pub(super) fn near_busy(&self) -> bool {
        let n = &self.nearby;
        n.voice.busy() || n.ear.busy() || n.wide.busy()
    }

    /// The wearer's avatar says nothing, and none close to it did for `ms`.
    pub(super) fn near_quiet(&self, ms: i64, now: i64) -> bool {
        self.nearby.voice.idle() && self.nearby.ear.quiet(ms, now)
    }

    /// Someone was in the wearer lately, in any hole.
    pub(super) fn near_felt(&self) -> bool {
        self.nearby.with[IN_ME].lately(self.nearby.now)
    }

    /// The wearer's avatar is saying something.
    pub(super) fn near_talks(&self) -> bool {
        self.nearby.voice.busy()
    }

    /// Before or after something that others may put a name to.
    fn near_name(&mut self) {
        if self.near_cfg().is_some_and(|n| n.name) {
            if let Some(me) = self.my_name().map(code) {
                self.near_say(Signal::Name(me));
            }
        }
    }

    /// How long the wearer is in someone (`out`) or someone in them, in ms, if they were lately.
    pub(super) fn near_age(&self, out: bool) -> Option<u32> {
        let (w, now) = (&self.nearby.with[if out { IN_THEM } else { IN_ME }], self.nearby.now);
        w.lately(now).then(|| (now - w.since).clamp(0, i64::from(u32::MAX)) as u32)
    }

    /// The wearer finished in someone, with this much and so many eggs, once for each cock.
    pub(super) fn near_finished(&mut self, out: &mut Vec<Action>, shots: &[(f64, u32)]) {
        let lately = !shots.is_empty() && self.cum.plug_at().is_some_and(|t| self.nearby.now - t <= LATELY);
        if lately && self.near_cfg().is_some_and(|n| n.finish) {
            self.near_name();
            self.carry_kind();
            let (mut said, now) = (Vec::new(), self.nearby.now);
            let mut given = Vec::new();
            for (ml, eggs) in shots {
                // Each differs by a drop, so an answer is about one of them.
                let mut ml = ml.round().clamp(1.0, f64::from(u16::MAX - 8)) as u16;
                while said.contains(&ml) {
                    ml += 1;
                }
                said.push(ml);
                given.push(Given { ml, eggs: *eggs });
                self.near_say(Signal::Finish(ml));
                self.carry_gave(ml, now);
            }
            let age = self.near_age(true);
            self.close_gave(out, given, age);
        }
    }

    /// Someone went in by themselves.
    pub(super) fn near_ate(&mut self, kind: VoreKind) {
        if !self.near_cfg().is_some_and(|n| n.vore) {
            return;
        }
        let Some(id) = self.vore.book.inside.last().map(|p| p.id) else { return };
        let digests = self.integ.settings.adult.vore.digest;
        self.near_say(Signal::Eat { kind, digests });
        self.near_name();
        self.nearby.prey = Some((id, 0));
    }

    /// The wearer struggles in whoever has them. False when nobody would hear it.
    pub(super) fn near_struggle(&mut self) -> bool {
        let n = &mut self.nearby;
        if !n.live.held || n.now - n.struggled_at < STRUGGLE_GAP {
            return false;
        }
        n.struggled_at = n.now;
        self.near_say(Signal::Struggle);
        true
    }

    /// A touch, from VRChat.
    pub(super) fn near_param(&mut self, name: &str, before: Option<Value>, value: Value, out: &mut Vec<Action>) {
        if super::meet::pressed(name, before, value) {
            return self.meet_param(name, out);
        }
        if name == PATTERN {
            return self.pattern_param(before, value, out);
        }
        if name == DO {
            let n = value.as_f32();
            // Letting go of the button is 0.
            if n >= 1.0 && before.is_some_and(|b| b.as_f32() != n) {
                self.kink_near(out, n as u8);
            }
            return;
        }
        if name == REACH {
            if value.as_f32() > 0.5 && before.is_some_and(|b| b.as_f32() <= 0.5) {
                self.close_reached(out);
            }
            return;
        }
        if name == AUTO && value.as_f32() > 0.5 && before.is_some_and(|b| b.as_f32() <= 0.5) {
            return self.auto_pressed(out);
        }
        if (name != BELLY && name != HUG) || value.as_f32() <= 0.5 || before.is_none_or(|b| b.as_f32() > 0.5) || self.safe_mode || self.safety != 0 {
            return;
        }
        let Some(cfg) = self.near_cfg() else { return };
        if name == BELLY && cfg.belly {
            self.preg_touched(out);
        } else if name == HUG && cfg.hug && self.nearby.now - self.nearby.hugged_at >= HUG_GAP && self.vest_feels() && self.integ.settings.vest.feels_others() {
            self.nearby.hugged_at = self.nearby.now;
            out.push(Action::Vest(VestCmd::Touch { spots: (0..8).collect(), level: HUG_LEVEL }));
        }
    }

    /// Called every ~50 ms, also while everything here is off. True when the book of vore changed.
    pub(super) fn near_tick(&mut self, out: &mut Vec<Action>, zones: &[Zone], depths: &[[f32; 2]], now: i64) -> bool {
        self.nearby.now = now;
        if zones.iter().zip(depths).any(|(z, d)| z.kind == ZoneKind::Socket && d[1] > DEEP) {
            self.nearby.deep_at = Some(now);
        }
        let has = |start: &str, writable: bool| {
            self.avatar.as_ref().is_some_and(|a| (0..8).all(|i| a.params.get(&format!("{start}{i}")).is_some_and(|p| p.kind == ParamKind::Bool && (!writable || p.access.writable()))))
        };
        let cfg = self.near_cfg().cloned();
        let ready = cfg.is_some() && has(OUT, true) && has(IN, false);
        let held = self.nearby.live.held && self.vore.book.me.is_some();
        self.nearby.live = NearbyLive { ready, open: self.near_on(OPEN), held };
        if !ready || self.safe_mode || self.safety != 0 {
            self.nearby.voice.hush();
        }
        let mut changed = false;
        self.near_with(zones, depths, now);
        if let Some(cfg) = cfg.filter(|_| ready) {
            if self.near_on(AT_MOUTH) {
                self.nearby.mouth_at = Some(now);
            }
            self.near_prey(&cfg);
            let feels = |start: &str| (0..8).filter(|i| self.near_on(&format!("{start}{i}"))).fold(0_u8, |b, i| b | 1 << i);
            let (byte, wide) = (feels(IN), feels(WIDE));
            if let Some(Signal::Together(n)) = self.nearby.wide.hear(wide, now) {
                self.together_heard(out, n);
            }
            if let Some(signal) = self.nearby.ear.hear(byte, now) {
                changed = self.near_heard(out, &cfg, signal);
            }
        }
        self.meet_tick(out, now);
        self.pattern_tick(out, now);
        self.carry_say(now);
        self.together_tick(out, now);
        if let Some(byte) = self.nearby.voice.tick(now) {
            self.near_show(out, byte);
        }
        changed
    }

    /// Follow who is in whom, and say who the wearer is: rarely, and only then.
    fn near_with(&mut self, zones: &[Zone], depths: &[[f32; 2]], now: i64) {
        let tells = self.near_cfg().is_some_and(|n| n.name);
        for (way, kind) in [(IN_THEM, ZoneKind::Plug), (IN_ME, ZoneKind::Socket)] {
            let touch = zones.iter().zip(depths).any(|(z, d)| z.kind == kind && d[1] > TOUCH);
            let w = &mut self.nearby.with[way];
            if !touch {
                if w.last.is_some_and(|t| now - t > FORGET) {
                    *w = With::default();
                }
                continue;
            }
            if w.last.is_none_or(|t| !(0..=PAUSE).contains(&(now - t))) {
                w.since = now;
                w.tell_at = now + TELL_AFTER[way] + rand::thread_rng().gen_range(0..TELL_LATER);
            }
            w.last = Some(now);
            let due = now >= w.tell_at && w.said_at.is_none_or(|t| !(0..TELL_AGAIN).contains(&(now - t)));
            if due && tells && self.nearby.voice.idle() && self.nearby.ear.quiet(QUIET, now) {
                self.near_tell(way);
            }
        }
    }

    /// Say who the wearer is to whoever they have sex with.
    fn near_tell(&mut self, way: usize) {
        if !self.nearby.live.ready || !self.near_cfg().is_some_and(|n| n.name) {
            return;
        }
        let Some(me) = self.my_name().map(code) else { return };
        self.nearby.with[way].said_at = Some(self.nearby.now);
        self.near_say(if way == IN_THEM { Signal::Inside(me) } else { Signal::Taking(me) });
    }

    /// Another instance: the names were about someone else.
    pub(super) fn near_forget(&mut self) {
        self.nearby.with = Default::default();
        self.nearby.named = None;
    }

    pub(super) fn near_now(&self) -> i64 {
        self.nearby.now
    }

    /// Who may be in the wearer: as their avatars said, else everyone here.
    pub(super) fn near_in_me(&self) -> Vec<String> {
        self.near_lovers(IN_ME)
    }

    /// And who the wearer may be in.
    pub(super) fn near_in_them(&self) -> Vec<String> {
        self.near_lovers(IN_THEM)
    }

    fn near_lovers(&self, way: usize) -> Vec<String> {
        let here = self.company();
        let with = &self.nearby.with[way];
        let names: Vec<String> = with.names.iter().filter(|n| with.lately(self.nearby.now) && here.contains(n)).cloned().collect();
        if names.is_empty() { here } else { names }
    }

    /// Whose code it is: only someone who is known to be here, and only when it can't be anyone else.
    fn near_whose(&self, n: u16) -> Option<String> {
        let mut fits: Vec<String> = self.company().into_iter().filter(|p| code(p) == n).collect();
        fits.pop().filter(|_| fits.is_empty())
    }

    fn near_show(&mut self, out: &mut Vec<Action>, byte: u8) {
        let Some(a) = self.avatar.as_mut() else { return };
        for i in 0..8 {
            let (name, value) = (format!("{OUT}{i}"), Value::Bool(byte >> i & 1 == 1));
            if a.params.contains_key(&name) && a.values.get(&name) != Some(&value) {
                a.values.insert(name.clone(), value);
                out.push(Action::Osc(OscOut::Param { name, value }));
            }
        }
    }

    /// Tell whoever is inside how it goes.
    fn near_prey(&mut self, cfg: &NearbySettings) {
        let Some((id, told)) = self.nearby.prey else { return };
        let book = &self.vore.book;
        let now = self.nearby.now;
        if let Some(p) = book.inside.iter().find(|p| p.id == id) {
            let (stage, far) = p.stage(&self.integ.settings.adult.vore, now);
            let pct = if stage == VoreStage::Digest { ((far * 100.0) as u8).max(1) } else { 0 };
            let Some(next) = TELL_AT.into_iter().rev().find(|t| pct >= *t && *t > told) else { return };
            self.nearby.prey = Some((id, next));
            if cfg.vore {
                self.near_say(Signal::Digest(pct));
            }
            return;
        }
        let gone = book.past.back().is_some_and(|p| p.end == End::Digested && now - p.until < 2_000);
        self.nearby.prey = None;
        if cfg.vore {
            self.near_say(if gone { Signal::Gone } else { Signal::Out });
        }
    }

    /// True when the book of vore changed.
    pub(super) fn near_heard(&mut self, out: &mut Vec<Action>, cfg: &NearbySettings, signal: Signal) -> bool {
        let now = self.nearby.now;
        // Getting out works in Safety mode too.
        if (self.safe_mode || self.safety != 0) && !matches!(signal, Signal::Out | Signal::Gone) {
            return false;
        }
        let vore = cfg.vore && self.integ.settings.adult.vore.enabled;
        let held = vore && self.nearby.live.held;
        match signal {
            Signal::Eat { kind, .. } => {
                let close = if kind == VoreKind::Cock { self.nearby.deep_at } else { self.nearby.mouth_at }.is_some_and(|t| now - t <= AT_MOUTH_FOR) || self.near_on(SEATED);
                if !vore || !self.integ.settings.adult.vore.eaten.on || !self.nearby.live.open || !close || self.vore.book.me.is_some() {
                    return false;
                }
                self.nearby.live.held = true;
                let name = self.near_who();
                self.vore.book.go_in(&name, Some(kind), false, now);
                self.vr(out, Topic::Vore, 5, "You got eaten", "You are inside someone.");
                self.near_name();
                true
            }
            Signal::Out | Signal::Gone if held => {
                let gone = signal == Signal::Gone && cfg.digest && self.vore.book.me.as_ref().is_some_and(|m| m.digest > 0);
                self.nearby.live.held = false;
                self.vore.book.go_out(if gone { End::Digested } else { End::Out }, now);
                self.vr(out, Topic::Vore, 5, if gone { "You were digested" } else { "You got out" }, "");
                true
            }
            Signal::Digest(p) if held && cfg.digest => {
                let Some(me) = self.vore.book.me.as_mut().filter(|m| p > m.digest) else { return false };
                let first = std::mem::replace(&mut me.digest, p.min(99)) == 0;
                if first {
                    self.vr(out, Topic::Vore, 5, "You are being digested", "");
                }
                true
            }
            Signal::Struggle if vore && now - self.nearby.shaken_at >= STRUGGLE_GAP => {
                let Some((id, _)) = self.nearby.prey else { return false };
                self.nearby.shaken_at = now;
                self.vore_shake_one(id)
            }
            Signal::Is(n) if cfg.finish => {
                self.carry_is(n, now);
                false
            }
            Signal::Got(ml) => {
                self.carry_got(ml);
                false
            }
            Signal::Carry(code) => {
                self.carry_code_heard(out, code, now);
                false
            }
            Signal::Finish(ml) | Signal::FinishAgain(ml) if cfg.finish => {
                let again = matches!(signal, Signal::FinishAgain(_)) || self.close_told(ml, now);
                self.near_came(out, ml, again);
                false
            }
            Signal::Inside(n) | Signal::Taking(n) => {
                let way = if matches!(signal, Signal::Inside(_)) { IN_ME } else { IN_THEM };
                if !self.nearby.with[way].lately(now) {
                    return false;
                }
                let Some(name) = self.near_whose(n) else { return false };
                let names = &mut self.nearby.with[way].names;
                if !names.contains(&name) {
                    names.push(name.clone());
                }
                if way == IN_ME {
                    self.preg_fix(out, None, &name, now);
                } else {
                    self.sire_named(out, &name);
                }
                false
            }
            Signal::Name(n) => {
                let Some(name) = self.near_whose(n) else { return false };
                self.nearby.named = Some((name.clone(), now));
                let me = self.vore.book.me.as_mut().filter(|m| held && m.name.is_empty()).map(|m| &mut m.name);
                let prey = self.nearby.prey.filter(|_| vore).map(|p| p.0);
                let inside = self.vore.book.inside.iter_mut().find(|p| Some(p.id) == prey && p.name.is_empty()).map(|p| &mut p.name);
                let Some(empty) = me.or(inside) else { return false };
                *empty = crate::vore::clean_name(&name);
                true
            }
            Signal::Share(n) | Signal::AutoShare(n) => {
                self.meet_heard(out, LinkKind::Panel, n, matches!(signal, Signal::Share(_)));
                false
            }
            Signal::Partner(n) | Signal::AutoPartner(n) => {
                self.meet_heard(out, LinkKind::Partner, n, matches!(signal, Signal::Partner(_)));
                false
            }
            Signal::Together(n) => {
                self.together_heard(out, n);
                false
            }
            Signal::Pattern(n) => {
                self.pattern_heard(out, n);
                false
            }
            Signal::Milk | Signal::Treat | Signal::Command(_) if cfg.kinks => {
                let what = match signal {
                    Signal::Milk => Near::Milk,
                    Signal::Command(n) => Near::Command(n),
                    _ => Near::Treat,
                };
                let who = self.near_who();
                self.kink_heard(out, &who, what);
                false
            }
            _ => false,
        }
    }

    /// Someone close finished with this much. `again`: it may have been told before.
    pub(super) fn near_came(&mut self, out: &mut Vec<Action>, ml: u16, again: bool) {
        let now = self.nearby.now;
        // Only whoever was finished in answers.
        let felt = self.nearby.with[IN_ME].lately(now);
        if felt && !self.carry_heard(ml, again, now) {
            return;
        }
        let mut who = self.near_who();
        if let ([one], true) = (&self.nearby.with[IN_ME].names[..], who.is_empty()) {
            who = one.clone();
        }
        self.kink_told();
        self.preg_told(out, f64::from(ml), who);
        self.taken_told(out, f64::from(ml), now);
        // They want to know in whom.
        let w = &self.nearby.with[IN_ME];
        if w.lately(now) && w.said_at.is_none_or(|t| !(0..NAME_FOR).contains(&(now - t))) {
            self.near_tell(IN_ME);
        }
    }

    /// The name that was said lately, empty for none.
    fn near_who(&self) -> String {
        self.nearby.named.as_ref().filter(|(_, t)| self.nearby.now - t <= NAME_FOR).map(|n| n.0.clone()).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::super::tests::{desc_with, male, ready};
    use super::super::{PregCmd, Vrc, VoreCmd};
    use super::*;
    use crate::integrations::IntegrationSettings;
    use crate::pregnancy::Chance;
    use crate::vrclog::LogEvent;
    use crate::species::Species;
    use nyamote_protocol::bridge::{BridgeMsg, ServerMsg};
    use nyamote_protocol::carry::{CarryStage, Carried};
    use ParamKind::{Bool, Float};

    const T0: i64 = 1_790_000_000_000;
    const PLUG: &str = "OGB/Pen/P/PenOthers";
    const SOCKET: &str = "OGB/Orf/Pussy/PenOthers";

    /// PreyThing, on the avatar too.
    const PREY: [&str; 7] = ["GetVored", "StartDigestion", "MidDigestion", "LateDigestion", "Digested", "AllowDigestion", "AllowFatal"];

    struct One {
        e: Engine,
        /// What the other's avatar shows, and when it gets here.
        air: VecDeque<(i64, String, Value)>,
        out: Vec<Action>,
    }

    fn all_on() -> NearbySettings {
        NearbySettings { enabled: true, vore: true, digest: true, finish: true, name: true, belly: true, hug: true, ..Default::default() }
    }

    fn one(name: &str, others: &[&str], change: &dyn Fn(&mut IntegrationSettings)) -> One {
        let mut params: Vec<(String, ParamKind)> = (0..8).flat_map(|i| [(format!("{OUT}{i}"), Bool), (format!("{IN}{i}"), Bool)]).collect();
        params.extend([AT_MOUTH, OPEN, BELLY, HUG, "Nyamote/Vore/Oral/In", "Nyamote/Vore/Breast/In", "Pregnancy/AppHeartbeat"].map(|n| (n.to_owned(), Bool)));
        params.push((DO.to_owned(), ParamKind::Int));
        params.extend(PREY.map(|n| (n.to_owned(), Bool)));
        params.extend(["Nyamote/Vore/Oral/Size", "Pregnancy/Stage", PLUG, SOCKET].map(|n| (n.to_owned(), Float)));
        let params: Vec<(&str, ParamKind)> = params.iter().map(|(n, k)| (n.as_str(), *k)).collect();
        let mut e = ready();
        let mut s = IntegrationSettings::default();
        s.nearby = all_on();
        let v = &mut s.adult.vore;
        (v.enabled, v.oral.on, v.eaten.on, v.struggle, v.digest, v.hold_min, v.digest_min) = (true, true, true, false, true, 0, 1);
        s.adult.sps.enabled = true;
        male(&mut s);
        s.adult.pregnancy.enabled = true;
        let p = &mut s.adult.pregnancy.plan;
        (p.run, p.sps, p.people, p.chance) = (true, true, true, Chance::Always);
        change(&mut s);
        e.set_vrchat(Vrc::Files);
        e.set_integrations(s);
        e.preg_tick(T0);
        e.on_avatar(desc_with(&params));
        e.on_people(LogEvent::Me(name.into()));
        for n in others.iter().chain([&name]) {
            e.on_people(LogEvent::Player { name: (*n).into(), id: None, here: true });
        }
        One { e, air: VecDeque::new(), out: Vec::new() }
    }

    struct Two {
        a: One,
        b: One,
        now: i64,
    }

    impl Two {
        fn new(a: &dyn Fn(&mut IntegrationSettings), b: &dyn Fn(&mut IntegrationSettings)) -> Self {
            let mut t = Self { a: one("Ash", &["Bo", "Cy"], a), b: one("Bo", &["Ash", "Cy"], b), now: T0 };
            t.run(12);
            t
        }

        fn run(&mut self, secs: i64) {
            (self.a.out, self.b.out) = (Vec::new(), Vec::new());
            self.ms(secs * 1000);
        }

        fn ms(&mut self, ms: i64) {
            for n in 0..ms / 50 {
                self.now += 50;
                for turn in [true, false] {
                    let (from, to) = if turn { (&mut self.a, &mut self.b) } else { (&mut self.b, &mut self.a) };
                    let mut out = from.e.sps_tick(self.now).0;
                    if n % 10 == 0 {
                        out.extend(from.e.preg_tick(self.now));
                    }
                    for act in &out {
                        if let Action::Osc(OscOut::Param { name, value }) = act {
                            if let Some(i) = name.strip_prefix(OUT) {
                                to.air.push_back((self.now + 200, format!("{IN}{i}"), *value));
                            }
                        }
                    }
                    from.out.extend(out);
                    while to.air.front().is_some_and(|x| x.0 <= self.now) {
                        let (_, name, value) = to.air.pop_front().unwrap();
                        to.e.on_param(&name, value);
                    }
                }
            }
        }

        /// Bo goes to Ash's mouth and in.
        fn eat(&mut self) {
            self.b.e.on_param(AT_MOUTH, Value::Bool(true));
            self.a.e.on_param("Nyamote/Vore/Oral/In", Value::Bool(true));
            self.run(10);
            self.b.e.on_param(AT_MOUTH, Value::Bool(false));
            self.a.e.on_param("Nyamote/Vore/Oral/In", Value::Bool(false));
        }

        fn me(&self) -> Option<(String, u8)> {
            self.b.e.vore.book.me.as_ref().map(|m| (m.name.clone(), m.digest))
        }
    }

    fn open(t: &mut Two) {
        t.b.e.on_param(OPEN, Value::Bool(true));
    }

    #[test]
    fn someone_is_eaten_struggles_and_is_digested_on_both_sides() {
        let mut t = Two::new(&|_| (), &|_| ());
        open(&mut t);
        t.eat();
        assert_eq!(t.me(), Some(("Ash".into(), 0)), "by name: both let it be told");
        assert_eq!(t.a.e.vore.book.inside[0].name, "Bo");
        t.b.e.vore_command(VoreCmd::Squirm);
        t.b.e.vore_command(VoreCmd::Squirm);
        t.run(6);
        assert_eq!(t.a.e.vore.book.inside[0].struggles, 1, "once, and not again at once");
        t.run(30);
        assert!(t.me().unwrap().1 >= 25, "{:?}", t.me());
        t.run(50);
        assert_eq!(t.me(), None);
        assert_eq!((t.b.e.vore.book.me_sum.digested, t.a.e.vore.book.total().digested), (1, 1));
        assert!(!t.b.out.iter().chain(&t.a.out).any(|a| matches!(a, Action::Toy { .. } | Action::Shock { .. })));
    }

    #[test]
    fn breast_vore_is_told_to_who_was_there() {
        for there in [true, false] {
            let mut t = Two::new(&|s| s.adult.vore.breast.on = true, &|_| ());
            open(&mut t);
            t.b.e.on_param(AT_MOUTH, Value::Bool(there));
            t.a.e.on_param("Nyamote/Vore/Breast/In", Value::Bool(true));
            t.run(10);
            assert_eq!(t.a.e.vore.book.inside[0].kind, VoreKind::Breast);
            assert_eq!(t.me().is_some(), there);
            assert_eq!(t.b.e.vore.book.me.as_ref().and_then(|m| m.kind), there.then_some(VoreKind::Breast));
            t.run(90);
            let book = &t.b.e.vore.book;
            assert_eq!(book.me_digested.get(&VoreKind::Breast).copied(), there.then_some(1));
            assert_eq!((book.awards.contains_key("me_milk"), book.awards.contains_key("me_cum")), (there, false));
        }
    }

    #[test]
    fn whoever_sits_in_their_seat_is_told() {
        for seated in [true, false] {
            let mut t = Two::new(&|s| s.adult.vore.anal.on = true, &|_| ());
            open(&mut t);
            t.b.e.on_param(SEATED, Value::Bool(seated));
            t.a.e.vore_command(VoreCmd::Eat { kind: VoreKind::Anal, name: String::new() });
            t.a.e.near_ate(VoreKind::Anal);
            t.run(10);
            assert_eq!(t.me().is_some(), seated);
        }
    }

    /// What was written to PreyThing, in order.
    fn prey(t: &Two) -> Vec<(&str, bool)> {
        t.b.out.iter().filter_map(|a| if let Action::Osc(OscOut::Param { name, value }) = a { PREY.contains(&name.as_str()).then(|| (name.as_str(), value.as_f32() > 0.5)) } else { None }).collect()
    }

    fn eaten_with(on: bool, allow: &[&str]) -> Two {
        let mut t = Two::new(&|_| (), &|s| s.adult.vore.eaten.prey_thing = on);
        open(&mut t);
        for n in allow {
            t.b.e.on_param(n, Value::Bool(true));
        }
        t.eat();
        t
    }

    #[test]
    fn digestion_goes_on_to_preything() {
        const STAGES: [(&str, bool); 6] = [("StartDigestion", true), ("StartDigestion", false), ("MidDigestion", true), ("MidDigestion", false), ("LateDigestion", true), ("LateDigestion", false)];
        let mut t = eaten_with(true, &["AllowDigestion", "AllowFatal"]);
        let mut told: Vec<(String, bool)> = prey(&t).iter().map(|p| (p.0.to_owned(), p.1)).collect();
        t.run(85);
        told.extend(prey(&t).iter().map(|p| (p.0.to_owned(), p.1)));
        let told: Vec<(&str, bool)> = told.iter().map(|p| (p.0.as_str(), p.1)).collect();
        assert_eq!(told[..6], STAGES);
        assert_eq!(told[6..], [("Digested", true), ("Digested", false)], "for a moment");
        assert_eq!((t.me(), t.b.e.vore.book.me_sum.digested, t.b.e.vore.book.me_sum.eaten), (None, 1, 1));
        // No end without the yes to it.
        let mut t = eaten_with(true, &["AllowDigestion"]);
        t.run(85);
        assert!(prey(&t).contains(&("LateDigestion", false)) && !prey(&t).iter().any(|p| p.0 == "Digested"));
        // Its own numbers aren't ours: half way is not 60 %.
        let mut t = eaten_with(true, &["AllowDigestion"]);
        t.run(46);
        assert!(prey(&t).contains(&("MidDigestion", true)) && (50..60).contains(&t.me().unwrap().1), "{:?}", t.me());
    }

    #[test]
    fn preything_is_left_alone_without_a_yes_and_goes_back_when_it_ends() {
        for (on, allow) in [(false, vec!["AllowDigestion", "AllowFatal"]), (true, vec!["AllowFatal"]), (true, vec!["AllowDigestion", "GetVored"])] {
            let mut t = eaten_with(on, &allow);
            t.run(85);
            assert_eq!(prey(&t), [], "{on} {allow:?}");
        }
        for stop in 0..5 {
            let mut t = eaten_with(true, &["AllowDigestion", "AllowFatal"]);
            t.run(25);
            assert_eq!(prey(&t).last().map(|p| p.1).or(Some(true)), Some(true));
            let extra = match stop {
                0 => t.b.e.set_safe_mode(true),
                1 => t.b.e.set_safety(1, true),
                2 => t.b.e.vore_command(VoreCmd::Left),
                3 => t.b.e.vore_end(),
                _ => {
                    t.b.e.on_param("AllowDigestion", Value::Bool(false));
                    vec![]
                }
            };
            if stop != 3 {
                t.run(1);
            }
            t.b.out.extend(extra);
            assert!(prey(&t).contains(&("StartDigestion", false)), "{stop}: {:?}", prey(&t));
            assert!(!prey(&t).iter().any(|p| p.0 == "Digested"));
        }
    }

    #[test]
    fn letting_out_is_told_too() {
        let mut t = Two::new(&|s| s.adult.vore.digest = false, &|_| ());
        open(&mut t);
        t.eat();
        assert!(t.me().is_some());
        t.a.e.vore_command(VoreCmd::OutAll);
        t.run(8);
        assert_eq!((t.me(), t.b.e.vore.book.me_sum.out), (None, 1));
    }

    #[test]
    fn nobody_is_eaten_or_digested_who_did_not_allow_it() {
        // Not allowed in the menu.
        let mut t = Two::new(&|_| (), &|_| ());
        t.eat();
        assert_eq!(t.me(), None);
        // Not at the mouth: somebody else was eaten.
        let mut t = Two::new(&|_| (), &|_| ());
        open(&mut t);
        t.a.e.on_param("Nyamote/Vore/Oral/In", Value::Bool(true));
        t.run(10);
        assert_eq!((t.me(), t.a.e.vore.book.inside.len()), (None, 1));
        // Each switch on its own.
        for off in [|s: &mut IntegrationSettings| s.nearby.enabled = false, |s: &mut IntegrationSettings| s.nearby.vore = false, |s: &mut IntegrationSettings| s.adult.vore.eaten.on = false] {
            for theirs in [false, true] {
                if theirs && one("x", &[], &off).e.integrations().nearby == all_on() {
                    continue;
                }
                let mut t = if theirs { Two::new(&off, &|_| ()) } else { Two::new(&|_| (), &off) };
                open(&mut t);
                t.eat();
                assert_eq!(t.me(), None);
            }
        }
        // Digestion has a switch of its own: then they only get out at the end.
        let mut t = Two::new(&|_| (), &|s| s.nearby.digest = false);
        open(&mut t);
        t.eat();
        t.run(50);
        assert_eq!(t.me().unwrap().1, 0);
        t.run(40);
        assert_eq!((t.me(), t.b.e.vore.book.me_sum.digested, t.b.e.vore.book.me_sum.out), (None, 0, 1));
    }

    #[test]
    fn names_only_go_out_when_they_may_and_only_match_someone_here() {
        let mut t = Two::new(&|s| s.nearby.name = false, &|_| ());
        open(&mut t);
        t.eat();
        t.run(8);
        assert_eq!(t.me().unwrap().0, "", "Ash didn't say it");
        assert_eq!(t.a.e.vore.book.inside[0].name, "Bo");
        // Bo doesn't keep who is here, so the code means nothing.
        let mut t = Two::new(&|_| (), &|s| s.adult.pregnancy.plan.people = false);
        open(&mut t);
        t.eat();
        assert_eq!(t.me().unwrap().0, "");
    }

    #[test]
    fn milking_treats_and_commands_in_person() {
        let on = |s: &mut IntegrationSettings| {
            s.nearby.kinks = true;
            s.adult.toys.enabled = true;
            let k = &mut s.adult.kink;
            (k.enabled, k.milk.on, k.pet.on, k.feel.on) = (true, true, true, true);
        };
        let kink = |t: &Two| serde_json::to_value(t.b.e.status().integrations.kink).unwrap();
        let mut t = Two::new(&on, &on);
        t.b.e.on_integration(crate::integrations::Event::Toys { source: crate::integrations::ToySource::Intiface, toys: vec![super::super::integ::vibe("bp:0")] }, std::time::Instant::now());
        t.a.e.on_param(DO, Value::Int(0));
        for n in [2, 4] {
            t.a.e.on_param(DO, Value::Int(n));
            t.a.e.on_param(DO, Value::Int(0));
            t.run(8);
        }
        let k = kink(&t);
        assert_eq!((k["treats"].as_u64(), k["commands"].as_u64(), k["doing"].as_str()), (Some(1), Some(1), Some("Kneel")), "{k}");
        assert_eq!(k["last"][0], "Someone close says: Kneel");
        assert!(!t.b.out.iter().any(|a| matches!(a, Action::Toy { .. } | Action::Shock { .. } | Action::Lock(_) | Action::Estim(_))), "never a device");
        // Only for the collar, off, or in Safety mode: nothing.
        let mut close = |f: &dyn Fn(&mut IntegrationSettings), safe: bool| {
            let mut s = t.b.e.integrations().clone();
            f(&mut s);
            t.b.e.set_integrations(s);
            t.b.e.set_safe_mode(safe);
            t.a.e.kink_command(super::super::KinkCmd::Near { n: 2 });
            t.run(8);
            kink(&t)["treats"].as_u64().unwrap()
        };
        assert_eq!(close(&|_| (), false), 2);
        assert_eq!(close(&|_| (), true), 2);
        assert_eq!(close(&|s| s.adult.kink.pet.who = nyamote_protocol::kink::KinkWho::Collar, false), 2);
        assert_eq!(close(&|s| (s.nearby.kinks, s.adult.kink.pet.who) = (false, nyamote_protocol::kink::KinkWho::Everyone), false), 2);
        assert_eq!(close(&|s| s.nearby.kinks = true, false), 3);
    }

    fn finish(t: &mut Two) {
        t.b.e.on_param(SOCKET, Value::Float(0.8));
        t.a.e.on_param(PLUG, Value::Float(0.8));
        t.run(2);
        let mut out = Vec::new();
        t.a.e.sps_said(&mut out, t.now, None);
        t.run(14);
    }

    /// Linked partners tell it through the server first, and their avatars say it after.
    #[test]
    fn a_finish_told_by_the_server_and_the_avatar_is_one() {
        let on = |s: &mut IntegrationSettings| s.nearby.meet = true;
        let mut t = Two::new(&on, &on);
        t.a.e.on_server(ServerMsg::Together { names: vec!["BoN".into()] }, std::time::Instant::now());
        t.b.e.on_server(ServerMsg::Together { names: vec!["AshN".into()] }, std::time::Instant::now());
        t.b.e.on_param(SOCKET, Value::Float(0.8));
        t.a.e.on_param(PLUG, Value::Float(0.8));
        t.run(3);
        let (mut out, now) = (Vec::new(), t.now);
        t.a.e.sps_said(&mut out, now, None);
        let what = out.iter().find_map(|a| if let Action::Server(BridgeMsg::Close { what }) = a { Some(what.clone()) } else { None }).expect("told");
        t.b.e.on_server(ServerMsg::Close { from: "AshN".into(), what }, std::time::Instant::now());
        let wait = |t: &Two| t.b.e.slot().unwrap().wait.as_ref().map(|w| (w.times, w.ml));
        let ml = t.a.e.sps.book.now.as_ref().unwrap().sum.ml.round();
        assert_eq!(wait(&t), Some((1, ml)), "at once");
        t.run(40);
        assert_eq!(wait(&t), Some((1, ml)), "and still one");
        assert_eq!(t.b.e.sps_view(t.now).total.creampies, 1);
        assert_eq!(t.b.e.slot().unwrap().wait.as_ref().unwrap().tries, [["Ash"]], "with the name from VRChat, once it is known");
    }

    #[test]
    fn two_cocks_in_the_same_person_are_two_shots_there() {
        let mut t = Two::new(&|_| (), &|_| ());
        const MORE: &str = "OGB/Pen/Second/PenOthers";
        let mut desc = t.a.e.last.avatar.clone().map(|l| nyamote_protocol::oscquery::AvatarDesc { id: Some(l.id), name: l.name, params: l.params }).unwrap();
        desc.params.push(nyamote_protocol::ParamInfo { name: MORE.into(), kind: ParamKind::Float, value: None, access: nyamote_protocol::Access::Read });
        t.a.e.on_avatar(desc);
        t.run(12);
        t.a.e.on_param(MORE, Value::Float(0.8));
        finish(&mut t);
        t.run(10);
        let (w, ml) = (t.b.e.slot().unwrap().wait.clone().unwrap(), t.a.e.sps.book.now.as_ref().unwrap().sum.ml);
        // The second one is told with a drop more, so that an answer is about one of them.
        assert_eq!((w.times, w.ml), (2, ml.round() + 1.0));
    }

    /// Between the two bridges, as the server does it. Ash finishes in Bo.
    #[derive(Default)]
    struct Between {
        offer: Option<(u32, Carried, Vec<u16>)>,
        id: i64,
        seen: Vec<Carried>,
        /// Lost on the way from now on.
        cut: bool,
    }

    impl Between {
        fn run(&mut self, t: &mut Two, secs: i64) {
            for _ in 0..secs {
                t.run(1);
                for (bo, act) in t.a.out.split_off(0).into_iter().map(|a| (false, a)).chain(t.b.out.split_off(0).into_iter().map(|a| (true, a))) {
                    let Action::Server(m) = act else { continue };
                    let (mut to_a, mut to_b) = (Vec::new(), Vec::new());
                    match m {
                        BridgeMsg::CarryOffer { token, mls, state, .. } if bo => {
                            self.offer = Some((token, state, mls));
                            to_b.push(ServerMsg::CarryCode { token, code: 4711 });
                        }
                        BridgeMsg::CarryHeard { code: 4711, mls, .. } if !bo => {
                            let Some((token, state, _)) = self.offer.take().filter(|o| o.2.iter().any(|m| mls.contains(m))) else { continue };
                            self.id = self.id.max(1);
                            self.seen.push(state.clone());
                            to_b.push(ServerMsg::CarryTaken { token, id: self.id, name: "BoN".into() });
                            to_a.push(ServerMsg::Carry { id: self.id, name: "BoN".into(), new: true, state });
                        }
                        BridgeMsg::CarryState { id, state } if bo && !self.cut => {
                            self.seen.push(state.clone());
                            if state.over() {
                                to_b.push(ServerMsg::CarryEnd { id });
                            }
                            to_a.push(ServerMsg::Carry { id, name: "BoN".into(), new: false, state });
                        }
                        _ => {}
                    }
                    for m in to_a {
                        t.a.e.on_server(m, std::time::Instant::now());
                    }
                    for m in to_b {
                        t.b.e.on_server(m, std::time::Instant::now());
                    }
                }
            }
        }
    }

    fn sharing(chance: Chance) -> impl Fn(&mut IntegrationSettings) {
        move |s| {
            s.nearby.carry = true;
            let p = &mut s.adult.pregnancy.plan;
            (p.sire, p.chance, p.length_min, p.wait_min) = (true, chance, 60, 2);
            s.adult.bodies.insert(super::super::tests::AV.into(), crate::species::Body { species: Some(Species::Dragon), ..Default::default() });
        }
    }

    /// Ash finishes in Bo, who stays close until it is shared.
    fn shared(chance: Chance) -> (Two, Between) {
        let mut t = Two::new(&sharing(chance), &sharing(chance));
        t.b.e.on_param(SOCKET, Value::Float(0.8));
        t.a.e.on_param(PLUG, Value::Float(0.8));
        t.run(2);
        // Never by their own guess, whatever it would be.
        t.a.e.try_tuning(Some(nyamote_protocol::tuning::Tuning { sire: if chance == Chance::Always { 0 } else { 100 }, ..Default::default() }));
        let mut out = Vec::new();
        let now = t.now;
        t.a.e.sps_said(&mut out, now, None);
        t.a.e.sire_said(&mut out, now, None);
        let mut b = Between::default();
        b.run(&mut t, 40);
        assert_eq!(t.a.e.preg.book.others.len(), 1);
        t.b.e.on_param(SOCKET, Value::Float(0.0));
        t.a.e.on_param(PLUG, Value::Float(0.0));
        (t, b)
    }

    #[test]
    fn both_see_the_same_pregnancy_until_the_birth() {
        let (mut t, mut b) = shared(Chance::Always);
        assert_eq!(b.seen[0].stage, CarryStage::Waiting);
        let o = t.a.e.preg_book().others[0].clone();
        assert!(o.shared && !o.known);
        assert_eq!(o.until, t.b.e.slot().unwrap().wait.as_ref().unwrap().until);
        // Far apart now. The answer comes for both at once.
        b.run(&mut t, 120);
        let p = t.b.e.slot().unwrap().now.clone().expect("it took");
        let o = t.a.e.preg_book().others[0].clone();
        assert!(o.known && !o.missed && o.born.is_none());
        assert_eq!(o.due, p.began + p.length);
        assert_eq!((p.kin.other, t.b.e.preg_book().now.unwrap().shared), (Some(Species::Dragon), vec!["BoN".to_owned()]));
        assert_eq!(o.babies, 0, "a surprise for both");
        t.b.e.preg_command(PregCmd::Jump { week: 30.0 });
        b.run(&mut t, 2);
        let o = t.a.e.preg_book().others[0].clone();
        assert_eq!((o.week10, o.babies), (300, p.babies));
        t.b.e.preg_command(PregCmd::Birth);
        b.run(&mut t, 2);
        assert_eq!(b.seen.last().unwrap().stage, CarryStage::Born);
        let o = t.a.e.preg_book().others[0].clone();
        assert_eq!((o.babies, o.born, o.shared), (p.babies, Some(t.b.e.slot().unwrap().past[0].born), false));
        assert!(t.b.e.preg.book.carries.is_empty());
        let kin = |e: &Engine| e.preg.book.kids.iter().map(|k| k.species).collect::<Vec<_>>();
        assert_eq!(kin(&t.a.e).len(), usize::from(p.babies));
        assert_eq!(kin(&t.a.e), kin(&t.b.e));
    }

    #[test]
    fn it_did_not_take_for_both() {
        let (mut t, mut b) = shared(Chance::Never);
        b.run(&mut t, 5);
        let o = t.a.e.preg_book().others[0].clone();
        assert!(o.missed && !o.shared, "{o:?}");
        assert!(t.b.e.preg.book.carries.is_empty() || t.b.e.preg.book.carries[0].state.over());
        assert!(b.seen.iter().all(|s| s.stage == CarryStage::Missed));
    }

    #[test]
    fn turning_it_off_ends_it_and_says_so() {
        let (mut t, _) = shared(Chance::Always);
        let mut s = t.a.e.integrations().clone();
        s.nearby.carry = false;
        t.a.e.set_integrations(s);
        t.run(2);
        assert!(t.a.out.iter().any(|a| matches!(a, Action::Server(BridgeMsg::CarryOff))));
        assert!(t.a.e.preg_book().others.is_empty(), "out of sight");
        // The other one hears of it from the server.
        let id = t.b.e.preg.book.carries[0].id;
        t.b.e.on_server(ServerMsg::CarryEnd { id }, std::time::Instant::now());
        t.run(200);
        assert!(t.b.e.slot().unwrap().now.is_some() && t.b.e.preg.book.carries.is_empty(), "it goes on for the one who carries");
        // The one who carries turns it off or blocks: gone for the other one, and theirs goes on.
        let (mut t, mut b) = shared(Chance::Always);
        b.run(&mut t, 125);
        assert!(t.a.e.preg_book().others[0].known);
        t.a.e.on_server(ServerMsg::CarryEnd { id: 1 }, std::time::Instant::now());
        assert!(t.a.e.preg_book().others.is_empty() && t.b.e.slot().unwrap().now.is_some());
        // On along with the finishes, unless the wearer turned it off. Then nothing goes to the server.
        assert!(NearbySettings::default().carry && serde_json::from_str::<NearbySettings>(r#"{"finish":true}"#).unwrap().carry);
        let mut t = Two::new(&|s| s.nearby.carry = false, &|s| s.nearby.carry = false);
        finish(&mut t);
        t.run(20);
        assert!(t.a.out.iter().chain(&t.b.out).all(|a| !matches!(a, Action::Server(BridgeMsg::CarryOffer { .. } | BridgeMsg::CarryHeard { .. }))));
    }

    #[test]
    fn a_new_connection_catches_up_on_both_sides() {
        let (mut t, mut b) = shared(Chance::Always);
        b.cut = true;
        b.run(&mut t, 125);
        assert!(!t.a.e.preg_book().others[0].known, "nothing by itself");
        b.cut = false;
        t.b.e.on_disconnected(super::super::Link::Connecting);
        t.b.e.on_connected();
        t.a.e.on_disconnected(super::super::Link::Connecting);
        t.a.e.on_connected();
        t.run(1);
        assert!(t.a.out.iter().any(|a| matches!(a, Action::Server(BridgeMsg::CarryHello { ids }) if ids == &[1])));
        assert!(t.b.out.iter().any(|a| matches!(a, Action::Server(BridgeMsg::CarryState { id: 1, state }) if state.stage == CarryStage::Pregnant)));
    }

    #[test]
    fn a_lost_finish_is_said_again_and_counts_once() {
        for lost in [true, false] {
            let mut t = Two::new(&|_| (), &|_| ());
            t.b.e.on_param(SOCKET, Value::Float(0.8));
            t.a.e.on_param(PLUG, Value::Float(0.8));
            t.run(2);
            let now = t.now;
            t.a.e.sps_said(&mut Vec::new(), now, None);
            for _ in 0..70 {
                t.run(1);
                // The first time nothing gets there, or no answer comes back.
                if t.now - now < 20_000 {
                    if lost { t.b.air.clear() } else { t.a.air.clear() }
                }
            }
            let w = t.b.e.slot().unwrap().wait.clone().expect("it got there");
            assert_eq!((w.times, w.ml), (1, t.a.e.sps.book.now.as_ref().unwrap().sum.ml.round()), "{lost}");
        }
    }

    #[test]
    fn someone_next_to_them_offers_and_answers_nothing() {
        let mut t = Two::new(&sharing(Chance::Always), &sharing(Chance::Always));
        t.a.e.on_param(PLUG, Value::Float(0.8));
        t.run(2);
        let now = t.now;
        t.a.e.sps_said(&mut Vec::new(), now, None);
        t.run(30);
        assert!(!t.b.out.iter().any(|a| matches!(a, Action::Server(BridgeMsg::CarryOffer { .. }))));
    }

    #[test]
    fn finishing_inside_brings_the_amount_and_the_name() {
        let mut t = Two::new(&|_| (), &|_| ());
        finish(&mut t);
        let w = t.b.e.slot().unwrap().wait.clone().expect("it may have taken");
        let ml = t.a.e.sps.book.now.as_ref().unwrap().sum.ml;
        assert_eq!((w.times, w.ml), (1, ml.round()));
        assert_eq!(w.tries, [["Ash".to_owned()]]);
        // Off on either side, or nobody in them.
        for (a, b, socket) in [(false, true, 0.8), (true, false, 0.8), (true, true, 0.0)] {
            let mut t = Two::new(&|s| s.nearby.finish = a, &|s| s.nearby.finish = b);
            t.b.e.on_param(SOCKET, Value::Float(socket));
            t.a.e.on_param(PLUG, Value::Float(0.8));
            t.run(2);
            t.a.e.sps_said(&mut Vec::new(), t.now, None);
            t.run(14);
            assert!(t.b.e.slot().is_none_or(|s| s.wait.is_none()), "{a} {b} {socket}");
        }
    }

    /// Thrusts, then deep and still, then out, on both sides at once.
    fn together(t: &mut Two, say: bool) {
        for _ in 0..12 {
            for d in [0.9, 0.3, 0.9, 0.3] {
                t.b.e.on_param(SOCKET, Value::Float(d));
                if say {
                    t.a.e.on_param(PLUG, Value::Float(d));
                }
                t.ms(250);
            }
        }
        for d in [0.9, 0.0] {
            t.b.e.on_param(SOCKET, Value::Float(d));
            if say {
                t.a.e.on_param(PLUG, Value::Float(d));
            }
            t.ms(6_000);
        }
    }

    #[test]
    fn names_are_told_during_sex_and_rarely() {
        let mut t = Two::new(&|_| (), &|s| s.adult.pregnancy.plan.sire = true);
        t.a.e.on_param(PLUG, Value::Float(0.8));
        t.b.e.on_param(SOCKET, Value::Float(0.8));
        t.run(30);
        assert_eq!((t.b.e.near_in_me(), t.a.e.near_in_them()), (vec!["Ash".to_owned()], vec!["Bo".to_owned()]));
        assert_eq!(t.b.e.near_in_them(), ["Ash", "Cy"], "the other way round is everyone here");
        // Then silence for two minutes.
        t.run(80);
        assert!(!t.a.out.iter().chain(&t.b.out).any(|a| matches!(a, Action::Osc(OscOut::Param { name, .. }) if name.starts_with(OUT))));
        // Another instance forgets them.
        t.b.e.on_instance(crate::vrclog::Instance::Private);
        assert!(t.b.e.nearby.with[IN_ME].names.is_empty());
        // Not without contact, without the switch, or when the wearer doesn't save who is there.
        for case in 0..4 {
            let mut t = Two::new(&|s| s.nearby.name = case != 0, &|s| (s.nearby.enabled, s.adult.pregnancy.plan.people) = (case != 1, case != 2));
            t.a.e.on_param(PLUG, Value::Float(0.8));
            t.b.e.on_param(SOCKET, Value::Float(if case == 3 { 0.0 } else { 0.8 }));
            t.run(30);
            assert!(!t.b.e.near_in_me().contains(&"Ash".to_owned()) || t.b.e.near_in_me().len() == 2, "{case}");
            assert!(t.b.e.nearby.with[IN_ME].names.is_empty(), "{case}");
        }
    }

    #[test]
    fn a_finish_that_was_guessed_first_gets_the_name_and_the_amount_once() {
        let mut t = Two::new(&|s| s.adult.pregnancy.plan.sire = true, &|_| ());
        // Bo's side guesses by itself, before Ash's avatar says it.
        together(&mut t, true);
        t.run(20);
        let ml = t.a.e.sps.book.with_now().total.ml.round();
        let w = t.b.e.slot().unwrap().wait.clone().unwrap();
        assert_eq!((w.times, w.ml, w.tries.clone()), (1, ml, vec![vec!["Ash".to_owned()]]));
        let sum = t.b.e.sps.book.with_now().total;
        assert_eq!((sum.creampies, sum.taken), (1, ml));
        let other = &t.a.e.preg.book.others[0];
        assert_eq!((other.name.as_deref(), other.guessed, other.people.len(), other.times), (Some("Bo"), true, 1, 1), "only a suggestion");
    }

    #[test]
    fn a_late_name_and_amount_go_into_the_question_too() {
        use crate::finish::Came;
        for yes in [true, false] {
            let mut t = Two::new(&|_| (), &|s| s.adult.pregnancy.plan.came = Came::Ask);
            together(&mut t, true);
            t.run(20);
            assert!(t.b.e.slot().is_none_or(|s| s.wait.is_none()) && t.b.e.sps.book.with_now().total.creampies == 0);
            t.b.e.preg_command(PregCmd::Came { yes, mine: false });
            let ml = t.a.e.sps.book.with_now().total.ml.round();
            let wait = t.b.e.slot().and_then(|s| s.wait.clone());
            assert_eq!(wait.map(|w| (w.times, w.ml, w.tries)), yes.then(|| (1, ml, vec![vec!["Ash".to_owned()]])));
            let sum = t.b.e.sps.book.with_now().total;
            assert_eq!((sum.creampies, sum.taken), if yes { (1, ml) } else { (0, 0.0) });
        }
    }

    #[test]
    fn a_name_right_after_a_guess_takes_the_place_of_everyone_here() {
        let mut t = Two::new(&|_| (), &|s| s.adult.pregnancy.plan.sire = true);
        // Only Bo's side feels anything, so nothing was said yet.
        together(&mut t, false);
        let tries = |t: &Two| t.b.e.slot().unwrap().wait.clone().unwrap().tries;
        assert_eq!(tries(&t), [["Ash", "Cy"]]);
        let cfg = t.b.e.integrations().nearby.clone();
        let mut hear = |s| t.b.e.near_heard(&mut Vec::new(), &cfg, s);
        // The wearer's own name, someone who isn't here, and then two who are: the first counts.
        for n in ["Bo", "Zed", "Ash", "Cy"] {
            hear(Signal::Inside(code(n)));
        }
        assert_eq!(tries(&t), [["Ash"]]);
        // Later it is not about that one any more.
        t.run(70);
        t.b.e.near_heard(&mut Vec::new(), &cfg, Signal::Inside(code("Cy")));
        assert_eq!(tries(&t), [["Ash"]]);
    }

    #[test]
    fn a_hand_on_the_belly_gets_a_kick_and_moves_nothing_else() {
        let mut t = Two::new(&|_| (), &|_| ());
        let touch = |t: &mut Two| {
            t.b.e.on_param(BELLY, Value::Bool(true));
            t.run(1);
            t.b.e.on_param(BELLY, Value::Bool(false));
            let patted = t.b.e.preg.moves.patted();
            t.run(8);
            patted
        };
        assert!(!touch(&mut t), "not pregnant");
        t.b.e.preg_command(PregCmd::Start { week: 8.0 });
        assert!(!touch(&mut t), "too early to feel");
        t.b.e.preg_command(PregCmd::Stop);
        t.b.e.preg_command(PregCmd::Start { week: 25.0 });
        assert!(touch(&mut t));
        let mut s = t.b.e.integrations().clone();
        s.nearby.belly = false;
        t.b.e.set_integrations(s);
        assert!(!touch(&mut t));
    }

    #[test]
    fn a_safety_trigger_silences_it_and_the_server_hears_nothing_of_it() {
        let mut t = Two::new(&|_| (), &|_| ());
        t.a.e.safety = 1;
        finish(&mut t);
        assert!(t.b.e.slot().is_none_or(|s| s.wait.is_none()));
        t.a.e.safety = 0;
        t.a.e.near_say(Signal::Struggle);
        t.run(1);
        assert!((0..8).any(|i| t.a.e.near_on(&format!("{OUT}{i}"))));
        for x in [&mut t.a, &mut t.b] {
            if let Some(Action::Server(BridgeMsg::Params { changes })) = x.e.flush() {
                assert!(!changes.keys().any(|n| n.starts_with("Nyamote/Near/")), "{changes:?}");
            }
        }
        // The contacts go off when it is switched off half way.
        let mut s = t.a.e.integrations().clone();
        s.nearby.enabled = false;
        t.a.e.set_integrations(s);
        t.run(2);
        assert!(!(0..8).any(|i| t.a.e.near_on(&format!("{OUT}{i}"))));
    }
}
