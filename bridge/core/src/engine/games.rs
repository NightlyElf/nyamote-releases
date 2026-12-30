//! Three things a stream plays with its chat (SPEC "Streaming"): the tug of war, "How long will I last?" and the top tip. Tips are
//! only looked at, as the platform reports them. What wins goes through the same queue and limits as every other action.

use std::collections::HashMap;

use rand::seq::SliceRandom;
use serde::Serialize;

use super::stream::Job;
use super::{Action, Engine};
use crate::stream::{clean_text, guess_of, vote_of, Does, Kind, Platform, Shape, StreamAction, StreamEvent, StreamSettings};
use crate::vore::clean_name;

type Person = (Platform, String);

const MAX_PEOPLE: usize = 20_000;
/// Guesses are taken this long, or half the time for a very short one.
const GUESSES: i64 = 60_000;
/// The winner has this long to pick, and the top tip this long to come in.
const PICKS: i64 = 30_000;
const COMES: i64 = 180_000;
/// How long the result stays on the widget.
const SHOWN: i64 = 15_000;
/// How long the toys run when "let them finish" wins, in seconds.
const LET_S: u16 = 30;

#[derive(Debug, Default)]
pub(super) struct Tug {
    /// -100 is denied, 100 is finished.
    pull: f32,
    /// Who pulls for finishing.
    sides: HashMap<Person, bool>,
}

impl Tug {
    pub fn over(&self) -> bool {
        self.pull.abs() >= 100.0
    }

    /// How strong the toys run meanwhile, 0 to 1.
    pub fn part(&self) -> f32 {
        ((self.pull + 100.0) / 200.0).clamp(0.0, 1.0)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TugLive {
    pub pull: i8,
    /// People on the side that lets them finish, and on the other one.
    pub sides: [u32; 2],
}

#[derive(Debug)]
struct One {
    min: u8,
    /// The earlier one wins when two are as close.
    n: u32,
    who: String,
}

#[derive(Debug)]
struct Best {
    by: Person,
    who: String,
    min: u8,
    /// How long it was, in ms.
    lasted: i64,
    prizes: Vec<StreamAction>,
    picked: Option<String>,
    until: i64,
}

#[derive(Debug)]
pub(super) struct Guess {
    job: Job,
    from: i64,
    /// No more guesses after this.
    closes: i64,
    ends: i64,
    all: HashMap<Person, One>,
    n: u32,
    best: Option<Best>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GuessLive {
    pub from: i64,
    pub closes: i64,
    pub ends: i64,
    pub guesses: u32,
    /// Once it is over.
    pub best: Option<BestLive>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BestLive {
    /// Empty unless the wearer lets names show.
    pub who: String,
    pub min: u8,
    /// In seconds.
    pub lasted: i64,
    /// What they pick from, while they can.
    pub prizes: Vec<String>,
    pub picked: Option<String>,
    pub until: i64,
}

#[derive(Debug)]
pub(super) struct Auction {
    job: Job,
    kind: Kind,
    minutes: u16,
    until: i64,
    best: Option<(Person, String, u32)>,
    /// It is over, and the highest one may come in.
    won: bool,
    /// People who wait get their codes with the next tick.
    codes: bool,
}

impl Auction {
    /// For how many minutes this person may come in.
    pub fn won_by(&self, who: &Person) -> Option<u16> {
        (self.won && self.best.as_ref().is_some_and(|b| b.0 == *who)).then_some(self.minutes)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AuctionLive {
    pub nsfw: bool,
    pub kind: Kind,
    pub currency: String,
    pub minutes: u16,
    pub until: i64,
    pub best: Option<u32>,
    pub who: String,
    pub won: bool,
}

impl Engine {
    /// The clock of "How long will I last?" runs.
    pub(super) fn stream_waits(&self) -> bool {
        self.show.guess.as_ref().is_some_and(|g| g.best.is_none())
    }

    /// Start one that runs beside the others.
    pub(super) fn games_begin(&mut self, j: Job) {
        let now = self.show.clock;
        let name = j.action.title().to_owned();
        let there = match j.does {
            Does::Guess { .. } => self.show.guess.is_some(),
            _ => self.show.auction.is_some(),
        };
        if there {
            return;
        }
        if !self.show.live.running {
            return self.stream_note(format!("{name}: start your stream first."));
        }
        if self.show.live.paused || self.caring() {
            return self.stream_note(format!("{name}: not during a break."));
        }
        let rest = i64::from(j.action.cooldown_s) * 1000;
        if self.show.last.get(&j.action.id).is_some_and(|t| (0..rest).contains(&(now - t))) {
            return self.stream_note(format!("{name}: it still rests."));
        }
        self.show.last.insert(j.action.id, now);
        self.stream_ran(&j);
        self.stream_note(name);
        match j.does {
            Does::Guess { most, .. } => {
                let long = i64::from(most) * 60_000;
                self.show.guess = Some(Guess { job: j, from: now, closes: now + GUESSES.min(long / 2), ends: now + long, all: HashMap::new(), n: 0, best: None });
            }
            Does::Auction { kind, secs, minutes } => {
                self.show.auction = Some(Auction { job: j, kind, minutes, until: now + i64::from(secs) * 1000, best: None, won: false, codes: true });
            }
            _ => {}
        }
    }

    /// New settings: what was changed or closed ends.
    pub(super) fn games_set(&mut self, s: &StreamSettings) {
        self.show.guess = self.show.guess.take().filter(|g| s.actions.contains(&g.job.action));
        self.show.auction = self.show.auction.take().filter(|a| s.actions.contains(&a.job.action));
    }

    pub(super) fn games_over(&mut self) {
        (self.show.guess, self.show.auction) = (None, None);
    }

    /// A number in chat, or `!guess 12`. True when it was for one of these. `open`: from a platform that is NSFW.
    pub(super) fn games_chat(&mut self, ev: &StreamEvent, open: bool) -> bool {
        let by = ev.person();
        if !open || by.1.is_empty() {
            return false;
        }
        let now = self.show.clock;
        let busy = self.show.voting() || self.show.tug.is_some();
        if let Some(g) = &mut self.show.guess {
            if let Some(b) = &g.best {
                let pick = vote_of(&ev.text, b.prizes.len()).filter(|_| b.by == by && b.picked.is_none());
                if let Some(n) = pick {
                    self.games_prize(n);
                    return true;
                }
            } else if now < g.closes && (!busy || ev.kind == Kind::Command) {
                if let Some(min) = guess_of(&ev.text) {
                    if g.all.len() < MAX_PEOPLE || g.all.contains_key(&by) {
                        g.n += 1;
                        g.all.insert(by, One { min, n: g.n, who: clean_name(&ev.who) });
                    }
                    return true;
                }
            }
        }
        if let (Some(t), Some(n)) = (&mut self.show.tug, vote_of(&ev.text, 2)) {
            if t.sides.len() < MAX_PEOPLE || t.sides.contains_key(&by) {
                t.sides.insert(by, n == 0);
            }
            return true;
        }
        false
    }

    /// Someone gave something, in the wearer's own currency.
    pub(super) fn games_tip(&mut self, ev: &StreamEvent, open: bool) {
        let by = ev.person();
        if let (Some(t), Some(Does::Tug { kind, unit, step, .. })) = (&mut self.show.tug, self.show.now.as_ref().map(|j| &j.does)) {
            if open && *kind == ev.kind {
                // Without a side they help the one that is behind.
                let lets = t.sides.get(&by).copied().unwrap_or(t.pull <= 0.0);
                let by = f32::from(*step) * (ev.amount as f32 / (*unit).max(1) as f32).min(200.0);
                t.pull = (t.pull + if lets { by } else { -by }).clamp(-100.0, 100.0);
            }
        }
        let now = self.show.clock;
        if let Some(a) = self.show.auction.as_mut().filter(|a| !a.won && now < a.until && a.kind == ev.kind && (open || !a.job.action.adult())) {
            if ev.amount > a.best.as_ref().map_or(0, |b| b.2) && !by.1.is_empty() {
                a.best = Some((by, clean_name(&ev.who), ev.amount));
            }
        }
    }

    /// The bar's time is over, or one side won early.
    pub(super) fn tug_end(&mut self, j: &Job, strength: u8, deny_s: u16, done: bool) {
        let Some(t) = self.show.tug.take().filter(|_| done) else { return };
        if t.pull > 0.0 {
            self.stream_note("Tug of war: they let you finish.".into());
            let mut won = j.clone();
            (won.does, won.won) = (Does::Toys { shape: Shape::Steady, strength, secs: LET_S }, true);
            self.stream_queue(won, true);
        } else if t.pull < 0.0 {
            self.stream_note("Tug of war: denied.".into());
            self.stream_deny(deny_s);
        } else {
            self.stream_note("Tug of war: nobody won.".into());
        }
    }

    /// The wearer finished, whatever showed it.
    pub(super) fn stream_came(&mut self) {
        self.games_guessed(self.show.clock);
    }

    /// The clock stops: who was the closest?
    fn games_guessed(&mut self, at: i64) {
        let Some(g) = self.show.guess.as_ref().filter(|g| g.best.is_none()) else { return };
        let lasted = (at.min(g.ends) - g.from).max(0);
        let time = format!("{}:{:02}", lasted / 60_000, lasted / 1000 % 60);
        let best = g.all.iter().min_by_key(|(_, o)| ((i64::from(o.min) * 60_000 - lasted).abs(), o.n)).map(|(by, o)| (by.clone(), o.who.clone(), o.min));
        let Some((by, who, min)) = best else {
            self.show.guess = None;
            return self.stream_note(format!("You lasted {time}. Nobody guessed."));
        };
        let Does::Guess { prizes, .. } = &g.job.does else { return };
        let s = &self.integ.settings.streaming;
        let prizes: Vec<StreamAction> = prizes.iter().filter_map(|id| s.action(*id)).filter(|a| !a.does.beside() && self.stream_open(&a.does)).cloned().collect();
        self.stream_note(format!("You lasted {time}. The best guess was {min} min."));
        let (many, until) = (prizes.len(), at + if prizes.len() > 1 { PICKS } else { SHOWN });
        if let Some(g) = &mut self.show.guess {
            g.best = Some(Best { by, who, min, lasted, prizes, picked: None, until });
        }
        // There is nothing to pick from.
        if many == 1 {
            self.games_prize(0);
        }
    }

    fn games_prize(&mut self, n: usize) {
        let until = self.show.clock + SHOWN;
        let Some(b) = self.show.guess.as_mut().and_then(|g| g.best.as_mut()) else { return };
        let Some(a) = b.prizes.get(n).cloned() else { return };
        (b.picked, b.until) = (Some(a.title().to_owned()), until);
        // The settings may have changed meanwhile.
        if self.integ.settings.streaming.actions.contains(&a) {
            self.stream_queue(Job::new(&a, 0, true), true);
        }
    }

    pub(super) fn games_tick(&mut self, out: &mut Vec<Action>, now: i64) {
        // The second is for a clock that was set back.
        let over = |until: i64| now >= until || until - now > 3_700_000;
        if self.show.guess.as_ref().is_some_and(|g| g.best.is_none() && over(g.ends)) {
            self.games_guessed(now);
        }
        if let Some((n, picked)) = self.show.guess.as_ref().and_then(|g| g.best.as_ref()).filter(|b| over(b.until)).map(|b| (b.prizes.len(), b.picked.is_some())) {
            if n > 1 && !picked {
                let at: Vec<usize> = (0..n).collect();
                self.games_prize(at.choose(&mut rand::thread_rng()).copied().unwrap_or(0));
            } else {
                self.show.guess = None;
            }
        }
        if self.show.auction.as_mut().is_some_and(|a| std::mem::take(&mut a.codes)) {
            let waiting: Vec<_> = self.status.asks.iter().map(|a| a.viewer).filter(|v| !self.show.codes.iter().any(|c| c.0 == *v)).collect();
            for v in waiting {
                self.stream_asked(v, out);
            }
        }
        if let Some(a) = self.show.auction.as_mut().filter(|a| over(a.until)) {
            let (won, best) = (a.won, a.best.as_ref().map(|b| b.2));
            (a.won, a.until) = (true, now + COMES);
            if won || best.is_none() {
                self.show.auction = None;
            }
            self.stream_note(if won { "The top tip didn't come." } else if best.is_some() { "The top tip may come onto your panel now." } else { "Nobody tipped for your panel." }.into());
        }
        self.games_show();
    }

    fn games_show(&mut self) {
        let s = &self.integ.settings.streaming;
        let name = |who: &str| if s.names { who.to_owned() } else { String::new() };
        let tug = self.show.tug.as_ref().map(|t| {
            let lets = t.sides.values().filter(|l| **l).count() as u32;
            TugLive { pull: t.pull.round() as i8, sides: [lets, t.sides.len() as u32 - lets] }
        });
        let guess = self.show.guess.as_ref().map(|g| GuessLive {
            from: g.from,
            closes: g.closes,
            ends: g.ends,
            guesses: g.all.len() as u32,
            best: g.best.as_ref().map(|b| BestLive {
                who: name(&b.who),
                min: b.min,
                lasted: b.lasted / 1000,
                prizes: if b.picked.is_none() && b.prizes.len() > 1 { b.prizes.iter().map(|a| a.title().to_owned()).collect() } else { Vec::new() },
                picked: b.picked.clone(),
                until: b.until,
            }),
        });
        let auction = self.show.auction.as_ref().map(|a| AuctionLive {
            nsfw: a.job.action.adult(),
            kind: a.kind,
            currency: if a.kind == Kind::Tip { clean_text(&s.currency, 6) } else { String::new() },
            minutes: a.minutes,
            until: a.until,
            best: a.best.as_ref().map(|b| b.2),
            who: a.best.as_ref().map(|b| name(&b.1)).unwrap_or_default(),
            won: a.won,
        });
        let l = &mut self.show.live;
        (l.tug, l.guess, l.auction) = (tug, guess, auction);
    }
}

#[cfg(test)]
mod tests {
    use super::super::stream::tests::{act, change, hat, toy, Rig, TOYS};
    use super::super::stream::{Beside, StreamCmd};
    use super::*;
    use crate::engine::kink::KinkCmd;
    use crate::stream::tests::event;
    use crate::stream::Level;
    use nyamote_protocol::bridge::{BridgeMsg, ServerMsg};
    use std::time::Instant;

    fn chat(r: &mut Rig, who: &str, text: &str) -> Vec<Action> {
        r.say(StreamEvent { text: text.into(), who: who.into(), ..event(Kind::Chat, 1) })
    }

    fn tip(r: &mut Rig, who: &str, n: u32) -> Vec<Action> {
        r.say(StreamEvent { who: who.into(), ..event(Kind::Tip, n) })
    }

    fn tug() -> Does {
        Does::Tug { kind: Kind::Tip, unit: 10, step: 20, strength: 100, deny_s: 20, secs: 60 }
    }

    fn sfw(ev: StreamEvent) -> StreamEvent {
        StreamEvent { platform: Platform::Youtube, ..ev }
    }

    #[test]
    fn tips_pull_and_the_side_ahead_wins() {
        let mut r = Rig::new(Level::Devices, vec![act(1, Kind::Hand, tug())]);
        r.e.stream_command(StreamCmd::Run { id: 1 });
        r.wait(500);
        assert_eq!(r.live().tug, Some(TugLive { pull: 0, sides: [0, 0] }));
        assert_eq!(r.e.integ.toy_levels.values().copied().collect::<Vec<_>>(), [0.25], "half of the wearer's own maximum");
        chat(&mut r, "ash", "1");
        chat(&mut r, "ivy", "2");
        tip(&mut r, "ivy", 20);
        assert_eq!(r.live().tug, Some(TugLive { pull: -40, sides: [1, 1] }));
        tip(&mut r, "kit", 10);
        assert_eq!(r.live().tug.as_ref().unwrap().pull, -20, "without a side: for the one behind");
        r.say(sfw(StreamEvent { who: "sky".into(), ..event(Kind::Tip, 500) }));
        r.say(sfw(StreamEvent { text: "1".into(), who: "sky".into(), ..event(Kind::Chat, 1) }));
        assert_eq!(r.live().tug, Some(TugLive { pull: -20, sides: [1, 1] }), "not from an SFW platform");
        tip(&mut r, "ash", 30);
        assert_eq!(r.live().tug.as_ref().unwrap().pull, 40);
        let out = r.wait(60_000);
        assert!(r.live().tug.is_none() && toy(&out).contains(&0.5), "they let the wearer finish");
        r.wait(31_000);
        assert!(r.live().now.is_none() && r.e.integ.toy_levels.is_empty());
        assert_eq!(r.live().devices, 1);
        // Far enough, it is over at once.
        r.e.stream_command(StreamCmd::Run { id: 1 });
        r.wait(500);
        chat(&mut r, "ivy", "2");
        tip(&mut r, "ivy", 9_999);
        r.wait(500);
        assert!(r.live().now.is_none() && r.e.denied() && r.e.integ.toy_levels.is_empty());
        r.wait(20_000);
        assert!(!r.e.denied());
        // Ended by hand, nobody wins.
        r.e.stream_command(StreamCmd::Run { id: 1 });
        r.wait(500);
        tip(&mut r, "ash", 10);
        r.e.stream_command(StreamCmd::Skip);
        r.wait(500);
        assert!(r.live().now.is_none() && r.live().queue.is_empty() && !r.e.denied());
    }

    #[test]
    fn a_tip_that_starts_it_only_pulls_while_it_runs() {
        let mut r = Rig::new(Level::Devices, vec![act(1, Kind::Tip, tug())]);
        for _ in 0..3 {
            tip(&mut r, "ash", 5);
        }
        assert!(r.live().queue.is_empty() && r.live().tug.is_some());
        let mut r = Rig::new(Level::Avatar, vec![act(1, Kind::Tip, tug())]);
        tip(&mut r, "ash", 5);
        assert!(r.live().tug.is_none(), "devices aren't open");
    }

    fn last(most: u8, prizes: Vec<u32>) -> Does {
        Does::Guess { most, prizes }
    }

    #[test]
    fn the_closest_guess_picks_what_comes_next() {
        let mut r = Rig::new(Level::Avatar, vec![act(1, Kind::Hand, last(20, vec![2, 3, 9])), hat(2, Kind::Hand), act(3, Kind::Hand, Does::Dice), act(4, Kind::Hand, TOYS)]);
        r.e.stream_command(StreamCmd::Run { id: 1 });
        for (who, t) in [("ash", "3"), ("ivy", "7"), ("ivy", "5"), ("kit", "5"), ("sky", "!guess 12"), ("bo", "61"), ("bo", "hi")] {
            chat(&mut r, who, t);
        }
        r.say(sfw(StreamEvent { text: "4".into(), who: "zed".into(), ..event(Kind::Chat, 1) }));
        assert_eq!(r.live().guess.as_ref().unwrap().guesses, 4);
        r.wait(60_000);
        chat(&mut r, "late", "5");
        assert_eq!(r.live().guess.as_ref().unwrap().guesses, 4, "too late");
        assert!(r.live().now.is_none(), "it takes nobody's turn");
        r.wait(4 * 60_000);
        r.e.stream_command(StreamCmd::Came);
        r.wait(100);
        let b = r.live().guess.clone().unwrap().best.unwrap();
        assert_eq!((b.min, b.who.as_str(), b.prizes.len()), (5, "", 2), "the first of two, and no name");
        assert!((300..305).contains(&b.lasted));
        chat(&mut r, "kit", "1");
        assert!(!r.hat(), "not the winner");
        chat(&mut r, "ivy", "1");
        assert!(r.hat() && r.live().guess.as_ref().unwrap().best.as_ref().unwrap().picked.is_some());
        r.wait(20_000);
        assert!(r.live().guess.is_none());
    }

    #[test]
    fn guessing_ends_in_every_way() {
        let guess = || vec![act(1, Kind::Hand, last(2, vec![2, 3])), hat(2, Kind::Hand), act(3, Kind::Hand, TOYS)];
        let begin = |level| {
            let mut r = Rig::new(level, guess());
            r.e.stream_command(StreamCmd::Run { id: 1 });
            chat(&mut r, "ash", "9");
            r
        };
        // They held out: the time is up. Only one prize is open, so it starts at once.
        let mut r = begin(Level::Avatar);
        r.wait(121_000);
        assert!(r.hat());
        // Nobody picks: it picks by itself.
        let mut r = begin(Level::Devices);
        r.wait(121_000);
        assert_eq!(r.live().guess.as_ref().unwrap().best.as_ref().unwrap().prizes.len(), 2);
        r.wait(31_000);
        assert!(r.live().now.is_some());
        // Safety mode, the stream's end, a changed action and the wearer's own button.
        let mut r = begin(Level::Avatar);
        r.e.set_safe_mode(true);
        r.wait(100);
        assert!(r.live().guess.is_none() && !r.e.stream_waits());
        let mut r = begin(Level::Avatar);
        r.e.stream_command(StreamCmd::Stop);
        assert!(r.wait(100).is_empty() && r.live().guess.is_none());
        r.e.stream_command(StreamCmd::Run { id: 1 });
        r.wait(100);
        assert!(r.live().guess.is_none(), "not without a stream");
        let mut r = begin(Level::Avatar);
        change(&mut r, |s| s.actions[0].does = last(3, vec![]));
        assert!(!r.e.stream_waits());
        let mut r = begin(Level::Avatar);
        r.e.stream_command(StreamCmd::Drop { what: Beside::Guess });
        assert!(!r.e.stream_waits());
        // A break keeps it.
        let mut r = begin(Level::Avatar);
        r.e.stream_command(StreamCmd::Break { on: true });
        assert!(r.e.stream_waits());
    }

    fn codes(out: &[Action]) -> Vec<String> {
        out.iter().filter_map(|a| if let Action::Server(BridgeMsg::AskCode { code, .. }) = a { Some(code.clone()) } else { None }).collect()
    }

    fn joins(r: &mut Rig, who: &str, code: &str) -> Option<Option<u32>> {
        let ev = StreamEvent { text: format!("!join {code}"), who: who.into(), ..event(Kind::Command, 1) };
        let out = r.e.on_integration(crate::integrations::Event::Stream(ev), Instant::now());
        out.iter().find_map(|a| if let Action::Server(BridgeMsg::AskReply { admit: true, minutes, .. }) = a { Some(*minutes) } else { None })
    }

    #[test]
    fn the_top_tip_comes_onto_the_panel() {
        let mut r = Rig::new(Level::Avatar, vec![act(1, Kind::Hand, Does::Auction { kind: Kind::Tip, secs: 60, minutes: 5 })]);
        let ask = |r: &mut Rig, viewer| r.e.on_server(ServerMsg::Ask { viewer, name: "Fox".into(), panel: "Main".into() }, Instant::now());
        assert!(codes(&ask(&mut r, 7)).is_empty(), "supporters are off");
        r.e.stream_command(StreamCmd::Run { id: 1 });
        let code = codes(&r.wait(100));
        assert_eq!(code.len(), 1, "who waits already gets a code");
        for (who, n) in [("ash", 10), ("ivy", 50), ("kit", 50)] {
            tip(&mut r, who, n);
        }
        assert_eq!((r.live().auction.as_ref().unwrap().best, r.live().auction.as_ref().unwrap().who.as_str()), (Some(50), ""));
        assert_eq!(joins(&mut r, "ivy", &code[0]), None, "it isn't over");
        r.wait(60_000);
        tip(&mut r, "kit", 500);
        assert_eq!(joins(&mut r, "kit", &code[0]), None, "the first of two, and nothing after the end");
        assert_eq!(joins(&mut r, "ivy", &code[0]), Some(Some(5)));
        assert_eq!(joins(&mut r, "ivy", &code[0]), None, "once");
        // Nobody comes: it ends by itself.
        r.wait(100);
        assert!(r.live().auction.is_none());
        r.e.stream_command(StreamCmd::Run { id: 1 });
        r.wait(100);
        tip(&mut r, "ash", 10);
        r.wait(60_000);
        assert!(r.live().auction.as_ref().unwrap().won);
        r.wait(181_000);
        assert!(r.live().auction.is_none());
        r.e.stream_command(StreamCmd::Run { id: 1 });
        r.wait(61_000);
        assert!(r.live().auction.is_none(), "nobody tipped");
    }

    #[test]
    fn aftercare_keeps_the_games_and_lets_nothing_start() {
        let mut r = Rig::new(Level::Devices, vec![act(1, Kind::Follow, TOYS), act(2, Kind::Hand, last(20, vec![]))]);
        let mut s = r.e.integrations().clone();
        (s.adult.kink.enabled, s.adult.kink.care.on, s.adult.kink.care.minutes) = (true, true, 1);
        r.e.set_integrations(s);
        r.e.sps_tick(r.now);
        r.e.stream_command(StreamCmd::Run { id: 2 });
        r.say(event(Kind::Follow, 1));
        r.e.kink_command(KinkCmd::Care { on: true });
        r.say(event(Kind::Follow, 1));
        let mut out = Vec::new();
        for _ in 0..500 {
            r.now += 50;
            out.extend(r.e.sps_tick(r.now).0);
        }
        assert!(r.live().now.is_none() && r.live().queue.len() == 1 && r.e.integ.toy_levels.is_empty() && r.e.stream_waits());
        for _ in 0..1200 {
            r.now += 50;
            out.extend(r.e.sps_tick(r.now).0);
        }
        assert!(!r.e.caring() && r.live().now.is_some(), "what waits goes on after it");
    }
}
