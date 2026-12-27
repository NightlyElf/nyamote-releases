//! Vore systems made by others that say with a menu switch, a seat's place or a contact that someone is inside.
//! Only the names of their parameters are here. Each seat holds one person: in when it is taken, out when it is
//! free again.

use nyamote_protocol::bridge::VoreKind;
use nyamote_protocol::value::{ParamKind, Value};

use super::plain;

/// Free for this long before someone is out: moving from one side to the other lets go for a moment.
const FREE_FOR: i64 = 3_000;

struct Place {
    /// All of these have to be on.
    all: &'static [&'static str],
    /// And one of these, if there are any.
    any: &'static [&'static str],
    /// And this number has to be one of these.
    at: Option<(&'static str, &'static [i32])>,
    /// And this contact has to feel someone, when the avatar tells it.
    felt: Option<&'static str>,
    /// The switches of the seat, for someone to get in at all.
    opens: &'static [&'static str],
}

const PLACE: Place = Place { all: &[], any: &[], at: None, felt: None, opens: &[] };

struct System {
    name: &'static str,
    kind: VoreKind,
    /// An avatar with all of these has it.
    marks: &'static [&'static str],
    places: &'static [Place],
    /// Sliders that shake when someone in it struggles, and go back to where they were.
    shakes: &'static [&'static str],
}

/// Inside, and inside facing the other seat.
const INSIDE: &[i32] = &[5, 6];

const SYSTEMS: &[System] = &[
    System {
        name: "Rev's CV System",
        kind: VoreKind::Cock,
        marks: &["Rev CV/Enable", "Rev CV/A/Into Ball.L"],
        places: &[
            Place { any: &["Rev CV/A/Into Ball.L", "Rev CV/A/Into Ball.R"], opens: &["Rev CV/Enable", "Rev CV/A/Enable"], ..PLACE },
            Place { any: &["Rev CV/B/Into Ball.L", "Rev CV/B/Into Ball.R"], opens: &["Rev CV/Enable", "Rev CV/B/Enable"], ..PLACE },
            Place { any: &["Rev CV/C/Into Ball.L", "Rev CV/C/Into Ball.R"], opens: &["Rev CV/Enable", "Rev CV/C/Enable"], ..PLACE },
            Place { any: &["Rev CV/D/Into Ball.L", "Rev CV/D/Into Ball.R"], opens: &["Rev CV/Enable", "Rev CV/D/Enable"], ..PLACE },
        ],
        shakes: &["Rev CV/Height/L.Height", "Rev CV/Height/R.Height"],
    },
    System {
        name: "Breast Vore System",
        kind: VoreKind::Breast,
        marks: &["BV_On", "Vore", "Chair2_On"],
        places: &[
            Place { all: &["BV_On", "Vore"], felt: Some("L_BreastPreyDetected"), opens: &["BV_On"], ..PLACE },
            Place { all: &["BV_On", "Vore", "Chair2_On"], felt: Some("R_BreastPreyDetected"), opens: &["BV_On", "Chair2_On"], ..PLACE },
        ],
        shakes: &[],
    },
    System {
        name: "Phirae's AV System",
        kind: VoreKind::Anal,
        marks: &["Colon/Toggle", "Seat1/Location"],
        places: &[
            Place { at: Some(("Seat1/Location", INSIDE)), opens: &["Colon/Toggle", "Seat1/Toggle"], ..PLACE },
            Place { at: Some(("Seat2/Location", INSIDE)), opens: &["Colon/Toggle", "Seat2/Toggle"], ..PLACE },
        ],
        shakes: &[],
    },
];

/// A place for one person, with the names as this avatar has them.
#[derive(Debug, Default, Clone)]
pub(super) struct Seat {
    pub kind: Option<VoreKind>,
    pub system: &'static str,
    pub shakes: Vec<String>,
    /// Empty when we can't open it.
    pub opens: Vec<String>,
    all: Vec<String>,
    any: Vec<String>,
    at: Option<(String, &'static [i32])>,
    /// `None`: not looked at since the avatar loaded.
    taken: Option<bool>,
    free_at: Option<i64>,
    /// Who is in it, in the book.
    pub who: Option<u32>,
}

#[derive(Debug, PartialEq)]
pub(super) enum Change {
    In,
    Out,
}

impl Seat {
    fn same(&self, o: &Self) -> bool {
        (self.kind, &self.all, &self.any, &self.at) == (o.kind, &o.all, &o.any, &o.at)
    }

    /// What was going on in it before the settings changed.
    pub fn go_on(&mut self, before: &[Seat]) {
        if let Some(b) = before.iter().find(|b| b.same(self)) {
            (self.taken, self.free_at, self.who) = (b.taken, b.free_at, b.who);
        }
    }

    fn full(&self, value: impl Fn(&str) -> Option<Value>) -> bool {
        let on = |n: &String| value(n).is_some_and(|v| v.as_f32() > 0.5);
        self.all.iter().all(on)
            && (self.any.is_empty() || self.any.iter().any(on))
            && self.at.as_ref().is_none_or(|(n, are)| value(n).is_some_and(|v| are.contains(&(v.as_f32().round() as i32))))
    }

    /// Someone can be let in: it is empty, and stays so when its switches go on.
    pub fn free(&self, value: impl Fn(&str) -> Option<Value>) -> bool {
        let open = |n: &str| if self.opens.iter().any(|o| o == n) { Some(Value::Bool(true)) } else { value(n) };
        !self.opens.is_empty() && !self.taken() && !self.full(open)
    }

    /// Someone is in it, or may be.
    pub fn taken(&self) -> bool {
        self.taken != Some(false)
    }

    pub fn look(&mut self, value: impl Fn(&str) -> Option<Value>, now: i64) -> Option<Change> {
        let taken = self.full(value);
        let Some(was) = self.taken else {
            // On since before: nobody went in now.
            self.taken = Some(taken);
            return None;
        };
        if taken {
            self.free_at = None;
            self.taken = Some(true);
            return (!was).then_some(Change::In);
        }
        if !was || now - *self.free_at.get_or_insert(now) < FREE_FOR {
            return None;
        }
        (self.taken, self.free_at) = (Some(false), None);
        Some(Change::Out)
    }
}

/// VRChat and VRCFury write some signs in a name in their own way.
fn even(name: &str) -> String {
    plain(name).chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect()
}

/// The systems for one kind on an avatar.
pub(in crate::engine) fn names<'a>(kind: VoreKind, params: impl Iterator<Item = (&'a str, ParamKind)>) -> Vec<&'static str> {
    let all: Vec<(String, ParamKind)> = params.map(|(n, k)| (even(n), k)).collect();
    let has = |m: &&str| all.iter().any(|(n, k)| *n == even(m) && *k != ParamKind::Float);
    SYSTEMS.iter().filter(|s| s.kind == kind && s.marks.iter().all(has)).map(|s| s.name).collect()
}

/// The seats of the systems on an avatar.
pub(super) fn seats<'a>(params: impl Iterator<Item = (&'a str, ParamKind)>) -> Vec<Seat> {
    let params: Vec<(String, &str, ParamKind)> = params.map(|(n, k)| (even(n), n, k)).collect();
    let find = |name: &str, int: bool| {
        let name = even(name);
        params.iter().find(|p| p.0 == name && (p.2 == ParamKind::Int) == int && p.2 != ParamKind::Float).map(|p| p.1.to_owned())
    };
    let slider = |name: &&str| params.iter().find(|p| p.0 == even(name) && p.2 == ParamKind::Float).map(|p| p.1.to_owned());
    let mut seats = Vec::new();
    for s in SYSTEMS.iter().filter(|s| s.marks.iter().all(|m| find(m, false).or_else(|| find(m, true)).is_some())) {
        let shakes: Vec<String> = s.shakes.iter().filter_map(slider).collect();
        for p in s.places {
            let mut all: Vec<String> = p.all.iter().filter_map(|n| find(n, false)).collect();
            let any: Vec<String> = p.any.iter().filter_map(|n| find(n, false)).collect();
            let at = p.at.and_then(|(n, are)| Some((find(n, true)?, are)));
            // Someone who left out a seat.
            if all.len() < p.all.len() || any.is_empty() != p.any.is_empty() || at.is_none() != p.at.is_none() {
                continue;
            }
            all.extend(p.felt.and_then(|n| find(n, false)));
            let opens: Vec<String> = p.opens.iter().map_while(|n| find(n, false)).collect();
            let opens = if opens.len() == p.opens.len() { opens } else { Vec::new() };
            seats.push(Seat { kind: Some(s.kind), system: s.name, shakes: shakes.clone(), opens, all, any, at, ..Seat::default() });
        }
    }
    seats
}

#[cfg(test)]
mod tests {
    use super::super::tests::{sent, Rig};
    use super::*;
    use crate::vore::{End, VoreSettings};
    use ParamKind::{Bool, Float, Int};

    const REV: &[(&str, ParamKind)] = &[
        ("VF3_Rev_CV/Enable", Bool),
        ("VF4_Rev CV/A/Into Ball.L", Bool),
        ("VF5_Rev CV/A/Into Ball.R", Bool),
        ("VF6_Rev_CV/B/Into_Ball_L", Bool),
        ("VF9_Rev CV/Cum Level.L", Float),
        ("VF7_Rev CV/Height/L.Height", Float),
    ];
    const BREAST: &[(&str, ParamKind)] =
        &[("BV_On", Bool), ("Vore", Bool), ("Chair2_On", Bool), ("Chair_Debug", Bool), ("Breast_Expansion", Float), ("L_BreastPreyDetected", Bool), ("R_BreastPreyDetected", Bool)];
    const AV: &[(&str, ParamKind)] = &[("Colon/Toggle", Bool), ("Colon/Size", Float), ("Seat1/Toggle", Bool), ("Seat1/Location", Int), ("Seat2/Location", Int)];

    fn all_on(v: &mut VoreSettings) {
        (v.oral.on, v.cock.on, v.breast.on, v.anal.on) = (true, true, true, true);
    }

    fn set(r: &mut Rig, name: &str, on: bool) {
        r.e.on_param(name, Value::Bool(on));
        r.run(1);
    }

    fn inside(r: &Rig) -> Vec<VoreKind> {
        r.e.vore.book.inside.iter().map(|p| p.kind).collect()
    }

    #[test]
    fn revs_goes_by_the_menu_and_one_can_change_sides() {
        let mut r = Rig::on(REV, all_on);
        assert_eq!(r.e.vore.live.found.kinds[1], ["Rev's CV System"]);
        set(&mut r, "VF3_Rev_CV/Enable", true);
        assert_eq!(inside(&r), [], "only switched on");
        set(&mut r, "VF4_Rev CV/A/Into Ball.L", true);
        set(&mut r, "VF6_Rev_CV/B/Into_Ball_L", true);
        assert_eq!(inside(&r), [VoreKind::Cock; 2]);
        set(&mut r, "VF4_Rev CV/A/Into Ball.L", false);
        set(&mut r, "VF5_Rev CV/A/Into Ball.R", true);
        r.run(5);
        assert_eq!(inside(&r).len(), 2, "the same one, on the other side");
        assert_eq!(r.e.vore.book.total().eaten, 2);
        // Changing a setting forgets nobody.
        let first = r.e.vore.book.inside[0].id;
        let mut s = r.e.integrations().clone();
        s.adult.vore.full_at = 5;
        r.e.set_integrations(s);
        set(&mut r, "VF5_Rev CV/A/Into Ball.R", false);
        r.run(4);
        assert_eq!(inside(&r).len(), 1);
        assert_ne!(r.e.vore.book.inside[0].id, first, "whoever sat there is out, not the last one");
        assert_eq!(r.e.vore.book.past[0].end, End::Out);
    }

    #[test]
    fn a_struggle_shakes_revs_and_puts_it_back() {
        const HEIGHT: &str = "VF7_Rev CV/Height/L.Height";
        let mut r = Rig::on(REV, all_on);
        r.e.on_param(HEIGHT, Value::Float(0.3));
        let shaken = |r: &mut Rig| -> Vec<f32> {
            r.e.vore_command(super::super::VoreCmd::Struggle);
            sent(&r.run(4), HEIGHT).iter().map(|v| v.as_f32()).collect()
        };
        r.e.vore_command(super::super::VoreCmd::Eat { kind: VoreKind::Oral, name: String::new() });
        assert!(shaken(&mut r).is_empty(), "someone in the belly");
        r.e.vore_command(super::super::VoreCmd::OutAll);
        set(&mut r, "VF4_Rev CV/A/Into Ball.L", true);
        assert!(sent(&r.run(30), HEIGHT).is_empty(), "nothing without a struggle");
        let moves = shaken(&mut r);
        assert!(moves.iter().any(|x| *x > 0.4) && moves.iter().any(|x| *x < 0.25), "{moves:?}");
        assert!(moves.iter().all(|x| (0.0..=1.0).contains(x)));
        assert_eq!(moves.last(), Some(&0.3), "where it was");
    }

    #[test]
    fn the_breast_system_needs_someone_there_and_its_switch() {
        let mut r = Rig::on(BREAST, all_on);
        assert_eq!(r.e.vore.live.found.kinds[2], ["Breast Vore System"]);
        for n in ["BV_On", "L_BreastPreyDetected", "R_BreastPreyDetected"] {
            set(&mut r, n, true);
        }
        assert_eq!(inside(&r), [], "a hug");
        set(&mut r, "Vore", true);
        assert_eq!(inside(&r), [VoreKind::Breast], "the second seat is off");
        r.run(30);
        r.e.vore_command(super::super::VoreCmd::Struggle);
        let moves = sent(&r.run(4), "Breast_Expansion");
        assert!(moves.len() > 5, "a struggle shakes the size: {moves:?}");
        set(&mut r, "Chair2_On", true);
        assert_eq!(inside(&r).len(), 2);
        set(&mut r, "Vore", false);
        r.run(4);
        assert_eq!(inside(&r), []);
        // An avatar that doesn't tell what its contacts feel.
        let mut r = Rig::on(&BREAST[..5], all_on);
        set(&mut r, "BV_On", true);
        set(&mut r, "Vore", true);
        assert_eq!(inside(&r), [VoreKind::Breast]);
    }

    #[test]
    fn phiraes_goes_by_where_the_seat_is() {
        let mut r = Rig::on(AV, all_on);
        assert_eq!(r.e.vore.live.found.kinds[3], ["Phirae's AV System"]);
        for (to, n) in [(1, 0), (3, 0), (5, 1), (6, 1), (0, 0)] {
            r.e.on_param("Seat1/Location", Value::Int(to));
            r.run(5);
            assert_eq!(inside(&r).len(), n, "at {to}");
        }
        assert_eq!(r.e.vore.book.total().eaten, 1);
        assert!(r.e.vore.book.sums.contains_key(&VoreKind::Anal));
    }

    #[test]
    fn nobody_goes_in_while_it_is_off_or_in_safety_mode_but_they_get_out() {
        let mut r = Rig::on(AV, |v| v.anal.on = false);
        r.e.on_param("Seat1/Location", Value::Int(5));
        r.run(2);
        assert_eq!(inside(&r), []);
        let mut r = Rig::on(AV, all_on);
        r.e.on_param("Seat1/Location", Value::Int(5));
        r.run(2);
        r.e.set_safe_mode(true);
        r.e.on_param("Seat2/Location", Value::Int(5));
        r.run(2);
        assert_eq!(inside(&r).len(), 1);
        r.e.on_param("Seat1/Location", Value::Int(0));
        r.run(5);
        assert_eq!(inside(&r), []);
        r.e.set_safe_mode(false);
        r.run(5);
        assert_eq!(inside(&r), [], "went in during it, so it never counted");
    }

    #[test]
    fn what_was_on_when_the_avatar_loaded_is_nobody_and_a_picked_sensor_wins() {
        let mut r = Rig::on(REV, all_on);
        r.e.on_avatar(crate::engine::tests::desc_with(REV));
        r.e.on_param("VF4_Rev CV/A/Into Ball.L", Value::Bool(true));
        r.run(10);
        assert_eq!(inside(&r), []);
        let mut r = Rig::on(REV, |v| {
            all_on(v);
            v.cock.sensor = "VF3_Rev_CV/Enable".into();
        });
        set(&mut r, "VF4_Rev CV/A/Into Ball.L", true);
        assert_eq!(inside(&r), []);
        set(&mut r, "VF3_Rev_CV/Enable", true);
        assert_eq!(inside(&r), [VoreKind::Cock]);
    }
}
