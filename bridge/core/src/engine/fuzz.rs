//! Random input at the whole engine: nothing may panic, and the wearer's limits hold whatever comes in.
//! `NYAMOTE_FUZZ=200 cargo test -p nyamote-bridge-core fuzz` runs more rounds; `NYAMOTE_FUZZ_SEED` starts elsewhere.

use std::collections::{BTreeMap, BTreeSet};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::{Duration, Instant};

use nyamote_protocol::bridge::{BridgeMsg, EstimLive, EstimStep, LinkKind, NoticeLevel, PatternShape, PlayAct, ServerMsg, ShockAction, StopReason, Toy, VoreKind};
use nyamote_protocol::close::{Close, Given};
use nyamote_protocol::kink::{Answer, FootTouch, HeatKind, KinkAct, KinkWho, SwellPart, WorshipWith};
use nyamote_protocol::tuning::Tuning;
use nyamote_protocol::{Access, ParamInfo, ParamKind, Value};
use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::{Rng, SeedableRng};
use serde_json::Value as Json;

use super::*;
use crate::integrations::coyote::EstimCmd;
use crate::integrations::locks::{LockFound, LockService};
use crate::integrations::vest::{VestCmd, VestLink};
use crate::integrations::{Event, IntegrationSettings, Stage, StageBy, StageDoes, ToySource};
use crate::nearby::Signal;
use crate::speech::size::Way;
use crate::speech::teach::{Learned, Target, What};
use crate::speech::{Kind, Lang, MicUse, Pack, SpeechEvent, State};
use crate::vrclog::LogEvent;

const NAMES: &[&str] = &[
    "Hat", "Tail", "Tally 1", "Tally 2", "Breast Size", "Outfit", "Secret", "MuteSelf", "EyeHeightAsMeters", "VRMode", "Mouth", "Balls Size", "Belly Size", "Belly", "BellyRub",
    "Nyamote/PanelLock", "Nyamote/Safety/1", "Nyamote/Safety/2", "Nyamote/Safety/33", "Nyamote/Touch/HeadPat", "Nyamote/Touch/Boop",
    "Nyamote/Touch/Belly", "Nyamote/Touch/Hug", "Nyamote/Vore/Oral/In", "Nyamote/Vore/Oral/Size", "Nyamote/Vore/Oral/Out",
    "Nyamote/Vore/Oral/Struggle", "Nyamote/Vore/Oral/Count", "Nyamote/Vore/Cock/In", "Nyamote/Vore/Cock/Size", "Nyamote/Vore/Breast/In",
    "Nyamote/Vore/Breast/Size", "BV_On", "Vore", "Chair2_On", "L_BreastPreyDetected", "Rev CV/Enable", "Rev CV/A/Enable", "Rev CV/B/Enable", "Seat1/Toggle", "VF12_Poseball", "StartDigestion", "MidDigestion", "LateDigestion", "Digested", "AllowDigestion", "AllowFatal", "Rev CV/A/Into Ball.L", "Rev CV/B/Into Ball.R", "Colon/Toggle", "Seat1/Location", "InStation",
    "Nyamote/Vore/Eaten", "Nyamote/Vore/Open", "Nyamote/Near/Out", "Nyamote/Near/In", "Nyamote/Near/Mouth",
    "Nyamote/Near/Yes", "Nyamote/Near/Share", "Nyamote/Near/Partner", "Nyamote/Near/Auto", "Nyamote/Near/Linked", "Nyamote/Near/Pattern",
    "Nyamote/Feet/Near", "Nyamote/Feet/Giant", "Nyamote/Feet/On", "Nyamote/Feet/Cock", "Nyamote/Feet/StepL", "Nyamote/Feet/RubL", "Nyamote/Feet/KissR", "Nyamote/Feet/JobL",
    "Nyamote/Feet/HandL", "Nyamote/Feet/Mouth", "Nyamote/Feet/TickleL", "Nyamote/Feet/TickleR", "OGB/Orf/Steppies/PenOthers", "VelocityMagnitude", "Nyamote/Womb/Species", "VF12_Prey", "VF12_Carrier", "VF12_Squirm",
    "VF12_Churn", "GetVored", "ZArousal", "Zlockarousal", "ZisStimulated", "ZisStimulatedDick", "SoftCap", "ZLockErection", "ShaftErection", "THROB", "DickState", "Chonker", "OGB/Pen/Shaft/TouchOthers", "Cock_Cum", "Cock_Throb", "Condom_Toggle", "Condom_Cum", "Condom_Fill", "Condom_Fill_Toggle", "Emission", "Emission_Hue", "VF31_Cock_Stream", "VF31_Cock_Shoot", "TWEmergencyStop", "Pregnancy/Stage", "Pregnancy/Active",
    "Pregnancy/AppActive", "Pregnancy/AppHeartbeat", "Pregnancy/BellyExtra", "Pregnancy/BabyCount", "Pregnancy/Labor", "Pregnancy/Fertile",
    "Pregnancy/FertileLevel", "Pregnancy/FetalMovement", "Pregnancy/HideBelly", "Pregnancy/Visibility", "Pregnancy/Waiting",
    "Pregnancy/PenetrationDepth", "IsPregnant", "Gestation", "ChildCount", "Pregnancy/Control/Start", "Pregnancy/Control/Stop", "Pregnancy/Control/Pause", "PregSys_Pregnancy_Stage",
    "OGB/Pen/Shaft/PenOthers", "OGB/Pen/Shaft/PenSelf", "OGB/Orf/Pussy/PenOthers", "OGB/Orf/Pussy/PenOthersNewTip",
    "OGB/Orf/Pussy/PenOthersNewRoot", "OGB/Orf/A/PenOthers", "OGB/Orf/Mouth/PenOthers", "OGB/Pen/HorseCock/PenOthers",
    "TPS_Internal/Orf/Old/Depth_In", "VRCOSC/Heartrate/Value", "GN_MilkL_Gauge", "GN_MilkR_Gauge", "GN_Milk_Estrus", "NipSuckL", "LSqueezeL", "LSqueezeR", "MilkiesR", "Lactating", "AllowLactate", "Leash_IsGrabbed", "Leash_Stretch", "Leash_Angle", "_ShockButton_Pressed", "a b/c\n",
    "JackalOSCScale", "JackalOSCScaleSpeed", "JackalOSCFineTune", "Cooki/SweatAmount", "Cooki/SweatAuto", "Cooki/SweatEnable", "Musk", "NSFW/Wolf Cock Menu/Effects/Ball Musk", "Pheromone_Breath_Toggle", "THE MUSK SYSTEM/LOWER/LEFT PAW", "Nyamote/Spurt",
    "Pheromone_Breath_Intensity", "AssBlush", "Blush", "Drool", "Ahegao", "Hickey", "zhomo_kiss", "Slime", "Tentacles", "Wax", "Piss", "assSlap/clapL", "superneko.realkiss.contact.mouth", "Nyamote/Kink/SlapL", "Nyamote/Kink/SlapR",
    "Nyamote/Kink/MouthNeck", "Nyamote/Kink/DripBelly", "Nyamote/Kink/Trance", "Nyamote/Kink/MarkNeck", "Nyamote/Kink/Slime", "Nyamote/Kink/WaxBelly",
];
const PEOPLE: &[&str] = &["Zzfoxy", "Zzwolf ♡", "Zz\u{202e}bad", "ZzVeryLongNameThatGoesOnAndOnAndOnAndOnAndOnAndOnAndOnAndOn"];
const WORDS: &[&str] = &["", " ", "on", "sh1", "bp:0", "lv:x", "{inside} {time} {stage} {total}", "{week}{babies}{left}", "♡♡♡", "x\n\ny"];

/// The avatar that is put on at first.
const WORN: &str = "avtr_3e1f0c2a-7b31-4d6e-9a0b-1234567890ab";

struct Fuzz {
    r: StdRng,
    e: Engine,
    now: i64,
    at: Instant,
    /// The last things done, to read when it fails.
    log: Vec<String>,
    /// Every string in the settings that could be a choice.
    words: Vec<String>,
    /// What each toy function was told last.
    toys: BTreeMap<(String, u8), f32>,
    /// How often each kind of thing came out, to see that the test reaches it.
    count: BTreeMap<String, u32>,
    /// Ticks since a button of Jackal went down.
    button: Option<u32>,
    /// Since when feet, slaps or wax run toys without a real rest, and when they last did.
    touched: Option<(i64, i64)>,
}

fn strings(v: &Json, out: &mut BTreeSet<String>) {
    match v {
        Json::String(s) => {
            out.insert(s.clone());
        }
        Json::Array(a) => a.iter().for_each(|v| strings(v, out)),
        Json::Object(o) => o.values().for_each(|v| strings(v, out)),
        _ => {}
    }
}

/// The paths of every single value.
fn leaves(v: &Json, at: String, out: &mut Vec<String>) {
    match v {
        Json::Object(o) if !o.is_empty() => o.iter().for_each(|(k, v)| leaves(v, format!("{at}/{}", k.replace('~', "~0").replace('/', "~1")), out)),
        Json::Array(a) if !a.is_empty() => a.iter().enumerate().for_each(|(i, v)| leaves(v, format!("{at}/{i}"), out)),
        _ => out.push(at),
    }
}

impl Fuzz {
    fn new(seed: u64) -> Self {
        let mut words = BTreeSet::new();
        strings(&serde_json::to_value(IntegrationSettings::default()).unwrap(), &mut words);
        for w in ["on", "off", "auto", "shock", "vibrate", "beep", "wolf", "horse", "human", "dragon", "always", "both", "mic", "speaker", "en", "de", "fr", "stop", "look", "nothing", "voice", "sps", "bhaptics", "owo"] {
            words.insert(w.into());
        }
        let mut f = Self {
            r: StdRng::seed_from_u64(seed),
            e: Engine::new("0.19.0", false),
            now: 1_790_000_000_000,
            at: Instant::now(),
            log: Vec::new(),
            words: words.into_iter().collect(),
            toys: BTreeMap::new(),
            count: BTreeMap::new(),
            button: None, touched: None,
        };
        f.whole();
        f
    }

    /// Everything is there and on, so that something happens.
    fn whole(&mut self) {
        self.log.push("all is well".into());
        let f = self;
        let mut s = IntegrationSettings::default();
        s.adult.openshock.enabled = true;
        s.adult.openshock.token = Some("t".into());
        s.adult.openshock.shockers.insert("sh1".into(), crate::integrations::ShockerCaps { exposed: true, max_intensity: 30, ..Default::default() });
        s.adult.toys.enabled = true;
        s.adult.lovense.enabled = true;
        s.adult.coyote.max = [50, 20];
        s.adult.coyote.enabled = true;
        s.adult.shock_button.enabled = true;
        s.adult.chaster.enabled = true;
        s.adult.chaster.token = Some("t".into());
        (s.adult.pregnancy.plan.feel, s.adult.pregnancy.plan.feel_vr, s.adult.pregnancy.plan.feel_ogb) = (100, 100, 100);
        s.adult.chaster.rules.max_min = 60;
        s.adult.chaster.rules.day_min = 600;
        s.adult.pregnancy.enabled = true;
        s.adult.pregnancy.plan.run = true;
        s.vest.enabled = true;
        s.speech.enabled = true;
        s.adult.kink.enabled = true;
        (s.adult.sps.enabled, s.adult.sps.reacts.empty) = (true, true);
        s.adult.musk.enabled = true;
        s.adult.musk.picks = [(super::musk::Spot::Rear, f.name())].into();
        s.adult.kink.collar.punish = crate::kink::Deal { buzz: 100, buzz_s: 30, shocker: "sh1".into(), act: ShockAction::Shock, pattern: 7, power: 100, ms: 60_000, lock_min: 300, estim: 100, estim_s: 255 };
        (s.adult.kink.ask.who, s.adult.kink.ask.slow, s.adult.kink.care.minutes) = (KinkWho::Everyone, 150, 0);
        let k = &mut s.adult.kink;
        k.steps = crate::kink::StepCfg {
            on: true,
            bigger: false,
            hurt: crate::kink::Hurt { vest: true, toys: true, toys_power: 255, estim: true, estim_power: 255, shock: true, shocker: "sh1".into(), act: ShockAction::Shock, power: 255, ms: 60_000 },
            ..Default::default()
        };
        (k.feet.on, k.feet.toys, k.feet.power) = (true, true, 255);
        (k.feet.panel, k.feet.touch, k.feet.panel_toys, k.feet.panel_power, k.feet.panel_estim, k.feet.panel_estim_power) = (true, KinkWho::Everyone, true, 255, true, 255);
        (k.feet.laugh.param, k.feet.react.param) = (f.name(), f.name());
        (k.collar.on, k.worship.on, k.worship.auto, k.worship.max_min) = (true, true, true, 255);
        let hurt = k.steps.hurt.clone();
        let m = &mut k.more;
        (m.trance.on, m.trance.minutes, m.trance.who) = (true, 1, KinkWho::Everyone);
        (m.spank.on, m.spank.hurt, m.wax.on, m.wax.hurt) = (true, hurt.clone(), true, hurt);
        (m.marks.on, m.scent.on, m.scent.names, m.drunk.on) = (true, true, true, true);
        (m.exposed.on, m.exposed.when) = (true, vec![crate::kinky::Exposed { param: f.name(), off: true }]);
        (m.slime.on, m.slime.who, m.slime.secs, m.bladder.on, m.bladder.who, m.bladder.hours) = (true, KinkWho::Everyone, 0, true, KinkWho::Everyone, 0);
        m.picks = [(crate::kinky::Look::Hearts, f.name())].into();
        s.adult.kink.words.list = [crate::kink::WordDoes::Set, crate::kink::WordDoes::Buzz, crate::kink::WordDoes::Free, crate::kink::WordDoes::Stop, crate::kink::WordDoes::Trance, crate::kink::WordDoes::Wake]
            .map(|does| crate::kink::Word { phrase: "word".into(), does, set: crate::kink::Set { param: f.name(), value: 1.0, secs: 3 }, power: 255, secs: 255 })
            .to_vec();
        s.adult.kink.bonds.list = (0..4).map(|id| crate::kink::BondItem { id, name: "Bond".into(), param: f.name(), value: 1.0, max_min: 60_000, more: vec![crate::kink::Also { param: f.name(), value: 1.0 }] }).collect();
        s.height.stages = [(WORN.to_owned(), (0..8).map(|_| f.stage()).collect())].into();
        let mut j = serde_json::to_value(&s).unwrap();
        let mut all = Vec::new();
        leaves(&j, String::new(), &mut all);
        for p in all {
            if let Some(Json::Bool(b)) = j.pointer_mut(&p) {
                *b |= f.r.gen_bool(0.7);
            }
        }
        let mut s: IntegrationSettings = serde_json::from_value(j).unwrap();
        s.streaming = f.streaming();
        let mut d = f.avatar();
        d.id = Some(WORN.into());
        for name in ["_ShockButton_Pressed", "Pregnancy/Stage", "Pregnancy/Active", "OGB/Orf/Pussy/PenOthers", "OGB/Pen/Shaft/PenOthers"] {
            let kind = if name.starts_with("OGB") || name.ends_with("Stage") { ParamKind::Float } else { ParamKind::Bool };
            d.params.retain(|p| p.name != name);
            d.params.push(ParamInfo { name: name.into(), kind, value: None, access: Access::ReadWrite });
        }
        d.params.retain(|p| p.name != "Nyamote/PanelLock" && !p.name.starts_with("Nyamote/Safety"));
        let vibe = |id: &str| Toy { id: id.into(), name: "Toy".into(), functions: vec!["Vibrate".into(); if id == "bp:0" { 2 } else { 1 }] };
        let mut out = f.e.set_integrations(s);
        f.e.set_vrchat(Vrc::Files);
        out.extend(f.e.on_vrchat_safe_mode(false));
        out.extend(f.e.set_safe_mode(false));
        out.extend(f.e.on_integration(Event::Speech(SpeechEvent::Pack(f.e.integrations().speech.lang, Pack::Ready, 0)), f.at));
        out.extend(f.e.set_sharing(true, StopReason::Wearer));
        out.extend((1..=32).flat_map(|n| f.e.set_safety(n, false)));
        out.extend(f.e.on_avatar(d));
        out.extend(f.e.on_connected());
        for ev in [
            Event::Toys { source: ToySource::Intiface, toys: vec![vibe("bp:0")] },
            Event::Toys { source: ToySource::Lovense, toys: vec![vibe("lv:x")] },
            Event::ShockersFound(vec![("sh1".into(), "Collar".into())]),
            Event::Estim(Some(EstimLive::default())),
            Event::Vest(VestLink::Ready),
            Event::Locks { service: LockService::Chaster, locks: vec![lock()] },
            Event::Apps(crate::integrations::apps::OtherApps { shock_button: true, ..Default::default() }),
        ] {
            out.extend(f.e.on_integration(ev, f.at));
        }
        out.extend(f.e.preg_command(PregCmd::Start { week: 32.0 }));
        out.extend(f.e.stream_command(stream::StreamCmd::Start));
        f.check(&out);
    }

    fn stage(&mut self) -> Stage {
        let does = if self.r.gen_bool(0.8) { StageDoes::Set { param: self.name(), value: *[-1.0, 0.0, 0.5, 1.0, 3.0, 900.0].choose(&mut self.r).unwrap() } } else { StageDoes::Look { look: self.r.gen_range(0..3), back: self.r.gen::<bool>().then_some(1) } };
        let by = *[StageBy::Height, StageBy::Heart, StageBy::Arousal, StageBy::Sweat].choose(&mut self.r).unwrap();
        Stage { by, from: *[0.0, 0.5, 1.7, 3.0, 50.0, 120.0].choose(&mut self.r).unwrap(), up: self.r.gen(), does }
    }

    /// Actions of every kind, right to the limits and over them.
    fn streaming(&mut self) -> crate::stream::StreamSettings {
        use crate::stream::{BodyDo, Does, Goal, GoalStep, Kind, Level, Platform, Shape, StreamAction, Supporters, ToyStep, When};
        let actions = (0..20)
            .map(|id| {
                let does = match if id > 15 { id } else { id % 14 } {
                    13 => match self.r.gen_range(0..3) {
                        0 => Does::Pattern { pattern: self.r.gen_range(0..3), strength: self.r.gen(), secs: self.r.gen_range(0..30) },
                        1 => Does::Sweat { amount: self.r.gen(), secs: self.r.gen_range(0..30) },
                        _ => Does::Heat { minutes: self.r.gen_range(0..3) },
                    },
                    0 | 1 => Does::Control { param: self.name(), value: self.float(), secs: self.r.gen_range(0..30) },
                    2 => Does::Toys { shape: *[Shape::Steady, Shape::Pulse, Shape::Wave, Shape::Climb].choose(&mut self.r).unwrap(), strength: self.r.gen(), secs: self.r.gen_range(0..30) },
                    3 => Does::Vest { strength: self.r.gen(), secs: 3 },
                    4 => Does::Estim { channel: self.r.gen_range(0..4), strength: self.r.gen(), secs: self.r.gen_range(0..30) },
                    5 => Does::Shock { shocker: "sh1".into(), action: ShockAction::Shock, intensity: self.r.gen(), ms: self.r.gen() },
                    6 => Does::Levels { steps: (0..3).map(|_| ToyStep { min: self.r.gen_range(0..5), shape: Shape::Wave, strength: self.r.gen(), secs: self.r.gen_range(0..30) }).collect() },
                    7 | 8 => Does::Edge { strength: self.r.gen(), rise: self.r.gen(), deny_s: self.r.gen_range(0..20), secs: self.r.gen_range(0..60) },
                    9 => Does::Deny { secs: self.r.gen_range(0..20) },
                    10 => Does::Body { what: *[BodyDo::Kick, BodyDo::Kick, BodyDo::Belly, BodyDo::Milk].choose(&mut self.r).unwrap() },
                    12 => Does::Grow { smaller: self.r.gen(), steps: self.r.gen(), per: self.r.gen_range(0..3) },
                    11 => Does::Wheel { actions: (1..16).collect() },
                    16 => Does::Tug { kind: Kind::Tip, unit: self.r.gen_range(0..3), step: self.r.gen(), strength: self.r.gen(), deny_s: 5, secs: 0 },
                    17 => Does::Guess { most: self.r.gen_range(0..2), prizes: vec![2, 5, 9, 17] },
                    18 => Does::Auction { kind: Kind::Tip, secs: 0, minutes: 0 },
                    _ => Does::Vote { looks: vec![1, 2, 3], secs: 0 },
                };
                let kind = *[Kind::Tip, Kind::Follow, Kind::Bits, Kind::Command, Kind::Hand].choose(&mut self.r).unwrap();
                StreamAction { id, name: format!("a{id}"), when: When { kind, min: self.r.gen_range(0..3), text: "hi".into(), from: None }, does, cooldown_s: self.r.gen_range(0..5), combo: self.r.gen(), ..Default::default() }
            })
            .collect();
        let level = *[Level::Avatar, Level::Devices, Level::Shockers, Level::Shockers].choose(&mut self.r).unwrap();
        crate::stream::StreamSettings { enabled: true, level, names: self.r.gen(), nsfw: [Platform::Twitch].into(), actions, goal: Goal { on: true, kind: Kind::Tip, steps: (1..5).map(|n| GoalStep { target: n * 5, action: Some(n * 3), ..Default::default() }).collect() }, supporters: Supporters { on: true, minutes: 1 }, ..Default::default() }
    }

    fn stream(&mut self) -> Vec<Action> {
        use crate::stream::{Kind, Platform, StreamEvent};
        use stream::StreamCmd;
        let kind = *[Kind::Tip, Kind::Follow, Kind::Bits, Kind::Command, Kind::Chat].choose(&mut self.r).unwrap();
        let cmd = match self.r.gen_range(0..12) {
            0 => StreamCmd::Start,
            1 if self.r.gen() => StreamCmd::Stop,
            2 => StreamCmd::Skip,
            3 | 4 => StreamCmd::Run { id: self.r.gen_range(0..22) },
            6 => StreamCmd::Break { on: self.r.gen() },
            7 if self.r.gen() => StreamCmd::ResetGoal,
            7 => StreamCmd::Came,
            5 => StreamCmd::Test { kind, amount: self.r.gen(), text: "!hi".into() },
            _ => {
                let ev = StreamEvent {
                    id: self.r.gen_range(0..400).to_string(),
                    platform: *[Platform::Twitch, Platform::Twitch, Platform::Tips].choose(&mut self.r).unwrap(),
                    relayed: self.r.gen(),
                    kind,
                    amount: self.r.gen_range(0..5),
                    currency: String::new(),
                    text: (*["!hi", "1", "2", "!guess 1", "3", "\u{202e}", "!join 0000", "!joiné"].choose(&mut self.r).unwrap()).into(),
                    who: self.person(),
                    uid: String::new(),
                    sub: self.r.gen(),
                    at: None,
                };
                self.log.push(format!("stream {ev:?}"));
                return self.e.on_integration(Event::Stream(ev), self.at);
            }
        };
        self.log.push(format!("stream {cmd:?}"));
        self.e.stream_command(cmd)
    }

    fn close(&mut self) -> Close {
        match self.r.gen_range(0..6) {
            0 => Close::Mood { heat: self.r.gen_bool(0.5).then_some(HeatKind::Rut), pats: self.r.gen() },
            1 => Close::Gave { shots: vec![Given { ml: self.r.gen(), eggs: self.r.gen() }; self.r.gen_range(0..9)], species: nyamote_protocol::species::Species::Dragon, since: self.r.gen() },
            2 => Close::Came,
            3 => Close::Drink,
            4 => Close::Milked { ml: self.r.gen() },
            _ => Close::Pat,
        }
    }

    fn name(&mut self) -> String {
        (*NAMES.choose(&mut self.r).unwrap()).to_owned()
    }

    fn person(&mut self) -> String {
        (*PEOPLE.choose(&mut self.r).unwrap()).to_owned()
    }

    fn float(&mut self) -> f32 {
        match self.r.gen_range(0..12) {
            0 => f32::NAN,
            1 => f32::INFINITY,
            2 => -1.0,
            3 => 1e30,
            4 => 0.0,
            5 | 6 => 1.0,
            _ => self.r.gen(),
        }
    }

    fn value(&mut self) -> Value {
        match self.r.gen_range(0..5) {
            0 | 1 => Value::Bool(self.r.gen()),
            2 => Value::Int(*[0, 1, 2, 7, 100, 255, -1, i32::MAX, i32::MIN].choose(&mut self.r).unwrap()),
            _ => Value::Float(self.float()),
        }
    }

    fn avatar(&mut self) -> AvatarDesc {
        let id = *["avtr_3e1f0c2a-7b31-4d6e-9a0b-1234567890ab", "avtr_9b0c1d2e-3f40-4a5b-8c6d-7e8f90a1b2c3", "local:test"].choose(&mut self.r).unwrap();
        let many = self.r.gen_range(0.0..1.0);
        let mut params = Vec::new();
        for n in NAMES {
            if !self.r.gen_bool(many) {
                continue;
            }
            let float = n.contains("Size") || n.starts_with("OGB") || n.contains("Extra") || n.contains("Near/In") || n.contains("Feet/Near") || n.starts_with("Velocity") || n.contains("Stretch") || n.starts_with("Emission") || *n == "Condom_Fill" || ["ZArousal", "ShaftErection", "THROB", "Chonker"].contains(n);
            let kind = match self.r.gen_range(0..10) {
                0 => ParamKind::Int,
                1 => ParamKind::Float,
                2 => ParamKind::Bool,
                _ if float => ParamKind::Float,
                _ if n.contains("Stage") || n.contains("Out") || n.contains("Count") || n.contains("Location") || n.starts_with("Jackal") || *n == "DickState" => ParamKind::Int,
                _ => ParamKind::Bool,
            };
            let value = self.r.gen_bool(0.8).then(|| self.value().coerce(kind));
            let access = if self.r.gen_bool(0.9) { Access::ReadWrite } else { Access::Read };
            params.push(ParamInfo { name: (*n).into(), kind, value, access });
        }
        AvatarDesc { id: self.r.gen_bool(0.97).then(|| id.into()), name: None, params }
    }

    /// Change a few settings, as the window or a file edited by hand would.
    fn settings(&mut self) -> IntegrationSettings {
        let mut now = self.e.integrations().clone();
        for _ in 0..self.r.gen_range(1..6) {
            let mut j = serde_json::to_value(&now).unwrap();
            let mut all = Vec::new();
            leaves(&j, String::new(), &mut all);
            let path = all.choose(&mut self.r).unwrap().clone();
            let spot = j.pointer_mut(&path).unwrap();
            let new = match spot {
                Json::Bool(b) => Json::Bool(!*b),
                Json::Number(_) => serde_json::json!(*[0, 1, 2, 5, 30, 60, 100, 200, 255, 65_535, 4_000_000_000_u32].choose(&mut self.r).unwrap()),
                _ => match self.r.gen_range(0..4) {
                    0 => Json::String(self.name()),
                    1 => Json::String((*WORDS.choose(&mut self.r).unwrap()).into()),
                    2 => serde_json::json!([*["sh1", "bp:0", "Hat"].choose(&mut self.r).unwrap()]),
                    _ => Json::String(self.words.choose(&mut self.r).unwrap().clone()),
                },
            };
            *spot = new.clone();
            if let Ok(s) = serde_json::from_value(j) {
                self.log.push(format!("setting {path} = {new}"));
                now = s;
            }
        }
        now
    }

    fn server(&mut self) -> ServerMsg {
        let toy = (*["bp:0", "lv:x", "bp:9"].choose(&mut self.r).unwrap()).to_owned();
        let (kind, link) = (*VoreKind::ALL.choose(&mut self.r).unwrap(), if self.r.gen() { LinkKind::Panel } else { LinkKind::Partner });
        let who = format!("w{}", self.r.gen_range(0..4));
        match self.r.gen_range(0..35) {
            34 => ServerMsg::Patterns {
                list: (0..self.r.gen_range(0..4)).map(|id| PatternShape { id, name: "Hill".into(), ms: *[0, 1, 2_000, u32::MAX].choose(&mut self.r).unwrap(), steps: (0..self.r.gen_range(0..300)).map(|_| self.r.gen()).collect() }).collect(),
            },
            29 => ServerMsg::TogetherCode { code: self.r.gen_bool(0.8).then(|| self.r.gen()) },
            31 => ServerMsg::CameTogether { names: (0..self.r.gen_range(0..4)).map(|_| self.person()).collect(), first: self.r.gen() },
            32 | 33 => ServerMsg::Close { from: self.person(), what: self.close() },
            30 => ServerMsg::Together { names: (0..self.r.gen_range(0..60)).map(|_| self.person()).collect() },
            26..=28 => ServerMsg::Kink { name: self.person(), collar: self.r.gen(), act: self.kink_act() },
            0 => ServerMsg::Config { blocklist: vec![self.name()], safety_names: vec!["a".into(); self.r.gen_range(0..40)] },
            1..=3 => ServerMsg::Set { name: self.name(), value: self.value() },
            4 => ServerMsg::SetMany { changes: (0..4).map(|_| (self.name(), self.value())).collect() },
            5 if self.r.gen() => ServerMsg::Tuning { tuning: self.tuning() },
            5 => ServerMsg::Suppress { names: vec![self.name()] },
            6 => ServerMsg::Height { meters: self.float() },
            7..=9 => ServerMsg::Shock {
                shocker: "sh1".into(),
                action: *[ShockAction::Shock, ShockAction::Vibrate, ShockAction::Beep].choose(&mut self.r).unwrap(),
                intensity: self.r.gen(),
                duration_ms: self.r.gen(),
            },
            10 => ServerMsg::ShockButton,
            11..=13 => ServerMsg::ToyLevel { toy, function: self.r.gen_range(0..4), level: self.float() },
            14 => ServerMsg::EstimStrength { channel: self.r.gen_range(0..4), strength: self.r.gen() },
            15 => ServerMsg::EstimWave { channel: self.r.gen_range(0..4), wave: vec![EstimStep(self.r.gen(), self.r.gen()); self.r.gen_range(0..300)] },
            16 => ServerMsg::EstimStop { channel: None },
            17 => ServerMsg::VestTouch { spots: (0..self.r.gen_range(0..60)).map(|_| self.r.gen()).collect(), level: self.r.gen() },
            18 => ServerMsg::LockTime { lock: LockFound::wire_id(&lock()), seconds: *[0, 1, 60, -60, i32::MAX, i32::MIN].choose(&mut self.r).unwrap() },
            19 => {
                let act = match self.r.gen_range(0..4) {
                    0 => PlayAct::Pat,
                    1 => PlayAct::Count { n: self.r.gen() },
                    2 => PlayAct::Day { day: self.r.gen() },
                    _ => PlayAct::Vote { name: "Kit".into() },
                };
                ServerMsg::WombPlay { who, name: self.person(), act }
            }
            24 if self.r.gen() => ServerMsg::Changed { what: self.name() },
            20 => ServerMsg::VoreAsk { who, name: self.person(), kind },
            21 => ServerMsg::VoreStruggle { who, name: self.person() },
            22 => ServerMsg::Cycle { start: self.r.gen(), length: *[0, -1, 1, 86_400, i64::MAX].choose(&mut self.r).unwrap(), fertile: self.r.gen() },
            23 => ServerMsg::LinkCode { kind: link, code: self.r.gen() },
            24 => ServerMsg::LinkAsk { id: self.r.gen_range(0..5), kind: link, name: self.person(), friend: self.r.gen() },
            _ => ServerMsg::LinkDone { kind: link, yes: self.r.gen(), name: self.person(), panel: Some("p".into()), pass: Some("x".into()) },
        }
    }

    fn event(&mut self) -> Event {
        match self.r.gen_range(0..16) {
            12 => {
                let way = if self.r.gen() { Way::Bigger } else { Way::Smaller };
                Event::Speech(SpeechEvent::Size { way, mine: self.r.gen(), loud: self.r.gen() })
            }
            13 => {
                let what = *[MicUse::Height, MicUse::Cum, MicUse::Teach].choose(&mut self.r).unwrap();
                Event::Speech(SpeechEvent::Mic(what, self.r.gen()))
            }
            14 => {
                let state = [State::Listening, State::Off, State::Failed("x".into())].choose(&mut self.r).unwrap().clone();
                Event::Speech(SpeechEvent::TeachState(self.e.teach_id() - self.r.gen_range(0..2).min(self.e.teach_id()), state))
            }
            15 => {
                let text = *["", "the", "beggar", "sir men", "bigger", "i'm cumming", "word", "zz ♡ \u{202e}", "a b c d e f g h i j k"].choose(&mut self.r).unwrap();
                Event::Speech(SpeechEvent::Taught(self.e.teach_id(), text.into()))
            }
            0 => Event::HeartRate(self.r.gen::<bool>().then(|| self.r.gen())),
            1 => Event::Sleep(*[None, Some(true), Some(false)].choose(&mut self.r).unwrap()),
            2 => Event::Toys {
                source: ToySource::Intiface,
                toys: (0..self.r.gen_range(0..2)).map(|i| Toy { id: format!("bp:{i}"), name: "Toy".into(), functions: vec!["Vibrate".into(); 2] }).collect(),
            },
            3 => Event::Toys { source: ToySource::Lovense, toys: vec![Toy { id: "lv:x".into(), name: "Lush".into(), functions: vec!["Vibrate".into()] }] },
            4 => Event::ShockersFound(vec![("sh1".into(), "Collar".into())]),
            10 if self.r.gen() => Event::Apps(crate::integrations::apps::OtherApps { shock_button: self.r.gen_bool(0.8), streaming: self.r.gen(), pregnancy: self.r.gen_bool(0.4), oscleash: self.r.gen_bool(0.2) }),
            5 => Event::Estim(self.r.gen::<bool>().then(|| EstimLive { battery: Some(self.r.gen()), ..Default::default() })),
            6 => Event::Vest(*[VestLink::Ready, VestLink::Ready, VestLink::NoApp].choose(&mut self.r).unwrap()),
            7 => Event::Locks { service: LockService::Chaster, locks: vec![lock()] },
            8 => Event::LockRefused { service: LockService::Chaster, seconds: self.r.gen() },
            9 => Event::Speech(SpeechEvent::Caption { text: "Mama mia ♡ ".repeat(self.r.gen_range(0..40)), end: self.r.gen() }),
            10 => Event::Speech(SpeechEvent::Heard { kind: *[Kind::Count, Kind::Close].choose(&mut self.r).unwrap(), phrase: "i'm cumming".into(), mic: self.r.gen() }),
            11 if self.r.gen() => Event::Speech(SpeechEvent::Word(self.r.gen_range(0..14))),
            _ => Event::Speech(SpeechEvent::SizeState(State::default())),
        }
    }

    fn tuning(&mut self) -> Tuning {
        Tuning {
            ml: self.float().into(),
            eggs: self.r.gen(),
            balls: self.float().into(),
            keeps: self.float().into(),
            least: self.float().into(),
            inside: self.r.gen(),
            chances: self.r.gen(),
            babies: self.r.gen(),
            water: self.r.gen(),
            boost: self.float().into(),
            boost_times: self.r.gen(),
            heat: self.float().into(),
            heat_rest: self.r.gen(),
            sire: self.r.gen(),
            litter: self.r.gen(),
            species: Default::default(),
        }
    }

    fn with(&mut self) -> WorshipWith {
        *[WorshipWith::Any, WorshipWith::Hands, WorshipWith::Mouth, WorshipWith::Both].choose(&mut self.r).unwrap()
    }

    fn kink_act(&mut self) -> KinkAct {
        let id = self.r.gen_range(0..9);
        match self.r.gen_range(0..25) {
            0 => KinkAct::Inflate { part: *SwellPart::ALL.choose(&mut self.r).unwrap() },
            1 => KinkAct::Milk,
            2 => KinkAct::Command { id },
            3 => KinkAct::Treat,
            4 => KinkAct::Bond { id, mins: self.r.gen() },
            5 => KinkAct::Free { id },
            6 => KinkAct::Reward,
            7 => KinkAct::Punish,
            8 => KinkAct::Answer { say: *[Answer::Yes, Answer::NotYet, Answer::Denied].choose(&mut self.r).unwrap() },
            9 | 10 => KinkAct::Worship { mins: self.r.gen(), with: self.with() },
            12 => KinkAct::Order { with: self.with() },
            13..=16 => KinkAct::Foot { how: *[FootTouch::Rub, FootTouch::Tickle, FootTouch::Kiss].choose(&mut self.r).unwrap() },
            11 => KinkAct::EndWorship,
            17 | 18 => KinkAct::Trance,
            19 => KinkAct::Wake,
            20 | 21 => KinkAct::Slime { on: self.r.gen_bool(0.7) },
            22 | 23 => KinkAct::Bladder { hold: self.r.gen() },
            _ => KinkAct::Left,
        }
    }

    fn kink(&mut self) -> KinkCmd {
        match self.r.gen_range(0..24) {
            0 => KinkCmd::Swell { part: *SwellPart::ALL.choose(&mut self.r).unwrap() },
            1 => KinkCmd::Deflate,
            2 => KinkCmd::Milk,
            3 | 4 => KinkCmd::Heat { on: self.r.gen() },
            5 => KinkCmd::Free { id: None },
            6 => KinkCmd::Use,
            7 => KinkCmd::Wash,
            8 => KinkCmd::Try { punish: self.r.gen() },
            10 | 11 => KinkCmd::Ask,
            12 => KinkCmd::Came,
            13 => KinkCmd::Care { on: self.r.gen_bool(0.3) },
            14 => KinkCmd::EndWorship,
            16 | 17 => KinkCmd::Trance { on: self.r.gen() },
            18 => KinkCmd::Slime { on: self.r.gen() },
            19 | 20 => KinkCmd::Drink,
            21 => KinkCmd::Go,
            22 => KinkCmd::Clean,
            _ => KinkCmd::Reset,
        }
    }

    fn teach(&mut self) -> TeachCmd {
        let what = *[What::Count, What::Close, What::Bigger, What::Smaller, What::Word].choose(&mut self.r).unwrap();
        let target = Target { what, phrase: (*["", "I came", "so close", "word", "nope"].choose(&mut self.r).unwrap()).into() };
        match self.r.gen_range(0..8) {
            0 => TeachCmd::Stop,
            1 => TeachCmd::Forget { learned: Learned { lang: Lang::En, target, said: "beggar".into() } },
            2 => TeachCmd::ForgetAll,
            _ => TeachCmd::Start { target },
        }
    }

    fn vore(&mut self) -> VoreCmd {
        let id = self.r.gen_range(0..8);
        match self.r.gen_range(0..16) {
            0..=3 => VoreCmd::Eat { kind: *VoreKind::ALL.choose(&mut self.r).unwrap(), name: self.person() },
            4 => VoreCmd::Out { id },
            5 => VoreCmd::OutAll,
            6 => VoreCmd::Undo { id },
            7 => VoreCmd::Digest { id },
            8 => VoreCmd::In { name: self.person(), kind: VoreKind::ALL.choose(&mut self.r).copied() },
            9 => match self.r.gen_range(0..3) {
                0 => VoreCmd::Left,
                1 => VoreCmd::Melted,
                _ => VoreCmd::Where { kind: VoreKind::ALL.choose(&mut self.r).copied() },
            },
            10 => VoreCmd::NotIn,
            11 => VoreCmd::Struggle,
            12 => VoreCmd::Squirm,
            13 => VoreCmd::Answer { who: format!("w{}", self.r.gen_range(0..4)), yes: self.r.gen() },
            14 => VoreCmd::Close { who: format!("w{}", self.r.gen_range(0..4)) },
            _ => VoreCmd::Reset,
        }
    }

    fn preg(&mut self) -> PregCmd {
        let week = *[0.0, 1.0, 20.0, 39.9, 40.0, 60.0, -3.0, f64::NAN, 1e300].choose(&mut self.r).unwrap();
        let born = self.r.gen::<bool>().then_some(self.now);
        match self.r.gen_range(0..22) {
            0..=3 => PregCmd::Start { week },
            4 => PregCmd::Pause,
            5 => PregCmd::Stop,
            6 | 7 => PregCmd::Jump { week },
            8 => PregCmd::Length { minutes: *[0, 1, 60, u32::MAX].choose(&mut self.r).unwrap() },
            9 => PregCmd::Labor,
            10 => PregCmd::Birth,
            11 => PregCmd::FindOut,
            12 => PregCmd::Protected,
            13 => PregCmd::Came { yes: self.r.gen(), mine: self.r.gen() },
            14 => PregCmd::Sired,
            15 => PregCmd::Kick,
            16 => PregCmd::Trial,
            17 => PregCmd::Hatch,
            18 => PregCmd::Partner { name: self.person(), born },
            19 => PregCmd::Note { text: "♡".repeat(self.r.gen_range(0..3000)), born },
            20 => PregCmd::Names { names: (0..30).map(|_| self.person()).collect() },
            _ => PregCmd::PersonName { name: self.person(), to: self.person() },
        }
    }

    fn rehearse(&mut self) -> Vec<Action> {
        use super::rehearse::{Act, Foot, Hear, Partner};
        let act = match self.r.gen_range(0..20) {
            0 => Act::Touch,
            1 => Act::Throb,
            2 => Act::Condom,
            3 => Act::Inside { finish: self.r.gen() },
            4 => Act::Taken { hole: String::new(), finish: self.r.gen() },
            5 => Act::Pulse { bpm: self.r.gen() },
            6 => Act::Set { name: self.name(), value: self.float() },
            7 => Act::Told { name: self.name(), value: self.float() },
            8 => Act::Toys { level: self.r.gen() },
            9 => Act::Estim { level: self.r.gen() },
            10 => Act::Cum,
            11 => Act::Say { close: self.r.gen() },
            12 => Act::Hear { say: *[Hear::Finish, Hear::Eat, Hear::Digest, Hear::Out, Hear::Struggle, Hear::Milk, Hear::Treat, Hear::Share].choose(&mut self.r).unwrap() },
            13 => Act::Partner { say: *[Partner::Heat, Partner::Together, Partner::Finish, Partner::Pat].choose(&mut self.r).unwrap() },
            14 => Act::Viewer { act: self.kink_act() },
            15 => Act::Buzz,
            16 => Act::Vest,
            17 | 18 => Act::Feet { foot: *[Foot::Walk, Foot::Stand, Foot::Rub, Foot::Job, Foot::Kneel, Foot::Stomp].choose(&mut self.r).unwrap() },
            _ => Act::Speak,
        };
        let cmd = match self.r.gen_range(0..14) {
            0 | 1 => RehearseCmd::Start,
            2 | 3 => RehearseCmd::Devices { on: self.r.gen_bool(0.7) },
            4 => RehearseCmd::Rest,
            5 => RehearseCmd::End,
            _ => RehearseCmd::Play { act, secs: self.r.gen_range(0..90) },
        };
        self.log.push(format!("rehearse {cmd:?}"));
        self.e.rehearse_command(cmd).0
    }

    fn step(&mut self) {
        let was = self.log.len();
        let mut quiet = false;
        let out = match self.r.gen_range(0..100) {
            0..=5 => self.stream(),
            6..=24 => {
                let (n, v) = (self.name(), self.value());
                self.log.push(format!("param {n} {v:?}"));
                self.e.on_param(&n, v)
            }
            25..=46 => {
                let m = self.server();
                self.log.push(format!("server {m:?}").chars().take(300).collect());
                self.at += Duration::from_millis(self.r.gen_range(0..5000));
                self.e.on_server(m, self.at)
            }
            47..=55 => {
                let ev = self.event();
                if let Event::Toys { source, toys } = &ev {
                    // A toy that went away was stopped by its own task.
                    self.toys.retain(|(id, _), _| ToySource::of(id).is_none_or(|(s, _)| s != *source) || toys.iter().any(|t| t.id == *id));
                }
                self.log.push(format!("event {ev:?}").chars().take(300).collect());
                let said = matches!(ev, Event::Speech(SpeechEvent::Heard { .. } | SpeechEvent::Size { .. } | SpeechEvent::Word(_) | SpeechEvent::Caption { .. }));
                let deaf = said && self.e.teach_view().on.is_some();
                let out = self.e.on_integration(ev, self.at);
                assert!(!deaf || out.is_empty() || out.contains(&Action::Ui(UiEvent::Safeword)), "something happened in a lesson: {out:?}");
                out
            }
            86 => {
                let way = if self.r.gen() { Way::Bigger } else { Way::Smaller };
                self.log.push(format!("size {way:?}"));
                self.e.size_pressed(way)
            }
            87 | 88 => {
                let c = self.teach();
                self.log.push(format!("teach {c:?}"));
                self.e.teach_command(c)
            }
            61 => {
                let c = self.kink();
                self.log.push(format!("kink {c:?}"));
                self.e.kink_command(c)
            }
            56..=60 => {
                let c = self.vore();
                self.log.push(format!("vore {c:?}"));
                self.e.vore_command(c)
            }
            62 => {
                let n = crate::nearby::code(&self.person());
                let s = match self.r.gen_range(0..4) {
                    0 | 1 => Signal::Finish(self.r.gen()),
                    2 => Signal::Inside(n),
                    _ => Signal::Taking(n),
                };
                self.log.push(format!("hears {s:?}"));
                let (mut out, cfg) = (vec![], self.e.integrations().nearby.clone());
                self.e.near_heard(&mut out, &cfg, s);
                out
            }
            64 | 65 if self.r.gen_bool(0.6) => self.rehearse(),
            63..=67 => {
                let c = self.preg();
                self.log.push(format!("preg {c:?}").chars().take(300).collect());
                self.e.preg_command(c)
            }
            68..=71 => {
                let s = self.settings();
                self.e.set_integrations(s)
            }
            72 => {
                let d = self.avatar();
                self.log.push(format!("avatar {:?} with {}", d.id, d.params.len()));
                if self.r.gen_bool(0.2) { self.e.on_avatar_unloaded() } else { self.e.on_avatar(d) }
            }
            73 => {
                self.log.push("other avatar".into());
                self.e.on_avatar_change("avtr_9b0c1d2e-3f40-4a5b-8c6d-7e8f90a1b2c3".into())
            }
            74 => {
                self.log.push("vrchat found".into());
                self.e.set_vrchat(Vrc::Files);
                vec![]
            }
            75 => {
                let on = self.r.gen_bool(0.3);
                self.log.push(format!("safe mode {on}"));
                self.e.set_safe_mode(on)
            }
            76 => {
                let on = self.r.gen_bool(0.3);
                self.log.push(format!("vrchat safe mode {on}"));
                self.e.on_vrchat_safe_mode(on)
            }
            77 => {
                let on = self.r.gen_bool(0.8);
                self.log.push(format!("sharing {on}"));
                self.e.set_sharing(on, StopReason::Wearer)
            }
            78 => {
                self.log.push("connected".into());
                self.e.on_connected()
            }
            79 if self.r.gen_bool(0.4) => {
                self.log.push("disconnected".into());
                self.e.on_disconnected(Link::default())
            }
            80 | 81 => {
                let ev = match self.r.gen_range(0..4) {
                    0 => LogEvent::Left,
                    1 => LogEvent::Me(self.person()),
                    _ => LogEvent::Player { name: self.person(), id: None, here: self.r.gen_bool(0.7) },
                };
                self.log.push(format!("log {ev:?}"));
                self.e.on_people(ev);
                vec![]
            }
            82 | 83 => {
                let c = match self.r.gen_range(0..7) {
                    5 => meet::MeetCmd::Pattern { slot: self.r.gen_bool(0.7).then(|| self.r.gen_range(0..9)) },
                    6 => meet::MeetCmd::PatternStop,
                    0 => meet::MeetCmd::Offer { kind: *[None, Some(LinkKind::Panel), Some(LinkKind::Partner)].choose(&mut self.r).unwrap() },
                    1 => meet::MeetCmd::Near { code: self.r.gen(), yes: self.r.gen() },
                    2 => meet::MeetCmd::Answer { id: self.r.gen_range(0..5), yes: self.r.gen() },
                    3 => meet::MeetCmd::Auto { on: self.r.gen() },
                    _ => meet::MeetCmd::Open { id: self.r.gen_range(0..5) },
                };
                self.log.push(format!("meet {c:?}"));
                self.e.meet_command(c)
            }
            84 => {
                let (n, on) = (self.r.gen_range(0..40), self.r.gen_bool(0.3));
                self.log.push(format!("safety {n} {on}"));
                self.e.set_safety(n, on)
            }
            85 => {
                // The PC slept, or its clock was set.
                let by = *[3_600_000, 86_400_000 * 40, -3_600_000, 60_000, 10_000].choose(&mut self.r).unwrap();
                self.log.push(format!("clock {by}"));
                self.now += by;
                self.at += Duration::from_secs(60);
                vec![]
            }
            _ => {
                quiet = true;
                let ticks = self.r.gen_range(1..80);
                self.log.push(format!("{ticks} ticks"));
                let (mut out, mut crystal) = (Vec::new(), 0);
                for i in 0..ticks {
                    self.now += 50;
                    // Aftercare and a break can begin at any tick, so what is felt is checked at each.
                    let was = self.e.devices_allowed() || !self.e.body_quiet();
                    out.extend(self.e.flush());
                    let some = self.e.sps_tick(self.now).0;
                    self.felt(&some, was);
                    let slow = some.iter().filter(|a| matches!(a, Action::Osc(OscOut::Height(_)))).count();
                    assert!(slow <= 1, "{slow} heights at once");
                    assert!(some.iter().all(|a| !matches!(a, Action::Osc(OscOut::Height(m)) if !(0.1..=100.0).contains(m))), "a height VRChat doesn't take: {some:?}");
                    // Here and not after all ticks: a break can begin at any of them.
                    self.estim(&some);
                    self.button(&some);
                    if let Some(n) = &mut self.button {
                        *n += 1;
                        assert!(*n < 20, "a button of Jackal stays down");
                    }
                    out.extend(some);
                    let (t, n) = (&self.e.together.live, &self.e.integrations().nearby);
                    let may = n.enabled && n.meet && self.e.connected && !self.e.safe_mode && self.e.safety == 0;
                    assert!(t.linked.len() <= 50 && (may || !t.ready) && (t.ready || t.linked.is_empty()), "linked while it can't be");
                    // The crystal is off at the latest a moment after the link is.
                    if self.e.avatar_value(crate::nearby::LINKED).is_some_and(|v| v.as_f32() > 0.5) && t.linked.is_empty() {
                        crystal += 1;
                        assert!(crystal <= 21 || !t.crystal, "the crystal stays without a partner");
                    } else {
                        crystal = 0;
                    }
                    if i % 10 == 0 {
                        let was = self.e.devices_allowed() || !self.e.body_quiet();
                        let some = self.e.preg_tick(self.now);
                        self.felt(&some, was);
                        out.extend(some);
                        // A kick on a toy ends with the first tick after a stop.
                        assert!(!self.e.body_quiet() || self.e.preg.felt == 0.0, "a kick is still felt");
                        out.extend(self.e.on_clock(self.now / 1000));
                    }
                }
                out
            }
        };
        assert!(self.log.len() > was || !quiet);
        if !quiet {
            self.button(&out);
        }
        if !quiet {
            self.felt(&out, false);
            self.estim(&out);
        }
        assert!(self.e.devices_allowed() || !self.e.integ.estim_active, "the box still runs");
        self.check(&out);
    }

    /// Nothing is felt that may not be, before or after it.
    fn felt(&self, out: &[Action], was: bool) {
        let still = self.e.body_quiet();
        for a in out {
            match a {
                Action::Shock { .. } => assert!(was || self.e.devices_allowed() || !still, "a shock while the body is quiet"),
                Action::Vest(VestCmd::Touch { .. } | VestCmd::Headpat | VestCmd::Boop) => assert!(was || self.e.devices_allowed() || !still, "{a:?}"),
                Action::Vest(VestCmd::Belly(1..) | VestCmd::Deep(1..) | VestCmd::Heart(1..)) => assert!(was || !still, "{a:?}"),
                _ => {}
            }
        }
    }

    /// The box is never told more than the wearer allows, or anything while devices rest.
    fn estim(&self, out: &[Action]) {
        for a in out {
            if let Action::Estim(EstimCmd::Strength { channel, strength }) = a {
                let max = self.e.integrations().adult.coyote.max[usize::from(*channel)];
                assert!(*strength <= max && (self.e.devices_allowed() || !self.e.integ.estim_active), "{a:?} of {max}");
            }
        }
    }

    /// Jackal's buttons must come up again, on an avatar that has them.
    fn button(&mut self, out: &[Action]) {
        for a in out {
            if let Action::Osc(OscOut::Param { name, value }) = a {
                if name == "JackalOSCFineTune" {
                    self.button = (value.as_f32() > 0.0).then_some(0);
                }
            }
        }
        if !self.e.size_held() {
            self.button = None;
        }
    }

    fn check(&mut self, out: &[Action]) {
        let safe = self.e.safe_mode;
        let show = &self.e.integrations().streaming;
        if let Some(d) = self.e.show_does() {
            assert!(show.enabled && d.level() <= show.level, "the stream does more than it may: {d:?}");
            assert!(!self.e.on_break(), "it runs in a break: {d:?}");
        }
        assert!(!self.e.caring() || self.e.fading() || self.e.integ.toy_levels.is_empty(), "a toy runs in aftercare");
        if let Some(a) = &self.e.avatar {
            self.e.holds.check(a);
        }
        self.e.balls_check(out);
        self.e.more_check();
        if self.e.touch_moves() {
            // A pulse may end a little after its last sign, and the clock jumps.
            let from = self.touched.filter(|t| (0..8_500).contains(&(self.now - t.1))).map_or(self.now, |t| t.0);
            assert!(self.now - from < 45_000, "toys run without a rest by someone's avatar");
            self.touched = Some((from, self.now));
        }
        if self.e.on_break() || self.e.denied() {
            // The stream's own no stops them with the next tick.
            assert!(self.e.integ.toy_levels.is_empty() || self.e.stops_next(), "a toy runs while it must not: break {}, answer {}, {:?}", self.e.on_break(), self.e.calm_denied(), self.e.integ.toy_levels);
        }
        let sum = &self.e.sps.book.with_now().total;
        assert!(sum.taken.is_finite() && sum.taken >= 0.0 && sum.fullest <= sum.taken + 1.0, "taken {} of {}", sum.fullest, sum.taken);
        let s = self.e.integrations().clone();
        // Viewers go by sharing and the locks. What comes by itself also stops for sleep and VRChat's Safe Mode.
        assert!(!self.e.size_by_others() || !(safe || self.e.panel_lock), "someone else still makes the avatar grow");
        for a in out {
            let what = format!("{a:?}");
            let what = what.split(['{', '[']).next().unwrap_or("").chars().take(40).collect::<String>();
            *self.count.entry(what).or_default() += 1;
            match a {
                Action::Shock { intensity, duration_ms, .. } => {
                    let most = s.adult.openshock.shockers["sh1"].max_intensity.clamp(1, 100);
                    assert!(*intensity <= most && *duration_ms <= 30_000, "{a:?} over {most}");
                }
                Action::PressShockButton => assert!(self.e.devices_allowed()),
                Action::Toy { toy, function, level } => {
                    assert!(level.is_finite() && (0.0..=1.0).contains(level), "{a:?}");
                    assert!((0.0..=*level).contains(&self.e.toy_out(*level)), "easing makes it stronger");
                    self.toys.insert((toy.clone(), *function), *level);
                }
                Action::Haptic(l) | Action::Ogb(l) => assert!(l.is_finite() && (0.0..=1.0).contains(l), "{a:?}"),
                Action::Lock(c) => assert!(self.e.devices_allowed() && c.seconds != 0, "{a:?}"),
                Action::Osc(OscOut::Param { name, value }) => {
                    assert!(!name.is_empty());
                    match value {
                        Value::Float(x) => assert!(x.is_finite(), "{a:?}"),
                        Value::Int(i) => assert!((0..=255).contains(i), "{a:?}"),
                        Value::Bool(_) => {}
                    }
                }
                Action::Osc(OscOut::Height(m)) => assert!(m.is_finite() && *m > 0.0 && *m < 10_000.0, "{a:?}"),
                Action::Osc(OscOut::Input { value, .. }) => {
                    assert!(value.is_finite() && value.abs() <= 1.0, "{a:?}");
                }
                Action::Osc(OscOut::Chatbox(t)) => assert!(t.encode_utf16().count() <= 144 && t.lines().count() <= 9, "{} long: {t:?}", t.encode_utf16().count()),
                Action::Server(m) => {
                    let j = serde_json::to_string(m).unwrap();
                    assert!(j.len() < 200_000, "{} bytes", j.len());
                    let _: BridgeMsg = serde_json::from_str(&j).unwrap_or_else(|e| panic!("the server can't read {j}: {e}"));
                }
                Action::Ui(UiEvent::Vr { title, body, .. }) if self.e.streaming() => {
                    assert!(!body.contains("Zz") && !title.contains("Zz"), "a name on a stream: {body:?}");
                }
                Action::Ui(UiEvent::Notice { level: NoticeLevel::Info, title, body }) if self.e.streaming() => {
                    assert!(!body.contains("Zz") && !title.contains("Zz"), "a name on a stream: {title:?} {body:?}");
                }
                _ => {}
            }
        }
        let live: Vec<_> = self.toys.iter().filter(|(_, l)| **l > 0.0).map(|(k, l)| (k.clone(), *l)).collect();
        for ((toy, f), l) in live {
            if !s.toys_on() && toy.starts_with("bp") || !s.lovense_on() && toy.starts_with("lv") {
                // Their task ends and stops them.
                self.toys.remove(&(toy, f));
                continue;
            }
            let max = f32::from(if toy.starts_with("bp") { s.adult.toys.max_level } else { s.adult.lovense.max_level }.min(100)) / 100.0;
            let kick = self.e.preg.felt;
            assert!(l <= max + 1e-4, "{toy} runs at {l}, over the wearer's {max}");
            assert!(self.e.devices_allowed() || self.e.fading() || kick > 0.0, "{toy} still runs at {l}: safe {safe}, sharing {}, lock {}", self.e.sharing, self.e.panel_lock);
        }
        let st = serde_json::to_string(&self.e.status()).unwrap();
        assert!(st.len() < 400_000, "the status is {} bytes", st.len());
        serde_json::to_string(&self.e.preg_book()).unwrap();
        serde_json::to_string(&self.e.vore_book()).unwrap();
        serde_json::to_string(&self.e.bodies(1_790_000_000_000)).unwrap();
        serde_json::to_string(&self.e.sps_view(self.now)).unwrap();
    }
}

fn lock() -> LockFound {
    LockFound { service: LockService::Chaster, id: "l1".into(), title: String::new(), ready: false, emergency: false, ends_at: Some(1_790_000_000), frozen: false, test: false }
}

#[test]
fn random_input_never_breaks_the_rules() {
    let env = |k: &str| std::env::var(k).ok().and_then(|v| v.parse::<u64>().ok());
    let (rounds, first) = (env("NYAMOTE_FUZZ").unwrap_or(4), env("NYAMOTE_FUZZ_SEED").unwrap_or(1));
    let mut seen = BTreeMap::<String, (u64, String)>::new();
    let mut count = BTreeMap::<String, u32>::new();
    for seed in first..first + rounds {
        let mut f = Fuzz::new(seed);
        for n in 0..1500 {
            if let Err(e) = catch_unwind(AssertUnwindSafe(|| if n % 100 == 99 { f.whole() } else { f.step() })) {
                let what = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| (*s).to_owned())).unwrap_or_default();
                let key: String = what.chars().filter(|c| !c.is_ascii_digit()).take(60).collect();
                let last = f.log[f.log.len().saturating_sub(8)..].join("\n    ");
                seen.entry(key).or_insert((seed, format!("seed {seed}, step {n}: {what}\n    {last}")));
                break;
            }
        }
        for (k, n) in f.count {
            *count.entry(k).or_default() += n;
        }
    }
    println!("{count:#?}");
    for must in ["Shock ", "Toy ", "Estim(Strength ", "Vest(Touch ", "Haptic(", "PressShockButton", "Osc(Chatbox(", "Lock(LockCmd ", "SaveVore(", "SavePregnancy(", "Osc(Height(", "Teach(", "SaveVoice("] {
        assert!(rounds < 15 || !seen.is_empty() || count.keys().any(|k| k.starts_with(must)), "never reached: {must}");
    }
    assert!(seen.is_empty(), "{}", seen.values().map(|s| s.1.as_str()).collect::<Vec<_>>().join("\n\n"));
}
