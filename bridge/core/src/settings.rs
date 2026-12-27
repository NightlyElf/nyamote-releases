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

    /// Missing settings start fresh. Unreadable ones are kept beside it, and the pairing and Safety mode stay when
    /// only the integrations can't be read, for example after going back to an older version. A token stored in plain text by an older version
    /// is sealed and written back at once.
    pub fn load(dir: &Path) -> Self {
        let Ok(text) = std::fs::read_to_string(Self::path(dir)) else { return Self::default() };
        let mut settings: Self = match serde_json::from_str(&text) {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!("settings unreadable: {e}");
                let _ = std::fs::copy(Self::path(dir), Self::path(dir).with_extension("broken.json"));
                let Ok(serde_json::Value::Object(mut all)) = serde_json::from_str(&text) else { return Self::default() };
                all.remove("integrations");
                return serde_json::from_value(all.into()).unwrap_or_default();
            }
        };
        let i = &mut settings.integrations;
        voice_moved(i, &text);
        // The lines in the chatbox worked on their own before the chatbox had its own switch.
        let plan = &i.adult.pregnancy.plan;
        if (i.adult.sps.chatbox || plan.chat_events || plan.chat_week) && !has(&text, "/integrations/chatbox") {
            i.chatbox.enabled = true;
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

/// Listening for "I'm cumming" was a part of Pregnancy until 0.28. It goes on for everything that used it, for wearers who
/// had it on; for anyone else nothing is switched on. What they agreed to one by one stays exactly as it was.
fn voice_moved(i: &mut crate::integrations::IntegrationSettings, text: &str) {
    const OLD: &str = "/integrations/adult/pregnancy/speech";
    if has(text, "/integrations/speech/cum") {
        return;
    }
    let old = at(text, OLD).and_then(|v| serde_json::from_value::<crate::speech::SpeechSettings>(v).ok()).unwrap_or_default();
    // Speech recognition had no switch of its own before that.
    if old.enabled && !has(text, "/integrations/speech") {
        i.speech.enabled = true;
        i.speech.lang = at(text, &format!("{OLD}/lang")).and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
    }
    // It listened only while Pregnancy was on.
    let on = old.enabled && i.adult.pregnancy.enabled;
    let effect = at(text, "/integrations/adult/sps/effect/voice").and_then(|v| v.as_bool()).unwrap_or(true);
    i.speech.cum = crate::speech::SpeechSettings { enabled: on, ..old };
    (i.adult.pregnancy.voice, i.adult.sps.voice, i.adult.sps.effect.voice) = (on, on, on && effect);
}

/// Whether the file says anything about this; an older version's doesn't.
fn has(text: &str, path: &str) -> bool {
    at(text, path).is_some()
}

fn at(text: &str, path: &str) -> Option<serde_json::Value> {
    serde_json::from_str::<serde_json::Value>(text).ok()?.pointer(path).cloned()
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
        assert_eq!(std::fs::read_to_string(dir.join("bridge.broken.json")).unwrap(), "{broken");
    }

    #[test]
    fn an_unreadable_integration_keeps_the_pairing_and_safety_mode() {
        let dir = tempfile::tempdir().unwrap();
        let text = r#"{"server_url":"https://x","token":"abc","safe_mode":true,"integrations":{"speech":{"lang":"klingon"}}}"#;
        std::fs::write(Settings::path(dir.path()), text).unwrap();
        let s = Settings::load(dir.path());
        assert!(s.paired() && s.safe_mode);
        assert_eq!(s.integrations, Default::default());
        assert!(dir.path().join("bridge.broken.json").exists());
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
        let raw: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(Settings::path(dir.path())).unwrap()).unwrap();
        assert!(raw.pointer("/integrations/adult/pregnancy/speech/lang").is_none(), "the language is only in one place");
        assert!(!Settings::load(dir.path()).integrations.speech.enabled, "turned off later stays off");
    }

    fn load(text: &str) -> (tempfile::TempDir, crate::integrations::IntegrationSettings) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(Settings::path(dir.path()), text).unwrap();
        let s = Settings::load(dir.path()).integrations;
        (dir, s)
    }

    #[test]
    fn cumming_recognition_moves_as_it_was() {
        let file = |on: bool, preg: bool, effect: &str| {
            format!(r#"{{"integrations":{{"speech":{{"enabled":true,"lang":"fr"}},"adult":{{"pregnancy":{{"enabled":{preg},"speech":{{"enabled":{on},"mic":true,"plug":true,"counts":true,"count":["voilà"]}}}},"sps":{{"enabled":true,"effect":{{"on":true{effect}}}}}}}}}}}"#)
        };
        let uses = |i: &crate::integrations::IntegrationSettings| (i.speech.cum.enabled, i.adult.pregnancy.voice, i.adult.sps.voice, i.adult.sps.effect.voice);
        let (dir, i) = load(&file(true, true, ""));
        assert_eq!(uses(&i), (true, true, true, true));
        assert!(i.speech.cum.mic && i.speech.cum.plug && i.speech.cum.counts && i.speech.cum.count == ["voilà"]);
        assert_eq!(i.speech.lang, crate::speech::Lang::Fr);
        // Once: what the wearer turns off afterwards stays off.
        let mut s = Settings::load(dir.path());
        s.integrations.adult.sps.voice = false;
        s.save(dir.path()).unwrap();
        assert_eq!(Settings::load(dir.path()), s);

        assert_eq!(uses(&load(&file(true, true, r#","voice":false"#)).1), (true, true, true, false), "the effect had its own switch");
        for (on, preg) in [(false, true), (true, false), (false, false)] {
            let (_dir, i) = load(&file(on, preg, r#","voice":true"#));
            assert_eq!(uses(&i), (false, false, false, false), "it never listened");
            assert!(i.speech.cum.counts && i.speech.cum.plug, "what they agreed to is still known");
        }
        // Nobody agreed to these yet.
        let (_dir, i) = load(r#"{"integrations":{"adult":{"pregnancy":{"enabled":true,"speech":{"enabled":true,"mic":true}}}}}"#);
        assert!(i.speech.cum.enabled && !i.speech.cum.plug && !i.speech.cum.counts);
        assert_eq!(uses(&load(r#"{"safe_mode":true}"#).1), (false, false, false, false));
    }

    #[test]
    fn choices_that_are_gone_are_no_problem() {
        let dir = tempfile::tempdir().unwrap();
        let text = r#"{"safe_mode":true,"integrations":{"height":{"enabled":true,"system":"jackal"},"robot":{"enabled":true,"everywhere":true}}}"#;
        std::fs::write(Settings::path(dir.path()), text).unwrap();
        let s = Settings::load(dir.path());
        assert!(s.safe_mode && s.integrations.height.enabled && s.integrations.robot.enabled);
        assert!(!dir.path().join("bridge.broken.json").exists());
    }

    #[test]
    fn chatbox_lines_that_were_on_stay_on() {
        for (adult, on) in [(r#""sps":{"chatbox":true}"#, true), (r#""pregnancy":{"plan":{"chat_week":true}}"#, true), (r#""sps":{"enabled":true}"#, false)] {
            let dir = tempfile::tempdir().unwrap();
            std::fs::write(Settings::path(dir.path()), format!(r#"{{"integrations":{{"adult":{{{adult}}}}}}}"#)).unwrap();
            let mut s = Settings::load(dir.path());
            assert_eq!(s.integrations.chatbox.enabled, on, "{adult}");
            s.integrations.chatbox.enabled = false;
            s.save(dir.path()).unwrap();
            assert!(!Settings::load(dir.path()).integrations.chatbox.enabled, "turned off later stays off");
        }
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
