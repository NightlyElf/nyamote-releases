//! Streaming: what the wearer lets their stream do (SPEC "Streaming"). A tip, a follow or a chat command starts an action they
//! set up. This file holds the settings and the plain rules; `engine/stream.rs` runs the actions, `integrations/stream/` hears the
//! platforms, and `overlay.rs` serves the widgets.

use std::collections::BTreeSet;

use nyamote_protocol::bridge::ShockAction;
use serde::{Deserialize, Serialize};

pub const MAX_ACTIONS: usize = 40;
/// Actions that wait for their turn.
pub const MAX_QUEUE: usize = 20;
/// Longest time of each kind of action, in seconds.
pub const MAX_CONTROL_S: u16 = 600;
pub const MAX_DEVICE_S: u16 = 120;
pub const MAX_VEST_S: u16 = 10;
pub const MAX_EDGE_S: u16 = 900;
pub const MAX_DENY_S: u16 = 300;
pub const MAX_TUG_S: u16 = 600;
/// The longest "How long will I last?", in minutes. A guess has two digits at most.
pub const MAX_LAST_MIN: u8 = 60;
/// Presets in one vote.
pub const MAX_VOTE: usize = 4;
/// What the best guess picks from.
pub const MAX_PRIZES: usize = 4;
/// Steps of the tip levels, actions on the wheel, goals in a row and sounds.
pub const MAX_STEPS: usize = 8;
pub const MAX_WHEEL: usize = 12;
pub const MAX_GOALS: usize = 10;
pub const MAX_SOUNDS: usize = 20;
/// Steps of the Height integration one tip can grow.
pub const MAX_GROW: u8 = 20;
const NAME_CHARS: usize = 40;
/// How much stronger the same again makes toys and the vest, in percent.
const COMBO: u8 = 10;

/// How much the stream may do. The wearer opens one after the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    /// Only the avatar: presets, controls and votes.
    #[default]
    Avatar,
    /// Toys, the haptic vest and e-stim too.
    Devices,
    /// Shockers too.
    Shockers,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    Twitch,
    Joystick,
    Youtube,
    Kick,
    /// Streamlabs, StreamElements, Ko-fi, Throne and the like, through Streamer.bot.
    Tips,
    /// The private address on this PC.
    Address,
    /// The wearer, by hand.
    You,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Money, in whole units of its currency.
    #[default]
    Tip,
    /// Joystick.tv tokens.
    Tokens,
    Bits,
    Sub,
    Follow,
    /// The amount is how many came along.
    Raid,
    /// Channel points; the text is the reward's title.
    Reward,
    /// A chat message that starts with `!`.
    Command,
    /// A number in chat. Only votes, guesses and the tug of war look at it.
    Chat,
    /// Nothing on a platform: the wearer, a goal or the wheel starts it.
    Hand,
}

impl Kind {
    /// More of it can start something bigger.
    pub fn counted(self) -> bool {
        matches!(self, Kind::Tip | Kind::Tokens | Kind::Bits | Kind::Sub | Kind::Raid)
    }

    /// It was given something for: counted for the top list, and a way to be a supporter.
    pub fn paid(self) -> bool {
        matches!(self, Kind::Tip | Kind::Tokens | Kind::Bits | Kind::Sub)
    }
}

/// Something that happened on a platform.
#[derive(Debug, Clone, PartialEq)]
pub struct StreamEvent {
    /// The platform's own number for it, so it counts once.
    pub id: String,
    pub platform: Platform,
    /// It came through Streamer.bot.
    pub relayed: bool,
    pub kind: Kind,
    pub amount: u32,
    /// For [`Kind::Tip`]: `USD` and so on; empty when unknown.
    pub currency: String,
    /// The reward's title, or the chat text.
    pub text: String,
    pub who: String,
    /// The platform's own number for that person, where names aren't unique. Empty when it says none.
    pub uid: String,
    /// The platform says that they subscribe. Only known for chat.
    pub sub: bool,
    /// When it happened, in Unix ms, if the platform says it.
    pub at: Option<i64>,
}

impl StreamEvent {
    /// Who it is, the same each time.
    pub fn person(&self) -> (Platform, String) {
        (self.platform, if self.uid.is_empty() { self.who.trim().to_lowercase() } else { format!("#{}", self.uid) })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct When {
    pub kind: Kind,
    /// From this amount on. The action with the highest one that fits is the one that starts.
    pub min: u32,
    /// The chat command, or the reward's title.
    pub text: String,
    /// `None`: on any platform.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<Platform>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    #[default]
    Steady,
    Pulse,
    Wave,
    Climb,
}

impl Shape {
    /// How strong it is `t` seconds in, 0 to 1.
    pub fn at(self, t: f32, total: f32) -> f32 {
        match self {
            Shape::Steady => 1.0,
            Shape::Pulse => if t.rem_euclid(1.4) < 0.7 { 1.0 } else { 0.2 },
            Shape::Wave => 0.6 - 0.4 * (t * std::f32::consts::TAU / 5.0).cos(),
            Shape::Climb => (0.15 + 0.85 * t / total.max(1.0)).min(1.0),
        }
    }
}

/// One of the tip levels: from this amount on, the toys run like this.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToyStep {
    pub min: u32,
    pub shape: Shape,
    pub strength: u8,
    pub secs: u16,
}

/// Something of the wearer's body that Nyamote keeps going already.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BodyDo {
    /// The baby kicks.
    Kick,
    Belly,
    Breasts,
    Balls,
    Milk,
    /// Until they laugh. It moves no device.
    Tickle,
}

/// What an action does. Locks are not here on purpose: a stream never touches them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Does {
    /// Change a control of the avatar for some time. Then the wearer's own value comes back.
    Control { param: String, value: f32, secs: u16 },
    /// Use a preset. It stays.
    Preset { look: i64 },
    /// One of the worn avatar's presets, by chance.
    Dice,
    /// Chat picks one of these presets.
    Vote { looks: Vec<i64>, secs: u16 },
    /// Bigger or smaller, by `steps` of the Height integration, for each `per` of the amount. 0: whatever the amount is.
    Grow { smaller: bool, steps: u8, per: u32 },
    /// Every connected toy. Strength in percent, under the wearer's own maximum.
    Toys { shape: Shape, strength: u8, secs: u16 },
    /// One of the wearer's saved patterns on every connected toy.
    Pattern { pattern: i64, strength: u8, secs: u16 },
    /// The avatar sweats this much, with the Sweat integration.
    Sweat { amount: u8, secs: u16 },
    /// In heat, or rut, for so many minutes.
    Heat { minutes: u8 },
    /// Toys again, stronger and longer for a bigger amount.
    Levels { steps: Vec<ToyStep> },
    /// Each time adds `rise` percent, which slowly falls again and drives the toys. At 100 they stop for `deny_s`.
    Edge { strength: u8, rise: u8, deny_s: u16, secs: u16 },
    /// Every toy stops at once and stays still.
    Deny { secs: u16 },
    Body { what: BodyDo },
    /// Two sides pull at a bar with their tips: let them finish, or deny them. The side ahead at the end wins.
    /// `unit` of `kind` moves it by `step` percent.
    Tug { kind: Kind, unit: u32, step: u8, strength: u8, deny_s: u16, secs: u16 },
    /// Chat guesses how many minutes the wearer lasts. The closest guess picks one of `prizes`. Runs beside the others.
    Guess { most: u8, prizes: Vec<u32> },
    /// The highest single tip of `kind` gets the wearer's panel for some minutes. Runs beside the others.
    Auction { kind: Kind, secs: u16, minutes: u16 },
    /// One of these actions, by chance.
    Wheel { actions: Vec<u32> },
    Vest { strength: u8, secs: u16 },
    Estim { channel: u8, strength: u8, secs: u16 },
    Shock { shocker: String, action: ShockAction, intensity: u8, ms: u16 },
}

impl Default for Does {
    fn default() -> Self {
        Does::Dice
    }
}

impl Does {
    pub fn level(&self) -> Level {
        match self {
            // What the wheel or the best guess picks and what a kick sets off have a level of their own, which the engine looks up.
            Does::Control { .. } | Does::Preset { .. } | Does::Dice | Does::Vote { .. } | Does::Grow { .. } | Does::Body { .. } | Does::Sweat { .. } | Does::Heat { .. } | Does::Wheel { .. } | Does::Guess { .. } | Does::Auction { .. } => Level::Avatar,
            Does::Toys { .. } | Does::Pattern { .. } | Does::Levels { .. } | Does::Edge { .. } | Does::Deny { .. } | Does::Tug { .. } | Does::Vest { .. } | Does::Estim { .. } => Level::Devices,
            Does::Shock { .. } => Level::Shockers,
        }
    }

    /// NSFW whatever the wearer says about it.
    fn adult(&self) -> bool {
        matches!(self, Does::Toys { .. } | Does::Pattern { .. } | Does::Heat { .. } | Does::Levels { .. } | Does::Edge { .. } | Does::Deny { .. } | Does::Tug { .. } | Does::Guess { .. } | Does::Body { .. } | Does::Estim { .. } | Does::Shock { .. })
    }

    /// It never takes the turn: other actions go on meanwhile.
    pub fn beside(&self) -> bool {
        matches!(self, Does::Guess { .. } | Does::Auction { .. })
    }

    /// What it is for this amount: the tip levels become the step that fits, the lowest one for too little.
    pub fn at(&self, amount: u32) -> Does {
        match self {
            Does::Levels { steps } => match steps.iter().rfind(|s| s.min <= amount).or(steps.first()) {
                Some(s) => Does::Toys { shape: s.shape, strength: s.strength, secs: s.secs },
                None => self.clone(),
            },
            Does::Grow { smaller, steps, per: per @ 1.. } => {
                let times = u8::try_from((amount / per).max(1)).unwrap_or(u8::MAX);
                Does::Grow { smaller: *smaller, steps: steps.saturating_mul(times).min(MAX_GROW), per: 0 }
            }
            _ => self.clone(),
        }
    }

    /// The same again while it runs: longer, and on toys and the vest a little stronger. E-stim never gets stronger. `false`: it can't.
    pub fn more(&mut self, again: &Does) -> bool {
        match (self, again) {
            (Does::Control { secs, .. }, Does::Control { secs: s, .. }) => *secs = secs.saturating_add(*s).min(MAX_CONTROL_S),
            (Does::Toys { shape, strength, secs }, Does::Toys { shape: other, strength: b, secs: s }) => {
                if b > strength {
                    *shape = *other;
                }
                (*strength, *secs) = (COMBO.saturating_add((*strength).max(*b)).min(100), secs.saturating_add(*s).min(MAX_DEVICE_S));
            }
            (Does::Vest { strength, secs }, Does::Vest { strength: b, secs: s }) => {
                (*strength, *secs) = (COMBO.saturating_add((*strength).max(*b)).min(100), secs.saturating_add(*s).min(MAX_VEST_S));
            }
            (Does::Pattern { pattern, strength, secs }, Does::Pattern { pattern: p, strength: b, secs: s }) if pattern == p => {
                (*strength, *secs) = (COMBO.saturating_add((*strength).max(*b)).min(100), secs.saturating_add(*s).min(MAX_DEVICE_S));
            }
            (Does::Sweat { amount, secs }, Does::Sweat { amount: b, secs: s }) => (*amount, *secs) = ((*amount).max(*b), secs.saturating_add(*s).min(MAX_CONTROL_S)),
            (Does::Estim { secs, .. }, Does::Estim { secs: s, .. }) => *secs = secs.saturating_add(*s).min(MAX_DEVICE_S),
            _ => return false,
        }
        true
    }

    /// It takes a while, so after a break it starts over. The others are done already.
    pub fn lasts(&self) -> bool {
        !matches!(self, Does::Preset { .. } | Does::Dice | Does::Grow { .. } | Does::Deny { .. } | Does::Body { .. } | Does::Heat { .. } | Does::Guess { .. } | Does::Auction { .. } | Does::Shock { .. })
    }

    fn clean(&mut self) {
        match self {
            Does::Control { value, secs, .. } => {
                *value = if value.is_finite() { value.clamp(-1.0, 255.0) } else { 0.0 };
                *secs = (*secs).clamp(1, MAX_CONTROL_S);
            }
            Does::Vote { looks, secs } => {
                let mut seen = BTreeSet::new();
                looks.retain(|l| seen.insert(*l));
                looks.truncate(MAX_VOTE);
                *secs = (*secs).clamp(10, 300);
            }
            Does::Toys { strength, secs, .. } => (*strength, *secs) = ((*strength).min(100), (*secs).clamp(1, MAX_DEVICE_S)),
            Does::Pattern { strength, secs, .. } => (*strength, *secs) = ((*strength).min(100), (*secs).clamp(1, MAX_DEVICE_S)),
            Does::Sweat { amount, secs } => (*amount, *secs) = ((*amount).clamp(1, 100), (*secs).clamp(5, MAX_CONTROL_S)),
            Does::Heat { minutes } => *minutes = (*minutes).clamp(1, 60),
            Does::Levels { steps } => {
                steps.truncate(MAX_STEPS);
                if steps.is_empty() {
                    steps.push(ToyStep { min: 1, shape: Shape::Steady, strength: 20, secs: 5 });
                }
                for s in steps.iter_mut() {
                    (s.min, s.strength, s.secs) = (s.min.clamp(1, 1_000_000), s.strength.min(100), s.secs.clamp(1, MAX_DEVICE_S));
                }
                steps.sort_by_key(|s| s.min);
                steps.dedup_by_key(|s| s.min);
            }
            Does::Edge { strength, rise, deny_s, secs } => {
                (*strength, *rise, *deny_s, *secs) = ((*strength).min(100), (*rise).clamp(1, 100), (*deny_s).clamp(1, MAX_DENY_S), (*secs).clamp(10, MAX_EDGE_S));
            }
            Does::Deny { secs } => *secs = (*secs).clamp(1, MAX_DENY_S),
            Does::Tug { kind, unit, step, strength, deny_s, secs } => {
                *kind = paid(*kind);
                (*unit, *step, *strength) = ((*unit).clamp(1, 1_000_000), (*step).clamp(1, 100), (*strength).min(100));
                (*deny_s, *secs) = ((*deny_s).clamp(1, MAX_DENY_S), (*secs).clamp(30, MAX_TUG_S));
            }
            Does::Guess { most, prizes } => {
                *most = (*most).clamp(1, MAX_LAST_MIN);
                let mut seen = BTreeSet::new();
                prizes.retain(|a| seen.insert(*a));
                prizes.truncate(MAX_PRIZES);
            }
            Does::Auction { kind, secs, minutes } => (*kind, *secs, *minutes) = (paid(*kind), (*secs).clamp(30, 600), (*minutes).clamp(1, 60)),
            Does::Wheel { actions } => {
                let mut seen = BTreeSet::new();
                actions.retain(|a| seen.insert(*a));
                actions.truncate(MAX_WHEEL);
            }
            Does::Vest { strength, secs } => (*strength, *secs) = ((*strength).min(100), (*secs).clamp(1, MAX_VEST_S)),
            Does::Estim { channel, secs, .. } => (*channel, *secs) = ((*channel).min(1), (*secs).clamp(1, MAX_DEVICE_S)),
            Does::Shock { intensity, .. } => *intensity = (*intensity).min(100),
            Does::Grow { steps, per, .. } => (*steps, *per) = ((*steps).clamp(1, MAX_GROW), (*per).min(1_000_000)),
            Does::Preset { .. } | Does::Dice | Does::Body { .. } => {}
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StreamAction {
    pub id: u32,
    pub name: String,
    pub on: bool,
    pub nsfw: bool,
    pub when: When,
    pub does: Does,
    /// Seconds between two times.
    pub cooldown_s: u16,
    /// The same again while it runs or waits makes it longer, instead of waiting behind it.
    pub combo: bool,
    /// Of [`StreamSettings::sounds`], for its alert.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sound: Option<String>,
}

impl Default for StreamAction {
    fn default() -> Self {
        Self { id: 0, name: String::new(), on: true, nsfw: false, when: When::default(), does: Does::default(), cooldown_s: 10, combo: false, sound: None }
    }
}

impl StreamAction {
    pub fn adult(&self) -> bool {
        self.nsfw || self.does.adult()
    }

    /// Its name, or what it does while it has none.
    pub fn title(&self) -> &str {
        if !self.name.is_empty() {
            return &self.name;
        }
        match self.does {
            Does::Control { .. } => "Avatar",
            Does::Preset { .. } => "Preset",
            Does::Dice => "Dice",
            Does::Grow { smaller, .. } => if smaller { "Shrink" } else { "Grow" },
            Does::Vote { .. } => "Vote",
            Does::Toys { .. } | Does::Levels { .. } => "Toys",
            Does::Pattern { .. } => "Pattern",
            Does::Sweat { .. } => "Sweat",
            Does::Heat { .. } => "Heat",
            Does::Edge { .. } => "Edge",
            Does::Deny { .. } => "Deny",
            Does::Body { .. } => "Body",
            Does::Tug { .. } => "Tug of war",
            Does::Guess { .. } => "How long will I last?",
            Does::Auction { .. } => "Top tip",
            Does::Wheel { .. } => "Wheel",
            Does::Vest { .. } => "Haptic vest",
            Does::Estim { .. } => "E-stim",
            Does::Shock { .. } => "Shocker",
        }
    }

    /// The highest amount it answers to that is in `amount`.
    fn reach(&self, amount: u32) -> Option<u32> {
        match &self.does {
            Does::Levels { steps } => steps.iter().map(|s| s.min).filter(|m| *m <= amount).max(),
            _ => (self.when.min <= amount).then_some(self.when.min),
        }
    }

    /// Its lines for the menu on the stream: the price and what it is. Each tip level has its own.
    pub fn menu(&self, currency: &str) -> Vec<(String, String)> {
        match &self.does {
            Does::Levels { steps } if self.when.kind.counted() => steps.iter().map(|s| (self.price(s.min, currency), format!("{}, {} s", self.name, s.secs))).collect(),
            _ => vec![(self.price(self.when.min, currency), self.name.clone())],
        }
    }

    /// "100 bits".
    fn price(&self, n: u32, currency: &str) -> String {
        let n = n.max(1);
        let many = |one: &str, more: &str| if n == 1 { one.to_owned() } else { format!("{n} {more}") };
        match self.when.kind {
            Kind::Tip if n == 1 => "Any tip".into(),
            Kind::Tip => format!("{n} {}", clean_currency(currency)),
            Kind::Tokens => many("Any tip", "tokens"),
            Kind::Bits => many("Any bits", "bits"),
            Kind::Sub => many("Sub", "subs"),
            Kind::Follow => "Follow".into(),
            Kind::Raid => many("Raid", "raiders"),
            Kind::Reward => self.when.text.clone(),
            Kind::Command => command(&self.when.text),
            Kind::Chat | Kind::Hand => String::new(),
        }
    }
}

/// Goals one after the other. They all count the same thing, from the start.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Goal {
    pub on: bool,
    pub kind: Kind,
    /// By target, the lowest first.
    pub steps: Vec<GoalStep>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct GoalStep {
    pub title: String,
    pub target: u32,
    /// The action that starts when it is reached.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<u32>,
}

/// A sound for alerts. The file is in the bridge's folder, under this name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sound {
    /// 32 hex digits, from what is in it.
    pub id: String,
    pub name: String,
}

/// Subscribers and tippers may let someone onto a panel that asks first, by typing a code in chat.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Supporters {
    pub on: bool,
    /// How long they may stay.
    pub minutes: u16,
}

impl Default for Supporters {
    fn default() -> Self {
        Self { on: false, minutes: 30 }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BotSettings {
    pub enabled: bool,
    pub port: u16,
}

impl Default for BotSettings {
    fn default() -> Self {
        Self { enabled: false, port: 8080 }
    }
}

/// The Streaming page. Sign-ins and the secrets of the addresses are in a file of their own, never here.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StreamSettings {
    pub enabled: bool,
    pub level: Level,
    /// Tippers' names on the widgets.
    pub names: bool,
    /// Tips in another currency start only the actions that take any tip.
    pub currency: String,
    /// Platforms that may start NSFW actions.
    pub nsfw: BTreeSet<Platform>,
    pub bot: BotSettings,
    /// Other tools on this PC may send events to the private address.
    pub address: bool,
    pub actions: Vec<StreamAction>,
    pub goal: Goal,
    /// Most times one stream may use toys, the vest, e-stim and shockers together.
    pub most_devices: u16,
    pub sounds: Vec<Sound>,
    /// For every alert that has none of its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sound: Option<String>,
    /// Percent.
    pub volume: u8,
    pub supporters: Supporters,
}

impl Default for StreamSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            level: Level::Avatar,
            names: false,
            currency: "USD".into(),
            nsfw: BTreeSet::new(),
            bot: BotSettings::default(),
            address: false,
            actions: Vec::new(),
            goal: Goal::default(),
            most_devices: 50,
            sounds: Vec::new(),
            sound: None,
            volume: 50,
            supporters: Supporters::default(),
        }
    }
}

impl StreamSettings {
    /// Inside every limit, whatever the file or the window says. Each action has its own number.
    pub fn clean(&mut self) {
        self.currency = clean_currency(&self.currency);
        self.most_devices = self.most_devices.min(500);
        self.volume = self.volume.min(100);
        self.supporters.minutes = self.supporters.minutes.clamp(1, 720);
        self.sounds.retain(|s| is_sound_id(&s.id));
        self.sounds.truncate(MAX_SOUNDS);
        for s in &mut self.sounds {
            s.name = clean_text(&s.name, NAME_CHARS);
        }
        let sounds = &self.sounds;
        let known = |id: &Option<String>| id.as_ref().is_some_and(|id| sounds.iter().any(|s| s.id == *id));
        if !known(&self.sound) {
            self.sound = None;
        }
        self.actions.truncate(MAX_ACTIONS);
        let mut used = BTreeSet::new();
        for a in &mut self.actions {
            if a.id == 0 || !used.insert(a.id) {
                a.id = (1..).find(|n| !used.contains(n)).unwrap_or(1);
                used.insert(a.id);
            }
            a.name = clean_text(&a.name, NAME_CHARS);
            a.when.text = clean_text(&a.when.text, 60);
            a.when.min = a.when.min.clamp(1, 1_000_000);
            a.cooldown_s = a.cooldown_s.min(3600);
            a.does.clean();
            if !known(&a.sound) {
                a.sound = None;
            }
        }
        let goal = &mut self.goal;
        goal.steps.truncate(MAX_GOALS);
        for s in &mut goal.steps {
            s.title = clean_text(&s.title, 60);
            s.target = s.target.clamp(1, 10_000_000);
            s.action = s.action.filter(|a| used.contains(a));
        }
        goal.steps.sort_by_key(|s| s.target);
        goal.steps.dedup_by_key(|s| s.target);
    }

    pub fn action(&self, id: u32) -> Option<&StreamAction> {
        self.actions.iter().find(|a| a.id == id)
    }

    /// Money in another currency can't be compared or added up.
    pub fn foreign(&self, ev: &StreamEvent) -> bool {
        ev.kind == Kind::Tip && !ev.currency.is_empty() && !ev.currency.eq_ignore_ascii_case(&self.currency)
    }

    /// How much it counts for. In another currency it is just some tip.
    pub fn worth(&self, ev: &StreamEvent) -> u32 {
        if self.foreign(ev) || !ev.kind.counted() { 1 } else { ev.amount }
    }

    /// A goal starts something NSFW, so only what comes from NSFW platforms counts for it.
    pub fn goal_adult(&self) -> bool {
        self.goal.steps.iter().filter_map(|s| self.action(s.action?)).any(|a| self.adult_all(a))
    }

    /// NSFW itself, or a wheel with something NSFW on it.
    pub fn adult_all(&self, a: &StreamAction) -> bool {
        a.adult() || matches!(&a.does, Does::Wheel { actions } if actions.iter().filter_map(|id| self.action(*id)).any(StreamAction::adult))
    }

    /// The actions this event starts: for amounts only the biggest that fits, else every one that waits for it.
    pub fn started_by(&self, ev: &StreamEvent) -> Vec<&StreamAction> {
        let amount = self.worth(ev);
        let fits = |a: &&StreamAction| {
            let w = &a.when;
            a.on && w.kind == ev.kind
                && w.from.is_none_or(|p| p == ev.platform)
                && match ev.kind {
                    Kind::Chat | Kind::Hand => false,
                    k if k.counted() => a.reach(amount).is_some(),
                    Kind::Command => !w.text.is_empty() && command(&w.text) == command(ev.text.split_whitespace().next().unwrap_or("")),
                    Kind::Reward => !w.text.is_empty() && w.text.to_lowercase() == ev.text.trim().to_lowercase(),
                    _ => true,
                }
        };
        let mut all: Vec<_> = self.actions.iter().filter(fits).collect();
        if ev.kind.counted() {
            let most = all.iter().filter_map(|a| a.reach(amount)).max();
            all.retain(|a| a.reach(amount) == most);
        }
        all
    }
}

/// 128 bits as small hex digits, so the name of a file can't be anything else.
pub fn is_sound_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The type of a sound file, by what is in it. `None`: not one that OBS plays.
pub fn sound_type(b: &[u8]) -> Option<&'static str> {
    match b {
        [b'I', b'D', b'3', ..] => Some("audio/mpeg"),
        // An MPEG frame of layer 3.
        [0xff, n, ..] if n & 0xe0 == 0xe0 && n & 0x18 != 0x08 && n & 0x06 == 0x02 => Some("audio/mpeg"),
        [b'O', b'g', b'g', b'S', ..] => Some("audio/ogg"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'A', b'V', b'E', ..] => Some("audio/wav"),
        _ => None,
    }
}

/// The code in `!join 1234`.
pub fn join_code(text: &str) -> Option<&str> {
    let mut w = text.split_whitespace();
    let code = w.next().filter(|c| c.eq_ignore_ascii_case("!join")).and_then(|_| w.next())?;
    (code.len() == 4 && code.bytes().all(|b| b.is_ascii_digit())).then_some(code)
}

/// What one stream came to, for the wearer. Without names.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Past {
    /// Unix ms.
    pub started: i64,
    pub ended: i64,
    /// How much of each kind came in. Tips only in the wearer's currency.
    pub got: Vec<(Kind, u32)>,
    pub currency: String,
    /// The most often started first.
    pub ran: Vec<Ran>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ran {
    pub name: String,
    pub times: u32,
    /// What it was started with, and how much of it all together.
    pub kind: Kind,
    pub amount: u32,
}

/// The last streams, the newest first.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PastBook {
    pub list: Vec<Past>,
}

const MAX_PAST: usize = 20;

impl PastBook {
    pub fn load(path: &std::path::Path) -> Self {
        let Ok(text) = std::fs::read_to_string(path) else { return Self::default() };
        serde_json::from_str(&text).unwrap_or_else(|e| {
            tracing::warn!("the file of past streams is unreadable: {e}");
            let _ = std::fs::rename(path, path.with_extension("broken.json"));
            Self::default()
        })
    }

    pub fn save(&self, path: &std::path::Path) -> anyhow::Result<()> {
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec(self)?)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn add(&mut self, p: Past) {
        self.list.insert(0, p);
        self.list.truncate(MAX_PAST);
    }
}

fn paid(k: Kind) -> Kind {
    if k.paid() { k } else { Kind::Tip }
}

/// `!Ears ` and `ears` are the same command.
fn command(s: &str) -> String {
    format!("!{}", s.trim().trim_start_matches('!').to_lowercase())
}

fn clean_currency(s: &str) -> String {
    let c: String = s.chars().filter(char::is_ascii_alphabetic).take(4).collect::<String>().to_ascii_uppercase();
    if c.is_empty() { "USD".into() } else { c }
}

pub fn clean_text(s: &str, most: usize) -> String {
    let s: String = s.chars().filter(|c| !c.is_control()).collect();
    s.trim().chars().take(most).collect::<String>().trim().to_owned()
}

/// The option a chat message votes for: `2` or `!2`, and nothing around it.
pub fn vote_of(text: &str, options: usize) -> Option<usize> {
    let t = text.trim().trim_start_matches('!');
    let n = t.parse::<usize>().ok().filter(|_| t.len() == 1)?;
    (1..=options).contains(&n).then(|| n - 1)
}

/// The minutes someone guesses: `12` or `!guess 12`, and nothing around it.
pub fn guess_of(text: &str) -> Option<u8> {
    let t = text.trim();
    let t = if t.get(..6).is_some_and(|c| c.eq_ignore_ascii_case("!guess")) { t[6..].trim() } else { t };
    t.parse::<u8>().ok().filter(|n| t.len() <= 2 && t.bytes().all(|b| b.is_ascii_digit()) && (1..=MAX_LAST_MIN).contains(n))
}

/// Whether a platform's chat message is worth passing on: commands, votes and guesses, nothing else.
pub fn chat_kind(text: &str) -> Option<Kind> {
    let t = text.trim();
    if vote_of(t, MAX_VOTE).is_some() || (!t.starts_with('!') && guess_of(t).is_some()) {
        return Some(Kind::Chat);
    }
    (t.starts_with('!') && t.len() > 1).then_some(Kind::Command)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn event(kind: Kind, amount: u32) -> StreamEvent {
        StreamEvent { id: format!("{:x}", rand::random::<u64>()), platform: Platform::Twitch, relayed: false, kind, amount, currency: String::new(), text: String::new(), who: "Ash".into(), uid: String::new(), sub: false, at: None }
    }

    fn action(id: u32, kind: Kind, min: u32) -> StreamAction {
        StreamAction { id, when: When { kind, min, ..When::default() }, ..StreamAction::default() }
    }

    fn ids(s: &StreamSettings, ev: &StreamEvent) -> Vec<u32> {
        s.started_by(ev).iter().map(|a| a.id).collect()
    }

    #[test]
    fn the_biggest_that_fits_starts() {
        let mut s = StreamSettings { actions: vec![action(1, Kind::Bits, 1), action(2, Kind::Bits, 100), action(3, Kind::Bits, 100), action(4, Kind::Bits, 500)], ..Default::default() };
        assert_eq!(ids(&s, &event(Kind::Bits, 99)), [1]);
        assert_eq!(ids(&s, &event(Kind::Bits, 499)), [2, 3]);
        assert_eq!(ids(&s, &event(Kind::Bits, 9000)), [4]);
        assert!(ids(&s, &event(Kind::Tip, 9000)).is_empty());
        s.actions[3].on = false;
        assert_eq!(ids(&s, &event(Kind::Bits, 9000)), [2, 3]);
        s.actions[1].when.from = Some(Platform::Kick);
        assert_eq!(ids(&s, &event(Kind::Bits, 100)), [3]);
    }

    #[test]
    fn another_currency_only_starts_what_takes_any_tip() {
        let s = StreamSettings { actions: vec![action(1, Kind::Tip, 1), action(2, Kind::Tip, 5)], ..Default::default() };
        let tip = |c: &str| StreamEvent { currency: c.into(), ..event(Kind::Tip, 500) };
        assert_eq!((ids(&s, &tip("JPY")), ids(&s, &tip("usd")), ids(&s, &tip(""))), (vec![1], vec![2], vec![2]));
    }

    fn step(min: u32, strength: u8) -> ToyStep {
        ToyStep { min, shape: Shape::Steady, strength, secs: 10 }
    }

    #[test]
    fn tip_levels_take_the_highest_step_that_fits() {
        let levels = Does::Levels { steps: vec![step(500, 90), step(10, 20), step(100, 50), step(100, 99)] };
        let mut s = StreamSettings { actions: vec![StreamAction { name: "Buzz".into(), does: levels, ..action(1, Kind::Tokens, 1) }, action(2, Kind::Tokens, 200)], ..Default::default() };
        s.clean();
        let strength = |n| s.actions[0].does.at(n);
        assert_eq!([strength(1), strength(99), strength(100), strength(9999)].map(|d| if let Does::Toys { strength, .. } = d { strength } else { 0 }), [20, 20, 50, 90]);
        assert!(ids(&s, &event(Kind::Tokens, 9)).is_empty());
        // Against other actions the step counts.
        assert_eq!([10, 150, 200, 499, 500].map(|n| ids(&s, &event(Kind::Tokens, n))), [[1], [1], [2], [2], [1]]);
        assert_eq!(s.actions[0].menu("USD"), [("10 tokens", "Buzz, 10 s"), ("100 tokens", "Buzz, 10 s"), ("500 tokens", "Buzz, 10 s")].map(|(a, b)| (a.to_owned(), b.to_owned())));
        assert!(s.actions[0].adult() && s.actions[0].does.level() == Level::Devices);
    }

    #[test]
    fn the_same_again_is_longer_up_to_the_limit() {
        let toys = |shape, strength, secs| Does::Toys { shape, strength, secs };
        let mut d = toys(Shape::Wave, 40, 50);
        assert!(d.more(&toys(Shape::Pulse, 30, 50)) && d == toys(Shape::Wave, 50, 100));
        assert!(d.more(&toys(Shape::Pulse, 95, 50)) && d == toys(Shape::Pulse, 100, MAX_DEVICE_S));
        let mut d = Does::Estim { channel: 0, strength: 9, secs: 100 };
        assert!(d.more(&Does::Estim { channel: 0, strength: 200, secs: 100 }) && d == Does::Estim { channel: 0, strength: 9, secs: MAX_DEVICE_S });
        assert!(!Does::Dice.more(&Does::Dice) && !toys(Shape::Wave, 1, 1).more(&Does::Vest { strength: 1, secs: 1 }));
    }

    #[test]
    fn files_and_codes_are_checked() {
        for (b, t) in [(&b"ID3\x04"[..], Some("audio/mpeg")), (b"\xff\xfb\x90\x00", Some("audio/mpeg")), (b"OggS", Some("audio/ogg")), (b"RIFF\0\0\0\0WAVEfmt ", Some("audio/wav")), (b"RIFF\0\0\0\0WEBP", None), (b"<html>", None), (b"", None), (b"\xff\xd8\xff", None)] {
            assert_eq!(sound_type(b), t, "{b:?}");
        }
        assert!(is_sound_id(&"0a".repeat(16)) && !is_sound_id("../../../../../../../etc/passwd..") && !is_sound_id(&"0A".repeat(16)));
        assert_eq!([" !JOIN 0042 please", "!join", "!join 12345", "!join 12a4", "join 1234", "!joined 1234"].map(join_code), [Some("0042"), None, None, None, None, None]);
        let mut s = StreamSettings { sounds: vec![Sound { id: "x/..".into(), name: "a".into() }, Sound { id: "0a".repeat(16), name: "b".into() }], sound: Some("x/..".into()), actions: vec![StreamAction { sound: Some("0a".repeat(16)), ..action(1, Kind::Follow, 1) }], ..Default::default() };
        s.goal.steps = [30, 10, 30].map(|target| GoalStep { target, action: Some(target), ..Default::default() }).into();
        s.clean();
        assert!(s.sounds.len() == 1 && s.sound.is_none() && s.actions[0].sound.is_some());
        assert_eq!(s.goal.steps.iter().map(|g| (g.target, g.action)).collect::<Vec<_>>(), [(10, None), (30, None)]);
    }

    #[test]
    fn words_must_be_the_same() {
        let mut s = StreamSettings { actions: vec![action(1, Kind::Command, 1), action(2, Kind::Reward, 1)], ..Default::default() };
        let say = |k, t: &str| StreamEvent { text: t.into(), ..event(k, 1) };
        assert!(ids(&s, &say(Kind::Command, "!")).is_empty(), "an empty command is none");
        (s.actions[0].when.text, s.actions[1].when.text) = ("Ears".into(), "Wiggle ears".into());
        assert_eq!(ids(&s, &say(Kind::Command, "!ears please")), [1]);
        assert!(ids(&s, &say(Kind::Command, "!earsx")).is_empty());
        assert_eq!(ids(&s, &say(Kind::Reward, "wiggle EARS ")), [2]);
        assert_eq!((vote_of(" 2 ", 3), vote_of("!3", 3), vote_of("4", 3), vote_of("0", 3), vote_of("2 cats", 3), vote_of("22", 3)), (Some(1), Some(2), None, None, None, None));
        assert_eq!((chat_kind("hello"), chat_kind("!hi"), chat_kind("1"), chat_kind("!")), (None, Some(Kind::Command), Some(Kind::Chat), None));
        assert_eq!(["12", " 7 ", "!guess 12", "!GUESS 5", "!guess", "61", "0", "+5", "12 min", "123", "!guesses 4"].map(guess_of), [Some(12), Some(7), Some(12), Some(5), None, None, None, None, None, None, None]);
        assert_eq!((chat_kind("45"), chat_kind("99"), chat_kind("!guess 45")), (Some(Kind::Chat), None, Some(Kind::Command)));
    }

    #[test]
    fn everything_starts_careful_and_stays_inside_the_limits() {
        let s = StreamSettings::default();
        assert!(!s.enabled && s.level == Level::Avatar && s.nsfw.is_empty() && !s.names && !s.bot.enabled && !s.address);
        let mut s = StreamSettings { actions: vec![StreamAction::default(); 90], most_devices: 9999, ..s };
        s.actions[0].does = Does::Control { param: "Hat".into(), value: f32::NAN, secs: 60_000 };
        s.actions[1].does = Does::Toys { shape: Shape::Wave, strength: 200, secs: 9999 };
        s.actions[2].does = Does::Vote { looks: vec![1, 1, 2, 3, 4, 5], secs: 0 };
        s.actions[3].does = Does::Tug { kind: Kind::Raid, unit: 0, step: 0, strength: 255, deny_s: 9999, secs: 9999 };
        s.actions[4].does = Does::Guess { most: 0, prizes: vec![1, 1, 2, 3, 4, 5] };
        s.actions[5].does = Does::Auction { kind: Kind::Chat, secs: 0, minutes: 999 };
        s.clean();
        assert_eq!(s.actions[3].does, Does::Tug { kind: Kind::Tip, unit: 1, step: 1, strength: 100, deny_s: MAX_DENY_S, secs: MAX_TUG_S });
        assert_eq!(s.actions[4].does, Does::Guess { most: 1, prizes: vec![1, 2, 3, 4] });
        assert_eq!(s.actions[5].does, Does::Auction { kind: Kind::Tip, secs: 30, minutes: 60 });
        assert!(s.actions[3].adult() && s.actions[4].adult() && !s.actions[5].adult());
        assert_eq!((s.actions[3].does.level(), s.actions[4].does.level()), (Level::Devices, Level::Avatar));
        assert_eq!((s.actions.len(), s.most_devices), (MAX_ACTIONS, 500));
        assert_eq!(s.actions.iter().map(|a| a.id).collect::<BTreeSet<_>>().len(), MAX_ACTIONS);
        assert_eq!(s.actions[0].does, Does::Control { param: "Hat".into(), value: 0.0, secs: MAX_CONTROL_S });
        assert_eq!(s.actions[1].does, Does::Toys { shape: Shape::Wave, strength: 100, secs: MAX_DEVICE_S });
        assert_eq!(s.actions[2].does, Does::Vote { looks: vec![1, 2, 3, 4], secs: 10 });
        assert!(s.actions[1].adult() && !s.actions[0].adult());
        for shape in [Shape::Steady, Shape::Pulse, Shape::Wave, Shape::Climb] {
            assert!((0..600).all(|n| (0.0..=1.0).contains(&shape.at(n as f32 / 5.0, 120.0))), "{shape:?}");
        }
    }
}
