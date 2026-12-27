//! The numbers behind amounts and pregnancies: the built-in ones, or what the server sent for everyone.

use nyamote_protocol::tuning::Tuning;
use serde::Serialize;

use super::Engine;

#[derive(Debug, Default)]
pub(super) struct Tunes {
    server: Tuning,
    /// Tried on this PC only.
    own: Option<Tuning>,
}

impl Tunes {
    pub fn now(&self) -> &Tuning {
        self.own.as_ref().unwrap_or(&self.server)
    }
}

/// What the window's texts say of them. How much a species does is never told.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Told {
    pub ml: f64,
    pub eggs: [u32; 2],
    pub chances: [u8; 4],
    pub balls: f64,
    pub boost: f64,
    pub heat_rest: u16,
}

impl From<&Tuning> for Told {
    fn from(t: &Tuning) -> Self {
        Self { ml: t.ml, eggs: t.eggs, chances: t.chances, balls: t.balls, boost: t.boost, heat_rest: t.heat_rest }
    }
}

impl Default for Told {
    fn default() -> Self {
        Self::from(&Tuning::default())
    }
}

impl Engine {
    pub(super) fn tune(&self) -> &Tuning {
        self.tunes.now()
    }

    /// The server's numbers. What it leaves out is built in, and nothing goes past what makes sense.
    pub(super) fn set_tuning(&mut self, t: Tuning) {
        self.tunes.server = t.tidy();
        self.tuned();
    }

    /// Others for this PC only; `None` goes back to the server's.
    pub fn try_tuning(&mut self, t: Option<Tuning>) {
        self.tunes.own = t.map(Tuning::tidy);
        self.tuned();
    }

    fn tuned(&mut self) {
        self.status.integrations.nums = self.tune().into();
        self.integ.settings.adult.pregnancy.plan.nums = self.tune().into();
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use nyamote_protocol::bridge::ServerMsg;
    use nyamote_protocol::species::Species;
    use nyamote_protocol::tuning::{Kind, Tuning};

    use super::super::tests::ready;
    use crate::species::Body;

    #[test]
    fn the_servers_numbers_count_and_own_ones_come_first() {
        let mut e = ready();
        let dragon = Body { species: Some(Species::Dragon), ..Body::default() };
        let ml = |e: &super::Engine| e.shot_of(Some(&dragon), Some(1.6), None, 0).ml;
        assert_eq!(ml(&e).round(), 625.0);
        let mut t = Tuning { ml: 200.0, chances: [0, 0, 0, 90], ..Tuning::default() };
        t.species.insert(Species::Dragon, Kind { much: 2.0, eggs: true });
        e.on_server(ServerMsg::Tuning { tuning: t }, Instant::now());
        assert_eq!((ml(&e).round(), dragon.lays(e.tune())), (400.0, true));
        assert_eq!(e.plan().nums.chances, [0, 0, 0, 90]);
        assert_eq!(e.status().integrations.nums.ml, 200.0);
        // New settings from the window don't bring the old ones back.
        e.set_integrations(e.integrations().clone());
        assert_eq!(e.plan().nums.chances[3], 90);

        e.try_tuning(Some(Tuning { ml: 1e12, ..Tuning::default() }));
        assert_eq!(ml(&e).round(), 50_000.0, "cut");
        e.on_server(ServerMsg::Tuning { tuning: Tuning::default() }, Instant::now());
        assert_eq!(ml(&e).round(), 50_000.0, "still the ones being tried");
        e.try_tuning(None);
        assert_eq!((ml(&e).round(), e.plan().nums.chances), (625.0, [2, 12, 30, 60]));
    }
}
