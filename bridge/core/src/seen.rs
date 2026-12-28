//! What each avatar looked like when it was last worn, so the Body page can show it any time. Kept on this PC only.

use std::collections::BTreeMap;
use std::path::Path;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use nyamote_protocol::ParamInfo;

use crate::shape::{Build, PartSize};

/// The ones worn longest ago go first.
const MAX: usize = 50;

/// One avatar, as it was last worn. What belongs to the wearer, such as who is inside, is kept elsewhere.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Seen {
    pub name: String,
    /// When it was last worn, in unix ms.
    pub at: i64,
    /// Its eye height, in metres.
    pub tall: Option<f32>,
    pub shape: Vec<PartSize>,
    pub arousal: Option<u8>,
    /// What it has, by its plugs, sockets and sliders.
    pub found: Build,
    /// The plugs that are a cock, by name.
    pub cocks: Vec<String>,
    /// How many of them were on.
    pub cocks_on: usize,
    /// How far along it was, in tenths of a week, when the bridge doesn't run the pregnancy itself.
    pub week10: Option<u16>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Book {
    pub avatars: BTreeMap<String, Seen>,
}

/// The avatar worn last, as VRChat described it, without values. In its own file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LastAvatar {
    pub id: String,
    pub name: Option<String>,
    pub params: Vec<ParamInfo>,
}

impl LastAvatar {
    pub fn load(path: &Path) -> Option<Self> {
        read(path)
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        write(self, path)
    }
}

fn read<T: DeserializeOwned>(path: &Path) -> Option<T> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text)
        .inspect_err(|e| {
            tracing::warn!("{} is unreadable: {e}", path.display());
            // Keep what is there for a look, instead of writing over it.
            let _ = std::fs::rename(path, path.with_extension("broken.json"));
        })
        .ok()
}

fn write(what: &impl Serialize, path: &Path) -> anyhow::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec(what)?)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
    }
    std::fs::rename(&tmp, path)?;
    Ok(())
}

impl Book {
    pub fn load(path: &Path) -> Self {
        let mut b: Self = read(path).unwrap_or_default();
        for s in b.avatars.values_mut() {
            s.tall = s.tall.filter(|m| m.is_finite() && *m > 0.0);
            s.arousal = s.arousal.map(|p| p.min(100));
            s.week10 = s.week10.map(|w| w.min(400));
            s.shape.iter_mut().for_each(|p| p.pct = p.pct.min(100));
        }
        b.trim();
        b
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        write(self, path)
    }

    /// Room for the newest ones only.
    pub fn trim(&mut self) {
        while self.avatars.len() > MAX {
            let Some(id) = self.avatars.iter().min_by_key(|(_, s)| s.at).map(|(id, _)| id.clone()) else { return };
            self.avatars.remove(&id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kept_between_runs_and_the_oldest_go_first() {
        let dir = std::env::temp_dir().join(format!("nyamote-seen-{}", std::process::id()));
        let f = dir.join("bodies.json");
        let mut b = Book::default();
        for n in 0..60 {
            b.avatars.insert(format!("avtr_{n}"), Seen { name: "Fox".into(), at: n, tall: Some(1.5), ..Seen::default() });
        }
        b.trim();
        assert_eq!((b.avatars.len(), b.avatars.contains_key("avtr_9"), b.avatars.contains_key("avtr_10")), (50, false, true));
        b.save(&f).unwrap();
        assert_eq!(Book::load(&f), b);
        // Broken: put aside, and it starts again.
        std::fs::write(&f, "{").unwrap();
        assert_eq!(Book::load(&f), Book::default());
        assert!(dir.join("bodies.broken.json").exists());
        std::fs::write(&f, r#"{"avatars":{"a":{"tall":-1,"arousal":200,"shape":[{"part":"belly","slider":"x","pct":255}]}}}"#).unwrap();
        let a = Book::load(&f).avatars["a"].clone();
        assert_eq!((a.tall, a.arousal, a.shape[0].pct), (None, Some(100), 100));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_last_avatar_is_kept_between_runs() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("last-avatar.json");
        assert_eq!(LastAvatar::load(&f), None);
        let a = LastAvatar { id: "avtr_1".into(), name: Some("Fox".into()), params: vec![ParamInfo { name: "Hat".into(), kind: nyamote_protocol::ParamKind::Bool, value: None, access: nyamote_protocol::Access::ReadWrite }] };
        a.save(&f).unwrap();
        assert_eq!(LastAvatar::load(&f), Some(a));
        std::fs::write(&f, "{").unwrap();
        assert_eq!(LastAvatar::load(&f), None);
        assert!(dir.path().join("last-avatar.broken.json").exists());
    }
}
