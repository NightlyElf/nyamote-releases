//! Effects on the avatar that follow the body: musk, blush, marks and the like. Which toggles and sliders each has,
//! and moving them. The wearer's own choice is the least, and comes back when it ends.

use std::collections::{BTreeMap, BTreeSet};

use nyamote_protocol::prefabs::words;
use nyamote_protocol::rules::is_reserved;
use nyamote_protocol::value::{ParamInfo, ParamKind, Value};

use super::cum::plain;
use super::hold::{Holds, Who};
use super::{Action, Avatar};
use crate::kinky::Words;

/// Between two values sent.
const EVERY: i64 = 500;
/// A toggle goes on from here, and off below the other.
pub(super) const ON: f64 = 0.15;
pub(super) const OFF: f64 = 0.05;

/// What belongs to an effect but isn't the effect: where it is dropped, its looks and sounds. `muskiness` is two
/// toggles with one name.
const NOT: &[&str] = &[
    "drop", "drops", "dropped", "world", "guide", "scale", "size", "hue", "color", "colour", "sound", "sounds", "sfx", "audio", "anim", "animation", "voice", "muskiness", "auto",
    "off", "speed",
];
const STRENGTH: &[&str] = &["intensity", "brightness", "strength", "amount", "opacity", "density", "level"];

/// What there is for one thing.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Found {
    pub toggles: Vec<String>,
    pub sliders: Vec<String>,
}

impl Found {
    pub fn none(&self) -> bool {
        self.toggles.is_empty() && self.sliders.is_empty()
    }

    pub fn add(&mut self, name: &str, kind: ParamKind) {
        let list = if kind == ParamKind::Float { &mut self.sliders } else { &mut self.toggles };
        list.push(name.to_owned());
    }

    /// Without VRCFury's numbers, for the window.
    pub fn names(&self) -> Vec<String> {
        self.toggles.iter().chain(&self.sliders).map(|n| plain(n).to_owned()).collect()
    }

    /// Everything that has the look by its name.
    pub fn by_name<'a>(w: &Words, params: impl Iterator<Item = &'a ParamInfo>) -> Self {
        let mut all: Vec<&ParamInfo> = params.filter(|p| Named::of(p, w.any).is_some_and(|n| !has(&n.all, w.not)) && !(w.toggles && p.kind == ParamKind::Float) && !w.not.iter().any(|x| !x.is_ascii() && p.name.contains(x))).collect();
        all.sort_by(|a, b| a.name.cmp(&b.name));
        let mut f = Self::default();
        for p in all {
            if !w.one || f.toggles.is_empty() || p.kind == ParamKind::Float && f.sliders.is_empty() {
                f.add(&p.name, p.kind);
            }
        }
        f
    }

    /// The wearer's own pick. `ours`: what our package calls it. Nothing else that Nyamote keeps for itself.
    pub fn pick(a: &Avatar, want: &str, ours: &str) -> Self {
        let mut f = Self::default();
        let p = a.params.get(want).or_else(|| a.params.values().find(|p| plain(&p.name) == plain(want)));
        if let Some(p) = p.filter(|p| p.kind != ParamKind::Int && p.access.writable() && (!is_reserved(&p.name) || p.name.starts_with(ours))) {
            f.add(&p.name, p.kind);
        }
        f
    }
}

/// The words of a name, and those of its last part.
pub(super) struct Named {
    pub all: Vec<String>,
    pub last: Vec<String>,
}

impl Named {
    /// `None`: it isn't an effect with one of these words, or is only a part of one. Two words that follow each other
    /// count as one too, and a Japanese one counts anywhere.
    pub fn of(p: &ParamInfo, any: &[&str]) -> Option<Self> {
        if !p.access.writable() || is_reserved(&p.name) || p.kind == ParamKind::Int {
            return None;
        }
        let name = plain(&p.name);
        let n = Self { all: words(name), last: words(name.rsplit('/').next().unwrap_or(name)) };
        let pairs = |w: &[String]| w.windows(2).map(|w| w.concat()).collect::<Vec<_>>();
        let only = n.last.iter().all(|w| any.contains(&w.as_str())) || n.last.len() == 2 && has(&pairs(&n.last), any);
        let number = p.kind == ParamKind::Float && !has(&n.last, STRENGTH) && !only;
        let is = has(&n.all, any) || has(&pairs(&n.all), any) || any.iter().any(|x| !x.is_ascii() && name.contains(x));
        // The drops of wax are what is wanted.
        let part = |i: usize| i > 0 && any.contains(&n.all[i - 1..=i].concat().as_str());
        let other = n.all.iter().enumerate().any(|(i, w)| NOT.contains(&w.as_str()) && !part(i));
        (is && !other && !number).then_some(n)
    }
}

pub(super) fn has(words: &[String], any: &[&str]) -> bool {
    words.iter().any(|w| any.contains(&w.as_str()))
}

/// Moves them.
#[derive(Debug, Default)]
pub(super) struct Shine {
    /// The toggles we switched on. Only once each time: the wearer may switch one off again.
    pub lit: BTreeSet<String>,
    /// These get just this value, for as long as they are in here.
    pub exact: BTreeMap<String, f32>,
    sent_at: i64,
}

impl Shine {
    /// Forget what isn't there any more.
    pub fn keep<'a>(&mut self, found: impl Iterator<Item = &'a Found>) {
        let still: BTreeSet<&String> = found.flat_map(|f| &f.toggles).collect();
        self.lit.retain(|n| still.contains(n));
    }

    /// Each with its level, 0 to 1, and the most for a slider. What changed is returned.
    #[allow(clippy::too_many_arguments)]
    pub fn show<'a>(&mut self, who: Who, holds: &mut Holds, a: &mut Avatar, out: &mut Vec<Action>, all: impl Iterator<Item = (&'a Found, f64)>, most: f64, now: i64) -> Vec<(String, Value)> {
        // One may be for several: the strongest of them counts.
        let mut toggles: BTreeMap<&String, f64> = BTreeMap::new();
        let mut sliders: BTreeMap<&String, (f64, bool)> = BTreeMap::new();
        for (f, level) in all {
            let mut runs = f.toggles.is_empty() && level >= OFF;
            let mut theirs = f.toggles.is_empty();
            for n in &f.toggles {
                let is = toggles.entry(n).or_default();
                *is = is.max(level);
                runs |= level >= if self.lit.contains(n) { OFF } else { ON };
                theirs |= holds.owned(a, n).or_else(|| a.values.get(n).copied()).is_some_and(|v| v.as_f32() > 0.5);
            }
            for n in f.sliders.iter().filter(|_| runs) {
                let is = sliders.entry(n).or_default();
                *is = (is.0.max(level * most), is.1 || theirs);
            }
        }
        let mut lights = Vec::new();
        for (n, level) in toggles {
            if level < OFF {
                self.lit.remove(n);
            } else if level >= ON && a.values.contains_key(n) && self.lit.insert(n.clone()) {
                lights.push(n.clone());
            }
        }
        let mut told = holds.back(who, a, out, |n| !self.lit.contains(n) && !self.exact.contains_key(n) && !sliders.contains_key(&n.to_owned()));
        if !(0..EVERY).contains(&(now - self.sent_at)) || !lights.is_empty() {
            self.sent_at = now;
            for (n, (level, theirs)) in sliders {
                holds.set(who, a, out, n, |own| if theirs { own.max(level as f32) } else { level as f32 }, now);
            }
        }
        for (n, v) in &self.exact {
            if holds.lost(who, a, n) {
                continue;
            }
            let was = a.values.get(n).copied();
            holds.set(who, a, out, n, |_| *v, now);
            told.extend(a.values.get(n).filter(|v| was != Some(**v)).map(|v| (n.clone(), *v)));
        }
        for n in lights {
            holds.set(who, a, out, &n, |_| 1.0, now);
            told.extend(a.values.get(&n).map(|v: &Value| (n.clone(), *v)));
        }
        told
    }
}
