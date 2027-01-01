//! The few calls of Vosk's C library the bridge needs. The library is loaded from the downloaded pack.

use std::ffi::{c_char, c_int, c_short, c_void, CStr, CString};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{ensure, Context, Result};
#[cfg(target_os = "linux")]
use libloading::os::unix::{Library, RTLD_LOCAL, RTLD_NOW};
#[cfg(windows)]
use libloading::os::windows::{Library, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32};

type Ptr = *mut c_void;

struct Api {
    model_free: unsafe extern "C" fn(Ptr),
    find_word: unsafe extern "C" fn(Ptr, *const c_char) -> c_int,
    recognizer_new: unsafe extern "C" fn(Ptr, f32, *const c_char) -> Ptr,
    recognizer_free_text: unsafe extern "C" fn(Ptr, f32) -> Ptr,
    set_words: unsafe extern "C" fn(Ptr, c_int),
    accept: unsafe extern "C" fn(Ptr, *const c_short, c_int) -> c_int,
    result: unsafe extern "C" fn(Ptr) -> *const c_char,
    partial: unsafe extern "C" fn(Ptr) -> *const c_char,
    final_result: unsafe extern "C" fn(Ptr) -> *const c_char,
    recognizer_free: unsafe extern "C" fn(Ptr),
    /// Last, so it outlives nothing that was read from it.
    _lib: Library,
}

struct Loaded {
    api: Api,
    model: Ptr,
}

impl Drop for Loaded {
    fn drop(&mut self) {
        // SAFETY: made by vosk_model_new, freed once.
        unsafe { (self.api.model_free)(self.model) }
    }
}

/// A language, loaded into memory. Stays on the thread that made it.
#[derive(Clone)]
pub struct Model(Arc<Loaded>);

#[cfg(target_os = "linux")]
pub(super) fn plain(path: &Path) -> Result<PathBuf> {
    Ok(path.to_owned())
}

/// A path the C library can open: it reads names in the PC's old code page, so any other letter in it
/// (a user name, say) needs the short name Windows keeps beside it.
#[cfg(windows)]
pub(super) fn plain(path: &Path) -> Result<PathBuf> {
    use windows::core::HSTRING;
    use windows::Win32::Storage::FileSystem::GetShortPathNameW;
    if path.to_str().is_some_and(str::is_ascii) {
        return Ok(path.to_owned());
    }
    let mut buf = vec![0u16; 1024];
    // SAFETY: the buffer is ours and its length is given.
    let n = unsafe { GetShortPathNameW(&HSTRING::from(path), Some(&mut buf)) } as usize;
    ensure!(n > 0 && n < buf.len(), "Windows has no short name for the folder {}", path.display());
    let short = String::from_utf16_lossy(&buf[..n]);
    ensure!(short.is_ascii(), "the speech recogniser can't open the folder {}", path.display());
    Ok(short.into())
}

impl Model {
    pub fn load(dll: &Path, dir: &Path) -> Result<Self> {
        let path = CString::new(plain(dir)?.to_str().context("the folder's name")?)?;
        // SAFETY: the library is the checked download; the types match vosk_api.h of that version.
        unsafe {
            #[cfg(windows)]
            let lib = Library::load_with_flags(dll, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32).context("the speech recogniser")?;
            #[cfg(target_os = "linux")]
            let lib = Library::open(Some(dll), RTLD_NOW | RTLD_LOCAL | super::sound::RTLD_NODELETE).context("the speech recogniser")?;
            let quiet = lib.get::<unsafe extern "C" fn(c_int)>(b"vosk_set_log_level\0")?;
            quiet(-1);
            let new = *lib.get::<unsafe extern "C" fn(*const c_char) -> Ptr>(b"vosk_model_new\0")?;
            let api = Api {
                model_free: *lib.get(b"vosk_model_free\0")?,
                find_word: *lib.get(b"vosk_model_find_word\0")?,
                recognizer_new: *lib.get(b"vosk_recognizer_new_grm\0")?,
                recognizer_free_text: *lib.get(b"vosk_recognizer_new\0")?,
                set_words: *lib.get(b"vosk_recognizer_set_words\0")?,
                accept: *lib.get(b"vosk_recognizer_accept_waveform_s\0")?,
                result: *lib.get(b"vosk_recognizer_result\0")?,
                partial: *lib.get(b"vosk_recognizer_partial_result\0")?,
                final_result: *lib.get(b"vosk_recognizer_final_result\0")?,
                recognizer_free: *lib.get(b"vosk_recognizer_free\0")?,
                _lib: lib,
            };
            let model = new(path.as_ptr());
            ensure!(!model.is_null(), "the language pack didn't load");
            Ok(Self(Arc::new(Loaded { api, model })))
        }
    }

    pub fn knows(&self, word: &str) -> bool {
        let Ok(w) = CString::new(word) else { return false };
        // SAFETY: the model lives as long as self.
        unsafe { (self.0.api.find_word)(self.0.model, w.as_ptr()) >= 0 }
    }

    /// A recogniser for 16 kHz sound that knows only `grammar`.
    pub fn recognizer(&self, grammar: &str) -> Result<Recognizer> {
        let g = CString::new(grammar)?;
        // SAFETY: the model lives as long as self; the recogniser keeps it.
        let ptr = unsafe { (self.0.api.recognizer_new)(self.0.model, super::listen::RATE as f32, g.as_ptr()) };
        ensure!(!ptr.is_null(), "the speech recogniser didn't start");
        Ok(Recognizer { ptr, model: self.clone() })
    }

    /// One that writes down every word of the language.
    pub fn dictation(&self) -> Result<Recognizer> {
        // SAFETY: as above.
        let ptr = unsafe { (self.0.api.recognizer_free_text)(self.0.model, super::listen::RATE as f32) };
        ensure!(!ptr.is_null(), "the speech recogniser didn't start");
        Ok(Recognizer { ptr, model: self.clone() })
    }
}

/// One word, as [`Recognizer::words`] tells it.
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
pub struct Word {
    pub word: String,
    /// How sure it is, 0 to 1.
    pub conf: f32,
    /// Seconds.
    pub start: f32,
    pub end: f32,
}

pub struct Recognizer {
    ptr: Ptr,
    model: Model,
}

impl Recognizer {
    /// More sound. True at the end of something said: then [`Self::result`] has it.
    pub fn accept(&mut self, pcm: &[i16]) -> bool {
        // SAFETY: the samples are ours for the whole call.
        unsafe { (self.model.0.api.accept)(self.ptr, pcm.as_ptr(), pcm.len().min(c_int::MAX as usize) as c_int) > 0 }
    }

    pub fn result(&mut self) -> String {
        self.text(self.model.0.api.result, "text")
    }

    /// From now on [`Self::words`] works.
    pub fn with_words(self) -> Self {
        // SAFETY: the recogniser is ours.
        unsafe { (self.model.0.api.set_words)(self.ptr, 1) };
        self
    }

    /// Like [`Self::result`], or [`Self::finish`] at the `end`, word by word.
    pub fn words(&mut self, end: bool) -> Vec<Word> {
        let api = &self.model.0.api;
        let v = self.json(if end { api.final_result } else { api.result });
        serde_json::from_value(v["result"].clone()).unwrap_or_default()
    }

    /// What it heard so far.
    pub fn partial(&mut self) -> String {
        self.text(self.model.0.api.partial, "partial")
    }

    /// What is left at the end.
    pub fn finish(&mut self) -> String {
        self.text(self.model.0.api.final_result, "text")
    }

    fn text(&self, f: unsafe extern "C" fn(Ptr) -> *const c_char, key: &str) -> String {
        self.json(f)[key].as_str().map(str::to_owned).unwrap_or_default()
    }

    fn json(&self, f: unsafe extern "C" fn(Ptr) -> *const c_char) -> serde_json::Value {
        // SAFETY: the string stays until the next call on this recogniser, and is copied here.
        let json = unsafe {
            let p = f(self.ptr);
            if p.is_null() {
                return serde_json::Value::Null;
            }
            CStr::from_ptr(p).to_string_lossy().into_owned()
        };
        serde_json::from_str(&json).unwrap_or_default()
    }
}

impl Drop for Recognizer {
    fn drop(&mut self) {
        // SAFETY: made by vosk_recognizer_new or _new_grm, freed once, before its model.
        unsafe { (self.model.0.api.recognizer_free)(self.ptr) }
    }
}
