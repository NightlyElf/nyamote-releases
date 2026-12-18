//! The menstrual cycle Nyamote runs for a wearer. Phases keep the proportions of a 28-day cycle,
//! whatever its length. The web card (`web/src/lib/cycle.ts`) uses the same numbers.

/// The fertile window, as fractions of the cycle: day 11 to the end of ovulation (day 16 of 28).
pub const FERTILE: (f64, f64) = (10.0 / 28.0, 16.0 / 28.0);

/// How far into its current round the cycle is, 0..1. `None` when the cycle is off.
pub fn position(start: i64, length: i64, now: i64) -> Option<f64> {
    if length <= 0 {
        return None;
    }
    Some((now - start).rem_euclid(length) as f64 / length as f64)
}

/// Whether the wearer is fertile at `now` (unix seconds).
pub fn fertile_at(start: i64, length: i64, now: i64) -> bool {
    position(start, length, now).is_some_and(|t| (FERTILE.0..FERTILE.1).contains(&t))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_follows_the_cycle() {
        let day = 86_400;
        let len = 28 * day;
        assert!(!fertile_at(0, len, 3 * day), "period");
        assert!(fertile_at(0, len, 10 * day + 1), "day 11");
        assert!(fertile_at(0, len, 15 * day), "ovulation");
        assert!(!fertile_at(0, len, 16 * day), "luteal");
        assert!(fertile_at(0, len, len + 12 * day), "the next round");
        assert!(fertile_at(len, len, 12 * day), "a start in the future still counts back");
        assert!(!fertile_at(0, 0, 12 * day), "off");
        // A one-hour cycle: fertile from about minute 21 to minute 34.
        assert!(fertile_at(0, 3600, 25 * 60) && !fertile_at(0, 3600, 40 * 60));
    }
}
