//! Devices that someone's avatar sets off: feet, a slap and hot wax. They share one budget, so all of them together
//! never run longer or shock more often than one alone. Everything holds that holds for a viewer. Locks never hear of it.

use std::time::Instant;

use super::super::{Action, Engine};
use crate::integrations::vest::VestCmd;
#[cfg(test)]
use crate::kink::Felt;
use crate::kink::Hurt;

/// Devices run for this long at most, and then rest.
const RUN: i64 = 30_000;
const RUN_REST: i64 = 10_000;
/// One shock in so long, and so many an hour.
const SHOCK_GAP: i64 = 10_000;
pub(super) const SHOCK_MOST: usize = 20;
const HOUR: i64 = 3_600_000;

#[derive(Debug, Default)]
pub(super) struct Touched {
    pub shocks: Vec<i64>,
    /// Since when devices run, and the last sign. Signs in a row count as one run, whatever they come from.
    run: Option<(i64, i64)>,
    rest: Option<i64>,
    /// It lasts for as long as a foot, a hand or a mouth is there, and isn't only a short pulse.
    pub stays: bool,
    /// The e-stim box runs for this, this strong.
    pub estim: bool,
    pub estim_power: u8,
}

/// Percent of percent.
pub(super) fn share(power: u8, hard: u8) -> u8 {
    (u16::from(power.min(100)) * u16::from(hard.min(100))).div_ceil(100) as u8
}

impl Engine {
    /// Whether toys and the e-stim box may move now. They run for a while and then rest, also when it is one short pulse
    /// after the other. Ask only for something that moves them.
    pub(super) fn touch_runs(&mut self, now: i64) -> bool {
        let f = &mut self.kink.touch;
        if f.rest.is_some_and(|t| (0..RUN_REST).contains(&(t - now))) {
            return false;
        }
        f.rest = None;
        let from = f.run.filter(|r| (0..RUN_REST).contains(&(now - r.1))).map_or(now, |r| r.0);
        if now - from >= RUN {
            (f.run, f.rest) = (None, Some(now + RUN_REST - 1));
            return false;
        }
        f.run = Some((from, now));
        true
    }

    /// The same for what stays on until the touch ends.
    pub(super) fn touch_stays(&mut self, now: i64) -> bool {
        let runs = self.touch_runs(now);
        self.kink.touch.stays = runs;
        runs
    }

    #[cfg(test)]
    pub(in crate::engine) fn touch_moves(&self) -> bool {
        self.kink.buzz.as_ref().and_then(|b| b.what).is_some_and(|w| w.feet() || matches!(w, Felt::Step | Felt::Slap | Felt::Wax))
    }

    pub(super) fn touch_vest(&mut self, out: &mut Vec<Action>, cfg: &Hurt, cmd: VestCmd) {
        if cfg.vest && self.vest_feels() && self.integ.settings.vest.feels_others() {
            self.felt.pressed = true;
            out.push(Action::Vest(cmd));
        }
    }

    pub(super) fn touch_shock(&mut self, out: &mut Vec<Action>, cfg: &Hurt, hard: u8) {
        let now = self.kink.now;
        let s = &mut self.kink.touch.shocks;
        // Also when the clock was set back.
        s.retain(|t| (0..HOUR).contains(&(now - t)));
        let shocker = cfg.shocker.trim();
        if !cfg.shock || shocker.is_empty() || s.len() >= SHOCK_MOST || s.last().is_some_and(|t| now - t < SHOCK_GAP) {
            return;
        }
        let did = self.on_shock(shocker.to_owned(), cfg.act, share(cfg.power, hard), cfg.ms, Instant::now());
        if did.iter().any(|a| matches!(a, Action::Shock { .. })) {
            self.kink.touch.shocks.push(now);
        }
        out.extend(did);
    }
}
