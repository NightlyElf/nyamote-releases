//! Sleep mode follows OyasumiVR, and only OyasumiVR. While `OyasumiVR.exe` runs, Nyamote reads two
//! files OyasumiVR keeps in `%APPDATA%\co.raphii.oyasumi` (it never writes them):
//!
//! - `settings.dat` holds `SLEEP_MODE`, saved a moment after every change, and the
//!   `sleepModeStartupBehaviour` setting.
//! - `event_log.dat` lists when sleep mode turned on or off.
//!
//! Only those fields are parsed. The rest of the files (which hold OyasumiVR's own sign-ins) is skipped
//! by the parser and never kept, logged or sent. Nothing needs setting up in OyasumiVR.

use std::time::Duration;

use serde::Deserialize;
use tokio::sync::mpsc;

use super::Event;

/// OyasumiVR's process, lower case.
pub const EXE: &str = "oyasumivr.exe";
const CHECK_EVERY: Duration = Duration::from_secs(2);

#[derive(Deserialize, Default)]
struct Settings {
    #[serde(rename = "SLEEP_MODE", default)]
    sleep_mode: Option<bool>,
    #[serde(rename = "APP_SETTINGS", default)]
    app: Option<AppSettings>,
}

#[derive(Deserialize, Default)]
struct AppSettings {
    #[serde(rename = "sleepModeStartupBehaviour", default)]
    startup: Option<String>,
}

#[derive(Deserialize)]
struct EventLogFile {
    #[serde(rename = "EVENT_LOG", default)]
    log: Option<EventLog>,
}

#[derive(Deserialize)]
struct EventLog {
    #[serde(default)]
    logs: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    time: u64,
}

/// Whether OyasumiVR's sleep mode is on, from its two files and when its process started (Unix ms).
///
/// With "keep the last state" at start (OyasumiVR's default), `SLEEP_MODE` is always current. With
/// "always on" or "always off" at start, OyasumiVR does not save the state it starts in, so the newest
/// sleep change logged since the start wins, and without one the start setting does.
pub fn asleep(settings: &str, events: Option<&str>, started_ms: Option<u64>) -> bool {
    let s: Settings = serde_json::from_str(settings).unwrap_or_default();
    let stored = s.sleep_mode.unwrap_or(false);
    let startup = s.app.and_then(|a| a.startup).unwrap_or_default();
    let at_start = match startup.as_str() {
        "ACTIVE" => true,
        "INACTIVE" => false,
        _ => return stored,
    };
    let Some(started) = started_ms else { return stored };
    let log = events.and_then(|e| serde_json::from_str::<EventLogFile>(e).ok()).and_then(|f| f.log);
    let latest = log
        .into_iter()
        .flat_map(|l| l.logs)
        .filter(|e| e.time >= started && (e.kind == "sleepModeEnabled" || e.kind == "sleepModeDisabled"))
        .max_by_key(|e| e.time);
    match latest {
        Some(e) => e.kind == "sleepModeEnabled",
        None => at_start,
    }
}

/// Reads OyasumiVR's sleep mode: `None` while OyasumiVR is not running.
pub trait Source: Send + 'static {
    fn state(&mut self) -> Option<bool>;
}

/// The real OyasumiVR on this PC.
#[derive(Default)]
pub struct System {
    #[cfg_attr(not(windows), allow(dead_code))]
    /// (pid, settings.dat time, event_log.dat time) → the state read then, so unchanged files are not
    /// parsed again.
    last: Option<((u32, Option<std::time::SystemTime>, Option<std::time::SystemTime>), bool)>,
}

impl Source for System {
    #[cfg(windows)]
    fn state(&mut self) -> Option<bool> {
        let Some(pid) = win::find(EXE) else {
            self.last = None;
            return None;
        };
        let dir = std::path::PathBuf::from(std::env::var_os("APPDATA")?).join("co.raphii.oyasumi");
        let (settings, events) = (dir.join("settings.dat"), dir.join("event_log.dat"));
        let modified = |p: &std::path::Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
        let key = (pid, modified(&settings), modified(&events));
        if let Some((k, v)) = &self.last {
            if *k == key {
                return Some(*v);
            }
        }
        // OyasumiVR runs but has not saved settings yet: it is awake.
        let text = std::fs::read_to_string(&settings).unwrap_or_default();
        let log = std::fs::read_to_string(&events).ok();
        let v = asleep(&text, log.as_deref(), win::started_ms(pid));
        self.last = Some((key, v));
        Some(v)
    }

    #[cfg(not(windows))]
    fn state(&mut self) -> Option<bool> {
        None
    }
}

#[cfg(windows)]
mod win {
    use windows::Win32::Foundation::{CloseHandle, FILETIME};
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

    /// The id of a running process with this file name (lower case).
    pub fn find(exe: &str) -> Option<u32> {
        // SAFETY: plain Win32 calls on a snapshot handle we own and close.
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
            let mut entry = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut ok = Process32FirstW(snap, &mut entry).is_ok();
            let mut found = None;
            while ok {
                let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
                if String::from_utf16_lossy(&entry.szExeFile[..len]).eq_ignore_ascii_case(exe) {
                    found = Some(entry.th32ProcessID);
                    break;
                }
                ok = Process32NextW(snap, &mut entry).is_ok();
            }
            let _ = CloseHandle(snap);
            found
        }
    }

    /// When the process started, in Unix milliseconds.
    pub fn started_ms(pid: u32) -> Option<u64> {
        // SAFETY: the handle is ours and closed; the out-parameters are plain structs.
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let (mut created, mut exited, mut kernel, mut user) =
                (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
            let r = GetProcessTimes(h, &mut created, &mut exited, &mut kernel, &mut user);
            let _ = CloseHandle(h);
            r.ok()?;
            // 100 ns steps since 1601.
            let t = ((created.dwHighDateTime as u64) << 32) | created.dwLowDateTime as u64;
            (t / 10_000).checked_sub(11_644_473_600_000)
        }
    }
}

/// Sends [`Event::Sleep`] whenever OyasumiVR starts, stops, falls asleep or wakes.
pub async fn watch(mut src: impl Source, tx: mpsc::UnboundedSender<Event>) {
    let mut last = None;
    let mut tick = tokio::time::interval(CHECK_EVERY);
    loop {
        tick.tick().await;
        let state = match tokio::task::spawn_blocking(move || {
            let s = src.state();
            (src, s)
        })
        .await
        {
            Ok((s, state)) => {
                src = s;
                state
            }
            Err(_) => return,
        };
        if last != Some(state) {
            last = Some(state);
            if tx.send(Event::Sleep(state)).is_err() {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(mode: bool, startup: &str) -> String {
        format!(
            r#"{{"APP_SETTINGS":{{"sleepModeStartupBehaviour":"{startup}","other":1}},"PULSOID_API":{{"accessToken":"x"}},"SLEEP_MODE":{mode}}}"#
        )
    }

    fn log(entries: &[(&str, u64)]) -> String {
        let logs: Vec<String> = entries
            .iter()
            .map(|(k, t)| format!(r#"{{"id":"a","reason":{{"type":"MANUAL","enabled":true}},"time":{t},"type":"{k}"}}"#))
            .collect();
        format!(r#"{{"EVENT_LOG":{{"logs":[{}]}}}}"#, logs.join(","))
    }

    #[test]
    fn keeps_the_last_state_by_default() {
        assert!(asleep(&settings(true, "PERSIST"), None, Some(100)));
        assert!(!asleep(&settings(false, "PERSIST"), Some(&log(&[("sleepModeEnabled", 200)])), Some(100)));
        assert!(asleep(r#"{"SLEEP_MODE":true}"#, None, None), "no start setting");
        assert!(!asleep("not json", None, None));
        assert!(!asleep("{}", None, Some(1)));
    }

    #[test]
    fn a_fixed_start_state_until_it_changes() {
        // Started asleep ("always on"); the file still says awake from last time.
        assert!(asleep(&settings(false, "ACTIVE"), Some(&log(&[("sleepModeDisabled", 50)])), Some(100)));
        assert!(!asleep(&settings(true, "INACTIVE"), None, Some(100)));
        // Then a change since the start wins.
        let l = log(&[("sleepModeDisabled", 300), ("turnedOffOpenVRDevices", 400), ("sleepModeEnabled", 200)]);
        assert!(!asleep(&settings(true, "ACTIVE"), Some(&l), Some(100)));
        // Without a start time, the saved state.
        assert!(asleep(&settings(true, "INACTIVE"), None, None));
    }

    struct Fake(Vec<Option<bool>>);
    impl Source for Fake {
        fn state(&mut self) -> Option<bool> {
            if self.0.len() > 1 {
                self.0.remove(0)
            } else {
                self.0[0]
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn reports_changes_only() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        tokio::spawn(watch(Fake(vec![None, None, Some(false), Some(false), Some(true)]), tx));
        assert_eq!(rx.recv().await, Some(Event::Sleep(None)));
        assert_eq!(rx.recv().await, Some(Event::Sleep(Some(false))));
        assert_eq!(rx.recv().await, Some(Event::Sleep(Some(true))));
    }
}
