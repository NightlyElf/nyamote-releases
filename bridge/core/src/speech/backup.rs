//! Two languages at once. The second is a backup: it counts only when the first heard nothing around then,
//! since a recogniser often takes another language's words for some of its own.

use std::time::{Duration, Instant};

/// The first language gets this long to hear something itself.
const HOLD: Duration = Duration::from_millis(700);
/// After the first language heard something, the second has nothing to say about it for this long.
const COVERED: Duration = Duration::from_secs(2);

#[derive(Debug)]
pub struct Backup<T> {
    heard: Option<Instant>,
    held: Vec<(Instant, T)>,
}

impl<T> Default for Backup<T> {
    fn default() -> Self {
        Self { heard: None, held: Vec::new() }
    }
}

impl<T> Backup<T> {
    /// What each language just heard; what counts comes back. Call it often, also with nothing.
    pub fn step(&mut self, now: Instant, first: Vec<T>, second: Vec<T>) -> Vec<T> {
        if !first.is_empty() {
            self.heard = Some(now);
            self.held.clear();
        }
        if self.heard.is_none_or(|t| now.duration_since(t) >= COVERED) {
            self.held.extend(second.into_iter().map(|w| (now, w)));
        }
        let mut out = first;
        let due = self.held.iter().take_while(|(t, _)| now.duration_since(*t) >= HOLD).count();
        out.extend(self.held.drain(..due).map(|h| h.1));
        out
    }

    /// Nothing more comes: what still waits counts now.
    pub fn end(&mut self) -> Vec<T> {
        self.held.drain(..).map(|h| h.1).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_second_language_counts_only_when_the_first_is_silent() {
        let (mut b, t) = (Backup::default(), Instant::now());
        let at = |ms| t + Duration::from_millis(ms);
        assert!(b.step(at(0), vec![], vec!["klein"]).is_empty(), "the first may still hear it");
        assert!(b.step(at(600), vec![], vec![]).is_empty());
        assert_eq!(b.step(at(700), vec![], vec![]), ["klein"]);
        assert!(b.step(at(800), vec![], vec![]).is_empty(), "once");

        b.step(at(1000), vec![], vec!["wrong"]);
        assert_eq!(b.step(at(1300), vec!["bigger"], vec![]), ["bigger"]);
        assert!(b.step(at(1500), vec![], vec!["wrong"]).is_empty());
        assert!(b.step(at(3200), vec![], vec![]).is_empty());
        b.step(at(3400), vec![], vec!["größer"]);
        assert_eq!(b.end(), ["größer"]);
    }
}
