//! A pregnancy that another app runs (Pregnancy OSC): Nyamote follows what the app writes on the avatar, so the
//! journal, the nursery, the other parent, the chatbox and the wearer's own toys work with it too. The app decides
//! everything. Nothing here writes to the avatar, starts a pregnancy or ends one, and it never touches the one
//! Nyamote runs itself: this one has a place of its own in the book, under [`APP`].

use nyamote_protocol::rules::*;

use super::apps::{CHILD_COUNT, GESTATION, IS_PREGNANT};
use super::{Action, Engine};
use crate::diary::NoteKind;
use crate::finish::{Heard, AGAIN};
use crate::pregnancy::{Happened, Labor, Moves, Past, Slot, BORN, EARLY, LABOR_FROM, PUSHING, WATER, WEEKS};

/// Its key among the slots of the book.
pub(super) const APP: &str = "app";
/// What the app says counts once it stood this long: an avatar that loads says other things first.
const SURE: i64 = 10_000;
/// Someone finished inside, but the app doesn't wait for anything after this: it didn't count there.
const TAKEN_BY: i64 = 180_000;
/// Labor can't have come from nowhere: its first sign was there at least this long.
const SEEN: i64 = 10_000;

/// What the app writes now.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Says {
    pregnant: bool,
    week: f64,
    /// 0 when it doesn't say.
    babies: u8,
    /// `None`: this avatar has no such parameter.
    labor: Option<u8>,
    waiting: Option<bool>,
}

#[derive(Debug, Default)]
pub(super) struct App {
    pregnant: Option<(bool, i64)>,
    waiting: Option<(bool, i64)>,
    labor: Option<(u8, i64)>,
    /// It went through labor while Nyamote watched.
    in_labor: bool,
    /// Born just now: the next one begins once this one is gone from the avatar.
    over: bool,
    /// A week and when it was, to tell how fast the app's time goes.
    from: Option<(i64, f64)>,
    week: f64,
    /// Nyamote knows how fast.
    pub(super) paced: bool,
    /// The wait was only noticed by the app so far.
    wait_seen: bool,
}

/// Since when `now` is what it says.
fn stood(was: &mut Option<(bool, i64)>, is: bool, now: i64) -> i64 {
    match was {
        Some((w, at)) if *w == is => now - *at,
        _ => {
            *was = Some((is, now));
            0
        }
    }
}

impl Engine {
    /// Another app runs the pregnancy on this avatar, and the wearer wants Nyamote to go along.
    pub(super) fn follows(&self) -> bool {
        self.integ.settings.pregnancy_on() && self.plan().with_app && self.companion() && (self.stage_param().is_some() || self.pregnancy_osc())
    }

    /// Someone finishing inside is noticed for that one too, for who it was.
    pub(super) fn follows_tries(&self) -> bool {
        self.follows() && self.plan().sps
    }

    fn app_says(&self) -> Option<Says> {
        let num = |n: &str| self.avatar_value(n).map(|v| v.as_f32()).filter(|v| v.is_finite()).unwrap_or(0.0);
        let small = |v: f32| v.round().clamp(0.0, 255.0) as u8;
        if self.pregnancy_osc() {
            let pregnant = num(IS_PREGNANT) != 0.0;
            return Some(Says { pregnant, week: f64::from(num(GESTATION).clamp(0.0, 1.0)) * WEEKS, babies: small(num(CHILD_COUNT)), labor: None, waiting: None });
        }
        // Its own name, or the older one.
        let named = |n: &'static str| [n.to_owned(), n.replacen("Pregnancy/", "PregnancyOSC/", 1)].into_iter().find(|n| self.avatar_has(n)).map(|n| num(&n));
        let stage = num(self.stage_param()?).clamp(0.0, 1.0);
        let babies = named(PREG_BABIES).map(small);
        Some(Says {
            // The avatar's own counter moves the stage as well, but never says how many.
            pregnant: babies.map_or(stage >= 0.01, |b| b > 0),
            week: f64::from(stage) * WEEKS,
            babies: babies.unwrap_or(0),
            labor: named(PREG_LABOR).map(|v| small(v).min(BORN)),
            waiting: named(PREG_WAITING).map(|v| v != 0.0),
        })
    }

    /// The app writes on this avatar now, and not only VRChat what it saved.
    fn app_there(&self) -> bool {
        let beats = [PREG_HEARTBEAT, "Pregnancy/Heartbeat", "PregnancyOSC/Heartbeat"].iter().any(|n| self.avatar_has(n));
        !self.preg.loading && self.preg.now - self.preg.loaded_at > super::preg::LOAD_GRACE && (!beats || self.pregnancy_osc() || self.preg.foreign.len() >= 3)
    }

    /// The app's kick or contraction: the wearer feels it as they set it here.
    pub(super) fn app_moves(&mut self, movement: u8) {
        if !self.follows() || self.preg.loading || self.preg.now - self.preg.loaded_at <= super::preg::LOAD_GRACE {
            return;
        }
        let (now, m) = (self.preg.now, &mut self.preg.moves);
        let kicks = m.kicks;
        match movement {
            1..=4 => m.play(movement, now),
            _ => m.movement = 0,
        }
        // Those are counted apart from Nyamote's own.
        m.kicks = kicks;
    }

    /// How far labor is, for how strong a contraction feels.
    pub(super) fn app_labor(&self) -> u8 {
        self.app_says().and_then(|s| s.labor).unwrap_or(0)
    }

    /// Twice a second, while Nyamote runs none: keep the book in step with the app.
    pub(super) fn app_tick(&mut self, out: &mut Vec<Action>) {
        let now = self.preg.now;
        // Eggs hatch whether the app is open or not.
        let hatched = self.preg.book.slots.get_mut(APP).map(|s| s.hatch(now, false)).unwrap_or_default();
        self.preg.dirty |= !hatched.is_empty();
        self.announce(out, hatched);
        if self.running() {
            return;
        }
        if !self.follows() {
            // Whatever it moved last ends here.
            self.preg.moves.still();
            return;
        }
        self.preg.moves.rest(now);
        if let Some(m) = self.preg.moves.fresh.take() {
            self.preg_fresh(out, m);
            if (1..=3).contains(&m) {
                if let Some(p) = self.preg.book.slots.get_mut(APP).and_then(|s| s.now.as_mut()) {
                    let mut rng = rand::thread_rng();
                    p.diary.meet(p.babies, &mut rng);
                    let who = rand::Rng::gen_range(&mut rng, 0..p.diary.natures.len().max(1));
                    p.diary.kicked(who, m, p.week(now), now);
                    self.preg.dirty = true;
                }
            }
        }
        if !self.app_there() {
            self.preg.app = App::default();
            return;
        }
        let Some(says) = self.app_says() else { return };
        self.app_waits(&says, now);
        self.app_goes_on(out, &says, now);
    }

    /// Whether it took, or not, is the app's to say.
    fn app_waits(&mut self, says: &Says, now: i64) {
        let stood_for = stood(&mut self.preg.app.waiting, says.waiting == Some(true), now);
        let slot = self.preg.book.slots.get(APP);
        let wait = slot.and_then(|s| s.wait.as_ref()).map(|w| (w.since, w.until));
        let free = slot.is_none_or(|s| s.now.is_none());
        match (says.waiting, wait) {
            (Some(true), None) if free && stood_for >= SURE => {
                let people = self.preg_in_me();
                self.app_try_now(people, 0.0);
                self.preg.app.wait_seen = true;
            }
            (Some(false), Some((since, _))) if !says.pregnant && stood_for >= SURE && now - since > TAKEN_BY => self.app_no_wait(),
            (None, Some((_, until))) if !says.pregnant && now > until => self.app_no_wait(),
            _ => {}
        }
    }

    fn app_no_wait(&mut self) {
        if let Some(s) = self.preg.book.slots.get_mut(APP) {
            s.wait = None;
        }
        self.preg.app.wait_seen = false;
        self.preg.dirty = true;
    }

    fn app_goes_on(&mut self, out: &mut Vec<Action>, says: &Says, now: i64) {
        let stood_for = stood(&mut self.preg.app.pregnant, says.pregnant, now);
        let labor = says.labor.unwrap_or(0);
        let was = self.preg.app.labor.filter(|l| l.0 != labor);
        if self.preg.app.labor.is_none_or(|l| l.0 != labor) {
            self.preg.app.labor = Some((labor, now));
        }
        let key = APP.to_owned();
        let going = self.preg.book.slots.get(APP).is_some_and(|s| s.now.is_some());
        if !going {
            self.preg.app.over &= says.pregnant || stood_for < SURE;
            if says.pregnant && stood_for >= SURE && labor != BORN && !self.preg.app.over {
                self.app_begins(out, says, now);
            }
            return;
        }
        if labor == BORN {
            return self.app_born(out, now);
        }
        if !says.pregnant {
            if stood_for < SURE {
                return;
            }
            let Some(p) = self.preg.book.slots.get(APP).and_then(|s| s.now.as_ref()) else { return };
            // Born while Nyamote was not looking, or on an avatar that can't say so. Otherwise the wearer stopped it.
            let missed = p.labor.is_some() && !self.preg.app.in_labor;
            if missed || says.labor.is_none() && p.week(now) >= WEEKS - 0.5 {
                return self.app_born(out, now);
            }
            self.preg.book.slots.entry(key).or_default().stop();
            self.preg.app = App::default();
            self.preg.dirty = true;
            return;
        }

        self.app_pace(says.week, now);
        self.preg.app.in_labor |= labor != 0;
        let Some(p) = self.preg.book.slots.get_mut(APP).and_then(|s| s.now.as_mut()) else { return };
        let before = (p.babies, p.diary.notes.len());
        if says.babies > 0 {
            p.babies = says.babies.min(8);
        }
        if labor == 0 {
            // Turned back to before it.
            if says.week < LABOR_FROM - 1.0 && p.labor.take().is_some() {
                self.preg.dirty = true;
            }
            p.diary.moment(says.week, p.eggs, now, &mut rand::thread_rng());
        } else {
            // Only eggs go on without the water breaking.
            if labor == PUSHING && was.is_some_and(|(l, at)| l <= EARLY && now - at >= SEEN) {
                p.eggs = true;
            }
            let length = 1000;
            let done = match labor {
                EARLY => 0,
                WATER => 500,
                _ => 800,
            };
            let new = p.labor.as_ref().map(|l| l.phase(p.eggs));
            p.labor = Some(Labor { done, length, water_first: false });
            if new != Some(labor) {
                let (text, line) = match (labor, new) {
                    (WATER, _) => ("The water broke.", "♡ My water broke"),
                    (_, None) => ("Labor started.", "♡ Labor has started"),
                    _ => ("", ""),
                };
                p.diary.write(NoteKind::Event, text, says.week, now);
                self.preg.dirty = true;
                if !line.is_empty() {
                    self.preg_say(line);
                }
            }
        }
        let Some(p) = self.preg.book.slots.get(APP).and_then(|s| s.now.as_ref()) else { return };
        self.preg.dirty |= before != (p.babies, p.diary.notes.len());
    }

    fn app_begins(&mut self, out: &mut Vec<Action>, says: &Says, now: i64) {
        let (plan, here, worn) = (self.plan().clone(), self.preg_in_me(), self.body().and_then(|b| b.species));
        let slot = self.preg.book.slots.entry(APP.into()).or_default();
        let wait = slot.wait.take();
        slot.start(&plan, 0.0, Some(says.babies.max(1)), now, &mut rand::thread_rng());
        let Some(p) = slot.now.as_mut() else { return };
        // The app decides all of these.
        (p.eggs, p.labor_week, p.kin.own) = (false, None, worn);
        match wait {
            Some(w) => {
                // Which one it was, the app doesn't say. With several it stays open.
                let last = w.tries.len().checked_sub(1);
                let same = w.tries.windows(2).all(|t| t[0] == t[1]);
                p.hit = last.filter(|_| same);
                (p.since, p.times) = (w.since, w.times);
                p.kin.other = p.hit.and_then(|i| w.kinds.get(&i).copied());
                p.people = w.tries.into_iter().flatten().collect();
                p.people.sort_by_key(|n| n.to_lowercase());
                p.people.dedup();
            }
            None => p.people = here,
        }
        if says.week >= 1.0 {
            if let Some(n) = p.diary.notes.first_mut() {
                (n.text, n.week10) = ("Nyamote follows it from here.".into(), (says.week * 10.0) as u16);
            }
        }
        self.preg.app.from = None;
        self.app_pace(says.week, now);
        self.preg.app.wait_seen = false;
        self.preg.dirty = true;
        self.preg_say("♡ I'm pregnant!");
        self.find_parent(out);
    }

    fn app_born(&mut self, out: &mut Vec<Action>, now: i64) {
        let plan = self.plan().clone();
        // The belly is the app's: nothing goes down here.
        let born = self.preg.book.slots.get_mut(APP).and_then(|s| s.give_birth(&plan, &mut Moves::default(), now));
        self.preg.app = App { over: true, ..App::default() };
        let Some(Happened::Born { eggs, .. }) = born else { return };
        self.preg.dirty = true;
        self.preg_say(if eggs { "♡ The eggs are laid" } else { "♡ Born!" });
        if plan.shock.birth && plan.shock.app {
            self.own_shock(out, 1.0, true);
        }
    }

    /// The app only says the week, so how fast its time goes is measured.
    fn app_pace(&mut self, week: f64, now: i64) {
        let a = &mut self.preg.app;
        let Some(p) = self.preg.book.slots.get_mut(APP).and_then(|s| s.now.as_mut()) else { return };
        if a.from.is_none() || !(0.0..2.0).contains(&(week - a.week)) {
            (a.from, a.paced) = (Some((now, week)), false);
        }
        if (week * 2.0) as u32 != (a.week * 2.0) as u32 {
            self.preg.dirty = true;
        }
        a.week = week;
        if let Some((at, from)) = a.from.filter(|f| week < WEEKS && week - f.1 >= 0.5 && now > f.0) {
            p.length = (((now - at) as f64 / (week - from) * WEEKS) as i64).max(1);
            a.paced = true;
        }
        p.began = now - (week / WEEKS * p.length as f64) as i64;
    }

    /// Someone finished inside while the app runs: who, for when it takes. Whether it does, the app decides by its own
    /// count, so nothing is rolled or started here.
    fn app_try_now(&mut self, people: Vec<String>, ml: f64) {
        let (now, plan) = (self.preg.now, self.plan().clone());
        let first = std::mem::take(&mut self.preg.app.wait_seen);
        let slot = self.preg.book.slots.entry(APP.into()).or_default();
        // The app noticed this one before they were done.
        if let Some(w) = slot.wait.as_mut().filter(|w| first && w.times == 1) {
            w.ml = ml;
            if !people.is_empty() {
                w.tries = vec![people];
            }
        } else {
            slot.app_try(&plan, people, ml, now);
        }
        self.preg.dirty = true;
        let put = self.preg.book.slots.get(APP).and_then(|s| s.wait.as_ref()).map(|w| (APP.to_owned(), w.since, w.tries.len().checked_sub(1)));
        if let Some(j) = &mut self.preg.just {
            j.put = put;
        }
    }

    /// It looks like someone just finished inside.
    pub(super) fn app_noticed(&mut self, out: &mut Vec<Action>, now: i64) {
        self.preg_noticed(None, String::new(), now);
        self.app_just(out);
    }

    /// Their avatar says so, with this much.
    pub(super) fn app_told(&mut self, out: &mut Vec<Action>, ml: f64, who: String) {
        let now = self.in_now();
        match self.preg.finish.heard(now) {
            None if self.near_felt() => self.carry_put(None, now),
            None => {}
            Some(Heard::Same) if self.preg.just.as_ref().is_some_and(|j| (0..AGAIN).contains(&(now - j.at))) => {
                self.preg_fix(out, Some(ml), &who, now);
                let put = self.preg.just.as_ref().and_then(|j| j.put.clone());
                self.carry_put(put, now);
            }
            Some(_) => {
                self.preg_noticed(Some(ml), who, now);
                self.app_just(out);
                self.carry_just(now);
            }
        }
    }

    fn app_just(&mut self, out: &mut Vec<Action>) {
        // Nothing comes of it while there is one.
        if self.preg.book.slots.get(APP).is_none_or(|s| s.now.is_none()) {
            if let Some((people, ml)) = self.preg.just.as_ref().map(|j| (j.people.clone(), j.ml)) {
                self.app_try_now(people, ml);
            }
        }
        self.preg_save(out);
        self.push_apps(out);
    }

    fn preg_in_me(&self) -> Vec<String> {
        self.near_in_me()
    }

    /// Every birth this avatar's journal has, the app's among them, the oldest first.
    pub(super) fn all_past(&self) -> Vec<&Past> {
        let mut all: Vec<&Past> = self.slots_here().flat_map(|s| &s.past).collect();
        all.sort_by_key(|p| p.born);
        all
    }

    /// Nyamote's own slot for this avatar, and the app's.
    pub(super) fn slots_here(&self) -> impl Iterator<Item = &Slot> {
        [self.own_key(), APP.to_owned()].into_iter().filter_map(|k| self.preg.book.slots.get(&k))
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use nyamote_protocol::bridge::PregnancySource;
    use nyamote_protocol::ParamKind::{self, Bool, Float, Int};
    use nyamote_protocol::Value;

    use super::super::tests::{desc_with, ready};
    use super::super::{OscOut, PregCmd, Vrc};
    use super::*;
    use crate::integrations::apps::OtherApps;
    use crate::integrations::{Event, IntegrationSettings, ShockerCaps};
    use crate::pregnancy::Plan;

    const T0: i64 = 1_800_000_000_000;
    const PUSSY: &str = "OGB/Orf/Pussy/PenOthers";
    const FULL: &[(&str, ParamKind)] = &[
        (VPS_STAGE, Float),
        (PREG_HEARTBEAT, Bool),
        (PREG_MOVEMENT, Int),
        (PREG_LABOR, Int),
        (PREG_BABIES, Int),
        (PREG_WAITING, Bool),
        (PREG_START, Bool),
        (PREG_STOP, Bool),
        (PUSSY, Float),
    ];

    /// The bridge, and the other app beside it.
    struct Rig {
        e: Engine,
        now: i64,
        beat: bool,
        open: bool,
        out: Vec<Action>,
    }

    impl Rig {
        fn new(params: &[(&str, ParamKind)], change: impl Fn(&mut Plan)) -> Self {
            let mut s = IntegrationSettings::default();
            s.adult.pregnancy.enabled = true;
            change(&mut s.adult.pregnancy.plan);
            let mut e = ready();
            e.set_vrchat(Vrc::Files);
            e.set_integrations(s);
            e.preg_tick(T0);
            let mut r = Self { e, now: T0, beat: false, open: false, out: Vec::new() };
            r.app(true);
            r.e.on_avatar(desc_with(params));
            r.run(12);
            r
        }

        fn app(&mut self, open: bool) {
            self.open = open;
            self.out.extend(self.e.on_integration(Event::Apps(OtherApps { pregnancy: open, ..Default::default() }), Instant::now()));
        }

        fn run(&mut self, secs: i64) -> &mut Self {
            for i in 0..secs * 2 {
                if self.open && i % 2 == 0 {
                    self.beat = !self.beat;
                    self.says(PREG_HEARTBEAT, Value::Bool(self.beat));
                }
                for _ in 0..10 {
                    self.now += 50;
                    self.out.extend(self.e.sps_tick(self.now).0);
                }
                self.out.extend(self.e.preg_tick(self.now));
            }
            self
        }

        fn says(&mut self, name: &str, v: Value) -> &mut Self {
            self.out.extend(self.e.on_param(name, v));
            self
        }

        /// The app runs one at this week.
        fn at(&mut self, week: f32, babies: i32) -> &mut Self {
            self.says(VPS_STAGE, Value::Float(week / 40.0)).says(PREG_BABIES, Value::Int(babies)).run(11)
        }

        fn slot(&self) -> Slot {
            self.e.preg.book.slots.get(APP).cloned().unwrap_or_default()
        }

        fn shocks(&mut self) -> usize {
            std::mem::take(&mut self.out).iter().filter(|a| matches!(a, Action::Shock { .. })).count()
        }

        fn born(&mut self) -> &mut Self {
            self.says(PREG_LABOR, Value::Int(4)).run(2);
            self.says(VPS_STAGE, Value::Float(0.4)).run(4);
            self.says(VPS_STAGE, Value::Float(0.0)).says(PREG_BABIES, Value::Int(0)).run(4);
            self.says(PREG_LABOR, Value::Int(0)).run(15)
        }

        fn wrote(&self) -> bool {
            self.out.iter().any(|a| matches!(a, Action::Osc(OscOut::Param { name, .. }) if name.starts_with("Pregnancy")))
        }
    }

    #[test]
    fn a_whole_one_lands_in_the_journal_and_the_nursery_once() {
        let mut r = Rig::new(FULL, |_| ());
        r.at(1.0, 2);
        assert_eq!(r.e.preg_status().unwrap().source, PregnancySource::Companion);
        assert!(r.e.preg_book().now.is_some_and(|n| n.week10 == 10));
        r.at(20.0, 2).says(PREG_MOVEMENT, Value::Int(2)).run(1).says(PREG_MOVEMENT, Value::Int(0)).run(1);
        r.e.preg_command(PregCmd::Note { text: "Hello you".into(), born: None });
        r.e.preg_command(PregCmd::Partner { name: "Ash".into(), born: None });
        r.at(39.0, 2).says(PREG_LABOR, Value::Int(1)).run(20).says(PREG_LABOR, Value::Int(2)).run(20).says(PREG_LABOR, Value::Int(3)).run(5);
        r.born();
        let b = r.e.preg_book();
        assert!(b.now.is_none());
        assert_eq!(b.past.len(), 1);
        let p = &b.past[0];
        assert_eq!((p.babies, p.eggs, p.partner.as_deref(), p.diary.total_kicks()), (2, false, Some("Ash"), 1));
        for text in ["Hello you", "The first kick!", "Labor started.", "The water broke."] {
            assert_eq!(p.diary.notes.iter().filter(|n| n.text == text).count(), 1, "{text}");
        }
        assert_eq!(b.kids.iter().filter(|k| k.kid.mine).count(), 2);
        // The avatar loads again, and the app too.
        r.e.preg_leaving();
        r.e.on_avatar(desc_with(FULL));
        r.run(30);
        assert_eq!((r.e.preg_book().past.len(), r.e.preg_view().births), (1, 1));
        assert!(!r.wrote(), "all of it is the app's to write");
        // The journal of it can still be changed, also with the app closed.
        r.app(false);
        r.run(8);
        let born = r.e.preg_book().past[0].born;
        r.e.preg_command(PregCmd::Note { text: "Later".into(), born: Some(born) });
        assert!(r.e.preg_book().past[0].diary.notes.iter().any(|n| n.text == "Later"));
        r.at(3.0, 1);
        assert!(r.slot().now.is_none(), "nobody runs it now");
    }

    #[test]
    fn a_stop_is_no_birth_and_a_missed_one_is() {
        let mut r = Rig::new(FULL, |_| ());
        r.at(38.0, 1).at(0.0, 0);
        assert!(r.slot().now.is_none() && r.e.preg_book().past.is_empty(), "stopped");
        // In labor and stopped, while Nyamote looks on.
        r.at(38.0, 1).says(PREG_LABOR, Value::Int(2)).run(5).says(PREG_LABOR, Value::Int(0)).at(0.0, 0);
        assert!(r.slot().now.is_none() && r.e.preg_book().past.is_empty());
        // In labor, then the PC was off.
        r.at(38.0, 1).says(PREG_LABOR, Value::Int(2)).run(5);
        r.e.preg_leaving();
        r.e.on_avatar(desc_with(FULL));
        r.says(PREG_LABOR, Value::Int(0)).at(0.0, 0).run(20);
        assert_eq!(r.e.preg_book().past.len(), 1);
    }

    #[test]
    fn a_loading_avatar_or_a_closed_app_ends_nothing() {
        let mut r = Rig::new(FULL, |_| ());
        r.at(20.0, 1);
        r.says(VPS_STAGE, Value::Float(0.0)).says(PREG_BABIES, Value::Int(0)).run(5).at(20.0, 1);
        assert!(r.slot().now.is_some(), "a moment of nothing");
        r.app(false);
        r.says(VPS_STAGE, Value::Float(0.0)).says(PREG_BABIES, Value::Int(0)).run(60);
        assert!(r.slot().now.is_some());
        r.app(true);
        r.at(21.0, 1);
        assert!(r.slot().now.is_some_and(|p| p.diary.notes.iter().filter(|n| n.text.contains("from here")).count() == 1), "the same one goes on");
    }

    #[test]
    fn nyamotes_own_stays_as_it_was() {
        let mut r = Rig::new(FULL, |p| p.run = true);
        r.app(false);
        r.run(8);
        assert!(r.e.running());
        r.e.preg_command(PregCmd::Start { week: 10.0 });
        r.e.preg_command(PregCmd::Pause);
        let own = |r: &Rig| r.e.preg.book.slots[""].now.clone().unwrap();
        let was = own(&r);
        r.app(true);
        r.out.clear();
        r.run(8).at(38.0, 3).born();
        assert_eq!(own(&r), was);
        assert_eq!(r.e.preg_view().births, 1);
        assert!(!r.wrote());
        r.app(false);
        r.run(8);
        assert!(r.e.running() && r.e.preg_book().now.is_some());
        assert_eq!(own(&r).babies, was.babies);
    }

    fn shockable(r: &mut Rig, app: bool) {
        let mut s = r.e.integrations().clone();
        let os = &mut s.adult.openshock;
        (os.enabled, os.token) = (true, Some("t".into()));
        os.shockers.insert("sh1".into(), ShockerCaps { max_intensity: 15, max_duration_ms: 1000, cooldown_ms: 0, ..Default::default() });
        let k = &mut s.adult.pregnancy.plan.shock;
        (k.kicks, k.contractions, k.birth, k.app, k.strength) = (true, true, true, app, 100);
        k.shockers.insert("sh1".into());
        r.e.set_integrations(s);
        r.e.status.integrations.shockers_found = vec![("sh1".into(), "Collar".into())];
        r.out.clear();
    }

    #[test]
    fn its_kicks_are_felt_as_the_wearer_set_it() {
        let mut r = Rig::new(FULL, |p| p.feel = 50);
        r.at(30.0, 1);
        r.says(PREG_MOVEMENT, Value::Int(3)).run(1);
        assert_eq!(r.e.preg.felt, 0.5, "their share of a big kick");
        r.run(3);
        assert_eq!(r.e.preg.felt, 0.0, "it ends by itself, also when the app forgets to say so");
        r.says(PREG_MOVEMENT, Value::Int(0)).run(1).says(PREG_MOVEMENT, Value::Int(4)).run(10);
        assert!(r.e.preg.felt > 0.2);
        r.e.set_safe_mode(true);
        r.run(1);
        assert_eq!(r.e.preg.felt, 0.0);
        r.e.set_safe_mode(false);
        r.run(1);
        assert!(r.e.preg.felt > 0.0);
        r.app(false);
        r.run(7);
        assert_eq!(r.e.preg.felt, 0.0, "the app closed in the middle of one");

        let mut r = Rig::new(FULL, |p| (p.feel, p.with_app) = (100, false));
        r.at(30.0, 1).says(PREG_MOVEMENT, Value::Int(3)).run(1);
        assert_eq!((r.e.preg.felt, r.slot()), (0.0, Slot::default()), "turned off");
    }

    #[test]
    fn it_reaches_a_shocker_only_after_a_yes_of_its_own() {
        for app in [false, true] {
            let mut r = Rig::new(FULL, |_| ());
            shockable(&mut r, app);
            r.at(38.0, 1).says(PREG_MOVEMENT, Value::Int(3)).run(3);
            assert!(r.out.iter().all(|a| !matches!(a, Action::Shock { intensity, duration_ms, .. } if *intensity > 15 || *duration_ms > 1000)), "their maximum");
            assert_eq!(r.shocks(), usize::from(app), "a kick");
            r.says(PREG_MOVEMENT, Value::Int(0)).run(1).says(PREG_MOVEMENT, Value::Int(1)).run(2);
            assert_eq!(r.shocks(), 0, "too soon after it");
            r.run(25).says(PREG_LABOR, Value::Int(2)).says(PREG_MOVEMENT, Value::Int(4)).run(2);
            assert_eq!(r.shocks(), usize::from(app), "a contraction");
            r.born();
            assert_eq!(r.shocks(), usize::from(app), "the birth");
            r.e.set_safe_mode(true);
            r.run(25).says(PREG_MOVEMENT, Value::Int(0)).run(1).says(PREG_MOVEMENT, Value::Int(3)).run(2);
            assert_eq!(r.shocks(), 0, "Safety mode");
        }
    }

    fn finish_inside(r: &mut Rig) {
        for _ in 0..20 {
            r.says(PUSSY, Value::Float(0.9)).run(1).says(PUSSY, Value::Float(0.3)).run(1);
        }
        r.says(PUSSY, Value::Float(0.9)).run(8).says(PUSSY, Value::Float(0.0)).run(3);
    }

    #[test]
    fn who_it_was_is_kept_and_nothing_is_started() {
        let mut r = Rig::new(FULL, |_| ());
        finish_inside(&mut r);
        let w = r.slot().wait.expect("noticed");
        assert_eq!((w.times, w.babies, w.hit), (1, 0, None));
        assert!(!r.wrote() && !r.e.preg_status().unwrap().waiting, "the app says whether there is a wait");
        r.run(200);
        assert!(r.slot().wait.is_none(), "the app didn't count it");

        // The app noticed it before they were done: still one.
        r.says(PREG_WAITING, Value::Bool(true)).run(12);
        assert!(r.slot().wait.is_some());
        finish_inside(&mut r);
        assert_eq!(r.slot().wait.as_ref().map(|w| w.times), Some(1));
        r.run(400);
        let since = r.slot().wait.expect("it waits as long as the app does").since;
        r.says(PREG_WAITING, Value::Bool(false)).at(2.0, 1);
        let p = r.slot().now.expect("it took");
        assert_eq!((p.since, p.times, p.hit), (since, 1, Some(0)));
        // While there is one, nothing more comes of it.
        r.run(120);
        finish_inside(&mut r);
        assert!(r.slot().wait.is_none());

        let mut r = Rig::new(FULL, |_| ());
        r.says(PREG_WAITING, Value::Bool(true)).run(200).says(PREG_WAITING, Value::Bool(false)).run(12);
        assert_eq!((r.slot().wait, r.slot().now), (None, None), "it didn't take");
    }

    #[test]
    fn eggs_are_told_by_the_water_that_never_broke() {
        let mut r = Rig::new(FULL, |p| p.hatch_h = 1);
        r.at(39.0, 2).says(PREG_LABOR, Value::Int(1)).run(30).says(PREG_LABOR, Value::Int(3)).run(5).born();
        let b = r.e.preg_book();
        assert!(b.past[0].eggs && b.kids.is_empty() && b.nests.len() == 1);
        r.app(false);
        r.now += 3_600_000;
        r.run(2);
        assert_eq!(r.e.preg_book().kids.len(), 2, "hatched, with the app closed");
    }

    #[test]
    fn the_older_app_works_too() {
        let mut r = Rig::new(&[(IS_PREGNANT, Bool), (CHILD_COUNT, Int), (GESTATION, Float)], |_| ());
        r.says(IS_PREGNANT, Value::Bool(true)).says(CHILD_COUNT, Value::Int(3)).says(GESTATION, Value::Float(0.5)).run(12);
        assert_eq!(r.slot().now.map(|p| p.babies), Some(3));
        r.says(IS_PREGNANT, Value::Bool(false)).says(GESTATION, Value::Float(0.0)).run(12);
        assert!(r.slot().now.is_none() && r.slot().past.is_empty(), "stopped half way");
        r.says(IS_PREGNANT, Value::Bool(true)).says(GESTATION, Value::Float(1.0)).run(12);
        r.says(IS_PREGNANT, Value::Bool(false)).says(GESTATION, Value::Float(0.0)).run(12);
        assert_eq!(r.slot().past.len(), 1, "born");
    }

    #[test]
    fn its_time_is_measured() {
        let mut r = Rig::new(FULL, |_| ());
        r.at(10.0, 1);
        assert!(!r.e.preg.app.paced);
        // A week in 20 minutes.
        for i in 1..=10 {
            r.says(VPS_STAGE, Value::Float((10.0 + i as f32 * 0.1) / 40.0)).run(120);
        }
        let p = r.slot().now.unwrap();
        assert!(r.e.preg.app.paced && (780..=880).contains(&(p.length / 60_000)), "{}", p.length / 60_000);
        assert!((p.week(r.now) - 11.0).abs() < 0.1);
    }
}
