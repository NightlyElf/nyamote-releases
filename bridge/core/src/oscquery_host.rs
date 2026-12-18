//! The bridge's own OSCQuery service. VRChat finds it over mDNS, reads it, and then sends the avatar's
//! parameters to our OSC port, so no one has to edit VRChat's OSC settings by hand.

use std::net::SocketAddr;

use anyhow::{Context, Result};
use axum::extract::{RawQuery, State};
use axum::routing::get;
use axum::{Json, Router};
use nyamote_protocol::osc::{AVATAR_CHANGE, OSCQUERY_SERVICE, OSC_SERVICE};
use serde_json::{json, Value as Json_};

/// What the service says about us.
#[derive(Clone)]
struct Info {
    name: String,
    osc_port: u16,
}

/// The node tree: we want everything under `/avatar` (ACCESS 2 = write only, we only listen).
pub fn tree() -> Json_ {
    json!({
        "FULL_PATH": "/",
        "ACCESS": 0,
        "CONTENTS": {
            "avatar": {
                "FULL_PATH": "/avatar",
                "ACCESS": 2,
                "CONTENTS": {
                    "change": {"FULL_PATH": AVATAR_CHANGE, "ACCESS": 2, "TYPE": "s"},
                    "parameters": {"FULL_PATH": "/avatar/parameters", "ACCESS": 2, "CONTENTS": {}}
                }
            }
        }
    })
}

fn host_info(info: &Info) -> Json_ {
    json!({
        "NAME": info.name,
        "OSC_IP": "127.0.0.1",
        "OSC_PORT": info.osc_port,
        "OSC_TRANSPORT": "UDP",
        "EXTENSIONS": {"ACCESS": true, "VALUE": false}
    })
}

async fn root(State(info): State<Info>, RawQuery(q): RawQuery) -> Json<Json_> {
    Json(if q.as_deref() == Some("HOST_INFO") { host_info(&info) } else { tree() })
}

async fn avatar() -> Json<Json_> {
    Json(tree()["CONTENTS"]["avatar"].clone())
}

/// Serve OSCQuery on `port` (0 picks one). Returns the bound address.
pub async fn serve(name: String, port: u16, osc_port: u16) -> Result<SocketAddr> {
    // All interfaces: VRChat reads the address mDNS gives it, which may be the LAN address.
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", port)).await.context("OSCQuery port")?;
    let addr = listener.local_addr()?;
    let app = Router::new().route("/", get(root)).route("/avatar", get(avatar)).with_state(Info { name, osc_port });
    tokio::spawn(async move {
        if let Err(e) = axum::serve(listener, app).await {
            tracing::warn!("OSCQuery service stopped: {e}");
        }
    });
    Ok(addr)
}

/// Announce both services over mDNS, at 127.0.0.1 and this PC's main network address, picked once at start.
///
/// mDNS sends an address only on the adapter it belongs to. With 127.0.0.1 alone (bridge 0.3.1 to 0.4.1) the
/// announcement never reached VRChat, which then sent the bridge no parameters at all. Not every adapter's
/// address either: virtual adapters (WSL, Hyper-V, VPNs) come and go, each change announced the bridge again,
/// and VRChat showed its "Sending OSC data to" notice every time.
pub fn advertise(daemon: &mdns_sd::ServiceDaemon, name: &str, query_port: u16, osc_port: u16) -> Result<()> {
    let host = format!("{}.local.", name.to_ascii_lowercase());
    let mut addrs = vec![std::net::IpAddr::from([127, 0, 0, 1])];
    addrs.extend(main_ipv4());
    for (ty, port) in [(OSCQUERY_SERVICE, query_port), (OSC_SERVICE, osc_port)] {
        let info = mdns_sd::ServiceInfo::new(ty, name, &host, &addrs[..], port, None::<std::collections::HashMap<String, String>>)?;
        daemon.register(info).context("mDNS register")?;
    }
    Ok(())
}

/// `Nyamote-1a2b`: unique enough for two bridges on one network.
pub fn service_name() -> String {
    format!("Nyamote-{:04x}", rand::random::<u16>())
}

/// The IPv4 address of the adapter with the default route. Connecting a UDP socket only looks up the route:
/// nothing is sent (192.0.2.1 is a documentation address that nobody answers). None when offline.
pub fn main_ipv4() -> Option<std::net::IpAddr> {
    let s = std::net::UdpSocket::bind(("0.0.0.0", 0)).ok()?;
    s.connect(("192.0.2.1", 9)).ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_unspecified() && !ip.is_loopback()).then_some(ip)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn serves_host_info_and_tree() {
        let addr = serve("Nyamote-test".into(), 0, 9123).await.unwrap();
        let get = |path: &'static str| async move {
            reqwest::Client::builder()
                .no_proxy()
                .build()
                .unwrap()
                .get(format!("http://127.0.0.1:{}{path}", addr.port()))
                .send()
                .await
                .unwrap()
                .json::<Json_>()
                .await
                .unwrap()
        };
        let info = get("/?HOST_INFO").await;
        assert_eq!(info["OSC_PORT"], 9123);
        assert_eq!(info["OSC_TRANSPORT"], "UDP");
        let root = get("/").await;
        assert_eq!(root["CONTENTS"]["avatar"]["CONTENTS"]["change"]["FULL_PATH"], AVATAR_CHANGE);
        assert_eq!(get("/avatar").await["FULL_PATH"], "/avatar");
    }

    /// Another app on this PC (VRChat) finds the bridge, at 127.0.0.1 and the main address only.
    #[test]
    fn announced_at_loopback_and_main_address() {
        let ours = mdns_sd::ServiceDaemon::new().unwrap();
        let name = service_name();
        advertise(&ours, &name, 45123, 45124).unwrap();
        let other = mdns_sd::ServiceDaemon::new().unwrap();
        let rx = other.browse(OSCQUERY_SERVICE).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let mut found = None;
        while let Ok(ev) = rx.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now())) {
            if let mdns_sd::ServiceEvent::ServiceResolved(info) = ev {
                if info.get_fullname().starts_with(&name) {
                    found = Some(info);
                    break;
                }
            }
        }
        let info = found.expect("the bridge was not found over mDNS");
        assert_eq!(info.get_port(), 45123);
        let addrs: Vec<std::net::IpAddr> = info.get_addresses().iter().map(|a| a.to_ip_addr()).collect();
        let allowed: Vec<std::net::IpAddr> = std::iter::once(std::net::IpAddr::from([127, 0, 0, 1])).chain(main_ipv4()).collect();
        assert!(!addrs.is_empty() && addrs.iter().all(|a| allowed.contains(a)), "{addrs:?}");
        let _ = ours.shutdown();
        let _ = other.shutdown();
    }
}
