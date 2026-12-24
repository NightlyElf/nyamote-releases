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

/// An archive never unpacks to more than this.
const MAX_UNPACKED: u64 = 400 << 20;

/// The folder a file unpacks to is only there once everything in it is.
fn there(root: &Path, f: &File) -> Option<PathBuf> {
    let d = root.join(f.dir);
    d.is_dir().then_some(d)
}

/// The engine's library and the language's folder, when both are there.
pub fn installed(root: &Path, lang: Lang) -> Option<(PathBuf, PathBuf)> {
    Some((there(root, &ENGINE)?.join(LIBRARY), there(root, &model(lang))?))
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
    Ok(())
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
