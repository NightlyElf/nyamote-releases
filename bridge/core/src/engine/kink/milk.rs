//! Milk systems that others made for avatars. Milk Addict shows how full they are and lets others pull it out, so its
//! gauges and our milk are one; other systems only say that someone squeezes or sucks. Anyone's avatar can do that,
//! so none of it moves a device.

use nyamote_protocol::kink::{KinkAct, KinkWho};
use nyamote_protocol::rules::is_reserved;
use nyamote_protocol::value::ParamKind;
use nyamote_protocol::ParamInfo;

use super::super::hold::Who;
use super::super::{plain, Action, Engine};
use crate::picks::NOTHING;
use super::{By, KinkSettings, Topic};

/// Milk Addict's, left and right: 0 to 1.
const GAUGES: [&str; 2] = ["GN_MilkL_Gauge", "GN_MilkR_Gauge"];
/// In heat its milk comes in faster.
const ESTRUS: &str = "GN_Milk_Estrus";
/// Someone is at the breasts, when all of one line are on: Preg OSC's lactation and Dragon's Milk.
const SQUEEZES: &[&[&str]] = &[&["NipSuckL"], &["NipSuckR"], &["LSqueezeL", "LSqueezeR"], &["RSqueezeL", "RSqueezeR"], &["MilkiesL"], &["MilkiesR"]];
const PRESSED: f32 = 0.2;
/// Milk drips while the first is on. The other one is of the same system.
const DRIPS: &[[&str; 2]] = &[["Lactating", "AllowLactate"], ["Milkon", "MilkSystem"]];

/// A gauge that jumps up this much is a pill of Milk Addict. Less is its own filling, and ours counts.
const PILL: f64 = 0.2;
/// Less than this is no change.
const LITTLE: f64 = 0.004;
/// Our own value is written this often, and not while the avatar moves it.
const WRITE_EVERY: i64 = 2_000;
const AFTER_MOVE: i64 = 1_500;
/// Two squeezes are at least this far apart, and one that goes on counts again after so long.
const SQUEEZE_GAP: i64 = 2_000;
const SQUEEZE_AGAIN: i64 = 5_000;
/// A sensor that is on longer than this is stuck.
const STUCK: i64 = 60_000;
/// Pulling after a pause this long is another milking.
const PULL_OVER: i64 = 5_000;

#[derive(Debug, Default)]
pub(super) struct Tie {
    gauges: Option<[String; 2]>,
    estrus: Option<String>,
    squeezes: Vec<Vec<String>>,
    /// How full each side is, and what its gauge said last. `None`: the avatar was loaded since.
    sides: Option<[f64; 2]>,
    seen: Option<[f64; 2]>,
    wrote_at: i64,
    moved_at: i64,
    pulled_at: Option<i64>,
    /// Since when each of the squeezes is on.
    since: Vec<Option<i64>>,
    squeezed_at: Option<i64>,
    /// The wearer, or the avatar, switched Estrus off: not again in this heat.
    pub left: bool,
}

/// What makes milk drip on this avatar, by a system we know.
pub(super) fn drip(toggles: &[&str]) -> Option<String> {
    let find = |want: &str| toggles.iter().find(|n| plain(n) == want).map(|n| (*n).to_owned());
    DRIPS.iter().find_map(|[drips, with]| find(with).and(find(drips)))
}

/// Move both sides so that together they are this full. What differs between them stays.
fn settle(sides: &mut [f64; 2], full: f64) {
    let by = full - (sides[0] + sides[1]) / 2.0;
    *sides = sides.map(|s| (s + by).clamp(0.0, 1.0));
    // What one side has no room for goes to the other.
    for i in 0..2 {
        sides[i] = (sides[i] + 2.0 * full - sides[0] - sides[1]).clamp(0.0, 1.0);
    }
}

impl Engine {
    /// The avatar or the settings changed.
    pub(super) fn milk_refresh(&mut self, cfg: &KinkSettings) {
        let find = |want: &str, fits: &dyn Fn(&ParamInfo) -> bool| {
            let a = self.avatar.as_ref()?;
            a.params.values().find(|p| plain(&p.name) == want && !is_reserved(&p.name) && fits(p)).map(|p| p.name.clone())
        };
        let ours = |kind: ParamKind| move |p: &ParamInfo| p.kind == kind && p.access.writable();
        let milk = cfg.is(|c| c.milk.on);
        let gauges = match GAUGES.map(|n| find(n, &ours(ParamKind::Float)).filter(|_| milk)) {
            [Some(l), Some(r)] => Some([l, r]),
            _ => None,
        };
        let estrus = find(ESTRUS, &ours(ParamKind::Bool)).filter(|_| cfg.is(|c| c.heat.on));
        let pick = cfg.milk.sensor.trim();
        let squeezes: Vec<Vec<String>> = if milk && !pick.is_empty() {
            let a = self.avatar.as_ref();
            let there = a.and_then(|a| a.params.get(pick).or_else(|| a.params.values().find(|p| plain(&p.name) == plain(pick))));
            // Sensors aren't always in VRChat's list.
            (pick != NOTHING).then(|| vec![there.map_or(pick, |p| p.name.as_str()).to_owned()]).into_iter().collect()
        } else if milk { SQUEEZES.iter().map(|l| l.iter().map(|n| find(n, &|_| true).unwrap_or_else(|| (*n).to_owned())).collect()).collect() } else { Vec::new() };
        let t = &mut self.kink.tie;
        if squeezes != t.squeezes {
            t.since = vec![None; squeezes.len()];
        }
        (t.gauges, t.estrus, t.squeezes) = (gauges, estrus, squeezes);
    }

    /// What feels a hand or a mouth at the breasts, for the window.
    pub(super) fn milk_felt(&self) -> Option<String> {
        let a = self.avatar.as_ref()?;
        self.kink.tie.squeezes.iter().flatten().find(|n| a.params.contains_key(*n)).cloned()
    }

    /// The avatar was loaded: what it says now is no change.
    pub(super) fn milk_loaded(&mut self) {
        let t = &mut self.kink.tie;
        (t.sides, t.seen, t.left, t.pulled_at) = (None, None, false, None);
        t.since.iter_mut().for_each(|s| *s = None);
    }

    /// One of the gauges, while they are ours.
    pub(in crate::engine) fn milk_has(&self, name: &str) -> bool {
        self.kink.tie.gauges.as_ref().is_some_and(|g| g.iter().any(|n| n == name))
    }

    pub(super) fn milk_tick(&mut self, out: &mut Vec<Action>, cfg: &KinkSettings) {
        let quiet = self.body_quiet();
        self.milk_gauges(out, cfg, quiet);
        self.milk_squeezed(out, quiet);
        self.kink.tie.left &= self.kink.heat;
        if let Some(name) = self.kink.tie.estrus.clone().filter(|_| self.kink.heat && !quiet && !self.kink.tie.left) {
            if !self.kink_holds(&name) {
                self.kink_set(&name, 1.0, 0, By::Estrus);
            }
        }
    }

    fn milk_gauges(&mut self, out: &mut Vec<Action>, cfg: &KinkSettings, quiet: bool) {
        let from = out.len();
        let (Some(a), k, holds) = (self.avatar.as_mut(), &mut self.kink, &mut self.holds) else { return };
        let (now, t) = (k.now, &mut k.tie);
        let names = t.gauges.clone().filter(|_| !k.closing);
        holds.back(Who::Milk, a, out, |n| !names.iter().flatten().any(|g| g == n));
        let Some(names) = names else {
            (t.sides, t.seen) = (None, None);
            return self.kink_tell(out, from);
        };
        let read = |a: &super::super::Avatar| names.each_ref().map(|n| f64::from(a.values.get(n).map_or(0.0, |v| v.as_f32())).clamp(0.0, 1.0));
        let is = read(a);
        let most = cfg.milk.full();
        let mut pulled = false;
        let mut sides = t.sides.unwrap_or([k.book.full(&cfg.milk); 2]);
        for (i, was) in t.seen.into_iter().flatten().enumerate() {
            let by = is[i] - was;
            if by.abs() < LITTLE {
                continue;
            }
            t.moved_at = now;
            // Only what is open to everyone, as with any avatar.
            if by < 0.0 && !quiet && cfg.milk.who == KinkWho::Everyone {
                let ml = ((-by).min(sides[i]) * most / 2.0).min(k.book.milk);
                sides[i] -= (-by).min(sides[i]);
                k.book.milk -= ml;
                k.book.milked_ml += ml;
                pulled |= ml > 0.0;
            } else if by >= PILL && !quiet {
                let more = by.min(1.0 - sides[i]);
                sides[i] += more;
                k.book.milk = (k.book.milk + more * most / 2.0).min(most);
                k.changed = true;
            }
        }
        settle(&mut sides, k.book.full(&cfg.milk));
        if !quiet && !(0..WRITE_EVERY).contains(&(now - t.wrote_at)) && !(0..AFTER_MOVE).contains(&(now - t.moved_at)) {
            t.wrote_at = now;
            for (n, v) in names.iter().zip(sides) {
                holds.set(Who::Milk, a, out, n, |_| v as f32, now);
            }
        }
        (t.sides, t.seen) = (Some(sides), Some(read(a)));
        let first = pulled && !t.pulled_at.is_some_and(|p| (0..PULL_OVER).contains(&(now - p)));
        if pulled {
            t.pulled_at = Some(now);
        }
        self.kink_tell(out, from);
        if first {
            let text = "Someone milks you".to_owned();
            self.kink.book.milkings = self.kink.book.milkings.saturating_add(1);
            self.kink.live.last = Some((text.clone(), now));
            self.kink.changed = true;
            self.vr(out, Topic::Kinks, 20, "Milked", text);
        }
    }

    /// A hand or a mouth at the breasts is a milking.
    fn milk_squeezed(&mut self, out: &mut Vec<Action>, quiet: bool) {
        let now = self.kink.now;
        let on: Vec<bool> = self.kink.tie.squeezes.iter().map(|l| l.iter().all(|n| self.avatar_value(n).is_some_and(|v| v.as_f32() > PRESSED))).collect();
        let t = &mut self.kink.tie;
        let last = t.squeezed_at.map_or(i64::MAX, |s| (now - s).max(0));
        let mut counts = false;
        for (since, on) in t.since.iter_mut().zip(on) {
            let news = on && since.is_none();
            *since = on.then(|| since.unwrap_or(now));
            counts |= news && last >= SQUEEZE_GAP || last >= SQUEEZE_AGAIN && since.is_some_and(|s| (0..STUCK).contains(&(now - s)));
        }
        if counts && !quiet && self.kink_status().is_some_and(|s| s.allows(KinkAct::Milk, false)) {
            self.kink.tie.squeezed_at = Some(now);
            self.kink_act(out, "Someone", KinkAct::Milk, true, std::time::Instant::now());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::tests::desc_with;
    use super::super::tests::Rig;
    use super::*;
    use crate::integrations::{Event, ToySource};
    use nyamote_protocol::value::Value;
    use std::time::Instant;
    use ParamKind::{Bool, Float};

    const ADDICT: &[(&str, ParamKind)] = &[(GAUGES[0], Float), (GAUGES[1], Float), (ESTRUS, Bool), ("GN_Milk_Toggle", Bool)];

    fn rig(names: &[(&str, ParamKind)], change: impl Fn(&mut KinkSettings)) -> Rig {
        let mut r = Rig::new(|k| {
            (k.milk.on, k.feel.on) = (true, true);
            change(k);
        });
        r.e.on_avatar(desc_with(names));
        r.e.on_integration(Event::Toys { source: ToySource::Intiface, toys: vec![super::super::super::integ::vibe(super::super::tests::TOY)] }, Instant::now());
        r.run(3);
        r
    }

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.015
    }

    fn devices(out: &[Action]) -> bool {
        out.iter().any(|a| matches!(a, Action::Toy { .. } | Action::Vest(..) | Action::Shock { .. }))
    }

    #[test]
    fn the_gauges_show_our_milk_and_pulling_on_them_milks() {
        let mut r = rig(ADDICT, |_| {});
        r.e.on_param(GAUGES[0], Value::Float(0.05));
        r.e.kink.book.milk = 400.0;
        r.run(6);
        assert!(near(r.val(GAUGES[0]), 0.5) && near(r.val(GAUGES[1]), 0.5));
        // Its own filling is ours to say.
        r.e.on_param(GAUGES[0], Value::Float(0.52));
        r.run(6);
        assert!(near(r.val(GAUGES[0]), 0.5) && r.e.kink.book.milked_ml == 0.0);
        // Someone pulls on the left for a while.
        let mut out = Vec::new();
        for n in 1..=5 {
            r.e.on_param(GAUGES[0], Value::Float(0.5 - 0.03 * n as f32));
            out.extend(r.run(1));
        }
        assert!((r.e.kink.book.milked_ml - 60.0).abs() < 6.0, "{}", r.e.kink.book.milked_ml);
        assert_eq!(r.e.kink.book.milkings, 1);
        assert!(!devices(&out));
        r.run(4);
        assert!(near(r.val(GAUGES[0]), 0.35) && near(r.val(GAUGES[1]), 0.5), "each side its own");
        // The panel's button empties both.
        r.act(KinkAct::Milk, false);
        r.run(4);
        assert!(near(r.val(GAUGES[0]), 0.23) && near(r.val(GAUGES[1]), 0.38));
        // A pill.
        r.e.on_param(GAUGES[1], Value::Float(1.0));
        r.run(1);
        assert!(near(r.e.kink.book.full(&r.e.kink_cfg().milk) as f32, 0.615));
    }

    #[test]
    fn the_wearers_own_gauges_come_back_and_viewers_cant_move_them() {
        let mut r = rig(ADDICT, |k| k.milk.on = false);
        r.e.on_param(GAUGES[0], Value::Float(0.7));
        r.run(4);
        assert_eq!(r.val(GAUGES[0]), 0.7, "off: not ours");
        assert!(!r.e.kink_holds(GAUGES[0]));
        r.change(|k| k.milk.on = true);
        r.run(4);
        assert!(r.e.kink_holds(GAUGES[0]) && near(r.val(GAUGES[0]), 0.0));
        assert_eq!(r.e.kink.book.milked_ml, 0.0, "setting them is no milking");
        r.change(|k| k.milk.on = false);
        r.run(1);
        assert_eq!(r.val(GAUGES[0]), 0.7);
        r.change(|k| k.milk.on = true);
        r.run(4);
        r.e.kink_end();
        r.run(1);
        assert_eq!(r.val(GAUGES[0]), 0.7, "and when the bridge closes");
    }

    #[test]
    fn nothing_counts_in_safety_mode_or_when_only_the_holder_may() {
        for holder in [false, true] {
            let mut r = rig(&[ADDICT, &[("NipSuckL", Bool)]].concat(), |k| if holder { k.milk.who = KinkWho::Collar });
            r.e.kink.book.milk = 400.0;
            r.run(4);
            if !holder {
                r.e.set_safe_mode(true);
            }
            r.e.on_param(GAUGES[0], Value::Float(0.1));
            r.e.on_param("NipSuckL", Value::Bool(true));
            r.run(5);
            assert_eq!(r.e.kink.book.milked_ml, 0.0);
            r.e.set_safe_mode(false);
            r.e.on_param("NipSuckL", Value::Bool(false));
            r.run(5);
            assert!(near(r.val(GAUGES[0]), 0.5), "and it goes back");
        }
    }

    #[test]
    fn squeezing_and_sucking_milk_without_a_device() {
        for squeeze in [&["NipSuckL"][..], &["LSqueezeL", "LSqueezeR"], &["MilkiesR"]] {
            // Sensors aren't always in VRChat's list.
            let mut r = rig(&[("Hat", Bool)], |_| {});
            r.e.kink.book.milk = 800.0;
            let mut out = Vec::new();
            for (i, n) in squeeze.iter().enumerate() {
                assert_eq!((i, r.e.kink.book.milkings), (i, 0), "both hands");
                r.e.on_param(n, Value::Bool(true));
                out.extend(r.run(1));
            }
            assert_eq!(r.e.kink.book.milkings, 1);
            out.extend(r.run(8));
            assert_eq!(r.e.kink.book.milkings, 2, "it goes on");
            assert!(!devices(&out));
            r.run(120);
            let n = r.e.kink.book.milkings;
            r.run(60);
            assert_eq!(r.e.kink.book.milkings, n, "stuck");
            r.e.on_param(squeeze[0], Value::Bool(false));
            r.run(1);
            r.change(|k| k.milk.on = false);
            r.e.on_param(squeeze[0], Value::Bool(true));
            r.run(8);
            assert_eq!(r.e.kink.book.milkings, n, "off");
        }
    }

    #[test]
    fn estrus_follows_the_heat_until_the_wearer_says_no() {
        let mut r = rig(ADDICT, |k| k.heat.on = true);
        assert_eq!(r.val(ESTRUS), 0.0);
        r.e.kink_command(super::super::KinkCmd::Heat { on: true });
        r.run(1);
        assert_eq!(r.val(ESTRUS), 1.0);
        r.e.set_safe_mode(true);
        r.run(1);
        assert_eq!(r.val(ESTRUS), 0.0);
        r.e.set_safe_mode(false);
        r.run(3);
        assert_eq!(r.val(ESTRUS), 1.0);
        r.e.on_param(ESTRUS, Value::Bool(false));
        r.run(3);
        assert_eq!(r.val(ESTRUS), 0.0, "they switched it off");
        r.e.kink_command(super::super::KinkCmd::Heat { on: false });
        r.run(1);
        r.e.kink_command(super::super::KinkCmd::Heat { on: true });
        r.run(1);
        assert_eq!(r.val(ESTRUS), 1.0, "a new one");
        r.e.kink_command(super::super::KinkCmd::Heat { on: false });
        r.run(1);
        assert_eq!(r.val(ESTRUS), 0.0);
    }

    #[test]
    fn other_systems_drip_when_full() {
        for [drips, with] in DRIPS {
            let mut r = rig(&[(drips, Bool), (with, Bool), ("ThiccWater/Drip", Bool), ("ThiccWater/Stream", Bool)], |k| k.milk.leak = true);
            r.e.kink.book.milk = 790.0;
            r.run(1);
            assert_eq!((r.val(drips), r.val(with)), (1.0, 0.0), "what else it needs is the wearer's");
            r.run(10);
            assert_eq!(r.val(drips), 0.0);
        }
        assert_eq!(drip(&["Lactating"]), None);
    }

    #[test]
    fn both_sides_together_are_as_full_as_asked() {
        for (sides, full) in [([0.2, 0.8], 0.5), ([0.0, 1.0], 0.9), ([0.1, 0.6], 0.0), ([0.0, 0.0], 1.0)] {
            let mut s = sides;
            settle(&mut s, full);
            assert!(((s[0] + s[1]) / 2.0 - full).abs() < 0.01 && s.iter().all(|v| (0.0..=1.0).contains(v)), "{s:?}");
        }
    }

    #[test]
    fn another_sensor_can_be_picked_or_none() {
        let names = [("NipSuckL", Bool), ("VF8_Chest/Grab", Bool)];
        let count = |r: &mut Rig, name: &str| {
            let was = r.e.kink.book.milkings;
            r.run(4);
            r.e.kink.book.milk = 800.0;
            r.e.on_param(name, Value::Bool(true));
            r.run(1);
            r.e.on_param(name, Value::Bool(false));
            r.run(1);
            r.e.kink.book.milkings - was
        };
        let mut r = rig(&names, |k| k.milk.on = true);
        for (pick, want) in [("", [1, 0]), ("VF1_Chest/Grab", [0, 1]), ("-", [0, 0])] {
            r.change(|k| k.milk.sensor = pick.into());
            r.run(1);
            assert_eq!(names.map(|n| count(&mut r, n.0)), want, "{pick}");
        }
    }
}
