//! The "Better" recogniser: NVIDIA's Parakeet TDT 0.6B v3, through the few calls of sherpa-onnx's C library the
//! bridge needs. Both come from the downloaded pack. It knows 25 languages and finds out by itself which one it hears.

use std::ffi::{c_char, c_void, CStr, CString};
use std::path::Path;
use std::ptr::null;
use std::sync::mpsc;

use anyhow::{ensure, Context, Result};
#[cfg(target_os = "linux")]
use libloading::os::unix::{Library, RTLD_LOCAL, RTLD_NOW};
#[cfg(windows)]
use libloading::os::windows::{Library, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32};

use super::listen::RATE;
use super::pack::Better;
use super::vosk::plain;

type Ptr = *const c_void;
type Text = *const c_char;

/// `SherpaOnnxOfflineRecognizerConfig` of version 2.0.4, up to the last field used. Everything after it stays zero,
/// which the library reads as its usual value.
#[repr(C)]
struct Config {
    rate: i32,
    features: i32,
    encoder: Text,
    decoder: Text,
    joiner: Text,
    paraformer: Text,
    nemo_ctc: Text,
    whisper: [Text; 4],
    whisper_numbers: [i32; 3],
    tdnn: Text,
    tokens: Text,
    threads: i32,
    debug: i32,
    provider: Text,
    model_type: Text,
    rest: [u64; 256],
}

/// `SherpaOnnxOfflineRecognizerResult`, up to the last field used.
#[repr(C)]
struct Found {
    text: Text,
}

/// `SherpaOnnxVadModelConfig`.
#[repr(C)]
struct VadConfig {
    model: Text,
    threshold: f32,
    min_silence: f32,
    min_speech: f32,
    window: i32,
    max_speech: f32,
    /// The settings above are a struct of their own, which ends here.
    _pad: i32,
    rate: i32,
    threads: i32,
    provider: Text,
    debug: i32,
    rest: [u64; 32],
}

/// Loads the functions by name.
macro_rules! api {
    ($($field:ident = $name:literal: $ty:ty;)*) => {
        struct Api { $($field: $ty,)* _lib: Library }
        impl Api {
            fn load(dll: &Path) -> Result<Self> {
                // SAFETY: the library is the checked download; the types match c-api.h of that version.
                unsafe {
                    #[cfg(windows)]
                    let lib = Library::load_with_flags(dll, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32).context("the better recogniser")?;
                    #[cfg(target_os = "linux")]
                    let lib = Library::open(Some(dll), RTLD_NOW | RTLD_LOCAL | super::sound::RTLD_NODELETE).context("the better recogniser")?;
                    Ok(Self { $($field: *lib.get::<$ty>(concat!("SherpaOnnx", $name, "\0").as_bytes())?,)* _lib: lib })
                }
            }
        }
    };
}

api! {
    recognizer_new = "CreateOfflineRecognizer": unsafe extern "C" fn(*const Config) -> Ptr;
    recognizer_free = "DestroyOfflineRecognizer": unsafe extern "C" fn(Ptr);
    stream_new = "CreateOfflineStream": unsafe extern "C" fn(Ptr) -> Ptr;
    stream_free = "DestroyOfflineStream": unsafe extern "C" fn(Ptr);
    accept = "AcceptWaveformOffline": unsafe extern "C" fn(Ptr, i32, *const f32, i32);
    decode = "DecodeOfflineStream": unsafe extern "C" fn(Ptr, Ptr);
    result = "GetOfflineStreamResult": unsafe extern "C" fn(Ptr) -> *const Found;
    result_free = "DestroyOfflineRecognizerResult": unsafe extern "C" fn(*const Found);
    vad_new = "CreateVoiceActivityDetector": unsafe extern "C" fn(*const VadConfig, f32) -> Ptr;
    vad_free = "DestroyVoiceActivityDetector": unsafe extern "C" fn(Ptr);
    vad_accept = "VoiceActivityDetectorAcceptWaveform": unsafe extern "C" fn(Ptr, *const f32, i32);
    vad_detected = "VoiceActivityDetectorDetected": unsafe extern "C" fn(Ptr) -> i32;
    vad_clear = "VoiceActivityDetectorClear": unsafe extern "C" fn(Ptr);
}

fn c(path: &Path) -> Result<CString> {
    Ok(CString::new(plain(path)?.to_str().context("the folder's name")?)?)
}

fn floats(pcm: &[i16]) -> Vec<f32> {
    pcm.iter().map(|s| f32::from(*s) / 32768.0).collect()
}

/// The model, loaded into memory: about 0.9 GB.
pub struct Model {
    api: Api,
    ptr: Ptr,
}

// SAFETY: the library keeps nothing that belongs to a thread, and `&mut self` lets one thread in at a time.
unsafe impl Send for Model {}

impl Drop for Model {
    fn drop(&mut self) {
        // SAFETY: made by `load`, freed once.
        unsafe { (self.api.recognizer_free)(self.ptr) }
    }
}

impl Model {
    pub fn load(at: &Better, threads: i32) -> Result<Self> {
        let api = Api::load(&at.library)?;
        let file = |n: &str| c(&at.model.join(n));
        let (encoder, decoder, joiner, tokens) = (file("encoder.int8.onnx")?, file("decoder.int8.onnx")?, file("joiner.int8.onnx")?, file("tokens.txt")?);
        let config = Config {
            rate: RATE as i32,
            features: 80,
            encoder: encoder.as_ptr(),
            decoder: decoder.as_ptr(),
            joiner: joiner.as_ptr(),
            paraformer: null(),
            nemo_ctc: null(),
            whisper: [null(); 4],
            whisper_numbers: [0; 3],
            tdnn: null(),
            tokens: tokens.as_ptr(),
            threads,
            debug: 0,
            provider: c"cpu".as_ptr(),
            model_type: c"nemo_transducer".as_ptr(),
            rest: [0; 256],
        };
        // SAFETY: the texts live through the call, which copies them.
        let ptr = unsafe { (api.recognizer_new)(&config) };
        ensure!(!ptr.is_null(), "the better recogniser didn't load");
        Ok(Self { api, ptr })
    }

    /// What was said in this, as it writes it: with capitals and punctuation.
    pub fn read(&mut self, pcm: &[i16]) -> String {
        let sound = floats(pcm);
        // SAFETY: what is made here is freed here, and the text is copied before that.
        unsafe {
            let stream = (self.api.stream_new)(self.ptr);
            if stream.is_null() {
                return String::new();
            }
            (self.api.accept)(stream, RATE as i32, sound.as_ptr(), sound.len() as i32);
            (self.api.decode)(self.ptr, stream);
            let found = (self.api.result)(stream);
            let mut out = String::new();
            if let Some(f) = found.as_ref() {
                if !f.text.is_null() {
                    CStr::from_ptr(f.text).to_string_lossy().trim().clone_into(&mut out);
                }
                (self.api.result_free)(found);
            }
            (self.api.stream_free)(stream);
            out
        }
    }
}

/// Tells speech from everything else: breath, keys, music.
pub struct Voice {
    api: Api,
    ptr: Ptr,
}

impl Drop for Voice {
    fn drop(&mut self) {
        // SAFETY: made by `load`, freed once.
        unsafe { (self.api.vad_free)(self.ptr) }
    }
}

impl Voice {
    pub fn load(at: &Better) -> Result<Self> {
        let api = Api::load(&at.library)?;
        let model = c(&at.voice)?;
        let config = VadConfig {
            model: model.as_ptr(),
            threshold: 0.5,
            min_silence: 0.5,
            min_speech: 0.15,
            window: 512,
            max_speech: 1000.0,
            _pad: 0,
            rate: RATE as i32,
            threads: 1,
            provider: c"cpu".as_ptr(),
            debug: 0,
            rest: [0; 32],
        };
        // SAFETY: as in `Model::load`.
        let ptr = unsafe { (api.vad_new)(&config, 30.0) };
        ensure!(!ptr.is_null(), "the voice detector didn't load");
        Ok(Self { api, ptr })
    }

    /// More sound. True while someone speaks in it, and half a second after.
    pub fn speaks(&mut self, pcm: &[i16]) -> bool {
        let sound = floats(pcm);
        // SAFETY: the samples are ours for the whole call. What it collects isn't used here.
        unsafe {
            (self.api.vad_accept)(self.ptr, sound.as_ptr(), sound.len() as i32);
            (self.api.vad_clear)(self.ptr);
            (self.api.vad_detected)(self.ptr) != 0
        }
    }
}

type Done = Box<dyn FnOnce(String) + Send>;

/// The model on a thread of its own: whoever records can't wait for it. What is asked first is answered first.
pub struct Scribe {
    jobs: mpsc::Sender<(Vec<i16>, Done)>,
}

impl Scribe {
    /// Takes a few seconds. The memory is free again once this is dropped.
    pub fn start(at: &Better) -> Result<Self> {
        // Two threads are far faster than talk, and leave the rest of the PC to VRChat.
        let mut model = Model::load(at, 2)?;
        let (jobs, rx) = mpsc::channel::<(Vec<i16>, Done)>();
        std::thread::Builder::new().name("scribe".into()).spawn(move || {
            while let Ok((pcm, done)) = rx.recv() {
                done(model.read(&pcm));
            }
        })?;
        Ok(Self { jobs })
    }

    pub fn ask(&self, pcm: Vec<i16>, done: impl FnOnce(String) + Send + 'static) {
        let _ = self.jobs.send((pcm, Box::new(done)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::speech::{pack, vosk, Lang};
    use std::time::Instant;

    fn dir() -> std::path::PathBuf {
        std::env::var("NYAMOTE_SPEECH_DIR").unwrap().into()
    }

    fn wav(f: &Path) -> Vec<i16> {
        let data = std::fs::read(f).unwrap();
        let at = data.windows(4).position(|w| w == b"data").unwrap() + 8;
        data[at..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect()
    }

    fn plain_words(s: &str) -> Vec<String> {
        s.split_whitespace().map(crate::kink::said).filter(|w| !w.is_empty()).collect()
    }

    /// Words put in, left out or swapped.
    fn wrong(a: &[String], b: &[String]) -> usize {
        let mut row: Vec<usize> = (0..=b.len()).collect();
        for (i, x) in a.iter().enumerate() {
            let mut last = std::mem::replace(&mut row[0], i + 1);
            for (j, y) in b.iter().enumerate() {
                let now = (last + usize::from(x != y)).min(row[j] + 1).min(row[j + 1] + 1);
                last = std::mem::replace(&mut row[j + 1], now);
            }
        }
        row[b.len()]
    }

    /// Cheap noise that is the same each time.
    fn rand(n: usize) -> impl Iterator<Item = f32> {
        let mut x = 88_172_645_463_325_252u64;
        std::iter::repeat_with(move || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 40) as f32 / 8_388_608.0 - 1.0
        })
        .take(n)
    }

    /// Breaths, key presses, a fan, and a hum: 24 s without a word.
    fn nothing_said() -> Vec<(&'static str, Vec<i16>)> {
        let n = RATE * 6;
        let t = |i: usize| i as f32 / RATE as f32;
        let make = |f: &dyn Fn(usize, f32) -> f32| rand(n).enumerate().map(|(i, r)| (f(i, r) * 32000.0) as i16).collect::<Vec<i16>>();
        vec![
            ("breaths", make(&|i, r| r * 0.12 * (t(i) * 2.0).sin().max(0.0).powi(2))),
            ("keys", make(&|i, r| r * 0.5 * (-((i % 3100) as f32) / 120.0).exp())),
            ("fan", make(&|_, r| r * 0.03)),
            ("hum", make(&|i, r| 0.1 * (t(i) * 754.0).sin() + 0.06 * (t(i) * 1508.0).sin() + r * 0.01)),
        ]
    }

    /// Both recognisers on `talk/*.wav` with what was said in `talk.txt` (`name|text`), clean and with two others talking.
    fn compare(loud: f32) {
        let dir = dir();
        let lines: Vec<(Vec<i16>, Vec<String>)> = std::fs::read_to_string(dir.join("talk.txt"))
            .unwrap()
            .lines()
            .map(|l| l.split_once('|').unwrap())
            .map(|(n, t)| (wav(&dir.join(format!("talk/{n}.wav"))), plain_words(t)))
            .collect();
        let mut new = Model::load(&pack::better(&dir.join("packs")).unwrap(), 2).unwrap();
        let (dll, at) = pack::installed(&dir.join("packs"), Lang::En).unwrap();
        let old = vosk::Model::load(&dll, &at).unwrap();
        let (mut all, mut was, mut is, mut took, mut secs) = (0, 0, 0, 0.0, 0.0);
        for (i, (pcm, said)) in lines.iter().enumerate().step_by(4) {
            let mut pcm = pcm.clone();
            pcm.extend([0; RATE / 2]);
            for (k, r) in rand(pcm.len()).enumerate() {
                let others = [7, 19].iter().map(|o| f32::from(lines[(i + o) % lines.len()].0.get(k).copied().unwrap_or(0))).sum::<f32>();
                pcm[k] = (f32::from(pcm[k]) + (others + r * 1500.0) * loud).clamp(-32768.0, 32767.0) as i16;
            }
            let mut rec = old.dictation().unwrap();
            let mut text_old = String::new();
            for c in pcm.chunks(RATE / 10) {
                if rec.accept(c) {
                    text_old += &(rec.result() + " ");
                }
            }
            text_old += &rec.finish();
            let start = Instant::now();
            let text_new = new.read(&pcm);
            took += start.elapsed().as_secs_f32();
            secs += pcm.len() as f32 / RATE as f32;
            all += said.len();
            was += wrong(&plain_words(&text_old), said);
            is += wrong(&plain_words(&text_new), said);
            if i < 12 {
                println!("  said {}\n   old {text_old}\n   new {text_new}", said.join(" "));
            }
        }
        println!("others at {loud}: of {all} words wrong: old {was}, new {is}; {secs:.0} s of sound in {took:.1} s");
        assert!(is <= was);
    }

    #[test]
    #[ignore = "needs both packs"]
    fn better_clean() {
        compare(0.0);
    }

    #[test]
    #[ignore = "needs both packs"]
    fn better_over_others() {
        compare(0.25);
    }

    #[test]
    #[ignore = "needs both packs"]
    fn better_hears_nothing_in_noise() {
        let packs = dir().join("packs");
        let at = pack::better(&packs).unwrap();
        let mut new = Model::load(&at, 2).unwrap();
        let (dll, lang) = pack::installed(&packs, Lang::En).unwrap();
        let old = vosk::Model::load(&dll, &lang).unwrap();
        for (name, pcm) in nothing_said() {
            let (mut rec, mut was) = (old.dictation().unwrap(), String::new());
            for c in pcm.chunks(RATE / 10) {
                if rec.accept(c) {
                    was += &(rec.result() + " ");
                }
            }
            was += &rec.finish();
            let mut voice = Voice::load(&at).unwrap();
            let speaks = pcm.chunks(RATE / 10).filter(|c| voice.speaks(c)).count();
            println!("{name}: old {was:?}, new {:?}, a voice in {speaks} of 60", new.read(&pcm));
            assert_eq!(speaks, 0, "{name}");
        }
        let mut voice = Voice::load(&at).unwrap();
        let talk = wav(&std::fs::read_dir(dir().join("talk")).unwrap().next().unwrap().unwrap().path());
        assert!(talk.chunks(RATE / 10).filter(|c| voice.speaks(c)).count() > 10, "and a voice is one");
    }
}
