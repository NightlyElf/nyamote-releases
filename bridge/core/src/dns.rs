//! Finding the Nyamote server when this network's own name lookup can't, or answers with nowhere.
//!
//! Some routers, schools and providers don't pass names on. The bridge always asks the PC's own lookup first. Only when that
//! fails does it ask Cloudflare's public one, over HTTPS, for the address of the Nyamote server and nothing else. The
//! certificate is still checked against the server's name, so a wrong answer can't lead anywhere else.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::handshake::client::{Request, Response};
use tokio_tungstenite::tungstenite::Error as WsError;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

const HOST: &str = "cloudflare-dns.com";
const AT: [Ipv4Addr; 2] = [Ipv4Addr::new(1, 1, 1, 1), Ipv4Addr::new(1, 0, 0, 1)];
/// How long an answer is used again, and how long nobody asks after there was none.
const KEEP: Duration = Duration::from_secs(600);
const KEEP_NONE: Duration = Duration::from_secs(60);

/// A name the whole internet knows. This PC's and the home network's own names are nobody's business.
fn public(host: &str) -> bool {
    let h = host.trim_end_matches('.').to_ascii_lowercase();
    let own = ["localhost", "local", "lan", "home", "internal", "arpa", "test", "localdomain"];
    h.parse::<IpAddr>().is_err() && h.rsplit_once('.').is_some_and(|(_, last)| !own.contains(&last))
}

/// A blocked name is often answered with 0.0.0.0 or this PC itself.
fn somewhere(host: &str, ip: IpAddr) -> bool {
    !public(host) || !(ip.is_unspecified() || ip.is_loopback())
}

/// The addresses in an answer of Cloudflare's JSON lookup.
fn parse(text: &str) -> Vec<IpAddr> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else { return Vec::new() };
    let answers = v["Answer"].as_array().map(Vec::as_slice).unwrap_or_default();
    // Type 1 is an address; a name that stands for another one comes along as type 5.
    let ips = answers.iter().filter(|a| a["type"] == 1).filter_map(|a| a["data"].as_str()?.parse::<Ipv4Addr>().ok());
    ips.filter(|ip| !(ip.is_unspecified() || ip.is_loopback() || ip.is_private() || ip.is_link_local())).map(IpAddr::V4).take(8).collect()
}

async fn ask(host: &str) -> reqwest::Result<Vec<IpAddr>> {
    let at: Vec<_> = AT.iter().map(|ip| SocketAddr::from((*ip, 443))).collect();
    let http = reqwest::Client::builder().timeout(Duration::from_secs(6)).resolve_to_addrs(HOST, &at).build()?;
    let r = http.get(format!("https://{HOST}/dns-query")).query(&[("name", host), ("type", "A")]).header("Accept", "application/dns-json").send().await?;
    Ok(parse(&r.error_for_status()?.text().await?))
}

/// Cloudflare's answer, kept for a while.
async fn elsewhere(host: &str) -> Vec<IpAddr> {
    static KNOWN: OnceLock<Mutex<HashMap<String, (Vec<IpAddr>, Instant)>>> = OnceLock::new();
    let known = KNOWN.get_or_init(Default::default);
    if let Some((ips, until)) = known.lock().unwrap().get(host) {
        if *until > Instant::now() {
            return ips.clone();
        }
    }
    tracing::info!("this network doesn't find the server; asking Cloudflare's lookup");
    let ips = ask(host).await.unwrap_or_else(|e| {
        tracing::debug!("lookup: {e}");
        Vec::new()
    });
    let keep = if ips.is_empty() { KEEP_NONE } else { KEEP };
    known.lock().unwrap().insert(host.to_owned(), (ips.clone(), Instant::now() + keep));
    ips
}

/// What this PC's own lookup says, without the answers that lead nowhere.
async fn own(host: &str, port: u16) -> std::io::Result<Vec<SocketAddr>> {
    // A lookup that never answers is one that fails.
    let found = tokio::time::timeout(Duration::from_secs(5), tokio::net::lookup_host((host, port))).await;
    Ok(found.map_err(|_| std::io::ErrorKind::TimedOut)??.filter(|a| somewhere(host, a.ip())).collect())
}

struct Lookup;

impl Resolve for Lookup {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let host = name.as_str().to_owned();
            let mut found = own(&host, 0).await;
            if public(&host) && !found.as_ref().is_ok_and(|f| !f.is_empty()) {
                let ips = elsewhere(&host).await;
                if !ips.is_empty() {
                    found = Ok(ips.into_iter().map(|ip| SocketAddr::new(ip, 0)).collect());
                }
            }
            Ok(Box::new(found?.into_iter()) as Addrs)
        })
    }
}

/// For calls to the Nyamote server. Not for any other service: their names stay between this PC and its own lookup.
pub fn client() -> reqwest::ClientBuilder {
    reqwest::Client::builder().dns_resolver(Arc::new(Lookup))
}

type Socket = (WebSocketStream<MaybeTlsStream<TcpStream>>, Response);

/// A WebSocket to the Nyamote server.
pub async fn connect(req: Request) -> Result<Socket, WsError> {
    let host = req.uri().host().unwrap_or_default().to_owned();
    if !public(&host) || own(&host, 443).await.is_ok_and(|f| !f.is_empty()) {
        return tokio_tungstenite::connect_async(req).await;
    }
    let ips = elsewhere(&host).await;
    if ips.is_empty() {
        return tokio_tungstenite::connect_async(req).await;
    }
    connect_at(req, &ips).await
}

/// To these addresses, under the name in the request.
async fn connect_at(req: Request, ips: &[IpAddr]) -> Result<Socket, WsError> {
    let port = req.uri().port_u16().unwrap_or(if req.uri().scheme_str() == Some("ws") { 80 } else { 443 });
    let at: Vec<_> = ips.iter().map(|ip| SocketAddr::new(*ip, port)).collect();
    let tcp = TcpStream::connect(&at[..]).await?;
    tokio_tungstenite::client_async_tls(req.into_client_request()?, tcp).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_names_are_asked_about() {
        for yes in ["nyamote.example", "a.b.com", "a.b.com."] {
            assert!(public(yes), "{yes}");
        }
        for no in ["localhost", "127.0.0.1", "::1", "192.168.1.5", "pc", "nas.local", "pc.lan", "x.home", "1.168.192.in-addr.arpa"] {
            assert!(!public(no), "{no}");
        }
        assert!(!somewhere("a.com", "0.0.0.0".parse().unwrap()) && !somewhere("a.com", "127.0.0.1".parse().unwrap()));
        assert!(somewhere("localhost", "127.0.0.1".parse().unwrap()) && somewhere("a.com", "93.184.216.34".parse().unwrap()));
    }

    #[test]
    fn reads_the_addresses() {
        let t = r#"{"Status":0,"Answer":[{"name":"a.com","type":5,"TTL":300,"data":"b.com."},{"name":"b.com","type":1,"TTL":300,"data":"104.16.1.2"},{"name":"b.com","type":1,"data":"10.0.0.1"}]}"#;
        assert_eq!(parse(t), ["104.16.1.2".parse::<IpAddr>().unwrap()]);
        assert!(parse(r#"{"Status":3}"#).is_empty() && parse("<html>").is_empty());
    }

    #[tokio::test]
    async fn the_name_stays_when_the_address_comes_from_elsewhere() {
        use tokio_tungstenite::tungstenite::handshake::server::{Request as Asked, Response as Answer};
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let (s, _) = l.accept().await.unwrap();
            let mut host = String::new();
            #[allow(clippy::result_large_err)]
            let look = |r: &Asked, a: Answer| {
                host = r.headers()["host"].to_str().unwrap().to_owned();
                Ok(a)
            };
            tokio_tungstenite::accept_hdr_async(s, look).await.unwrap();
            host
        });
        let req = format!("ws://nyamote.example:{port}/ws/bridge").into_client_request().unwrap();
        connect_at(req, &["127.0.0.1".parse().unwrap()]).await.unwrap();
        assert_eq!(server.await.unwrap(), format!("nyamote.example:{port}"));
    }

    /// Asks the real lookup: `cargo test -p nyamote-bridge-core real_lookup -- --ignored`.
    #[tokio::test]
    #[ignore]
    async fn real_lookup() {
        assert!(!ask("example.com").await.unwrap().is_empty());
    }
}
