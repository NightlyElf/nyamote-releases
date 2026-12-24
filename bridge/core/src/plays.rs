//! Viewers joining in with a pregnancy: pats, guesses and votes on names. Guesses and votes are kept on
//! this PC until the birth, then the wearer hears who was right and they are gone. Pure logic.

use std::collections::BTreeMap;

use nyamote_protocol::bridge::{Play, PlayAct, BIRTH_DAYS, MAX_NAMES, NAME_CHARS};
use serde::{Deserialize, Serialize};

/// How many people can guess or vote in one pregnancy.
const MOST: usize = 500;
/// Guesses on how many close when everyone can see it, those on the day a month before.
const COUNT_UNTIL: f64 = 12.0;
const DAY_UNTIL: f64 = 36.0;
/// One pat at a time.
const PAT_GAP: i64 = 3000;

/// What the wearer lets viewers do. All off until they turn it on.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Join {
    pub pat: bool,
    pub guess: bool,
    pub vote: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Guess {
    pub name: String,
    pub count: Option<u8>,
    pub day: Option<u16>,
}

/// What came in for one pregnancy.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Plays {
    /// The wearer's ideas for names.
    pub names: Vec<String>,
    /// By person, as the server made them up.
    pub guesses: BTreeMap<String, Guess>,
    pub votes: BTreeMap<String, String>,
}

/// Who was right.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Right {
    pub count: Vec<String>,
    pub day: Vec<String>,
    /// The day of the closest guess.
    pub closest: u16,
}

impl Plays {
    /// New ideas for names. Votes for one that is gone are gone too.
    pub fn set_names(&mut self, names: &[String]) {
        let mut list: Vec<String> = Vec::new();
        for n in names {
            let n: String = n.chars().filter(|c| !c.is_control()).collect::<String>().trim().chars().take(NAME_CHARS).collect();
            if !n.is_empty() && !list.iter().any(|x| x.to_lowercase() == n.to_lowercase()) {
                list.push(n);
            }
        }
        list.truncate(MAX_NAMES);
        self.votes.retain(|_, v| list.contains(v));
        self.names = list;
    }

    pub fn tally(&self) -> Vec<u16> {
        self.names.iter().map(|n| self.votes.values().filter(|v| *v == n).count().min(usize::from(u16::MAX)) as u16).collect()
    }

    /// The names, the most wanted first.
    pub fn wanted(&self) -> Vec<String> {
        let mut list: Vec<_> = self.names.iter().zip(self.tally()).collect();
        list.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        list.into_iter().map(|(n, _)| n.clone()).collect()
    }

    /// What is open in this week. `None`: nothing.
    pub fn open(&self, join: &Join, week: f64, labor: bool) -> Option<Play> {
        let vote = join.vote && !self.names.is_empty();
        let p = Play {
            pat: join.pat && !labor,
            count: join.guess && week < COUNT_UNTIL,
            day: join.guess && week < DAY_UNTIL,
            names: if vote { self.names.clone() } else { Vec::new() },
            votes: if vote { self.tally() } else { Vec::new() },
            guesses: if join.guess { self.guesses.len() as u16 } else { 0 },
        };
        (p != Play::default()).then_some(p)
    }

    /// A guess or a vote, in place of an earlier one of the same person. `false`: it doesn't count.
    pub fn take(&mut self, who: &str, name: &str, act: &PlayAct) -> bool {
        let who: String = who.chars().take(64).collect();
        let name: String = name.chars().filter(|c| !c.is_control()).take(32).collect();
        match act {
            PlayAct::Pat => false,
            PlayAct::Vote { name } => {
                let ok = self.names.contains(name) && (self.votes.contains_key(&who) || self.votes.len() < MOST);
                if ok {
                    self.votes.insert(who, name.clone());
                }
                ok
            }
            PlayAct::Count { .. } | PlayAct::Day { .. } if !self.guesses.contains_key(&who) && self.guesses.len() >= MOST => false,
            PlayAct::Count { n } if (1..=8).contains(n) => {
                let g = self.guesses.entry(who).or_default();
                (g.name, g.count) = (name, Some(*n));
                true
            }
            PlayAct::Day { day } if BIRTH_DAYS.contains(day) => {
                let g = self.guesses.entry(who).or_default();
                (g.name, g.day) = (name, Some(*day));
                true
            }
            _ => false,
        }
    }

    /// Who was right about how many, and who came closest to the day.
    pub fn right(&self, babies: u8, week: f64) -> Option<Right> {
        let born = (week * 7.0).floor() as i32;
        let off = |g: &Guess| g.day.map(|d| (i32::from(d) - born).abs());
        let best = self.guesses.values().filter_map(off).min();
        let names = |f: &dyn Fn(&Guess) -> bool| self.guesses.values().filter(|g| f(g)).map(|g| g.name.clone()).collect::<Vec<_>>();
        let r = Right {
            count: names(&|g| g.count == Some(babies)),
            day: best.map(|b| names(&|g| off(g) == Some(b))).unwrap_or_default(),
            closest: self.guesses.values().find(|g| best.is_some() && off(g) == best).and_then(|g| g.day).unwrap_or(0),
        };
        (r != Right::default()).then_some(r)
    }
}

/// Whether a pat may move the belly now, after the last one at `last`.
pub fn pat_ready(last: i64, now: i64) -> bool {
    now - last >= PAT_GAP
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(l: &[&str]) -> Vec<String> {
        l.iter().map(|n| (*n).to_owned()).collect()
    }

    #[test]
    fn everyone_has_one_guess_and_one_vote() {
        let mut p = Plays::default();
        p.set_names(&names(&[" Momo ", "momo", "", "Kiki\n", "A very long name that goes on and on", "a", "b", "c", "d"]));
        assert_eq!(p.names, ["Momo", "Kiki", "A very long name that go", "a", "b", "c"]);
        let vote = |p: &mut Plays, who: &str, n: &str| p.take(who, who, &PlayAct::Vote { name: n.into() });
        assert!(vote(&mut p, "x", "Momo") && vote(&mut p, "x", "Kiki") && vote(&mut p, "y", "Kiki") && vote(&mut p, "z", "Momo"));
        assert!(!vote(&mut p, "x", "Rude"), "only the wearer's own names");
        assert_eq!(p.tally(), [1, 2, 0, 0, 0, 0]);
        assert_eq!(p.wanted()[..2], ["Kiki", "Momo"]);
        p.set_names(&names(&["Momo"]));
        assert_eq!(p.tally(), [1]);

        assert!(p.take("x", "Sam", &PlayAct::Count { n: 2 }) && p.take("x", "Sam", &PlayAct::Count { n: 3 }));
        assert!(!p.take("x", "Sam", &PlayAct::Count { n: 9 }) && !p.take("x", "Sam", &PlayAct::Day { day: 20 }));
        assert_eq!(p.guesses["x"], Guess { name: "Sam".into(), count: Some(3), day: None });
        for i in 0..MOST + 20 {
            p.take(&format!("bot{i}"), "", &PlayAct::Count { n: 1 });
        }
        assert_eq!(p.guesses.len(), MOST);
        assert!(p.take("x", "Sam", &PlayAct::Count { n: 1 }), "changing a guess always works");
    }

    #[test]
    fn it_closes_before_it_is_known() {
        let mut p = Plays::default();
        let all = Join { pat: true, guess: true, vote: true };
        assert_eq!(p.open(&Join::default(), 5.0, false), None);
        let o = p.open(&all, 5.0, false).unwrap();
        assert!(o.pat && o.count && o.day && o.names.is_empty());
        p.set_names(&names(&["Momo"]));
        let o = p.open(&all, 12.0, false).unwrap();
        assert!(o.day && !o.count && o.votes == [0]);
        let o = p.open(&all, 40.0, true).unwrap();
        assert!(!o.pat && !o.day && !o.names.is_empty());
    }

    #[test]
    fn the_right_ones() {
        let mut p = Plays::default();
        for (who, n, day) in [("Ann", 2, 280), ("Bo", 1, 284), ("Cy", 2, 290)] {
            p.take(who, who, &PlayAct::Count { n });
            p.take(who, who, &PlayAct::Day { day });
        }
        // Born at 40 weeks + 5 days.
        let r = p.right(2, 40.75).unwrap();
        assert_eq!((r.count, r.day, r.closest), (names(&["Ann", "Cy"]), names(&["Bo"]), 284));
        assert_eq!(Plays::default().right(1, 40.0), None);
    }
}
