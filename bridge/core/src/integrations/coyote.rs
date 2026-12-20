//! DG-LAB Coyote 3.0 e-stim box over Bluetooth LE (the 2.0 is in `coyote2`), from DG-LAB's public protocol notes
//! (github.com/dungeonlab-open/dglab-bluetooth-protocol).
//!
//! The box wants a `B0` frame every 100 ms: an optional strength change and four 25 ms waveform slices
//! per channel. Viewers send a whole looping waveform once; this module plays it, so the server never
//! streams at 25 ms. Strength changes carry a sequence number and wait for the box's `B1` answer, which
//! also reports the real strength (the wearer can turn the dials on the box at any time).
//!
//! On connect both channels go to strength 0. When the task ends (turned off, bridge closing) it
//! writes strength 0 before it lets go.

use std::time::{Duration, Instant};

use nyamote_protocol::bridge::{EstimLive, EstimStep, ESTIM_FREQ, ESTIM_MAX_STRENGTH, MAX_ESTIM_STEPS};
use tokio::sync::mpsc;

use super::Event;

/// The name the box advertises.
pub const DEVICE_NAME: &str = "47L121000";
/// What the panel calls it.
pub const MODEL: &str = "DG-LAB Coyote";
/// Service and characteristics (16-bit ids on the Bluetooth base UUID).
pub const SERVICE: u16 = 0x180C;
pub const WRITE: u16 = 0x150A;
pub const NOTIFY: u16 = 0x150B;
pub const BATTERY_SERVICE: u16 = 0x180A;
pub const BATTERY: u16 = 0x1500;
/// One frame every 100 ms: four 25 ms slices per channel.
pub const TICK: Duration = Duration::from_millis(100);
/// A strength change the box never answered is sent again after this.
const ANSWER_TIMEOUT: Duration = Duration::from_millis(1000);
/// Two channels, A and B.
pub const CHANNELS: usize = 2;

/// From the engine (already checked and capped there).
#[derive(Debug, Clone, PartialEq)]
pub enum EstimCmd {
    /// Strength 0–200 on one channel.
    Strength { channel: u8, strength: u8 },
    /// Loop this waveform on one channel; empty stops its output.
    Wave { channel: u8, wave: Vec<EstimStep> },
    /// Strength 0 and no waveform, on one channel or both.
    Stop(Option<u8>),
    /// The wearer's caps per channel; a strength above one comes down to it.
    Limits([u8; CHANNELS]),
}

/// DG-LAB's waveform frequency (pulse period 10–1000 ms) as the byte the box takes (10–240).
pub fn freq_byte(period_ms: u16) -> u8 {
    let v = period_ms.clamp(ESTIM_FREQ.0, ESTIM_FREQ.1);
    let b = match v {
        0..=100 => v,
        101..=600 => (v - 100) / 5 + 100,
        _ => (v - 600) / 10 + 200,
    };
    b.clamp(10, 240) as u8
}

/// A waveform with every value in range and at most [`MAX_ESTIM_STEPS`] slices.
pub fn clean_wave(wave: Vec<EstimStep>) -> Vec<EstimStep> {
    wave.into_iter()
        .take(MAX_ESTIM_STEPS)
        .map(|EstimStep(f, i)| EstimStep(f.clamp(ESTIM_FREQ.0, ESTIM_FREQ.1), i.min(100)))
        .collect()
}

/// The box's state as this module tracks it. Pure, so the tests drive it without a device.
#[derive(Debug, Clone)]
pub struct Coyote {
    target: [u8; CHANNELS],
    /// What the box last reported; `None` until it answers once.
    actual: [Option<u8>; CHANNELS],
    limit: [u8; CHANNELS],
    waves: [Vec<EstimStep>; CHANNELS],
    pos: [usize; CHANNELS],
    seq: u8,
    /// A strength change on its way: its sequence number and when it was sent.
    pending: Option<(u8, Instant)>,
    pub battery: Option<u8>,
}

impl Default for Coyote {
    fn default() -> Self {
        Self::new([ESTIM_MAX_STRENGTH; CHANNELS])
    }
}

impl Coyote {
    pub fn new(limit: [u8; CHANNELS]) -> Self {
        Self { target: [0; CHANNELS], actual: [None; CHANNELS], limit, waves: Default::default(), pos: [0; CHANNELS], seq: 0, pending: None, battery: None }
    }

    pub fn apply(&mut self, cmd: EstimCmd) {
        match cmd {
            EstimCmd::Strength { channel, strength } => {
                if let Some(c) = ch(channel) {
                    self.target[c] = strength.min(self.limit[c]).min(ESTIM_MAX_STRENGTH);
                }
            }
            EstimCmd::Wave { channel, wave } => {
                if let Some(c) = ch(channel) {
                    self.waves[c] = clean_wave(wave);
                    self.pos[c] = 0;
                }
            }
            EstimCmd::Stop(channel) => {
                for c in 0..CHANNELS {
                    if channel.is_none_or(|n| usize::from(n) == c) {
                        self.target[c] = 0;
                        self.waves[c].clear();
                    }
                }
            }
            EstimCmd::Limits(limit) => {
                for c in 0..CHANNELS {
                    self.limit[c] = limit[c].min(ESTIM_MAX_STRENGTH);
                    self.target[c] = self.target[c].min(self.limit[c]);
                }
            }
        }
    }

    /// The next `B0` frame.
    pub fn frame(&mut self, now: Instant) -> [u8; 20] {
        let mut f = [0u8; 20];
        f[0] = 0xB0;
        if self.pending.is_some_and(|(_, at)| now.saturating_duration_since(at) >= ANSWER_TIMEOUT) {
            self.pending = None;
        }
        let differs: Vec<bool> = (0..CHANNELS).map(|c| self.actual[c] != Some(self.target[c])).collect();
        if self.pending.is_none() && differs.iter().any(|d| *d) {
            self.seq = self.seq % 15 + 1;
            self.pending = Some((self.seq, now));
            // Mode 0b11: absolute; 0b00: leave the channel's strength as it is.
            let mode = |c: usize| if differs[c] { 0b11 } else { 0b00 };
            f[1] = (self.seq << 4) | (mode(0) << 2) | mode(1);
            f[2] = self.target[0];
            f[3] = self.target[1];
        }
        for c in 0..CHANNELS {
            let (fo, io) = (4 + c * 8, 8 + c * 8);
            let wave = &self.waves[c];
            if wave.is_empty() || self.target[c] == 0 {
                // An intensity over 100 makes the box skip this channel's slices: no output.
                f[fo..fo + 4].copy_from_slice(&[10; 4]);
                f[io..io + 4].copy_from_slice(&[0, 0, 0, 101]);
                continue;
            }
            for k in 0..4 {
                let EstimStep(period, intensity) = wave[(self.pos[c] + k) % wave.len()];
                f[fo + k] = freq_byte(period);
                f[io + k] = intensity.min(100);
            }
            self.pos[c] = (self.pos[c] + 4) % wave.len();
        }
        f
    }

    /// A `B1` notification. Returns true when the reported state changed.
    pub fn on_notify(&mut self, data: &[u8]) -> bool {
        let [0xB1, seq, a, b, ..] = *data else { return false };
        if self.pending.is_some_and(|(s, _)| s == seq) {
            self.pending = None;
        }
        if seq == 0 {
            // The wearer turned a dial on the box: that is the new strength.
            self.target = [a, b];
        }
        let before = self.actual;
        self.actual = [Some(a), Some(b)];
        before != self.actual
    }

    /// The `B0` that leaves both channels at strength 0 with no output.
    pub fn off_frame() -> [u8; 20] {
        let mut c = Coyote::default();
        c.frame(Instant::now())
    }

    pub fn live(&self) -> EstimLive {
        EstimLive {
            strength: self.actual.iter().map(|a| a.unwrap_or(0)).collect(),
            playing: (0..CHANNELS).map(|c| !self.waves[c].is_empty() && self.target[c] > 0).collect(),
            battery: self.battery,
        }
    }
}

fn ch(channel: u8) -> Option<usize> {
    (usize::from(channel) < CHANNELS).then_some(usize::from(channel))
}

/// Keeps the box connected and plays what the engine sends. Ends when the sender is dropped.
pub async fn run(mut rx: mpsc::UnboundedReceiver<EstimCmd>, events: mpsc::UnboundedSender<Event>) {
    let mut limit = [ESTIM_MAX_STRENGTH; CHANNELS];
    loop {
        match ble::session(&mut rx, &events, &mut limit).await {
            Ok(true) => return,
            Ok(false) => {}
            Err(e) => tracing::debug!("Coyote: {e:#}"),
        }
        if events.send(Event::Estim(None)).is_err() {
            return;
        }
        // Wait before looking again; commands meanwhile are dropped (nothing to drive), limits kept.
        let wait = tokio::time::sleep(Duration::from_secs(5));
        tokio::pin!(wait);
        loop {
            tokio::select! {
                _ = &mut wait => break,
                cmd = rx.recv() => match cmd {
                    None => return,
                    Some(EstimCmd::Limits(l)) => limit = l,
                    Some(_) => {}
                },
            }
        }
    }
}

mod ble {
    use anyhow::{anyhow, Context, Result};
    use btleplug::api::{bleuuid::uuid_from_u16, CharPropFlags, Central, Manager as _, Peripheral as _, ScanFilter, WriteType};
    use btleplug::platform::Manager;
    use futures_util::StreamExt;
    use tokio::sync::mpsc;

    use super::super::coyote2::{self, Coyote2, DEVICE_NAME as V2_NAME};
    use super::{Coyote, EstimCmd, Event, BATTERY, CHANNELS, DEVICE_NAME, NOTIFY, TICK, WRITE};

    /// A connected Coyote 2.0: strength and waveforms on their own characteristics, waves every tick.
    async fn coyote2_session(
        found: &btleplug::platform::Peripheral,
        rx: &mut mpsc::UnboundedReceiver<EstimCmd>,
        events: &mpsc::UnboundedSender<Event>,
        limit: &mut [u8; CHANNELS],
    ) -> Result<bool> {
        let chars = found.characteristics();
        let find = |id: u128| chars.iter().find(|c| c.uuid.as_u128() == id).cloned();
        let power = find(coyote2::POWER).ok_or_else(|| anyhow!("no power characteristic"))?;
        let waves = [find(coyote2::WAVE[0]), find(coyote2::WAVE[1])];
        let [Some(wave_a), Some(wave_b)] = waves else { return Err(anyhow!("no waveform characteristics")) };
        let battery = find(coyote2::BATTERY);
        found.subscribe(&power).await?;
        let mut stream = found.notifications().await?;

        let mut box_ = Coyote2::new(*limit);
        let read_battery = |box_: &mut Coyote2, v: Vec<u8>| box_.battery = v.first().map(|b| (*b).min(100));
        if let Some(b) = &battery {
            if let Ok(v) = found.read(b).await {
                read_battery(&mut box_, v);
            }
        }
        if let Ok(v) = found.read(&power).await {
            box_.on_power(&v);
        }
        let _ = events.send(Event::Estim(Some(box_.live())));
        let mut last = box_.live();
        let mut tick = tokio::time::interval(TICK);
        let mut battery_tick = tokio::time::interval(std::time::Duration::from_secs(60));
        battery_tick.tick().await;
        let result = loop {
            tokio::select! {
                _ = tick.tick() => {
                    let w = box_.tick(std::time::Instant::now());
                    let mut writes = Vec::new();
                    if let Some(p) = w.power { writes.push((&power, p)); }
                    if let Some(a) = w.waves[0] { writes.push((&wave_a, a)); }
                    if let Some(b) = w.waves[1] { writes.push((&wave_b, b)); }
                    let mut failed = None;
                    for (c, v) in writes {
                        if let Err(e) = found.write(c, &v, WriteType::WithResponse).await {
                            failed = Some(e);
                            break;
                        }
                    }
                    if let Some(e) = failed {
                        break Err(anyhow!(e).context("write"));
                    }
                }
                _ = battery_tick.tick() => {
                    if let Some(b) = &battery {
                        if let Ok(v) = found.read(b).await {
                            read_battery(&mut box_, v);
                        }
                    }
                }
                cmd = rx.recv() => match cmd {
                    None => break Ok(true),
                    Some(cmd) => {
                        if let EstimCmd::Limits(l) = cmd { *limit = l; }
                        box_.apply(cmd);
                    }
                },
                n = stream.next() => match n {
                    Some(n) if n.uuid == power.uuid => { box_.on_power(&n.value); }
                    Some(_) => {}
                    None => break Err(anyhow!("the box went away")),
                },
            }
            let now = box_.live();
            if now != last {
                last = now.clone();
                if events.send(Event::Estim(Some(now))).is_err() {
                    break Ok(true);
                }
            }
        };
        // Leave the box at strength 0, whatever happens next.
        let _ = found.write(&power, &coyote2::power_bytes(0, 0), WriteType::WithResponse).await;
        result
    }

    /// One connection. `Ok(true)`: the sender was dropped, stop for good.
    pub async fn session(rx: &mut mpsc::UnboundedReceiver<EstimCmd>, events: &mpsc::UnboundedSender<Event>, limit: &mut [u8; CHANNELS]) -> Result<bool> {
        let manager = Manager::new().await?;
        let adapter = manager.adapters().await?.into_iter().next().ok_or_else(|| anyhow!("no Bluetooth adapter"))?;
        adapter.start_scan(ScanFilter::default()).await?;
        let (found, v2) = 'find: loop {
            for p in adapter.peripherals().await? {
                let name = p.properties().await?.and_then(|p| p.local_name).unwrap_or_default();
                if name == DEVICE_NAME || name == V2_NAME {
                    break 'find (p, name == V2_NAME);
                }
            }
            let wait = tokio::time::sleep(std::time::Duration::from_secs(2));
            tokio::pin!(wait);
            loop {
                tokio::select! {
                    _ = &mut wait => break,
                    cmd = rx.recv() => match cmd {
                        None => { let _ = adapter.stop_scan().await; return Ok(true) }
                        Some(EstimCmd::Limits(l)) => *limit = l,
                        Some(_) => {}
                    },
                }
            }
        };
        let _ = adapter.stop_scan().await;
        found.connect().await.context("connect")?;
        found.discover_services().await?;
        if v2 {
            let result = coyote2_session(&found, rx, events, limit).await;
            let _ = found.disconnect().await;
            return result;
        }
        let chars = found.characteristics();
        let find = |id: u16| chars.iter().find(|c| c.uuid == uuid_from_u16(id)).cloned();
        let write = find(WRITE).ok_or_else(|| anyhow!("no write characteristic"))?;
        let notify = find(NOTIFY).ok_or_else(|| anyhow!("no notify characteristic"))?;
        let battery = find(BATTERY);
        let kind = if write.properties.contains(CharPropFlags::WRITE_WITHOUT_RESPONSE) { WriteType::WithoutResponse } else { WriteType::WithResponse };
        found.subscribe(&notify).await?;
        let mut stream = found.notifications().await?;

        let mut box_ = Coyote::new(*limit);
        let read_battery = |box_: &mut Coyote, v: Vec<u8>| box_.battery = v.first().map(|b| (*b).min(100));
        if let Some(b) = &battery {
            if let Ok(v) = found.read(b).await {
                read_battery(&mut box_, v);
            }
        }
        let _ = events.send(Event::Estim(Some(box_.live())));
        let mut last = box_.live();
        let mut tick = tokio::time::interval(TICK);
        let mut battery_tick = tokio::time::interval(std::time::Duration::from_secs(60));
        battery_tick.tick().await;
        let result = loop {
            tokio::select! {
                _ = tick.tick() => {
                    let f = box_.frame(std::time::Instant::now());
                    if let Err(e) = found.write(&write, &f, kind).await {
                        break Err(anyhow!(e).context("write"));
                    }
                }
                _ = battery_tick.tick() => {
                    if let Some(b) = &battery {
                        if let Ok(v) = found.read(b).await {
                            read_battery(&mut box_, v);
                        }
                    }
                }
                cmd = rx.recv() => match cmd {
                    None => break Ok(true),
                    Some(cmd) => {
                        if let EstimCmd::Limits(l) = cmd { *limit = l; }
                        box_.apply(cmd);
                    }
                },
                n = stream.next() => match n {
                    Some(n) if n.uuid == notify.uuid => { box_.on_notify(&n.value); }
                    Some(_) => {}
                    None => break Err(anyhow!("the box went away")),
                },
            }
            let now = box_.live();
            if now != last {
                last = now.clone();
                if events.send(Event::Estim(Some(now))).is_err() {
                    break Ok(true);
                }
            }
        };
        // Leave the box at strength 0, whatever happens next.
        let _ = found.write(&write, &Coyote::off_frame(), WriteType::WithResponse).await;
        let _ = found.disconnect().await;
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frequency_bytes_follow_dglab_conversion() {
        let pairs = [(10, 10), (20, 20), (50, 50), (100, 100), (110, 102), (150, 110), (650, 205), (680, 208), (750, 215), (1000, 240)];
        for (ms, b) in pairs {
            assert_eq!(freq_byte(ms), b, "{ms} ms");
        }
        assert_eq!(freq_byte(0), 10);
        assert_eq!(freq_byte(5000), 240);
    }

    #[test]
    fn first_frame_sets_both_channels_to_zero_then_waits_for_the_answer() {
        let mut c = Coyote::default();
        let t = Instant::now();
        let f = c.frame(t);
        assert_eq!(f[0], 0xB0);
        assert_eq!(f[1], 0x1F, "seq 1, both channels absolute");
        assert_eq!((f[2], f[3]), (0, 0));
        assert_eq!(&f[8..12], &[0, 0, 0, 101], "no waveform: channel A muted");
        assert_eq!(&f[16..20], &[0, 0, 0, 101]);
        // No answer yet: no new strength change.
        c.apply(EstimCmd::Strength { channel: 0, strength: 20 });
        assert_eq!(c.frame(t + TICK)[1], 0);
        assert!(c.on_notify(&[0xB1, 1, 0, 0]));
        let f = c.frame(t + TICK * 2);
        assert_eq!(f[1], 0x2C, "seq 2, A absolute, B unchanged");
        assert_eq!(f[2], 20);
    }

    #[test]
    fn an_unanswered_change_is_sent_again() {
        let mut c = Coyote::default();
        let t = Instant::now();
        assert_ne!(c.frame(t)[1], 0);
        assert_eq!(c.frame(t + Duration::from_millis(500))[1], 0);
        assert_ne!(c.frame(t + Duration::from_millis(1100))[1], 0);
    }

    #[test]
    fn strength_is_held_to_the_wearers_limit() {
        let mut c = Coyote::new([30, 200]);
        c.apply(EstimCmd::Strength { channel: 0, strength: 150 });
        c.apply(EstimCmd::Strength { channel: 1, strength: 250 });
        c.apply(EstimCmd::Strength { channel: 7, strength: 9 });
        let f = c.frame(Instant::now());
        assert_eq!((f[2], f[3]), (30, 200));
        c.apply(EstimCmd::Limits([10, 10]));
        assert_eq!(c.target, [10, 10]);
    }

    #[test]
    fn waveforms_loop_four_slices_at_a_time() {
        let mut c = Coyote::default();
        c.on_notify(&[0xB1, 0, 0, 0]);
        c.apply(EstimCmd::Strength { channel: 1, strength: 10 });
        let wave: Vec<_> = (0..6).map(|i| EstimStep(10, i * 10)).collect();
        c.apply(EstimCmd::Wave { channel: 1, wave });
        let t = Instant::now();
        assert_eq!(&c.frame(t)[16..20], &[0, 10, 20, 30]);
        assert_eq!(&c.frame(t)[16..20], &[40, 50, 0, 10], "wraps around");
        assert_eq!(&c.frame(t)[8..12], &[0, 0, 0, 101], "A has no wave");
        assert!(c.live().playing[1]);
        c.apply(EstimCmd::Stop(Some(1)));
        assert_eq!(&c.frame(t)[16..20], &[0, 0, 0, 101]);
        assert_eq!(c.target, [0, 0]);
    }

    #[test]
    fn the_wearers_dial_becomes_the_target() {
        let mut c = Coyote::default();
        c.frame(Instant::now());
        assert!(c.on_notify(&[0xB1, 0, 35, 0]));
        assert_eq!(c.target, [35, 0]);
        assert_eq!(c.live().strength, vec![35, 0]);
        assert_eq!(c.frame(Instant::now())[1], 0, "nothing to change");
        assert!(!c.on_notify(&[0xB1, 0, 35, 0]));
        assert!(!c.on_notify(&[0xB0, 1, 2, 3]));
        assert!(!c.on_notify(&[0xB1]));
    }

    #[test]
    fn waves_are_cleaned() {
        let w = clean_wave(vec![EstimStep(1, 200), EstimStep(5000, 50)]);
        assert_eq!(w, vec![EstimStep(10, 100), EstimStep(1000, 50)]);
        assert_eq!(clean_wave(vec![EstimStep(10, 1); 1000]).len(), MAX_ESTIM_STEPS);
    }

    #[test]
    fn the_off_frame_zeroes_both_channels() {
        let f = Coyote::off_frame();
        assert_eq!((f[1] & 0x0F, f[2], f[3]), (0x0F, 0, 0));
    }
}
