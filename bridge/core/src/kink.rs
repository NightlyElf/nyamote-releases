//! The Kinks integration: what the wearer picked, and what is kept on this PC between starts. Everything is off
//! until the wearer turns it on.

use std::collections::BTreeMap;

use nyamote_protocol::bridge::ShockAction;
use nyamote_protocol::kink::{KinkWho, SwellPart, MAX_BONDS, MAX_BOND_MIN, MAX_KINK_NAME, MAX_PET_COMMANDS};
use nyamote_protocol::ParamKind;
use serde::{Deserialize, Serialize};

use crate::kinky::{Kinky, KinkyBook};

/// Most trigger words.
pub const MAX_WORDS: usize = 12;
/// The longest trigger word, in characters.
pub const MAX_PHRASE: usize = 40;
/// The longest a command or a trigger word sets something, in seconds.
pub const MAX_SET_S: u16 = 3600;
/// The longest buzz, in seconds.
pub const MAX_BUZZ_S: u8 = 30;
const DAY: i64 = 86_400_000;
const HOUR: f64 = 3_600_000.0;
/// One milking takes this share of all they can hold.
const PULL: f64 = 0.12;
/// Fuller than this, there is something to milk.
const DROP: f64 = 0.01;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KinkSettings {
    pub enabled: bool,
    pub swell: SwellCfg,
    pub milk: MilkCfg,
    pub heat: HeatCfg,
    pub words: WordCfg,
    pub pet: PetCfg,
    pub bonds: BondCfg,
    pub uses: UseCfg,
    pub collar: CollarCfg,
    pub feel: FeelCfg,
    pub pulse: PulseCfg,
    pub ask: AskCfg,
    pub pace: PaceCfg,
    pub care: CareCfg,
    pub grow: GrowCfg,
    pub steps: StepCfg,
    pub feet: FeetCfg,
    pub worship: WorshipCfg,
    pub more: Kinky,
}

impl KinkSettings {
    /// This part is on, and the integration too.
    pub fn is(&self, part: impl Fn(&Self) -> bool) -> bool {
        self.enabled && part(self)
    }

    /// Something that a panel could show.
    pub fn shown(&self) -> bool {
        self.is(|s| s.more.shown() || s.swell.on || s.milk.on || s.heat.on && s.heat.show || s.pet.on || s.bonds.on || s.uses.on && s.uses.show || s.collar.on || s.ask.on || s.care.on || s.steps.on && s.steps.show || s.feet.on && s.feet.panel || s.collar.on && s.worship.on)
    }
}

/// Footsteps around the wearer, and feet on them. Every device has its own switch, as anyone close can set it off.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StepCfg {
    pub on: bool,
    /// Only of people who are bigger than the wearer.
    pub bigger: bool,
    /// Feet on them too.
    pub stomps: bool,
    /// Panels see it.
    pub show: bool,
    #[serde(flatten)]
    pub hurt: Hurt,
}

impl Default for StepCfg {
    fn default() -> Self {
        Self {
            on: false, bigger: true, stomps: true, show: false, hurt: Hurt::default(),
        }
    }
}

/// Devices that anyone close can set off with their avatar: each has its own switch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hurt {
    pub vest: bool,
    pub toys: bool,
    /// Percent of the wearer's maximum.
    pub toys_power: u8,
    pub estim: bool,
    pub estim_power: u8,
    pub shock: bool,
    /// As in [`Deal`].
    pub shocker: String,
    pub act: ShockAction,
    pub power: u8,
    pub ms: u16,
}

impl Default for Hurt {
    fn default() -> Self {
        Self { vest: false, toys: false, toys_power: 50, estim: false, estim_power: 20, shock: false, shocker: String::new(), act: ShockAction::Vibrate, power: 20, ms: 500 }
    }
}

/// Hands and mouths at the wearer's feet, and feet at a cock.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FeetCfg {
    pub on: bool,
    /// It arouses, on avatars with Z Arousal.
    pub arousal: bool,
    pub toys: bool,
    pub power: u8,
    /// Quick touches tickle, and too many make them laugh.
    pub tickle: bool,
    /// What the avatar does while they laugh.
    pub laugh: Set,
    /// Viewers can touch them on the panel.
    pub panel: bool,
    pub touch: KinkWho,
    pub panel_toys: bool,
    pub panel_power: u8,
    pub panel_estim: bool,
    pub panel_estim_power: u8,
    /// What the avatar does while a viewer touches them.
    pub react: Set,
}

impl Default for FeetCfg {
    fn default() -> Self {
        let laugh = Set { secs: 4, ..Set::default() };
        Self {
            on: false, arousal: true, toys: false, power: 50, tickle: true, laugh, panel: false, touch: KinkWho::Collar, panel_toys: false, panel_power: 50,
            panel_estim: false, panel_estim_power: 20, react: Set::default(),
        }
    }
}

/// The holder of the collar tells the wearer to worship someone's feet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorshipCfg {
    pub on: bool,
    pub max_min: u8,
    /// The reward or the punishment comes by itself at the end.
    pub auto: bool,
}

impl Default for WorshipCfg {
    fn default() -> Self {
        Self { on: false, max_min: 10, auto: false }
    }
}

/// What makes the wearer grow, by how many steps of the Height integration. 0: it doesn't.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GrowCfg {
    pub on: bool,
    /// They finish.
    pub came: u8,
    /// They eat or digest someone.
    pub eat: u8,
    /// Every ten headpats.
    pub pats: u8,
    /// Their heart beats faster than `pulse_at`.
    pub pulse: u8,
    pub pulse_at: u16,
    /// A minute of worship at their feet.
    pub worship: u8,
    /// They stomp someone.
    pub stomp: u8,
    /// Toys follow each pulse of a growth spurt, with this percent of the wearer's maximum.
    pub toys: bool,
    pub power: u8,
}

impl Default for GrowCfg {
    fn default() -> Self {
        Self { on: false, came: 1, eat: 1, pats: 1, pulse: 0, pulse_at: 130, worship: 1, stomp: 0, toys: false, power: 50 }
    }
}

/// What viewers do on the Kinks card is felt on toys for a moment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FeelCfg {
    pub on: bool,
    /// Percent of the wearer's maximum for toys.
    pub power: u8,
}

impl Default for FeelCfg {
    fn default() -> Self {
        Self { on: false, power: 40 }
    }
}

/// A fast heart makes milk come in faster and arousal climb higher.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PulseCfg {
    pub on: bool,
    /// Beats per minute at rest.
    pub rest: u16,
}

impl Default for PulseCfg {
    fn default() -> Self {
        Self { on: false, rest: 70 }
    }
}

/// Beats above rest for the full effect, and what that is.
const PULSE_SPAN: f64 = 60.0;
const PULSE_MOST: f64 = 2.5;

impl PulseCfg {
    /// 1 at rest, up to [`PULSE_MOST`].
    pub fn faster(&self, bpm: Option<u16>) -> f64 {
        let over = |b: u16| (f64::from(b) - f64::from(self.rest.clamp(40, 120))) / PULSE_SPAN;
        bpm.filter(|_| self.on).map_or(1.0, |b| 1.0 + over(b).clamp(0.0, 1.0) * (PULSE_MOST - 1.0))
    }
}

/// Asking before finishing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AskCfg {
    pub on: bool,
    /// Who may answer.
    pub who: KinkWho,
    /// What the wearer says to ask. Empty: only the button.
    pub phrase: String,
    /// "Not yet": what is left of the toys, in percent, and for how many minutes.
    pub slow: u8,
    pub slow_min: u8,
    /// "Denied": how many minutes every toy is still.
    pub deny_min: u8,
    /// Finishing without a yes sets off the collar's punishment.
    pub punish: bool,
}

impl Default for AskCfg {
    fn default() -> Self {
        Self { on: false, who: KinkWho::Collar, phrase: "Can I cum".into(), slow: 30, slow_min: 5, deny_min: 5, punish: false }
    }
}

/// The toys ease off when the heart beats too fast, and build up again after.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PaceCfg {
    pub on: bool,
    /// From this many beats per minute on.
    pub line: u16,
    /// What is left of the toys then, in percent.
    pub low: u8,
}

impl Default for PaceCfg {
    fn default() -> Self {
        Self { on: false, line: 130, low: 10 }
    }
}

/// This many beats below the line it goes up again.
const PACE_BACK: u16 = 10;
/// Seconds from everything to nothing, and back.
const PACE_DOWN: f32 = 4.0;
const PACE_UP: f32 = 30.0;

impl PaceCfg {
    /// What is left of the toys, 0 to 1, `secs` after it was `was`. `over`: the heart was too fast last time.
    pub fn step(&self, was: f32, over: &mut bool, bpm: Option<u16>, secs: f32) -> f32 {
        let line = self.line.clamp(80, 200);
        *over = self.on && bpm.is_some_and(|b| if *over { b > line - PACE_BACK } else { b >= line });
        let low = f32::from(self.low.min(90)) / 100.0;
        if *over { (was - secs / PACE_DOWN).max(low).min(was) } else { (was + secs / PACE_UP).min(1.0) }
    }
}

/// When it is over: the toys fade out, and nothing can start for a while.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CareCfg {
    pub on: bool,
    pub minutes: u8,
    /// It begins by itself after the wearer finished.
    pub after: bool,
}

impl Default for CareCfg {
    fn default() -> Self {
        Self { on: false, minutes: 10, after: false }
    }
}

impl CareCfg {
    pub fn ms(&self) -> i64 {
        i64::from(self.minutes.clamp(1, 60)) * 60_000
    }
}

/// What is felt on a toy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Felt {
    Treat,
    Command,
    Pump,
    Milk,
    /// A footstep, and a foot that stays.
    Step,
    Foot,
    /// A pulse of a growth spurt.
    Spurt,
    /// A hand on the butt, and hot wax.
    Slap,
    Wax,
    /// A viewer's finger on a sole, and too much of it.
    Tickle,
    Kiss,
    Laugh,
}

/// How long a toy with air or suction squeezes.
pub const SQUEEZE_MS: i64 = 3_000;

impl Felt {
    /// Each its own: how long, and how strong of what the wearer picked.
    pub fn steps(self) -> &'static [(i64, f32)] {
        match self {
            Self::Treat => &[(200, 1.0), (150, 0.0), (200, 1.0)],
            Self::Command => &[(800, 1.0)],
            Self::Pump => &[(250, 0.4), (250, 0.7), (300, 1.0)],
            Self::Step => &[(300, 1.0)],
            Self::Slap => &[(200, 1.0), (150, 0.3)],
            Self::Wax => &[(150, 0.5), (250, 1.0), (300, 0.4)],
            Self::Spurt => &[(200, 0.6), (300, 1.0), (150, 0.4)],
            Self::Foot => &[(600, 1.0), (400, 0.5)],
            Self::Tickle => &[(100, 1.0), (100, 0.3), (100, 0.8), (100, 0.2)],
            Self::Kiss => &[(300, 0.6), (500, 0.0)],
            Self::Laugh => &[(150, 1.0), (100, 0.2), (150, 0.8), (100, 0.0), (200, 1.0), (150, 0.3)],
            Self::Milk => &[(300, 1.0), (200, 0.3), (300, 1.0), (200, 0.3), (300, 1.0)],
        }
    }

    /// Goes on only while someone is at the feet.
    pub fn feet(self) -> bool {
        matches!(self, Self::Foot | Self::Tickle | Self::Kiss | Self::Laugh)
    }

    pub fn squeezes(self) -> bool {
        matches!(self, Self::Pump | Self::Milk)
    }
}

/// A function that works with air or suction, by the names of Lovense and Intiface.
pub fn squeezer(function: &str) -> bool {
    matches!(function, "Pump" | "Suction" | "Constrict" | "Inflate")
}

/// Belly, breasts or balls swell up and slowly go down.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SwellCfg {
    pub on: bool,
    pub who: KinkWho,
    pub belly: bool,
    pub breasts: bool,
    pub balls: bool,
    /// Percent of the avatar's slider.
    pub max: u8,
    /// Percent for each press.
    pub step: u8,
    /// Minutes from full to normal.
    pub drain_min: u16,
    /// A toy that runs pumps them up.
    pub toys: bool,
    /// So does someone finishing inside.
    pub filled: bool,
}

impl Default for SwellCfg {
    fn default() -> Self {
        Self { on: false, who: KinkWho::Everyone, belly: true, breasts: false, balls: false, max: 100, step: 10, drain_min: 10, toys: false, filled: true }
    }
}

impl SwellCfg {
    pub fn has(&self, part: SwellPart) -> bool {
        match part {
            SwellPart::Belly => self.belly,
            SwellPart::Breasts => self.breasts,
            SwellPart::Balls => self.balls,
        }
    }

    pub fn step(&self) -> f64 {
        f64::from(self.step.clamp(1, 50)) / 100.0
    }
}

/// Milk builds up, and is milked away.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MilkCfg {
    pub on: bool,
    pub who: KinkWho,
    /// Hours from empty to full.
    pub fill_h: u8,
    /// What they hold when full, in ml.
    pub full_ml: u16,
    /// The breasts get bigger with it, up to `max` percent of the slider.
    pub grow: bool,
    pub max: u8,
    /// Twice as fast while pregnant.
    pub pregnant: bool,
    /// Almost full, Thicc Water drips from the breasts now and then.
    pub leak: bool,
    /// Its toggle; empty: found by name.
    pub leak_param: String,
    /// What feels a hand or a mouth at the breasts; empty: that of a system we know.
    pub sensor: String,
}

impl Default for MilkCfg {
    fn default() -> Self {
        Self { on: false, who: KinkWho::Everyone, fill_h: 4, full_ml: 800, grow: true, max: 60, pregnant: true, leak: false, leak_param: String::new(), sensor: String::new() }
    }
}

impl MilkCfg {
    pub fn full(&self) -> f64 {
        f64::from(self.full_ml.clamp(50, 10_000))
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HeatWhen {
    /// The wearer starts it.
    #[default]
    Hand,
    /// Every so many days.
    Every,
    /// In the fertile days of the cycle.
    Cycle,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HeatCfg {
    pub on: bool,
    /// It is called rut.
    pub rut: bool,
    pub when: HeatWhen,
    pub days: u8,
    pub every: u8,
    /// Finishes are bigger, and the wearer is ready again sooner.
    pub more: bool,
    /// Arousal climbs by itself, up to half.
    pub arousal: bool,
    pub show: bool,
    /// Thicc Water drips now and then.
    pub leak: bool,
    pub leak_param: String,
}

impl Default for HeatCfg {
    fn default() -> Self {
        Self { on: false, rut: false, when: HeatWhen::Hand, days: 3, every: 28, more: true, arousal: true, show: true, leak: false, leak_param: String::new() }
    }
}

/// A parameter that is set for a while.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Set {
    pub param: String,
    /// For a toggle, above a half is on.
    pub value: f32,
    /// 0: until it is said again, or the next command.
    pub secs: u16,
}

impl Default for Set {
    fn default() -> Self {
        Self { param: String::new(), value: 1.0, secs: 30 }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WordCfg {
    pub on: bool,
    pub list: Vec<Word>,
}

/// Something the wearer says, and what it does. Only their own microphone counts.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Word {
    pub phrase: String,
    pub does: WordDoes,
    pub set: Set,
    /// Percent and seconds, for a buzz.
    pub power: u8,
    pub secs: u8,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WordDoes {
    /// The safeword: Safety mode goes on, and everything here lets go.
    #[default]
    Stop,
    /// Everything that is locked on comes off.
    Free,
    Set,
    Buzz,
    /// The stream has a break, or goes on.
    Break,
    /// Aftercare begins.
    Care,
    /// They sink into a trance, and wake up from it.
    Trance,
    Wake,
}

impl WordCfg {
    /// What to listen for, in the order of the list: tidied, and empty where there is nothing to say.
    pub fn phrases(&self) -> Vec<String> {
        self.list.iter().take(MAX_WORDS).map(|w| said(&w.phrase)).collect()
    }
}

/// As the recogniser writes it: small letters, single spaces, no marks but an apostrophe.
pub fn said(s: &str) -> String {
    let s: String = s.to_lowercase().replace('’', "'").chars().map(|c| if c.is_alphanumeric() || c == '\'' { c } else { ' ' }).collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_PHRASE).collect::<String>().trim().to_owned()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PetCfg {
    pub on: bool,
    pub who: KinkWho,
    /// What they are called.
    pub name: String,
    pub list: Vec<PetCommand>,
    /// Headpats from other avatars count as treats.
    pub pats: bool,
}

impl Default for PetCfg {
    fn default() -> Self {
        let list = ["Sit", "Kneel", "Beg", "Roll over", "Speak", "Come here"];
        let list = list.into_iter().zip(1..).map(|(n, id)| PetCommand { id, name: n.into(), set: Set::default() }).collect();
        Self { on: false, who: KinkWho::Everyone, name: String::new(), list, pats: true }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PetCommand {
    pub id: u32,
    pub name: String,
    /// May be nothing: the wearer is told, and does it themself.
    pub set: Set,
}

impl PetCfg {
    pub fn commands(&self) -> impl Iterator<Item = &PetCommand> {
        self.list.iter().filter(|c| !tidy(&c.name).is_empty()).take(MAX_PET_COMMANDS)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BondCfg {
    pub on: bool,
    pub who: KinkWho,
    pub list: Vec<BondItem>,
    /// Locking one on adds the same time to the wearer's real lock. Getting out in game never opens that.
    pub real: bool,
}

impl Default for BondCfg {
    fn default() -> Self {
        Self { on: false, who: KinkWho::Collar, list: Vec::new(), real: false }
    }
}

/// Cuffs, a gag, a blindfold: something on the avatar that can be locked on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BondItem {
    pub id: u32,
    pub name: String,
    pub param: String,
    pub value: f32,
    pub max_min: u16,
    /// What else has to be set with it, as in systems with a switch and a number for the pose.
    pub more: Vec<Also>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Also {
    pub param: String,
    pub value: f32,
}

/// Most of them.
pub const MAX_ALSO: usize = 7;

impl Default for BondItem {
    fn default() -> Self {
        Self { id: 0, name: String::new(), param: String::new(), value: 1.0, max_min: 15, more: Vec::new() }
    }
}

impl BondItem {
    /// Everything it sets. The first is what it can't do without.
    pub fn sets(&self) -> impl Iterator<Item = (&str, f32)> {
        std::iter::once((self.param.as_str(), self.value)).chain(self.more.iter().take(MAX_ALSO).map(|m| (m.param.as_str(), m.value)))
    }

    pub fn max(&self) -> u16 {
        self.max_min.clamp(1, MAX_BOND_MIN)
    }
}

impl BondCfg {
    pub fn items(&self) -> impl Iterator<Item = &BondItem> {
        self.list.iter().filter(|b| !tidy(&b.name).is_empty() && !b.param.trim().is_empty()).take(MAX_BONDS)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UseWhat {
    /// Someone finished inside.
    #[default]
    Came,
    /// Someone was inside.
    Visit,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UseCfg {
    pub on: bool,
    pub count: UseWhat,
    /// The marks on the avatar: a number, or the first toggle of a series. Empty: found by name.
    pub param: String,
    /// A slider is full at this many.
    pub full: u16,
    /// The marks wash off every day.
    pub daily: bool,
    pub show: bool,
}

impl Default for UseCfg {
    fn default() -> Self {
        Self { on: false, count: UseWhat::Came, param: String::new(), full: 10, daily: false, show: true }
    }
}

/// What the holder's buttons do.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CollarCfg {
    pub on: bool,
    pub reward: Deal,
    pub punish: Deal,
}

impl Default for CollarCfg {
    fn default() -> Self {
        Self { on: false, reward: Deal { buzz: 40, buzz_s: 5, ..Deal::default() }, punish: Deal::default() }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Deal {
    /// Percent of the wearer's maximum for toys; 0 is none.
    pub buzz: u8,
    pub buzz_s: u8,
    /// One of the wearer's saved patterns, in place of a steady buzz; 0 is none.
    pub pattern: i64,
    /// One of the shockers viewers may see; empty is none. Its own limits hold.
    pub shocker: String,
    pub act: ShockAction,
    pub power: u8,
    pub ms: u16,
    /// Percent of the wearer's maximum on each channel of the e-stim box; 0 is none.
    pub estim: u8,
    pub estim_s: u8,
    /// Minutes on the wearer's timed lock; below zero is time off. Its own limits hold.
    pub lock_min: i16,
}

impl Default for Deal {
    fn default() -> Self {
        Self { buzz: 0, buzz_s: 5, pattern: 0, shocker: String::new(), act: ShockAction::Vibrate, power: 20, ms: 1000, estim: 0, estim_s: 3, lock_min: 0 }
    }
}

impl Deal {
    pub fn any(&self) -> bool {
        self.buzz > 0 || self.estim > 0 || !self.shocker.trim().is_empty() || self.lock_min != 0
    }
}

/// A name as panels show it.
pub fn tidy(s: &str) -> String {
    let s: String = s.chars().filter(|c| !c.is_control()).collect();
    s.trim().chars().take(MAX_KINK_NAME).collect::<String>().trim().to_owned()
}

/// What is kept between starts, on this PC.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Book {
    /// How swollen each part is, 0 to 1 of the wearer's maximum.
    pub swell: BTreeMap<SwellPart, f64>,
    /// Milk they hold now, in ml.
    pub milk: f64,
    pub milked_ml: f64,
    pub milkings: u32,
    /// When all of it was last brought up to date, in ms.
    pub at: i64,
    /// When the last heat began, and whether the wearer ended it early.
    pub heat_from: Option<i64>,
    pub heat_over: bool,
    pub treats: u32,
    pub commands: u32,
    pub marks: u32,
    pub used: u32,
    /// The day the marks are from.
    pub marks_day: i32,
    pub size: SizeStats,
    pub more: KinkyBook,
}

/// From this tall on they are a giant, and up to this they are tiny, in metres.
pub const GIANT: f32 = 3.0;
pub const TINY: f32 = 0.5;

/// How big and small they were, and what feet did.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SizeStats {
    /// In metres; 0 before VRChat told any.
    pub tallest: f32,
    pub smallest: f32,
    pub giant_ms: i64,
    pub tiny_ms: i64,
    /// Steps they grew by themselves.
    pub grown: u32,
    /// Footsteps felt, stomps they got and gave, and how long they were under a foot at most.
    pub steps: u32,
    pub stomped: u32,
    pub stomping: u32,
    pub trapped_ms: i64,
    /// Someone at their feet, and a foot at a cock, whoever's.
    pub feet_ms: i64,
    pub footjob_ms: i64,
    /// Time at someone's feet while they were told to.
    pub worship_ms: i64,
    /// Size stages that started, and pulses of growth spurts.
    pub stages: u32,
    pub spurts: u32,
    /// How often they were tickled until they laughed.
    pub laughs: u32,
    /// Orders they followed for half of the time or more.
    pub orders: u32,
    /// Viewers at their feet on a panel.
    pub soles_ms: i64,
    /// What was reached, and when.
    pub awards: BTreeMap<String, i64>,
}

impl SizeStats {
    /// They are this tall for so long.
    pub fn tall(&mut self, m: f32, ms: i64) {
        if !m.is_finite() || m <= 0.0 {
            return;
        }
        self.tallest = self.tallest.max(m);
        self.smallest = if self.smallest > 0.0 { self.smallest.min(m) } else { m };
        if m >= GIANT {
            self.giant_ms += ms;
        } else if m <= TINY {
            self.tiny_ms += ms;
        }
    }

    fn reached(&self) -> impl Iterator<Item = &'static SizeAward> + '_ {
        SIZE_AWARDS.iter().filter(|a| !self.awards.contains_key(a.id) && (a.have)(self) >= a.need)
    }

    pub fn would_earn(&self) -> bool {
        self.reached().next().is_some()
    }

    /// Awards reached now that weren't before.
    pub fn earn(&mut self, now: i64) -> Vec<&'static SizeAward> {
        let new: Vec<_> = self.reached().collect();
        self.awards.extend(new.iter().map(|a| (a.id.to_owned(), now)));
        new
    }

    /// Nothing sensible is lost when a file was changed by hand.
    fn mend(&mut self) {
        for m in [&mut self.tallest, &mut self.smallest] {
            *m = if m.is_finite() { m.max(0.0) } else { 0.0 };
        }
    }
}

/// Something to reach. `have` counts the same thing as `need`.
pub struct SizeAward {
    pub id: &'static str,
    pub name: &'static str,
    pub hint: &'static str,
    need: u64,
    unit: &'static str,
    have: fn(&SizeStats) -> u64,
}

const fn award(id: &'static str, name: &'static str, hint: &'static str, need: u64, unit: &'static str, have: fn(&SizeStats) -> u64) -> SizeAward {
    SizeAward { id, name, hint, need, unit, have }
}

/// Most of them need our Unity package.
pub const SIZE_AWARDS: [SizeAward; 17] = [
    award("growth", "Growth spurt", "Grow 10 steps by yourself.", 10, "", |s| s.grown.into()),
    award("giant", "Above the clouds", "Be 10 m tall.", 10, "m", |s| (s.tallest + 0.005) as u64),
    award("giant_hour", "Skyscraper", "Spend an hour as a giant.", 60, "min", |s| secs(s.giant_ms) / 60),
    award("tiny", "Pocket size", "Be 20 cm or smaller.", 1, "", |s| u64::from(s.smallest > 0.0 && s.smallest < 0.205)),
    award("tiny_hour", "Small world", "Spend an hour tiny.", 60, "min", |s| secs(s.tiny_ms) / 60),
    award("steps", "The ground shakes", "Feel 100 footsteps.", 100, "", |s| s.steps.into()),
    award("stomped", "Flat", "Get stomped 10 times.", 10, "", |s| s.stomped.into()),
    award("trapped", "Under the sole", "Stay under a foot for a minute.", 60, "s", |s| secs(s.trapped_ms)),
    award("stomping", "Watch your step", "Stomp on 10 people.", 10, "", |s| s.stomping.into()),
    award("feet", "Pampered", "Have your feet rubbed for 10 minutes.", 10, "min", |s| secs(s.feet_ms) / 60),
    award("worship", "Devoted", "Worship for 30 minutes.", 30, "min", |s| secs(s.worship_ms) / 60),
    award("stages", "New shape", "Reach 10 size stages.", 10, "", |s| s.stages.into()),
    award("spurts", "Growing pains", "Grow in 50 spurts.", 50, "", |s| s.spurts.into()),
    award("laugh", "Ticklish", "Get tickled until you laugh.", 1, "", |s| s.laughs.into()),
    award("laughs", "No mercy", "Laugh 25 times.", 25, "", |s| s.laughs.into()),
    award("orders", "Good manners", "Follow 5 worship orders.", 5, "", |s| s.orders.into()),
    award("soles", "Fan favourite", "Have viewers at your feet for 10 minutes.", 10, "min", |s| secs(s.soles_ms) / 60),
];

/// The sizes as the Stats page shows them.
#[derive(Debug, Clone, Serialize)]
pub struct SizeView {
    #[serde(flatten)]
    pub stats: SizeStats,
    pub list: Vec<SizeAwardView>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SizeAwardView {
    pub id: &'static str,
    pub name: &'static str,
    pub hint: &'static str,
    /// When; `None`: not yet.
    pub at: Option<i64>,
    pub step: Option<crate::diary::Step>,
}

impl SizeView {
    pub fn of(s: &SizeStats) -> Self {
        let list = SIZE_AWARDS.iter().map(|a| SizeAwardView { id: a.id, name: a.name, hint: a.hint, at: s.awards.get(a.id).copied(), step: crate::diary::Step::of((a.have)(s), a.need, a.unit) }).collect();
        Self { stats: s.clone(), list }
    }
}

fn secs(ms: i64) -> u64 {
    ms.max(0) as u64 / 1000
}

impl Book {
    pub fn load(path: &std::path::Path) -> Self {
        let Ok(text) = std::fs::read_to_string(path) else { return Self::default() };
        let mut b: Self = serde_json::from_str(&text).unwrap_or_else(|e| {
            tracing::warn!("the kinks file is unreadable: {e}");
            // Keep what is there for a look, instead of writing over it.
            let _ = std::fs::rename(path, path.with_extension("broken.json"));
            Self::default()
        });
        for v in b.swell.values_mut().chain([&mut b.milk, &mut b.milked_ml]) {
            *v = if v.is_finite() { v.max(0.0) } else { 0.0 };
        }
        b.size.mend();
        b
    }

    pub fn save(&self, path: &std::path::Path) -> anyhow::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec(self)?)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
        }
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    /// Time goes by: the swelling goes down, the milk comes in (`faster` than usual with a racing heart), and a toy
    /// that runs (`toy`, 0 to 1) pumps.
    pub fn pass(&mut self, cfg: &KinkSettings, pregnant: bool, faster: f64, toy: f32, now: i64) {
        // A clock that was set back changes nothing.
        let ms = if self.at == 0 { 0 } else { (now - self.at).max(0) };
        self.at = now;
        self.more.pass(&cfg.more, ms, now);
        let min = ms as f64 / 60_000.0;
        let s = &cfg.swell;
        for part in SwellPart::ALL {
            let on = cfg.is(|c| c.swell.on) && s.has(part);
            let v = self.swell.get(&part).copied().unwrap_or(0.0);
            // At its strongest a toy fills them in about five minutes.
            let pump = if on && s.toys && toy > 0.0 { f64::from(toy.min(1.0)) * 0.2 * min.min(1.0) } else { 0.0 };
            let drain = if pump > 0.0 { 0.0 } else { min / f64::from(s.drain_min.clamp(1, 720)) };
            let to = if on { (v + pump - drain).clamp(0.0, 1.0) } else { 0.0 };
            if to > 0.0 {
                self.swell.insert(part, to);
            } else {
                self.swell.remove(&part);
            }
        }
        if cfg.is(|c| c.milk.on) {
            let m = &cfg.milk;
            let rate = m.full() / (f64::from(m.fill_h.clamp(1, 72)) * HOUR) * if pregnant && m.pregnant { 2.0 } else { 1.0 } * faster;
            self.milk = (self.milk + rate * ms as f64).min(m.full());
        }
    }

    pub fn swell(&mut self, cfg: &SwellCfg, part: SwellPart, by: f64) {
        if cfg.has(part) {
            let v = self.swell.entry(part).or_insert(0.0);
            *v = (*v + by).clamp(0.0, 1.0);
        }
    }

    pub fn full(&self, cfg: &MilkCfg) -> f64 {
        (self.milk / cfg.full()).clamp(0.0, 1.0)
    }

    /// Some milk: how much, in ml. `None`: they are empty.
    pub fn pull(&mut self, cfg: &MilkCfg) -> Option<f64> {
        if self.full(cfg) < DROP {
            return None;
        }
        let ml = (cfg.full() * PULL).min(self.milk);
        self.milk -= ml;
        self.milked_ml += ml;
        self.milkings = self.milkings.saturating_add(1);
        Some(ml)
    }

    /// Whether it is on now. In `Every` a new one begins by itself. `fertile`: the cycle says so.
    pub fn heat(&mut self, cfg: &HeatCfg, fertile: bool, now: i64) -> bool {
        let long = i64::from(cfg.days.clamp(1, 14)) * DAY;
        if cfg.when == HeatWhen::Cycle {
            return fertile;
        }
        // Set back, the clock would keep them in heat for long.
        if self.heat_from.is_some_and(|t| t > now + DAY) {
            self.heat_from = None;
        }
        if cfg.when == HeatWhen::Every {
            let every = (i64::from(cfg.every.clamp(2, 120)) * DAY).max(long + DAY);
            if self.heat_from.is_none_or(|t| now - t >= every) {
                (self.heat_from, self.heat_over) = (Some(now), false);
            }
        }
        !self.heat_over && self.heat_from.is_some_and(|t| now - t < long)
    }

    /// One more. The marks of another day are gone first, when the wearer wants that.
    pub fn used(&mut self, day: i32) {
        self.marks = self.marks.saturating_add(1);
        self.used = self.used.saturating_add(1);
        self.marks_day = day;
    }
}

/// Words that say it is for marks on the body.
const MARKS: &[&str] = &["tally", "tallies", "tallymarks", "bodywriting", "usecounter"];

/// The avatar's own marks: one number, or a series of toggles in the order of their numbers.
pub fn marks<'a>(pick: &str, params: impl Iterator<Item = (&'a str, nyamote_protocol::ParamKind)>) -> Vec<String> {
    use nyamote_protocol::ParamKind::Bool;
    let all: Vec<_> = params.collect();
    // `Tally 03` is `Tally ` and 3.
    let split = |n: &str| {
        let stem = n.trim_end_matches(|c: char| c.is_ascii_digit());
        (stem.to_owned(), n[stem.len()..].parse::<u32>().ok())
    };
    let first = match pick.trim() {
        "" => {
            let fits = |n: &str| {
                let plain: String = n.to_lowercase().chars().filter(char::is_ascii_alphabetic).collect();
                MARKS.iter().any(|m| plain.contains(m))
            };
            // A number before a series of toggles.
            all.iter().filter(|(n, _)| fits(n)).min_by_key(|(n, k)| (*k == Bool, split(n).1, *n))
        }
        pick => all.iter().find(|(n, _)| *n == pick).or_else(|| all.iter().find(|(n, _)| crate::engine::plain(n) == crate::engine::plain(pick))),
    };
    let Some((name, kind)) = first else { return Vec::new() };
    let (stem, Some(_)) = split(name) else { return vec![(*name).to_owned()] };
    if *kind != Bool {
        return vec![(*name).to_owned()];
    }
    let mut series: Vec<(u32, String)> = all
        .iter()
        .filter(|(_, k)| *k == Bool)
        .filter_map(|(n, _)| match split(n) {
            (s, Some(i)) if s == stem => Some((i, (*n).to_owned())),
            _ => None,
        })
        .collect();
    series.sort();
    series.into_iter().map(|s| s.1).collect()
}

/// Things to be locked in, by a word in the name of their toggle. The first that fits counts.
const BONDAGE: &[(&str, &[&str])] = &[
    ("Blindfold", &["blindfold", "blindfolds"]),
    ("Gag", &["gag", "gagball", "ballgag", "gagharness", "clothgag", "ringgag", "bitgag", "tapegag"]),
    ("Muzzle", &["muzzle", "muzzles"]),
    ("Straitjacket", &["straitjacket", "straightjacket"]),
    ("Armbinder", &["armbinder", "armbinders", "monoglove"]),
    ("Mitts", &["bondagemitts", "bondagemittens", "fistmitts"]),
    ("Spreader bar", &["spreader", "spreaderbar"]),
    ("Pet suit", &["petsuit"]),
    ("Chastity", &["chastity", "chastitycage", "chastitybelt"]),
    ("Shackles", &["shackle", "shackles"]),
    ("Cuffs", &["cuff", "cuffs", "handcuff", "handcuffs", "wristcuffs", "anklecuffs", "legcuffs", "armcuffs"]),
    ("Ropes", &["rope", "ropes", "shibari", "hogtie"]),
    ("Harness", &["harness"]),
    ("Bondage", &["bondage", "restraints", "restrained"]),
];
/// With one of these it is about the thing, and doesn't put it on.
const NOT_ON: &[&str] = &["hue", "color", "colour", "glow", "size", "tag", "grab", "grabbed", "angle", "stretch", "sound", "flash", "physbone", "menu", "tighten", "reset"];
/// The same in Japanese, where a name has no spaces to split it at: many systems are from Booth.
const BONDAGE_JA: &[(&str, &[&str])] = &[
    ("Blindfold", &["目隠し", "アイマスク"]),
    ("Gag", &["口枷", "猿轡", "猿ぐつわ", "ボールギャグ", "ギャグ"]),
    ("Chastity", &["貞操帯"]),
    ("Shackles", &["足枷", "足かせ"]),
    ("Cuffs", &["手錠", "手枷", "手かせ"]),
    ("Ropes", &["縄", "緊縛"]),
    ("Bondage", &["拘束"]),
];
const NOT_ON_JA: &[&str] = &["色", "音", "サイズ", "長さ", "太さ", "位置", "鍵"];

/// Most the window offers.
const MAX_FINDS: usize = 12;

/// Something on the avatar that can be locked on, ready for the list.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Find {
    pub name: &'static str,
    pub param: String,
    pub value: f32,
    pub more: Vec<Also>,
}

/// The poses of BindSystem by their number. 0 is free.
const BIND_POSES: [&str; 8] =
    ["Feet", "Hands", "Hands and feet", "Hands behind back", "Hands and feet behind", "Hands and feet, sitting", "Feet on a bar", "Hands, feet on a bar"];
const BIND: [&str; 2] = ["BindSystem_Mode", "BindSystem_Enabled"];

/// Systems whose names don't say what they do: what they are called on Home, their toggle, and what it puts on.
const KNOWN: &[(&str, &str, &str)] = &[
    ("CHIRP collar", "CHIRP_collar", "Collar"),
    ("CHIRP collar", "CHIRP_leash", "Leash"),
    ("Avatar Leash System", "AvatarLeash/Enable", "Leash"),
];

/// Everything on the avatar that can be locked on: systems we know first, then by name.
pub fn finds<'a>(params: impl Iterator<Item = (&'a str, ParamKind)> + Clone) -> Vec<Find> {
    let named = |want: &str, kind| params.clone().find(|(n, k)| *k == kind && crate::engine::plain(n) == want).map(|(n, _)| n.to_owned());
    let one = |name, param| Find { name, param, value: 1.0, more: Vec::new() };
    let mut all = Vec::new();
    if let (Some(mode), Some(on)) = (named(BIND[0], ParamKind::Int), named(BIND[1], ParamKind::Bool)) {
        let pose = |(i, name): (usize, &&'static str)| Find { name, param: mode.clone(), value: (i + 1) as f32, more: vec![Also { param: on.clone(), value: 1.0 }] };
        all.extend(BIND_POSES.iter().enumerate().map(pose));
    }
    all.extend(KNOWN.iter().filter_map(|(_, param, name)| Some(one(*name, named(param, ParamKind::Bool)?))));
    all.extend(bondage(params.clone().filter(|p| p.1 == ParamKind::Bool).map(|p| p.0)).into_iter().map(|(name, param)| one(name, param)));
    all
}

/// Milk systems, each by two parameters of its own.
const MILK: &[(&str, [&str; 2])] = &[
    ("Milk Addict", ["GN_MilkL_Gauge", "GN_MilkR_Gauge"]),
    ("Preg OSC milk", ["Lactating", "AllowLactate"]),
    ("Dragon's Milk", ["MilkiesL", "MilkiesR"]),
    ("ZealotDKD", ["Milkon", "MilkSystem"]),
];

pub fn milk_systems<'a>(params: impl Iterator<Item = &'a str>) -> Vec<&'static str> {
    let all: std::collections::HashSet<&str> = params.map(crate::engine::plain).collect();
    MILK.iter().filter(|(_, l)| l.iter().all(|n| all.contains(n))).map(|m| m.0).collect()
}

/// The names of the systems we know that are on the avatar.
pub fn systems<'a>(params: impl Iterator<Item = (&'a str, ParamKind)> + Clone) -> Vec<&'static str> {
    let has = |want: &str, kind| params.clone().any(|(n, k)| k == kind && crate::engine::plain(n) == want);
    let bind = (has(BIND[0], ParamKind::Int) && has(BIND[1], ParamKind::Bool)).then_some("BindSystem");
    bind.into_iter().chain(KNOWN.iter().filter(|(_, p, _)| has(p, ParamKind::Bool)).map(|k| k.0)).chain(milk_systems(params.clone().map(|p| p.0))).collect()
}

/// Toggles that look like bondage: what each is called, and the parameter.
pub fn bondage<'a>(toggles: impl Iterator<Item = &'a str>) -> Vec<(&'static str, String)> {
    let mut all: Vec<_> = toggles
        .filter_map(|name| {
            let words = nyamote_protocol::prefabs::words(crate::engine::plain(name));
            // BindSystem's own switches: `Rope` only changes how it looks.
            if crate::engine::plain(name).starts_with("BindSystem_") {
                return None;
            }
            if words.iter().any(|w| NOT_ON.contains(&w.as_str())) {
                return None;
            }
            if let Some((what, _)) = BONDAGE_JA.iter().find(|(_, f)| f.iter().any(|w| name.contains(w))) {
                return (!NOT_ON_JA.iter().any(|w| name.contains(w))).then(|| (*what, name.to_owned()));
            }
            // `Pet Suit` and `Straight Jacket` are one word here.
            let pairs: Vec<String> = words.windows(2).map(|w| w.concat()).collect();
            let has = |f: &[&str]| words.iter().chain(&pairs).any(|w| f.contains(&w.as_str()));
            BONDAGE.iter().find(|(_, f)| has(f)).map(|(what, _)| (*what, name.to_owned()))
        })
        .collect();
    all.sort_by_key(|(what, name)| (BONDAGE.iter().position(|b| b.0 == *what), name.clone()));
    all.truncate(MAX_FINDS);
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use nyamote_protocol::ParamKind::{Bool, Float, Int};

    const T0: i64 = 1_790_000_000_000;
    const MIN: i64 = 60_000;

    fn on() -> KinkSettings {
        let mut s = KinkSettings { enabled: true, ..Default::default() };
        (s.swell.on, s.milk.on) = (true, true);
        s
    }

    #[test]
    fn everything_starts_off() {
        let s = KinkSettings::default();
        assert!(!s.shown() && ![s.swell.on, s.milk.on, s.heat.on, s.words.on, s.pet.on, s.bonds.on, s.uses.on, s.collar.on, s.ask.on, s.ask.punish, s.pace.on, s.care.on, s.care.after].contains(&true));
        assert!(![s.feel.on, s.pulse.on, s.milk.leak, s.heat.leak, s.bonds.real].contains(&true) && s.collar.reward.estim + s.collar.punish.estim == 0);
        assert_eq!(s.bonds.who, KinkWho::Collar, "being locked in something is for one person, until the wearer says so");
        assert_eq!(serde_json::from_str::<KinkSettings>("{}").unwrap(), s);
        let old: KinkSettings = serde_json::from_str(r#"{"enabled":true,"collar":{"on":true,"leash":true}}"#).unwrap();
        assert!(old.enabled && old.collar.on, "settings from when the holder could pull the leash still load");
        let on = KinkSettings { uses: UseCfg { on: true, ..Default::default() }, ..Default::default() };
        assert!(!on.shown(), "not without the integration");
    }

    #[test]
    fn finds_bondage_by_name() {
        let all = [
            "Hoodie", "Hood", "MuzzleFlash", "Collar Hue", "HeadAcc/Blindfold", "BallGag", "Deco_Cuff", "VF12_Shackles", "Cuffs Color", "Pet Suit",
            "Leash_IsGrabbed", "Gaggle", "Scuff", "RED Bondage", "Europe", "Hand Cuffs/Tighten",
        ];
        let found = bondage(all.into_iter());
        let found: Vec<(&str, &str)> = found.iter().map(|(a, b)| (*a, b.as_str())).collect();
        assert_eq!(found, [
            ("Blindfold", "HeadAcc/Blindfold"), ("Gag", "BallGag"), ("Pet suit", "Pet Suit"), ("Shackles", "VF12_Shackles"), ("Cuffs", "Deco_Cuff"), ("Bondage", "RED Bondage"),
        ]);
        let ja = bondage(["手錠", "手錠の色", "拘束/目隠し", "HandCuff", "ギャラリー"].into_iter());
        assert_eq!(ja.iter().map(|f| f.1.as_str()).collect::<Vec<_>>(), ["拘束/目隠し", "HandCuff", "手錠"]);
        let many: Vec<String> = (0..99).map(|i| format!("Cuffs {i}")).collect();
        assert_eq!(bondage(many.iter().map(String::as_str)).len(), MAX_FINDS);
    }

    #[test]
    fn knows_systems_by_their_parameters() {
        let all = [
            ("BindSystem_Mode", Int), ("BindSystem_Enabled", Bool), ("BindSystem_Rope", Bool), ("BindSystem_LockHip", Bool), ("BindSystem_SeekVal", Float),
            ("VF3_CHIRP_collar", Bool), ("CHIRP_leash", Bool), ("AvatarLeash/Enable", Bool), ("AvatarLeash/Scale", Float), ("Ball Gag", Bool), ("Gag Blend", Float),
        ];
        let found = finds(all.into_iter());
        assert_eq!(found.iter().map(|f| (f.param.as_str(), f.value)).collect::<Vec<_>>(), [
            ("BindSystem_Mode", 1.0), ("BindSystem_Mode", 2.0), ("BindSystem_Mode", 3.0), ("BindSystem_Mode", 4.0), ("BindSystem_Mode", 5.0), ("BindSystem_Mode", 6.0),
            ("BindSystem_Mode", 7.0), ("BindSystem_Mode", 8.0), ("VF3_CHIRP_collar", 1.0), ("CHIRP_leash", 1.0), ("AvatarLeash/Enable", 1.0), ("Ball Gag", 1.0),
        ]);
        assert!(found[..8].iter().all(|f| f.more == [Also { param: "BindSystem_Enabled".into(), value: 1.0 }] && tidy(f.name) == f.name));
        assert_eq!(systems(all.into_iter()), ["BindSystem", "CHIRP collar", "CHIRP collar", "Avatar Leash System"]);
        // Half of it is something else.
        let half = [("BindSystem_Mode", Bool), ("BindSystem_Enabled", Bool), ("BindSystem_Rope", Bool), ("AvatarLeash/Scale", Float)];
        assert!(finds(half.into_iter()).is_empty() && systems(half.into_iter()).is_empty());
    }

    #[test]
    fn a_racing_heart_hurries_the_milk() {
        let mut p = PulseCfg::default();
        assert_eq!(p.faster(Some(190)), 1.0, "off");
        p.on = true;
        assert_eq!([None, Some(0), Some(70), Some(100), Some(130), Some(250)].map(|b| p.faster(b)), [1.0, 1.0, 1.0, 1.75, 2.5, 2.5]);
        let (mut b, s) = (Book::default(), on());
        b.pass(&s, false, 2.5, 0.0, T0);
        b.pass(&s, false, 2.5, 0.0, T0 + 60 * MIN);
        assert!((b.milk - 500.0).abs() < 1e-6);
    }

    #[test]
    fn toys_ease_off_with_a_fast_heart() {
        let mut c = PaceCfg { low: 20, ..Default::default() };
        let mut over = false;
        assert_eq!(c.step(1.0, &mut over, Some(200), 1.0), 1.0, "off");
        c.on = true;
        assert_eq!(c.step(1.0, &mut over, Some(129), 1.0), 1.0);
        let mut v = c.step(1.0, &mut over, Some(130), 1.0);
        assert_eq!((v, over), (0.75, true));
        for _ in 0..9 {
            v = c.step(v, &mut over, Some(125), 1.0);
        }
        assert_eq!(v, 0.2, "still too fast, and never under what they set");
        v = c.step(v, &mut over, Some(120), 3.0);
        assert!((v - 0.3).abs() < 1e-6 && !over, "slowly up again");
        assert_eq!(c.step(v, &mut over, None, 60.0), 1.0, "without a pulse it does nothing");
        assert_eq!(c.step(0.1, &mut over, Some(190), 1.0), 0.1, "it never makes a toy stronger");
    }

    #[test]
    fn swelling_goes_down_by_itself() {
        let (mut b, mut s) = (Book::default(), on());
        b.pass(&s, false, 1.0, 0.0, T0);
        b.swell(&s.swell, SwellPart::Belly, 0.5);
        b.swell(&s.swell, SwellPart::Balls, 0.5);
        assert_eq!(b.swell.len(), 1, "the balls are off");
        b.pass(&s, false, 1.0, 0.0, T0 + 2 * MIN);
        assert!((b.swell[&SwellPart::Belly] - 0.3).abs() < 1e-9);
        b.pass(&s, false, 1.0, 0.0, T0 - 90 * MIN);
        assert!((b.swell[&SwellPart::Belly] - 0.3).abs() < 1e-9, "the clock was set back");
        b.swell(&s.swell, SwellPart::Belly, 9.0);
        assert_eq!(b.swell[&SwellPart::Belly], 1.0);
        s.swell.toys = true;
        b.swell.insert(SwellPart::Belly, 0.2);
        b.pass(&s, false, 1.0, 1.0, T0 - 89 * MIN);
        assert!((b.swell[&SwellPart::Belly] - 0.4).abs() < 1e-9, "a toy pumps");
        s.swell.on = false;
        b.pass(&s, false, 1.0, 0.0, T0);
        assert!(b.swell.is_empty());
    }

    #[test]
    fn milk_comes_in_and_is_milked() {
        let (mut b, s) = (Book::default(), on());
        assert_eq!(b.pull(&s.milk), None);
        b.pass(&s, false, 1.0, 0.0, T0);
        b.pass(&s, false, 1.0, 0.0, T0 + 60 * MIN);
        assert!((b.milk - 200.0).abs() < 1e-6);
        b.pass(&s, true, 1.0, 0.0, T0 + 90 * MIN);
        assert!((b.milk - 400.0).abs() < 1e-6, "twice as fast");
        assert!((b.pull(&s.milk).unwrap() - 96.0).abs() < 1e-6);
        b.pass(&s, false, 1.0, 0.0, T0 + 99_999 * MIN);
        assert_eq!(b.milk, 800.0, "no more than full");
        let n = std::iter::from_fn(|| b.pull(&s.milk)).count();
        assert_eq!((n, b.milkings), (9, 10));
        assert!((b.milked_ml - 896.0).abs() < 1e-6);
    }

    #[test]
    fn heat_by_hand_by_days_and_by_the_cycle() {
        let mut b = Book::default();
        let mut c = HeatCfg::default();
        assert!(!b.heat(&c, true, T0));
        b.heat_from = Some(T0);
        assert!(b.heat(&c, false, T0 + 2 * DAY) && !b.heat(&c, false, T0 + 3 * DAY));
        b.heat_over = true;
        assert!(!b.heat(&c, false, T0 + 1));
        c.when = HeatWhen::Every;
        assert!(!b.heat(&c, false, T0 + DAY), "ended early stays ended");
        assert!(b.heat(&c, false, T0 + 28 * DAY) && !b.heat(&c, false, T0 + 32 * DAY));
        assert!(b.heat(&c, false, T0 + 5 * DAY), "the clock was set back");
        c.when = HeatWhen::Cycle;
        assert!(b.heat(&c, true, T0) && !b.heat(&c, false, T0));
    }

    #[test]
    fn phrases_as_the_recogniser_writes_them() {
        assert_eq!(said("  Good Girl! "), "good girl");
        assert_eq!(said("Don’t—stop"), "don't stop");
        assert_eq!(said("?!"), "");
        assert_eq!(said("à genoux"), "à genoux");
    }

    #[test]
    fn finds_the_marks() {
        let all = [("Hat", Bool), ("Tally 10", Bool), ("Tally 2", Bool), ("Tally 1", Bool), ("Tally Color", Float), ("Marks", Int), ("Leg2", Bool)];
        assert_eq!(marks("", all.into_iter().filter(|p| p.1 == Bool)), ["Tally 1", "Tally 2", "Tally 10"]);
        assert_eq!(marks("Marks", all.into_iter()), ["Marks"]);
        assert_eq!(marks("VF12_Tally 2", all.into_iter()), ["Tally 1", "Tally 2", "Tally 10"]);
        assert_eq!(marks("Hat", all.into_iter()), ["Hat"]);
        assert!(marks("Gone", all.into_iter()).is_empty() && marks("", [("Hat", Bool)].into_iter()).is_empty());
        assert_eq!(marks("", [("BodyWriting/On", Bool), ("Body_Writing", Int)].into_iter()), ["Body_Writing"]);
    }
}
