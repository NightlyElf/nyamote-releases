//! A pregnancy that two wearers share: the one who carries tells the other one's bridge how it goes, through the
//! server, for as long as it lasts. Both turned it on. It never reaches a device or a panel.

use serde::{Deserialize, Serialize};

use crate::species::Species;

/// A number for the other avatar works this long, in seconds.
pub const CARRY_SECS: u64 = 120;
const HOUR: i64 = 3_600_000;
const YEARS: i64 = 3 * 365 * 24 * HOUR;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CarryStage {
    /// Nobody knows yet, and the one who carries wasn't told either.
    #[default]
    Waiting,
    Missed,
    Pregnant,
    Born,
    /// It isn't shared any more, or it ended early.
    Ended,
}

/// How it goes, all times in milliseconds. Only what the one who carries knows themself.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Carried {
    pub stage: CarryStage,
    /// When the wait is over.
    pub until: i64,
    /// How often this one finished inside.
    pub times: u8,
    pub began: i64,
    pub length: i64,
    pub paused: Option<i64>,
    /// 0: how many is still a surprise.
    pub babies: u8,
    pub eggs: bool,
    /// As in `Pregnancy/Labor`.
    pub labor: u8,
    pub born: Option<i64>,
    /// What each baby is, once their number is known.
    pub kin: Vec<Species>,
}

impl Carried {
    /// Nothing more comes.
    pub fn over(&self) -> bool {
        matches!(self.stage, CarryStage::Missed | CarryStage::Born | CarryStage::Ended)
    }

    /// Cut to what makes sense, whoever sent it.
    pub fn tidy(mut self, now: i64) -> Self {
        let near = |t: i64| t.clamp(now - YEARS, now + YEARS);
        self.until = near(self.until);
        self.began = near(self.began);
        self.paused = self.paused.map(near);
        self.born = self.born.map(near).filter(|_| self.stage == CarryStage::Born);
        if self.stage == CarryStage::Born {
            self.born.get_or_insert(now);
        }
        self.length = self.length.clamp(HOUR, 400 * 24 * HOUR);
        self.times = self.times.max(1);
        self.babies = self.babies.min(8);
        self.labor = self.labor.min(4);
        self.kin.truncate(usize::from(self.babies));
        if !matches!(self.stage, CarryStage::Pregnant | CarryStage::Born) {
            (self.babies, self.eggs, self.labor) = (0, false, 0);
            self.kin.clear();
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whatever_comes_is_cut() {
        let now = 1_790_000_000_000;
        let wild = Carried { stage: CarryStage::Born, until: i64::MIN, began: i64::MAX, length: -5, babies: 200, labor: 9, kin: vec![Species::Slime; 500], ..Carried::default() };
        let t = wild.clone().tidy(now);
        assert_eq!((t.length, t.babies, t.labor, t.kin.len(), t.born, t.times), (HOUR, 8, 4, 8, Some(now), 1));
        assert!(t.began - t.until <= 2 * YEARS);
        let w = Carried { stage: CarryStage::Waiting, ..wild }.tidy(now);
        assert_eq!((w.babies, w.kin.len(), w.born), (0, 0, None), "a wait tells nothing");
    }
}
