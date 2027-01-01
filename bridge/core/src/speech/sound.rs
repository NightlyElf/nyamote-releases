//! Sound from one source, as the recogniser takes it, on Windows. For Linux see `sound_linux.rs`.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use anyhow::{ensure, Result};
use wasapi::{AudioCaptureClient, AudioClient, Device, DeviceEnumerator, DeviceState, Direction, Handle, SampleType, StreamMode, WaveFormat};

use super::listen::RATE;
use super::Mic;

/// The recogniser gets this much sound at a time.
const STEP: usize = RATE / 10;
/// Windows keeps only about 30 ms of one program's sound, however much is asked for, so it is fetched
/// as soon as Windows says there is some, or after this long.
const WAIT_MS: u32 = 20;

/// How often to look whether the picked microphone is back.
const LOOK: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Source<'a> {
    /// Everything this program plays, by its process id.
    Game(u32),
    /// This microphone. Empty, or while it is gone: the default one.
    Mic(&'a str),
}

/// Once for each listening thread.
pub fn init() {
    let _ = wasapi::initialize_mta();
}

pub fn mics() -> Result<Vec<Mic>> {
    let all = DeviceEnumerator::new()?.get_device_collection(Direction::Capture)?;
    let mut out = Vec::new();
    for i in 0..all.get_nbr_devices()? {
        // One that goes away meanwhile is no reason to hide the others.
        let Ok(d) = all.get_device_at_index(i) else { continue };
        if let (Ok(id), Ok(name)) = (d.get_id(), d.get_friendlyname()) {
            out.push(Mic { id, name });
        }
    }
    Ok(out)
}

/// The microphone with this id, if it is there and switched on.
fn there(id: &str) -> Option<Device> {
    let d = DeviceEnumerator::new().ok()?.get_device(id).ok()?;
    matches!(d.get_state(), Ok(DeviceState::Active)).then_some(d)
}

pub struct Sound {
    client: AudioClient,
    capture: AudioCaptureClient,
    /// Windows sets it when there is sound to fetch.
    more: Handle,
    bytes: VecDeque<u8>,
    /// The picked microphone while the default one stands in for it, and when it was last looked for.
    gone: Option<(String, Instant)>,
}

impl Drop for Sound {
    fn drop(&mut self) {
        let _ = self.client.stop_stream();
    }
}

impl Sound {
    pub fn open(source: Source) -> Result<Self> {
        let mut gone = None;
        let mut client = match source {
            Source::Game(pid) => AudioClient::new_application_loopback_client(pid, true)?,
            Source::Mic(id) => {
                let picked = if id.is_empty() { None } else { there(id) };
                if picked.is_none() && !id.is_empty() {
                    gone = Some((id.to_owned(), Instant::now()));
                }
                match picked {
                    Some(d) => d,
                    None => DeviceEnumerator::new()?.get_default_device(Direction::Capture)?,
                }
                .get_iaudioclient()?
            }
        };
        let format = WaveFormat::new(16, 16, SampleType::Int, RATE, 1, None);
        let mode = StreamMode::EventsShared { autoconvert: true, buffer_duration_hns: 2_000_000 };
        client.initialize_client(&format, Direction::Capture, mode, None)?;
        let more = client.set_get_eventhandle()?;
        let capture = client.get_audiocaptureclient()?;
        client.start_stream()?;
        Ok(Self { client, capture, more, bytes: VecDeque::new(), gone })
    }

    /// Wait for more. Nothing new in time is fine: silence sends nothing.
    pub fn wait(&self) {
        let _ = self.more.wait_for_event(WAIT_MS);
    }

    /// The sound since the last time, once there is enough of it.
    pub fn pull(&mut self) -> Result<Vec<i16>> {
        if let Some((id, at)) = self.gone.as_mut().filter(|g| g.1.elapsed() >= LOOK) {
            *at = Instant::now();
            // Whoever listens opens it again, and gets the right one.
            ensure!(there(id).is_none(), "Your microphone is back");
        }
        while self.capture.get_next_packet_size()?.unwrap_or(0) > 0 {
            self.capture.read_from_device_to_deque(&mut self.bytes)?;
        }
        if self.bytes.len() < STEP * 2 {
            return Ok(Vec::new());
        }
        let n = self.bytes.len() / 2;
        let raw: Vec<u8> = self.bytes.drain(..n * 2).collect();
        Ok(raw.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect())
    }
}
