//! The Kinks integration: swelling, milk, heat, trigger words, pet commands, timed bonds, marks and what the collar's
//! holder does. The wearer's limits are checked here again, and whatever holds a parameter gives it back.

use std::collections::{BTreeSet, HashMap};
use std::time::Instant;

use nyamote_protocol::bridge::{BridgeMsg, EstimStep, NoticeLevel};
use nyamote_protocol::kink::{Bond, Bonds, Collar, Answer, HeatKind, KinkAct, KinkItem, KinkStatus, Milk, Pet, Swell, SwellNow, SwellPart, Uses};
use nyamote_protocol::rules::{is_reserved, PREG_EXTRA};
use nyamote_protocol::value::{ParamKind, Value};
use serde::{Deserialize, Serialize};

use super::hold::Who;
use super::{Action, Engine, OscOut, UiEvent};
use crate::depth::{Zone, ZoneKind};
use crate::finish::{Finish, Heard};
use crate::integrations::coyote;
use crate::integrations::vest::{At, VestCmd};
use crate::integrations::xsoverlay::Topic;
use crate::integrations::ToySource;
use crate::nearby::{say, Signal, COMMANDS};
use crate::kink::{finds, milk_systems, Also, BondItem, Find, MAX_ALSO, marks, said, squeezer, tidy, Book, Deal, Felt, KinkSettings, UseWhat, WordDoes, MAX_WORDS, MAX_BUZZ_S, MAX_SET_S, SQUEEZE_MS};
use crate::pregnancy::Plan;
use crate::shape::Part;
use crate::speech::State;
use crate::spstats::day_of;
use crate::vore::clean_name;

mod feet;
mod milk;
pub(super) mod more;
mod soles;
mod touch;

const SEND_EVERY: i64 = 1_000;
const SHOW_EVERY: i64 = 500;
const SAVE_EVERY: i64 = 120_000;
/// Someone finishing inside swells them up by this much.
const FILLED: f64 = 0.25;
/// In heat finishes are this much bigger, and arousal climbs by itself up to here.
pub(super) const HEAT_AROUSED: f32 = 0.5;
/// Deeper than this someone is in.
const IN: f32 = 0.02;
/// This long inside is a visit, and it is over after this long without anyone.
const VISIT: i64 = 10_000;
const VISIT_OVER: i64 = 120_000;
/// Once the wearer freed themself, it can't be locked on again for this long.
const FREED: i64 = 600_000;
/// How long a system gets to wake up before its pose is set.
const WAKE: i64 = 500;
/// The same word again.
const WORD_GAP: i64 = 1_500;
/// A command without a time is shown this long.
const DOING: i64 = 30_000;
/// One from someone's avatar is over after this long, whatever the wearer set: they can't end it.
const NEAR_SET_S: i64 = 60;
/// Fuller than this they leak: so many seconds, once in so many.
const LEAK_FROM: f64 = 0.9;
const LEAK_S: i64 = 8;
const LEAK_EVERY: i64 = 60_000;
/// A heart this much faster than at rest makes arousal climb outside of heat too, and at most this much higher.
const RACING: f64 = 1.75;
const RACING_MORE: f32 = 0.3;
/// The longest the e-stim box runs for a reward.
const MAX_ESTIM_S: u8 = 10;
/// It swells and lets go four times a second, 25 ms each.
const ESTIM_WAVE: [EstimStep; 10] = [
    EstimStep(20, 20), EstimStep(20, 40), EstimStep(20, 60), EstimStep(20, 80), EstimStep(20, 100),
    EstimStep(20, 100), EstimStep(20, 80), EstimStep(20, 40), EstimStep(20, 0), EstimStep(20, 0),
];

/// The wearer has this long to put something on while we watch what changes.
const LEARN: i64 = 60_000;
/// Something that changes more often than this moves by itself.
const RESTLESS: u8 = 4;

/// Being locked up, on the vest.
const SQUEEZE: VestCmd = VestCmd::Press { at: At::All, level: 70, ms: 1_500 };
/// Something is said to other avatars this often at most.
const NEAR_GAP: i64 = 1_500;
/// It is said twice, which takes about four seconds, after what waits before it.
const OWN_FOR: i64 = 12_000;

/// What someone's avatar does to the wearer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Near {
    Milk,
    Treat,
    /// See [`say`].
    Command(u16),
}

/// What the wearer does in the window.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum KinkCmd {
    Swell { part: SwellPart },
    /// Back to normal.
    Deflate,
    Milk,
    Heat { on: bool },
    /// One of them, or all.
    Free { #[serde(default)] id: Option<u32> },
    Use,
    Wash,
    /// Feel what a button of the holder does, without the time on a lock.
    Try { punish: bool },
    /// All numbers back to zero, but not those of the sizes.
    Reset,
    /// Those too.
    ResetSize,
    /// Watch what the wearer's own menu changes, to add it to the bondage list; or stop watching.
    Learn { on: bool },
    /// Do something to whoever stands close, as the avatar's menu does.
    Near { n: u8 },
    /// "Can I cum?"
    Ask,
    /// They finished. For when nothing else notices it.
    Came,
    Care { on: bool },
    /// The wearer gets up, whatever the holder said.
    EndWorship,
    Trance { on: bool },
    Slime { on: bool },
    Drink,
    /// To the toilet.
    Go,
    /// Marks, redness, scent, wax and the puddle.
    Clean,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct KinkLive {
    pub swell: Vec<KinkPart>,
    pub milk: u8,
    pub milk_ml: u32,
    pub milked_ml: u64,
    pub milkings: u32,
    pub heat: bool,
    /// When it ends, in ms; none by the cycle.
    pub heat_until: Option<i64>,
    pub bonds: Vec<KinkHeld>,
    /// The command they follow now.
    pub doing: Option<String>,
    pub treats: u32,
    pub commands: u32,
    pub marks: u32,
    pub used: u32,
    /// What shows the marks on this avatar.
    pub marks_on: Vec<String>,
    /// What leaks when full of milk, and in heat.
    pub leak_milk: Option<String>,
    pub leak_heat: Option<String>,
    /// What feels a hand or a mouth at the breasts.
    pub milked: Option<String>,
    /// Milk systems on this avatar.
    pub milk_with: Vec<&'static str>,
    /// Toggles that look like bondage and aren't in the list yet.
    pub finds: Vec<Find>,
    /// Watching what the wearer's menu changes, and what did so far.
    pub learning: bool,
    pub learned: Vec<Also>,
    /// What the listener for the trigger words does.
    pub ear: State,
    /// Words the language pack doesn't know.
    pub unknown: Vec<String>,
    /// The last word heard, and when.
    pub heard: Option<(String, i64)>,
    /// The last thing someone did.
    pub last: Option<(String, i64)>,
    pub calm: super::calm::CalmLive,
    pub feet: feet::FeetLive,
    pub more: more::MoreLive,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct KinkPart {
    pub part: SwellPart,
    pub slider: Option<String>,
    pub pct: u8,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct KinkHeld {
    pub id: u32,
    pub name: String,
    pub until: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum By {
    Command,
    /// By its place in the list.
    Word(usize),
    Bond(u32),
    Leak,
    Estrus,
    /// Hands at their feet.
    Soles,
}

/// A parameter that is held for a while.
#[derive(Debug, Clone)]
struct Held {
    /// As it is called on the avatar.
    param: String,
    value: f32,
    from: i64,
    until: Option<i64>,
    /// Not set before then.
    after: i64,
    by: By,
}

/// One function of a toy that we move.
#[derive(Debug)]
struct Run {
    key: (String, u8),
    /// At its strongest, and what it was set to last.
    top: f32,
    is: f32,
    squeeze: bool,
}

#[derive(Debug)]
struct Buzz {
    until: i64,
    on: Vec<Run>,
    /// What it is felt for; `None` for a plain buzz. Then which step of it runs, and when the next one comes.
    what: Option<Felt>,
    step: usize,
    next: i64,
    /// One of the wearer's patterns, and when it began.
    tune: Option<(nyamote_protocol::bridge::PatternShape, i64)>,
}

#[derive(Debug, Default)]
pub(super) struct Kink {
    pub(super) book: Book,
    tie: milk::Tie,
    feet: feet::Feet,
    touch: touch::Touched,
    more: more::More,
    pub live: KinkLive,
    /// In heat now.
    pub(super) heat: bool,
    /// A stream action put them in heat, from and until.
    pub(super) heat_for: Option<(i64, i64)>,
    /// How big each of [`SwellPart::ALL`] and the milk is shown, on its way to where it should be.
    shown: [f64; 4],
    sliders: [Option<String>; 3],
    marks: Vec<String>,
    /// How many the avatar shows. `None`: it was loaded since.
    marked: Option<u32>,
    held: Vec<Held>,
    finish: Finish,
    /// Someone inside: for how long, when last, and whether it counted.
    visit: Option<(i64, i64, bool)>,
    buzz: Option<Buzz>,
    /// We drive the e-stim box until then.
    estim: Option<i64>,
    /// What leaks on this avatar, full of milk and in heat, and when it does again.
    leaks: [Option<String>; 2],
    leak_at: [i64; 2],
    milk_with: Vec<&'static str>,
    finds: Vec<Find>,
    /// Until when we watch what changes, and what did: how often, and its value.
    learn: Option<(i64, Vec<(Also, u8)>)>,
    /// Which bonds are on, whoever put them on. `None`: the avatar was loaded since.
    worn: Option<BTreeSet<u32>>,
    worn_at: i64,
    /// What was last said to someone's avatar, and when.
    near_said: Option<(Signal, i64)>,
    doing: Option<(u32, i64)>,
    /// When each kind of thing last happened.
    did: HashMap<&'static str, i64>,
    /// Bonds the wearer got out of, and when.
    freed: HashMap<u32, i64>,
    said: HashMap<usize, i64>,
    pub(super) closing: bool,
    now: i64,
    shown_at: i64,
    saved_at: i64,
    sent: Option<KinkStatus>,
    sent_at: i64,
    changed: bool,
}

fn pct(v: f64) -> u8 {
    (v * 100.0).round().clamp(0.0, 100.0) as u8
}

fn at(part: SwellPart) -> usize {
    SwellPart::ALL.iter().position(|p| *p == part).unwrap_or(0)
}

fn body(part: SwellPart) -> (Part, &'static str) {
    match part {
        SwellPart::Belly => (Part::Belly, "belly"),
        SwellPart::Breasts => (Part::Breasts, "breasts"),
        SwellPart::Balls => (Part::Balls, "balls"),
    }
}

/// How often one kind of thing can happen, whoever does it.
fn gap(act: KinkAct) -> (&'static str, i64) {
    match act {
        KinkAct::Inflate { .. } => ("inflate", 400),
        KinkAct::Milk => ("milk", 1_000),
        KinkAct::Command { .. } => ("command", 2_000),
        KinkAct::Treat => ("treat", 1_000),
        KinkAct::Bond { .. } | KinkAct::Free { .. } => ("bond", 500),
        KinkAct::Reward | KinkAct::Punish => ("deal", 10_000),
        KinkAct::Answer { .. } => ("answer", 1_000),
        KinkAct::Worship { .. } | KinkAct::Order { .. } | KinkAct::EndWorship => ("worship", 500),
        KinkAct::Foot { .. } => ("foot", 0),
        KinkAct::Trance | KinkAct::Wake => ("trance", 1_000),
        KinkAct::Slime { .. } => ("slime", 1_000),
        KinkAct::Bladder { .. } => ("bladder", 1_000),
        KinkAct::Left => ("left", 0),
    }
}

impl Engine {
    /// What was kept, from the file.
    pub fn set_kink_book(&mut self, book: Book) {
        self.kink.book = book;
    }

    fn kink_cfg(&self) -> &KinkSettings {
        &self.integ.settings.adult.kink
    }

    pub(super) fn kink_wants_zones(&self) -> bool {
        self.kink_cfg().is(|c| c.uses.on || c.swell.on && c.swell.filled || c.feet.on || c.more.inside())
    }

    /// A parameter the wearer picked, as this avatar calls it. `None`: we couldn't set it and give it back.
    fn kink_named(&self, pick: &str) -> Option<String> {
        let a = self.avatar.as_ref().filter(|_| !pick.trim().is_empty())?;
        let pick = pick.trim();
        let p = a.params.get(pick).or_else(|| a.params.values().find(|p| super::plain(&p.name) == super::plain(pick)))?;
        (p.access.writable() && !is_reserved(&p.name) && a.values.contains_key(&p.name)).then(|| p.name.clone())
    }

    /// The avatar or the settings changed. Comes after [`Engine::refresh_body`].
    pub(super) fn refresh_kink(&mut self) {
        let cfg = self.kink_cfg().clone();
        let extra = self.avatar.as_ref().is_some_and(|a| a.params.get(PREG_EXTRA).is_some_and(|p| p.kind == ParamKind::Float && p.access.writable()));
        self.kink.sliders = SwellPart::ALL.map(|part| {
            let found = self.found.slider(body(part).0).map(str::to_owned);
            // A pregnancy system's belly has a size beyond the pregnancy itself.
            found.or_else(|| (part == SwellPart::Belly && extra && self.size_pick(body(part).0).is_none()).then(|| PREG_EXTRA.to_owned()))
        });
        let marks = match &self.avatar {
            Some(a) if cfg.is(|c| c.uses.on) => marks(&cfg.uses.param, a.params.values().filter(|p| p.access.writable() && !is_reserved(&p.name)).map(|p| (p.name.as_str(), p.kind))),
            _ => Vec::new(),
        };
        if marks != self.kink.marks {
            (self.kink.marks, self.kink.marked) = (marks, None);
        }
        let toggles: Vec<&str> = self.avatar.iter().flat_map(|a| a.params.values()).filter(|p| p.kind == ParamKind::Bool && p.access.writable() && !is_reserved(&p.name)).map(|p| p.name.as_str()).collect();
        let leak = |on: bool, pick: &str, milk: bool| if on { super::cum::drip(&toggles, pick, milk) } else { None };
        let full = cfg.is(|c| c.milk.on && c.milk.leak);
        let known = milk::drip(&toggles).filter(|_| full && cfg.milk.leak_param.trim().is_empty());
        let leaks = [known.or_else(|| leak(full, &cfg.milk.leak_param, true)), leak(cfg.is(|c| c.heat.on && c.heat.leak), &cfg.heat.leak_param, false)];
        // A number is one pose of many, so its value counts too.
        let known = |f: &Find| cfg.bonds.list.iter().flat_map(BondItem::sets).any(|(p, v)| super::plain(p.trim()) == super::plain(&f.param) && (f.more.is_empty() || (v - f.value).abs() < 0.5));
        let finds = if cfg.is(|c| c.bonds.on) {
            let all = self.avatar.iter().flat_map(|a| a.params.values()).filter(|p| p.access.writable() && !is_reserved(&p.name) && !p.name.starts_with("Nyamote/"));
            finds(all.map(|p| (p.name.as_str(), p.kind))).into_iter().filter(|f| !known(f)).collect()
        } else {
            Vec::new()
        };
        let milk_with = milk_systems(self.avatar.iter().flat_map(|a| a.params.values()).map(|p| p.name.as_str()));
        (self.kink.leaks, self.kink.finds, self.kink.milk_with) = (leaks, finds, milk_with);
        self.milk_refresh(&cfg);
        self.more_refresh(&cfg);
        self.kink.shown_at = 0;
    }

    /// The avatar was put on, or loaded again: nothing is held any more, and what was goes back.
    pub(super) fn kink_loaded(&mut self) {
        self.kink.held.clear();
        self.kink.doing = None;
        self.kink.marked = None;
        self.kink.worn = None;
        self.milk_loaded();
        self.feet_loaded();
        self.more_loaded();
    }

    /// This one is ours for now, so viewers can't move it.
    pub(super) fn kink_holds(&self, name: &str) -> bool {
        self.kink.held.iter().any(|h| h.param == name) || self.milk_has(name)
    }

    /// Bondage has it, or takes it in a moment.
    pub(super) fn bond_holds(&self, name: &str) -> bool {
        self.kink.held.iter().any(|h| h.param == name && matches!(h.by, By::Bond(_)))
    }

    /// The wearer's own value of it.
    pub(super) fn kink_own(&self, name: &str) -> Option<f32> {
        self.holds.owned(self.avatar.as_ref()?, name).map(|v| v.as_f32())
    }

    /// Whether this level of a toy is our own buzz. What a viewer moved since is theirs.
    pub(super) fn kink_runs(&self, key: &(String, u8), level: f32) -> bool {
        self.kink.buzz.as_ref().is_some_and(|b| b.on.iter().any(|r| r.key == *key && r.is == level))
    }

    /// The wearer changed something held in their menu, which frees it.
    pub(super) fn kink_param(&mut self, name: &str) {
        // One that still waits for its switch isn't ours yet.
        if !self.kink.held.iter().any(|h| h.param == name && h.after <= self.kink.now) {
            return;
        }
        let now = self.kink.now;
        let gone: Vec<Held> = self.kink.held.iter().filter(|h| h.param == name).cloned().collect();
        self.kink.held.retain(|h| h.param != name);
        for h in gone {
            if let By::Bond(id) = h.by {
                self.kink.freed.insert(id, now);
                // One that sets several things comes off as a whole.
                self.kink.held.retain(|h| h.by != By::Bond(id));
            }
            self.kink.tie.left |= h.by == By::Estrus;
        }
        self.kink.shown_at = 0;
    }

    /// A value the wearer changed in game, while we watch for one that puts something on.
    pub(super) fn kink_learn(&mut self, name: &str, before: Option<Value>, value: Value) {
        let Some((_, seen)) = &mut self.kink.learn else { return };
        let fits = !is_reserved(name) && !name.starts_with("Nyamote/") && self.avatar.as_ref().and_then(|a| a.params.get(name)).is_some_and(|p| p.kind != ParamKind::Float && p.access.writable());
        // Something heard for the first time was maybe on before.
        if !fits || before.is_none() {
            return;
        }
        match seen.iter_mut().find(|s| s.0.param == name) {
            Some(s) => (s.0.value, s.1) = (value.as_f32(), s.1.saturating_add(1)),
            None => seen.push((Also { param: name.to_owned(), value: value.as_f32() }, 1)),
        }
        self.kink.shown_at = 0;
    }

    /// All that one sets has its value now, whoever did that.
    fn kink_is_on(&self, b: &BondItem) -> bool {
        b.sets().filter_map(|(p, v)| self.kink_named(p).map(|n| (n, v))).all(|(n, v)| self.avatar_value(&n).is_some_and(|x| match x {
            Value::Bool(on) => on == (v > 0.5),
            x => (x.as_f32() - v).abs() < 0.01,
        })) && self.kink_named(&b.param).is_some()
    }

    /// Something of the list went on in game: felt on the vest, as someone else may have done it.
    fn kink_wear(&mut self, out: &mut Vec<Action>, cfg: &KinkSettings) {
        if self.kink.worn.is_some() && (0..SHOW_EVERY).contains(&(self.kink.now - self.kink.worn_at)) {
            return;
        }
        self.kink.worn_at = self.kink.now;
        let on: BTreeSet<u32> = if cfg.is(|c| c.bonds.on) { cfg.bonds.items().filter(|b| self.kink_is_on(b)).map(|b| b.id).collect() } else { BTreeSet::new() };
        let was = self.kink.worn.replace(on.clone());
        let news = was.is_some_and(|w| on.iter().any(|id| !w.contains(id) && !self.kink.held.iter().any(|h| h.by == By::Bond(*id))));
        if news {
            self.kink_vest(out, SQUEEZE, true);
        }
    }

    /// How much bigger a finish is now, and how much longer the rest takes.
    pub(super) fn kink_more(&self) -> (f64, u16) {
        if self.kink.heat && self.kink_cfg().heat.more { (self.tune().heat, self.tune().heat_rest) } else { (1.0, 1) }
    }

    /// Up to where arousal climbs by itself now: in heat, with linked partners in heat, or with a racing heart.
    pub(super) fn kink_arousal(&self) -> Option<f32> {
        let faster = self.kink_faster();
        let more = ((faster - 1.0) / 1.5) as f32 * RACING_MORE;
        let heat = self.close_heat(self.kink.heat && self.kink_cfg().heat.arousal, more);
        let hot = heat.or_else(|| (faster >= RACING).then_some(HEAT_AROUSED + more));
        hot.into_iter().chain(self.more_arousal()).reduce(f32::max)
    }

    /// In heat or rut now.
    pub(super) fn kink_heat(&self) -> Option<HeatKind> {
        self.kink.heat.then(|| if self.kink_cfg().heat.rut { HeatKind::Rut } else { HeatKind::Heat })
    }

    /// How much the wearer's own pulse hurries things.
    fn kink_faster(&self) -> f64 {
        let c = self.kink_cfg();
        if c.enabled { c.pulse.faster(self.status.integrations.heart_rate) } else { 1.0 }
    }

    /// Something the wearer hears about, on Home too.
    pub(super) fn kink_news(&mut self, out: &mut Vec<Action>, pause: u64, title: &'static str, text: String) {
        self.kink.live.last = Some((text.clone(), self.kink.now));
        self.kink.shown_at = 0;
        self.vr(out, Topic::Kinks, pause, title, text);
    }

    pub(super) fn kink_forget_last(&mut self) {
        self.kink.live.last = None;
    }

    /// Headpats from other avatars.
    pub(super) fn kink_patted(&mut self, n: u32) {
        self.grow_patted(n);
        if self.kink_cfg().is(|c| c.pet.on && c.pet.pats) {
            self.kink.book.treats = self.kink.book.treats.saturating_add(n);
            self.kink.changed = true;
        }
    }

    /// The avatar of whoever is inside says that they finished.
    pub(super) fn kink_told(&mut self) {
        if self.kink_wants_zones() && matches!(self.kink.finish.heard(self.kink.now), Some(Heard::New | Heard::More)) {
            self.kink_came();
        }
    }

    /// Someone finished inside.
    fn kink_came(&mut self) {
        let cfg = self.kink_cfg().clone();
        let k = &mut self.kink;
        if cfg.is(|c| c.swell.on && c.swell.filled) {
            SwellPart::ALL.into_iter().for_each(|p| k.book.swell(&cfg.swell, p, FILLED));
        }
        if cfg.is(|c| c.uses.on && c.uses.count == UseWhat::Came) {
            k.book.used(day_of(k.now));
        }
        k.changed = true;
        self.more_came_in(None);
    }

    // ---- viewers ----

    /// A viewer does something. Everything the server checked is checked again.
    pub(super) fn on_kink(&mut self, name: &str, collar: bool, act: KinkAct, inst: Instant) -> Vec<Action> {
        let mut out = Vec::new();
        if act == KinkAct::Left {
            self.kink_let_go(&mut out);
            self.calm_left();
            self.worship_over(&mut out, false);
            self.more_left();
            return out;
        }
        if self.devices_allowed() && self.kink_status().is_some_and(|s| s.allows(act, collar)) {
            self.kink_act(&mut out, name, act, false, inst);
        }
        out
    }

    /// The avatar of someone close does something. Anyone can fake that, so it is only what is open to everyone, and
    /// never moves a toy, a shocker or a lock.
    pub(super) fn kink_heard(&mut self, out: &mut Vec<Action>, name: &str, what: Near) {
        // The wearer's own can come back from a mirror avatar.
        let said = match what {
            Near::Milk => Signal::Milk,
            Near::Treat => Signal::Treat,
            Near::Command(n) => Signal::Command(n),
        };
        if self.kink.near_said.is_some_and(|(s, t)| s == said && (0..OWN_FOR).contains(&(self.kink.now - t))) {
            return;
        }
        let act = match what {
            Near::Milk => KinkAct::Milk,
            Near::Treat => KinkAct::Treat,
            Near::Command(n) => match self.kink_cfg().pet.commands().find(|c| say(&c.name) == n) {
                Some(c) => KinkAct::Command { id: c.id },
                None => return,
            },
        };
        if !self.body_quiet() && self.kink_status().is_some_and(|s| s.allows(act, false)) {
            self.kink_act(out, if name.is_empty() { "Someone close" } else { name }, act, true, Instant::now());
        }
    }

    /// The wearer does something to whoever stands close: 1 milks, 2 is a treat, then [`COMMANDS`].
    pub(super) fn kink_near(&mut self, out: &mut Vec<Action>, n: u8) {
        let signal = match n {
            1 => Signal::Milk,
            2 => Signal::Treat,
            _ => match COMMANDS.get(usize::from(n).wrapping_sub(3)) {
                Some(c) => Signal::Command(say(c)),
                None => return,
            },
        };
        let s = &self.integ.settings.nearby;
        if !s.enabled || !s.kinks || !self.nearby.live.ready {
            let body = if s.enabled && s.kinks { "It needs \"Talk to other avatars\" from our Unity package." } else { "Turn on \"Kinks\" under Avatar Comms first." };
            return self.notice(out, NoticeLevel::Warn, "Nothing sent".into(), body.into());
        }
        let now = self.kink.now;
        if !self.kink.near_said.is_some_and(|(_, t)| (0..NEAR_GAP).contains(&(now - t))) {
            self.kink.near_said = Some((signal, now));
            self.near_say(signal);
            if signal == Signal::Milk {
                self.close_drink(out);
            }
        }
    }

    /// `near`: from an avatar, not from a panel.
    fn kink_act(&mut self, out: &mut Vec<Action>, name: &str, act: KinkAct, near: bool, inst: Instant) {
        let now = self.kink.now;
        let (what, wait) = gap(act);
        if self.kink.did.get(what).is_some_and(|t| (0..wait).contains(&(now - t))) {
            return;
        }
        let cfg = self.kink_cfg().clone();
        let name = self.meet_name(&clean_name(name));
        if let KinkAct::Foot { how } = act {
            return self.soles_touch(out, &name, how);
        }
        let text = match act {
            KinkAct::Inflate { part } => {
                self.kink.book.swell(&cfg.swell, part, cfg.swell.step());
                let full = self.kink.book.swell.get(&part).copied().unwrap_or(0.0);
                self.kink_feel(out, &cfg, Felt::Pump, full, near);
                let at = match part {
                    SwellPart::Belly => At::Belly,
                    SwellPart::Breasts => At::Chest,
                    SwellPart::Balls => At::Low,
                };
                self.kink_vest(out, VestCmd::Press { at, level: pct(full).max(20), ms: 600 }, near);
                format!("{name} pumped up your {}", body(part).1)
            }
            KinkAct::Milk => {
                let full = self.kink.book.full(&cfg.milk);
                let Some(ml) = self.kink.book.pull(&cfg.milk) else { return };
                self.kink_feel(out, &cfg, Felt::Milk, full, near);
                self.kink_vest(out, VestCmd::Press { at: At::Chest, level: 60, ms: 600 }, near);
                if near {
                    self.close_milked(out, ml);
                }
                format!("{name} milked you: {} ml", ml.round())
            }
            KinkAct::Command { id } => {
                let Some(c) = cfg.pet.commands().find(|c| c.id == id).cloned() else { return };
                self.kink.held.retain(|h| h.by != By::Command);
                let mut secs = i64::from(c.set.secs.min(MAX_SET_S));
                if near {
                    secs = if secs == 0 { NEAR_SET_S } else { secs.min(NEAR_SET_S) };
                }
                self.kink_set(&c.set.param, c.set.value, secs, By::Command);
                self.kink_feel(out, &cfg, Felt::Command, 0.0, near);
                self.kink.doing = Some((id, if secs > 0 { now + secs * 1000 } else { now + DOING }));
                self.kink.book.commands = self.kink.book.commands.saturating_add(1);
                format!("{name} says: {}", tidy(&c.name))
            }
            KinkAct::Treat => {
                self.kink.book.treats = self.kink.book.treats.saturating_add(1);
                self.kink_feel(out, &cfg, Felt::Treat, 0.0, near);
                self.kink_vest(out, VestCmd::Headpat, near);
                format!("{name} gave you a treat")
            }
            KinkAct::Bond { id, mins } => {
                let news = !self.kink.held.iter().any(|h| h.by == By::Bond(id));
                let Some((what, secs)) = self.kink_bind(&cfg, id, mins) else { return };
                if news {
                    self.kink_vest(out, SQUEEZE, near);
                }
                if news && cfg.bonds.real {
                    self.kink_lock(out, secs, inst);
                }
                format!("{name} locked your {what}")
            }
            KinkAct::Free { id } => {
                if !self.kink_unbind(|b| b == id) {
                    return;
                }
                let what = cfg.bonds.items().find(|b| b.id == id).map(|b| tidy(&b.name)).unwrap_or_default();
                format!("{name} took off your {what}")
            }
            KinkAct::Reward | KinkAct::Punish => {
                let (deal, what) = if act == KinkAct::Reward { (&cfg.collar.reward, "rewarded") } else { (&cfg.collar.punish, "punished") };
                self.kink_deal(out, deal, true, inst);
                self.worship_judged();
                format!("{name} {what} you")
            }
            KinkAct::Answer { say } => {
                self.calm_answer(out, say);
                format!("{name} says: {}", match say {
                    Answer::Yes => "Yes",
                    Answer::NotYet => "Not yet",
                    Answer::Denied => "Denied",
                })
            }
            KinkAct::Worship { .. } | KinkAct::Order { .. } | KinkAct::EndWorship => self.worship_act(out, &cfg, &name, act),
            KinkAct::Trance | KinkAct::Wake | KinkAct::Slime { .. } | KinkAct::Bladder { .. } => match self.more_act(out, &name, act) {
                Some(text) => text,
                None => return,
            },
            KinkAct::Left | KinkAct::Foot { .. } => return,
        };
        self.kink.did.insert(what, now);
        self.kink.changed = true;
        self.kink.live.last = Some((text.clone(), now));
        self.kink_params(out);
        // One title per kind, so a pump that is held down doesn't hide a command.
        let (title, pause) = match act {
            KinkAct::Inflate { .. } => ("You swell up", 20),
            KinkAct::Milk => ("Milked", 20),
            KinkAct::Command { .. } => ("A command", 0),
            KinkAct::Treat => ("Good pet", 5),
            KinkAct::Bond { .. } | KinkAct::Free { .. } => ("Bondage", 0),
            KinkAct::Answer { .. } => ("You asked", 0),
            KinkAct::Worship { .. } | KinkAct::Order { .. } | KinkAct::EndWorship => ("Worship", 0),
            KinkAct::Trance | KinkAct::Wake => ("Trance", 0),
            KinkAct::Slime { .. } => ("Caught", 0),
            KinkAct::Bladder { .. } => ("Bladder", 0),
            _ => ("Your collar", 0),
        };
        self.vr(out, Topic::Kinks, pause, title, text);
    }

    /// What it is called, and for how many seconds it is on now.
    fn kink_bind(&mut self, cfg: &KinkSettings, id: u32, mins: u16) -> Option<(String, i64)> {
        let item = cfg.bonds.items().find(|b| b.id == id)?.clone();
        let now = self.kink.now;
        if self.kink.freed.get(&id).is_some_and(|t| (0..FREED).contains(&(now - t))) {
            return None;
        }
        self.kink_named(&item.param)?;
        // Each once, or two values would take turns.
        let mut sets: Vec<(String, f32)> = Vec::new();
        for (p, v) in item.sets() {
            if let Some(n) = self.kink_named(p).filter(|n| !sets.iter().any(|s| s.0 == *n)) {
                sets.push((n, v));
            }
        }
        // A system that wakes up starts at its first pose, so its switch goes on before the pose is set.
        let is = |s: &(String, f32)| self.avatar_value(&s.0).is_some_and(|v| (v.as_f32() - s.1).abs() < 0.01);
        let bool = |n: &str| self.avatar.as_ref().and_then(|a| a.params.get(n)).is_some_and(|p| p.kind == ParamKind::Bool);
        let wakes = sets.iter().skip(1).any(|s| bool(&s.0) && !is(s));
        // Pressed again meanwhile: it is still waking up.
        let waits = self.kink.held.iter().filter(|h| h.param == sets[0].0).map(|h| h.after).max().unwrap_or(now);
        let first = if wakes { now + WAKE } else { waits.clamp(now, now + WAKE) };
        let after = |i: usize| if i == 0 { first } else { now };
        let most = i64::from(item.max()) * 60_000;
        // Pressing it again changes the time, but never past the wearer's maximum since it went on.
        let from = self.kink.held.iter().find(|h| h.by == By::Bond(id)).map_or(now, |h| h.from);
        let until = (now + i64::from(mins.max(1)) * 60_000).min(from + most);
        // Another one that moves the same parameter makes room as a whole: two poses of one system.
        let others: Vec<By> = self.kink.held.iter().filter(|h| matches!(h.by, By::Bond(_)) && sets.iter().any(|s| s.0 == h.param)).map(|h| h.by).collect();
        self.kink.held.retain(|h| h.by != By::Bond(id) && !others.contains(&h.by) && !sets.iter().any(|s| s.0 == h.param));
        self.kink.held.extend(sets.into_iter().enumerate().map(|(i, (param, value))| Held { param, value, from, until: Some(until), after: after(i), by: By::Bond(id) }));
        Some((tidy(&item.name), (until - now) / 1000))
    }

    /// Time on the wearer's real lock, inside all of its own limits.
    fn kink_lock(&mut self, out: &mut Vec<Action>, secs: i64, inst: Instant) {
        if let Some(id) = self.locks_listed().into_iter().next().map(|l| l.id) {
            out.extend(self.on_lock_time(&id, secs as i32, inst));
        }
    }

    fn kink_unbind(&mut self, which: impl Fn(u32) -> bool) -> bool {
        let n = self.kink.held.len();
        self.kink.held.retain(|h| !matches!(h.by, By::Bond(id) if which(id)));
        n != self.kink.held.len()
    }

    /// Hold a parameter for so many seconds; 0 is until something else ends it. A bond stays as it is.
    fn kink_set(&mut self, pick: &str, value: f32, secs: i64, by: By) {
        let Some(param) = self.kink_named(pick) else { return };
        if !value.is_finite() || self.kink.held.iter().any(|h| h.param == param && matches!(h.by, By::Bond(_))) {
            return;
        }
        let now = self.kink.now;
        self.kink.held.retain(|h| h.param != param);
        self.kink.held.push(Held { param, value, from: now, until: (secs > 0).then_some(now + secs * 1000), after: now, by });
    }

    #[cfg(test)]
    pub(super) fn kink_hold_it(&mut self, name: &str, value: f32, secs: i64) {
        self.kink_set(name, value, secs, By::Leak);
    }

    #[cfg(test)]
    pub(super) fn bind_it(&mut self, id: u32) {
        let cfg = self.kink_cfg().clone();
        self.kink_bind(&cfg, id, 5);
    }

    #[cfg(test)]
    pub(super) fn unbind_it(&mut self) {
        self.kink_unbind(|_| true);
    }

    /// What the holder's button does. Each device has its own limits, and they hold here too.
    pub(super) fn kink_deal(&mut self, out: &mut Vec<Action>, deal: &Deal, lock: bool, inst: Instant) {
        if deal.buzz > 0 {
            self.kink_buzz(out, deal.buzz, deal.buzz_s);
            let (tune, now) = (self.pattern_shape(deal.pattern).cloned(), self.kink.now);
            if let Some(b) = self.kink.buzz.as_mut().filter(|_| deal.pattern != 0) {
                b.tune = tune.map(|t| (t, now));
            }
        }
        self.kink_estim(out, deal.estim, deal.estim_s);
        let shocker = deal.shocker.trim();
        if !shocker.is_empty() {
            out.extend(self.on_shock(shocker.to_owned(), deal.act, deal.power, deal.ms, inst));
        }
        if lock && deal.lock_min != 0 {
            self.kink_lock(out, i64::from(deal.lock_min) * 60, inst);
        }
    }

    /// One of them still plays.
    pub(super) fn kink_deals(&self) -> bool {
        self.kink.buzz.is_some() || self.kink.estim.is_some()
    }

    /// Something of the kinks goes by size.
    pub(super) fn sizes_count(&self) -> bool {
        self.kink_cfg().is(|k| k.grow.on || k.steps.on || k.feet.on || k.worship.on)
    }

    pub(super) fn size_view(&self) -> Option<crate::kink::SizeView> {
        self.sizes_count().then(|| crate::kink::SizeView::of(&self.kink.book.size))
    }

    /// Something changed that the window and the panels should see.
    pub(super) fn kink_soon(&mut self) {
        self.kink.shown_at = 0;
    }

    /// The e-stim box runs for a moment, below the wearer's maximum of each channel. Not while a viewer uses it.
    fn kink_estim(&mut self, out: &mut Vec<Action>, power: u8, secs: u8) {
        if power == 0 || self.integ.estim_active {
            return;
        }
        self.kink_estim_power(out, power);
        for channel in 0..coyote::CHANNELS as u8 {
            out.extend(self.on_estim_wave(channel, ESTIM_WAVE.to_vec()));
        }
        if self.integ.estim_active {
            self.kink.estim = Some(self.kink.now + i64::from(secs.clamp(1, MAX_ESTIM_S)) * 1000);
        }
    }

    /// In percent of the wearer's maximum on each channel.
    fn kink_estim_power(&mut self, out: &mut Vec<Action>, power: u8) {
        for channel in 0..coyote::CHANNELS as u8 {
            let Some(max) = self.estim_cap(channel) else { continue };
            let strength = (u16::from(max) * u16::from(power.min(100))).div_ceil(100) as u8;
            out.extend(self.on_estim_strength(channel, strength));
        }
    }

    /// The box stops, also what a viewer started on it since: better too early than never.
    fn kink_estim_off(&mut self, out: &mut Vec<Action>) {
        if self.kink.estim.take().is_some() && self.integ.estim_active {
            out.extend(self.on_estim_stop(None));
        }
    }

    /// Something a viewer did, on the haptic vest.
    fn kink_vest(&mut self, out: &mut Vec<Action>, cmd: VestCmd, near: bool) {
        let v = &self.integ.settings.vest;
        if self.vest_feels() && v.feels_kinks() && (!near || v.feels_others()) {
            self.felt.pressed = true;
            out.push(Action::Vest(cmd));
        }
    }

    /// Something a viewer did, on every toy that is still. `full`: how swollen or full of milk, for one that squeezes.
    fn kink_feel(&mut self, out: &mut Vec<Action>, cfg: &KinkSettings, what: Felt, full: f64, near: bool) {
        // The same again plays to its end first, and a reward isn't cut short.
        let busy = self.kink.buzz.as_ref().is_some_and(|b| b.what.is_none_or(|w| w == what));
        if near || !cfg.feel.on || busy || !self.devices_allowed() || self.denied() {
            return;
        }
        let tight = 0.4 + 0.6 * full.clamp(0.0, 1.0) as f32;
        self.kink_run(out, cfg.feel.power, Some(what), |function| match function {
            f if squeezer(f) => what.squeezes().then_some(tight),
            "Vibrate" => Some(1.0),
            _ => None,
        });
    }

    /// A pulse of a growth spurt, on every toy that is still.
    pub(super) fn kink_spurt(&mut self, out: &mut Vec<Action>, power: u8, what: Felt) {
        if self.kink.buzz.is_none() && self.devices_allowed() && !self.denied() {
            self.kink_run(out, power, Some(what), |function| (function == "Vibrate").then_some(1.0));
        }
    }

    /// Every toy that is still buzzes for a moment, never above the wearer's maximum, and stops by itself.
    pub(super) fn kink_buzz(&mut self, out: &mut Vec<Action>, power: u8, secs: u8) {
        // The wearer's own words too: a toy only runs while everything that stops it can.
        if !self.devices_allowed() || self.denied() {
            return;
        }
        self.kink_run(out, power, None, |_| Some(1.0));
        if let Some(b) = &mut self.kink.buzz {
            b.until = self.kink.now + i64::from(secs.clamp(1, MAX_BUZZ_S)) * 1000;
        }
    }

    /// Start every function that is still. `share`: how much of `power` it gets, by its name.
    fn kink_run(&mut self, out: &mut Vec<Action>, power: u8, what: Option<Felt>, share: impl Fn(&str) -> Option<f32>) {
        self.kink_still(out);
        let mut on = Vec::new();
        for t in &self.status.integrations.toys {
            let cap = match ToySource::of(&t.id) {
                Some((ToySource::Intiface, _)) => self.integ.settings.adult.toys.max_level,
                Some((ToySource::Lovense, _)) => self.integ.settings.adult.lovense.max_level,
                None => 0,
            };
            let level = f32::from(power.min(100)) / 100.0 * f32::from(cap.min(100)) / 100.0;
            for (f, name) in t.functions.iter().enumerate() {
                let key = (t.id.clone(), f as u8);
                let Some(part) = share(name) else { continue };
                if level > 0.0 && !self.integ.toy_levels.contains_key(&key) {
                    on.push(Run { key, top: level * part, is: 0.0, squeeze: what.is_some() && squeezer(name) });
                }
            }
        }
        if on.is_empty() {
            return;
        }
        let now = self.kink.now;
        let steps = what.map_or(&[][..], Felt::steps);
        let long: i64 = steps.iter().map(|s| s.0).sum();
        let until = now + if on.iter().any(|r| r.squeeze) { long.max(SQUEEZE_MS) } else { long };
        self.kink.buzz = Some(Buzz { until, on, what, step: 0, next: now + steps.first().map_or(0, |s| s.0), tune: None });
        self.kink_levels(out, steps.first().map_or(1.0, |s| s.1), 1.0);
    }

    /// Move what we run: the ones that vibrate, and the ones that squeeze. What a viewer moved since stays theirs.
    fn kink_levels(&mut self, out: &mut Vec<Action>, vibes: f32, squeeze: f32) {
        let Some(b) = &self.kink.buzz else { return };
        let kicks: Vec<f32> = b.on.iter().map(|r| self.kick_on(&r.key.0)).collect();
        let mut kicks = kicks.into_iter();
        let Some(b) = &mut self.kink.buzz else { return };
        let levels = &mut self.integ.toy_levels;
        b.on.retain_mut(|r| {
            let kick = kicks.next().unwrap_or(0.0);
            if levels.get(&r.key).copied().unwrap_or(0.0) != r.is {
                return false;
            }
            let to = r.top * if r.squeeze { squeeze } else { vibes };
            if to != r.is {
                r.is = to;
                if to > 0.0 {
                    levels.insert(r.key.clone(), to);
                } else {
                    levels.remove(&r.key);
                }
                out.push(Action::Toy { toy: r.key.0.clone(), function: r.key.1, level: to.max(kick) });
            }
            true
        });
    }

    /// The next step of what is felt on the toys, or its end.
    fn kink_pulse(&mut self, out: &mut Vec<Action>, now: i64) {
        let Some(b) = &mut self.kink.buzz else { return };
        if now >= b.until {
            return self.kink_still(out);
        }
        if let Some((tune, from)) = &b.tune {
            if now >= b.next || b.next - now > 1_000 {
                b.next = now + 100;
                let level = tune.at(now - from);
                self.kink_levels(out, level, level);
            }
            return;
        }
        let Some(steps) = b.what.map(Felt::steps) else { return };
        if now >= b.next && b.step < steps.len() {
            b.step += 1;
            let (ms, level) = steps.get(b.step).copied().unwrap_or((0, 0.0));
            b.next += ms;
            self.kink_levels(out, level, 1.0);
        }
    }

    /// The buzz ends.
    pub(super) fn kink_still(&mut self, out: &mut Vec<Action>) {
        self.kink_levels(out, 0.0, 0.0);
        self.kink.buzz = None;
    }

    /// Everything a viewer started on a device ends.
    fn kink_let_go(&mut self, out: &mut Vec<Action>) {
        self.kink_still(out);
        self.kink_estim_off(out);
    }

    /// Viewers can't do anything now: what they started ends.
    pub(super) fn kink_quiet(&mut self, out: &mut Vec<Action>) {
        self.kink_let_go(out);
        self.kink.held.retain(|h| matches!(h.by, By::Word(_)));
        self.kink.doing = None;
        self.worship_over(out, false);
        self.calm_quiet();
        self.more_left();
        self.kink_params(out);
    }

    // ---- trigger words ----

    /// What to listen for. Empty: nothing. The question comes after all words there can be, so its place never moves.
    pub(super) fn kink_phrases(&self) -> Vec<String> {
        let c = self.kink_cfg();
        let on = self.integ.settings.speech.enabled;
        let mut all = if on && c.is(|c| c.words.on) { c.words.phrases() } else { Vec::new() };
        let ask = said(&c.ask.phrase);
        if on && c.is(|c| c.ask.on) && !ask.is_empty() && !all.contains(&ask) {
            all.resize(MAX_WORDS, String::new());
            all.push(ask);
        }
        all
    }

    pub(super) fn kink_ear(&mut self, state: State) {
        self.kink.live.ear = state;
    }

    pub(super) fn kink_unknown(&mut self, words: Vec<String>) {
        self.kink.live.unknown = words;
    }

    /// The wearer said one of their trigger words.
    pub(super) fn on_kink_word(&mut self, n: usize, out: &mut Vec<Action>) {
        // It may have been turned off while the word was on its way.
        let Some(phrase) = self.kink_phrases().get(n).filter(|p| !p.is_empty()).cloned() else { return };
        let now = self.kink.now;
        if n == MAX_WORDS {
            self.kink.live.heard = Some((phrase, now));
            return self.calm_ask(out);
        }
        let Some(word) = self.kink_cfg().words.list.get(n).cloned() else { return };
        if word.does != WordDoes::Stop && self.kink.said.get(&n).is_some_and(|t| (0..WORD_GAP).contains(&(now - t))) {
            return;
        }
        self.kink.said.insert(n, now);
        self.kink.live.heard = Some((phrase, now));
        self.kink.shown_at = 0;
        match word.does {
            WordDoes::Stop => {
                self.kink.held.clear();
                self.kink.book.swell.clear();
                self.more_free();
                self.kink.changed = true;
                let news = !self.safe_mode;
                out.push(Action::Ui(UiEvent::Safeword));
                out.extend(self.set_safe_mode(true));
                // Once more, for a toy that something else moved while Safety mode was on already.
                out.extend(self.stop_toys());
                if news {
                    self.notice(out, NoticeLevel::Warn, "Safety mode is on".into(), "You said your safeword.".into());
                }
            }
            WordDoes::Free => {
                self.kink_free_self(|_| true);
                self.more_free();
            }
            WordDoes::Set => {
                let secs = i64::from(word.set.secs.min(MAX_SET_S));
                let on = self.kink.held.iter().any(|h| h.by == By::Word(n));
                self.kink.held.retain(|h| h.by != By::Word(n));
                // Said again, one without a time ends.
                if !(on && secs == 0) {
                    self.kink_set(&word.set.param, word.set.value, secs, By::Word(n));
                }
            }
            WordDoes::Buzz => self.kink_buzz(out, word.power, word.secs),
            WordDoes::Break => self.stream_pause(out, None),
            WordDoes::Care => self.care_start(out),
            WordDoes::Trance => self.trance_start(out, false),
            WordDoes::Wake => self.trance_wake(),
        }
        self.kink_params(out);
    }

    /// The wearer gets out by themself, and stays out for a while.
    fn kink_free_self(&mut self, which: impl Fn(u32) -> bool) {
        let now = self.kink.now;
        let ids: Vec<u32> = self.kink.held.iter().filter_map(|h| if let By::Bond(id) = h.by { Some(id) } else { None }).filter(|id| which(*id)).collect();
        self.kink.freed.extend(ids.iter().map(|id| (*id, now)));
        self.kink_unbind(|id| ids.contains(&id));
    }

    // ---- the window ----

    pub fn kink_command(&mut self, cmd: KinkCmd) -> Vec<Action> {
        let mut out = Vec::new();
        let cfg = self.kink_cfg().clone();
        // Only who it is done to needs the integration.
        if let KinkCmd::Near { n } = cmd {
            self.kink_near(&mut out, n);
            return out;
        }
        if !cfg.enabled {
            return out;
        }
        let now = self.kink.now;
        match cmd {
            KinkCmd::Learn { on } => {
                self.kink.learn = on.then(|| (now + LEARN, Vec::new()));
                self.kink.shown_at = 0;
                return out;
            }
            KinkCmd::EndWorship => {
                self.worship_over(&mut out, false);
                return out;
            }
            KinkCmd::Ask => {
                self.calm_ask(&mut out);
                return out;
            }
            KinkCmd::Came => {
                self.close_came(&mut out);
                return out;
            }
            KinkCmd::Care { on } => {
                if on { self.care_start(&mut out) } else { self.care_end() }
                return out;
            }
            KinkCmd::Trance { on } => {
                if on { self.trance_start(&mut out, false) } else { self.trance_wake() }
                return out;
            }
            KinkCmd::Slime { on } => {
                self.slime_hold(on);
                return out;
            }
            KinkCmd::Drink => self.bladder_drink(),
            KinkCmd::Go => self.bladder_go(&mut out, false),
            KinkCmd::Clean => self.more_clean(),
            KinkCmd::Swell { part } if cfg.swell.on => self.kink.book.swell(&cfg.swell, part, cfg.swell.step()),
            KinkCmd::Milk if cfg.milk.on => {
                self.kink.book.pull(&cfg.milk);
            }
            KinkCmd::Swell { .. } | KinkCmd::Milk | KinkCmd::Near { .. } => return out,
            KinkCmd::Deflate => self.kink.book.swell.clear(),
            KinkCmd::Heat { on } => {
                self.kink.heat_for = None;
                self.kink.book.heat_over = !on;
                if on {
                    self.kink.book.heat_from = Some(now);
                }
            }
            KinkCmd::Free { id } => {
                self.kink_free_self(|b| id.is_none_or(|i| i == b));
                if id.is_none() {
                    self.more_free();
                }
            }
            KinkCmd::Use if cfg.uses.on => self.kink.book.used(day_of(now)),
            KinkCmd::Use => return out,
            KinkCmd::ResetSize => self.kink.book.size = Default::default(),
            KinkCmd::Wash => self.kink.book.marks = 0,
            KinkCmd::Try { punish } => {
                let deal = if punish { &cfg.collar.punish } else { &cfg.collar.reward };
                self.kink_deal(&mut out, deal, false, Instant::now());
            }
            KinkCmd::Reset => {
                let b = &self.kink.book;
                self.kink.book = Book { size: b.size.clone(), at: b.at, swell: b.swell.clone(), milk: b.milk, heat_from: b.heat_from, heat_over: b.heat_over, more: crate::kinky::KinkyBook { spanks: 0, spanks_today: 0, accidents: 0, ..b.more.clone() }, ..Book::default() };
            }
        }
        self.kink.changed = true;
        self.kink.shown_at = 0;
        self.kink_params(&mut out);
        self.kink_save(&mut out);
        out
    }

    fn kink_save(&mut self, out: &mut Vec<Action>) {
        self.kink.changed = false;
        self.kink.saved_at = self.kink.now;
        out.push(Action::SaveKink(Box::new(self.kink.book.clone())));
    }

    // ---- every tick ----

    /// Called every ~50 ms, before the sliders move. True when the window has something new to show.
    pub(super) fn kink_tick(&mut self, out: &mut Vec<Action>, zones: &[Zone], depths: &[[f32; 2]], now: i64) -> bool {
        let cfg = self.kink_cfg().clone();
        self.kink.now = now;
        // What is only felt for a pump doesn't pump again.
        let felt = self.kink.buzz.as_ref().filter(|b| b.what.is_some());
        let toy = self.integ.toy_levels.iter().filter(|(k, _)| !felt.is_some_and(|b| b.on.iter().any(|r| r.key == **k))).map(|(_, l)| *l).fold(0.0, f32::max);
        let pregnant = self.status.integrations.pregnancy.as_ref().is_some_and(|p| p.pregnant);
        let fertile = nyamote_protocol::cycle::fertile_at(self.cycle.0, self.cycle.1, now / 1000);
        if cfg.enabled {
            self.kink.book.pass(&cfg, pregnant, self.kink_faster(), toy, now);
        }
        self.kink.heat_for = self.kink.heat_for.filter(|h| (h.0..h.1).contains(&now) && !self.body_still());
        let lit = self.kink.heat_for.is_some();
        let heat = cfg.is(|c| c.heat.on) && (self.kink.book.heat(&cfg.heat, fertile, now) || lit);
        if heat != self.kink.heat {
            self.kink.heat = heat;
            self.kink.changed = true;
            let what = if cfg.heat.rut { "rut" } else { "heat" };
            if cfg.is(|c| c.heat.on) {
                self.vr(out, Topic::Kinks, 60, "Heat", if heat { format!("You are in {what}.") } else { format!("Your {what} is over.") });
            }
        }
        if self.kink_wants_zones() {
            let depth = zones.iter().zip(depths).filter(|(z, _)| z.kind == ZoneKind::Socket).map(|(_, d)| d[1]).fold(0.0, f32::max);
            self.kink_inside(&cfg, depth, now);
        }
        if cfg.uses.daily && self.kink.book.marks > 0 && self.kink.book.marks_day != day_of(now) {
            self.kink.book.marks = 0;
            self.kink.changed = true;
        }
        self.kink_pulse(out, now);
        if self.kink.estim.is_some_and(|t| now >= t) {
            self.kink_estim_off(out);
        }
        self.kink_leak(&cfg, now);
        self.milk_tick(out, &cfg);
        self.feet_tick(out, &cfg, zones, depths);
        let deepest = zones.iter().zip(depths).filter(|(z, _)| z.kind == ZoneKind::Socket).map(|(_, d)| d[1]).fold(0.0, f32::max);
        self.more_tick(out, &cfg, deepest);
        self.kink_wear(out, &cfg);
        if self.kink.learn.as_ref().is_some_and(|l| !(0..=LEARN).contains(&(l.0 - now)) || !cfg.is(|c| c.bonds.on)) {
            self.kink.learn = None;
            self.kink.shown_at = 0;
        }
        // What is over, or was switched off.
        let ends = self.kink.held.len();
        let estrus = heat && !self.body_quiet();
        self.kink.held.retain(|h| {
            let on = match h.by {
                By::Command => cfg.is(|c| c.pet.on),
                By::Word(n) => cfg.is(|c| c.words.on && n < c.words.list.len()),
                By::Bond(id) => cfg.is(|c| c.bonds.on && c.bonds.items().any(|b| b.id == id)),
                By::Leak => cfg.is(|c| c.milk.on && c.milk.leak || c.heat.on && c.heat.leak),
                By::Estrus => estrus,
                By::Soles => cfg.is(|c| c.feet.on),
            };
            on && h.until.is_none_or(|t| now < t)
        });
        if ends != self.kink.held.len() {
            self.kink.shown_at = 0;
        }
        self.kink.doing = self.kink.doing.filter(|d| now < d.1);
        self.kink.freed.retain(|_, t| (0..FREED).contains(&(now - *t)));
        self.kink_params(out);
        self.kink_mark(out, &cfg);
        if cfg.enabled && self.kink.book.size.would_earn() {
            for a in self.kink.book.size.earn(now) {
                self.vr(out, Topic::Kinks, 0, "Achievement", a.name);
            }
            self.kink.changed = true;
        }
        if cfg.enabled && (self.kink.changed && now - self.kink.saved_at >= SEND_EVERY || !(0..SAVE_EVERY).contains(&(now - self.kink.saved_at))) {
            self.kink_save(out);
        }
        let status = self.sharing.then(|| self.kink_status()).flatten();
        self.kink_send(out, now, status);
        if (0..SHOW_EVERY).contains(&(now - self.kink.shown_at)) {
            return false;
        }
        self.kink.shown_at = now;
        self.kink_show(&cfg)
    }

    /// Almost full of milk, or in heat, Thicc Water drips now and then.
    fn kink_leak(&mut self, cfg: &KinkSettings, now: i64) {
        let wants = [self.kink.book.full(&cfg.milk) >= LEAK_FROM, self.kink.heat];
        for (i, want) in wants.into_iter().enumerate() {
            let at = self.kink.leak_at[i];
            let Some(name) = self.kink.leaks[i].clone().filter(|_| want) else {
                self.kink.leak_at[i] = 0;
                continue;
            };
            if self.safe_mode || self.safety != 0 || self.kink_holds(&name) || (0..LEAK_EVERY).contains(&(now - at)) {
                continue;
            }
            self.kink.leak_at[i] = now;
            self.kink_set(&name, 1.0, LEAK_S, By::Leak);
        }
    }

    /// Did someone finish inside, or stay long enough to count?
    fn kink_inside(&mut self, cfg: &KinkSettings, depth: f32, now: i64) {
        if self.kink.finish.step(depth, &Plan::default(), now) {
            self.kink_came();
        }
        let k = &mut self.kink;
        if depth > IN {
            let v = k.visit.get_or_insert((0, now, false));
            v.0 += (now - v.1).clamp(0, 1_000);
            v.1 = now;
            if v.0 >= VISIT && !v.2 {
                v.2 = true;
                if cfg.uses.on && cfg.uses.count == UseWhat::Visit {
                    k.book.used(day_of(now));
                    k.changed = true;
                }
            }
        } else if k.visit.is_some_and(|v| !(0..VISIT_OVER).contains(&(now - v.1))) {
            k.visit = None;
        }
    }

    /// Set what is held, and give the rest back.
    fn kink_params(&mut self, out: &mut Vec<Action>) {
        let from = out.len();
        let Some(a) = self.avatar.as_mut() else { return };
        let (k, holds) = (&self.kink, &mut self.holds);
        let who = |h: &Held| if matches!(h.by, By::Bond(_)) { Who::Bond } else { Who::Kink };
        for w in [Who::Bond, Who::Kink] {
            holds.back(w, a, out, |n| !k.held.iter().any(|h| h.param == n));
        }
        // The second is for a clock that was set back.
        for h in k.held.iter().filter(|h| k.now >= h.after || h.after - k.now > WAKE) {
            holds.set(who(h), a, out, &h.param, |_| h.value, k.now);
        }
        // A bond in the place of a command, or the other way around.
        for w in [Who::Bond, Who::Kink] {
            holds.back(w, a, out, |n| !k.held.iter().any(|h| h.param == n && who(h) == w));
        }
        self.kink_tell(out, from);
    }

    /// VRChat's echo of what we just set is no change, so the panels hear it here.
    fn kink_tell(&mut self, out: &[Action], from: usize) {
        let sets: Vec<(String, Value)> = out[from..].iter().filter_map(|x| if let Action::Osc(OscOut::Param { name, value }) = x { Some((name.clone(), *value)) } else { None }).collect();
        for (name, value) in sets {
            if !self.blocked(&name) && !self.suppressed.contains(&name) {
                self.pending.insert(name, value);
            }
        }
    }

    /// The marks on the avatar follow the count.
    fn kink_mark(&mut self, out: &mut Vec<Action>, cfg: &KinkSettings) {
        if !cfg.is(|c| c.uses.on) || self.kink.marks.is_empty() {
            return;
        }
        let n = self.kink.book.marks;
        // Nothing to show on a fresh avatar: whatever the wearer put on stays.
        let was = *self.kink.marked.get_or_insert(0);
        if was == n {
            return;
        }
        self.kink.marked = Some(n);
        for (i, name) in self.kink.marks.clone().into_iter().enumerate() {
            let Some(kind) = self.avatar.as_ref().and_then(|a| a.params.get(&name)).map(|p| p.kind) else { continue };
            let value = match kind {
                ParamKind::Bool => Value::Bool((i as u32) < n),
                ParamKind::Int => Value::Int(n.min(255) as i32),
                ParamKind::Float => Value::Float((n as f32 / f32::from(cfg.uses.full.max(1))).min(1.0)),
            };
            if self.avatar_value(&name) != Some(value) {
                self.own_set(out, &name, value);
            }
        }
    }

    /// The sliders that swell or fill now: which one, how far, and the most. `step`: how far one goes at once.
    pub(super) fn kink_sizes(&mut self, step: f64) -> Vec<(String, f64, f32)> {
        let cfg = self.kink_cfg().clone();
        let k = &mut self.kink;
        let mut out = Vec::new();
        for i in 0..4 {
            let part = SwellPart::ALL.get(i);
            let goal = match part {
                _ if k.closing => 0.0,
                Some(p) if cfg.is(|c| c.swell.on && c.swell.has(*p)) => k.book.swell.get(p).copied().unwrap_or(0.0),
                None if cfg.is(|c| c.milk.on && c.milk.grow) => k.book.full(&cfg.milk),
                _ => 0.0,
            };
            k.shown[i] = if k.closing { 0.0 } else { k.shown[i] + (goal - k.shown[i]).clamp(-step, step) };
            let most = if part.is_some() { cfg.swell.max } else { cfg.milk.max };
            let slider = k.sliders[part.map_or(at(SwellPart::Breasts), |p| at(*p))].clone();
            if let Some(name) = slider.filter(|_| k.shown[i] > 0.0) {
                out.push((name, k.shown[i], f32::from(most.clamp(10, 100)) / 100.0));
            }
        }
        out
    }

    /// A slider is away from where the wearer had it, or should be.
    pub(super) fn kink_grows(&self) -> bool {
        let c = self.kink_cfg();
        self.kink.shown.iter().any(|s| *s > 0.0) || c.is(|c| c.swell.on && !self.kink.book.swell.is_empty() || c.milk.on && c.milk.grow && self.kink.book.milk > 0.0)
    }

    /// What panels get. `None`: nothing is on.
    pub(super) fn kink_status(&self) -> Option<KinkStatus> {
        let c = self.kink_cfg();
        if !c.shown() {
            return None;
        }
        let (k, b) = (&self.kink, &self.kink.book);
        let (ask, care) = self.calm_status();
        let (worship, feet) = self.feet_status(c);
        let secs = |ms: i64| ms.div_euclid(1000);
        let mut status = KinkStatus {
            swell: c.swell.on.then(|| Swell {
                who: c.swell.who,
                parts: SwellPart::ALL.into_iter().filter(|p| c.swell.has(*p)).map(|part| SwellNow { part, pct: pct(b.swell.get(&part).copied().unwrap_or(0.0)) }).collect(),
            }),
            milk: c.milk.on.then(|| Milk { who: c.milk.who, pct: pct(b.full(&c.milk)), ml: b.milked_ml.round() as u64 }),
            heat: (k.heat && c.heat.show).then_some(if c.heat.rut { HeatKind::Rut } else { HeatKind::Heat }),
            pet: c.pet.on.then(|| Pet {
                who: c.pet.who,
                name: tidy(&c.pet.name),
                commands: c.pet.commands().map(|x| KinkItem { id: x.id, name: tidy(&x.name) }).collect(),
                treats: b.treats,
                doing: k.doing.map(|d| d.0),
            }),
            bonds: c.bonds.on.then(|| Bonds {
                who: c.bonds.who,
                list: c
                    .bonds
                    .items()
                    .filter(|x| self.kink_named(&x.param).is_some())
                    .map(|x| Bond { id: x.id, name: tidy(&x.name), max_min: x.max(), until: k.held.iter().find(|h| h.by == By::Bond(x.id)).and_then(|h| h.until).map(secs), out: k.freed.contains_key(&x.id), worn: !k.held.iter().any(|h| h.by == By::Bond(x.id)) && k.worn.as_ref().is_some_and(|w| w.contains(&x.id)) })
                    .collect(),
                real: c.bonds.real && !self.locks_listed().is_empty(),
            }),
            uses: (c.uses.on && c.uses.show).then_some(Uses { marks: b.marks, total: b.used }),
            collar: c.collar.on.then(|| Collar { reward: c.collar.reward.any(), punish: c.collar.punish.any() }),
            ask,
            care,
            worship,
            feet,
            soles: self.soles_status(c),
            ..KinkStatus::default()
        };
        self.more_status(c, &mut status);
        Some(status)
    }

    fn kink_send(&mut self, out: &mut Vec<Action>, now: i64, status: Option<KinkStatus>) {
        // Hiding it does not wait.
        let k = &self.kink;
        if !self.connected || k.sent == status || (status.is_some() && (0..SEND_EVERY).contains(&(now - k.sent_at))) {
            return;
        }
        self.kink.sent = status.clone();
        self.kink.sent_at = now;
        out.push(Action::Server(BridgeMsg::Kinks { status }));
    }

    /// A new connection: the server knows nothing yet.
    pub(super) fn kink_unsent(&mut self) {
        self.kink.sent = None;
        self.kink.sent_at = 0;
    }

    fn kink_show(&mut self, cfg: &KinkSettings) -> bool {
        let k = &self.kink;
        let mut seen = BTreeSet::new();
        let live = if cfg.enabled {
            let b = &k.book;
            KinkLive {
                swell: SwellPart::ALL.into_iter().filter(|p| cfg.swell.on && cfg.swell.has(*p)).map(|part| KinkPart { part, slider: k.sliders[at(part)].clone(), pct: pct(b.swell.get(&part).copied().unwrap_or(0.0)) }).collect(),
                milk: pct(b.full(&cfg.milk)),
                // In steps, so the window isn't redrawn for a drop.
                milk_ml: (b.milk / 10.0).round() as u32 * 10,
                milked_ml: b.milked_ml.round() as u64,
                milkings: b.milkings,
                heat: k.heat,
                heat_until: b.heat_from.filter(|_| k.heat && cfg.heat.when != crate::kink::HeatWhen::Cycle).map(|t| t + i64::from(cfg.heat.days.clamp(1, 14)) * 86_400_000),
                bonds: k
                    .held
                    .iter()
                    .filter_map(|h| match (h.by, h.until) {
                        (By::Bond(id), Some(until)) if seen.insert(id) => Some(KinkHeld { id, name: cfg.bonds.items().find(|b| b.id == id).map(|b| tidy(&b.name)).unwrap_or_default(), until }),
                        _ => None,
                    })
                    .collect(),
                doing: k.doing.and_then(|d| cfg.pet.commands().find(|c| c.id == d.0)).map(|c| tidy(&c.name)),
                treats: b.treats,
                commands: b.commands,
                marks: b.marks,
                used: b.used,
                marks_on: k.marks.clone(),
                leak_milk: k.leaks[0].clone(),
                leak_heat: k.leaks[1].clone(),
                milked: self.milk_felt(),
                milk_with: k.milk_with.clone(),
                finds: k.finds.clone(),
                learning: k.learn.is_some(),
                // What is off again at the end was only tried.
                learned: k.learn.iter().flat_map(|l| &l.1).filter(|s| s.0.value != 0.0 && s.1 <= RESTLESS).map(|s| s.0.clone()).take(MAX_ALSO + 1).collect(),
                ear: k.live.ear.clone(),
                unknown: k.live.unknown.clone(),
                heard: k.live.heard.clone(),
                last: k.live.last.clone(),
                calm: self.calm_live(),
                feet: k.feet.live.clone(),
                more: k.more.live.clone(),
            }
        } else {
            KinkLive { ear: k.live.ear.clone(), ..KinkLive::default() }
        };
        std::mem::replace(&mut self.kink.live, live.clone()) != live
    }

    /// The bridge is closing: everything held goes back. Comes before [`Engine::vore_end`], which moves the sliders.
    pub fn kink_end(&mut self) -> Vec<Action> {
        let mut out = Vec::new();
        self.kink.held.clear();
        self.kink_quiet(&mut out);
        self.more_end(&mut out);
        self.kink.closing = true;
        if self.kink_cfg().enabled {
            self.kink_save(&mut out);
        }
        out
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::tests::{desc_with, ready};
    use super::*;
    use crate::integrations::{Event, IntegrationSettings, ShockerCaps};
    use crate::kink::{BondItem, PetCommand, Set, Word};
    use crate::speech::SpeechEvent;
    use crate::integrations::coyote::EstimCmd;
    use crate::integrations::locks::{LockFound, LockService};
    use nyamote_protocol::bridge::{EstimLive, ServerMsg, ShockAction, StopReason, Toy};
    use nyamote_protocol::kink::KinkWho;

    const T0: i64 = 1_790_000_000_000;
    pub const TOY: &str = "bp:0";
    const PARAMS: &[(&str, ParamKind)] = &[
        ("Belly Size", ParamKind::Float),
        ("Boob Size", ParamKind::Float),
        ("Cuffs", ParamKind::Bool),
        ("Kneel", ParamKind::Bool),
        ("Emote", ParamKind::Int),
        ("Tally 1", ParamKind::Bool),
        ("Tally 2", ParamKind::Bool),
        ("OGB/Orf/Pussy/PenOthers", ParamKind::Float),
    ];

    pub struct Rig {
        pub e: Engine,
        now: i64,
    }

    impl Rig {
        pub fn new(change: impl Fn(&mut KinkSettings)) -> Self {
            let mut e = ready();
            let mut s = IntegrationSettings::default();
            s.speech.enabled = true;
            s.adult.kink.enabled = true;
            s.adult.kink.bonds.list = vec![BondItem { id: 3, name: "Cuffs".into(), param: "Cuffs".into(), max_min: 10, ..Default::default() }];
            s.adult.kink.bonds.who = KinkWho::Everyone;
            s.adult.kink.pet.list = vec![
                PetCommand { id: 1, name: "Kneel".into(), set: Set { param: "Kneel".into(), value: 1.0, secs: 20 } },
                PetCommand { id: 2, name: "Speak".into(), set: Set::default() },
            ];
            s.adult.toys.enabled = true;
            s.adult.toys.max_level = 50;
            s.adult.openshock.enabled = true;
            s.adult.openshock.token = Some("t".into());
            s.adult.openshock.shockers.insert("sh1".into(), ShockerCaps { exposed: true, shock_enabled: true, max_intensity: 30, cooldown_ms: 0, ..Default::default() });
            change(&mut s.adult.kink);
            e.set_integrations(s);
            e.on_avatar(desc_with(PARAMS));
            e.on_integration(Event::Toys { source: ToySource::Intiface, toys: vec![super::super::integ::vibe(TOY)] }, Instant::now());
            e.on_integration(Event::ShockersFound(vec![("sh1".into(), "Collar".into())]), Instant::now());
            let mut r = Self { e, now: T0 };
            r.run(1);
            r
        }

        pub fn run(&mut self, secs: i64) -> Vec<Action> {
            (0..secs * 20)
                .flat_map(|_| {
                    self.now += 50;
                    self.e.sps_tick(self.now).0
                })
                .collect()
        }

        pub fn tick(&mut self) -> Vec<Action> {
            self.now += 50;
            self.e.sps_tick(self.now).0
        }

        pub fn ticks(&mut self, n: usize) -> Vec<Action> {
            (0..n).flat_map(|_| self.tick()).collect()
        }

        pub fn skip(&mut self, secs: i64) -> Vec<Action> {
            self.now += secs * 1000;
            self.run(1)
        }

        pub fn act(&mut self, act: KinkAct, collar: bool) -> Vec<Action> {
            self.e.on_server(ServerMsg::Kink { name: "Fox\n".into(), collar, act }, Instant::now())
        }

        pub fn say(&mut self, n: usize) -> Vec<Action> {
            self.e.on_integration(Event::Speech(SpeechEvent::Word(n)), Instant::now())
        }

        pub fn val(&self, name: &str) -> f32 {
            self.e.avatar.as_ref().unwrap().values[name].as_f32()
        }

        pub fn change(&mut self, f: impl Fn(&mut KinkSettings)) {
            self.settings(|s| f(&mut s.adult.kink));
        }

        /// As the window does it.
        pub fn settings(&mut self, f: impl Fn(&mut IntegrationSettings)) {
            let mut s = self.e.integrations().clone();
            f(&mut s);
            self.e.set_integrations(s);
        }

        fn lock(&mut self) {
            self.settings(|s| (s.adult.chaster.enabled, s.adult.chaster.token) = (true, Some("t".into())));
            let l = LockFound { service: LockService::Chaster, id: "real".into(), title: String::new(), ends_at: None, frozen: false, test: false, ready: false, emergency: false };
            self.e.on_integration(Event::Locks { service: LockService::Chaster, locks: vec![l] }, Instant::now());
        }
    }

    const BELLY: KinkAct = KinkAct::Inflate { part: SwellPart::Belly };
    const CUFFS: KinkAct = KinkAct::Bond { id: 3, mins: 5 };

    fn toys(out: &[Action]) -> Vec<f32> {
        out.iter().filter_map(|a| if let Action::Toy { level, .. } = a { Some(*level) } else { None }).collect()
    }

    fn told(out: &[Action]) -> Option<&KinkStatus> {
        out.iter().rev().find_map(|a| if let Action::Server(BridgeMsg::Kinks { status }) = a { status.as_ref() } else { None })
    }

    #[test]
    fn off_by_default_and_each_part_by_itself() {
        let mut r = Rig::new(|_| {});
        assert!(!r.e.integration_state().kinks);
        for act in [BELLY, KinkAct::Milk, KinkAct::Command { id: 1 }, KinkAct::Treat, CUFFS, KinkAct::Reward, KinkAct::Punish] {
            assert!(r.act(act, true).is_empty(), "{act:?}");
        }
        r.change(|k| k.swell.on = true);
        assert!(r.e.integration_state().kinks);
        r.act(BELLY, false);
        assert_eq!(r.e.kink.book.swell[&SwellPart::Belly], 0.1);
        assert!(r.act(KinkAct::Inflate { part: SwellPart::Balls }, false).is_empty(), "the balls are off");
        r.change(|k| k.enabled = false);
        assert!(!r.e.integration_state().kinks);
        r.skip(5);
        assert!(r.act(BELLY, false).is_empty());
    }

    #[test]
    fn the_belly_swells_and_the_wearers_own_size_comes_back() {
        let mut r = Rig::new(|k| (k.swell.on, k.swell.step, k.swell.max) = (true, 50, 80));
        r.e.on_param("Belly Size", Value::Float(0.2));
        r.act(BELLY, false);
        r.act(BELLY, false);
        r.run(3);
        assert!((r.val("Belly Size") - 0.5).abs() < 0.01, "half the way from their own to their maximum, once: {}", r.val("Belly Size"));
        assert!(r.e.on_server(ServerMsg::Set { name: "Belly Size".into(), value: Value::Float(1.0) }, Instant::now()).is_empty(), "ours for now");
        r.skip(400);
        r.run(3);
        assert!((r.val("Belly Size") - 0.2).abs() < 0.001);
        r.act(BELLY, false);
        r.run(2);
        r.e.kink_end();
        r.e.vore_end();
        assert!((r.val("Belly Size") - 0.2).abs() < 0.001, "also when the bridge closes");
    }

    #[test]
    fn milk_fills_the_breasts() {
        let mut r = Rig::new(|k| k.milk.on = true);
        assert!(r.act(KinkAct::Milk, false).is_empty(), "nothing there yet");
        r.skip(4 * 3600);
        r.run(5);
        assert!((r.val("Boob Size") - 0.6).abs() < 0.01);
        r.act(KinkAct::Milk, false);
        let out = r.run(3);
        let m = told(&out).unwrap().milk.clone().unwrap();
        assert_eq!((m.pct, m.ml), (88, 96));
    }

    #[test]
    fn bonds_end_by_themselves_and_never_pass_the_maximum() {
        let mut r = Rig::new(|k| k.bonds.on = true);
        r.act(CUFFS, false);
        assert_eq!(r.val("Cuffs"), 1.0);
        assert!(r.e.on_server(ServerMsg::Set { name: "Cuffs".into(), value: Value::Bool(false) }, Instant::now()).is_empty(), "no other control opens them");
        r.skip(200);
        r.act(KinkAct::Bond { id: 3, mins: 999 }, false);
        r.skip(390);
        assert_eq!(r.val("Cuffs"), 1.0);
        r.skip(15);
        assert_eq!(r.val("Cuffs"), 0.0, "ten minutes since they went on, whatever is pressed");
        r.act(CUFFS, false);
        r.act(KinkAct::Free { id: 3 }, false);
        r.run(1);
        r.act(KinkAct::Free { id: 3 }, false);
        assert_eq!(r.val("Cuffs"), 0.0);
        assert!(r.act(KinkAct::Bond { id: 9, mins: 5 }, false).is_empty());
    }

    #[test]
    fn the_wearer_always_gets_out() {
        let ways: [fn(&mut Rig); 7] = [
            |r| drop(r.e.on_param("Cuffs", Value::Bool(false))),
            |r| drop(r.e.kink_command(KinkCmd::Free { id: None })),
            |r| drop(r.say(1)),
            |r| drop(r.say(0)),
            |r| drop(r.e.set_safe_mode(true)),
            |r| drop(r.e.set_sharing(false, StopReason::Wearer)),
            |r| drop(r.e.on_disconnected(super::super::Link::Connecting)),
        ];
        for (i, way) in ways.into_iter().enumerate() {
            let mut r = Rig::new(|k| {
                (k.bonds.on, k.words.on) = (true, true);
                k.words.list = vec![Word { phrase: "Red!".into(), ..Default::default() }, Word { phrase: "let me go".into(), does: WordDoes::Free, ..Default::default() }];
            });
            r.act(CUFFS, false);
            assert_eq!(r.val("Cuffs"), 1.0);
            r.skip(5);
            way(&mut r);
            r.run(1);
            assert_eq!(r.val("Cuffs"), 0.0, "way {i}");
            if i < 3 {
                assert!(r.act(CUFFS, false).is_empty(), "not again at once, way {i}");
                r.skip(601);
                assert!(!r.act(CUFFS, false).is_empty());
            }
        }
    }

    #[test]
    fn a_new_avatar_or_the_switch_frees_too() {
        let mut r = Rig::new(|k| k.bonds.on = true);
        r.act(CUFFS, false);
        let mut same = desc_with(PARAMS);
        same.params.iter_mut().find(|p| p.name == "Cuffs").unwrap().value = Some(Value::Bool(true));
        r.e.on_avatar(same);
        r.run(1);
        assert_eq!(r.val("Cuffs"), 0.0);
        r.act(CUFFS, false);
        r.change(|k| k.bonds.on = false);
        r.run(1);
        assert_eq!(r.val("Cuffs"), 0.0);
    }

    #[test]
    fn commands_hold_a_parameter_and_count() {
        let mut r = Rig::new(|k| (k.pet.on, k.pet.who) = (true, KinkWho::Collar));
        assert!(r.act(KinkAct::Command { id: 1 }, false).is_empty(), "only for the holder");
        r.act(KinkAct::Command { id: 1 }, true);
        assert_eq!(r.val("Kneel"), 1.0);
        let out = r.skip(2);
        assert_eq!(told(&out).unwrap().pet.as_ref().unwrap().doing, Some(1));
        r.act(KinkAct::Command { id: 2 }, true);
        assert_eq!(r.val("Kneel"), 0.0, "one at a time");
        r.skip(3);
        r.act(KinkAct::Command { id: 1 }, true);
        r.act(KinkAct::Treat, true);
        r.skip(21);
        assert_eq!(r.val("Kneel"), 0.0);
        assert_eq!((r.e.kink.book.commands, r.e.kink.book.treats), (3, 1));
    }

    #[test]
    fn the_safeword_stops_everything() {
        let mut r = Rig::new(|k| {
            (k.swell.on, k.words.on) = (true, true);
            k.words.list = vec![Word { phrase: "red".into(), ..Default::default() }];
        });
        r.e.on_server(ServerMsg::ToyLevel { toy: TOY.into(), function: 0, level: 1.0 }, Instant::now());
        r.act(BELLY, false);
        let out = r.say(0);
        assert_eq!(toys(&out), [0.0]);
        assert!(r.e.safe_mode && r.e.kink.book.swell.is_empty());
        assert!(out.contains(&Action::Ui(UiEvent::Safeword)) && out.contains(&Action::Server(BridgeMsg::SafeMode { on: true })));
        assert!(r.act(BELLY, true).is_empty());
        // Speech recognition off: nothing is listened for, and a late word does nothing.
        let mut r = Rig::new(|k| k.words.list = vec![Word { phrase: "red".into(), ..Default::default() }]);
        assert!(r.e.kink_phrases().is_empty() && r.say(0).is_empty() && !r.e.safe_mode);
    }

    #[test]
    fn words_set_and_buzz() {
        let set = |param: &str, value, secs| Set { param: param.into(), value, secs };
        let mut r = Rig::new(|k| {
            k.words.on = true;
            k.words.list = vec![
                Word { phrase: "good girl".into(), does: WordDoes::Set, set: set("Emote", 4.0, 0), ..Default::default() },
                Word { phrase: "drop".into(), does: WordDoes::Buzz, power: 80, secs: 3, ..Default::default() },
            ];
        });
        assert_eq!(r.e.kink_phrases(), ["good girl", "drop"]);
        r.say(0);
        assert_eq!(r.val("Emote"), 4.0);
        r.say(0);
        assert_eq!(r.val("Emote"), 4.0, "the same word twice in one breath");
        r.skip(3);
        r.say(0);
        assert_eq!(r.val("Emote"), 0.0, "said again it ends");
        assert_eq!(toys(&r.say(1)), [0.4], "of their own maximum");
        assert_eq!(toys(&r.run(4)), [0.0]);
        r.e.set_safe_mode(true);
        r.skip(3);
        assert!(toys(&r.say(1)).is_empty());
        r.say(7);
    }

    #[test]
    fn the_holder_rewards_and_punishes_inside_every_limit() {
        let deal = Deal { shocker: "sh1".into(), act: ShockAction::Shock, power: 90, ms: 60_000, ..Deal::default() };
        let mut r = Rig::new(|k| (k.collar.on, k.collar.punish) = (true, deal.clone()));
        assert!(r.act(KinkAct::Punish, false).is_empty(), "only the holder");
        let out = r.act(KinkAct::Punish, true);
        assert!(out.iter().any(|a| matches!(a, Action::Shock { intensity: 30, duration_ms, .. } if *duration_ms < 60_000)), "{out:?}");
        assert!(r.act(KinkAct::Reward, true).is_empty(), "a moment between them");
        r.skip(11);
        assert_eq!(toys(&r.act(KinkAct::Reward, true)), [0.2]);
        assert_eq!(toys(&r.act(KinkAct::Left, false)), [0.0], "it ends when they leave");
        r.skip(11);
        r.act(KinkAct::Reward, true);
        r.e.on_server(ServerMsg::ToyLevel { toy: TOY.into(), function: 0, level: 0.2 }, Instant::now());
        assert!(toys(&r.run(6)).is_empty(), "what a viewer moved since stays theirs");
        r.skip(11);
        r.e.set_safe_mode(true);
        assert!(r.act(KinkAct::Punish, true).is_empty());
    }

    #[test]
    fn marks_fill_up_and_wash_off() {
        let mut r = Rig::new(|k| k.uses.on = true);
        assert_eq!(r.e.kink.marks, ["Tally 1", "Tally 2"]);
        r.e.on_param("Tally 2", Value::Bool(true));
        r.run(1);
        assert_eq!(r.val("Tally 2"), 1.0, "what the wearer put on stays until there is something to count");
        r.e.kink_command(KinkCmd::Use);
        r.run(1);
        assert_eq!((r.val("Tally 1"), r.val("Tally 2")), (1.0, 0.0));
        (0..3).for_each(|_| drop(r.e.kink_command(KinkCmd::Use)));
        r.run(1);
        assert_eq!((r.val("Tally 1"), r.val("Tally 2")), (1.0, 1.0));
        r.e.kink_command(KinkCmd::Wash);
        let out = r.run(2);
        assert_eq!((r.val("Tally 1"), r.val("Tally 2")), (0.0, 0.0));
        assert_eq!(told(&out).unwrap().uses, Some(Uses { marks: 0, total: 4 }));
    }

    #[test]
    fn a_visit_counts_once() {
        let mut r = Rig::new(|k| (k.uses.on, k.uses.count) = (true, UseWhat::Visit));
        for (depth, secs) in [(0.5, 8), (0.0, 30), (0.5, 8), (0.0, 30), (0.4, 60)] {
            r.e.on_param("OGB/Orf/Pussy/PenOthers", Value::Float(depth));
            r.run(secs);
        }
        assert_eq!(r.e.kink.book.used, 1);
        r.e.on_param("OGB/Orf/Pussy/PenOthers", Value::Float(0.0));
        r.run(130);
        r.e.on_param("OGB/Orf/Pussy/PenOthers", Value::Float(0.5));
        r.run(12);
        assert_eq!(r.e.kink.book.used, 2);
    }

    #[test]
    fn heat_makes_more_of_a_finish() {
        let mut r = Rig::new(|k| k.heat.on = true);
        assert_eq!(r.e.kink_more(), (1.0, 1));
        r.e.kink_command(KinkCmd::Heat { on: true });
        let out = r.run(1);
        assert_eq!(told(&out).unwrap().heat, Some(HeatKind::Heat));
        assert!(r.e.kink_more() == (1.5, 2) && r.e.kink_arousal() == Some(HEAT_AROUSED));
        r.e.kink_command(KinkCmd::Heat { on: false });
        r.run(1);
        assert_eq!(r.e.kink_more(), (1.0, 1));
        // The cycle starts it by itself.
        r.change(|k| k.heat.when = crate::kink::HeatWhen::Cycle);
        let day = 86_400;
        r.e.on_server(ServerMsg::Cycle { start: r.now / 1000 - 12 * day, length: 28 * day, fertile: false }, Instant::now());
        r.run(1);
        assert_eq!(r.e.kink_more().0, 1.5);
    }

    #[test]
    fn every_act_has_its_own_feel_and_stops() {
        let mut r = Rig::new(|k| {
            (k.pet.on, k.swell.on, k.swell.toys, k.swell.step, k.milk.on, k.feel.on, k.feel.power) = (true, true, true, 50, true, true, 80);
        });
        let max = Toy { id: "lv:1".into(), name: "Max".into(), functions: vec!["Vibrate".into(), "Pump".into()] };
        r.settings(|s| (s.adult.lovense.enabled, s.adult.lovense.max_level) = (true, 100));
        r.e.on_integration(Event::Toys { source: ToySource::Lovense, toys: vec![max] }, Instant::now());
        let of = |out: &[Action], id: &str, f: u8| -> Vec<f32> {
            out.iter().filter_map(|a| if let Action::Toy { toy, function, level } = a { (toy == id && *function == f).then_some((*level * 100.0).round() / 100.0) } else { None }).collect()
        };
        let mut out = r.act(KinkAct::Treat, false);
        out.extend(r.run(1));
        assert_eq!(of(&out, TOY, 0), [0.4, 0.0, 0.4, 0.0], "two short ones, inside the maximum");
        assert!(of(&out, "lv:1", 1).is_empty(), "a treat doesn't squeeze");
        let mut out = r.act(BELLY, false);
        out.extend(r.run(2));
        assert_eq!(of(&out, TOY, 0), [0.16, 0.28, 0.4, 0.0]);
        assert_eq!(of(&out, "lv:1", 1), [0.56], "half swollen: not all the way");
        assert_eq!(of(&r.run(2), "lv:1", 1), [0.0]);
        assert!(r.e.kink.book.swell[&SwellPart::Belly] <= 0.5, "what is felt doesn't pump more");
        // What a viewer moves meanwhile is theirs.
        r.act(KinkAct::Command { id: 2 }, false);
        r.e.on_server(ServerMsg::ToyLevel { toy: TOY.into(), function: 0, level: 1.0 }, Instant::now());
        assert!(of(&r.run(4), TOY, 0).is_empty());
        r.e.on_server(ServerMsg::ToyLevel { toy: TOY.into(), function: 0, level: 0.0 }, Instant::now());
        r.act(KinkAct::Command { id: 2 }, false);
        assert_eq!(of(&r.e.set_safe_mode(true), TOY, 0), [0.0]);
    }

    #[test]
    fn a_lower_maximum_ends_a_buzz_that_runs() {
        let mut r = Rig::new(|k| k.collar.on = true);
        assert_eq!(toys(&r.act(KinkAct::Reward, true)), [0.2]);
        let mut s = r.e.integrations().clone();
        s.adult.toys.max_level = 10;
        assert_eq!(toys(&r.e.set_integrations(s)), [0.0]);
        assert!(r.e.integ.toy_levels.is_empty() && toys(&r.run(6)).is_empty());
    }

    #[test]
    fn the_box_runs_below_its_maximum_and_stops() {
        let mut r = Rig::new(|k| (k.collar.on, k.collar.punish.estim, k.collar.punish.estim_s) = (true, 50, 2));
        assert!(r.act(KinkAct::Punish, true).iter().all(|a| !matches!(a, Action::Estim(_))), "no box");
        r.settings(|s| (s.adult.coyote.enabled, s.adult.coyote.max) = (true, [40, 0]));
        r.e.on_integration(Event::Estim(Some(EstimLive::default())), Instant::now());
        r.skip(11);
        let box_of = |out: &[Action]| -> Vec<EstimCmd> { out.iter().filter_map(|a| if let Action::Estim(c) = a { Some(c.clone()) } else { None }).collect() };
        let out = box_of(&r.act(KinkAct::Punish, true));
        assert_eq!(out[0], EstimCmd::Strength { channel: 0, strength: 20 });
        assert!(matches!(out[1..], [EstimCmd::Wave { channel: 0, .. }]), "{out:?}");
        assert!(box_of(&r.run(1)).is_empty());
        assert_eq!(box_of(&r.run(2)), [EstimCmd::Stop(None)]);
        for stop in [(|r| r.act(KinkAct::Left, false)) as fn(&mut Rig) -> Vec<Action>, |r| r.e.set_safe_mode(true)] {
            r.skip(11);
            assert!(!box_of(&r.act(KinkAct::Punish, true)).is_empty());
            assert_eq!(box_of(&stop(&mut r)), [EstimCmd::Stop(None)]);
        }
        // A viewer has it: the holder's button leaves it alone.
        r.e.set_safe_mode(false);
        r.skip(11);
        r.e.on_server(ServerMsg::EstimStrength { channel: 0, strength: 5 }, Instant::now());
        assert!(box_of(&r.act(KinkAct::Punish, true)).is_empty());
        assert!(box_of(&r.run(4)).is_empty());
    }

    #[test]
    fn a_bond_adds_to_the_real_lock_once_and_never_opens_it() {
        let locks = |out: &[Action]| -> Vec<i32> { out.iter().filter_map(|a| if let Action::Lock(c) = a { Some(c.seconds) } else { None }).collect() };
        let mut r = Rig::new(|k| k.bonds.on = true);
        r.lock();
        assert!(locks(&r.act(CUFFS, false)).is_empty(), "off by default");
        assert!(!told(&r.run(2)).unwrap().bonds.as_ref().unwrap().real);
        r.act(KinkAct::Free { id: 3 }, false);
        r.change(|k| k.bonds.real = true);
        let out = r.run(2);
        assert!(told(&out).unwrap().bonds.as_ref().unwrap().real, "viewers know");
        assert_eq!(locks(&r.act(CUFFS, false)), [300]);
        r.run(1);
        assert!(locks(&r.act(KinkAct::Bond { id: 3, mins: 9 }, false)).is_empty(), "more time in game is only in game");
        r.run(1);
        assert!(locks(&r.act(KinkAct::Free { id: 3 }, false)).is_empty());
        assert!(locks(&r.e.kink_command(KinkCmd::Free { id: None })).is_empty());
    }

    #[test]
    fn it_drips_when_full_or_in_heat() {
        let mut r = Rig::new(|k| (k.milk.on, k.milk.leak, k.heat.on, k.heat.leak) = (true, true, true, true));
        r.e.on_avatar(desc_with(&[("Boobs_Drip", ParamKind::Bool), ("Boobs_Stream", ParamKind::Bool), ("Pussy_Drip", ParamKind::Bool), ("Pussy_Stream", ParamKind::Bool)]));
        r.run(3);
        assert_eq!((r.e.kink.live.leak_milk.as_deref(), r.e.kink.live.leak_heat.as_deref()), (Some("Boobs_Drip"), Some("Pussy_Drip")));
        assert_eq!((r.val("Boobs_Drip"), r.val("Pussy_Drip")), (0.0, 0.0));
        r.e.kink.book.milk = 790.0;
        r.run(2);
        assert_eq!((r.val("Boobs_Drip"), r.val("Pussy_Drip")), (1.0, 0.0));
        r.run(10);
        assert_eq!(r.val("Boobs_Drip"), 0.0);
        r.run(55);
        assert_eq!(r.val("Boobs_Drip"), 1.0, "and again");
        r.e.set_safe_mode(true);
        assert_eq!(r.val("Boobs_Drip"), 0.0);
        r.e.kink_command(KinkCmd::Heat { on: true });
        r.run(2);
        assert_eq!(r.val("Pussy_Drip"), 0.0);
        r.e.set_safe_mode(false);
        r.run(2);
        assert_eq!(r.val("Pussy_Drip"), 1.0);
    }

    #[test]
    fn a_fast_heart_makes_arousal_climb() {
        let mut r = Rig::new(|k| k.pulse.on = true);
        r.settings(|s| s.heart_rate.enabled = true);
        r.e.on_integration(Event::HeartRate(Some(80)), Instant::now());
        assert_eq!(r.e.kink_arousal(), None);
        r.e.on_integration(Event::HeartRate(Some(140)), Instant::now());
        assert!((r.e.kink_arousal().unwrap() - 0.8).abs() < 1e-6);
        r.change(|k| k.enabled = false);
        assert_eq!(r.e.kink_arousal(), None);
    }

    #[test]
    fn bondage_on_the_avatar_is_offered_until_it_is_in_the_list() {
        let mut r = Rig::new(|k| (k.bonds.on, k.bonds.list) = (true, Vec::new()));
        r.run(1);
        assert_eq!(r.e.kink.live.finds, [Find { name: "Cuffs", param: "Cuffs".into(), value: 1.0, more: Vec::new() }]);
        r.change(|k| k.bonds.list = vec![BondItem { id: 1, name: "Mine".into(), param: "VF3_Cuffs".into(), ..Default::default() }]);
        r.run(1);
        assert!(r.e.kink.live.finds.is_empty());
    }

    /// A system from Booth with a switch and a number for the pose.
    fn poses() -> Rig {
        let mut r = Rig::new(|k| {
            k.bonds.on = true;
            let bond = |id, pose| BondItem { id, name: "Bound".into(), param: "State".into(), value: pose, max_min: 10, more: vec![Also { param: "Bind/Enabled".into(), value: 1.0 }] };
            k.bonds.list = vec![bond(1, 3.0), bond(2, 5.0)];
        });
        r.e.on_avatar(desc_with(&[("State", ParamKind::Int), ("Bind/Enabled", ParamKind::Bool), ("Ears", ParamKind::Float), ("Blink", ParamKind::Bool)]));
        r.run(1);
        r
    }

    #[test]
    fn a_system_with_poses_goes_on_and_off_as_a_whole() {
        let mut r = poses();
        r.act(KinkAct::Bond { id: 1, mins: 5 }, false);
        assert_eq!((r.val("State"), r.val("Bind/Enabled")), (0.0, 1.0), "the switch first");
        r.act(KinkAct::Bond { id: 1, mins: 6 }, false);
        assert_eq!(r.val("State"), 0.0, "also when it is pressed again");
        // What the system says while it wakes up doesn't free them.
        r.e.on_param("State", Value::Int(0));
        r.run(1);
        assert_eq!((r.val("State"), r.val("Bind/Enabled")), (3.0, 1.0));
        assert_eq!(r.e.kink.live.bonds.len(), 1, "one line for it");
        r.act(KinkAct::Bond { id: 2, mins: 5 }, false);
        assert_eq!((r.val("State"), r.val("Bind/Enabled")), (5.0, 1.0));
        let out = r.run(2);
        let on: Vec<bool> = told(&out).unwrap().bonds.as_ref().unwrap().list.iter().map(|b| b.until.is_some()).collect();
        assert_eq!(on, [false, true], "the other pose is over");
        // The wearer switches one of them off: they are free.
        r.run(3);
        r.e.on_param("Bind/Enabled", Value::Bool(false));
        r.run(1);
        assert_eq!((r.val("State"), r.val("Bind/Enabled")), (0.0, 0.0));
        assert!(r.act(KinkAct::Bond { id: 2, mins: 5 }, false).is_empty());
    }

    #[test]
    fn the_same_parameter_twice_is_set_once() {
        let mut r = poses();
        r.change(|k| k.bonds.list[0].more = vec![Also { param: "State".into(), value: 1.0 }, Also { param: "Gone".into(), value: 1.0 }]);
        r.act(KinkAct::Bond { id: 1, mins: 5 }, false);
        r.run(1);
        assert_eq!(r.val("State"), 3.0);
        assert!(!r.run(1).iter().any(|a| matches!(a, Action::Osc(OscOut::Param { .. }))), "and stays");
    }

    #[test]
    fn freed_before_the_pose_came_means_no_pose() {
        let mut r = poses();
        r.act(KinkAct::Bond { id: 1, mins: 5 }, false);
        r.e.set_safe_mode(true);
        r.run(2);
        assert_eq!((r.val("State"), r.val("Bind/Enabled")), (0.0, 0.0));
    }

    #[test]
    fn a_pose_of_a_known_system_is_offered_until_it_is_in_the_list() {
        let mut r = Rig::new(|k| (k.bonds.on, k.bonds.list) = (true, Vec::new()));
        r.e.on_avatar(desc_with(&[("BindSystem_Mode", ParamKind::Int), ("BindSystem_Enabled", ParamKind::Bool), ("BindSystem_Rope", ParamKind::Bool)]));
        r.run(1);
        let f = r.e.kink.live.finds.clone();
        assert_eq!(f.len(), 8);
        r.change(|k| k.bonds.list = vec![BondItem { id: 1, name: f[3].name.into(), param: f[3].param.clone(), value: f[3].value, max_min: 10, more: f[3].more.clone() }]);
        r.run(1);
        assert!(r.e.kink.live.finds.len() == 7 && !r.e.kink.live.finds.contains(&f[3]));
        r.act(KinkAct::Bond { id: 1, mins: 5 }, false);
        r.run(1);
        assert_eq!((r.val("BindSystem_Mode"), r.val("BindSystem_Enabled")), (4.0, 1.0));
        // Someone pulls the chains in game.
        r.run(3);
        r.e.on_param("BindSystem_Mode", Value::Int(0));
        r.run(1);
        assert_eq!((r.val("BindSystem_Mode"), r.val("BindSystem_Enabled")), (0.0, 0.0));
    }

    #[test]
    fn a_mirror_gives_no_treats() {
        let mut r = Rig::new(|k| k.pet.on = true);
        r.e.kink.near_said = Some((Signal::Treat, r.now));
        let mut out = Vec::new();
        r.e.kink_heard(&mut out, "", Near::Treat);
        assert_eq!(r.e.kink.book.treats, 0);
        r.skip(13);
        r.e.kink_heard(&mut out, "", Near::Treat);
        assert_eq!(r.e.kink.book.treats, 1);
    }

    #[test]
    fn learns_what_the_menu_changes() {
        let mut r = poses();
        r.change(|k| k.bonds.list.clear());
        r.e.on_param("State", Value::Int(2));
        r.run(1);
        assert!(r.e.kink.live.learned.is_empty() && !r.e.kink.live.learning);
        r.e.on_param("State", Value::Int(0));
        r.e.kink_command(KinkCmd::Learn { on: true });
        r.e.on_param("State", Value::Int(4));
        r.e.on_param("Bind/Enabled", Value::Bool(true));
        r.e.on_param("Ears", Value::Float(0.4));
        for i in 0..9 {
            r.e.on_param("Blink", Value::Bool(i % 2 == 0));
        }
        r.run(1);
        let l = &r.e.kink.live;
        assert_eq!((l.learning, l.learned.iter().map(|a| (a.param.as_str(), a.value)).collect::<Vec<_>>()), (true, vec![("State", 4.0), ("Bind/Enabled", 1.0)]));
        r.skip(61);
        assert!(!r.e.kink.live.learning && r.e.kink.live.learned.is_empty());
    }

    #[test]
    fn cuffed_by_someone_in_game_shows_as_worn() {
        let mut r = poses();
        r.settings(|s| (s.vest.enabled, s.vest.kinks) = (true, true));
        r.e.on_integration(Event::Vest(crate::integrations::vest::VestLink::Ready), Instant::now());
        r.run(1);
        r.e.on_param("State", Value::Int(3));
        assert!(!r.run(1).contains(&Action::Vest(SQUEEZE)), "half of it");
        r.e.on_param("Bind/Enabled", Value::Bool(true));
        let out = r.run(2);
        assert_eq!(out.iter().filter(|a| **a == Action::Vest(SQUEEZE)).count(), 1);
        let b = told(&out).unwrap().bonds.clone().unwrap().list;
        assert!(b[0].worn && b[0].until.is_none() && !b[1].worn);
        r.act(KinkAct::Bond { id: 1, mins: 5 }, false);
        let b = told(&r.run(2)).unwrap().bonds.clone().unwrap().list;
        assert!(!b[0].worn && b[0].until.is_some());
        r.act(KinkAct::Free { id: 1 }, false);
        r.run(1);
        assert_eq!(r.val("State"), 3.0, "what they had on before stays on");
    }

    #[test]
    fn the_vest_feels_it_with_its_own_switch() {
        let vest = |out: &[Action]| -> Vec<VestCmd> { out.iter().filter_map(|a| if let Action::Vest(c) = a { Some(c.clone()) } else { None }).collect() };
        let mut r = Rig::new(|k| (k.pet.on, k.swell.on, k.bonds.on) = (true, true, true));
        r.settings(|s| s.vest.enabled = true);
        r.e.on_integration(Event::Vest(crate::integrations::vest::VestLink::Ready), Instant::now());
        assert!(vest(&r.act(KinkAct::Treat, false)).is_empty());
        r.settings(|s| s.vest.kinks = true);
        r.skip(2);
        assert_eq!(vest(&r.act(KinkAct::Treat, false)), [VestCmd::Headpat]);
        assert_eq!(vest(&r.act(BELLY, false)), [VestCmd::Press { at: At::Belly, level: 20, ms: 600 }]);
        assert_eq!(vest(&r.act(CUFFS, false)), [VestCmd::Press { at: At::All, level: 70, ms: 1_500 }]);
        assert_eq!(vest(&r.e.set_safe_mode(true)), [VestCmd::Quiet]);
        r.e.set_safe_mode(false);
        r.settings(|s| s.vest.kind = crate::integrations::vest::VestKind::Owo);
        r.skip(2);
        assert!(vest(&r.act(KinkAct::Treat, false)).is_empty(), "an OWO needs its own yes");
    }

    #[test]
    fn panels_see_no_parameter_and_nothing_without_sharing() {
        let mut r = Rig::new(|k| (k.bonds.on, k.pet.on, k.collar.on, k.collar.punish.shocker) = (true, true, true, "sh1".into()));
        r.e.kink_unsent();
        let out = r.run(2);
        let json = serde_json::to_string(told(&out).unwrap()).unwrap();
        assert!(json.contains("Cuffs") && !json.contains("sh1") && !json.contains("param"), "{json}");
        r.e.set_sharing(false, StopReason::Wearer);
        assert!(r.run(1).contains(&Action::Server(BridgeMsg::Kinks { status: None })));
    }
}
