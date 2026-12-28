//! After the birth: the little ones with their names, what they got from whom and what they learn, and the
//! people the wearer had them with. Pure logic like [`crate::pregnancy`]. All of it stays on this PC.

use std::collections::{BTreeMap, BTreeSet};

use rand::seq::SliceRandom;
use rand::{rngs::StdRng, Rng, SeedableRng};
use serde::{Deserialize, Serialize};

use crate::diary::{Nature, NoteKind};
use crate::pregnancy::{Book, Kin, Past};
use crate::species::Species;

/// Little ones kept at most.
const MAX_KIDS: usize = 400;
/// People the wearer said something about, kept at most.
const MAX_PERSONS: usize = 200;

/// Which parent something comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    /// The wearer.
    Own,
    Other,
}

/// One of the wearer's children. What it is like is picked once, when it is born, and stays.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Kid {
    /// No two have the same.
    pub id: i64,
    pub born: i64,
    /// The birth it came from: [`Past::born`], or [`crate::pregnancy::Other::at`].
    pub from: i64,
    /// The wearer carried it.
    pub mine: bool,
    #[serde(default)]
    pub egg: bool,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub species: Species,
    /// The other parent, once the wearer said who it is.
    #[serde(default)]
    pub parent: Option<String>,
    pub nature: Nature,
    pub eyes: String,
    /// Little habits, and who they come from.
    #[serde(default)]
    pub habits: Vec<(String, Side)>,
    /// Which of its species' two pictures.
    #[serde(default)]
    pub look: u8,
    /// The pregnancy's length: they grow up at the same speed.
    pub pace: i64,
    #[serde(default)]
    pub cuddles: u32,
}

/// Something that happens at `at`, or did.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Step {
    pub name: &'static str,
    pub at: i64,
}

/// What the wearer said about someone.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Person {
    pub species: Option<Species>,
    pub fav: bool,
}

/// Someone the wearer had, or is having, children with.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct PersonView {
    pub name: String,
    pub species: Option<Species>,
    pub fav: bool,
    /// Births of theirs that the wearer carried, and how many babies that was.
    pub carried: usize,
    pub carried_babies: u32,
    /// The other way round.
    pub gave: usize,
    pub gave_babies: u32,
    pub first: i64,
    pub last: i64,
    /// The wearer carries theirs now; how many of the wearer's they carry now.
    pub now: bool,
    pub now_theirs: usize,
    /// What happened, the newest first.
    pub history: Vec<Shared>,
}

/// One pregnancy with someone.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Shared {
    pub at: i64,
    /// The wearer carried it.
    pub mine: bool,
    /// Born, or laid.
    pub born: bool,
    /// 0 before the birth.
    pub babies: u8,
    pub eggs: bool,
}

const EYES: &[&str] = &["Brown", "Hazel", "Amber", "Green", "Blue", "Grey", "Violet", "Gold", "One blue, one green"];

/// Habits of each species. Nothing in them shows on a picture of a sleeping baby.
fn habits(s: Species) -> &'static [&'static str] {
    match s {
        Species::Humanoid => &["Hums along to every song", "Holds on to one finger", "Talks in their sleep", "Laughs at sneezes"],
        Species::Canine => &["Howls at sirens", "Turns around three times before a nap", "Brings you things", "Wags when you come home"],
        Species::Feline => &["Purrs when held", "Naps in every box", "Pushes cups off tables", "Always lands on their feet"],
        Species::Equine => &["Stood up within the hour", "Stamps when dinner is late", "Runs everywhere", "Snorts when they laugh"],
        Species::Bovine => &["Never says no to a snack", "Loves fresh grass", "Stubborn, in a sweet way", "Hums before falling asleep"],
        Species::Rabbit => &["Hops when happy", "Digs in every blanket", "Hears you from two rooms away", "Thumps when cross"],
        Species::Reptile => &["Finds every sunny spot", "Tastes everything first", "Sits perfectly still, then doesn't", "Loves warm stones"],
        Species::Dragon => &["Hoards shiny things", "Sneezes little sparks", "Sleeps on a pile of coins", "Counts their treasure"],
        Species::Avian => &["Sings at sunrise", "Collects ribbons", "Flaps before they can fly", "Repeats your words"],
        Species::Aquatic => &["Splashes in every puddle", "Blows bubbles when happy", "Never wants to leave the bath", "Knows when it will rain"],
        Species::Insectoid => &["Climbs the curtains", "Stacks everything neatly", "Buzzes when excited", "Follows sweet smells"],
        Species::Robot => &["Beeps when hungry", "Sorts toys by size", "Needs an update before breakfast", "Counts sheep, out loud, exactly"],
        Species::Alien => &["Stares at the stars", "Glows a little in the dark", "Knows what you are thinking", "Floats the spoon"],
        Species::Demon => &["Giggles at midnight", "Warms the whole bed", "Makes tiny deals for sweets", "Makes candles flicker"],
        Species::Slime => &["Jiggles when they laugh", "Fits in any cup", "Hugs with everything they have", "Keeps things inside for later"],
    }
}

/// How old they are, in lengths of the pregnancy.
const STAGES: &[(f64, &str)] = &[(0.0, "Newborn"), (0.1, "Baby"), (0.6, "Toddler"), (1.6, "Child"), (4.0, "Teen"), (7.0, "Grown up")];
const FIRSTS: &[(f64, &str)] = &[
    (0.05, "First smile"),
    (0.12, "First laugh"),
    (0.22, "Slept all night"),
    (0.32, "Sat up"),
    (0.45, "First crawl"),
    (0.6, "First word"),
    (0.75, "First steps"),
    (1.0, "Eats with a spoon"),
    (1.4, "First drawing"),
    (1.9, "Tied their own shoes"),
    (2.6, "First best friend"),
    (3.4, "Read you a story"),
    (4.6, "Cooked you dinner"),
    (5.8, "Moved into the bigger room"),
    (7.0, "All grown up"),
];

impl Kid {
    #[allow(clippy::too_many_arguments)]
    fn new(id: i64, born: i64, from: i64, i: u8, kin: Kin, worn: Species, nature: Option<Nature>, pace: i64) -> Self {
        // The same birth always gives the same children.
        let mut r = StdRng::seed_from_u64((from as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ u64::from(i));
        let own = kin.own.unwrap_or(worn);
        let species = kin.of(i + 1, worn).pop().unwrap_or(own);
        let mut list: Vec<(String, Side)> = Vec::new();
        for side in [Side::Own, Side::Other] {
            let of = if side == Side::Own { own } else { kin.other.unwrap_or(own) };
            let new: Vec<_> = habits(of).iter().filter(|h| !list.iter().any(|(x, _)| x == *h)).collect();
            if let Some(h) = new.choose(&mut r) {
                list.push(((**h).to_owned(), side));
            }
        }
        Self {
            id,
            born,
            from,
            mine: true,
            egg: false,
            name: None,
            species,
            parent: None,
            nature: nature.unwrap_or_else(|| *Nature::ALL.choose(&mut r).unwrap_or(&Nature::Gentle)),
            eyes: (*EYES.choose(&mut r).unwrap_or(&"Brown")).to_owned(),
            habits: list,
            look: 0,
            pace: pace.max(1),
            cuddles: 0,
        }
    }

    fn at(&self, lengths: f64) -> i64 {
        self.born.saturating_add((self.pace as f64 * lengths) as i64)
    }

    /// When each age begins.
    pub fn stages(&self) -> Vec<Step> {
        STAGES.iter().map(|(t, name)| Step { name, at: self.at(*t) }).collect()
    }

    /// What they learn, and when. Each a bit earlier or later than the others, in the same order.
    pub fn firsts(&self) -> Vec<Step> {
        let mut r = StdRng::seed_from_u64(self.id as u64);
        FIRSTS.iter().map(|(t, name)| Step { name, at: self.at(t * r.gen_range(0.92..1.08)) }).collect()
    }
}

impl Book {
    fn free_id(&self, mut id: i64) -> i64 {
        while self.kids.iter().any(|k| k.id == id) {
            id += 1;
        }
        id
    }

    /// Room for one more: the oldest nobody named or held goes first. `false`: there is none.
    fn room(&mut self) -> bool {
        if self.kids.len() < MAX_KIDS {
            return true;
        }
        match self.kids.iter().position(|k| k.name.is_none() && k.cuddles == 0) {
            Some(i) => {
                self.kids.remove(i);
                true
            }
            None => false,
        }
    }

    /// A child for every birth that has none yet, once: also for those from before there was a nursery. Eggs
    /// become children when they hatch. Then who the other parents are, as the wearer has it now.
    /// `true` when something changed.
    pub fn raise(&mut self, worn: Species) -> bool {
        let mut new: Vec<Kid> = Vec::new();
        for s in self.slots.values_mut() {
            let warm: BTreeSet<i64> = s.clutches.iter().map(|c| c.laid).collect();
            for p in s.past.iter_mut().filter(|p| !p.raised && !warm.contains(&p.born)) {
                p.raised = true;
                new.extend(p.children(worn));
            }
        }
        for o in self.others.iter_mut().filter(|o| !o.raised) {
            let Some(born) = o.born else { continue };
            o.raised = true;
            let other = o.name.as_ref().filter(|_| !o.guessed).and_then(|n| self.persons.get(n)?.species);
            let kin = Kin::both(o.own, other, o.at as u8);
            new.extend((0..o.babies).map(|i| {
                let k = Kid::new(0, born, o.at, i, kin, worn, None, o.length);
                // Their bridge says what each one is.
                Kid { mine: false, species: o.kin.get(usize::from(i)).copied().unwrap_or(k.species), ..k }
            }));
        }
        let mut changed = !new.is_empty();
        let mut seen: BTreeMap<(i64, Species), u8> = BTreeMap::new();
        for mut k in new {
            if !self.room() {
                break;
            }
            // Siblings of one species don't look the same.
            let n = seen.entry((k.from, k.species)).or_default();
            k.look = *n % 2;
            *n = n.wrapping_add(1);
            k.id = self.free_id(k.born);
            self.kids.push(k);
        }
        for k in &mut self.kids {
            let parent = if k.mine {
                self.slots.values().flat_map(|s| &s.past).find(|p| p.born == k.from).map(|p| p.partner.clone().filter(|_| !p.guessed))
            } else {
                self.others.iter().find(|o| o.at == k.from).map(|o| o.name.clone().filter(|_| !o.guessed))
            };
            // An old birth can be gone from the journal; its children stay as they are.
            if let Some(parent) = parent.filter(|p| *p != k.parent) {
                k.parent = parent;
                changed = true;
            }
        }
        changed
    }

    /// The birth is deleted: its children stay, without the name.
    pub fn orphan(&mut self, from: i64, mine: bool) {
        self.kids.iter_mut().filter(|k| k.from == from && k.mine == mine).for_each(|k| k.parent = None);
    }

    /// What the wearer says someone is, for the next time.
    pub fn person_species(&mut self, name: &str, species: Option<Species>) {
        if let Some(p) = self.person(name) {
            p.species = species;
        }
    }

    pub fn person(&mut self, name: &str) -> Option<&mut Person> {
        if !self.persons.contains_key(name) && self.persons.len() >= MAX_PERSONS {
            return None;
        }
        Some(self.persons.entry(name.to_owned()).or_default())
    }

    /// Someone's name in every place it is kept: another one, or gone.
    pub fn rename(&mut self, from: &str, to: Option<&str>) {
        let one = |n: &mut Option<String>| {
            if n.as_deref() == Some(from) {
                *n = to.map(str::to_owned);
            }
        };
        let list = |l: &mut Vec<String>| {
            l.retain_mut(|n| {
                if n == from {
                    match to {
                        Some(to) => to.clone_into(n),
                        None => return false,
                    }
                }
                true
            });
            l.sort_by_key(|n| n.to_lowercase());
            l.dedup();
        };
        for s in self.slots.values_mut() {
            if let Some(p) = &mut s.now {
                one(&mut p.partner);
                p.guessed &= p.partner.is_some();
                list(&mut p.people);
            }
            if let Some(w) = &mut s.wait {
                w.tries.iter_mut().for_each(list);
            }
            for p in &mut s.past {
                one(&mut p.partner);
                p.guessed &= p.partner.is_some();
                list(&mut p.people);
            }
        }
        for o in &mut self.others {
            one(&mut o.name);
            o.guessed &= o.name.is_some();
            list(&mut o.people);
        }
        self.kids.iter_mut().for_each(|k| one(&mut k.parent));
        if let (Some(old), Some(to)) = (self.persons.remove(from), to) {
            let new = self.persons.entry(to.to_owned()).or_default();
            new.fav |= old.fav;
            new.species = new.species.or(old.species);
        }
    }

    /// Everyone the wearer confirmed as a parent, favorites first, then the latest. A guess is not one.
    pub fn people(&self) -> Vec<PersonView> {
        let mut all: BTreeMap<String, PersonView> = BTreeMap::new();
        let mut add = |name: &Option<String>, guessed: bool, at: i64, f: &dyn Fn(&mut PersonView)| {
            let Some(name) = name.as_deref().filter(|_| !guessed) else { return };
            let v = all.entry(name.to_owned()).or_insert_with(|| PersonView { name: name.to_owned(), first: at, last: at, ..PersonView::default() });
            (v.first, v.last) = (v.first.min(at), v.last.max(at));
            f(v);
        };
        for s in self.slots.values() {
            if let Some(p) = &s.now {
                add(&p.partner, p.guessed, p.began, &|v| {
                    v.now = true;
                    v.history.push(Shared { at: p.began, mine: true, born: false, babies: 0, eggs: p.eggs });
                });
            }
            for p in &s.past {
                add(&p.partner, p.guessed, p.began, &|v| {
                    v.carried += 1;
                    v.carried_babies += u32::from(p.babies);
                    v.history.push(Shared { at: p.born, mine: true, born: true, babies: p.babies, eggs: p.eggs });
                });
            }
        }
        for o in self.others.iter().filter(|o| o.pregnant() || o.born.is_some()) {
            add(&o.name, o.guessed, o.at, &|v| {
                let babies = if o.born.is_some() { o.babies } else { 0 };
                v.history.push(Shared { at: o.born.unwrap_or(o.at), mine: false, born: o.born.is_some(), babies, eggs: false });
                if o.born.is_some() {
                    v.gave += 1;
                    v.gave_babies += u32::from(o.babies);
                } else {
                    v.now_theirs += 1;
                }
            });
        }
        // The birth may be long gone from the journal.
        for k in self.kids.iter().filter(|k| k.parent.is_some()) {
            add(&k.parent, false, k.born, &|_| {});
        }
        let mut list: Vec<PersonView> = all.into_values().collect();
        for v in &mut list {
            if let Some(p) = self.persons.get(&v.name) {
                (v.species, v.fav) = (p.species, p.fav);
            }
            v.history.sort_by_key(|h| std::cmp::Reverse(h.at));
        }
        list.sort_by_key(|v| (!v.fav, std::cmp::Reverse(v.last)));
        list
    }
}

impl Past {
    fn children(&self, worn: Species) -> Vec<Kid> {
        // Eggs count from when they hatched.
        let hatched = self.diary.notes.iter().find(|n| self.eggs && n.kind == NoteKind::Event && n.text == "Hatched!").map(|n| n.at);
        // How long all 40 weeks would have been.
        let pace = ((self.born - self.began) as f64 / f64::from(self.week10.max(10)) * 400.0) as i64;
        (0..self.babies)
            .map(|i| Kid { egg: self.eggs, ..Kid::new(0, hatched.unwrap_or(self.born), self.born, i, self.kin, worn, self.diary.natures.get(usize::from(i)).copied(), pace.clamp(crate::pregnancy::LENGTH_MS.0, crate::pregnancy::LENGTH_MS.1)) })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pregnancy::{Clutch, Other, Pregnancy, Slot, Wait};

    const DAY: i64 = 86_400_000;

    fn past(born: i64, babies: u8, eggs: bool, partner: Option<&str>) -> Past {
        let j = serde_json::json!({ "began": born - 40 * DAY, "born": born, "babies": babies, "week10": 400, "eggs": eggs, "partner": partner });
        serde_json::from_value(j).unwrap()
    }

    fn other(at: i64, babies: u8, born: Option<i64>, name: Option<&str>) -> Other {
        let j = serde_json::json!({ "at": at, "until": at, "length": 40 * DAY, "babies": babies, "times": 1, "known": true, "born": born, "name": name });
        serde_json::from_value(j).unwrap()
    }

    fn book(past: Vec<Past>, others: Vec<Other>) -> Book {
        Book { slots: [(String::new(), Slot { past, ..Slot::default() })].into(), others, ..Book::default() }
    }

    #[test]
    fn every_birth_gives_its_children_once() {
        let mut b = book(vec![past(100 * DAY, 3, false, Some("Ann"))], vec![other(90 * DAY, 2, Some(130 * DAY), None), other(120 * DAY, 1, None, None)]);
        assert!(b.raise(Species::Canine));
        assert_eq!(b.kids.iter().filter(|k| k.mine).count(), 3);
        assert_eq!(b.kids.len(), 5, "the one still on the way comes later");
        assert!(b.kids.iter().all(|k| k.species == Species::Canine && k.habits.len() == 2));
        assert_eq!(b.kids.iter().map(|k| k.id).collect::<BTreeSet<_>>().len(), 5);
        assert_eq!(b.kids[0].parent.as_deref(), Some("Ann"));
        assert_eq!([b.kids[0].look, b.kids[1].look, b.kids[2].look], [0, 1, 0]);
        assert!(!b.raise(Species::Canine));
        // One that is let go does not come back.
        b.kids.remove(0);
        assert!(!b.raise(Species::Canine));
        assert_eq!(b.kids.len(), 4);
        // And it survives being saved.
        let again: Book = serde_json::from_str(&serde_json::to_string(&b).unwrap()).unwrap();
        assert_eq!(again, b);
    }

    #[test]
    fn eggs_hatch_first() {
        let mut b = book(vec![past(100 * DAY, 2, true, None)], Vec::new());
        let s = b.slots.get_mut("").unwrap();
        s.clutches.push(Clutch { eggs: 2, laid: 100 * DAY, hatch: 103 * DAY, kin: Kin::default() });
        assert!(!b.raise(Species::Dragon) && b.kids.is_empty());
        b.slots.get_mut("").unwrap().hatch(103 * DAY, false);
        assert!(b.raise(Species::Dragon));
        assert!(b.kids.iter().all(|k| k.egg && k.born == 103 * DAY && k.from == 100 * DAY));
    }

    #[test]
    fn they_take_after_both() {
        let mut p = past(100 * DAY, 8, false, None);
        p.kin = Kin::both(Some(Species::Feline), Some(Species::Dragon), 0b0101_0101);
        let mut b = book(vec![p], Vec::new());
        b.raise(Species::Humanoid);
        let n = |s| b.kids.iter().filter(|k| k.species == s).count();
        assert_eq!((n(Species::Dragon), n(Species::Feline)), (4, 4));
        for k in &b.kids {
            assert!(habits(Species::Feline).contains(&k.habits[0].0.as_str()) && k.habits[0].1 == Side::Own);
            assert!(habits(Species::Dragon).contains(&k.habits[1].0.as_str()) && k.habits[1].1 == Side::Other);
        }
    }

    #[test]
    fn the_parent_follows_the_wearers_pick() {
        let mut b = book(vec![past(100 * DAY, 1, false, Some("Ann"))], Vec::new());
        b.slots.get_mut("").unwrap().past[0].guessed = true;
        b.raise(Species::Humanoid);
        assert_eq!(b.kids[0].parent, None, "a guess is not a parent");
        assert!(b.people().is_empty());
        b.slots.get_mut("").unwrap().past[0].guessed = false;
        assert!(b.raise(Species::Humanoid));
        assert_eq!(b.kids[0].parent.as_deref(), Some("Ann"));
        // Gone from the journal because it is full: the child keeps it. Deleted by the wearer: it doesn't.
        b.slots.get_mut("").unwrap().past.clear();
        assert!(!b.raise(Species::Humanoid));
        assert_eq!(b.people().len(), 1);
        b.orphan(100 * DAY, true);
        assert!(b.people().is_empty() && b.kids.len() == 1);
    }

    #[test]
    fn growing_up_takes_as_long_as_the_pregnancy() {
        let mut b = book(vec![past(100 * DAY, 1, false, None)], Vec::new());
        b.raise(Species::Humanoid);
        let k = &b.kids[0];
        assert_eq!(k.pace, 40 * DAY);
        assert_eq!(k.stages()[0].at, k.born);
        assert_eq!(k.stages()[1].at, k.born + 4 * DAY);
        let f = k.firsts();
        assert!(f.windows(2).all(|w| w[0].at < w[1].at), "{f:?}");
        assert_eq!(f, k.firsts());
    }

    #[test]
    fn a_name_can_be_changed_or_forgotten_everywhere() {
        let mut b = book(vec![past(100 * DAY, 2, false, Some("Ann")), past(50 * DAY, 1, false, Some("Bo"))], vec![other(90 * DAY, 2, Some(130 * DAY), Some("Ann")), other(140 * DAY, 1, None, Some("Ann"))]);
        let s = b.slots.get_mut("").unwrap();
        s.wait = Some(Wait { since: 0, until: 1, babies: 0, times: 1, ml: 0.0, tries: vec![vec!["Ann".into(), "Cy".into()]], hit: None, kinds: BTreeMap::new() });
        let p: Pregnancy = serde_json::from_value(serde_json::json!({ "began": 150 * DAY, "length": DAY, "babies": 1, "people": ["Ann", "Annie"] })).unwrap();
        s.now = Some(p);
        b.person("Ann").unwrap().fav = true;
        b.raise(Species::Humanoid);
        let ann = &b.people()[0];
        assert_eq!((ann.name.as_str(), ann.carried, ann.carried_babies, ann.gave, ann.gave_babies, ann.now_theirs, ann.fav), ("Ann", 1, 2, 1, 2, 1, true));
        assert_eq!((ann.first, ann.last), (60 * DAY, 140 * DAY));
        assert_eq!(ann.history.iter().map(|h| (h.at / DAY, h.mine, h.babies)).collect::<Vec<_>>(), [(140, false, 0), (130, false, 2), (100, true, 2)]);

        b.rename("Ann", Some("Annie"));
        assert_eq!(b.people().iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Annie", "Bo"]);
        assert_eq!(b.slots[""].now.as_ref().unwrap().people, ["Annie"]);
        assert!(b.people()[0].fav);
        b.rename("Annie", None);
        assert!(!serde_json::to_string(&b).unwrap().contains("Ann"));
        assert_eq!(b.kids.len(), 5, "the children stay");
    }

    #[test]
    fn the_nursery_has_an_end() {
        let mut b = book((0..60).map(|i| past((100 + i) * DAY, 8, false, None)).collect(), Vec::new());
        b.raise(Species::Humanoid);
        assert_eq!(b.kids.len(), MAX_KIDS);
        b.kids.iter_mut().for_each(|k| k.cuddles = 1);
        b.slots.get_mut("").unwrap().past.push(past(500 * DAY, 1, false, None));
        b.raise(Species::Humanoid);
        assert!(b.kids.iter().all(|k| k.cuddles == 1), "one that is loved never makes room");
    }
}
