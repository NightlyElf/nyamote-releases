//! Hypnosis, spanking, scent, marks, cum drunk, showing off, slime, wax and the bladder. All of them only change how the
//! avatar looks and how aroused it is; for a slap and hot wax the wearer can let devices move too, see [`super::touch`].
//! What was found on the avatar comes back when it ends, and what a viewer started ends when they leave.

use std::collections::BTreeMap;

use nyamote_protocol::kink::{Bladder, KinkAct, KinkStatus, KinkWho, Scent, Skin, Slime, Trance, TranceNow, CLAIMED};
use nyamote_protocol::value::Value;
use serde::{Deserialize, Serialize};

use super::super::hold::Who;
use super::super::look::{Found, Shine};
use super::super::{plain, Action, Engine};
use super::touch::share;
use super::{pct, KinkSettings, IN};
use crate::integrations::vest::{At, VestCmd};
use crate::kink::{Felt, Hurt};
use crate::kinky::{urge, Drip, Look, Mark, Place, SLAPS};
use crate::spstats::day_of;

const OURS: &str = "Nyamote/Kink/";
/// After an avatar is loaded its values come one by one.
const LOADS: i64 = 1_000;
/// One slap or drop in so long.
const SLAP_GAP: i64 = 150;
/// The e-stim box runs this long for one.
const HIT_ESTIM: i64 = 300;
/// A mouth is gone after so long without a sign.
const LET_GO: i64 = 500;
/// Several signs within this long are one finish.
const ONCE: i64 = 15_000;
/// A hug that marks them, and how long until the next one can.
const HUG: i64 = 10_000;
const HUG_GAP: i64 = 300_000;
/// Slime takes this many times as long to let go.
const SLOWER: f64 = 2.0;
/// Out of it, and it doesn't come back for so long.
const FREED: i64 = 60_000;
/// Drink a glass.
const GLASS: f64 = 0.15;
/// From full to empty.
const EMPTIES: f64 = 10_000.0;
/// Too full for this long, and it goes by itself.
const CANT: i64 = 60_000;
/// Blush, drool and heart eyes come from here on.
const DAZE: [(Look, f64); 3] = [(Look::Blush, 0.1), (Look::Drool, 0.45), (Look::Hearts, 0.75)];
/// A usual load makes them this drunk.
const SIP: f64 = 0.35;

/// For the window.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct MoreLive {
    /// What each moves on this avatar, without VRCFury's number.
    pub found: BTreeMap<Look, Vec<String>>,
    /// The avatar feels hands at the butt, a mouth, and wax.
    /// What feels a hand on the butt.
    pub slaps: Option<String>,
    pub mouth: bool,
    pub drips: bool,
    pub trance: Option<TranceLive>,
    /// Percent.
    pub red: u8,
    pub spanks: u32,
    pub today: u32,
    /// Where, what, and until when.
    pub marks: Vec<(Place, Mark, i64)>,
    pub scented: u8,
    pub scent_until: i64,
    pub scent_by: String,
    pub drunk: u8,
    pub exposed: bool,
    pub slime: u8,
    pub wax: Vec<Drip>,
    pub bladder: u8,
    pub urge: u8,
    pub hold: bool,
    pub goes: bool,
    pub accidents: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct TranceLive {
    pub until: i64,
    pub pct: u8,
}

/// One thing to try.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Try {
    Slap,
    Lips,
    Hickey,
    Bite,
    Wax,
    /// A usual load inside.
    Load,
}

#[derive(Debug, Clone, Copy)]
struct Under {
    from: i64,
    until: i64,
    /// A viewer began it, so it ends when they leave.
    viewer: bool,
}

#[derive(Debug, Default)]
pub(super) struct More {
    pub live: MoreLive,
    found: BTreeMap<Look, Found>,
    pub shine: Shine,
    avatar: String,
    loaded: Option<i64>,
    /// Sensors that just went on, until the next tick.
    hits: Vec<String>,
    slapped: i64,
    dripped: i64,
    trance: Option<Under>,
    /// Since when a mouth is there, and when it was last seen.
    mouths: BTreeMap<Place, (i64, i64)>,
    hug: Option<i64>,
    hugged: i64,
    came_in: i64,
    /// Who the last one was, only when their own bridge said it.
    by: String,
    /// The last one with a name, and how often in a row.
    theirs: (String, u8),
    named: i64,
    drunk: f64,
    exposed: bool,
    slime: f64,
    /// A viewer holds them, or the wearer tries it.
    held: Option<bool>,
    /// The wearer got out of everything, or woke up: for a while nobody else starts it again.
    freed: i64,
    woke: i64,
    /// Who could start a trance, slime and "Hold it" until now.
    who: [u8; 3],
    wax: BTreeMap<Drip, i64>,
    hold: bool,
    /// How full it was when it began to go.
    goes: Option<i64>,
    full_since: Option<i64>,
    urge: u8,
    at: i64,
    heat: bool,
}

/// How the body was before a test.
pub(in crate::engine) struct MoreKept {
    drunk: f64,
    slime: f64,
    wax: BTreeMap<Drip, i64>,
    by: String,
    theirs: (String, u8),
    came_in: i64,
    named: i64,
}

impl Engine {
    /// A hand on the butt: what the wearer picked, or a name we know.
    fn slaps(&self, name: &str) -> bool {
        match self.kink_cfg().more.spank.sensor.trim() {
            "" => SLAPS.contains(&plain(name)),
            own => name == own || plain(name) == plain(own),
        }
    }

    fn more_has(&self, name: &str) -> bool {
        self.avatar.as_ref().is_some_and(|a| a.params.contains_key(name))
    }

    /// The avatar or the settings changed.
    pub(super) fn more_refresh(&mut self, cfg: &KinkSettings) {
        let m = &mut self.kink.more;
        m.found.clear();
        if let Some(a) = self.avatar.as_ref().filter(|_| cfg.enabled) {
            if a.id != m.avatar {
                (m.avatar, m.loaded) = (a.id.clone(), None);
                m.shine.lit.clear();
            }
            for look in Look::ALL.into_iter().filter(|l| l.on(&cfg.more)) {
                let ours = look.ours().filter(|(n, k)| a.params.get(*n).is_some_and(|p| p.kind == *k && p.access.writable()));
                let picked = cfg.more.picks.get(&look).map(|p| p.trim()).filter(|p| !p.is_empty());
                let f = match (picked, ours) {
                    (Some(p), _) => Found::pick(a, p, OURS),
                    (None, Some((n, k))) => {
                        let mut f = Found::default();
                        f.add(n, k);
                        f
                    }
                    (None, None) => Found::by_name(&look.words(), a.params.values()),
                };
                m.found.insert(look, f);
            }
        }
        m.shine.keep(m.found.values());
        // Fewer people may do it now, so what a viewer began ends. The holder can start again.
        let who = [(cfg.more.trance.on, cfg.more.trance.who), (cfg.more.slime.on, cfg.more.slime.who), (cfg.more.bladder.on, cfg.more.bladder.who)].map(|(on, who)| match who {
            KinkWho::Collar if on && cfg.enabled => 1,
            KinkWho::Everyone if on && cfg.enabled => 2,
            _ => 0,
        });
        let was = std::mem::replace(&mut m.who, who);
        if was.iter().zip(who).any(|(was, is)| is < *was) {
            self.more_left();
        }
    }

    pub(super) fn more_loaded(&mut self) {
        let m = &mut self.kink.more;
        (m.loaded, m.hug) = (None, None);
        m.hits.clear();
        m.mouths.clear();
        m.shine.lit.clear();
    }

    /// A value from VRChat. A touch may be shorter than a tick, so its start is kept.
    pub(in crate::engine) fn more_param(&mut self, name: &str, before: Option<Value>, value: Value) {
        let felt = self.slaps(name) || Drip::ALL.iter().any(|d| d.felt() == name);
        if felt && value.as_f32() > 0.5 && before.is_some_and(|b| b.as_f32() <= 0.5) && self.kink.more.hits.len() < 16 {
            self.kink.more.hits.push(plain(name).to_owned());
        }
    }

    /// Someone finished in the wearer, noticed in one way or another.
    pub(in crate::engine) fn more_came_in(&mut self, ml: Option<f64>) {
        let c = &self.kink_cfg().more;
        let (on, scent, drunk) = (self.kink_cfg().enabled, c.scent.clone(), c.drunk.on);
        let now = self.kink.now;
        if !on || self.body_quiet() || (0..ONCE).contains(&(now - self.kink.more.came_in)) {
            return;
        }
        self.kink.more.came_in = now;
        if drunk {
            let much = ml.filter(|m| m.is_finite()).map_or(1.0, |m| (m / self.tune().ml.max(0.1)).clamp(0.25, 2.0));
            self.kink.more.drunk = (self.kink.more.drunk + SIP * much).min(1.0);
        }
        if scent.on {
            self.scent_put(now);
        }
        self.kink.changed = true;
    }

    fn scent_put(&mut self, now: i64) {
        let cfg = self.kink_cfg().more.scent.clone();
        let m = &mut self.kink.more;
        // Nobody knows whose it is, and a panel never shows a guess.
        m.by.clear();
        if self.kink.book.more.scented == 0 {
            m.theirs = Default::default();
        }
        self.kink.book.more.scent(&cfg, now);
        self.kink.changed = true;
    }

    /// The bridge of a linked partner said that they finished in the wearer just now.
    pub(in crate::engine) fn scent_name(&mut self, who: &str) {
        let (now, on) = (self.kink.now, self.kink_cfg().is(|c| c.more.scent.on));
        let (m, b) = (&mut self.kink.more, &mut self.kink.book.more);
        if !on || b.scented == 0 || m.named == m.came_in || !(0..ONCE).contains(&(now - m.came_in)) {
            return;
        }
        m.named = m.came_in;
        // Someone else's now, or theirs once more.
        let times = if m.theirs.0 == who { m.theirs.1.saturating_add(1).min(99) } else { 1 };
        (m.by, m.theirs, b.scented) = (who.to_owned(), (who.to_owned(), times), times);
        self.kink.changed = true;
    }

    /// How strong someone else's scent is on them, 0 to 1. Shown by the musk of the avatar.
    pub(in crate::engine) fn scent_level(&self, now: i64) -> f64 {
        let b = &self.kink.book.more;
        let c = self.kink_cfg();
        if !c.is(|c| c.more.scent.on) || b.scented == 0 || now >= b.scent_until {
            return 0.0;
        }
        let left = (b.scent_until - now) as f64 / c.more.scent.long() as f64;
        (0.2 + 0.15 * f64::from(b.scented.min(CLAIMED))) * (left * 4.0).min(1.0)
    }

    pub(super) fn trance_start(&mut self, out: &mut Vec<Action>, viewer: bool) {
        let cfg = &self.kink_cfg().more.trance;
        if !self.kink_cfg().is(|c| c.more.trance.on) || self.kink.more.trance.is_some() || self.body_quiet() {
            return;
        }
        let now = self.kink.now;
        self.kink.more.trance = Some(Under { from: now, until: now + cfg.long(), viewer });
        self.kink.changed = true;
        if !viewer {
            self.kink_news(out, 0, "Trance", "You sink into a trance.".into());
        }
    }

    pub(super) fn trance_end(&mut self) {
        if self.kink.more.trance.take().is_some() {
            (self.kink.changed, self.kink.shown_at) = (true, 0);
        }
    }

    /// The wearer wakes up by themself.
    pub(super) fn trance_wake(&mut self) {
        self.trance_end();
        self.kink.more.woke = self.kink.now;
    }

    /// The wearer's own way out lasts for a while, whatever viewers do. What the wearer starts themself still works.
    fn got_out(&self, at: i64) -> bool {
        (0..FREED).contains(&(self.kink.now - at))
    }

    /// The wearer gets out of everything that has them.
    pub(super) fn more_free(&mut self) {
        self.trance_end();
        let m = &mut self.kink.more;
        (m.held, m.slime, m.freed, m.hold) = (None, 0.0, self.kink.now, false);
        self.kink.changed = true;
    }

    /// Whoever could start something left, or can't any more.
    pub(super) fn more_left(&mut self) {
        if self.kink.more.trance.is_some_and(|t| t.viewer) {
            self.trance_end();
        }
        let m = &mut self.kink.more;
        m.held = m.held.filter(|v| !v);
        self.kink.changed |= std::mem::take(&mut m.hold);
    }

    /// What a viewer does.
    pub(super) fn more_act(&mut self, out: &mut Vec<Action>, name: &str, act: KinkAct) -> Option<String> {
        let (freed, woke) = (self.got_out(self.kink.more.freed), self.got_out(self.kink.more.woke));
        Some(match act {
            KinkAct::Slime { on: true } | KinkAct::Bladder { hold: true } | KinkAct::Trance if freed => return None,
            KinkAct::Trance if woke => return None,
            KinkAct::Trance => {
                self.trance_start(out, true);
                format!("{name} put you in a trance")
            }
            KinkAct::Wake => {
                self.trance_end();
                format!("{name} woke you up")
            }
            KinkAct::Slime { on } => {
                self.kink.more.held = on.then_some(true);
                if on {
                    format!("{name} holds you in it")
                } else {
                    format!("{name} lets you go")
                }
            }
            KinkAct::Bladder { hold: true } => {
                self.kink.more.hold = true;
                format!("{name} says: Hold it")
            }
            KinkAct::Bladder { hold: false } => {
                self.bladder_go(out, false);
                format!("{name} lets you go to the toilet")
            }
            _ => return None,
        })
    }

    pub(super) fn slime_hold(&mut self, on: bool) {
        if self.kink_cfg().is(|c| c.more.slime.on) {
            let m = &mut self.kink.more;
            if !on && m.held == Some(true) {
                m.freed = self.kink.now;
            }
            m.held = on.then_some(false);
        }
    }

    pub(super) fn bladder_drink(&mut self) {
        if self.kink_cfg().is(|c| c.more.bladder.on) {
            let b = &mut self.kink.book.more;
            b.bladder = (b.bladder + GLASS).min(1.0);
        }
    }

    pub(super) fn bladder_go(&mut self, out: &mut Vec<Action>, accident: bool) {
        let m = &mut self.kink.more;
        if !self.integ.settings.adult.kink.is(|c| c.more.bladder.on) || m.goes.is_some() || self.kink.book.more.bladder <= 0.0 {
            return;
        }
        (m.goes, m.hold, m.full_since) = (Some(self.kink.now), false, None);
        self.kink.changed = true;
        if accident {
            let b = &mut self.kink.book.more;
            b.accidents = b.accidents.saturating_add(1);
            self.kink_news(out, 0, "Too late", "You couldn't hold it.".into());
        }
    }

    pub(super) fn more_clean(&mut self) {
        let (m, b) = (&mut self.kink.more, &mut self.kink.book.more);
        b.marks.clear();
        (b.red, b.scented, b.scent_until, m.drunk) = (0.0, 0, 0, 0.0);
        m.by.clear();
        m.theirs = Default::default();
        m.wax.clear();
    }

    /// Up to where arousal climbs by any of it.
    pub(super) fn more_arousal(&self) -> Option<f32> {
        let c = &self.kink_cfg().more;
        if !self.kink_cfg().enabled || self.body_quiet() {
            return None;
        }
        let red = self.kink.book.more.red as f32;
        let slapped = (c.spank.on && c.spank.arousal && red > 0.0).then_some(0.3 + 0.5 * red);
        let seen = (c.exposed.on && self.kink.more.exposed).then(|| {
            let viewers = if c.exposed.viewers { self.status.viewers.len().min(20) as f32 * 0.1 } else { 0.0 };
            let close = if c.exposed.close && self.someone_close() { 0.3 } else { 0.0 };
            (viewers + close).min(f32::from(c.exposed.most.min(90)) / 100.0)
        });
        slapped.into_iter().chain(seen.filter(|s| *s > 0.0)).reduce(f32::max)
    }

    /// Only what our package feels: VRChat doesn't say how many people are around.
    fn someone_close(&self) -> bool {
        let is = |n: &str, from: f32| self.avatar_value(n).is_some_and(|v| v.as_f32() > from);
        is("Nyamote/Feet/Near", 0.3) || ["Nyamote/Touch/Hug", "Nyamote/Touch/HeadPat", "Nyamote/Touch/Boop"].into_iter().any(|n| is(n, 0.5))
    }

    /// A slap or a drop of wax, on the devices that may.
    fn more_hit(&mut self, out: &mut Vec<Action>, hurt: &Hurt, hard: u8, at: At, what: Felt) {
        self.touch_vest(out, hurt, VestCmd::Press { at, level: hard, ms: 250 });
        if hurt.toys && self.kink.buzz.is_none() && self.devices_allowed() && !self.denied() && self.touch_runs(self.kink.now) {
            self.kink_run(out, share(hurt.toys_power, hard), Some(what), |f| (f == "Vibrate").then_some(1.0));
        }
        if hurt.estim {
            self.feet_estim(out, share(hurt.estim_power, hard), HIT_ESTIM);
        }
        self.touch_shock(out, hurt, hard);
    }

    /// The wearer turned off what shows it, in their own menu.
    fn more_lost(&self, look: Look) -> bool {
        let Some((a, f)) = self.avatar.as_ref().zip(self.kink.more.found.get(&look)) else { return false };
        f.toggles.iter().any(|n| self.kink.more.shine.lit.contains(n) && self.holds.lost(Who::Kinky, a, n) && a.values.get(n).is_some_and(|v| v.as_f32() <= 0.5))
    }

    /// Called every ~50 ms.
    pub(super) fn more_tick(&mut self, out: &mut Vec<Action>, cfg: &KinkSettings, deepest: f32) {
        let now = self.kink.now;
        let c = &cfg.more;
        let dt = (now - std::mem::replace(&mut self.kink.more.at, now)).clamp(0, 1_000) as f64;
        let hits = std::mem::take(&mut self.kink.more.hits);
        let quiet = !cfg.enabled || self.body_quiet();
        let ready = !quiet && self.avatar.is_some() && now - *self.kink.more.loaded.get_or_insert(now) >= LOADS;
        let heat = self.kink.heat;
        if !std::mem::replace(&mut self.kink.more.heat, heat) && heat && c.trance.heat {
            self.trance_start(out, false);
        }
        // Hands and wax.
        for hit in hits.into_iter().filter(|_| ready) {
            if let Some(d) = Drip::ALL.into_iter().find(|d| d.felt() == hit) {
                if c.wax.on {
                    self.kink.more.wax.insert(d, now);
                    if (0..SLAP_GAP).contains(&(now - self.kink.more.dripped)) {
                        continue;
                    }
                    self.kink.more.dripped = now;
                    let at = match d {
                        Drip::Chest | Drip::Back => At::Chest,
                        Drip::Belly => At::Belly,
                    };
                    self.more_hit(out, &c.wax.hurt, 70, at, Felt::Wax);
                }
            } else if c.spank.on && !(0..SLAP_GAP).contains(&(now - self.kink.more.slapped)) {
                self.kink.more.slapped = now;
                self.kink.book.more.spank(day_of(now));
                self.kink.changed = true;
                self.more_hit(out, &c.spank.hurt, 100, At::Low, Felt::Slap);
            }
        }
        // Mouths.
        for at in Place::ALL {
            let there = ready && c.marks.on && self.avatar_value(at.felt()).is_some_and(|v| v.as_f32() > 0.5);
            let m = &mut self.kink.more;
            if there {
                let from = m.mouths.entry(at).or_insert((now, now));
                from.1 = now;
                let long = now - from.0;
                if let Some(mark) = c.marks.after(long) {
                    if self.kink.book.more.mark(at, mark, now) {
                        self.kink.changed = true;
                    }
                }
            } else if m.mouths.get(&at).is_some_and(|m| !(0..LET_GO).contains(&(now - m.1))) {
                m.mouths.remove(&at);
            }
        }
        // A long hug.
        let hugs = ready && c.scent.on && c.scent.hugs && self.avatar_value("Nyamote/Touch/Hug").is_some_and(|v| v.as_f32() > 0.5);
        let m = &mut self.kink.more;
        m.hug = hugs.then(|| m.hug.unwrap_or(now));
        if m.hug.is_some_and(|f| now - f >= HUG) && !(0..HUG_GAP).contains(&(now - m.hugged)) {
            m.hugged = now;
            self.scent_put(now);
        }
        // Trance.
        let over = self.kink.more.trance.is_some_and(|t| !(t.from..t.until).contains(&now)) || !c.trance.on;
        let lost = self.more_lost(Look::Trance);
        if self.kink.more.trance.is_some() && (over || quiet || lost) {
            if lost { self.trance_wake() } else { self.trance_end() }
            if over && !quiet {
                self.kink_news(out, 0, "Trance", "You wake up.".into());
            }
        }
        // Slime.
        if self.more_lost(Look::Slime) {
            self.more_free();
        }
        let foot = self.kink.feet.live.under.is_some();
        let m = &mut self.kink.more;
        let has = c.slime.on && !quiet && (m.held.is_some() || (c.slime.inside && deepest > IN || c.slime.foot && foot) && !(0..FREED).contains(&(now - m.freed)));
        let full = f64::from(c.slime.secs.clamp(5, 600)) * 1_000.0;
        m.slime = if quiet || !c.slime.on { 0.0 } else { (m.slime + if has { dt / full } else { -dt / (full * SLOWER) }).clamp(0.0, 1.0) };
        if quiet || !c.slime.on {
            m.held = None;
        }
        m.drunk = if c.drunk.on && cfg.enabled { (m.drunk - dt / (f64::from(c.drunk.minutes.clamp(1, 120)) * 60_000.0)).max(0.0) } else { 0.0 };
        m.wax.retain(|_, at| c.wax.on && cfg.enabled && (0..i64::from(c.wax.minutes.clamp(1, 60)) * 60_000).contains(&(now - *at)));
        let exposed = c.exposed.on && cfg.enabled && c.exposed.when.iter().take(crate::kinky::MAX_SHOWN).any(|e| self.is_exposed(e));
        self.kink.changed |= std::mem::replace(&mut self.kink.more.exposed, exposed) != exposed;
        self.bladder_tick(out, cfg, quiet, dt, now);
        self.more_show(out, cfg, quiet, now);
        self.more_live(cfg, now);
    }

    fn is_exposed(&self, e: &crate::kinky::Exposed) -> bool {
        let want = e.param.trim();
        let Some(a) = self.avatar.as_ref().filter(|_| !want.is_empty()) else { return false };
        let name = if a.params.contains_key(want) { Some(want) } else { a.params.keys().find(|n| plain(n) == plain(want)).map(String::as_str) };
        name.and_then(|n| a.values.get(n)).is_some_and(|v| (v.as_f32() > 0.5) != e.off)
    }

    fn bladder_tick(&mut self, out: &mut Vec<Action>, cfg: &KinkSettings, quiet: bool, dt: f64, now: i64) {
        let c = &cfg.more.bladder;
        let on = cfg.enabled && c.on;
        if !on || quiet || self.more_lost(Look::Stream) {
            (self.kink.more.goes, self.kink.more.full_since) = (None, None);
            if !on {
                (self.kink.more.hold, self.kink.more.urge) = (false, 0);
            }
            return;
        }
        if self.kink.more.goes.is_some() {
            let b = &mut self.kink.book.more.bladder;
            *b = (*b - dt / EMPTIES).max(0.0);
            if *b <= 0.0 {
                self.kink.more.goes = None;
                self.kink.changed = true;
            }
            self.kink.more.urge = 0;
            return;
        }
        let full = self.kink.book.more.bladder;
        let is = urge(full);
        let was = std::mem::replace(&mut self.kink.more.urge, is);
        if is > was {
            let text = ["", "You feel your bladder.", "You need to pee.", "You really need to pee.", "You can't hold it much longer."][usize::from(is)];
            self.kink_news(out, 60, "Bladder", text.into());
        }
        let burst = full >= 1.0 && c.accident;
        let m = &mut self.kink.more;
        m.full_since = burst.then(|| m.full_since.unwrap_or(now));
        if m.full_since.is_some_and(|t| now - t >= CANT) {
            self.bladder_go(out, true);
        }
    }

    /// What the avatar shows of all this.
    fn more_show(&mut self, out: &mut Vec<Action>, cfg: &KinkSettings, quiet: bool, now: i64) {
        let deep = self.kink.more.trance.map_or(0.0, |t| cfg.more.trance.deep(now - t.from));
        let b = &self.kink.book.more;
        let marked = |what: Mark| if b.marks.values().any(|m| m.0 == what) { 1.0 } else { 0.0 };
        let m = &mut self.kink.more;
        let level = |look: Look| match look {
            _ if quiet => 0.0,
            Look::Trance => deep,
            Look::Red => b.red,
            Look::Lips => marked(Mark::Lips),
            Look::Hickey => marked(Mark::Hickey),
            Look::Bite => marked(Mark::Bite),
            // Each comes at its own point, and a slider goes on from there.
            Look::Blush | Look::Drool | Look::Hearts => DAZE.iter().find(|d| d.0 == look).filter(|d| m.drunk >= d.1).map_or(0.0, |_| m.drunk),
            Look::Slime => (m.slime * 5.0).ceil() / 5.0,
            Look::Wax => if m.wax.is_empty() { 0.0 } else { 1.0 },
            Look::Stream => if m.goes.is_some() { 1.0 } else { 0.0 },
        };
        let levels: Vec<(&Found, f64)> = m.found.iter().map(|(l, f)| (f, level(*l))).collect();
        let Some(a) = self.avatar.as_mut() else { return };
        m.shine.exact.clear();
        if !quiet {
            let places = Place::ALL.into_iter().filter_map(|p| Some((p.ours()?, b.marks.get(&p)?.0 as i32 as f32)));
            let wax = m.wax.keys().map(|d| (d.ours(), 1.0));
            m.shine.exact = places.chain(wax).filter(|(n, _)| a.params.contains_key(*n)).map(|(n, v)| (n.to_owned(), v)).collect();
        }
        let told = m.shine.show(Who::Kinky, &mut self.holds, a, out, levels.into_iter(), 1.0, now);
        self.tell_server(told);
    }

    fn more_live(&mut self, cfg: &KinkSettings, now: i64) {
        let five = |v: f64| (v * 20.0).round() as u8 * 5;
        let (b, m) = (&self.kink.book.more, &self.kink.more);
        let live = if cfg.enabled {
            MoreLive {
                found: m.found.iter().map(|(l, f)| (*l, f.names())).collect(),
                slaps: self.avatar.iter().flat_map(|a| a.params.keys()).find(|n| self.slaps(n)).cloned(),
                mouth: Place::ALL.iter().any(|p| self.more_has(p.felt())),
                drips: Drip::ALL.iter().any(|d| self.more_has(d.felt())),
                trance: m.trance.map(|t| TranceLive { until: t.until, pct: five(cfg.more.trance.deep(now - t.from)) }),
                red: five(b.red),
                spanks: b.spanks,
                today: b.today(day_of(now)),
                marks: b.marks.iter().map(|(p, (m, at))| (*p, *m, at + cfg.more.marks.long())).collect(),
                scented: b.scented,
                scent_until: b.scent_until,
                scent_by: m.by.clone(),
                drunk: five(m.drunk),
                exposed: m.exposed,
                slime: five(m.slime),
                wax: m.wax.keys().copied().collect(),
                bladder: five(b.bladder),
                urge: urge(b.bladder),
                hold: m.hold,
                goes: m.goes.is_some(),
                accidents: b.accidents,
            }
        } else {
            MoreLive::default()
        };
        if live != m.live {
            self.kink.more.live = live;
            self.kink.shown_at = 0;
        }
    }

    /// For panels.
    pub(super) fn more_status(&self, c: &KinkSettings, s: &mut KinkStatus) {
        let five = |v: f64| pct((v * 20.0).round() / 20.0);
        let (m, b, now) = (&self.kink.more, &self.kink.book.more, self.kink.now);
        let k = &c.more;
        s.trance = k.trance.on.then(|| Trance { who: k.trance.who, now: m.trance.map(|t| TranceNow { until: t.until.div_euclid(1000), pct: five(k.trance.deep(now - t.from)) }) });
        s.slime = k.slime.on.then(|| Slime { who: k.slime.who, pct: five(m.slime), held: m.held.is_some() });
        s.bladder = k.bladder.on.then(|| Bladder { who: k.bladder.who, pct: five(b.bladder), hold: m.hold, goes: m.goes.is_some() });
        s.skin = k.skin().then(|| Skin {
            spanks: (k.spank.on && k.spank.show).then(|| b.today(day_of(now))),
            marks: (k.marks.on && k.marks.show).then_some(b.marks.len() as u8),
            scent: (k.scent.on && k.scent.show && b.scented > 0).then(|| Scent { times: b.scented, by: if k.scent.names && !self.streaming() { m.by.clone() } else { String::new() } }),
            drunk: (k.drunk.on && k.drunk.show).then(|| five(m.drunk)),
            exposed: k.exposed.on && k.exposed.show && m.exposed,
        });
    }

    #[cfg(test)]
    pub(in crate::engine) fn more_check(&self) {
        let (m, b) = (&self.kink.more, &self.kink.book.more);
        assert!([m.drunk, m.slime, b.red, b.bladder].into_iter().all(|v| (0.0..=1.0).contains(&v)), "drunk {}, slime {}, red {}, bladder {}", m.drunk, m.slime, b.red, b.bladder);
        assert!(self.devices_allowed() || !m.trance.is_some_and(|t| t.viewer) && m.held != Some(true) && !m.hold, "a viewer still has them: {:?}, slime {:?}, bladder {}", m.trance, m.held, m.hold);
        assert!(m.who[0] > 0 || !m.trance.is_some_and(|t| t.viewer), "no viewer may start a trance");
        assert!(m.who[1] > 0 || m.held != Some(true), "no viewer may hold them in slime");
        assert!(m.who[2] > 0 || !m.hold, "no viewer may say hold it");
    }

    /// Something to try, also on an avatar without the sensors. False: it is off.
    pub(in crate::engine) fn more_try(&mut self, what: Try) -> bool {
        let c = &self.integ.settings.adult.kink;
        let (now, m) = (self.kink.now, &c.more);
        let on = c.enabled && match what {
            Try::Slap => m.spank.on,
            Try::Lips | Try::Hickey | Try::Bite => m.marks.on,
            Try::Wax => m.wax.on,
            Try::Load => m.drunk.on || m.scent.on,
        };
        let mark = match what {
            Try::Lips => Mark::Lips,
            Try::Hickey => Mark::Hickey,
            Try::Bite => Mark::Bite,
            Try::Slap | Try::Wax => {
                if on {
                    let hit = if what == Try::Slap { SLAPS[0] } else { Drip::Belly.felt() };
                    self.kink.more.hits.push(hit.to_owned());
                }
                return on;
            }
            Try::Load => {
                if on {
                    self.kink.more.came_in = 0;
                    self.more_came_in(None);
                }
                return on;
            }
        };
        if on {
            for at in Place::ALL {
                self.kink.book.more.marks.insert(at, (mark, now));
            }
        }
        on
    }

    /// Before a test, for [`Self::more_back`].
    pub(in crate::engine) fn more_keep(&self) -> MoreKept {
        let m = &self.kink.more;
        MoreKept { drunk: m.drunk, slime: m.slime, wax: m.wax.clone(), by: m.by.clone(), theirs: m.theirs.clone(), came_in: m.came_in, named: m.named }
    }

    /// After a test: only what was there before it. What ended meanwhile stays ended, and a trance goes on.
    pub(in crate::engine) fn more_back(&mut self, was: MoreKept) {
        let m = &mut self.kink.more;
        (m.drunk, m.slime) = (m.drunk.min(was.drunk), m.slime.min(was.slime));
        m.wax = was.wax.into_iter().filter(|(d, _)| m.wax.contains_key(d)).collect();
        (m.by, m.theirs, m.came_in, m.named) = (was.by, was.theirs, was.came_in, was.named);
        m.hits.clear();
        self.kink.changed = true;
    }

    /// The bridge closes, or a try-out ends.
    pub(super) fn more_end(&mut self, out: &mut Vec<Action>) {
        let m = &mut self.kink.more;
        (m.trance, m.held, m.slime, m.drunk, m.goes, m.hold) = (None, None, 0.0, 0.0, None, false);
        m.wax.clear();
        m.hits.clear();
        m.shine.lit.clear();
        m.shine.exact.clear();
        if let Some(a) = self.avatar.as_mut() {
            self.holds.back(Who::Kinky, a, out, |_| true);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use nyamote_protocol::value::ParamKind::{self, Bool, Float, Int};

    use super::super::super::tests::desc_with;
    use super::super::tests::{Rig, TOY};
    use super::super::KinkCmd;
    use super::*;
    use crate::integrations::{Event, ToySource};
    use crate::kink::{Word, WordDoes};
    use crate::kinky::{Exposed, Kinky};

    const SLAP: &str = "Nyamote/Kink/SlapL";
    const NECK: &str = "Nyamote/Kink/MouthNeck";
    const DRIP: &str = "Nyamote/Kink/DripBelly";

    fn worn(names: &[(&str, ParamKind)], change: impl Fn(&mut Kinky)) -> Rig {
        let mut r = Rig::new(|k| change(&mut k.more));
        r.e.on_avatar(desc_with(names));
        for (n, k) in names {
            r.e.on_param(n, match k {
                Bool => Value::Bool(false),
                Int => Value::Int(0),
                Float => Value::Float(0.0),
            });
        }
        r.e.on_integration(Event::Toys { source: ToySource::Intiface, toys: vec![super::super::super::integ::vibe(TOY)] }, Instant::now());
        r.run(2);
        r
    }

    #[test]
    fn another_sensor_can_be_picked_for_slaps_or_none() {
        let mut r = worn(&[(SLAP, Bool), ("VF2_Butt/Hit", Bool)], |k| k.spank.on = true);
        r.run(6);
        let count = |r: &mut Rig, name: &str| {
            let was = r.e.kink.book.more.spanks;
            slap(r, name);
            r.run(2);
            r.e.kink.book.more.spanks - was
        };
        assert_eq!((count(&mut r, SLAP), count(&mut r, "VF2_Butt/Hit")), (1, 0));
        r.change(|k| k.more.spank.sensor = "VF1_Butt/Hit".into());
        assert_eq!((count(&mut r, SLAP), count(&mut r, "VF2_Butt/Hit")), (0, 1));
        r.change(|k| k.more.spank.sensor = "-".into());
        assert_eq!((count(&mut r, SLAP), count(&mut r, "VF2_Butt/Hit")), (0, 0));
    }

    fn slap(r: &mut Rig, name: &str) -> Vec<Action> {
        // Shorter than a tick.
        r.e.on_param(name, Value::Bool(true));
        r.e.on_param(name, Value::Bool(false));
        let mut out = r.tick();
        out.extend(r.run(1));
        out
    }

    fn moves(out: &[Action]) -> [bool; 3] {
        let toy = out.iter().any(|a| matches!(a, Action::Toy { level, .. } if *level > 0.0));
        [toy, out.iter().any(|a| matches!(a, Action::Shock { .. })), out.iter().any(|a| matches!(a, Action::Vest(_)))]
    }

    fn found(look: Look, names: &[(&str, ParamKind)]) -> Vec<String> {
        Found::by_name(&look.words(), desc_with(names).params.iter()).names()
    }

    #[test]
    fn every_known_system_is_found_and_nothing_else() {
        for (look, name, kind) in [
            (Look::Trance, "Pheromone_Breath_Toggle", Bool),
            (Look::Trance, "Pheromone_Breath_Intensity", Float),
            (Look::Trance, "Hypno Clock/Hypnotic Eyes", Bool),
            (Look::Trance, "催眠ギミック", Bool),
            (Look::Red, "AssBlush", Bool),
            (Look::Red, "AssBlush", Float),
            (Look::Lips, "cockDecalKiss", Bool),
            (Look::Lips, "ballDecalKiss", Bool),
            (Look::Lips, "zquine_kisses", Bool),
            (Look::Lips, "zhomo_kiss", Bool),
            (Look::Lips, "SPS/CockLipstick", Bool),
            (Look::Lips, "NSFW/The Horsecock/Effects/LipStick Settings/Kiss Marks on", Bool),
            (Look::Hickey, "キスマーク", Bool),
            (Look::Bite, "Bite Marks", Bool),
            (Look::Blush, "blush.toggle", Bool),
            (Look::Drool, "Mouth/Drool", Bool),
            (Look::Hearts, "HeartEyes", Bool),
            (Look::Hearts, "Ahegao1", Bool),
            (Look::Slime, "Tentacles", Bool),
            (Look::Slime, "LatexAmount", Float),
            (Look::Wax, "Wax Drops On", Bool),
            (Look::Stream, "Piss", Bool),
            (Look::Stream, "Pissing", Bool),
            (Look::Stream, "CanineSheathPiss", Bool),
            (Look::Stream, "Werewolf Junk Menu/Toggle Pissing", Bool),
            (Look::Stream, "Equine Penis Menu/Toggle Pissing", Bool),
            (Look::Stream, "Pee", Bool),
        ] {
            assert_eq!(found(look, &[(name, kind)]), [name], "{look:?}");
            assert_eq!(found(look, &[(&format!("VF12_{name}"), kind)]), [name], "with VRCFury's number");
            let others: Vec<Look> = Look::ALL.into_iter().filter(|l| *l != look && !found(*l, &[(name, kind)]).is_empty()).collect();
            assert!(others.is_empty(), "{name} is also {others:?}");
        }
        let not = [
            ("Pheromone_Breath_Hue", Float), ("Pheromone_Breath_Scale", Float), ("Pheromone_Breath_Sound_Toggle", Bool), ("Pheromone_Breath_Anim_Toggle", Bool), ("Pheromone_Breath_WorldDrop", Bool),
            ("kissDecalEmission", Bool), ("CockLipstickHue", Float), ("CockLipstickBlack", Bool), ("SPS/LipstickEmm", Bool), ("BodyMod/Lipstick", Float), ("SPS/Lipstick Depth", Float),
            ("PissCum Brightness", Float), ("cumpissbrightness", Float), ("Peen", Bool), ("PeenHide", Bool), ("Speed", Float), ("Manticore/Tail/Tentacle", Bool), ("Manticore/Tail/TentacleSPS", Bool),
            ("BallStretcher_Latex", Bool), ("Good", Bool), ("Google", Bool), ("Zparasite_hips", Bool), ("Bite", Bool), ("Kiss", Bool), ("assSlap/toggle", Bool), ("PussyBlush", Bool), ("Heartbeat", Bool),
            ("superneko.realkiss.contact.mouth", Bool), ("Musk", Bool), ("Waxing", Int), ("Goose", Bool), ("Nyamote/Kink/Trance", Float), ("Entrance", Bool), ("Candle Wax Size", Float),
        ];
        for (n, k) in not {
            for l in Look::ALL {
                assert!(found(l, &[(n, k)]).is_empty(), "{n} is no {l:?}");
            }
        }
        assert_eq!(found(Look::Hearts, &[("Ahegao2", Bool), ("Ahegao1", Bool)]), ["Ahegao1"], "one face at a time");
    }

    #[test]
    fn off_at_first_and_nothing_moves() {
        let names = [(SLAP, Bool), (NECK, Bool), (DRIP, Bool), ("Blush", Bool), ("Piss", Bool), ("Pheromone_Breath_Toggle", Bool)];
        let mut r = worn(&names, |_| {});
        r.e.on_param(NECK, Value::Bool(true));
        slap(&mut r, SLAP);
        slap(&mut r, DRIP);
        r.e.kink.more.came_in = 0;
        r.e.more_came_in(Some(20.0));
        for c in [KinkCmd::Trance { on: true }, KinkCmd::Slime { on: true }, KinkCmd::Drink, KinkCmd::Go] {
            r.e.kink_command(c);
        }
        r.run(10);
        for act in [KinkAct::Trance, KinkAct::Wake, KinkAct::Slime { on: true }, KinkAct::Bladder { hold: true }] {
            assert!(r.act(act, true).is_empty(), "{act:?}");
        }
        assert!(["Blush", "Piss", "Pheromone_Breath_Toggle"].into_iter().all(|n| r.val(n) == 0.0));
        let b = &r.e.kink.book.more;
        assert_eq!((b.spanks, b.marks.len(), b.scented, b.bladder), (0, 0, 0, 0.0));
    }

    #[test]
    fn a_trance_by_word_button_heat_and_holder() {
        let names = [("Pheromone_Breath_Toggle", Bool), ("Pheromone_Breath_Intensity", Float)];
        let (on, much) = (names[0].0, names[1].0);
        let mut r = worn(&names, |k| (k.trance.on, k.trance.heat) = (true, true));
        r.change(|k| {
            (k.words.on, k.heat.on) = (true, true);
            k.words.list = vec![Word { phrase: "sleep".into(), does: WordDoes::Trance, ..Word::default() }, Word { phrase: "wake up".into(), does: WordDoes::Wake, ..Word::default() }];
        });
        r.e.on_param(much, Value::Float(0.3));
        r.say(0);
        r.run(2);
        assert!(r.val(on) == 1.0 && (0.15..0.3).contains(&r.val(much)), "it begins softly: {}", r.val(much));
        r.run(180);
        assert!(r.val(much) > 0.99, "deep after three minutes");
        r.say(1);
        r.run(1);
        assert!(r.val(on) == 0.0 && (r.val(much) - 0.3).abs() < 0.01, "the wearer's own again");
        r.e.kink_command(KinkCmd::Trance { on: true });
        r.run(1);
        assert_eq!(r.val(on), 1.0);
        r.run(601);
        assert_eq!(r.val(on), 0.0, "ten minutes");
        r.e.kink_command(KinkCmd::Heat { on: true });
        r.run(1);
        assert_eq!(r.val(on), 1.0, "heat brings one");
        r.e.on_param(on, Value::Bool(false));
        r.run(1);
        assert!(r.e.kink.more.trance.is_none() && r.val(on) == 0.0, "switched off in the menu");
        // The holder.
        assert!(r.act(KinkAct::Trance, false).is_empty(), "only who holds the collar");
        r.act(KinkAct::Trance, true);
        assert!(r.e.kink.more.trance.is_none(), "they just switched it off");
        r.skip(60);
        r.act(KinkAct::Trance, true);
        r.run(1);
        assert_eq!(r.val(on), 1.0);
        r.act(KinkAct::Left, false);
        r.run(1);
        assert_eq!(r.val(on), 0.0, "it ends when they leave");
        // The wearer's own stays, and theirs doesn't outlast the sharing.
        r.say(0);
        r.act(KinkAct::Left, false);
        r.run(1);
        assert_eq!(r.val(on), 1.0);
        for end in [|r: &mut Rig| drop(r.e.set_safe_mode(true)), |r: &mut Rig| drop(r.e.kink_command(KinkCmd::Free { id: None })), |r: &mut Rig| drop(r.e.kink_end())] {
            r.e.set_safe_mode(false);
            r.e.kink_command(KinkCmd::Trance { on: true });
            r.run(1);
            assert_eq!(r.val(on), 1.0);
            end(&mut r);
            r.tick();
            assert_eq!(r.val(on), 0.0);
        }
    }

    #[test]
    fn spanks_count_redden_and_move_only_what_may() {
        let names = [(SLAP, Bool), ("AssBlush", Float), ("assSlap/clapR", Bool)];
        let mut r = worn(&names, |k| (k.spank.on, k.spank.show) = (true, true));
        assert_eq!(moves(&slap(&mut r, SLAP)), [false; 3]);
        slap(&mut r, "assSlap/clapR");
        assert_eq!(r.e.kink.book.more.spanks, 2);
        assert!((r.val("AssBlush") - 0.2).abs() < 0.02);
        r.e.on_param(SLAP, Value::Bool(true));
        r.run(5);
        assert_eq!(r.e.kink.book.more.spanks, 3, "a hand that stays is one");
        r.e.on_param(SLAP, Value::Bool(false));
        assert!((0.43..0.46).contains(&r.e.more_arousal().unwrap()), "0.3 and half of the red");
        r.change(|k| (k.more.spank.hurt.toys, k.more.spank.hurt.shock, k.more.spank.hurt.shocker) = (true, true, "sh1".into()));
        assert_eq!(moves(&slap(&mut r, SLAP)), [true, true, false]);
        r.run(2);
        assert_eq!(moves(&slap(&mut r, SLAP)), [true, false, false], "one shock in ten seconds");
        for stop in [|r: &mut Rig| drop(r.e.set_safe_mode(true)), |r: &mut Rig| drop(r.e.set_sharing(false, nyamote_protocol::bridge::StopReason::Wearer))] {
            r.e.set_safe_mode(false);
            r.e.set_sharing(true, nyamote_protocol::bridge::StopReason::Wearer);
            r.skip(20);
            stop(&mut r);
            assert_eq!(moves(&slap(&mut r, SLAP)), [false; 3]);
        }
        r.e.set_safe_mode(false);
        r.skip(3600);
        r.run(1);
        assert_eq!(r.val("AssBlush"), 0.0, "it faded");
    }

    #[test]
    fn slaps_wax_and_feet_share_one_shock_budget() {
        let names = [(SLAP, Bool), (DRIP, Bool)];
        let mut r = worn(&names, |k| {
            (k.spank.on, k.wax.on) = (true, true);
            for h in [&mut k.spank.hurt, &mut k.wax.hurt] {
                (h.shock, h.shocker) = (true, "sh1".into());
            }
        });
        let mut n = 0;
        for i in 0..60 {
            let out = slap(&mut r, if i % 2 == 0 { SLAP } else { DRIP });
            n += out.iter().filter(|a| matches!(a, Action::Shock { .. })).count();
            r.run(10);
        }
        assert_eq!(n, super::super::touch::SHOCK_MOST);
    }

    #[test]
    fn toys_rest_from_slaps_and_wax_as_from_feet() {
        let names = [(SLAP, Bool), (DRIP, Bool)];
        let mut r = worn(&names, |k| {
            (k.spank.on, k.wax.on, k.spank.hurt.toys, k.wax.hurt.toys) = (true, true, true, true);
        });
        // One a second, by turns. How long they still move something, and from when they do again.
        let on: Vec<bool> = (0..50).map(|i| moves(&slap(&mut r, if i % 2 == 0 { SLAP } else { DRIP }))[0]).collect();
        let first = on.iter().position(|b| !b).unwrap();
        assert!((26..=30).contains(&first), "{on:?}");
        let rest = on[first..].iter().position(|b| *b).unwrap();
        assert!((9..=11).contains(&rest), "{on:?}");
        // Ten quiet seconds are a rest too.
        r.run(10);
        assert!((0..20).all(|_| moves(&slap(&mut r, SLAP))[0]));
    }

    #[test]
    fn wax_that_flickers_is_felt_only_so_often() {
        let mut r = worn(&[(DRIP, Bool)], |k| (k.wax.on, k.wax.hurt.toys) = (true, true));
        let mut n = 0;
        for _ in 0..40 {
            r.e.on_param(DRIP, Value::Bool(true));
            r.e.on_param(DRIP, Value::Bool(false));
            let was = r.e.kink.more.dripped;
            r.tick();
            n += usize::from(r.e.kink.more.dripped != was);
        }
        assert!((12..=14).contains(&n), "{n} in two seconds");
    }

    #[test]
    fn what_a_viewer_began_ends_when_fewer_may() {
        for to in [KinkWho::Collar, KinkWho::Nobody] {
            for part in 0..3 {
                let mut r = worn(&[], |k| {
                    (k.trance.on, k.slime.on, k.bladder.on) = (true, true, true);
                    (k.trance.who, k.slime.who, k.bladder.who) = (KinkWho::Everyone, KinkWho::Everyone, KinkWho::Everyone);
                });
                r.act([KinkAct::Trance, KinkAct::Slime { on: true }, KinkAct::Bladder { hold: true }][part], false);
                let has = |r: &Rig| [r.e.kink.more.trance.is_some(), r.e.kink.more.held.is_some(), r.e.kink.more.hold][part];
                assert!(has(&r));
                r.change(|k| k.more.trance.minutes = 20);
                assert!(has(&r), "something else changed");
                r.change(|k| *[&mut k.more.trance.who, &mut k.more.slime.who, &mut k.more.bladder.who][part] = to);
                assert!(!has(&r), "{to:?} {part}");
            }
        }
        // The wearer's own stays.
        let mut r = worn(&[], |k| (k.trance.on, k.trance.who) = (true, KinkWho::Everyone));
        r.e.kink_command(KinkCmd::Trance { on: true });
        r.change(|k| k.more.trance.who = KinkWho::Nobody);
        assert!(r.e.kink.more.trance.is_some());
    }

    #[test]
    fn the_way_out_lasts_a_minute() {
        let fresh = || {
            let mut r = worn(&[], |k| {
                (k.trance.on, k.slime.on, k.bladder.on) = (true, true, true);
                (k.trance.who, k.slime.who, k.bladder.who) = (KinkWho::Everyone, KinkWho::Everyone, KinkWho::Everyone);
            });
            r.act(KinkAct::Trance, false);
            r.skip(2);
            r.act(KinkAct::Slime { on: true }, false);
            r.skip(2);
            r.act(KinkAct::Bladder { hold: true }, false);
            r.skip(2);
            assert_eq!(has(&r), [true; 3]);
            r
        };
        fn has(r: &Rig) -> [bool; 3] {
            [r.e.kink.more.trance.is_some(), r.e.kink.more.held.is_some(), r.e.kink.more.hold]
        }
        fn again(r: &mut Rig) -> [bool; 3] {
            for act in [KinkAct::Trance, KinkAct::Slime { on: true }, KinkAct::Bladder { hold: true }] {
                r.act(act, false);
                r.skip(2);
            }
            has(r)
        }
        let mut r = fresh();
        r.e.kink_command(KinkCmd::Free { id: None });
        assert_eq!((has(&r), again(&mut r)), ([false; 3], [false; 3]));
        // Their own works at once.
        r.e.kink_command(KinkCmd::Trance { on: true });
        r.e.kink_command(KinkCmd::Slime { on: true });
        r.run(2);
        assert!(has(&r)[..2] == [true; 2] && r.e.kink.more.slime > 0.0);
        r.e.kink_command(KinkCmd::Free { id: None });
        r.skip(60);
        assert_eq!(again(&mut r), [true; 3]);
        // Awake by themself: only the trance waits.
        let mut r = fresh();
        r.e.kink_command(KinkCmd::Trance { on: false });
        assert_eq!(again(&mut r), [false, true, true]);
        r.skip(60);
        assert!(again(&mut r)[0]);
        // Woken by a viewer, it can start again.
        r.act(KinkAct::Wake, false);
        r.skip(2);
        assert!(again(&mut r)[0]);
        // Out of a viewer's slime by the wearer's own button.
        r.e.kink_command(KinkCmd::Slime { on: false });
        r.act(KinkAct::Slime { on: true }, false);
        assert!(!has(&r)[1]);
    }

    #[test]
    fn a_mouth_leaves_marks_that_fade() {
        let ours = "Nyamote/Kink/MarkNeck";
        let names = [(NECK, Bool), (ours, Int), ("Hickey", Bool), ("zhomo_kiss", Bool), ("superneko.realkiss.contact.mouth", Bool)];
        let mut r = worn(&names, |k| (k.marks.on, k.marks.show) = (true, true));
        r.e.on_param(NECK, Value::Bool(true));
        r.ticks(10);
        assert_eq!(r.val(ours), 0.0, "only passing by");
        r.run(1);
        assert_eq!((r.val(ours), r.val("zhomo_kiss")), (1.0, 1.0));
        r.run(2);
        assert_eq!((r.val(ours), r.val("Hickey"), r.val("zhomo_kiss")), (2.0, 1.0, 0.0));
        r.run(4);
        assert_eq!(r.val(ours), 3.0);
        r.e.on_param(NECK, Value::Bool(false));
        r.e.on_param("superneko.realkiss.contact.mouth", Value::Bool(true));
        r.run(2);
        assert_eq!((r.e.kink.live.more.marks.len(), r.val("zhomo_kiss")), (2, 1.0));
        r.e.on_param("superneko.realkiss.contact.mouth", Value::Bool(false));
        r.run(1);
        r.e.kink_command(KinkCmd::Clean);
        r.run(1);
        assert_eq!((r.val(ours), r.val("zhomo_kiss")), (0.0, 0.0));
        r.e.on_param(NECK, Value::Bool(true));
        r.run(2);
        r.e.on_param(NECK, Value::Bool(false));
        r.skip(4 * 3600);
        assert_eq!(r.val(ours), 0.0, "four hours");
    }

    #[test]
    fn loads_make_them_drunk_and_scented() {
        let names = [("Blush", Bool), ("Drool", Bool), ("Ahegao", Bool), ("Musk", Bool), ("Nyamote/Touch/Hug", Bool)];
        let mut r = worn(&names, |k| (k.drunk.on, k.scent.on, k.scent.show, k.scent.names) = (true, true, true, true));
        let come = |r: &mut Rig| {
            r.run(16);
            r.e.more_came_in(None);
            r.e.more_came_in(Some(10.0));
            r.run(1);
            ["Blush", "Drool", "Ahegao"].map(|n| r.val(n))
        };
        assert_eq!(come(&mut r), [1.0, 0.0, 0.0], "noticed twice is once");
        assert_eq!(r.e.kink.book.more.scented, 1);
        r.run(15);
        assert_eq!(r.val("Musk"), 1.0, "musk without the Musk integration");
        assert_eq!(come(&mut r), [1.0, 1.0, 0.0]);
        assert_eq!(come(&mut r), [1.0, 1.0, 1.0]);
        assert_eq!(r.e.kink.book.more.scented, CLAIMED);
        r.skip(1);
        for _ in 0..960 {
            r.tick();
        }
        let mut r2 = worn(&names, |k| k.scent.on = true);
        r2.e.on_param("Nyamote/Touch/Hug", Value::Bool(true));
        r2.run(9);
        assert_eq!(r2.e.kink.book.more.scented, 0);
        r2.run(30);
        assert_eq!(r2.e.kink.book.more.scented, 1, "a long hug, once");
        r.run(900);
        assert_eq!(r.val("Blush"), 0.0, "sober");
        r.skip(2 * 3600);
        r.run(70);
        assert_eq!(r.val("Musk"), 0.0);
    }

    #[test]
    fn exposed_by_what_the_wearer_picked() {
        let mut r = worn(&[("Shirt", Bool), ("Nude", Bool), ("Nyamote/Touch/Hug", Bool)], |k| {
            (k.exposed.on, k.exposed.show) = (true, true);
            k.exposed.when = vec![Exposed { param: "Shirt".into(), off: true }, Exposed { param: "Nude".into(), off: false }];
        });
        assert!(r.e.kink.more.exposed);
        r.e.on_param("Shirt", Value::Bool(true));
        r.run(1);
        assert!(!r.e.kink.more.exposed && r.e.more_arousal().is_none());
        r.e.on_param("Nude", Value::Bool(true));
        r.run(1);
        assert!(r.e.kink.more.exposed && r.e.more_arousal().is_none(), "nobody is there");
        r.e.on_param("Nyamote/Touch/Hug", Value::Bool(true));
        assert_eq!(r.e.more_arousal(), Some(0.3));
    }

    #[test]
    fn slime_climbs_while_someone_has_them_and_free_ends_it() {
        let names = [("Nyamote/Kink/Slime", Float), ("Tentacles", Bool), ("OGB/Orf/Pussy/PenOthers", Float)];
        let slime = names[0].0;
        let mut r = worn(&names, |k| (k.slime.on, k.slime.who) = (true, KinkWho::Everyone));
        r.e.on_param(names[2].0, Value::Float(0.8));
        r.run(13);
        assert!((r.val(slime) - 0.4).abs() < 0.01 && r.val("Tentacles") == 0.0, "stage two, and ours only: {}", r.val(slime));
        r.run(60);
        assert_eq!(r.val(slime), 1.0);
        r.e.on_param(names[2].0, Value::Float(0.0));
        r.run(61);
        assert!((0.4..0.61).contains(&r.val(slime)), "it lets go slowly");
        r.act(KinkAct::Slime { on: true }, false);
        r.run(60);
        assert_eq!(r.val(slime), 1.0);
        r.e.kink_command(KinkCmd::Free { id: None });
        r.run(1);
        assert_eq!(r.val(slime), 0.0);
        r.act(KinkAct::Slime { on: true }, false);
        r.run(20);
        assert_eq!(r.val(slime), 0.0, "not again right away");
        r.skip(60);
        r.act(KinkAct::Slime { on: true }, false);
        r.run(20);
        assert!(r.val(slime) > 0.0);
        r.act(KinkAct::Left, false);
        r.run(60);
        assert_eq!(r.val(slime), 0.0, "they left");
    }

    #[test]
    fn wax_hardens_and_falls_off() {
        let names = [(DRIP, Bool), ("Nyamote/Kink/WaxBelly", Bool), ("Wax", Bool)];
        let mut r = worn(&names, |k| k.wax.on = true);
        slap(&mut r, DRIP);
        assert_eq!((r.val(names[1].0), r.val("Wax")), (1.0, 1.0));
        r.run(290);
        assert_eq!(r.val("Wax"), 1.0);
        r.run(15);
        assert_eq!((r.val(names[1].0), r.val("Wax")), (0.0, 0.0));
    }

    #[test]
    fn the_bladder_fills_and_empties() {
        let names = [("Piss", Bool)];
        let mut r = worn(&names, |k| k.bladder.on = true);
        r.e.kink_command(KinkCmd::Go);
        r.run(1);
        r.skip(5400);
        assert!((r.e.kink.book.more.bladder - 0.5).abs() < 0.01, "three hours to full");
        r.e.kink_command(KinkCmd::Drink);
        r.act(KinkAct::Bladder { hold: true }, true);
        assert!(r.e.kink.more.hold);
        r.skip(2);
        r.act(KinkAct::Bladder { hold: false }, true);
        r.run(1);
        assert_eq!((r.val("Piss"), r.e.kink.more.hold), (1.0, false));
        r.run(10);
        assert_eq!(r.val("Piss"), 0.0);
        r.skip(20_000);
        r.run(70);
        assert_eq!((r.val("Piss"), r.e.kink.book.more.accidents), (0.0, 0), "no accident unless they want it");
        r.change(|k| k.more.bladder.accident = true);
        r.run(62);
        assert_eq!((r.val("Piss"), r.e.kink.book.more.accidents), (1.0, 1));
        r.e.set_safe_mode(true);
        r.run(1);
        assert_eq!(r.val("Piss"), 0.0);
    }

    #[test]
    fn a_pick_wins_and_goes_back() {
        let mut r = worn(&[("Pheromone_Breath_Toggle", Bool), ("Goggles", Bool)], |k| {
            k.trance.on = true;
            k.picks.insert(Look::Trance, "Goggles".into());
        });
        r.e.kink_command(KinkCmd::Trance { on: true });
        r.run(1);
        assert_eq!((r.val("Goggles"), r.val("Pheromone_Breath_Toggle")), (1.0, 0.0));
        r.change(|k| k.more.picks.clear());
        r.run(1);
        assert_eq!((r.val("Goggles"), r.val("Pheromone_Breath_Toggle")), (0.0, 1.0));
    }
}
