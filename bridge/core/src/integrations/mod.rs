//! Optional add-ons on the wearer's PC. Every one is off until the wearer turns it on in the
//! Integrations page; the adult ones also need the 18+ confirmation.
//!
//! Each module keeps its I/O behind a small trait so the tests run against fakes and never reach a
//! real device or third-party service. Modules talk to the runtime through [`Event`]s; the engine
//! decides what reaches the server, VRChat or a device.

use std::collections::BTreeMap;

use nyamote_protocol::bridge::{Shocker, Toy, Track, DEFAULT_COOLDOWN_MS, MAX_COOLDOWN_MS};
use serde::{Deserialize, Serialize};

pub mod apps;
pub mod coyote;
pub mod coyote2;
pub mod haptics;
pub mod heart_rate;
pub mod locks;
pub mod lovense;
pub mod music;
pub mod oyasumi;
pub mod openshock;
pub mod pishock;
pub mod procs;
pub mod hyperate;
pub mod pulsoid;
pub mod running;
pub mod stream;
pub mod steamvr;
pub mod toys;
pub mod vest;
pub mod xsoverlay;

/// Everything the wearer can switch on. Stored in `bridge.json` as `integrations`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct IntegrationSettings {
    pub music: MusicSettings,
    pub heart_rate: HeartRateSettings,
    pub steamvr: SteamVrSettings,
    pub sleep: SleepSettings,
    pub leash: LeashSettings,
    pub height: HeightSettings,
    pub speech: VoiceSettings,
    pub chatbox: ChatboxSettings,
    pub xsoverlay: XsOverlaySettings,
    pub counters: CounterSettings,
    pub vest: VestSettings,
    /// The avatar's lights follow the wearer.
    pub robot: crate::engine::RobotSettings,
    /// The avatar sweats with the wearer.
    pub sweat: crate::engine::SweatSettings,
    /// What avatars close together tell each other.
    pub nearby: crate::nearby::NearbySettings,
    pub adult: AdultSettings,
    pub stream: StreamMode,
    /// The Streaming page: what tips, follows and chat commands may start.
    pub streaming: crate::stream::StreamSettings,
    /// Parameters picked for one avatar, where the name was guessed wrong.
    pub picks: crate::picks::Picks,
}

/// Hide people's names in the bridge window, for the ones who watch it on a stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum StreamMode {
    #[default]
    Off,
    /// While OBS or another streaming program runs.
    Auto,
    On,
}

/// Headpat and boop counters, shown on panels that turn them on. The thrust counter is in `adult`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CounterSettings {
    pub headpat: CounterCfg,
    pub boop: CounterCfg,
}

/// One counter: on or off, and the parameter it reads (empty: found on the avatar by name).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CounterCfg {
    pub enabled: bool,
    pub param: String,
}

impl IntegrationSettings {
    pub fn counter(&self, kind: nyamote_protocol::prefabs::CounterKind) -> &CounterCfg {
        use nyamote_protocol::prefabs::CounterKind;
        match kind {
            CounterKind::Headpat => &self.counters.headpat,
            CounterKind::Boop => &self.counters.boop,
            CounterKind::Thrust => &self.adult.thrust,
        }
    }
}

/// Media detection: what plays on this PC, shown on the panels.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MusicSettings {
    pub enabled: bool,
    /// Also share what web browsers play (off: browsers are ignored).
    pub allow_browsers: bool,
    /// Share what Spotify plays (off: Spotify is ignored).
    pub allow_spotify: bool,
}

impl Default for MusicSettings {
    fn default() -> Self {
        Self { enabled: false, allow_browsers: false, allow_spotify: true }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct HeartRateSettings {
    pub enabled: bool,
    /// Where the heart rate comes from.
    pub source: HrSource,
    /// Only use a monitor whose name contains this; empty takes the first one found (Bluetooth).
    pub device: String,
    /// The wearer's Pulsoid access token. Never leaves this PC except to Pulsoid; sealed on disk.
    #[serde(with = "crate::secret::opt", skip_serializing_if = "Option::is_none")]
    pub pulsoid_token: Option<String>,
    /// The wearer's HypeRate API key. Never leaves this PC except to HypeRate; sealed on disk.
    #[serde(with = "crate::secret::opt", skip_serializing_if = "Option::is_none")]
    pub hyperate_key: Option<String>,
    /// The device ID the HypeRate app shows.
    pub hyperate_id: String,
    /// Write the heart rate to avatar parameters too (only names the avatar has).
    pub avatar_params: bool,
    /// The wearer's own parameters, written whether or not `avatar_params` is on (only names the
    /// avatar has).
    pub custom: Vec<HrParam>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum HrSource {
    /// A Bluetooth LE strap or watch with the standard Heart Rate service.
    #[default]
    Bluetooth,
    /// The wearer's Pulsoid account, over Pulsoid's real-time API.
    Pulsoid,
    /// The wearer's HypeRate device, over HypeRate's WebSocket.
    Hyperate,
}

/// Most custom heart rate parameters the window lets the wearer add.
pub const MAX_HR_PARAMS: usize = 16;

/// One avatar parameter the wearer named, and what it shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct HrParam {
    pub name: String,
    pub show: HrShow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum HrShow {
    /// Beats per minute, int 0–255.
    #[default]
    Bpm,
    /// One digit of the rate, int 0–9.
    Ones,
    Tens,
    Hundreds,
    /// Float 0–1 (200 bpm is 1).
    Percent,
    /// Float -1–1 (200 bpm is 1).
    Signed,
    /// Bool that flips on every reading.
    Beat,
    /// Bool, true while a monitor sends.
    Connected,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SteamVrSettings {
    /// Registered with SteamVR and started with it.
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SleepSettings {
    /// Follow OyasumiVR's sleep mode (found on its own; see [`oyasumi`]).
    pub enabled: bool,
    /// Show "Awake" or "Asleep" on the panel.
    pub show_on_panel: bool,
    pub on_sleep: SleepAction,
    /// Look to apply when falling asleep (with [`SleepAction::Look`]), on an avatar without its own in `looks`.
    pub look: Option<i64>,
    /// The same for each avatar, by its id.
    pub looks: BTreeMap<String, i64>,
    /// Start sharing again on waking, if sleep stopped it.
    pub resume_on_wake: bool,
}

impl Default for SleepSettings {
    fn default() -> Self {
        Self { enabled: false, show_on_panel: false, on_sleep: SleepAction::Stop, look: None, looks: BTreeMap::new(), resume_on_wake: false }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SleepAction {
    /// Stop sharing (reason `asleep`).
    #[default]
    Stop,
    /// Apply a look and keep sharing.
    Look,
    /// Only tell the wearer.
    Nothing,
}

/// The leash, for avatars with the OSCLeash prefab: a leash grabbed in game walks the wearer the way it is
/// pulled. It gives way to the OSCLeash app while that runs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LeashSettings {
    pub enabled: bool,
    /// The fastest walk, 1–100 % of a full stick.
    pub strength: u8,
    /// Stretch below this (0–90 %) does not pull.
    pub deadzone: u8,
    /// Stretch above this (1–100 %) runs; 100 never runs.
    pub run: u8,
    /// What says that the leash is grabbed; empty: `Leash_IsGrabbed`.
    pub param: String,
}

impl Default for LeashSettings {
    fn default() -> Self {
        Self { enabled: false, strength: 50, deadzone: 15, run: 70, param: String::new() }
    }
}

/// Speech recognition on this PC, for the integrations that use it: each has its own switch
/// (`height.voice`, `chatbox.captions`, `cum`, trigger words) that works only while this is on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VoiceSettings {
    pub enabled: bool,
    pub lang: crate::speech::Lang,
    /// Listened for at the same time, and used when the first language heard nothing.
    pub second: Option<crate::speech::Lang>,
    /// The microphone everything listens to, as the system knows it. Empty: the default one.
    pub mic: String,
    /// Its name, to show while it isn't there.
    pub mic_name: String,
    /// Use the better recogniser for the captions, once the wearer downloaded it.
    pub better: bool,
    /// Phrases like "I'm cumming". Pregnancy, SPS stats and the cum effect each have a switch to use it.
    pub cum: crate::speech::SpeechSettings,
}

impl Default for VoiceSettings {
    fn default() -> Self {
        Self { enabled: false, lang: Default::default(), second: None, mic: String::new(), mic_name: String::new(), better: true, cum: Default::default() }
    }
}

impl VoiceSettings {
    pub fn second(&self) -> Option<crate::speech::Lang> {
        self.second.filter(|l| *l != self.lang)
    }
}

/// VRChat's chatbox, for the integrations that write in it: each line has its own switch and text
/// (`adult.sps.chatbox`, `adult.pregnancy.plan.chat_*`) that work only while this is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ChatboxSettings {
    pub enabled: bool,
    /// What the wearer says, as text. Needs speech recognition.
    pub captions: bool,
    /// While they are muted in VRChat too.
    pub captions_muted: bool,
    /// Which controls the people watching just changed, never who.
    pub changes: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepBy {
    #[default]
    Percent,
    Cm,
    M,
}

/// What Jackal can do in one step, in the order of its own menu.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JackalStep {
    /// Its next size.
    #[default]
    Next,
    /// Twice or half as tall.
    Double,
    Cm1,
    Cm5,
    Cm25,
    M1,
    M5,
    M25,
}

impl JackalStep {
    pub const ALL: [Self; 8] = [Self::Next, Self::Double, Self::Cm1, Self::Cm5, Self::Cm25, Self::M1, Self::M5, Self::M25];
}

/// The avatar's height, changed by saying "Bigger" or "Smaller" or with the window's buttons.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HeightSettings {
    pub enabled: bool,
    /// It never goes past these, in metres.
    pub min: f32,
    pub max: f32,
    /// How much one step is with VRChat's scaling: percent, or an amount.
    pub by: StepBy,
    /// Percent per step, 1–100.
    pub step: u8,
    /// Metres per step, 0.01–100, whether the window shows them as cm or m.
    pub add: f32,
    /// Seconds one step takes with VRChat's scaling, up to an hour. 0: at once.
    pub grow_s: u16,
    /// How much one step is with Jackal.
    pub jackal_by: JackalStep,
    /// Jackal's speed, 0–9. None: what the wearer has set in the avatar's menu.
    pub jackal_speed: Option<u8>,
    /// Speech recognition listens for "Bigger" and "Smaller".
    pub voice: bool,
    /// The wearer's own microphone is listened to.
    pub mic: bool,
    /// People heard in VRChat may say it too.
    pub others: bool,
    /// How loud someone else has to be, 0–100. VRChat makes far voices quieter.
    pub loud: u8,
    /// What grew by itself goes back after so many minutes without a trigger, over so many minutes.
    pub back: bool,
    pub back_after: u16,
    pub back_over: u16,
    /// Growing goes in so many pulses, 2 to 8. 0: smoothly.
    pub spurts: u8,
    /// The vest feels each.
    pub spurt_vest: bool,
    /// What happens at a height, by avatar.
    pub stages: BTreeMap<String, Vec<Stage>>,
}

/// Most stages of one avatar.
pub const MAX_STAGES: usize = 8;

/// From a height up, or down to it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stage {
    #[serde(default)]
    pub by: StageBy,
    /// In metres, beats a minute or percent.
    pub from: f32,
    pub up: bool,
    pub does: StageDoes,
}

/// What a stage goes by.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StageBy {
    #[default]
    Height,
    Heart,
    Arousal,
    Sweat,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum StageDoes {
    /// It goes back by itself.
    Set { param: String, value: f32 },
    /// A preset, and the one for the way back.
    Look { look: i64, #[serde(default)] back: Option<i64> },
}

impl Default for HeightSettings {
    fn default() -> Self {
        Self { enabled: false, min: 0.2, max: 5.0, by: StepBy::Percent, step: 10, add: 0.1, grow_s: 0, jackal_by: JackalStep::Next, jackal_speed: None, voice: false, mic: true, others: false, loud: 50, back: true, back_after: 10, back_over: 5, spurts: 0, spurt_vest: false, stages: BTreeMap::new() }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct XsOverlaySettings {
    /// Asks, warnings and news of the other integrations show as XSOverlay notifications.
    pub enabled: bool,
    /// Kinds of news the wearer switched on or off; the rest are as [`xsoverlay::Topic::usual`].
    pub topics: BTreeMap<xsoverlay::Topic, bool>,
    /// The page for the wrist (see [`crate::wrist`]).
    pub wrist: bool,
    /// The secret in its address. Sealed on disk.
    #[serde(with = "crate::secret::opt", skip_serializing_if = "Option::is_none")]
    pub wrist_key: Option<String>,
}

impl XsOverlaySettings {
    pub fn shows(&self, t: xsoverlay::Topic) -> bool {
        self.topics.get(&t).copied().unwrap_or_else(|| t.usual())
    }
}

/// A haptic vest: viewers may touch it, and the wearer picks what else they feel on it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VestSettings {
    pub enabled: bool,
    pub kind: vest::VestKind,
    /// Where the OWO app is; empty looks for it on the network.
    pub owo_address: String,
    /// Nothing is ever felt stronger than this, 0–100.
    pub max_level: u8,
    /// The baby's kicks and contractions, in the belly.
    pub kicks: bool,
    /// The wearer's own heartbeat, from the heart rate monitor.
    pub heart: bool,
    /// Headpats and boops the counters see.
    pub touches: bool,
    /// How deep SPS says something is.
    pub deep: bool,
    /// Heavy pulses while they are close to a finish.
    pub close: bool,
    /// An OWO vest uses electric pulses, so it has its own switch for the kicks, off until the wearer confirms it.
    pub owo_kicks: bool,
    /// The same for everything other avatars set off: headpats, boops, depth, struggles and hugs.
    pub owo_others: bool,
    /// What viewers do on the Kinks card: a pump, a treat, being locked up. With its own switch for an OWO too.
    pub kinks: bool,
    pub owo_kinks: bool,
}

impl VestSettings {
    pub fn feels_kicks(&self) -> bool {
        if self.kind == vest::VestKind::Owo { self.owo_kicks } else { self.kicks }
    }

    pub fn feels_kinks(&self) -> bool {
        if self.kind == vest::VestKind::Owo { self.owo_kinks } else { self.kinks }
    }

    /// What other avatars set off may reach it. They can fake any signal.
    pub fn feels_others(&self) -> bool {
        self.kind != vest::VestKind::Owo || self.owo_others
    }
}

impl Default for VestSettings {
    fn default() -> Self {
        Self { enabled: false, kind: Default::default(), owo_address: String::new(), max_level: 40, kicks: true, heart: false, touches: false, deep: false, close: false, owo_kicks: false, owo_others: false, kinks: false, owo_kinks: false }
    }
}

/// Shockers and toys. Each one stays off until the wearer turns it on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AdultSettings {
    /// By avatar id: what the wearer is on it.
    pub bodies: BTreeMap<String, crate::species::Body>,
    pub openshock: OpenShockSettings,
    pub pishock: PiShockSettings,
    pub toys: ToySettings,
    pub lovense: LovenseSettings,
    pub shock_button: ShockButtonSettings,
    pub pregnancy: PregnancySettings,
    pub coyote: CoyoteSettings,
    /// Count thrusts (from SPS, or a thrust counter prefab).
    pub thrust: CounterCfg,
    /// Sessions, thrusts, time, depth and pace from SPS.
    pub sps: SpsSettings,
    pub vore: crate::vore::VoreSettings,
    pub kink: crate::kink::KinkSettings,
    /// The Z Arousal Framework on the avatar.
    pub arousal: crate::engine::ArousalSettings,
    /// The avatar's musk comes from cum, heat, sweat and feet.
    pub musk: crate::engine::MuskSettings,
    pub chaster: ChasterSettings,
    pub emlalock: EmlalockSettings,
}

/// SPS stats, kept on this PC.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SpsSettings {
    pub enabled: bool,
    /// Minutes without contact that end a session, 1–60.
    pub idle_min: u8,
    /// What panels with the SPS stats widget get.
    pub show: SpsShow,
    /// Write `chat_text` in the VRChat chatbox during a session.
    pub chatbox: bool,
    /// May hold {thrusts}, {time}, {pace}, {depth}, {today} and {total}.
    pub chat_text: String,
    /// Count partners, without who they are.
    pub partners: bool,
    /// Seconds of contact that make someone a partner, 5–600.
    pub partner_s: u16,
    /// Zones that move together count as one partner.
    pub rhythm: bool,
    /// The wearer saying it counts here, through `speech.cum`.
    pub voice: bool,
    /// Each finish is less than the one before, until they rested.
    pub recover: bool,
    /// Minutes from empty to full, 5–600.
    pub recover_min: u16,
    /// The avatar's cum effect.
    pub effect: crate::engine::CumEffect,
    /// What the avatar's cock does by itself.
    pub reacts: crate::engine::CockReacts,
}

impl Default for SpsSettings {
    fn default() -> Self {
        Self { enabled: false, idle_min: 5, show: SpsShow::default(), chatbox: false, chat_text: "♡ {thrusts} thrusts in {time}".into(), partners: false, partner_s: 30, rhythm: false, voice: false, recover: true, recover_min: 30, effect: Default::default(), reacts: Default::default() }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SpsShow {
    /// Contact, depth and pace right now.
    pub now: bool,
    pub session: bool,
    /// Today and the last 7 days.
    pub today: bool,
    pub total: bool,
    pub records: bool,
    pub split: bool,
    /// Each zone, by its name on the avatar.
    pub zones: bool,
}

impl Default for SpsShow {
    fn default() -> Self {
        Self { now: true, session: true, today: false, total: true, records: false, split: false, zones: false }
    }
}

impl SpsShow {
    pub fn any(&self) -> bool {
        self.now || self.session || self.today || self.total || self.records || self.split || self.zones
    }
}

/// Locks on the wearer's Chaster account.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ChasterSettings {
    pub enabled: bool,
    /// The wearer's developer token. Never leaves this PC; sealed on disk.
    #[serde(with = "crate::secret::opt", skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    pub rules: LockRules,
}

/// The session on the wearer's Emlalock account.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct EmlalockSettings {
    pub enabled: bool,
    pub user_id: String,
    /// The account's API key. Never leaves this PC; sealed on disk.
    #[serde(with = "crate::secret::opt", skip_serializing_if = "Option::is_none")]
    pub apikey: Option<String>,
    pub rules: LockRules,
}

/// What viewers may do with the locks of one service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LockRules {
    /// The name on panels; empty uses the service's name.
    pub name: String,
    pub show_time: bool,
    /// The most one press adds, in minutes, 0–1440. 0: viewers only look.
    pub max_min: u32,
    /// The most all viewers add in 24 hours, in minutes, 0–10080.
    pub day_min: u32,
    /// Seconds between two presses, across all viewers, 10–3600.
    pub cooldown_s: u32,
    /// Viewers may take time off too (Chaster only, when the lock's permissions allow it).
    pub allow_remove: bool,
}

impl Default for LockRules {
    fn default() -> Self {
        Self { name: String::new(), show_time: true, max_min: 15, day_min: 120, cooldown_s: 60, allow_remove: false }
    }
}

/// A DG-LAB Coyote 3.0 e-stim box over Bluetooth. Viewers set strength and play waveforms, never above
/// the wearer's max per channel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CoyoteSettings {
    pub enabled: bool,
    /// The strongest strength viewers may set, per channel (A, B), 0–200. 0 hides the channel.
    pub max: [u8; 2],
    /// The wearer's names for the channels.
    pub labels: [String; 2],
}

impl Default for CoyoteSettings {
    fn default() -> Self {
        Self { enabled: false, max: [40, 40], labels: ["A".into(), "B".into()] }
    }
}

/// The VRC Shock Button app: viewers may press the button. The app picks the strength and length.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShockButtonSettings {
    pub enabled: bool,
    /// Seconds between two presses, across all viewers, 3–600.
    pub cooldown_s: u16,
}

/// The shortest gap between two Shock Button presses.
pub const MIN_BUTTON_COOLDOWN_S: u16 = 3;
pub const MAX_BUTTON_COOLDOWN_S: u16 = 600;

impl Default for ShockButtonSettings {
    fn default() -> Self {
        Self { enabled: false, cooldown_s: 15 }
    }
}

/// Show pregnancy status on panels with the womb card, and maybe run the pregnancy (`plan.run`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PregnancySettings {
    pub enabled: bool,
    pub plan: crate::pregnancy::Plan,
    /// The bridge window shows the womb cut open instead of the anime style pictures. Panels never do.
    pub cutaway: bool,
    /// The womb's color in the bridge window as `#rrggbb`; empty: its own pink. Panels never get it.
    pub womb_color: String,
    /// Saying it counts here too, through `speech.cum`.
    pub voice: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OpenShockSettings {
    pub enabled: bool,
    /// The wearer's API token. Never leaves this PC; sealed on disk.
    #[serde(with = "crate::secret::opt", skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    pub api_url: String,
    /// Shockers the wearer exposed, by OpenShock id, with the wearer's caps.
    pub shockers: BTreeMap<String, ShockerCaps>,
}

impl Default for OpenShockSettings {
    fn default() -> Self {
        Self { enabled: false, token: None, api_url: openshock::DEFAULT_API.into(), shockers: BTreeMap::new() }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PiShockSettings {
    pub enabled: bool,
    /// The PiShock.com username the commands are sent as.
    pub username: String,
    /// The account's API key. Never leaves this PC; sealed on disk.
    #[serde(with = "crate::secret::opt", skip_serializing_if = "Option::is_none")]
    pub apikey: Option<String>,
    /// Shockers by the bridge's own number (the wire id is `ps:<n>`), each with its share code.
    pub shockers: BTreeMap<String, PiShocker>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PiShocker {
    /// The share code made on PiShock.com. Never leaves this PC; sealed on disk.
    #[serde(with = "crate::secret::opt", skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    pub caps: ShockerCaps,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShockerCaps {
    pub name: String,
    /// Shown on the panel at all.
    pub exposed: bool,
    /// Shock stays off until the wearer enables it; vibrate and beep work without it.
    pub shock_enabled: bool,
    /// 1–100.
    pub max_intensity: u8,
    /// OpenShock 300–30000, PiShock 1000–15000 (the services' ranges).
    pub max_duration_ms: u16,
    /// Gap between two actions on this shocker, across all viewers, 0–60000. 0 = none.
    pub cooldown_ms: u16,
}

impl Default for ShockerCaps {
    fn default() -> Self {
        Self { name: String::new(), exposed: false, shock_enabled: false, max_intensity: 25, max_duration_ms: 1000, cooldown_ms: DEFAULT_COOLDOWN_MS }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToySettings {
    /// Bluetooth toys through Intiface Central (Buttplug protocol).
    pub enabled: bool,
    pub intiface_url: String,
    /// The strongest level viewers can set, 0–100.
    pub max_level: u8,
}

impl Default for ToySettings {
    fn default() -> Self {
        Self { enabled: false, intiface_url: toys::DEFAULT_URL.into(), max_level: 100 }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LovenseSettings {
    /// Lovense Remote's local "game mode" API.
    pub enabled: bool,
    pub url: String,
    /// The strongest level viewers can set, 0–100.
    pub max_level: u8,
}

impl Default for LovenseSettings {
    fn default() -> Self {
        Self { enabled: false, url: lovense::DEFAULT_URL.into(), max_level: 100 }
    }
}

impl IntegrationSettings {
    pub fn openshock_on(&self) -> bool {
        self.adult.openshock.enabled && self.adult.openshock.token.is_some()
    }

    pub fn pishock_on(&self) -> bool {
        let p = &self.adult.pishock;
        p.enabled && !p.username.trim().is_empty() && p.apikey.is_some()
    }

    /// The share codes to send with, by the bridge's number. Empty codes are left out.
    pub fn pishock_codes(&self) -> BTreeMap<String, String> {
        self.adult
            .pishock
            .shockers
            .iter()
            .filter_map(|(id, s)| s.code.as_ref().filter(|c| !c.trim().is_empty()).map(|c| (id.clone(), c.trim().to_string())))
            .collect()
    }

    pub fn toys_on(&self) -> bool {
        self.adult.toys.enabled
    }

    pub fn lovense_on(&self) -> bool {
        self.adult.lovense.enabled
    }

    pub fn shock_button_on(&self) -> bool {
        self.adult.shock_button.enabled
    }

    pub fn coyote_on(&self) -> bool {
        self.adult.coyote.enabled
    }

    pub fn chaster_on(&self) -> bool {
        self.adult.chaster.enabled && self.adult.chaster.token.is_some()
    }

    pub fn emlalock_on(&self) -> bool {
        let e = &self.adult.emlalock;
        e.enabled && !e.user_id.trim().is_empty() && e.apikey.is_some()
    }

    /// The rules of a lock service, while it is on.
    pub fn lock_rules(&self, service: locks::LockService) -> Option<&LockRules> {
        match service {
            locks::LockService::Chaster => self.chaster_on().then_some(&self.adult.chaster.rules),
            locks::LockService::Emlalock => self.emlalock_on().then_some(&self.adult.emlalock.rules),
        }
    }

    pub fn pregnancy_on(&self) -> bool {
        self.adult.pregnancy.enabled
    }

    /// The shockers viewers may see, with the wearer's caps: OpenShock's, then PiShock's.
    pub fn exposed_shockers(&self) -> Vec<Shocker> {
        self.shockers(false)
    }

    /// Every shocker the wearer has set up, for their own use.
    pub fn all_shockers(&self) -> Vec<Shocker> {
        self.shockers(true)
    }

    fn shockers(&self, all: bool) -> Vec<Shocker> {
        let shocker = |id: String, c: &ShockerCaps, range| (all || c.exposed).then(|| shocker(id, c, range));
        let mut out = Vec::new();
        if self.openshock_on() {
            let range = (openshock::MIN_DURATION_MS, openshock::MAX_DURATION_MS, 100);
            out.extend(self.adult.openshock.shockers.iter().filter_map(|(id, c)| shocker(id.clone(), c, range)));
        }
        if self.pishock_on() {
            let codes = self.pishock_codes();
            let range = (pishock::MIN_DURATION_MS, pishock::MAX_DURATION_MS, pishock::STEP_MS);
            out.extend(
                self.adult
                    .pishock
                    .shockers
                    .iter()
                    .filter(|(id, _)| codes.contains_key(*id))
                    .filter_map(|(id, s)| shocker(format!("{}{id}", pishock::PREFIX), &s.caps, range)),
            );
        }
        out
    }

    /// The same settings with secrets removed, for the window.
    pub fn redacted(&self) -> Self {
        let mut s = self.clone();
        s.heart_rate.pulsoid_token = s.heart_rate.pulsoid_token.as_ref().map(|_| String::new());
        s.xsoverlay.wrist_key = None;
        s.heart_rate.hyperate_key = s.heart_rate.hyperate_key.as_ref().map(|_| String::new());
        s.adult.openshock.token = s.adult.openshock.token.as_ref().map(|_| String::new());
        s.adult.pishock.apikey = s.adult.pishock.apikey.as_ref().map(|_| String::new());
        s.adult.chaster.token = s.adult.chaster.token.as_ref().map(|_| String::new());
        s.adult.emlalock.apikey = s.adult.emlalock.apikey.as_ref().map(|_| String::new());
        for p in s.adult.pishock.shockers.values_mut() {
            p.code = p.code.as_ref().map(|_| String::new());
        }
        s
    }
}

/// One shocker as on the wire, its length capped to the service's `(min, max, step)`.
fn shocker(id: String, c: &ShockerCaps, (min, max, step): (u16, u16, u16)) -> Shocker {
    let max_duration_ms = c.max_duration_ms.clamp(min, max) / step * step;
    Shocker {
        name: if c.name.trim().is_empty() { id.clone() } else { c.name.clone() },
        id,
        shock_enabled: c.shock_enabled,
        max_intensity: c.max_intensity.clamp(1, 100),
        max_duration_ms: max_duration_ms.max(min),
        min_duration_ms: min,
        duration_step_ms: step,
        cooldown_ms: c.cooldown_ms.min(MAX_COOLDOWN_MS),
    }
}

/// Where a toy is reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ToySource {
    Intiface,
    Lovense,
}

impl ToySource {
    /// Toy ids on the wire carry their source, e.g. `bp:3` or `lv:abc123`.
    pub fn prefix(self) -> &'static str {
        match self {
            ToySource::Intiface => "bp:",
            ToySource::Lovense => "lv:",
        }
    }

    pub fn of(id: &str) -> Option<(ToySource, &str)> {
        [ToySource::Intiface, ToySource::Lovense].into_iter().find_map(|s| id.strip_prefix(s.prefix()).map(|rest| (s, rest)))
    }
}

/// From an integration task to the runtime.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// `None`: the monitor went away.
    HeartRate(Option<u16>),
    /// `None`: nothing plays.
    Track(Option<Track>),
    /// The VRC Shock Button or Pregnancy-OSC started or stopped.
    Apps(apps::OtherApps),
    /// OyasumiVR's sleep mode; `None` while OyasumiVR is not running.
    Sleep(Option<bool>),
    /// The toys one source has now (ids already prefixed).
    Toys { source: ToySource, toys: Vec<Toy> },
    /// The shockers on the wearer's OpenShock account (id, name).
    ShockersFound(Vec<(String, String)>),
    /// The e-stim box now; `None` when it is not connected.
    Estim(Option<nyamote_protocol::bridge::EstimLive>),
    /// The vest and its app, when that changes.
    Vest(vest::VestLink),
    /// The active locks on one service now.
    Locks { service: locks::LockService, locks: Vec<locks::LockFound> },
    /// The service did not take a change of the timer.
    LockRefused { service: locks::LockService, seconds: i32 },
    /// Everything that listens.
    Speech(crate::speech::SpeechEvent),
    /// A tip, a follow, a chat command and the like.
    Stream(crate::stream::StreamEvent),
    /// How the connection to a platform is; `None`: not wanted any more.
    StreamLink { service: &'static str, state: Option<crate::engine::stream::LinkState> },
    /// Something the wearer should know (a device refused, a token is wrong).
    Problem { title: String, body: String },
}
