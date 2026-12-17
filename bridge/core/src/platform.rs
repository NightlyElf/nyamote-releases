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

/// Open a web address in the default browser. Callers pass only fixed or checked addresses.
pub fn open_url(url: &str) -> std::io::Result<()> {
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
}
