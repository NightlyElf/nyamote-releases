//! Sound from one source, as the recogniser takes it, on Linux. It goes through PulseAudio's own library,
//! which PipeWire answers too. The library is loaded only when something listens, so the bridge also
//! runs where it is missing. Everything here stays on the listening thread.

use std::collections::VecDeque;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use anyhow::{bail, ensure, Context, Result};
use libloading::os::unix::{Library, RTLD_LOCAL, RTLD_NOW};

use super::listen::RATE;
use super::Mic;

/// The recogniser gets this much sound at a time.
const STEP: usize = RATE / 10;
const WAIT_MS: u64 = 20;
/// How often to look for new streams: VRChat opens one per kind of sound, and new ones for videos.
const LOOK: Duration = Duration::from_secs(2);
/// A stream that sent nothing for this long is silent, and the others don't wait for it.
const QUIET: Duration = Duration::from_millis(300);
const PATIENCE: Duration = Duration::from_secs(5);

const READY: c_int = 4;
const STREAM_READY: c_int = 2;
const S16LE: c_int = 3;
const NO_AUTOSPAWN: c_int = 1;
/// Stay with this stream or microphone, and end with it. Otherwise PipeWire goes on with the default device
/// when it is gone, which can be everything the PC plays.
const DONT_MOVE: c_int = 0x200;
const ADJUST_LATENCY: c_int = 0x2000;
/// Listening alone doesn't keep the sound card awake.
const LET_IT_SLEEP: c_int = 0x8000;
/// Keep the library in memory: some don't like being unloaded.
pub(super) const RTLD_NODELETE: c_int = 0x1000;

/// How often to look whether the picked microphone is back.
const BACK: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Source<'a> {
    /// Everything VRChat plays, by its process id.
    Game(u32),
    /// This microphone. Empty, or while it is gone: the default one.
    Mic(&'a str),
}

/// Once for each listening thread. Nothing to do here.
pub fn init() {}

type Ptr = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy)]
struct Spec {
    format: c_int,
    rate: u32,
    channels: u8,
}

#[repr(C)]
struct Attr {
    max: u32,
    target: u32,
    prebuf: u32,
    least: u32,
    fragment: u32,
}

/// `pa_sink_input_info`, up to the last field needed.
#[repr(C)]
struct InputInfo {
    index: u32,
    name: *const c_char,
    owner: u32,
    client: u32,
    sink: u32,
    spec: Spec,
    map: Map,
    volume: Volume,
    buffer_usec: u64,
    sink_usec: u64,
    resample: *const c_char,
    driver: *const c_char,
    mute: c_int,
    props: Ptr,
}

#[repr(C)]
struct Map {
    channels: u8,
    map: [c_int; 32],
}

#[repr(C)]
struct Volume {
    channels: u8,
    values: [u32; 32],
}

/// `pa_source_info`, up to the last field needed.
#[repr(C)]
struct SourceInfo {
    name: *const c_char,
    index: u32,
    description: *const c_char,
}

type SourceCb = unsafe extern "C" fn(Ptr, *const SourceInfo, c_int, Ptr);
type InputCb = unsafe extern "C" fn(Ptr, *const InputInfo, c_int, Ptr);

/// Fills a struct with the functions of the library, by name.
macro_rules! api {
    ($($field:ident = $name:literal: $ty:ty;)*) => {
        struct Api { $($field: $ty,)* _lib: Library }
        impl Api {
            fn load() -> Result<Self> {
                // SAFETY: the system's PulseAudio client library; the types match its headers.
                unsafe {
                    let lib = Library::open(Some("libpulse.so.0"), RTLD_NOW | RTLD_LOCAL | RTLD_NODELETE)
                        .context("Listening needs PulseAudio's library (libpulse), also with PipeWire")?;
                    Ok(Self { $($field: *lib.get::<$ty>(concat!($name, "\0").as_bytes())?,)* _lib: lib })
                }
            }
        }
    };
}

api! {
    loop_new = "pa_mainloop_new": unsafe extern "C" fn() -> Ptr;
    loop_free = "pa_mainloop_free": unsafe extern "C" fn(Ptr);
    loop_api = "pa_mainloop_get_api": unsafe extern "C" fn(Ptr) -> Ptr;
    loop_prepare = "pa_mainloop_prepare": unsafe extern "C" fn(Ptr, c_int) -> c_int;
    loop_poll = "pa_mainloop_poll": unsafe extern "C" fn(Ptr) -> c_int;
    loop_dispatch = "pa_mainloop_dispatch": unsafe extern "C" fn(Ptr) -> c_int;
    ctx_new = "pa_context_new": unsafe extern "C" fn(Ptr, *const c_char) -> Ptr;
    ctx_connect = "pa_context_connect": unsafe extern "C" fn(Ptr, *const c_char, c_int, *const c_void) -> c_int;
    ctx_state = "pa_context_get_state": unsafe extern "C" fn(Ptr) -> c_int;
    ctx_disconnect = "pa_context_disconnect": unsafe extern "C" fn(Ptr);
    ctx_unref = "pa_context_unref": unsafe extern "C" fn(Ptr);
    inputs = "pa_context_get_sink_input_info_list": unsafe extern "C" fn(Ptr, InputCb, Ptr) -> Ptr;
    sources = "pa_context_get_source_info_list": unsafe extern "C" fn(Ptr, SourceCb, Ptr) -> Ptr;
    op_cancel = "pa_operation_cancel": unsafe extern "C" fn(Ptr);
    op_unref = "pa_operation_unref": unsafe extern "C" fn(Ptr);
    prop = "pa_proplist_gets": unsafe extern "C" fn(Ptr, *const c_char) -> *const c_char;
    stream_new = "pa_stream_new": unsafe extern "C" fn(Ptr, *const c_char, *const Spec, *const c_void) -> Ptr;
    stream_of = "pa_stream_set_monitor_stream": unsafe extern "C" fn(Ptr, u32) -> c_int;
    stream_record = "pa_stream_connect_record": unsafe extern "C" fn(Ptr, *const c_char, *const Attr, c_int) -> c_int;
    stream_state = "pa_stream_get_state": unsafe extern "C" fn(Ptr) -> c_int;
    stream_device = "pa_stream_get_device_name": unsafe extern "C" fn(Ptr) -> *const c_char;
    stream_peek = "pa_stream_peek": unsafe extern "C" fn(Ptr, *mut *const c_void, *mut usize) -> c_int;
    stream_drop = "pa_stream_drop": unsafe extern "C" fn(Ptr) -> c_int;
    stream_disconnect = "pa_stream_disconnect": unsafe extern "C" fn(Ptr) -> c_int;
    stream_unref = "pa_stream_unref": unsafe extern "C" fn(Ptr);
}

/// VRChat's streams, as the last look found them.
struct Look {
    prop: unsafe extern "C" fn(Ptr, *const c_char) -> *const c_char,
    pid: u32,
    found: Vec<u32>,
    done: bool,
}

/// Is this stream VRChat's? Proton names the program; its process ids aren't always the real ones.
fn is_game(name: Option<&str>, binary: Option<&str>, id: Option<&str>, pid: u32) -> bool {
    let named = |s: Option<&str>| s.is_some_and(|s| matches!(s.to_ascii_lowercase().as_str(), "vrchat" | "vrchat.exe"));
    named(name) || named(binary) || id.and_then(|i| i.parse().ok()) == Some(pid)
}

unsafe extern "C" fn on_input(_: Ptr, info: *const InputInfo, end: c_int, look: Ptr) {
    // SAFETY: `look` is the box of a `Sound`, which outlives its connection. The info is valid in here.
    unsafe {
        let look = &mut *look.cast::<Look>();
        if end != 0 || info.is_null() {
            look.done = true;
            return;
        }
        let prop = |key: &CStr| {
            let p = if (*info).props.is_null() { null() } else { (look.prop)((*info).props, key.as_ptr()) };
            (!p.is_null()).then(|| CStr::from_ptr(p).to_string_lossy().into_owned())
        };
        let (name, binary, id) = (prop(c"application.name"), prop(c"application.process.binary"), prop(c"application.process.id"));
        if is_game(name.as_deref(), binary.as_deref(), id.as_deref(), look.pid) {
            look.found.push((*info).index);
        }
    }
}

/// The microphones found so far, and whether that is all.
#[derive(Default)]
struct Mics {
    found: Vec<Mic>,
    done: bool,
}

unsafe extern "C" fn on_source(_: Ptr, info: *const SourceInfo, end: c_int, mics: Ptr) {
    // SAFETY: `mics` outlives the question, see `Sound::mics`. The info is valid in here.
    unsafe {
        let mics = &mut *mics.cast::<Mics>();
        if end != 0 || info.is_null() {
            mics.done = true;
            return;
        }
        let text = |p: *const c_char| if p.is_null() { String::new() } else { CStr::from_ptr(p).to_string_lossy().into_owned() };
        let (id, name) = (text((*info).name), text((*info).description));
        if is_mic(&id) {
            mics.found.push(Mic { name: if name.is_empty() { id.clone() } else { name }, id });
        }
    }
}

pub fn mics() -> Result<Vec<Mic>> {
    Sound::connect()?.mics()
}

/// One recording.
struct Stream {
    ptr: Ptr,
    /// The stream of VRChat it listens to.
    of: Option<u32>,
    pcm: VecDeque<i16>,
    last: Instant,
}

pub struct Sound {
    api: Api,
    main: Ptr,
    ctx: Ptr,
    streams: Vec<Stream>,
    /// Given to PulseAudio, so it stays in its place: made by `Box::into_raw`. Null for the microphone.
    look: *mut Look,
    looked: Option<Instant>,
    /// The picked microphone while the default one stands in for it, and when it was last looked for.
    gone: Option<(String, Instant)>,
}

impl Drop for Sound {
    fn drop(&mut self) {
        // SAFETY: all of it was made in `open` and `record` and is freed once; the box goes last, when nothing calls back.
        unsafe {
            for s in std::mem::take(&mut self.streams) {
                self.close(&s);
            }
            if !self.ctx.is_null() {
                (self.api.ctx_disconnect)(self.ctx);
                (self.api.ctx_unref)(self.ctx);
            }
            (self.api.loop_free)(self.main);
            if !self.look.is_null() {
                drop(Box::from_raw(self.look));
            }
        }
    }
}

impl Sound {
    fn connect() -> Result<Self> {
        let api = Api::load()?;
        // SAFETY: plain calls; what they return is checked and owned by `Sound`.
        let s = unsafe {
            let main = (api.loop_new)();
            ensure!(!main.is_null(), "PulseAudio didn't start");
            let ctx = (api.ctx_new)((api.loop_api)(main), c"Nyamote".as_ptr());
            Self { api, main, ctx, streams: Vec::new(), look: null_mut(), looked: None, gone: None }
        };
        ensure!(!s.ctx.is_null(), "PulseAudio didn't start");
        // SAFETY: the context is ours.
        let asked = unsafe { (s.api.ctx_connect)(s.ctx, null(), NO_AUTOSPAWN, null()) };
        ensure!(asked >= 0, "There is no PulseAudio or PipeWire to listen to");
        let until = Instant::now() + PATIENCE;
        loop {
            // SAFETY: as above.
            match unsafe { (s.api.ctx_state)(s.ctx) } {
                READY => break,
                n if n > READY => bail!("There is no PulseAudio or PipeWire to listen to"),
                _ => ensure!(Instant::now() < until, "PulseAudio didn't answer"),
            }
            s.turn(WAIT_MS)?;
        }
        Ok(s)
    }

    pub fn open(source: Source) -> Result<Self> {
        let mut s = Self::connect()?;
        match source {
            Source::Game(pid) => s.look = Box::into_raw(Box::new(Look { prop: s.api.prop, pid, found: Vec::new(), done: false })),
            Source::Mic(id) => {
                let there = !id.is_empty() && s.mics()?.iter().any(|m| m.id == id);
                if !id.is_empty() && !there {
                    s.gone = Some((id.to_owned(), Instant::now()));
                }
                s.open_mic(there.then_some(id))?;
            }
        }
        Ok(s)
    }

    /// The microphones there are. What PulseAudio plays is left out.
    fn mics(&self) -> Result<Vec<Mic>> {
        let mut mics = Mics::default();
        let until = Instant::now() + PATIENCE;
        // SAFETY: `mics` lives until the question is answered or cancelled, both before this returns.
        unsafe {
            let all: *mut Mics = &mut mics;
            let op = (self.api.sources)(self.ctx, on_source, all.cast());
            ensure!(!op.is_null(), "PulseAudio didn't answer");
            let mut went = Ok(0);
            while !(*all).done && went.is_ok() && Instant::now() < until {
                went = self.turn(WAIT_MS);
            }
            if !(*all).done {
                (self.api.op_cancel)(op);
            }
            (self.api.op_unref)(op);
            went?;
        }
        ensure!(mics.done, "PulseAudio didn't answer");
        Ok(mics.found)
    }

    fn open_mic(&mut self, id: Option<&str>) -> Result<()> {
        let until = Instant::now() + PATIENCE;
        let mic = self.record(None, id)?;
        self.streams.push(mic);
        let ptr = self.streams[0].ptr;
        loop {
            // SAFETY: the stream is ours.
            match unsafe { (self.api.stream_state)(ptr) } {
                STREAM_READY => break,
                n if n > STREAM_READY => bail!("There is no microphone"),
                _ => ensure!(Instant::now() < until, "The microphone didn't answer"),
            }
            self.turn(WAIT_MS)?;
        }
        // Without a microphone PulseAudio gives everything the PC plays instead. That must not be heard.
        // SAFETY: the name lives as long as the stream, and is copied.
        let device = unsafe {
            let p = (self.api.stream_device)(ptr);
            if p.is_null() { String::new() } else { CStr::from_ptr(p).to_string_lossy().into_owned() }
        };
        ensure!(is_mic(&device), "There is no microphone");
        Ok(())
    }

    /// Start recording a microphone, or the default one, or one stream of a program.
    fn record(&self, of: Option<u32>, mic: Option<&str>) -> Result<Stream> {
        let spec = Spec { format: S16LE, rate: RATE as u32, channels: 1 };
        let attr = Attr { max: u32::MAX, target: u32::MAX, prebuf: u32::MAX, least: u32::MAX, fragment: STEP as u32 };
        let name = CString::new("Speech recognition")?;
        let mic = mic.map(CString::new).transpose()?;
        // SAFETY: the context is ready, and the structs live through the calls.
        unsafe {
            let ptr = (self.api.stream_new)(self.ctx, name.as_ptr(), &spec, null());
            ensure!(!ptr.is_null(), "the recording didn't start");
            let s = Stream { ptr, of, pcm: VecDeque::new(), last: Instant::now() };
            let ok = of.is_none_or(|i| (self.api.stream_of)(ptr, i) >= 0)
                && (self.api.stream_record)(ptr, mic.as_ref().map_or(null(), |m| m.as_ptr()), &attr, DONT_MOVE | ADJUST_LATENCY | if of.is_some() { LET_IT_SLEEP } else { 0 }) >= 0;
            if !ok {
                self.close(&s);
                bail!("the recording didn't start");
            }
            Ok(s)
        }
    }

    fn close(&self, s: &Stream) {
        // SAFETY: called once for each stream, before the context goes.
        unsafe {
            (self.api.stream_disconnect)(s.ptr);
            (self.api.stream_unref)(s.ptr);
        }
    }

    /// Let PulseAudio work, waiting up to this long for news. How much it did.
    fn turn(&self, ms: u64) -> Result<c_int> {
        // SAFETY: the loop is ours, and only this thread uses it.
        let n = unsafe {
            if (self.api.loop_prepare)(self.main, (ms * 1000) as c_int) < 0 || (self.api.loop_poll)(self.main) < 0 {
                -1
            } else {
                (self.api.loop_dispatch)(self.main)
            }
        };
        ensure!(n >= 0, "the connection to PulseAudio broke");
        Ok(n)
    }

    /// Wait for more. Nothing new in time is fine: silence sends nothing.
    pub fn wait(&self) {
        if self.turn(WAIT_MS).is_err() {
            // `pull` tells about it.
            std::thread::sleep(Duration::from_millis(WAIT_MS));
        }
    }

    /// Follow VRChat's streams as they come and go.
    fn follow(&mut self) -> Result<()> {
        if self.look.is_null() {
            return Ok(());
        }
        // SAFETY: the box is ours; PulseAudio writes to it only inside `turn`, on this thread.
        let look = unsafe { &mut *self.look };
        if look.done {
            look.done = false;
            let found = std::mem::take(&mut look.found);
            let (keep, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut self.streams).into_iter().partition(|s| s.of.is_some_and(|i| found.contains(&i)));
            self.streams = keep;
            gone.iter().for_each(|s| self.close(s));
            for i in found {
                if !self.streams.iter().any(|s| s.of == Some(i)) {
                    let s = self.record(Some(i), None)?;
                    self.streams.push(s);
                }
            }
        }
        if self.looked.is_none_or(|t| t.elapsed() >= LOOK) {
            self.looked = Some(Instant::now());
            look.found.clear();
            // SAFETY: `on_input` gets the box, which outlives the context.
            unsafe {
                let op = (self.api.inputs)(self.ctx, on_input, self.look.cast());
                if !op.is_null() {
                    (self.api.op_unref)(op);
                }
            }
        }
        Ok(())
    }

    /// The sound since the last time, once there is enough of it.
    pub fn pull(&mut self) -> Result<Vec<i16>> {
        for _ in 0..200 {
            if self.turn(0)? == 0 {
                break;
            }
        }
        // SAFETY: the context is ours.
        ensure!(unsafe { (self.api.ctx_state)(self.ctx) } == READY, "the connection to PulseAudio broke");
        self.follow()?;
        if self.gone.as_ref().is_some_and(|g| g.1.elapsed() >= BACK) {
            let back = self.mics()?;
            if let Some((id, at)) = &mut self.gone {
                *at = Instant::now();
                // Whoever listens opens it again, and gets the right one.
                ensure!(!back.iter().any(|m| m.id == *id), "Your microphone is back");
            }
        }
        let mut i = 0;
        while i < self.streams.len() {
            let s = &mut self.streams[i];
            // SAFETY: the stream is ours; what it shows is copied before it is dropped.
            let state = unsafe {
                let state = (self.api.stream_state)(s.ptr);
                while state == STREAM_READY {
                    let (mut data, mut n) = (null(), 0usize);
                    if (self.api.stream_peek)(s.ptr, &mut data, &mut n) < 0 || n == 0 {
                        break;
                    }
                    if data.is_null() {
                        // A hole in the sound.
                        s.pcm.extend(std::iter::repeat_n(0, n / 2));
                    } else {
                        let raw = std::slice::from_raw_parts(data.cast::<u8>(), n);
                        s.pcm.extend(raw.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])));
                    }
                    s.last = Instant::now();
                    (self.api.stream_drop)(s.ptr);
                }
                state
            };
            if state > STREAM_READY {
                let s = self.streams.remove(i);
                self.close(&s);
                ensure!(s.of.is_some(), "the microphone was unplugged");
                continue;
            }
            i += 1;
        }
        let mut all: Vec<(&mut VecDeque<i16>, bool)> = self.streams.iter_mut().map(|s| (&mut s.pcm, s.last.elapsed() < QUIET)).collect();
        Ok(mix(&mut all))
    }
}

fn is_mic(device: &str) -> bool {
    !device.is_empty() && !device.ends_with(".monitor") && !device.starts_with("auto_null")
}

/// The streams put together, as far as all that are playing have come. `true`: it plays.
fn mix(streams: &mut [(&mut VecDeque<i16>, bool)]) -> Vec<i16> {
    let playing = streams.iter().filter(|s| s.1).map(|s| s.0.len()).min();
    let n = playing.unwrap_or_else(|| streams.iter().map(|s| s.0.len()).max().unwrap_or(0));
    if n < STEP {
        return Vec::new();
    }
    let mut out = vec![0i16; n];
    for (s, _) in streams {
        let have = n.min(s.len());
        for (o, v) in out.iter_mut().zip(s.drain(..have)) {
            *o = o.saturating_add(v);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_vrchat_is_heard() {
        assert!(is_game(Some("VRChat.exe"), Some("wine64-preloader"), None, 1));
        assert!(is_game(None, Some("VRChat.exe"), None, 1) && is_game(Some("x"), None, Some("77"), 77));
        assert!(!is_game(Some("Firefox"), Some("firefox"), Some("78"), 77) && !is_game(Some("VRChat fan radio"), None, None, 1) && !is_game(None, None, None, 1));
    }

    #[test]
    fn what_the_pc_plays_is_no_microphone() {
        assert!(is_mic("alsa_input.usb-mic"));
        assert!(!is_mic("alsa_output.pci.monitor") && !is_mic("auto_null.monitor") && !is_mic(""));
    }

    #[test]
    fn streams_are_put_together() {
        let q = |v: i16, n: usize| VecDeque::from(vec![v; n]);
        let (mut a, mut b, mut c) = (q(100, STEP + 50), q(30000, STEP + 10), q(5000, 20));
        let out = mix(&mut [(&mut a, true), (&mut b, true), (&mut c, false)]);
        assert_eq!((out.len(), out[0], out[30]), (STEP + 10, i16::MAX, 30100));
        assert_eq!((a.len(), b.len(), c.len()), (40, 0, 0));
        assert!(mix(&mut [(&mut a, true)]).is_empty(), "not enough yet");
        assert!(mix(&mut []).is_empty());
        assert_eq!(mix(&mut [(&mut q(1, STEP), false)]).len(), STEP, "the end of the last one");
    }

    /// Runs against a real PulseAudio or PipeWire, beside a player called `VRChat.exe` and others. Writes what it
    /// heard in 8 s to `NYAMOTE_SOUND_OUT`. `NYAMOTE_SOUND=game|mic|gone`.
    #[test]
    #[ignore = "needs a sound server"]
    fn hears() {
        println!("microphones: {:?}", mics().map_err(|e| e.to_string()));
        let picked = std::env::var("NYAMOTE_MIC").unwrap_or_default();
        let source = if std::env::var("NYAMOTE_SOUND").as_deref() == Ok("mic") { Source::Mic(&picked) } else { Source::Game(u32::MAX) };
        let mut s = match Sound::open(source) {
            Ok(s) => s,
            Err(e) => return println!("error: {e:#}"),
        };
        if std::env::var("NYAMOTE_SOUND").as_deref() == Ok("gone") {
            // A stream that ended just before it was asked for.
            let gone = s.record(Some(99999), None).unwrap();
            s.streams.push(gone);
            s.looked = Some(Instant::now() + Duration::from_secs(60));
        }
        let (start, mut all) = (Instant::now(), Vec::new());
        while start.elapsed() < Duration::from_secs(8) {
            s.wait();
            match s.pull() {
                Ok(pcm) => all.extend(pcm),
                Err(e) => {
                    println!("after {:.1} s: {e:#}", start.elapsed().as_secs_f32());
                    break;
                }
            }
        }
        let out: Vec<u8> = all.iter().flat_map(|v| v.to_le_bytes()).collect();
        std::fs::write(std::env::var("NYAMOTE_SOUND_OUT").unwrap(), out).unwrap();
        println!("{} samples", all.len());
    }
}
