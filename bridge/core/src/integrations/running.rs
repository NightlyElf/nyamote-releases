//! The integration tasks that run now, started and stopped as the settings change.

use std::path::PathBuf;

use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use super::coyote::EstimCmd;
use super::locks::{self, LockCmd, LockService};
use super::openshock::ShockCmd;
use super::toys::ToyCmd;
use super::vest::{self, VestCmd, VestKind, VestLink};
use super::{apps, coyote, heart_rate, hyperate, lovense, music, openshock, oyasumi, pishock, procs, pulsoid, toys, xsoverlay, Event, HrSource, IntegrationSettings, ToySource, XsOverlaySettings};
use crate::engine::UiEvent;
use crate::speech::caption::CaptionListener;
use crate::speech::size::{SizeListener, Want as SizeWant};
use crate::speech::teach::TeachListener;
use crate::speech::{pack, Lang, Listener, Pack, SpeechEvent, SpeechSettings, State as SpeechState};

/// A task that ends when its sender is dropped (so it can stop its devices first).
struct Feed<T, K> {
    key: K,
    tx: mpsc::UnboundedSender<T>,
}

/// A task that is simply aborted.
struct Task<K> {
    key: K,
    handle: JoinHandle<()>,
}

impl<K> Drop for Task<K> {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

pub struct Running {
    events: mpsc::UnboundedSender<Event>,
    apps: Option<Task<()>>,
    sleep: Option<Task<()>>,
    music: Option<Task<(bool, bool)>>,
    heart: Option<Task<(HrSource, String, String)>>,
    shock: Option<Feed<ShockCmd, (String, String)>>,
    pishock: Option<Feed<ShockCmd, (pishock::Account, std::collections::BTreeMap<String, String>)>>,
    intiface: Option<Feed<ToyCmd, String>>,
    lovense: Option<Feed<ToyCmd, String>>,
    coyote: Option<Feed<EstimCmd, ()>>,
    vest: Option<Feed<VestCmd, (VestKind, String)>>,
    chaster: Option<Feed<LockCmd, String>>,
    emlalock: Option<Feed<LockCmd, (String, String)>>,
    xs: Option<xsoverlay::Notifier>,
    xs_settings: XsOverlaySettings,
    /// Where the speech recogniser and its language packs are; `None`: nothing ever listens.
    speech_dir: Option<PathBuf>,
    speech: Option<(SpeechSettings, Listener)>,
    speech_near: bool,
    /// The voice control of the height.
    size: Option<(SizeWant, Option<SizeListener>)>,
    /// The languages whose packs the window was told about.
    langs: Vec<Lang>,
    /// Languages the voice control of the height was started without.
    size_missing: Vec<Lang>,
    /// The live captions: language, microphone open, and the listener once the language is there.
    caption: Option<(Lang, bool, Option<CaptionListener>)>,
    /// Only while the wearer teaches it a phrase.
    teach: Option<TeachListener>,
    /// The microphone for all of them. Empty: the default one.
    mic: String,
    /// The better recogniser is wanted, for the captions.
    better: bool,
    speech_tx: mpsc::UnboundedSender<SpeechEvent>,
    /// A language, or the better recogniser.
    download: Option<Task<Option<Lang>>>,
}

impl Running {
    pub fn new(events: mpsc::UnboundedSender<Event>, speech_dir: Option<PathBuf>) -> Self {
        let (speech_tx, mut rx) = mpsc::unbounded_channel();
        let ev = events.clone();
        tokio::spawn(async move {
            while let Some(e) = rx.recv().await {
                if ev.send(Event::Speech(e)).is_err() {
                    break;
                }
            }
        });
        Self { speech_dir, speech: None, speech_near: false, size: None, langs: Vec::new(), size_missing: Vec::new(), caption: None, teach: None, mic: String::new(), better: false, speech_tx, download: None, events, apps: None, sleep: None, music: None, heart: None, shock: None, pishock: None, intiface: None, lovense: None, coyote: None, vest: None, chaster: None, emlalock: None, xs: None, xs_settings: XsOverlaySettings::default() }
    }

    /// Start what was turned on, stop what was turned off, restart what changed.
    pub fn update(&mut self, s: &IntegrationSettings) {
        let ev = self.events.clone();
        let want_apps = s.shock_button_on() || s.pregnancy_on() || s.leash.enabled || s.stream == super::StreamMode::Auto;
        let apps_were_on = self.apps.is_some();
        sync(&mut self.apps, want_apps.then_some(()), |_| tokio::spawn(apps::watch(procs::System, ev.clone())));
        if apps_were_on && self.apps.is_none() {
            let _ = self.events.send(Event::Apps(apps::OtherApps::default()));
        }

        let ev = self.events.clone();
        let sleep_was_on = self.sleep.is_some();
        sync(&mut self.sleep, s.sleep.enabled.then_some(()), |_| tokio::spawn(oyasumi::watch(oyasumi::System::default(), ev.clone())));
        if sleep_was_on && self.sleep.is_none() {
            let _ = self.events.send(Event::Sleep(None));
        }

        let ev = self.events.clone();
        let music_was_on = self.music.is_some();
        sync(&mut self.music, s.music.enabled.then_some((s.music.allow_browsers, s.music.allow_spotify)), |allow| {
            #[cfg(any(windows, target_os = "linux"))]
            let h = tokio::spawn(music::watch(music::System::default(), allow, ev.clone()));
            #[cfg(not(any(windows, target_os = "linux")))]
            let h = {
                let _ = allow;
                tokio::spawn(async {})
            };
            h
        });
        if music_was_on && self.music.is_none() {
            let _ = self.events.send(Event::Track(None));
        }

        let ev = self.events.clone();
        let heart_was_on = self.heart.is_some();
        let hr = &s.heart_rate;
        let want = hr.enabled.then(|| match hr.source {
            HrSource::Bluetooth => (HrSource::Bluetooth, hr.device.clone(), String::new()),
            HrSource::Pulsoid => (HrSource::Pulsoid, hr.pulsoid_token.clone().unwrap_or_default(), String::new()),
            HrSource::Hyperate => (HrSource::Hyperate, hr.hyperate_key.clone().unwrap_or_default(), hyperate::device_id(&hr.hyperate_id).unwrap_or_default()),
        });
        // No token, key or device ID: nothing to connect to.
        let want = want.filter(|(src, key, id)| match src {
            HrSource::Bluetooth => true,
            HrSource::Pulsoid => !key.is_empty(),
            HrSource::Hyperate => !key.is_empty() && !id.is_empty(),
        });
        sync(&mut self.heart, want, |(source, key, id)| match source {
            HrSource::Bluetooth => tokio::spawn(heart_rate::watch(key, ev.clone())),
            HrSource::Pulsoid => tokio::spawn(pulsoid::watch(key, ev.clone())),
            HrSource::Hyperate => tokio::spawn(hyperate::watch(key, id, ev.clone())),
        });
        if heart_was_on && self.heart.is_none() {
            let _ = self.events.send(Event::HeartRate(None));
        }

        let os = &s.adult.openshock;
        let want = s.openshock_on().then(|| (os.api_url.clone(), os.token.clone().unwrap_or_default()));
        if self.shock.as_ref().map(|f| &f.key) != want.as_ref() {
            self.shock = want.map(|key| {
                let (tx, rx) = mpsc::unbounded_channel();
                tokio::spawn(openshock::run(openshock::Http::new(&key.0, &key.1), rx, self.events.clone()));
                Feed { key, tx }
            });
        }

        let ps = &s.adult.pishock;
        let want = s.pishock_on().then(|| {
            let account = pishock::Account { username: ps.username.trim().to_string(), apikey: ps.apikey.clone().unwrap_or_default() };
            (account, s.pishock_codes())
        });
        if self.pishock.as_ref().map(|f| &f.key) != want.as_ref() {
            self.pishock = want.map(|key| {
                let (tx, rx) = mpsc::unbounded_channel();
                tokio::spawn(pishock::run(pishock::Http::new(key.0.clone()), key.1.clone(), rx, self.events.clone()));
                Feed { key, tx }
            });
        }

        let want = s.chaster_on().then(|| s.adult.chaster.token.clone().unwrap_or_default());
        if self.chaster.as_ref().map(|f| &f.key) != want.as_ref() {
            self.chaster = want.map(|key| {
                let (tx, rx) = mpsc::unbounded_channel();
                tokio::spawn(locks::run(LockService::Chaster, locks::Chaster::new(&key), rx, self.events.clone()));
                Feed { key, tx }
            });
        }

        let em = &s.adult.emlalock;
        let want = s.emlalock_on().then(|| (em.user_id.trim().to_string(), em.apikey.clone().unwrap_or_default()));
        if self.emlalock.as_ref().map(|f| &f.key) != want.as_ref() {
            self.emlalock = want.map(|key| {
                let (tx, rx) = mpsc::unbounded_channel();
                tokio::spawn(locks::run(LockService::Emlalock, locks::Emlalock::new(&key.0, &key.1), rx, self.events.clone()));
                Feed { key, tx }
            });
        }

        let want = s.toys_on().then(|| s.adult.toys.intiface_url.clone());
        if self.intiface.as_ref().map(|f| &f.key) != want.as_ref() {
            if self.intiface.take().is_some() {
                let _ = self.events.send(Event::Toys { source: ToySource::Intiface, toys: Vec::new() });
            }
            self.intiface = want.map(|key| {
                let (tx, rx) = mpsc::unbounded_channel();
                tokio::spawn(toys::run(key.clone(), rx, self.events.clone()));
                Feed { key, tx }
            });
        }

        let want = s.lovense_on().then(|| s.adult.lovense.url.clone());
        if self.lovense.as_ref().map(|f| &f.key) != want.as_ref() {
            if self.lovense.take().is_some() {
                let _ = self.events.send(Event::Toys { source: ToySource::Lovense, toys: Vec::new() });
            }
            self.lovense = want.map(|key| {
                let (tx, rx) = mpsc::unbounded_channel();
                tokio::spawn(lovense::run(lovense::Http::new(&key), rx, self.events.clone()));
                Feed { key, tx }
            });
        }

        let want = s.coyote_on().then_some(());
        if self.coyote.as_ref().map(|f| &f.key) != want.as_ref() {
            if self.coyote.take().is_some() {
                let _ = self.events.send(Event::Estim(None));
            }
            self.coyote = want.map(|key| {
                let (tx, rx) = mpsc::unbounded_channel();
                tokio::spawn(coyote::run(rx, self.events.clone()));
                Feed { key, tx }
            });
        }
        if let Some(f) = &self.coyote {
            let _ = f.tx.send(EstimCmd::Limits(s.adult.coyote.max));
        }

        let v = &s.vest;
        let want = v.enabled.then(|| (v.kind, if v.kind == VestKind::Owo { v.owo_address.trim().to_owned() } else { String::new() }));
        if self.vest.as_ref().map(|f| &f.key) != want.as_ref() {
            if self.vest.take().is_some() {
                let _ = self.events.send(Event::Vest(VestLink::NoApp));
            }
            self.vest = want.map(|key| {
                let (tx, rx) = mpsc::unbounded_channel();
                tokio::spawn(vest::run(key.0, key.1.clone(), rx, self.events.clone()));
                Feed { key, tx }
            });
        }
        self.vest(VestCmd::Max(v.max_level));

        let langs: Vec<Lang> = if s.speech.enabled { [Some(s.speech.lang), s.speech.second()].into_iter().flatten().collect() } else { Vec::new() };
        if self.langs != langs {
            if let (Some(dir), true) = (&self.speech_dir, cfg!(windows)) {
                langs.iter().for_each(|l| self.pack_state(dir, *l));
            }
            if !langs.is_empty() {
                self.better_state();
            }
            self.langs = langs;
        }

        if self.mic != s.speech.mic {
            self.mic.clone_from(&s.speech.mic);
            self.better = s.speech.better;
            self.speech_ready();
            if let Some((w, old)) = self.size.take() {
                drop(old);
                self.size_start(w);
            }
            self.caption_again();
        } else if self.better != s.speech.better {
            self.better = s.speech.better;
            self.caption_again();
        }

        self.xs_settings = s.xsoverlay.clone();
        if s.xsoverlay.enabled != self.xs.is_some() {
            self.xs = if s.xsoverlay.enabled {
                xsoverlay::Notifier::new().map_err(|e| tracing::warn!("XSOverlay: {e}")).ok()
            } else {
                None
            };
        }
    }

    /// Whether the better recogniser is there. A download that runs tells it itself.
    fn better_state(&self) {
        if let Some(dir) = self.speech_dir.as_ref().filter(|_| crate::speech::CAN_LISTEN && self.download.as_ref().is_none_or(|d| d.key.is_some() || d.handle.is_finished())) {
            let there = pack::better(dir).is_some();
            let _ = self.speech_tx.send(SpeechEvent::Better(if there { Pack::Ready } else { Pack::Missing }, pack::better_mb(dir)));
        }
    }

    /// It is there: news only after a download, since it is told at the start too.
    pub fn better_ready(&mut self) {
        if self.better && self.download.as_ref().is_some_and(|d| d.key.is_none()) {
            self.download = None;
            self.caption_again();
        }
    }

    /// The captions start over: with another microphone or recogniser.
    fn caption_again(&mut self) {
        if let Some((lang, open, _)) = self.caption.take() {
            self.caption(Some((lang, open)));
        }
    }

    /// Phrases for cumming: with these settings, or off, and whether someone is in.
    pub fn speech(&mut self, want: Option<SpeechSettings>, near: bool) {
        self.speech_near = near;
        if self.speech.as_ref().map(|s| &s.0) != want.as_ref() {
            self.speech = None;
            self.speech_state(SpeechState::Off);
            let Some(s) = want else { return };
            self.speech_start(s);
        }
        if let Some((_, l)) = &self.speech {
            l.near(near);
        }
    }

    fn speech_state(&self, s: SpeechState) {
        let _ = self.speech_tx.send(SpeechEvent::State(s));
    }

    fn speech_start(&mut self, s: SpeechSettings) {
        if !crate::speech::CAN_LISTEN {
            self.speech_state(SpeechState::Unsupported);
            return;
        }
        let Some(dir) = self.speech_dir.clone() else { return };
        self.pack_state(&dir, s.lang);
        s.second.into_iter().for_each(|l| self.pack_state(&dir, l));
        let l = Listener::start(s.clone(), self.mic.clone(), dir, self.speech_tx.clone());
        self.speech = Some((s, l));
    }

    /// Whether the language is there. A download that runs tells it itself.
    fn pack_state(&self, dir: &std::path::Path, lang: Lang) {
        if self.download.as_ref().is_none_or(|d| d.key != Some(lang) || d.handle.is_finished()) {
            let there = pack::installed(dir, lang).is_some();
            let _ = self.speech_tx.send(SpeechEvent::Pack(lang, if there { Pack::Ready } else { Pack::Missing }, pack::size_mb(dir, lang)));
        }
    }

    /// The voice control of the height: whom to listen to, or off.
    pub fn size(&mut self, want: Option<SizeWant>) {
        if self.size.as_ref().map(|s| &s.0) == want.as_ref() {
            return;
        }
        // It takes what it can as it goes, so the microphone isn't closed and opened again for someone else's sake.
        if let (Some((was, Some(l))), Some(w)) = (&mut self.size, &want) {
            if was.same_langs(w) {
                l.set(w.clone());
                was.clone_from(w);
                return;
            }
        }
        self.size = None;
        let _ = self.speech_tx.send(SpeechEvent::SizeState(SpeechState::Off));
        if let Some(w) = want {
            self.size_start(w);
        }
    }

    fn size_start(&mut self, w: SizeWant) {
        if !crate::speech::CAN_LISTEN {
            let _ = self.speech_tx.send(SpeechEvent::SizeState(SpeechState::Unsupported));
            return;
        }
        let Some(dir) = self.speech_dir.clone() else { return };
        let langs = || [Some(w.lang), w.second].into_iter().flatten();
        langs().for_each(|l| self.pack_state(&dir, l));
        self.size_missing = langs().filter(|l| pack::installed(&dir, *l).is_none()).collect();
        // Without the language there is nothing to run yet: `size_ready` starts it.
        let l = (self.size_missing.len() < langs().count()).then(|| SizeListener::start(w.clone(), self.mic.clone(), dir, self.speech_tx.clone()));
        self.size = Some((w, l));
    }

    /// A language pack is there now.
    pub fn size_ready(&mut self, lang: Lang) {
        if !self.size_missing.contains(&lang) {
            return;
        }
        if let Some((w, old)) = self.size.take() {
            drop(old);
            self.size_start(w);
        }
    }

    /// "Teach it" in this language, or no more.
    pub fn teach(&mut self, want: Option<(Lang, u32)>) {
        self.teach = None;
        let Some((lang, id)) = want else { return };
        let dir = self.speech_dir.clone().filter(|_| crate::speech::CAN_LISTEN);
        match dir {
            Some(dir) => self.teach = Some(TeachListener::start(lang, id, self.mic.clone(), dir, self.speech_tx.clone())),
            None => {
                let _ = self.speech_tx.send(SpeechEvent::TeachState(id, SpeechState::Unsupported));
            }
        }
    }

    /// The live captions: in this language and with the microphone open or not, or off.
    pub fn caption(&mut self, want: Option<(Lang, bool)>) {
        let Some((lang, open)) = want else {
            self.caption = None;
            let _ = self.speech_tx.send(SpeechEvent::CaptionState(SpeechState::Off));
            return;
        };
        if self.caption.as_ref().is_none_or(|c| c.0 != lang) {
            self.caption = Some((lang, open, self.caption_start(lang)));
        }
        if let Some(c) = &mut self.caption {
            c.1 = open;
            if let Some(l) = &c.2 {
                l.open(open);
            }
        }
    }

    fn caption_start(&self, lang: Lang) -> Option<CaptionListener> {
        if !crate::speech::CAN_LISTEN {
            let _ = self.speech_tx.send(SpeechEvent::CaptionState(SpeechState::Unsupported));
            return None;
        }
        let dir = self.speech_dir.clone()?;
        self.pack_state(&dir, lang);
        let there = pack::installed(&dir, lang).is_some() || (self.better && pack::better(&dir).is_some());
        there.then(|| CaptionListener::start(lang, self.mic.clone(), self.better, dir, self.speech_tx.clone()))
    }

    /// A language pack is there now.
    pub fn caption_ready(&mut self, lang: Lang) {
        if let Some((l, open, None)) = self.caption {
            if l == lang {
                self.caption(None);
                self.caption(Some((l, open)));
            }
        }
    }

    /// The wearer pressed Download.
    pub fn speech_download(&mut self, lang: Lang) {
        let Some(dir) = self.speech_dir.clone().filter(|_| crate::speech::CAN_LISTEN) else { return };
        if self.download.as_ref().is_some_and(|d| !d.handle.is_finished()) {
            return;
        }
        let tx = self.speech_tx.clone();
        let others: Vec<Lang> = self.langs.iter().copied().filter(|l| *l != lang).collect();
        let handle = tokio::spawn(async move {
            let tell = |p| {
                let _ = tx.send(SpeechEvent::Pack(lang, p, pack::size_mb(&dir, lang)));
            };
            match pack::download(&dir, lang, |n| tell(Pack::Downloading(n))).await {
                Ok(()) => {
                    tell(Pack::Ready);
                    // They share the recogniser, so less is left for the other one.
                    for l in others.into_iter().filter(|l| pack::installed(&dir, *l).is_none()) {
                        let _ = tx.send(SpeechEvent::Pack(l, Pack::Missing, pack::size_mb(&dir, l)));
                    }
                }
                Err(e) => {
                    tracing::warn!("speech pack: {e:#}");
                    tell(Pack::Failed(format!("{e:#}")));
                }
            }
        });
        self.download = Some(Task { key: Some(lang), handle });
    }

    /// The wearer pressed Download for the better recogniser.
    pub fn better_download(&mut self) {
        let Some(dir) = self.speech_dir.clone().filter(|_| crate::speech::CAN_LISTEN) else { return };
        if self.download.as_ref().is_some_and(|d| !d.handle.is_finished()) {
            return;
        }
        let tx = self.speech_tx.clone();
        let handle = tokio::spawn(async move {
            let tell = |p| drop(tx.send(SpeechEvent::Better(p, pack::better_mb(&dir))));
            match pack::download_better(&dir, |n| tell(Pack::Downloading(n))).await {
                Ok(()) => tell(Pack::Ready),
                Err(e) => {
                    tracing::warn!("better speech: {e:#}");
                    tell(Pack::Failed(format!("{e:#}")));
                }
            }
        });
        self.download = Some(Task { key: None, handle });
    }

    /// The pack is there now: a listener that already gave up starts over.
    pub fn speech_ready(&mut self) {
        if let Some((s, l)) = self.speech.take() {
            drop(l);
            self.speech_start(s);
            if let Some((_, l)) = &self.speech {
                l.near(self.speech_near);
            }
        }
    }

    pub fn shock(&self, cmd: ShockCmd) {
        let tx = if cmd.shocker.starts_with(pishock::PREFIX) { self.pishock.as_ref().map(|f| &f.tx) } else { self.shock.as_ref().map(|f| &f.tx) };
        if let Some(tx) = tx {
            let _ = tx.send(cmd);
        }
    }

    pub fn lock(&self, cmd: LockCmd) {
        let tx = match cmd.service {
            LockService::Chaster => self.chaster.as_ref().map(|f| &f.tx),
            LockService::Emlalock => self.emlalock.as_ref().map(|f| &f.tx),
        };
        if let Some(tx) = tx {
            let _ = tx.send(cmd);
        }
    }

    pub fn toy(&self, toy: &str, function: u8, level: f32) {
        let Some((source, id)) = ToySource::of(toy) else { return };
        let feed = match source {
            ToySource::Intiface => &self.intiface,
            ToySource::Lovense => &self.lovense,
        };
        if let Some(f) = feed {
            let _ = f.tx.send(ToyCmd { toy: id.to_string(), function, level });
        }
    }

    pub fn estim(&self, cmd: EstimCmd) {
        if let Some(f) = &self.coyote {
            let _ = f.tx.send(cmd);
        }
    }

    pub fn vest(&self, cmd: VestCmd) {
        if let Some(f) = &self.vest {
            let _ = f.tx.send(cmd);
        }
    }

    /// `streaming`: who asks stays out of the notification.
    pub fn ui(&self, ev: &UiEvent, streaming: bool) {
        if let Some(xs) = &self.xs {
            let hidden = match ev {
                UiEvent::Ask { viewer, panel, .. } if streaming => Some(UiEvent::Ask { viewer: *viewer, name: "Someone".into(), panel: panel.clone() }),
                UiEvent::Meet { name: Some(_), about } if streaming => Some(UiEvent::Meet { name: Some("Someone".into()), about: *about }),
                UiEvent::VoreAsk { part, .. } if streaming => Some(UiEvent::VoreAsk { name: "Someone".into(), part }),
                _ => None,
            };
            xs.show(hidden.as_ref().unwrap_or(ev), |t| self.xs_settings.shows(t));
        }
    }
}

fn sync<K: PartialEq + Clone>(slot: &mut Option<Task<K>>, want: Option<K>, start: impl FnOnce(K) -> JoinHandle<()>) {
    if slot.as_ref().map(|t| &t.key) == want.as_ref() {
        return;
    }
    *slot = want.map(|key| Task { handle: start(key.clone()), key });
}
