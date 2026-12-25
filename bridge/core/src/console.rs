//! The Console page: what goes between this bridge and the server, newest last. Kept in memory only
//! (the last [`KEEP`] lines) and never written to disk. Messages carry no secrets: the server token
//! travels in the connection's header, and device keys never reach the server.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use nyamote_protocol::bridge::{BridgeMsg, ServerMsg};
use nyamote_protocol::Value;
use serde::Serialize;

/// Lines kept.
pub const KEEP: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Dir {
    /// Bridge → server.
    Out,
    /// Server → bridge.
    In,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Line {
    /// Grows by one per line; the window asks for lines after the last one it has.
    pub n: u64,
    /// Unix time in milliseconds.
    pub at: u64,
    pub dir: Dir,
    pub text: String,
}

#[derive(Default)]
pub struct Console {
    inner: Mutex<(VecDeque<Line>, u64)>,
}

impl Console {
    pub fn sent(&self, msg: &BridgeMsg) {
        self.push(Dir::Out, describe_out(msg));
    }

    pub fn received(&self, msg: &ServerMsg) {
        self.push(Dir::In, describe_in(msg));
    }

    fn push(&self, dir: Dir, texts: Vec<String>) {
        if texts.is_empty() {
            return;
        }
        let at = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
        let mut g = self.inner.lock().unwrap();
        let (lines, next) = &mut *g;
        for text in texts {
            *next += 1;
            lines.push_back(Line { n: *next, at, dir, text });
        }
        let extra = lines.len().saturating_sub(KEEP);
        lines.drain(..extra);
    }

    /// Lines after `n` (0 for all of them).
    pub fn since(&self, n: u64) -> Vec<Line> {
        self.inner.lock().unwrap().0.iter().filter(|l| l.n > n).cloned().collect()
    }

    pub fn clear(&self) {
        self.inner.lock().unwrap().0.clear();
    }
}

pub fn value(v: Value) -> String {
    match v {
        Value::Bool(b) => b.to_string(),
        Value::Int(i) => i.to_string(),
        Value::Float(f) => format!("{f:.3}"),
    }
}

fn tag<T: Serialize>(msg: &T) -> String {
    serde_json::to_value(msg).ok().and_then(|v| v.get("t").and_then(|t| t.as_str()).map(str::to_owned)).unwrap_or_else(|| "message".into())
}

fn on_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

pub fn describe_out(msg: &BridgeMsg) -> Vec<String> {
    match msg {
        BridgeMsg::Pong { .. } => vec![],
        BridgeMsg::Params { changes } => changes.iter().map(|(n, v)| format!("{n} = {}", value(*v))).collect(),
        BridgeMsg::Avatar { id, name, params } => {
            vec![format!("Avatar {} ({id}), {} parameters", name.as_deref().unwrap_or("with no name"), params.len())]
        }
        BridgeMsg::AvatarUnload => vec!["Avatar unloaded".into()],
        BridgeMsg::Sharing { on, .. } => vec![format!("Sharing {}", on_off(*on))],
        BridgeMsg::SafeMode { on } => vec![format!("Safety mode {}", on_off(*on))],
        BridgeMsg::HeartRate { bpm } => vec![bpm.map_or_else(|| "Heart rate: none".into(), |b| format!("Heart rate {b} bpm"))],
        BridgeMsg::NowPlaying { track } => vec![track.as_ref().map_or_else(|| "Media: nothing".into(), |t| format!("Media: {}", t.title))],
        other => vec![tag(other)],
    }
}

fn estim_ch(c: u8) -> char {
    if c == 0 { 'A' } else { 'B' }
}

pub fn describe_in(msg: &ServerMsg) -> Vec<String> {
    match msg {
        ServerMsg::Ping { .. } => vec![],
        ServerMsg::Set { name, value: v } => vec![format!("{name} = {}", value(*v))],
        ServerMsg::SetMany { changes } => changes.iter().map(|(n, v)| format!("{n} = {}", value(*v))).collect(),
        ServerMsg::Move { vertical, horizontal, turn } => vec![format!("Move {vertical:.2} {horizontal:.2} turn {turn:.2}")],
        ServerMsg::Height { meters } => vec![format!("Height {meters:.2} m")],
        ServerMsg::ChangeAvatar { id } => vec![format!("Change avatar to {id}")],
        ServerMsg::Shock { shocker, action, intensity, duration_ms } => {
            vec![format!("Shocker {shocker}: {action:?} {intensity}% for {duration_ms} ms")]
        }
        ServerMsg::ToyLevel { toy, function, level } => vec![format!("Toy {toy} function {function}: {:.0}%", level * 100.0)],
        ServerMsg::EstimStrength { channel, strength } => vec![format!("E-stim channel {}: strength {strength}", estim_ch(*channel))],
        ServerMsg::VestTouch { spots, level } => vec![format!("Vest: {} at {level}%", if spots.len() == 1 { "1 spot".into() } else { format!("{} spots", spots.len()) })],
        ServerMsg::LockTime { seconds, .. } => vec![format!("Lock: {:+} min", seconds / 60)],
        ServerMsg::EstimWave { channel, wave } => vec![format!("E-stim channel {}: waveform of {} ms", estim_ch(*channel), wave.len() * 25)],
        ServerMsg::EstimStop { channel } => vec![channel.map_or_else(|| "E-stim: stop".into(), |c| format!("E-stim channel {}: stop", estim_ch(c)))],
        other => vec![tag(other)],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn keeps_the_last_lines_and_skips_pings() {
        let c = Console::default();
        c.received(&ServerMsg::Ping { n: 1 });
        c.sent(&BridgeMsg::Pong { n: 1 });
        assert!(c.since(0).is_empty());
        c.sent(&BridgeMsg::Params { changes: BTreeMap::from([("Ears".into(), Value::Bool(true)), ("Tail".into(), Value::Float(0.5))]) });
        c.received(&ServerMsg::Set { name: "Hat".into(), value: Value::Int(2) });
        let all = c.since(0);
        let texts: Vec<_> = all.iter().map(|l| (l.dir, l.text.as_str())).collect();
        assert_eq!(texts, [(Dir::Out, "Ears = true"), (Dir::Out, "Tail = 0.500"), (Dir::In, "Hat = 2")]);
        assert_eq!(c.since(all[1].n).len(), 1);
        for _ in 0..KEEP {
            c.received(&ServerMsg::StopSharing);
        }
        let all = c.since(0);
        assert_eq!(all.len(), KEEP);
        assert_eq!(all[0].text, "stop_sharing");
        c.clear();
        assert!(c.since(0).is_empty());
    }
}
