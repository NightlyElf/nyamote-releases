//! What stays of being close to linked partners, on this PC: how much the wearer swallowed, and whose headpats they got.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::spstats::day_of;

/// More names than this aren't kept.
const MAX_PATTERS: usize = 200;

/// Cum and milk in ml, and eggs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Swallowed {
    pub cum: f64,
    pub milk: f64,
    pub eggs: u64,
}

impl Swallowed {
    fn tidy(&mut self) {
        for v in [&mut self.cum, &mut self.milk] {
            *v = if v.is_finite() { v.max(0.0) } else { 0.0 };
        }
    }

    fn add(&mut self, o: Self) {
        self.cum += o.cum;
        self.milk += o.milk;
        self.eggs = self.eggs.saturating_add(o.eggs);
        self.tidy();
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Book {
    pub total: Swallowed,
    pub today: Swallowed,
    /// The local day that is.
    pub day: i32,
    /// What the SPS stats knew from before this was kept is in `total`.
    pub seeded: bool,
    pub patters: BTreeMap<String, u32>,
}

impl Book {
    pub fn load(path: &std::path::Path) -> Self {
        let Ok(text) = std::fs::read_to_string(path) else { return Self::default() };
        let mut b: Self = serde_json::from_str(&text).unwrap_or_else(|e| {
            tracing::warn!("the file about linked partners is unreadable: {e}");
            // Keep what is there for a look, instead of writing over it.
            let _ = std::fs::rename(path, path.with_extension("broken.json"));
            Self::default()
        });
        b.total.tidy();
        b.today.tidy();
        b
    }

    pub fn save(&self, path: &std::path::Path) -> anyhow::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec(self)?)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
        }
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    /// Less than nothing corrects what was swallowed a moment ago.
    pub fn swallow(&mut self, what: Swallowed, now: i64) {
        self.new_day(now);
        self.total.add(what);
        self.today.add(what);
    }

    /// True when a new day began.
    pub fn new_day(&mut self, now: i64) -> bool {
        let day = day_of(now);
        if day == self.day {
            return false;
        }
        (self.day, self.today) = (day, Swallowed::default());
        true
    }

    pub fn patted(&mut self, by: &str) {
        if self.patters.len() < MAX_PATTERS || self.patters.contains_key(by) {
            let n = self.patters.entry(by.to_owned()).or_default();
            *n = n.saturating_add(1);
        }
    }

    /// Those who gave the most, the first one the most.
    pub fn top(&self, n: usize) -> Vec<(String, u32)> {
        let mut all: Vec<(String, u32)> = self.patters.iter().map(|(who, n)| (who.clone(), *n)).collect();
        all.sort_by_key(|p| std::cmp::Reverse(p.1));
        all.truncate(n);
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_790_000_000_000;

    #[test]
    fn swallowed_today_and_in_all() {
        let mut b = Book::default();
        let cum = |ml| Swallowed { cum: ml, ..Swallowed::default() };
        b.swallow(cum(50.0), NOW);
        b.swallow(cum(-20.0), NOW);
        b.swallow(Swallowed { milk: 10.0, eggs: 3, ..cum(0.0) }, NOW);
        assert_eq!((b.today, b.total), (Swallowed { cum: 30.0, milk: 10.0, eggs: 3 }, b.today));
        b.swallow(cum(-5.0), NOW + 2 * 86_400_000);
        assert_eq!((b.today.cum, b.total.cum), (0.0, 25.0));
    }

    #[test]
    fn it_is_kept_and_a_broken_file_is_set_aside() {
        let dir = std::env::temp_dir().join(format!("nyamote-close-{}", std::process::id()));
        let file = dir.join("close.json");
        let mut b = Book::default();
        ["Fox", "Ash", "Fox"].iter().for_each(|n| b.patted(n));
        b.swallow(Swallowed { cum: 5.0, ..Swallowed::default() }, NOW);
        b.save(&file).unwrap();
        assert_eq!(Book::load(&file), b);
        assert_eq!(b.top(1), [("Fox".to_owned(), 2)]);
        std::fs::write(&file, "{oops").unwrap();
        assert_eq!(Book::load(&file), Book::default());
        assert!(dir.join("close.broken.json").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn not_without_end() {
        let mut b = Book::default();
        (0..300).for_each(|n| b.patted(&format!("{n}")));
        b.patted("0");
        assert_eq!((b.patters.len(), b.patters["0"]), (MAX_PATTERS, 2));
    }
}
