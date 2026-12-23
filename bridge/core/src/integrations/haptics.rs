//! Buzzes the SteamVR controllers. Nyamote connects to SteamVR only while something is felt, as a
//! background app: SteamVR refuses those when it isn't running, so this never starts it.

use std::sync::mpsc;

/// The controllers buzz as strong as last told, on a thread of their own.
#[derive(Debug, Default)]
pub struct Haptics {
    tx: Option<mpsc::Sender<f32>>,
}

impl Haptics {
    pub fn level(&mut self, level: f32) {
        if !cfg!(windows) || (level <= 0.0 && self.tx.is_none()) {
            return;
        }
        let tx = self.tx.get_or_insert_with(|| {
            let (tx, rx) = mpsc::channel();
            #[cfg(windows)]
            if let Err(e) = std::thread::Builder::new().name("nyamote-haptics".into()).spawn(move || vr::run(&rx)) {
                tracing::warn!("the controllers: {e}");
            }
            #[cfg(not(windows))]
            drop(rx);
            tx
        });
        if tx.send(level.clamp(0.0, 1.0)).is_err() {
            self.tx = None;
        }
    }
}

/// Microseconds of one pulse. Below 200 nothing is felt, above 3999 SteamVR takes none.
#[cfg_attr(not(windows), allow(dead_code))]
fn pulse_us(level: f32) -> u16 {
    (200.0 + 3300.0 * level.clamp(0.0, 1.0)) as u16
}

/// SteamVR's folder, from its `openvrpaths.vrpath`.
#[cfg_attr(not(windows), allow(dead_code))]
fn runtime_dir(text: &str) -> Option<std::path::PathBuf> {
    let v: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    let dir = v.get("runtime")?.as_array()?.iter().filter_map(|d| d.as_str()).find(|d| !d.is_empty())?;
    Some(dir.into())
}

#[cfg(windows)]
mod vr {
    use std::ffi::{c_char, c_void, CStr};
    use std::sync::mpsc::{Receiver, RecvTimeoutError};
    use std::time::{Duration, Instant};

    use libloading::os::windows::{Library, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32};

    /// One pulse after the other.
    const EVERY: Duration = Duration::from_millis(10);
    /// Let go of SteamVR after this long with nothing to feel.
    const IDLE: Duration = Duration::from_secs(5);
    /// SteamVR isn't there, or closes: leave it alone for a while.
    const AGAIN: Duration = Duration::from_secs(20);

    const BACKGROUND: i32 = 3;
    const QUIT: u32 = 700;
    /// The version whose table the places below are from (openvr_capi.h).
    const SYSTEM: &CStr = c"FnTable:IVRSystem_026";
    const DEVICE_FOR_ROLE: usize = 18;
    const POLL_EVENT: usize = 30;
    const PULSE: usize = 39;
    const QUITTING: usize = 47;
    const NO_DEVICE: u32 = u32::MAX;

    type Init = unsafe extern "C" fn(*mut i32, i32) -> isize;
    type Shutdown = unsafe extern "C" fn();
    type Interface = unsafe extern "C" fn(*const c_char, *mut i32) -> isize;

    pub fn run(rx: &Receiver<f32>) {
        let mut not_before = Instant::now();
        while let Ok(mut level) = rx.recv() {
            if level <= 0.0 || Instant::now() < not_before {
                continue;
            }
            let session = match Session::open() {
                Ok(s) => s,
                Err(e) => {
                    tracing::debug!("SteamVR: {e}");
                    not_before = Instant::now() + AGAIN;
                    continue;
                }
            };
            let mut last = Instant::now();
            loop {
                match rx.recv_timeout(EVERY) {
                    Ok(l) => level = l,
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
                if session.closing() {
                    not_before = Instant::now() + AGAIN;
                    break;
                }
                if level > 0.0 {
                    last = Instant::now();
                    session.pulse(super::pulse_us(level));
                } else if last.elapsed() > IDLE {
                    break;
                }
            }
        }
    }

    /// A connection to a SteamVR that runs. Dropping it lets go.
    struct Session {
        table: *const *const c_void,
        shutdown: Shutdown,
        _lib: Library,
    }

    impl Session {
        fn open() -> Result<Self, String> {
            // Without its server there is nobody to connect to.
            crate::integrations::procs::pid_of("vrserver.exe").ok_or("not running")?;
            let paths = crate::platform::openvr_paths().ok_or("no paths")?;
            let dir = std::fs::read_to_string(paths).ok().and_then(|t| super::runtime_dir(&t)).ok_or("no runtime")?;
            let dll = dir.join("bin").join("win64").join("openvr_api.dll");
            // SAFETY: Valve's own library from SteamVR's folder, with the signatures of openvr_capi.h. The
            // table lives until the shutdown in `drop`, and the library until after it.
            unsafe {
                let lib = Library::load_with_flags(&dll, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32).map_err(|e| e.to_string())?;
                let init = *lib.get::<Init>(b"VR_InitInternal\0").map_err(|e| e.to_string())?;
                let shutdown = *lib.get::<Shutdown>(b"VR_ShutdownInternal\0").map_err(|e| e.to_string())?;
                let interface = *lib.get::<Interface>(b"VR_GetGenericInterface\0").map_err(|e| e.to_string())?;
                let mut err = 0;
                init(&mut err, BACKGROUND);
                if err != 0 {
                    return Err(format!("init {err}"));
                }
                let table = interface(SYSTEM.as_ptr(), &mut err);
                if err != 0 || table == 0 {
                    shutdown();
                    return Err(format!("this SteamVR is too old ({err})"));
                }
                Ok(Self { table: table as *const *const c_void, shutdown, _lib: lib })
            }
        }

        /// SteamVR closes, and would end us if we stayed.
        fn closing(&self) -> bool {
            // SAFETY: the table's entries, see `open`. The event is written into a buffer of the size we name.
            unsafe {
                let poll: unsafe extern "system" fn(*mut u64, u32) -> bool = std::mem::transmute(*self.table.add(POLL_EVENT));
                let mut event = [0u64; 8];
                while poll(event.as_mut_ptr(), 64) {
                    if event[0] as u32 == QUIT {
                        let quitting: unsafe extern "system" fn() = std::mem::transmute(*self.table.add(QUITTING));
                        quitting();
                        return true;
                    }
                }
                false
            }
        }

        fn pulse(&self, us: u16) {
            // SAFETY: the table's entries, see `open`.
            unsafe {
                let device: unsafe extern "system" fn(i32) -> u32 = std::mem::transmute(*self.table.add(DEVICE_FOR_ROLE));
                let pulse: unsafe extern "system" fn(u32, u32, u16) = std::mem::transmute(*self.table.add(PULSE));
                for hand in [1, 2] {
                    let d = device(hand);
                    if d != NO_DEVICE {
                        pulse(d, 0, us);
                    }
                }
            }
        }
    }

    impl Drop for Session {
        fn drop(&mut self) {
            // SAFETY: opened in `open`, and nothing uses the table after this.
            unsafe { (self.shutdown)() }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pulses_stay_in_what_steamvr_takes() {
        assert_eq!((pulse_us(0.0), pulse_us(1.0), pulse_us(9.0)), (200, 3500, 3500));
    }

    #[test]
    fn finds_steamvrs_folder() {
        let t = r#"{"config":["C:\\Steam\\config"],"runtime":["C:\\Steam\\SteamVR"],"version":1}"#;
        assert_eq!(runtime_dir(t), Some("C:\\Steam\\SteamVR".into()));
        assert_eq!(runtime_dir("{}"), None);
        assert_eq!(runtime_dir("x"), None);
    }

    #[test]
    fn nothing_starts_for_silence() {
        let mut h = Haptics::default();
        h.level(0.0);
        assert!(h.tx.is_none());
    }
}
