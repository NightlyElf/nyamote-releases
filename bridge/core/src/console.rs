//! The Console page: what goes between this bridge and the server, newest last. Kept in memory only
//! (the last [`KEEP`] lines) and never written to disk. Messages carry no secrets: the server token
//! travels in the connection's header, and device keys never reach the server.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use nyamote_protocol::close::Close;
use nyamote_protocol::kink::{KinkAct, KinkStatus};
use nyamote_protocol::bridge::{BridgeMsg, IntegrationState, PlayAct, Pregnancy, ServerMsg, SpsStats, StopReason, VoreStatus};
use nyamote_protocol::Value;
use serde::Serialize;

/// Lines kept.
pub const KEEP: usize = 500;
/// The longest full message kept, in characters.
const MAX_RAW: usize = 6000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Dir {
    /// Bridge → server.
    Out,
    /// Server → bridge.
    In,
    /// About the connection itself.
    Note,
}

/// What a line is about, for the filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Connection,
    Avatar,
    Values,
    Viewers,
    Devices,
    Stats,
}

/// A line before it has its number and time.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub kind: Kind,
    pub text: String,
    /// What is in it, in a few words.
    pub detail: String,
    /// It can have someone's name in it: hidden while the wearer streams.
    pub private: bool,
}

fn entry(kind: Kind, text: impl Into<String>, detail: impl Into<String>) -> Entry {
    Entry { kind, text: text.into(), detail: detail.into(), private: false }
}

/// What linked partners tell each other.
fn close(what: &Close) -> String {
    match what {
        Close::Mood { heat, pats } => format!("{}, headpats by name {}", if heat.is_some() { "in heat" } else { "not in heat" }, on_off(*pats)),
        Close::Gave { shots, .. } => format!("finished inside, {}", shots.iter().map(|s| format!("{} ml", s.ml)).collect::<Vec<_>>().join(" and ")),
        Close::Came => "finished".into(),
        Close::Drink => "drinks milk".into(),
        Close::Milked { ml } => format!("milked, {ml} ml"),
        Close::Pat => "gives a headpat".into(),
    }
}

impl Entry {
    fn private(self) -> Self {
        Self { private: true, ..self }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Line {
    /// Grows by one per line; the window asks for lines after the last one it has.
    pub n: u64,
    /// Unix time in milliseconds.
    pub at: u64,
    pub dir: Dir,
    pub kind: Kind,
    pub text: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub detail: String,
    /// The whole message, when it says more than the line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub private: bool,
}

#[derive(Default)]
struct Inner {
    lines: VecDeque<Line>,
    next: u64,
    /// Each parameter's last value, to say what it was.
    values: BTreeMap<String, Value>,
}

#[derive(Default)]
pub struct Console {
    inner: Mutex<Inner>,
}

impl Console {
    pub fn sent(&self, msg: &BridgeMsg) {
        match msg {
            BridgeMsg::Params { changes } => return self.values(Dir::Out, changes.iter().map(|(n, v)| (n, *v))),
            BridgeMsg::Avatar { params, .. } => {
                self.inner.lock().unwrap().values = params.iter().filter_map(|p| Some((p.name.clone(), p.value?))).collect();
            }
            BridgeMsg::AvatarUnload => self.inner.lock().unwrap().values.clear(),
            _ => {}
        }
        if let Some(e) = describe_out(msg) {
            self.push(Dir::Out, e, raw(msg));
        }
    }

    pub fn received(&self, msg: &ServerMsg) {
        match msg {
            ServerMsg::Set { name, value } => return self.values(Dir::In, [(name, *value)].into_iter()),
            ServerMsg::SetMany { changes } => return self.values(Dir::In, changes.iter().map(|(n, v)| (n, *v))),
            _ => {}
        }
        if let Some(e) = describe_in(msg) {
            self.push(Dir::In, e, raw(msg));
        }
    }

    /// Something about the connection.
    pub fn note(&self, text: &str, detail: &str) {
        self.push(Dir::Note, entry(Kind::Connection, text, detail), None);
    }

    /// One line per parameter, with what it was before.
    fn values<'a>(&self, dir: Dir, changes: impl Iterator<Item = (&'a String, Value)>) {
        for (name, v) in changes {
            let before = self.inner.lock().unwrap().values.insert(name.clone(), v);
            let detail = before.filter(|b| *b != v).map(|b| format!("was {}", value(b))).unwrap_or_default();
            self.push(dir, entry(Kind::Values, format!("{name} = {}", value(v)), detail), None);
        }
    }

    fn push(&self, dir: Dir, e: Entry, raw: Option<String>) {
        let at = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
        let mut g = self.inner.lock().unwrap();
        g.next += 1;
        let n = g.next;
        g.lines.push_back(Line { n, at, dir, kind: e.kind, text: e.text, detail: e.detail, raw, private: e.private });
        let extra = g.lines.len().saturating_sub(KEEP);
        g.lines.drain(..extra);
    }

    /// Lines after `n` (0 for all of them).
    pub fn since(&self, n: u64) -> Vec<Line> {
        self.inner.lock().unwrap().lines.iter().filter(|l| l.n > n).cloned().collect()
    }

    pub fn clear(&self) {
        self.inner.lock().unwrap().lines.clear();
    }
}

/// The message as it goes over the wire, readable, without the cover picture. `None` when there is nothing in it.
fn raw<T: Serialize>(msg: &T) -> Option<String> {
    let mut v = serde_json::to_value(msg).ok()?;
    if let Some(cover) = v.pointer_mut("/track/cover").filter(|c| c.is_string()) {
        *cover = "(picture)".into();
    }
    if v.as_object().is_none_or(|o| o.len() < 2) {
        return None;
    }
    let text = serde_json::to_string_pretty(&v).ok()?;
    Some(match text.char_indices().nth(MAX_RAW) {
        Some((i, _)) => format!("{}\n… and more", &text[..i]),
        None => text,
    })
}

pub fn value(v: Value) -> String {
    match v {
        Value::Bool(b) => b.to_string(),
        Value::Int(i) => i.to_string(),
        Value::Float(f) => format!("{f:.3}"),
    }
}

fn on_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

fn many(n: usize, one: &str, more: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {more}") }
}

/// The first few, and how many more.
fn list<'a>(names: impl ExactSizeIterator<Item = &'a str>) -> String {
    let more = names.len().saturating_sub(4);
    let mut s = names.take(4).collect::<Vec<_>>().join(", ");
    if more > 0 {
        s += &format!(" and {more} more");
    }
    s
}

fn time(secs: u64) -> String {
    match secs {
        0..60 => format!("{secs} s"),
        60..3600 => format!("{} min", secs / 60),
        _ => format!("{} h {} min", secs / 3600, secs % 3600 / 60),
    }
}

fn reason(r: StopReason) -> &'static str {
    match r {
        StopReason::Wearer => "you stopped it",
        StopReason::SafeMode => "VRChat's Safe Mode",
        StopReason::Asleep => "you are asleep",
        StopReason::AppClosing => "the bridge closes",
        StopReason::Dashboard => "from the dashboard",
    }
}

fn integrations(s: &IntegrationState) -> String {
    let mut on: Vec<String> = Vec::new();
    let mut add = |is: bool, what: &str| {
        if is {
            on.push(what.into());
        }
    };
    add(s.heart_rate, "heart rate");
    add(s.music, "music");
    add(s.pregnancy, "pregnancy");
    add(s.sps, "SPS stats");
    add(s.vore, "vore");
    add(s.kinks, "kinks");
    add(s.shock_button, "Shock Button");
    add(s.asleep.is_some(), if s.asleep == Some(true) { "asleep" } else { "awake" });
    add(s.estim.is_some(), "e-stim");
    add(s.vest.is_some(), "vest");
    for (n, one, more) in [
        (s.shockers.len(), "shocker", "shockers"),
        (s.toys.len(), "toy", "toys"),
        (s.locks.len(), "lock", "locks"),
        (s.counters.len(), "counter", "counters"),
    ] {
        add(n > 0, &many(n, one, more));
    }
    if on.is_empty() { "nothing on panels".into() } else { on.join(", ") }
}

fn carried(s: &nyamote_protocol::carry::Carried) -> String {
    let mut text = format!("{:?}", s.stage).to_lowercase();
    if s.babies > 0 {
        text += &format!(", {} inside", s.babies);
    }
    text
}

fn pregnancy(p: &Pregnancy) -> String {
    let mut s: Vec<String> = Vec::new();
    if p.pregnant {
        s.push(p.week10.map_or_else(|| format!("{}%", p.progress), |w| format!("week {}, {}%", w / 10, p.progress)));
        if p.children > 0 {
            s.push(if p.eggs { many(p.children.into(), "egg", "eggs") } else { many(p.children.into(), "baby", "babies") });
        }
        if p.kicks > 0 {
            s.push(many(p.kicks as usize, "kick", "kicks"));
        }
    } else {
        s.push(if p.waiting { "waiting to find out" } else { "not pregnant" }.into());
    }
    for (is, what) in [(p.labor > 0, "in labor"), (p.paused, "paused"), (p.hidden, "hidden in game")] {
        if is {
            s.push(what.into());
        }
    }
    if p.clutch > 0 {
        s.push(format!("{} keeping warm", many(p.clutch.into(), "egg", "eggs")));
    }
    s.join(", ")
}

fn vore(s: &VoreStatus) -> String {
    let who: Vec<_> = s.inside.iter().map(|g| format!("{:?} {:?} {}%", g.kind, g.stage, g.pct).to_lowercase()).collect();
    if who.is_empty() { "nobody inside".into() } else { format!("{} inside: {}", who.len(), list(who.iter().map(String::as_str))) }
}

fn kinks(s: &KinkStatus) -> String {
    let mut out: Vec<String> = Vec::new();
    for p in s.swell.iter().flat_map(|s| &s.parts) {
        out.push(format!("{:?} {}%", p.part, p.pct).to_lowercase());
    }
    out.extend(s.milk.as_ref().map(|m| format!("milk {}%", m.pct)));
    out.extend(s.heat.map(|h| format!("{h:?}").to_lowercase()));
    out.extend(s.pet.as_ref().map(|p| many(p.commands.len(), "command", "commands")));
    out.extend(s.bonds.as_ref().map(|b| format!("{} of {} locked on", b.list.iter().filter(|b| b.until.is_some()).count(), b.list.len())));
    out.extend(s.uses.map(|u| many(u.marks as usize, "mark", "marks")));
    out.extend(s.collar.map(|_| "collar".into()));
    out.extend(s.worship.and_then(|w| w.now).map(|n| format!("worship {}%", n.pct)));
    out.extend(s.soles.and_then(|s| s.ticklish).filter(|t| *t > 0).map(|t| format!("ticklish {t}%")));
    out.extend(s.feet.filter(|f| f.trapped).map(|_| "trapped".into()));
    if out.is_empty() { "nothing now".into() } else { list(out.iter().map(String::as_str)) }
}

fn kink_act(act: &KinkAct) -> String {
    match act {
        KinkAct::Inflate { part } => format!("pumps up the {part:?}").to_lowercase(),
        KinkAct::Milk => "milks".into(),
        KinkAct::Command { id } => format!("gives command {id}"),
        KinkAct::Treat => "gives a treat".into(),
        KinkAct::Bond { id, mins } => format!("locks bond {id} for {mins} min"),
        KinkAct::Free { id } => format!("frees bond {id}"),
        KinkAct::Reward => "rewards".into(),
        KinkAct::Punish => "punishes".into(),
        KinkAct::Answer { say } => format!("answers {say:?}"),
        KinkAct::Worship { mins, with } => format!("wants worship for {mins} min, {with:?}").to_lowercase(),
        KinkAct::Order { with } => format!("wants it with {with:?}").to_lowercase(),
        KinkAct::Foot { how } => format!("touches the feet: {how:?}").to_lowercase(),
        KinkAct::EndWorship => "ends the worship".into(),
        KinkAct::Trance => "starts a trance".into(),
        KinkAct::Wake => "ends the trance".into(),
        KinkAct::Slime { on } => if *on { "holds them in slime" } else { "lets go of them" }.into(),
        KinkAct::Bladder { hold } => if *hold { "says hold it" } else { "lets them go" }.into(),
        KinkAct::Left => "left".into(),
    }
}

fn sps(s: &SpsStats) -> String {
    let mut out = Vec::new();
    if let Some(n) = s.now {
        out.push(if n.active { format!("depth {}%, {} a minute", n.depth, n.pace) } else { "nobody in".into() });
    }
    for (what, sum) in [("session", s.session), ("total", s.total)] {
        if let Some(x) = sum.filter(|x| x.thrusts > 0 || x.secs > 0) {
            out.push(format!("{what} {} in {}", many(x.thrusts as usize, "thrust", "thrusts"), time(x.secs)));
        }
    }
    out.join(", ")
}

/// `None`: not worth a line. Parameters have their own lines, see [`Console::sent`].
pub fn describe_out(msg: &BridgeMsg) -> Option<Entry> {
    use Kind::*;
    Some(match msg {
        BridgeMsg::Pong { .. } | BridgeMsg::Params { .. } => return None,
        BridgeMsg::Hello { app_version, sharing, safe_mode, .. } => {
            let mut d = format!("bridge {app_version}");
            for (what, on) in [("sharing", sharing), ("Safety mode", safe_mode)] {
                if let Some(on) = on {
                    d += &format!(", {what} {}", on_off(*on));
                }
            }
            entry(Connection, "Hello", d).private()
        }
        BridgeMsg::Avatar { id, name, params } => {
            entry(Avatar, format!("Avatar {}", name.as_deref().unwrap_or("with no name")), format!("{}, {id}", many(params.len(), "parameter", "parameters")))
        }
        BridgeMsg::AvatarUnload => entry(Avatar, "No avatar", "VRChat is closed, or hasn't said which one"),
        BridgeMsg::Sharing { on, reason: r } => entry(Connection, format!("Sharing {}", on_off(*on)), r.map(reason).unwrap_or_default()),
        BridgeMsg::SafeMode { on } => entry(Connection, format!("Safety mode {}", on_off(*on)), ""),
        BridgeMsg::Integrations(s) => entry(Devices, "Integrations", integrations(s)),
        BridgeMsg::HeartRate { bpm } => entry(Stats, bpm.map_or_else(|| "Heart rate: none".into(), |b| format!("Heart rate {b} bpm")), ""),
        BridgeMsg::Pregnancy { status } => entry(Stats, "Pregnancy", status.as_ref().map_or_else(|| "nothing to show".into(), pregnancy)).private(),
        BridgeMsg::NowPlaying { track } => match track {
            Some(t) => entry(Stats, format!("Media: {}", t.title), t.artist.as_deref().map(|a| format!("by {a}")).unwrap_or_default()),
            None => entry(Stats, "Media: nothing", ""),
        },
        BridgeMsg::AskReply { viewer, admit, .. } => entry(Viewers, if *admit { "Let a viewer in" } else { "Turned a viewer away" }, format!("viewer {viewer}")),
        BridgeMsg::AskCode { viewer, .. } => entry(Viewers, "Code for a supporter", format!("viewer {viewer}")),
        BridgeMsg::Kick { viewer, block, .. } => entry(Viewers, if *block { "Blocked a viewer" } else { "Kicked a viewer" }, format!("viewer {viewer}")),
        BridgeMsg::UseLook { look } => entry(Avatar, "Use a preset", format!("preset {look}")),
        BridgeMsg::EstimStatus { status } => match status {
            Some(e) => {
                let ch: Vec<_> = e.strength.iter().enumerate().map(|(i, s)| format!("{} at {s}{}", estim_ch(i as u8), if e.playing.get(i) == Some(&true) { ", playing" } else { "" })).collect();
                entry(Devices, "E-stim box", [ch.join(", "), e.battery.map(|b| format!("battery {b}%")).unwrap_or_default()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "))
            }
            None => entry(Devices, "E-stim box", "not connected"),
        },
        BridgeMsg::Counted { counts } => entry(Stats, "Counted", counts.iter().map(|c| format!("{:?} +{}", c.kind, c.n).to_lowercase()).collect::<Vec<_>>().join(", ")),
        BridgeMsg::CounterReset { kind } => entry(Stats, "Counter reset", format!("{kind:?}").to_lowercase()),
        BridgeMsg::SpsStats { stats } => entry(Stats, "SPS stats", stats.as_ref().map_or_else(|| "nothing to show".into(), sps)),
        BridgeMsg::Vore { status } => entry(Stats, "Vore", status.as_ref().map_or_else(|| "nothing to show".into(), vore)),
        BridgeMsg::LinkOffer { kind, .. } => entry(Viewers, "Meeting in game", match kind { Some(k) => format!("showing a number, {k:?}").to_lowercase(), None => "stopped".into() }),
        BridgeMsg::LinkHeard { kind, .. } => entry(Viewers, "Meeting in game", format!("yes to someone close, {kind:?}").to_lowercase()),
        BridgeMsg::LinkAnswer { yes, .. } => entry(Viewers, "Meeting in game", if *yes { "you said yes" } else { "you said no" }),
        BridgeMsg::Together { on, .. } => entry(Viewers, "Partner links", on_off(*on)),
        BridgeMsg::TogetherHeard { .. } => return None,
        BridgeMsg::PatternSend { slot } => entry(Viewers, "Toy pattern", match slot { Some(n) => format!("sending number {n}"), None => "stopped".into() }),
        // Said every few seconds while one plays.
        BridgeMsg::PatternHeard { .. } => return None,
        BridgeMsg::CarryOffer { .. } => entry(Stats, "Shared pregnancy", "offered to who finished in you"),
        BridgeMsg::CarryHeard { .. } => entry(Stats, "Shared pregnancy", "asked for theirs"),
        BridgeMsg::CarryState { state, .. } => entry(Stats, "Shared pregnancy", carried(state)).private(),
        BridgeMsg::CarrySeen { .. } => entry(Stats, "Shared pregnancy", "one is closed"),
        BridgeMsg::CarryHello { ids } => entry(Stats, "Shared pregnancies", format!("on, following {}", ids.len())),
        BridgeMsg::Close { what } => entry(Stats, "Linked partners", close(what)),
        BridgeMsg::CarryOff => entry(Stats, "Shared pregnancies", "off"),
        BridgeMsg::PatternStop => entry(Viewers, "Toy pattern", "you stopped theirs"),
        BridgeMsg::Kinks { status } => entry(Stats, "Kinks", status.as_ref().map_or_else(|| "nothing to show".into(), kinks)),
        BridgeMsg::VoreAnswer { yes, .. } => entry(Viewers, if *yes { "Eaten: yes" } else { "Eaten: no" }, "to a viewer who asked"),
    })
}

fn estim_ch(c: u8) -> char {
    if c == 0 { 'A' } else { 'B' }
}

/// `None`: not worth a line. Parameters have their own lines, see [`Console::received`].
pub fn describe_in(msg: &ServerMsg) -> Option<Entry> {
    use Kind::*;
    Some(match msg {
        ServerMsg::Ping { .. } | ServerMsg::Set { .. } | ServerMsg::SetMany { .. } => return None,
        ServerMsg::Welcome { user, device, latest } => {
            let newest = latest.as_ref().map(|l| format!(", newest bridge {}", l.version)).unwrap_or_default();
            entry(Connection, "Welcome", format!("signed in as {user} on {device}{newest}")).private()
        }
        ServerMsg::Features { experiment } => entry(Connection, "Features", format!("experiments {}", on_off(*experiment))),
        ServerMsg::Tuning { .. } => entry(Connection, "Numbers", "amounts and chances"),
        ServerMsg::Config { blocklist, safety_names } => {
            let safety = if safety_names.is_empty() { "the usual safety triggers".into() } else { many(safety_names.len(), "safety trigger", "safety triggers") };
            entry(Connection, "Settings", format!("{} of yours, {safety}", many(blocklist.len(), "blocked pattern", "blocked patterns")))
        }
        ServerMsg::Suppress { names } => entry(Values, format!("Stop sending {}", many(names.len(), "parameter", "parameters")), format!("too many changes: {}", list(names.iter().map(String::as_str)))),
        ServerMsg::ChangeAvatar { id } => entry(Avatar, "Change avatar", id.as_str()),
        ServerMsg::Height { meters } => entry(Avatar, format!("Height {meters:.2} m"), ""),
        ServerMsg::Ask { viewer, name, panel } => entry(Viewers, format!("{name} asks to come in"), format!("panel {panel}, viewer {viewer}")).private(),
        ServerMsg::AskDone { viewer } => entry(Viewers, "Request is over", format!("viewer {viewer}")),
        ServerMsg::Viewers { list: v } => {
            entry(Viewers, many(v.len(), "viewer", "viewers"), list(v.iter().map(|x| format!("{} on {}", x.name, x.panel)).collect::<Vec<_>>().iter().map(String::as_str))).private()
        }
        ServerMsg::Shock { shocker, action, intensity, duration_ms } => {
            entry(Devices, format!("Shocker: {} {intensity}%", format!("{action:?}").to_lowercase()), format!("for {:.1} s, shocker {shocker}", f32::from(*duration_ms) / 1000.0))
        }
        ServerMsg::ShockButton => entry(Devices, "Shock Button pressed", ""),
        ServerMsg::ToyLevel { toy, function, level } => entry(Devices, format!("Toy at {:.0}%", level * 100.0), format!("toy {toy}, function {}", function + 1)),
        ServerMsg::EstimStrength { channel, strength } => entry(Devices, format!("E-stim {}: strength {strength}", estim_ch(*channel)), ""),
        ServerMsg::EstimWave { channel, wave } => entry(Devices, format!("E-stim {}: {}", estim_ch(*channel), if wave.is_empty() { "no waveform" } else { "waveform" }), if wave.is_empty() { String::new() } else { format!("{} ms, repeats", wave.len() * 25) }),
        ServerMsg::EstimStop { channel } => entry(Devices, channel.map_or_else(|| "E-stim: stop".into(), |c| format!("E-stim {}: stop", estim_ch(c))), ""),
        ServerMsg::VestTouch { spots, level } => entry(Devices, format!("Vest touched at {level}%"), {
            let front = spots.iter().filter(|s| **s < 20).count();
            [(front, "front"), (spots.len() - front, "back")].iter().filter(|x| x.0 > 0).map(|(n, side)| format!("{} on the {side}", many(*n, "spot", "spots"))).collect::<Vec<_>>().join(", ")
        }),
        ServerMsg::LockTime { lock, seconds } => entry(Devices, format!("Lock: {:+} min", seconds / 60), format!("lock {lock}")),
        ServerMsg::WombPlay { name, act, .. } => entry(Viewers, match act {
            PlayAct::Pat => format!("{name} pats the belly"),
            PlayAct::Count { n } => format!("{name} guesses {n}"),
            PlayAct::Day { .. } => format!("{name} guesses the birth"),
            PlayAct::Vote { name: n } => format!("{name} votes for {n}"),
        }, if let PlayAct::Day { day } = act { format!("day {day}, week {}", day / 7) } else { String::new() }).private(),
        ServerMsg::VoreAsk { name, kind, .. } => entry(Viewers, format!("{name} wants to be eaten"), format!("{kind:?}").to_lowercase()).private(),
        ServerMsg::Kink { name, collar, act } => entry(Viewers, format!("{name} {}", kink_act(act)), if *collar { "holds your collar" } else { "" }).private(),
        ServerMsg::VoreStruggle { name, .. } => entry(Viewers, format!("{name} struggles"), "").private(),
        ServerMsg::LinkCode { kind, .. } => entry(Viewers, "Meeting in game", format!("got a number, {kind:?}").to_lowercase()),
        ServerMsg::LinkAsk { name, kind, .. } => entry(Viewers, format!("{name} asks"), format!("{kind:?}").to_lowercase()).private(),
        ServerMsg::LinkDone { yes, name, .. } => entry(Viewers, "Meeting in game", if *yes { format!("yes from {name}") } else { "it didn't work out".into() }).private(),
        ServerMsg::PatternCode { code, name, on } => entry(Viewers, "Toy pattern", if code.is_none() { "over".into() } else { format!("{name}, felt by {}", on.len()) }),
        ServerMsg::PatternPlays { by } => match by {
            Some(b) => entry(Viewers, format!("{} plays on your toys", b.name), b.pattern.clone()).private(),
            None => entry(Viewers, "Toy pattern", "their pattern stopped"),
        },
        ServerMsg::CarryCode { .. } => entry(Stats, "Shared pregnancy", "got a number"),
        ServerMsg::CarryTaken { name, .. } => entry(Stats, format!("{name} follows your pregnancy"), "").private(),
        ServerMsg::Carry { name, state, .. } => entry(Stats, format!("Shared by {name}"), carried(state)).private(),
        ServerMsg::Close { from, what } => entry(Stats, format!("From {from}"), close(what)).private(),
        ServerMsg::CameTogether { names, .. } => entry(Stats, "Came together", list(names.iter().map(String::as_str))).private(),
        ServerMsg::CarryEnd { .. } => entry(Stats, "Shared pregnancy", "over"),
        // Said again and again while partners are close.
        ServerMsg::TogetherCode { .. } => return None,
        ServerMsg::Changed { what } => entry(Viewers, "Someone changed", what.as_str()),
        ServerMsg::Together { names } => entry(Viewers, "Linked partners", names.len().to_string()),
        ServerMsg::Unsuppress { names } => entry(Values, format!("Send {} again", many(names.len(), "parameter", "parameters")), list(names.iter().map(String::as_str))),
        ServerMsg::Suspended { .. } => entry(Connection, "Account suspended", ""),
        ServerMsg::Partners { names } => entry(Viewers, "Partners", names.len().to_string()),
        ServerMsg::StopSharing => entry(Connection, "Stop sharing", "from the dashboard or the app"),
        ServerMsg::Notice { level, title, body } => entry(Connection, format!("Notice: {title}"), if body.is_empty() { format!("{level:?}").to_lowercase() } else { body.clone() }).private(),
        ServerMsg::Looks { list: l } => entry(Avatar, many(l.len(), "preset", "presets"), if l.is_empty() { "none for this avatar".into() } else { list(l.iter().map(|x| x.name.as_str())) }),
        ServerMsg::Patterns { list } => entry(Values, "Toy patterns", list.len().to_string()).private(),
        ServerMsg::Cycle { length, fertile, .. } => entry(Stats, "Cycle", if *length <= 0 { "off".into() } else { format!("{} long, sets fertility {}", time(*length as u64), on_off(*fertile)) }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use nyamote_protocol::bridge::{LookInfo, Track, ViewerInfo};

    #[test]
    fn keeps_the_last_lines_and_skips_pings() {
        let c = Console::default();
        c.received(&ServerMsg::Ping { n: 1 });
        c.sent(&BridgeMsg::Pong { n: 1 });
        assert!(c.since(0).is_empty());
        c.sent(&BridgeMsg::Params { changes: BTreeMap::from([("Ears".into(), Value::Bool(true)), ("Tail".into(), Value::Float(0.5))]) });
        c.received(&ServerMsg::Set { name: "Hat".into(), value: Value::Int(2) });
        let all = c.since(0);
        let texts: Vec<_> = all.iter().map(|l| (l.dir, l.text.as_str())).collect();
        assert!(all.iter().all(|l| l.kind == Kind::Values && l.raw.is_none() && l.detail.is_empty()));
        assert_eq!(texts, [(Dir::Out, "Ears = true"), (Dir::Out, "Tail = 0.500"), (Dir::In, "Hat = 2")]);
        assert_eq!(c.since(all[1].n).len(), 1);
        for _ in 0..KEEP {
            c.received(&ServerMsg::StopSharing);
        }
        let all = c.since(0);
        assert_eq!(all.len(), KEEP);
        assert_eq!(all[0].text, "Stop sharing");
        c.clear();
        assert!(c.since(0).is_empty());
    }

    #[test]
    fn says_what_a_value_was() {
        let c = Console::default();
        let set = |v| ServerMsg::Set { name: "Tail".into(), value: Value::Float(v) };
        c.received(&set(0.5));
        c.received(&set(0.75));
        c.received(&set(0.75));
        c.sent(&BridgeMsg::AvatarUnload);
        c.received(&set(0.1));
        assert_eq!(c.since(0).iter().map(|l| l.detail.as_str()).filter(|d| !d.contains("VRChat")).collect::<Vec<_>>(), ["", "was 0.500", "", ""]);
    }

    #[test]
    fn says_what_is_in_a_message_and_marks_names() {
        let c = Console::default();
        c.note("Connected", "nyamote.example");
        c.sent(&BridgeMsg::Integrations(IntegrationState { heart_rate: true, sps: true, ..Default::default() }));
        c.sent(&BridgeMsg::Pregnancy { status: Some(Pregnancy { pregnant: true, progress: 40, children: 2, week10: Some(163), partner: Some("Luna".into()), ..Default::default() }) });
        c.sent(&BridgeMsg::NowPlaying { track: Some(Track { title: "Song".into(), artist: Some("Band".into()), cover: Some("data:image/png;base64,AAAA".into()) }) });
        c.received(&ServerMsg::Viewers { list: vec![ViewerInfo { id: 1, name: "Ash".into(), panel: "Main".into() }] });
        c.received(&ServerMsg::Looks { list: (0..6).map(|id| LookInfo { id, name: format!("L{id}"), panel: "Main".into() }).collect() });
        let all = c.since(0);
        let lines: Vec<_> = all.iter().map(|l| (l.text.as_str(), l.detail.as_str(), l.private)).collect();
        assert_eq!(lines, [
            ("Connected", "nyamote.example", false),
            ("Integrations", "heart rate, SPS stats", false),
            ("Pregnancy", "week 16, 40%, 2 babies", true),
            ("Media: Song", "by Band", false),
            ("1 viewer", "Ash on Main", true),
            ("6 presets", "L0, L1, L2, L3 and 2 more", false),
        ]);
        assert!(all[3].raw.as_ref().unwrap().contains("(picture)") && !all[3].raw.as_ref().unwrap().contains("base64"));
        assert!(all[0].raw.is_none() && all[4].raw.as_ref().unwrap().contains("Ash"));
        // A message with a lot in it is cut.
        c.received(&ServerMsg::Config { blocklist: vec!["é".repeat(9000)], safety_names: vec![] });
        assert!(c.since(all[5].n)[0].raw.as_ref().unwrap().chars().count() < MAX_RAW + 20);
    }
}
