//! Where things are on Windows and on Linux.
//!
//! On Linux, VRChat runs under Steam's Proton, so its files sit inside the Proton prefix of app 438100
//! in whichever Steam library holds the game.

use std::path::{Path, PathBuf};

/// VRChat's Steam app id.
#[cfg(not(windows))]
const VRCHAT_APP: &str = "438100";

/// `…\AppData\LocalLow\VRChat\VRChat`: the logs, and the `OSC` folder with one file per avatar.
pub fn vrchat_data_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let base = std::env::var_os("USERPROFILE")?;
        Some(local_low(Path::new(&base)))
    }
    #[cfg(not(windows))]
    {
        let home = PathBuf::from(std::env::var_os("HOME")?);
        let found = steam_libraries(&home).into_iter().map(|lib| proton_vrchat_dir(&lib)).find(|d| d.is_dir());
        // Before VRChat has run once, point at the usual place so it is picked up later.
        Some(found.unwrap_or_else(|| proton_vrchat_dir(&home.join(".local/share/Steam"))))
    }
}

fn local_low(user: &Path) -> PathBuf {
    user.join("AppData").join("LocalLow").join("VRChat").join("VRChat")
}

/// VRChat's data folder inside the Proton prefix of a Steam library.
#[cfg(not(windows))]
fn proton_vrchat_dir(library: &Path) -> PathBuf {
    local_low(&library.join("steamapps/compatdata").join(VRCHAT_APP).join("pfx/drive_c/users/steamuser"))
}

/// The Steam libraries on this PC: the Steam roots (native and Flatpak) and the folders their
/// `libraryfolders.vdf` lists.
#[cfg(not(windows))]
fn steam_libraries(home: &Path) -> Vec<PathBuf> {
    let roots = [".steam/steam", ".local/share/Steam", ".var/app/com.valvesoftware.Steam/.local/share/Steam"];
    let mut out: Vec<PathBuf> = Vec::new();
    for root in roots.iter().map(|r| home.join(r)) {
        let vdf = std::fs::read_to_string(root.join("steamapps/libraryfolders.vdf")).unwrap_or_default();
        for lib in std::iter::once(root.clone()).chain(library_paths(&vdf)) {
            let key = std::fs::canonicalize(&lib).unwrap_or_else(|_| lib.clone());
            if !out.iter().any(|o| std::fs::canonicalize(o).unwrap_or_else(|_| o.clone()) == key) {
                out.push(lib);
            }
        }
    }
    out
}

/// The `"path"` values of a `libraryfolders.vdf`.
#[cfg_attr(windows, allow(dead_code))]
fn library_paths(vdf: &str) -> Vec<PathBuf> {
    vdf.lines()
        .filter_map(|line| {
            let mut parts = line.split('"').filter(|p| !p.trim().is_empty());
            (parts.next()? == "path").then(|| parts.next().map(|p| PathBuf::from(p.replace("\\\\", "\\"))))?
        })
        .collect()
}

/// SteamVR's `openvrpaths.vrpath`, which names its config folder.
pub fn openvr_paths() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("openvr").join("openvrpaths.vrpath"))
    }
    #[cfg(not(windows))]
    {
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
        Some(config.join("openvr").join("openvrpaths.vrpath"))
    }
}

/// The program SteamVR should start: the AppImage itself when run from one, not its temporary mount.
pub fn launch_path() -> std::io::Result<PathBuf> {
    #[cfg(not(windows))]
    if let Some(image) = std::env::var_os("APPIMAGE") {
        return Ok(PathBuf::from(image));
    }
    std::env::current_exe()
}

/// Write a PNG the window drew, given as base64, under a name nothing has yet.
pub fn save_png(dir: &std::path::Path, name: &str, base64: &str) -> std::io::Result<PathBuf> {
    use base64::Engine as _;
    use std::io::{Error, ErrorKind, Write};
    const MOST: usize = 20 << 20;
    if base64.len() > MOST {
        return Err(Error::new(ErrorKind::InvalidData, "too big"));
    }
    let bytes = base64::engine::general_purpose::STANDARD.decode(base64).map_err(|e| Error::new(ErrorKind::InvalidData, e))?;
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(Error::new(ErrorKind::InvalidData, "not a picture"));
    }
    std::fs::create_dir_all(dir)?;
    for n in 1..10_000 {
        let path = dir.join(format!("{name}-{n}.png"));
        match std::fs::File::create_new(&path) {
            Ok(mut f) => return f.write_all(&bytes).map(|()| path),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(ErrorKind::AlreadyExists.into())
}

fn is_web(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

/// Open a web address in the default browser. Anything else is refused: the system would start a file.
pub fn open_url(url: &str) -> std::io::Result<()> {
    if !is_web(url) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "not a web address"));
    }
    #[cfg(windows)]
    let program = "explorer";
    #[cfg(not(windows))]
    let program = "xdg-open";
    std::process::Command::new(program).arg(url).spawn().map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_addresses_are_opened() {
        assert!(is_web("https://nyamote.example/admin") && is_web("http://127.0.0.1:2290/p/x"));
        for bad in ["", "C:\\Windows\\System32\\calc.exe", "\\\\pc\\share\\x.exe", "file:///C:/x.exe", "ms-settings:", " https://a"] {
            assert!(!is_web(bad) && open_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn reads_library_folders() {
        let vdf = r#""libraryfolders"
{
	"0"
	{
		"path"		"/home/elf/.local/share/Steam"
		"label"		""
		"apps"
		{
			"438100"		"123"
		}
	}
	"1"
	{
		"path"		"/mnt/games/SteamLibrary"
	}
}"#;
        assert_eq!(library_paths(vdf), [PathBuf::from("/home/elf/.local/share/Steam"), PathBuf::from("/mnt/games/SteamLibrary")]);
        assert!(library_paths("nonsense").is_empty());
    }

    #[cfg(not(windows))]
    #[test]
    fn finds_vrchat_in_a_second_library() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let root = home.join(".local/share/Steam");
        let lib = home.join("games");
        std::fs::create_dir_all(root.join("steamapps")).unwrap();
        std::fs::write(root.join("steamapps/libraryfolders.vdf"), format!("\"path\" \"{}\"\n", lib.display())).unwrap();
        std::fs::create_dir_all(proton_vrchat_dir(&lib)).unwrap();
        let libs = steam_libraries(home);
        assert!(libs.iter().map(|l| proton_vrchat_dir(l)).any(|d| d.is_dir()));
        assert!(proton_vrchat_dir(&lib).ends_with("drive_c/users/steamuser/AppData/LocalLow/VRChat/VRChat"));
    }

    #[test]
    fn cards_get_a_name_of_their_own() {
        use base64::Engine as _;
        let dir = tempfile::tempdir().unwrap();
        let png = base64::engine::general_purpose::STANDARD.encode(b"\x89PNG\r\n\x1a\nxyz");
        let a = save_png(&dir.path().join("Nyamote"), "card", &png).unwrap();
        let b = save_png(&dir.path().join("Nyamote"), "card", &png).unwrap();
        assert!(a != b && a.exists() && b.exists());
        assert!(save_png(dir.path(), "card", "aGk=").is_err() && save_png(dir.path(), "card", "%").is_err());
    }
}
