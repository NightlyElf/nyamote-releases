//! What linked partners tell each other through the server (SPEC "Between linked partners"): who is in heat, finishing
//! together, what goes from one to the other, and whose hand that was. Their avatars only said who they are.
//!
//! Each kind has its own switch. Only words and numbers come of it: nothing here reaches a device.

use nyamote_protocol::bridge::BridgeMsg;
use nyamote_protocol::close::{Close, Given, DRINK_SECS, SYNC_SECS};
use nyamote_protocol::kink::HeatKind;
use nyamote_protocol::species::Species;
use serde::Serialize;

use super::{Action, Engine};
use crate::close::{Book, Swallowed};
use crate::integrations::xsoverlay::Topic;
use crate::vore::clean_name;

/// Two who were in each other began at the same time, give or take this.
const SAME_START: u32 = 5_000;
/// What came through the server and what the avatars say about it are this far apart at most.
const SERVER_LATE: i64 = 20_000;
const AVATAR_LATE: i64 = 45_000;
/// A hand on a head, and the headpat felt there.
const PAT_LATE: i64 = 2_500;
const PAT_GAP: i64 = 1_000;
const TOP: usize = 5;
/// Someone more in heat makes everyone this much more aroused.
const MORE_HEAT: f32 = 0.1;
const MOST_HEAT: f32 = 0.8;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct CloseLive {
    /// Linked partners who are in heat.
    pub heat: Vec<String>,
    pub today: Swallowed,
    pub total: Swallowed,
    /// Who gave the most headpats.
    pub pats: Vec<(String, u32)>,
    /// The last thing that happened, and when.
    pub last: Option<(String, i64)>,
}

/// How a linked partner is, as their bridge says.
#[derive(Debug)]
struct Mood {
    name: String,
    heat: Option<HeatKind>,
    pats: bool,
}

#[derive(Debug, Default)]
pub(super) struct Closely {
    pub(super) book: Book,
    pub live: CloseLive,
    moods: Vec<Mood>,
    /// What the partners were told, and which ones.
    told: Option<(Close, Vec<String>)>,
    came_at: Option<i64>,
    /// Finishes that came through the server: their avatar says them too.
    given: Vec<(u16, i64)>,
    drank_at: Option<i64>,
    /// How much was last milked out of the wearer.
    milked: Option<(u16, i64)>,
    /// Hands on a head, and headpats felt that nobody's hand was found for.
    hands: Vec<(String, i64)>,
    felt: Vec<i64>,
    pat_at: Option<i64>,
    show: bool,
    save: bool,
}

fn since(t: Option<i64>, now: i64, most: i64) -> bool {
    t.is_some_and(|t| (0..=most).contains(&(now - t)))
}

impl Engine {
    /// What was kept, from the file.
    pub fn set_close_book(&mut self, book: Book) {
        self.close.book = book;
        self.close.show = true;
    }

    /// The switch is on, and there is someone to tell.
    fn close_on(&self, on: impl Fn(&crate::nearby::NearbySettings) -> bool) -> bool {
        let n = &self.integ.settings.nearby;
        n.enabled && n.meet && on(n) && !self.together.live.linked.is_empty() && !self.safe_mode && self.safety == 0
    }

    fn close_say(&mut self, out: &mut Vec<Action>, what: Close) {
        self.server(out, BridgeMsg::Close { what });
    }

    fn close_news(&mut self, out: &mut Vec<Action>, topic: Topic, title: &'static str, text: String) {
        self.close.live.last = Some((text.clone(), self.near_now()));
        self.close.show = true;
        self.vr(out, topic, 0, title, text);
    }

    /// The wearer finished, whatever showed it.
    pub(super) fn close_came(&mut self, out: &mut Vec<Action>) {
        self.stream_came();
        self.calm_came(out);
        self.grow_for(out, super::height::Grew::Came);
        let now = self.near_now();
        if self.close_on(|n| n.both) && !since(self.close.came_at, now, SYNC_SECS as i64 * 1000) {
            self.close.came_at = Some(now);
            self.close_say(out, Close::Came);
        }
    }

    /// The server says who finished at the same time.
    pub(super) fn close_together(&mut self, out: &mut Vec<Action>, names: &[String], first: bool) {
        let names: Vec<String> = names.iter().map(|n| clean_name(n)).filter(|n| !n.is_empty()).take(20).collect();
        if names.is_empty() || !self.close_on(|n| n.both) {
            return;
        }
        // The stats keep no names.
        let book = &mut self.sps.book;
        book.synced = book.synced.saturating_add(u32::from(first));
        book.synced_most = book.synced_most.max(names.len() as u8 + 1);
        self.sps_changed(out);
        self.close_news(out, Topic::Sps, "Together", format!("You came together with {}.", names.join(" and ")));
    }

    /// The wearer finished in someone: their bridge hears it before their avatar can.
    pub(super) fn close_gave(&mut self, out: &mut Vec<Action>, shots: Vec<Given>, since: Option<u32>) {
        if let Some(since) = since.filter(|_| self.close_on(|n| n.finish)) {
            let species = self.worn();
            self.close_say(out, Close::Gave { shots, species, since });
        }
    }

    /// Their avatar says one that the server told already. Only once: another one can be just as much.
    pub(super) fn close_told(&mut self, ml: u16, now: i64) -> bool {
        self.close.given.retain(|g| since(Some(g.1), now, AVATAR_LATE));
        let i = self.close.given.iter().position(|g| g.0 == ml);
        i.map(|i| self.close.given.remove(i)).is_some()
    }

    /// Something a linked partner's bridge says.
    pub(super) fn on_close(&mut self, out: &mut Vec<Action>, from: &str, what: Close) {
        let now = self.near_now();
        let from = Some(clean_name(from)).filter(|n| !n.is_empty()).unwrap_or_else(|| "Someone".into());
        match what.tidy() {
            Close::Mood { heat, pats } if self.close_on(|_| true) => {
                let was = self.close.moods.iter().position(|m| m.name == from).map(|i| self.close.moods.remove(i));
                if heat.is_some() && was.is_none_or(|m| m.heat.is_none()) && self.close_on(|n| n.heat) {
                    let what = if heat == Some(HeatKind::Rut) { "rut" } else { "heat" };
                    self.close_news(out, Topic::Kinks, "In heat", format!("{from} is in {what}."));
                }
                self.close.moods.push(Mood { name: from, heat, pats });
            }
            Close::Gave { shots, species, since } if self.close_on(|n| n.finish) => self.close_given(out, &from, &shots, species, since, now),
            Close::Drink if self.close_on(|n| n.drink) => {
                if let Some((ml, _)) = self.close.milked.take_if(|m| since(Some(m.1), now, SERVER_LATE)) {
                    self.close_news(out, Topic::Kinks, "Milked", format!("{from} drank {ml} ml of your milk."));
                }
            }
            Close::Milked { ml } if self.close_on(|n| n.drink) && since(self.close.drank_at, now, DRINK_SECS as i64 * 1000) => {
                self.close_swallow(Swallowed { milk: f64::from(ml), ..Swallowed::default() });
                self.close_news(out, Topic::Kinks, "Milk", format!("You drank {ml} ml of {from}'s milk."));
            }
            Close::Pat if self.close_on(|n| n.pats) => {
                self.close.felt.retain(|t| since(Some(*t), now, PAT_LATE));
                if self.close.felt.is_empty() {
                    self.close.hands.push((from, now));
                    let extra = self.close.hands.len().saturating_sub(20);
                    self.close.hands.drain(..extra);
                } else {
                    self.close.felt.remove(0);
                    self.close_patted(&from);
                }
            }
            _ => {}
        }
    }

    /// Only when it was in the wearer: a partner can be in someone else next to them.
    fn close_given(&mut self, out: &mut Vec<Action>, from: &str, shots: &[Given], species: Species, theirs: u32, now: i64) {
        let Some(mine) = self.near_age(false) else { return };
        let alone = self.together.live.linked.len() == 1 && self.company().len() == 1;
        // Otherwise their avatar tells it, to whoever is close enough.
        if !alone && mine.abs_diff(theirs) > SAME_START {
            return;
        }
        self.carry_species(species, now);
        for s in shots {
            if !self.carry_knows(s.ml, SERVER_LATE, now) {
                self.close.given.push((s.ml, now));
                self.near_came(out, s.ml, false);
            }
            if s.eggs > 0 && self.taken_oral(s.ml, now) {
                self.close_swallow(Swallowed { eggs: u64::from(s.eggs), ..Swallowed::default() });
            }
        }
        if !shots.is_empty() {
            self.scent_name(from);
        }
    }

    pub(super) fn close_swallow(&mut self, what: Swallowed) {
        let now = self.near_now();
        self.close_seed();
        self.close.book.swallow(what, now);
        (self.close.show, self.close.save) = (true, true);
    }

    /// The stats knew for longer how much went into the mouth.
    fn close_seed(&mut self) {
        if !std::mem::replace(&mut self.close.book.seeded, true) {
            let zones = &self.sps.book.zones;
            self.close.book.total.cum += zones.iter().filter(|z| z.kind == crate::depth::ZoneKind::Socket && crate::pregnancy::oral(&z.name)).map(|z| z.sum.taken).sum::<f64>();
            (self.close.show, self.close.save) = (true, true);
        }
    }

    /// The wearer drinks from whoever is close.
    pub(super) fn close_drink(&mut self, out: &mut Vec<Action>) {
        if self.close_on(|n| n.drink) {
            self.close.drank_at = Some(self.near_now());
            self.close_say(out, Close::Drink);
        }
    }

    /// Someone's avatar milked the wearer of this much.
    pub(super) fn close_milked(&mut self, out: &mut Vec<Action>, ml: f64) {
        let ml = ml.round().clamp(0.0, f64::from(u16::MAX)) as u16;
        if ml > 0 && self.close_on(|n| n.drink) {
            self.close.milked = Some((ml, self.near_now()));
            self.close_say(out, Close::Milked { ml });
        }
    }

    /// The wearer's hand is on someone's head.
    pub(super) fn close_reached(&mut self, out: &mut Vec<Action>) {
        let now = self.near_now();
        if self.close_on(|n| n.pats) && !since(self.close.pat_at, now, PAT_GAP) {
            self.close.pat_at = Some(now);
            self.close_say(out, Close::Pat);
        }
    }

    /// The wearer felt a headpat.
    pub(super) fn close_felt(&mut self) {
        if !self.close_on(|n| n.pats) {
            return;
        }
        let now = self.near_now();
        self.close.hands.retain(|h| since(Some(h.1), now, PAT_LATE));
        // The newest one: a hand that was there before may have been on someone else.
        match self.close.hands.pop() {
            Some((name, _)) => self.close_patted(&name),
            None => self.close.felt.push(now),
        }
    }

    fn close_patted(&mut self, name: &str) {
        self.close.book.patted(name);
        self.close.live.last = Some((format!("{name} patted your head."), self.near_now()));
        (self.close.show, self.close.save) = (true, true);
    }

    pub(super) fn close_forget_pats(&mut self) {
        self.close.book.patters.clear();
        (self.close.show, self.close.save) = (true, true);
    }

    /// The stats were reset.
    pub(super) fn close_forget_swallowed(&mut self) {
        let b = &mut self.close.book;
        (b.total, b.today, b.seeded) = Default::default();
        b.seeded = true;
        (self.close.show, self.close.save) = (true, true);
    }

    /// How high heat brings the wearer now, their own and that of those close by. `more`: with a racing heart.
    pub(super) fn close_heat(&self, own: bool, more: f32) -> Option<f32> {
        let others = if self.close_on(|n| n.heat) { self.close.moods.iter().filter(|m| m.heat.is_some()).count() } else { 0 };
        let all = others + usize::from(own);
        (all > 0).then(|| (super::kink::HEAT_AROUSED + more + MORE_HEAT * (all - 1) as f32).min(MOST_HEAT))
    }

    /// Called every ~50 ms. True when the window has something new to show.
    pub(super) fn close_tick(&mut self, out: &mut Vec<Action>, now: i64) -> bool {
        self.close_seed();
        if self.close.book.new_day(now) {
            self.close.show = true;
        }
        let linked = self.together.live.linked.clone();
        self.close.moods.retain(|m| linked.contains(&m.name));
        self.close_mood(out, &linked);
        self.close_guess(now);
        if std::mem::take(&mut self.close.save) {
            out.push(Action::SaveClose(Box::new(self.close.book.clone())));
        }
        let heat: Vec<String> = if self.close_on(|n| n.heat) { self.close.moods.iter().filter(|m| m.heat.is_some()).map(|m| m.name.clone()).collect() } else { Vec::new() };
        if !std::mem::take(&mut self.close.show) && heat == self.close.live.heat {
            return false;
        }
        let c = &mut self.close;
        let live = CloseLive { heat, today: c.book.today, total: c.book.total, pats: c.book.top(TOP), last: c.live.last.take() };
        c.live = live;
        true
    }

    /// Tell how the wearer is when that changed, or someone new is linked.
    fn close_mood(&mut self, out: &mut Vec<Action>, linked: &[String]) {
        let heat = self.kink_heat().filter(|_| self.close_on(|n| n.heat));
        let mood = Close::Mood { heat, pats: self.close_on(|n| n.pats) };
        let quiet = Close::Mood { heat: None, pats: false };
        let was = self.close.told.take();
        if linked.is_empty() {
            return;
        }
        let due = match &was {
            Some((m, to)) => *m != mood || mood != quiet && linked.iter().any(|n| !to.contains(n)),
            None => mood != quiet,
        };
        if due {
            self.close_say(out, mood.clone());
        }
        self.close.told = Some((mood, linked.to_vec()));
    }

    /// Nobody's hand sent word of a headpat, as with an older package. With only one person here it can't be anyone else.
    fn close_guess(&mut self, now: i64) {
        let old = self.close.felt.iter().filter(|t| !since(Some(**t), now, PAT_LATE)).count();
        if old == 0 {
            return;
        }
        self.close.felt.retain(|t| since(Some(*t), now, PAT_LATE));
        let [only] = &self.together.live.linked[..] else { return };
        let only = only.clone();
        if self.close_on(|n| n.pats) && self.company().len() == 1 && self.close.moods.iter().any(|m| m.name == only && m.pats) {
            (0..old).for_each(|_| self.close_patted(&only));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use nyamote_protocol::bridge::ServerMsg;
    use nyamote_protocol::prefabs::CounterKind;
    use nyamote_protocol::value::{ParamKind, Value};

    use super::super::tests::{desc_with, ready};
    use super::super::{KinkCmd, OscOut, UiEvent, Vrc};
    use super::*;
    use crate::integrations::IntegrationSettings;
    use crate::nearby::{IN, OUT, REACH};
    use crate::vrclog::LogEvent;

    const T0: i64 = 1_790_000_000_000;
    const PLUG: &str = "OGB/Pen/P/PenOthers";
    const MOUTH: &str = "OGB/Orf/Blowjob/PenOthers";
    const ASS: &str = "OGB/Orf/Ass/PenOthers";
    const PAT: &str = "Nyamote/Touch/HeadPat";
    const QUIET: Close = Close::Mood { heat: None, pats: false };

    struct Rig {
        e: Engine,
        now: i64,
    }

    fn all_on(s: &mut IntegrationSettings) {
        let n = &mut s.nearby;
        (n.enabled, n.meet, n.finish, n.kinks, n.heat, n.both, n.drink, n.pats) = (true, true, true, true, true, true, true, true);
        s.adult.sps.enabled = true;
        s.counters.headpat.enabled = true;
        s.xsoverlay.enabled = true;
        (s.adult.pregnancy.enabled, s.adult.pregnancy.plan.run, s.adult.pregnancy.plan.people) = (true, true, true);
        let k = &mut s.adult.kink;
        (k.enabled, k.milk.on) = (true, true);
    }

    impl Rig {
        fn with(names: &[&str], change: &dyn Fn(&mut IntegrationSettings)) -> Self {
            let mut e = ready();
            let mut s = IntegrationSettings::default();
            all_on(&mut s);
            change(&mut s);
            e.set_vrchat(Vrc::Files);
            e.set_integrations(s);
            e.preg_tick(T0);
            let lines: Vec<String> = (0..8).flat_map(|i| [format!("{OUT}{i}"), format!("{IN}{i}")]).collect();
            let mut params: Vec<(&str, ParamKind)> = lines.iter().map(|n| (n.as_str(), ParamKind::Bool)).collect();
            params.extend([(PLUG, ParamKind::Float), (MOUTH, ParamKind::Float), (ASS, ParamKind::Float), (PAT, ParamKind::Bool), (REACH, ParamKind::Bool), ("ZArousal", ParamKind::Float), ("ZisStimulated", ParamKind::Bool)]);
            e.on_avatar(desc_with(&params));
            e.on_param(REACH, Value::Bool(false));
            let mut r = Self { e, now: T0 };
            r.run(1);
            r.link(names);
            r
        }

        fn new(names: &[&str]) -> Self {
            Self::with(names, &|_| ())
        }

        fn link(&mut self, names: &[&str]) {
            self.server(ServerMsg::Together { names: names.iter().map(|n| (*n).into()).collect() });
        }

        fn server(&mut self, m: ServerMsg) -> Vec<Action> {
            self.e.on_server(m, Instant::now())
        }

        fn hear(&mut self, from: &str, what: Close) -> Vec<Action> {
            self.server(ServerMsg::Close { from: from.into(), what })
        }

        fn run(&mut self, secs: i64) -> Vec<Action> {
            self.ms(secs * 1000)
        }

        fn ms(&mut self, ms: i64) -> Vec<Action> {
            let step = |r: &mut Self| {
                r.now += 50;
                r.e.sps_tick(r.now).0
            };
            (0..ms / 50).flat_map(|_| step(self)).collect()
        }

        fn live(&mut self) -> CloseLive {
            self.ms(50);
            self.e.status().integrations.close
        }

        fn set(&mut self, f: impl Fn(&mut IntegrationSettings)) {
            let mut s = self.e.integrations().clone();
            f(&mut s);
            self.e.set_integrations(s);
        }

        /// The wearer's cock is in someone, and they say that they came.
        fn came(&mut self) -> Vec<Close> {
            self.e.on_param(PLUG, Value::Float(0.8));
            self.run(2);
            let (mut out, now) = (Vec::new(), self.now);
            assert!(self.e.sps_said(&mut out, now, None));
            said(&out)
        }

        /// Another headpat, late enough to count.
        fn pat(&mut self) {
            std::thread::sleep(std::time::Duration::from_millis(CounterKind::Headpat.cooldown_ms() + 20));
            self.e.on_param(PAT, Value::Bool(true));
            self.e.on_param(PAT, Value::Bool(false));
        }
    }

    fn said(out: &[Action]) -> Vec<Close> {
        out.iter().filter_map(|a| if let Action::Server(BridgeMsg::Close { what }) = a { Some(what.clone()) } else { None }).collect()
    }

    fn news(out: &[Action]) -> Vec<&str> {
        out.iter().filter_map(|a| if let Action::Ui(UiEvent::Vr { body, .. }) = a { Some(body.as_str()) } else { None }).collect()
    }

    fn heat(kind: HeatKind) -> Close {
        Close::Mood { heat: Some(kind), pats: false }
    }

    #[test]
    fn heat_spreads_to_who_wants_it() {
        let mut r = Rig::new(&["Fox", "Ash"]);
        assert_eq!(r.e.kink_arousal(), None);
        assert_eq!(news(&r.hear("Fox", heat(HeatKind::Rut))), ["Fox is in rut."]);
        assert!(news(&r.hear("Fox", heat(HeatKind::Heat))).is_empty(), "said once");
        assert_eq!((r.e.kink_arousal(), r.live().heat), (Some(0.5), vec!["Fox".to_owned()]));
        r.hear("Ash", heat(HeatKind::Heat));
        assert!((r.e.kink_arousal().unwrap() - 0.6).abs() < 1e-6);
        // Whoever leaves takes it along.
        r.link(&["Ash"]);
        assert_eq!((r.live().heat, r.e.kink_arousal()), (vec!["Ash".to_owned()], Some(0.5)));
        r.set(|s| s.nearby.heat = false);
        assert_eq!((r.live().heat.len(), r.e.kink_arousal()), (0, None));
        r.set(|s| s.nearby.heat = true);
        assert_eq!(r.live().heat, ["Ash"]);
        r.e.set_safe_mode(true);
        assert_eq!(r.e.kink_arousal(), None);
        r.run(1);
        r.e.set_safe_mode(false);
        r.run(1);
        assert_eq!((r.live().heat.len(), r.e.kink_arousal()), (0, None), "the link ended");
        // Never past this, however many there are.
        let names: Vec<String> = (0..9).map(|n| format!("P{n}")).collect();
        let mut r = Rig::new(&names.iter().map(String::as_str).collect::<Vec<_>>());
        names.iter().for_each(|n| drop(r.hear(n, heat(HeatKind::Heat))));
        assert_eq!(r.e.kink_arousal(), Some(MOST_HEAT));
    }

    #[test]
    fn the_others_hear_about_ones_own_heat_when_it_changes() {
        let mut r = Rig::with(&[], &|s| (s.nearby.pats, s.adult.kink.heat.on) = (false, true));
        r.e.kink_command(KinkCmd::Heat { on: true });
        assert!(said(&r.run(2)).is_empty(), "nobody is linked");
        r.link(&["Fox"]);
        assert_eq!(said(&r.run(2)), [heat(HeatKind::Heat)]);
        r.link(&["Fox", "Ash"]);
        assert_eq!(said(&r.run(2)).len(), 1, "for the new one");
        r.link(&["Fox"]);
        assert!(said(&r.run(2)).is_empty());
        r.set(|s| s.nearby.heat = false);
        assert_eq!(said(&r.run(2)), [QUIET]);
        assert!(said(&r.run(2)).is_empty());
        r.link(&["Ash"]);
        assert!(said(&r.run(2)).is_empty(), "nothing to tell");
    }

    #[test]
    fn finishing_together_counts_once_and_names_nobody_in_the_stats() {
        let mut r = Rig::new(&["Fox", "Ash"]);
        let out = r.came();
        assert_eq!(out.iter().filter(|c| **c == Close::Came).count(), 1);
        let both = |names: &[&str], first| ServerMsg::CameTogether { names: names.iter().map(|n| (*n).into()).collect(), first };
        let out = r.server(both(&["Fox"], true));
        assert_eq!(news(&out), ["You came together with Fox."]);
        assert!(out.iter().any(|a| matches!(a, Action::SaveSps(b) if b.synced == 1 && !serde_json::to_string(b).unwrap().contains("Fox"))));
        r.server(both(&["Fox", "Ash"], false));
        assert_eq!((r.e.sps.book.synced, r.e.sps.book.synced_most), (1, 3));
        assert_eq!(r.live().last.unwrap().0, "You came together with Fox and Ash.");
        // Said in another way a moment later: still the same one.
        let mut out = Vec::new();
        r.e.close_came(&mut out);
        assert!(out.is_empty());
        r.run(11);
        r.e.close_came(&mut out);
        assert_eq!(said(&out), [Close::Came]);
        r.set(|s| s.nearby.both = false);
        r.server(both(&["Fox"], true));
        assert_eq!(r.e.sps.book.synced, 1);
        r.run(60);
        assert!(!r.came().contains(&Close::Came));
    }

    #[test]
    fn what_they_gave_arrives_through_the_server() {
        let gave = |ml, since| Close::Gave { shots: vec![Given { ml, eggs: 4 }], species: Species::Insectoid, since };
        let mut r = Rig::new(&["Fox", "Ash"]);
        r.hear("Fox", gave(300, 0));
        assert_eq!(r.live().total, Swallowed::default(), "nobody was in");
        r.e.on_param(MOUTH, Value::Float(0.8));
        r.run(20);
        r.hear("Fox", gave(300, 2_000));
        assert_eq!(r.live().total, Swallowed::default(), "that was in someone else");
        r.hear("Fox", gave(300, 18_000));
        let full = Swallowed { cum: 300.0, milk: 0.0, eggs: 4 };
        assert_eq!((r.live().today, r.live().total), (full, full));
        assert_eq!(r.e.sps_view(r.now).total.creampies, 1);
        // Their avatar says it too, a little later.
        r.run(5);
        let now = r.now;
        assert!(r.e.close_told(300, now) && !r.e.close_told(300, now));
        // In another hole, nothing is swallowed.
        r.e.on_param(MOUTH, Value::Float(0.0));
        r.run(130);
        r.e.on_param(ASS, Value::Float(0.8));
        r.run(3);
        r.hear("Ash", gave(100, 3_000));
        assert_eq!((r.live().total, r.e.sps_view(r.now).total.creampies), (full, 2));
        r.e.sps_reset();
        assert_eq!(r.live().total, Swallowed::default());
        let mut r = Rig::with(&["Fox"], &|s| s.nearby.finish = false);
        r.e.on_param(MOUTH, Value::Float(0.8));
        r.run(20);
        r.hear("Fox", gave(300, 20_000));
        assert_eq!(r.live().total, Swallowed::default());
    }

    #[test]
    fn a_scent_only_has_the_name_of_who_said_it_was_them() {
        let mut r = Rig::with(&["Fox"], &|s| {
            let k = &mut s.adult.kink.more.scent;
            (k.on, k.show, k.names) = (true, true, true);
        });
        let gave = |since| Close::Gave { shots: vec![Given { ml: 300, eggs: 0 }, Given { ml: 200, eggs: 0 }], species: Species::Dragon, since };
        let scent = |r: &mut Rig| {
            r.run(1);
            let l = r.e.status().integrations.kink.more.clone();
            (l.scent_by, l.scented)
        };
        r.e.on_param(ASS, Value::Float(0.8));
        r.run(20);
        // Someone finished, and the only linked partner is here. That doesn't make it theirs.
        r.e.more_came_in(Some(20.0));
        assert_eq!(scent(&mut r), (String::new(), 1));
        r.run(20);
        r.hear("Fox", gave(2_000));
        assert_eq!(scent(&mut r), (String::new(), 1), "Fox was in someone else");
        r.hear("Fox", gave(41_000));
        assert_eq!(scent(&mut r), ("Fox".into(), 1), "theirs counts from one");
        r.run(20);
        r.hear("Fox", gave(62_000));
        assert_eq!(scent(&mut r), ("Fox".into(), 2), "two cocks are one finish");
        r.run(20);
        r.e.more_came_in(None);
        assert_eq!(scent(&mut r), (String::new(), 3), "and then someone nobody knows");
    }

    #[test]
    fn a_finish_tells_how_much_it_was_and_since_when() {
        let mut r = Rig::new(&["Fox"]);
        r.e.on_param(PLUG, Value::Float(0.8));
        r.run(8);
        let all = r.came();
        let Some(Close::Gave { shots, since, .. }) = all.iter().find(|c| matches!(c, Close::Gave { .. })) else { panic!("{all:?}") };
        assert!(shots.len() == 1 && shots[0].ml == 125 && (9_000..=10_500).contains(since), "{shots:?} {since}");
        r.link(&[]);
        r.run(61);
        assert!(r.came().is_empty(), "nobody is linked");
    }

    #[test]
    fn what_was_swallowed_before_is_there_from_the_start() {
        let mut r = Rig::new(&[]);
        let mut book = crate::spstats::Book::default();
        let zone = |name: &str, taken| crate::spstats::ZoneSum { kind: crate::depth::ZoneKind::Socket, name: name.into(), sum: crate::spstats::Sum { taken, ..Default::default() } };
        book.zones = vec![zone("Blowjob", 70.0), zone("Ass", 500.0)];
        r.e.set_sps_book(book);
        r.e.set_close_book(Book::default());
        let out = r.ms(50);
        assert!(out.iter().any(|a| matches!(a, Action::SaveClose(b) if b.seeded && b.total.cum == 70.0)));
        assert!(!r.run(2).iter().any(|a| matches!(a, Action::SaveClose(_))), "once");
        assert_eq!(r.live().today, Swallowed::default());
    }

    #[test]
    fn milk_goes_from_one_to_the_other() {
        let mut r = Rig::new(&["Fox"]);
        r.hear("Fox", Close::Milked { ml: 40 });
        assert_eq!(r.live().total.milk, 0.0, "they didn't drink");
        r.e.kink_command(KinkCmd::Near { n: 2 });
        r.run(2);
        let out = r.e.kink_command(KinkCmd::Near { n: 1 });
        assert_eq!(said(&out), [Close::Drink]);
        assert_eq!(news(&r.hear("Fox", Close::Milked { ml: 40 })), ["You drank 40 ml of Fox's milk."]);
        assert_eq!(r.live().total.milk, 40.0);
        r.run(21);
        r.hear("Fox", Close::Milked { ml: 40 });
        assert_eq!(r.live().total.milk, 40.0, "too late");
        // The other way round.
        let mut out = Vec::new();
        r.e.close_milked(&mut out, 33.4);
        assert_eq!(said(&out), [Close::Milked { ml: 33 }]);
        assert_eq!(news(&r.hear("Fox", Close::Drink)), ["Fox drank 33 ml of your milk."]);
        assert!(news(&r.hear("Fox", Close::Drink)).is_empty());
        r.set(|s| s.nearby.drink = false);
        let mut out = r.e.kink_command(KinkCmd::Near { n: 1 });
        r.e.close_milked(&mut out, 33.0);
        assert!(said(&out).is_empty());
    }

    #[test]
    fn a_headpat_gets_the_name_of_the_hand() {
        let mut r = Rig::new(&["Fox", "Ash"]);
        // One's own hand on someone's head.
        r.e.on_param(REACH, Value::Bool(true));
        let mut out = Vec::new();
        r.e.close_reached(&mut out);
        assert!(out.is_empty(), "said a moment ago");
        r.run(2);
        r.e.close_reached(&mut out);
        assert_eq!(said(&out), [Close::Pat]);
        // Theirs: the word of it comes before the touch, or after.
        r.hear("Fox", Close::Pat);
        r.pat();
        r.pat();
        r.ms(500);
        r.hear("Ash", Close::Pat);
        assert_eq!(r.live().pats, [("Ash".to_owned(), 1), ("Fox".to_owned(), 1)]);
        // A hand on someone else's head, and a pat that nobody claims.
        r.hear("Fox", Close::Pat);
        r.run(3);
        r.pat();
        r.run(3);
        r.hear("Ash", Close::Pat);
        assert_eq!(r.live().pats.iter().map(|p| p.1).sum::<u32>(), 2);
        r.e.reset_counter(CounterKind::Headpat);
        assert!(r.live().pats.is_empty());
    }

    #[test]
    fn without_the_sensor_it_is_only_sure_with_one_person_here() {
        let mut r = Rig::new(&["Fox"]);
        r.e.on_people(LogEvent::Player { name: "Foxy".into(), id: None, here: true });
        r.pat();
        r.run(3);
        assert!(r.live().pats.is_empty(), "they don't share it");
        r.hear("Fox", Close::Mood { heat: None, pats: true });
        r.pat();
        assert!(r.live().pats.is_empty(), "maybe word still comes");
        r.run(3);
        assert_eq!(r.live().pats, [("Fox".to_owned(), 1)]);
        r.e.on_people(LogEvent::Player { name: "Bo".into(), id: None, here: true });
        r.pat();
        r.run(3);
        assert_eq!(r.live().pats, [("Fox".to_owned(), 1)]);
    }

    #[test]
    fn nothing_of_it_moves_a_device_and_all_of_it_starts_off() {
        let n = crate::nearby::NearbySettings::default();
        assert!(!(n.heat || n.both || n.drink || n.pats));
        let mut r = Rig::with(&["Fox"], &|s| (s.vest.enabled, s.adult.toys.enabled) = (true, true));
        r.e.on_param(MOUTH, Value::Float(0.8));
        r.run(5);
        let mut out = Vec::new();
        for what in [heat(HeatKind::Heat), Close::Gave { shots: vec![Given { ml: 9, eggs: 1 }], species: Species::Slime, since: 5_000 }, Close::Drink, Close::Milked { ml: 5 }, Close::Pat] {
            out.extend(r.hear("Fox", what));
        }
        out.extend(r.run(3));
        let fine = |a: &Action| matches!(a, Action::Osc(OscOut::Param { .. }) | Action::Server(_) | Action::Ui(_) | Action::SaveSps(_) | Action::SaveClose(_) | Action::SaveKink(_) | Action::SavePregnancy(_) | Action::SaveBodies(_));
        assert!(out.iter().all(fine), "{:?}", out.iter().find(|a| !fine(a)));
    }
}
