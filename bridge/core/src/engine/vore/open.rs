//! The wearer said yes to a viewer who asks to be eaten: the seat for them in the wearer's own vore system goes
//! on. What was off goes off again when nobody comes, and a while after they are out. Never under someone.

use nyamote_protocol::bridge::{VoreKind, MAX_VORE};
use nyamote_protocol::value::Value;

use super::{at, Action, Engine, VoreAsk, LOAD_GRACE};
use crate::engine::OscOut;

/// They have this long to get in.
const WAIT_FOR: i64 = 300_000;
/// A switch goes off this long after the last one who needed it is out.
const SHUT_AFTER: i64 = 60_000;

/// Someone who may come in.
#[derive(Debug, Clone)]
pub(super) struct Wait {
    pub who: String,
    pub name: String,
    pub kind: VoreKind,
    /// The switches of their seat.
    opens: Vec<String>,
    until: i64,
}

/// A switch that we turned on.
#[derive(Debug, Clone)]
pub(super) struct Opened {
    avatar: String,
    name: String,
    kind: VoreKind,
    needed_at: i64,
}

impl Engine {
    fn vore_on(&self, name: &str) -> bool {
        self.avatar_value(name).is_some_and(|v| v.as_f32() > 0.5)
    }

    pub(super) fn vore_set(&mut self, out: &mut Vec<Action>, name: &str, on: bool) {
        let Some(a) = self.avatar.as_mut().filter(|a| a.params.contains_key(name)) else { return };
        let value = Value::Bool(on);
        a.values.insert(name.to_owned(), value);
        out.push(Action::Osc(OscOut::Param { name: name.to_owned(), value }));
    }

    /// Open a free seat for them. False when it is off, or this avatar has none.
    pub(super) fn vore_open(&mut self, out: &mut Vec<Action>, ask: &VoreAsk) -> bool {
        let (cfg, v) = (self.vore_cfg(), &self.vore);
        let Some(avatar) = self.avatar.as_ref().map(|a| a.id.clone()) else { return false };
        if !cfg.open_seat || !cfg.on(ask.kind) || self.safe_mode || self.safety != 0 || v.book.inside.len() + v.waits.len() >= MAX_VORE {
            return false;
        }
        let promised = |opens: &[String]| v.waits.iter().any(|w| w.opens == opens);
        let seat = v.seats.iter().find(|s| s.kind == Some(ask.kind) && !promised(&s.opens) && s.free(|n| self.avatar_value(n))).map(|s| s.opens.clone());
        let kobold = || {
            let sensor = v.sensors[at(VoreKind::Oral)].as_ref()?;
            (ask.kind == VoreKind::Oral && !v.kobold.is_empty() && !promised(&v.kobold) && !self.vore_on(sensor)).then(|| v.kobold.clone())
        };
        let Some(opens) = seat.or_else(kobold) else { return false };
        let now = v.now;
        for name in &opens {
            if !self.vore_on(name) {
                self.vore.opened.retain(|o| o.avatar != avatar || o.name != *name);
                self.vore.opened.push(Opened { avatar: avatar.clone(), name: name.clone(), kind: ask.kind, needed_at: now });
                self.vore_set(out, name, true);
            }
        }
        self.vore.waits.push(Wait { who: ask.who.clone(), name: ask.name.clone(), kind: ask.kind, opens, until: now + WAIT_FOR });
        true
    }

    /// Someone went in: whoever that seat was opened for, else whoever waits longest.
    pub(super) fn vore_came(&mut self, kind: VoreKind, seat: Option<&[String]>) -> Option<Wait> {
        let waits = &mut self.vore.waits;
        let i = waits.iter().position(|w| w.kind == kind && seat == Some(&w.opens)).or_else(|| waits.iter().position(|w| w.kind == kind))?;
        Some(waits.remove(i))
    }

    /// They don't come any more.
    pub(super) fn vore_no_show(&mut self, gone: impl Fn(&Wait) -> bool) {
        let v = &mut self.vore;
        let (left, waits) = std::mem::take(&mut v.waits).into_iter().partition(|w| gone(w));
        v.waits = waits;
        let left: Vec<Wait> = left;
        for o in &mut v.opened {
            if left.iter().any(|w| w.opens.contains(&o.name)) {
                o.needed_at = 0;
            }
        }
    }

    /// Turn off what nobody needs any more; `all`: now.
    pub(super) fn vore_shut(&mut self, out: &mut Vec<Action>, all: bool) {
        let now = self.vore.now;
        let cfg = self.vore_cfg().clone();
        self.vore_no_show(|w| all || now >= w.until || !cfg.open_seat || !cfg.on(w.kind));
        if self.vore.opened.is_empty() || self.vore.loaded_at.is_none_or(|t| now - t < LOAD_GRACE) {
            return;
        }
        let Some(avatar) = self.avatar.as_ref().map(|a| a.id.clone()) else { return };
        let mut opened = std::mem::take(&mut self.vore.opened);
        opened.retain_mut(|o| {
            if o.avatar != avatar {
                return true;
            }
            // The wearer turned it off.
            if !self.vore_on(&o.name) {
                return false;
            }
            let v = &self.vore;
            let mut seats = v.seats.iter().filter(|s| s.opens.contains(&o.name)).peekable();
            let sits = if seats.peek().is_some() {
                seats.any(|s| s.taken())
            } else {
                v.book.inside.iter().any(|p| p.kind == o.kind) || v.sensors[at(o.kind)].as_ref().is_some_and(|n| self.vore_on(n))
            };
            if sits || v.waits.iter().any(|w| w.opens.contains(&o.name)) {
                o.needed_at = now;
                return true;
            }
            if !all && now - o.needed_at < SHUT_AFTER {
                return true;
            }
            self.vore_set(out, &o.name, false);
            false
        });
        self.vore.opened = opened;
    }
}

#[cfg(test)]
mod tests {
    use nyamote_protocol::bridge::{BridgeMsg, ServerMsg, StopReason};
    use nyamote_protocol::value::ParamKind::{self, Bool, Int};

    use super::super::tests::{sent, Rig};
    use super::super::VoreCmd;
    use super::*;
    use crate::vore::VoreSettings;

    const NOT: [bool; 0] = [];
    const REV: &[(&str, ParamKind)] = &[
        ("Rev CV/Enable", Bool),
        ("Rev CV/A/Enable", Bool),
        ("Rev CV/A/Into Ball.L", Bool),
        ("Rev CV/A/Into Ball.R", Bool),
        ("Rev CV/B/Enable", Bool),
        ("Rev CV/B/Into Ball.L", Bool),
    ];
    const KOBOLD: &[(&str, ParamKind)] = &[("Carrier", Bool), ("Poseball", Bool), ("Prey", Bool), ("Squirm", Bool)];

    fn on(v: &mut VoreSettings) {
        (v.open_seat, v.oral.on, v.cock.on, v.breast.on, v.anal.on) = (true, true, true, true, true);
    }

    fn yes(r: &mut Rig, who: &str, kind: VoreKind) -> Vec<Action> {
        r.e.on_server(ServerMsg::VoreAsk { who: who.into(), name: who.into(), kind }, std::time::Instant::now());
        let out = r.e.vore_command(VoreCmd::Answer { who: who.into(), yes: true });
        assert!(out.contains(&Action::Server(BridgeMsg::VoreAnswer { who: who.into(), yes: true })), "{out:?}");
        out
    }

    fn set(r: &mut Rig, name: &str, on: bool) {
        r.e.on_param(name, Value::Bool(on));
        r.run(1);
    }

    fn is(out: &[Action], name: &str) -> Vec<bool> {
        sent(out, name).iter().map(|v| v.as_f32() > 0.5).collect()
    }

    fn who(r: &Rig) -> Vec<Option<&str>> {
        r.e.vore.book.inside.iter().map(|p| p.who.as_deref()).collect()
    }

    #[test]
    fn a_yes_opens_the_seat_and_they_count_once_they_are_in() {
        let mut r = Rig::on(REV, on);
        let out = yes(&mut r, "ann", VoreKind::Cock);
        assert_eq!((is(&out, "Rev CV/Enable"), is(&out, "Rev CV/A/Enable"), is(&out, "Rev CV/B/Enable")), (vec![true], vec![true], vec![]));
        r.run(2);
        assert_eq!((who(&r), r.e.vore.live.waits.len()), (vec![], 1), "not in yet");
        let out = yes(&mut r, "bo", VoreKind::Cock);
        assert_eq!((is(&out, "Rev CV/Enable"), is(&out, "Rev CV/B/Enable")), (vec![], vec![true]), "the next seat");
        set(&mut r, "Rev CV/B/Into Ball.L", true);
        assert_eq!(who(&r), [Some("bo")], "the one of that seat");
        set(&mut r, "Rev CV/A/Into Ball.R", true);
        assert_eq!(who(&r), [Some("bo"), Some("ann")]);
        // Nothing goes off under someone, however long it takes.
        let out = r.run(600);
        assert!(["Rev CV/Enable", "Rev CV/A/Enable", "Rev CV/B/Enable"].iter().all(|n| is(&out, n).is_empty()));
        set(&mut r, "Rev CV/B/Into Ball.L", false);
        assert_eq!(is(&r.run(50), "Rev CV/B/Enable"), NOT, "time to get up");
        let out = r.run(20);
        assert_eq!((is(&out, "Rev CV/B/Enable"), is(&out, "Rev CV/Enable")), (vec![false], vec![]), "ann is still in");
        set(&mut r, "Rev CV/A/Into Ball.R", false);
        let out = r.run(70);
        assert_eq!((is(&out, "Rev CV/A/Enable"), is(&out, "Rev CV/Enable")), (vec![false], vec![false]));
        assert_eq!(r.e.vore.book.total().eaten, 2);
    }

    #[test]
    fn nobody_comes_and_only_what_we_turned_on_goes_off() {
        let mut r = Rig::on(REV, on);
        set(&mut r, "Rev CV/Enable", true);
        yes(&mut r, "ann", VoreKind::Cock);
        assert_eq!(is(&r.run(295), "Rev CV/A/Enable"), NOT);
        let out = r.run(10);
        assert_eq!((is(&out, "Rev CV/A/Enable"), is(&out, "Rev CV/Enable")), (vec![false], vec![]));
        set(&mut r, "Rev CV/A/Into Ball.L", true);
        assert_eq!(who(&r), [None], "too late: someone");
        // The wearer closes it.
        let mut r = Rig::on(REV, on);
        yes(&mut r, "ann", VoreKind::Cock);
        r.e.vore_command(VoreCmd::Close { who: "bo".into() });
        assert_eq!(is(&r.run(1), "Rev CV/A/Enable"), NOT);
        assert_eq!(is(&r.e.vore_command(VoreCmd::Close { who: "ann".into() }), "Rev CV/A/Enable"), [false]);
        // And one that they turned off and on again themself stays.
        yes(&mut r, "cy", VoreKind::Cock);
        set(&mut r, "Rev CV/A/Enable", false);
        set(&mut r, "Rev CV/A/Enable", true);
        assert_eq!(is(&r.run(400), "Rev CV/A/Enable"), NOT);
    }

    #[test]
    fn stopping_closes_it_at_once_but_never_under_someone() {
        for stop in 0..4 {
            let mut r = Rig::on(REV, on);
            yes(&mut r, "ann", VoreKind::Cock);
            r.run(1);
            yes(&mut r, "bo", VoreKind::Cock);
            set(&mut r, "Rev CV/A/Into Ball.L", true);
            let mut out = match stop {
                0 => r.e.set_safe_mode(true),
                1 => r.e.set_safety(1, true),
                2 => r.e.set_sharing(false, StopReason::Wearer),
                _ => r.e.vore_end(),
            };
            out.extend(if stop < 3 { r.run(1) } else { vec![] });
            assert_eq!((is(&out, "Rev CV/B/Enable"), is(&out, "Rev CV/A/Enable"), is(&out, "Rev CV/Enable")), (vec![false], vec![], vec![]), "{stop}");
            assert!(r.e.vore.waits.is_empty());
        }
        // Vore goes off.
        let mut r = Rig::on(REV, on);
        yes(&mut r, "ann", VoreKind::Cock);
        let mut s = r.e.integrations().clone();
        s.adult.vore.enabled = false;
        r.e.set_integrations(s);
        assert_eq!(is(&r.run(1), "Rev CV/Enable"), [false]);
    }

    #[test]
    fn killer_kobolds_opens_too() {
        let mut r = Rig::on(KOBOLD, on);
        let out = yes(&mut r, "ann", VoreKind::Oral);
        assert_eq!((is(&out, "Carrier"), is(&out, "Poseball")), (vec![true], vec![true]));
        set(&mut r, "Prey", true);
        assert_eq!(who(&r), [Some("ann")]);
        assert_eq!(is(&r.run(400), "Carrier"), NOT);
        r.e.vore_command(VoreCmd::OutAll);
        assert_eq!(is(&r.run(100), "Carrier"), NOT, "they still sit there");
        set(&mut r, "Prey", false);
        assert_eq!(is(&r.run(61), "Carrier"), [false]);
    }

    #[test]
    fn without_a_seat_to_open_a_yes_counts_at_once() {
        // Switched off, no such system, a seat that would count as taken at once, and a sensor of their own.
        let breast: &[(&str, ParamKind)] = &[("BV_On", Bool), ("Vore", Bool), ("Chair2_On", Bool)];
        let av: &[(&str, ParamKind)] = &[("Colon/Toggle", Bool), ("Seat1/Location", Int), ("Seat2/Location", Int)];
        let cases: [(&[(&str, ParamKind)], VoreKind, &str, bool, &str); 5] = [
            (REV, VoreKind::Cock, "", false, ""),
            (REV, VoreKind::Oral, "", true, ""),
            (breast, VoreKind::Breast, "Vore", true, ""),
            (av, VoreKind::Anal, "", true, ""),
            (REV, VoreKind::Cock, "", true, "Rev CV/A/Into Ball.R"),
        ];
        for (params, kind, first, open, sensor) in cases {
            let mut r = Rig::on(params, |v| {
                on(v);
                v.open_seat = open;
                v.cock.sensor = sensor.into();
            });
            if !first.is_empty() {
                set(&mut r, first, true);
            }
            let out = yes(&mut r, "ann", kind);
            assert_eq!(who(&r), [Some("ann")], "{params:?} {kind:?}");
            assert!(!out.iter().any(|a| matches!(a, Action::Osc(_))));
        }
    }

    #[test]
    fn a_change_of_avatar_forgets_who_waits_and_closes_it_when_they_are_back() {
        let mut r = Rig::on(REV, on);
        yes(&mut r, "ann", VoreKind::Cock);
        let mut other = crate::engine::tests::desc_with(REV);
        let same = other.clone();
        other.id = Some("avtr_other".into());
        r.e.on_avatar(other);
        r.e.on_param("Rev CV/Enable", Value::Bool(true));
        assert_eq!(is(&r.run(90), "Rev CV/Enable"), NOT, "not ours there");
        assert!(r.e.vore.waits.is_empty());
        r.e.on_avatar(same);
        r.e.on_param("Rev CV/Enable", Value::Bool(true));
        assert_eq!(is(&r.run(90), "Rev CV/Enable"), [false]);
    }
}
