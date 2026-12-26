//! The avatar's cock reacts to the wearer: it throbs when someone gets them close, and a condom fills up by how
//! much they come. Packs of many makers call these parts almost the same, so they are found by name.

use nyamote_protocol::prefabs::words;
use nyamote_protocol::rules::is_reserved;
use nyamote_protocol::value::{ParamKind, Value};
use nyamote_protocol::ParamInfo;
use serde::{Deserialize, Serialize};

use super::cum::plain;
use super::{is_blocked, Action, Engine, OscOut};

/// Close enough to throb, and not any more.
const CLOSE: f64 = 0.6;
const CALM: f64 = 0.4;
/// Seconds of someone at a usual pace until they are as close as it gets, and to calm down again.
const RISE: f64 = 180.0;
const FALL: f64 = 90.0;
/// The plug was in someone this long ago at most.
const STILL: i64 = 2_000;
/// One time of someone 1.6 m tall.
const LOAD: f64 = 125.0;
/// How much of a condom fills in a second, and how often that is sent.
const FLOW: f64 = 0.1;
const FLOW_EVERY: i64 = 200;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CockReacts {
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
        Self { throb: false, throb_param: String::new(), condom: false, condom_param: String::new(), loads: 3 }
    }
}

const COCK: &[&str] = &["cock", "dick", "penis", "shaft", "peen", "pp", "junk", "canine", "horse"];
const CUM: &[&str] = &["cum", "cumming", "cumshot", "ejaculate", "ejaculation"];

/// What a cock pack has, with the names as this avatar has them.
#[derive(Debug, Default, Clone, PartialEq)]
pub(super) struct Parts {
    pub throb: Option<String>,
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
    // The one about a cock first, then the shortest name.
    let best = |fits: &dyn Fn(&[String]) -> bool| {
        all.iter().filter(|(_, k, w)| *k == ParamKind::Bool && fits(w)).min_by_key(|(n, _, w)| (!has(w, COCK), w.len(), *n)).map(|(n, ..)| (*n).to_owned())
    };
    let throbs = |w: &[String]| w.iter().any(|w| w.starts_with("throb")) || (has(w, &["twitch", "twich"]) && has(w, COCK));
    let throb = best(&|w| throbs(w) && !w.iter().any(|w| w.contains("throbs") || ["sound", "sounds", "sfx", "trigger", "off", "tail", "ear", "height"].contains(&w.as_str())));
    // `Cum` alone says little: only next to something else of a cock.
    let pack = throb.is_some() || all.iter().any(|(_, _, w)| has(w, &["erect", "erection"]));
    let cum = best(&|w| has(w, CUM) && (pack || has(w, COCK)) && w.iter().all(|w| CUM.contains(&w.as_str()) || COCK.contains(&w.as_str()) || ["toggle", "effect", "fx"].contains(&w.as_str())));
    let fill = all
        .iter()
        .filter(|(_, k, w)| *k != ParamKind::Int && has(w, &["condom"]) && has(w, &["fill"]) && !has(w, &["toggle", "empty"]))
        .min_by_key(|(n, k, _)| (*k != ParamKind::Float, *n))
        .map(|(n, k, _)| ((*n).to_owned(), *k));
    Parts {
        throb,
        cum,
        cum_in: best(&|w| has(w, &["condom"]) && has(w, CUM)),
        worn: best(&|w| has(w, &["condom"]) && only(w, &["condom", "toggle"])),
        fill,
        fill_on: best(&|w| has(w, &["condom"]) && has(w, &["fill"]) && has(w, &["toggle"])),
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
    /// What we switched on, and where.
    ours: Option<(String, String)>,
    /// They switched it off themself: not again until they calmed down.
    enough: bool,
    fill: Option<Fill>,
    at: i64,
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
                found.throb = named(s.reacts.throb_param.trim()).filter(|p| p.kind == ParamKind::Bool).map(|p| p.name.clone());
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
        self.react.close = 0.0;
        let reacts = &self.integ.settings.adult.sps.reacts;
        // Without a toggle for the condom it is always on.
        let worn = self.react.parts.worn.as_ref().is_none_or(|w| self.is_on(w));
        let (Some((name, _)), Some(a), true) = (&self.react.parts.fill, &self.avatar, reacts.condom && worn) else { return };
        if self.safe_mode || self.safety != 0 || !ml.is_finite() {
            return;
        }
        let more = ml.max(0.0) / (LOAD * f64::from(reacts.loads.clamp(1, 20)));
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
        let r = &mut self.react;
        r.close = (r.close + if busy { secs * (0.25 + pace / 60.0 * 0.75) / RISE } else { -secs / FALL }).clamp(0.0, 1.0);

        // Throbbing.
        let id = self.avatar.as_ref().map(|a| a.id.clone());
        if let Some((avatar, name)) = self.react.ours.clone() {
            if id.as_ref() != Some(&avatar) {
                self.react.ours = None;
            } else if !self.is_on(&name) {
                (self.react.ours, self.react.enough) = (None, true);
            } else if stop || self.react.close < CALM || !self.integ.settings.adult.sps.reacts.throb || self.react.parts.throb.as_ref() != Some(&name) {
                self.react_end(out);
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
        let Some((avatar, name)) = self.react.ours.take() else { return };
        if self.avatar.as_ref().is_some_and(|a| a.id == avatar) {
            self.own_set(out, &name, Value::Bool(false));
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
            (sps.enabled, sps.cock, sps.recover, sps.reacts.throb, sps.reacts.condom, sps.effect.on) = (true, true, false, true, true, true);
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
            self.e.cum_start(&mut out, true, false);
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
}
