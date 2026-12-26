//! The leash, for avatars with the OSCLeash prefab: when someone grabs the leash in game, walk the wearer
//! the way it is pulled.
//!
//! It reads only the prefab's avatar parameters, which VRChat sends over local OSC, and answers with the
//! movement inputs. It is off until the wearer turns it on, lets go while sharing is stopped or Safe Mode
//! is on, and gives way to the OSCLeash app while that runs, so the two never walk the wearer at once.

use nyamote_protocol::kink::Way;
use nyamote_protocol::Value;

use super::{Action, Engine, OscOut};
use crate::integrations::xsoverlay::Topic;
use crate::integrations::LeashSettings;

/// The prefab's physbone is named `Leash` and its direction contacts `Leash_X+` … `Leash_Z-`.
const PREFIX: &str = "Leash";
/// Parameter suffixes after `Leash_`, in the order of [`Leash::values`].
const SUFFIXES: [&str; 8] = ["IsGrabbed", "Stretch", "X+", "X-", "Y+", "Y-", "Z+", "Z-"];
/// A pull this weak in the ground plane has no clear direction.
const MIN_DIRECTION: f32 = 0.05;
/// When the up and down contacts add up to this, the leash points too steeply up or down to walk.
const TOO_STEEP: f32 = 0.5;

/// What the leash parameters say now, and what was last sent.
#[derive(Debug, Default)]
pub(super) struct Leash {
    values: [f32; 8],
    /// Last sent to VRChat.
    sent: Walk,
    /// The collar's holder pulls it from the panel, until then.
    tug: Option<(Walk, i64)>,
}

/// One message from the holder walks the wearer this long. Their button sends the next one before that.
const TUG_MS: i64 = 900;

/// (vertical, horizontal) each -1..1, and whether to run.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub(super) struct Walk {
    pub vertical: f32,
    pub horizontal: f32,
    pub run: bool,
}

impl Leash {
    fn get(&self, suffix: &str) -> f32 {
        SUFFIXES.iter().position(|s| *s == suffix).map_or(0.0, |i| self.values[i])
    }
}

/// The walk the leash asks for.
pub(super) fn pull(s: &LeashSettings, l: &Leash) -> Walk {
    let still = Walk::default();
    if l.get("IsGrabbed") == 0.0 {
        return still;
    }
    let dead = f32::from(s.deadzone.min(90)) / 100.0;
    let stretch = l.get("Stretch").clamp(0.0, 1.0);
    if stretch <= dead || l.get("Y+") + l.get("Y-") >= TOO_STEEP {
        return still;
    }
    let speed = (stretch - dead) / (1.0 - dead) * f32::from(s.strength.clamp(1, 100)) / 100.0;
    let (x, z) = (l.get("X+") - l.get("X-"), l.get("Z+") - l.get("Z-"));
    let len = x.hypot(z);
    if !len.is_finite() || len < MIN_DIRECTION {
        return still;
    }
    // Rounded so that tiny jitter does not resend the same walk.
    let round = |v: f32| (v * 100.0).round() / 100.0;
    let run = s.run < 100 && stretch > f32::from(s.run.max(1)) / 100.0;
    Walk { vertical: round(z / len * speed), horizontal: round(x / len * speed), run }
}

impl Engine {
    /// The leash can walk the wearer at all.
    pub(super) fn leash_ready(&self) -> bool {
        self.integ.settings.leash.enabled && !self.status.integrations.apps.oscleash
    }

    /// The holder pulls for a moment. `None`: it does nothing now.
    pub(super) fn leash_tug(&mut self, way: Way, now: i64) -> Option<Vec<Action>> {
        if !self.leash_free() {
            return None;
        }
        let speed = f32::from(self.integ.settings.leash.strength.clamp(1, 100)) / 100.0;
        let (vertical, horizontal) = match way {
            Way::Forward => (speed, 0.0),
            Way::Back => (-speed, 0.0),
            Way::Left => (0.0, -speed),
            Way::Right => (0.0, speed),
        };
        self.leash.tug = Some((Walk { vertical, horizontal, run: false }, now + TUG_MS));
        Some(self.drive_leash())
    }

    pub(super) fn leash_let_go(&mut self) -> Vec<Action> {
        if self.leash.tug.take().is_some() { self.drive_leash() } else { Vec::new() }
    }

    pub(super) fn leash_tick(&mut self, now: i64) -> Vec<Action> {
        // Also when the clock was set back.
        if self.leash.tug.is_some_and(|t| !(0..=TUG_MS).contains(&(t.1 - now)) || t.1 == now) { self.leash_let_go() } else { Vec::new() }
    }

    fn leash_free(&self) -> bool {
        self.leash_ready() && self.sharing && !self.safe_mode
    }

    /// A parameter from VRChat that may be one of the leash's.
    pub(super) fn on_leash_param(&mut self, name: &str, value: Value) -> Vec<Action> {
        if !self.integ.settings.leash.enabled {
            return Vec::new();
        }
        let Some(suffix) = name.strip_prefix(PREFIX).and_then(|r| r.strip_prefix('_')) else { return Vec::new() };
        let Some(i) = SUFFIXES.iter().position(|x| *x == suffix) else { return Vec::new() };
        let v = value.as_f32();
        self.leash.values[i] = if v.is_finite() { v } else { 0.0 };
        self.drive_leash()
    }

    /// Send the walk the leash asks for, if it changed.
    pub(super) fn drive_leash(&mut self) -> Vec<Action> {
        let want = if self.leash_free() {
            // A hand on the leash in game comes first.
            let grabbed = self.leash.get("IsGrabbed") != 0.0;
            self.leash.tug.filter(|_| !grabbed).map_or_else(|| pull(&self.integ.settings.leash, &self.leash), |t| t.0)
        } else {
            Walk::default()
        };
        let pulled = want != Walk::default();
        let news = !std::mem::replace(&mut self.status.integrations.leashed, pulled) && pulled;
        let was = std::mem::replace(&mut self.leash.sent, want);
        let mut out = Vec::new();
        if (want.vertical, want.horizontal) != (was.vertical, was.horizontal) {
            out.push(Action::Osc(OscOut::Input { axis: "Vertical", value: want.vertical }));
            out.push(Action::Osc(OscOut::Input { axis: "Horizontal", value: want.horizontal }));
        }
        if want.run != was.run {
            out.push(Action::Osc(OscOut::Button { name: "Run", down: want.run }));
        }
        if news {
            self.vr(&mut out, Topic::Leash, 30, "Your leash is pulled", "Nyamote walks you.");
        }
        out
    }

    /// Forget the leash (a new avatar, or none) and let go.
    pub(super) fn drop_leash(&mut self) -> Vec<Action> {
        self.leash.values = [0.0; 8];
        self.leash.tug = None;
        self.drive_leash()
    }
}

#[cfg(test)]
mod tests {
    use nyamote_protocol::bridge::StopReason;
    use nyamote_protocol::Value;

    use super::super::tests::ready;
    use super::super::{Action, Engine, OscOut};
    use crate::integrations::IntegrationSettings;

    fn on(e: &mut Engine) {
        let mut s = IntegrationSettings::default();
        s.leash.enabled = true;
        s.leash.strength = 80;
        s.leash.deadzone = 20;
        e.set_integrations(s);
    }

    fn inputs(out: &[Action]) -> Vec<(&'static str, f32)> {
        out.iter()
            .filter_map(|a| if let Action::Osc(OscOut::Input { axis, value }) = a { Some((*axis, *value)) } else { None })
            .collect()
    }

    fn grab(e: &mut Engine, stretch: f32, x: f32, z: f32) -> Vec<(&'static str, f32)> {
        let mut out = e.on_param("Leash_IsGrabbed", Value::Bool(true));
        out.extend(e.on_param("Leash_X+", Value::Float(x.max(0.0))));
        out.extend(e.on_param("Leash_X-", Value::Float((-x).max(0.0))));
        out.extend(e.on_param("Leash_Z+", Value::Float(z.max(0.0))));
        out.extend(e.on_param("Leash_Z-", Value::Float((-z).max(0.0))));
        out.extend(e.on_param("Leash_Stretch", Value::Float(stretch)));
        inputs(&out)
    }

    #[test]
    fn off_by_default() {
        let mut e = ready();
        assert!(!e.integrations().leash.enabled);
        assert!(grab(&mut e, 1.0, 0.0, 1.0).is_empty());
    }

    #[test]
    fn walks_the_way_it_is_pulled() {
        let mut e = ready();
        on(&mut e);
        // Straight ahead, full stretch: the strength limit is the speed.
        assert_eq!(grab(&mut e, 1.0, 0.0, 1.0).last(), Some(&("Horizontal", 0.0)));
        assert_eq!((e.leash.sent.vertical, e.leash.sent.horizontal), (0.8, 0.0));
        assert!(e.status().integrations.leashed);
        // Back and to the right, half way past the deadzone.
        grab(&mut e, 0.6, 0.5, -0.5);
        let (v, h) = (e.leash.sent.vertical, e.leash.sent.horizontal);
        assert!((v + 0.28).abs() < 0.011 && (h - 0.28).abs() < 0.011, "{v} {h}");
        // Inside the deadzone: stand still.
        let out = grab(&mut e, 0.1, 0.5, -0.5);
        assert_eq!(out, [("Vertical", 0.0), ("Horizontal", 0.0)]);
        assert!(!e.status().integrations.leashed);
    }

    fn runs(out: &[Action]) -> Vec<bool> {
        out.iter()
            .filter_map(|a| if let Action::Osc(OscOut::Button { name: "Run", down }) = a { Some(*down) } else { None })
            .collect()
    }

    #[test]
    fn runs_when_pulled_hard() {
        let mut e = ready();
        on(&mut e);
        e.on_param("Leash_IsGrabbed", Value::Bool(true));
        e.on_param("Leash_Z+", Value::Float(1.0));
        assert!(runs(&e.on_param("Leash_Stretch", Value::Float(0.5))).is_empty(), "walking");
        assert_eq!(runs(&e.on_param("Leash_Stretch", Value::Float(0.9))), [true]);
        assert!(runs(&e.on_param("Leash_Stretch", Value::Float(0.95))).is_empty(), "still running");
        assert_eq!(runs(&e.on_param("Leash_IsGrabbed", Value::Bool(false))), [false]);
        // 100 % never runs.
        let mut s = e.integrations().clone();
        s.leash.run = 100;
        e.set_integrations(s);
        e.on_param("Leash_IsGrabbed", Value::Bool(true));
        assert!(runs(&e.on_param("Leash_Stretch", Value::Float(1.0))).is_empty());
    }

    #[test]
    fn stands_still_when_pulled_straight_up_or_down() {
        let mut e = ready();
        on(&mut e);
        grab(&mut e, 1.0, 0.0, 1.0);
        let out = inputs(&e.on_param("Leash_Y+", Value::Float(0.6)));
        assert_eq!(out, [("Vertical", 0.0), ("Horizontal", 0.0)]);
        assert_eq!(inputs(&e.on_param("Leash_Y+", Value::Float(0.2))), [("Vertical", 0.8), ("Horizontal", 0.0)]);
    }

    #[test]
    fn gives_way_to_the_oscleash_app() {
        use crate::integrations::apps::OtherApps;
        use crate::integrations::Event;
        use std::time::Instant;
        let mut e = ready();
        on(&mut e);
        grab(&mut e, 1.0, 0.0, 1.0);
        let app = |on| Event::Apps(OtherApps { oscleash: on, ..Default::default() });
        assert_eq!(inputs(&e.on_integration(app(true), Instant::now())), [("Vertical", 0.0), ("Horizontal", 0.0)]);
        assert!(!e.status().integrations.leashed);
        assert!(grab(&mut e, 1.0, 0.0, 1.0).is_empty(), "OSCLeash walks the wearer, not Nyamote");
        // OSCLeash closes: the leash picks the pull up where it is.
        assert_eq!(inputs(&e.on_integration(app(false), Instant::now())), [("Vertical", 0.8), ("Horizontal", 0.0)]);
    }

    #[test]
    fn release_sends_zero_once() {
        let mut e = ready();
        on(&mut e);
        grab(&mut e, 1.0, 1.0, 0.0);
        let out = inputs(&e.on_param("Leash_IsGrabbed", Value::Bool(false)));
        assert_eq!(out, [("Vertical", 0.0), ("Horizontal", 0.0)]);
        assert!(inputs(&e.on_param("Leash_Stretch", Value::Float(0.9))).is_empty(), "nothing while let go");
        // Same values again send nothing new.
        grab(&mut e, 1.0, 1.0, 0.0);
        assert!(grab(&mut e, 1.0, 1.0, 0.0).is_empty());
    }

    #[test]
    fn stop_safe_mode_and_switch_let_go() {
        let mut e = ready();
        on(&mut e);
        grab(&mut e, 1.0, 0.0, 1.0);
        let out = inputs(&e.set_sharing(false, StopReason::Wearer));
        assert_eq!(out, [("Vertical", 0.0), ("Horizontal", 0.0)]);
        assert!(grab(&mut e, 1.0, 0.0, 1.0).is_empty(), "stopped");
        // Starting again picks the pull up where it is, without waiting for the leash to move.
        assert_eq!(inputs(&e.set_sharing(true, StopReason::Wearer)), [("Vertical", 0.8), ("Horizontal", 0.0)]);

        assert_eq!(inputs(&e.set_safe_mode(true)), [("Vertical", 0.0), ("Horizontal", 0.0)]);
        assert!(grab(&mut e, 1.0, 0.0, 1.0).is_empty(), "safe mode");
        assert_eq!(inputs(&e.set_safe_mode(false)).len(), 2);

        let out = inputs(&e.set_integrations(IntegrationSettings::default()));
        assert_eq!(out, [("Vertical", 0.0), ("Horizontal", 0.0)]);
    }

    #[test]
    fn vrchat_safe_mode_lets_go() {
        let mut e = ready();
        on(&mut e);
        grab(&mut e, 1.0, 0.0, 1.0);
        let out = inputs(&e.on_vrchat_safe_mode(true));
        assert_eq!(out, [("Vertical", 0.0), ("Horizontal", 0.0)]);
        assert!(grab(&mut e, 1.0, 0.0, 1.0).is_empty(), "sharing is off");
    }

    #[test]
    fn other_prefixes_and_bad_values_are_ignored() {
        let mut e = ready();
        on(&mut e);
        assert!(inputs(&e.on_param("Tail_IsGrabbed", Value::Bool(true))).is_empty());
        assert!(inputs(&e.on_param("Leash_Angle", Value::Float(1.0))).is_empty());
        e.on_param("Leash_IsGrabbed", Value::Bool(true));
        e.on_param("Leash_Stretch", Value::Float(f32::NAN));
        assert!(inputs(&e.on_param("Leash_Z+", Value::Float(1.0))).is_empty(), "NaN stretch is no pull");
    }
}
