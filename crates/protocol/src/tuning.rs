//! The numbers behind amounts and pregnancies. They are built in, and the server may send others, so they can be
//! balanced for everyone without a new bridge.
//!
//! Nothing in here may drive a device: no strength, level or time of a toy, shocker, vest or lock.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::species::Species;

/// One species, next to a humanoid of the same height.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Kind {
    /// How many times as much they come.
    pub much: f64,
    /// They leave eggs too, unless the wearer says otherwise.
    pub eggs: bool,
    /// Fantasy amounts. Without it, as much as in real life, times `much`.
    #[serde(default = "yes")]
    pub fantasy: bool,
}

fn yes() -> bool {
    true
}

/// What a real amount is next to a fantasy one: 4 ml instead of 125.
pub const REAL: f64 = 0.032;

impl Kind {
    fn usual(s: Species) -> Self {
        Self { much: s.factor(), eggs: s.eggs(), fantasy: true }
    }

    /// How many times the amount of [`Tuning::ml`] they come.
    pub fn times(&self) -> f64 {
        if self.fantasy { self.much } else { self.much * REAL }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tuning {
    /// How much a humanoid with an eye height of 1.6 m comes each time, in ml.
    pub ml: f64,
    /// Species that are not in here keep their built-in numbers.
    pub species: BTreeMap<Species, Kind>,
    /// Eggs left each time: the fewest and the most.
    pub eggs: [u32; 2],
    /// How many times as much with the slider for the balls all the way up.
    pub balls: f64,
    /// The share that is left after a finish, and the least it goes down to.
    pub keeps: f64,
    pub least: f64,
    /// What someone of unknown size leaves inside, in ml. The built-in numbers follow `ml`: see [`Tuning::settled`].
    pub inside: [u32; 2],
    /// The chance of getting pregnant in percent, for each fertile level.
    pub chances: [u8; 4],
    /// The chance in percent that the wearer gets someone else pregnant. Nobody knows how fertile they are.
    pub sire: u8,
    /// The usual number of babies. 1: mostly one, and `babies` says how often more.
    pub litter: u8,
    /// How many of 100 pregnancies have two, three and four babies.
    pub babies: [u8; 3],
    /// How many of 100 births begin with the water breaking.
    pub water: u8,
    /// How many times as much after digesting someone with cock vore, and for how many finishes.
    pub boost: f64,
    pub boost_times: u32,
    /// In heat: how many times as much, and how many times as fast they recover.
    pub heat: f64,
    pub heat_rest: u16,
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            ml: 125.0,
            species: Species::ALL.into_iter().map(|s| (s, Kind::usual(s))).collect(),
            eggs: [4, 12],
            balls: 3.0,
            keeps: 0.6,
            least: 0.1,
            inside: [36, 128],
            chances: [2, 12, 30, 60],
            sire: 30,
            litter: 1,
            babies: [12, 3, 1],
            water: 15,
            boost: 3.0,
            boost_times: 3,
            heat: 1.5,
            heat_rest: 2,
        }
    }
}

fn near(v: f64, from: f64, to: f64, usual: f64) -> f64 {
    // To a hundredth, so what comes back is what was sent.
    if v.is_finite() { (v.clamp(from, to) * 100.0).round() / 100.0 } else { usual }
}

fn span([a, b]: [u32; 2], from: u32, to: u32) -> [u32; 2] {
    let (a, b) = (a.clamp(from, to), b.clamp(from, to));
    [a.min(b), a.max(b)]
}

impl Tuning {
    pub fn kind(&self, s: Species) -> Kind {
        self.species.get(&s).copied().unwrap_or(Kind::usual(s))
    }

    /// With `inside` still as it is built in, it goes along with `ml`: twice as much each time is also twice as much
    /// from someone of unknown size. Other numbers there stay as they are. Doing it again changes nothing.
    pub fn settled(self) -> Self {
        let d = Self::default();
        if self.inside != d.inside {
            return self;
        }
        let by = near(self.ml, 1.0, 10_000.0, d.ml) / d.ml;
        Self { inside: span(d.inside.map(|v| (f64::from(v) * by).round() as u32), 1, 100_000), ..self }
    }

    /// Cut to what makes sense, whoever sent it. Complete: every species is in it.
    pub fn tidy(self) -> Self {
        let d = Self::default();
        let mut left = 100;
        Self {
            ml: near(self.ml, 1.0, 10_000.0, d.ml),
            species: Species::ALL
                .into_iter()
                .map(|s| {
                    let k = self.kind(s);
                    (s, Kind { much: near(k.much, 0.1, 100.0, s.factor()), ..k })
                })
                .collect(),
            eggs: span(self.eggs, 1, 1000),
            balls: near(self.balls, 1.0, 50.0, d.balls),
            keeps: near(self.keeps, 0.0, 1.0, d.keeps),
            least: near(self.least, 0.01, 1.0, d.least),
            inside: span(self.inside, 1, 100_000),
            chances: self.chances.map(|c| c.min(100)),
            sire: self.sire.min(100),
            litter: self.litter.clamp(1, 8),
            babies: self.babies.map(|b| {
                let b = b.min(left);
                left -= b;
                b
            }),
            water: self.water.min(100),
            boost: near(self.boost, 1.0, 50.0, d.boost),
            boost_times: self.boost_times.clamp(1, 50),
            heat: near(self.heat, 1.0, 50.0, d.heat),
            heat_rest: self.heat_rest.clamp(1, 20),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_numbers_are_tidy() {
        let d = Tuning::default();
        assert_eq!(d.clone().tidy(), d);
        assert_eq!(serde_json::from_str::<Tuning>(&serde_json::to_string(&d).unwrap()).unwrap(), d);
    }

    #[test]
    fn inside_goes_along_with_the_amount_until_it_is_set() {
        let of = |ml, inside| Tuning { ml, inside, ..Tuning::default() }.tidy().settled();
        assert_eq!(Tuning::default().settled(), Tuning::default());
        assert_eq!(of(250.0, [36, 128]).inside, [72, 256]);
        assert_eq!(of(4.0, [36, 128]).inside, [1, 4]);
        assert_eq!(of(0.0, [36, 128]).inside, [1, 1]);
        assert_eq!(of(250.0, [10, 20]).inside, [10, 20], "set by hand");
        // What a server settled before is the same on a bridge that does it too.
        for ml in [1.0, 60.0, 124.0, 125.4, 126.0, 250.0, 9_999.0] {
            let t = of(ml, [36, 128]);
            assert_eq!(t.clone().tidy().settled(), t);
        }
        // Saved as it was set, so another amount later still takes it along.
        assert_eq!(Tuning { ml: 250.0, ..Tuning::default() }.tidy().inside, [36, 128]);
    }

    #[test]
    fn whatever_comes_is_cut_and_completed() {
        assert_eq!(serde_json::from_str::<Tuning>("{}").unwrap().tidy(), Tuning::default());
        let t: Tuning = serde_json::from_str(r#"{"species":{"dragon":{"much":1e9,"eggs":true}},"eggs":[50,2],"chances":[200,0,1,2],"babies":[90,90,90],"heat_rest":0,"sire":255,"litter":0}"#).unwrap();
        let t = Tuning { ml: f64::NAN, boost: -4.0, ..t }.tidy();
        assert_eq!((t.kind(Species::Dragon), t.kind(Species::Equine).much, t.species.len()), (Kind { much: 100.0, eggs: true, fantasy: true }, 4.0, Species::ALL.len()));
        let real = Kind { fantasy: false, ..Kind::usual(Species::Equine) };
        assert_eq!((real.times() * 125.0, Kind::usual(Species::Equine).times() * 125.0), (16.0, 500.0));
        assert_eq!((t.sire, t.litter), (100, 1));
        assert_eq!((t.eggs, t.chances, t.babies, t.heat_rest, t.ml, t.boost), ([2, 50], [100, 0, 1, 2], [90, 10, 0], 1, 125.0, 1.0));
    }
}
