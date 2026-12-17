//! What plays on this PC, from Windows' media controls (the same source as the volume flyout).
//! Browsers are skipped unless the wearer allows them, because a browser tab can be anything.

use std::time::Duration;

use base64::Engine as _;
use nyamote_protocol::bridge::Track;
use tokio::sync::mpsc;

use super::Event;

const POLL: Duration = Duration::from_secs(3);
/// Covers larger than this are shrunk (see [`fit_cover`]) before they are sent over the link.
pub const MAX_COVER_BYTES: usize = 48 * 1024;
/// Covers read from Windows larger than this are not read at all.
pub const MAX_COVER_READ: usize = 8 * 1024 * 1024;
/// The side of a shrunk cover in pixels; the panel shows it at 48 to 96.
const COVER_SIDE: u32 = 192;

/// A cover small enough to send: kept as is when it is a small JPEG or PNG, otherwise decoded,
/// shrunk to [`COVER_SIDE`] and saved as JPEG. None if it is not an image.
pub fn fit_cover(bytes: Vec<u8>, kind: &str) -> Option<(Vec<u8>, String)> {
    if bytes.is_empty() {
        return None;
    }
    if bytes.len() <= MAX_COVER_BYTES && (kind == "image/jpeg" || kind == "image/png") {
        return Some((bytes, kind.to_string()));
    }
    let img = image::load_from_memory(&bytes).ok()?;
    let img = img.thumbnail(COVER_SIDE, COVER_SIDE).to_rgb8();
    for quality in [85, 70, 50] {
        let mut out = Vec::new();
        let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality);
        img.write_with_encoder(enc).ok()?;
        if out.len() <= MAX_COVER_BYTES {
            return Some((out, "image/jpeg".into()));
        }
    }
    None
}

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
    ["chrome", "chromium", "msedge", "firefox", "308046b0af4a39cb", "opera", "brave", "vivaldi", "arc.exe", "thebrowsercompany"]
        .iter()
        .any(|b| a.contains(b))
}

pub fn is_spotify(app: &str) -> bool {
    app.to_lowercase().contains("spotify")
}

/// The track to show: the first playing session that is allowed and has a title. `allow` is
/// (browsers, Spotify).
pub fn pick(sessions: Vec<Session>, (allow_browsers, allow_spotify): (bool, bool)) -> Option<Track> {
    let allowed = |s: &Session| (allow_browsers || !is_browser(&s.app)) && (allow_spotify || !is_spotify(&s.app));
    let s = sessions.into_iter().find(|s| s.playing && !s.title.trim().is_empty() && allowed(s))?;
    let cover = s.cover.filter(|(b, _)| !b.is_empty() && b.len() <= MAX_COVER_BYTES).map(|(bytes, kind)| {
        let kind = if kind.starts_with("image/") { kind } else { "image/png".into() };
        format!("data:{kind};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))
    });
    let artist = Some(s.artist.trim().to_string()).filter(|a| !a.is_empty());
    Some(Track { title: s.title.trim().to_string(), artist, cover })
}

/// Polls the source and sends [`Event::Track`] on change, until the receiver is dropped.
pub async fn watch<S: Source>(source: S, allow: (bool, bool), tx: mpsc::UnboundedSender<Event>) {
    let source = std::sync::Arc::new(std::sync::Mutex::new(source));
    let mut last: Option<Option<Track>> = None;
    let mut tick = tokio::time::interval(POLL);
    loop {
        tick.tick().await;
        let src = source.clone();
        let Ok(sessions) = tokio::task::spawn_blocking(move || src.lock().map(|mut s| s.sessions()).unwrap_or_default()).await else {
            return;
        };
        let now = pick(sessions, allow);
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
#[cfg(target_os = "linux")]
pub use linux::System;

/// Linux media players, read over MPRIS (D-Bus). The app is the player's bus name, such as
/// `org.mpris.MediaPlayer2.spotify` or `org.mpris.MediaPlayer2.firefox.instance_1_23`. Covers are read only
/// from local files: a cover the player links on the web is not downloaded.
#[cfg(target_os = "linux")]
mod linux {
    use mpris::{PlaybackStatus, PlayerFinder};

    use super::{Session, Source, MAX_COVER_READ};

    #[derive(Default)]
    pub struct System;

    impl Source for System {
        fn sessions(&mut self) -> Vec<Session> {
            let Ok(finder) = PlayerFinder::new() else { return Vec::new() };
            let Ok(players) = finder.find_all() else { return Vec::new() };
            let mut out: Vec<Session> = players
                .iter()
                .filter_map(|p| {
                    let meta = p.get_metadata().ok()?;
                    let cover = meta.art_url().and_then(cover);
                    Some(Session {
                        app: p.bus_name().to_string(),
                        playing: p.get_playback_status().ok()? == PlaybackStatus::Playing,
                        title: meta.title().unwrap_or_default().to_string(),
                        artist: meta.artists().map(|a| a.join(", ")).unwrap_or_default(),
                        cover,
                    })
                })
                .collect();
            // Playing players first, like Windows' current session.
            out.sort_by_key(|s| !s.playing);
            out
        }
    }

    fn cover(url: &str) -> Option<(Vec<u8>, String)> {
        let path = url.strip_prefix("file://")?;
        let path = percent_decode(path);
        let meta = std::fs::metadata(&path).ok()?;
        if meta.len() == 0 || meta.len() as usize > MAX_COVER_READ {
            return None;
        }
        let bytes = std::fs::read(&path).ok()?;
        let kind = if bytes.starts_with(&[0x89, b'P', b'N', b'G']) { "image/png" } else { "image/jpeg" };
        super::fit_cover(bytes, kind)
    }

    /// `%20` and friends in a file URL.
    fn percent_decode(s: &str) -> String {
        let b = s.as_bytes();
        let mut out = Vec::with_capacity(b.len());
        let mut i = 0;
        while i < b.len() {
            if b[i] == b'%' && i + 2 < b.len() {
                let hex = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok());
                if let Some(v) = hex {
                    out.push(v);
                    i += 3;
                    continue;
                }
            }
            out.push(b[i]);
            i += 1;
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    #[cfg(test)]
    #[test]
    fn decodes_file_urls() {
        assert_eq!(percent_decode("/home/a%20b/c%C3%A9.png"), "/home/a b/cé.png");
        assert_eq!(percent_decode("/x%2"), "/x%2");
    }
}

#[cfg(windows)]
mod win {
    use windows::core::Result;
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession as MediaSession,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlaybackStatus,
    };
    use windows::Storage::Streams::DataReader;

    use super::{Session, Source, MAX_COVER_READ};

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
        if size == 0 || size > MAX_COVER_READ {
            return Ok(None);
        }
        let kind = stream.ContentType()?.to_string();
        let reader = DataReader::CreateDataReader(&stream)?;
        reader.LoadAsync(size as u32)?.join()?;
        let mut bytes = vec![0u8; size];
        reader.ReadBytes(&mut bytes)?;
        Ok(super::fit_cover(bytes, &kind))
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
        assert_eq!(pick(list.clone(), (false, true)).unwrap().title, "Song");
        assert_eq!(pick(list.clone(), (true, true)).unwrap().title, "Video");
        assert_eq!(pick(list, (false, false)), None, "Spotify off");
        assert_eq!(pick(vec![s("308046B0AF4A39CB", true, "Fox")], (false, true)), None);
        assert_eq!(pick(vec![s("app", true, "  ")], (true, true)), None);
    }

    #[test]
    fn big_covers_are_shrunk_to_jpeg() {
        let img = image::RgbImage::from_fn(1200, 1200, |x, y| image::Rgb([(x * 7 % 256) as u8, (y * 13 % 256) as u8, ((x ^ y) % 256) as u8]));
        let mut png = Vec::new();
        image::DynamicImage::ImageRgb8(img).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        assert!(png.len() > MAX_COVER_BYTES);
        let (bytes, kind) = fit_cover(png, "image/png").unwrap();
        assert_eq!(kind, "image/jpeg");
        assert!(bytes.len() <= MAX_COVER_BYTES);
        let back = image::load_from_memory(&bytes).unwrap();
        assert_eq!((back.width(), back.height()), (COVER_SIDE, COVER_SIDE));
        // Small JPEGs pass unchanged; anything that is not an image is dropped.
        assert_eq!(fit_cover(vec![1, 2, 3], "image/jpeg").unwrap().0, vec![1, 2, 3]);
        assert_eq!(fit_cover(vec![1, 2, 3], "text/html"), None);
    }

    #[test]
    fn cover_is_capped() {
        let mut a = s("app", true, "Song");
        a.cover = Some((vec![1, 2, 3], "image/jpeg".into()));
        assert_eq!(pick(vec![a.clone()], (false, true)).unwrap().cover.unwrap(), "data:image/jpeg;base64,AQID");
        a.cover = Some((vec![0; MAX_COVER_BYTES + 1], "image/jpeg".into()));
        assert_eq!(pick(vec![a], (false, true)).unwrap().cover, None);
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
        let task = tokio::spawn(watch(fake, (false, true), tx));
        let Some(Event::Track(Some(t))) = rx.recv().await else { panic!() };
        assert_eq!(t.title, "One");
        assert_eq!(rx.recv().await, Some(Event::Track(None)));
        tokio::time::sleep(POLL * 4).await;
        assert!(rx.try_recv().is_err());
        task.abort();
    }
}
