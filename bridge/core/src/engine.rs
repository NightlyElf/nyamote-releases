//! The bridge's decisions, with no sockets: what to tell the server, what to send to VRChat and what to
//! show the wearer. The runtime feeds it events and carries out the [`Action`]s it returns, so every
//! rule here can be tested on its own.

use std::collections::{BTreeMap, HashSet};
use std::time::{Duration, Instant};

use nyamote_protocol::bridge::{BridgeMsg, BridgeRelease, LookInfo, NoticeLevel, ServerMsg, ShockAction, StopReason, ViewerId, ViewerInfo, SUSPENDED};
use nyamote_protocol::oscquery::AvatarDesc;
use nyamote_protocol::osc::is_avatar_id;
use nyamote_protocol::prefabs::CounterKind;
use nyamote_protocol::rules::{
    glob_match, is_blocked, is_reserved, safety_index, safety_param, DEFAULT_BLOCKLIST, HEIGHT_PARAM, MAX_SAFETY_TRIGGERS, PANEL_LOCK,
};
use nyamote_protocol::value::ParamKind;
use nyamote_protocol::{ParamInfo, Value, PROTOCOL_VERSION};
use serde::Serialize;

use crate::integrations::xsoverlay::Topic;

mod apps;
mod balls;
mod books;
mod body;
mod cocks;
mod counters;
mod height;
mod integ;
mod leash;
mod look;
mod tune;
mod check;
mod preg;
mod pregapp;
mod pregmore;
mod record;
mod sps;
mod systems;
mod taken;
mod together;
mod carry;
mod close;
mod vest;
mod cum;
mod hold;
mod react;
mod rehearse;
mod arousal;
mod calm;
mod kink;
mod last;
mod robot;
mod sweat;
mod caption;
mod nearby;
mod pattern;
mod games;
pub mod stream;
pub use stream::StreamSide;
use hold::Who;
pub mod meet;
mod musk;
mod voice;
mod teach;
mod vore;
#[cfg(test)]
mod fuzz;

pub use books::Books;
pub use record::{RecordPhase, RecordView};
pub use counters::CounterLive;
pub use height::HeightLive;
pub(crate) use counters::Strokes;
pub use body::BodyLive;
pub use sps::SpsLive;
pub use body::SeenBody;
pub use close::CloseLive;
pub use cum::CumEffect;
pub(crate) use musk::Spot;
pub(crate) use cum::plain;
pub use react::CockReacts;
pub use rehearse::{RehearseCmd, RehearseLive};
pub use arousal::{ArousalLive, ArousalSettings};
pub use kink::{KinkCmd, KinkLive};
pub use robot::{RobotLive, RobotSettings};
pub use musk::{MuskLive, MuskSettings};
pub use sweat::{SweatLive, SweatSettings};
pub use teach::{TeachCmd, TeachLive};
pub use vore::{VoreBook, VoreCmd, VoreLive};
pub use integ::LiveIntegrations;
pub use last::LastView;
pub use check::Check;
pub use preg::{PregCmd, PregView};
pub use pregmore::PregBook;

/// Safety triggers shown when the wearer named none on the dashboard.
pub const DEFAULT_SAFETY_LOCKS: usize = 4;
/// How many notices the status keeps.
const MAX_NOTICES: usize = 8;

/// Something the runtime must do.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// Send to the server (dropped when not connected).
    Server(BridgeMsg),
    /// Send to VRChat over OSC.
    Osc(OscOut),
    /// Read the avatar description again (OSCQuery, then the config files).
    FetchAvatar { id: Option<String> },
    /// Something the wearer should see now (a popup or a toast).
    Ui(UiEvent),
    /// An OpenShock command, already checked and capped.
    Shock { shocker: String, action: ShockAction, intensity: u8, duration_ms: u16 },
    /// A toy function level 0..1, already capped.
    Toy { toy: String, function: u8, level: f32 },
    /// How strong the SteamVR controllers buzz, 0..1.
    Haptic(f32),
    /// The same for OscGoesBrrr, as `Nyamote/Belly`.
    Ogb(f32),
    /// Press the VRC Shock Button (already checked): `_ShockButton_Pressed` true, then false.
    PressShockButton,
    /// A command for the Coyote e-stim box, already checked and capped.
    Estim(crate::integrations::coyote::EstimCmd),
    /// Something for the haptic vest, already checked. The vest's own task keeps it under the wearer's max.
    Vest(crate::integrations::vest::VestCmd),
    /// Change a lock's timer, already checked and capped.
    Lock(crate::integrations::locks::LockCmd),
    /// Phrases for cumming: the settings (`None`: off), and whether someone is in.
    Speech { settings: Option<crate::speech::SpeechSettings>, near: bool },
    /// The voice control of the height: whom to listen to (`None`: off).
    SizeVoice(Option<crate::speech::size::Want>),
    /// Live captions in this language, and whether the microphone is open; `None` is off.
    Caption(Option<(crate::speech::Lang, bool)>),
    /// "Teach it" in this language, with the number of the lesson; `None` closes the microphone.
    Teach(Option<(crate::speech::Lang, u32)>),
    /// Write the file with what the wearer taught it.
    SaveVoice(Box<crate::speech::teach::Book>),
    /// Write the file with the time viewers added.
    SaveLocks(Vec<crate::integrations::locks::Added>),
    /// Write the pregnancy file.
    SavePregnancy(Box<crate::pregnancy::Book>),
    /// Write the SPS stats file.
    SaveSps(Box<crate::spstats::Book>),
    /// Write the vore file.
    SaveVore(Box<crate::vore::Book>),
    /// Write the kinks file.
    SaveKink(Box<crate::kink::Book>),
    /// Write what the wearer swallowed, and who patted them.
    SaveClose(Box<crate::close::Book>),
    /// Write what each avatar looked like.
    SaveBodies(Box<crate::seen::Book>),
    /// Write what the last streams came to.
    SaveStreams(Box<crate::stream::PastBook>),
    /// Write which avatar was worn last.
    SaveLast(Box<crate::seen::LastAvatar>),
}

/// One OSC message for VRChat.
#[derive(Debug, Clone, PartialEq)]
pub enum OscOut {
    Param { name: String, value: Value },
    /// Eye height in metres, sent to `/avatar/eyeheight` (built-ins like `EyeHeightAsMeters` are read-only).
    Height(f32),
    AvatarChange(String),
    /// `/input/<axis>` with a float -1..1.
    Input { axis: &'static str, value: f32 },
    /// `/input/<name>` with an int: 1 held down, 0 let go.
    Button { name: &'static str, down: bool },
    /// The wearer's own chatbox line; empty clears it.
    Chatbox(String),
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum UiEvent {
    Notice { level: NoticeLevel, title: String, body: String },
    Ask { viewer: ViewerId, name: String, panel: String },
    /// It looks like someone finished inside: the pregnancy asks the wearer.
    Came,
    /// A viewer asks to be eaten, into this part.
    VoreAsk { name: String, part: &'static str },
    /// Someone (or an avatar close by, without a name) wants to share a panel or partner up.
    Meet { name: Option<String>, about: nyamote_protocol::bridge::LinkKind },
    /// The wearer said their safeword: Safety mode stays on after a restart too.
    Safeword,
    /// Open a panel that someone let the wearer on: the link part, and the pass for this browser.
    OpenPanel { slug: String, pass: String },
    /// Only for XSOverlay: news of an integration the wearer wants there. `quiet`: without a sound.
    Vr { quiet: bool, title: String, body: String },
}

/// The server connection, as the wearer sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Link {
    /// No server or token yet.
    #[default]
    Unpaired,
    Connecting,
    Connected,
    /// The server refused the token (device removed on the dashboard).
    Rejected,
    /// The server is under maintenance; the bridge keeps checking.
    Maintenance,
    /// The account is suspended: sharing stays off. The bridge checks now and then.
    Suspended,
}

/// How VRChat was found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
#[serde(tag = "via", rename_all = "snake_case")]
pub enum Vrc {
    #[default]
    NotFound,
    /// Its OSCQuery service answered at this address.
    OscQuery { addr: String },
    /// Only OSC traffic and the avatar config files.
    Files,
}

/// Everything the window shows.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct Status {
    pub link: Link,
    pub server_url: Option<String>,
    /// Account display name and device name from the server's welcome.
    pub user: Option<String>,
    pub device: Option<String>,
    /// The account's groups let it try new features.
    pub experiment: bool,
    pub vrchat: Vrc,
    pub vrc_user: Option<String>,
    pub avatar_id: Option<String>,
    pub avatar_name: Option<String>,
    pub param_count: usize,
    /// Prefabs and systems found on the avatar by their parameter names (SPS, GoGo Loco, ...), see `systems.rs`.
    pub systems: Vec<&'static str>,
    pub sharing: bool,
    pub safe_mode: bool,
    /// `Nyamote/PanelLock` is on in game.
    pub panel_lock: bool,
    /// The wearer's safety triggers (`Nyamote/Safety/<n>`, `n` from 1), named on the dashboard.
    pub safety: Vec<SafetyLock>,
    pub viewers: Vec<ViewerInfo>,
    pub asks: Vec<AskInfo>,
    pub notices: Vec<NoticeInfo>,
    /// Looks for the avatar worn now, from the server.
    pub looks: Vec<LookInfo>,
    pub integrations: LiveIntegrations,
    /// A newer bridge release, when the server knows of one.
    pub update: Option<BridgeRelease>,
    /// The Record page.
    pub record: RecordView,
    /// Why the server is under maintenance and until when, while it is.
    pub maintenance: Option<nyamote_protocol::bridge::MaintenanceNotice>,
    /// Why and since when the account is suspended, while it is.
    pub suspended: Option<nyamote_protocol::bridge::SuspendedNotice>,
    /// Parameters on the avatar worn now that are never sent to the server, by name.
    pub blocked: Vec<BlockedParam>,
    /// The avatar worn last, while none is. Only for the window.
    pub last_avatar: Option<LastView>,
    /// The copy of the stats on the website. The running bridge fills it in.
    pub sync: crate::sync::View,
    /// Whether the page for the wrist is up; `Some(false)` when another program uses its port. The running bridge fills it in.
    pub wrist: Option<bool>,
    /// What a rehearsal does, while one goes on.
    pub rehearsal: Option<RehearseLive>,
    /// The connections of the Streaming page. The running bridge fills it in; never the addresses, which a stream could show.
    pub stream: StreamSide,
}

/// A parameter of the worn avatar that the bridge does not share, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BlockedParam {
    pub name: String,
    pub why: BlockedWhy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockedWhy {
    /// The server stopped it (`Suppress`, or saved as noisy for this account).
    Server,
    /// The wearer's own blocklist.
    Yours,
    /// Face tracking, locomotion and other systems on the default blocklist.
    System,
    /// Set by VRChat itself.
    Vrchat,
}

/// A parameter of the worn avatar, for the window's parameter picker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PickParam {
    pub name: String,
    pub kind: ParamKind,
    /// VRChat takes values for it.
    pub writable: bool,
    /// The counter its name fits, so the picker can suggest it.
    pub sensor: Option<CounterKind>,
}

/// Where bridge releases are published. A download link anywhere else is ignored.
pub const RELEASES_URL: &str = "https://github.com/NightlyElf/nyamote-releases/";

/// `latest` is a newer version than `current`: dotted numbers, anything after `-` or `+` ignored.
pub fn is_newer(latest: &str, current: &str) -> bool {
    fn parts(v: &str) -> Option<Vec<u64>> {
        let core = v.trim().trim_start_matches('v').split(['-', '+']).next()?;
        core.split('.').map(|p| p.parse().ok()).collect()
    }
    match (parts(latest), parts(current)) {
        (Some(mut a), Some(mut b)) => {
            let n = a.len().max(b.len());
            a.resize(n, 0);
            b.resize(n, 0);
            a > b
        }
        _ => false,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SafetyLock {
    pub n: u8,
    pub name: String,
    pub on: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AskInfo {
    pub viewer: ViewerId,
    pub name: String,
    pub panel: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NoticeInfo {
    pub level: NoticeLevel,
    pub title: String,
    pub body: String,
}

struct Avatar {
    id: String,
    name: Option<String>,
    /// Every parameter VRChat reported, blocked ones included (so that `set` can check types).
    params: BTreeMap<String, ParamInfo>,
    values: BTreeMap<String, Value>,
}

pub struct Engine {
    app_version: String,
    connected: bool,
    sharing: bool,
    /// The server told who is watching since we connected: only who comes after that is news.
    viewers_known: bool,
    safe_mode: bool,
    panel_lock: bool,
    extra_blocklist: Vec<String>,
    suppressed: HashSet<String>,
    /// Names the server saved as noisy for this account, as last read on the Help page.
    account_blocked: HashSet<String>,
    avatar: Option<Avatar>,
    last: last::Last,
    /// Changes waiting for the next flush.
    pending: BTreeMap<String, Value>,
    /// Safety triggers that are on, bit `n - 1` for `Nyamote/Safety/<n>`.
    safety: u32,
    /// Their names from the server; empty means the default four.
    safety_names: Vec<String>,
    /// Sharing was stopped because VRChat's own Safe Mode went on.
    stopped_by_vrc_safe_mode: bool,
    integ: integ::Integ,
    leash: leash::Leash,
    tunes: tune::Tunes,
    rec: record::Recorder,
    counters: counters::Counters,
    /// The wearer's cycle from the server: start, length (0 = off), and whether it drives VPS.
    cycle: (i64, i64, bool),
    /// The VPS fertile value last sent, for which avatar.
    fertile_sent: Option<(String, bool)>,
    preg: preg::Preg,
    sps: sps::Sps,
    taken: taken::Taken,
    found: body::Found,
    keep: body::Keep,
    felt: vest::Felt,
    vore: vore::Vore,
    nearby: nearby::Nearby,
    meet: meet::Meet,
    patterns: pattern::Patterns,
    together: together::Together,
    show: stream::Show,
    close: close::Closely,
    carry: carry::Carrying,
    cum: cum::Cum,
    balls: balls::Balls,
    react: react::React,
    rehearse: rehearse::Rehearse,
    arousal: arousal::Arousal,
    robot: robot::Robot,
    sweat: sweat::Sweat,
    musk: musk::Musk,
    /// What any of them holds on the avatar.
    holds: hold::Holds,
    kink: kink::Kink,
    calm: calm::Calm,
    size: height::Size,
    caption: caption::Caption,
    voice: voice::Voice,
    teach: teach::Teach,
    status: Status,
}

impl Engine {
    pub fn new(app_version: impl Into<String>, safe_mode: bool) -> Self {
        Self {
            app_version: app_version.into(),
            connected: false,
            sharing: true,
            viewers_known: false,
            safe_mode,
            panel_lock: false,
            extra_blocklist: Vec::new(),
            suppressed: HashSet::new(),
            account_blocked: HashSet::new(),
            avatar: None,
            last: Default::default(),
            pending: BTreeMap::new(),
            safety: 0,
            safety_names: Vec::new(),
            stopped_by_vrc_safe_mode: false,
            integ: integ::Integ::default(),
            leash: leash::Leash::default(),
            tunes: tune::Tunes::default(),
            rec: record::Recorder::default(),
            counters: counters::Counters::default(),
            cycle: (0, 0, false),
            fertile_sent: None,
            preg: preg::Preg::default(),
            sps: sps::Sps::default(),
            taken: taken::Taken::default(),
            found: body::Found::default(),
            keep: body::Keep::default(),
            felt: vest::Felt::default(),
            vore: vore::Vore::default(),
            nearby: Default::default(),
            meet: Default::default(),
            patterns: Default::default(),
            together: Default::default(),
            show: Default::default(),
            close: Default::default(),
            carry: Default::default(),
            cum: cum::Cum::default(),
            balls: balls::Balls::default(),
            react: react::React::default(),
            rehearse: Default::default(),
            arousal: arousal::Arousal::default(),
            robot: robot::Robot::default(),
            sweat: sweat::Sweat::default(),
            musk: musk::Musk::default(),
            holds: hold::Holds::default(),
            kink: kink::Kink::default(),
            calm: calm::Calm::default(),
            size: height::Size::default(),
            caption: Default::default(),
            voice: Default::default(),
            teach: Default::default(),
            status: Status { sharing: true, safe_mode, ..Status::default() },
        }
    }

    pub fn status(&self) -> Status {
        let mut s = self.status.clone();
        s.sharing = self.sharing;
        s.safe_mode = self.safe_mode;
        s.panel_lock = self.panel_lock;
        s.record = self.rec.view();
        s.rehearsal = self.rehearse_live();
        s.integrations.counters = self.counters_live();
        s.integrations.preg = self.preg_view();
        s.integrations.speech = self.speech_view();
        s.integrations.mics = self.mics();
        s.integrations.teach = self.teach_view();
        s.integrations.body = self.body_view();
        s.integrations.sps = self.sps.live.clone();
        s.integrations.vore = self.vore.live.clone();
        s.integrations.kink = self.kink.live.clone();
        s.integrations.nearby = self.nearby.live.clone();
        s.integrations.meet = self.meet.live.clone();
        s.integrations.patterns = self.patterns.live.clone();
        s.integrations.together = self.together.live.clone();
        s.integrations.show = self.show.live.clone();
        s.integrations.close = self.close.live.clone();
        s.integrations.height = self.height_view();
        s.safety = (1..=self.safety_count())
            .map(|n| {
                let name = self.safety_names.get(usize::from(n) - 1).map(|s| s.trim()).filter(|s| !s.is_empty());
                SafetyLock { n, name: name.map_or_else(|| format!("Safety {n}"), str::to_owned), on: self.safety_on(n) }
            })
            .collect();
        match &self.avatar {
            Some(a) => {
                s.avatar_id = Some(a.id.clone());
                s.avatar_name = a.name.clone();
            }
            None => {
                s.avatar_id = None;
                s.avatar_name = None;
                s.last_avatar = self.show_last(&mut s.integrations);
            }
        }
        #[cfg(test)]
        assert_eq!((s.param_count, s.systems.clone(), s.blocked.clone()), self.avatar_lists(), "list_avatar was not called");
        s
    }

    /// How many parameters the worn avatar shares, its systems, and what isn't shared.
    fn avatar_lists(&self) -> (usize, Vec<&'static str>, Vec<BlockedParam>) {
        self.avatar.as_ref().map(|a| self.lists_of(a.params.values())).unwrap_or_default()
    }

    fn lists_of<'a>(&self, params: impl IntoIterator<Item = &'a ParamInfo, IntoIter: Clone>) -> (usize, Vec<&'static str>, Vec<BlockedParam>) {
        let params = params.into_iter();
        (
            params.clone().filter(|p| !self.blocked(&p.name)).count(),
            systems::found(params.clone()),
            params.filter_map(|p| self.blocked_why(&p.name).map(|why| BlockedParam { name: p.name.clone(), why })).collect(),
        )
    }

    /// Works those out again. It goes over every parameter and pattern, so only when the avatar or a blocklist
    /// changes: the status is made many times a second.
    fn list_avatar(&mut self) {
        (self.status.param_count, self.status.systems, self.status.blocked) = self.avatar_lists();
        self.list_last();
    }

    pub fn vrchat(&self) -> &Vrc {
        &self.status.vrchat
    }

    pub fn has_avatar(&self) -> bool {
        self.avatar.is_some()
    }

    /// The parameters an integration may use, by name, of the avatar worn now or last. VRChat's own and Nyamote's are
    /// left out. Blocked ones stay: integrations use them on this PC and never share them.
    pub fn pick_params(&self) -> Vec<PickParam> {
        self.known_params()
            .into_iter()
            .filter(|p| !is_reserved(&p.name) && !DEFAULT_BLOCKLIST.contains(&p.name.as_str()))
            .map(|p| PickParam {
                name: p.name.clone(),
                kind: p.kind,
                writable: p.access.writable(),
                sensor: CounterKind::ALL.into_iter().find(|k| nyamote_protocol::prefabs::is_sensor(*k, &p.name)),
            })
            .collect()
    }

    pub fn sharing(&self) -> bool {
        self.sharing
    }

    fn safety_count(&self) -> u8 {
        let n = if self.safety_names.is_empty() { DEFAULT_SAFETY_LOCKS } else { self.safety_names.len() };
        n.min(usize::from(MAX_SAFETY_TRIGGERS)) as u8
    }

    fn safety_on(&self, n: u8) -> bool {
        self.safety & (1 << (n - 1)) != 0
    }

    fn set_safety_bit(&mut self, n: u8, on: bool) {
        if on {
            self.safety |= 1 << (n - 1);
        } else {
            self.safety &= !(1 << (n - 1));
        }
    }

    /// A safety trigger from the window (or the dashboard): VRChat gets the avatar parameter, and the
    /// server the value, so the trigger locks controls even if the avatar does not have it.
    pub fn set_safety(&mut self, n: u8, on: bool) -> Vec<Action> {
        let mut out = Vec::new();
        if !(1..=MAX_SAFETY_TRIGGERS).contains(&n) {
            return out;
        }
        self.set_safety_bit(n, on);
        if on {
            out.extend(self.stop_toys());
        }
        let (name, value) = (safety_param(n), Value::Bool(on));
        if let Some(a) = self.avatar.as_mut() {
            // VRChat's echo is then not a change.
            a.values.insert(name.clone(), value);
        }
        self.pending.remove(&name);
        out.push(Action::Osc(OscOut::Param { name: name.clone(), value }));
        self.server(&mut out, BridgeMsg::Params { changes: BTreeMap::from([(name, value)]) });
        out
    }

    /// The bridge's own safety state, for the server after a fresh snapshot.
    fn safety_params(&self) -> BTreeMap<String, Value> {
        (1..=self.safety_count()).map(|n| (safety_param(n), Value::Bool(self.safety_on(n)))).collect()
    }

    pub fn set_link(&mut self, link: Link, server_url: Option<String>) {
        self.status.link = link;
        self.status.server_url = server_url;
        if matches!(link, Link::Unpaired | Link::Rejected) {
            self.status.experiment = false;
        }
        if link != Link::Maintenance {
            self.status.maintenance = None;
        }
        if link != Link::Suspended {
            self.status.suspended = None;
        }
    }

    pub fn link(&self) -> Link {
        self.status.link
    }

    /// The server turned the bridge away for maintenance.
    pub fn on_maintenance(&mut self, note: nyamote_protocol::bridge::MaintenanceNotice) -> Vec<Action> {
        let out = self.on_disconnected(Link::Maintenance);
        self.status.maintenance = Some(note);
        out
    }

    /// The account is suspended. Sharing goes off and can't come back on before the server lets the bridge in
    /// again, and then only when the wearer starts it.
    pub fn on_suspended(&mut self, note: nyamote_protocol::bridge::SuspendedNotice) -> Vec<Action> {
        let mut out = self.set_sharing(false, StopReason::Dashboard);
        out.extend(self.on_disconnected(Link::Suspended));
        self.status.suspended = Some(note);
        out
    }

    pub fn set_vrchat(&mut self, vrc: Vrc) {
        if vrc == Vrc::NotFound {
            self.preg_vrc_safe(false);
            self.size_gone();
            self.feet_gone();
        }
        self.status.vrchat = vrc;
    }

    fn blocked(&self, name: &str) -> bool {
        is_blocked(name, &self.extra_blocklist)
    }

    /// Why a parameter is not shared, if it isn't. The server's reason wins, then the wearer's.
    fn blocked_why(&self, name: &str) -> Option<BlockedWhy> {
        if self.suppressed.contains(name) || self.account_blocked.contains(name) {
            return Some(BlockedWhy::Server);
        }
        if self.extra_blocklist.iter().any(|p| glob_match(p, name)) {
            return Some(BlockedWhy::Yours);
        }
        DEFAULT_BLOCKLIST
            .iter()
            .find(|p| glob_match(p, name))
            .map(|p| if p.contains('*') { BlockedWhy::System } else { BlockedWhy::Vrchat })
    }

    /// The account's noisy list from the server, read when the wearer opens the Help page.
    pub fn set_account_blocked(&mut self, names: Vec<String>) {
        self.account_blocked = names.into_iter().collect();
        self.list_avatar();
    }

    fn server(&self, out: &mut Vec<Action>, msg: BridgeMsg) {
        if self.connected {
            out.push(Action::Server(msg));
        }
    }

    fn hello(&self) -> BridgeMsg {
        BridgeMsg::Hello {
            protocol: PROTOCOL_VERSION,
            app_version: self.app_version.clone(),
            vrc_user: self.status.vrc_user.clone(),
            sharing: Some(self.sharing),
            safe_mode: Some(self.safe_mode),
        }
    }

    fn snapshot(&self) -> BridgeMsg {
        match &self.avatar {
            Some(a) => BridgeMsg::Avatar {
                id: a.id.clone(),
                name: a.name.clone(),
                params: a
                    .params
                    .values()
                    .filter(|p| !self.blocked(&p.name))
                    .map(|p| ParamInfo { value: a.values.get(&p.name).copied().or(p.value), ..p.clone() })
                    .collect(),
            },
            None => BridgeMsg::AvatarUnload,
        }
    }

    /// The server link is up. The avatar snapshot follows the server's `config`, so it is filtered
    /// by the wearer's own blocklist.
    pub fn on_connected(&mut self) -> Vec<Action> {
        self.connected = true;
        self.status.link = Link::Connected;
        self.status.maintenance = None;
        self.status.suspended = None;
        let mut out = vec![Action::Server(self.hello())];
        // Hello carries both states; they are sent again for servers that read only these messages.
        if !self.sharing {
            out.push(Action::Server(BridgeMsg::Sharing { on: false, reason: Some(StopReason::Wearer) }));
        }
        if self.safe_mode {
            out.push(Action::Server(BridgeMsg::SafeMode { on: true }));
        }
        // The server keeps integration state across connections, so all of it is sent again.
        self.integ.sent = None;
        self.sps_unsent();
        self.vore_unsent();
        self.kink_unsent();
        self.together_unsent();
        self.carry_unsent();
        self.push_integrations(&mut out);
        let i = &self.status.integrations;
        out.push(Action::Server(BridgeMsg::HeartRate { bpm: i.heart_rate }));
        out.push(Action::Server(BridgeMsg::Pregnancy { status: i.pregnancy.clone() }));
        out.push(Action::Server(BridgeMsg::NowPlaying { track: i.track.clone() }));
        if i.estim.is_some() {
            out.push(Action::Server(BridgeMsg::EstimStatus { status: i.estim.clone() }));
        }
        out
    }

    pub fn on_disconnected(&mut self, link: Link) -> Vec<Action> {
        self.connected = false;
        self.status.link = link;
        if link != Link::Maintenance {
            self.status.maintenance = None;
        }
        if link != Link::Suspended {
            self.status.suspended = None;
        }
        self.status.viewers.clear();
        self.viewers_known = false;
        self.status.asks.clear();
        self.status.looks.clear();
        self.pending.clear();
        self.patterns_lost();
        self.together_lost();
        self.carry_unsent();
        // Nobody can run a toy while the server is gone.
        self.stop_toys()
    }

    /// A fresh avatar description (from OSCQuery or a config file).
    pub fn on_avatar(&mut self, desc: AvatarDesc) -> Vec<Action> {
        let Some(id) = desc.id.clone() else { return self.on_avatar_unloaded() };
        let mut out = Vec::new();
        if self.avatar.as_ref().is_some_and(|a| a.id != id) {
            // VRChat's message about the change got lost. The old avatar's lock and leash end here too.
            out = self.on_avatar_change(id.clone());
            out.retain(|a| !matches!(a, Action::FetchAvatar { .. }));
        }
        let mut values = BTreeMap::new();
        // Values that arrived over OSC before the description win over the description's own.
        let earlier = match &self.avatar {
            Some(a) if a.id == id => a.values.clone(),
            _ => BTreeMap::new(),
        };
        let mut params = BTreeMap::new();
        for mut p in desc.params {
            p.value = p.value.filter(|v| v.as_f32().is_finite());
            if let Some(v) = earlier.get(&p.name).copied().or(p.value) {
                values.insert(p.name.clone(), v);
            }
            if p.name == PANEL_LOCK {
                self.panel_lock = values.get(PANEL_LOCK).is_some_and(|v| v.as_f32() != 0.0);
            }
            // An avatar with the trigger decides it; without it the bridge's own state stays.
            if let (Some(n), Some(v)) = (safety_index(&p.name), values.get(&p.name)) {
                let on = v.as_f32() != 0.0;
                self.set_safety_bit(n, on);
            }
            params.insert(p.name.clone(), p);
        }
        if let Some(v) = values.get(HEIGHT_PARAM) {
            self.size.reported(v.as_f32());
        }
        self.avatar = Some(Avatar { id, name: desc.name, params, values });
        if let Some(a) = &self.avatar {
            self.holds.loaded(a);
        }
        self.remember_avatar(&mut out);
        self.list_avatar();
        self.vore_loaded();
        self.kink_loaded();
        self.cum_loaded();
        self.balls_loaded();
        self.arousal_loaded();
        self.pending.clear();
        self.fertile_sent = None;
        self.preg_loaded();
        self.refresh_counters();
        if self.panel_lock || self.safety != 0 {
            out.extend(self.stop_toys());
        }
        self.server(&mut out, self.snapshot());
        self.push_apps(&mut out);
        out
    }

    pub fn on_avatar_unloaded(&mut self) -> Vec<Action> {
        self.preg_leaving();
        self.avatar = None;
        let mut gone = Vec::new();
        self.stream_quiet(&mut gone);
        self.list_avatar();
        self.size.forget();
        self.pending.clear();
        self.panel_lock = false;
        self.refresh_counters();
        self.refresh_last();
        let mut out = self.drop_leash();
        out.extend(gone);
        self.server(&mut out, BridgeMsg::AvatarUnload);
        self.push_apps(&mut out);
        out
    }

    /// The VRChat user id, found from the avatar config folder.
    pub fn set_vrc_user(&mut self, user: Option<String>) -> Vec<Action> {
        if user.is_none() || user == self.status.vrc_user {
            return Vec::new();
        }
        self.status.vrc_user = user;
        let mut out = Vec::new();
        self.server(&mut out, self.hello());
        out
    }

    /// `/avatar/change` from VRChat.
    pub fn on_avatar_change(&mut self, id: String) -> Vec<Action> {
        self.pending.clear();
        // Uploaded avatars are `avtr_…`; Build & Test avatars use other ids, so only sanity-check here.
        if id.is_empty() || id.len() > 128 {
            return Vec::new();
        }
        self.preg_leaving();
        // Keep the id at once so later parameter messages are not lost; the description follows.
        if self.avatar.as_ref().map(|a| &a.id) != Some(&id) {
            self.avatar = Some(Avatar { id: id.clone(), name: None, params: BTreeMap::new(), values: BTreeMap::new() });
            // After the change: what it held belongs to the old avatar, and waits for it.
            let mut gone = Vec::new();
            self.stream_quiet(&mut gone);
            self.list_avatar();
            self.panel_lock = false;
            self.size.forget();
            self.refresh_counters();
            let mut out = self.drop_leash();
            out.extend(gone);
            self.recording_avatar_changed(&mut out, &id);
            self.push_apps(&mut out);
            out.push(Action::FetchAvatar { id: Some(id) });
            return out;
        }
        vec![Action::FetchAvatar { id: Some(id) }]
    }

    /// A parameter value from VRChat.
    pub fn on_param(&mut self, name: &str, value: Value) -> Vec<Action> {
        let mut out = Vec::new();
        // Not a number. JSON can't carry it, so the server would miss everything sent along with it.
        if !value.as_f32().is_finite() {
            return out;
        }
        if name == PANEL_LOCK {
            self.panel_lock = value.as_f32() != 0.0;
            if self.panel_lock {
                out.extend(self.stop_toys());
            }
        }
        if name == HEIGHT_PARAM {
            self.size.reported(value.as_f32());
        }
        if let Some(n) = safety_index(name) {
            let on = value.as_f32() != 0.0;
            self.set_safety_bit(n, on);
            if on {
                out.extend(self.stop_toys());
            }
        }
        if name == nyamote_protocol::rules::BREAK {
            self.stream_pause(&mut out, Some(value.as_f32() != 0.0));
        }
        out.extend(self.on_leash_param(name, value));
        let (theirs, top) = self.held_param(name, value);
        if theirs {
            self.kink_param(name);
        }
        let ours = self.react_param(name, value, top, theirs) || top == Some(Who::Robot);
        if ours {
            return out;
        }
        let Some(a) = self.avatar.as_mut() else { return out };
        if a.values.get(name) == Some(&value) {
            return out;
        }
        let before = a.values.insert(name.to_owned(), value);
        if self.rec.recording() {
            let why_not = if self.extra_blocklist.iter().any(|p| glob_match(p, name)) {
                Some("Blocked in your settings")
            } else if self.suppressed.contains(name) {
                Some("Changes too often")
            } else {
                None
            };
            self.rec.note(name, before, value, a.params.get(name), why_not);
        }
        self.preg_param(name, before, value, &mut out);
        self.on_app_param(name, &mut out);
        self.count_param(name, before, value, Instant::now());
        self.vore_param(name, before, value);
        self.cum_param(name, value);
        self.balls_param(name, value.as_f32());
        self.arousal_param(name, before, value);
        self.more_param(name, before, value);
        self.near_param(name, before, value, &mut out);
        self.kink_learn(name, before, value);
        if !is_blocked(name, &self.extra_blocklist) && !self.suppressed.contains(name) {
            self.pending.insert(name.to_owned(), value);
        }
        out
    }

    /// Called every ~50 ms: the coalesced changes since the last flush.
    pub fn flush(&mut self) -> Option<Action> {
        if self.pending.is_empty() {
            return None;
        }
        let changes = std::mem::take(&mut self.pending);
        self.connected.then_some(Action::Server(BridgeMsg::Params { changes }))
    }

    pub fn on_server(&mut self, msg: ServerMsg, now: Instant) -> Vec<Action> {
        let mut out = Vec::new();
        match msg {
            ServerMsg::Welcome { user, device, latest } => {
                self.status.user = Some(user);
                self.status.device = Some(device);
                // A Linux bridge is told only of releases with a Linux download, and opens that.
                let latest = if cfg!(target_os = "linux") {
                    latest.and_then(|r| Some(BridgeRelease { url: r.linux_url.clone()?, ..r }))
                } else {
                    latest
                };
                self.status.update =
                    latest.filter(|r| r.url.starts_with(RELEASES_URL) && is_newer(&r.version, &self.app_version));
            }
            ServerMsg::Features { experiment } => self.status.experiment = experiment,
            ServerMsg::Tuning { tuning } => self.set_tuning(tuning),
            ServerMsg::Config { blocklist, safety_names } => {
                self.extra_blocklist = blocklist;
                self.list_avatar();
                self.safety_names = safety_names.into_iter().take(usize::from(MAX_SAFETY_TRIGGERS)).collect();
                self.pending.retain(|n, _| !is_blocked(n, &self.extra_blocklist));
                self.server(&mut out, self.snapshot());
                if self.avatar.is_some() {
                    self.server(&mut out, BridgeMsg::Params { changes: self.safety_params() });
                }
            }
            ServerMsg::Set { name, value } => self.apply_set(&mut out, name, value),
            ServerMsg::SetMany { changes } => {
                for (name, value) in changes {
                    self.apply_set(&mut out, name, value);
                }
            }
            ServerMsg::Suppress { names } => {
                for n in names {
                    self.pending.remove(&n);
                    self.suppressed.insert(n);
                }
                self.list_avatar();
            }
            ServerMsg::Unsuppress { names } => {
                for n in &names {
                    self.suppressed.remove(n);
                }
                // The server may not know these any more, so it gets the whole avatar again.
                self.list_avatar();
                let snapshot = self.snapshot();
                out.push(Action::Server(snapshot));
            }
            ServerMsg::Suspended { reason } => {
                out.extend(self.on_suspended(nyamote_protocol::bridge::SuspendedNotice { error: SUSPENDED.into(), reason, since: None }));
            }
            // The number is for the avatar to say, see "Meeting in game".
            ServerMsg::TogetherCode { code } => self.on_together_code(code),
            ServerMsg::Together { names } => self.on_together(&names),
            ServerMsg::Close { from, what } => self.on_close(&mut out, &from, what),
            ServerMsg::CameTogether { names, first } => self.close_together(&mut out, &names, first),
            ServerMsg::CarryCode { token, code } => self.carry_code(token, code),
            ServerMsg::CarryTaken { token, id, name } => self.carry_taken(&mut out, token, id, &name),
            ServerMsg::Carry { id, name, new, state } => self.carry_goes(&mut out, id, &name, new, state),
            ServerMsg::CarryEnd { id } => self.carry_end(&mut out, id),
            ServerMsg::ChangeAvatar { id } => {
                if is_avatar_id(&id) {
                    out.push(Action::Osc(OscOut::AvatarChange(id)));
                }
            }
            ServerMsg::Height { meters } => {
                if self.accepts_remote() && meters.is_finite() {
                    self.size_given(&mut out, meters.clamp(0.1, 100.0));
                }
            }
            ServerMsg::Ask { viewer, name, panel } => {
                self.status.asks.retain(|a| a.viewer != viewer);
                self.status.asks.push(AskInfo { viewer, name: name.clone(), panel: panel.clone() });
                out.push(Action::Ui(UiEvent::Ask { viewer, name, panel }));
                self.stream_asked(viewer, &mut out);
            }
            ServerMsg::Viewers { list } => {
                self.status.asks.retain(|a| !list.iter().any(|v| v.id == a.viewer));
                self.visitors(&mut out, &list);
                self.status.viewers = list;
                self.stream_there(&mut out);
            }
            ServerMsg::AskDone { viewer } => self.status.asks.retain(|a| a.viewer != viewer),
            ServerMsg::Shock { shocker, action, intensity, duration_ms } => {
                out.extend(self.on_shock(shocker, action, intensity, duration_ms, now));
            }
            ServerMsg::ShockButton => out.extend(self.on_shock_button(now)),
            ServerMsg::LockTime { lock, seconds } => out.extend(self.on_lock_time(&lock, seconds, now)),
            ServerMsg::WombPlay { who, name, act } => out.extend(self.on_womb_play(&who, &name, &act)),
            ServerMsg::VoreAsk { who, name, kind } => out.extend(self.on_vore_ask(who, &name, kind)),
            ServerMsg::VoreStruggle { who, name } => out.extend(self.on_vore_struggle(&who, &name)),
            ServerMsg::Kink { name, collar, act } => out.extend(self.on_kink(&name, collar, act, now)),
            ServerMsg::StopSharing => out.extend(self.set_sharing(false, StopReason::Dashboard)),
            ServerMsg::ToyLevel { toy, function, level } => out.extend(self.on_toy_level(toy, function, level)),
            ServerMsg::EstimStrength { channel, strength } => out.extend(self.on_estim_strength(channel, strength)),
            ServerMsg::EstimWave { channel, wave } => out.extend(self.on_estim_wave(channel, wave)),
            ServerMsg::EstimStop { channel } => out.extend(self.on_estim_stop(channel)),
            ServerMsg::VestTouch { spots, level } => out.extend(self.on_vest_touch(spots, level)),
            ServerMsg::Notice { level, title, body } => self.notice(&mut out, level, title, body),
            ServerMsg::Ping { n } => out.push(Action::Server(BridgeMsg::Pong { n })),
            ServerMsg::Looks { list } => self.status.looks = list,
            ServerMsg::Patterns { list } => self.on_patterns(list),
            ServerMsg::Cycle { start, length, fertile } => self.on_cycle(start, length, fertile),
            ServerMsg::LinkCode { kind, code } => self.on_link_code(kind, code),
            ServerMsg::LinkAsk { id, kind, name, friend } => self.on_link_ask(&mut out, id, kind, &name, friend),
            ServerMsg::LinkDone { kind, yes, name, panel, pass } => self.on_link_done(&mut out, kind, yes, &name, panel, pass),
            ServerMsg::PatternCode { code, name, on } => self.on_pattern_code(code, &name, &on),
            ServerMsg::Changed { what } => self.on_changed(&what),
            ServerMsg::PatternPlays { by } => self.on_pattern_plays(&mut out, by),
            ServerMsg::Partners { names } => self.meet.live.partners = names.iter().map(|n| crate::vore::clean_name(n)).filter(|n| !n.is_empty()).take(50).collect(),
        }
        out
    }

    /// Changes from viewers only pass while sharing is on and the in-game panel lock is off.
    fn accepts_remote(&self) -> bool {
        self.sharing && !self.panel_lock
    }

    /// Something of ours moves it now, so viewers can't. What only follows the body as they touch it can be moved.
    pub(super) fn in_use(&self, name: &str) -> bool {
        self.vore_holds(name) || self.kink_holds(name) || self.held_by(name).is_some_and(|w| w != Who::React)
    }

    fn held_by(&self, name: &str) -> Option<Who> {
        self.holds.top(self.avatar.as_ref()?, name)
    }

    /// Someone picked what it is now, so what we would write waits until that is over.
    fn kept_for_later(&mut self, name: &str, value: Value) -> bool {
        let Some(a) = self.avatar.as_ref().filter(|a| self.holds.firm(a, name)) else { return false };
        self.holds.choose(a, name, value);
        true
    }

    /// A value from VRChat: whether it is the wearer's new choice for something held, and who had it.
    fn held_param(&mut self, name: &str, value: Value) -> (bool, Option<Who>) {
        let Some(top) = self.held_by(name) else { return (false, None) };
        // The milk reads its gauges itself, and what is only tried goes back to what it was.
        if matches!(top, Who::Milk | Who::Rehearsal) {
            return (false, Some(top));
        }
        let theirs = self.avatar.as_ref().is_some_and(|a| self.holds.told(a, name, value));
        (theirs, Some(top))
    }

    fn apply_set(&mut self, out: &mut Vec<Action>, name: String, value: Value) {
        // Safety triggers come from the wearer's own dashboard, and work while sharing is stopped too.
        if let Some(n) = safety_index(&name) {
            let on = value.as_f32() != 0.0;
            self.set_safety_bit(n, on);
            if on {
                out.extend(self.stop_toys());
            }
            if let Some(a) = self.avatar.as_mut() {
                a.values.insert(name.clone(), Value::Bool(on));
            }
            out.push(Action::Osc(OscOut::Param { name, value: Value::Bool(on) }));
            return;
        }
        if !self.accepts_remote() || is_reserved(&name) || self.blocked(&name) || self.in_use(&name) {
            tracing::debug!(%name, "set refused");
            return;
        }
        if self.react_viewer(&name, value) {
            self.robot_touched();
            return;
        }
        let Some(a) = self.avatar.as_mut() else { return };
        let value = match a.params.get(&name) {
            Some(p) if p.access.writable() => value.coerce(p.kind).sanitized(),
            Some(_) => return,
            // Known avatar with no description yet (config files missing): pass it on as sent.
            None if a.params.is_empty() => value.sanitized(),
            None => return,
        };
        // VRChat may echo it back; that echo is then not a change.
        a.values.insert(name.clone(), value);
        out.push(Action::Osc(OscOut::Param { name, value }));
        self.robot_touched();
    }

    /// The Stop / Start button (window, tray or app closing).
    pub fn set_sharing(&mut self, on: bool, reason: StopReason) -> Vec<Action> {
        // The window, the tray, waking up and recording all come through here.
        if self.sharing == on || (on && self.status.link == Link::Suspended) {
            return Vec::new();
        }
        self.sharing = on;
        // Whoever starts or stops it now decides: waking up changes nothing any more.
        self.integ.stopped_by_sleep = false;
        let mut out = Vec::new();
        if !on {
            out.extend(self.stop_toys());
            self.status.asks.clear();
        }
        out.extend(self.drive_leash());
        self.server(&mut out, BridgeMsg::Sharing { on, reason: (!on).then_some(reason) });
        out
    }

    /// VRChat's own Safe Mode went on or off (from the VRChat log). On stops sharing; off never starts
    /// it again by itself, it only tells the wearer.
    pub fn on_vrchat_safe_mode(&mut self, on: bool) -> Vec<Action> {
        let mut out = Vec::new();
        self.preg_vrc_safe(on);
        if on {
            self.preg_panic(&mut out);
            self.size_stop(&mut out);
            if self.sharing {
                out.extend(self.set_sharing(false, StopReason::SafeMode));
                self.stopped_by_vrc_safe_mode = true;
                self.notice(&mut out, NoticeLevel::Warn, "Sharing stopped".into(), "VRChat Safe Mode is on.".into());
            }
        } else if std::mem::take(&mut self.stopped_by_vrc_safe_mode) && !self.sharing {
            self.notice(
                &mut out,
                NoticeLevel::Info,
                "VRChat Safe Mode is off".into(),
                "Start sharing again when you are ready.".into(),
            );
        }
        out
    }

    fn notice(&mut self, out: &mut Vec<Action>, level: NoticeLevel, title: String, body: String) {
        self.status.notices.push(NoticeInfo { level, title: title.clone(), body: body.clone() });
        let extra = self.status.notices.len().saturating_sub(MAX_NOTICES);
        self.status.notices.drain(..extra);
        out.push(Action::Ui(UiEvent::Notice { level, title, body }));
    }

    /// News of an integration for XSOverlay, if the wearer wants that kind. The same title comes at most
    /// once in `gap` seconds.
    fn vr(&mut self, out: &mut Vec<Action>, topic: Topic, gap: u64, title: &'static str, body: impl Into<String>) {
        let s = &self.integ.settings.xsoverlay;
        if !s.enabled || !s.shows(topic) {
            return;
        }
        let now = Instant::now();
        if self.integ.vr_at.get(title).is_some_and(|t| now.duration_since(*t) < Duration::from_secs(gap)) {
            return;
        }
        self.integ.vr_at.insert(title, now);
        out.push(Action::Ui(UiEvent::Vr { quiet: topic == Topic::Sleep, title: title.into(), body: body.into() }));
    }

    /// Tells the wearer in VR who came in. The owner's own visits are no news.
    fn visitors(&mut self, out: &mut Vec<Action>, list: &[ViewerInfo]) {
        if !std::mem::replace(&mut self.viewers_known, true) {
            return;
        }
        let new: Vec<&str> =
            list.iter().filter(|v| !v.name.ends_with(" (owner)") && !self.status.viewers.iter().any(|w| w.id == v.id)).map(|v| v.name.as_str()).collect();
        match new[..] {
            [] => {}
            [name] => self.vr(out, Topic::Visit, 5, "Someone came in", format!("{} is on your panel.", self.meet_name(name))),
            _ => self.vr(out, Topic::Visit, 5, "Someone came in", format!("{} people are on your panel.", new.len())),
        }
    }

    /// Safety mode: the server stops toys, shockers and the Shock Button while it is on.
    pub fn set_safe_mode(&mut self, on: bool) -> Vec<Action> {
        if self.safe_mode == on {
            return Vec::new();
        }
        self.safe_mode = on;
        let mut out = if on { self.stop_toys() } else { Vec::new() };
        if on {
            self.size_stop(&mut out);
        }
        out.extend(self.drive_leash());
        self.server(&mut out, BridgeMsg::SafeMode { on });
        out
    }

    pub fn answer_ask(&mut self, viewer: ViewerId, admit: bool, always: bool) -> Vec<Action> {
        self.status.asks.retain(|a| a.viewer != viewer);
        let mut out = Vec::new();
        self.server(&mut out, BridgeMsg::AskReply { viewer, admit, always, minutes: None });
        out
    }

    /// Apply a look from the bridge window or the wrist. The server checks it like a dashboard press.
    pub fn use_look(&mut self, look: i64) -> Vec<Action> {
        let mut out = Vec::new();
        self.server(&mut out, BridgeMsg::UseLook { look });
        out
    }

    pub fn kick(&mut self, viewer: ViewerId, block: bool, minutes: Option<u32>) -> Vec<Action> {
        let mut out = Vec::new();
        self.server(&mut out, BridgeMsg::Kick { viewer, block, minutes });
        out
    }

    pub fn dismiss_notices(&mut self) {
        self.status.notices.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nyamote_protocol::{Access, ParamKind};

    pub(super) const AV: &str = "avtr_3e1f0c2a-7b31-4d6e-9a0b-1234567890ab";
    pub(super) const AV2: &str = "avtr_9b0c1d2e-3f40-4a5b-8c6d-7e8f90a1b2c3";

    pub(super) fn desc_with(params: &[(&str, ParamKind)]) -> AvatarDesc {
        let value = |k: &ParamKind| match k {
            ParamKind::Bool => Value::Bool(false),
            ParamKind::Int => Value::Int(0),
            ParamKind::Float => Value::Float(0.0),
        };
        AvatarDesc {
            id: Some(AV.into()),
            name: None,
            params: params.iter().map(|(n, k)| p(n, *k, value(k), Access::ReadWrite)).collect(),
        }
    }

    fn p(name: &str, kind: ParamKind, value: Value, access: Access) -> ParamInfo {
        ParamInfo { name: name.into(), kind, value: Some(value), access }
    }

    fn desc() -> AvatarDesc {
        AvatarDesc {
            id: Some(AV.into()),
            name: Some("Beast".into()),
            params: vec![
                p("Hat", ParamKind::Bool, Value::Bool(false), Access::ReadWrite),
                p("Tail", ParamKind::Float, Value::Float(0.35), Access::ReadWrite),
                p("Outfit", ParamKind::Int, Value::Int(0), Access::ReadWrite),
                p("Secret", ParamKind::Bool, Value::Bool(false), Access::ReadWrite),
                p("FT/v2/JawOpen", ParamKind::Float, Value::Float(0.1), Access::ReadWrite),
                p("IsLocal", ParamKind::Bool, Value::Bool(true), Access::Read),
                p("ReadOnly", ParamKind::Bool, Value::Bool(true), Access::Read),
                p(PANEL_LOCK, ParamKind::Bool, Value::Bool(false), Access::ReadWrite),
            ],
        }
    }

    /// Connected, configured with `Secret` blocked and wearing the test avatar.
    /// The avatar of these tests has a cock, whatever is on it.
    pub(super) fn male(s: &mut crate::integrations::IntegrationSettings) {
        s.adult.bodies.insert(AV.into(), crate::species::Body { build: crate::shape::Build::Male, ..Default::default() });
    }

    pub(super) fn ready() -> Engine {
        let mut e = Engine::new("t", false);
        e.on_avatar(desc());
        e.on_connected();
        e.on_server(ServerMsg::Config { blocklist: vec!["Secret".into()], safety_names: vec![] }, Instant::now());
        e
    }

    fn osc(actions: &[Action]) -> Vec<OscOut> {
        actions.iter().filter_map(|a| if let Action::Osc(o) = a { Some(o.clone()) } else { None }).collect()
    }

    fn set(e: &mut Engine, name: &str, value: Value) -> Vec<OscOut> {
        osc(&e.on_server(ServerMsg::Set { name: name.into(), value }, Instant::now()))
    }

    #[test]
    fn connect_sends_hello_then_snapshot_after_config() {
        let mut e = Engine::new("0.1.0", false);
        e.on_avatar(desc());
        let first = e.on_connected();
        assert!(matches!(&first[0], Action::Server(BridgeMsg::Hello { protocol: 1, .. })), "hello first");
        assert!(first.contains(&Action::Server(BridgeMsg::Integrations(Default::default()))), "{first:?}");
        let after = e.on_server(ServerMsg::Config { blocklist: vec!["Secret".into()], safety_names: vec![] }, Instant::now());
        let [Action::Server(BridgeMsg::Avatar { id, params, .. }), Action::Server(BridgeMsg::Params { changes })] = &after[..] else {
            panic!("{after:?}")
        };
        assert_eq!(id, AV);
        assert_eq!(changes.len(), DEFAULT_SAFETY_LOCKS, "the safety triggers follow the snapshot");
        let names: Vec<_> = params.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Hat", PANEL_LOCK, "Outfit", "ReadOnly", "Tail"], "blocked ones removed");
        assert_eq!(e.status().param_count, 5);
    }

    #[test]
    fn a_suspended_account_cannot_share_until_the_server_lets_it_in() {
        use nyamote_protocol::bridge::SuspendedNotice;
        let mut e = ready();
        assert!(e.status().sharing);
        let out = e.on_server(ServerMsg::Suspended { reason: Some("Spam".into()) }, Instant::now());
        assert!(out.contains(&Action::Server(BridgeMsg::Sharing { on: false, reason: Some(StopReason::Dashboard) })));
        assert_eq!((e.link(), e.status().sharing), (Link::Suspended, false));
        assert!(e.set_sharing(true, StopReason::Wearer).is_empty() && !e.status().sharing);
        // The connection goes, and the next try is turned away.
        e.on_disconnected(Link::Suspended);
        e.on_suspended(SuspendedNotice { error: SUSPENDED.into(), reason: Some("Spam".into()), since: Some(5) });
        assert!(e.set_sharing(true, StopReason::Wearer).is_empty());
        assert_eq!(e.status().suspended.and_then(|s| s.reason).as_deref(), Some("Spam"));
        // Lifted: nothing starts by itself, the wearer can.
        e.on_connected();
        assert!(e.status().suspended.is_none() && !e.status().sharing);
        assert!(!e.set_sharing(true, StopReason::Wearer).is_empty() && e.status().sharing);
    }

    #[test]
    fn an_allowed_parameter_is_sent_again() {
        let mut e = ready();
        e.on_server(ServerMsg::Suppress { names: vec!["Tail".into()] }, Instant::now());
        let out = e.on_server(ServerMsg::Unsuppress { names: vec!["Tail".into()] }, Instant::now());
        assert!(matches!(&out[..], [Action::Server(BridgeMsg::Avatar { params, .. })] if params.iter().any(|p| p.name == "Tail")), "{out:?}");
    }

    #[test]
    fn reconnect_restores_stop_and_safe_mode() {
        let mut e = Engine::new("t", true);
        e.set_sharing(false, StopReason::Wearer);
        let out = e.on_connected();
        assert!(out.contains(&Action::Server(BridgeMsg::Sharing { on: false, reason: Some(StopReason::Wearer) })));
        assert!(out.contains(&Action::Server(BridgeMsg::SafeMode { on: true })));
    }

    #[test]
    fn deltas_are_coalesced_and_filtered() {
        let mut e = ready();
        e.on_param("Tail", Value::Float(0.4));
        e.on_param("Tail", Value::Float(0.5));
        e.on_param("Hat", Value::Bool(false)); // unchanged
        e.on_param("FT/v2/JawOpen", Value::Float(0.9)); // default blocklist
        e.on_param("Secret", Value::Bool(true)); // wearer's blocklist
        e.on_param("Outfit", Value::Int(2));
        let Some(Action::Server(BridgeMsg::Params { changes })) = e.flush() else { panic!() };
        assert_eq!(changes, BTreeMap::from([("Outfit".into(), Value::Int(2)), ("Tail".into(), Value::Float(0.5))]));
        assert_eq!(e.flush(), None);

        e.on_server(ServerMsg::Suppress { names: vec!["Tail".into()] }, Instant::now());
        e.on_param("Tail", Value::Float(0.6));
        assert_eq!(e.flush(), None);
    }

    #[test]
    fn blocked_lists_the_worn_avatars_unshared_params() {
        let mut e = ready();
        let why = |e: &Engine| e.status().blocked.into_iter().map(|b| (b.name, b.why)).collect::<Vec<_>>();
        assert_eq!(
            why(&e),
            [
                ("FT/v2/JawOpen".to_owned(), BlockedWhy::System),
                ("IsLocal".to_owned(), BlockedWhy::Vrchat),
                ("Secret".to_owned(), BlockedWhy::Yours),
            ]
        );
        e.on_server(ServerMsg::Suppress { names: vec!["Tail".into()] }, Instant::now());
        e.set_account_blocked(vec!["Hat".into(), "NotOnThisAvatar".into()]);
        let names: Vec<_> = why(&e).into_iter().filter(|(_, w)| *w == BlockedWhy::Server).map(|(n, _)| n).collect();
        assert_eq!(names, ["Hat", "Tail"], "only names on the worn avatar");
        e.on_avatar_unloaded();
        assert!(e.status().blocked.is_empty());
    }

    #[test]
    fn pick_params_lists_what_integrations_can_use() {
        let mut e = ready();
        let list = e.pick_params();
        let find = |n: &str| list.iter().find(|p| p.name == n);
        assert_eq!(find("Tail").map(|p| (p.kind, p.writable)), Some((ParamKind::Float, true)));
        assert_eq!(find("ReadOnly").map(|p| p.writable), Some(false));
        assert!(find("Secret").is_some(), "the wearer's blocklist only stops sharing");
        assert!(find("IsLocal").is_none() && find(PANEL_LOCK).is_none(), "{list:?}");
        e.on_avatar_unloaded();
        assert_eq!(e.pick_params(), list, "of the one worn last");
    }

    #[test]
    fn nothing_is_queued_while_offline() {
        let mut e = ready();
        e.on_disconnected(Link::Connecting);
        e.on_param("Tail", Value::Float(0.9));
        assert_eq!(e.flush(), None);
        assert!(e.set_safe_mode(true).is_empty());
    }

    #[test]
    fn set_reaches_vrchat_with_the_right_type() {
        let mut e = ready();
        assert_eq!(set(&mut e, "Hat", Value::Bool(true)), [OscOut::Param { name: "Hat".into(), value: Value::Bool(true) }]);
        assert_eq!(set(&mut e, "Tail", Value::Float(3.0)), [OscOut::Param { name: "Tail".into(), value: Value::Float(1.0) }]);
        assert_eq!(set(&mut e, "Outfit", Value::Float(2.0)), [OscOut::Param { name: "Outfit".into(), value: Value::Int(2) }]);
        // The echo from VRChat is not a change.
        e.on_param("Hat", Value::Bool(true));
        assert_eq!(e.flush(), None);
    }

    #[test]
    fn set_refuses_blocked_read_only_and_unknown() {
        let mut e = ready();
        for name in ["FT/v2/JawOpen", "Secret", "IsLocal", "ReadOnly", "Nope", HEIGHT_PARAM, PANEL_LOCK, "HR"] {
            assert!(set(&mut e, name, Value::Bool(true)).is_empty(), "{name}");
        }
        let many = e.on_server(
            ServerMsg::SetMany { changes: BTreeMap::from([("Hat".into(), Value::Bool(true)), ("Secret".into(), Value::Bool(true))]) },
            Instant::now(),
        );
        assert_eq!(osc(&many).len(), 1);
    }

    #[test]
    fn stop_blocks_remote_changes() {
        let mut e = ready();
        let out = e.set_sharing(false, StopReason::Wearer);
        assert!(out.contains(&Action::Server(BridgeMsg::Sharing { on: false, reason: Some(StopReason::Wearer) })));
        assert!(set(&mut e, "Hat", Value::Bool(true)).is_empty());
        assert!(osc(&e.on_server(ServerMsg::Height { meters: 2.0 }, Instant::now())).is_empty());
        // Start again.
        let out = e.set_sharing(true, StopReason::Wearer);
        assert_eq!(out, [Action::Server(BridgeMsg::Sharing { on: true, reason: None })]);
        assert_eq!(set(&mut e, "Hat", Value::Bool(true)).len(), 1);
    }

    #[test]
    fn another_avatar_without_the_change_message_leaves_nothing_behind() {
        let mut e = Engine::new("0.1.0", false);
        e.on_avatar(desc());
        e.on_param(PANEL_LOCK, Value::Bool(true));
        assert!(e.status().panel_lock);
        e.on_avatar(AvatarDesc { id: Some(AV2.into()), name: None, params: vec![p("Hat", ParamKind::Bool, Value::Bool(false), Access::ReadWrite)] });
        assert!(!e.status().panel_lock, "this avatar has no lock to switch off");
    }

    #[test]
    fn panel_lock_in_game_refuses_sets() {
        let mut e = ready();
        e.on_param(PANEL_LOCK, Value::Bool(true));
        assert!(e.status().panel_lock);
        assert!(set(&mut e, "Hat", Value::Bool(true)).is_empty());
        e.on_param(PANEL_LOCK, Value::Bool(false));
        assert_eq!(set(&mut e, "Hat", Value::Bool(true)).len(), 1);
    }

    #[test]
    fn avatar_change_refetches_and_resends() {
        let mut e = ready();
        e.on_param("Tail", Value::Float(0.8));
        let out = e.on_avatar_change(AV2.into());
        assert_eq!(out, [Action::FetchAvatar { id: Some(AV2.into()) }]);
        assert_eq!(e.flush(), None, "old avatar's changes are dropped");
        e.on_param("Glasses", Value::Bool(true));
        let out = e.on_avatar(AvatarDesc {
            id: Some(AV2.into()),
            name: Some("Fox".into()),
            params: vec![p("Glasses", ParamKind::Bool, Value::Bool(false), Access::ReadWrite)],
        });
        let [Action::SaveLast(_), Action::Server(BridgeMsg::Avatar { id, params, .. })] = &out[..] else { panic!("{out:?}") };
        assert_eq!(id, AV2);
        assert_eq!(params[0].value, Some(Value::Bool(true)), "the newer OSC value wins");
        assert_eq!(e.status().avatar_name.as_deref(), Some("Fox"));
        assert_eq!(e.on_avatar_unloaded(), [Action::Server(BridgeMsg::AvatarUnload)]);
    }

    #[test]
    fn update_only_for_a_newer_release_from_the_releases_repo() {
        assert!(is_newer("0.3.0", "0.2.9"));
        assert!(is_newer("v1.0", "0.9.9"));
        assert!(is_newer("0.2.1", "0.2"));
        assert!(!is_newer("0.2.0", "0.2.0"));
        assert!(!is_newer("0.2.0-beta", "0.2.0"));
        assert!(!is_newer("0.1.9", "0.2.0"));
        assert!(!is_newer("soon", "0.2.0"));

        let welcome = |version: &str, url: &str| ServerMsg::Welcome {
            user: "u".into(),
            device: "d".into(),
            latest: Some(BridgeRelease { version: version.into(), url: url.into(), linux_url: Some(url.into()) }),
        };
        let url = format!("{RELEASES_URL}releases/download/v0.3.0/Nyamote-Bridge_0.3.0_x64-setup.exe");
        let mut e = Engine::new("0.2.0", false);
        e.on_server(welcome("0.3.0", &url), Instant::now());
        assert_eq!(e.status().update.map(|r| r.version), Some("0.3.0".into()));
        // Not newer, or a link somewhere else: nothing shown.
        e.on_server(welcome("0.2.0", &url), Instant::now());
        assert_eq!(e.status().update, None);
        e.on_server(welcome("9.0.0", "https://example.com/setup.exe"), Instant::now());
        assert_eq!(e.status().update, None);
    }

    #[test]
    fn safety_locks_from_the_window_the_dashboard_and_the_avatar() {
        let mut e = ready();
        let names = |e: &Engine| e.status().safety.iter().map(|l| (l.name.clone(), l.on)).collect::<Vec<_>>();
        assert_eq!(names(&e).len(), DEFAULT_SAFETY_LOCKS);
        assert_eq!(names(&e)[0], ("Safety 1".into(), false));

        // From the window: VRChat and the server both hear it, even while sharing is stopped.
        e.set_sharing(false, StopReason::Wearer);
        let out = e.set_safety(2, true);
        let on = Value::Bool(true);
        assert!(out.contains(&Action::Osc(OscOut::Param { name: "Nyamote/Safety/2".into(), value: on })), "{out:?}");
        assert!(out.contains(&Action::Server(BridgeMsg::Params { changes: BTreeMap::from([("Nyamote/Safety/2".into(), on)]) })));
        assert!(names(&e)[1].1);
        assert!(e.set_safety(0, true).is_empty() && e.set_safety(33, true).is_empty());

        // From the dashboard (a server set): reaches VRChat although the name is reserved.
        assert_eq!(set(&mut e, "Nyamote/Safety/3", Value::Bool(true)), [OscOut::Param { name: "Nyamote/Safety/3".into(), value: on }]);
        assert!(names(&e)[2].1);

        // From the avatar.
        e.on_param("Nyamote/Safety/2", Value::Bool(false));
        assert!(!names(&e)[1].1);

        // Names from the server; the bridge's state goes to the server after the snapshot.
        let out = e.on_server(ServerMsg::Config { blocklist: vec![], safety_names: vec!["Hands off".into(), "".into()] }, Instant::now());
        assert_eq!(names(&e), [("Hands off".into(), false), ("Safety 2".into(), false)]);
        let Some(Action::Server(BridgeMsg::Params { changes })) = out.last() else { panic!("{out:?}") };
        assert_eq!(changes.len(), 2);
    }

    #[test]
    fn asks_viewers_notices_and_ping() {
        let mut e = ready();
        let out = e.on_server(ServerMsg::Ask { viewer: 7, name: "Mia".into(), panel: "Main".into() }, Instant::now());
        assert!(matches!(&out[..], [Action::Ui(UiEvent::Ask { viewer: 7, .. })]));
        assert_eq!(e.status().asks.len(), 1);
        assert_eq!(e.answer_ask(7, true, false), [Action::Server(BridgeMsg::AskReply { viewer: 7, admit: true, always: false, minutes: None })]);
        assert!(e.status().asks.is_empty());
        e.on_server(ServerMsg::Ask { viewer: 8, name: "Mo".into(), panel: "Main".into() }, Instant::now());
        assert!(e.on_server(ServerMsg::AskDone { viewer: 8 }, Instant::now()).is_empty());
        assert!(e.status().asks.is_empty(), "answered on the dashboard");
        e.on_server(ServerMsg::Viewers { list: vec![ViewerInfo { id: 7, name: "Mia".into(), panel: "Main".into() }] }, Instant::now());
        assert_eq!(e.status().viewers.len(), 1);
        assert_eq!(e.kick(7, true, Some(60)), [Action::Server(BridgeMsg::Kick { viewer: 7, block: true, minutes: Some(60) })]);
        e.on_server(ServerMsg::Notice { level: NoticeLevel::Info, title: "Hi".into(), body: "".into() }, Instant::now());
        assert_eq!(e.status().notices.len(), 1);
        assert_eq!(e.on_server(ServerMsg::Ping { n: 3 }, Instant::now()), [Action::Server(BridgeMsg::Pong { n: 3 })]);
    }

    #[test]
    fn who_comes_in_is_told_in_vr_only_when_wanted() {
        let list = |all: &[(u64, &str)]| ServerMsg::Viewers { list: all.iter().map(|(id, n)| ViewerInfo { id: *id, name: (*n).into(), panel: "Main".into() }).collect() };
        let told = |out: &[Action]| out.iter().filter(|a| matches!(a, Action::Ui(UiEvent::Vr { .. }))).count();
        let mut e = ready();
        e.integ.settings.xsoverlay.enabled = true;
        e.on_server(list(&[]), Instant::now());
        assert_eq!(told(&e.on_server(list(&[(1, "Mia")]), Instant::now())), 0, "off until the wearer wants it");
        e.integ.settings.xsoverlay.topics.insert(Topic::Visit, true);
        assert_eq!(told(&e.on_server(list(&[(1, "Mia")]), Instant::now())), 0, "already there");
        assert_eq!(told(&e.on_server(list(&[(1, "Mia"), (2, "Sky (owner)")]), Instant::now())), 0, "the wearer");
        let out = e.on_server(list(&[(1, "Mia"), (3, "Mo")]), Instant::now());
        assert!(matches!(&out[..], [Action::Ui(UiEvent::Vr { body, .. })] if body == "Mo is on your panel."));
        // Names stay hidden on a stream.
        e.integ.vr_at.clear();
        let mut s = e.integ.settings.clone();
        s.stream = crate::integrations::StreamMode::On;
        e.set_integrations(s);
        let out = e.on_server(list(&[(1, "Mia"), (3, "Mo"), (6, "Fox")]), Instant::now());
        assert!(out.iter().any(|a| matches!(a, Action::Ui(UiEvent::Vr { body, .. }) if body == "Someone is on your panel.")) && !format!("{out:?}").contains("Fox is"), "{out:?}");
        // Whoever was there all along is no news after a lost connection.
        e.on_disconnected(Link::Connecting);
        assert_eq!(told(&e.on_server(list(&[(4, "Mia"), (5, "Mo")]), Instant::now())), 0);
    }

    #[test]
    fn vrchat_safe_mode_stops_sharing_and_does_not_restart() {
        let mut e = ready();
        let out = e.on_vrchat_safe_mode(true);
        assert!(out.contains(&Action::Server(BridgeMsg::Sharing { on: false, reason: Some(StopReason::SafeMode) })));
        assert!(!e.status().sharing);
        assert_eq!(e.status().notices.len(), 1);
        assert!(e.on_vrchat_safe_mode(true).is_empty());
        let out = e.on_vrchat_safe_mode(false);
        assert!(out.iter().all(|a| matches!(a, Action::Ui(_))), "only a notice: {out:?}");
        assert!(!e.status().sharing);
        // Already stopped by the wearer: Safe Mode adds nothing.
        assert!(e.on_vrchat_safe_mode(true).is_empty());
        assert!(e.on_vrchat_safe_mode(false).is_empty());
    }

    #[test]
    fn looks_from_the_server_can_be_used() {
        let mut e = ready();
        let list = vec![LookInfo { id: 4, name: "Cozy".into(), panel: "Main".into() }];
        e.on_server(ServerMsg::Looks { list: list.clone() }, Instant::now());
        assert_eq!(e.status().looks, list);
        assert_eq!(e.use_look(4), [Action::Server(BridgeMsg::UseLook { look: 4 })]);
        e.on_disconnected(Link::Connecting);
        assert!(e.status().looks.is_empty());
        assert!(e.use_look(4).is_empty(), "nothing is sent while offline");
    }

    #[test]
    fn change_avatar_only_takes_real_ids() {
        let mut e = ready();
        assert_eq!(
            osc(&e.on_server(ServerMsg::ChangeAvatar { id: AV2.into() }, Instant::now())),
            [OscOut::AvatarChange(AV2.into())]
        );
        assert!(osc(&e.on_server(ServerMsg::ChangeAvatar { id: "avtr_x; rm".into() }, Instant::now())).is_empty());
    }
}
