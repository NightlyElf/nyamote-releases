//! Parameters that the bridge moves for a while. The wearer's own value of each is remembered, by avatar, and
//! comes back when the bridge lets go.

use std::collections::{BTreeMap, VecDeque};

use nyamote_protocol::value::{ParamKind, Value};

use super::{Action, Avatar, OscOut};

/// What we sent this long ago at most may still come back as an echo.
const ECHO: i64 = 2_000;

#[derive(Debug, Default)]
pub(super) struct Hold {
    own: BTreeMap<(String, String), Value>,
    sent: VecDeque<(i64, String, f32)>,
}

impl Hold {
    pub fn has(&self, a: &Avatar, name: &str) -> bool {
        self.own.contains_key(&(a.id.clone(), name.to_owned()))
    }

    /// `to` gets the wearer's own value. Floats go in steps of a hundredth.
    pub fn set(&mut self, a: &mut Avatar, out: &mut Vec<Action>, name: &str, to: impl Fn(f32) -> f32, now: i64) {
        let Some(kind) = a.params.get(name).map(|p| p.kind) else { return };
        // Without knowing the wearer's own value it could never come back.
        let Some(is) = a.values.get(name).copied() else { return };
        let own = *self.own.entry((a.id.clone(), name.to_owned())).or_insert(is.coerce(kind).sanitized());
        let v = to(own.as_f32());
        let value = match kind {
            ParamKind::Bool => Value::Bool(v > 0.5),
            ParamKind::Int => Value::Int(v.round() as i32),
            ParamKind::Float => Value::Float((v.clamp(-1.0, 1.0) * 100.0).round() / 100.0),
        };
        if (value.as_f32() - is.as_f32()).abs() < 0.005 {
            return;
        }
        a.values.insert(name.to_owned(), value);
        self.sent.retain(|s| now - s.0 < ECHO);
        self.sent.push_back((now, name.to_owned(), value.as_f32()));
        out.push(Action::Osc(OscOut::Param { name: name.to_owned(), value }));
    }

    /// A value from elsewhere of something held. True when it is a new choice, and not an echo of ours.
    pub fn told(&mut self, a: &Avatar, name: &str, value: Value) -> bool {
        if self.sent.iter().any(|(_, n, s)| n == name && (s - value.as_f32()).abs() < 0.02) {
            return false;
        }
        self.choose(a, name, value);
        true
    }

    /// What comes back later.
    pub fn choose(&mut self, a: &Avatar, name: &str, value: Value) {
        let Some(kind) = a.params.get(name).map(|p| p.kind) else { return };
        // Anything can arrive over OSC, and this is written back later.
        self.own.insert((a.id.clone(), name.to_owned()), value.coerce(kind).sanitized());
    }

    /// Let go of the ones on this avatar that `which` picks, and give what each is again.
    pub fn back(&mut self, a: &mut Avatar, out: &mut Vec<Action>, which: impl Fn(&str) -> bool) -> Vec<(String, Value)> {
        let names: Vec<String> = self.own.keys().filter(|(id, n)| *id == a.id && which(n)).map(|(_, n)| n.clone()).collect();
        let mut all = Vec::new();
        for name in names {
            let Some(value) = self.own.remove(&(a.id.clone(), name.clone())).filter(|_| a.params.contains_key(&name)) else { continue };
            if a.values.insert(name.clone(), value) != Some(value) {
                out.push(Action::Osc(OscOut::Param { name: name.clone(), value }));
            }
            all.push((name, value));
        }
        all
    }

    /// The wearer's own value of one that is held.
    pub fn owned(&self, a: &Avatar, name: &str) -> Option<Value> {
        self.own.get(&(a.id.clone(), name.to_owned())).copied()
    }
}
