//! What plays on this PC, from Windows' media controls (the same source as the volume flyout).
//! Browsers are skipped unless the wearer allows them, because a browser tab can be anything.

use std::time::Duration;

use base64::Engine as _;
use nyamote_protocol::bridge::Track;
use tokio::sync::mpsc;

use super::Event;

const POLL: Duration = Duration::from_secs(3);
/// Covers larger than this are left out rather than sent over the link.
pub const MAX_COVER_BYTES: usize = 48 * 1024;

/// One media session as Windows reports it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Session {
    /// The app's id, e.g. `Spotify.exe` or a store app id.
    pub app: String,
    pub playing: bool,
    pub title: String,
    pub artist: String,
    /// Cover bytes and their content type.
    pub cover: Option<(Vec<u8>, String)>,
}

/// The media sessions, current one first, so tests can use a fake.
pub trait Source: Send + 'static {
    fn sessions(&mut self) -> Vec<Session>;
}

pub fn is_browser(app: &str) -> bool {
    let a = app.to_lowercase();
    ["chrome", "msedge", "firefox", "308046b0af4a39cb", "opera", "brave", "vivaldi", "arc.exe", "thebrowsercompany"]
        .iter()
        .any(|b| a.contains(b))
}

/// The track to show: the first playing session that is allowed and has a title.
pub fn pick(sessions: Vec<Session>, allow_browsers: bool) -> Option<Track> {
    let s = sessions.into_iter().find(|s| s.playing && !s.title.trim().is_empty() && (allow_browsers || !is_browser(&s.app)))?;
    let cover = s.cover.filter(|(b, _)| !b.is_empty() && b.len() <= MAX_COVER_BYTES).map(|(bytes, kind)| {
        let kind = if kind.starts_with("image/") { kind } else { "image/png".into() };
        format!("data:{kind};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))
    });
    let artist = Some(s.artist.trim().to_string()).filter(|a| !a.is_empty());
    Some(Track { title: s.title.trim().to_string(), artist, cover })
}

/// Polls the source and sends [`Event::Track`] on change, until the receiver is dropped.
pub async fn watch<S: Source>(source: S, allow_browsers: bool, tx: mpsc::UnboundedSender<Event>) {
    let source = std::sync::Arc::new(std::sync::Mutex::new(source));
    let mut last: Option<Option<Track>> = None;
    let mut tick = tokio::time::interval(POLL);
    loop {
        tick.tick().await;
        let src = source.clone();
        let Ok(sessions) = tokio::task::spawn_blocking(move || src.lock().map(|mut s| s.sessions()).unwrap_or_default()).await else {
            return;
        };
        let now = pick(sessions, allow_browsers);
        if last.as_ref() != Some(&now) {
            if tx.send(Event::Track(now.clone())).is_err() {
                return;
            }
            last = Some(now);
        }
        if tx.is_closed() {
            return;
        }
    }
}

#[cfg(windows)]
pub use win::System;

#[cfg(windows)]
mod win {
    use windows::core::Result;
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession as MediaSession,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlaybackStatus,
    };
    use windows::Storage::Streams::DataReader;

    use super::{Session, Source, MAX_COVER_BYTES};

    /// Windows' media sessions.
    #[derive(Default)]
    pub struct System {
        manager: Option<Manager>,
    }

    impl Source for System {
        fn sessions(&mut self) -> Vec<Session> {
            if self.manager.is_none() {
                self.manager = Manager::RequestAsync().and_then(|op| op.join()).ok();
            }
            let Some(m) = &self.manager else { return Vec::new() };
            let mut out = Vec::new();
            let current = m.GetCurrentSession().ok();
            if let Some(s) = &current {
                out.extend(read(s).ok());
            }
            let current_app = out.first().map(|s: &Session| s.app.clone());
            if let Ok(all) = m.GetSessions() {
                for s in all {
                    if let Ok(info) = read(&s) {
                        if Some(&info.app) != current_app.as_ref() {
                            out.push(info);
                        }
                    }
                }
            }
            out
        }
    }

    fn read(s: &MediaSession) -> Result<Session> {
        let app = s.SourceAppUserModelId()?.to_string();
        let playing = s.GetPlaybackInfo()?.PlaybackStatus()? == PlaybackStatus::Playing;
        let props = s.TryGetMediaPropertiesAsync()?.join()?;
        let cover = props.Thumbnail().ok().and_then(|t| cover(&t).ok().flatten());
        Ok(Session { app, playing, title: props.Title()?.to_string(), artist: props.Artist()?.to_string(), cover })
    }

    fn cover(r: &windows::Storage::Streams::IRandomAccessStreamReference) -> Result<Option<(Vec<u8>, String)>> {
        let stream = r.OpenReadAsync()?.join()?;
        let size = stream.Size()? as usize;
        if size == 0 || size > MAX_COVER_BYTES {
            return Ok(None);
        }
        let kind = stream.ContentType()?.to_string();
        let reader = DataReader::CreateDataReader(&stream)?;
        reader.LoadAsync(size as u32)?.join()?;
        let mut bytes = vec![0u8; size];
        reader.ReadBytes(&mut bytes)?;
        Ok(Some((bytes, kind)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(app: &str, playing: bool, title: &str) -> Session {
        Session { app: app.into(), playing, title: title.into(), artist: "Band".into(), cover: None }
    }

    #[test]
    fn skips_browsers_and_paused() {
        let list = vec![s("MSEdge", true, "Video"), s("Spotify.exe", false, "Paused"), s("Spotify.exe", true, "Song")];
        assert_eq!(pick(list.clone(), false).unwrap().title, "Song");
        assert_eq!(pick(list, true).unwrap().title, "Video");
        assert_eq!(pick(vec![s("308046B0AF4A39CB", true, "Fox")], false), None);
        assert_eq!(pick(vec![s("app", true, "  ")], true), None);
    }

    #[test]
    fn cover_is_capped() {
        let mut a = s("app", true, "Song");
        a.cover = Some((vec![1, 2, 3], "image/jpeg".into()));
        assert_eq!(pick(vec![a.clone()], false).unwrap().cover.unwrap(), "data:image/jpeg;base64,AQID");
        a.cover = Some((vec![0; MAX_COVER_BYTES + 1], "image/jpeg".into()));
        assert_eq!(pick(vec![a], false).unwrap().cover, None);
    }

    struct Fake(Vec<Vec<Session>>);
    impl Source for Fake {
        fn sessions(&mut self) -> Vec<Session> {
            if self.0.len() > 1 {
                self.0.remove(0)
            } else {
                self.0[0].clone()
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn sends_changes_only() {
        let fake = Fake(vec![vec![s("a", true, "One")], vec![s("a", true, "One")], vec![], vec![]]);
        let (tx, mut rx) = mpsc::unbounded_channel();
        let task = tokio::spawn(watch(fake, false, tx));
        let Some(Event::Track(Some(t))) = rx.recv().await else { panic!() };
        assert_eq!(t.title, "One");
        assert_eq!(rx.recv().await, Some(Event::Track(None)));
        tokio::time::sleep(POLL * 4).await;
        assert!(rx.try_recv().is_err());
        task.abort();
    }
}
