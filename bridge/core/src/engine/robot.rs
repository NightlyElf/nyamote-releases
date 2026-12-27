//! Robot support: the avatar's lights follow the wearer. They pulse with the heart rate, get brighter with a toy or
//! SPS depth, and blink when a viewer uses the panel. The wearer's own light and color come back when it ends.

use nyamote_protocol::prefabs::words;
use nyamote_protocol::rules::is_reserved;
use nyamote_protocol::value::{ParamKind, Value};
use nyamote_protocol::ParamInfo;
use serde::{Deserialize, Serialize};

use super::cum::plain;
use super::hold::Hold;
use super::{Action, Engine};
use crate::species::{self, Species};

/// Between two values sent.
const EVERY: i64 = 100;
/// Above this, one pulse for two beats: with a blink a second the lights never flash more than three times a second.
const FAST: f64 = 120.0;
const BLINK: i64 = 300;
const BLINK_GAP: i64 = 1_000;
/// The lights stay ours this long after the last sign, and return in between to the dim light.
const LINGER: i64 = 4_000;
/// How far the light follows a toy or depth in a second, so a quick rhythm is no flashing.
const FOLLOW: f64 = 1.2;
/// The brightness between pulses.
const DIM: f64 = 0.2;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RobotSettings {
    pub enabled: bool,
    /// Empty: found by name.
    pub light_param: String,
    pub color_param: String,
    pub heart: bool,
    pub toys: bool,
    pub depth: bool,
    /// The Z Arousal Framework's level.
    pub arousal: bool,
    /// Viewers use the panel.
    pub blink: bool,
    pub color: bool,
    /// The pregnancy talks like a machine.
    pub words: bool,
}

impl Default for RobotSettings {
    fn default() -> Self {
        Self { enabled: false, light_param: String::new(), color_param: String::new(), heart: true, toys: true, depth: true, arousal: true, blink: true, color: true, words: true }
    }
}

/// What the window shows.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct RobotLive {
    /// The avatar worn is a robot.
    pub robot: bool,
    pub light: Option<String>,
    pub color: Option<String>,
    /// The lights follow the wearer now.
    pub on: bool,
    /// The pregnancy page talks like a machine.
    pub words: bool,
}

const LIGHT: &[&str] = &["emission", "emissions", "emissive", "emis", "glow", "glowing"];
const COLOR: &[&str] = &["hue", "rgb", "color", "colour", "colorset", "hueshift"];
const FINE: &[&str] = &[
    "tune", "control", "strength", "intensity", "power", "amount", "level", "brightness", "slider", "body", "user", "shift", "all", "avatar", "main",
    "global", "master", "light", "lights",
];
/// Parts that have sliders of their own, with names that begin alike.
const PART: &[&str] = &["condom", "cock", "horse", "dick", "penis", "hair", "eye", "eyes", "tail", "ears", "horns", "wings", "counter", "gun", "collar", "outfit", "clothes"];

/// The avatar's one slider for this. A name with any other word in it is for a part of it, such as the hair,
/// unless a good part of the avatar's names begin with that word (`ban_emission`).
fn find<'a>(params: impl Iterator<Item = &'a ParamInfo>, of: &[&str], not: &[&str], also: &[&str]) -> Option<String> {
    let all: Vec<(&ParamInfo, Vec<String>)> = params.filter(|p| p.access.writable() && !is_reserved(&p.name)).map(|p| (p, words(plain(&p.name)))).collect();
    let own = |w: &str| {
        let n = all.iter().filter(|(_, l)| l.first().is_some_and(|f| f == w)).count();
        !PART.contains(&w) && n >= 5 && n * 4 >= all.len()
    };
    let has = |l: &[&str], w: &str| l.contains(&w);
    all.iter()
        .filter(|(p, w)| {
            p.kind == ParamKind::Float
                && w.iter().any(|w| has(of, w))
                && !w.iter().any(|w| has(not, w))
                && w.iter().enumerate().all(|(i, w)| has(of, w) || has(also, w) || has(FINE, w) || (i == 0 && own(w)))
        })
        // The color of the lights before any other, then the word that says it best.
        .min_by_key(|(p, w)| (!w.iter().any(|w| has(also, w)), of.iter().position(|o| w.iter().any(|w| w == o)), w.len(), p.name.as_str()))
        .map(|(p, _)| p.name.clone())
}

#[derive(Debug, Default)]
pub(super) struct Robot {
    live: RobotLive,
    hold: Hold,
    /// How strong a toy or depth is, 0 to 1, followed slowly.
    level: f64,
    /// Where in a beat.
    beat: f64,
    /// When something last happened.
    last: Option<i64>,
    /// A viewer changed something since the last tick.
    touched: bool,
    blink_at: Option<i64>,
    at: i64,
    sent_at: i64,
}

/// Torinyan's robots, by the sliders of their lights: VRChat doesn't always tell an avatar's name.
pub(super) fn known<'a>(mut names: impl Iterator<Item = &'a str>) -> Option<&'static str> {
    names.find_map(|n| match plain(n) {
        "ban_emission" | "ban_hue" | "ban_lightning" | "ban_lightvolumes" => Some("BAN robot"),
        "emis_tune" => Some("Runa robot"),
        _ => None,
    })
}

impl Engine {
    pub(super) fn refresh_robot(&mut self) {
        let cfg = &self.integ.settings.robot;
        let picked = self.body().and_then(|b| b.species);
        let mut live = RobotLive { on: self.robot.live.on, ..RobotLive::default() };
        if let Some(a) = self.avatar.as_ref().filter(|_| cfg.enabled) {
            // Only the avatar's own name: a robot's cock can be on any avatar.
            let hinted = || species::hints(a.name.as_deref(), std::iter::empty(), std::iter::empty()).iter().any(|h| h.is(Species::Robot));
            // What the wearer picked wins, either way.
            live.robot = picked.map_or_else(|| hinted() || known(a.params.keys().map(String::as_str)).is_some(), |s| s == Species::Robot);
            let named = |own: &str| a.params.values().find(|p| p.name == own).or_else(|| a.params.values().find(|p| plain(&p.name) == plain(own)));
            let slider = |own: &str, of, not, also| match own.trim() {
                "" => find(a.params.values(), of, not, also),
                own => named(own).filter(|p| p.kind == ParamKind::Float && p.access.writable() && !is_reserved(&p.name)).map(|p| p.name.clone()),
            };
            live.light = slider(&cfg.light_param, LIGHT, COLOR, &[]);
            live.color = slider(&cfg.color_param, COLOR, &[], LIGHT);
            live.words = live.robot && cfg.words;
        }
        self.robot.live = live;
        self.status.integrations.robot = self.robot.live.clone();
    }

    /// The pregnancy talks like a machine now.
    pub(super) fn robot_words(&self) -> bool {
        self.robot.live.words
    }

    /// The lights are ours now: viewers can't set them.
    pub(super) fn robot_holds(&self, name: &str) -> bool {
        self.robot.live.on && self.avatar.as_ref().is_some_and(|a| self.robot.hold.has(a, name))
    }

    /// A viewer's change got through.
    pub(super) fn robot_touched(&mut self) {
        self.robot.touched = true;
    }

    /// A value from VRChat of something we hold: an echo of ours, or the wearer's new choice for later.
    pub(super) fn robot_param(&mut self, name: &str, value: Value) -> bool {
        if !self.robot_holds(name) {
            return false;
        }
        if let Some(a) = &self.avatar {
            self.robot.hold.told(a, name, value);
        }
        true
    }

    /// Called every ~50 ms. True when the window has something new to show.
    pub(super) fn robot_tick(&mut self, out: &mut Vec<Action>, deepest: f32, now: i64) -> bool {
        let cfg = self.integ.settings.robot.clone();
        let ready = cfg.enabled && self.robot.live.robot && !self.safe_mode && self.safety == 0 && !self.preg.more.vrc_safe;
        let bpm = self.status.integrations.heart_rate.filter(|b| cfg.heart && *b > 0).map(f64::from);
        let toy = if cfg.toys { self.viewer_toys() } else { 0.0 };
        let deep = if cfg.depth { deepest } else { 0.0 };
        let hot = self.aroused().filter(|v| cfg.arousal && *v > 0.05).unwrap_or(0.0);
        let r = &mut self.robot;
        let secs = (now - r.at).clamp(0, 1000) as f64 / 1000.0;
        r.at = now;
        let touched = std::mem::take(&mut r.touched) && cfg.blink;
        if touched && r.blink_at.is_none_or(|t| !(0..BLINK_GAP).contains(&(now - t))) {
            r.blink_at = Some(now);
        }
        let want = f64::from(toy.max(deep).max(hot)).clamp(0.0, 1.0);
        r.level += (want - r.level).clamp(-FOLLOW * secs, FOLLOW * secs);
        if let Some(b) = bpm {
            let rate = b.min(240.0) / 60.0 / if b > FAST { 2.0 } else { 1.0 };
            r.beat = (r.beat + rate * secs).fract();
        }
        if touched || bpm.is_some() || want > 0.0 {
            r.last = Some(now);
        }
        let on = ready && r.last.is_some_and(|t| (0..LINGER).contains(&(now - t))) && (self.robot.live.light.is_some() || (cfg.color && self.robot.live.color.is_some()));
        if !on {
            self.robot_back(out, |_| true);
        } else {
            let (light, color) = (self.robot.live.light.clone(), self.robot.live.color.clone().filter(|_| cfg.color));
            // Another slider was picked: the old one goes back.
            self.robot_back(out, |n| Some(n) != light.as_deref() && Some(n) != color.as_deref());
            if now - self.robot.sent_at >= EVERY || now < self.robot.sent_at {
                self.robot.sent_at = now;
                self.robot_show(out, light, color, bpm, now);
            }
        }
        let new = std::mem::replace(&mut self.robot.live.on, on) != on;
        if new {
            self.status.integrations.robot = self.robot.live.clone();
        }
        new
    }

    fn robot_show(&mut self, out: &mut Vec<Action>, light: Option<String>, color: Option<String>, bpm: Option<f64>, now: i64) {
        let r = &self.robot;
        let pulse = if bpm.is_some() { (1.0 - r.beat).powi(2) } else { 0.0 };
        let mut bright = DIM + (1.0 - DIM) * (r.level + (1.0 - r.level) * pulse);
        if r.blink_at.is_some_and(|t| (0..BLINK).contains(&(now - t))) {
            bright = if bright > 0.6 { 0.0 } else { 1.0 };
        }
        // Calm at 70 beats a minute, all of it at 150.
        let heat = bpm.map_or(0.0, |b| ((b - 70.0) / 80.0).clamp(0.0, 1.0)).max(r.level);
        if let Some(n) = light {
            self.robot_set(out, &n, |_| bright as f32, now);
        }
        if let Some(n) = color {
            self.robot_set(out, &n, |own| (own + heat as f32 * 0.5).rem_euclid(1.0), now);
        }
    }

    fn robot_set(&mut self, out: &mut Vec<Action>, name: &str, to: impl Fn(f32) -> f32, now: i64) {
        if let Some(a) = self.avatar.as_mut() {
            self.robot.hold.set(a, out, name, |own| to(own).clamp(0.0, 1.0), now);
        }
    }

    /// The wearer's own values again, for the ones on this avatar that `which` picks.
    fn robot_back(&mut self, out: &mut Vec<Action>, which: impl Fn(&str) -> bool) {
        let Some(a) = self.avatar.as_mut() else { return };
        let back = self.robot.hold.back(a, out, which);
        self.tell_server(back);
    }

    pub fn robot_end(&mut self, out: &mut Vec<Action>) {
        self.robot_back(out, |_| true);
        self.robot.live.on = false;
    }
}

/// What the pregnancy says, and how a robot says it. The window has the same for its page (preg.js).
const SAYS: &[(&str, &str)] = &[
    ("Will it take?", "Checking compatibility"),
    ("Nyamote tells you when the wait is over.", "The result comes when the wait is over."),
    ("You find out when the wait is over.", "The result comes when the wait is over."),
    ("You're pregnant", "Build started"),
    ("There will be eggs.", "Output: eggs."),
    ("How many is a surprise until week 12.", "The unit count is hidden until week 12."),
    ("Not pregnant", "Not compatible"),
    ("It didn't take this time.", "The build did not start this time."),
    ("Labor has started", "Final checks"),
    ("The first contractions are here.", "The first test cycles are running."),
    ("Your water broke", "Coolant leak"),
    ("It won't be long now.", "This one is expected. Not long now."),
    ("Time to push", "Deploying"),
    ("Born", "Unit deployed"),
    ("The eggs are laid", "Eggs deployed"),
    ("The eggs hatched", "Eggs unpacked"),
    ("It took", "Build started elsewhere"),
    ("Someone is carrying your baby. The Pregnancy page has more.", "Someone is compiling your unit. The Pregnancy page has more."),
    ("It didn't take", "Not compatible"),
    ("Nobody got pregnant from you this time.", "Nobody started a build from you this time."),
    ("You're a parent", "Remote unit deployed"),
    ("Week 12", "Compiling: week 12"),
    ("Week 28", "Compiling: week 28"),
    ("The first trimester is over.", "Phase 1 of 3 is done."),
    ("The last trimester begins.", "Phase 3 of 3 begins."),
    ("A kick", "Movement detected"),
    ("Someone is awake in there.", "The unit is awake."),
    ("♡ I'm pregnant!", "♡ Build started"),
    ("♡ Labor has started", "♡ Final checks"),
    ("♡ My water broke", "♡ Coolant leak"),
    ("♡ The eggs are laid", "♡ Eggs deployed"),
    ("♡ Born!", "♡ Unit deployed!"),
    ("♡ The eggs hatched", "♡ Eggs unpacked"),
    ("♡ A little kick", "♡ Small movement detected"),
    ("♡ A strong kick", "♡ Strong movement detected"),
    ("♡ A big kick!", "♡ Big movement detected!"),
];

pub(super) fn title(text: &'static str) -> &'static str {
    SAYS.iter().find(|s| s.0 == text).map_or(text, |s| s.1)
}

pub(super) fn body(text: &str) -> String {
    match SAYS.iter().find(|s| s.0 == text) {
        Some(s) => s.1.to_owned(),
        None => text.replace("babies", "units").replace("baby", "unit").replace("little ones", "units").replace("little one", "unit").replace("born", "deployed"),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{desc_with, ready};
    use super::super::OscOut;
    use super::*;
    use crate::integrations::IntegrationSettings;
    use nyamote_protocol::oscquery::AvatarDesc;
    use ParamKind::{Bool, Float};

    const BAN: &[(&str, ParamKind)] = &[("ban_emission", Float), ("ban_hue", Float), ("ban_lightning", Float), ("ban_lightvolumes", Bool), ("ban_belly_GP", Bool), ("Hat", Bool)];

    fn wear(names: &[(&str, ParamKind)]) -> AvatarDesc {
        let mut d = desc_with(names);
        for p in &mut d.params {
            if p.kind == Float {
                p.value = Some(Value::Float(0.5));
            }
        }
        d
    }

    struct Rig {
        e: Engine,
        now: i64,
    }

    impl Rig {
        fn new(names: &[(&str, ParamKind)], change: impl Fn(&mut RobotSettings)) -> Self {
            let mut s = IntegrationSettings::default();
            s.robot.enabled = true;
            s.heart_rate.enabled = true;
            change(&mut s.robot);
            let mut e = ready();
            e.set_integrations(s);
            e.on_avatar(wear(names));
            Self { e, now: 1_790_000_000_000 }
        }

        /// What was written to `name`.
        fn run(&mut self, ms: i64, name: &str) -> Vec<f32> {
            let mut all = Vec::new();
            for _ in 0..ms / 50 {
                self.now += 50;
                for a in self.e.sps_tick(self.now).0 {
                    if let Action::Osc(OscOut::Param { name: n, value }) = a {
                        if n == name {
                            all.push(value.as_f32());
                        }
                    }
                }
            }
            all
        }
    }

    fn found(names: &[&str]) -> (Option<String>, Option<String>) {
        let d = desc_with(&names.iter().map(|n| (*n, Float)).collect::<Vec<_>>());
        (find(d.params.iter(), LIGHT, COLOR, &[]), find(d.params.iter(), COLOR, &[], LIGHT))
    }

    #[test]
    fn finds_the_lights_of_the_whole_avatar_and_not_of_a_part() {
        let is = |names: &[&str], light: Option<&str>, color: Option<&str>| assert_eq!(found(names), (light.map(Into::into), color.map(Into::into)), "{names:?}");
        is(&["ban_emission", "ban_hue", "ban_lightning", "ban_a", "ban_b"], Some("ban_emission"), Some("ban_hue"));
        is(&["emis_tune", "lightning_tune"], Some("emis_tune"), None);
        is(&["emission", "color", "lightning"], Some("emission"), Some("color"));
        is(&["User/Shift/Emission", "User/Shift/Hue"], Some("User/Shift/Emission"), Some("User/Shift/Hue"));
        is(&["glow_control", "RGB"], Some("glow_control"), Some("RGB"));
        is(&["Hue", "Emission Hue"], None, Some("Emission Hue"));
        is(&["Hair_Emission", "Hair_Hue", "Shirt Color", "lightning", "Eye Glow"], None, None);
        is(&["Condom_Hue", "Condom_A", "Condom_B", "Condom_C", "Condom_D"], None, None);
    }

    #[test]
    fn pulses_with_the_heart_and_puts_the_wearers_own_back() {
        let mut r = Rig::new(BAN, |_| ());
        assert!(r.run(5_000, "ban_emission").is_empty(), "nothing to follow yet");
        r.e.status.integrations.heart_rate = Some(110);
        let v = r.run(5_000, "ban_emission");
        assert!(v.iter().any(|v| *v > 0.85) && v.iter().any(|v| *v < 0.3), "{v:?}");
        assert!(v.len() <= 51);
        assert!(r.e.status.integrations.robot.on && r.e.robot_holds("ban_emission") && !r.e.robot_holds("Hat"));
        assert_eq!(r.run(500, "ban_lightning"), [0.0; 0]);
        // Half a turn at most, from the wearer's own.
        assert_eq!(r.e.avatar_value("ban_hue"), Some(Value::Float(0.75)));
        r.e.set_safe_mode(true);
        assert_eq!(r.run(100, "ban_emission"), [0.5]);
        assert_eq!(r.e.avatar_value("ban_hue"), Some(Value::Float(0.5)));
        assert!(!r.e.robot_holds("ban_emission"));
        r.e.set_safe_mode(false);
        assert!(!r.run(1_000, "ban_emission").is_empty());
        let mut out = Vec::new();
        r.e.robot_end(&mut out);
        assert_eq!(out.len(), 2);
    }

    #[test]
    fn never_flashes_more_than_three_times_a_second() {
        for bpm in [60, 119, 121, 180, 240, 400] {
            let mut r = Rig::new(BAN, |_| ());
            r.e.status.integrations.heart_rate = Some(bpm);
            let (mut v, mut flashes) = (Vec::new(), 0);
            for _ in 0..200 {
                r.e.robot_touched();
                v.extend(r.run(50, "ban_emission"));
            }
            let mut high = false;
            for x in v {
                if x > 0.7 && !high {
                    flashes += 1;
                }
                high = if x > 0.7 { true } else if x < 0.5 { false } else { high };
            }
            assert!(flashes <= 31, "{bpm}: {flashes} in ten seconds");
        }
    }

    #[test]
    fn no_single_second_has_more_than_three_flashes() {
        for (bpm, wait) in (50..=240).step_by(7).flat_map(|b| (0..1000).step_by(250).map(move |w| (b, w))) {
            let mut r = Rig::new(BAN, |_| ());
            r.e.status.integrations.heart_rate = Some(bpm);
            r.run(500 + wait, "ban_emission");
            let (mut at, mut high) = (Vec::new(), false);
            for i in 0..200_i64 {
                r.e.robot_touched();
                r.run(50, "ban_emission");
                let x = r.e.avatar_value("ban_emission").unwrap().as_f32();
                if x > 0.7 && !high {
                    at.push(i * 50);
                }
                high = if x > 0.7 { true } else if x < 0.5 { false } else { high };
            }
            let most = at.iter().map(|t| at.iter().filter(|o| (*t..*t + 1000).contains(*o)).count()).max().unwrap_or(0);
            assert!(most <= 3, "{bpm}, {wait}: {most} in one second");
        }
    }

    #[test]
    fn echoes_are_ignored_and_the_wearers_new_choice_is_kept() {
        let mut r = Rig::new(BAN, |s| s.color = false);
        r.e.status.integrations.heart_rate = Some(60);
        let v = r.run(300, "ban_emission");
        r.e.on_param("ban_emission", Value::Float(v[0]));
        assert!(r.run(200, "ban_hue").is_empty());
        r.e.on_param("ban_emission", Value::Int(i32::MAX));
        assert_eq!(r.e.robot.hold.owned(r.e.avatar.as_ref().unwrap(), "ban_emission"), Some(Value::Float(1.0)));
        r.e.on_param("ban_emission", Value::Float(0.07));
        r.e.status.integrations.heart_rate = None;
        let v = r.run(5_000, "ban_emission");
        assert_eq!(v.last(), Some(&0.07));
        assert!(!r.e.status.integrations.robot.on);
    }

    #[test]
    fn blinks_for_a_viewer_and_not_on_other_avatars() {
        let mut r = Rig::new(BAN, |_| ());
        r.e.robot_touched();
        assert_eq!(r.run(100, "ban_emission").first(), Some(&1.0));
        let mut r = Rig::new(&[("Emission", Float)], |_| ());
        r.e.status.integrations.heart_rate = Some(90);
        assert!(r.run(1_000, "Emission").is_empty() && !r.e.robot_words());
        // The wearer says that it is one.
        let mut s = r.e.integrations().clone();
        let id = r.e.avatar.as_ref().unwrap().id.clone();
        s.adult.bodies.insert(id, crate::species::Body { species: Some(crate::species::Species::Robot), ..Default::default() });
        r.e.set_integrations(s);
        assert!(!r.run(1_000, "Emission").is_empty() && r.e.robot_words());
    }

    #[test]
    fn another_species_or_only_a_robots_cock_is_no_robot() {
        let mut r = Rig::new(BAN, |_| ());
        r.e.status.integrations.heart_rate = Some(90);
        assert!(!r.run(1_000, "ban_emission").is_empty() && r.e.robot_words());
        let mut s = r.e.integrations().clone();
        let id = r.e.avatar.as_ref().unwrap().id.clone();
        s.adult.bodies.insert(id, crate::species::Body { species: Some(Species::Canine), ..Default::default() });
        r.e.set_integrations(s);
        assert_eq!(r.run(1_000, "ban_emission"), [0.5], "only the wearer's own comes back");
        assert!(!r.e.robot_words() && !r.e.status.integrations.robot.robot);
        for names in [&[("Robot Cock", Bool), ("Emission", Float)][..], &[("ban_hammer", Bool), ("Emission", Float)]] {
            let mut r = Rig::new(names, |_| ());
            r.e.status.integrations.heart_rate = Some(90);
            assert!(r.run(1_000, "Emission").is_empty(), "{names:?}");
        }
    }

    #[test]
    fn another_avatar_in_between_keeps_the_wearers_own() {
        let mut r = Rig::new(BAN, |_| ());
        r.e.status.integrations.heart_rate = Some(90);
        r.run(1_000, "ban_emission");
        let mut other = wear(&[("Hat", Bool)]);
        other.id = Some("avtr_00000000-0000-0000-0000-0000000000ff".into());
        r.e.on_avatar(other);
        assert!(r.run(500, "ban_emission").is_empty());
        let mut back = wear(BAN);
        back.params[0].value = Some(Value::Float(0.93));
        r.e.on_avatar(back);
        r.e.status.integrations.heart_rate = None;
        assert_eq!(r.run(6_000, "ban_emission").last(), Some(&0.5));
    }

    #[test]
    fn says_it_like_a_machine() {
        assert_eq!(title("Born"), "Unit deployed");
        assert_eq!(body("2 babies. Congratulations!"), "2 units. Congratulations!");
        assert_eq!(body("One baby of yours, born just now."), "One unit of yours, deployed just now.");
    }
}
