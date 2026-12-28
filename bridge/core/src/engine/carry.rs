//! What two wearers know about the same finish (SPEC "Avatar Comms"): the one who was finished in answers that it
//! arrived, and with "Share pregnancies" the two show one result instead of a guess each. Their avatars only bring them
//! together, with a number from the server; how it goes is then sent through the server, for as long as it lasts.
//!
//! Only words and numbers come of it: nothing here reaches a device.

use std::collections::VecDeque;

use nyamote_protocol::bridge::BridgeMsg;
use nyamote_protocol::carry::{CarryStage, Carried};
use rand::Rng;

use super::{Action, Engine};
use crate::nearby::Signal;
use crate::pregnancy::{Carry, Slot};
use crate::species::Species;

/// No answer for this long after it was said: it is said again, this often.
const ANSWER: i64 = 15_000;
const AGAIN: u8 = 2;
/// The same finish said again within this is still the same one.
const SAME_FOR: i64 = 120_000;
/// They answer once it was quiet for this long.
const QUIET: i64 = 500;
/// More than one cock takes a while to tell. All of it is one share.
const SETTLE: i64 = 8_000;
/// The number is said again after this, this often in all, until their bridge has it.
const SAY_AGAIN: i64 = 12_000;
const SAY: u8 = 4;
/// What they are goes with a finish that comes this soon after.
const KIND_FOR: i64 = 60_000;
/// The wearer may take this long to answer whether someone finished inside, and only then a number comes.
const GAVE: i64 = 35 * 60_000;
/// Several cocks are counted in one go.
const ONE_GO: i64 = 5_000;
const MOST: usize = 60;
const MLS: usize = 16;

/// The pregnancy a try belongs to, when its wait began, and which try it is.
type Put = Option<(String, i64, Option<usize>)>;

#[derive(Debug)]
struct Sent {
    ml: u16,
    at: i64,
    times: u8,
}

/// Asked the server for a number, or saying it.
#[derive(Debug)]
struct Offer {
    token: u32,
    code: Option<u16>,
    at: i64,
    said: u8,
    carry: Carry,
}

#[derive(Debug, Default)]
pub(super) struct Carrying {
    /// Finishes the wearer's avatar told and nobody answered yet.
    sent: Vec<Sent>,
    /// Finishes heard lately, and answers that wait for a quiet moment.
    heard: Vec<(u16, i64)>,
    replies: VecDeque<u16>,
    /// What the one who finishes is, as their avatar said.
    kind: Option<(Species, i64)>,
    /// What came of what was just told.
    burst: Option<(Vec<Put>, i64)>,
    offer: Option<Offer>,
    /// Numbers that were sent on.
    codes: Vec<(u16, i64)>,
    /// The amounts heard for the next number, and those the wearer's avatar told itself.
    mls: Vec<u16>,
    gave: Vec<(u16, i64)>,
    /// The one of [`crate::pregnancy::Book::others`] it was counted for.
    mine: Option<(i64, i64)>,
    /// One that was shared before the wearer's own bridge counted it: when, and when it was taken for that.
    fresh: Option<(i64, Option<i64>)>,
    /// What the server was told on this connection.
    told: Option<bool>,
}

fn state_of(slot: &Slot, c: &Carry, now: i64, count_from: f64, worn: Species) -> Carried {
    let was = &c.state;
    let times = c.tries.len().clamp(1, 255) as u8;
    let ended = |stage| Carried { stage, times, until: was.until, began: was.began, length: was.length, ..Carried::default() };
    if was.over() {
        return was.clone();
    }
    let theirs = |hit: Option<usize>| hit.is_some_and(|h| c.tries.contains(&h));
    if let Some(w) = slot.wait.as_ref().filter(|w| w.since == c.since) {
        return Carried { stage: CarryStage::Waiting, until: w.until, times, began: w.since, ..Carried::default() };
    }
    if let Some(p) = slot.now.as_ref().filter(|p| p.since == c.since) {
        if !theirs(p.hit) {
            return ended(CarryStage::Missed);
        }
        let known = p.eggs || p.week(now) >= count_from;
        return Carried {
            stage: CarryStage::Pregnant,
            until: was.until,
            times,
            began: p.began,
            length: p.length,
            paused: p.paused,
            babies: if known { p.babies } else { 0 },
            eggs: p.eggs,
            labor: p.labor.as_ref().map_or(0, |l| l.phase(p.eggs)),
            born: None,
            kin: if known { p.kin.of(p.babies, worn) } else { Vec::new() },
        };
    }
    if let Some(p) = slot.past.iter().find(|p| p.since == c.since) {
        if !theirs(p.hit) {
            return ended(CarryStage::Missed);
        }
        return Carried { stage: CarryStage::Born, times, began: p.began, babies: p.babies, eggs: p.eggs, born: Some(p.born), kin: p.kin.of(p.babies, worn), labor: 0, paused: None, ..was.clone() };
    }
    ended(if was.stage == CarryStage::Pregnant { CarryStage::Ended } else { CarryStage::Missed })
}

impl Engine {
    fn carries(&self) -> bool {
        let n = &self.integ.settings.nearby;
        n.enabled && n.finish && n.carry && self.integ.settings.pregnancy_on()
    }

    /// What the wearer is, before their avatar tells a finish.
    pub(super) fn carry_kind(&mut self) {
        let mine = self.worn();
        if let Some(n) = Species::ALL.iter().position(|s| *s == mine) {
            self.near_say(Signal::Is(n as u16));
        }
    }

    /// The wearer's avatar tells this one. Someone should answer.
    pub(super) fn carry_gave(&mut self, ml: u16, now: i64) {
        self.carry.gave.retain(|g| (0..GAVE).contains(&(now - g.1)));
        self.carry.gave.push((ml, now));
        let extra = self.carry.gave.len().saturating_sub(MLS);
        self.carry.gave.drain(..extra);
        self.carry.sent.push(Sent { ml, at: now, times: 0 });
        let extra = self.carry.sent.len().saturating_sub(8);
        self.carry.sent.drain(..extra);
    }

    /// Their answer.
    pub(super) fn carry_got(&mut self, ml: u16) {
        if let Some(i) = self.carry.sent.iter().position(|s| s.ml == ml) {
            self.carry.sent.remove(i);
        }
    }

    pub(super) fn carry_is(&mut self, n: u16, now: i64) {
        if let Some(s) = Species::ALL.get(usize::from(n)) {
            self.carry.kind = Some((*s, now));
        }
    }

    /// The same, from the server.
    pub(super) fn carry_species(&mut self, kind: Species, now: i64) {
        self.carry.kind = Some((kind, now));
    }

    /// Whether this one was heard in the last `ms`.
    pub(super) fn carry_knows(&self, ml: u16, ms: i64, now: i64) -> bool {
        self.carry.heard.iter().any(|h| h.0 == ml && (0..ms).contains(&(now - h.1)))
    }

    /// Someone in the wearer finished. False when it was heard before.
    pub(super) fn carry_heard(&mut self, ml: u16, again: bool, now: i64) -> bool {
        let c = &mut self.carry;
        c.heard.retain(|h| (0..SAME_FOR).contains(&(now - h.1)));
        let known = again && c.heard.iter().any(|h| h.0 == ml);
        if !known {
            c.heard.push((ml, now));
            c.mls.push(ml);
            let extra = c.mls.len().saturating_sub(MLS);
            c.mls.drain(..extra);
        }
        if c.replies.len() < 8 {
            c.replies.push_back(ml);
        }
        !known
    }

    /// What became of a finish that their avatar told: this try, or none.
    pub(super) fn carry_put(&mut self, put: Put, now: i64) {
        if let (Some((key, since, Some(at))), Some((kind, _))) = (&put, self.carry.kind.filter(|k| (0..KIND_FOR).contains(&(now - k.1)))) {
            if let Some(w) = self.preg.book.slots.get_mut(key).and_then(|s| s.wait.as_mut()).filter(|w| w.since == *since) {
                w.kinds.insert(*at, kind);
            }
        }
        if !self.carries() {
            return;
        }
        let b = self.carry.burst.get_or_insert_with(|| (Vec::new(), now));
        b.1 = now;
        b.0.push(put);
    }

    /// The server needs to know how a try goes, once all of them are told.
    fn carry_offer(&mut self, out: &mut Vec<Action>, now: i64) {
        let Some((puts, _)) = self.carry.burst.take_if(|b| now - b.1 >= SETTLE) else { return };
        let mls = std::mem::take(&mut self.carry.mls);
        if !self.connected {
            return;
        }
        let mut carry = Carry { state: Carried { stage: CarryStage::Missed, until: now, times: puts.len() as u8, ..Carried::default() }, ..Carry::default() };
        if let Some((key, since, _)) = puts.iter().flatten().next().cloned() {
            carry.tries = puts.iter().flatten().filter(|p| p.1 == since).filter_map(|p| p.2).collect();
            (carry.key, carry.since, carry.state) = (key, since, Carried { stage: CarryStage::Waiting, ..Carried::default() });
            carry.state = self.carry_state(&carry, now);
        }
        let ids = self.preg.book.carries.iter().filter(|c| c.since == carry.since && c.key == carry.key && !c.state.over()).map(|c| c.id).collect();
        let token = rand::thread_rng().gen();
        let who = self.integ.settings.nearby.carry_who;
        self.server(out, BridgeMsg::CarryOffer { token, who, ids, mls, state: carry.state.clone() });
        self.carry.offer = Some(Offer { token, code: None, at: now, said: 0, carry });
    }

    fn carry_state(&self, c: &Carry, now: i64) -> Carried {
        let none = Slot::default();
        state_of(self.preg.book.slots.get(&c.key).unwrap_or(&none), c, now, super::preg::COUNT_FROM, self.worn())
    }

    /// Called every ~50 ms: what the avatar still has to say.
    pub(super) fn carry_say(&mut self, now: i64) {
        // An answer can't come before all of it is said.
        if self.near_talks() && self.carry.gave.last().is_some_and(|g| now - g.1 < 2 * ANSWER) {
            self.carry.sent.iter_mut().for_each(|s| s.at = now);
        }
        if !self.near_quiet(QUIET, now) {
            return;
        }
        if let Some(ml) = self.carry.replies.pop_front() {
            return self.near_say(Signal::Got(ml));
        }
        if let Some(o) = self.carry.offer.as_mut().filter(|o| o.said == 0 || now - o.at >= SAY_AGAIN) {
            if let Some(code) = o.code.filter(|_| o.said < SAY) {
                (o.at, o.said) = (now, o.said + 1);
                return self.near_say(Signal::Carry(code));
            }
        }
        self.carry.sent.retain(|s| s.times < AGAIN || now - s.at < ANSWER);
        if let Some(s) = self.carry.sent.iter_mut().find(|s| now - s.at >= ANSWER) {
            (s.at, s.times) = (now, s.times + 1);
            let ml = s.ml;
            self.near_say(Signal::FinishAgain(ml));
        }
    }

    /// The avatar the wearer finished in said a number.
    pub(super) fn carry_code_heard(&mut self, out: &mut Vec<Action>, code: u16, now: i64) {
        let c = &mut self.carry;
        c.codes.retain(|h| (0..SAY_AGAIN / 2).contains(&(now - h.1)));
        c.gave.retain(|g| (0..GAVE).contains(&(now - g.1)));
        let mls: Vec<u16> = c.gave.iter().map(|g| g.0).collect();
        if code == 0 || mls.is_empty() || c.codes.iter().any(|h| h.0 == code) || !self.connected || !self.carries() {
            return;
        }
        self.carry.codes.push((code, now));
        let who = self.integ.settings.nearby.carry_who;
        self.server(out, BridgeMsg::CarryHeard { code, who, mls });
    }

    pub(super) fn carry_code(&mut self, token: u32, code: u16) {
        if let Some(o) = self.carry.offer.as_mut().filter(|o| o.token == token) {
            o.code = Some(code);
        }
    }

    /// The other one's bridge has the number.
    pub(super) fn carry_taken(&mut self, out: &mut Vec<Action>, token: u32, id: i64, name: &str) {
        let Some(o) = self.carry.offer.take_if(|o| o.token == token) else { return };
        let name = crate::vore::clean_name(name);
        // Their avatar may not have said who they are.
        if self.plan().people && !name.is_empty() {
            if let Some(w) = self.preg.book.slots.get_mut(&o.carry.key).and_then(|s| s.wait.as_mut()).filter(|w| w.since == o.carry.since) {
                for at in &o.carry.tries {
                    if let Some(t) = w.tries.get_mut(*at).filter(|t| t.len() != 1) {
                        *t = vec![name.clone()];
                    }
                }
            }
        }
        let all = &mut self.preg.book.carries;
        if let Some(c) = all.iter_mut().find(|c| c.id == id) {
            c.tries.extend(o.carry.tries);
        } else if all.len() < MOST {
            all.push(Carry { id, name, ..o.carry });
        }
        self.carry_changed(out);
    }

    /// Nothing more comes of this one.
    pub(super) fn carry_end(&mut self, out: &mut Vec<Action>, id: i64) {
        let book = &mut self.preg.book;
        book.carries.retain(|c| c.id != id);
        book.let_go.retain(|l| *l != id);
        // The wearer doesn't see it any more. Whoever carries keeps theirs.
        book.others.retain(|o| o.shared != Some(id) || !o.live);
        self.carry_changed(out);
    }

    /// How it goes with someone the wearer finished in.
    pub(super) fn carry_goes(&mut self, out: &mut Vec<Action>, id: i64, name: &str, new: bool, state: Carried) {
        if !self.carries() {
            return;
        }
        let now = self.preg.now;
        let state = state.tidy(now);
        if state.stage == CarryStage::Ended {
            self.server(out, BridgeMsg::CarrySeen { id });
            return self.carry_end(out, id);
        }
        let mine = self.carry.mine.take_if(|m| new && now - m.1 <= GAVE).map(|m| m.0);
        let own = self.body().and_then(|b| b.species);
        let book = &mut self.preg.book;
        if book.let_go.contains(&id) {
            return self.server(out, BridgeMsg::CarrySeen { id });
        }
        let free = |o: &crate::pregnancy::Other| Some(o.at) == mine && o.shared.is_none() && !o.known;
        if book.others.iter().any(|o| o.shared == Some(id)) {
            // The wearer's own guess about the same one.
            book.others.retain(|o| !free(o));
        } else if let Some(o) = book.others.iter_mut().find(|o| free(o)) {
            o.shared = Some(id);
            o.live = true;
        } else {
            if !book.other_shared(id, own, now) {
                return;
            }
            self.carry.fresh = Some((now, None)).filter(|_| new);
        }
        let Some(o) = self.preg.book.others.iter_mut().find(|o| o.shared == Some(id)) else { return };
        let told = if o.live { o.follow(&state, &crate::vore::clean_name(name), now) } else { None };
        if state.over() {
            // Kept here now, so the server can forget it.
            o.live = false;
            self.server(out, BridgeMsg::CarrySeen { id });
        }
        self.announce(out, told.into_iter().collect());
        self.carry_changed(out);
    }

    fn carry_changed(&mut self, out: &mut Vec<Action>) {
        self.preg.dirty = true;
        self.preg_save(out);
        self.push_apps(out);
    }

    /// The wearer finished in someone, and it is counted. True when that is what was shared just now.
    pub(super) fn carry_counted(&mut self, now: i64) -> bool {
        let Some((at, used)) = &mut self.carry.fresh else { return false };
        if now - *at > GAVE || used.is_some_and(|t| now - t > ONE_GO) {
            self.carry.fresh = None;
            return false;
        }
        used.get_or_insert(now);
        true
    }

    /// It was counted for this one.
    pub(super) fn carry_mine(&mut self, id: i64, now: i64) {
        self.carry.mine = Some((id, now));
    }

    /// The wearer deletes this one: its end is no news for them.
    pub(super) fn carry_drop(&mut self, out: &mut Vec<Action>, other: i64) {
        let Some(id) = self.preg.book.others.iter().find(|o| o.at == other && o.live).and_then(|o| o.shared) else { return };
        self.preg.book.let_go.push(id);
        let extra = self.preg.book.let_go.len().saturating_sub(MOST);
        self.preg.book.let_go.drain(..extra);
        self.server(out, BridgeMsg::CarrySeen { id });
    }

    /// A new connection, or none.
    pub(super) fn carry_unsent(&mut self) {
        (self.carry.told, self.carry.offer) = (None, None);
    }

    /// About twice a second.
    pub(super) fn carry_tick(&mut self, out: &mut Vec<Action>, now: i64) {
        let on = self.carries();
        if !on {
            (self.carry.burst, self.carry.offer) = (None, None);
            let book = &mut self.preg.book;
            if !book.carries.is_empty() || book.others.iter().any(|o| o.live) {
                book.carries.clear();
                book.others.retain(|o| !o.live);
                self.carry_changed(out);
            }
        }
        let first = self.connected && self.carry.told != Some(on);
        if first {
            self.carry.told = Some(on);
            let ids = self.preg.book.others.iter().filter(|o| o.live).filter_map(|o| o.shared).collect();
            self.server(out, if on { BridgeMsg::CarryHello { ids } } else { BridgeMsg::CarryOff });
        }
        if !on {
            return;
        }
        self.carry_offer(out, now);
        if self.carry.offer.as_ref().is_some_and(|o| (o.said >= SAY && now - o.at > 2 * SAY_AGAIN) || (o.code.is_none() && now - o.at > 60_000)) {
            self.carry.offer = None;
        }
        let mut changed = false;
        for i in 0..self.preg.book.carries.len() {
            let c = &self.preg.book.carries[i];
            let (id, state) = (c.id, self.carry_state(c, now));
            let new = state != c.state;
            if new {
                self.preg.book.carries[i].state = state.clone();
                changed = true;
            }
            if self.connected && (new || first) {
                self.server(out, BridgeMsg::CarryState { id, state });
            }
        }
        if changed {
            self.carry_changed(out);
        }
    }
}
