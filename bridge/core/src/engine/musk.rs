//! Musk: the avatar's musk comes from what its body goes through, most of all from cum. It works with toggles and
//! sliders that are there already, found by name or picked, and with the part of our own Unity package. The wearer's own
//! choice is the least, and comes back when it ends.

use std::collections::BTreeMap;

use nyamote_protocol::prefabs::words;
use nyamote_protocol::value::{ParamInfo, ParamKind};
use serde::{Deserialize, Serialize};

use super::hold::Who;
use super::look::{has, Found, Named, Shine};
use super::{Action, Engine, SweatSettings};
use crate::pregnancy::{anal, feet, oral, vaginal};

/// What our own avatar installer adds: one for each spot, and how strong it is.
const OURS: &str = "Nyamote/Musk/";
const AMOUNT: &str = "Nyamote/Musk/Amount";

/// Seconds from nothing to all of it, and back.
const RISES: f64 = 10.0;
const FADES: f64 = 60.0;
/// Several signs within this long are one finish.
const ONCE: i64 = 10_000;
/// Loads that add up never last longer than so many times.
const LONGEST: f64 = 3.0;
const HEAT: f64 = 0.5;
/// Full balls: this much a day after the last finish.
const FULL: f64 = 0.6;
const DAY: f64 = 86_400_000.0;
/// While something is only tried out it is gone after this long, in ms.
const TRIED: f64 = 20_000.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Spot {
    Breath,
    Arms,
    Body,
    Groin,
    Rear,
    Feet,
}

impl Spot {
    pub const ALL: [Spot; 6] = [Spot::Breath, Spot::Arms, Spot::Body, Spot::Groin, Spot::Rear, Spot::Feet];

    fn ours(self) -> &'static str {
        ["Breath", "Arms", "Body", "Groin", "Rear", "Feet"][self as usize]
    }

    fn words(self) -> &'static [&'static str] {
        match self {
            Spot::Breath => &["breath", "mouth", "maw", "muzzle", "face"],
            Spot::Arms => &["armpit", "armpits", "pit", "pits", "arm", "arms", "underarm", "underarms"],
            Spot::Body => &["body", "upperbody", "chest", "torso", "pecs"],
            Spot::Groin => &[
                "groin", "crotch", "dick", "cock", "penis", "shaft", "ball", "balls", "nuts", "sheath", "bulge", "junk", "horse", "horsecock", "lewd", "pussy",
            ],
            Spot::Rear => &["ass", "butt", "rear", "booty", "tailhole", "anus", "hole"],
            Spot::Feet => &["paw", "paws", "foot", "feet", "sole", "soles", "toes"],
        }
    }

    /// Where someone finished. None: not in the wearer.
    fn of_hole(hole: &str) -> Option<Self> {
        let is = |l: &[&str]| words(hole).iter().any(|w| l.contains(&w.as_str()));
        if oral(hole) {
            Some(Spot::Breath)
        } else if vaginal(hole) {
            Some(Spot::Groin)
        } else if anal(hole) {
            Some(Spot::Rear)
        } else if feet(hole) {
            Some(Spot::Feet)
        } else if is(&["breast", "breasts", "boob", "boobs", "tit", "tits", "titjob", "chest"]) {
            Some(Spot::Body)
        } else {
            (!is(&["hand", "hands", "handjob"])).then_some(Spot::Groin)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MuskSettings {
    pub enabled: bool,
    /// The most, in percent. Only for sliders.
    pub most: u8,
    /// How long it stays after a usual load, 1–60.
    pub minutes: u8,
    /// The wearer finishes, and someone finishes in them.
    pub came: bool,
    pub inside: bool,
    /// How close they are.
    pub aroused: bool,
    pub heat: bool,
    pub sweat: bool,
    /// The longer since the last time, the stronger.
    pub balls: bool,
    pub feet: bool,
    /// The wearer's own pick for a spot, instead of what is found by name.
    pub picks: BTreeMap<Spot, String>,
}

impl Default for MuskSettings {
    fn default() -> Self {
        Self { enabled: false, most: 100, minutes: 5, came: true, inside: true, aroused: false, heat: false, sweat: false, balls: false, feet: false, picks: BTreeMap::new() }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SpotLive {
    pub spot: Spot,
    /// What it moves on this avatar, without VRCFury's number.
    pub found: Vec<String>,
    /// In steps of 5 percent.
    pub pct: u8,
}

/// What the window shows. Empty while it is off.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct MuskLive {
    pub spots: Vec<SpotLive>,
}

/// What someone left there.
#[derive(Debug, Clone, Copy)]
struct Load {
    strength: f64,
    at: i64,
    until: i64,
}

impl Load {
    fn now(&self, now: i64) -> f64 {
        if now < self.at || now >= self.until {
            return 0.0;
        }
        self.strength * (self.until - now) as f64 / (self.until - self.at) as f64
    }
}

#[derive(Debug, Default)]
pub(super) struct Musk {
    pub live: MuskLive,
    spots: [Found; 6],
    avatar: String,
    /// 0 to 1 at each spot, before the wearer's most.
    levels: [f64; 6],
    loads: [Option<Load>; 6],
    shine: Shine,
    came_at: Option<i64>,
    at: i64,
}

const MUSK: &[&str] = &["musk", "musky", "musks", "pheromone", "pheromones", "stink", "stinky", "stench"];

/// Every musk on an avatar. One without a spot in its name is for all that have none of their own.
fn find<'a>(params: impl Iterator<Item = &'a ParamInfo> + Clone) -> [Found; 6] {
    let mut spots: [Found; 6] = Default::default();
    let ours = |n: &str, k| params.clone().any(|p| p.name == n && p.kind == k && p.access.writable());
    let mine: Vec<Spot> = Spot::ALL.into_iter().filter(|s| ours(&format!("{OURS}{}", s.ours()), ParamKind::Bool)).collect();
    if !mine.is_empty() {
        for s in mine {
            spots[s as usize].add(&format!("{OURS}{}", s.ours()), ParamKind::Bool);
            if ours(AMOUNT, ParamKind::Float) {
                spots[s as usize].add(AMOUNT, ParamKind::Float);
            }
        }
        return spots;
    }
    let mut any = Found::default();
    for p in params {
        // `MuskDrips` is a musk too, and drips aren't dropped.
        let Some(Named { all, last }) = Named::of(p, MUSK) else { continue };
        // Pheromone Breath is no musk: it plays with the eyes and ears of whoever breathes it.
        if has(&all, &["pheromone", "pheromones"]) && has(&all, &["breath"]) {
            continue;
        }
        let at = |w: &[String]| Spot::ALL.into_iter().find(|s| has(w, s.words()));
        let drips = has(&last, &["drip", "drips"]).then_some(Spot::Groin);
        match at(&last).or(drips).or_else(|| at(&all)) {
            Some(s) => spots[s as usize].add(&p.name, p.kind),
            None => any.add(&p.name, p.kind),
        }
    }
    if !any.none() {
        spots.iter_mut().filter(|f| f.none()).for_each(|f| *f = any.clone());
    }
    spots
}

impl Engine {
    /// The avatar or the settings changed.
    pub(super) fn refresh_musk(&mut self) {
        let s = &self.integ.settings.adult.musk;
        let m = &mut self.musk;
        let id = self.avatar.as_ref().map(|a| a.id.clone()).unwrap_or_default();
        if id != m.avatar {
            *m = Musk { avatar: id, at: m.at, live: std::mem::take(&mut m.live), ..Musk::default() };
        }
        m.spots = Default::default();
        let scent = self.integ.settings.adult.kink.is(|k| k.more.scent.on);
        let Some(a) = self.avatar.as_ref().filter(|_| s.enabled || scent) else { return };
        m.spots = find(a.params.values());
        for (spot, want) in &s.picks {
            let want = want.trim();
            if want.is_empty() {
                continue;
            }
            m.spots[*spot as usize] = Found::pick(a, want, OURS);
        }
        m.shine.keep(m.spots.iter());
    }

    /// What all that are on would come now, in ml.
    pub(super) fn musk_ml(&self, now: i64) -> f64 {
        let shots = self.shots(now);
        self.all_at_once().into_iter().filter_map(|i| shots.get(i)).map(|s| s.ml).sum()
    }

    /// The wearer finishes, however that was noticed.
    pub(super) fn musk_came(&mut self, ml: f64, now: i64) {
        if self.musk.came_at.is_some_and(|t| (0..ONCE).contains(&(now - t))) {
            return;
        }
        self.musk.came_at = Some(now);
        self.sps.book.last_came = now;
        if self.integ.settings.adult.musk.came {
            self.musk_load(Spot::Groin, ml, now);
        }
    }

    /// Someone finished in this hole of the wearer.
    pub(super) fn musk_inside(&mut self, hole: &str, ml: f64) {
        if let Some(spot) = Spot::of_hole(hole).filter(|_| self.integ.settings.adult.musk.inside) {
            self.musk_load(spot, ml, self.musk.at);
        }
    }

    fn musk_stops(&self) -> bool {
        self.musk_quiet() || !self.integ.settings.adult.musk.enabled
    }

    fn musk_quiet(&self) -> bool {
        self.safe_mode || self.safety != 0 || self.preg.more.vrc_safe
    }

    /// Half of a usual load, or less, up to twice as much: that is how strong it is and how long it stays.
    fn musk_load(&mut self, spot: Spot, ml: f64, now: i64) {
        if self.musk_stops() || !ml.is_finite() {
            return;
        }
        let much = (ml / self.tune().ml.max(0.1)).clamp(0.5, 2.0);
        let usual = if self.rehearsing() { TRIED } else { f64::from(self.integ.settings.adult.musk.minutes.clamp(1, 60)) * 60_000.0 };
        let strength = 0.5 + 0.5 * (much - 0.5) / 1.5;
        let was = self.musk.loads[spot as usize].filter(|l| l.now(now) > 0.0);
        let (is, left) = was.map_or((0.0, 0.0), |l| (l.now(now), (l.until - now) as f64));
        let long = (left + usual * much).min(usual * LONGEST);
        self.musk.loads[spot as usize] = Some(Load { strength: (is + strength).min(1.0), at: now, until: now + long as i64 });
    }

    /// For the debug tab: a load at one spot. False when nothing on the avatar shows it.
    pub(super) fn musk_try(&mut self, spot: Spot) -> bool {
        self.musk_load(spot, self.tune().ml, self.musk.at);
        !self.musk.spots[spot as usize].none()
    }

    /// How much each spot has a reason for now, 0 to 1.
    fn musk_goals(&self, now: i64) -> [f64; 6] {
        let mut goals = [0.0; 6];
        let mut add = |spots: &[Spot], v: f64| {
            for s in spots.iter().filter(|_| v.is_finite()) {
                goals[*s as usize] = f64::max(goals[*s as usize], v.clamp(0.0, 1.0));
            }
        };
        // Someone else's stays much longer, and needs only its own switch.
        add(&[Spot::Body, Spot::Groin], self.scent_level(now));
        let s = &self.integ.settings.adult.musk;
        if !s.enabled {
            return goals;
        }
        for (spot, l) in Spot::ALL.into_iter().zip(&self.musk.loads) {
            add(&[spot], l.map_or(0.0, |l| l.now(now)));
        }
        if s.aroused {
            add(&[Spot::Groin], self.aroused().map_or(self.react.close, f64::from));
        }
        if s.heat && self.kink.heat {
            add(&[Spot::Groin, Spot::Arms, Spot::Breath], HEAT);
        }
        if s.sweat {
            let own = &self.integ.settings.sweat;
            // What the stream asks for isn't in there: that has to stay without NSFW.
            let v = if own.enabled { self.works(own, now) } else { self.works(&SweatSettings { pace: true, ..SweatSettings::default() }, now) };
            add(&[Spot::Arms, Spot::Body, Spot::Feet], v);
        }
        if s.balls && self.sps_cock() && self.sps.book.last_came > 0 {
            let rest = f64::from(self.integ.settings.adult.sps.recover_min.clamp(5, 600)) * 60_000.0;
            let since = (now - self.sps.book.last_came) as f64;
            add(&[Spot::Groin], FULL * (since - rest) / (DAY - rest));
        }
        if s.feet {
            add(&[Spot::Feet], if self.feet_used() { 1.0 } else { 0.0 });
        }
        goals
    }

    /// Called every ~50 ms. True when the window has something new to show.
    pub(super) fn musk_tick(&mut self, out: &mut Vec<Action>, now: i64) -> bool {
        let secs = (now - self.musk.at).clamp(0, 1000) as f64 / 1000.0;
        self.musk.at = now;
        let stop = self.musk_quiet() || !self.integ.settings.adult.musk.enabled && self.scent_level(now) <= 0.0;
        if stop {
            (self.musk.levels, self.musk.loads) = Default::default();
            self.musk.shine.lit.clear();
        } else {
            let goals = self.musk_goals(now);
            for (l, goal) in self.musk.levels.iter_mut().zip(goals) {
                *l += (goal - *l).clamp(-secs / FADES, secs / RISES);
            }
        }
        let most = f64::from(self.integ.settings.adult.musk.most.min(100)) / 100.0;
        let m = &mut self.musk;
        let live = match stop && !self.integ.settings.adult.musk.enabled {
            true => MuskLive::default(),
            false => MuskLive {
                spots: Spot::ALL
                    .into_iter()
                    .map(|spot| {
                        let f = &m.spots[spot as usize];
                        let pct = if f.none() { 0 } else { (m.levels[spot as usize] * most * 20.0).round() as u8 * 5 };
                        SpotLive { spot, found: f.names(), pct }
                    })
                    .collect(),
            },
        };
        let new = live != m.live;
        if new {
            self.status.integrations.musk = live.clone();
            m.live = live;
        }
        let Some(a) = self.avatar.as_mut() else { return new };
        let told = m.shine.show(Who::Musk, &mut self.holds, a, out, m.spots.iter().zip(m.levels), most, now);
        self.tell_server(told);
        new
    }

    /// The bridge closes, or a try-out ends: the wearer's own again.
    pub fn musk_end(&mut self, out: &mut Vec<Action>) {
        (self.musk.levels, self.musk.loads, self.musk.came_at) = Default::default();
        self.musk.shine.lit.clear();
        if let Some(a) = self.avatar.as_mut() {
            self.holds.back(Who::Musk, a, out, |_| true);
        }
    }
}

#[cfg(test)]
mod tests {
    use nyamote_protocol::value::Value;
    use ParamKind::{Bool, Float};

    use super::super::tests::{desc_with, ready, AV};
    use super::super::OscOut;
    use super::*;
    use crate::integrations::IntegrationSettings;

    const T0: i64 = 1_790_000_000_000;
    const PLUG: &str = "OGB/Pen/Cock/PenOthers";
    const PUSSY: &str = "OGB/Orf/Pussy/PenOthers";
    const DICK: &str = "VF3_THE MUSK SYSTEM/LOWER/DICK";
    const GROIN: &str = "VF3_THE MUSK SYSTEM/LOWER/GROIN";
    const ASS: &str = "VF3_THE MUSK SYSTEM/LOWER/ASS";
    const PAW: &str = "VF3_THE MUSK SYSTEM/LOWER/LEFT PAW";
    const PIT: &str = "VF3_THE MUSK SYSTEM/UPPER/LEFT ARMPIT";
    const BREATH: &str = "Musk/Breath";
    const RUB: &str = "Nyamote/Feet/RubL";
    const DEEP: &str = "Musk/Breath Intensity";
    const ALL: &[(&str, ParamKind)] = &[(DICK, Bool), (GROIN, Bool), (ASS, Bool), (PAW, Bool), (PIT, Bool), (BREATH, Bool), (DEEP, Float), (PLUG, Float), (PUSSY, Float),
        ("Nyamote/Feet/Near", Float), ("Nyamote/Feet/On", Bool), (RUB, Bool)];

    struct R(Engine, i64);

    fn rig(on: &[(&str, ParamKind)], change: impl Fn(&mut IntegrationSettings)) -> R {
        let mut e = ready();
        let mut s = IntegrationSettings::default();
        (s.adult.musk.enabled, s.adult.sps.enabled) = (true, true);
        change(&mut s);
        e.set_integrations(s);
        e.on_avatar(desc_with(on));
        for (n, k) in on {
            e.on_param(n, if *k == Bool { Value::Bool(false) } else { Value::Float(if *n == DEEP { 0.5 } else { 0.0 }) });
        }
        let mut r = R(e, T0);
        r.run(1);
        r
    }

    impl R {
        fn run(&mut self, secs: i64) -> Vec<(String, f32)> {
            let mut out = Vec::new();
            for _ in 0..secs * 20 {
                self.1 += 50;
                out.extend(self.0.sps_tick(self.1).0);
            }
            out.into_iter().filter_map(|a| if let Action::Osc(OscOut::Param { name, value }) = a { Some((name, value.as_f32())) } else { None }).collect()
        }

        fn val(&self, name: &str) -> f32 {
            self.0.avatar_value(name).unwrap().as_f32()
        }

        fn lit(&self) -> Vec<&'static str> {
            [DICK, GROIN, ASS, PAW, PIT, BREATH].into_iter().filter(|n| self.val(n) > 0.5).collect()
        }

        fn usual(&self) -> f64 {
            self.0.tune().ml
        }

        fn came(&mut self, times: f64) {
            let (ml, now) = (self.usual() * times, self.1);
            self.0.musk_came(ml, now);
        }

        /// Seconds until this one goes off.
        fn lasts(&mut self, name: &str) -> i64 {
            (0..7200).find(|_| {
                self.run(1);
                self.val(name) < 0.5
            }).unwrap()
        }
    }

    fn found(on: &[(&str, ParamKind)]) -> Vec<(Spot, usize, usize)> {
        let d = desc_with(on);
        let f = find(d.params.iter());
        Spot::ALL.into_iter().zip(f).filter(|(_, f)| !f.none()).map(|(s, f)| (s, f.toggles.len(), f.sliders.len())).collect()
    }

    #[test]
    fn finds_every_system_we_know() {
        use Spot::*;
        assert_eq!(found(ALL), [(Breath, 1, 1), (Arms, 1, 0), (Groin, 2, 0), (Rear, 1, 0), (Feet, 1, 0)]);
        assert_eq!(found(&[("THE MUSK SYSTEM/UPPER/UPPERBODY", Bool), ("THE MUSK SYSTEM/UPPER/RIGHT ARMPIT", Bool)]), [(Arms, 1, 0), (Body, 1, 0)]);
        for (names, want) in [
            (&[("VF133_NSFW/The Horsecock/Effects/Cock Musk", Bool), ("VF134_NSFW/The Horsecock/Effects/Ball Musk", Bool), ("VF135_NSFW/The Horsecock/Effects/Musk Brightness", Float)][..], (Groin, 2, 1)),
            (&[("VF1_NSFW/Wolf Cock Menu/Effects/Musk", Bool), ("VF2_NSFW/Wolf Cock Menu/Effects/Musk Intensity", Float)], (Groin, 1, 1)),
            (&[("Horse/Musky", Bool)], (Groin, 1, 0)),
            (&[("Lewd/Musk", Bool)], (Groin, 1, 0)),
            (&[("MuskDrips", Bool)], (Groin, 1, 0)),
        ] {
            assert_eq!(found(names), [want], "{names:?}");
        }
        for one in ["MUSK", "NSFW/Zliquids/Toggle Musk", "Stink"] {
            assert_eq!(found(&[(one, Bool)]).len(), 6, "{one} is for all");
        }
        // Its own spot first, and the one for all where there is none.
        let d = desc_with(&[("MUSK", Bool), ("Ball Musk", Bool)]);
        let f = find(d.params.iter());
        assert_eq!((f[Groin as usize].toggles.as_slice(), f[Feet as usize].toggles.as_slice()), (&["Ball Musk".to_owned()][..], &["MUSK".to_owned()][..]));
        // Ours alone, when it is there.
        assert_eq!(found(&[("Nyamote/Musk/Feet", Bool), ("Nyamote/Musk/Amount", Float), ("MUSK", Bool)]), [(Feet, 1, 1)]);
    }

    #[test]
    fn leaves_the_rest_of_an_effect_alone() {
        let not = [
            ("THE MUSK SYSTEM/DROP/ON", Bool), ("THE MUSK SYSTEM/DROP/GUIDE", Bool), ("THE MUSK SYSTEM/DROP/SCALE", Float), ("VF9_THE MUSK SYSTEM/MUSKINESS/ ", Bool),
            ("Pheromone_Breath_Toggle", Bool), ("VF101_Pheromone_Breath_Toggle", Bool), ("Pheromone_Breath_Intensity", Float), ("Pheromone_Breath_WorldDrop", Bool), ("Pheromone_Breath_Hue", Float), ("Pheromone_Breath_Scale", Float), ("Pheromone_Breath_Anim_Toggle", Bool),
            ("Pheromone_Breath_Sound_Toggle", Bool), ("Musket", Bool), ("Breath", Bool), ("Musk", ParamKind::Int),
        ];
        assert!(found(&not).is_empty(), "{:?}", found(&not));
    }

    #[test]
    fn musk_comes_from_cum_and_fades() {
        let mut r = rig(ALL, |_| ());
        assert!(r.run(30).is_empty(), "no reason yet");
        r.came(1.0);
        let out = r.run(20);
        assert_eq!(r.lit(), [DICK, GROIN]);
        assert_eq!(out.len(), 2, "each once: {out:?}");
        assert!(r.0.in_use(DICK), "viewers can't move it");
        assert!((60..=100).contains(&r.0.status.integrations.musk.spots[Spot::Groin as usize].pct));
        let secs = r.lasts(DICK) + 20;
        assert!((240..=310).contains(&secs), "{secs}");
        assert!(r.lit().is_empty() && !r.0.in_use(DICK));

        // A small load, a big one, and other minutes.
        for (times, minutes, want) in [(0.1, 5, 120..=160), (9.0, 5, 540..=610), (1.0, 1, 40..=70)] {
            let mut r = rig(ALL, |s| s.adult.musk.minutes = minutes);
            r.came(times);
            r.run(10);
            let secs = r.lasts(DICK) + 10;
            assert!(want.contains(&secs), "{times}: {secs}");
        }
    }

    #[test]
    fn one_finish_noticed_twice_is_one_and_more_add_up() {
        let left = |r: &R| r.0.musk.loads[Spot::Groin as usize].map_or(0, |l| (l.until - r.1) / 1000);
        let mut r = rig(ALL, |_| ());
        r.came(1.0);
        r.run(5);
        r.came(1.0);
        assert!(left(&r) <= 300, "{}", left(&r));
        for _ in 0..8 {
            r.run(11);
            r.came(2.0);
        }
        assert_eq!(left(&r), 900, "never more than three times");
        // A clock set back: it ends.
        r.1 -= 3_600_000;
        r.run(70);
        assert!(r.lit().is_empty());
    }

    #[test]
    fn someone_finishes_in_the_right_spot() {
        for (hole, want) in [("Pussy", &[DICK, GROIN][..]), ("Ass", &[ASS]), ("Mouth", &[BREATH]), ("Steppies", &[PAW]), ("Thighs", &[DICK, GROIN]), ("Handjob", &[])] {
            let mut r = rig(ALL, |_| ());
            let ml = r.usual();
            r.0.musk_inside(hole, ml);
            r.run(10);
            assert_eq!(r.lit(), want, "{hole}");
            let mut r = rig(ALL, |s| s.adult.musk.inside = false);
            r.0.musk_inside(hole, ml);
            r.run(10);
            assert!(r.lit().is_empty());
        }
    }

    /// Through the sensors, as it happens in VRChat.
    #[test]
    fn a_real_finish_makes_musk() {
        for (sensor, want) in [(PLUG, true), (PUSSY, true)] {
            for on in [true, false] {
                let mut r = rig(ALL, |s| (s.adult.musk.came, s.adult.musk.inside) = (on, on));
                for n in 0..40 {
                    r.0.on_param(sensor, Value::Float(if n % 2 == 0 { 0.9 } else { 0.3 }));
                    for _ in 0..10 {
                        r.1 += 50;
                        r.0.sps_tick(r.1);
                    }
                }
                r.0.on_param(sensor, Value::Float(1.0));
                r.run(5);
                r.0.on_param(sensor, Value::Float(0.0));
                r.run(15);
                assert_eq!(r.lit() == [DICK, GROIN], on && want, "{sensor} {on}");
            }
        }
    }

    #[test]
    fn a_slider_follows_and_the_wearers_own_is_the_least() {
        let ml = |r: &R| r.usual() * 2.0;
        let mut r = rig(ALL, |s| s.adult.musk.most = 80);
        let much = ml(&r);
        r.0.musk_inside("Mouth", much);
        r.run(15);
        let high = r.val(DEEP);
        assert!((0.7..=0.8).contains(&high) && r.val(BREATH) == 1.0, "{high}");
        r.run(400);
        assert!(r.val(DEEP) < 0.4, "it was off before, so it may get weaker: {}", r.val(DEEP));
        r.run(400);
        assert!(r.val(DEEP) == 0.5 && r.val(BREATH) == 0.0, "as it was");

        let mut r = rig(ALL, |_| ());
        r.0.on_param(BREATH, Value::Bool(true));
        r.0.musk_inside("Mouth", much);
        r.run(15);
        assert!(r.val(DEEP) > 0.8);
        let out = r.run(700);
        assert!(out.iter().all(|(n, v)| n == DEEP && *v >= 0.5), "never weaker, never off");
        assert!(r.val(DEEP) == 0.5 && r.val(BREATH) == 1.0);
    }

    #[test]
    fn off_in_the_menu_stays_off() {
        let mut r = rig(ALL, |_| ());
        r.came(2.0);
        r.run(20);
        r.0.on_param(DICK, Value::Bool(false));
        let out = r.run(700);
        assert!(!out.iter().any(|(n, _)| n == DICK) && r.val(DICK) == 0.0 && r.val(GROIN) == 0.0, "{out:?}");
        r.came(1.0);
        r.run(10);
        assert_eq!(r.lit(), [DICK, GROIN], "the next time it starts again");
    }

    #[test]
    fn every_reason_has_its_switch() {
        for n in 0..5 {
            for on in [false, true] {
                let mut r = rig(ALL, |s| {
                    let m = &mut s.adult.musk;
                    (m.aroused, m.heat, m.sweat, m.balls, m.feet) = (n == 0 && on, n == 1 && on, n == 2 && on, n == 3 && on, n == 4 && on);
                    (s.adult.kink.enabled, s.adult.kink.heat.on, s.adult.kink.feet.on) = (true, true, true);
                });
                let want: &[&str] = match n {
                    0 => {
                        r.0.react.close = 1.0;
                        &[DICK, GROIN]
                    }
                    1 => {
                        r.0.kink_command(crate::engine::kink::KinkCmd::Heat { on: true });
                        &[DICK, GROIN, PIT, BREATH]
                    }
                    2 => {
                        r.0.status.integrations.heart_rate = Some(175);
                        &[PAW, PIT]
                    }
                    3 => {
                        r.0.sps.book.last_came = r.1 - 86_400_000;
                        &[DICK, GROIN]
                    }
                    _ => {
                        r.0.on_param(RUB, Value::Bool(true));
                        &[PAW]
                    }
                };
                r.run(9);
                assert_eq!(r.lit(), if on { want } else { &[] }, "{n}");
            }
        }
    }

    #[test]
    fn full_balls_take_time() {
        let mut r = rig(ALL, |s| s.adult.musk.balls = true);
        assert_eq!(r.0.musk_goals(r.1)[Spot::Groin as usize], 0.0, "nobody knows when it was");
        r.0.sps.book.last_came = r.1;
        let at = |r: &R, mins: i64| r.0.musk_goals(r.1 + mins * 60_000)[Spot::Groin as usize];
        assert_eq!(at(&r, 29), 0.0);
        assert!((0.25..0.35).contains(&at(&r, 720)) && at(&r, 1440) > 0.59 && at(&r, 1_000_000) == 1.0f64.min(at(&r, 1_000_000)));
    }

    #[test]
    fn the_streams_sweat_makes_no_musk() {
        let mut r = rig(ALL, |s| (s.adult.musk.sweat, s.sweat.enabled) = (true, true));
        r.0.sweat.push = 1.0;
        r.run(30);
        assert!(r.lit().is_empty());
    }

    #[test]
    fn ends_at_once_with_everything_that_stops_it() {
        let ends: [fn(&mut R); 4] = [
            |r| drop(r.0.set_safe_mode(true)),
            |r| drop(r.0.set_safety(1, true)),
            |r| drop(r.0.set_integrations(IntegrationSettings::default())),
            |r| r.0.musk_end(&mut Vec::new()),
        ];
        for (n, end) in ends.into_iter().enumerate() {
            let mut r = rig(ALL, |_| ());
            let ml = r.usual();
            r.came(1.0);
            r.0.musk_inside("Mouth", ml);
            r.run(20);
            assert_eq!(r.lit().len(), 3);
            end(&mut r);
            if n < 3 {
                r.run(1);
            }
            assert!(r.lit().is_empty() && r.val(DEEP) == 0.5, "{n}");
            if n == 0 {
                r.came(1.0);
                r.0.set_safe_mode(false);
                r.run(30);
                assert!(r.lit().is_empty(), "nothing waits for later");
            }
        }
    }

    #[test]
    fn picked_by_hand_and_another_avatar() {
        let on = &[(DICK, Bool), ("Fog", Bool), ("Haze", Float), (PLUG, Float), ("Nyamote/Hidden", Bool)];
        let mut r = rig(on, |s| s.adult.musk.picks = [(Spot::Groin, "Fog".into()), (Spot::Rear, "VF8_Haze".into()), (Spot::Feet, "Nyamote/Hidden".into()), (Spot::Body, "Gone".into())].into());
        let ml = r.usual();
        r.came(1.0);
        r.0.musk_inside("Ass", ml);
        r.run(15);
        assert!(r.val("Fog") == 1.0 && r.val(DICK) == 0.0 && r.val("Haze") > 0.5);
        let live = &r.0.status.integrations.musk.spots;
        assert!(live[Spot::Feet as usize].found.is_empty() && live[Spot::Body as usize].found.is_empty());
        let haze = r.0.avatar_value("Haze").unwrap();
        r.0.on_avatar_change("avtr_9b0c1d2e-3f40-4a5b-8c6d-7e8f90a1b2c3".into());
        r.run(1);
        r.0.on_avatar_change(AV.into());
        // It comes back the way we left it.
        let mut back = desc_with(on);
        for p in &mut back.params {
            p.value = Some(if p.name == "Haze" { haze } else { Value::Bool(p.name == "Fog").coerce(p.kind) });
        }
        r.0.on_avatar(back);
        r.run(2);
        assert_eq!((r.val("Fog"), r.val("Haze")), (0.0, 0.0), "the wearer's own again");
    }
}
