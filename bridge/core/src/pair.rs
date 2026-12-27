//! Pairing: trade the six-character code from the dashboard for a long-lived device token.

use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use serde::Deserialize;

/// Clean up what the wearer typed: add `https://` when no scheme is given, drop trailing slashes.
pub fn normalize_url(input: &str) -> Result<String> {
    let s = input.trim().trim_end_matches('/');
    if s.is_empty() {
        bail!("Enter the server address.");
    }
    let s = if s.contains("://") { s.to_owned() } else { format!("https://{s}") };
    let (scheme, rest) = s.split_once("://").unwrap_or_default();
    if !matches!(scheme, "http" | "https") || rest.is_empty() || rest.contains(char::is_whitespace) {
        bail!("The server address should look like https://nyamote.example");
    }
    Ok(s)
}

/// The bridge WebSocket URL for a server.
pub fn ws_url(server: &str) -> String {
    let base = server.trim_end_matches('/');
    let base = match base.split_once("://") {
        Some(("https", rest)) => format!("wss://{rest}"),
        Some((_, rest)) => format!("ws://{rest}"),
        None => format!("wss://{base}"),
    };
    format!("{base}/ws/bridge")
}

/// The normalised form of a pairing code; `None` when it cannot be one.
pub fn clean_code(code: &str) -> Option<String> {
    let c: String = code.chars().filter(|c| !c.is_whitespace() && *c != '-').collect::<String>().to_ascii_uppercase();
    (c.len() == 6 && c.chars().all(|c| c.is_ascii_alphanumeric())).then_some(c)
}

#[derive(Debug, Clone, Deserialize)]
pub struct Paired {
    pub token: String,
    /// The account's display name.
    pub user: String,
}

/// `POST /api/bridge/pair`.
pub async fn pair(server: &str, code: &str, device_name: &str) -> Result<Paired> {
    let code = clean_code(code).ok_or_else(|| anyhow!("The code has six letters and numbers."))?;
    let client = reqwest::Client::builder().timeout(Duration::from_secs(15)).build()?;
    let res = client
        .post(format!("{}/api/bridge/pair", server.trim_end_matches('/')))
        .json(&serde_json::json!({ "code": code, "name": device_name }))
        .send()
        .await
        .map_err(|e| anyhow!("Could not reach the server: {}", root_cause(&e)))?;
    let status = res.status();
    if status.is_success() {
        return res.json::<Paired>().await.map_err(|_| anyhow!("That address does not look like a Nyamote server."));
    }
    #[derive(Deserialize)]
    struct Error {
        error: String,
        /// The same for people, where `error` is only a code.
        message: Option<String>,
    }
    match res.json::<Error>().await {
        Ok(e) => bail!("{}", e.message.unwrap_or(e.error)),
        Err(_) => bail!("The server said {status}. Is the address right?"),
    }
}

fn root_cause(e: &(dyn std::error::Error + 'static)) -> String {
    let mut cur = e;
    while let Some(next) = cur.source() {
        cur = next;
    }
    cur.to_string()
}

/// A default device name: the computer's name.
pub fn device_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Bridge".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls() {
        assert_eq!(normalize_url(" nyamote.example/ ").unwrap(), "https://nyamote.example");
        assert_eq!(normalize_url("http://127.0.0.1:2391").unwrap(), "http://127.0.0.1:2391");
        assert!(normalize_url("ftp://x").is_err());
        assert!(normalize_url("").is_err());
        assert_eq!(ws_url("https://nyamote.example/"), "wss://nyamote.example/ws/bridge");
        assert_eq!(ws_url("http://127.0.0.1:2391"), "ws://127.0.0.1:2391/ws/bridge");
    }

    #[test]
    fn codes() {
        assert_eq!(clean_code(" ab3-d9k ").as_deref(), Some("AB3D9K"));
        assert_eq!(clean_code("abc"), None);
        assert_eq!(clean_code("abc!@#"), None);
    }
}
