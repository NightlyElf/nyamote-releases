//! Register the bridge with SteamVR so it starts with SteamVR and shows in its app list.
//!
//! SteamVR keeps the app manifests it knows in `<steam>/config/appconfig.json` and the per-app
//! auto-launch switch in `<steam>/config/vrappconfig/<app key>.vrappconfig`. The Steam folder comes
//! from `%LOCALAPPDATA%\openvr\openvrpaths.vrpath`. SteamVR may rewrite these files while it runs,
//! so the change is safest with SteamVR closed; the wearer is told so.

use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context, Result};
use serde_json::{json, Value as Json};

pub const APP_KEY: &str = "nyamote.bridge";
const MANIFEST: &str = "nyamote.vrmanifest";

pub fn manifest(exe: &Path) -> Json {
    json!({
        "source": "builtin",
        "applications": [{
            "app_key": APP_KEY,
            "launch_type": "binary",
            "binary_path_windows": exe.to_string_lossy(),
            "arguments": "--minimized",
            "is_dashboard_overlay": true,
            "strings": { "en_us": { "name": "Nyamote Bridge", "description": "Shares your avatar with your Nyamote panels" } },
        }],
    })
}

/// `appconfig.json` with the manifest added (or removed). Other entries stay as they are.
pub fn edit_appconfig(mut config: Json, manifest: &Path, add: bool) -> Json {
    if !config.is_object() {
        config = json!({});
    }
    let path = manifest.to_string_lossy().to_string();
    let same = |v: &Json| v.as_str().is_some_and(|p| p.eq_ignore_ascii_case(&path));
    let list = config["manifest_paths"].as_array().cloned().unwrap_or_default();
    let mut list: Vec<Json> = list.into_iter().filter(|v| !same(v)).collect();
    if add {
        list.push(Json::String(path));
    }
    config["manifest_paths"] = Json::Array(list);
    config
}

/// The Steam `config` folder from `openvrpaths.vrpath`.
pub fn config_dir(vrpath: &Json) -> Option<PathBuf> {
    vrpath.get("config")?.as_array()?.iter().filter_map(Json::as_str).map(PathBuf::from).next()
}

pub fn default_vrpath() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("openvr").join("openvrpaths.vrpath"))
}

/// Register (or unregister) with SteamVR. `data_dir` holds our manifest; `vrpath` is usually
/// [`default_vrpath`].
pub fn set_registered(on: bool, exe: &Path, data_dir: &Path, vrpath: &Path) -> Result<()> {
    let text = std::fs::read_to_string(vrpath).map_err(|_| anyhow!("SteamVR is not installed (no {})", vrpath.display()))?;
    let config = config_dir(&serde_json::from_str(&text)?).ok_or_else(|| anyhow!("SteamVR's config folder is unknown"))?;
    let manifest_path = data_dir.join(MANIFEST);
    if on {
        std::fs::create_dir_all(data_dir)?;
        write_json(&manifest_path, &manifest(exe))?;
    }
    let appconfig = config.join("appconfig.json");
    let current = std::fs::read_to_string(&appconfig).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Json::Null);
    write_json(&appconfig, &edit_appconfig(current, &manifest_path, on)).context("appconfig.json")?;

    let auto = config.join("vrappconfig").join(format!("{APP_KEY}.vrappconfig"));
    if on {
        std::fs::create_dir_all(auto.parent().unwrap_or(&config))?;
        write_json(&auto, &json!({ "autolaunch": true }))?;
    } else {
        let _ = std::fs::remove_file(&auto);
        let _ = std::fs::remove_file(&manifest_path);
    }
    Ok(())
}

fn write_json(path: &Path, v: &Json) -> Result<()> {
    let tmp = path.with_extension("nyamote-tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(v)?)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appconfig_keeps_other_apps() {
        let m = Path::new("C:/data/nyamote.vrmanifest");
        let c = edit_appconfig(json!({"manifest_paths":["C:/other.vrmanifest"],"x":1}), m, true);
        assert_eq!(c["manifest_paths"], json!(["C:/other.vrmanifest", "C:/data/nyamote.vrmanifest"]));
        assert_eq!(c["x"], 1);
        let again = edit_appconfig(c, m, true);
        assert_eq!(again["manifest_paths"].as_array().unwrap().len(), 2, "no duplicates");
        let off = edit_appconfig(again, m, false);
        assert_eq!(off["manifest_paths"], json!(["C:/other.vrmanifest"]));
        assert_eq!(edit_appconfig(Json::Null, m, false)["manifest_paths"], json!([]));
    }

    #[test]
    fn registers_in_a_fake_steam() {
        let tmp = tempfile::tempdir().unwrap();
        let steam = tmp.path().join("steam").join("config");
        std::fs::create_dir_all(&steam).unwrap();
        let vrpath = tmp.path().join("openvrpaths.vrpath");
        std::fs::write(&vrpath, json!({"config": [steam.to_string_lossy()]}).to_string()).unwrap();
        let data = tmp.path().join("data");
        let exe = Path::new("C:/Program Files/Nyamote/nyamote-bridge.exe");

        set_registered(true, exe, &data, &vrpath).unwrap();
        let m: Json = serde_json::from_str(&std::fs::read_to_string(data.join(MANIFEST)).unwrap()).unwrap();
        assert_eq!(m["applications"][0]["app_key"], APP_KEY);
        assert_eq!(m["applications"][0]["arguments"], "--minimized");
        let ac: Json = serde_json::from_str(&std::fs::read_to_string(steam.join("appconfig.json")).unwrap()).unwrap();
        assert_eq!(ac["manifest_paths"].as_array().unwrap().len(), 1);
        assert!(steam.join("vrappconfig").join("nyamote.bridge.vrappconfig").exists());

        set_registered(false, exe, &data, &vrpath).unwrap();
        let ac: Json = serde_json::from_str(&std::fs::read_to_string(steam.join("appconfig.json")).unwrap()).unwrap();
        assert_eq!(ac["manifest_paths"], json!([]));
        assert!(!data.join(MANIFEST).exists());

        assert!(set_registered(true, exe, &data, &tmp.path().join("missing")).is_err());
    }
}
