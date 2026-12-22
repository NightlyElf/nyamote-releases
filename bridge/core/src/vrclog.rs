//! Watches VRChat's `output_log_*.txt` for the wearer turning on VRChat's own Safe Mode, and for whether
//! the instance they join is public (the belly hides there). Nothing else is read from it, and nothing
//! from it leaves this PC.
//!
//! The spec says "VRChat Safe Mode stops it too": when Safe Mode goes on, the bridge stops sharing and
//! does not start again by itself. VRChat writes one log file per session in its `LocalLow` folder; we
//! follow the newest one from its end and only look at lines written after we started.
//!
//! The exact log text is not documented. [`safe_mode_line`] matches loosely (a line that mentions
//! "safe mode" and says it was turned on); this needs checking against a real log.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio::sync::mpsc;

/// How often to read new log lines.
const POLL_EVERY: Duration = Duration::from_secs(1);
/// Never read more than this per poll, so a huge backlog cannot stall us.
const MAX_READ: u64 = 1 << 20;

/// `%UserProfile%\AppData\LocalLow\VRChat\VRChat` (inside the Proton prefix on Linux), where the
/// `output_log_*.txt` files are.
pub fn default_log_dir() -> Option<PathBuf> {
    crate::platform::vrchat_data_dir()
}

/// The log of the newest VRChat session.
pub fn newest_log(dir: &Path) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            name.starts_with("output_log_") && name.ends_with(".txt")
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .max()
        .map(|(_, p)| p)
}

/// `Some(true)` when the line says Safe Mode went on, `Some(false)` when it went off.
pub fn safe_mode_line(line: &str) -> Option<bool> {
    let l = line.to_ascii_lowercase();
    if !(l.contains("safe mode") || l.contains("safemode") || l.contains("safe_mode") || l.contains("panic mode")) {
        return None;
    }
    const OFF: [&str; 5] = ["disabled", "deactivated", "turned off", " off", "false"];
    const ON: [&str; 6] = ["enabled", "activated", "turned on", "engaged", " on", "true"];
    if OFF.iter().any(|w| l.contains(w)) {
        Some(false)
    } else if ON.iter().any(|w| l.contains(w)) {
        Some(true)
    } else {
        None
    }
}

/// What the log told us.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogEvent {
    SafeMode(bool),
    Joined(Instance),
}

/// Who can be in an instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Instance {
    /// Public, or a group's public instance: strangers.
    Public,
    Private,
}

/// The instance a `[Behaviour] Joining wrld_…:12345~hidden(usr_…)~region(us)` line is about.
pub fn join_line(line: &str) -> Option<Instance> {
    let (_, id) = line.split_once("] Joining wrld_")?;
    let (_, tags) = id.split_whitespace().next()?.split_once(':')?;
    let tags = tags.to_ascii_lowercase();
    let closed = ["~hidden(", "~friends(", "~private("].iter().any(|t| tags.contains(t))
        || (tags.contains("~group(") && !tags.contains("~groupaccesstype(public)"));
    Some(if closed { Instance::Private } else { Instance::Public })
}

/// The instance the running session is in, when the bridge starts after VRChat.
fn current_instance(dir: &Path) -> Option<Instance> {
    use std::io::BufRead;
    let f = std::fs::File::open(newest_log(dir)?).ok()?;
    let mut last = None;
    for line in std::io::BufReader::new(f).split(b'\n').map_while(Result::ok) {
        last = join_line(&String::from_utf8_lossy(&line)).or(last);
    }
    last
}

/// Follows the newest log file. Feed it with [`Tail::poll`]; it returns complete new lines.
#[derive(Debug, Default)]
pub struct Tail {
    file: Option<PathBuf>,
    offset: u64,
    partial: String,
}

impl Tail {
    pub fn poll(&mut self, dir: &Path) -> Vec<String> {
        let Some(newest) = newest_log(dir) else { return Vec::new() };
        let len = std::fs::metadata(&newest).map(|m| m.len()).unwrap_or(0);
        if self.file.as_deref() != Some(newest.as_path()) {
            // The first file we see: skip what is there. A file that shows up later is a new session.
            self.offset = if self.file.is_none() { len } else { 0 };
            self.file = Some(newest.clone());
            self.partial.clear();
        }
        if len < self.offset {
            self.offset = 0;
            self.partial.clear();
        }
        if len == self.offset {
            return Vec::new();
        }
        let mut buf = Vec::new();
        let read = std::fs::File::open(&newest).and_then(|mut f| {
            f.seek(SeekFrom::Start(self.offset))?;
            f.take(MAX_READ).read_to_end(&mut buf)
        });
        let Ok(n) = read else { return Vec::new() };
        self.offset += n as u64;
        self.partial.push_str(&String::from_utf8_lossy(&buf));
        let Some(end) = self.partial.rfind('\n') else { return Vec::new() };
        let rest = self.partial.split_off(end + 1);
        let done = std::mem::replace(&mut self.partial, rest);
        done.lines().map(|l| l.trim_end_matches('\r').to_owned()).filter(|l| !l.is_empty()).collect()
    }
}

/// Runs until the receiver is dropped.
pub async fn watch(dir: PathBuf, tx: mpsc::UnboundedSender<LogEvent>) {
    let d = dir.clone();
    if let Ok(Some(i)) = tokio::task::spawn_blocking(move || current_instance(&d)).await {
        let _ = tx.send(LogEvent::Joined(i));
    }
    let mut tail = Tail::default();
    let mut tick = tokio::time::interval(POLL_EVERY);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tick.tick().await;
        let d = dir.clone();
        let (t, lines) = match tokio::task::spawn_blocking(move || {
            let mut t = tail;
            let lines = t.poll(&d);
            (t, lines)
        })
        .await
        {
            Ok(r) => r,
            Err(_) => return,
        };
        tail = t;
        for line in lines {
            if let Some(on) = safe_mode_line(&line) {
                tracing::info!("VRChat Safe Mode {}: {line}", if on { "on" } else { "off" });
                if tx.send(LogEvent::SafeMode(on)).is_err() {
                    return;
                }
            }
            if let Some(i) = join_line(&line) {
                let _ = tx.send(LogEvent::Joined(i));
            }
        }
        if tx.is_closed() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn safe_mode_lines() {
        assert_eq!(safe_mode_line("2026.12.15 20:01:02 Log        -  [Safety] Safe Mode enabled"), Some(true));
        assert_eq!(safe_mode_line("2026.12.15 20:01:09 Log        -  [Safety] Safe Mode disabled"), Some(false));
        assert_eq!(safe_mode_line("Panic mode activated"), Some(true));
        assert_eq!(safe_mode_line("[Behaviour] Joining wrld_123"), None);
        assert_eq!(safe_mode_line("Safe mode settings loaded"), None);
    }

    #[test]
    fn public_and_private_instances() {
        let at = |tags: &str| join_line(&format!("2026.12.21 20:19:01 Debug      -  [Behaviour] Joining wrld_4cf554b4-430c-4f8f-b53e-1f294eed230b:12345{tags}"));
        for t in ["", "~region(us)", "~group(grp_1)~groupAccessType(public)~region(eu)"] {
            assert_eq!(at(t), Some(Instance::Public), "{t}");
        }
        for t in ["~hidden(usr_1)~region(us)", "~friends(usr_1)", "~private(usr_1)~canRequestInvite~region(us)", "~group(grp_1)~groupAccessType(plus)", "~group(grp_1)~groupAccessType(members)"] {
            assert_eq!(at(t), Some(Instance::Private), "{t}");
        }
        assert_eq!(join_line("[Behaviour] Joining or Creating Room: My World"), None);
        assert_eq!(join_line("[Behaviour] Destination set: wrld_1:2"), None);

        let dir = tempfile::tempdir().unwrap();
        assert_eq!(current_instance(dir.path()), None);
        std::fs::write(dir.path().join("output_log_a.txt"), "x\n[Behaviour] Joining wrld_1:2\n[Behaviour] Joining wrld_1:3~private(usr_1)\nend").unwrap();
        assert_eq!(current_instance(dir.path()), Some(Instance::Private));
    }

    #[test]
    fn tail_reads_only_new_complete_lines() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("output_log_2026-12-15_20-00-00.txt");
        std::fs::write(&log, "old line\n").unwrap();
        let mut tail = Tail::default();
        assert!(tail.poll(dir.path()).is_empty(), "what was there before is skipped");

        let mut f = std::fs::OpenOptions::new().append(true).open(&log).unwrap();
        write!(f, "one\r\ntw").unwrap();
        assert_eq!(tail.poll(dir.path()), ["one"]);
        writeln!(f, "o").unwrap();
        assert_eq!(tail.poll(dir.path()), ["two"]);
        assert!(tail.poll(dir.path()).is_empty());

        // A new session: read the new file from the start.
        std::thread::sleep(Duration::from_millis(20));
        let next = dir.path().join("output_log_2026-12-15_21-00-00.txt");
        std::fs::write(&next, "fresh\n").unwrap();
        let t = std::time::SystemTime::now() + Duration::from_secs(5);
        std::fs::File::options().write(true).open(&next).unwrap().set_modified(t).unwrap();
        assert_eq!(tail.poll(dir.path()), ["fresh"]);
    }
}
