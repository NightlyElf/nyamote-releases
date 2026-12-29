//! Messages between a panel viewer (web page or mobile app) and the server on `/ws/view/{panel}`.
//!
//! Controls are addressed by id, never by parameter name: a viewer can only reach what the owner
//! put on the panel.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::bridge::{EstimLive, EstimStep, PlayAct, Pregnancy, ShockAction, Track};
use crate::Value;

pub type ControlId = i64;

/// Viewer → server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum ViewerMsg {
    /// Answer to `need_auth`. `name` is shown to the wearer for "ask".
    Auth {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        password: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        code: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    /// Toggle: bool. Radial: float 0–100 (percent, as shown). The server maps it.
    Set { control: ControlId, value: Value },
    /// Two-axis or four-axis pad: `x` right, `y` up, each -100..100 (percent of full reach). The
    /// server maps it to the control's axes. Release sends 0, 0 when the control springs back.
    Pad { control: ControlId, x: f32, y: f32 },
    /// Button press: the server sends the set value, then the default.
    Press { control: ControlId },
    Look { look: i64 },
    Random,
    /// Height as 0–100 of the owner's range.
    Height { percent: f32 },
    /// A shocker action. `intensity` is 1–100; the server clamps it and `duration_ms` to the
    /// shocker's limits. Needs the panel's 18+ switch.
    Shock { shocker: String, action: ShockAction, intensity: u8, duration_ms: u16 },
    /// One toy function, `level` 0–100 (percent, like radials). The server sends 0..1 to the bridge.
    /// Needs the panel's 18+ switch.
    ToyLevel { toy: String, function: u8, level: f32 },
    /// Loop a pattern on one toy function: `steps` are levels 0–100, one every `step_ms`. The server
    /// plays it until the viewer sends a level or another pattern for that function, stops all, or
    /// leaves. Needs the panel's 18+ switch.
    ToyPattern { toy: String, function: u8, steps: Vec<f32>, step_ms: u16 },
    /// Play one of the wearer's saved patterns on a toy, by its id. The server looks it up and picks the
    /// functions. `strength` is 5–100, `speed` 50–200, both in percent. It ends like `ToyPattern`.
    ToySaved { toy: String, pattern: i64, strength: u8, speed: u16 },
    /// Press the wearer's VRC Shock Button. Needs the panel's 18+ switch.
    ShockButton,
    /// E-stim strength for one channel, 0–200 (the box's own scale). The server caps it to the
    /// channel's max. Needs the panel's 18+ switch.
    EstimStrength { channel: u8, strength: u8 },
    /// Loop a waveform on one channel: 25 ms steps of (pulse period 10–1000 ms, intensity 0–100), up
    /// to 400. Empty stops the channel's output. Needs the panel's 18+ switch.
    EstimWave { channel: u8, wave: Vec<EstimStep> },
    /// Strength 0 and no waveform, on one channel or (`None`) every channel. Always allowed.
    EstimStop {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        channel: Option<u8>,
    },
    /// Touch the wearer's vest: up to 8 of its 40 spots (0–19 front, 20–39 back), at 1–100 % of the
    /// wearer's max. It fades by itself; send it again to keep touching. Needs the panel's Vest widget.
    VestTouch { spots: Vec<u8>, level: u8 },
    /// Add time to one of the wearer's locks, or below zero take some off. The server keeps it inside
    /// the wearer's limits. Needs the panel's Locks widget.
    LockTime { lock: String, seconds: i32 },
    /// Pat the belly, guess or vote. Needs the panel's womb card, and what the wearer opened.
    WombPlay { act: PlayAct },
    /// Ask to be eaten. Needs the panel's Vore widget; the wearer answers, see [`ViewOut::VoreAnswer`].
    VoreAsk { kind: crate::bridge::VoreKind },
    /// Struggle inside, or make someone else struggle. Needs the panel's Vore widget.
    VoreStruggle,
    /// Use the Kinks widget. The wearer says what is open, and for whom.
    Kink { act: crate::kink::KinkAct },
    /// On a panel where people take turns: get in line, or give the turn or the place in line away.
    Turn { want: bool },
}

/// Server → viewer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum ViewOut {
    /// What the viewer must send before getting in.
    NeedAuth { password: bool, way: Way },
    /// "Ask": waiting for the wearer.
    Waiting,
    /// While waiting: a supporter of the wearer's stream can type this code in its chat to let them in.
    AskCode { code: String },
    Denied,
    Kicked {
        blocked: bool,
        /// When a block ends (unix seconds). Without it: when the wearer unblocks them.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        until: Option<i64>,
    },
    /// The browser key to keep and send as `k` next time, when the one sent was missing or not
    /// signed by this server. Added later; older clients ignore it.
    Key { key: String },
    /// The full panel; sent on join and when the avatar or layout changes.
    Panel(PanelView),
    /// Live values, as shown (radials in percent).
    Values {
        #[serde(with = "id_keys")]
        changes: BTreeMap<ControlId, Value>,
    },
    /// Live pad positions, x and y in -100..100. Added later; older clients ignore it.
    Pads {
        #[serde(with = "id_keys")]
        changes: BTreeMap<ControlId, [f32; 2]>,
    },
    /// Controls locked right now.
    Locks { locked: Vec<ControlId> },
    Viewers { count: u32 },
    HeartRate { bpm: Option<u16> },
    /// Pregnancy status; only on panels with the womb card. Older clients ignore it.
    Pregnancy { status: Option<Pregnancy> },
    /// The Shock Button was pressed and sent to the wearer. Older clients ignore it.
    ShockButtonPressed,
    /// The e-stim box now (18+ panels only); `None` when it went away. Older clients ignore it.
    Estim { status: Option<EstimLive> },
    /// Headpat, boop and thrust counts. Older clients ignore it.
    Counters { counts: Vec<CounterView> },
    /// SPS stats, only on panels with that widget; `None` when there is nothing to show. Older clients ignore it.
    SpsStats { stats: Option<crate::bridge::SpsStats> },
    /// Who is inside, only on panels with the Vore widget; `None` when there is nothing to show. Older clients
    /// ignore it.
    Vore { status: Option<VoreView> },
    /// The wearer answered this viewer. Older clients ignore it.
    VoreAnswer { yes: bool },
    /// Only on panels with the Kinks widget; `None` when there is nothing to show. Older clients ignore it.
    Kinks { status: Option<crate::kink::KinkView> },
    NowPlaying { track: Option<Track> },
    /// Taking turns, as this viewer sees it; `None` when everyone may use the panel. Older clients ignore it.
    Turn { turn: Option<TurnView> },
    /// Sharing stopped or the bridge went offline.
    Online { online: bool },
    Error { code: ErrorCode, message: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnView {
    /// 0: they have the controls. 1: they are next. `None`: not in line.
    pub place: Option<u32>,
    /// How many people wait.
    pub waiting: u32,
    /// Until the turn ends, or the longest they may have to wait; `None` while nobody waits.
    pub seconds: Option<u32>,
}

/// The people inside as one viewer sees them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoreView {
    pub inside: Vec<VoreGuestView>,
    pub struggle: bool,
    pub ask: Vec<crate::bridge::VoreKind>,
    pub digests: bool,
    /// The wearer is inside someone themself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eaten: Option<crate::bridge::VoreEaten>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoreGuestView {
    /// This viewer.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub you: bool,
    pub kind: crate::bridge::VoreKind,
    pub stage: crate::bridge::VoreStage,
    pub pct: u8,
}

/// One counter as a viewer sees it: all time and since the bridge connected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CounterView {
    pub kind: crate::prefabs::CounterKind,
    pub total: u64,
    pub session: u32,
}

/// How people get into a panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Way {
    #[default]
    LinkOnly,
    Code,
    Ask,
    CodeOrAsk,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    BadAuth,
    Locked,
    RateLimited,
    Offline,
    NotFound,
    TooManyViewers,
    Invalid,
    /// The server is under maintenance; try again later.
    Maintenance,
    /// The account is suspended, or the address belongs to a suspended one.
    Suspended,
    /// People take turns on this panel, and it is someone else's.
    NotYourTurn,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PanelView {
    pub name: String,
    pub online: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<AvatarView>,
    pub groups: Vec<GroupView>,
    #[serde(default)]
    pub looks: Vec<LookView>,
    #[serde(default)]
    pub random: bool,
    #[serde(default)]
    pub links: Vec<LinkView>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<HeightView>,
    #[serde(default)]
    pub heart_rate: bool,
    #[serde(default)]
    pub music: bool,
    /// Present only when the owner turned on 18+ for the panel (which needs an 18+ account).
    /// Viewer pages ask the viewer to confirm 18+ before showing them.
    #[serde(default)]
    pub shockers: Vec<crate::bridge::Shocker>,
    #[serde(default)]
    pub toys: Vec<crate::bridge::Toy>,
    /// The wearer's own patterns for them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub patterns: Vec<PatternView>,
    /// The VRC Shock Button can be pressed (18+ panels only).
    #[serde(default)]
    pub shock_button: bool,
    /// An e-stim box viewers may drive (18+ panels only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estim: Option<crate::bridge::Estim>,
    /// A haptic vest viewers may touch (panels with the Vest widget).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vest: Option<crate::bridge::Vest>,
    /// Timed locks viewers may see (panels with the Locks widget).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub locks: Vec<crate::bridge::TimeLock>,
    /// A Pregnancy-OSC status card (18+ panels only).
    #[serde(default)]
    pub pregnancy: bool,
    /// The pregnancy card names the stage (first, second, third trimester, due).
    #[serde(default)]
    pub preg_stages: bool,
    /// The wearer's cycle, run by Nyamote (18+ panels only); absent when not shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cycle: Option<CycleView>,
    /// The wearer is awake (`false`) or asleep (`true`), per OyasumiVR; absent when not shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asleep: Option<bool>,
    /// Counters the panel shows (headpats, boops, and on 18+ panels thrusts); live counts come in `Counters`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub counters: Vec<crate::prefabs::CounterKind>,
    /// The SPS stats card (panels with that widget); the numbers come in `SpsStats`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sps: bool,
    /// The Vore card (panels with that widget); who is inside comes in `Vore`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub vore: bool,
    /// The Kinks card (panels with that widget); what it shows comes in `Kinks`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub kinks: bool,
    /// The id of the panel's theme (older apps know some by id).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    /// The panel's theme itself; the page uses these colours.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<ThemeLook>,
    /// The panel's control style, effect and background. Added later; older clients ignore it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cosmetics: Option<Cosmetics>,
}

/// How a panel looks besides its colours.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Cosmetics {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<CosmeticLook>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effect: Option<CosmeticLook>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<CosmeticLook>,
    /// The outlines the above use, by id.
    #[serde(default)]
    pub shapes: BTreeMap<String, ShapeLook>,
    /// What a viewer can buy for their own panels ("Get this look"); empty when the owner hides it.
    #[serde(default)]
    pub offer: Vec<OfferItem>,
}

/// One item and its settings, which the server checked when an admin saved them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CosmeticLook {
    pub id: i64,
    pub name: String,
    pub data: serde_json::Value,
}

/// An outline in a box of 100 by 94. `smooth` (0–100) rounds the corners.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShapeLook {
    pub smooth: u8,
    pub points: Vec<[f32; 2]>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferItem {
    /// theme, style, effect or background
    pub kind: String,
    pub id: String,
    pub name: String,
    /// In Nyans.
    pub price: i64,
}

/// A theme's colours: CSS variable names without the dashes, and `#rrggbb`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeLook {
    pub id: String,
    pub light: bool,
    pub colors: std::collections::BTreeMap<String, String>,
}

/// A menstrual cycle on a clock: the page works out the day and phase itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CycleView {
    /// When day 1 of a cycle began, unix seconds.
    pub start: i64,
    /// One whole cycle, in seconds.
    pub length: i64,
    /// The server's clock when this was sent, so pages can correct their own.
    pub now: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AvatarView {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GroupView {
    pub id: i64,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    pub controls: Vec<ControlView>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlKind {
    Button,
    Toggle,
    Radial,
    /// Two floats, -1..1 in VRChat: x then y.
    TwoAxis,
    /// Four floats, 0..1 in VRChat: up, right, down, left.
    FourAxis,
}

impl ControlKind {
    /// A pad driving several parameters.
    pub fn is_pad(self) -> bool {
        matches!(self, Self::TwoAxis | Self::FourAxis)
    }
    /// How many parameters the control drives.
    pub fn axes(self) -> usize {
        match self {
            Self::TwoAxis => 2,
            Self::FourAxis => 4,
            _ => 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LockLook {
    #[default]
    Dim,
    Blur,
    Hidden,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ControlView {
    pub id: ControlId,
    pub label: String,
    /// Icon URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    pub kind: ControlKind,
    /// Current value as shown (radials in percent); `None` before the bridge reports it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
    /// Radial range in percent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<u8>,
    #[serde(default)]
    pub invert: bool,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub lock_look: LockLook,
    /// Pads: the current position, x and y in -100..100.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pad: Option<[f32; 2]>,
    /// Pads: return to the centre when let go.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub spring: bool,
    /// The owner chose not to show the label; it stays the control's accessible name.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hide_label: bool,
}

/// A saved toy pattern, for the viewer's list. They start it with [`ViewerMsg::ToySaved`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatternView {
    pub id: i64,
    pub name: String,
    /// A small picture of it: levels 0–100.
    pub shape: Vec<u8>,
    /// One round takes this long.
    pub ms: u64,
    pub looped: bool,
    /// The functions it drives, per toy id.
    pub on: BTreeMap<String, Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LookView {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkView {
    pub label: String,
    pub url: String,
    /// The owner wants the site's icon shown before the label. The server fetches it once and serves its
    /// own copy (`/api/link-icons/<host>`), so viewers' browsers never contact the site.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub icon: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HeightView {
    /// Current height as 0–100 of the range.
    pub percent: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn viewer_wire_shapes() {
        let m: ViewerMsg =
            serde_json::from_str(r#"{"t":"set","control":4,"value":{"type":"float","value":35}}"#).unwrap();
        assert_eq!(m, ViewerMsg::Set { control: 4, value: Value::Float(35.0) });
        assert_eq!(serde_json::from_str::<ViewerMsg>(r#"{"t":"random"}"#).unwrap(), ViewerMsg::Random);
        // The chatbox and the movement pad were removed: their messages are no longer understood.
        assert!(serde_json::from_str::<ViewerMsg>(r#"{"t":"chatbox","text":"hi"}"#).is_err());
        assert!(serde_json::from_str::<ViewerMsg>(r#"{"t":"move","vertical":1,"horizontal":0,"turn":0}"#).is_err());
        let old: PanelView = serde_json::from_str(r#"{"name":"P","online":false,"groups":[],"chatbox":true}"#).unwrap();
        assert!(!old.music);
        assert_eq!(
            serde_json::to_string(&ViewOut::NeedAuth { password: false, way: Way::CodeOrAsk }).unwrap(),
            r#"{"t":"need_auth","password":false,"way":"code_or_ask"}"#
        );
    }

    #[test]
    fn panel_round_trip() {
        let p = ViewOut::Panel(PanelView {
            name: "Wearer :3".into(),
            online: true,
            avatar: Some(AvatarView { id: "avtr_x".into(), name: "Beast Magician".into() }),
            groups: vec![GroupView {
                id: 1,
                name: "Outfit".into(),
                icon: None,
                controls: vec![ControlView {
                    id: 4,
                    label: "Tail wag".into(),
                    icon: None,
                    kind: ControlKind::Radial,
                    value: Some(Value::Float(35.0)),
                    min: Some(0),
                    max: Some(100),
                    step: Some(1),
                    invert: false,
                    locked: false,
                    lock_look: LockLook::Blur,
                    pad: None,
                    spring: false,
                    hide_label: false,
                }],
            }],
            looks: vec![LookView { id: 1, name: "Cozy".into() }],
            random: true,
            links: vec![],
            height: None,
            heart_rate: true,
            music: false,
            shockers: vec![],
            toys: vec![],
            patterns: vec![PatternView { id: 3, name: "Slow burn".into(), shape: vec![0, 100], ms: 5000, looped: true, on: [("bp:0".to_string(), vec![0])].into() }],
            shock_button: false,
            estim: None,
            vest: None,
            locks: vec![],
            pregnancy: false,
            preg_stages: true,
            cycle: Some(CycleView { start: 10, length: 2_419_200, now: 20 }),
            asleep: Some(true),
            counters: vec![crate::prefabs::CounterKind::Headpat],
            sps: false,
            vore: false,
            kinks: false,
            theme: Some("nyamote".into()),
            look: Some(ThemeLook { id: "nyamote".into(), light: false, colors: [("bg".to_string(), "#0b0c0f".to_string())].into() }),
            cosmetics: None,
        });
        let json = serde_json::to_string(&p).unwrap();
        assert_eq!(serde_json::from_str::<ViewOut>(&json).unwrap(), p);
    }

    #[test]
    fn pads_on_the_wire() {
        let m: ViewerMsg = serde_json::from_str(r#"{"t":"pad","control":7,"x":-50,"y":100}"#).unwrap();
        assert_eq!(m, ViewerMsg::Pad { control: 7, x: -50.0, y: 100.0 });
        let p = ViewOut::Pads { changes: BTreeMap::from([(7, [-50.0, 100.0])]) };
        let json = serde_json::to_string(&p).unwrap();
        assert_eq!(json, r#"{"t":"pads","changes":{"7":[-50.0,100.0]}}"#);
        assert_eq!(serde_json::from_str::<ViewOut>(&json).unwrap(), p);
        assert_eq!(serde_json::to_string(&ControlKind::FourAxis).unwrap(), r#""four_axis""#);
        assert_eq!(ControlKind::TwoAxis.axes(), 2);
    }

    #[test]
    fn values_round_trip() {
        let v = ViewOut::Values { changes: BTreeMap::from([(1, Value::Bool(true))]) };
        let json = serde_json::to_string(&v).unwrap();
        assert_eq!(json, r#"{"t":"values","changes":{"1":{"type":"bool","value":true}}}"#);
        assert_eq!(serde_json::from_str::<ViewOut>(&json).unwrap(), v);
    }
}

/// JSON object keys are strings. Inside a `tag = "t"` enum serde buffers the content and can no
/// longer turn `"1"` back into a number, so ids are parsed here.
mod id_keys {
    use std::collections::BTreeMap;

    use serde::{de::Error, Deserialize, Deserializer, Serialize, Serializer};

    use super::ControlId;

    pub fn serialize<S: Serializer, V: Serialize>(m: &BTreeMap<ControlId, V>, s: S) -> Result<S::Ok, S::Error> {
        m.serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>, V: Deserialize<'de>>(
        d: D,
    ) -> Result<BTreeMap<ControlId, V>, D::Error> {
        BTreeMap::<String, V>::deserialize(d)?
            .into_iter()
            .map(|(k, v)| k.parse().map(|id| (id, v)).map_err(D::Error::custom))
            .collect()
    }
}
