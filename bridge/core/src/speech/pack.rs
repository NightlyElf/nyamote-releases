//! The speech recogniser (Vosk) and its language packs. They are not part of the bridge: they are fetched
//! once, from their makers, when the wearer presses Download, and checked against the sums below.

use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{bail, ensure, Context, Result};
use serde::Serialize;
use sha2::{Digest, Sha256};

use super::Lang;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
#[serde(tag = "is", content = "n", rename_all = "snake_case")]
pub enum Pack {
    #[default]
    Missing,
    /// Percent.
    Downloading(u8),
    Ready,
    Failed(String),
}

struct File {
    url: &'static str,
    sha256: &'static str,
    bytes: u64,
    /// The folder inside the archive.
    dir: &'static str,
}

#[cfg(not(target_os = "linux"))]
const ENGINE: File = File {
    url: "https://github.com/alphacep/vosk-api/releases/download/v0.3.45/vosk-win64-0.3.45.zip",
    sha256: "f1dcc9cca460630f81ea8f71794f69c80bed6556d2a4e6237b5785e1d2dff34b",
    bytes: 14_882_445,
    dir: "vosk-win64-0.3.45",
};

#[cfg(target_os = "linux")]
const ENGINE: File = File {
    url: "https://github.com/alphacep/vosk-api/releases/download/v0.3.45/vosk-linux-x86_64-0.3.45.zip",
    sha256: "bbdc8ed85c43979f6443142889770ea95cbfbc56cffb5c5dcd73afa875c5fbb2",
    bytes: 7_185_065,
    dir: "vosk-linux-x86_64-0.3.45",
};

const LIBRARY: &str = if cfg!(target_os = "linux") { "libvosk.so" } else { "libvosk.dll" };

fn model(lang: Lang) -> File {
    match lang {
        Lang::En => File {
            url: "https://alphacephei.com/vosk/models/vosk-model-small-en-us-0.15.zip",
            sha256: "30f26242c4eb449f948e42cb302dd7a686cb29a3423a8367f99ff41780942498",
            bytes: 41_205_931,
            dir: "vosk-model-small-en-us-0.15",
        },
        Lang::Fr => File {
            url: "https://alphacephei.com/vosk/models/vosk-model-small-fr-0.22.zip",
            sha256: "cabf6180e177eb9b3a9a9d43a437bd5e549f3a7d09525e5d69a3fed787be12ad",
            bytes: 42_233_323,
            dir: "vosk-model-small-fr-0.22",
        },
        Lang::De => File {
            url: "https://alphacephei.com/vosk/models/vosk-model-small-de-0.15.zip",
            sha256: "b7e53c90b1f0a38456f4cd62b366ecd58803cd97cd42b06438e2c131713d5e43",
            bytes: 46_499_967,
            dir: "vosk-model-small-de-0.15",
        },
        Lang::Es => File {
            url: "https://alphacephei.com/vosk/models/vosk-model-small-es-0.42.zip",
            sha256: "09b239888f633ef2f0b4e09736e3d9936acfd810bc65d53fad45261762c6511f",
            bytes: 39_817_833,
            dir: "vosk-model-small-es-0.42",
        },
    }
}

/// The better recogniser: sherpa-onnx (Apache-2.0), NVIDIA's Parakeet TDT 0.6B v3 (CC BY 4.0) and the Silero voice
/// detector (MIT), all from the releases of sherpa-onnx.
#[cfg(not(target_os = "linux"))]
const SHERPA: File = File {
    url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/v2.0.4/sherpa-onnx-v2.0.4-win-x64-shared-MT-Release-no-tts-lib.tar.bz2",
    sha256: "cb82aa455d4058ab68b64ba0db79f35aabc407c93b679608116555ea1b6a18ae",
    bytes: 8_477_986,
    dir: "sherpa-onnx-v2.0.4-win-x64-shared-MT-Release-no-tts-lib",
};

#[cfg(target_os = "linux")]
const SHERPA: File = File {
    url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/v2.0.4/sherpa-onnx-v2.0.4-linux-x64-shared-no-tts-lib.tar.bz2",
    sha256: "dcf27991f0c4becbc631087df6bb7459ebd9a87cbf7d92d5fbd4c77a7ba61293",
    bytes: 10_496_079,
    dir: "sherpa-onnx-v2.0.4-linux-x64-shared-no-tts-lib",
};

const SHERPA_LIBRARY: &str = if cfg!(target_os = "linux") { "libsherpa-onnx-c-api.so" } else { "sherpa-onnx-c-api.dll" };

const PARAKEET: File = File {
    url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8.tar.bz2",
    sha256: "45894326b0394a80b928be7f80dad937e94275acd0ebbd8de356c95f4d539f9d",
    bytes: 488_140_948,
    dir: "sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8",
};

/// One file, no archive: `dir` is its name.
const VOICE: File = File {
    url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/silero_vad.int8.onnx",
    sha256: "c36d490aff5ab924ca6c7aeec4d8f6bd3d22db6fa17611b9c5b17eae58ac3a20",
    bytes: 212_860,
    dir: "silero_vad.int8.onnx",
};

/// An archive never unpacks to more than this.
const MAX_UNPACKED: u64 = 400 << 20;
const MAX_BETTER: u64 = 1 << 30;

/// The folder a file unpacks to is only there once everything in it is.
fn there(root: &Path, f: &File) -> Option<PathBuf> {
    let d = root.join(f.dir);
    d.is_dir().then_some(d)
}

/// The engine's library and the language's folder, when both are there.
pub fn installed(root: &Path, lang: Lang) -> Option<(PathBuf, PathBuf)> {
    Some((there(root, &ENGINE)?.join(LIBRARY), there(root, &model(lang))?))
}

/// Where the better recogniser is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Better {
    pub library: PathBuf,
    /// A folder.
    pub model: PathBuf,
    /// The voice detector.
    pub voice: PathBuf,
}

/// Its parts and their sizes. The library ends the whole program when one is missing or cut short, so nothing is
/// loaded unless all of them are right.
const PARTS: [(&str, u64); 5] =
    [("encoder.int8.onnx", 42_455_691), ("encoder.int8.weights", 610_897_920), ("decoder.int8.onnx", 11_845_274), ("joiner.int8.onnx", 6_355_277), ("tokens.txt", 93_939)];

pub fn better(root: &Path) -> Option<Better> {
    let library = root.join(SHERPA.dir).join("lib").join(SHERPA_LIBRARY);
    let (model, voice) = (root.join(PARAKEET.dir), root.join(VOICE.dir));
    let size = |p: &Path| std::fs::metadata(p).ok().filter(std::fs::Metadata::is_file).map(|m| m.len());
    let whole = PARTS.iter().all(|(name, n)| size(&model.join(name)) == Some(*n)) && size(&voice) == Some(VOICE.bytes);
    (whole && library.is_file()).then_some(Better { library, model, voice })
}

/// The same for the better recogniser.
pub fn better_mb(root: &Path) -> u32 {
    if better(root).is_some() {
        return 0;
    }
    [SHERPA, PARAKEET, VOICE].iter().filter(|f| !root.join(f.dir).exists()).map(|f| f.bytes).sum::<u64>().div_ceil(1_000_000) as u32
}

/// What is still to be downloaded, in MB.
pub fn size_mb(root: &Path, lang: Lang) -> u32 {
    let left = [ENGINE, model(lang)].iter().filter(|f| there(root, f).is_none()).map(|f| f.bytes).sum::<u64>();
    left.div_ceil(1_000_000) as u32
}

/// Fetch what is missing. `tell` gets the percent.
pub async fn download(root: &Path, lang: Lang, tell: impl Fn(u8)) -> Result<()> {
    std::fs::create_dir_all(root)?;
    let files: Vec<File> = [ENGINE, model(lang)].into_iter().filter(|f| there(root, f).is_none()).collect();
    let total: u64 = files.iter().map(|f| f.bytes).sum();
    let mut done = 0u64;
    let mut told = 0;
    let http = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(20))
        .read_timeout(std::time::Duration::from_secs(60))
        .build()?;
    tell(0);
    for f in files {
        let mut res = http.get(f.url).send().await?.error_for_status()?;
        let mut data = Vec::with_capacity(f.bytes as usize);
        while let Some(chunk) = res.chunk().await? {
            data.extend_from_slice(&chunk);
            ensure!(data.len() as u64 <= f.bytes, "the download is not the one expected");
            done += chunk.len() as u64;
            let percent = (done * 100 / total.max(1)) as u8;
            if percent != told {
                told = percent;
                tell(percent);
            }
        }
        let root = root.to_owned();
        tokio::task::spawn_blocking(move || unpack(&root, &data, f.sha256, f.dir)).await??;
    }
    Ok(())
}

/// Fetch what is missing of the better recogniser. `tell` gets the percent, and 100 while the last of it is unpacked.
pub async fn download_better(root: &Path, tell: impl Fn(u8)) -> Result<()> {
    std::fs::create_dir_all(root)?;
    // Something in it is broken, and that could be any of them.
    if better(root).is_none() && [SHERPA, PARAKEET, VOICE].iter().all(|f| root.join(f.dir).exists()) {
        remove_better(root)?;
    }
    let files: Vec<File> = [SHERPA, VOICE, PARAKEET].into_iter().filter(|f| !root.join(f.dir).exists()).collect();
    let total: u64 = files.iter().map(|f| f.bytes).sum();
    let (mut done, mut told) = (0u64, 0);
    let http = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(20))
        .read_timeout(std::time::Duration::from_secs(60))
        .build()?;
    tell(0);
    for f in files {
        // Too big to keep in memory.
        let tmp = root.join(format!("{}.download", f.dir));
        let mut res = http.get(f.url).send().await?.error_for_status()?;
        let (mut file, mut sum, mut n) = (std::fs::File::create(&tmp)?, Sha256::new(), 0u64);
        while let Some(chunk) = res.chunk().await? {
            n += chunk.len() as u64;
            ensure!(n <= f.bytes, "the download is not the one expected");
            sum.update(&chunk);
            std::io::Write::write_all(&mut file, &chunk)?;
            done += chunk.len() as u64;
            let percent = (done * 100 / total.max(1)) as u8;
            if percent != told {
                told = percent;
                tell(percent);
            }
        }
        drop(file);
        let sum: String = sum.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if sum != f.sha256 {
            let _ = std::fs::remove_file(&tmp);
            bail!("the download is damaged or was changed");
        }
        if f.url.ends_with(".tar.bz2") {
            let (root, from) = (root.to_owned(), tmp.clone());
            tokio::task::spawn_blocking(move || untar(&root, &from, f.dir)).await??;
            std::fs::remove_file(&tmp)?;
        } else {
            std::fs::rename(&tmp, root.join(f.dir))?;
        }
    }
    ensure!(better(root).is_some(), "the download is not complete");
    Ok(())
}

/// Like [`unpack`], for a checked .tar.bz2. Only plain files below `dir` come out of it.
fn untar(root: &Path, from: &Path, dir: &str) -> Result<()> {
    let tmp = root.join(format!("{dir}.part"));
    if tmp.exists() {
        std::fs::remove_dir_all(&tmp)?;
    }
    let file = std::io::BufReader::with_capacity(1 << 20, std::fs::File::open(from)?);
    let mut tar = tar::Archive::new(bzip2::read::BzDecoder::new(file));
    let mut left = MAX_BETTER;
    for entry in tar.entries()? {
        let mut f = entry?;
        let path = f.path()?.into_owned();
        ensure!(path.components().all(|c| matches!(c, std::path::Component::Normal(_) | std::path::Component::CurDir)), "a strange name in the archive");
        let Ok(name) = path.strip_prefix(dir) else { continue };
        if !f.header().entry_type().is_file() {
            continue;
        }
        let to = tmp.join(name);
        std::fs::create_dir_all(to.parent().context("no folder")?)?;
        let n = std::io::copy(&mut (&mut f).take(left + 1), &mut std::fs::File::create(&to)?)?;
        ensure!(n <= left, "the archive is too big");
        left -= n;
    }
    std::fs::rename(&tmp, root.join(dir))?;
    Ok(())
}

fn remove_better(root: &Path) -> std::io::Result<()> {
    for f in [SHERPA, PARAKEET, VOICE] {
        for name in [f.dir.to_owned(), format!("{}.part", f.dir), format!("{}.download", f.dir)] {
            let p = root.join(name);
            if p.is_dir() {
                std::fs::remove_dir_all(p)?;
            } else if p.is_file() {
                std::fs::remove_file(p)?;
            }
        }
    }
    Ok(())
}

/// Check the archive, unpack it beside its place, then move it there.
fn unpack(root: &Path, data: &[u8], sha256: &str, dir: &str) -> Result<()> {
    let sum: String = Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect();
    ensure!(sum == sha256, "the download is damaged or was changed");
    let tmp = root.join(format!("{dir}.part"));
    if tmp.exists() {
        std::fs::remove_dir_all(&tmp)?;
    }
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(data))?;
    let mut left = MAX_UNPACKED;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i)?;
        let Some(name) = f.enclosed_name() else { bail!("a strange name in the archive") };
        let Ok(name) = name.strip_prefix(dir) else { continue };
        let to = tmp.join(name);
        if f.is_dir() {
            std::fs::create_dir_all(&to)?;
            continue;
        }
        std::fs::create_dir_all(to.parent().context("no folder")?)?;
        let n = std::io::copy(&mut (&mut f).take(left + 1), &mut std::fs::File::create(&to)?)?;
        ensure!(n <= left, "the archive is too big");
        left -= n;
    }
    std::fs::rename(&tmp, root.join(dir))?;
    Ok(())
}

/// Delete the engine and every language pack.
pub fn remove(root: &Path) -> std::io::Result<()> {
    for f in Lang::ALL.into_iter().map(model).chain([ENGINE]) {
        for d in [f.dir.to_owned(), format!("{}.part", f.dir)] {
            let d = root.join(d);
            if d.is_dir() {
                std::fs::remove_dir_all(d)?;
            }
        }
    }
    remove_better(root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn archive(files: &[(&str, &[u8])]) -> (Vec<u8>, String) {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, data) in files {
            z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(data).unwrap();
        }
        let data = z.finish().unwrap().into_inner();
        let sum = Sha256::digest(&data).iter().map(|b| format!("{b:02x}")).collect();
        (data, sum)
    }

    #[test]
    fn only_the_right_file_is_unpacked() {
        let dir = tempfile::tempdir().unwrap();
        let (data, sum) = archive(&[("m/conf/a.conf", b"hi"), ("other/b", b"no")]);
        assert!(unpack(dir.path(), &data, &"0".repeat(64), "m").is_err());
        assert!(!dir.path().join("m").exists());
        unpack(dir.path(), &data, &sum, "m").unwrap();
        assert_eq!(std::fs::read(dir.path().join("m/conf/a.conf")).unwrap(), b"hi");
        assert!(!dir.path().join("m.part").exists() && !dir.path().join("other").exists());

        let (data, sum) = archive(&[("../evil", b"x")]);
        assert!(unpack(dir.path(), &data, &sum, "n").is_err());
        assert!(!dir.path().parent().unwrap().join("evil").exists());
    }

    #[test]
    fn only_plain_files_come_out_of_the_better_one() {
        let dir = tempfile::tempdir().unwrap();
        let pack = |files: &[(&str, &[u8])], link: bool| {
            let at = dir.path().join("x.tar.bz2");
            let mut t = tar::Builder::new(bzip2::write::BzEncoder::new(std::fs::File::create(&at).unwrap(), bzip2::Compression::fast()));
            for (name, data) in files {
                let mut h = tar::Header::new_gnu();
                h.set_size(data.len() as u64);
                h.as_gnu_mut().unwrap().name[..name.len()].copy_from_slice(name.as_bytes());
                h.set_cksum();
                t.append(&h, *data).unwrap();
            }
            if link {
                let mut h = tar::Header::new_gnu();
                h.set_entry_type(tar::EntryType::Symlink);
                h.set_size(0);
                t.append_link(&mut h, "m/link", "/etc/passwd").unwrap();
            }
            t.into_inner().unwrap().finish().unwrap();
            at
        };
        untar(dir.path(), &pack(&[("m/lib/a", b"hi"), ("other/b", b"no")], true), "m").unwrap();
        assert_eq!(std::fs::read(dir.path().join("m/lib/a")).unwrap(), b"hi");
        assert!(!dir.path().join("m.part").exists() && !dir.path().join("other").exists() && std::fs::symlink_metadata(dir.path().join("m/link")).is_err());
        assert!(untar(dir.path(), &pack(&[("../evil", b"x")], false), "n").is_err());
        assert!(!dir.path().parent().unwrap().join("evil").exists() && !dir.path().join("n").exists());
    }

    #[test]
    fn a_broken_part_is_no_recogniser() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!((better(dir.path()), better_mb(dir.path())), (None, if cfg!(target_os = "linux") { 499 } else { 497 }));
        let whole = |name: &Path, n: u64| {
            std::fs::create_dir_all(name.parent().unwrap()).unwrap();
            std::fs::File::create(name).unwrap().set_len(n).unwrap();
        };
        let at = dir.path().join(PARAKEET.dir);
        // Empty space, so nothing is really written for the big one.
        PARTS.iter().filter(|p| p.1 < 50_000_000).for_each(|(name, n)| whole(&at.join(name), *n));
        whole(&dir.path().join(VOICE.dir), VOICE.bytes);
        whole(&dir.path().join(SHERPA.dir).join("lib").join(SHERPA_LIBRARY), 1);
        assert!(better(dir.path()).is_none(), "one is missing");
        remove(dir.path()).unwrap();
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    /// Into `NYAMOTE_BETTER_DIR`, or nowhere that stays.
    #[tokio::test]
    #[ignore = "downloads 497 MB"]
    async fn the_real_better_download() {
        let dir = tempfile::tempdir().unwrap();
        let last = std::cell::Cell::new(0);
        download_better(dir.path(), |n| last.set(n)).await.unwrap();
        assert!(better(dir.path()).is_some() && last.get() == 100 && better_mb(dir.path()) == 0);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 3, "nothing else stays");
    }

    #[tokio::test]
    #[ignore = "downloads 57 MB"]
    async fn the_real_download() {
        let dir = tempfile::tempdir().unwrap();
        download(dir.path(), Lang::En, |_| ()).await.unwrap();
        let (dll, model) = installed(dir.path(), Lang::En).unwrap();
        assert!(dll.is_file() && model.join("conf/model.conf").is_file());
    }

    #[test]
    fn what_is_missing_is_what_gets_downloaded() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(size_mb(dir.path(), Lang::En), if cfg!(target_os = "linux") { 49 } else { 57 });
        std::fs::create_dir(dir.path().join(ENGINE.dir)).unwrap();
        assert_eq!(size_mb(dir.path(), Lang::En), 42);
        assert!(installed(dir.path(), Lang::En).is_none());
        std::fs::create_dir(dir.path().join(model(Lang::En).dir)).unwrap();
        assert!(installed(dir.path(), Lang::En).is_some());
        remove(dir.path()).unwrap();
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
