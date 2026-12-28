//! How deep an SPS zone is, from the contacts the avatar reports over OSC.
//!
//! There are three layouts. The oldest socket contact is a ready depth. Then came two distances, to the
//! base and to the tip of the plug: how deep it is follows once the plug's length is known. The newest
//! gives one distance to the tip, with the length beside it. Everything here is 0..1 of the plug.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZoneKind {
    /// Something goes in here.
    Socket,
    /// This goes in somewhere.
    Plug,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Layout {
    Classic,
    Points,
    Tps,
}

/// One socket or plug on the avatar.
#[derive(Debug, Clone, PartialEq)]
pub struct Zone {
    pub kind: ZoneKind,
    pub name: String,
    /// The parameters' common start, with the last slash.
    prefix: String,
    layout: Layout,
    /// Flags that say an SPS plug (which tells its own length) is near, for the wearer's and others'.
    flags: [Vec<String>; 2],
    lengths: [Length; 2],
}

/// The wearer's own, then someone else's.
const SIDES: [&str; 2] = ["Self", "Others"];

/// The type, name and contact in `OGB/<type>/<name>/<contact>` and its two sisters.
fn split(param: &str) -> Option<(usize, &str, &str, &str, bool)> {
    let (rest, tps) = if let Some(r) = param.strip_prefix("OGB/").or_else(|| param.strip_prefix("VFH/Zone/")) {
        (r, false)
    } else {
        (param.strip_prefix("TPS_Internal/")?, true)
    };
    let (kind, rest) = rest.split_once('/')?;
    let (name, contact) = rest.split_once('/')?;
    (!name.is_empty() && !contact.is_empty()).then_some((param.len() - contact.len(), kind, name, contact, tps))
}

/// The sockets and plugs among an avatar's parameters, by name. TPS ones count only without SPS.
pub fn zones<'a>(params: impl IntoIterator<Item = &'a str>) -> Vec<Zone> {
    let mut out: Vec<Zone> = Vec::new();
    for p in params {
        let Some((cut, kind, name, contact, tps)) = split(p) else { continue };
        let (kind, points) = match kind {
            "Orf" => (ZoneKind::Socket, false),
            "Pen" => (ZoneKind::Plug, false),
            "Socket" => (ZoneKind::Socket, true),
            "Plug" => (ZoneKind::Plug, true),
            _ => continue,
        };
        let layout = if tps { Layout::Tps } else if points { Layout::Points } else { Layout::Classic };
        let prefix = &p[..cut];
        let i = out.iter().position(|z| z.prefix == prefix).unwrap_or_else(|| {
            out.push(Zone {
                kind,
                name: name.to_owned(),
                prefix: prefix.to_owned(),
                layout,
                flags: Default::default(),
                lengths: Default::default(),
            });
            out.len() - 1
        });
        for (s, side) in SIDES.iter().enumerate() {
            if contact.starts_with(&format!("Depth{side}_CollisionTag_SPS/Plug/")) {
                out[i].flags[s].push(p.to_owned());
            }
        }
    }
    if out.iter().any(|z| z.layout != Layout::Tps) {
        out.retain(|z| z.layout != Layout::Tps);
    }
    out.sort_by(|a, b| (a.kind, &a.name, &a.prefix).cmp(&(b.kind, &b.name, &b.prefix)));
    out
}

/// What says that a plug is on: a contact on something that is off feels nothing.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Trace {
    /// Its size, as newer plugs measure it, and only while they are on. See [`UNMEASURED`].
    pub size: Option<f32>,
    /// Touched by the wearer, by others, by other plugs, and near a socket of each. None where it has no such contact.
    pub felt: [Option<f32>; 5],
}

/// What the size is before it was measured once.
pub const UNMEASURED: f32 = 0.01;

impl Zone {
    pub fn trace(&self, get: impl Fn(&str) -> Option<f32>) -> Trace {
        let val = |c: &str| get(&format!("{}{c}", self.prefix)).filter(|v| v.is_finite());
        let near = match self.layout {
            Layout::Classic => ["PenSelf", "PenOthers"],
            Layout::Points => ["DepthSelf", "DepthOthers"],
            Layout::Tps => ["", "RootRoot"],
        };
        Trace {
            size: val("LengthMult1").filter(|_| self.layout == Layout::Points),
            felt: ["TouchSelf", "TouchOthers", "FrotOthers", near[0], near[1]].map(val),
        }
    }

    /// Same zone on the avatar (whatever was measured so far).
    pub fn same(&self, other: &Zone) -> bool {
        self.prefix == other.prefix && self.flags == other.flags
    }

    /// Depth now: by the wearer themself, and by someone else.
    pub fn read(&mut self, get: impl Fn(&str) -> Option<f32>) -> [f32; 2] {
        let val = |c: &str| get(&format!("{}{c}", self.prefix)).filter(|v| v.is_finite());
        let mut out = [0.0; 2];
        for (s, side) in SIDES.iter().enumerate() {
            let depth = match self.layout {
                Layout::Tps if s == 0 => 0.0,
                Layout::Tps => val(if self.kind == ZoneKind::Socket { "Depth_In" } else { "RootRoot" }).unwrap_or(0.0),
                Layout::Classic => {
                    let root = val(&format!("Pen{side}NewRoot"));
                    let tip = val(&format!("Pen{side}NewTip"));
                    match (root, tip) {
                        (Some(root), Some(tip)) if self.kind == ZoneKind::Socket && (root > 0.0 || tip > 0.0) => {
                            self.lengths[s].depth(root, tip)
                        }
                        _ => {
                            self.lengths[s] = Length::default();
                            // The old contact also reacts to a plug passing by; this one says it is close.
                            let near = val(&format!("Pen{side}Close")).is_none_or(|v| v != 0.0);
                            val(&format!("Pen{side}")).filter(|_| near).unwrap_or(0.0)
                        }
                    }
                }
                Layout::Points => {
                    let c = format!("Depth{side}");
                    let near = val(&c).unwrap_or(0.0);
                    match val(&format!("{c}_PointSeparation")).filter(|gap| near > 0.0 && *gap >= 0.0) {
                        None => {
                            self.lengths[s] = Length::default();
                            0.0
                        }
                        Some(gap) => {
                            let told = val(&format!("{c}_SenderLossyScaleZ")).filter(|l| *l > 0.01);
                            let len = if self.kind == ZoneKind::Plug {
                                val("LengthMult1").zip(val("LengthMult2")).map(|(a, b)| a * b)
                            } else if self.flags[s].iter().any(|f| get(f).is_some_and(|v| v != 0.0)) {
                                told
                            } else if let Some(radius) = val("DepthRadius").filter(|r| *r > 0.0) {
                                // An older plug says its length with the size of its contact.
                                self.lengths[s].from_edge(gap, near, radius)
                            } else {
                                told
                            };
                            len.filter(|l| *l > 0.0).map_or(0.0, |l| 1.0 - gap / l)
                        }
                    }
                }
            };
            out[s] = if depth.is_finite() { depth.clamp(0.0, 1.0) } else { 0.0 };
        }
        out
    }
}

/// The plug's length, measured while it comes closer.
#[derive(Debug, Clone, Default, PartialEq)]
struct Length {
    seen: VecDeque<f32>,
    /// A first guess for a plug that was already in: never longer than it really is.
    inside: f32,
}

/// Measurements kept, and how many make the middle one worth trusting.
const KEEP: usize = 7;
const ENOUGH: usize = 3;

impl Length {
    /// `root` and `tip`: 1 at the opening, 0 a metre away.
    fn depth(&mut self, root: f32, tip: f32) -> f32 {
        if root < 0.01 || tip < 0.01 {
            *self = Self::default();
            return 0.0;
        }
        let entered = tip > 0.99;
        let len = tip - root;
        // Too short is a mix-up between two messages; with the base at the opening it says nothing.
        if len >= 0.02 && root <= 0.95 {
            if entered {
                self.inside = self.inside.max(len);
            } else if self.seen.back() != Some(&len) {
                self.seen.push_back(len);
                if self.seen.len() > KEEP {
                    self.seen.pop_front();
                }
            }
        }
        let len = if self.seen.len() >= ENOUGH {
            let mut s: Vec<f32> = self.seen.iter().copied().collect();
            s.sort_by(f32::total_cmp);
            s[s.len() / 2]
        } else {
            self.inside
        };
        if !entered || len <= 0.0 {
            return 0.0;
        }
        1.0 - (1.0 - root) / len
    }

    /// The contact's edge is one length from the tip, until it covers the whole receiver.
    fn from_edge(&mut self, gap: f32, near: f32, radius: f32) -> Option<f32> {
        if near < 1.0 || self.inside <= 0.0 {
            let len = gap - radius * (1.0 - near);
            self.inside = if (0.0..=3.0).contains(&len) { len } else { 0.0 };
        }
        (self.inside > 0.0).then_some(self.inside)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn one(params: &[&str]) -> Zone {
        let mut z = zones(params.iter().copied());
        assert_eq!(z.len(), 1);
        z.remove(0)
    }

    fn read(z: &mut Zone, vals: &[(&str, f32)]) -> [f32; 2] {
        let m: HashMap<&str, f32> = vals.iter().copied().collect();
        z.read(|n| m.get(n).copied())
    }

    fn near(a: f32, b: f32) {
        assert!((a - b).abs() < 0.01, "{a} is not {b}");
    }

    #[test]
    fn zones_are_found_by_name() {
        let z = zones(["OGB/Orf/Front/PenOthers", "OGB/Orf/Front/PenSelf", "OGB/Pen/Toy/PenOthers", "OGB/Touch/Hand/Self", "OGB_ENABLED", "Hat", "TPS_Internal/Orf/Old/Depth_In"]);
        let names: Vec<_> = z.iter().map(|z| (z.kind, z.name.as_str())).collect();
        assert_eq!(names, vec![(ZoneKind::Socket, "Front"), (ZoneKind::Plug, "Toy")]);
        assert_eq!(zones(["TPS_Internal/Orf/Old/Depth_In"]).len(), 1);
        assert_eq!(zones(["VFH/Zone/Orf/New/PenOthers"])[0].name, "New");
    }

    #[test]
    fn the_old_contact_is_the_depth() {
        let mut z = one(&["OGB/Orf/A/PenOthers", "OGB/Orf/A/PenOthersClose", "OGB/Orf/A/PenSelf"]);
        let v = |close| [("OGB/Orf/A/PenOthers", 0.4), ("OGB/Orf/A/PenOthersClose", close), ("OGB/Orf/A/PenSelf", 0.2)];
        assert_eq!(read(&mut z, &v(1.0)), [0.2, 0.4]);
        assert_eq!(read(&mut z, &v(0.0)), [0.2, 0.0], "only passing by");
    }

    #[test]
    fn base_and_tip_give_the_length_then_the_depth() {
        let mut z = one(&["OGB/Orf/A/PenOthersNewRoot", "OGB/Orf/A/PenOthersNewTip"]);
        let mut at = |root: f32, tip: f32| read(&mut z, &[("OGB/Orf/A/PenOthersNewRoot", root), ("OGB/Orf/A/PenOthersNewTip", tip)])[1];
        // A plug of 20 cm comes closer: near is not in.
        for tip in [0.7, 0.8, 0.9, 0.95] {
            assert_eq!(at(tip - 0.2, tip), 0.0);
        }
        near(at(0.8, 1.0), 0.0);
        near(at(0.9, 1.0), 0.5);
        near(at(1.0, 1.0), 1.0);
        assert_eq!(at(0.0, 0.0), 0.0);
        // Already in when first seen: a guess that grows, never above the truth.
        near(at(0.9, 1.0), 0.0);
        near(at(0.8, 1.0), 0.0);
        near(at(0.9, 1.0), 0.5);
    }

    #[test]
    fn the_newest_layout_uses_the_length_beside_it() {
        let (d, gap, len, flag) = ("OGB/Socket/A/DepthOthers", "OGB/Socket/A/DepthOthers_PointSeparation", "OGB/Socket/A/DepthOthers_SenderLossyScaleZ", "OGB/Socket/A/DepthOthers_CollisionTag_SPS/Plug/1");
        let mut z = one(&[d, gap, len, flag]);
        near(read(&mut z, &[(d, 0.9), (gap, 0.05), (len, 0.2), (flag, 1.0)])[1], 0.75);
        near(read(&mut z, &[(d, 0.3), (gap, 0.4), (len, 0.2), (flag, 1.0)])[1], 0.0);
        near(read(&mut z, &[(d, 0.0), (gap, 0.0), (len, 0.2), (flag, 1.0)])[1], 0.0);
        // An older plug: measured from its contact's edge, kept once the contact covers everything.
        let r = "OGB/Socket/A/DepthRadius";
        near(read(&mut z, &[(d, 0.5), (gap, 0.7), (r, 1.0)])[1], 0.0);
        near(read(&mut z, &[(d, 1.0), (gap, 0.1), (r, 1.0)])[1], 0.5);
        let (d, gap, a, b) = ("OGB/Plug/P/DepthOthers", "OGB/Plug/P/DepthOthers_PointSeparation", "OGB/Plug/P/LengthMult1", "OGB/Plug/P/LengthMult2");
        near(read(&mut one(&[d, gap, a, b]), &[(d, 1.0), (gap, 0.05), (a, 0.1), (b, 2.0)])[1], 0.75);
    }

    #[test]
    fn nonsense_reads_as_nothing() {
        let mut z = one(&["OGB/Orf/A/PenOthers"]);
        assert_eq!(read(&mut z, &[("OGB/Orf/A/PenOthers", f32::NAN)]), [0.0, 0.0]);
        assert_eq!(read(&mut z, &[("OGB/Orf/A/PenOthers", 9.0)]), [0.0, 1.0]);
        assert_eq!(read(&mut z, &[]), [0.0, 0.0]);
    }
}
