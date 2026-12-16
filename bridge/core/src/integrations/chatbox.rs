//! Chatbox: viewers' lines go to VRChat's `/chatbox/input` (rules in the engine). VRCOSC also writes
//! the chatbox; when the wearer runs it, Nyamote can hold its own lines back so the two do not fight.
//! VRCOSC is found by its process name.

use std::time::Duration;

use tokio::sync::mpsc;

use super::Event;

const CHECK_EVERY: Duration = Duration::from_secs(10);

/// Lists running program names (lower case, with `.exe`).
pub trait Processes: Send + 'static {
    fn names(&mut self) -> Vec<String>;
}

pub fn vrcosc_running(names: &[String]) -> bool {
    names.iter().any(|n| {
        let n = n.to_ascii_lowercase();
        n == "vrcosc.exe" || n == "vrcosc"
    })
}

/// Sends [`Event::Vrcosc`] whenever VRCOSC starts or stops.
pub async fn watch(mut procs: impl Processes, tx: mpsc::UnboundedSender<Event>) {
    let mut last = None;
    let mut tick = tokio::time::interval(CHECK_EVERY);
    loop {
        tick.tick().await;
        let names = match tokio::task::spawn_blocking(move || {
            let n = procs.names();
            (procs, n)
        })
        .await
        {
            Ok((p, n)) => {
                procs = p;
                n
            }
            Err(_) => return,
        };
        let on = vrcosc_running(&names);
        if last != Some(on) {
            last = Some(on);
            if tx.send(Event::Vrcosc(on)).is_err() {
                return;
            }
        }
    }
}

/// The real process list.
pub struct System;

impl Processes for System {
    #[cfg(windows)]
    fn names(&mut self) -> Vec<String> {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
        };
        let mut out = Vec::new();
        // SAFETY: plain Win32 calls on a snapshot handle we own and close.
        unsafe {
            let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
            let mut entry = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut ok = Process32FirstW(snap, &mut entry).is_ok();
            while ok {
                let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
                out.push(String::from_utf16_lossy(&entry.szExeFile[..len]).to_ascii_lowercase());
                ok = Process32NextW(snap, &mut entry).is_ok();
            }
            let _ = CloseHandle(snap);
        }
        out
    }

    #[cfg(not(windows))]
    fn names(&mut self) -> Vec<String> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake(Vec<Vec<String>>);
    impl Processes for Fake {
        fn names(&mut self) -> Vec<String> {
            if self.0.len() > 1 {
                self.0.remove(0)
            } else {
                self.0[0].clone()
            }
        }
    }

    #[test]
    fn finds_vrcosc() {
        assert!(vrcosc_running(&["explorer.exe".into(), "VRCOSC.exe".into()]));
        assert!(!vrcosc_running(&["vrchat.exe".into()]));
    }

    #[tokio::test(start_paused = true)]
    async fn reports_changes_only() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let fake = Fake(vec![vec![], vec![], vec!["vrcosc.exe".into()]]);
        tokio::spawn(watch(fake, tx));
        assert_eq!(rx.recv().await, Some(Event::Vrcosc(false)));
        assert_eq!(rx.recv().await, Some(Event::Vrcosc(true)));
    }
}
