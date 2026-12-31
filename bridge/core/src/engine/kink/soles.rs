//! Tickling, and viewers who touch the wearer's feet on a panel. Both fill one ticklish meter; when it is full the
//! wearer laughs. A touch from a panel fades by itself, so it is over when a viewer lets go or leaves.

use nyamote_protocol::kink::{FootTouch, KinkWho, Soles as SolesSeen};

use super::super::{Action, Engine};
use super::{By, KinkSettings};
use crate::feet::Ticklish;
use crate::integrations::xsoverlay::Topic;
use crate::kink::Felt;

/// The newer sensors tell how close a hand is; the older ones only that it is there.
const FINE: [&str; 2] = ["Nyamote/Feet/TickleL", "Nyamote/Feet/TickleR"];
const ROUGH: [&str; 4] = ["Nyamote/Feet/RubL", "Nyamote/Feet/RubR", "Nyamote/Feet/KissL", "Nyamote/Feet/KissR"];
/// A touch from a panel is felt for this long; the next one comes sooner while a finger is down.
const FADES: i64 = 450;
/// The avatar's reaction stays a little longer, so it doesn't flicker.
const REACTS_S: i64 = 1;
/// Toys and avatar while they laugh, unless the wearer picked another time.
const LAUGHS_S: i64 = 4;
/// The stream tickles them this long.
const STREAM: i64 = 8_000;
/// Who touches is told again after this many seconds.
const TOLD_S: i64 = 60;

/// Who tickles, as far as toys care.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Source {
    /// A hand in the game.
    #[default]
    Avatar,
    Panel,
    Stream,
}

#[derive(Debug, Default)]
pub(super) struct Soles {
    meter: Ticklish,
    by: Source,
    /// What a viewer does, and how long it is felt.
    touch: Option<(FootTouch, i64)>,
    stream: Option<i64>,
    /// They laugh until then.
    laugh: Option<i64>,
}

impl Soles {
    pub fn touched(&self) -> Option<FootTouch> {
        self.touch.map(|t| t.0)
    }

    pub fn laughs(&self) -> bool {
        self.laugh.is_some()
    }

    /// In steps of 5 percent.
    pub fn ticklish(&self) -> u8 {
        (self.meter.level() * 20.0).round() as u8 * 5
    }
}

impl Engine {
    /// How ticklish they are now, 0 to 1.
    pub(in crate::engine) fn tickled(&self) -> f64 {
        f64::from(self.kink.feet.soles.meter.level())
    }

    /// A viewer touches a sole on the panel. Everything was checked before.
    pub(super) fn soles_touch(&mut self, out: &mut Vec<Action>, name: &str, how: FootTouch) {
        let now = self.kink.now;
        let react = self.kink_cfg().feet.react.clone();
        self.kink.feet.soles.touch = Some((how, now + FADES));
        if how == FootTouch::Tickle {
            self.kink.feet.soles.meter.hit(now);
            self.kink.feet.soles.by = Source::Panel;
        }
        self.kink_set(&react.param, react.value, REACTS_S, By::Soles);
        if !self.kink.did.get("soles").is_some_and(|t| (0..TOLD_S * 1000).contains(&(now - t))) {
            self.kink.did.insert("soles", now);
            let what = match how {
                FootTouch::Rub => "rubs your feet",
                FootTouch::Tickle => "tickles your feet",
                FootTouch::Kiss => "kisses your feet",
            };
            let text = format!("{name} {what}");
            self.kink.live.last = Some((text.clone(), now));
            self.vr(out, Topic::Kinks, 0, "Your feet", text);
        }
    }

    /// The stream tickles them. False: that is off.
    pub(in crate::engine) fn soles_stream(&mut self) -> bool {
        let on = self.kink_cfg().is(|c| c.feet.on && c.feet.tickle);
        if on {
            self.kink.feet.soles.stream = Some(self.kink.now + STREAM);
        }
        on
    }

    /// `play`: foot play is on and nothing is quiet; `ready`: the avatar's sensors can be read.
    pub(super) fn soles_tick(&mut self, out: &mut Vec<Action>, cfg: &KinkSettings, play: bool, ready: bool, dt: i64, now: i64) {
        let feels = FINE.iter().chain(&ROUGH).map(|n| if ready { self.foot_value(n) } else { 0.0 }).collect::<Vec<_>>();
        let c = &cfg.feet;
        let s = &mut self.kink.feet.soles;
        let holds = |until: i64, most: i64| play && (0..=most).contains(&(until - now));
        s.touch = s.touch.filter(|t| holds(t.1, FADES) && c.panel);
        s.stream = s.stream.filter(|t| holds(*t, STREAM));
        s.laugh = s.laugh.filter(|t| holds(*t, 60_000));
        if s.touch.is_some() {
            self.kink.book.size.soles_ms += dt;
        }
        let s = &mut self.kink.feet.soles;
        if !play || !c.tickle {
            s.meter = Ticklish::default();
            return;
        }
        if s.meter.feel(&feels, now) {
            s.by = Source::Avatar;
        }
        if s.stream.is_some() {
            s.meter.hit(now);
            s.by = Source::Stream;
        }
        if s.meter.step(dt, now) {
            let secs = if c.laugh.param.trim().is_empty() || c.laugh.secs == 0 { LAUGHS_S } else { i64::from(c.laugh.secs.min(30)) };
            (s.laugh, s.stream) = (Some(now + secs * 1000), None);
            self.kink.book.size.laughs = self.kink.book.size.laughs.saturating_add(1);
            self.kink.changed = true;
            self.kink_set(&c.laugh.param, c.laugh.value, secs, By::Soles);
            self.kink_news(out, 0, "You laugh", "Your feet can't take any more.".into());
        }
    }

    /// What toys do for it: how strong, and like what. Viewers and avatars each have their own switch.
    pub(super) fn soles_toys(&self, cfg: &KinkSettings) -> Option<(u8, Felt)> {
        let (s, c) = (&self.kink.feet.soles, &cfg.feet);
        if s.laugh.is_some() {
            return match s.by {
                Source::Avatar => c.toys.then_some((c.power, Felt::Laugh)),
                Source::Panel => c.panel_toys.then_some((c.panel_power, Felt::Laugh)),
                Source::Stream => None,
            };
        }
        let how = s.touched().filter(|_| c.panel_toys)?;
        Some((c.panel_power, match how {
            FootTouch::Rub => Felt::Foot,
            FootTouch::Tickle => Felt::Tickle,
            FootTouch::Kiss => Felt::Kiss,
        }))
    }

    pub(super) fn soles_status(&self, c: &KinkSettings) -> Option<SolesSeen> {
        let f = &c.feet;
        (f.on && f.panel && f.touch != KinkWho::Nobody).then(|| SolesSeen { who: f.touch, ticklish: f.tickle.then(|| self.kink.feet.soles.ticklish()), laughs: self.kink.feet.soles.laughs() })
    }
}
