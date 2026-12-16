//! Bluetooth toys through Intiface Central, which speaks the open Buttplug protocol (version 3)
//! over a local websocket. Intiface does the Bluetooth part; Nyamote is only a client.
//!
//! [`Session`] is the protocol without I/O, so it is tested directly; [`run`] connects it.

use std::collections::BTreeMap;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use nyamote_protocol::bridge::Toy;
use serde_json::{json, Value as Json};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

use super::{Event, ToySource};

pub const DEFAULT_URL: &str = "ws://127.0.0.1:12345";

/// A level for one function of one toy (`toy` without the `bp:` prefix).
#[derive(Debug, Clone, PartialEq)]
pub struct ToyCmd {
    pub toy: String,
    pub function: u8,
    pub level: f32,
}

#[derive(Debug, Clone, PartialEq)]
struct Device {
    name: String,
    /// ScalarCmd actuators, by index.
    actuators: Vec<String>,
}

/// The Buttplug client state.
#[derive(Debug, Default)]
pub struct Session {
    next_id: u32,
    devices: BTreeMap<u32, Device>,
    /// The server wants a ping this often (ms), 0 for never.
    pub max_ping_ms: u64,
}

impl Session {
    fn msg(&mut self, kind: &str, mut body: Json) -> String {
        self.next_id += 1;
        body["Id"] = json!(self.next_id);
        json!([{ kind: body }]).to_string()
    }

    pub fn hello(&mut self) -> String {
        self.msg("RequestServerInfo", json!({"ClientName": "Nyamote", "MessageVersion": 3}))
    }

    pub fn ping(&mut self) -> String {
        self.msg("Ping", json!({}))
    }

    pub fn stop_all(&mut self) -> String {
        self.msg("StopAllDevices", json!({}))
    }

    /// A ScalarCmd, or `None` for an unknown toy or function.
    pub fn level(&mut self, cmd: &ToyCmd) -> Option<String> {
        let index: u32 = cmd.toy.parse().ok()?;
        let actuator = self.devices.get(&index)?.actuators.get(usize::from(cmd.function))?.clone();
        Some(self.msg(
            "ScalarCmd",
            json!({"DeviceIndex": index, "Scalars": [{"Index": cmd.function, "Scalar": f64::from(cmd.level.clamp(0.0, 1.0)), "ActuatorType": actuator}]}),
        ))
    }

    pub fn toys(&self) -> Vec<Toy> {
        self.devices
            .iter()
            .map(|(i, d)| Toy { id: format!("{}{i}", ToySource::Intiface.prefix()), name: d.name.clone(), functions: d.actuators.clone() })
            .collect()
    }

    /// Handle one text frame. Returns frames to send and whether the toy list changed.
    pub fn handle(&mut self, text: &str) -> (Vec<String>, bool) {
        let Ok(Json::Array(msgs)) = serde_json::from_str::<Json>(text) else { return (Vec::new(), false) };
        let mut out = Vec::new();
        let mut changed = false;
        for m in msgs {
            let Some((kind, body)) = m.as_object().and_then(|o| o.iter().next()) else { continue };
            match kind.as_str() {
                "ServerInfo" => {
                    self.max_ping_ms = body.get("MaxPingTime").and_then(Json::as_u64).unwrap_or(0);
                    out.push(self.msg("RequestDeviceList", json!({})));
                    out.push(self.msg("StartScanning", json!({})));
                }
                "DeviceList" => {
                    self.devices.clear();
                    for d in body.get("Devices").and_then(Json::as_array).into_iter().flatten() {
                        self.add(d);
                    }
                    changed = true;
                }
                "DeviceAdded" => {
                    self.add(body);
                    changed = true;
                }
                "DeviceRemoved" => {
                    if let Some(i) = body.get("DeviceIndex").and_then(Json::as_u64) {
                        changed |= self.devices.remove(&(i as u32)).is_some();
                    }
                }
                "Error" => tracing::debug!("Intiface: {body}"),
                _ => {}
            }
        }
        (out, changed)
    }

    fn add(&mut self, d: &Json) {
        let Some(index) = d.get("DeviceIndex").and_then(Json::as_u64) else { return };
        let name = d
            .get("DeviceDisplayName")
            .and_then(Json::as_str)
            .filter(|s| !s.is_empty())
            .or_else(|| d.get("DeviceName").and_then(Json::as_str))
            .unwrap_or("Toy")
            .to_string();
        let actuators: Vec<String> = d
            .pointer("/DeviceMessages/ScalarCmd")
            .and_then(Json::as_array)
            .into_iter()
            .flatten()
            .filter_map(|a| a.get("ActuatorType").and_then(Json::as_str).map(String::from))
            .collect();
        if !actuators.is_empty() {
            self.devices.insert(index as u32, Device { name, actuators });
        }
    }
}

/// Stays connected to Intiface (retrying) until the sender is dropped, then stops every toy.
pub async fn run(url: String, mut rx: mpsc::UnboundedReceiver<ToyCmd>, events: mpsc::UnboundedSender<Event>) {
    let mut told = false;
    loop {
        match tokio_tungstenite::connect_async(url.as_str()).await {
            Ok((ws, _)) => {
                told = false;
                let ended = session(ws, &mut rx, &events).await;
                let _ = events.send(Event::Toys { source: ToySource::Intiface, toys: Vec::new() });
                if ended {
                    return;
                }
            }
            Err(e) => {
                if !told {
                    tracing::debug!("Intiface: {e}");
                    let _ = events.send(Event::Problem {
                        title: "Intiface Central".into(),
                        body: format!("Not reachable at {url}. Start Intiface Central and its server."),
                    });
                    told = true;
                }
            }
        }
        // Wait, but notice the module being turned off.
        let wait = tokio::time::sleep(Duration::from_secs(10));
        tokio::pin!(wait);
        loop {
            tokio::select! {
                _ = &mut wait => break,
                cmd = rx.recv() => if cmd.is_none() { return },
            }
        }
    }
}

/// One connection. `true` when the module was turned off.
async fn session<S>(ws: S, rx: &mut mpsc::UnboundedReceiver<ToyCmd>, events: &mpsc::UnboundedSender<Event>) -> bool
where
    S: futures_util::Stream<Item = Result<Message, tokio_tungstenite::tungstenite::Error>>
        + futures_util::Sink<Message, Error = tokio_tungstenite::tungstenite::Error>
        + Unpin,
{
    let (mut tx, mut frames) = ws.split();
    let mut s = Session::default();
    if tx.send(Message::text(s.hello())).await.is_err() {
        return false;
    }
    let mut ping = tokio::time::interval(Duration::from_secs(1));
    loop {
        tokio::select! {
            frame = frames.next() => {
                let Some(Ok(frame)) = frame else { return false };
                let Message::Text(text) = frame else { continue };
                let (out, changed) = s.handle(text.as_str());
                for o in out {
                    if tx.send(Message::text(o)).await.is_err() {
                        return false;
                    }
                }
                if changed {
                    let _ = events.send(Event::Toys { source: ToySource::Intiface, toys: s.toys() });
                    if s.max_ping_ms > 0 {
                        ping = tokio::time::interval(Duration::from_millis((s.max_ping_ms / 2).max(100)));
                    }
                }
            }
            cmd = rx.recv() => match cmd {
                Some(cmd) => {
                    if let Some(m) = s.level(&cmd) {
                        if tx.send(Message::text(m)).await.is_err() {
                            return false;
                        }
                    }
                }
                None => {
                    let _ = tx.send(Message::text(s.stop_all())).await;
                    let _ = tx.close().await;
                    return true;
                }
            },
            _ = ping.tick() => {
                if s.max_ping_ms > 0 && tx.send(Message::text(s.ping())).await.is_err() {
                    return false;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = r#"[{"DeviceList":{"Id":2,"Devices":[
        {"DeviceName":"Vibe One","DeviceIndex":0,"DeviceMessages":{"ScalarCmd":[{"StepCount":20,"ActuatorType":"Vibrate"},{"StepCount":20,"ActuatorType":"Rotate"}],"StopDeviceCmd":{}}},
        {"DeviceName":"Sensor","DeviceIndex":1,"DeviceMessages":{"SensorReadCmd":[]}}
    ]}}]"#;

    #[test]
    fn handshake_and_devices() {
        let mut s = Session::default();
        assert!(s.hello().contains(r#""MessageVersion":3"#));
        let (out, changed) = s.handle(r#"[{"ServerInfo":{"Id":1,"ServerName":"Intiface","MessageVersion":3,"MaxPingTime":1000}}]"#);
        assert!(!changed);
        assert_eq!(s.max_ping_ms, 1000);
        assert!(out[0].contains("RequestDeviceList") && out[1].contains("StartScanning"));

        let (_, changed) = s.handle(LIST);
        assert!(changed);
        assert_eq!(s.toys(), vec![Toy { id: "bp:0".into(), name: "Vibe One".into(), functions: vec!["Vibrate".into(), "Rotate".into()] }]);

        let m = s.level(&ToyCmd { toy: "0".into(), function: 1, level: 2.0 }).unwrap();
        let v: Json = serde_json::from_str(&m).unwrap();
        assert_eq!(v[0]["ScalarCmd"]["Scalars"][0], json!({"Index":1,"Scalar":1.0,"ActuatorType":"Rotate"}));
        assert!(s.level(&ToyCmd { toy: "0".into(), function: 2, level: 0.5 }).is_none());
        assert!(s.level(&ToyCmd { toy: "9".into(), function: 0, level: 0.5 }).is_none());

        let (_, changed) = s.handle(r#"[{"DeviceRemoved":{"Id":0,"DeviceIndex":0}}]"#);
        assert!(changed);
        assert!(s.toys().is_empty());
        assert_eq!(s.handle("not json"), (Vec::new(), false));
    }
}
