//! The wearer's own avatar in 3D, for the Body page. Our Unity package writes it into the bridge's folder; the bridge
//! only lists, checks, reads and removes it. It never leaves this PC: nothing that talks to the server knows this folder.
//!
//! A file is `NYAMODL1`, the length of the header (u32), the header (JSON, padded to 4 bytes) and then the blocks it
//! names, all little endian. Right-handed, y up, the avatar looks along +z, in metres.

use std::collections::BTreeMap;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const MAGIC: &[u8; 8] = b"NYAMODL1";
const ENDING: &str = "nyamodel";
const MAX_BYTES: u64 = 100 * 1024 * 1024;
const MAX_HEADER: usize = 1024 * 1024;
/// The ones sent longest ago go first.
const MAX_MODELS: usize = 30;
const MAX_VERTICES: usize = 2_000_000;
/// The parts a model can grow: the same ones the page looks at from near.
const GROWS: [&str; 4] = ["chest", "belly", "butt", "thighs"];

/// A model that is there, without reading it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Info {
    pub id: String,
    /// The avatar's name in Unity.
    pub name: String,
    /// When it was sent, in unix ms.
    pub at: i64,
}

/// What the check needs of the header. The window reads the rest.
#[derive(Deserialize)]
struct Header {
    avatar: String,
    vertices: usize,
    indices: usize,
    /// Where each block starts, counted from the end of the header.
    at: Blocks,
    grows: BTreeMap<String, Grow>,
    spots: BTreeMap<String, [f32; 3]>,
    parts: Vec<Part>,
    images: Vec<Image>,
}

#[derive(Deserialize)]
struct Blocks {
    points: usize,
    normals: usize,
    uv: usize,
    indices: usize,
}

#[derive(Deserialize)]
struct Grow {
    points: usize,
    normals: usize,
}

#[derive(Deserialize)]
struct Part {
    from: usize,
    count: usize,
    image: i64,
}

#[derive(Deserialize)]
struct Image {
    at: usize,
    size: usize,
}

/// VRChat's own way to write an avatar's id. Anything else could be a path.
fn good_id(id: &str) -> bool {
    id.strip_prefix("avtr_").is_some_and(|x| (1..=64).contains(&x.len()) && x.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
}

fn file(dir: &Path, id: &str) -> Result<PathBuf, String> {
    if good_id(id) { Ok(dir.join(format!("{id}.{ENDING}"))) } else { Err("That is not an avatar's id.".into()) }
}

/// The models there are, the newest first.
pub fn list(dir: &Path) -> Vec<Info> {
    let mut all: Vec<Info> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| {
        let (path, meta) = (e.path(), e.metadata().ok()?);
        let id = path.file_stem()?.to_str()?.to_owned();
        if !meta.is_file() || path.extension()? != ENDING || !good_id(&id) {
            return None;
        }
        let at = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as i64;
        Some(Info { name: name(&path).unwrap_or_default(), id, at })
    }).collect();
    all.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| a.id.cmp(&b.id)));
    for old in all.split_off(all.len().min(MAX_MODELS)) {
        let _ = remove(dir, &old.id);
    }
    all
}

/// Only from the header: the list is asked for often.
fn name(path: &Path) -> Option<String> {
    #[derive(Deserialize)]
    struct Named { name: String }
    let (mut f, mut start) = (std::fs::File::open(path).ok()?, [0; 12]);
    f.read_exact(&mut start).ok()?;
    let long = u32::from_le_bytes(start[8..].try_into().ok()?) as usize;
    if &start[..8] != MAGIC || long > MAX_HEADER {
        return None;
    }
    let mut head = vec![0; long];
    f.read_exact(&mut head).ok()?;
    Some(serde_json::from_slice::<Named>(&head).ok()?.name.chars().filter(|c| !c.is_control()).take(64).collect())
}

/// A whole model, checked, so the window can trust every number in it.
pub fn read(dir: &Path, id: &str) -> Result<Vec<u8>, String> {
    let path = file(dir, id)?;
    let f = std::fs::File::open(path).map_err(|e| if e.kind() == ErrorKind::NotFound { "There is no model of this avatar.".to_owned() } else { format!("Could not read the model: {e}") })?;
    let mut data = Vec::new();
    f.take(MAX_BYTES + 1).read_to_end(&mut data).map_err(|e| format!("Could not read the model: {e}"))?;
    if data.len() as u64 > MAX_BYTES {
        return Err("The model is too big.".into());
    }
    match check(&data, id) {
        Some(()) => Ok(data),
        None => Err("The model is broken. Send it again from Unity.".into()),
    }
}

pub fn remove(dir: &Path, id: &str) -> Result<(), String> {
    match std::fs::remove_file(file(dir, id)?) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(format!("Could not remove the model: {e}")),
        _ => Ok(()),
    }
}

/// `None` when anything in it points outside the file or doesn't fit together.
fn check(data: &[u8], id: &str) -> Option<()> {
    let long = u32::from_le_bytes(data.get(8..12)?.try_into().ok()?) as usize;
    if data.get(..8)? != MAGIC || long > MAX_HEADER || long % 4 != 0 {
        return None;
    }
    let h: Header = serde_json::from_slice(data.get(12..12 + long)?).ok()?;
    let body = &data[12 + long..];
    let block = |at: usize, count: usize, each: usize| (at % 4 == 0).then(|| body.get(at..at.checked_add(count.checked_mul(each)?)?)).flatten();
    if h.avatar != id || !(3..=MAX_VERTICES).contains(&h.vertices) || h.indices == 0 || h.indices % 3 != 0 {
        return None;
    }
    let floats = |b: &[u8]| b.chunks_exact(4).all(|x| f32::from_le_bytes([x[0], x[1], x[2], x[3]]).is_finite());
    let fine = floats(block(h.at.points, h.vertices, 12)?) && floats(block(h.at.uv, h.vertices, 8)?);
    block(h.at.normals, h.vertices, 4)?;
    let inside = block(h.at.indices, h.indices, 4)?.chunks_exact(4).all(|x| (u32::from_le_bytes([x[0], x[1], x[2], x[3]]) as usize) < h.vertices);
    for part in GROWS {
        let g = h.grows.get(part)?;
        block(g.normals, h.vertices, 4)?;
        if !floats(block(g.points, h.vertices, 12)?) || !h.spots.contains_key(part) {
            return None;
        }
    }
    let parts = h.parts.iter().all(|p| p.from.checked_add(p.count).is_some_and(|end| end <= h.indices) && p.image < h.images.len() as i64);
    let images = h.images.iter().all(|i| i.at.checked_add(i.size).is_some_and(|end| end <= body.len()));
    (fine && inside && parts && images && !h.parts.is_empty()).then_some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    const ID: &str = "avtr_0a1b2c3d-0000-4000-8000-000000000001";

    /// One triangle that is a whole model.
    fn made(change: impl FnOnce(&mut Value, &mut Vec<u8>)) -> Vec<u8> {
        let mut body = Vec::new();
        let mut put = |data: Vec<u8>| { let at = body.len(); body.extend(data); at };
        let floats = |n: usize| (0..n).flat_map(|i| (i as f32 / 10.0).to_le_bytes()).collect::<Vec<_>>();
        let at = json!({ "points": put(floats(9)), "normals": put(vec![0; 12]), "uv": put(floats(6)), "indices": put([0u32, 1, 2].iter().flat_map(|i| i.to_le_bytes()).collect()) });
        let grows: serde_json::Map<_, _> = GROWS.iter().map(|g| ((*g).to_owned(), json!({ "points": put(floats(9)), "normals": put(vec![0; 12]), "shape": "", "rest": 0 }))).collect();
        let spots: serde_json::Map<_, _> = GROWS.iter().map(|g| ((*g).to_owned(), json!([0, 1, 0]))).collect();
        let image = put(vec![1; 4]);
        let mut h = json!({ "avatar": ID, "name": "Nya\n", "vertices": 3, "indices": 3, "at": at, "grows": grows, "spots": spots, "parts": [{ "from": 0, "count": 3, "image": 0 }], "images": [{ "at": image, "size": 4 }] });
        change(&mut h, &mut body);
        let mut head = h.to_string().into_bytes();
        head.resize(head.len().next_multiple_of(4), b' ');
        [MAGIC.as_slice(), &(head.len() as u32).to_le_bytes(), &head, &body].concat()
    }

    fn put(dir: &Path, id: &str, data: &[u8]) {
        std::fs::write(dir.join(format!("{id}.{ENDING}")), data).unwrap();
    }

    #[test]
    fn a_whole_model_is_listed_read_and_removed() {
        let dir = tempfile::tempdir().unwrap();
        assert!(list(&dir.path().join("none")).is_empty());
        let data = made(|_, _| ());
        put(dir.path(), ID, &data);
        put(dir.path(), "avtr_2", &data);
        std::fs::write(dir.path().join("avtr_3.nyamodel.tmp"), &data).unwrap();
        std::fs::write(dir.path().join("notes.nyamodel"), &data).unwrap();
        assert!(list(dir.path()).iter().all(|m| m.name == "Nya"));
        let mut ids: Vec<_> = list(dir.path()).into_iter().map(|m| m.id).collect();
        ids.sort();
        assert_eq!(ids, [ID, "avtr_2"]);
        assert_eq!(read(dir.path(), ID).unwrap(), data);
        assert!(read(dir.path(), "avtr_2").is_err(), "another avatar's model");
        remove(dir.path(), ID).unwrap();
        remove(dir.path(), ID).unwrap();
        assert!(read(dir.path(), ID).unwrap_err().contains("no model"));
        assert!(dir.path().join("avtr_2.nyamodel").exists() && dir.path().join("notes.nyamodel").exists());
    }

    #[test]
    fn only_an_avatar_id_is_a_name() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("models")).unwrap();
        put(dir.path(), "avtr_1", &made(|h, _| h["avatar"] = json!("avtr_1")));
        for id in ["", "avtr_", "bridge", "../avtr_1", "avtr_/../../avtr_1", "avtr_..", "avtr_1.nyamodel", "avtr_1\\x", "avtr_1:x", "avtr_é", "C:\\avtr_1", &format!("avtr_{}", "a".repeat(65))] {
            assert!(read(&dir.path().join("models"), id).is_err(), "{id}");
            assert!(remove(&dir.path().join("models"), id).is_err(), "{id}");
        }
        assert!(dir.path().join("avtr_1.nyamodel").exists());
    }

    #[test]
    fn a_broken_model_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let bad = |what: &str, data: &[u8]| {
            put(dir.path(), ID, data);
            assert!(read(dir.path(), ID).unwrap_err().contains("broken"), "{what}");
        };
        let whole = made(|_, _| ());
        for cut in 0..whole.len() {
            bad(&format!("cut off at {cut}"), &whole[..cut]);
        }
        bad("another format", &[b"NYAMODL2", &whole[8..]].concat());
        bad("a header past the end", &[MAGIC.as_slice(), &u32::MAX.to_le_bytes(), &whole[12..]].concat());
        type Change = fn(&mut Value, &mut Vec<u8>);
        let changes: [(&str, Change); 14] = [
            ("vertices", |h, _| h["vertices"] = json!(400)), ("huge", |h, _| h["vertices"] = json!(u64::MAX)), ("none", |h, _| h["vertices"] = json!(0)),
            ("half a triangle", |h, _| h["indices"] = json!(2)), ("offset", |h, _| h["at"]["uv"] = json!(u64::MAX)), ("odd offset", |h, _| h["at"]["points"] = json!(1)),
            ("negative", |h, _| h["at"]["points"] = json!(-4)), ("a part", |h, _| h["parts"][0]["count"] = json!(4)), ("no parts", |h, _| h["parts"] = json!([])),
            ("its image", |h, _| h["parts"][0]["image"] = json!(1)), ("an image", |h, _| h["images"][0]["size"] = json!(5)),
            ("no belly", |h, _| { h["grows"].as_object_mut().unwrap().remove("belly"); }), ("an index", |h, b| b[h["at"]["indices"].as_u64().unwrap() as usize] = 3),
            ("not a number", |_, b| b[..4].copy_from_slice(&f32::NAN.to_le_bytes())),
        ];
        for (what, change) in changes {
            bad(what, &made(change));
        }
        let big = std::fs::File::create(dir.path().join(format!("{ID}.{ENDING}"))).unwrap();
        big.set_len(MAX_BYTES + 1).unwrap();
        assert!(read(dir.path(), ID).unwrap_err().contains("too big"));
    }

    /// A file that Unity wrote: `NYAMOTE_MODELS=<folder> cargo test -p nyamote-bridge-core models -- --ignored`.
    #[test]
    #[ignore]
    fn what_unity_wrote_is_read() {
        let dir = PathBuf::from(std::env::var("NYAMOTE_MODELS").unwrap());
        let all = list(&dir);
        assert!(!all.is_empty());
        for m in all {
            assert!(!m.name.is_empty());
            read(&dir, &m.id).unwrap();
        }
    }

    #[test]
    fn the_oldest_go_first() {
        let dir = tempfile::tempdir().unwrap();
        for n in 0..MAX_MODELS as u64 + 2 {
            put(dir.path(), &format!("avtr_{n}"), b"x");
            let f = std::fs::File::options().write(true).open(dir.path().join(format!("avtr_{n}.{ENDING}"))).unwrap();
            f.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1000 + n)).unwrap();
        }
        let all = list(dir.path());
        assert_eq!((all.len(), all[0].id.as_str(), all[0].at), (MAX_MODELS, "avtr_31", 1_031_000));
        assert!(!dir.path().join("avtr_0.nyamodel").exists() && !dir.path().join("avtr_1.nyamodel").exists() && dir.path().join("avtr_2.nyamodel").exists());
    }

    /// Only this file and the window's commands may know the folder, so nothing that sends can pick a model up.
    #[test]
    fn nothing_that_sends_knows_the_models() {
        fn walk(dir: &Path, found: &mut Vec<String>) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() { walk(&p, found) } else if p.extension().is_some_and(|x| x == "rs") {
                    let text = std::fs::read_to_string(&p).unwrap();
                    if text.contains("models::") || text.contains(ENDING) || text.contains("join(\"models\")") { found.push(p.file_name().unwrap().to_string_lossy().into_owned()); }
                }
            }
        }
        let mut found = Vec::new();
        walk(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut found);
        assert_eq!(found, ["models.rs"]);
    }
}
