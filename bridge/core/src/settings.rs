//! What the bridge remembers between runs, as one JSON file in the app's data folder.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

const FILE: &str = "bridge.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Settings {
    /// The Nyamote server, e.g. `https://nyamote.example`.
    pub server_url: Option<String>,
    /// The device token from pairing. Only its hash is stored on the server. Sealed on disk
    /// (see [`crate::secret`]).
    #[serde(with = "crate::secret::opt", skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    /// The account's display name, shown before the first connection.
    pub user: Option<String>,
    /// Safety mode survives restarts.
    pub safe_mode: bool,
    /// Start hidden in the tray, apart from starting with Windows.
    pub start_in_tray: bool,
    /// Closing the window quits the bridge. Off (the default): it keeps running in the tray.
    pub quit_on_close: bool,
    /// Integrations page. The OpenShock token inside is sealed too.
    pub integrations: crate::integrations::IntegrationSettings,
}

impl Settings {
    pub fn path(dir: &Path) -> PathBuf {
        dir.join(FILE)
    }

    /// Missing or unreadable settings start fresh. A token stored in plain text by an older version
    /// is sealed and written back at once.
    pub fn load(dir: &Path) -> Self {
        let Ok(text) = std::fs::read_to_string(Self::path(dir)) else { return Self::default() };
        let mut settings: Self = match serde_json::from_str(&text) {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!("settings unreadable: {e}");
                return Self::default();
            }
        };
        // Speech recognition was a part of the pregnancy's speech test before it had its own switch.
        let i = &mut settings.integrations;
        if i.adult.pregnancy.speech.enabled && !has_voice(&text) {
            i.speech = crate::integrations::VoiceSettings { enabled: true, lang: i.adult.pregnancy.speech.lang, second: None };
        }
        if has_plain_secret(&text) {
            match settings.save(dir) {
                Ok(()) => tracing::info!("secrets in the settings file are now sealed"),
                Err(e) => tracing::warn!("could not seal the settings file: {e}"),
            }
        }
        settings
    }

    /// Write to a temporary file, then rename, so a crash never leaves half a file.
    pub fn save(&self, dir: &Path) -> Result<()> {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        let tmp = dir.join(format!("{FILE}.tmp"));
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        // Elsewhere than Windows the secrets are not sealed for the user, so only the user may read the file.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
        }
        std::fs::rename(&tmp, Self::path(dir))?;
        Ok(())
    }

    pub fn paired(&self) -> bool {
        self.server_url.is_some() && self.token.is_some()
    }
}

fn has_voice(text: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(text).is_ok_and(|v| v.pointer("/integrations/speech").is_some())
}

/// Whether the file still holds a secret written in plain text by an older version.
fn has_plain_secret(text: &str) -> bool {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else { return false };
    ["/token", "/integrations/adult/openshock/token"]
        .iter()
        .any(|p| v.pointer(p).and_then(|t| t.as_str()).is_some_and(|t| !crate::secret::is_sealed(t)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path().join("nested");
        assert_eq!(Settings::load(&dir), Settings::default());
        let s = Settings {
            server_url: Some("https://x".into()),
            token: Some("tok-round-trip".into()),
            user: Some("wearer".into()),
            safe_mode: true,
            ..Settings::default()
        };
        s.save(&dir).unwrap();
        assert_eq!(Settings::load(&dir), s);
        assert!(s.paired());
        let raw = std::fs::read_to_string(Settings::path(&dir)).unwrap();
        assert!(!raw.contains("tok-round-trip"), "token is sealed on disk: {raw}");
        std::fs::write(Settings::path(&dir), "{broken").unwrap();
        assert_eq!(Settings::load(&dir), Settings::default());
    }

    #[test]
    fn plain_token_is_migrated() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            Settings::path(dir.path()),
            r#"{"server_url":"https://x","token":"plain-token-abc","user":"wearer","safe_mode":false}"#,
        )
        .unwrap();
        let s = Settings::load(dir.path());
        assert_eq!(s.token.as_deref(), Some("plain-token-abc"));
        let raw = std::fs::read_to_string(Settings::path(dir.path())).unwrap();
        assert!(!raw.contains("plain-token-abc"), "{raw}");
        assert_eq!(Settings::load(dir.path()), s);
    }

    #[test]
    fn the_speech_test_stays_on_in_its_language() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(Settings::path(dir.path()), r#"{"integrations":{"adult":{"pregnancy":{"speech":{"enabled":true,"lang":"de"}}}}}"#).unwrap();
        let mut s = Settings::load(dir.path());
        assert!(s.integrations.speech.enabled && s.integrations.speech.lang == crate::speech::Lang::De);
        s.integrations.speech.enabled = false;
        s.save(dir.path()).unwrap();
        assert!(!Settings::load(dir.path()).integrations.speech.enabled, "turned off later stays off");
    }

    #[test]
    fn openshock_token_is_sealed() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            Settings::path(dir.path()),
            r#"{"integrations":{"adult":{"confirmed_at":"2026-01-01T00:00:00Z","openshock":{"enabled":true,"token":"os-plain-secret"}}}}"#,
        )
        .unwrap();
        let s = Settings::load(dir.path());
        assert_eq!(s.integrations.adult.openshock.token.as_deref(), Some("os-plain-secret"));
        assert!(s.integrations.openshock_on());
        let raw = std::fs::read_to_string(Settings::path(dir.path())).unwrap();
        assert!(!raw.contains("os-plain-secret"), "{raw}");
        assert!(!serde_json::to_string(&s.integrations.redacted()).unwrap().contains("os-plain-secret"));
    }
}
