//! Record: while it runs, the parameters the wearer changes from the Expression Menu are collected and
//! turned into suggested panel controls. It only listens; nothing is sent to the avatar. Sharing pauses
//! while recording, so changes from viewers don't end up in the list.

use std::collections::BTreeMap;

use nyamote_protocol::prefabs::{self, Role, PHYSBONE_SUFFIXES};
use nyamote_protocol::rules::{glob_match, is_reserved, DEFAULT_BLOCKLIST};
use nyamote_protocol::bridge::{NoticeLevel, StopReason};
use nyamote_protocol::{ParamInfo, ParamKind, Value};
use serde::Serialize;

use super::{Action, Engine};

/// Values kept per parameter: enough to describe what was seen.
const MAX_VALUES: usize = 64;
/// Names listed per reason under "Left out automatically".
const MAX_LEFT_OUT: usize = 40;
/// An int that went through more values than this is probably driven by the avatar, not a menu.
const MAX_INT_VALUES: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RecordPhase {
    #[default]
    Idle,
    Recording,
    Stopped,
}

/// The Record page, as the window shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct RecordView {
    pub phase: RecordPhase,
    /// When recording started, in Unix milliseconds.
    pub started_ms: u64,
    /// How long it ran, once stopped.
    pub seconds: u64,
    /// The VRChat avatar id worn while recording; the controls are for it.
    pub avatar_id: Option<String>,
    pub rows: Vec<Suggestion>,
    pub left_out: Vec<LeftOut>,
}

/// One suggested control (or, for an int, one per value).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Suggestion {
    /// One parameter, or two for a pad (x, y).
    pub params: Vec<String>,
    pub data_type: ParamKind,
    /// What was seen, e.g. "Bool · off → on".
    pub seen: String,
    pub label: String,
    /// `toggle`, `button`, `radial`, `two_axis`; for a pad also `radials` (two radials).
    pub kind: &'static str,
    pub kinds: Vec<&'static str>,
    /// Ints: one control per value, each setting it (0 is the default).
    pub values: Vec<i32>,
    /// Ticked to add, at first.
    pub include: bool,
    /// The prefab or system the parameter belongs to, when known by its name (e.g. "OSCLeash").
    pub system: Option<&'static str>,
    /// The name or its system looks 18+.
    pub adult: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LeftOut {
    pub reason: &'static str,
    pub names: Vec<String>,
}

#[derive(Debug, Clone)]
struct Seen {
    kind: ParamKind,
    /// The value before the first change, then each new one.
    values: Vec<Value>,
}

#[derive(Debug, Default)]
pub(super) struct Recorder {
    phase: RecordPhase,
    started_ms: u64,
    seconds: u64,
    avatar_id: Option<String>,
    /// Sharing was on when recording started, so it comes back on when it stops.
    was_sharing: bool,
    /// In the order first changed.
    order: Vec<String>,
    seen: BTreeMap<String, Seen>,
    left_out: BTreeMap<&'static str, Vec<String>>,
}

impl Recorder {
    pub(super) fn recording(&self) -> bool {
        self.phase == RecordPhase::Recording
    }

    /// A change from VRChat while recording. `info` is the parameter as the avatar describes it.
    pub(super) fn note(&mut self, name: &str, before: Option<Value>, value: Value, info: Option<&ParamInfo>, why_not: Option<&'static str>) {
        if !self.recording() {
            return;
        }
        if let Some(reason) = why_not.or_else(|| left_out_reason(name, info)) {
            let names = self.left_out.entry(reason).or_default();
            if !names.iter().any(|n| n == name) && names.len() < MAX_LEFT_OUT {
                names.push(name.to_owned());
            }
            return;
        }
        let kind = info.map_or(ParamKind::Float, |i| i.kind);
        let s = self.seen.entry(name.to_owned()).or_insert_with(|| {
            self.order.push(name.to_owned());
            Seen { kind, values: before.into_iter().collect() }
        });
        if s.values.last() != Some(&value) && s.values.len() < MAX_VALUES {
            s.values.push(value);
        }
    }

    pub(super) fn view(&self) -> RecordView {
        RecordView {
            phase: self.phase,
            started_ms: self.started_ms,
            seconds: self.seconds,
            avatar_id: self.avatar_id.clone(),
            rows: suggest(&self.order, &self.seen),
            left_out: self.left_out.iter().map(|(reason, names)| LeftOut { reason, names: names.clone() }).collect(),
        }
    }
}

/// Why a changed parameter is not suggested, if it isn't.
fn left_out_reason(name: &str, info: Option<&ParamInfo>) -> Option<&'static str> {
    if is_reserved(name) {
        return Some("Belongs to Nyamote or an integration");
    }
    match prefabs::system_of(name).map(|s| s.role) {
        Some(Role::Internal) => return Some("Run by its own system (SPS, GoGo Loco, face tracking and others)"),
        Some(Role::Counter(_)) if !PHYSBONE_SUFFIXES.iter().any(|s| name.ends_with(s)) => {
            return Some("Sensors Nyamote can count (headpats, boops, thrusts)")
        }
        _ => {}
    }
    if let Some(p) = DEFAULT_BLOCKLIST.iter().find(|p| glob_match(p, name)) {
        return Some(if p.contains('*') { "Face tracking, locomotion and other systems" } else { "Set by VRChat itself" });
    }
    if PHYSBONE_SUFFIXES.iter().any(|s| name.ends_with(s)) {
        return Some("Physbones moving on their own");
    }
    match info {
        None => Some("Not in this avatar's parameter list"),
        Some(i) if !i.access.writable() => Some("Read-only"),
        Some(_) => None,
    }
}

/// The suggestions for what was seen, in the order first changed.
fn suggest(order: &[String], seen: &BTreeMap<String, Seen>) -> Vec<Suggestion> {
    let mut rows: Vec<Suggestion> = order.iter().filter_map(|n| seen.get(n).map(|s| one(n, s))).collect();
    pair_pads(&mut rows);
    rows
}

fn one(name: &str, s: &Seen) -> Suggestion {
    let label = label(name);
    let base = Suggestion {
        params: vec![name.to_owned()],
        data_type: s.kind,
        seen: String::new(),
        label,
        kind: "toggle",
        kinds: vec!["toggle", "button"],
        values: Vec::new(),
        include: true,
        system: prefabs::system_of(name).map(|s| s.name),
        adult: prefabs::is_adult(name),
    };
    match s.kind {
        ParamKind::Bool => {
            let on = |v: &Value| if v.as_f32() != 0.0 { "on" } else { "off" };
            let mut steps: Vec<&str> = s.values.iter().map(on).take(4).collect();
            if s.values.len() > 4 {
                steps.push("…");
            }
            Suggestion { seen: format!("Bool · {}", steps.join(" → ")), ..base }
        }
        ParamKind::Int => {
            let mut all: Vec<i32> = s.values.iter().map(|v| v.as_f32().round() as i32).collect();
            all.sort_unstable();
            all.dedup();
            let values: Vec<i32> = all.iter().copied().filter(|v| *v != 0).collect();
            let shown: Vec<String> = all.iter().take(8).map(i32::to_string).collect();
            let more = if all.len() > 8 { ", …" } else { "" };
            Suggestion {
                seen: format!("Int · {}{more}", shown.join(", ")),
                include: !values.is_empty() && all.len() <= MAX_INT_VALUES,
                values,
                ..base
            }
        }
        ParamKind::Float => {
            let (lo, hi) = s.values.iter().map(|v| v.as_f32()).fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
            if s.values.iter().all(|v| v.as_f32() == 0.0 || v.as_f32() == 1.0) {
                let steps: Vec<&str> = s.values.iter().map(|v| if v.as_f32() != 0.0 { "1" } else { "0" }).take(4).collect();
                Suggestion { seen: format!("Float · {}", steps.join(" → ")), kinds: vec!["toggle", "button", "radial"], ..base }
            } else {
                Suggestion {
                    seen: format!("Float · {lo:.2} to {hi:.2}"),
                    kind: "radial",
                    kinds: vec!["radial", "toggle", "button"],
                    ..base
                }
            }
        }
    }
}

/// Two radials named like `<base>X` and `<base>Y` (a puppet menu) become one two-axis pad.
fn pair_pads(rows: &mut Vec<Suggestion>) {
    let mut i = 0;
    while i < rows.len() {
        let name = rows[i].params[0].clone();
        let partner = axis_base(&name, 'X').and_then(|base| {
            rows.iter().position(|r| r.kind == "radial" && r.params.len() == 1 && axis_base(&r.params[0], 'Y') == Some(base))
        });
        match partner {
            Some(j) if rows[i].kind == "radial" && rows[i].params.len() == 1 && j != i => {
                let y = rows.remove(j);
                if j < i {
                    i -= 1;
                }
                let x = &mut rows[i];
                let base = axis_base(&x.params[0], 'X').unwrap_or_default().trim_end_matches(['_', '-', ' ', '/']).to_owned();
                x.params.push(y.params[0].clone());
                x.seen = "Two floats moved together".into();
                x.label = label(&base);
                x.kind = "two_axis";
                x.kinds = vec!["two_axis", "radials"];
            }
            _ => {}
        }
        i += 1;
    }
}

/// `Ears_X` with 'X' → `Some("Ears_")`.
fn axis_base(name: &str, axis: char) -> Option<&str> {
    let base = name.strip_suffix(axis).or_else(|| name.strip_suffix(axis.to_ascii_lowercase()).filter(|b| b.ends_with(['_', '-', ' ', '/'])))?;
    (!base.is_empty()).then_some(base)
}

/// A readable label from a parameter name: `Outfit/Glow_Hue` → "Glow hue", `HatOn` → "Hat on".
pub fn label(name: &str) -> String {
    let last = name.rsplit('/').find(|s| !s.trim().is_empty()).unwrap_or(name);
    let mut words: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut prev: Option<char> = None;
    for c in last.chars() {
        if matches!(c, '_' | '-' | ' ' | '.') {
            if !cur.is_empty() {
                words.push(std::mem::take(&mut cur));
            }
            prev = None;
            continue;
        }
        let split = match prev {
            Some(p) => (p.is_lowercase() && c.is_uppercase()) || (p.is_alphabetic() && c.is_ascii_digit()) || (p.is_ascii_digit() && c.is_alphabetic()),
            None => false,
        };
        if split && !cur.is_empty() {
            words.push(std::mem::take(&mut cur));
        }
        cur.push(c);
        prev = Some(c);
    }
    if !cur.is_empty() {
        words.push(cur);
    }
    let words: Vec<String> = words
        .into_iter()
        .enumerate()
        .map(|(i, w)| {
            let acronym = w.chars().count() > 1 && w.chars().all(|c| !c.is_lowercase());
            if acronym {
                w
            } else if i == 0 {
                let mut c = w.chars();
                c.next().map(|f| f.to_uppercase().chain(c.flat_map(char::to_lowercase)).collect()).unwrap_or_default()
            } else {
                w.to_lowercase()
            }
        })
        .collect();
    let out = words.join(" ");
    let out = if out.is_empty() { name.to_owned() } else { out };
    out.chars().take(64).collect()
}

impl Engine {
    /// Start recording: sharing pauses until it stops.
    pub fn start_recording(&mut self, now_ms: u64) -> Vec<Action> {
        if self.rec.recording() {
            return Vec::new();
        }
        let was_sharing = self.sharing;
        self.rec = Recorder {
            phase: RecordPhase::Recording,
            started_ms: now_ms,
            avatar_id: self.avatar.as_ref().map(|a| a.id.clone()),
            was_sharing,
            ..Recorder::default()
        };
        self.set_sharing(false, StopReason::Wearer)
    }

    /// Stop recording and keep the list for review. Sharing comes back if it was on.
    pub fn stop_recording(&mut self, now_ms: u64) -> Vec<Action> {
        if !self.rec.recording() {
            return Vec::new();
        }
        self.rec.phase = RecordPhase::Stopped;
        self.rec.seconds = now_ms.saturating_sub(self.rec.started_ms) / 1000;
        self.resume_after_recording()
    }

    /// Throw the recording away (after adding, or on Discard).
    pub fn discard_recording(&mut self) -> Vec<Action> {
        let out = if self.rec.recording() { self.resume_after_recording() } else { Vec::new() };
        self.rec = Recorder::default();
        out
    }

    fn resume_after_recording(&mut self) -> Vec<Action> {
        if std::mem::take(&mut self.rec.was_sharing) && !self.sharing {
            self.set_sharing(true, StopReason::Wearer)
        } else {
            Vec::new()
        }
    }

    /// The avatar changed: a recording for the old one is dropped.
    pub(super) fn recording_avatar_changed(&mut self, out: &mut Vec<Action>, id: &str) {
        if self.rec.phase == RecordPhase::Idle || self.rec.avatar_id.as_deref() == Some(id) {
            return;
        }
        if self.rec.avatar_id.is_none() && self.rec.recording() && self.rec.seen.is_empty() {
            // Started before VRChat said which avatar is worn.
            self.rec.avatar_id = Some(id.to_owned());
            return;
        }
        out.extend(self.discard_recording());
        self.notice(out, NoticeLevel::Info, "Recording stopped".into(), "You changed avatars. Record again in the new one.".into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tests::{desc_with, ready};
    use nyamote_protocol::Access;

    fn seen(e: &Engine) -> Vec<(Vec<String>, &'static str, String)> {
        e.status().record.rows.into_iter().map(|r| (r.params, r.kind, r.label)).collect()
    }

    #[test]
    fn labels() {
        assert_eq!(label("Glow_Hue"), "Glow hue");
        assert_eq!(label("Outfit/HatOn"), "Hat on");
        assert_eq!(label("Outfit2"), "Outfit 2");
        assert_eq!(label("HUD_Toggle"), "HUD toggle");
        assert_eq!(label("ears"), "Ears");
        assert_eq!(label("___"), "___");
    }

    #[test]
    fn records_menu_changes_and_leaves_out_the_rest() {
        let mut e = ready();
        assert!(e.status().sharing);
        let out = e.start_recording(1_000);
        assert!(!e.status().sharing, "sharing pauses: {out:?}");
        assert_eq!(e.status().record.phase, RecordPhase::Recording);

        e.on_param("Hat", Value::Bool(true));
        e.on_param("Hat", Value::Bool(false));
        e.on_param("Tail", Value::Float(0.2));
        e.on_param("Tail", Value::Float(0.75));
        e.on_param("Viseme", Value::Int(3));
        e.on_param("Nyamote/Safety/1", Value::Bool(true));
        e.on_param("Tail_IsGrabbed", Value::Bool(true));
        e.on_param("ReadOnly", Value::Bool(false));
        e.on_param("Secret", Value::Bool(true));
        let v = e.status().record;
        assert_eq!(seen(&e), [(vec!["Hat".into()], "toggle", "Hat".into()), (vec!["Tail".into()], "radial", "Tail".into())]);
        assert_eq!(v.rows[0].seen, "Bool · off → on → off");
        assert_eq!(v.rows[1].seen, "Float · 0.20 to 0.75");
        let reasons: Vec<_> = v.left_out.iter().map(|l| (l.reason, l.names.clone())).collect();
        assert!(reasons.contains(&("Set by VRChat itself", vec!["Viseme".into()])), "{reasons:?}");
        assert!(reasons.contains(&("Belongs to Nyamote or an integration", vec!["Nyamote/Safety/1".into()])));
        assert!(reasons.contains(&("Physbones moving on their own", vec!["Tail_IsGrabbed".into()])));
        assert!(reasons.contains(&("Read-only", vec!["ReadOnly".into()])));
        assert!(reasons.contains(&("Blocked in your settings", vec!["Secret".into()])));

        e.stop_recording(43_500);
        let v = e.status().record;
        assert_eq!((v.phase, v.seconds), (RecordPhase::Stopped, 42));
        assert!(e.status().sharing, "sharing is back");
        // Changes after stopping are not recorded.
        e.on_param("Hat", Value::Bool(true));
        assert_eq!(e.status().record.rows[0].seen, "Bool · off → on → off");
        e.discard_recording();
        assert_eq!(e.status().record, RecordView::default());
    }

    #[test]
    fn ints_floats_and_pads() {
        let mut e = Engine::new("t", false);
        e.on_avatar(desc_with(&[
            ("Outfit", ParamKind::Int),
            ("Glow", ParamKind::Float),
            ("Lean_X", ParamKind::Float),
            ("Lean_Y", ParamKind::Float),
        ]));
        e.set_sharing(false, StopReason::Wearer);
        e.start_recording(0);
        for v in [1, 2, 3, 0] {
            e.on_param("Outfit", Value::Int(v));
        }
        e.on_param("Glow", Value::Float(1.0));
        e.on_param("Glow", Value::Float(0.0));
        e.on_param("Lean_X", Value::Float(0.4));
        e.on_param("Lean_Y", Value::Float(-0.3));
        let rows = e.status().record.rows;
        assert_eq!(rows[0].values, [1, 2, 3]);
        assert_eq!(rows[0].seen, "Int · 0, 1, 2, 3");
        assert_eq!((rows[1].kind, rows[1].seen.as_str()), ("toggle", "Float · 0 → 1 → 0"));
        assert_eq!((rows[2].params.clone(), rows[2].kind, rows[2].label.as_str()), (vec!["Lean_X".into(), "Lean_Y".into()], "two_axis", "Lean"));
        assert_eq!(rows.len(), 3);
        e.stop_recording(5_000);
        assert!(!e.status().sharing, "sharing was off before, so it stays off");
    }

    #[test]
    fn changing_avatars_drops_the_recording() {
        let mut e = ready();
        e.start_recording(0);
        e.on_param("Hat", Value::Bool(true));
        e.on_avatar_change("avtr_9b0c1d2e-3f40-4a5b-8c6d-7e8f90a1b2c3".into());
        assert_eq!(e.status().record.phase, RecordPhase::Idle);
        assert!(e.status().sharing);
    }

    #[test]
    fn read_only_info_is_respected() {
        let info = ParamInfo { name: "X".into(), kind: ParamKind::Bool, value: None, access: Access::Read };
        assert_eq!(left_out_reason("X", Some(&info)), Some("Read-only"));
        assert_eq!(left_out_reason("X", None), Some("Not in this avatar's parameter list"));
    }
}
