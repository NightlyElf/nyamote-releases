//! The names of the programs running on this PC, for apps found by their process (see [`super::apps`]).

/// Lists running program names (lower case, with `.exe`).
pub trait Processes: Send + 'static {
    fn names(&mut self) -> Vec<String>;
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
