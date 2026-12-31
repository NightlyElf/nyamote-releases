//! Messages between the desktop bridge and the server on `/ws/bridge`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::carry::Carried;
use crate::close::Close;
use crate::prefabs::CounterKind;
use crate::{ParamInfo, Value};

pub type ViewerId = u64;

/// The server is under maintenance: the body of the 503 a bridge gets when it connects, and of the
/// public `/status`. Every field may be missing (older servers send plain text).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MaintenanceNotice {
    /// "manual", "migration" or "restore".
    pub reason: Option<String>,
    /// A few words from the admin.
    pub message: Option<String>,
    /// When it started and when it should end (unix seconds).
    pub since: Option<i64>,
    pub until: Option<i64>,
}

/// The account is suspended: the body of the 403 a bridge gets when it connects. The bridge says so, keeps
/// sharing off and tries again now and then.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SuspendedNotice {
    /// Always "suspended", so another 403 (a proxy's, say) isn't taken for one.
    pub error: String,
    /// A few words from the admin.
    pub reason: Option<String>,
    /// When it started (unix seconds).
    pub since: Option<i64>,
}

/// [`SuspendedNotice::error`], and the error code the website gets.
pub const SUSPENDED: &str = "suspended";

/// Bridge → server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum BridgeMsg {
    /// First message after connecting.
    Hello {
        protocol: u32,
        app_version: String,
        /// VRChat user id (`usr_…`), when the bridge knows it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        vrc_user: Option<String>,
        /// Sharing on or off in the bridge right now. Older bridges leave it out (then: on).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sharing: Option<bool>,
        /// Safety mode on or off in the bridge right now. Older bridges leave it out.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        safe_mode: Option<bool>,
    },
    /// The avatar now worn, with its full parameter list (blocked ones already removed).
    Avatar {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        params: Vec<ParamInfo>,
    },
    /// VRChat closed or no avatar is known.
    AvatarUnload,
    /// Parameter values changed in game (coalesced).
    Params { changes: BTreeMap<String, Value> },
    /// Sharing was started or stopped from the bridge, tray, wrist or by Safe Mode / sleep.
    Sharing {
        on: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<StopReason>,
    },
    /// Which integrations are switched on, so the panel can show their cards and controls.
    Integrations(IntegrationState),
    /// Heart rate in bpm, or `None` when the monitor went away.
    HeartRate { bpm: Option<u16> },
    /// Pregnancy status, or `None` when the app or the parameters went away.
    Pregnancy { status: Option<Pregnancy> },
    NowPlaying { track: Option<Track> },
    /// The wearer answered an "ask" request (from the bridge window or XSOverlay).
    AskReply {
        viewer: ViewerId,
        admit: bool,
        /// Let in for good: next time they come in without asking. Older servers let them in once.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        always: bool,
        /// Let in once, and out again after this long. Older servers let them stay.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        minutes: Option<u32>,
    },
    /// A code for someone who asks: a supporter of the wearer's stream can type it in their chat to let them in. Older servers ignore it.
    AskCode { viewer: ViewerId, code: String },
    /// The wearer removed a viewer; `block` keeps them out.
    Kick {
        viewer: ViewerId,
        block: bool,
        /// How long the block lasts. Without it: until the wearer unblocks them.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        minutes: Option<u32>,
    },
    /// The wearer picked a look from the bridge or the wrist.
    UseLook { look: i64 },
    /// Safety mode in the bridge: while on, toys, shockers and the Shock Button are stopped.
    SafeMode { on: bool },
    Pong { n: u64 },
    /// The e-stim box now: actual strength per channel, battery, what plays. `None` when it went
    /// away. Sent when it changes. Older servers ignore it.
    EstimStatus { status: Option<EstimLive> },
    /// Headpats, boops and thrusts counted since the last message (only kinds above zero). Older
    /// servers ignore it.
    Counted { counts: Vec<Count> },
    /// The wearer reset a counter to zero from the bridge window.
    CounterReset { kind: CounterKind },
    /// The SPS stats the wearer lets panels show, at most once a second. `None` when there is nothing to
    /// show (off, or not sharing). Older servers ignore it.
    SpsStats { stats: Option<SpsStats> },
    /// Who is inside, without names, at most once a second. `None` when there is nothing to show (off, or not
    /// sharing). Older servers ignore it.
    Vore { status: Option<VoreStatus> },
    /// The wearer's answer to a viewer who asked to be eaten. Older servers ignore it.
    VoreAnswer { who: String, yes: bool },
    /// What the Kinks integration shows, at most once a second. `None` when there is nothing to show (off, or not
    /// sharing). Older servers ignore it.
    Kinks { status: Option<crate::kink::KinkStatus> },
    /// The wearer wants a number for their avatar to show, or none any more. Older servers ignore these three.
    LinkOffer {
        kind: Option<LinkKind>,
        /// "Auto share" asks by itself, for these people only. What goes wrong is then no news for the wearer.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        auto: Option<LinkWho>,
    },
    /// The wearer said yes to a number that an avatar close by showed.
    LinkHeard {
        kind: LinkKind,
        code: u16,
        /// "Auto share" said it, and for whom.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        auto: Option<LinkWho>,
    },
    /// The wearer's answer to [`ServerMsg::LinkAsk`].
    LinkAnswer { id: u64, yes: bool },
    /// The avatar can link with partners who are close ("Meeting in game"). Sent when that changes. `on: false`
    /// ends every link, also when the wearer left the world. Older servers ignore these two.
    Together {
        on: bool,
        /// "Unlink when far": without hearing each other for [`TOGETHER_SECS`] a link ends.
        #[serde(default)]
        far: bool,
    },
    /// An avatar close by said this number, a [`ServerMsg::TogetherCode`]. Sent each time it is heard.
    TogetherHeard { code: u16 },
    /// The wearer sends one of their saved toy patterns to whoever is close, by its button in the avatar's menu
    /// (1 to [`PATTERN_SLOTS`]). `None` ends it. Older servers ignore these three.
    PatternSend { slot: Option<u8> },
    /// An avatar close by plays this one. Sent again while it is heard; without that it stops. `secs` is the
    /// longest the wearer lets one run.
    PatternHeard { code: u16, secs: u16 },
    /// The wearer ends what others play on their toys.
    PatternStop,
    /// Someone's avatar said that they finished in the wearer, who shares how that goes with them ("Share pregnancies"):
    /// a number to say back. `ids`: who has a share in the same one already. `mls`: the amounts
    /// their avatar told, so nobody else's finish fits. Older servers ignore these six.
    CarryOffer { token: u32, who: LinkWho, ids: Vec<i64>, mls: Vec<u16>, state: Carried },
    /// The avatar the wearer finished in said this number. `mls`: what the wearer's avatar told lately.
    CarryHeard { code: u16, who: LinkWho, mls: Vec<u16> },
    /// How it goes now, from the one who carries.
    CarryState { id: i64, state: Carried },
    /// The other one has the end of it, or wants no more.
    CarrySeen { id: i64 },
    /// On a new connection: the ones the wearer follows. The server says what is new of each, or that it is over.
    CarryHello { ids: Vec<i64> },
    /// The wearer doesn't share pregnancies: all of theirs end, both ways round.
    CarryOff,
    /// For the partners linked with the wearer now. Older servers ignore it.
    Close { what: Close },
}

/// Who "Auto share" is for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkWho {
    /// Friends on Nyamote.
    #[default]
    Friends,
    Anyone,
}

/// What two wearers can do when they meet in game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkKind {
    /// The one with the number lets the other on their panel.
    Panel,
    /// They become partners.
    Partner,
}

/// Toy patterns that have a button in the avatar's menu.
pub const PATTERN_SLOTS: u8 = 6;
/// How long someone else's pattern may run, in seconds.
pub const PATTERN_SECS: std::ops::RangeInclusive<u16> = 10..=1800;

/// With "Unlink when far", two who don't hear each other for this many seconds aren't linked any more.
pub const TOGETHER_SECS: u64 = 90;

/// A number works this long, in seconds.
pub const LINK_SECS: u64 = 60;

/// How many of one kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Count {
    pub kind: CounterKind,
    pub n: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    Wearer,
    SafeMode,
    Asleep,
    AppClosing,
    /// The wearer pressed stop in the dashboard (the server sent `stop_sharing`).
    Dashboard,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntegrationState {
    #[serde(default)]
    pub heart_rate: bool,
    #[serde(default)]
    pub music: bool,
    /// Shockers the wearer exposed (OpenShock ids, or `ps:<n>` for PiShock), with their display names and limits.
    #[serde(default)]
    pub shockers: Vec<Shocker>,
    /// Toys from Bluetooth or Lovense Remote.
    #[serde(default)]
    pub toys: Vec<Toy>,
    /// Viewers may press the VRC Shock Button: the wearer allows it, the app runs and the avatar
    /// has the button. Older bridges leave it out.
    #[serde(default)]
    pub shock_button: bool,
    /// The wearer shows pregnancy status and the avatar has a pregnancy system.
    #[serde(default)]
    pub pregnancy: bool,
    /// OyasumiVR's sleep mode, when the wearer shows it on the panel and OyasumiVR runs. Older bridges
    /// leave it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asleep: Option<bool>,
    /// A connected e-stim box (DG-LAB Coyote) the wearer lets viewers drive. Older bridges leave it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estim: Option<Estim>,
    /// A haptic vest viewers may touch. Older bridges leave it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vest: Option<Vest>,
    /// Counters running on the bridge (the wearer switched them on). Older bridges leave it out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub counters: Vec<CounterKind>,
    /// Timed locks (Chaster, Emlalock) the wearer shows. Older bridges leave it out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub locks: Vec<TimeLock>,
    /// SPS stats run and the wearer lets panels show some. Older bridges leave it out.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sps: bool,
    /// Vore is on. Older bridges leave it out.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub vore: bool,
    /// Something of the Kinks integration is on. Older bridges leave it out.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub kinks: bool,
}

/// SPS stats for the panels. Each part is there only when the wearer shows it. The history itself stays
/// on the wearer's PC.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SpsStats {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub now: Option<SpsNow>,
    /// The session going on; zeros between sessions.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<SpsSum>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub today: Option<SpsSum>,
    /// The last 7 days, today included.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub week: Option<SpsSum>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<SpsSum>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub records: Option<SpsRecords>,
    /// All thrusts by the wearer themself, and by others.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub solo: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub partner: Option<u64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub zones: Vec<SpsZone>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpsNow {
    pub active: bool,
    /// Percent of the plug.
    pub depth: u8,
    /// Thrusts per minute.
    pub pace: u16,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpsSum {
    pub thrusts: u64,
    pub secs: u64,
    #[serde(default)]
    pub sessions: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpsRecords {
    /// The longest session, in seconds.
    pub longest: u32,
    /// The most thrusts in a session.
    pub most: u64,
    /// Thrusts per minute.
    pub fastest: u16,
    /// Percent.
    pub deepest: u8,
}

/// A socket or plug, by its name on the avatar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpsZone {
    pub name: String,
    #[serde(default)]
    pub plug: bool,
    pub thrusts: u64,
    pub secs: u64,
}

/// A chastity device, cuffs or a lockbox kept shut by a timer at Chaster or Emlalock. Viewers may only
/// change the timer, never open it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimeLock {
    /// The bridge's own id; it says nothing about the wearer's account there.
    pub id: String,
    pub name: String,
    /// "Chaster" or "Emlalock".
    pub service: String,
    /// When the timer ends (unix seconds); absent when it is hidden.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ends_at: Option<i64>,
    #[serde(default)]
    pub frozen: bool,
    #[serde(default)]
    pub test: bool,
    /// The most one press adds, in seconds. 0: viewers only look.
    pub max_s: u32,
    /// How much viewers can still add in these 24 hours.
    pub left_s: u32,
    /// Viewers may take time off too, at most `max_s` a press.
    #[serde(default)]
    pub can_remove: bool,
    /// Gap between two presses, across all viewers.
    pub cooldown_s: u32,
}

/// The smallest change of a lock's timer.
pub const MIN_LOCK_S: u32 = 60;
/// The most one press can add or take off (a day), whatever the wearer set.
pub const MAX_LOCK_S: u32 = 86_400;

/// Spots on a vest: 0–19 the front, 20–39 the back, each four across and five down, seen from outside.
pub const VEST_SPOTS: usize = 40;
/// Most spots in one touch.
pub const MAX_VEST_TOUCH: usize = 8;

/// A haptic vest the wearer has on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Vest {
    /// "bHaptics vest" or "OWO vest".
    pub name: String,
}

/// One time slice of an e-stim waveform lasts this long.
pub const ESTIM_STEP_MS: u16 = 25;
/// The longest waveform: 400 slices, 10 seconds. It loops.
pub const MAX_ESTIM_STEPS: usize = 400;
/// The device's own strength scale: 0–200 per channel.
pub const ESTIM_MAX_STRENGTH: u8 = 200;
/// Waveform frequency, as the pulse period in ms (DG-LAB's 10–1000 scale).
pub const ESTIM_FREQ: (u16, u16) = (10, 1000);

/// An e-stim box with its channels, as the wearer allows them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Estim {
    /// The model, e.g. "DG-LAB Coyote 3.0".
    pub name: String,
    pub channels: Vec<EstimChannel>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EstimChannel {
    /// The wearer's name for it ("A", "Thighs" …).
    pub label: String,
    /// The strongest strength viewers may set, 0–200; 0 hides the channel.
    pub max: u8,
}

/// One 25 ms slice of a waveform: pulse period in ms (10–1000) and pulse intensity 0–100.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EstimStep(pub u16, pub u8);

/// What the e-stim box does now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct EstimLive {
    /// Actual strength per channel, as the box reports it (0–200).
    pub strength: Vec<u8>,
    /// A waveform plays on the channel.
    pub playing: Vec<bool>,
    /// 0–100, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub battery: Option<u8>,
}

/// Who runs the pregnancy the panel shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PregnancySource {
    /// The avatar's own counter, or an app that only sets the first three fields.
    #[default]
    Avatar,
    /// The avatar system's companion app, on the wearer's PC.
    Companion,
    /// The Nyamote bridge.
    Nyamote,
}

/// Pregnancy status. Only the first three fields are always there: older bridges send no others, and
/// the rest stay at their defaults when nothing on the wearer's PC tells them.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Pregnancy {
    pub pregnant: bool,
    /// 0–100.
    pub progress: u8,
    pub children: u8,
    #[serde(default)]
    pub source: PregnancySource,
    /// Tenths of a pregnancy week: 400 is the due date, more is overdue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub week10: Option<u16>,
    /// When it is due, unix seconds, while the clock runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_at: Option<i64>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub paused: bool,
    /// How fertile the wearer is: 0 low, 1 medium, 2 high, 3 peak.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fertile: Option<u8>,
    /// Waiting to find out.
    #[serde(default, skip_serializing_if = "is_false")]
    pub waiting: bool,
    /// When the wait ends, unix seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait_until: Option<i64>,
    /// 0 none, 1 early labor, 2 the water broke, 3 pushing (or laying), 4 born (or laid).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub labor: u8,
    /// Size beyond a full-term belly, 0–100.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub extra: u8,
    /// What the baby does now: 0 nothing, 1 a little kick, 2 a strong one, 3 a big one, 4 a contraction.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub movement: u8,
    /// Kicks since the bridge started.
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub kicks: u32,
    /// Eggs instead of babies.
    #[serde(default, skip_serializing_if = "is_false")]
    pub eggs: bool,
    /// Eggs already laid, keeping warm, and when the next ones hatch (unix seconds).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub clutch: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hatch_at: Option<i64>,
    /// The belly is hidden in game now.
    #[serde(default, skip_serializing_if = "is_false")]
    pub hidden: bool,
    /// The other parent, when the wearer typed one and shows it. At most [`MAX_PARTNER`] characters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub partner: Option<String>,
    /// What the babies are, one by one; while nobody is pregnant, the newborns or the eggs keeping warm. Empty: humanoid.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kin: Vec<crate::species::Species>,
    /// What viewers can do with it, as the wearer allows. Older bridges never send it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub play: Option<Play>,
}

/// What is open to viewers now. All of it is off until the wearer turns it on.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Play {
    /// Pat the belly.
    pub pat: bool,
    /// Guess how many there are, until week 12.
    pub count: bool,
    /// Guess the day of the birth, until week 36.
    pub day: bool,
    /// The wearer's names to vote on, and the votes for each. Viewers can't add names.
    pub names: Vec<String>,
    pub votes: Vec<u16>,
    /// How many people guessed.
    pub guesses: u16,
}

/// Names to vote on, and the longest.
pub const MAX_NAMES: usize = 6;
pub const NAME_CHARS: usize = 24;
/// Days of a pregnancy that can be guessed for the birth: 33 weeks to 43 weeks.
pub const BIRTH_DAYS: std::ops::RangeInclusive<u16> = 231..=301;

/// One thing a viewer does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum PlayAct {
    Pat,
    /// How many there are, 1–8.
    Count { n: u8 },
    /// The day of the pregnancy it is born on, in [`BIRTH_DAYS`].
    Day { day: u16 },
    /// One of the names in [`Play::names`].
    Vote { name: String },
}

/// How someone is eaten, and so which part of the wearer grows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VoreKind {
    /// The belly.
    Oral,
    /// The balls.
    Cock,
    /// The breasts.
    Breast,
    /// The butt; the belly grows.
    Anal,
}

impl VoreKind {
    pub const ALL: [VoreKind; 4] = [VoreKind::Oral, VoreKind::Cock, VoreKind::Breast, VoreKind::Anal];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VoreStage {
    Swallow,
    Held,
    Digest,
}

/// Most people inside at once.
pub const MAX_VORE: usize = 20;

/// What the wearer shows of the people inside. Names the wearer typed never leave their PC.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoreStatus {
    #[serde(default)]
    pub inside: Vec<VoreGuest>,
    /// Viewers may make them struggle.
    #[serde(default)]
    pub struggle: bool,
    /// The ways viewers may ask to be eaten; empty: they can't ask.
    #[serde(default)]
    pub ask: Vec<VoreKind>,
    /// Digestion is on, so whoever asks knows.
    #[serde(default)]
    pub digests: bool,
    /// The wearer is inside someone themself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eaten: Option<VoreEaten>,
}

/// How far the wearer is, inside someone else: held, or digesting with a percentage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoreEaten {
    pub stage: VoreStage,
    #[serde(default)]
    pub pct: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoreGuest {
    /// The viewer, as in [`ServerMsg::VoreAsk`], when they asked from a panel. The server keeps this to itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub who: Option<String>,
    pub kind: VoreKind,
    pub stage: VoreStage,
    /// How far the stage is, 0–100 in steps of 5. 0 while held.
    #[serde(default)]
    pub pct: u8,
}

/// As many of them as are ever drawn.
pub const MAX_KIN: usize = 40;

/// The longest name of the other parent, in characters.
pub const MAX_PARTNER: usize = 32;

fn is_false(b: &bool) -> bool {
    !*b
}

fn is_zero(n: &u8) -> bool {
    *n == 0
}

fn is_zero_u32(n: &u32) -> bool {
    *n == 0
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shocker {
    pub id: String,
    pub name: String,
    /// Shock stays off until the wearer enables it.
    pub shock_enabled: bool,
    /// 1–100.
    pub max_intensity: u8,
    pub max_duration_ms: u16,
    /// The shortest command the service accepts (OpenShock 300 ms, PiShock 1 s).
    #[serde(default = "default_min_duration_ms")]
    pub min_duration_ms: u16,
    /// Lengths go in steps of this (PiShock counts whole seconds).
    #[serde(default = "default_duration_step_ms")]
    pub duration_step_ms: u16,
    /// The wearer's gap between two actions on this shocker, across all viewers. 0 = none.
    /// Bridges that leave it out get [`DEFAULT_COOLDOWN_MS`].
    #[serde(default = "default_cooldown_ms")]
    pub cooldown_ms: u16,
}

/// The cooldown of a shocker whose bridge does not report one.
pub const DEFAULT_COOLDOWN_MS: u16 = 1000;
/// The longest cooldown a wearer can set.
pub const MAX_COOLDOWN_MS: u16 = 60_000;

fn default_cooldown_ms() -> u16 {
    DEFAULT_COOLDOWN_MS
}

fn default_min_duration_ms() -> u16 {
    300
}

fn default_duration_step_ms() -> u16 {
    100
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Toy {
    pub id: String,
    pub name: String,
    /// One slider per function, e.g. "Vibrate", "Rotate". "Stroke" (strokers) is the stroking
    /// speed: the bridge moves the toy up and down, faster as the level rises.
    pub functions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Track {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    /// Small cover image as a `data:` URL, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
}

/// A bridge release: its version and where to download it. `url` is the Windows installer; `linux_url`
/// the Linux AppImage, when the release has one (older bridges ignore it).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BridgeRelease {
    pub version: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linux_url: Option<String>,
}

/// Server → bridge.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum ServerMsg {
    /// `latest`: the newest bridge release the server knows of, so an older bridge can say so.
    Welcome {
        user: String,
        device: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        latest: Option<BridgeRelease>,
    },
    /// What the wearer's groups let this bridge do. Older bridges ignore it.
    Features {
        /// Features still being tried out.
        experiment: bool,
    },
    /// The wearer's own extra blocklist patterns, and the names of their safety triggers (index 0 is
    /// `Nyamote/Safety/1`; empty means the four default ones). Older bridges ignore the names.
    Config {
        blocklist: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        safety_names: Vec<String>,
    },
    /// The numbers behind amounts and pregnancies, for everyone. Older bridges ignore it.
    Tuning { tuning: crate::tuning::Tuning },
    /// Set one avatar parameter.
    Set { name: String, value: Value },
    /// Set several at once (a look or a random roll).
    SetMany { changes: BTreeMap<String, Value> },
    /// Stop forwarding these noisy parameters.
    Suppress { names: Vec<String> },
    /// Forward these again: an admin allowed them. Older bridges ignore it.
    Unsuppress { names: Vec<String> },
    /// The account was suspended just now; the connection closes after it. Older bridges ignore it.
    Suspended {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    /// Switch into an avatar (`/avatar/change`).
    ChangeAvatar { id: String },
    /// Height in metres, already clamped to the wearer's range.
    Height { meters: f32 },
    /// Someone asks to be let in.
    Ask { viewer: ViewerId, name: String, panel: String },
    /// Who is on the wearer's panels now.
    Viewers { list: Vec<ViewerInfo> },
    /// An ask ended without the bridge: answered on the dashboard, timed out, or the viewer left.
    /// The bridge drops its prompt. Added in protocol 1; older bridges ignore it.
    AskDone { viewer: ViewerId },
    Shock { shocker: String, action: ShockAction, intensity: u8, duration_ms: u16 },
    /// Press the VRC Shock Button. The app picks the strength and length. Older bridges ignore it.
    ShockButton,
    /// Toy function level 0..1. The bridge zeroes everything when sharing stops.
    ToyLevel { toy: String, function: u8, level: f32 },
    /// E-stim strength for one channel, 0–200, already capped to the channel's max. Older bridges ignore it.
    EstimStrength { channel: u8, strength: u8 },
    /// Loop this waveform on one channel (each step 25 ms); empty stops the channel's output.
    EstimWave { channel: u8, wave: Vec<EstimStep> },
    /// Strength 0 and no waveform, on one channel or (`None`) both.
    EstimStop {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        channel: Option<u8>,
    },
    /// A viewer touches the vest: up to 8 of its 40 spots, at 1–100 % of the wearer's max. It lasts a quarter
    /// of a second and is sent again while they keep touching. Older bridges ignore it.
    VestTouch { spots: Vec<u8>, level: u8 },
    /// Add time to a lock, or below zero take some off. Only sent for locks the bridge listed.
    LockTime { lock: String, seconds: i32 },
    /// A viewer joins in with the pregnancy. `who` is the same for one person on all visits, made up by the
    /// server for this wearer only; `name` is what they call themself. Only sent for what [`Play`] says is
    /// open. Older bridges ignore it.
    WombPlay { who: String, name: String, act: PlayAct },
    /// A viewer asks to be eaten; the wearer says yes or no with [`BridgeMsg::VoreAnswer`]. `who` and `name` as
    /// in `WombPlay`. Older bridges ignore it.
    VoreAsk { who: String, name: String, kind: VoreKind },
    /// A viewer makes someone inside struggle: themself when they are in, else anyone. It fades by itself.
    /// Older bridges ignore it.
    VoreStruggle { who: String, name: String },
    /// A viewer uses the Kinks integration. `collar`: they hold the wearer's collar, which only the server knows.
    /// Older bridges ignore it.
    Kink {
        name: String,
        #[serde(default)]
        collar: bool,
        act: crate::kink::KinkAct,
    },
    /// Stop sharing, as if the wearer pressed stop in the bridge (from the dashboard or the app).
    /// The bridge answers with `sharing { on: false, reason: dashboard }`. Older bridges ignore it.
    StopSharing,
    Notice { level: NoticeLevel, title: String, body: String },
    Ping { n: u64 },
    /// The wearer's looks for the avatar worn now, so the bridge and the wrist can switch them with
    /// [`BridgeMsg::UseLook`]. Sent after `config`, after every avatar change and whenever looks are
    /// edited. Added in protocol 1; older bridges ignore it.
    Looks { list: Vec<LookInfo> },
    /// The wearer's saved toy patterns, for what the bridge plays by itself. On connect and when they change. Older bridges ignore it.
    Patterns { list: Vec<PatternShape> },
    /// The wearer's cycle (see [`crate::cycle`]): when day 1 began (unix seconds) and its length in
    /// seconds, 0 = off. With `fertile` the bridge sets the VPS `Pregnancy/Fertile` parameter from it.
    /// Sent after `config` and whenever it changes. Older bridges ignore it.
    Cycle { start: i64, length: i64, fertile: bool },
    /// Someone watching changed this control or used this preset, by the wearer's own label. Never who. Older bridges ignore it.
    Changed { what: String },
    /// The number the avatar shows for the next [`LINK_SECS`]. Older bridges ignore these four.
    LinkCode { kind: LinkKind, code: u16 },
    /// Someone heard it and wants in.
    LinkAsk {
        id: u64,
        kind: LinkKind,
        name: String,
        /// They are friends on Nyamote.
        #[serde(default)]
        friend: bool,
    },
    /// What came of a number the wearer said yes to, or of partnering up. `panel` is the link part after `/p/`,
    /// `pass` opens it for the first browser that uses it.
    LinkDone {
        kind: LinkKind,
        yes: bool,
        #[serde(default)]
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        panel: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pass: Option<String>,
    },
    /// The wearer's partners by display name, on connect and when they change.
    Partners { names: Vec<String> },
    /// The number the avatar says now and then so that partners close by link up. `None`: say nothing. Older
    /// bridges ignore these two.
    TogetherCode { code: Option<u16> },
    /// The partners linked with the wearer right now, by display name.
    Together { names: Vec<String> },
    /// The number the avatar says while the wearer's pattern plays, with its name and who feels it now. Without a
    /// number it is over. Older bridges ignore these two.
    PatternCode {
        code: Option<u16>,
        #[serde(default)]
        name: String,
        #[serde(default)]
        on: Vec<String>,
    },
    /// Someone the wearer allowed plays a pattern on their toys. `None`: it stopped.
    PatternPlays { by: Option<PatternBy> },
    /// The number for a [`BridgeMsg::CarryOffer`]. Older bridges ignore these four.
    CarryCode { token: u32, code: u16 },
    /// Their bridge got it: from now on this one is shared with them, under this id.
    CarryTaken { token: u32, id: i64, name: String },
    /// How it goes with someone the wearer finished in. `new`: because of what just happened.
    Carry {
        id: i64,
        name: String,
        #[serde(default)]
        new: bool,
        state: Carried,
    },
    /// Nothing more comes of this one, or the server has the end of it.
    CarryEnd { id: i64 },
    /// From a partner linked with the wearer. Older bridges ignore these two.
    Close { from: String, what: Close },
    /// The wearer and these finished within a few seconds. `first`: nobody was named for this one before.
    CameTogether {
        names: Vec<String>,
        #[serde(default)]
        first: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatternBy {
    pub name: String,
    pub pattern: String,
}

/// Most points of a pattern that the bridge gets.
pub const PATTERN_POINTS: usize = 240;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatternShape {
    pub id: i64,
    pub name: String,
    /// How long one round takes.
    pub ms: u32,
    /// 0 to 100, spread evenly over it.
    pub steps: Vec<u8>,
}

impl PatternShape {
    /// How strong it is `ms` after it began, 0 to 1, again and again.
    pub fn at(&self, ms: i64) -> f32 {
        let (round, n) = (i64::from(self.ms.max(100)), self.steps.len() as i64);
        let v = self.steps.get((ms.rem_euclid(round) * n / round) as usize).copied().unwrap_or(0);
        f32::from(v.min(100)) / 100.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LookInfo {
    pub id: i64,
    pub name: String,
    /// The panel the look belongs to.
    pub panel: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewerInfo {
    pub id: ViewerId,
    pub name: String,
    pub panel: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShockAction {
    Vibrate,
    Shock,
    Beep,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoticeLevel {
    Info,
    Warn,
    Error,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Access, ParamKind};

    #[test]
    fn bridge_round_trip() {
        let msg = BridgeMsg::Avatar {
            id: "avtr_3e1f0c2a-7b31-4d6e-9a0b-1234567890ab".into(),
            name: Some("Beast Magician".into()),
            params: vec![ParamInfo {
                name: "Tail".into(),
                kind: ParamKind::Float,
                value: Some(Value::Float(0.35)),
                access: Access::ReadWrite,
            }],
        };
        let json = serde_json::to_string(&msg).unwrap();
        assert!(json.starts_with(r#"{"t":"avatar""#), "{json}");
        assert_eq!(serde_json::from_str::<BridgeMsg>(&json).unwrap(), msg);
    }

    #[test]
    fn wire_shapes() {
        let set = ServerMsg::Set { name: "Hat".into(), value: Value::Bool(true) };
        assert_eq!(
            serde_json::to_string(&set).unwrap(),
            r#"{"t":"set","name":"Hat","value":{"type":"bool","value":true}}"#
        );
        let hello: BridgeMsg =
            serde_json::from_str(r#"{"t":"hello","protocol":1,"app_version":"0.1.0"}"#).unwrap();
        assert_eq!(hello, BridgeMsg::Hello { protocol: 1, app_version: "0.1.0".into(), vrc_user: None, sharing: None, safe_mode: None });
        let integ: BridgeMsg = serde_json::from_str(r#"{"t":"integrations","music":true}"#).unwrap();
        assert_eq!(
            integ,
            BridgeMsg::Integrations(IntegrationState { music: true, ..Default::default() })
        );
        let old: Shocker = serde_json::from_str(
            r#"{"id":"s1","name":"Collar","shock_enabled":false,"max_intensity":20,"max_duration_ms":900}"#,
        )
        .unwrap();
        assert_eq!(old.cooldown_ms, DEFAULT_COOLDOWN_MS, "older bridges keep the old 1 s cooldown");
        let none: Shocker = serde_json::from_str(
            r#"{"id":"s1","name":"Collar","shock_enabled":false,"max_intensity":20,"max_duration_ms":900,"cooldown_ms":0}"#,
        )
        .unwrap();
        assert_eq!(none.cooldown_ms, 0);
        let far: BridgeMsg = serde_json::from_str(r#"{"t":"together","on":true}"#).unwrap();
        assert_eq!(far, BridgeMsg::Together { on: true, far: false });
        let other: SuspendedNotice = serde_json::from_str("{}").unwrap();
        assert_ne!(other.error, SUSPENDED, "another 403 isn't a suspension");
        let looks = ServerMsg::Looks { list: vec![LookInfo { id: 7, name: "Cozy".into(), panel: "Main".into() }] };
        assert_eq!(
            serde_json::to_string(&looks).unwrap(),
            r#"{"t":"looks","list":[{"id":7,"name":"Cozy","panel":"Main"}]}"#
        );
    }
}
