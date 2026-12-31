//! The stream's actions (SPEC "Streaming"): which event starts what, one after the other, and how everything ends. The wearer's
//! own limits and every lock hold as they do for viewers, because the devices are driven through the same functions.

use std::collections::{HashMap, VecDeque};
use std::time::Instant;

use nyamote_protocol::bridge::{BridgeMsg, EstimStep, ViewerId};
use nyamote_protocol::value::{ParamKind, Value};
use nyamote_protocol::rules::is_reserved;
use rand::seq::SliceRandom;
use rand::Rng;
use serde::{Deserialize, Serialize};

use super::games::{Auction, AuctionLive, Guess, GuessLive, Tug, TugLive};
use super::hold::Who;
use super::preg::PregCmd;
use super::kink::KinkCmd;
use crate::speech::size::Way;
use super::{Action, Engine, OscOut};
use crate::stream::{clean_text, join_code, vote_of, BodyDo, Does, Kind, Level, Past, PastBook, Platform, Ran, Shape, StreamAction, StreamEvent, StreamSettings, MAX_QUEUE};
use nyamote_protocol::kink::SwellPart;
use nyamote_protocol::rules::BREAK;

/// An event older than this is not news any more, for example after a reconnect.
const OLD: i64 = 120_000;
/// Numbers of events kept, to count each once.
const SEEN: usize = 1_000;
/// More events than this in ten seconds are left out.
const FLOOD: usize = 60;
const MAX_ALERTS: usize = 10;
const MAX_NOTES: usize = 30;
/// How long a preset or a shock holds the turn.
const SHORT: i64 = 3_000;
/// A device gets a new level this often at most.
const STEP: i64 = 200;
/// How long the wheel turns.
const SPIN: i64 = 6_000;
/// How fast the edge falls, in percent per second.
const FALL: f32 = 2.5;
/// What still comes in while they are denied brings them no closer than this.
const DENIED: f32 = 80.0;
const MAX_TOP: usize = 5;
/// People remembered for the top list and as supporters.
const MAX_GAVE: usize = 5_000;

/// A platform, as the page shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum LinkState {
    /// Type this code on the platform's page.
    Code { code: String, url: String },
    /// Allow it in the browser.
    Browser { url: String },
    Connecting,
    Connected { who: String },
    /// It tries again by itself.
    Lost,
    /// The wearer has to do something.
    Failed { why: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StreamLink {
    /// `twitch`, `joystick` or `bot`.
    pub service: &'static str,
    #[serde(flatten)]
    pub state: LinkState,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Doing {
    pub id: u32,
    pub name: String,
    pub nsfw: bool,
    /// Unix ms.
    pub started: i64,
    pub ends: i64,
    /// How many times in one, for a combo.
    pub times: u16,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Waiting {
    pub id: u32,
    pub name: String,
    pub nsfw: bool,
    pub times: u16,
}

/// How close they are, and whether every toy is still now.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct EdgeLive {
    pub level: u8,
    /// Until when, in Unix ms.
    pub denied: Option<i64>,
    /// How often they got to the top in this stream.
    pub times: u32,
}

/// The wheel turns; it stops at `win`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WheelLive {
    pub names: Vec<String>,
    pub win: usize,
}

/// A line of the top list, or the last tip.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Gave {
    pub who: String,
    pub kind: Kind,
    pub amount: u32,
    pub currency: String,
}

/// What the stream counted of the wearer since it began.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Counted {
    pub thrusts: u64,
    pub came: u32,
    pub inside: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct VoteOption {
    pub name: String,
    pub votes: u32,
}

/// Something for the alert widget.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Alert {
    pub n: u64,
    pub platform: Platform,
    pub kind: Kind,
    pub amount: u32,
    pub currency: String,
    /// Empty unless the wearer lets names show.
    pub who: String,
    /// The first action it started, or the goal that was reached.
    pub action: String,
    pub nsfw: bool,
    pub sound: Option<String>,
}

/// What happened, for the wearer's own page.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Note {
    pub at: i64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MenuLine {
    pub price: String,
    pub name: String,
    pub nsfw: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct StreamLive {
    /// Started by hand. Never on by itself.
    pub running: bool,
    /// A break: every device is still, and what waits goes on waiting.
    pub paused: bool,
    pub now: Option<Doing>,
    pub queue: Vec<Waiting>,
    pub vote: Vec<VoteOption>,
    pub alerts: Vec<Alert>,
    pub notes: Vec<Note>,
    pub goal: u32,
    /// The goal they work on now. `None`: no goal.
    pub target: Option<u32>,
    pub title: String,
    pub goal_nsfw: bool,
    /// Reaching it makes them bigger or smaller.
    pub goal_grows: bool,
    pub edge: Option<EdgeLive>,
    pub wheel: Option<WheelLive>,
    pub tug: Option<TugLive>,
    pub guess: Option<GuessLive>,
    pub auction: Option<AuctionLive>,
    /// Who gave the most of each kind, and the last one. Empty unless the wearer lets names show.
    pub top: Vec<Gave>,
    pub latest: Option<Gave>,
    pub counted: Counted,
    /// The last streams.
    pub past: Vec<Past>,
    pub sound: Option<String>,
    pub volume: u8,
    /// How often devices ran in this stream.
    pub devices: u16,
    pub links: Vec<StreamLink>,
    /// The actions a stream can start now, for the menu widget.
    pub menu: Vec<MenuLine>,
}

/// What the wearer does on the Streaming page.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum StreamCmd {
    Start,
    Stop,
    /// End what runs now; the next one starts.
    Skip,
    /// "Start" next to an action. Works without starting the stream.
    Run { id: u32 },
    /// Show the alert this would give. It starts nothing.
    Test { kind: Kind, amount: u32, #[serde(default)] text: String },
    ResetGoal,
    Break { on: bool },
    /// They finished: the clock of "How long will I last?" stops.
    Came,
    /// The one that runs beside the others ends without a winner.
    Drop { what: Beside },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Beside {
    Guess,
    Auction,
}

/// An action that waits or runs, as it is this time.
#[derive(Debug, Clone)]
pub(super) struct Job {
    pub action: StreamAction,
    pub does: Does,
    pub amount: u32,
    times: u16,
    /// It may start something NSFW.
    pub open: bool,
    /// What the tug of war came to: no rest first, and it counted already.
    pub won: bool,
}

impl Job {
    pub fn new(action: &StreamAction, amount: u32, open: bool) -> Self {
        Self { does: action.does.at(amount), action: action.clone(), amount, times: 1, open, won: false }
    }
}

#[derive(Debug, Default)]
struct Giver {
    who: String,
    /// Tips, tokens, bits and subs.
    sums: [u32; 4],
}

const PAID: [Kind; 4] = [Kind::Tip, Kind::Tokens, Kind::Bits, Kind::Sub];

/// Someone a supporter let in.
#[derive(Debug)]
struct Guest {
    viewer: ViewerId,
    by: (Platform, String),
    /// As the server lists them, once it does. After a restart of the server their number can be someone else's.
    name: Option<String>,
    from: i64,
    until: i64,
    /// Their time is over, but the server doesn't know it yet.
    due: bool,
    /// By the top tip, which works without the supporters' switch.
    won: bool,
}

#[derive(Debug, Default)]
pub(super) struct Show {
    pub live: StreamLive,
    queue: VecDeque<Job>,
    pub(super) now: Option<Job>,
    /// What the wheel stops at.
    won: Option<Job>,
    pub(super) tug: Option<Tug>,
    /// These two run beside the others.
    pub(super) guess: Option<Guess>,
    pub(super) auction: Option<Auction>,
    edge: f32,
    /// Every toy stays still until then.
    denied: Option<i64>,
    /// They have to be stopped for it.
    hush: bool,
    /// Goals reached so far.
    reached: usize,
    gave: HashMap<(Platform, String), Giver>,
    sum: Past,
    pub(super) book: PastBook,
    /// The SPS totals when the stream began.
    from: Counted,
    /// Codes of viewers who wait to be let in.
    pub(super) codes: Vec<(ViewerId, String)>,
    guests: Vec<Guest>,
    seen: VecDeque<String>,
    recent: VecDeque<i64>,
    /// The same for chat commands, so they can't crowd out what someone paid for.
    chatted: VecDeque<i64>,
    pub(super) last: HashMap<u32, i64>,
    /// Per option the presets, and what each person picked last.
    options: Vec<i64>,
    votes: HashMap<(Platform, String), usize>,
    alerts: u64,
    pub(super) clock: i64,
    stepped: i64,
}

impl Show {
    /// Chat picks a preset now.
    pub(super) fn voting(&self) -> bool {
        !self.options.is_empty()
    }
}

impl Engine {
    /// The same rule as for viewers' devices, for everything a stream does. Sleep and VRChat's Safe Mode count too. A break doesn't: it
    /// only makes everything wait.
    fn stream_may(&self) -> bool {
        self.integ.settings.streaming.enabled && self.devices_free() && !self.body_still()
    }

    /// The wearer has a break, and nothing may be felt.
    pub(super) fn on_break(&self) -> bool {
        self.show.live.paused
    }

    /// Toys stay still for now.
    pub(super) fn denied(&self) -> bool {
        self.show.denied.is_some() || self.calm_denied()
    }

    /// Toys stop with the next tick.
    #[cfg(test)]
    pub(super) fn stops_next(&self) -> bool {
        self.show.hush
    }

    /// What a kick sets off, the wearer decided for the baby; the stream needs the level for it all the same.
    fn stream_level(&self, does: &Does) -> Level {
        if !matches!(does, Does::Body { what: BodyDo::Kick }) {
            return does.level();
        }
        let (p, v) = (&self.integ.settings.adult.pregnancy.plan, &self.integ.settings.vest);
        if p.shock.kicks {
            Level::Shockers
        } else if p.feel > 0 || p.feel_vr > 0 || p.feel_ogb > 0 || (v.enabled && v.feels_kicks()) {
            Level::Devices
        } else {
            Level::Avatar
        }
    }

    pub(super) fn stream_open(&self, does: &Does) -> bool {
        self.stream_level(does) <= self.integ.settings.streaming.level
    }

    /// What the wheel may stop at: nothing the stream isn't allowed to do, nothing NSFW from an SFW platform, and no other wheel.
    fn slices(&self, does: &Does, open: bool) -> Vec<StreamAction> {
        let Does::Wheel { actions } = does else { return Vec::new() };
        let s = &self.integ.settings.streaming;
        let fine = |a: &&StreamAction| (open || !a.adult()) && !matches!(a.does, Does::Wheel { .. }) && self.stream_open(&a.does);
        actions.iter().filter_map(|id| s.action(*id)).filter(fine).cloned().collect()
    }

    /// New settings: what runs ends when it changed or went away.
    pub(super) fn stream_set(&mut self, out: &mut Vec<Action>) {
        self.integ.settings.streaming.clean();
        let s = self.integ.settings.streaming.clone();
        let mut queue = std::mem::take(&mut self.show.queue);
        queue.retain(|j| s.enabled && s.actions.contains(&j.action) && self.stream_open(&j.does));
        self.show.queue = queue;
        if self.show.now.as_ref().is_some_and(|j| !(s.enabled && s.actions.contains(&j.action) && self.stream_open(&j.does))) {
            self.stream_end(out, false);
        }
        self.games_set(&s);
        if !s.enabled {
            self.stream_over(out);
            self.show.live.links.clear();
            (self.show.denied, self.show.hush) = (None, false);
        }
        if !s.supporters.on {
            self.show.guests.iter_mut().filter(|g| !g.won).for_each(|g| g.due = true);
            self.stream_out(out, false);
        }
        let menu = s.actions.iter().filter(|a| a.on && a.when.kind != Kind::Hand && !a.name.is_empty() && self.stream_open(&a.does));
        self.show.live.menu = menu.flat_map(|a| a.menu(&s.currency).into_iter().map(|(price, name)| MenuLine { price, name, nsfw: s.adult_all(a) })).collect();
        self.show.live.sound = s.sound.clone();
        self.show.live.volume = s.volume;
        if !s.names {
            (self.show.live.top, self.show.live.latest) = (Vec::new(), None);
            self.show.live.alerts.iter_mut().for_each(|a| a.who.clear());
        } else {
            self.stream_top();
        }
        self.show.reached = s.goal.steps.iter().filter(|g| g.target <= self.show.live.goal).count();
        self.stream_goal(&s);
        self.stream_listed();
    }

    /// The goal they work on now, or the last one when all are reached.
    fn stream_goal(&mut self, s: &StreamSettings) {
        let g = s.goal.steps.get(self.show.reached).or(s.goal.steps.last()).filter(|_| s.goal.on);
        let l = &mut self.show.live;
        l.target = g.map(|g| g.target);
        l.title = g.map(|g| g.title.clone()).unwrap_or_default();
        let a = g.and_then(|g| s.action(g.action?));
        l.goal_nsfw = a.is_some_and(|a| s.adult_all(a));
        l.goal_grows = a.is_some_and(|a| matches!(a.does, Does::Grow { .. }));
    }

    /// The stream stops. What it came to is kept, without names.
    fn stream_over(&mut self, out: &mut Vec<Action>) {
        if !std::mem::take(&mut self.show.live.running) {
            return;
        }
        self.stream_break(out, false);
        self.stream_guests(out, |_| true);
        self.show.codes.clear();
        self.show.gave.clear();
        self.games_over();
        // Who gave something is only kept while the stream runs.
        self.show.live.top.clear();
        self.show.live.latest = None;
        let mut p = std::mem::take(&mut self.show.sum);
        if !p.got.is_empty() || !p.ran.is_empty() {
            p.ended = self.show.clock;
            p.ran.sort_by_key(|r| std::cmp::Reverse(r.times));
            self.show.book.add(p);
            self.show.live.past = self.show.book.list.clone();
            out.push(Action::SaveStreams(Box::new(self.show.book.clone())));
        }
        self.set_streaming();
    }

    pub fn set_past_streams(&mut self, book: PastBook) {
        self.show.live.past = book.list.clone();
        self.show.book = book;
    }

    /// A break, or its end. What runs for a while starts over after it.
    pub(super) fn stream_break(&mut self, out: &mut Vec<Action>, on: bool) {
        if on == self.show.live.paused || (on && !self.show.live.running) {
            return;
        }
        if on {
            self.stream_rest(out, true);
        }
        self.show.live.paused = on;
        self.stream_note(if on { "Break" } else { "Back from the break" }.into());
        // Their own menu shows how it is, also when the window or a word did it.
        if self.avatar.as_ref().is_some_and(|a| a.params.get(BREAK).is_some_and(|p| p.access.writable()) && a.values.get(BREAK).is_some_and(|v| (v.as_f32() != 0.0) != on)) {
            out.push(Action::Osc(OscOut::Param { name: BREAK.into(), value: Value::Bool(on) }));
        }
    }

    /// Every device stops, and what waits goes on waiting. `again`: what runs starts over after it.
    pub(super) fn stream_rest(&mut self, out: &mut Vec<Action>, again: bool) {
        let mut queue = std::mem::take(&mut self.show.queue);
        if let Some(j) = self.show.now.clone().filter(|j| again && j.does.lasts()) {
            queue.push_front(j);
        }
        let beside = (self.show.guess.take(), self.show.auction.take());
        out.extend(self.stop_toys());
        self.show.queue = queue;
        (self.show.guess, self.show.auction) = beside;
        self.stream_listed();
    }

    /// The switch in the avatar's menu, or the wearer's word (`None`: the other way round).
    pub(super) fn stream_pause(&mut self, out: &mut Vec<Action>, on: Option<bool>) {
        self.stream_break(out, on.unwrap_or(!self.show.live.paused));
    }

    pub fn stream_command(&mut self, cmd: StreamCmd) -> Vec<Action> {
        let mut out = Vec::new();
        match cmd {
            StreamCmd::Start => {
                if !self.stream_may() {
                    let why = self.stream_why();
                    self.stream_note(why.into());
                } else if !self.show.live.running {
                    let l = &mut self.show.live;
                    (l.running, l.devices, l.edge, l.counted) = (true, 0, None, Counted::default());
                    (l.top, l.latest) = (Vec::new(), None);
                    self.show.last.clear();
                    self.show.gave.clear();
                    self.show.from = self.sps_totals();
                    self.show.sum = Past { started: self.show.clock, currency: self.integ.settings.streaming.currency.clone(), ..Past::default() };
                    let waiting: Vec<_> = self.status.asks.iter().map(|a| a.viewer).collect();
                    for v in waiting {
                        self.stream_asked(v, &mut out);
                    }
                }
            }
            StreamCmd::Stop => {
                self.stream_over(&mut out);
                self.stream_quiet(&mut out);
            }
            StreamCmd::Break { on } => self.stream_break(&mut out, on),
            StreamCmd::Skip => self.stream_end(&mut out, false),
            StreamCmd::Came => self.close_came(&mut out),
            StreamCmd::Drop { what: Beside::Guess } => self.show.guess = None,
            StreamCmd::Drop { what: Beside::Auction } => self.show.auction = None,
            StreamCmd::Run { id } => {
                if let Some(a) = self.integ.settings.streaming.action(id).cloned() {
                    self.stream_queue(Job::new(&a, 0, true), false);
                }
            }
            StreamCmd::Test { kind, amount, text } => {
                let ev = StreamEvent { id: String::new(), platform: Platform::You, relayed: false, kind, amount, currency: String::new(), text, who: "Test".into(), uid: String::new(), sub: false, at: None };
                self.on_stream_event(ev, &mut out);
            }
            StreamCmd::ResetGoal => {
                (self.show.live.goal, self.show.reached) = (0, 0);
                let s = self.integ.settings.streaming.clone();
                self.stream_goal(&s);
            }
        }
        self.set_streaming();
        out
    }

    fn stream_why(&self) -> &'static str {
        if !self.integ.settings.streaming.enabled {
            "Turn on Streaming first."
        } else if !self.connected {
            "Not connected to the server."
        } else if !self.sharing {
            "Start sharing first."
        } else if self.safe_mode {
            "Safety mode is on."
        } else if self.panel_lock || self.safety != 0 {
            "The panel lock or a safety trigger is on."
        } else {
            "Not while you sleep or in VRChat's Safe Mode."
        }
    }

    pub(super) fn on_stream_link(&mut self, service: &'static str, state: Option<LinkState>) {
        let links = &mut self.show.live.links;
        links.retain(|l| l.service != service);
        if let Some(state) = state.filter(|_| self.integ.settings.streaming.enabled) {
            links.push(StreamLink { service, state });
            links.sort_by_key(|l| l.service);
        }
    }

    /// Something happened on a platform. The text only ever picks an action by its name.
    pub(super) fn on_stream_event(&mut self, ev: StreamEvent, out: &mut Vec<Action>) {
        let s = self.integ.settings.streaming.clone();
        let now = self.show.clock;
        if !s.enabled || !(self.show.live.running || ev.platform == Platform::You) {
            return;
        }
        if ev.at.is_some_and(|t| now - t > OLD) {
            return self.stream_note("Something came too late and was left out. Check your PC's clock.".into());
        }
        // Twitch itself tells it already.
        let twice = ev.relayed && ev.platform == Platform::Twitch;
        if twice && self.show.live.links.iter().any(|l| l.service == "twitch" && matches!(l.state, LinkState::Connected { .. })) {
            return;
        }
        if !ev.id.is_empty() {
            let id = format!("{:?}:{}", ev.platform, ev.id);
            if self.show.seen.contains(&id) {
                return;
            }
        }
        let open = s.nsfw.contains(&ev.platform);
        if matches!(ev.kind, Kind::Chat | Kind::Command) && self.games_chat(&ev, open) {
            return;
        }
        // Votes come before the flood guard: many people at once is the point of them, and they cost nothing.
        if matches!(ev.kind, Kind::Chat | Kind::Command) && !self.show.options.is_empty() {
            if let Some(n) = vote_of(&ev.text, self.show.options.len()) {
                if self.show.votes.len() < 20_000 {
                    self.show.votes.insert(ev.person(), n);
                    self.stream_tally();
                }
                return;
            }
        }
        if matches!(ev.kind, Kind::Chat | Kind::Hand) {
            return;
        }
        let command = ev.kind == Kind::Command;
        let join = command && (s.supporters.on || self.show.auction.is_some()) && ev.text.trim_start().get(..5).is_some_and(|t| t.eq_ignore_ascii_case("!join"));
        // A command that starts nothing is just chat, and takes nobody's place.
        if command && !join && s.started_by(&ev).is_empty() {
            return;
        }
        let recent = if command { &mut self.show.chatted } else { &mut self.show.recent };
        recent.retain(|t| (0..10_000).contains(&(now - t)));
        if recent.len() >= FLOOD {
            return;
        }
        recent.push_back(now);
        if !ev.id.is_empty() {
            self.show.seen.push_back(format!("{:?}:{}", ev.platform, ev.id));
            if self.show.seen.len() > SEEN {
                self.show.seen.pop_front();
            }
        }
        if join {
            return self.stream_join(&ev, out);
        }
        let test = ev.platform == Platform::You;
        let worth = s.worth(&ev);
        if !test {
            self.stream_got(&s, &ev, worth);
        }
        let fits = if test { Vec::new() } else { s.started_by(&ev) };
        let (go, held): (Vec<_>, Vec<_>) = fits.into_iter().cloned().partition(|a| open || !a.adult());
        if !held.is_empty() {
            self.stream_note(format!("{}: this platform is SFW.", held[0].title()));
        }
        // Held back, a command shows no alert.
        if go.is_empty() && ev.kind == Kind::Command {
            return;
        }
        let first = go.first().cloned();
        for a in &go {
            self.stream_queue(Job::new(a, worth, open), false);
        }
        if !test && !s.foreign(&ev) {
            self.games_tip(&ev, open);
        }
        self.stream_alert(Alert {
            n: 0,
            platform: ev.platform,
            kind: ev.kind,
            amount: ev.amount,
            currency: clean_text(&ev.currency, 6),
            who: if s.names { crate::vore::clean_name(&ev.who) } else { String::new() },
            nsfw: first.as_ref().is_some_and(|a| s.adult_all(a)),
            sound: first.as_ref().and_then(|a| a.sound.clone()),
            action: first.map(|a| a.title().to_owned()).unwrap_or_default(),
        });
        // A goal from an SFW platform must not start something NSFW, so then nothing of it counts.
        if !test && s.goal.on && s.goal.kind == ev.kind && !s.foreign(&ev) && (open || !s.goal_adult()) {
            self.show.live.goal = self.show.live.goal.saturating_add(worth);
            self.stream_reach(&s, ev.platform, open);
        }
    }

    fn stream_alert(&mut self, a: Alert) {
        self.show.alerts += 1;
        let alerts = &mut self.show.live.alerts;
        alerts.push(Alert { n: self.show.alerts, ..a });
        let extra = alerts.len().saturating_sub(MAX_ALERTS);
        alerts.drain(..extra);
    }

    /// Every goal reached now starts its action, and the next one shows.
    fn stream_reach(&mut self, s: &StreamSettings, platform: Platform, open: bool) {
        while let Some(g) = s.goal.steps.get(self.show.reached).filter(|g| g.target <= self.show.live.goal) {
            self.show.reached += 1;
            let title = if g.title.is_empty() { "Goal".to_owned() } else { g.title.clone() };
            self.stream_note(format!("Goal reached: {title}"));
            let a = g.action.and_then(|id| s.action(id));
            self.stream_alert(Alert {
                n: 0,
                platform,
                kind: Kind::Hand,
                amount: g.target,
                currency: String::new(),
                who: String::new(),
                nsfw: a.is_some_and(|a| s.adult_all(a)),
                sound: a.and_then(|a| a.sound.clone()),
                action: title,
            });
            if let Some(a) = a {
                self.stream_queue(Job::new(a, 0, open), false);
            }
        }
        self.stream_goal(s);
    }

    /// Count it for the summary, the top list and who is a supporter.
    fn stream_got(&mut self, s: &StreamSettings, ev: &StreamEvent, worth: u32) {
        if ev.kind != Kind::Command && !s.foreign(ev) {
            let got = &mut self.show.sum.got;
            match got.iter_mut().find(|g| g.0 == ev.kind) {
                Some(g) => g.1 = g.1.saturating_add(worth),
                None => got.push((ev.kind, worth)),
            }
        }
        let who = crate::vore::clean_name(&ev.who);
        let Some(n) = PAID.iter().position(|k| *k == ev.kind).filter(|_| !who.is_empty()) else { return };
        let key = ev.person();
        if self.show.gave.len() < MAX_GAVE || self.show.gave.contains_key(&key) {
            let g = self.show.gave.entry(key).or_default();
            g.who = who.clone();
            // Another currency makes a supporter too, but can't be added up.
            if !s.foreign(ev) {
                g.sums[n] = g.sums[n].saturating_add(worth);
            }
        }
        if s.names {
            self.show.live.latest = Some(Gave { who, kind: ev.kind, amount: ev.amount, currency: clean_text(&ev.currency, 6) });
            self.stream_top();
        }
    }

    fn stream_top(&mut self) {
        let currency = &self.integ.settings.streaming.currency;
        let mut top = Vec::new();
        for (n, kind) in PAID.into_iter().enumerate() {
            let mut all: Vec<_> = self.show.gave.values().filter(|g| g.sums[n] > 0).map(|g| (g.sums[n], &g.who)).collect();
            all.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
            top.extend(all.into_iter().take(MAX_TOP).map(|(amount, who)| Gave { who: who.clone(), kind, amount, currency: if kind == Kind::Tip { currency.clone() } else { String::new() } }));
        }
        self.show.live.top = top;
    }

    /// Someone waits to be let in: they get a code that a supporter can type in the chat.
    pub(super) fn stream_asked(&mut self, viewer: ViewerId, out: &mut Vec<Action>) {
        if !self.show.live.running || !(self.integ.settings.streaming.supporters.on || self.show.auction.is_some()) {
            return;
        }
        let mut code = String::new();
        while code.is_empty() || self.show.codes.iter().any(|c| c.1 == code) {
            code = format!("{:04}", rand::thread_rng().gen_range(0..10_000));
        }
        let waiting = &self.status.asks;
        self.show.codes.retain(|c| c.0 != viewer && waiting.iter().any(|a| a.viewer == c.0));
        self.show.codes.push((viewer, code.clone()));
        self.server(out, BridgeMsg::AskCode { viewer, code });
    }

    /// `!join 1234` from a subscriber, or from someone who gave something in this stream. One guest each at a time.
    fn stream_join(&mut self, ev: &StreamEvent, out: &mut Vec<Action>) {
        let Some(code) = join_code(&ev.text) else { return };
        let by = ev.person();
        let won = self.show.auction.as_ref().and_then(|a| a.won_by(&by));
        let supports = self.integ.settings.streaming.supporters.on && (ev.sub || self.show.gave.contains_key(&by));
        if by.1.is_empty() || !(won.is_some() || supports) || !self.stream_may() {
            return;
        }
        let Some(viewer) = self.show.codes.iter().find(|c| c.1 == code).map(|c| c.0).filter(|v| self.status.asks.iter().any(|a| a.viewer == *v)) else { return };
        // Who left again makes room for the next one.
        let (now, there) = (self.show.clock, &self.status.viewers);
        let minutes = won.unwrap_or(self.integ.settings.streaming.supporters.minutes);
        self.show.guests.retain(|g| g.due || there.iter().any(|v| v.id == g.viewer) || now - g.from < 30_000);
        if won.is_none() && self.show.guests.iter().any(|g| g.by == by && !g.due) {
            return;
        }
        self.show.codes.retain(|c| c.0 != viewer);
        self.show.guests.push(Guest { viewer, by, name: None, from: now, until: now + i64::from(minutes) * 60_000, due: false, won: won.is_some() });
        if won.is_some() {
            self.show.auction = None;
        }
        self.status.asks.retain(|a| a.viewer != viewer);
        // The server ends it too, should this bridge be gone by then.
        self.server(out, BridgeMsg::AskReply { viewer, admit: true, always: false, minutes: Some(minutes.into()) });
        self.stream_note(if won.is_some() { "The top tip came onto your panel." } else { "A supporter came onto your panel." }.into());
    }

    /// Their time is over. They can ask again.
    fn stream_guests(&mut self, out: &mut Vec<Action>, over: impl Fn(i64) -> bool) {
        for g in &mut self.show.guests {
            g.due |= over(g.until);
        }
        self.stream_out(out, false);
    }

    /// The server's list of who is there, also the first one after the connection was gone.
    pub(super) fn stream_there(&mut self, out: &mut Vec<Action>) {
        for g in self.show.guests.iter_mut().filter(|g| g.name.is_none()) {
            g.name = self.status.viewers.iter().find(|v| v.id == g.viewer).map(|v| v.name.clone());
        }
        self.stream_out(out, true);
    }

    /// Guests whose time is over have to go. Without a connection they stay on the list until the server can hear it.
    fn stream_out(&mut self, out: &mut Vec<Action>, listed: bool) {
        if !self.connected || !self.show.guests.iter().any(|g| g.due) {
            return;
        }
        let (due, mut stay): (Vec<_>, Vec<_>) = std::mem::take(&mut self.show.guests).into_iter().partition(|g| g.due);
        for g in due {
            let there = self.status.viewers.iter().find(|v| v.id == g.viewer);
            match (&g.name, there) {
                (None, _) => out.extend(self.kick(g.viewer, false, None)),
                (Some(name), Some(v)) if *name == v.name => out.extend(self.kick(g.viewer, false, None)),
                (Some(_), None) if !listed => stay.push(g),
                _ => {}
            }
        }
        self.show.guests = stay;
    }

    /// Put it in line. `first`: before everything else, for what the wheel picked.
    pub(super) fn stream_queue(&mut self, j: Job, first: bool) {
        let name = j.action.title();
        if !self.stream_may() {
            let why = self.stream_why();
            return self.stream_note(format!("{name}: {why}"));
        }
        if !self.stream_open(&j.does) {
            return self.stream_note(format!("{name}: your stream isn't allowed to do this."));
        }
        if let Does::Deny { secs } = j.does {
            if self.show.live.paused {
                return;
            }
            self.stream_deny(secs);
            self.stream_ran(&j);
            return self.stream_note(j.action.title().into());
        }
        if j.does.beside() {
            return self.games_begin(j);
        }
        let id = j.action.id;
        // One tug of war at a time: a tip that would start it again only pulls.
        if matches!(j.does, Does::Tug { .. }) && self.show.now.iter().chain(&self.show.queue).any(|w| w.action.id == id) {
            return;
        }
        if self.show.now.as_ref().is_some_and(|n| n.action.id == id) {
            if let Does::Edge { rise, deny_s, .. } = j.does {
                self.stream_edge(rise, deny_s, &j);
                return self.stream_ran(&j);
            }
            if j.action.combo && self.stream_more(&j) {
                return;
            }
        } else if j.action.combo {
            if let Some(w) = self.show.queue.iter_mut().find(|w| w.action.id == id) {
                if w.does.more(&j.does) {
                    (w.times, w.amount) = (w.times.saturating_add(1), w.amount.saturating_add(j.amount));
                    return self.stream_listed();
                }
            }
        }
        if self.show.queue.len() >= MAX_QUEUE {
            return self.stream_note(format!("{name}: too many are waiting."));
        }
        if first { self.show.queue.push_front(j) } else { self.show.queue.push_back(j) }
        self.stream_listed();
    }

    /// The same again while it runs: a combo. `false`: it has to wait its turn after all.
    fn stream_more(&mut self, j: &Job) -> bool {
        let device = self.stream_level(&j.does) > Level::Avatar;
        let full = self.show.live.devices >= self.integ.settings.streaming.most_devices;
        let (Some(now), Some(d)) = (self.show.now.as_mut(), self.show.live.now.as_mut()) else { return false };
        if (device && full) || !now.does.more(&j.does) {
            return false;
        }
        let secs = match now.does {
            Does::Control { secs, .. } | Does::Toys { secs, .. } | Does::Pattern { secs, .. } | Does::Sweat { secs, .. } | Does::Vest { secs, .. } | Does::Estim { secs, .. } => secs,
            _ => return false,
        };
        now.times = now.times.saturating_add(1);
        (d.times, d.ends) = (now.times, d.started + i64::from(secs) * 1000);
        self.show.live.devices += u16::from(device);
        self.stream_ran(j);
        true
    }

    /// Every toy stops now and stays still.
    pub(super) fn stream_deny(&mut self, secs: u16) {
        let until = self.show.clock + i64::from(secs) * 1000;
        self.show.denied = Some(self.show.denied.map_or(until, |d| d.max(until)));
        self.show.hush = true;
        self.stream_edge_live();
    }

    /// One more tip brings them closer. A bigger one more: twice the amount counts twice.
    fn stream_edge(&mut self, rise: u8, deny_s: u16, j: &Job) {
        let times = (j.amount / j.action.when.min.max(1)).clamp(1, 100);
        self.show.edge += f32::from(rise) * times as f32;
        if self.show.denied.is_some() {
            self.show.edge = self.show.edge.min(DENIED);
        } else if self.show.edge >= 100.0 {
            self.show.edge = 0.0;
            self.show.live.edge.get_or_insert_with(EdgeLive::default).times += 1;
            self.stream_deny(deny_s);
        }
        self.stream_edge_live();
    }

    fn stream_edge_live(&mut self) {
        let e = self.show.live.edge.get_or_insert_with(EdgeLive::default);
        (e.level, e.denied) = (self.show.edge.round() as u8, self.show.denied);
    }

    /// For the summary.
    pub(super) fn stream_ran(&mut self, j: &Job) {
        if !self.show.live.running {
            return;
        }
        let (name, kind) = (j.action.title(), j.action.when.kind);
        let ran = &mut self.show.sum.ran;
        let room = ran.len() < 100;
        match ran.iter_mut().find(|r| r.name == name && r.kind == kind) {
            Some(r) => (r.times, r.amount) = (r.times + u32::from(j.times), r.amount.saturating_add(j.amount)),
            None if room => ran.push(Ran { name: name.into(), times: j.times.into(), kind, amount: j.amount }),
            None => {}
        }
    }

    fn sps_totals(&self) -> Counted {
        let b = &self.sps.book;
        let now = b.now.as_ref().map(|n| &n.sum);
        Counted {
            thrusts: b.total.thrusts + now.map_or(0, |n| n.thrusts),
            came: b.total.came + now.map_or(0, |n| n.came),
            inside: b.total.creampies + now.map_or(0, |n| n.creampies),
        }
    }

    pub(super) fn stream_note(&mut self, text: String) {
        let at = self.show.clock;
        let notes = &mut self.show.live.notes;
        if notes.last().is_some_and(|n| n.text == text && at - n.at < 5_000) {
            return;
        }
        notes.push(Note { at, text });
        let extra = notes.len().saturating_sub(MAX_NOTES);
        notes.drain(..extra);
    }

    fn stream_listed(&mut self) {
        let s = &self.integ.settings.streaming;
        self.show.live.queue = self.show.queue.iter().map(|j| Waiting { id: j.action.id, name: j.action.title().into(), nsfw: s.adult_all(&j.action), times: j.times }).collect();
    }

    fn stream_tally(&mut self) {
        for (n, o) in self.show.live.vote.iter_mut().enumerate() {
            o.votes = self.show.votes.values().filter(|v| **v == n).count() as u32;
        }
    }

    /// Everything the stream started ends now, and what waits is forgotten. Part of [`Engine::stop_toys`].
    pub(super) fn stream_quiet(&mut self, out: &mut Vec<Action>) {
        self.show.queue.clear();
        (self.show.guess, self.show.auction) = (None, None);
        self.stream_end(out, false);
        (self.show.denied, self.show.hush) = (None, false);
        if self.show.live.edge.is_some() {
            self.stream_edge_live();
        }
        self.stream_listed();
        // Also when the bridge closes, because then no tick comes any more.
        if !self.sharing {
            self.stream_over(out);
        }
    }

    /// Every toy to zero, whoever moved it.
    pub(super) fn stream_still(&mut self, out: &mut Vec<Action>) {
        for (toy, function) in std::mem::take(&mut self.integ.toy_levels).into_keys() {
            out.push(Action::Toy { toy, function, level: 0.0 });
        }
    }

    fn stream_end(&mut self, out: &mut Vec<Action>, done: bool) {
        let Some(j) = self.show.now.take() else { return };
        self.show.live.now = None;
        match &j.does {
            Does::Toys { .. } | Does::Pattern { .. } => self.stream_still(out),
            Does::Sweat { .. } => self.sweat.push = 0.0,
            Does::Edge { .. } => {
                self.stream_still(out);
                self.show.edge = 0.0;
                self.stream_edge_live();
            }
            Does::Tug { strength, deny_s, .. } => {
                self.stream_still(out);
                self.tug_end(&j, *strength, *deny_s, done);
            }
            Does::Wheel { .. } => {
                self.show.live.wheel = None;
                let won = self.show.won.take();
                // The settings may have changed while it turned.
                if let Some(w) = won.filter(|w| done && self.integ.settings.streaming.actions.contains(&w.action)) {
                    self.stream_queue(w, true);
                }
            }
            Does::Estim { channel, .. } => out.extend(self.on_estim_stop(Some(*channel))),
            Does::Vote { .. } => {
                let options = std::mem::take(&mut self.show.options);
                self.show.votes.clear();
                let votes = std::mem::take(&mut self.show.live.vote);
                let best = votes.iter().map(|v| v.votes).max().filter(|m| *m > 0);
                let won = votes.iter().position(|v| Some(v.votes) == best).filter(|_| done);
                if let Some(look) = won.and_then(|n| options.get(n)) {
                    out.extend(self.use_look(*look));
                }
            }
            _ => {}
        }
        self.stream_give_back(out);
    }

    /// Controls the stream moved get the wearer's own value again.
    fn stream_give_back(&mut self, out: &mut Vec<Action>) {
        // Without its parameters yet nothing can be given back, and it must not be forgotten.
        let Some(a) = self.avatar.as_mut().filter(|a| !a.params.is_empty()) else { return };
        for (name, value) in self.holds.back(Who::Stream, a, out, |_| true) {
            self.pending.insert(name, value);
        }
    }

    pub(super) fn stream_tick(&mut self, out: &mut Vec<Action>, now: i64) {
        self.show.clock = now;
        if self.show.live.running && (!self.sharing || self.safe_mode) {
            self.stream_over(out);
        }
        if !self.stream_may() && (self.show.now.is_some() || !self.show.queue.is_empty() || self.show.denied.is_some()) {
            self.stream_quiet(out);
        }
        self.stream_guests(out, |until| now >= until);
        self.games_tick(out, now);
        if self.show.live.running {
            let (all, from) = (self.sps_totals(), self.show.from);
            // The wearer may reset the stats meanwhile.
            self.show.live.counted = Counted { thrusts: all.thrusts.saturating_sub(from.thrusts), came: all.came.saturating_sub(from.came), inside: all.inside.saturating_sub(from.inside) };
        }
        if std::mem::take(&mut self.show.hush) {
            self.stream_still(out);
        }
        // The second is for a clock that was set back.
        if self.show.denied.is_some_and(|until| now >= until || until - now > 1000 * i64::from(crate::stream::MAX_DENY_S)) {
            self.show.denied = None;
            self.stream_edge_live();
        }
        if let Some(d) = self.show.live.now.clone() {
            // The second is for a clock that was set back.
            if now >= d.ends || now < d.started {
                self.stream_end(out, true);
            } else {
                self.stream_step(out, &d, now);
            }
        } else {
            self.stream_give_back(out);
            if self.show.live.paused || self.caring() {
                return;
            }
            let (last, denied) = (&self.show.last, self.denied());
            // Toys wait until they may move again.
            let cool = |j: &Job| {
                (j.won || last.get(&j.action.id).is_none_or(|t| !(0..i64::from(j.action.cooldown_s) * 1000).contains(&(now - t)))) && !(denied && matches!(j.does, Does::Toys { .. } | Does::Pattern { .. } | Does::Edge { .. } | Does::Tug { .. }))
            };
            if let Some(a) = self.show.queue.iter().position(cool).and_then(|n| self.show.queue.remove(n)) {
                self.stream_listed();
                self.stream_begin(out, a, now);
            }
        }
    }

    fn stream_begin(&mut self, out: &mut Vec<Action>, j: Job, now: i64) {
        // The baby's kicks may have got a new job while this one waited.
        if !self.stream_open(&j.does) {
            return;
        }
        let device = self.stream_level(&j.does) > Level::Avatar && !j.won;
        let name = j.action.title().to_owned();
        if device && self.show.live.devices >= self.integ.settings.streaming.most_devices {
            return self.stream_note(format!("{name}: devices ran as often as you allow for one stream."));
        }
        match self.stream_do(out, &j, now) {
            Err(why) => self.stream_note(format!("{name}: {why}")),
            Ok(ms) => {
                self.show.last.insert(j.action.id, now);
                self.show.live.devices += u16::from(device);
                self.show.stepped = now;
                let nsfw = self.integ.settings.streaming.adult_all(&j.action);
                self.show.live.now = Some(Doing { id: j.action.id, name: name.clone(), nsfw, started: now, ends: now + ms, times: j.times });
                if !j.won {
                    self.stream_note(if j.times > 1 { format!("{name} ×{}", j.times) } else { name });
                    self.stream_ran(&j);
                }
                self.show.now = Some(j);
            }
        }
    }

    /// Do it, and for how many ms it holds the turn.
    fn stream_do(&mut self, out: &mut Vec<Action>, j: &Job, now: i64) -> Result<i64, &'static str> {
        let does = &j.does;
        let worn = |e: &Engine, look: i64| e.status.looks.iter().find(|l| l.id == look).map(|l| l.name.clone());
        let secs = |s: u16| i64::from(s) * 1000;
        match does {
            Does::Control { param, value, secs: s } => {
                if is_reserved(param) || self.blocked(param) || self.vore_holds(param) || self.bond_holds(param) || self.milk_has(param) || self.held_by(param) == Some(Who::Rehearsal) {
                    return Err("this control is in use by something else.");
                }
                let Some(av) = self.avatar.as_mut() else { return Err("no avatar.") };
                let Some(kind) = av.params.get(param).filter(|p| p.access.writable()).map(|p| p.kind) else { return Err("this avatar doesn't have it.") };
                if !av.values.contains_key(param) {
                    return Err("its value isn't known yet.");
                }
                let v = if kind == ParamKind::Float { value.clamp(-1.0, 1.0) } else { value.clamp(0.0, 255.0) };
                self.holds.set(Who::Stream, av, out, param, |_| v, now);
                let shown = av.values[param];
                self.pending.insert(param.clone(), shown);
                Ok(secs(*s))
            }
            Does::Preset { look } => {
                worn(self, *look).ok_or("this preset is for another avatar.")?;
                out.extend(self.use_look(*look));
                Ok(SHORT)
            }
            Does::Dice => {
                let look = self.status.looks.choose(&mut rand::thread_rng()).map(|l| l.id).ok_or("this avatar has no presets.")?;
                out.extend(self.use_look(look));
                Ok(SHORT)
            }
            Does::Vote { looks, secs: s } => {
                let found: Vec<_> = looks.iter().filter_map(|l| Some((*l, worn(self, *l)?))).collect();
                if found.len() < 2 {
                    return Err("a vote needs two presets of this avatar.");
                }
                self.show.votes.clear();
                self.show.options = found.iter().map(|f| f.0).collect();
                self.show.live.vote = found.into_iter().map(|(_, name)| VoteOption { name, votes: 0 }).collect();
                Ok(secs(*s))
            }
            Does::Toys { shape, strength, secs: s } => {
                if self.status.integrations.toys.is_empty() {
                    return Err("no toy is connected.");
                }
                self.stream_toys(out, *shape, *strength, 0.0, f32::from(*s));
                Ok(secs(*s))
            }
            Does::Pattern { pattern, strength, secs: s } => {
                if self.status.integrations.toys.is_empty() {
                    return Err("no toy is connected.");
                }
                let level = self.pattern_shape(*pattern).ok_or("that pattern is gone.")?.at(0);
                self.stream_level_all(out, level * f32::from(*strength) / 100.0);
                Ok(secs(*s))
            }
            Does::Sweat { amount, secs: s } => {
                if !self.integ.settings.sweat.enabled {
                    return Err("turn on Sweat first.");
                }
                if self.sweat.live.param.is_none() {
                    return Err("this avatar can't sweat.");
                }
                self.sweat.push = f64::from(*amount) / 100.0;
                Ok(secs(*s))
            }
            Does::Heat { minutes } => {
                if !self.integ.settings.adult.kink.is(|k| k.heat.on) {
                    return Err("heat is off in your kinks.");
                }
                self.kink.heat_for = Some((now, now + i64::from(*minutes) * 60_000));
                Ok(SHORT)
            }
            // It was made into toys already.
            Does::Levels { .. } => Err("it has no steps."),
            Does::Edge { rise, deny_s, secs: s, .. } => {
                if self.status.integrations.toys.is_empty() {
                    return Err("no toy is connected.");
                }
                self.show.edge = 0.0;
                self.stream_edge(*rise, *deny_s, j);
                Ok(secs(*s))
            }
            // At once, see `stream_queue`.
            Does::Deny { .. } | Does::Guess { .. } | Does::Auction { .. } => Err("not now."),
            Does::Tug { secs: s, .. } => {
                if self.status.integrations.toys.is_empty() {
                    return Err("no toy is connected.");
                }
                self.show.tug = Some(Tug::default());
                Ok(secs(*s))
            }
            Does::Body { what } => {
                self.stream_body(out, *what)?;
                Ok(SHORT)
            }
            Does::Grow { smaller, steps, .. } => {
                if !self.integ.settings.height.enabled {
                    return Err("turn on Height first.");
                }
                let way = if *smaller { Way::Smaller } else { Way::Bigger };
                if self.grow_by(out, *steps, way, super::height::Cause::Stream { nsfw: j.open }) { Ok(SHORT) } else { Err("your height can't go further that way.") }
            }
            Does::Wheel { .. } => {
                let all = self.slices(does, j.open);
                if all.len() < 2 {
                    return Err("the wheel needs two actions that may run now.");
                }
                let win = rand::thread_rng().gen_range(0..all.len());
                self.show.live.wheel = Some(WheelLive { names: all.iter().map(|a| a.title().to_owned()).collect(), win });
                self.show.won = Some(Job::new(&all[win], 0, j.open));
                Ok(SPIN)
            }
            Does::Vest { strength, secs: s } => {
                let touch = self.stream_vest(*strength);
                if touch.is_empty() {
                    return Err("no vest is connected.");
                }
                out.extend(touch);
                Ok(secs(*s))
            }
            Does::Estim { channel, strength, secs: s } => {
                if self.estim_cap(*channel).is_none() {
                    return Err("the e-stim box isn't connected.");
                }
                // One slow breath, again and again.
                let wave = (0..80).map(|n| EstimStep(30, (50.0 - 50.0 * (n as f32 * std::f32::consts::TAU / 80.0).cos()) as u8)).collect();
                out.extend(self.on_estim_strength(*channel, *strength));
                out.extend(self.on_estim_wave(*channel, wave));
                Ok(secs(*s))
            }
            Does::Shock { shocker, action, intensity, ms } => {
                let sent = self.on_shock(shocker.clone(), *action, *intensity, *ms, Instant::now());
                let Some(took) = sent.iter().find_map(|a| if let Action::Shock { duration_ms, .. } = a { Some(*duration_ms) } else { None }) else {
                    return Err("your shocker settings don't allow it now.");
                };
                out.extend(sent);
                // The next one waits until this one is over.
                Ok(i64::from(took) + SHORT)
            }
        }
    }

    fn stream_body(&mut self, out: &mut Vec<Action>, what: BodyDo) -> Result<(), &'static str> {
        let kinks = self.integ.settings.adult.kink.clone();
        let part = match what {
            BodyDo::Kick => {
                if !self.running() || !self.status.integrations.pregnancy.as_ref().is_some_and(|p| p.pregnant) {
                    return Err("you aren't pregnant.");
                }
                out.extend(self.preg_command(PregCmd::Kick));
                return Ok(());
            }
            BodyDo::Milk => {
                if !kinks.is(|k| k.milk.on) {
                    return Err("milk is off in your kinks.");
                }
                out.extend(self.kink_command(KinkCmd::Milk));
                return Ok(());
            }
            BodyDo::Tickle => return self.soles_stream().then_some(()).ok_or("tickling is off in your kinks."),
            BodyDo::Belly => SwellPart::Belly,
            BodyDo::Breasts => SwellPart::Breasts,
            BodyDo::Balls => SwellPart::Balls,
        };
        if !kinks.is(|k| k.swell.on) || !kinks.swell.has(part) {
            return Err("this doesn't swell in your kinks.");
        }
        out.extend(self.kink_command(KinkCmd::Swell { part }));
        Ok(())
    }

    fn stream_step(&mut self, out: &mut Vec<Action>, d: &Doing, now: i64) {
        if (0..STEP).contains(&(now - self.show.stepped)) {
            return;
        }
        let Some(does) = self.show.now.as_ref().map(|j| j.does.clone()) else { return };
        let t = (now - d.started) as f32 / 1000.0;
        match does {
            Does::Toys { shape, strength, secs } => self.stream_toys(out, shape, strength, t, f32::from(secs)),
            Does::Pattern { pattern, strength, .. } => {
                let level = self.pattern_shape(pattern).map_or(0.0, |p| p.at(now - d.started));
                self.stream_level_all(out, level * f32::from(strength) / 100.0);
            }
            Does::Edge { strength, .. } if self.show.denied.is_none() => {
                let past = ((now - self.show.stepped) as f32 / 1000.0).clamp(0.0, 1.0);
                self.show.edge = (self.show.edge - FALL * past).max(0.0);
                self.stream_edge_live();
                self.stream_toys(out, Shape::Steady, (f32::from(strength) * self.show.edge / 100.0) as u8, t, 1.0);
            }
            Does::Tug { strength, .. } => {
                if self.show.tug.as_ref().is_some_and(Tug::over) {
                    return self.stream_end(out, true);
                }
                let part = self.show.tug.as_ref().map_or(0.0, Tug::part);
                self.stream_toys(out, Shape::Steady, (f32::from(strength) * part) as u8, t, 1.0);
            }
            // A touch fades by itself, so it is made again.
            Does::Vest { strength, .. } => out.extend(self.stream_vest(strength)),
            _ => {}
        }
        self.show.stepped = now;
    }

    fn stream_vest(&mut self, strength: u8) -> Vec<Action> {
        self.on_vest_touch(vec![0, 1, 2, 3, 4, 5, 6, 7], strength)
    }

    fn stream_toys(&mut self, out: &mut Vec<Action>, shape: Shape, strength: u8, t: f32, total: f32) {
        self.stream_level_all(out, shape.at(t, total) * f32::from(strength) / 100.0);
    }

    fn stream_level_all(&mut self, out: &mut Vec<Action>, level: f32) {
        let all: Vec<_> = self.status.integrations.toys.iter().flat_map(|t| (0..t.functions.len()).map(|f| (t.id.clone(), f as u8))).collect();
        for (toy, f) in all {
            out.extend(self.on_toy_level(toy, f, level));
        }
    }
}

/// The running side of the Streaming page.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct StreamSide {
    /// Whether the widgets are up; `Some(false)` when another program uses their port.
    pub widgets: Option<bool>,
    /// This build can sign in there.
    pub twitch: bool,
    pub joystick: bool,
    pub signed_in: Vec<&'static str>,
    /// Streamer.bot's password is kept.
    pub password: bool,
}

impl Engine {
    /// What the stream does now.
    #[cfg(test)]
    pub(super) fn show_does(&self) -> Option<&Does> {
        self.show.now.as_ref().map(|j| &j.does)
    }

    pub fn stream_settings(&self) -> crate::stream::StreamSettings {
        self.integ.settings.streaming.clone()
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::tests::{desc_with, ready, AV};
    use super::*;
    use crate::engine::OscOut;
    use crate::integrations::coyote::EstimCmd;
    use crate::integrations::vest::{VestCmd, VestLink};
    use crate::integrations::{Event, IntegrationSettings, ShockerCaps, ToySource};
    use crate::stream::tests::event;
    use crate::stream::{StreamSettings, When};
    use crate::engine::Link;
    use nyamote_protocol::bridge::{EstimLive, LookInfo, ServerMsg, ShockAction, StopReason, Toy, ViewerInfo};

    pub struct Rig {
        pub e: Engine,
        pub now: i64,
    }

    pub fn act(id: u32, kind: Kind, does: Does) -> StreamAction {
        StreamAction { id, name: format!("Act {id}"), when: When { kind, min: 1, ..When::default() }, does, cooldown_s: 0, ..StreamAction::default() }
    }

    pub fn hat(id: u32, kind: Kind) -> StreamAction {
        act(id, kind, Does::Control { param: "Hat".into(), value: 1.0, secs: 10 })
    }

    pub const TOYS: Does = Does::Toys { shape: Shape::Steady, strength: 100, secs: 10 };

    fn zap() -> Does {
        Does::Shock { shocker: "sh1".into(), action: ShockAction::Shock, intensity: 100, ms: 30_000 }
    }

    impl Rig {
        /// Everything is connected and the stream runs.
        pub fn new(level: Level, actions: Vec<StreamAction>) -> Self {
            let mut e = ready();
            let mut s = IntegrationSettings::default();
            s.adult.openshock.enabled = true;
            s.adult.openshock.token = Some("t".into());
            s.adult.openshock.shockers.insert("sh1".into(), ShockerCaps { exposed: true, shock_enabled: true, max_intensity: 30, max_duration_ms: 1000, ..ShockerCaps::default() });
            s.adult.toys.enabled = true;
            s.adult.toys.max_level = 50;
            s.adult.coyote.enabled = true;
            s.adult.coyote.max = [40, 0];
            s.vest.enabled = true;
            s.streaming = StreamSettings { enabled: true, level, actions, nsfw: [Platform::Twitch].into(), ..StreamSettings::default() };
            e.set_integrations(s);
            for ev in [
                Event::ShockersFound(vec![("sh1".into(), "Collar".into())]),
                Event::Toys { source: ToySource::Intiface, toys: vec![Toy { id: "bp:0".into(), name: "Toy".into(), functions: vec!["Vibrate".into()] }] },
                Event::Estim(Some(EstimLive::default())),
                Event::Vest(VestLink::Ready),
            ] {
                e.on_integration(ev, Instant::now());
            }
            e.on_server(ServerMsg::Looks { list: (1..=3).map(|id| LookInfo { id, name: format!("Look {id}"), panel: "Main".into() }).collect() }, Instant::now());
            e.set_sharing(true, StopReason::Wearer);
            let mut r = Self { e, now: 1_798_538_400_000 };
            r.wait(1);
            r.e.stream_command(StreamCmd::Start);
            assert!(r.live().running);
            r
        }

        pub fn live(&self) -> &StreamLive {
            &self.e.show.live
        }

        pub fn wait(&mut self, ms: i64) -> Vec<Action> {
            let mut out = Vec::new();
            let until = self.now + ms;
            while self.now < until {
                self.now = (self.now + 50).min(until);
                self.e.stream_tick(&mut out, self.now);
            }
            out
        }

        pub fn say(&mut self, ev: StreamEvent) -> Vec<Action> {
            self.e.on_integration(Event::Stream(ev), Instant::now());
            self.wait(100)
        }

        pub fn hat(&self) -> bool {
            self.e.avatar_value("Hat") == Some(Value::Bool(true))
        }
    }

    fn sent(out: &[Action], name: &str) -> Vec<Value> {
        out.iter().filter_map(|a| if let Action::Osc(OscOut::Param { name: n, value }) = a { (n == name).then_some(*value) } else { None }).collect()
    }

    pub fn toy(out: &[Action]) -> Vec<f32> {
        out.iter().filter_map(|a| if let Action::Toy { level, .. } = a { Some(*level) } else { None }).collect()
    }

    fn shocks(out: &[Action]) -> Vec<(u8, u16)> {
        out.iter().filter_map(|a| if let Action::Shock { intensity, duration_ms, .. } = a { Some((*intensity, *duration_ms)) } else { None }).collect()
    }

    #[test]
    fn a_saved_pattern_plays_on_the_toys() {
        use nyamote_protocol::bridge::PatternShape;
        let mut r = Rig::new(Level::Devices, vec![act(1, Kind::Follow, Does::Pattern { pattern: 7, strength: 50, secs: 4 })]);
        assert!(toy(&r.say(event(Kind::Follow, 1))).is_empty(), "not known yet");
        r.wait(5_000);
        r.e.on_server(ServerMsg::Patterns { list: vec![PatternShape { id: 7, name: "Hill".into(), ms: 2_000, steps: vec![0, 100] }] }, Instant::now());
        r.say(event(Kind::Follow, 1));
        let v = toy(&r.wait(4_500));
        // Half of it, under the wearer's maximum of 50.
        assert!(v.iter().all(|l| *l <= 0.25) && v.contains(&0.25) && v.last() == Some(&0.0), "{v:?}");
        assert!(v.iter().filter(|l| **l > 0.0).count() < v.len());
    }

    #[test]
    fn sweat_is_sfw_and_heat_ends() {
        let mut r = Rig::new(Level::Avatar, vec![act(1, Kind::Follow, Does::Sweat { amount: 80, secs: 60 }), act(2, Kind::Raid, Does::Heat { minutes: 2 })]);
        assert!(!r.e.integrations().streaming.actions[0].adult() && r.e.integrations().streaming.actions[1].adult());
        let mut s = r.e.integrations().clone();
        (s.sweat.enabled, s.adult.kink.enabled, s.adult.kink.heat.on) = (true, true, true);
        s.sweat.param = "Shine".into();
        r.e.set_integrations(s);
        r.e.on_avatar(desc_with(&[("Shine", ParamKind::Float)]));
        r.e.on_param("Shine", Value::Float(0.0));
        r.say(event(Kind::Follow, 1));
        let run = |r: &mut Rig, secs: i64| {
            for _ in 0..secs * 20 {
                r.now += 50;
                r.e.sps_tick(r.now);
            }
        };
        run(&mut r, 40);
        assert!(r.e.avatar_value("Shine").unwrap().as_f32() > 0.3);
        run(&mut r, 25);
        assert_eq!(r.e.sweat.push, 0.0);
        r.say(event(Kind::Raid, 1));
        run(&mut r, 5);
        assert!(r.e.kink.heat);
        run(&mut r, 120);
        assert!(!r.e.kink.heat);
    }

    #[test]
    fn tips_make_them_grow_and_it_waits_with_going_back() {
        let grow = |id, kind, smaller, steps, per| act(id, kind, Does::Grow { smaller, steps, per });
        let mut r = Rig::new(Level::Avatar, vec![grow(1, Kind::Bits, false, 1, 100), grow(2, Kind::Follow, true, 50, 0)]);
        // SFW, so it works from any platform.
        assert!(!r.e.integrations().streaming.actions[0].adult());
        let say = |r: &mut Rig, kind, amount| {
            r.say(StreamEvent { platform: Platform::Tips, ..event(kind, amount) });
            let out = r.wait(4_000);
            out
        };
        say(&mut r, Kind::Bits, 100);
        assert!(r.live().notes.iter().any(|n| n.text.contains("turn on Height first")), "{:?}", r.live().notes);
        let mut s = r.e.integrations().clone();
        (s.height.enabled, s.height.step, s.height.max, s.height.back_after, s.height.back_over) = (true, 10, 4.0, 1, 1);
        r.e.set_integrations(s);
        r.e.on_param(nyamote_protocol::rules::HEIGHT_PARAM, Value::Float(2.0));
        r.e.sps_tick(r.now);
        let tall = |r: &mut Rig, secs: i64| {
            for _ in 0..secs * 20 {
                r.now += 50;
                for a in r.e.sps_tick(r.now).0 {
                    if let Action::Osc(OscOut::Height(h)) = a {
                        r.e.on_param(nyamote_protocol::rules::HEIGHT_PARAM, Value::Float(h));
                    }
                }
            }
            (r.e.tall().unwrap() * 100.0).round() / 100.0
        };
        r.e.on_integration(Event::Stream(StreamEvent { id: "x1".into(), ..event(Kind::Bits, 350) }), Instant::now());
        assert_eq!(tall(&mut r, 5), 2.66, "three steps for 350");
        assert_eq!(tall(&mut r, 180), 2.66, "the stream still runs");
        r.e.on_integration(Event::Stream(StreamEvent { id: "x2".into(), ..event(Kind::Bits, 1_000_000) }), Instant::now());
        assert_eq!(tall(&mut r, 5), 4.0, "never past their limit");
        r.e.stream_command(StreamCmd::Stop);
        assert_eq!(tall(&mut r, 130), 2.0);
    }

    #[test]
    fn a_control_changes_and_comes_back() {
        let mut r = Rig::new(Level::Avatar, vec![hat(1, Kind::Follow)]);
        assert_eq!(sent(&r.say(event(Kind::Follow, 1)), "Hat"), [Value::Bool(true)]);
        assert!(sent(&r.wait(9_800), "Hat").is_empty());
        // Viewers can't change it meanwhile.
        r.e.on_server(ServerMsg::Set { name: "Hat".into(), value: Value::Bool(false) }, Instant::now());
        assert!(r.hat());
        assert_eq!(sent(&r.wait(300), "Hat"), [Value::Bool(false)]);
        assert!(r.live().now.is_none());
        // What the wearer picks in game meanwhile is what stays.
        r.say(event(Kind::Follow, 1));
        r.e.on_param("Hat", Value::Bool(false));
        r.e.on_param("Hat", Value::Bool(true));
        r.wait(20_000);
        assert!(!r.hat(), "the echo of our own value is no choice");
    }

    #[test]
    fn nothing_starts_by_itself() {
        let mut r = Rig::new(Level::Avatar, vec![hat(1, Kind::Follow)]);
        r.e.stream_command(StreamCmd::Stop);
        assert!(r.say(event(Kind::Follow, 1)).is_empty() && r.live().alerts.is_empty());
        // By hand it works all the same.
        r.e.stream_command(StreamCmd::Run { id: 1 });
        assert!(!sent(&r.wait(100), "Hat").is_empty());
        r.e.stream_command(StreamCmd::Skip);
        // A test shows an alert and starts nothing.
        r.wait(100);
        r.e.stream_command(StreamCmd::Test { kind: Kind::Follow, amount: 1, text: String::new() });
        assert!(r.wait(100).is_empty() && r.live().alerts.len() == 1);
        // Stopping to share ends the stream; sharing again doesn't start it.
        r.e.stream_command(StreamCmd::Start);
        r.e.set_sharing(false, StopReason::Wearer);
        r.wait(100);
        r.e.set_sharing(true, StopReason::Wearer);
        assert!(!r.live().running && r.say(event(Kind::Follow, 1)).is_empty());
        r.e.set_sharing(false, StopReason::Wearer);
        r.e.stream_command(StreamCmd::Start);
        assert!(!r.live().running);
        assert_eq!(r.live().notes.last().unwrap().text, "Start sharing first.");
    }

    #[test]
    fn each_level_opens_only_its_own() {
        let all = || vec![act(1, Kind::Follow, TOYS), act(2, Kind::Bits, zap()), act(3, Kind::Raid, Does::Vest { strength: 50, secs: 2 }), act(4, Kind::Sub, Does::Estim { channel: 0, strength: 200, secs: 5 })];
        let kinds = [Kind::Follow, Kind::Bits, Kind::Raid, Kind::Sub];
        let mut r = Rig::new(Level::Avatar, all());
        for k in kinds {
            assert!(r.say(event(k, 1)).is_empty(), "{k:?}");
        }
        assert!(r.live().menu.is_empty());
        // Not by hand either.
        r.e.stream_command(StreamCmd::Run { id: 2 });
        assert!(r.wait(100).is_empty());

        let mut r = Rig::new(Level::Devices, all());
        let out = r.say(event(Kind::Follow, 1));
        assert_eq!(toy(&out), [0.5], "the wearer's own maximum");
        assert_eq!(toy(&r.wait(10_000)).last(), Some(&0.0));
        assert!(r.say(event(Kind::Bits, 1)).is_empty());
        assert!(r.say(event(Kind::Raid, 1)).iter().any(|a| matches!(a, Action::Vest(VestCmd::Touch { .. }))));
        r.wait(3_000);
        let out = r.say(event(Kind::Sub, 1));
        assert!(out.iter().any(|a| matches!(a, Action::Estim(EstimCmd::Strength { channel: 0, strength: 40 }))), "{out:?}");
        let out = r.wait(6_000);
        assert!(out.iter().any(|a| matches!(a, Action::Estim(c) if !matches!(c, EstimCmd::Wave { .. }))), "it stops: {out:?}");

        let mut r = Rig::new(Level::Shockers, all());
        assert_eq!(shocks(&r.say(event(Kind::Bits, 1))), [(30, 1000)]);
        assert!(shocks(&r.say(event(Kind::Bits, 1))).is_empty(), "never two at once");
        let mut r = Rig::new(Level::Shockers, all());
        let mut s = r.e.integrations().clone();
        s.adult.openshock.shockers.get_mut("sh1").unwrap().shock_enabled = false;
        r.e.set_integrations(s);
        assert!(shocks(&r.say(event(Kind::Bits, 1))).is_empty() && r.live().now.is_none(), "the shocker's own switch");
    }

    #[test]
    fn every_way_of_stopping_ends_everything() {
        type Stop = (&'static str, fn(&mut Engine) -> Vec<Action>);
        let stops: [Stop; 8] = [
            ("safety mode", |e| e.set_safe_mode(true)),
            ("vrchat's safe mode", |e| e.on_vrchat_safe_mode(true)),
            ("a safety trigger", |e| e.on_param("Nyamote/Safety/1", Value::Bool(true))),
            ("panel lock", |e| e.on_param("Nyamote/PanelLock", Value::Bool(true))),
            ("sharing", |e| e.set_sharing(false, StopReason::Wearer)),
            ("the connection", |e| e.on_disconnected(crate::engine::Link::Connecting)),
            ("stop", |e| e.stream_command(StreamCmd::Stop)),
            ("the switch", |e| {
                let mut s = e.integrations().clone();
                s.streaming.enabled = false;
                e.set_integrations(s)
            }),
        ];
        for (why, stop) in stops {
            let mut r = Rig::new(Level::Devices, vec![act(1, Kind::Follow, TOYS), hat(2, Kind::Raid)]);
            r.say(event(Kind::Follow, 1));
            r.say(event(Kind::Raid, 1));
            let mut out = stop(&mut r.e);
            out.extend(r.wait(100));
            assert_eq!(toy(&out).last(), Some(&0.0), "{why}");
            assert!(r.live().now.is_none() && r.live().queue.is_empty(), "{why}");
            let mut r = Rig::new(Level::Avatar, vec![hat(1, Kind::Follow)]);
            r.say(event(Kind::Follow, 1));
            assert!(r.hat());
            let mut out = stop(&mut r.e);
            out.extend(r.wait(100));
            assert!(!r.hat() && sent(&out, "Hat") == [Value::Bool(false)], "{why}: {out:?}");
        }
    }

    #[test]
    fn a_new_avatar_gets_nothing_of_the_old_one() {
        let mut r = Rig::new(Level::Avatar, vec![hat(1, Kind::Follow)]);
        r.say(event(Kind::Follow, 1));
        r.say(event(Kind::Follow, 1));
        assert_eq!(r.live().queue.len(), 1);
        let mut out = r.e.on_avatar_change("avtr_9b0c1d2e-3f40-4a5b-8c6d-7e8f90a1b2c3".into());
        let mut d = desc_with(&[("Hat", ParamKind::Bool)]);
        d.id = Some("avtr_9b0c1d2e-3f40-4a5b-8c6d-7e8f90a1b2c3".into());
        out.extend(r.e.on_avatar(d));
        out.extend(r.wait(20_000));
        assert!(sent(&out, "Hat").is_empty(), "{out:?}");
        // Back on the first one, its own value returns.
        r.e.on_avatar_change(AV.into());
        let mut d = desc_with(&[("Hat", ParamKind::Bool)]);
        d.params[0].value = Some(Value::Bool(true));
        r.e.on_avatar(d);
        assert_eq!(sent(&r.wait(100), "Hat"), [Value::Bool(false)]);
    }

    #[test]
    fn each_event_counts_once_and_old_ones_never() {
        let mut r = Rig::new(Level::Avatar, vec![act(1, Kind::Follow, Does::Dice)]);
        let ev = event(Kind::Follow, 1);
        assert!(!r.say(ev.clone()).is_empty());
        r.wait(5_000);
        assert!(r.say(ev.clone()).is_empty());
        assert!(r.say(StreamEvent { at: Some(r.now - 121_000), ..event(Kind::Follow, 1) }).is_empty());
        // Streamer.bot tells Twitch's events too: only while Twitch itself isn't connected.
        let relayed = || StreamEvent { relayed: true, ..event(Kind::Follow, 1) };
        r.e.on_integration(Event::StreamLink { service: "twitch", state: Some(LinkState::Connected { who: "ash".into() }) }, Instant::now());
        assert!(r.say(relayed()).is_empty());
        r.e.on_integration(Event::StreamLink { service: "twitch", state: None }, Instant::now());
        assert!(!r.say(relayed()).is_empty());
        let before = r.live().alerts.last().unwrap().n;
        for _ in 0..500 {
            r.e.on_stream_event(event(Kind::Follow, 1), &mut Vec::new());
        }
        assert!(r.live().queue.len() <= MAX_QUEUE && r.live().alerts.last().unwrap().n - before <= FLOOD as u64);
    }

    #[test]
    fn an_sfw_platform_starts_nothing_nsfw() {
        let mut r = Rig::new(Level::Devices, vec![act(1, Kind::Follow, TOYS), StreamAction { nsfw: true, ..hat(2, Kind::Raid) }]);
        for k in [Kind::Follow, Kind::Raid] {
            assert!(r.say(StreamEvent { platform: Platform::Youtube, ..event(k, 1) }).is_empty());
        }
        assert!(r.live().alerts.iter().all(|a| a.action.is_empty() && !a.nsfw && a.who.is_empty()));
        assert!(!r.say(event(Kind::Follow, 1)).is_empty());
    }

    #[test]
    fn cooldowns_wait_and_devices_have_a_limit() {
        let mut r = Rig::new(Level::Devices, vec![StreamAction { cooldown_s: 60, ..act(1, Kind::Follow, TOYS) }, act(2, Kind::Raid, Does::Dice)]);
        let mut s = r.e.integrations().clone();
        s.streaming.most_devices = 2;
        r.e.set_integrations(s);
        for _ in 0..3 {
            r.say(event(Kind::Follow, 1));
        }
        assert!(toy(&r.wait(40_000)).ends_with(&[0.0]) && r.live().queue.len() == 2);
        // Others go past the one that waits.
        assert!(!r.say(event(Kind::Raid, 1)).is_empty());
        assert!(toy(&r.wait(40_000)).contains(&0.5));
        assert!(toy(&r.wait(120_000)).iter().all(|l| *l == 0.0) && r.live().devices == 2);
        assert!(r.live().queue.is_empty());
    }

    #[test]
    fn chat_picks_a_preset() {
        let mut r = Rig::new(Level::Avatar, vec![act(1, Kind::Follow, Does::Vote { looks: vec![1, 2, 99], secs: 10 })]);
        let vote = |r: &mut Rig, who: &str, t: &str| r.say(StreamEvent { text: t.into(), who: who.into(), ..event(Kind::Chat, 1) });
        assert!(vote(&mut r, "a", "1").is_empty());
        r.say(event(Kind::Follow, 1));
        assert_eq!(r.live().vote.len(), 2, "a preset of another avatar isn't in it");
        for (who, t) in [("a", "1"), ("b", "2"), ("c", "2"), ("c", "2"), ("a", "2"), ("d", "1"), ("e", "3")] {
            assert!(vote(&mut r, who, t).is_empty());
        }
        assert_eq!(r.live().vote.iter().map(|v| v.votes).collect::<Vec<_>>(), [1, 3], "one vote each, and it can change");
        let looks: Vec<_> = r.wait(11_000).into_iter().filter(|a| matches!(a, Action::Server(nyamote_protocol::bridge::BridgeMsg::UseLook { look: 2 }))).collect();
        assert_eq!(looks.len(), 1);
        // Ended early, nothing is used.
        r.say(event(Kind::Follow, 1));
        vote(&mut r, "a", "1");
        assert!(r.e.stream_command(StreamCmd::Skip).is_empty());
    }

    fn goal(steps: &[(u32, &str, Option<u32>)]) -> crate::stream::Goal {
        crate::stream::Goal { on: true, kind: Kind::Tip, steps: steps.iter().map(|(target, title, action)| crate::stream::GoalStep { target: *target, title: (*title).into(), action: *action }).collect() }
    }

    pub fn change(r: &mut Rig, f: impl FnOnce(&mut StreamSettings)) -> Vec<Action> {
        let mut s = r.e.integrations().clone();
        f(&mut s.streaming);
        r.e.set_integrations(s)
    }

    fn by_hand(id: u32, does: Does) -> StreamAction {
        act(id, Kind::Hand, does)
    }

    #[test]
    fn a_bigger_tip_runs_a_higher_level() {
        let step = |min, strength| crate::stream::ToyStep { min, shape: Shape::Steady, strength, secs: 10 };
        let mut r = Rig::new(Level::Devices, vec![act(1, Kind::Tokens, Does::Levels { steps: vec![step(10, 20), step(100, 100)] })]);
        assert!(toy(&r.say(event(Kind::Tokens, 9))).is_empty());
        for (n, level) in [(10, 0.1), (99, 0.1), (100, 0.5), (5000, 0.5)] {
            let got = toy(&r.say(event(Kind::Tokens, n)));
            assert!((got[0] - level).abs() < 0.001, "{n}: {got:?}");
            r.wait(11_000);
        }
        assert_eq!(r.live().menu.iter().map(|m| m.price.as_str()).collect::<Vec<_>>(), ["10 tokens", "100 tokens"]);
        // By hand it is the lowest.
        r.e.stream_command(StreamCmd::Run { id: 1 });
        assert_eq!(toy(&r.wait(100)), [0.1]);
        let mut r = Rig::new(Level::Avatar, vec![act(1, Kind::Tokens, Does::Levels { steps: vec![step(10, 20)] })]);
        assert!(r.say(event(Kind::Tokens, 100)).is_empty() && r.live().menu.is_empty());
    }

    #[test]
    fn a_goal_starts_its_action_and_the_next_one_shows() {
        let mut r = Rig::new(Level::Devices, vec![by_hand(1, Does::Control { param: "Hat".into(), value: 1.0, secs: 10 }), by_hand(2, TOYS)]);
        change(&mut r, |s| s.goal = goal(&[(200, "Toys", Some(2)), (50, "Hat", Some(1)), (120, "Nothing", None)]));
        assert!(r.live().menu.is_empty(), "only by hand");
        assert!(r.say(event(Kind::Tip, 49)).is_empty());
        // The last goal is NSFW, so an SFW platform doesn't bring it closer.
        assert!(r.say(StreamEvent { platform: Platform::Youtube, ..event(Kind::Tip, 500) }).is_empty() && r.live().goal == 49);
        assert_eq!((r.live().target, r.live().title.as_str(), r.live().goal_nsfw), (Some(50), "Hat", false));
        assert_eq!(sent(&r.say(event(Kind::Tip, 1)), "Hat"), [Value::Bool(true)]);
        assert_eq!((r.live().target, r.live().alerts.last().unwrap().kind), (Some(120), Kind::Hand));
        r.wait(11_000);
        // One big tip reaches both that are left.
        assert_eq!(toy(&r.say(event(Kind::Tip, 1000))), [0.5]);
        assert_eq!((r.live().target, r.live().goal_nsfw), (Some(200), true));
        r.wait(11_000);
        assert!(r.say(event(Kind::Tip, 1000)).is_empty(), "each goal once");
        r.e.stream_command(StreamCmd::ResetGoal);
        assert_eq!((r.live().goal, r.live().target), (0, Some(50)));
    }

    #[test]
    fn edging_rises_falls_and_denies() {
        let mut r = Rig::new(Level::Devices, vec![act(1, Kind::Tokens, Does::Edge { strength: 100, rise: 40, deny_s: 20, secs: 120 })]);
        assert!(toy(&r.say(event(Kind::Tokens, 1))).iter().all(|l| *l <= 0.2));
        let level = |r: &Rig| r.live().edge.clone().unwrap().level;
        let up = level(&r);
        assert!((38..=40).contains(&up));
        r.wait(4_000);
        assert!((28..=31).contains(&level(&r)), "it falls: {}", level(&r));
        r.say(event(Kind::Tokens, 1));
        let most = toy(&r.wait(500)).into_iter().fold(0.0, f32::max);
        assert!((0.3..=0.36).contains(&most), "under the wearer's own maximum: {most}");
        // Over the top: everything stops, whoever moved it.
        let out = r.say(event(Kind::Tokens, 1));
        assert_eq!(toy(&out).last(), Some(&0.0));
        assert!(r.live().edge.as_ref().is_some_and(|e| e.denied.is_some() && e.times == 1 && e.level == 0));
        assert!(r.e.on_server(ServerMsg::ToyLevel { toy: "bp:0".into(), function: 0, level: 1.0 }, Instant::now()).is_empty());
        for _ in 0..5 {
            r.say(event(Kind::Tokens, 1));
        }
        assert!(toy(&r.wait(10_000)).is_empty() && level(&r) == 80, "not while denied");
        assert!(!toy(&r.wait(11_000)).is_empty(), "then it goes on");
        // It ends by itself.
        assert_eq!(toy(&r.wait(120_000)).last(), Some(&0.0));
        assert!(r.live().now.is_none() && r.live().devices == 1);
        assert_eq!(r.live().queue.len(), 0, "a tip while it runs never waits");
    }

    #[test]
    fn deny_acts_at_once_and_other_actions_go_on() {
        let mut r = Rig::new(Level::Devices, vec![act(1, Kind::Follow, TOYS), act(2, Kind::Raid, Does::Deny { secs: 30 }), hat(3, Kind::Sub)]);
        r.say(event(Kind::Follow, 1));
        assert_eq!(toy(&r.say(event(Kind::Raid, 1))), [0.0]);
        assert!(toy(&r.wait(9_900)).iter().all(|l| *l == 0.0));
        r.say(event(Kind::Follow, 1));
        assert!(!sent(&r.say(event(Kind::Sub, 1)), "Hat").is_empty(), "past the toys that wait");
        assert!(toy(&r.wait(12_000)).is_empty());
        assert!(toy(&r.wait(15_000)).contains(&0.5));
        // Stopping ends it too.
        r.say(event(Kind::Raid, 1));
        r.e.stream_command(StreamCmd::Stop);
        assert!(!r.e.denied());
    }

    #[test]
    fn a_break_stops_the_devices_and_keeps_the_queue() {
        let mut r = Rig::new(Level::Devices, vec![act(1, Kind::Follow, TOYS), hat(2, Kind::Raid), act(3, Kind::Bits, Does::Dice)]);
        r.say(event(Kind::Follow, 1));
        r.say(event(Kind::Raid, 1));
        let out = r.e.stream_command(StreamCmd::Break { on: true });
        assert_eq!(toy(&out), [0.0]);
        assert_eq!(r.live().queue.iter().map(|q| q.id).collect::<Vec<_>>(), [1, 2], "the one that ran starts over");
        assert!(r.e.on_server(ServerMsg::ToyLevel { toy: "bp:0".into(), function: 0, level: 1.0 }, Instant::now()).is_empty(), "viewers wait too");
        assert!(r.say(event(Kind::Bits, 1)).is_empty() && r.wait(60_000).is_empty() && r.live().queue.len() == 3 && r.live().running);
        r.e.stream_command(StreamCmd::Break { on: false });
        assert_eq!(toy(&r.wait(100)), [0.5]);
        // Nothing done at once comes twice.
        r.wait(25_000);
        r.say(event(Kind::Bits, 1));
        r.e.stream_command(StreamCmd::Break { on: true });
        assert!(r.live().queue.is_empty());
        // Stopping the stream ends the break, and without a stream there is none.
        r.e.stream_command(StreamCmd::Stop);
        r.e.on_param("Nyamote/Break", Value::Bool(true));
        assert!(!r.live().paused);
        r.e.stream_command(StreamCmd::Start);
        r.e.on_param("Nyamote/Break", Value::Bool(true));
        assert!(r.live().paused);
        r.e.on_param("Nyamote/Break", Value::Bool(false));
        assert!(!r.live().paused);
        r.e.on_param("Nyamote/Break", Value::Bool(true));
        r.e.on_server(ServerMsg::Set { name: "Nyamote/Break".into(), value: Value::Bool(false) }, Instant::now());
        assert!(r.live().paused, "no viewer ends it");
        // Safety mode empties everything as always.
        r.say(event(Kind::Follow, 1));
        r.e.set_safe_mode(true);
        r.wait(100);
        assert!(r.live().queue.is_empty() && !r.live().paused);
    }

    #[test]
    fn the_wheel_stops_only_at_what_may_run() {
        let wheel = || act(1, Kind::Follow, Does::Wheel { actions: vec![1, 2, 3, 4, 5, 99] });
        let all = || vec![wheel(), by_hand(2, Does::Control { param: "Hat".into(), value: 1.0, secs: 10 }), by_hand(3, zap()), by_hand(4, Does::Dice), by_hand(5, TOYS)];
        for _ in 0..12 {
            let mut r = Rig::new(Level::Devices, all());
            assert!(r.say(StreamEvent { platform: Platform::Youtube, ..event(Kind::Follow, 1) }).is_empty());
            assert_eq!(r.live().wheel.as_ref().unwrap().names, ["Act 2", "Act 4"], "SFW");
            assert!(!r.wait(6_100).is_empty() && r.live().wheel.is_none());
            assert!([2, 4].contains(&r.live().now.as_ref().unwrap().id));
            r.e.stream_command(StreamCmd::Skip);
            r.say(event(Kind::Follow, 1));
            assert_eq!(r.live().wheel.as_ref().unwrap().names, ["Act 2", "Act 4", "Act 5"], "never the shocker: it isn't open");
            assert!(r.live().now.as_ref().unwrap().nsfw);
            r.wait(6_100);
            assert!([2, 4, 5].contains(&r.live().now.as_ref().unwrap().id));
        }
        // Skipped, it picks nothing.
        let mut r = Rig::new(Level::Devices, all());
        r.say(event(Kind::Follow, 1));
        r.e.stream_command(StreamCmd::Skip);
        assert!(r.wait(10_000).is_empty() && r.live().queue.is_empty());
        // Closed meanwhile, what it picked doesn't run.
        r.say(event(Kind::Follow, 1));
        change(&mut r, |s| s.actions.truncate(1));
        assert!(r.wait(10_000).is_empty());
    }

    #[test]
    fn a_combo_is_longer_and_stays_in_the_limits() {
        let combo = |a: StreamAction| StreamAction { combo: true, ..a };
        let mut r = Rig::new(Level::Devices, vec![combo(act(1, Kind::Follow, Does::Toys { shape: Shape::Steady, strength: 40, secs: 50 })), combo(act(2, Kind::Raid, Does::Dice)), combo(hat(3, Kind::Sub))]);
        r.say(event(Kind::Follow, 1));
        for _ in 0..4 {
            r.say(event(Kind::Follow, 1));
        }
        let now = r.live().now.clone().unwrap();
        assert_eq!((now.times, now.ends - now.started, r.live().devices), (5, 120_000, 5));
        assert!(r.live().queue.is_empty());
        let most = toy(&r.wait(1_000)).into_iter().fold(0.0, f32::max);
        assert!((most - 0.4).abs() < 0.001, "80% of the wearer's 50%: {most}");
        // What waits grows too; what can't grow waits as before.
        for k in [Kind::Raid, Kind::Raid, Kind::Sub, Kind::Sub] {
            r.say(event(k, 1));
        }
        assert_eq!(r.live().queue.iter().map(|q| (q.id, q.times)).collect::<Vec<_>>(), [(2, 1), (2, 1), (3, 2)]);
        // The limit for devices counts each one.
        change(&mut r, |s| s.most_devices = 5);
        r.say(event(Kind::Follow, 1));
        assert_eq!(r.live().now.as_ref().unwrap().times, 5);
    }

    #[test]
    fn kicks_need_the_level_of_what_they_set_off() {
        let mut r = Rig::new(Level::Avatar, vec![act(1, Kind::Follow, Does::Body { what: BodyDo::Kick }), act(2, Kind::Raid, Does::Body { what: BodyDo::Belly }), act(3, Kind::Sub, Does::Body { what: BodyDo::Milk })]);
        let mut s = r.e.integrations().clone();
        s.vest.kicks = false;
        r.e.set_integrations(s);
        r.say(event(Kind::Follow, 1));
        assert_eq!(r.live().notes.last().unwrap().text, "Act 1: you aren't pregnant.");
        for (feel, kicks, level, open) in [(0, false, Level::Avatar, true), (40, false, Level::Avatar, false), (40, false, Level::Devices, true), (0, true, Level::Devices, false), (0, true, Level::Shockers, true)] {
            let mut s = r.e.integrations().clone();
            (s.adult.pregnancy.plan.feel, s.adult.pregnancy.plan.shock.kicks, s.streaming.level) = (feel, kicks, level);
            r.e.set_integrations(s);
            r.say(event(Kind::Follow, 1));
            assert_eq!(r.live().notes.last().unwrap().text.contains("isn't allowed"), !open, "{feel} {kicks} {level:?}");
        }
        let mut s = r.e.integrations().clone();
        s.adult.kink.enabled = true;
        (s.adult.kink.swell.on, s.adult.kink.milk.on) = (true, false);
        r.e.set_integrations(s);
        r.say(event(Kind::Raid, 1));
        assert_eq!(r.live().notes.last().unwrap().text, "Act 2");
        r.wait(4_000);
        r.say(event(Kind::Sub, 1));
        assert_eq!(r.live().notes.last().unwrap().text, "Act 3: milk is off in your kinks.");
    }

    #[test]
    fn a_stream_leaves_a_summary_without_names() {
        let mut r = Rig::new(Level::Avatar, vec![act(1, Kind::Tokens, Does::Dice), hat(2, Kind::Follow)]);
        change(&mut r, |s| s.names = true);
        for (who, n) in [("Ash", 5), ("Fox", 50), ("ash", 10)] {
            r.say(StreamEvent { who: who.into(), ..event(Kind::Tokens, n) });
            r.wait(4_000);
        }
        r.say(event(Kind::Follow, 1));
        assert_eq!(r.live().top.iter().map(|g| (g.who.as_str(), g.amount)).collect::<Vec<_>>(), [("Fox", 50), ("ash", 15)]);
        assert_eq!(r.live().latest.as_ref().unwrap().amount, 10);
        change(&mut r, |s| s.names = false);
        assert!(r.live().top.is_empty() && r.live().latest.is_none() && r.live().alerts.iter().all(|a| a.who.is_empty()));
        let out = r.e.set_sharing(false, StopReason::AppClosing);
        let book = out.iter().find_map(|a| if let Action::SaveStreams(b) = a { Some(b) } else { None }).expect("also when the bridge closes");
        let p = &book.list[0];
        assert_eq!(p.got, [(Kind::Tokens, 65), (Kind::Follow, 1)]);
        assert_eq!((p.ran[0].name.as_str(), p.ran[0].times, p.ran[0].amount, p.ran.len()), ("Act 1", 3, 65, 2));
        let text = serde_json::to_string(book).unwrap();
        assert!(!text.contains("Fox") && !text.to_lowercase().contains("ash"), "{text}");
        // An empty one isn't kept.
        r.e.set_sharing(true, StopReason::Wearer);
        r.e.stream_command(StreamCmd::Start);
        assert!(!r.e.stream_command(StreamCmd::Stop).iter().any(|a| matches!(a, Action::SaveStreams(_))));
    }

    #[test]
    fn supporters_let_someone_in_for_a_while() {
        let mut r = Rig::new(Level::Avatar, vec![]);
        let ask = |r: &mut Rig, viewer| {
            let out = r.e.on_server(ServerMsg::Ask { viewer, name: "Mia".into(), panel: "Main".into() }, Instant::now());
            out.into_iter().find_map(|a| if let Action::Server(BridgeMsg::AskCode { viewer: v, code }) = a { Some((v, code)) } else { None })
        };
        let join = |r: &mut Rig, who: &str, sub, code: &str| {
            let ev = StreamEvent { who: who.into(), sub, text: format!("!join {code}"), ..event(Kind::Command, 1) };
            let mut out = r.e.on_integration(Event::Stream(ev), Instant::now());
            out.extend(r.wait(50));
            out
        };
        assert!(ask(&mut r, 1).is_none(), "off by default");
        change(&mut r, |s| s.supporters = crate::stream::Supporters { on: true, minutes: 10 });
        let (v, code) = ask(&mut r, 7).unwrap();
        assert!(v == 7 && code.len() == 4);
        assert!(join(&mut r, "Nobody", false, &code).is_empty());
        let wrong = if code == "0000" { "0001" } else { "0000" };
        assert!(join(&mut r, "Ash", true, wrong).is_empty());
        let let_in = |out: &[Action], v| out.contains(&Action::Server(BridgeMsg::AskReply { viewer: v, admit: true, always: false, minutes: Some(10) }));
        assert!(let_in(&join(&mut r, "Ash", true, &code), 7));
        assert!(join(&mut r, "Ash", true, &code).is_empty(), "a code works once");
        // One each; a tip makes a supporter too.
        let (_, code) = ask(&mut r, 8).unwrap();
        assert!(join(&mut r, "ash", true, &code).is_empty());
        r.say(StreamEvent { who: "Fox".into(), ..event(Kind::Tip, 1) });
        assert!(let_in(&join(&mut r, "fox", false, &code), 8));
        // Then their time is over, without a block.
        let out = r.wait(601_000);
        for v in [7, 8] {
            assert!(out.contains(&Action::Server(BridgeMsg::Kick { viewer: v, block: false, minutes: None })));
        }
        // The end of the stream ends it as well, and codes from before are worth nothing.
        let (_, code) = ask(&mut r, 9).unwrap();
        assert!(let_in(&join(&mut r, "fox", false, &code), 9));
        let (_, old) = ask(&mut r, 10).unwrap();
        assert!(r.e.stream_command(StreamCmd::Stop).contains(&Action::Server(BridgeMsg::Kick { viewer: 9, block: false, minutes: None })));
        assert!(ask(&mut r, 11).is_none());
        r.e.stream_command(StreamCmd::Start);
        assert!(join(&mut r, "sub", true, &old).is_empty());
    }

    #[test]
    fn a_guest_goes_after_the_connection_was_gone() {
        let kicked = |out: &[Action]| out.iter().filter_map(|a| if let Action::Server(BridgeMsg::Kick { viewer, .. }) = a { Some(*viewer) } else { None }).collect::<Vec<_>>();
        let list = |r: &mut Rig, all: &[(u64, &str)]| r.e.on_server(ServerMsg::Viewers { list: all.iter().map(|(id, name)| ViewerInfo { id: *id, name: (*name).into(), panel: "Main".into() }).collect() }, Instant::now());
        // Back on the same server, on one that began again (the number is someone else's now), and after the guest left.
        for (after, gone) in [(&[(7, "Mia"), (8, "Bo")][..], vec![7]), (&[(7, "Bo")][..], vec![]), (&[][..], vec![])] {
            let mut r = Rig::new(Level::Avatar, vec![]);
            change(&mut r, |s| s.supporters = crate::stream::Supporters { on: true, minutes: 10 });
            let out = r.e.on_server(ServerMsg::Ask { viewer: 7, name: "Mia".into(), panel: "Main".into() }, Instant::now());
            let code = out.into_iter().find_map(|a| if let Action::Server(BridgeMsg::AskCode { code, .. }) = a { Some(code) } else { None }).unwrap();
            r.say(StreamEvent { sub: true, text: format!("!join {code}"), ..event(Kind::Command, 1) });
            assert!(kicked(&list(&mut r, &[(7, "Mia"), (8, "Bo")])).is_empty());
            r.e.on_disconnected(Link::Connecting);
            assert!(kicked(&r.wait(601_000)).is_empty());
            r.e.on_connected();
            let mut out = r.wait(100);
            out.extend(list(&mut r, after));
            out.extend(r.wait(100));
            assert_eq!(kicked(&out), gone);
        }
    }

    #[test]
    fn a_supporter_is_known_by_number_not_by_name() {
        let mut r = Rig::new(Level::Avatar, vec![]);
        change(&mut r, |s| s.supporters = crate::stream::Supporters { on: true, minutes: 10 });
        let ev = |kind, uid: &str| StreamEvent { platform: Platform::Youtube, uid: uid.into(), ..event(kind, 1) };
        r.say(ev(Kind::Tip, "UC1"));
        let out = r.e.on_server(ServerMsg::Ask { viewer: 7, name: "Mia".into(), panel: "Main".into() }, Instant::now());
        let code = out.into_iter().find_map(|a| if let Action::Server(BridgeMsg::AskCode { code, .. }) = a { Some(code) } else { None }).unwrap();
        for (uid, fine) in [("UC2", false), ("", false), ("UC1", true)] {
            let out = r.e.on_integration(Event::Stream(StreamEvent { text: format!("!join {code}"), ..ev(Kind::Command, uid) }), Instant::now());
            assert_eq!(out.iter().any(|a| matches!(a, Action::Server(BridgeMsg::AskReply { .. }))), fine, "{uid}");
        }
    }

    #[test]
    fn chat_commands_never_crowd_out_a_tip() {
        let mut ears = hat(1, Kind::Command);
        ears.when.text = "ears".into();
        let mut r = Rig::new(Level::Avatar, vec![ears, hat(2, Kind::Tip)]);
        let before = r.live().alerts.len();
        for text in ["!x", "!ears"] {
            for _ in 0..200 {
                r.e.on_stream_event(StreamEvent { text: text.into(), ..event(Kind::Command, 1) }, &mut Vec::new());
            }
        }
        assert!(r.live().alerts.len() > before);
        r.e.on_stream_event(event(Kind::Tip, 5), &mut Vec::new());
        assert_eq!(r.live().alerts.last().unwrap().kind, Kind::Tip);
    }

    #[test]
    fn a_kick_the_vest_feels_needs_its_level() {
        for (on, kicks, level, open) in [(true, true, Level::Avatar, false), (true, true, Level::Devices, true), (true, false, Level::Avatar, true), (false, true, Level::Avatar, true)] {
            let mut r = Rig::new(level, vec![act(1, Kind::Follow, Does::Body { what: BodyDo::Kick })]);
            let mut s = r.e.integrations().clone();
            (s.vest.enabled, s.vest.kicks) = (on, kicks);
            r.e.set_integrations(s);
            r.say(event(Kind::Follow, 1));
            assert_eq!(r.live().notes.last().unwrap().text.contains("isn't allowed"), !open, "{on} {kicks} {level:?}");
        }
    }

    #[test]
    fn blocked_and_reserved_controls_stay_alone() {
        for name in ["Secret", "ReadOnly", "Nyamote/PanelLock", "Nope"] {
            let mut r = Rig::new(Level::Avatar, vec![act(1, Kind::Follow, Does::Control { param: name.into(), value: 1.0, secs: 5 })]);
            assert!(r.say(event(Kind::Follow, 1)).is_empty(), "{name}");
        }
    }

    #[test]
    fn the_goal_adds_up_and_names_stay_off() {
        let mut r = Rig::new(Level::Avatar, vec![]);
        let mut s = r.e.integrations().clone();
        s.streaming.goal = goal(&[(100, "Ears", None)]);
        r.e.set_integrations(s.clone());
        for (n, c) in [(5, "USD"), (7, ""), (900, "JPY")] {
            r.say(StreamEvent { currency: c.into(), ..event(Kind::Tip, n) });
        }
        assert_eq!((r.live().goal, r.live().target), (12, Some(100)));
        assert!(r.live().alerts.iter().all(|a| a.who.is_empty()));
        s.streaming.names = true;
        r.e.set_integrations(s);
        r.say(event(Kind::Tip, 1));
        assert_eq!(r.live().alerts.last().unwrap().who, "Ash");
    }
}
