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
        list().into_iter().map(|(name, _)| name).collect()
    }

    /// Each process's program name and the file name of its first argument, so Windows apps run
    /// through Wine or Proton (`Z:\...\OSCLeash.exe`) are found by the same names as on Windows.
    #[cfg(not(windows))]
    fn names(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        let Ok(dir) = std::fs::read_dir("/proc") else { return out };
        for entry in dir.flatten() {
            if !entry.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit()) {
                continue;
            }
            let path = entry.path();
            if let Ok(comm) = std::fs::read_to_string(path.join("comm")) {
                out.push(comm.trim().to_ascii_lowercase());
            }
            if let Ok(cmd) = std::fs::read(path.join("cmdline")) {
                if let Some(name) = program_name(&cmd) {
                    out.push(name);
                }
            }
        }
        out.sort();
        out.dedup();
        out
    }
}

/// Every running program: its name in lower case, and its process id.
#[cfg(windows)]
fn list() -> Vec<(String, u32)> {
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
            out.push((String::from_utf16_lossy(&entry.szExeFile[..len]).to_ascii_lowercase(), entry.th32ProcessID));
            ok = Process32NextW(snap, &mut entry).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

/// The process id of a running program, by its lower-case name.
#[cfg(windows)]
pub fn pid_of(name: &str) -> Option<u32> {
    list().into_iter().find(|(n, _)| n == name).map(|(_, id)| id)
}

/// The process id of a running program, by its lower-case name. The first one: Proton's helpers come later.
#[cfg(target_os = "linux")]
pub fn pid_of(name: &str) -> Option<u32> {
    let mut all: Vec<u32> = std::fs::read_dir("/proc").ok()?.flatten().filter_map(|e| e.file_name().to_str()?.parse().ok()).collect();
    all.sort_unstable();
    all.into_iter().find(|id| {
        let read = |f| std::fs::read(format!("/proc/{id}/{f}")).unwrap_or_default();
        String::from_utf8_lossy(&read("comm")).trim().eq_ignore_ascii_case(name) || program_name(&read("cmdline")).as_deref() == Some(name)
    })
}

/// The lower-case file name of a `/proc/<pid>/cmdline`'s first argument, for Linux or Windows paths.
#[cfg_attr(windows, allow(dead_code))]
fn program_name(cmdline: &[u8]) -> Option<String> {
    let first = cmdline.split(|&b| b == 0).next()?;
    let first = String::from_utf8_lossy(first);
    let name = first.rsplit(['/', '\\']).next()?.trim();
    (!name.is_empty()).then(|| name.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::program_name;

    #[test]
    fn program_names_from_command_lines() {
        assert_eq!(program_name(b"Z:\\home\\elf\\OSCLeash\\OSCLeash.exe\0--x\0").as_deref(), Some("oscleash.exe"));
        assert_eq!(program_name(b"/usr/bin/oscleash\0").as_deref(), Some("oscleash"));
        assert_eq!(program_name(b""), None);
    }
}
