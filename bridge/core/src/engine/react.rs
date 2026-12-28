//! The avatar's cock reacts to the wearer: it throbs when someone gets them close, and a condom fills up by how
//! much they come. Packs of many makers call these parts almost the same, so they are found by name.

use nyamote_protocol::prefabs::words;
use nyamote_protocol::rules::is_reserved;
use nyamote_protocol::value::{ParamKind, Value};
use nyamote_protocol::ParamInfo;
use serde::{Deserialize, Serialize};

use super::cum::plain;
use super::hold::Hold;
use super::{is_blocked, Action, Engine, OscOut};

/// Close enough to throb, and not any more.
const CLOSE: f64 = 0.6;
const CALM: f64 = 0.4;
/// Seconds of someone at a usual pace until they are as close as it gets, and to calm down again.
const RISE: f64 = 180.0;
const FALL: f64 = 90.0;
/// The plug was in someone this long ago at most.
const STILL: i64 = 2_000;
/// How much of a condom fills in a second, and how often that is sent.
const FLOW: f64 = 0.1;
const FLOW_EVERY: i64 = 200;
/// Seconds of touch from soft to hard, and back again once nothing happened for a while.
const STIFFEN: f64 = 12.0;
const SOFTEN: f64 = 45.0;
const STAYS: i64 = 60_000;
/// After a finish it stays hard this long, if nobody goes on.
const STAYS_AFTER: i64 = 8_000;
/// Packs that are only soft or hard go over from here.
const HARD: f64 = 0.3;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CockReacts {
    /// Hard by itself while it is touched or used.
    pub hard: bool,
    /// Empty: found by name.
    pub hard_param: String,
    pub throb: bool,
    /// Empty: found by name.
    pub throb_param: String,
    pub condom: bool,
    /// What fills the condom; empty: found by name.
    pub condom_param: String,
    /// Usual loads until it is full, 1–20.
    pub loads: u8,
}

impl Default for CockReacts {
    fn default() -> Self {
        Self { hard: false, hard_param: String::new(), throb: false, throb_param: String::new(), condom: false, condom_param: String::new(), loads: 3 }
    }
}

const COCK: &[&str] = &["cock", "dick", "penis", "shaft", "peen", "pp", "junk", "canine", "horse"];
const CUM: &[&str] = &["cum", "cumming", "cumshot", "ejaculate", "ejaculation", "coom", "jizz", "syasei", "shasei"];
const NO_THROB: &[&str] = &["sound", "sounds", "sfx", "trigger", "off", "tail", "ear", "height", "slow", "barbz"];
const NO_ERECT: &[&str] = &[
    "direction", "speed", "scale", "style", "menu", "lock", "command", "half", "set", "reset", "int", "sound", "sounds", "nipple", "nipples", "nip", "ear",
    "ears", "tail", "clit", "auto", "deer", "off", "proxy", "smooth", "smoothed", "hat", "hair", "wand", "grabbed", "physbone", "zlock",
];

/// How a pack gets hard.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Erect {
    pub name: String,
    /// In steps: the values that are soft, and the one that is hard. None: a slider or a switch, up to 1.
    steps: Option<(&'static [f32], f32)>,
}

/// Packs whose name for it says little: the parameter, its kind, another one that they have too, and the steps.
type Pack = (&'static str, ParamKind, &'static str, Option<(&'static [f32], f32)>);
const ERECT_PACKS: &[Pack] = &[
    ("HeftyBits/JunkState", ParamKind::Bool, "HeftyBits/JunkToggle", None),
    ("DickState", ParamKind::Int, "Chonker", Some((&[1.0, 3.0], 2.0))),
    ("EM State", ParamKind::Int, "EquineMember", Some((&[0.0, 1.0, 2.0], 3.0))),
    // -1 is hidden: that stays.
    ("zw_ris_pState", ParamKind::Float, "zw_ris_spsToggle", Some((&[-0.2, -0.3, -0.7], -0.45))),
    ("Dick", ParamKind::Float, "Dick Interaction", None),
];

/// The cock pack on this avatar, by its name if we know it.
pub(super) fn pack<'a>(params: impl Iterator<Item = &'a ParamInfo> + Clone) -> Option<&'static str> {
    let has = |n: &str, kind: Option<ParamKind>| params.clone().any(|p| plain(&p.name) == n && kind.is_none_or(|k| k == p.kind));
    let known = ERECT_PACKS.iter().find(|(n, kind, with, _)| has(n, Some(*kind)) && has(with, None));
    if let Some((n, ..)) = known {
        return Some(match *n {
            "HeftyBits/JunkState" => "HeftyBits",
            "EM State" => "Equine Member",
            _ => "Cock pack",
        });
    }
    let p = parts(params.clone());
    (p.erect.is_some() || p.throb.is_some() || p.throb_speed.is_some() || p.fill.is_some()).then_some("Cock pack")
}

fn erect(all: &[(&str, ParamKind, Vec<String>)]) -> Option<Erect> {
    let named = |n: &str, k: Option<ParamKind>| all.iter().find(|p| plain(p.0) == n && k.is_none_or(|k| k == p.1));
    if let Some((p, steps)) = ERECT_PACKS.iter().find_map(|(n, k, with, steps)| named(with, None).and(named(n, Some(*k))).map(|p| (p, *steps))) {
        return Some(Erect { name: p.0.to_owned(), steps });
    }
    let of_cock = |w: &[String]| w.iter().any(|w| COCK.contains(&w.as_str()));
    let fits = |w: &[String]| {
        !w.iter().any(|w| NO_ERECT.contains(&w.as_str()))
            && (w.iter().any(|w| (w.contains("erect") && !w.contains("interect")) || w == "boner" || w == "bokki") || (w.iter().any(|w| w == "hard" || w == "hardness") && (of_cock(w) || w[0] == "dn")))
    };
    all.iter()
        .filter(|(_, k, w)| *k != ParamKind::Int && fits(w))
        .min_by_key(|(n, k, w)| (*k != ParamKind::Float, !of_cock(w), w.len(), *n))
        .map(|(n, ..)| Erect { name: (*n).to_owned(), steps: None })
}

/// What a cock pack has, with the names as this avatar has them.
#[derive(Debug, Default, Clone, PartialEq)]
pub(super) struct Parts {
    pub erect: Option<Erect>,
    pub throb: Option<String>,
    /// How fast it throbs, for packs with a slider for that.
    pub throb_speed: Option<String>,
    /// Coming, without a condom and in one.
    pub cum: Option<String>,
    pub cum_in: Option<String>,
    /// The condom is worn.
    pub worn: Option<String>,
    pub fill: Option<(String, ParamKind)>,
    /// Filling shows only while this is on.
    pub fill_on: Option<String>,
}

pub(super) fn parts<'a>(params: impl Iterator<Item = &'a ParamInfo>) -> Parts {
    let all: Vec<(&str, ParamKind, Vec<String>)> =
        params.filter(|p| p.access.writable() && !is_reserved(&p.name)).map(|p| (p.name.as_str(), p.kind, words(plain(&p.name)))).collect();
    let has = |w: &[String], l: &[&str]| w.iter().any(|w| l.contains(&w.as_str()));
    let only = |w: &[String], l: &[&str]| w.iter().all(|w| l.contains(&w.as_str()));
    // VRCFury makes a name from the whole menu: what it is comes last.
    let last = |n: &str| words(plain(n).rsplit('/').next().unwrap_or(n));
    // The one about a cock first, then the shortest name.
    let best = |kind: ParamKind, fits: &dyn Fn(&str, &[String]) -> bool| {
        all.iter().filter(|(n, k, w)| *k == kind && fits(n, w)).min_by_key(|(n, _, w)| (!has(w, COCK), w.len(), *n)).map(|(n, ..)| (*n).to_owned())
    };
    let switch = |fits: &dyn Fn(&str, &[String]) -> bool| best(ParamKind::Bool, fits);
    let throbs = |_: &str, w: &[String]| {
        (w.iter().any(|w| w.contains("throb") && !w.contains("slow")) || (has(w, &["twitch", "twich"]) && has(w, COCK)))
            && !w.iter().any(|w| w.contains("throbs") || w.contains("arousal") || NO_THROB.contains(&w.as_str()))
    };
    let throb = switch(&throbs);
    // `Cum` alone says little: only next to something else of a cock.
    let pack = throb.is_some() || all.iter().any(|(_, _, w)| has(w, &["erect", "erection"]));
    let cums = |n: &str, w: &[String]| {
        let l = last(n);
        !has(w, &["sound", "sounds", "sfx", "condom", "mask", "mouth"])
            && has(&l, CUM)
            && (pack || has(w, COCK))
            && l.iter().all(|w| CUM.contains(&w.as_str()) || COCK.contains(&w.as_str()) || ["toggle", "effect", "fx", "nchin", "model", "r", "sw"].contains(&w.as_str()))
    };
    let not = &["toggle", "empty", "drop", "hand", "prop", "more"];
    let worn = |n: &str, w: &[String]| only(w, &["condom", "toggle"]) && has(w, &["condom"]) || only(&last(n), &["condom", "toggle", "on"]) && has(&last(n), &["condom"]);
    let fill = all
        .iter()
        .map(|(n, k, _)| (*n, *k, last(n)))
        .filter(|(n, k, w)| *k != ParamKind::Int && has(w, &["condom"]) && has(w, &["fill"]) && !has(w, not) && !has(&words(n), &["prop"]))
        .min_by_key(|(n, k, _)| (*k != ParamKind::Float, *n))
        .map(|(n, k, _)| (n.to_owned(), k));
    Parts {
        erect: erect(&all),
        throb_speed: best(ParamKind::Float, &throbs).filter(|_| throb.is_none()),
        cum: switch(&cums),
        cum_in: switch(&|n, _| has(&last(n), &["condom"]) && has(&last(n), CUM)),
        worn: switch(&worn),
        fill,
        fill_on: switch(&|n, _| has(&last(n), &["condom"]) && has(&last(n), &["fill"]) && has(&last(n), &["toggle"])),
        throb,
    }
}

/// One condom, on one avatar.
#[derive(Debug, Clone)]
struct Fill {
    avatar: String,
    /// Where it goes, and how far it is.
    to: f64,
    is: f64,
    at: i64,
}

#[derive(Debug, Default)]
pub(super) struct React {
    pub parts: Parts,
    /// How close the wearer is, 0 to 1. A guess.
    pub close: f64,
    /// They finished: no throbbing until they get close again, wherever an avatar leaves its own level.
    pub spent: bool,
    /// What we switched on, and where.
    ours: Option<(String, String)>,
    /// They switched it off themself: not again until they calmed down.
    enough: bool,
    fill: Option<Fill>,
    at: i64,
    /// How hard, 0 to 1, and when something last made it so.
    stiff: f64,
    stirred: Option<i64>,
    /// The wearer made it softer themself: not again until it went down.
    leave: bool,
    hold: Hold,
    held_at: i64,
}

impl Engine {
    /// Our own change. VRChat's echo of it is then none.
    pub(super) fn own_set(&mut self, out: &mut Vec<Action>, name: &str, value: Value) {
        let Some(a) = self.avatar.as_mut().filter(|a| a.params.contains_key(name)) else { return };
        a.values.insert(name.to_owned(), value);
        out.push(Action::Osc(OscOut::Param { name: name.to_owned(), value }));
        if !is_blocked(name, &self.extra_blocklist) && !self.suppressed.contains(name) {
            self.pending.insert(name.to_owned(), value);
        }
    }

    fn is_on(&self, name: &str) -> bool {
        self.avatar_value(name).is_some_and(|v| v.as_f32() > 0.5)
    }

    pub(super) fn refresh_react(&mut self) {
        let s = &self.integ.settings.adult.sps;
        let mut found = Parts::default();
        if let Some(a) = self.avatar.as_ref().filter(|_| self.sps_cock()) {
            found = parts(a.params.values());
            let named = |n: &str| a.params.get(n).or_else(|| a.params.values().find(|p| plain(&p.name) == plain(n))).filter(|p| p.access.writable() && !is_reserved(&p.name));
            if !s.reacts.throb_param.trim().is_empty() {
                let own = named(s.reacts.throb_param.trim());
                let of = |k| own.filter(|p| p.kind == k).map(|p| p.name.clone());
                (found.throb, found.throb_speed) = (of(ParamKind::Bool), of(ParamKind::Float));
            }
            if !s.reacts.hard_param.trim().is_empty() {
                found.erect = named(s.reacts.hard_param.trim()).filter(|p| p.kind != ParamKind::Int).map(|p| Erect { name: p.name.clone(), steps: None });
            }
            // The Z Arousal Framework gets it hard itself, and Arousal here works with it.
            if self.integ.settings.adult.arousal.enabled && a.params.keys().any(|n| plain(n).eq_ignore_ascii_case("ZArousal")) && s.reacts.hard_param.trim().is_empty() {
                found.erect = None;
            }
            if !s.reacts.condom_param.trim().is_empty() {
                found.fill = named(s.reacts.condom_param.trim()).filter(|p| p.kind != ParamKind::Int).map(|p| (p.name.clone(), p.kind));
            }
        }
        self.react.parts = found;
    }

    /// A condom is on, and we fill it.
    pub(super) fn fills(&self) -> bool {
        let p = &self.react.parts;
        self.sps_cock() && self.integ.settings.adult.sps.reacts.condom && p.fill.is_some() && p.worn.as_ref().is_some_and(|w| self.is_on(w))
    }

    /// The toggle for coming in a condom, while one is on.
    pub(super) fn cum_inside(&self) -> Option<String> {
        let p = &self.react.parts;
        p.cum_in.clone().filter(|_| p.worn.as_ref().is_some_and(|w| self.is_on(w)))
    }

    /// The wearer finished, with this much.
    pub(super) fn react_came(&mut self, ml: f64) {
        (self.react.close, self.react.spent) = (0.0, true);
        self.react.stirred = self.react.stirred.map(|t| t.min(self.react.at - STAYS + STAYS_AFTER));
        let reacts = &self.integ.settings.adult.sps.reacts;
        // Without a toggle for the condom it is always on.
        let worn = self.react.parts.worn.as_ref().is_none_or(|w| self.is_on(w));
        let (Some((name, _)), Some(a), true) = (&self.react.parts.fill, &self.avatar, reacts.condom && worn) else { return };
        if self.safe_mode || self.safety != 0 || !ml.is_finite() {
            return;
        }
        // One time of someone 1.6 m tall.
        let more = ml.max(0.0) / (self.tune().ml * f64::from(reacts.loads.clamp(1, 20)));
        let is = f64::from(a.values.get(name).map_or(0.0, |v| v.as_f32())).clamp(0.0, 1.0);
        let f = self.react.fill.take().filter(|f| f.avatar == a.id).unwrap_or(Fill { avatar: a.id.clone(), to: is, is, at: 0 });
        self.react.fill = Some(Fill { to: (f.to + more).min(1.0), ..f });
    }

    /// Called every ~50 ms.
    pub(super) fn react_tick(&mut self, out: &mut Vec<Action>, now: i64) {
        let gap = (now - self.react.at).clamp(0, 1000);
        self.react.at = now;
        let stop = self.safe_mode || self.safety != 0 || !self.sps_cock();
        let busy = self.cum.plug_at().is_some_and(|t| now - t <= STILL);
        let secs = gap as f64 / 1000.0;
        let pace = f64::from(self.sps.pace(now).min(120));
        // An avatar that keeps this itself knows better than our guess.
        let known = self.aroused().map(f64::from);
        let r = &mut self.react;
        let close = known.unwrap_or((r.close + if busy { secs * (0.25 + pace / 60.0 * 0.75) / RISE } else { -secs / FALL }).clamp(0.0, 1.0));
        r.spent &= close >= CLOSE;
        r.close = if r.spent { 0.0 } else { close };

        // Throbbing.
        let id = self.avatar.as_ref().map(|a| a.id.clone());
        if let Some((avatar, name)) = self.react.ours.clone() {
            if id.as_ref() != Some(&avatar) {
                self.react.ours = None;
            } else if !self.is_on(&name) {
                (self.react.ours, self.react.enough) = (None, true);
            } else if stop || self.react.close < CALM || !self.integ.settings.adult.sps.reacts.throb || self.react.parts.throb.as_ref() != Some(&name) {
                self.throb_end(out);
            }
        } else if !stop && self.integ.settings.adult.sps.reacts.throb && self.react.close >= CLOSE && !self.react.enough {
            if let (Some(name), Some(id)) = (self.react.parts.throb.clone().filter(|n| !self.is_on(n)), id) {
                self.own_set(out, &name, Value::Bool(true));
                self.react.ours = Some((id, name));
            }
        }
        if self.react.close < CALM {
            self.react.enough = false;
        }
        self.react_fill(out, now, stop);
        self.react_hold(out, now, secs, stop);
    }

    /// The strongest toy that a viewer runs. A buzz of our own, for a word or a treat, is none.
    pub(super) fn viewer_toys(&self) -> f32 {
        self.integ.toy_levels.iter().filter(|(k, l)| !self.kink_runs(k, **l)).map(|(_, l)| *l).fold(0.0, f32::max)
    }

    /// Someone touches or uses the wearer, or a viewer runs a toy.
    fn stirs(&self, now: i64) -> bool {
        let used = |t: Option<i64>| t.is_some_and(|t| now - t <= STILL);
        let touch = |n: &str| (n.starts_with("OGB/Pen/") || n.starts_with("VFH/Zone/Pen/")) && ["/TouchOthers", "/TouchSelf", "/FrotOthers"].iter().any(|e| n.ends_with(e));
        used(self.cum.plug_at())
            || self.sps.tracker_depth() > 0.0
            || self.viewer_toys() > 0.0
            || self.avatar.as_ref().is_some_and(|a| a.values.iter().any(|(n, v)| v.as_f32() > 0.0 && touch(n)))
    }

    /// Getting hard, and throbbing faster: sliders that go back to the wearer's own.
    fn react_hold(&mut self, out: &mut Vec<Action>, now: i64, secs: f64, stop: bool) {
        if self.stirs(now) {
            self.react.stirred = Some(now);
        }
        let (cfg, stirs) = (self.integ.settings.adult.sps.reacts.clone(), self.stirs(now));
        let r = &mut self.react;
        if stirs {
            r.stiff += secs / STIFFEN;
        } else if r.stirred.is_none_or(|t| now - t > STAYS) {
            r.stiff -= secs / SOFTEN;
        }
        r.stiff = r.stiff.clamp(0.0, 1.0);
        r.leave &= r.stiff > 0.0;
        let erect = r.parts.erect.clone().filter(|_| cfg.hard && !stop && !r.leave && r.stiff > 0.0);
        let speed = r.parts.throb_speed.clone().filter(|_| cfg.throb && !stop && r.close > CALM);
        // While something else here holds it, it is theirs: two that both set it would never stop.
        let theirs: Vec<String> = [&self.react.parts.erect.as_ref().map(|e| e.name.clone()), &self.react.parts.throb_speed].into_iter().flatten().filter(|n| self.kink_holds(n) || self.vore_holds(n)).cloned().collect();
        let (erect, speed) = (erect.filter(|e| !theirs.contains(&e.name)), speed.filter(|n| !theirs.contains(n)));
        let r = &mut self.react;
        let Some(a) = self.avatar.as_mut() else { return };
        let back = r.hold.back(a, out, |n| !theirs.iter().any(|t| t == n) && erect.as_ref().is_none_or(|e| e.name != n) && speed.as_deref() != Some(n));
        if (0..FLOW_EVERY).contains(&(now - r.held_at)) {
            return self.tell_server(back);
        }
        r.held_at = now;
        let (stiff, close) = (r.stiff, r.close);
        if let Some(e) = erect {
            r.hold.set(a, out, &e.name, |own| match e.steps {
                Some((soft, hard)) if stiff >= HARD && soft.iter().any(|s| (s - own).abs() < 0.02) => hard,
                Some(_) => own,
                // Never softer than they have it. A switch goes over half way.
                None => own.max(stiff as f32),
            }, now);
        }
        if let Some(n) = speed {
            r.hold.set(a, out, &n, |own| own + (1.0 - own) * ((close - CALM) / (1.0 - CALM)) as f32, now);
        }
        self.tell_server(back);
    }

    /// A value from VRChat of something held here.
    pub(super) fn react_param(&mut self, name: &str, value: Value) -> bool {
        let Some(a) = self.avatar.as_ref().filter(|a| self.react.hold.has(a, name)) else { return false };
        let is = a.values.get(name).map_or(0.0, |v| v.as_f32());
        if self.react.hold.told(a, name, value) && value.as_f32() < is {
            self.react.leave = true;
        }
        true
    }

    /// A viewer moves something held here: it goes there afterwards, or now when that is more.
    pub(super) fn react_viewer(&mut self, name: &str, value: Value) -> bool {
        let Some(a) = self.avatar.as_ref().filter(|a| self.react.hold.has(a, name)) else { return false };
        let Some(kind) = a.params.get(name).map(|p| p.kind) else { return false };
        self.react.hold.choose(a, name, value.coerce(kind).sanitized());
        true
    }

    /// Values we changed, for the panels.
    pub(super) fn tell_server(&mut self, values: Vec<(String, Value)>) {
        for (name, value) in values {
            if !is_blocked(&name, &self.extra_blocklist) && !self.suppressed.contains(&name) {
                self.pending.insert(name, value);
            }
        }
    }

    fn react_fill(&mut self, out: &mut Vec<Action>, now: i64, stop: bool) {
        let Some(mut f) = self.react.fill.take() else { return };
        let here = self.avatar.as_ref().is_some_and(|a| a.id == f.avatar) && self.integ.settings.adult.sps.reacts.condom;
        // Another avatar, or switched off: it stays as it is.
        let Some((name, kind)) = self.react.parts.fill.clone().filter(|_| here) else { return };
        // It came off: the next one is empty.
        if self.react.parts.worn.as_ref().is_some_and(|w| !self.is_on(w)) {
            self.own_set(out, &name, if kind == ParamKind::Bool { Value::Bool(false) } else { Value::Float(0.0) });
            return;
        }
        let gap = now - f.at;
        if !stop && gap >= FLOW_EVERY && f.is < f.to {
            if let Some(on) = self.react.parts.fill_on.clone().filter(|n| !self.is_on(n)) {
                self.own_set(out, &on, Value::Bool(true));
            }
            f.is = (f.is + FLOW * gap.min(1000) as f64 / 1000.0).min(f.to);
            f.at = now;
            let value = if kind == ParamKind::Bool { Value::Bool(true) } else { Value::Float((f.is * 1000.0).round() as f32 / 1000.0) };
            if self.avatar_value(&name) != Some(value) {
                self.own_set(out, &name, value);
            }
        }
        self.react.fill = Some(f);
    }

    /// Switch off what we switched on.
    pub fn react_end(&mut self, out: &mut Vec<Action>) {
        self.throb_end(out);
        if let Some(a) = self.avatar.as_mut() {
            self.react.hold.back(a, out, |_| true);
        }
    }

    fn throb_end(&mut self, out: &mut Vec<Action>) {
        let Some((avatar, name)) = self.react.ours.take() else { return };
        if self.avatar.as_ref().is_some_and(|a| a.id == avatar) {
            self.own_set(out, &name, Value::Bool(false));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{desc_with, male, ready};
    use super::*;
    use crate::integrations::IntegrationSettings;
    use ParamKind::{Bool, Float};

    const PLUG: &str = "OGB/Pen/P/PenOthers";
    /// As a cock pack calls them.
    const PACK: &[(&str, ParamKind)] = &[
        (PLUG, Float), ("Cock_Cum", Bool), ("Cock_Throb", Bool), ("Cock_Drip", Bool), ("Cock_Size", Float), ("Condom_Toggle", Bool), ("Condom_Cum", Bool),
        ("Condom_Fill", Float), ("Condom_Fill_Toggle", Bool), ("Condom_Hue", Float),
    ];

    struct Rig {
        e: Engine,
        now: i64,
    }

    impl Rig {
        fn new(names: &[(&str, ParamKind)]) -> Self {
            let mut s = IntegrationSettings::default();
            let sps = &mut s.adult.sps;
            (sps.enabled, sps.recover, sps.reacts.throb, sps.reacts.condom, sps.effect.on, sps.effect.voice) = (true, false, true, true, true, true);
            male(&mut s);
            let mut e = ready();
            e.set_integrations(s);
            e.on_avatar(desc_with(names));
            let mut r = Self { e, now: 1_790_000_000_000 };
            r.run(6);
            r
        }

        fn run(&mut self, secs: i64) -> Vec<(String, f32)> {
            let mut out = Vec::new();
            for _ in 0..secs * 20 {
                self.now += 50;
                out.extend(self.e.sps_tick(self.now).0);
            }
            sent(out)
        }

        fn came(&mut self, ml: f64) -> Vec<(String, f32)> {
            let mut out = Vec::new();
            self.e.cum_start(&mut out, true, false, None);
            self.e.react_came(ml);
            let mut all = sent(out);
            all.extend(self.run(20));
            all
        }

        /// In someone, moving.
        fn use_it(&mut self, secs: i64) -> Vec<(String, f32)> {
            (0..secs)
                .flat_map(|n| {
                    self.e.on_param(PLUG, Value::Float(if n % 2 == 0 { 0.8 } else { 0.3 }));
                    self.run(1)
                })
                .collect()
        }

        fn is(&self, name: &str) -> f32 {
            self.e.avatar_value(name).unwrap().as_f32()
        }
    }

    fn sent(out: Vec<Action>) -> Vec<(String, f32)> {
        out.into_iter().filter_map(|a| match a { Action::Osc(OscOut::Param { name, value }) => Some((name, value.as_f32())), _ => None }).collect()
    }

    fn only(l: &[(String, f32)], name: &str) -> Vec<f32> {
        l.iter().filter(|(n, _)| n == name).map(|(_, v)| *v).collect()
    }

    fn of(names: &[(&str, ParamKind)]) -> Parts {
        parts(desc_with(names).params.iter())
    }

    #[test]
    fn finds_the_parts_of_a_pack_and_nothing_else() {
        let p = of(PACK);
        assert_eq!((p.throb.as_deref(), p.cum.as_deref(), p.cum_in.as_deref(), p.worn.as_deref()), (Some("Cock_Throb"), Some("Cock_Cum"), Some("Condom_Cum"), Some("Condom_Toggle")));
        assert_eq!((p.fill, p.fill_on.as_deref()), (Some(("Condom_Fill".into(), Float)), Some("Condom_Fill_Toggle")));
        let p = of(&[("Condom_Fill", Bool), ("Condom_Fill_Empty", Bool), ("Knot_Throb", Bool)]);
        assert_eq!((p.throb.as_deref(), p.fill), (Some("Knot_Throb"), Some(("Condom_Fill".into(), Bool))));
        for yes in ["WH Lollipop/Throbbing", "PP Throb", "DickThrob", "PenisThrob", "cock_throb", "cock_twich", "humi/nsfw/body/throb_control"] {
            assert_eq!(of(&[(yes, Bool)]).throb.as_deref(), Some(yes));
        }
        let none = ["ThrobOff", "throbsound", "ThrobSounds", "tail_throb", "NSFW/SFX/Throb/1", "ear_twitch", "CumCover", "CumOff", "MouthCum", "Cum", "Override Cumming", "Cumslut", "HorseCumSounds", "Lifejacket"];
        assert_eq!(of(&none.map(|n| (n, Bool))), Parts::default());
        assert_eq!(of(&[("Cum", Bool), ("Throb", Bool)]).cum.as_deref(), Some("Cum"));
    }

    #[test]
    fn throbs_when_close_and_stops_after() {
        let mut r = Rig::new(PACK);
        assert!(only(&r.use_it(30), "Cock_Throb").is_empty());
        assert_eq!(only(&r.use_it(400), "Cock_Throb"), [1.0]);
        r.e.on_param(PLUG, Value::Float(0.0));
        assert_eq!(only(&r.came(125.0), "Cock_Throb"), [0.0]);
    }

    #[test]
    fn throbbing_ends_with_safety_and_leaves_the_wearers_choice_alone() {
        let mut r = Rig::new(PACK);
        r.use_it(430);
        r.e.set_safe_mode(true);
        assert_eq!(only(&r.use_it(1), "Cock_Throb"), [0.0]);
        assert!(r.use_it(60).is_empty());
        r.e.set_safe_mode(false);
        assert_eq!(only(&r.use_it(5), "Cock_Throb"), [1.0]);
        // They switch it off themself.
        r.e.on_param("Cock_Throb", Value::Bool(false));
        assert!(only(&r.use_it(60), "Cock_Throb").is_empty());
        // On by their own hand: never switched off.
        r.e.on_param("Cock_Throb", Value::Bool(true));
        r.e.on_param(PLUG, Value::Float(0.0));
        assert!(only(&r.run(200), "Cock_Throb").is_empty());
    }

    #[test]
    fn a_condom_fills_by_how_much_and_the_next_one_is_empty() {
        let mut r = Rig::new(PACK);
        assert_eq!(only(&r.came(125.0), "Cock_Cum"), [1.0, 0.0], "without one, the usual effect");
        assert_eq!(r.is("Condom_Fill"), 0.0);
        r.run(60);
        r.e.on_param("Condom_Toggle", Value::Bool(true));
        let out = r.came(125.0);
        assert!(only(&out, "Cock_Cum").is_empty() && only(&out, "Condom_Cum").is_empty(), "both would empty it: {out:?}");
        assert_eq!(only(&out, "Condom_Fill_Toggle"), [1.0]);
        assert!((r.is("Condom_Fill") - 1.0 / 3.0).abs() < 0.01);
        assert!(only(&out, "Condom_Fill").windows(2).all(|w| w[0] < w[1] && w[1] - w[0] < 0.05), "slowly");
        r.came(5_000.0);
        assert_eq!(r.is("Condom_Fill"), 1.0, "never more than full");
        r.e.on_param("Condom_Toggle", Value::Bool(false));
        assert_eq!(only(&r.run(1), "Condom_Fill"), [0.0]);
        r.e.on_param("Condom_Toggle", Value::Bool(true));
        r.came(125.0);
        assert!((r.is("Condom_Fill") - 1.0 / 3.0).abs() < 0.01);
    }

    #[test]
    fn a_condom_fills_nothing_in_safety_mode_or_while_off() {
        let mut r = Rig::new(PACK);
        r.e.on_param("Condom_Toggle", Value::Bool(true));
        r.e.set_safe_mode(true);
        assert!(only(&r.came(500.0), "Condom_Fill").is_empty());
        r.e.set_safe_mode(false);
        assert!(only(&r.run(5), "Condom_Fill").is_empty(), "nor afterwards");
        let mut s = r.e.integrations().clone();
        s.adult.sps.reacts.condom = false;
        r.e.set_integrations(s);
        let out = r.came(500.0);
        assert!(only(&out, "Condom_Fill").is_empty() && only(&out, "Cock_Cum").is_empty());
        assert_eq!(only(&out, "Condom_Cum"), [1.0, 0.0], "the pack's own way");
    }

    fn hard(names: &[(&str, ParamKind)]) -> Rig {
        let mut r = Rig::new(names);
        let mut s = r.e.integrations().clone();
        s.adult.sps.reacts.hard = true;
        r.e.set_integrations(s);
        r
    }

    #[test]
    fn finds_how_the_packs_get_hard() {
        for (name, kind) in [
            ("WH Lollipop/Erection", Float), ("ShaftErection", Float), ("ERECT", Float), ("EFPenis/Erection", Float), ("Erect", Float), ("FutaErect", Bool), ("DnB_Hardness", Float),
            ("zquine_erect", Bool), ("Erect", Bool), ("zhomo_manual_erection", Bool), ("penis.hard", Bool), ("Nchin_ModelR_bokki", Float), ("bokki/nae", Float), ("Cock_Erect", Bool),
        ] {
            assert_eq!(of(&[("Hat", Bool), (name, kind)]).erect.map(|e| e.name).as_deref(), Some(name));
        }
        assert_eq!(of(&[("zhomo_erection_speed", Float), ("zhomo_erection_scale", Float), ("zhomo_int_erection_state", Bool), ("zhomo_manual_erection", Bool)]).erect.unwrap().name, "zhomo_manual_erection");
        for name in ["EFPenis/Erection_Direction_X", "HalfErect", "Nipples Erect", "ErectCommand", "ZLockErection", "HardLight", "Direct", "Erection Speed", "Anal_Interection", "wand_dragon_A/Erection", "Penis/PhysBone/Hard_IsGrabbed"] {
            assert_eq!(of(&[(name, Float), (name, Bool)]).erect, None, "{name}");
        }
        assert_eq!(of(&[("DickState", ParamKind::Int)]).erect, None, "another pack's");
        assert!(of(&[("DickState", ParamKind::Int), ("Chonker", Float)]).erect.unwrap().steps.is_some());
    }

    #[test]
    fn finds_the_other_parts_of_more_packs() {
        for yes in ["zquine_throb", "zhomo_cock_throb", "penisthrob.toggle", "DemonThrob", "THROB", "caninePeenThrob", "zw_ris_throbToggle"] {
            assert_eq!(of(&[(yes, Bool)]).throb.as_deref(), Some(yes));
        }
        assert_eq!(of(&[("BARBZ THROB", Bool), ("penisthrobslow.toggle", Bool), ("EFPenis/Height_Throbbing", Bool)]).throb, None);
        assert_eq!(of(&[("THROB", Float)]).throb_speed.as_deref(), Some("THROB"));
        let menu = "VF12_NSFW/Horsecock Menu/Customize/Condom/";
        let names: Vec<String> = ["Condom Toggle", "Condom Fill", "Toggle Condom Hand", "Toggle Condom Drop"].iter().map(|n| format!("{menu}{n}")).collect();
        let p = of(&names.iter().map(|n| (n.as_str(), Bool)).collect::<Vec<_>>());
        assert_eq!((p.worn.as_ref(), p.fill.map(|f| f.0).as_ref()), (Some(&names[0]), Some(&names[1])));
        assert_eq!(of(&[("COOM", Bool), ("THROB", Bool)]).cum.as_deref(), Some("COOM"));
    }

    #[test]
    fn gets_hard_when_used_and_soft_again_later() {
        let names = [(PLUG, Float), ("ShaftErection", Float), ("OGB/Pen/P/TouchOthers", Float)];
        let mut off = Rig::new(&names);
        assert!(only(&off.use_it(20), "ShaftErection").is_empty(), "off until switched on");
        let mut r = hard(&names);
        r.e.on_param("OGB/Pen/P/TouchOthers", Value::Float(0.5));
        let up = only(&r.run(14), "ShaftErection");
        assert!(up.windows(2).all(|w| w[0] < w[1]) && *up.last().unwrap() == 1.0, "{up:?}");
        r.e.on_param("OGB/Pen/P/TouchOthers", Value::Float(0.0));
        assert!(only(&r.run(50), "ShaftErection").is_empty());
        let down = only(&r.run(60), "ShaftErection");
        assert!(down.windows(2).all(|w| w[0] > w[1]) && *down.last().unwrap() == 0.0, "{down:?}");
    }

    #[test]
    fn hardness_leaves_the_last_word_to_the_wearer() {
        let names = [(PLUG, Float), ("ShaftErection", Float)];
        let mut r = hard(&names);
        r.use_it(15);
        r.e.set_safe_mode(true);
        assert_eq!(only(&r.run(1), "ShaftErection"), [0.0]);
        r.e.set_safe_mode(false);
        r.use_it(15);
        // Softer in the menu: that stays.
        r.e.on_param("ShaftErection", Value::Float(0.3));
        assert_eq!(only(&r.use_it(20), "ShaftErection"), [0.3]);
        assert_eq!(r.is("ShaftErection"), 0.3);
        let mut r = hard(&names);
        r.use_it(15);
        assert!(r.e.react_viewer("ShaftErection", Value::Float(0.6)));
        let mut out = Vec::new();
        r.e.react_end(&mut out);
        assert_eq!(only(&sent(out), "ShaftErection"), [0.6]);
        // The framework does it itself, where Nyamote works with it.
        for works in [true, false] {
            let mut r = hard(&[(PLUG, Float), ("WH Lollipop/Erection", Float), ("ZArousal", Float)]);
            let mut s = r.e.integrations().clone();
            s.adult.arousal.enabled = works;
            r.e.set_integrations(s);
            assert_eq!(only(&r.use_it(15), "WH Lollipop/Erection").is_empty(), works);
        }
    }

    #[test]
    fn a_condom_goes_by_the_usual_amount() {
        let mut r = Rig::new(PACK);
        r.e.try_tuning(Some(nyamote_protocol::tuning::Tuning { ml: 250.0, ..Default::default() }));
        r.e.on_param("Condom_Toggle", Value::Bool(true));
        r.came(250.0);
        assert!((r.is("Condom_Fill") - 1.0 / 3.0).abs() < 0.01);
    }

    #[test]
    fn a_buzz_of_our_own_gets_nobody_hard() {
        use crate::integrations::{Event, ToySource};
        let names = [(PLUG, Float), ("ShaftErection", Float)];
        let mut r = hard(&names);
        let mut s = r.e.integrations().clone();
        (s.adult.toys.enabled, s.adult.kink.enabled) = (true, true);
        r.e.set_integrations(s);
        r.e.on_integration(Event::Toys { source: ToySource::Intiface, toys: vec![super::super::integ::vibe("bp:0")] }, std::time::Instant::now());
        r.run(1);
        let mut out = Vec::new();
        r.e.kink_buzz(&mut out, 100, 20);
        assert!(!r.e.integ.toy_levels.is_empty() && r.e.viewer_toys() == 0.0, "it runs");
        assert!(only(&r.run(15), "ShaftErection").is_empty());
        // A viewer took it over.
        r.e.integ.toy_levels.values_mut().for_each(|l| *l = 0.123);
        assert!(r.e.viewer_toys() > 0.0 && !only(&r.run(5), "ShaftErection").is_empty());
    }

    #[test]
    fn what_kinks_hold_is_left_to_them() {
        let names = [(PLUG, Float), ("ShaftErection", Float)];
        let mut r = hard(&names);
        let mut s = r.e.integrations().clone();
        let k = &mut s.adult.kink;
        (k.enabled, k.milk.on, k.milk.leak) = (true, true, true);
        r.e.set_integrations(s);
        r.use_it(15);
        assert_eq!(r.is("ShaftErection"), 1.0);
        r.e.kink_hold_it("ShaftErection", 0.2, 10);
        assert_eq!(only(&r.use_it(8), "ShaftErection"), [0.2], "set once, not back and forth");
        r.use_it(5);
        assert_eq!(r.is("ShaftErection"), 1.0);
        let mut out = Vec::new();
        r.e.react_end(&mut out);
        assert_eq!(only(&sent(out), "ShaftErection"), [0.0], "the wearer's own");
    }

    #[test]
    fn packs_with_steps_go_from_soft_to_hard_and_a_hidden_one_stays_hidden() {
        let names = [(PLUG, Float), ("zw_ris_pState", Float), ("zw_ris_spsToggle", Bool)];
        let mut r = hard(&names);
        r.e.on_param("zw_ris_pState", Value::Float(-1.0));
        assert!(only(&r.use_it(15), "zw_ris_pState").is_empty());
        let mut r = hard(&names);
        r.e.on_param("zw_ris_pState", Value::Float(-0.7));
        assert_eq!(only(&r.use_it(15), "zw_ris_pState"), [-0.45]);
        let mut r = hard(&[(PLUG, Float), ("zquine_erect", Bool)]);
        assert_eq!(only(&r.use_it(15), "zquine_erect"), [1.0]);
        let mut r = Rig::new(&[(PLUG, Float), ("THROB", Float)]);
        let v = only(&r.use_it(400), "THROB");
        assert!(v.windows(2).all(|w| w[0] < w[1]) && *v.last().unwrap() > 0.8, "{v:?}");
    }
}
