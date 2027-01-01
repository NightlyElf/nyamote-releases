//! The engine's integration rules: what the panel learns about them, and when a shock or toy command
//! from a viewer may reach a device.

use std::time::{Duration, Instant};

use nyamote_protocol::bridge::{BridgeMsg, Estim, EstimChannel, EstimLive, EstimStep, IntegrationState, NoticeLevel, Pregnancy, ShockAction, StopReason, TimeLock, Toy, Track, MAX_LOCK_S, MIN_LOCK_S};
use serde::Serialize;

use super::{Action, Engine, OscOut};
use crate::integrations::apps::OtherApps;
use crate::integrations::coyote::{self, EstimCmd};
use crate::integrations::locks::{Added, LockCmd, LockFound, LockService};
use crate::integrations::xsoverlay::Topic;
use crate::integrations::{heart_rate, pishock, Event, IntegrationSettings, SleepAction, ToySource};

/// Integration state the window shows.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct LiveIntegrations {
    pub heart_rate: Option<u16>,
    pub track: Option<Track>,
    pub asleep: bool,
    /// OyasumiVR runs (watched only while Sleep mode is on).
    pub oyasumi: bool,
    /// The leash is walking the wearer now.
    pub leashed: bool,
    /// What says on this avatar that it is grabbed.
    pub leash: Option<String>,
    pub toys: Vec<Toy>,
    /// Shockers on the wearer's OpenShock account: (id, name).
    pub shockers_found: Vec<(String, String)>,
    /// The VRC Shock Button, Pregnancy-OSC and OSCLeash run (watched only while their switches are on).
    pub apps: OtherApps,
    /// The window hides names: the wearer streams.
    pub streaming: bool,
    /// OscGoesBrrr runs, so it can get the pregnancy's kicks.
    pub ogb: bool,
    /// Pregnancy status as the panel shows it.
    pub pregnancy: Option<Pregnancy>,
    pub preg: super::PregView,
    pub sps: super::SpsLive,
    pub vore: super::VoreLive,
    pub kink: super::KinkLive,
    pub nearby: super::nearby::NearbyLive,
    pub meet: super::meet::MeetLive,
    pub patterns: super::pattern::PatternLive,
    pub together: super::together::TogetherLive,
    /// What the stream does, for the Streaming page and the widgets.
    pub show: super::stream::StreamLive,
    pub close: super::CloseLive,
    pub body: super::BodyLive,
    /// The numbers its texts tell.
    pub nums: super::tune::Told,
    pub robot: super::RobotLive,
    pub sweat: super::SweatLive,
    pub musk: super::MuskLive,
    pub arousal: super::ArousalLive,
    pub speech: crate::speech::SpeechLive,
    /// What has the microphone open now.
    pub mics: Vec<crate::speech::MicUse>,
    pub teach: super::teach::TeachLive,
    pub height: super::HeightLive,
    pub caption: super::caption::CaptionLive,
    /// The Coyote e-stim box, while connected.
    pub estim: Option<EstimLive>,
    pub vest: crate::integrations::vest::VestLink,
    /// Switched-on counters (headpats, boops, thrusts).
    pub counters: Vec<super::CounterLive>,
    /// Active locks at Chaster and Emlalock.
    pub locks: Vec<LockFound>,
}

/// Integration state kept by the engine.
#[derive(Debug, Default)]
pub(super) struct Integ {
    /// As they are on the avatar worn now, and as the window sent them.
    pub settings: IntegrationSettings,
    pub saved: IntegrationSettings,
    /// The avatar `settings` is for.
    pub fits: Option<String>,
    /// What the server was last told.
    pub sent: Option<IntegrationState>,
    /// Toy functions away from zero: (toy, function) → level.
    pub toy_levels: std::collections::BTreeMap<(String, u8), f32>,
    pub stopped_by_sleep: bool,
    /// The last heart beat toggle written to the avatar.
    pub beat: bool,
    /// When each shocker last acted, for the wearer's cooldown.
    pub last_shock: std::collections::HashMap<String, Instant>,
    /// When a viewer last pressed the Shock Button.
    pub last_button: Option<Instant>,
    /// A viewer set an e-stim strength or waveform since the last stop.
    pub estim_active: bool,
    /// When a viewer last changed each service's timer.
    pub last_lock: std::collections::HashMap<LockService, Instant>,
    /// What viewers added in the last 24 hours.
    pub lock_added: Vec<Added>,
    /// The last song told to XSOverlay.
    pub last_song: String,
    /// When each kind of news last went to XSOverlay.
    pub vr_at: std::collections::HashMap<&'static str, Instant>,
}

const DAY_S: i64 = 86_400;
/// Percent.
const LOW_BATTERY: u8 = 15;

fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

impl Engine {
    pub fn integrations(&self) -> &IntegrationSettings {
        &self.integ.settings
    }

    /// Lay what was picked for the avatar worn now over the settings.
    fn fit_settings(&mut self) {
        self.integ.fits = self.avatar.as_ref().map(|a| a.id.clone());
        self.integ.settings = crate::picks::worn(&self.integ.saved, self.integ.fits.as_deref());
        self.integ.settings.adult.pregnancy.plan.nums = self.tune().into();
    }

    /// Another avatar, or none. Before anything looks at its names.
    pub(super) fn refit_settings(&mut self) {
        if self.avatar.as_ref().map(|a| a.id.as_str()) != self.integ.fits.as_deref() {
            self.fit_settings();
        }
    }

    /// New integration settings from the window.
    pub fn set_integrations(&mut self, settings: IntegrationSettings) -> Vec<Action> {
        let mut out = Vec::new();
        self.integ.saved = self.rehearse_settings(settings);
        self.fit_settings();
        self.set_streaming();
        self.stream_set(&mut out);
        self.fertile_sent = None;
        // Before a lower maximum changes its levels, or it would no longer know them as its own.
        self.kink_still(&mut out);
        if !self.integ.settings.height.enabled {
            self.size_stop(&mut out);
        }
        let s = &self.integ.settings;
        let (toys_on, lovense_on) = (s.toys_on(), s.lovense_on());
        let keep = |id: &str| match ToySource::of(id) {
            Some((ToySource::Intiface, _)) => toys_on,
            Some((ToySource::Lovense, _)) => lovense_on,
            None => false,
        };
        let gone: Vec<_> = self.integ.toy_levels.keys().filter(|(t, _)| !keep(t)).cloned().collect();
        for (toy, function) in gone {
            self.integ.toy_levels.remove(&(toy.clone(), function));
            out.push(Action::Toy { toy, function, level: 0.0 });
        }
        // A toy that runs follows a lower maximum at once.
        let (toys_max, lovense_max) = (s.adult.toys.max_level, s.adult.lovense.max_level);
        for ((toy, function), level) in &mut self.integ.toy_levels {
            let max = if matches!(ToySource::of(toy), Some((ToySource::Lovense, _))) { lovense_max } else { toys_max };
            let max = f32::from(max.min(100)) / 100.0;
            if *level > max {
                *level = max;
                out.push(Action::Toy { toy: toy.clone(), function: *function, level: max });
            }
        }
        self.integ.toy_levels.retain(|_, level| *level > 0.0);
        self.status.integrations.toys.retain(|t| keep(&t.id));
        if !s.coyote_on() {
            self.integ.estim_active = false;
            if self.status.integrations.estim.take().is_some() {
                self.server(&mut out, BridgeMsg::EstimStatus { status: None });
            }
        }
        if !s.vest.enabled {
            self.status.integrations.vest = Default::default();
        }
        // The server keeps the last value it heard, so a card that turns off is cleared there too.
        let (hr_off, music_off) = (!s.heart_rate.enabled, !s.music.enabled);
        if hr_off && self.status.integrations.heart_rate.take().is_some() {
            self.server(&mut out, BridgeMsg::HeartRate { bpm: None });
        }
        if music_off && self.status.integrations.track.take().is_some() {
            self.server(&mut out, BridgeMsg::NowPlaying { track: None });
        }
        let s = &self.integ.settings;
        if !s.openshock_on() {
            self.status.integrations.shockers_found.clear();
        }
        self.status.integrations.locks.retain(|l| s.lock_rules(l.service).is_some());
        if !s.sleep.enabled {
            self.status.integrations.asleep = false;
            self.status.integrations.oyasumi = false;
            self.integ.stopped_by_sleep = false;
        }
        // A kick that is felt now follows a lower maximum too.
        if self.preg.felt > 0.0 {
            self.preg_toys(&mut out);
        }
        self.refresh_counters();
        self.refresh_last();
        self.push_apps(&mut out);
        out.extend(self.drive_leash());
        out
    }

    pub(super) fn integration_state(&self) -> IntegrationState {
        let s = &self.integ.settings;
        IntegrationState {
            heart_rate: s.heart_rate.enabled,
            music: s.music.enabled,
            shockers: self.listed_shockers(),
            toys: self.status.integrations.toys.clone(),
            shock_button: self.shock_button_ready(),
            pregnancy: self.pregnancy_ready(),
            asleep: (s.sleep.enabled && s.sleep.show_on_panel && self.status.integrations.oyasumi)
                .then_some(self.status.integrations.asleep),
            estim: self.estim_listed(),
            vest: self.vest_listed(),
            counters: self.counters_listed(),
            locks: self.locks_listed(),
            sps: s.adult.sps.enabled && s.adult.sps.show.any(),
            vore: s.adult.vore.enabled,
            kinks: s.adult.kink.shown(),
        }
    }

    /// Tell the server when what it shows changed. After `sent` is cleared (a new connection) the state
    /// is always sent, because the server keeps what an earlier connection reported.
    pub(super) fn push_integrations(&mut self, out: &mut Vec<Action>) {
        if !self.connected {
            return;
        }
        let state = self.integration_state();
        if self.integ.sent.as_ref() != Some(&state) {
            self.integ.sent = Some(state.clone());
            out.push(Action::Server(BridgeMsg::Integrations(state)));
        }
    }

    /// Exposed shockers that the account still lists. A shocker removed from OpenShock leaves the
    /// panel even if the wearer's settings still name it.
    pub(super) fn listed_shockers(&self) -> Vec<nyamote_protocol::bridge::Shocker> {
        let found = &self.status.integrations.shockers_found;
        // PiShock has no list to check against; its share codes are the wearer's own entries.
        self.integ
            .settings
            .exposed_shockers()
            .into_iter()
            .filter(|s| s.id.starts_with(pishock::PREFIX) || found.iter().any(|(id, _)| *id == s.id))
            .collect()
    }

    pub fn on_integration(&mut self, ev: Event, _now: Instant) -> Vec<Action> {
        let mut out = Vec::new();
        match ev {
            Event::HeartRate(bpm) => {
                if !self.integ.settings.heart_rate.enabled || self.status.integrations.heart_rate == bpm {
                    return out;
                }
                let was = std::mem::replace(&mut self.status.integrations.heart_rate, bpm);
                match (was, bpm) {
                    (None, Some(n)) => self.vr(&mut out, Topic::HeartRate, 60, "Heart rate monitor connected", format!("{n} bpm")),
                    (Some(_), None) => self.vr(&mut out, Topic::HeartRate, 60, "Heart rate monitor lost", "Nyamote keeps looking for it."),
                    _ => {}
                }
                self.server(&mut out, BridgeMsg::HeartRate { bpm });
                let hr = &self.integ.settings.heart_rate;
                if hr.avatar_params || !hr.custom.is_empty() {
                    self.integ.beat = !self.integ.beat;
                    let beat = self.integ.beat;
                    let mut values: Vec<(String, _)> = Vec::new();
                    if hr.avatar_params {
                        values.extend(heart_rate::avatar_values(bpm, beat).into_iter().map(|(n, v)| (n.to_owned(), v)));
                    }
                    for p in &hr.custom {
                        let name = p.name.trim();
                        if values.iter().any(|(n, _)| n == name) {
                            continue;
                        }
                        if let Some(v) = heart_rate::custom_value(p.show, bpm, beat) {
                            values.push((name.to_owned(), v));
                        }
                    }
                    for (name, value) in values {
                        if self.avatar.as_ref().is_some_and(|a| a.params.contains_key(&name)) {
                            out.push(Action::Osc(OscOut::Param { name, value }));
                        }
                    }
                }
            }
            Event::Track(track) => {
                if !self.integ.settings.music.enabled || self.status.integrations.track == track {
                    return out;
                }
                self.status.integrations.track = track.clone();
                if let Some(t) = &track {
                    let line = [t.title.as_str(), t.artist.as_deref().unwrap_or_default()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" - ");
                    if !line.is_empty() && self.integ.last_song != line {
                        self.integ.last_song = line.clone();
                        self.vr(&mut out, Topic::Music, 3, "Now playing", line);
                    }
                }
                self.server(&mut out, BridgeMsg::NowPlaying { track });
            }
            Event::Apps(apps) => self.on_apps(apps, &mut out),
            Event::Sleep(state) => {
                if !self.integ.settings.sleep.enabled {
                    return out;
                }
                self.status.integrations.oyasumi = state.is_some();
                match state {
                    Some(asleep) => out.extend(self.on_sleep(asleep)),
                    // OyasumiVR closed: nothing is known, so nothing is resumed either.
                    None => {
                        self.status.integrations.asleep = false;
                        self.integ.stopped_by_sleep = false;
                    }
                }
                self.push_integrations(&mut out);
            }
            Event::Toys { source, toys } => {
                let on = match source {
                    ToySource::Intiface => self.integ.settings.toys_on(),
                    ToySource::Lovense => self.integ.settings.lovense_on(),
                };
                let list = &mut self.status.integrations.toys;
                let had: Vec<Toy> = list.iter().filter(|t| ToySource::of(&t.id).is_some_and(|(s, _)| s == source)).cloned().collect();
                let names = |a: &[Toy], b: &[Toy]| a.iter().filter(|t| !b.iter().any(|o| o.id == t.id)).map(|t| t.name.as_str()).collect::<Vec<_>>().join(", ");
                let (new, gone) = if on { (names(&toys, &had), names(&had, &toys)) } else { Default::default() };
                list.retain(|t| ToySource::of(&t.id).is_none_or(|(s, _)| s != source));
                if on {
                    list.extend(toys);
                }
                list.sort_by(|a, b| a.id.cmp(&b.id));
                let alive: Vec<String> = list.iter().map(|t| t.id.clone()).collect();
                self.integ.toy_levels.retain(|(t, _), _| alive.contains(t));
                if !new.is_empty() {
                    self.vr(&mut out, Topic::Toys, 10, "Toy connected", new);
                }
                if !gone.is_empty() {
                    self.vr(&mut out, Topic::Toys, 10, "Toy disconnected", gone);
                }
                self.push_integrations(&mut out);
            }
            Event::ShockersFound(list) => {
                if self.integ.settings.openshock_on() {
                    self.status.integrations.shockers_found = list;
                    self.push_integrations(&mut out);
                }
            }
            Event::Vest(link) => self.vest_link(&mut out, link),
            Event::Estim(status) => {
                if !self.integ.settings.coyote_on() || self.status.integrations.estim == status {
                    return out;
                }
                if status.is_none() {
                    self.integ.estim_active = false;
                }
                let was = std::mem::replace(&mut self.status.integrations.estim, status.clone());
                let low = |s: &Option<EstimLive>| s.as_ref().and_then(|s| s.battery).is_some_and(|b| b <= LOW_BATTERY);
                match (&was, &status) {
                    (None, Some(_)) => self.vr(&mut out, Topic::Estim, 30, "E-stim box connected", "DG-LAB Coyote"),
                    (Some(_), None) => self.vr(&mut out, Topic::Estim, 30, "E-stim box disconnected", "DG-LAB Coyote"),
                    _ => {}
                }
                if low(&status) && !low(&was) {
                    let left = status.as_ref().and_then(|s| s.battery).unwrap_or(0);
                    self.vr(&mut out, Topic::Estim, 600, "E-stim battery is low", format!("{left}% left"));
                }
                self.server(&mut out, BridgeMsg::EstimStatus { status });
                self.push_integrations(&mut out);
            }
            Event::Locks { service, locks } => {
                if self.integ.settings.lock_rules(service).is_none() {
                    return out;
                }
                let list = &mut self.status.integrations.locks;
                list.retain(|l| l.service != service);
                list.extend(locks);
                list.sort_by_key(|l| (l.service != LockService::Chaster, l.id.clone()));
                self.push_integrations(&mut out);
            }
            // The time was not added, so it does not count.
            Event::LockRefused { service, seconds } => {
                if let Some(i) = self.integ.lock_added.iter().rposition(|a| a.service == service && i64::from(a.seconds) == i64::from(seconds)) {
                    self.integ.lock_added.remove(i);
                    out.push(Action::SaveLocks(self.integ.lock_added.clone()));
                    self.push_integrations(&mut out);
                    self.vr(&mut out, Topic::Locks, 10, "Time not added", format!("{} didn't take it.", service.name()));
                }
            }
            Event::Speech(ev) => self.on_speech(ev, &mut out),
            Event::Stream(ev) => self.on_stream_event(ev, &mut out),
            Event::StreamLink { service, state } => self.on_stream_link(service, state),
            Event::Problem { title, body } => self.notice(&mut out, NoticeLevel::Warn, title, body),
        }
        out
    }

    /// The time viewers added before the bridge started.
    pub fn set_lock_added(&mut self, added: Vec<Added>) {
        self.integ.lock_added = added;
    }

    /// Seconds viewers can still add at this service in these 24 hours.
    fn lock_left(&self, service: LockService, day_min: u32, now: i64) -> u32 {
        // An entry from the future (the PC's clock was changed) still counts.
        let used = self.integ.lock_added.iter().filter(|a| a.service == service && now - a.at < DAY_S).fold(0u32, |n, a| n.saturating_add(a.seconds));
        (day_min.min(10_080) * 60).saturating_sub(used)
    }

    /// The locks as panels see them, with the wearer's limits.
    pub(super) fn locks_listed(&self) -> Vec<TimeLock> {
        let now = unix_now();
        let all = &self.status.integrations.locks;
        all.iter()
            .enumerate()
            .filter_map(|(i, l)| {
                let r = self.integ.settings.lock_rules(l.service)?;
                let base = if r.name.trim().is_empty() { l.service.name().to_owned() } else { r.name.trim().chars().take(40).collect() };
                // Several locks at one service: number them.
                let nth = all[..i].iter().filter(|o| o.service == l.service).count() + 1;
                Some(TimeLock {
                    id: l.wire_id(),
                    name: if nth > 1 { format!("{base} {nth}") } else { base },
                    service: l.service.name().into(),
                    ends_at: l.ends_at.filter(|_| r.show_time),
                    frozen: l.frozen,
                    test: l.test,
                    max_s: r.max_min.saturating_mul(60).min(MAX_LOCK_S),
                    left_s: self.lock_left(l.service, r.day_min, now),
                    can_remove: r.allow_remove && r.max_min > 0 && l.service == LockService::Chaster,
                    cooldown_s: r.cooldown_s.clamp(10, 3600),
                })
            })
            .collect()
    }

    /// A viewer changed a lock's timer. Every rule is checked again here, on the wearer's PC.
    pub(super) fn on_lock_time(&mut self, lock: &str, seconds: i32, now: Instant) -> Vec<Action> {
        if !self.devices_allowed() || self.rehearsing() {
            return Vec::new();
        }
        let Some(info) = self.locks_listed().into_iter().find(|l| l.id == lock) else { return Vec::new() };
        let Some(found) = self.status.integrations.locks.iter().find(|l| l.wire_id() == lock).cloned() else { return Vec::new() };
        let most = if seconds > 0 { info.max_s.min(info.left_s) } else if info.can_remove { info.max_s } else { 0 };
        if seconds == 0 || most < MIN_LOCK_S {
            return Vec::new();
        }
        let gap = Duration::from_secs(info.cooldown_s.into());
        if self.integ.last_lock.get(&found.service).is_some_and(|last| now.saturating_duration_since(*last) < gap) {
            return Vec::new();
        }
        self.integ.last_lock.insert(found.service, now);
        let amount = seconds.unsigned_abs().clamp(MIN_LOCK_S, most);
        let mut out = Vec::new();
        if seconds > 0 {
            let at = unix_now();
            self.integ.lock_added.retain(|a| at - a.at < DAY_S);
            self.integ.lock_added.push(Added { service: found.service, at, seconds: amount });
            out.push(Action::SaveLocks(self.integ.lock_added.clone()));
        }
        out.push(Action::Lock(LockCmd { service: found.service, id: found.id, seconds: amount as i32 * seconds.signum() }));
        self.push_integrations(&mut out);
        let title = if seconds > 0 { "Time added to your lock" } else { "Time taken off your lock" };
        self.vr(&mut out, Topic::Locks, 0, title, format!("{} on {}", minutes(amount), info.name));
        out
    }

    /// The Coyote as the panel sees it: only while connected, only channels with a max above 0.
    fn estim_listed(&self) -> Option<Estim> {
        let s = &self.integ.settings;
        if !s.coyote_on() || self.status.integrations.estim.is_none() {
            return None;
        }
        let c = &s.adult.coyote;
        let channels = (0..coyote::CHANNELS)
            .map(|i| EstimChannel {
                label: if c.labels[i].trim().is_empty() { ["A", "B"][i].into() } else { c.labels[i].trim().chars().take(32).collect() },
                max: c.max[i].min(nyamote_protocol::bridge::ESTIM_MAX_STRENGTH),
            })
            .collect();
        Some(Estim { name: coyote::MODEL.into(), channels })
    }

    /// The wearer's max for a channel, or `None` when viewers may not drive it now.
    pub(super) fn estim_cap(&self, channel: u8) -> Option<u8> {
        if !self.devices_allowed() || self.estim_listed().is_none() {
            return None;
        }
        let max = *self.integ.settings.adult.coyote.max.get(usize::from(channel))?;
        (max > 0).then_some(max)
    }

    pub(super) fn on_estim_strength(&mut self, channel: u8, strength: u8) -> Vec<Action> {
        let Some(max) = self.estim_cap(channel) else { return Vec::new() };
        let strength = strength.min(max);
        let mut out = vec![Action::Estim(EstimCmd::Strength { channel, strength })];
        if strength > 0 && !std::mem::replace(&mut self.integ.estim_active, true) {
            self.vr(&mut out, Topic::Estim, 60, "Viewers use your e-stim", format!("Strength {strength}"));
        }
        out
    }

    pub(super) fn on_estim_wave(&mut self, channel: u8, wave: Vec<EstimStep>) -> Vec<Action> {
        if self.estim_cap(channel).is_none() {
            return Vec::new();
        }
        let wave = coyote::clean_wave(wave);
        self.integ.estim_active |= !wave.is_empty();
        vec![Action::Estim(EstimCmd::Wave { channel, wave })]
    }

    /// Stop is always obeyed while the box is on, whatever else holds.
    pub(super) fn on_estim_stop(&mut self, channel: Option<u8>) -> Vec<Action> {
        if !self.integ.settings.coyote_on() {
            return Vec::new();
        }
        if channel.is_none() {
            self.integ.estim_active = false;
        }
        vec![Action::Estim(EstimCmd::Stop(channel))]
    }

    /// OyasumiVR's sleep mode turned on or off.
    pub(super) fn on_sleep(&mut self, asleep: bool) -> Vec<Action> {
        let mut out = Vec::new();
        if !self.integ.settings.sleep.enabled || self.status.integrations.asleep == asleep {
            return out;
        }
        self.status.integrations.asleep = asleep;
        let s = self.integ.settings.sleep.clone();
        let sharing = self.sharing;
        if asleep {
            match s.on_sleep {
                SleepAction::Stop if self.sharing => {
                    out.extend(self.set_sharing(false, StopReason::Asleep));
                    self.integ.stopped_by_sleep = true;
                    self.notice(&mut out, NoticeLevel::Info, "Sharing stopped".into(), "You fell asleep.".into());
                }
                SleepAction::Look => {
                    let own = self.avatar.as_ref().and_then(|a| s.looks.get(&a.id).copied());
                    if let Some(look) = own.or(s.look) {
                        self.server(&mut out, BridgeMsg::UseLook { look });
                    }
                }
                _ => {}
            }
        } else if std::mem::take(&mut self.integ.stopped_by_sleep) && !self.sharing {
            if s.resume_on_wake && !self.preg.more.vrc_safe {
                out.extend(self.set_sharing(true, StopReason::Wearer));
            } else {
                self.notice(&mut out, NoticeLevel::Info, "Good morning".into(), "Start sharing again when you are ready.".into());
            }
        }
        let body = match (sharing, self.sharing) {
            (true, false) => "Sharing stopped.",
            (false, true) => "Sharing again.",
            (_, true) => "You are sharing.",
            (_, false) => "You are not sharing.",
        };
        self.vr(&mut out, Topic::Sleep, 10, if asleep { "You fell asleep" } else { "Good morning" }, body);
        out
    }

    /// A viewer pressed a shocker button. Every rule is checked again here, on the wearer's PC.
    pub(super) fn on_shock(&mut self, shocker: String, action: ShockAction, intensity: u8, duration_ms: u16, now: Instant) -> Vec<Action> {
        if !self.devices_allowed() {
            return Vec::new();
        }
        let action = self.rehearse_shock(action);
        let Some(caps) = self.listed_shockers().into_iter().find(|s| s.id == shocker) else {
            return Vec::new();
        };
        if action == ShockAction::Shock && !caps.shock_enabled {
            return Vec::new();
        }
        // The wearer's cooldown, kept here too so a server that skips it changes nothing.
        let gap = Duration::from_millis(caps.cooldown_ms.into());
        if self.integ.last_shock.get(&shocker).is_some_and(|last| now.saturating_duration_since(*last) < gap) {
            return Vec::new();
        }
        self.integ.last_shock.insert(shocker.clone(), now);
        let intensity = intensity.clamp(1, caps.max_intensity);
        let duration_ms = fit_ms(&caps, duration_ms);
        let mut out = vec![Action::Shock { shocker, action, intensity, duration_ms }];
        let secs = f32::from(duration_ms) / 1000.0;
        let (title, how) = match action {
            ShockAction::Shock => ("Shock", format!("{intensity}% for {secs:.1} s")),
            ShockAction::Vibrate => ("Shocker vibrates", format!("{intensity}% for {secs:.1} s")),
            ShockAction::Beep => ("Shocker beeps", format!("{secs:.1} s")),
        };
        self.vr(&mut out, Topic::Shocks, 2, title, format!("{}, {how}", caps.name));
        out
    }

    /// A viewer moved a toy slider (0..1). Capped by the wearer's maximum for that source.
    pub(super) fn on_toy_level(&mut self, toy: String, function: u8, level: f32) -> Vec<Action> {
        // While aftercare begins, a toy that runs may only get weaker.
        let fades = self.fading() && self.devices_free() && !self.on_break();
        if !(self.devices_allowed() || fades) || !level.is_finite() || (level > 0.0 && self.denied()) {
            return Vec::new();
        }
        let Some(known) = self.status.integrations.toys.iter().find(|t| t.id == toy) else { return Vec::new() };
        if usize::from(function) >= known.functions.len() {
            return Vec::new();
        }
        let max = match ToySource::of(&toy) {
            Some((ToySource::Intiface, _)) => self.integ.settings.adult.toys.max_level,
            Some((ToySource::Lovense, _)) => self.integ.settings.adult.lovense.max_level,
            None => 0,
        };
        let level = level.clamp(0.0, 1.0) * f32::from(max.min(100)) / 100.0;
        if fades && level >= self.integ.toy_levels.get(&(toy.clone(), function)).copied().unwrap_or(0.0) {
            return Vec::new();
        }
        let mut out = Vec::new();
        if level == 0.0 {
            self.integ.toy_levels.remove(&(toy.clone(), function));
        } else {
            let first = self.integ.toy_levels.is_empty();
            let name = known.name.clone();
            self.integ.toy_levels.insert((toy.clone(), function), level);
            if first {
                self.vr(&mut out, Topic::Toys, 60, "Viewers use your toy", name);
            }
        }
        let level = level.max(self.kick_on(&toy));
        out.push(Action::Toy { toy, function, level });
        out
    }

    /// Devices obey viewers only while sharing, with the panel lock, Safety mode and every safety trigger off, and not in a break.
    pub(super) fn devices_allowed(&self) -> bool {
        self.devices_free() && !self.on_break() && !self.caring()
    }

    pub(super) fn devices_free(&self) -> bool {
        self.connected && self.sharing && !self.panel_lock && !self.safe_mode && self.safety == 0
    }

    /// Every toy back to zero (sharing stopped, safety mode, a safety trigger, panel lock, disconnect, closing).
    pub fn stop_toys(&mut self) -> Vec<Action> {
        let mut out: Vec<Action> = std::mem::take(&mut self.integ.toy_levels)
            .into_keys()
            .map(|(toy, function)| Action::Toy { toy, function, level: 0.0 })
            .collect();
        if std::mem::take(&mut self.integ.estim_active) && self.integ.settings.coyote_on() {
            out.push(Action::Estim(EstimCmd::Stop(None)));
        }
        self.vest_quiet(&mut out);
        self.vore_quiet(&mut out);
        self.kink_quiet(&mut out);
        self.stream_quiet(&mut out);
        out
    }
}

/// A length the shocker takes: in its steps, and under the wearer's limit.
pub(super) fn fit_ms(caps: &nyamote_protocol::bridge::Shocker, ms: u16) -> u16 {
    let step = caps.duration_step_ms.max(1);
    let ms = ms.saturating_add(step / 2) / step * step;
    ms.clamp(caps.min_duration_ms, caps.max_duration_ms.max(caps.min_duration_ms))
}

fn minutes(secs: u32) -> String {
    match secs {
        s if s < 60 => format!("{s} seconds"),
        s if s < 3600 => format!("{} min", s / 60),
        s if s % 3600 < 60 => format!("{} h", s / 3600),
        s => format!("{} h {} min", s / 3600, s % 3600 / 60),
    }
}

/// Helper for tests elsewhere: a toy with one vibrate function.
#[cfg(test)]
pub(super) fn vibe(id: &str) -> Toy {
    Toy { id: id.into(), name: "Toy".into(), functions: vec!["Vibrate".into()] }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{desc_with, ready};
    use super::super::UiEvent;
    use super::*;
    use crate::integrations::{PiShocker, ShockerCaps};
    use nyamote_protocol::bridge::ServerMsg;
    use nyamote_protocol::Value;
    use nyamote_protocol::{Access, ParamKind};

    fn adult() -> IntegrationSettings {
        let mut s = IntegrationSettings::default();
        s.adult.openshock.enabled = true;
        s.adult.openshock.token = Some("tok".into());
        s.adult.openshock.shockers.insert(
            "sh1".into(),
            ShockerCaps { name: "Collar".into(), exposed: true, shock_enabled: false, max_intensity: 30, max_duration_ms: 2000, cooldown_ms: 0 },
        );
        s.adult.openshock.shockers.insert("sh2".into(), ShockerCaps { exposed: false, ..ShockerCaps::default() });
        s.adult.toys.enabled = true;
        s.adult.toys.max_level = 50;
        s
    }

    /// An engine with `adult()` settings whose OpenShock account lists both shockers.
    fn armed(s: IntegrationSettings) -> Engine {
        let mut e = ready();
        e.set_integrations(s);
        e.on_integration(Event::ShockersFound(vec![("sh1".into(), "Collar".into()), ("sh2".into(), "Other".into())]), Instant::now());
        e
    }

    fn shock(e: &mut Engine, action: ShockAction, intensity: u8, duration_ms: u16) -> Vec<Action> {
        e.on_server(ServerMsg::Shock { shocker: "sh1".into(), action, intensity, duration_ms }, Instant::now())
    }

    fn news(out: &[Action]) -> Vec<String> {
        out.iter().filter_map(|a| if let Action::Ui(UiEvent::Vr { title, body, .. }) = a { Some(format!("{title}: {body}")) } else { None }).collect()
    }

    #[test]
    fn xsoverlay_news_of_the_other_integrations() {
        let (mut e, id) = locked();
        let t = Instant::now();
        let hr = |e: &mut Engine, bpm| news(&e.on_integration(Event::HeartRate(bpm), Instant::now()));
        let mut s = e.integrations().clone();
        s.heart_rate.enabled = true;
        s.adult.coyote.enabled = true;
        s.adult.coyote.max = [50, 0];
        s.music.enabled = true;
        e.set_integrations(s.clone());
        assert!(hr(&mut e, Some(80)).is_empty() && hr(&mut e, None).is_empty(), "XSOverlay is off");

        s.xsoverlay.enabled = true;
        e.set_integrations(s.clone());
        assert_eq!(hr(&mut e, Some(81)), ["Heart rate monitor connected: 81 bpm"]);
        assert!(hr(&mut e, Some(82)).is_empty(), "not every beat");
        hr(&mut e, None);
        assert!(hr(&mut e, Some(83)).is_empty(), "a shaky link says it once a minute");

        assert_eq!(news(&e.on_lock_time(&id, 300, t)), ["Time added to your lock: 5 min on Chaster"]);
        assert!(news(&e.on_lock_time(&id, 300, t)).is_empty(), "nothing was added");

        let live = |b| Event::Estim(Some(EstimLive { battery: Some(b), ..Default::default() }));
        assert_eq!(news(&e.on_integration(live(80), t)), ["E-stim box connected: DG-LAB Coyote"]);
        assert_eq!(news(&e.on_integration(live(15), t)), ["E-stim battery is low: 15% left"]);
        assert!(news(&e.on_integration(live(14), t)).is_empty());
        let zap = |e: &mut Engine, strength| news(&e.on_server(ServerMsg::EstimStrength { channel: 0, strength }, t));
        assert_eq!(zap(&mut e, 10), ["Viewers use your e-stim: Strength 10"]);
        assert!(zap(&mut e, 11).is_empty(), "only when it starts");

        let song = |title: &str| Event::Track(Some(Track { title: title.into(), artist: Some("B".into()), cover: None }));
        assert!(news(&e.on_integration(song("A"), t)).is_empty(), "songs start switched off");
        s.xsoverlay.topics.insert(Topic::Music, true);
        s.xsoverlay.topics.insert(Topic::Locks, false);
        e.set_integrations(s);
        assert_eq!(news(&e.on_integration(song("C"), t)), ["Now playing: C - B"]);
        assert!(news(&e.on_lock_time(&id, 300, t + Duration::from_secs(120))).is_empty(), "switched off");
    }

    #[test]
    fn everything_starts_off() {
        let s = IntegrationSettings::default();
        assert!(!s.music.enabled && !s.heart_rate.enabled && !s.sleep.enabled);
        assert!(!s.openshock_on() && !s.toys_on() && !s.lovense_on());
        let mut e = ready();
        assert!(e.set_integrations(s).is_empty(), "the server already assumes everything is off");
    }

    #[test]
    fn settings_change_tells_the_server_once() {
        let mut e = ready();
        let out = e.set_integrations(adult());
        assert!(out.is_empty(), "no shockers until the account lists them, so nothing changed: {out:?}");
        let out = e.on_integration(Event::ShockersFound(vec![("sh1".into(), "Collar".into()), ("sh2".into(), "Other".into())]), Instant::now());
        let [Action::Server(BridgeMsg::Integrations(state))] = &out[..] else { panic!("{out:?}") };
        assert_eq!(state.shockers.len(), 1, "only exposed shockers");
        assert_eq!(state.shockers[0].name, "Collar");
        assert!(e.set_integrations(adult()).is_empty());
    }

    #[test]
    fn a_shocker_the_account_no_longer_lists_leaves_the_panel() {
        let mut e = armed(adult());
        assert_eq!(shock(&mut e, ShockAction::Beep, 1, 300).len(), 1);
        let out = e.on_integration(Event::ShockersFound(vec![("sh2".into(), "Other".into())]), Instant::now());
        assert!(out.iter().any(|a| matches!(a, Action::Server(BridgeMsg::Integrations(i)) if i.shockers.is_empty())), "{out:?}");
        assert!(shock(&mut e, ShockAction::Beep, 1, 300).is_empty(), "refused on the wearer's PC too");
    }

    fn with_pishock(mut s: IntegrationSettings) -> IntegrationSettings {
        s.adult.pishock.enabled = true;
        s.adult.pishock.username = "elf".into();
        s.adult.pishock.apikey = Some("key".into());
        let caps = ShockerCaps { name: "Cuff".into(), exposed: true, max_intensity: 40, max_duration_ms: 3400, cooldown_ms: 0, ..ShockerCaps::default() };
        s.adult.pishock.shockers.insert("1".into(), PiShocker { code: Some("SHARE".into()), caps: caps.clone() });
        s.adult.pishock.shockers.insert("2".into(), PiShocker { code: None, caps });
        s
    }

    #[test]
    fn pishock_shockers_show_by_number_in_whole_seconds() {
        let s = with_pishock(adult());
        assert!(s.pishock_on());
        let list = s.exposed_shockers();
        let ps: Vec<_> = list.iter().filter(|x| x.id.starts_with("ps:")).collect();
        assert_eq!(ps.len(), 1, "a shocker without a share code is not shown");
        assert_eq!((ps[0].id.as_str(), ps[0].min_duration_ms, ps[0].max_duration_ms, ps[0].duration_step_ms), ("ps:1", 1000, 3000, 1000));
        assert!(!serde_json::to_string(&list).unwrap().contains("SHARE"), "share codes never reach the server");

        let mut no_key = s.clone();
        no_key.adult.pishock.apikey = None;
        assert!(!no_key.pishock_on());

        let mut e = ready();
        let out = e.set_integrations(s);
        assert!(out.iter().any(|a| matches!(a, Action::Server(BridgeMsg::Integrations(i)) if i.shockers.iter().any(|x| x.id == "ps:1"))), "no account list needed: {out:?}");
        let send = |e: &mut Engine, ms| e.on_server(ServerMsg::Shock { shocker: "ps:1".into(), action: ShockAction::Vibrate, intensity: 90, duration_ms: ms }, Instant::now());
        assert_eq!(send(&mut e, 300), [Action::Shock { shocker: "ps:1".into(), action: ShockAction::Vibrate, intensity: 40, duration_ms: 1000 }]);
        assert!(matches!(send(&mut e, 2400)[..], [Action::Shock { duration_ms: 2000, .. }]));
        assert!(matches!(send(&mut e, 9000)[..], [Action::Shock { duration_ms: 3000, .. }]));
    }

    #[test]
    fn the_window_never_sees_pishock_secrets() {
        let r = with_pishock(adult()).redacted();
        assert_eq!(r.adult.pishock.apikey.as_deref(), Some(""));
        assert_eq!(r.adult.pishock.shockers["1"].code.as_deref(), Some(""));
        assert_eq!(r.adult.pishock.shockers["2"].code, None);
        assert_eq!(r.adult.pishock.username, "elf");
    }

    #[test]
    fn shocks_are_capped_and_shock_needs_the_wearer() {
        let mut e = armed(adult());
        assert!(shock(&mut e, ShockAction::Shock, 10, 500).is_empty(), "shock is off for this shocker");
        assert_eq!(
            shock(&mut e, ShockAction::Vibrate, 90, 9000),
            [Action::Shock { shocker: "sh1".into(), action: ShockAction::Vibrate, intensity: 30, duration_ms: 2000 }]
        );
        assert!(e
            .on_server(ServerMsg::Shock { shocker: "sh2".into(), action: ShockAction::Beep, intensity: 1, duration_ms: 300 }, Instant::now())
            .is_empty());

        let mut s = adult();
        s.adult.openshock.shockers.get_mut("sh1").unwrap().shock_enabled = true;
        e.set_integrations(s);
        assert_eq!(shock(&mut e, ShockAction::Shock, 0, 0).len(), 1);
        e.set_sharing(false, StopReason::Wearer);
        assert!(shock(&mut e, ShockAction::Shock, 10, 500).is_empty(), "nothing while stopped");
        e.set_sharing(true, StopReason::Wearer);
        e.set_safe_mode(true);
        assert!(shock(&mut e, ShockAction::Shock, 10, 500).is_empty(), "nothing in safety mode");
    }

    #[test]
    fn the_wearers_cooldown_holds_whatever_the_server_does() {
        let mut s = adult();
        s.adult.openshock.shockers.get_mut("sh1").unwrap().cooldown_ms = 2500;
        let mut e = armed(s.clone());
        let beep = |e: &mut Engine, t: Instant| {
            e.on_server(ServerMsg::Shock { shocker: "sh1".into(), action: ShockAction::Beep, intensity: 1, duration_ms: 300 }, t)
        };
        let t = Instant::now();
        assert_eq!(beep(&mut e, t).len(), 1);
        assert!(beep(&mut e, t + Duration::from_millis(2499)).is_empty(), "still cooling down");
        assert_eq!(beep(&mut e, t + Duration::from_millis(2500)).len(), 1);

        // Out of range settings are capped at 60 s.
        s.adult.openshock.shockers.get_mut("sh1").unwrap().cooldown_ms = u16::MAX;
        assert_eq!(s.exposed_shockers()[0].cooldown_ms, 60_000);
        // Settings saved before the cooldown existed get 1 s.
        let old: ShockerCaps = serde_json::from_str(r#"{"name":"Collar","exposed":true,"max_intensity":20}"#).unwrap();
        assert_eq!(old.cooldown_ms, 1000);
    }

    #[test]
    fn toys_are_capped_and_zeroed_when_sharing_stops() {
        let mut e = ready();
        e.set_integrations(adult());
        e.on_integration(Event::Toys { source: ToySource::Intiface, toys: vec![vibe("bp:0")] }, Instant::now());
        let lvl = |e: &mut Engine, function, level| e.on_server(ServerMsg::ToyLevel { toy: "bp:0".into(), function, level }, Instant::now());
        assert_eq!(lvl(&mut e, 0, 1.0), [Action::Toy { toy: "bp:0".into(), function: 0, level: 0.5 }]);
        assert!(lvl(&mut e, 3, 1.0).is_empty(), "no such function");
        assert!(lvl(&mut e, 0, f32::NAN).is_empty());
        let out = e.set_sharing(false, StopReason::Wearer);
        assert!(out.contains(&Action::Toy { toy: "bp:0".into(), function: 0, level: 0.0 }), "{out:?}");
        assert!(lvl(&mut e, 0, 1.0).is_empty());
    }

    #[test]
    fn a_running_toy_follows_a_lower_maximum_and_a_locked_avatar() {
        let mut e = ready();
        e.set_integrations(adult());
        e.on_integration(Event::Toys { source: ToySource::Intiface, toys: vec![vibe("bp:0")] }, Instant::now());
        let go = |e: &mut Engine, level| e.on_server(ServerMsg::ToyLevel { toy: "bp:0".into(), function: 0, level }, Instant::now());
        go(&mut e, 1.0);
        let mut s = e.integrations().clone();
        s.adult.toys.max_level = 20;
        assert!(e.set_integrations(s.clone()).contains(&Action::Toy { toy: "bp:0".into(), function: 0, level: 0.2 }));
        assert!(!e.set_integrations(s).iter().any(|a| matches!(a, Action::Toy { .. })), "nothing changed");
        // An avatar that loads with the panel lock on.
        let mut desc = desc_with(&[(nyamote_protocol::rules::PANEL_LOCK, ParamKind::Bool)]);
        desc.id = Some("avtr_9b0c1d2e-3f40-4a5b-8c6d-7e8f90a1b2c3".into());
        desc.params[0].value = Some(Value::Bool(true));
        assert!(e.on_avatar(desc).contains(&Action::Toy { toy: "bp:0".into(), function: 0, level: 0.0 }));
    }

    #[test]
    fn waking_never_undoes_the_wearers_own_stop() {
        let asleep = || {
            let mut e = ready();
            let mut s = IntegrationSettings::default();
            s.sleep.enabled = true;
            s.sleep.on_sleep = SleepAction::Stop;
            s.sleep.resume_on_wake = true;
            e.set_integrations(s);
            e.on_integration(Event::Sleep(Some(false)), Instant::now());
            e.on_integration(Event::Sleep(Some(true)), Instant::now());
            assert!(!e.sharing());
            e
        };
        let wake = |e: &mut Engine| {
            e.on_integration(Event::Sleep(Some(false)), Instant::now());
            e.sharing()
        };
        assert!(wake(&mut asleep()));
        let mut e = asleep();
        e.set_sharing(true, StopReason::Wearer);
        e.set_sharing(false, StopReason::Wearer);
        assert!(!wake(&mut e), "stopped by hand since");
        let mut e = asleep();
        e.on_vrchat_safe_mode(true);
        assert!(!wake(&mut e), "VRChat's Safe Mode is on");
    }

    #[test]
    fn toys_stop_on_safety_mode_panel_lock_and_disconnect() {
        let mut e = ready();
        e.set_integrations(adult());
        e.on_integration(Event::Toys { source: ToySource::Intiface, toys: vec![vibe("bp:0")] }, Instant::now());
        let go = |e: &mut Engine| e.on_server(ServerMsg::ToyLevel { toy: "bp:0".into(), function: 0, level: 0.4 }, Instant::now());
        let zero = Action::Toy { toy: "bp:0".into(), function: 0, level: 0.0 };
        go(&mut e);
        assert!(e.set_safe_mode(true).contains(&zero));
        e.set_safe_mode(false);
        go(&mut e);
        assert!(e.on_param(nyamote_protocol::rules::PANEL_LOCK, Value::Bool(true)).contains(&zero));
        e.on_param(nyamote_protocol::rules::PANEL_LOCK, Value::Bool(false));
        go(&mut e);
        assert!(e.on_disconnected(super::super::Link::Connecting).contains(&zero));
    }

    #[test]
    fn the_wearers_own_heart_rate_params() {
        use crate::integrations::{HrParam, HrShow};
        let mut e = Engine::new("t", false);
        let mut d = desc_with(&[("HR", ParamKind::Int), ("My/Bpm", ParamKind::Int), ("My/Pulse", ParamKind::Bool), ("My/On", ParamKind::Bool)]);
        d.params.iter_mut().for_each(|p| p.access = Access::ReadWrite);
        e.on_avatar(d);
        e.on_connected();
        e.on_server(ServerMsg::Config { blocklist: vec![], safety_names: vec![] }, Instant::now());
        let mut s = IntegrationSettings::default();
        s.heart_rate.enabled = true;
        let p = |name: &str, show| HrParam { name: name.into(), show };
        s.heart_rate.custom = vec![p(" My/Bpm ", HrShow::Bpm), p("My/Pulse", HrShow::Beat), p("My/On", HrShow::Connected), p("Missing", HrShow::Bpm)];
        e.set_integrations(s);
        let params = |out: Vec<Action>| -> Vec<(String, Value)> {
            out.into_iter().filter_map(|a| if let Action::Osc(OscOut::Param { name, value }) = a { Some((name, value)) } else { None }).collect()
        };
        let out = params(e.on_integration(Event::HeartRate(Some(91)), Instant::now()));
        assert_eq!(out, [("My/Bpm".into(), Value::Int(91)), ("My/Pulse".into(), Value::Bool(true)), ("My/On".into(), Value::Bool(true))],
            "written with the common names off, and HR is not one of them");
        let out = params(e.on_integration(Event::HeartRate(None), Instant::now()));
        assert_eq!(out, [("My/On".into(), Value::Bool(false))], "a lost monitor only clears the connected flag");
    }

    #[test]
    fn heart_rate_goes_to_the_server_and_known_avatar_params() {
        let mut e = Engine::new("t", false);
        let mut d = desc_with(&[("HR", ParamKind::Int), ("HeartRateFloat", ParamKind::Float)]);
        d.params.iter_mut().for_each(|p| p.access = Access::ReadWrite);
        e.on_avatar(d);
        e.on_connected();
        e.on_server(ServerMsg::Config { blocklist: vec![], safety_names: vec![] }, Instant::now());
        let mut s = IntegrationSettings::default();
        assert!(e.on_integration(Event::HeartRate(Some(80)), Instant::now()).is_empty(), "off");
        s.heart_rate.enabled = true;
        s.heart_rate.avatar_params = true;
        e.set_integrations(s);
        let out = e.on_integration(Event::HeartRate(Some(80)), Instant::now());
        assert!(out.contains(&Action::Server(BridgeMsg::HeartRate { bpm: Some(80) })));
        assert!(out.contains(&Action::Osc(OscOut::Param { name: "HR".into(), value: Value::Int(80) })));
        let names: Vec<_> = out.iter().filter_map(|a| if let Action::Osc(OscOut::Param { name, .. }) = a { Some(name.as_str()) } else { None }).collect();
        assert_eq!(names, ["HR", "HeartRateFloat"], "only parameters the avatar has");
        assert!(e.on_integration(Event::HeartRate(Some(80)), Instant::now()).is_empty(), "no repeats");
    }

    #[test]
    fn reconnect_reports_everything_and_turning_off_clears_the_server() {
        let mut e = ready();
        let mut s = IntegrationSettings::default();
        s.heart_rate.enabled = true;
        s.music.enabled = true;
        e.set_integrations(s.clone());
        let t = Some(Track { title: "Song".into(), artist: None, cover: None });
        e.on_integration(Event::HeartRate(Some(72)), Instant::now());
        e.on_integration(Event::Track(t.clone()), Instant::now());

        // A new connection gets the state, the heart rate and the track again.
        e.on_disconnected(super::super::Link::Connecting);
        let out = e.on_connected();
        assert!(out.iter().any(|a| matches!(a, Action::Server(BridgeMsg::Integrations(i)) if i.heart_rate && i.music)), "{out:?}");
        assert!(out.contains(&Action::Server(BridgeMsg::HeartRate { bpm: Some(72) })));
        assert!(out.contains(&Action::Server(BridgeMsg::NowPlaying { track: t })));

        // Turning both off tells the server to drop the old values.
        let out = e.set_integrations(IntegrationSettings::default());
        assert!(out.contains(&Action::Server(BridgeMsg::HeartRate { bpm: None })), "{out:?}");
        assert!(out.contains(&Action::Server(BridgeMsg::NowPlaying { track: None })));
        assert!(out.contains(&Action::Server(BridgeMsg::Integrations(IntegrationState::default()))));

        // Even an all-off state is sent on a new connection: the server may hold an older one.
        e.on_disconnected(super::super::Link::Connecting);
        let out = e.on_connected();
        assert!(out.contains(&Action::Server(BridgeMsg::Integrations(IntegrationState::default()))), "{out:?}");
    }

    #[test]
    fn now_playing_only_when_on() {
        let mut e = ready();
        let t = Some(Track { title: "Song".into(), artist: None, cover: None });
        assert!(e.on_integration(Event::Track(t.clone()), Instant::now()).is_empty());
        let mut s = IntegrationSettings::default();
        s.music.enabled = true;
        e.set_integrations(s);
        assert_eq!(e.on_integration(Event::Track(t.clone()), Instant::now()), [Action::Server(BridgeMsg::NowPlaying { track: t })]);
    }

    fn coyote_engine() -> Engine {
        let mut e = ready();
        let mut s = IntegrationSettings::default();
        s.adult.coyote.enabled = true;
        s.adult.coyote.max = [50, 0];
        s.adult.coyote.labels = ["Thighs".into(), "".into()];
        e.set_integrations(s);
        e
    }

    fn locked() -> (Engine, String) {
        let mut s = IntegrationSettings::default();
        s.adult.chaster.enabled = true;
        s.adult.chaster.token = Some("t".into());
        s.adult.chaster.rules.day_min = 20;
        let mut e = ready();
        e.set_integrations(s);
        let l = LockFound { service: LockService::Chaster, id: "real-id".into(), title: "My week".into(), ends_at: Some(99), frozen: false, test: false, ready: false, emergency: true };
        let id = l.wire_id();
        let out = e.on_integration(Event::Locks { service: LockService::Chaster, locks: vec![l] }, Instant::now());
        let sent = serde_json::to_string(&out.iter().find_map(|a| if let Action::Server(m) = a { Some(m) } else { None }).unwrap()).unwrap();
        assert!(sent.contains(&id) && !sent.contains("real-id") && !sent.contains("My week"), "{sent}");
        (e, id)
    }

    fn lock_cmd(out: &[Action]) -> Option<i32> {
        out.iter().find_map(|a| if let Action::Lock(c) = a { Some(c.seconds) } else { None })
    }

    #[test]
    fn lock_time_stays_inside_the_wearers_limits() {
        let (mut e, id) = locked();
        let t = Instant::now();
        let min = |n: u64| t + Duration::from_secs(60 * n);
        assert_eq!(lock_cmd(&e.on_lock_time("ch:other", 300, t)), None);
        assert_eq!(lock_cmd(&e.on_lock_time(&id, -300, t)), None, "taking time off is not allowed");
        assert_eq!(lock_cmd(&e.on_lock_time(&id, i32::MAX, t)), Some(900), "capped to 15 minutes");
        assert_eq!(lock_cmd(&e.on_lock_time(&id, 300, t + Duration::from_secs(5))), None, "too soon");
        assert_eq!(lock_cmd(&e.on_lock_time(&id, 900, min(1))), Some(300), "only 5 of the 20 minutes are left");
        assert_eq!(lock_cmd(&e.on_lock_time(&id, 60, min(2))), None, "the day is full");
        // A refused change gives its minutes back; a day later all are free again.
        e.on_integration(Event::LockRefused { service: LockService::Chaster, seconds: 300 }, min(2));
        assert_eq!(e.locks_listed()[0].left_s, 300);
        for a in &mut e.integ.lock_added {
            a.at -= DAY_S;
        }
        assert_eq!(e.locks_listed()[0].left_s, 1200);

        let mut s = e.integrations().clone();
        s.adult.chaster.rules.allow_remove = true;
        s.adult.chaster.rules.show_time = false;
        e.set_integrations(s);
        assert_eq!(e.locks_listed()[0].ends_at, None);
        assert_eq!(lock_cmd(&e.on_lock_time(&id, i32::MIN, min(5))), Some(-900));
    }

    #[test]
    fn lock_time_obeys_safety_and_the_switch() {
        let (mut e, id) = locked();
        e.set_safe_mode(true);
        assert_eq!(lock_cmd(&e.on_lock_time(&id, 300, Instant::now())), None);
        e.set_safe_mode(false);
        e.set_sharing(false, StopReason::Wearer);
        assert_eq!(lock_cmd(&e.on_lock_time(&id, 300, Instant::now())), None);
        e.set_sharing(true, StopReason::Wearer);
        let mut s = e.integrations().clone();
        s.adult.chaster.rules.max_min = 0;
        e.set_integrations(s.clone());
        assert_eq!(lock_cmd(&e.on_lock_time(&id, 300, Instant::now())), None, "look only");
        s.adult.chaster.enabled = false;
        let _ = e.set_integrations(s);
        assert!(e.locks_listed().is_empty() && e.status().integrations.locks.is_empty());
    }

    #[test]
    fn estim_shows_only_while_the_box_is_connected() {
        let mut e = coyote_engine();
        let est = |out: &[Action]| out.iter().find_map(|a| if let Action::Server(BridgeMsg::Integrations(i)) = a { Some(i.estim.clone()) } else { None });
        assert!(e.on_server(ServerMsg::EstimStrength { channel: 0, strength: 10 }, Instant::now()).is_empty(), "no box yet");
        let live = EstimLive { strength: vec![0, 0], playing: vec![false, false], battery: Some(80) };
        let out = e.on_integration(Event::Estim(Some(live.clone())), Instant::now());
        assert!(out.contains(&Action::Server(BridgeMsg::EstimStatus { status: Some(live.clone()) })), "{out:?}");
        let estim = est(&out).flatten().expect("listed");
        assert_eq!(estim.channels[0], EstimChannel { label: "Thighs".into(), max: 50 });
        assert_eq!(estim.channels[1].label, "B");
        assert!(e.on_integration(Event::Estim(Some(live)), Instant::now()).is_empty(), "no repeats");
        let out = e.on_integration(Event::Estim(None), Instant::now());
        assert_eq!(est(&out), Some(None));
    }

    #[test]
    fn estim_is_capped_and_stops_with_sharing() {
        let mut e = coyote_engine();
        e.on_integration(Event::Estim(Some(EstimLive::default())), Instant::now());
        let send = |e: &mut Engine, m| e.on_server(m, Instant::now());
        assert_eq!(send(&mut e, ServerMsg::EstimStrength { channel: 0, strength: 200 }), [Action::Estim(EstimCmd::Strength { channel: 0, strength: 50 })]);
        assert!(send(&mut e, ServerMsg::EstimStrength { channel: 1, strength: 5 }).is_empty(), "max 0 hides B");
        assert!(send(&mut e, ServerMsg::EstimStrength { channel: 9, strength: 5 }).is_empty());
        let out = send(&mut e, ServerMsg::EstimWave { channel: 0, wave: vec![EstimStep(5, 150)] });
        assert_eq!(out, [Action::Estim(EstimCmd::Wave { channel: 0, wave: vec![EstimStep(10, 100)] })]);
        let out = e.set_sharing(false, StopReason::Wearer);
        assert!(out.contains(&Action::Estim(EstimCmd::Stop(None))), "{out:?}");
        assert!(send(&mut e, ServerMsg::EstimStrength { channel: 0, strength: 10 }).is_empty(), "nothing while stopped");
        assert_eq!(send(&mut e, ServerMsg::EstimStop { channel: Some(0) }), [Action::Estim(EstimCmd::Stop(Some(0)))], "stop always works");
        e.set_sharing(true, StopReason::Wearer);
        send(&mut e, ServerMsg::EstimStrength { channel: 0, strength: 10 });
        assert!(e.set_safe_mode(true).contains(&Action::Estim(EstimCmd::Stop(None))));
        e.set_safe_mode(false);
        assert!(!e.set_safe_mode(true).contains(&Action::Estim(EstimCmd::Stop(None))), "nothing ran since");
    }

    #[test]
    fn a_safety_trigger_stops_what_viewers_run_without_the_server() {
        let stop = Action::Estim(EstimCmd::Stop(None));
        let go = ServerMsg::EstimStrength { channel: 0, strength: 10 };
        let on = Value::Bool(true);
        let ways: [fn(&mut Engine, Value) -> Vec<Action>; 3] = [
            |e, v| e.on_param("Nyamote/Safety/2", v),
            |e, v| e.set_safety(2, v == Value::Bool(true)),
            |e, v| e.on_server(ServerMsg::Set { name: "Nyamote/Safety/2".into(), value: v }, Instant::now()),
        ];
        for way in ways {
            let mut e = coyote_engine();
            e.on_integration(Event::Estim(Some(EstimLive::default())), Instant::now());
            assert_eq!(e.on_server(go.clone(), Instant::now()).len(), 1);
            assert!(way(&mut e, on).contains(&stop), "it stops at once");
            assert!(e.on_server(go.clone(), Instant::now()).is_empty(), "nothing starts while it is on");
            way(&mut e, Value::Bool(false));
            assert_eq!(e.on_server(go.clone(), Instant::now()).len(), 1, "off again");
        }
    }

    #[test]
    fn turning_the_box_off_clears_the_panel() {
        let mut e = coyote_engine();
        e.on_integration(Event::Estim(Some(EstimLive::default())), Instant::now());
        let out = e.set_integrations(IntegrationSettings::default());
        assert!(out.contains(&Action::Server(BridgeMsg::EstimStatus { status: None })), "{out:?}");
        assert!(out.iter().any(|a| matches!(a, Action::Server(BridgeMsg::Integrations(i)) if i.estim.is_none())));
        assert!(e.on_server(ServerMsg::EstimStop { channel: None }, Instant::now()).is_empty());
    }

    fn sleep(e: &mut Engine, state: Option<bool>) -> Vec<Action> {
        e.on_integration(Event::Sleep(state), Instant::now())
    }

    #[test]
    fn sleep_stops_sharing_or_applies_a_look() {
        let mut e = ready();
        let mut s = IntegrationSettings::default();
        s.sleep.enabled = true;
        e.set_integrations(s.clone());
        assert!(e.on_param("Nyamote/Sleep", Value::Bool(true)).is_empty(), "only OyasumiVR counts");
        assert!(e.status().sharing);
        let out = sleep(&mut e, Some(true));
        assert!(out.contains(&Action::Server(BridgeMsg::Sharing { on: false, reason: Some(StopReason::Asleep) })));
        let out = sleep(&mut e, Some(false));
        assert!(!out.iter().any(|a| matches!(a, Action::Server(_))), "no auto-resume by default");
        assert!(!e.status().sharing);

        e.set_sharing(true, StopReason::Wearer);
        s.sleep.resume_on_wake = true;
        e.set_integrations(s.clone());
        sleep(&mut e, Some(true));
        let out = sleep(&mut e, Some(false));
        assert!(out.contains(&Action::Server(BridgeMsg::Sharing { on: true, reason: None })));

        // OyasumiVR closing while asleep wakes nobody up.
        sleep(&mut e, Some(true));
        let out = sleep(&mut e, None);
        assert!(!out.iter().any(|a| matches!(a, Action::Server(BridgeMsg::Sharing { .. }))));
        assert!(!e.status().sharing && !e.status().integrations.oyasumi);

        e.set_sharing(true, StopReason::Wearer);
        s.sleep.on_sleep = SleepAction::Look;
        s.sleep.look = Some(9);
        e.set_integrations(s);
        sleep(&mut e, Some(false));
        let out = sleep(&mut e, Some(true));
        assert_eq!(out, [Action::Server(BridgeMsg::UseLook { look: 9 })]);
        assert!(e.status().sharing);

        // An avatar with its own preset for the night.
        let mut s = e.integrations().clone();
        s.sleep.looks = [(super::super::tests::AV.to_string(), 12), ("avtr_other".to_string(), 13)].into();
        e.set_integrations(s);
        sleep(&mut e, Some(false));
        assert_eq!(sleep(&mut e, Some(true)), [Action::Server(BridgeMsg::UseLook { look: 12 })]);
    }

    #[test]
    fn the_panel_shows_awake_or_asleep_when_asked() {
        let mut e = ready();
        let mut s = IntegrationSettings::default();
        s.sleep.enabled = true;
        s.sleep.on_sleep = SleepAction::Nothing;
        e.set_integrations(s.clone());
        let sent = |out: &[Action]| {
            out.iter().find_map(|a| if let Action::Server(BridgeMsg::Integrations(i)) = a { Some(i.asleep) } else { None })
        };
        assert_eq!(sent(&sleep(&mut e, Some(true))), None, "not shown unless switched on");
        s.sleep.show_on_panel = true;
        assert_eq!(sent(&e.set_integrations(s.clone())), Some(Some(true)));
        assert_eq!(sent(&sleep(&mut e, Some(false))), Some(Some(false)));
        assert_eq!(sent(&sleep(&mut e, None)), Some(None), "OyasumiVR closed");
        sleep(&mut e, Some(true));
        s.sleep.enabled = false;
        assert_eq!(sent(&e.set_integrations(s)), Some(None));
    }
}
