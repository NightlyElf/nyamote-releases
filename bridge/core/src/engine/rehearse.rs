//! A rehearsal: the wearer sees what everything does without anyone else, with input that is made up. It goes the same
//! way as the real thing. Afterwards all is as before: nothing that happened is kept or told to the server. Locks never
//! hear of it, and devices only move when the wearer switches that on, under their own maximums as always.

use std::mem::discriminant;
use std::time::Instant;

use nyamote_protocol::bridge::{BridgeMsg, EstimStep, ShockAction, VoreKind};
use nyamote_protocol::close::{Close, Given};
use nyamote_protocol::kink::{HeatKind, KinkAct};
use nyamote_protocol::rules::{is_reserved, safety_index, BREAK, PANEL_LOCK};
use nyamote_protocol::species::Species;
use nyamote_protocol::Value;
use serde::{Deserialize, Serialize};

use super::hold::Who;
use super::kink::more::Try;
use super::musk::Spot;
use super::{Action, Books, Engine};
use crate::depth::{Zone, ZoneKind};
use crate::integrations::coyote::{EstimCmd, CHANNELS};
use crate::integrations::vest::VestCmd;
use crate::integrations::{Event, IntegrationSettings};
use crate::nearby::Signal;
use crate::speech::size::Way;
use crate::speech::{Kind as Said, SpeechEvent};
use crate::stream::{Kind, PastBook, Platform, StreamEvent};

/// It ends by itself this long after the wearer last did something with it.
const FORGOTTEN: i64 = 30 * 60_000;
/// The longest one thing goes on, and a device.
const MOST: u16 = 600;
const MOST_DEVICE: u16 = 30;
/// Someone finishing: thrusts, then still, then out.
const THRUSTS: i64 = 12_000;
const STILL: i64 = 4_000;
const OUT: i64 = 3_000;
/// What a shocker does. It never shocks.
const BUZZ: (u8, u16) = (20, 1000);
const WHO: &str = "Test";

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum RehearseCmd {
    Start,
    /// Toys, shockers, the vest and e-stim may move.
    Devices { on: bool },
    /// `secs` counts for what goes on for a while.
    Play { act: Act, #[serde(default)] secs: u16 },
    /// End what goes on.
    Rest,
    End,
}

/// One thing to try. The first ones go on for a while, the others happen once.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "what", rename_all = "snake_case")]
pub enum Act {
    /// Someone touches the wearer's cock.
    Touch,
    /// They are close.
    Throb,
    /// Put a condom on and come in it.
    Condom,
    /// The wearer is in someone. `finish`: and finishes.
    Inside { #[serde(default)] finish: bool },
    /// Someone is in the wearer, in this hole or the first that counts.
    Taken { #[serde(default)] hole: String, #[serde(default)] finish: bool },
    Pulse { bpm: u16 },
    /// A parameter goes to VRChat.
    Set { name: String, value: f32 },
    /// As if VRChat said so.
    Told { name: String, value: f32 },
    /// All of them, in percent of the wearer's maximum.
    Toys { level: u8 },
    Estim { level: u8 },
    /// The cum effect.
    Cum,
    /// The balls empty, and are full again soon.
    Ropes,
    /// Musk at one spot, as after a usual load.
    Musk { spot: Spot },
    /// The wearer says that they finish, or that they are close.
    Say { #[serde(default)] close: bool },
    /// One of their trigger words, by its place.
    Word { n: usize },
    Grow { smaller: bool },
    /// What feet do, also on an avatar without the sensors.
    Feet { foot: Foot },
    /// A slap, a mouth, wax or a load, as the avatar would feel it.
    Kinky { felt: Try },
    /// What someone's avatar says.
    Hear { say: Hear },
    /// The wearer's own avatar says something harmless.
    Speak,
    /// What a linked partner's bridge says.
    Partner { say: Partner },
    /// Someone with the collar does this on a panel.
    Viewer { act: KinkAct },
    /// Someone on a panel wants to be eaten.
    VoreAsk { kind: VoreKind },
    Stream { kind: Kind, #[serde(default)] amount: u32, #[serde(default)] text: String },
    /// Every shocker vibrates.
    Buzz,
    Vest,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Foot {
    /// A giant walks by.
    Walk,
    /// And stands on the wearer.
    Stand,
    Rub,
    Job,
    /// The wearer is at someone's feet, or stands on them.
    Kneel,
    Stomp,
    /// Quick touches on a sole.
    Tickle,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Hear {
    Finish,
    Eat,
    Digest,
    Out,
    Struggle,
    Milk,
    Treat,
    Share,
    Partner,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Partner {
    Heat,
    Together,
    Finish,
    Pat,
}

/// For the window: what goes on, and until when in Unix ms.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RehearseLive {
    pub devices: bool,
    pub acts: Vec<(&'static str, i64)>,
}

/// What comes back when it ends.
#[derive(Debug)]
enum Was {
    Nothing,
    Bpm(Option<u16>),
    Said(Value),
    Linked(Vec<String>),
    /// Whether the condom was put on for this, and how full it was.
    Condom { put_on: bool, full: Option<Value> },
}

#[derive(Debug)]
struct Run {
    act: Act,
    from: i64,
    until: i64,
    avatar: String,
    was: Was,
}

/// How it was before.
struct Before {
    books: Books,
    streams: PastBook,
    settings: IntegrationSettings,
    /// Headpats, boops and thrusts.
    tally: [[u32; 3]; 2],
    more: super::kink::more::MoreKept,
}

#[derive(Default)]
pub(super) struct Rehearse {
    before: Option<Box<Before>>,
    devices: bool,
    runs: Vec<Run>,
    now: i64,
    used_at: i64,
}

impl Act {
    fn name(&self) -> &'static str {
        match self {
            Act::Touch => "touch",
            Act::Throb => "throb",
            Act::Condom => "condom",
            Act::Inside { .. } => "inside",
            Act::Taken { .. } => "taken",
            Act::Pulse { .. } => "pulse",
            Act::Set { .. } => "set",
            Act::Told { .. } => "told",
            Act::Toys { .. } => "toys",
            Act::Estim { .. } => "estim",
            Act::Partner { .. } => "partner",
            Act::Feet { .. } => "feet",
            _ => "once",
        }
    }

    fn device(&self) -> bool {
        matches!(self, Act::Toys { .. } | Act::Estim { .. })
    }

    /// The same thing again takes the place of the one before.
    fn same(&self, other: &Act) -> bool {
        match (self, other) {
            (Act::Set { name: a, .. }, Act::Set { name: b, .. }) | (Act::Told { name: a, .. }, Act::Told { name: b, .. }) => a == b,
            _ => discriminant(self) == discriminant(other),
        }
    }
}

/// The parts of a cock count as wanted for as long as it goes on.
fn with_parts(mut s: IntegrationSettings) -> IntegrationSettings {
    s.adult.musk.enabled = true;
    let sps = &mut s.adult.sps;
    sps.enabled = true;
    (sps.effect.on, sps.effect.auto) = (true, true);
    (sps.reacts.hard, sps.reacts.throb, sps.reacts.condom, sps.reacts.empty) = (true, true, true, true);
    s
}

/// How deep someone is this long after they began.
fn depth_at(ms: i64, finish: bool) -> f32 {
    match ms {
        ms if finish && ms >= THRUSTS + STILL => 0.0,
        ms if finish && ms >= THRUSTS => 1.0,
        ms => 0.6 - 0.4 * (ms as f32 / 1000.0 * std::f32::consts::TAU).cos(),
    }
}

impl Engine {
    pub fn rehearsing(&self) -> bool {
        self.rehearse.before.is_some()
    }

    pub(super) fn rehearse_live(&self) -> Option<RehearseLive> {
        let r = &self.rehearse;
        self.rehearsing().then(|| RehearseLive { devices: r.devices, acts: r.runs.iter().map(|r| (r.act.name(), r.until)).collect() })
    }

    /// What is only tried out never shocks.
    pub(super) fn rehearse_shock(&self, action: ShockAction) -> ShockAction {
        if self.rehearsing() && action == ShockAction::Shock { ShockAction::Vibrate } else { action }
    }

    /// Whether this may go out now. What stops something always may.
    pub fn rehearse_lets(&self, a: &Action) -> bool {
        use BridgeMsg as B;
        let devices = self.rehearse.devices;
        if !self.rehearsing() {
            return true;
        }
        match a {
            Action::Lock(_) | Action::SaveLocks(_) => false,
            Action::SavePregnancy(_) | Action::SaveSps(_) | Action::SaveVore(_) | Action::SaveKink(_) | Action::SaveClose(_) | Action::SaveBodies(_) | Action::SaveStreams(_) => false,
            Action::Server(m) => !matches!(
                m,
                B::HeartRate { .. } | B::Pregnancy { .. } | B::Counted { .. } | B::SpsStats { .. } | B::Vore { .. } | B::VoreAnswer { .. } | B::Kinks { .. } | B::LinkHeard { .. } | B::PatternHeard { .. }
                    | B::CarryOffer { .. } | B::CarryHeard { .. } | B::CarryState { .. } | B::CarrySeen { .. } | B::CarryHello { .. } | B::CarryOff | B::Close { .. }
            ),
            // The Shock Button can't only vibrate.
            Action::Shock { action, .. } => devices && *action != ShockAction::Shock,
            Action::PressShockButton => false,
            Action::Toy { level, .. } | Action::Haptic(level) | Action::Ogb(level) => devices || *level <= 0.0,
            Action::Estim(c) => devices || match c {
                EstimCmd::Strength { strength, .. } => *strength == 0,
                EstimCmd::Wave { wave, .. } => wave.is_empty(),
                EstimCmd::Stop(_) | EstimCmd::Limits(_) => true,
            },
            Action::Vest(c) => devices || matches!(c, VestCmd::Max(_) | VestCmd::Heart(0) | VestCmd::Belly(0) | VestCmd::Deep(0) | VestCmd::Quiet),
            _ => true,
        }
    }

    /// The avatars around hear nothing of what is made up. What the server gave for meeting someone is real.
    pub(super) fn rehearse_mutes(&self, s: Signal) -> bool {
        self.rehearsing() && !matches!(s, Signal::Together(_) | Signal::Share(_) | Signal::Partner(_) | Signal::AutoShare(_) | Signal::AutoPartner(_))
    }

    /// The wearer's settings while it goes on: kept for afterwards.
    pub(super) fn rehearse_settings(&mut self, s: IntegrationSettings) -> IntegrationSettings {
        match &mut self.rehearse.before {
            Some(b) => {
                b.settings = s.clone();
                with_parts(s)
            }
            None => s,
        }
    }

    /// `Err` says why nothing happens. The actions have to be done either way, and those of `End` as they are.
    pub fn rehearse_command(&mut self, cmd: RehearseCmd) -> (Vec<Action>, Result<(), &'static str>) {
        let mut out = Vec::new();
        self.rehearse.used_at = self.rehearse.now;
        let went = match cmd {
            RehearseCmd::Start => {
                if !self.rehearsing() {
                    out.extend(self.stop_toys());
                    let settings = self.integ.settings.clone();
                    let books = Books {
                        sps: self.sps.book.clone(),
                        vore: self.vore.book.clone(),
                        pregnancy: self.preg.book.clone(),
                        kinks: self.kink.book.clone(),
                        close: self.close.book.clone(),
                        bodies: self.keep.book.clone(),
                    };
                    self.rehearse.before = Some(Box::new(Before { books, streams: self.show.book.clone(), settings: settings.clone(), tally: self.tally(), more: self.more_keep() }));
                    self.rehearse.devices = false;
                    out.extend(self.set_integrations(settings));
                }
                Ok(())
            }
            RehearseCmd::End => {
                out = self.rehearse_end();
                Ok(())
            }
            _ if !self.rehearsing() => Err("Start the test first."),
            RehearseCmd::Devices { on } => {
                if !on {
                    self.rest(&mut out, |r| r.act.device());
                    out.extend(self.stop_toys());
                }
                self.rehearse.devices = on;
                Ok(())
            }
            RehearseCmd::Rest => {
                self.rest(&mut out, |_| true);
                Ok(())
            }
            RehearseCmd::Play { act, secs } => self.rehearse_play(&mut out, act, secs),
        };
        (out, went)
    }

    /// All as it was.
    pub fn rehearse_end(&mut self) -> Vec<Action> {
        if !self.rehearsing() {
            return Vec::new();
        }
        let mut out = Vec::new();
        self.rest(&mut out, |_| true);
        out.extend(self.stop_toys());
        self.cum_end(&mut out);
        self.react_end(&mut out);
        self.arousal_end(&mut out);
        self.musk_end(&mut out);
        self.react_rest();
        out.retain(|a| self.rehearse_lets(a));
        let Some(b) = self.rehearse.before.take() else { return out };
        self.rehearse.devices = false;
        self.take_books(b.books);
        self.feet_end();
        self.set_past_streams(b.streams);
        self.set_tally(b.tally);
        self.more_back(b.more);
        // The vest was told nothing, so it hears all of it again.
        self.felt = Default::default();
        out.extend(self.set_integrations(b.settings));
        if self.connected {
            self.sps_unsent();
            self.vore_unsent();
            self.kink_unsent();
            let i = &self.status.integrations;
            out.push(Action::Server(BridgeMsg::HeartRate { bpm: i.heart_rate }));
            out.push(Action::Server(BridgeMsg::Pregnancy { status: i.pregnancy.clone() }));
        }
        out
    }

    /// Called every ~50 ms, first of all.
    pub(super) fn rehearse_tick(&mut self, out: &mut Vec<Action>, now: i64) {
        self.rehearse.now = now;
        if !self.rehearsing() {
            return;
        }
        if self.body_still() {
            self.rest(out, |_| true);
        }
        self.rest(out, |r| !(r.from..r.until).contains(&now));
    }

    /// Nobody did anything with it for long.
    pub fn rehearse_forgotten(&self) -> bool {
        self.rehearsing() && !(0..FORGOTTEN).contains(&(self.rehearse.now - self.rehearse.used_at))
    }

    pub(super) fn rehearse_touch(&self) -> bool {
        self.rehearse.runs.iter().any(|r| r.act == Act::Touch)
    }

    pub(super) fn rehearse_throb(&self) -> bool {
        self.rehearse.runs.iter().any(|r| r.act == Act::Throb)
    }

    /// A foot that isn't there: what goes on, and for how long already.
    pub(super) fn rehearse_foot(&self) -> Option<(Foot, i64)> {
        self.rehearse.runs.iter().find_map(|r| if let Act::Feet { foot } = r.act { Some((foot, self.rehearse.now - r.from)) } else { None })
    }

    /// Someone who isn't there, on top of what the contacts say.
    pub(super) fn rehearse_depths(&self, zones: &[Zone], depths: &mut [[f32; 2]], now: i64) {
        for r in &self.rehearse.runs {
            let (at, finish) = match &r.act {
                Act::Inside { finish } => (self.own_plug(zones), *finish),
                Act::Taken { hole, finish } => (self.hole_for(zones, hole), *finish),
                _ => continue,
            };
            if let Some(d) = at.and_then(|i| depths.get_mut(i)) {
                d[1] = d[1].max(depth_at(now - r.from, finish));
            }
        }
    }

    fn own_plug(&self, zones: &[Zone]) -> Option<usize> {
        let mine = self.my_cocks();
        zones.iter().position(|z| z.kind == ZoneKind::Plug && mine.contains(&z.name))
    }

    fn hole_for(&self, zones: &[Zone], hole: &str) -> Option<usize> {
        let socket = |z: &&Zone| z.kind == ZoneKind::Socket;
        let at = |z: &Zone| zones.iter().position(|o| std::ptr::eq(o, z));
        if !hole.is_empty() {
            return zones.iter().filter(socket).find(|z| z.name == hole).and_then(at);
        }
        zones.iter().filter(socket).find(|z| self.counts(z)).or_else(|| zones.iter().find(socket)).and_then(at)
    }

    fn rehearse_play(&mut self, out: &mut Vec<Action>, act: Act, secs: u16) -> Result<(), &'static str> {
        if self.body_still() {
            return Err("Not in Safety mode, with a lock on, or asleep.");
        }
        let now = self.rehearse.now;
        self.rest(out, |r| r.act.same(&act));
        let avatar = self.avatar.as_ref().map(|a| a.id.clone()).ok_or("No avatar yet.");
        let mut most = MOST;
        let was = match &act {
            Act::Touch => {
                if self.react.parts.erect.is_none() && !self.hard_by_arousal() {
                    return Err("Nothing on this avatar gets hard.");
                }
                self.react_rest();
                Was::Nothing
            }
            Act::Throb => {
                if self.react.parts.throb.is_none() && self.react.parts.throb_speed.is_none() {
                    return Err("Nothing on this avatar throbs.");
                }
                Was::Nothing
            }
            Act::Condom => self.condom_on(out)?,
            Act::Inside { .. } => {
                self.own_plug(&self.sps.zones).ok_or("No plug on this avatar.")?;
                Was::Nothing
            }
            Act::Taken { hole, .. } => {
                self.hole_for(&self.sps.zones, hole).ok_or("No such hole on this avatar.")?;
                Was::Nothing
            }
            Act::Pulse { bpm } => {
                if !self.integ.settings.heart_rate.enabled {
                    return Err("Turn on Heart rate first.");
                }
                let was = self.status.integrations.heart_rate;
                out.extend(self.on_integration(Event::HeartRate(Some((*bpm).clamp(30, 220))), Instant::now()));
                Was::Bpm(was)
            }
            Act::Set { name, value } => {
                if is_reserved(name) || !value.is_finite() {
                    return Err("This one stays as it is.");
                }
                let a = self.avatar.as_mut().ok_or("No avatar yet.")?;
                if !a.params.get(name).is_some_and(|p| p.access.writable()) || !a.values.contains_key(name) {
                    return Err("Not on this avatar.");
                }
                self.holds.set(Who::Rehearsal, a, out, name, |_| *value, now);
                Was::Nothing
            }
            Act::Told { name, value } => {
                if safety_index(name).is_some() || name == PANEL_LOCK || name == BREAK || !value.is_finite() {
                    return Err("This one stays as it is.");
                }
                let Some(a) = &self.avatar else { return Err("No avatar yet.") };
                let (Some(p), Some(was)) = (a.params.get(name), a.values.get(name).copied()) else { return Err("Not on this avatar.") };
                let value = Value::Float(*value).coerce(p.kind).sanitized();
                out.extend(self.on_param(name, value));
                Was::Said(was)
            }
            Act::Feet { foot } => {
                let k = &self.integ.settings.adult.kink;
                let (on, why) = match foot {
                    Foot::Walk => (k.steps.on, "Turn on Footsteps under Kinks first."),
                    Foot::Stand | Foot::Stomp => (k.steps.on && k.steps.stomps, "Turn on Stomps under Kinks first."),
                    Foot::Rub | Foot::Job => (k.feet.on, "Turn on Foot play under Kinks first."),
                    Foot::Tickle => (k.feet.on && k.feet.tickle, "Turn on Tickling under Kinks first."),
                    Foot::Kneel => (k.worship.on, "Turn on Foot worship under Kinks first."),
                };
                if !k.enabled || !on {
                    return Err(why);
                }
                Was::Nothing
            }
            Act::Toys { level } => {
                self.may_move()?;
                let toys = self.status.integrations.toys.clone();
                if toys.is_empty() {
                    return Err("No toy is connected.");
                }
                for t in toys {
                    out.extend(self.on_toy_level(t.id, 0, f32::from((*level).min(100)) / 100.0));
                }
                most = MOST_DEVICE;
                Was::Nothing
            }
            Act::Estim { level } => {
                self.may_move()?;
                let caps: Vec<_> = (0..CHANNELS as u8).filter_map(|c| Some((c, self.estim_cap(c)?))).collect();
                if caps.is_empty() {
                    return Err("No e-stim box is connected.");
                }
                for (c, cap) in caps {
                    out.extend(self.on_estim_strength(c, (u16::from(cap) * u16::from((*level).min(100)) / 100) as u8));
                    out.extend(self.on_estim_wave(c, vec![EstimStep(100, 50); 4]));
                }
                most = MOST_DEVICE;
                Was::Nothing
            }
            Act::Partner { say } => {
                let n = &self.integ.settings.nearby;
                if !(n.enabled && n.meet) {
                    return Err("Turn on Meeting in game first.");
                }
                let was = self.together.live.linked.clone();
                if !was.iter().any(|w| w == WHO) {
                    self.on_together(&was.iter().cloned().chain([WHO.to_owned()]).collect::<Vec<_>>());
                }
                self.partner_says(out, *say)?;
                Was::Linked(was)
            }
            once => return self.rehearse_once(out, once),
        };
        let avatar = avatar?;
        let long = match act {
            Act::Inside { finish: true } | Act::Taken { finish: true, .. } => THRUSTS + STILL + OUT,
            _ => i64::from(secs.clamp(1, most)) * 1000,
        };
        self.rehearse.runs.push(Run { act, from: now, until: now + long, avatar, was });
        Ok(())
    }

    fn may_move(&self) -> Result<(), &'static str> {
        if !self.rehearse.devices {
            Err("Allow devices first.")
        } else if !self.devices_allowed() {
            Err("Start sharing first.")
        } else {
            Ok(())
        }
    }

    fn rehearse_once(&mut self, out: &mut Vec<Action>, act: &Act) -> Result<(), &'static str> {
        let inst = Instant::now();
        match act {
            Act::Cum => {
                if self.cum.shown().is_none() && self.cum_inside().is_none() && !(self.cum_by_arousal() && self.arousal_level().is_some()) {
                    return Err("No cum effect on this avatar.");
                }
                if !self.cum_start(out, false, false, None) {
                    return Err("It started a moment ago.");
                }
            }
            Act::Ropes => {
                match self.balls_own() {
                    None => return Err("No slider for the balls on this avatar."),
                    Some(0) => return Err("Make them bigger in your avatar's menu first."),
                    _ => {}
                }
                self.balls_forget();
                self.sps.book.drained = Default::default();
                self.balls_came(1.0);
            }
            Act::Musk { spot } => {
                if !self.musk_try(*spot) {
                    return Err("No musk there on this avatar.");
                }
            }
            Act::Kinky { felt } => {
                if !self.more_try(*felt) {
                    return Err("Turn it on under Kinks first.");
                }
            }
            Act::Say { close } => {
                if !self.voice_on() {
                    return Err("Turn on Speech first.");
                }
                let ev = SpeechEvent::Heard { kind: if *close { Said::Close } else { Said::Count }, phrase: WHO.into(), mic: true };
                out.extend(self.on_integration(Event::Speech(ev), inst));
            }
            Act::Word { n } => out.extend(self.on_integration(Event::Speech(SpeechEvent::Word(*n)), inst)),
            Act::Grow { smaller } => {
                if !self.integ.settings.height.enabled {
                    return Err("Turn on Height first.");
                }
                out.extend(self.size_pressed(if *smaller { Way::Smaller } else { Way::Bigger }));
            }
            Act::Hear { say } => {
                let cfg = self.integ.settings.nearby.clone();
                if !cfg.enabled {
                    return Err("Turn on Avatar Comms first.");
                }
                let ml = self.tune().ml.clamp(1.0, 60_000.0) as u16;
                let s = match say {
                    Hear::Finish => Signal::Finish(ml),
                    Hear::Eat => Signal::Eat { kind: VoreKind::Oral, digests: true },
                    Hear::Digest => Signal::Digest(50),
                    Hear::Out => Signal::Out,
                    Hear::Struggle => Signal::Struggle,
                    Hear::Milk => Signal::Milk,
                    Hear::Treat => Signal::Treat,
                    Hear::Share => Signal::Share(1),
                    Hear::Partner => Signal::Partner(1),
                };
                if self.near_heard(out, &cfg, s) {
                    self.vore_save(out);
                }
            }
            Act::Speak => {
                if !self.nearby.live.ready {
                    return Err("This avatar can't talk to others.");
                }
                self.near_try();
            }
            Act::Viewer { act } => {
                if !self.devices_allowed() {
                    return Err("Start sharing first.");
                }
                if !self.kink_status().is_some_and(|s| s.allows(*act, true)) {
                    return Err("That is off under Kinks.");
                }
                out.extend(self.on_kink(WHO, true, *act, inst));
            }
            Act::VoreAsk { kind } => {
                let v = &self.integ.settings.adult.vore;
                if !v.enabled || !v.viewers_ask {
                    return Err("That is off under Vore.");
                }
                out.extend(self.on_vore_ask(WHO.into(), WHO, *kind));
            }
            Act::Stream { kind, amount, text } => {
                if !self.show.live.running {
                    return Err("Start the stream first.");
                }
                let currency = if *kind == Kind::Tip { self.integ.settings.streaming.currency.clone() } else { String::new() };
                let text = text.chars().take(200).collect();
                self.on_stream_event(StreamEvent { id: String::new(), platform: Platform::Tips, relayed: true, kind: *kind, amount: *amount, currency, text, who: WHO.into(), uid: String::new(), sub: false, at: None }, out);
                self.set_streaming();
            }
            Act::Buzz => {
                self.may_move()?;
                let all = self.listed_shockers();
                if all.is_empty() {
                    return Err("No shocker is set up.");
                }
                for s in all {
                    out.extend(self.on_shock(s.id, ShockAction::Vibrate, BUZZ.0, BUZZ.1, inst));
                }
            }
            Act::Vest => {
                self.may_move()?;
                let felt = self.vest_test();
                if felt.is_empty() {
                    return Err("No vest is connected.");
                }
                out.extend(felt);
            }
            _ => {}
        }
        Ok(())
    }

    fn partner_says(&mut self, out: &mut Vec<Action>, say: Partner) -> Result<(), &'static str> {
        let what = match say {
            Partner::Heat => Close::Mood { heat: Some(HeatKind::Heat), pats: true },
            Partner::Together => {
                self.close_together(out, &[WHO.into()], true);
                return Ok(());
            }
            Partner::Finish => {
                let since = self.near_age(false).ok_or("Nobody is in you. Press Someone in me first.")?;
                Close::Gave { shots: vec![Given { ml: self.tune().ml.clamp(1.0, 60_000.0) as u16, eggs: 0 }], species: Species::default(), since }
            }
            Partner::Pat => Close::Pat,
        };
        self.on_close(out, WHO, what);
        Ok(())
    }

    fn condom_on(&mut self, out: &mut Vec<Action>) -> Result<Was, &'static str> {
        let p = &self.react.parts;
        let Some((fill, _)) = p.fill.clone() else { return Err("No condom on this avatar.") };
        let worn = p.worn.clone();
        let off = worn.as_ref().is_some_and(|w| !self.avatar_value(w).is_some_and(|v| v.as_f32() > 0.5));
        let full = self.avatar_value(&fill);
        if let Some(w) = worn.filter(|_| off) {
            self.own_set(out, &w, Value::Bool(true));
        }
        let all = self.tune().ml * f64::from(self.integ.settings.adult.sps.reacts.loads);
        self.react_came(all);
        Ok(Was::Condom { put_on: off, full })
    }

    /// These end, and what they changed goes back.
    fn rest(&mut self, out: &mut Vec<Action>, which: impl Fn(&Run) -> bool) {
        let (over, on): (Vec<_>, Vec<_>) = std::mem::take(&mut self.rehearse.runs).into_iter().partition(|r| which(r));
        self.rehearse.runs = on;
        for r in over {
            let here = self.avatar.as_ref().is_some_and(|a| a.id == r.avatar);
            match (r.act, r.was) {
                (Act::Touch, _) if here => self.react_rest(),
                (Act::Throb, _) => self.react.close = 0.0,
                (_, Was::Condom { put_on, full }) if here => self.condom_off(out, put_on, full),
                (Act::Pulse { bpm }, Was::Bpm(was)) => {
                    // A real monitor may have said something since.
                    if self.status.integrations.heart_rate == Some(bpm.clamp(30, 220)) {
                        out.extend(self.on_integration(Event::HeartRate(was), Instant::now()));
                    }
                }
                (Act::Set { name, .. }, _) if here => {
                    if let Some(a) = self.avatar.as_mut() {
                        let back = self.holds.back(Who::Rehearsal, a, out, |n| n == name);
                        self.tell_server(back);
                    }
                }
                (Act::Told { name, value }, Was::Said(was)) if here => {
                    let said = Value::Float(value).coerce(was.kind()).sanitized();
                    if self.avatar_value(&name) == Some(said) {
                        out.extend(self.on_param(&name, was));
                    }
                }
                (Act::Toys { .. }, _) => {
                    let on: Vec<_> = self.integ.toy_levels.keys().cloned().collect();
                    for (toy, function) in on {
                        self.integ.toy_levels.remove(&(toy.clone(), function));
                        out.push(Action::Toy { toy, function, level: 0.0 });
                    }
                }
                (Act::Estim { .. }, _) => out.extend(self.on_estim_stop(None)),
                (Act::Partner { .. }, Was::Linked(was)) => {
                    self.on_close(out, WHO, Close::Mood { heat: None, pats: false });
                    self.on_together(&was);
                }
                _ => {}
            }
        }
    }

    fn condom_off(&mut self, out: &mut Vec<Action>, put_on: bool, full: Option<Value>) {
        let (worn, fill) = (self.react.parts.worn.clone(), self.react.parts.fill.clone());
        if let Some(w) = worn.filter(|_| put_on) {
            self.own_set(out, &w, Value::Bool(false));
            return self.react_unfill(out, true);
        }
        self.react_unfill(out, false);
        if let (Some((name, _)), Some(v)) = (fill, full) {
            self.own_set(out, &name, v);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{desc_with, male, ready};
    use super::super::{OscOut, PregCmd};
    use super::*;
    use crate::integrations::ToySource;
    use nyamote_protocol::bridge::{ServerMsg, Toy};
    use nyamote_protocol::ParamKind::{self, Bool, Float};

    const T0: i64 = 1_790_000_000_000;
    const COCK: &[(&str, ParamKind)] = &[
        ("OGB/Pen/P/PenOthers", Float), ("OGB/Orf/Pussy/PenOthers", Float), ("Cock_Cum", Bool), ("Cock_Throb", Bool), ("Cock_Erect", Float),
        ("Condom_Toggle", Bool), ("Condom_Fill", Float), ("Pregnancy/Stage", Float), ("Pregnancy/Active", Bool), ("Hat", Bool), ("Nyamote/Safety/1", Bool), ("Nyamote/Touch/HeadPat", Bool),
    ];

    struct Rig {
        e: Engine,
        now: i64,
    }

    impl Rig {
        fn new(change: impl Fn(&mut IntegrationSettings)) -> Self {
            let mut e = ready();
            let mut s = IntegrationSettings::default();
            male(&mut s);
            change(&mut s);
            e.set_vrchat(super::super::Vrc::Files);
            e.set_integrations(s);
            e.on_avatar(desc_with(COCK));
            let mut r = Self { e, now: T0 };
            r.run(6);
            r
        }

        /// What gets out.
        fn run(&mut self, secs: i64) -> Vec<Action> {
            let mut out = Vec::new();
            for i in 0..secs * 20 {
                self.now += 50;
                out.extend(self.e.sps_tick(self.now).0.into_iter().filter(|a| self.e.rehearse_lets(a)).collect::<Vec<_>>());
                if i % 20 == 0 {
                    out.extend(self.e.preg_tick(self.now).into_iter().filter(|a| self.e.rehearse_lets(a)).collect::<Vec<_>>());
                }
            }
            out
        }

        fn does(&mut self, cmd: RehearseCmd) -> Result<Vec<Action>, &'static str> {
            let (out, went) = self.e.rehearse_command(cmd);
            went.map(|_| out.into_iter().filter(|a| self.e.rehearse_lets(a)).collect())
        }

        fn play(&mut self, act: Act, secs: u16) -> Result<Vec<Action>, &'static str> {
            self.does(RehearseCmd::Play { act, secs })
        }

        fn value(&self, name: &str) -> f32 {
            self.e.avatar_value(name).unwrap().as_f32()
        }
    }

    fn started(change: impl Fn(&mut IntegrationSettings)) -> Rig {
        let mut r = Rig::new(change);
        r.does(RehearseCmd::Start).unwrap();
        r
    }

    fn saves(out: &[Action]) -> usize {
        out.iter().filter(|a| format!("{a:?}").starts_with("Save") && !matches!(a, Action::SaveLast(_))).count()
    }

    #[test]
    fn nothing_plays_before_it_starts() {
        let mut r = Rig::new(|_| {});
        assert!(r.play(Act::Touch, 5).is_err() && r.e.status().rehearsal.is_none());
        assert_eq!(r.does(RehearseCmd::End).unwrap(), []);
    }

    #[test]
    fn each_part_of_the_cock_moves_and_goes_back() {
        // All of it is off in the settings.
        let mut r = started(|_| {});
        r.play(Act::Touch, 20).unwrap();
        r.run(14);
        assert_eq!(r.value("Cock_Erect"), 1.0);
        r.play(Act::Throb, 5).unwrap();
        r.run(1);
        assert_eq!(r.value("Cock_Throb"), 1.0);
        r.play(Act::Cum, 0).unwrap();
        assert_eq!(r.value("Cock_Cum"), 1.0);
        assert_eq!(r.play(Act::Cum, 0), Err("It started a moment ago."));
        r.run(8);
        assert_eq!((r.value("Cock_Throb"), r.value("Cock_Erect")), (0.0, 0.0), "both are over");
        r.play(Act::Condom, 15).unwrap();
        r.run(12);
        assert_eq!((r.value("Condom_Toggle"), r.value("Condom_Fill")), (1.0, 1.0));
        r.run(5);
        assert_eq!((r.value("Condom_Toggle"), r.value("Condom_Fill")), (0.0, 0.0));
        r.play(Act::Touch, 60).unwrap();
        r.run(14);
        r.does(RehearseCmd::End).unwrap();
        r.run(1);
        assert_eq!(r.value("Cock_Erect"), 0.0);
        assert!(!r.e.integrations().adult.sps.enabled && !r.e.integrations().adult.sps.reacts.hard, "the settings are theirs again");
    }

    #[test]
    fn the_balls_empty_and_are_full_again_soon() {
        let mut r = Rig::new(|_| {});
        r.does(RehearseCmd::Start).unwrap();
        assert!(r.play(Act::Ropes, 0).unwrap_err().starts_with("No slider"));
        let all: Vec<_> = COCK.iter().copied().chain([("Cock_BallSize", Float)]).collect();
        r.e.on_avatar(desc_with(&all));
        r.e.on_param("Cock_BallSize", Value::Float(0.0));
        r.run(12);
        assert!(r.play(Act::Ropes, 0).unwrap_err().starts_with("Make them bigger"));
        r.e.on_param("Cock_BallSize", Value::Float(0.6));
        r.run(1);
        let kept = r.e.rehearse.before.as_ref().unwrap().books.sps.clone();
        r.play(Act::Ropes, 0).unwrap();
        let out = r.run(16);
        assert!(r.value("Cock_BallSize") < 0.45 && saves(&out) == 0, "{}", r.value("Cock_BallSize"));
        r.run(25);
        assert_eq!(r.value("Cock_BallSize"), 0.6);
        r.play(Act::Ropes, 0).unwrap();
        r.run(4);
        r.does(RehearseCmd::End).unwrap();
        r.run(1);
        assert_eq!((r.value("Cock_BallSize"), r.e.sps.book.drained), (0.6, kept.drained), "nothing of it stays");
    }

    #[test]
    fn musk_shows_for_a_moment_and_leaves_nothing() {
        let mut r = Rig::new(|_| {});
        r.does(RehearseCmd::Start).unwrap();
        assert!(r.play(Act::Musk { spot: Spot::Rear }, 0).unwrap_err().starts_with("No musk"));
        let all: Vec<_> = COCK.iter().copied().chain([("THE MUSK SYSTEM/LOWER/ASS", Bool)]).collect();
        r.e.on_avatar(desc_with(&all));
        r.e.on_param("THE MUSK SYSTEM/LOWER/ASS", Value::Bool(false));
        r.run(1);
        for end in [false, true] {
            r.play(Act::Musk { spot: Spot::Rear }, 0).unwrap();
            r.run(10);
            assert_eq!(r.value("THE MUSK SYSTEM/LOWER/ASS"), 1.0);
            if end {
                r.does(RehearseCmd::End).unwrap();
            }
            r.run(if end { 1 } else { 60 });
            assert_eq!(r.value("THE MUSK SYSTEM/LOWER/ASS"), 0.0);
        }
        assert!(!r.e.integrations().adult.musk.enabled);
    }

    #[test]
    fn a_finish_that_is_made_up_is_forgotten() {
        let mut r = started(|s| (s.adult.pregnancy.enabled, s.adult.pregnancy.plan.run, s.adult.sps.enabled) = (true, true, true));
        let was = r.e.sps_view(r.now).total;
        r.play(Act::Inside { finish: true }, 0).unwrap();
        let out = r.run(25);
        let during = r.e.sps_view(r.now).total;
        assert!(during.came > was.came && during.thrusts > 5, "{during:?}");
        assert_eq!(saves(&out), 0);
        assert!(!out.iter().any(|a| matches!(a, Action::Server(BridgeMsg::SpsStats { .. } | BridgeMsg::Counted { .. }))));
        r.play(Act::Taken { hole: String::new(), finish: true }, 0).unwrap();
        r.run(25);
        r.e.preg_command(PregCmd::Start { week: 20.0 });
        r.run(2);
        let pregnant = |r: &Rig| r.e.preg.book.slots.values().any(|s| s.now.is_some());
        assert!(pregnant(&r));
        r.does(RehearseCmd::End).unwrap();
        assert_eq!(r.e.sps_view(r.now).total.came, was.came);
        assert!(!pregnant(&r) && r.e.status().rehearsal.is_none());
    }

    #[test]
    fn feet_come_without_sensors_and_leave_no_trace() {
        let mut r = started(|s| (s.adult.kink.enabled, s.adult.kink.feet.on) = (true, true));
        let walk = Act::Feet { foot: Foot::Walk };
        assert_eq!(r.play(walk.clone(), 8), Err("Turn on Footsteps under Kinks first."));
        let mut s = r.e.integrations().clone();
        s.adult.kink.steps.on = true;
        r.e.set_integrations(s);
        let size = |r: &Rig| serde_json::to_value(r.e.size_view().unwrap()).unwrap();
        r.play(walk, 10).unwrap();
        r.run(10);
        let n = size(&r)["steps"].as_u64().unwrap();
        assert!((7..=10).contains(&n), "{n} steps");
        r.play(Act::Feet { foot: Foot::Stand }, 6).unwrap();
        r.run(5);
        assert!(r.e.kink_status().is_none() && size(&r)["trapped_ms"].as_i64().unwrap() > 3_000, "panels are off");
        r.play(Act::Feet { foot: Foot::Job }, 5).unwrap();
        let out = r.run(4);
        assert!(size(&r)["footjob_ms"].as_i64().unwrap() > 2_000 && saves(&out) == 0);
        r.does(RehearseCmd::End).unwrap();
        r.run(2);
        assert_eq!((size(&r)["steps"].as_u64(), size(&r)["stomped"].as_u64(), size(&r)["footjob_ms"].as_i64()), (Some(0), Some(0), Some(0)));
    }

    #[test]
    fn a_slap_that_is_tried_never_shocks_and_is_forgotten() {
        let mut r = started(|s| {
            (s.adult.openshock.enabled, s.adult.openshock.token) = (true, Some("t".into()));
            s.adult.openshock.shockers.insert("sh1".into(), crate::integrations::ShockerCaps { exposed: true, shock_enabled: true, max_intensity: 30, ..Default::default() });
            let k = &mut s.adult.kink;
            (k.enabled, k.more.spank.on, k.more.marks.on) = (true, true, true);
            (k.more.spank.hurt.shock, k.more.spank.hurt.shocker, k.more.spank.hurt.act) = (true, "sh1".into(), ShockAction::Shock);
        });
        r.e.status.integrations.shockers_found = vec![("sh1".into(), Default::default())];
        assert!(r.play(Act::Kinky { felt: Try::Wax }, 0).is_err(), "it is off");
        r.does(RehearseCmd::Devices { on: true }).unwrap();
        r.run(2);
        r.play(Act::Kinky { felt: Try::Slap }, 0).unwrap();
        let out = r.run(1);
        let did: Vec<_> = out.iter().filter_map(|a| if let Action::Shock { action, .. } = a { Some(*action) } else { None }).collect();
        assert_eq!(did, [ShockAction::Vibrate]);
        r.play(Act::Kinky { felt: Try::Bite }, 0).unwrap();
        r.run(1);
        let live = |r: &Rig| serde_json::to_value(r.e.status()).unwrap()["integrations"]["kink"]["more"].clone();
        assert_eq!((live(&r)["spanks"].as_u64(), live(&r)["marks"].as_array().unwrap().len()), (Some(1), 4), "{}", live(&r));
        r.does(RehearseCmd::End).unwrap();
        r.run(1);
        assert_eq!((live(&r)["spanks"].as_u64(), live(&r)["marks"].as_array().unwrap().len()), (Some(0), 0));
    }

    #[test]
    fn what_a_test_left_on_the_body_goes_and_a_trance_stays() {
        use crate::engine::kink::KinkCmd;
        let mut r = started(|s| {
            let k = &mut s.adult.kink;
            (k.enabled, k.more.trance.on, k.more.drunk.on, k.more.wax.on) = (true, true, true, true);
        });
        r.does(RehearseCmd::End).unwrap();
        r.e.kink_command(KinkCmd::Trance { on: true });
        r.run(1);
        r.does(RehearseCmd::Start).unwrap();
        r.play(Act::Kinky { felt: Try::Load }, 0).unwrap();
        r.play(Act::Kinky { felt: Try::Wax }, 0).unwrap();
        r.run(1);
        let live = |r: &Rig| {
            let m = serde_json::to_value(r.e.status()).unwrap()["integrations"]["kink"]["more"].clone();
            (m["drunk"].as_u64().unwrap() > 0, m["wax"].as_array().unwrap().len(), m["trance"].is_object())
        };
        assert_eq!(live(&r), (true, 1, true));
        r.does(RehearseCmd::End).unwrap();
        r.run(1);
        assert_eq!(live(&r), (false, 0, true));
    }

    #[test]
    fn settings_changed_meanwhile_stay() {
        let mut r = started(|_| {});
        let mut s = IntegrationSettings::default();
        s.heart_rate.enabled = true;
        r.e.set_integrations(s);
        assert!(r.e.integrations().adult.sps.reacts.hard);
        r.play(Act::Pulse { bpm: 140 }, 5).unwrap();
        assert_eq!(r.e.status().integrations.heart_rate, Some(140));
        r.run(6);
        assert_eq!(r.e.status().integrations.heart_rate, None);
        r.does(RehearseCmd::End).unwrap();
        assert!(r.e.integrations().heart_rate.enabled && !r.e.integrations().adult.sps.reacts.hard);
    }

    #[test]
    fn devices_wait_for_a_yes_and_stop_by_themselves() {
        let mut r = started(|s| (s.adult.toys.enabled, s.adult.toys.max_level) = (true, 40));
        r.e.on_integration(Event::Toys { source: ToySource::Intiface, toys: vec![Toy { id: "bp:0".into(), name: "Toy".into(), functions: vec!["Vibrate".into()] }] }, Instant::now());
        assert_eq!(r.play(Act::Toys { level: 100 }, 5), Err("Allow devices first."));
        let toy = |level| ServerMsg::ToyLevel { toy: "bp:0".into(), function: 0, level };
        let out = r.e.on_server(toy(0.5), Instant::now());
        assert!(out.iter().any(|a| matches!(a, Action::Toy { .. })) && !out.iter().any(|a| matches!(a, Action::Toy { .. }) && r.e.rehearse_lets(a)), "a viewer's toy waits too");
        let stop = r.e.on_server(toy(0.0), Instant::now());
        assert!(stop.iter().all(|a| r.e.rehearse_lets(a)), "stopping always works");
        r.does(RehearseCmd::Devices { on: true }).unwrap();
        let levels = |out: &[Action]| out.iter().filter_map(|a| if let Action::Toy { level, .. } = a { Some(*level) } else { None }).collect::<Vec<_>>();
        assert_eq!(levels(&r.play(Act::Toys { level: 100 }, 600).unwrap()), [0.4], "never over their maximum");
        assert_eq!(levels(&r.run(31)), [0.0], "thirty seconds at most");
        r.play(Act::Toys { level: 50 }, 20).unwrap();
        assert_eq!(levels(&r.does(RehearseCmd::Devices { on: false }).unwrap()), [0.0]);
        r.does(RehearseCmd::Devices { on: true }).unwrap();
        r.play(Act::Toys { level: 50 }, 20).unwrap();
        assert_eq!(levels(&r.does(RehearseCmd::End).unwrap()), [0.0]);
    }

    #[test]
    fn a_shocker_only_vibrates() {
        let mut r = started(|s| {
            (s.adult.openshock.enabled, s.adult.openshock.token) = (true, Some("t".into()));
            s.adult.openshock.shockers.insert("sh1".into(), crate::integrations::ShockerCaps { exposed: true, shock_enabled: true, max_intensity: 30, ..Default::default() });
            (s.adult.kink.enabled, s.adult.kink.collar.on) = (true, true);
            s.adult.kink.collar.punish = crate::kink::Deal { shocker: "sh1".into(), act: ShockAction::Shock, power: 100, ms: 500, ..Default::default() };
        });
        r.e.status.integrations.shockers_found = vec![("sh1".into(), Default::default())];
        r.does(RehearseCmd::Devices { on: true }).unwrap();
        let out = r.play(Act::Viewer { act: KinkAct::Punish }, 5).unwrap();
        let did: Vec<_> = out.iter().filter_map(|a| if let Action::Shock { action, .. } = a { Some(*action) } else { None }).collect();
        assert_eq!(did, [ShockAction::Vibrate]);
        let real = Action::Shock { shocker: "sh1".into(), action: ShockAction::Shock, intensity: 1, duration_ms: 300 };
        assert!(!r.e.rehearse_lets(&real) && !r.e.rehearse_lets(&Action::PressShockButton));
    }

    #[test]
    fn a_lock_never_hears_of_it() {
        let mut r = started(|_| {});
        r.does(RehearseCmd::Devices { on: true }).unwrap();
        let cmd = crate::integrations::locks::LockCmd { service: crate::integrations::locks::LockService::Chaster, id: "x".into(), seconds: 60 };
        assert!(!r.e.rehearse_lets(&Action::Lock(cmd)) && !r.e.rehearse_lets(&Action::SaveLocks(vec![])));
    }

    #[test]
    fn safety_mode_ends_what_goes_on() {
        let mut r = started(|_| {});
        r.play(Act::Set { name: "Hat".into(), value: 1.0 }, 60).unwrap();
        r.play(Act::Touch, 60).unwrap();
        r.run(5);
        assert_eq!(r.value("Hat"), 1.0);
        r.e.set_safe_mode(true);
        r.run(1);
        assert_eq!((r.value("Hat"), r.value("Cock_Erect")), (0.0, 0.0));
        assert!(r.play(Act::Cum, 0).is_err() && r.e.status().rehearsal.is_some_and(|l| l.acts.is_empty()));
    }

    #[test]
    fn a_parameter_goes_out_or_comes_in_and_goes_back() {
        let mut r = started(|s| s.adult.sps.enabled = true);
        let out = r.play(Act::Set { name: "Hat".into(), value: 1.0 }, 3).unwrap();
        assert!(out.contains(&Action::Osc(OscOut::Param { name: "Hat".into(), value: Value::Bool(true) })));
        let out = r.run(4);
        assert!(out.contains(&Action::Osc(OscOut::Param { name: "Hat".into(), value: Value::Bool(false) })));
        r.play(Act::Told { name: "OGB/Pen/P/PenOthers".into(), value: 0.7 }, 3).unwrap();
        r.run(1);
        assert!(r.e.status().integrations.sps.active);
        r.run(4);
        assert_eq!(r.value("OGB/Pen/P/PenOthers"), 0.0);
        for name in ["Nyamote/Safety/1", PANEL_LOCK, "Nope"] {
            assert!(r.play(Act::Told { name: name.into(), value: 1.0 }, 3).is_err() && r.play(Act::Set { name: name.into(), value: 1.0 }, 3).is_err(), "{name}");
        }
    }

    #[test]
    fn it_ends_when_it_is_forgotten() {
        let mut r = started(|_| {});
        r.play(Act::Touch, 5).unwrap();
        r.run(60);
        assert!(!r.e.rehearse_forgotten());
        r.now += FORGOTTEN;
        r.run(1);
        assert!(r.e.rehearse_forgotten());
        r.e.rehearse_end();
        assert!(!r.e.rehearse_forgotten() && !r.e.rehearsing());
    }

    #[test]
    fn a_partner_who_is_none_leaves_no_trace() {
        let mut r = started(|s| (s.nearby.enabled, s.nearby.meet, s.nearby.heat, s.nearby.both) = (true, true, true, true));
        assert!(r.play(Act::Partner { say: Partner::Finish }, 5).is_err(), "nobody is in them");
        r.play(Act::Partner { say: Partner::Together }, 5).unwrap();
        assert!(r.e.status().integrations.close.last.is_some() || r.e.sps.book.synced == 1);
        r.run(6);
        assert!(r.e.together.live.linked.is_empty());
        r.does(RehearseCmd::End).unwrap();
        assert_eq!(r.e.sps.book.synced, 0);
    }
}
