//! Talking to VRChat: finding its OSCQuery service, reading the avatar, the config-file fallback and
//! OSC encoding.

use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use nyamote_protocol::osc::{param_address, param_name, AVATAR_CHANGE, OSCQUERY_SERVICE, OSC_SERVICE, VRCHAT_SERVICE_PREFIX};
use nyamote_protocol::oscquery::{self, AvatarDesc};
use nyamote_protocol::rules::{EYE_HEIGHT_ADDRESS, HEIGHT_PARAM};
use nyamote_protocol::Value;
use rosc::{OscMessage, OscPacket, OscType};
use tokio::sync::mpsc;

use crate::engine::OscOut;

/// What VRChat sent us over OSC, decoded.
#[derive(Debug, Clone, PartialEq)]
pub enum OscIn {
    Param { name: String, value: Value },
    AvatarChange(String),
}

/// Decode one UDP datagram (a message or a bundle) into the messages the bridge cares about.
pub fn decode(buf: &[u8]) -> Vec<OscIn> {
    let Ok((_, packet)) = rosc::decoder::decode_udp(buf) else { return Vec::new() };
    let mut out = Vec::new();
    walk(packet, &mut out);
    out
}

fn walk(p: OscPacket, out: &mut Vec<OscIn>) {
    match p {
        OscPacket::Bundle(b) => b.content.into_iter().for_each(|p| walk(p, out)),
        OscPacket::Message(m) => {
            let first = m.args.into_iter().next();
            if m.addr == AVATAR_CHANGE {
                if let Some(OscType::String(id)) = first {
                    out.push(OscIn::AvatarChange(id));
                }
            } else if m.addr == EYE_HEIGHT_ADDRESS {
                // VRChat tells a new height here too; to the bridge both are the same.
                if let Some(OscType::Float(f)) = first {
                    out.push(OscIn::Param { name: HEIGHT_PARAM.to_owned(), value: Value::Float(f) });
                }
            } else if let Some(name) = param_name(&m.addr) {
                let value = match first {
                    Some(OscType::Bool(b)) => Value::Bool(b),
                    Some(OscType::Int(i)) => Value::Int(i),
                    Some(OscType::Float(f)) => Value::Float(f),
                    _ => return,
                };
                out.push(OscIn::Param { name: name.to_owned(), value });
            }
        }
    }
}

/// Encode one message for VRChat.
pub fn encode(out: &OscOut) -> Vec<u8> {
    let (addr, args) = match out {
        OscOut::Param { name, value } => (
            param_address(name),
            vec![match *value {
                Value::Bool(b) => OscType::Bool(b),
                Value::Int(i) => OscType::Int(i),
                Value::Float(f) => OscType::Float(f),
            }],
        ),
        OscOut::Height(m) => (EYE_HEIGHT_ADDRESS.to_owned(), vec![OscType::Float(*m)]),
        OscOut::AvatarChange(id) => (AVATAR_CHANGE.to_owned(), vec![OscType::String(id.clone())]),
        OscOut::Input { axis, value } => (format!("/input/{axis}"), vec![OscType::Float(*value)]),
        // Sent at once, without the notification sound.
        OscOut::Chatbox(text) => ("/chatbox/input".to_owned(), vec![OscType::String(text.clone()), OscType::Bool(true), OscType::Bool(false)]),
        OscOut::Button { name, down } => (format!("/input/{name}"), vec![OscType::Int(i32::from(*down))]),
    };
    rosc::encoder::encode(&OscPacket::Message(OscMessage { addr, args })).unwrap_or_default()
}

fn http() -> reqwest::Client {
    reqwest::Client::builder().timeout(Duration::from_secs(3)).no_proxy().build().unwrap_or_default()
}

/// `GET /avatar` from an OSCQuery service.
pub async fn fetch_avatar(query: SocketAddr) -> Result<AvatarDesc> {
    let tree: serde_json::Value =
        http().get(format!("http://{query}/avatar")).send().await?.error_for_status()?.json().await.context("OSCQuery reply")?;
    Ok(oscquery::parse_tree(&tree))
}

/// `…\LocalLow\VRChat\VRChat\OSC`, where VRChat writes one config file per avatar (inside the Proton
/// prefix on Linux).
pub fn default_osc_dir() -> Option<PathBuf> {
    crate::platform::vrchat_data_dir().map(|d| d.join("OSC"))
}

/// Find `usr_*/Avatars/<id>.json` under the OSC folder. Returns the VRChat user id (the folder name) and
/// the parsed file. When several accounts have the file, the newest one wins.
pub fn read_avatar_file(osc_dir: &Path, avatar_id: &str) -> Option<(String, AvatarDesc)> {
    if avatar_id.contains(['/', '\\', '.']) {
        return None;
    }
    let mut best: Option<(std::time::SystemTime, String, PathBuf)> = None;
    for entry in std::fs::read_dir(osc_dir).ok()?.flatten() {
        let user = entry.file_name().to_string_lossy().into_owned();
        if !user.starts_with("usr_") {
            continue;
        }
        let path = entry.path().join("Avatars").join(format!("{avatar_id}.json"));
        let Ok(meta) = std::fs::metadata(&path) else { continue };
        let modified = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
        if best.as_ref().is_none_or(|(t, _, _)| modified > *t) {
            best = Some((modified, user, path));
        }
    }
    let (_, user, path) = best?;
    let mut desc = oscquery::parse_config_file(&std::fs::read_to_string(path).ok()?)?;
    desc.id.get_or_insert_with(|| avatar_id.to_owned());
    Some((user, desc))
}

/// Where VRChat's OSCQuery service is, from mDNS.
#[derive(Debug, Clone, PartialEq)]
pub enum Found {
    Up { name: String, addr: SocketAddr },
    Gone { name: String },
    /// The VRC Shock Button app's OSC port on this PC, or `None` when it went away.
    ShockButton(Option<u16>),
    /// OscGoesBrrr's OSCQuery service on this PC, by its port.
    Ogb(Option<u16>),
}

fn is_ogb(instance: &str) -> bool {
    let n = instance.to_ascii_lowercase();
    n == "ogb" || n.starts_with("ogb-") || n.starts_with("ogb_") || n.contains("oscgoesbrrr")
}

/// The OSC port an OSCQuery service on this PC names in its `HOST_INFO`.
pub async fn osc_port(query: u16) -> Option<u16> {
    let url = format!("http://127.0.0.1:{query}/?HOST_INFO");
    let info: serde_json::Value = http().get(url).send().await.ok()?.json().await.ok()?;
    info.get("OSC_PORT")?.as_u64()?.try_into().ok().filter(|p| *p != 0)
}

/// Browse `_osc._udp` for the VRC Shock Button app, so presses can go to it straight.
pub fn browse_shock_button(daemon: &mdns_sd::ServiceDaemon, tx: mpsc::UnboundedSender<Found>) -> Result<()> {
    use crate::integrations::apps::is_shock_button_service;
    let rx = daemon.browse(OSC_SERVICE).context("mDNS browse")?;
    std::thread::Builder::new().name("nyamote-mdns-apps".into()).spawn(move || {
        while let Ok(event) = rx.recv() {
            let found = match event {
                mdns_sd::ServiceEvent::ServiceResolved(info) if is_shock_button_service(&instance_name(info.get_fullname())) => {
                    // Only the port is used: presses always go to 127.0.0.1, never to another machine.
                    Found::ShockButton(Some(info.get_port()))
                }
                mdns_sd::ServiceEvent::ServiceRemoved(_, fullname) if is_shock_button_service(&instance_name(&fullname)) => {
                    Found::ShockButton(None)
                }
                _ => continue,
            };
            if tx.send(found).is_err() {
                break;
            }
        }
    })?;
    Ok(())
}

/// Browse `_oscjson._tcp` for `VRChat-Client-*` services, and OscGoesBrrr's, and report them on `tx`.
pub fn browse(daemon: &mdns_sd::ServiceDaemon, tx: mpsc::UnboundedSender<Found>) -> Result<()> {
    let rx = daemon.browse(OSCQUERY_SERVICE).context("mDNS browse")?;
    std::thread::Builder::new().name("nyamote-mdns".into()).spawn(move || {
        while let Ok(event) = rx.recv() {
            let found = match event {
                mdns_sd::ServiceEvent::ServiceResolved(info) => {
                    let name = instance_name(info.get_fullname());
                    if is_ogb(&name) {
                        if tx.send(Found::Ogb(Some(info.get_port()))).is_err() {
                            break;
                        }
                        continue;
                    }
                    if !name.starts_with(VRCHAT_SERVICE_PREFIX) {
                        continue;
                    }
                    let addrs: Vec<IpAddr> = info.get_addresses().iter().map(|a| a.to_ip_addr()).collect();
                    let Some(ip) = pick_address(&addrs) else { continue };
                    Found::Up { name, addr: SocketAddr::new(ip, info.get_port()) }
                }
                mdns_sd::ServiceEvent::ServiceRemoved(_, fullname) => {
                    let name = instance_name(&fullname);
                    if is_ogb(&name) {
                        let _ = tx.send(Found::Ogb(None));
                        continue;
                    }
                    if !name.starts_with(VRCHAT_SERVICE_PREFIX) {
                        continue;
                    }
                    Found::Gone { name }
                }
                _ => continue,
            };
            if tx.send(found).is_err() {
                break;
            }
        }
    })?;
    Ok(())
}

fn instance_name(fullname: &str) -> String {
    fullname.split('.').next().unwrap_or("").to_owned()
}

/// Prefer loopback (VRChat runs on this PC), then any IPv4, then anything.
pub fn pick_address(addrs: &[IpAddr]) -> Option<IpAddr> {
    addrs
        .iter()
        .find(|a| a.is_loopback())
        .or_else(|| addrs.iter().find(|a| a.is_ipv4()))
        .or_else(|| addrs.first())
        .copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oscgoesbrrr_by_name() {
        assert!(is_ogb("OGB") && is_ogb("OGB-1A2B") && is_ogb("OscGoesBrrr"));
        assert!(!is_ogb("VRChat-Client-OGB") && !is_ogb("Nyamote-1") && !is_ogb("ogbert"));
    }

    #[test]
    fn a_chatbox_line_is_shown_at_once_and_silently() {
        let (_, p) = rosc::decoder::decode_udp(&encode(&OscOut::Chatbox("hi ♡".into()))).unwrap();
        let OscPacket::Message(m) = p else { panic!("not a message") };
        assert_eq!(m.addr, "/chatbox/input");
        assert_eq!(m.args, vec![OscType::String("hi ♡".into()), OscType::Bool(true), OscType::Bool(false)]);
    }

    #[test]
    fn osc_round_trip() {
        let outs = [
            OscOut::Param { name: "Hat".into(), value: Value::Bool(true) },
            OscOut::Param { name: "Tail".into(), value: Value::Float(0.5) },
            OscOut::Param { name: "Outfit".into(), value: Value::Int(3) },
            OscOut::AvatarChange("avtr_x".into()),
        ];
        let got: Vec<_> = outs.iter().flat_map(|o| decode(&encode(o))).collect();
        assert_eq!(got, [
            OscIn::Param { name: "Hat".into(), value: Value::Bool(true) },
            OscIn::Param { name: "Tail".into(), value: Value::Float(0.5) },
            OscIn::Param { name: "Outfit".into(), value: Value::Int(3) },
            OscIn::AvatarChange("avtr_x".into()),
        ]);
        assert_eq!(decode(&encode(&OscOut::Height(2.0))), [OscIn::Param { name: HEIGHT_PARAM.into(), value: Value::Float(2.0) }]);
        // Other addresses and garbage are ignored.
        assert!(decode(&encode(&OscOut::Input { axis: "Vertical", value: 1.0 })).is_empty());
        assert!(decode(b"nonsense").is_empty());
    }

    #[test]
    fn bundles_are_flattened() {
        let msg = |addr: &str, arg| OscPacket::Message(OscMessage { addr: addr.into(), args: vec![arg] });
        let bundle = OscPacket::Bundle(rosc::OscBundle {
            timetag: rosc::OscTime { seconds: 0, fractional: 1 },
            content: vec![msg("/avatar/parameters/A", OscType::Bool(true)), msg("/avatar/parameters/B", OscType::Int(2))],
        });
        assert_eq!(decode(&rosc::encoder::encode(&bundle).unwrap()).len(), 2);
    }

    #[test]
    fn config_file_fallback() {
        let dir = tempfile::tempdir().unwrap();
        let id = "avtr_9b0c1d2e-3f40-4a5b-8c6d-7e8f90a1b2c3";
        let avatars = dir.path().join("usr_abc").join("Avatars");
        std::fs::create_dir_all(&avatars).unwrap();
        std::fs::write(
            avatars.join(format!("{id}.json")),
            "\u{feff}{\"id\":\"avtr_9b0c1d2e-3f40-4a5b-8c6d-7e8f90a1b2c3\",\"name\":\"Fox\",\"parameters\":[\
             {\"name\":\"Hoodie\",\"input\":{\"address\":\"/avatar/parameters/Hoodie\",\"type\":\"Bool\"},\
              \"output\":{\"address\":\"/avatar/parameters/Hoodie\",\"type\":\"Bool\"}}]}",
        )
        .unwrap();
        std::fs::create_dir_all(dir.path().join("not_a_user")).unwrap();
        let (user, desc) = read_avatar_file(dir.path(), id).unwrap();
        assert_eq!(user, "usr_abc");
        assert_eq!(desc.name.as_deref(), Some("Fox"));
        assert_eq!(desc.params[0].name, "Hoodie");
        assert!(read_avatar_file(dir.path(), "avtr_missing").is_none());
        assert!(read_avatar_file(dir.path(), "../../etc").is_none());
    }

    #[test]
    fn address_choice() {
        let lan: IpAddr = "192.168.1.5".parse().unwrap();
        let v6: IpAddr = "fe80::1".parse().unwrap();
        let lo: IpAddr = "127.0.0.1".parse().unwrap();
        assert_eq!(pick_address(&[v6, lan, lo]), Some(lo));
        assert_eq!(pick_address(&[v6, lan]), Some(lan));
        assert_eq!(pick_address(&[]), None);
    }
}
