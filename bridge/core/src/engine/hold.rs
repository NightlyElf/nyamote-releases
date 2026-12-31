//! Parameters that the bridge moves for a while. All of its systems hold them here together, so there is one
//! memory of the wearer's own value of each, by avatar, and it comes back when the last one lets go. When two
//! want the same one, the higher in [`Who`] has it, and the other waits below and goes on afterwards.

use std::collections::{BTreeMap, VecDeque};

use nyamote_protocol::value::{ParamKind, Value};

use super::{Action, Avatar, OscOut};

/// What we sent this long ago at most may still come back as an echo.
const ECHO: i64 = 2_000;

/// Who can hold one, the lowest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Who {
    Sweat,
    Musk,
    /// Kinks that follow the body: a blush, a red butt, marks.
    Kinky,
    Robot,
    React,
    Milk,
    Stage,
    /// Kinks for a while: a command, a word, a drip.
    Kink,
    Stream,
    Bond,
    Rehearsal,
}

impl Who {
    /// Picked by someone on purpose. What only follows the body doesn't write over it.
    fn firm(self) -> bool {
        self >= Who::Stage
    }
}

#[derive(Debug)]
struct Held {
    own: Value,
    /// Everyone who holds it, the highest last, and the value they want. `None`: the wearer changed it since.
    by: Vec<(Who, Option<Value>)>,
}

impl Held {
    fn shown(&self) -> Value {
        self.by.iter().rev().find_map(|b| b.1).unwrap_or(self.own)
    }
}

/// VRChat may tell a number as another kind.
fn same(a: Value, b: Value) -> bool {
    (a.as_f32() - b.as_f32()).abs() < 0.02
}

#[derive(Debug, Default)]
pub(super) struct Holds {
    /// By avatar and name.
    all: BTreeMap<String, BTreeMap<String, Held>>,
    sent: VecDeque<(i64, String, f32)>,
}

impl Holds {
    fn get(&self, a: &Avatar, name: &str) -> Option<&Held> {
        self.all.get(&a.id)?.get(name)
    }

    /// Who has it now.
    pub fn top(&self, a: &Avatar, name: &str) -> Option<Who> {
        self.get(a, name)?.by.last().map(|b| b.0)
    }

    /// Held on purpose: whatever else writes to it goes to [`Holds::choose`].
    pub fn firm(&self, a: &Avatar, name: &str) -> bool {
        self.top(a, name).is_some_and(Who::firm)
    }

    /// `to` gets the wearer's own value. Floats go in steps of a hundredth.
    #[allow(clippy::too_many_arguments)]
    pub fn set(&mut self, who: Who, a: &mut Avatar, out: &mut Vec<Action>, name: &str, to: impl Fn(f32) -> f32, now: i64) {
        let Some(kind) = a.params.get(name).map(|p| p.kind) else { return };
        // Without knowing the wearer's own value it could never come back.
        let Some(is) = a.values.get(name).copied() else { return };
        let here = self.all.entry(a.id.clone()).or_default();
        let h = here.entry(name.to_owned()).or_insert_with(|| Held { own: is.coerce(kind).sanitized(), by: Vec::new() });
        let v = to(h.own.as_f32());
        let value = match kind {
            ParamKind::Bool => Value::Bool(v > 0.5),
            ParamKind::Int => Value::Int(v.round().clamp(0.0, 255.0) as i32),
            ParamKind::Float => Value::Float((v.clamp(-1.0, 1.0) * 100.0).round() / 100.0),
        };
        match h.by.binary_search_by_key(&who, |b| b.0) {
            Ok(i) => h.by[i].1 = Some(value),
            Err(i) => h.by.insert(i, (who, Some(value))),
        }
        if h.by.last().is_some_and(|b| b.0 != who) || (value.as_f32() - is.as_f32()).abs() < 0.005 {
            return;
        }
        self.sent.retain(|s| now - s.0 < ECHO);
        self.sent.push_back((now, name.to_owned(), value.as_f32()));
        a.values.insert(name.to_owned(), value);
        out.push(Action::Osc(OscOut::Param { name: name.to_owned(), value }));
    }

    /// A value from elsewhere of something held. True when it is a new choice, and not an echo of ours.
    pub fn told(&mut self, a: &Avatar, name: &str, value: Value) -> bool {
        let Some(h) = self.get(a, name) else { return false };
        let ours = h.by.last().and_then(|b| b.1).map(|v| v.as_f32());
        let near = |s: f32| (s - value.as_f32()).abs() < 0.02;
        if ours.is_some_and(near) || self.sent.iter().any(|(_, n, s)| n == name && near(*s)) {
            return false;
        }
        self.taken(a, name, value);
        true
    }

    /// A new choice, whoever holds it: they keep off it until they want something new.
    pub fn taken(&mut self, a: &Avatar, name: &str, value: Value) {
        self.choose(a, name, value);
        if let Some(h) = self.all.get_mut(&a.id).and_then(|l| l.get_mut(name)) {
            h.by.iter_mut().for_each(|b| b.1 = None);
        }
    }

    /// What comes back later.
    pub fn choose(&mut self, a: &Avatar, name: &str, value: Value) {
        let Some(kind) = a.params.get(name).map(|p| p.kind) else { return };
        if let Some(h) = self.all.get_mut(&a.id).and_then(|l| l.get_mut(name)) {
            // Anything can arrive over OSC, and this is written back later.
            h.own = value.coerce(kind).sanitized();
        }
    }

    /// `who` lets go of the ones on this avatar that `which` picks. Each becomes what the next one wants, or the
    /// wearer's own again. What changed is returned.
    pub fn back(&mut self, who: Who, a: &mut Avatar, out: &mut Vec<Action>, which: impl Fn(&str) -> bool) -> Vec<(String, Value)> {
        let mut all = Vec::new();
        let Some(here) = self.all.get_mut(&a.id) else { return all };
        here.retain(|name, h| {
            let Some(i) = h.by.iter().position(|b| b.0 == who).filter(|_| which(name)) else { return true };
            h.by.remove(i);
            // Another has it, above this one.
            if i < h.by.len() {
                return true;
            }
            if a.params.contains_key(name) {
                let value = h.shown();
                if a.values.insert(name.clone(), value) != Some(value) {
                    out.push(Action::Osc(OscOut::Param { name: name.clone(), value }));
                }
                all.push((name.clone(), value));
            }
            !h.by.is_empty()
        });
        if here.is_empty() {
            self.all.remove(&a.id);
        }
        all
    }

    /// The avatar loaded again, so it may have forgotten what we told it. Those who still want it say so again.
    pub fn loaded(&mut self, a: &Avatar) {
        for (name, h) in self.all.get_mut(&a.id).into_iter().flatten() {
            if a.values.get(name).is_none_or(|v| !same(*v, h.shown())) {
                h.by.iter_mut().for_each(|b| b.1 = None);
            }
        }
    }

    /// The wearer's own value of one that is held.
    pub fn owned(&self, a: &Avatar, name: &str) -> Option<Value> {
        self.get(a, name).map(|h| h.own)
    }

    /// The wearer took it over from this one.
    pub fn lost(&self, who: Who, a: &Avatar, name: &str) -> bool {
        self.get(a, name).is_some_and(|h| h.by.iter().any(|b| b.0 == who && b.1.is_none()))
    }

    /// What was picked is what the avatar was told, unless the wearer changed it since.
    #[cfg(test)]
    pub fn check(&self, a: &Avatar) {
        for (name, h) in self.all.get(&a.id).into_iter().flatten() {
            assert!(!h.by.is_empty() && h.by.windows(2).all(|w| w[0].0 < w[1].0), "{name}: {h:?}");
            if let Some((who, Some(v))) = h.by.last().filter(|b| b.0.firm()) {
                assert!(a.values.get(name).is_none_or(|is| same(*is, *v)), "{name} of {who:?} is {:?}, not {v:?}", a.values.get(name));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{desc_with, ready};
    use super::*;
    use crate::engine::kink::tests::Rig;
    use crate::engine::Engine;

    const ALL: [Who; 11] = [Who::Sweat, Who::Musk, Who::Kinky, Who::Robot, Who::React, Who::Milk, Who::Stage, Who::Kink, Who::Stream, Who::Bond, Who::Rehearsal];

    fn worn() -> Engine {
        let mut e = ready();
        e.on_avatar(desc_with(&[("Glow", ParamKind::Float)]));
        e.on_param("Glow", Value::Float(0.3));
        e
    }

    /// Two at once in every order: the higher one shows, and at the end it is the wearer's again.
    #[test]
    fn any_two_on_one_control_give_it_back() {
        for a in ALL {
            for b in ALL.into_iter().filter(|b| *b != a) {
                for (first, theirs) in [(a, false), (b, false), (a, true), (b, true)] {
                    let (mut h, mut e) = (Holds::default(), worn());
                    let av = e.avatar.as_mut().unwrap();
                    let is = |av: &Avatar| (av.values["Glow"].as_f32() * 10.0).round() as i32;
                    let want = |w: Who| if w == a { 0.7 } else { 0.9 };
                    let mut out = Vec::new();
                    h.set(a, av, &mut out, "Glow", |own| { assert_eq!(own, 0.3); want(a) }, 0);
                    h.set(b, av, &mut out, "Glow", |own| { assert_eq!(own, 0.3); want(b) }, 50);
                    assert_eq!(is(av), (want(a.max(b)) * 10.0) as i32, "{a:?} {b:?}");
                    assert_eq!(h.top(av, "Glow"), Some(a.max(b)));
                    let mut own = 3;
                    if theirs {
                        assert!(!h.told(av, "Glow", Value::Float(want(a.max(b)))), "an echo");
                        assert!(h.told(av, "Glow", Value::Float(0.1)));
                        av.values.insert("Glow".into(), Value::Float(0.1));
                        own = 1;
                    }
                    let last = if first == a { b } else { a };
                    h.back(first, av, &mut out, |_| true);
                    assert_eq!(is(av), if theirs { own } else { (want(last) * 10.0) as i32 }, "{first:?} first, {last:?} goes on");
                    h.back(last, av, &mut out, |_| true);
                    assert_eq!(is(av), own, "{a:?} {b:?}, {first:?} first");
                    assert!(h.all.is_empty());
                }
            }
        }
    }

    /// A size stage and bondage on the same toggle, whichever ends first.
    #[test]
    fn a_stage_and_a_bond_leave_nothing_behind() {
        for bond_ends_first in [true, false] {
            let mut r = Rig::new(|k| k.bonds.on = true);
            r.e.on_param("Cuffs", Value::Bool(false));
            r.run(1);
            let mut out = Vec::new();
            let a = r.e.avatar.as_mut().unwrap();
            r.e.holds.set(Who::Stage, a, &mut out, "Cuffs", |_| 1.0, 0);
            r.e.bind_it(3);
            r.run(1);
            assert!(r.e.in_use("Cuffs") && r.val("Cuffs") == 1.0);
            for bond in [bond_ends_first, !bond_ends_first] {
                assert_eq!(r.val("Cuffs"), 1.0);
                if bond {
                    r.e.unbind_it();
                } else {
                    let a = r.e.avatar.as_mut().unwrap();
                    r.e.holds.back(Who::Stage, a, &mut out, |_| true);
                }
                r.run(1);
            }
            assert_eq!(r.val("Cuffs"), 0.0);
            assert!(!r.e.in_use("Cuffs"));
        }
    }

    #[test]
    fn what_is_written_meanwhile_waits() {
        let mut e = worn();
        let a = e.avatar.as_mut().unwrap();
        e.holds.set(Who::Stage, a, &mut Vec::new(), "Glow", |_| 1.0, 0);
        let mut out = Vec::new();
        e.own_set(&mut out, "Glow", Value::Float(0.5));
        assert!(out.is_empty());
        let a = e.avatar.as_mut().unwrap();
        e.holds.back(Who::Stage, a, &mut out, |_| true);
        assert_eq!(e.avatar_value("Glow"), Some(Value::Float(0.5)));
    }
}
