//! The avatar's own cum effect (Thicc Water, or any other toggle): started when the wearer finishes, and
//! counted when they start it from their menu. Only the wearer starts it, and it always goes off again.

use std::collections::{BTreeMap, BTreeSet};

use nyamote_protocol::prefabs::words;
use nyamote_protocol::rules::is_reserved;
use nyamote_protocol::value::{ParamKind, Value};
use serde::{Deserialize, Serialize};

use super::{is_blocked, Action, Engine, OscOut};
use crate::depth::{Zone, ZoneKind};

/// Several signs within this long are one finish.
const ONCE: i64 = 60_000;
/// What an avatar reports this soon after it loaded is not the wearer's menu.
const LOAD_GRACE: i64 = 5_000;
/// The plug was in someone this long ago at most, for a finish to be in them.
const LATELY: i64 = 30_000;
const IN: f32 = 0.05;
/// The longest it stays on.
const MOST: i64 = 60;

/// Thicc Water's effects that are a finish, the usual one first. Its toggles are called `<group>_<effect>`.
const FINISH: &[&str] = &["Shoot", "Stream", "ThickStream", "ThinStream", "WhiteStream"];
const OTHER: &[&str] = &["Drip", "WhiteDrip", "GoldStream"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CumEffect {
    pub on: bool,
    /// The avatar's toggle; empty: found by name.
    pub param: String,
    /// Seconds it stays on, 1–60.
    pub secs: u8,
    /// The wearer says it, with cumming recognition and its "My voice counts" on.
    pub voice: bool,
    /// The bridge noticed it by itself.
    pub auto: bool,
    /// Started from the avatar's menu: that counts as a finish.
    pub count: bool,
}

impl Default for CumEffect {
    fn default() -> Self {
        Self { on: false, param: String::new(), secs: 5, voice: false, auto: false, count: true }
    }
}

/// Without what VRCFury puts before a name: it can be another number after every upload.
pub(crate) fn plain(name: &str) -> &str {
    let Some(rest) = name.strip_prefix("VF") else { return name };
    match rest.split_once('_') {
        Some((n, rest)) if !n.is_empty() && !rest.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => rest,
        _ => name,
    }
}

/// `Cock_Shoot` or `Penis/ThiccWater/Shoot`: the group and the effect. Alone, it is of no group.
fn parts(name: &str) -> Option<(&str, &'static str)> {
    let (group, effect) = plain(name).rsplit_once(['_', '/']).unwrap_or(("", plain(name)));
    FINISH.iter().chain(OTHER).find(|e| **e == effect).map(|e| (group, *e))
}

fn is_cock_group(group: &str) -> bool {
    words(group).iter().any(|w| matches!(w.as_str(), "cock" | "dick" | "penis" | "shaft" | "pen" | "plug"))
}

/// Whether this group is Thicc Water, and not something else that shoots.
fn sure(all: &[&str], group: &str) -> bool {
    let of = all.iter().filter(|n| parts(n).is_some_and(|p| p.0 == group)).count();
    all.iter().any(|n| plain(n) == "TWEmergencyStop") || group == "VRCF" || of > if group.is_empty() { 2 } else { 1 } || is_cock_group(group) || group.to_lowercase().contains("thicc")
}

/// An effect that belongs to one of several cocks.
#[derive(Debug, Clone, PartialEq)]
struct Own {
    /// The toggle that starts it, and all of its group that are a finish.
    start: String,
    finish: BTreeSet<String>,
    /// Which of the wearer's cocks; none when the names don't say.
    cock: Option<usize>,
}

/// The effect of each cock, on an avatar that has several of both; empty when they share one. `all`: every cock on the
/// avatar, with its place among those the wearer has on.
fn find_own(toggles: &[&str], all: &[(String, Option<usize>)]) -> Vec<Own> {
    let mine = all.iter().filter(|c| c.1.is_some()).count();
    if mine < 2 {
        return Vec::new();
    }
    let bare = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let names: Vec<String> = all.iter().map(|c| bare(&c.0)).collect();
    let whose = |group: &str| {
        let g = bare(group);
        let only = |fits: &dyn Fn(&str) -> bool| {
            let mut hits = names.iter().enumerate().filter(|(_, n)| !n.is_empty() && fits(n));
            hits.next().filter(|_| hits.next().is_none()).map(|h| h.0)
        };
        if g.is_empty() { None } else { only(&|n| n == g).or_else(|| only(&|n| n.contains(&g) || g.contains(n))) }
    };
    let groups: BTreeSet<&str> = toggles.iter().filter_map(|n| parts(n)).filter(|p| FINISH.contains(&p.1)).map(|p| p.0).filter(|g| sure(toggles, g) && (is_cock_group(g) || whose(g).is_some())).collect();
    let mut taken = BTreeSet::new();
    let mut out = Vec::new();
    for g in groups {
        // The names of two groups can fit one cock: then only the first is surely its own.
        let cock = whose(g).filter(|i| taken.insert(*i));
        // One they don't have on.
        if cock.is_some_and(|i| all[i].1.is_none()) {
            continue;
        }
        let mut finish: Vec<(usize, &str)> = toggles.iter().filter_map(|n| { let (group, e) = parts(n)?; Some((FINISH.iter().position(|f| *f == e).filter(|_| group == g)?, *n)) }).collect();
        finish.sort_unstable();
        let start = finish[0].1;
        if is_reserved(start) {
            continue;
        }
        out.push(Own { start: start.to_owned(), finish: finish.iter().map(|f| f.1.to_owned()).collect(), cock: cock.and_then(|i| all[i].1) });
    }
    // More than there are cocks: what the names don't tie to one may be anything.
    if out.len() > mine {
        out.retain(|o| o.cock.is_some());
    }
    // What is left over on both sides belongs together.
    let free: Vec<usize> = (0..mine).filter(|i| !out.iter().any(|o| o.cock == Some(*i))).collect();
    let mut rest = out.iter_mut().filter(|o| o.cock.is_none());
    if let (Some(o), None, [i]) = (rest.next(), rest.next(), &free[..]) {
        o.cock = Some(*i);
    }
    if out.len() < 2 { Vec::new() } else { out }
}

/// Which toggle starts it, and which ones are a finish when they go on. Something else may shoot too, so by
/// itself only what is surely Thicc Water is taken.
fn find<'a>(toggles: impl Iterator<Item = &'a str>, picked: &str) -> (Option<String>, BTreeSet<String>) {
    let all: Vec<&str> = toggles.collect();
    let start = match picked.trim() {
        "" => all
            .iter()
            .filter_map(|n| parts(n).map(|(g, e)| (*n, g, e)))
            .filter(|(_, g, e)| sure(&all, g) && FINISH.contains(e))
            .min_by_key(|(n, g, e)| (!is_cock_group(g), FINISH.iter().position(|f| f == e), *n))
            .map(|(n, ..)| n),
        own => all.iter().find(|n| **n == own).or_else(|| all.iter().find(|n| plain(n) == plain(own))).copied(),
    };
    let Some(start) = start.filter(|n| !is_reserved(n)) else { return (None, BTreeSet::new()) };
    let mut finish = BTreeSet::from([start.to_owned()]);
    if let Some((group, _)) = parts(start) {
        finish.extend(all.iter().filter(|n| parts(n).is_some_and(|(g, e)| g == group && FINISH.contains(&e))).map(|n| (*n).to_owned()));
    }
    (Some(start.to_owned()), finish)
}

/// Something that shoots, and whether it is surely Thicc Water: its stop button or two of its effects.
pub(super) fn system<'a>(toggles: impl Iterator<Item = &'a str>) -> Option<&'static str> {
    let all: Vec<&str> = toggles.collect();
    let start = find(all.iter().copied(), "").0?;
    let group = parts(&start).map_or("", |p| p.0).to_owned();
    let thicc = all.iter().any(|n| plain(n) == "TWEmergencyStop") || group.to_lowercase().contains("thicc") || all.iter().filter(|n| parts(n).is_some_and(|p| p.0 == group)).count() > 1;
    Some(if thicc { "Thicc Water" } else { "Cum effect" })
}

/// Which of Thicc Water's toggles drips from the breasts, or from below. With one group only, that one does.
pub(super) fn drip(toggles: &[&str], picked: &str, breasts: bool) -> Option<String> {
    let picked = picked.trim();
    if !picked.is_empty() {
        return toggles.iter().find(|n| **n == picked).or_else(|| toggles.iter().find(|n| plain(n) == plain(picked))).map(|n| (*n).to_owned());
    }
    let is = |group: &str, list: &[&str]| words(group).iter().any(|w| list.contains(&w.as_str()));
    let top = |g: &str| is(g, &["breast", "breasts", "boob", "boobs", "tit", "tits", "nipple", "nipples", "chest", "milk"]);
    let low = |g: &str| is(g, &["pussy", "vagina", "vag", "cock", "dick", "penis", "shaft", "pen", "plug", "crotch"]);
    let effects: [&str; 2] = if breasts { ["WhiteDrip", "Drip"] } else { ["Drip", "WhiteDrip"] };
    // A group of one is something else that drips.
    let of = |group: &str| toggles.iter().filter(|n| parts(n).is_some_and(|p| p.0 == group)).count();
    let all: Vec<_> = toggles.iter().filter_map(|n| parts(n).map(|(g, e)| (*n, g, e))).filter(|(_, g, e)| effects.contains(e) && of(g) > 1).collect();
    let lone = all.iter().all(|a| a.1 == all[0].1) && !all.iter().any(|a| if breasts { low(a.1) } else { top(a.1) });
    all.iter().filter(|(_, g, _)| lone || if breasts { top(g) } else { low(g) }).min_by_key(|(n, _, e)| (effects.iter().position(|x| x == e), *n)).map(|(n, ..)| (*n).to_owned())
}

#[derive(Debug, Default)]
pub(super) struct Cum {
    pub effect: Option<String>,
    /// One per cock, instead of the one above.
    each: Vec<Own>,
    finish: BTreeSet<String>,
    /// What we switched on: on which avatar, its name, and until when.
    ours: Vec<(String, String, i64)>,
    /// When each last went on, whoever did it.
    started: BTreeMap<String, i64>,
    /// What the wearer started from their menu since the last tick.
    menu: Vec<String>,
    plug_at: Option<i64>,
    loaded_at: Option<i64>,
    now: i64,
}

impl Cum {
    /// When the plug was last in someone.
    pub fn plug_at(&self) -> Option<i64> {
        self.plug_at
    }

    /// For the window: the effect, or all of them.
    pub fn shown(&self) -> Option<String> {
        if self.each.is_empty() { self.effect.clone() } else { Some(self.each.iter().map(|o| o.start.as_str()).collect::<Vec<_>>().join(", ")) }
    }

    /// The effects for this cock, or for all of them.
    fn of(&self, cock: Option<usize>) -> Vec<String> {
        let own = |c: Option<usize>| self.each.iter().filter(|o| cock.is_none() || o.cock == c).map(|o| o.start.clone()).collect::<Vec<_>>();
        if self.each.is_empty() {
            return self.effect.iter().cloned().collect();
        }
        // When the names don't say whose it is, those that could be.
        let list = own(cock);
        if list.is_empty() { own(None) } else { list }
    }
}

impl Engine {
    fn cum_cfg(&self) -> Option<&CumEffect> {
        Some(&self.integ.settings.adult.sps.effect).filter(|c| c.on && self.sps_cock())
    }

    pub(super) fn refresh_cum(&mut self) {
        let found = match (self.cum_cfg(), &self.avatar) {
            (Some(c), Some(a)) => find(a.params.values().filter(|p| p.kind == ParamKind::Bool && p.access.writable()).map(|p| p.name.as_str()), &c.param),
            _ => Default::default(),
        };
        (self.cum.effect, self.cum.finish) = found;
        self.cum.each = match (self.cum_cfg(), &self.avatar) {
            // The one they picked is for all of them.
            (Some(c), Some(a)) if c.param.trim().is_empty() => {
                let mine = self.my_cocks();
                let all: Vec<_> = self.all_cocks().iter().map(|n| (n.clone(), mine.iter().position(|m| m == n))).collect();
                find_own(&a.params.values().filter(|p| p.kind == ParamKind::Bool && p.access.writable()).map(|p| p.name.as_str()).collect::<Vec<_>>(), &all)
            }
            _ => Vec::new(),
        };
        self.cum.finish.extend(self.cum.each.iter().flat_map(|o| o.finish.iter().cloned()));
        // A cock pack's own toggles, for coming with a condom and without.
        if let Some(c) = self.cum_cfg() {
            let parts = &self.react.parts;
            let own = parts.cum.clone().filter(|_| self.cum.effect.is_none() && c.param.trim().is_empty());
            let more = [own.clone(), parts.cum_in.clone()];
            self.cum.effect = self.cum.effect.take().or(own);
            self.cum.finish.extend(more.into_iter().flatten());
        }
    }

    pub(super) fn cum_loaded(&mut self) {
        (self.cum.loaded_at, self.cum.menu) = (None, Vec::new());
    }

    /// A parameter from VRChat. What we or a viewer set never comes by here as a change.
    pub(super) fn cum_param(&mut self, name: &str, value: Value) {
        let c = &self.cum;
        if value.as_f32() > 0.5 && c.finish.contains(name) && c.loaded_at.is_some_and(|t| c.now - t >= LOAD_GRACE) {
            self.cum.menu.push(name.to_owned());
        }
    }

    /// The wearer finished, with this cock or with all of them: start the effect, three times as long after digesting
    /// someone in the balls. True when that was news.
    pub(super) fn cum_start(&mut self, out: &mut Vec<Action>, voice: bool, more: bool, cock: Option<usize>) -> bool {
        let now = self.cum.now;
        let Some(cfg) = self.cum_cfg().filter(|c| if voice { c.voice } else { c.auto }) else { return false };
        let secs = (i64::from(cfg.secs.clamp(1, 60)) * if more { 3 } else { 1 }).min(MOST);
        if self.safe_mode || self.safety != 0 {
            return false;
        }
        let names = self.cum_inside().map_or_else(|| self.cum.of(cock), |n| vec![n]);
        // The effect of a cock that is off stays off.
        let on = self.all_at_once();
        let off = |n: &String| cock.is_none() && self.cum.each.iter().any(|o| o.start == *n && o.cock.is_some_and(|i| !on.contains(&i)));
        let names: Vec<String> = names.into_iter().filter(|n| !off(n)).collect();
        names.into_iter().fold(false, |new, name| self.cum_one(out, name, now + secs * 1000) || new)
    }

    fn cum_one(&mut self, out: &mut Vec<Action>, name: String, until: i64) -> bool {
        let now = self.cum.now;
        let Some(a) = &self.avatar else { return false };
        if self.cum.started.get(&name).is_some_and(|t| now - t < ONCE) {
            return false;
        }
        self.cum.started.retain(|_, t| now - *t < ONCE);
        self.cum.started.insert(name.clone(), now);
        // A pack's own effect takes the condom off, and empties it: it only fills.
        if self.fills() {
            return true;
        }
        // The wearer has it on already: theirs to switch off.
        if a.values.get(&name).is_some_and(|v| v.as_f32() > 0.5) {
            return true;
        }
        self.cum.ours.push((a.id.clone(), name.clone(), until));
        self.cum_set(out, &name, true);
        true
    }

    fn cum_set(&mut self, out: &mut Vec<Action>, name: &str, on: bool) {
        let Some(a) = self.avatar.as_mut().filter(|a| a.params.contains_key(name)) else { return };
        let value = Value::Bool(on);
        // VRChat's echo is then not a change.
        a.values.insert(name.to_owned(), value);
        out.push(Action::Osc(OscOut::Param { name: name.to_owned(), value }));
        if !is_blocked(name, &self.extra_blocklist) && !self.suppressed.contains(name) {
            self.pending.insert(name.to_owned(), value);
        }
    }

    /// Called every ~50 ms, also while everything here is off.
    pub(super) fn cum_tick(&mut self, out: &mut Vec<Action>, zones: &[Zone], depths: &[[f32; 2]], now: i64) {
        self.cum.now = now;
        self.cum.loaded_at.get_or_insert(now);
        if zones.iter().zip(depths).any(|(z, d)| z.kind == ZoneKind::Plug && d[1] > IN) {
            self.cum.plug_at = Some(now);
        }
        let stop = self.safe_mode || self.safety != 0 || self.cum_cfg().is_none();
        let known = |n: &String| self.cum.effect.as_ref() == Some(n) || self.react.parts.cum_in.as_ref() == Some(n) || self.cum.each.iter().any(|o| o.start == *n);
        let (stays, over): (Vec<_>, Vec<_>) = self.cum.ours.iter().cloned().partition(|o| !stop && now < o.2 && known(&o.1));
        self.cum.ours = stays;
        self.cum_off(out, over);
        let menu = std::mem::take(&mut self.cum.menu);
        if self.cum_cfg().is_some_and(|c| c.count) {
            for name in menu {
                // The effect of one cock is that one; any other is for all of them.
                let cock = self.cum.each.iter().find(|o| o.finish.contains(&name)).and_then(|o| o.cock);
                let started = self.cum.of(cock).into_iter().chain(self.cum_inside());
                self.cum.started.extend(started.map(|n| (n, now)));
                self.sps_said(out, now, cock);
                if self.cum.plug_at.is_some_and(|t| now - t <= LATELY) {
                    self.sire_said(out, now, cock);
                }
            }
        }
    }

    /// Switch off what we switched on.
    pub fn cum_end(&mut self, out: &mut Vec<Action>) {
        let all = std::mem::take(&mut self.cum.ours);
        self.cum_off(out, all);
    }

    fn cum_off(&mut self, out: &mut Vec<Action>, which: Vec<(String, String, i64)>) {
        for (id, name, _) in which {
            // Another avatar starts with it off.
            if self.avatar.as_ref().is_some_and(|a| a.id == id) {
                self.cum_set(out, &name, false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{desc_with, ready};
    use super::*;
    use crate::integrations::IntegrationSettings;
    use ParamKind::{Bool, Float};

    const PLUG: &str = "OGB/Pen/P/PenOthers";

    struct Rig {
        e: Engine,
        now: i64,
    }

    impl Rig {
        fn new(change: impl Fn(&mut CumEffect)) -> Self {
            let mut s = IntegrationSettings::default();
            (s.adult.sps.enabled, s.adult.sps.effect.on, s.adult.sps.effect.voice) = (true, true, true);
            change(&mut s.adult.sps.effect);
            let mut e = ready();
            e.set_integrations(s);
            e.on_avatar(desc_with(&[(PLUG, Float), ("Cock_Shoot", Bool), ("Cock_Stream", Bool), ("Cock_GoldStream", Bool)]));
            let mut r = Self { e, now: 1_790_000_000_000 };
            r.run(6);
            r.e.on_param(PLUG, Value::Float(0.8));
            r.run(1);
            r
        }

        fn run(&mut self, secs: i64) -> Vec<bool> {
            let out: Vec<Action> = (0..secs * 20)
                .flat_map(|_| {
                    self.now += 50;
                    self.e.sps_tick(self.now).0
                })
                .collect();
            sent(&out)
        }

        fn start(&mut self, voice: bool, more: bool) -> Vec<bool> {
            let mut out = Vec::new();
            self.e.cum_start(&mut out, voice, more, None);
            sent(&out)
        }

        fn menu(&mut self, name: &str) -> u64 {
            for on in [true, false] {
                self.e.on_param(name, Value::Bool(on));
                self.run(1);
            }
            u64::from(self.e.sps_view(self.now).total.came)
        }
    }

    fn sent(out: &[Action]) -> Vec<bool> {
        out.iter().filter_map(|a| match a { Action::Osc(OscOut::Param { name, value }) if name == "Cock_Shoot" => Some(value.as_f32() > 0.5), _ => None }).collect()
    }

    fn effect(names: &[&str], picked: &str) -> Option<String> {
        find(names.iter().copied(), picked).0
    }

    #[test]
    fn finds_thicc_water_by_name_and_nothing_else_that_shoots() {
        assert_eq!(effect(&["Gun_Shoot", "Hat"], ""), None);
        assert_eq!(effect(&["Shoot"], ""), None);
        assert_eq!(effect(&["Drip", "Shoot", "ThinStream", "GoldStream"], "").as_deref(), Some("Shoot"));
        assert_eq!(effect(&["Emitter_Drip", "Emitter_Shoot", "Emitter_GoldStream"], "").as_deref(), Some("Emitter_Shoot"));
        assert_eq!(effect(&["EFPenis/ThiccWater/Drip", "EFPenis/ThiccWater/Shoot"], "").as_deref(), Some("EFPenis/ThiccWater/Shoot"));
        assert_eq!(effect(&["ThiccWater_Shoot"], "").as_deref(), Some("ThiccWater_Shoot"));
        assert_eq!(effect(&["VRCF_Drip", "VRCF_GoldStream", "VRCF_Shoot"], "").as_deref(), Some("VRCF_Shoot"));
        assert_eq!(effect(&["Mouth_Drip", "Mouth_Shoot", "VF31_Cock_Drip", "VF31_Cock_Stream"], "").as_deref(), Some("VF31_Cock_Stream"));
        assert_eq!(effect(&["Body_GoldStream", "TWEmergencyStop"], ""), None, "that one is no finish");
        // Picked before an upload gave it another number.
        assert_eq!(effect(&["VF7_A_Shoot", "VF8_B_Shoot"], "VF99_B_Shoot").as_deref(), Some("VF8_B_Shoot"));
        assert_eq!(effect(&["MyCum"], "MyCum").as_deref(), Some("MyCum"));
        assert_eq!(effect(&["MyCum"], "Gone"), None);
        assert_eq!(effect(&["Nyamote/PanelLock"], "Nyamote/PanelLock"), None);
    }

    #[test]
    fn several_cocks_can_have_an_effect_each() {
        let own = |toggles: &[&str], cocks: &[(&str, bool)]| {
            let mut n = 0;
            let all: Vec<_> = cocks.iter().map(|(c, on)| ((*c).to_owned(), on.then(|| { n += 1; n - 1 }))).collect();
            find_own(toggles, &all).into_iter().map(|o| (o.start, o.cock)).collect::<Vec<_>>()
        };
        let is = |l: &[(&str, Option<usize>)]| l.iter().map(|(n, c)| ((*n).to_owned(), *c)).collect::<Vec<_>>();
        let two = ["VF7_Cock1_Shoot", "VF7_Cock1_Drip", "VF9_Cock2_Stream", "VF9_Cock2_Drip"];
        assert_eq!(own(&two, &[("Cock1", true), ("Cock2", true)]), is(&[("VF7_Cock1_Shoot", Some(0)), ("VF9_Cock2_Stream", Some(1))]));
        assert_eq!(own(&two, &[("Cock1", true)]), [], "one cock: as ever");
        assert_eq!(own(&two, &[("Left", true), ("Right", true)]), is(&[("VF7_Cock1_Shoot", None), ("VF9_Cock2_Stream", None)]), "whose is whose isn't known");
        assert_eq!(own(&two, &[("Cock 2", true), ("Horse", true)]), is(&[("VF7_Cock1_Shoot", Some(1)), ("VF9_Cock2_Stream", Some(0))]), "what is left over");
        assert_eq!(own(&["Cock_Shoot", "Cock_Drip"], &[("Cock", true), ("Horse", true)]), [], "they share it");
        // One of a set that they don't have on.
        let three = ["Dog_Shoot", "Dog_Drip", "Horse_Shoot", "Horse_Drip", "Cat_Shoot", "Cat_Drip"];
        assert_eq!(own(&three, &[("Cat", true), ("Dog", false), ("Horse", true)]), is(&[("Cat_Shoot", Some(0)), ("Horse_Shoot", Some(1))]));
        assert_eq!(own(&["Gun_Shoot", "Cock_Shoot"], &[("A", true), ("B", true)]), []);
    }

    #[test]
    fn it_goes_on_and_off_again_once_per_finish() {
        let mut r = Rig::new(|_| ());
        assert!(r.start(false, false).is_empty(), "by itself only when that is on");
        assert_eq!(r.start(true, false), [true]);
        assert!(r.start(true, false).is_empty());
        assert!(r.run(4).is_empty());
        assert_eq!(r.run(2), [false]);
        r.run(60);
        assert_eq!(r.start(true, true), [true]);
        assert!(r.run(14).is_empty(), "three times as long");
        assert_eq!(r.run(2), [false]);
    }

    #[test]
    fn safety_and_switching_off_end_it_and_keep_it_off() {
        let mut r = Rig::new(|_| ());
        r.start(true, false);
        r.e.set_safe_mode(true);
        assert_eq!(r.run(1), [false]);
        r.run(61);
        assert!(r.start(true, false).is_empty());
        r.e.set_safe_mode(false);
        assert_eq!(r.start(true, false), [true]);
        r.e.set_integrations(IntegrationSettings::default());
        assert_eq!(r.run(1), [false]);

        let mut r = Rig::new(|_| ());
        r.start(true, false);
        r.e.set_safety(1, true);
        assert_eq!(r.run(1), [false]);
    }

    #[test]
    fn the_menu_counts_one_finish_and_ours_none() {
        let mut r = Rig::new(|_| ());
        assert_eq!(r.menu("Cock_GoldStream"), 0);
        assert_eq!(r.menu("Cock_Shoot"), 1);
        assert_eq!(r.menu("Cock_Stream"), 1, "the same one");
        assert!(r.start(true, false).is_empty(), "it just ran");
        r.run(61);
        // Ours, and VRChat's echo of it.
        assert_eq!(r.start(true, false), [true]);
        r.e.on_param("Cock_Shoot", Value::Bool(true));
        r.run(61);
        assert_eq!(r.e.sps_view(r.now).total.came, 1);
        r.e.on_param("Cock_Shoot", Value::Bool(false));
        assert_eq!(r.menu("Cock_Shoot"), 2);

        let mut r = Rig::new(|c| c.count = false);
        assert_eq!(r.menu("Cock_Shoot"), 0);
    }

    #[test]
    fn noticed_by_itself_when_the_wearer_wants_that() {
        for auto in [false, true] {
            let mut r = Rig::new(|c| c.auto = auto);
            let mut out = Vec::new();
            for d in [0.9, 0.3].repeat(16).into_iter().chain([0.9]) {
                r.e.on_param(PLUG, Value::Float(d));
                for _ in 0..5 {
                    r.now += 50;
                    out.extend(r.e.sps_tick(r.now).0);
                }
            }
            let mut all = sent(&out);
            all.extend(r.run(4));
            r.e.on_param(PLUG, Value::Float(0.0));
            all.extend(r.run(20));
            assert_eq!(r.e.sps_view(r.now).total.came, 1);
            assert_eq!(all, if auto { vec![true, false] } else { vec![] });
        }
    }
}
