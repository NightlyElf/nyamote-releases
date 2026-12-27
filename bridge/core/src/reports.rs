//! Bug reports: file one from the bridge and follow its status and the team's replies. Every call is
//! made when the wearer acts (opens the page, files, replies), never on a timer.

use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use serde::Deserialize;
use serde_json::{json, Value};

/// What a report says about this PC, sent with it.
pub fn system() -> String {
    format!("{} {}", std::env::consts::OS, std::env::consts::ARCH)
}

/// The account's reports, newest activity first.
pub async fn list(server: &str, token: &str) -> Result<Value> {
    call(server, token, reqwest::Method::GET, "/api/bridge/reports", None).await
}

/// One report with its messages. Opening it marks the team's replies as read.
pub async fn get(server: &str, token: &str, id: i64) -> Result<Value> {
    call(server, token, reqwest::Method::GET, &format!("/api/bridge/reports/{id}"), None).await
}

/// File a report; returns `{ "id": … }`.
pub async fn file(server: &str, token: &str, title: &str, body: &str, app_version: &str) -> Result<Value> {
    let b = json!({ "title": title, "body": body, "app_version": app_version, "os": system() });
    call(server, token, reqwest::Method::POST, "/api/bridge/reports", Some(b)).await
}

/// Add a message to a report; returns the report.
pub async fn reply(server: &str, token: &str, id: i64, body: &str) -> Result<Value> {
    let b = json!({ "body": body });
    call(server, token, reqwest::Method::POST, &format!("/api/bridge/reports/{id}/messages"), Some(b)).await
}

/// Parameters the server saved as never stopping for this account. The wearer can only read them.
pub async fn blocked(server: &str, token: &str) -> Result<Value> {
    call(server, token, reqwest::Method::GET, "/api/bridge/params/blocked", None).await
}

/// Ask staff to look again at one of them; returns the list.
pub async fn ask_review(server: &str, token: &str, name: &str) -> Result<Value> {
    call(server, token, reqwest::Method::POST, "/api/bridge/params/blocked/review", Some(json!({ "name": name }))).await
}

/// The avatars stored on the website, newest first: `[{ "id": "avtr_…", "name": … }]`.
pub async fn avatars(server: &str, token: &str) -> Result<Value> {
    call(server, token, reqwest::Method::GET, "/api/bridge/avatars", None).await
}

/// Record: the wearer's panels and groups for an avatar (its VRChat id).
pub async fn record_targets(server: &str, token: &str, avatar: &str) -> Result<Value> {
    let enc: String = avatar
        .bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect();
    call(server, token, reqwest::Method::GET, &format!("/api/bridge/record?avatar={enc}"), None).await
}

/// Record: add the chosen controls to a panel. The server checks everything.
pub async fn record_add(server: &str, token: &str, body: Value) -> Result<Value> {
    call(server, token, reqwest::Method::POST, "/api/bridge/record", Some(body)).await
}

/// One call to the server with this PC's token.
pub async fn call(server: &str, token: &str, method: reqwest::Method, path: &str, body: Option<Value>) -> Result<Value> {
    let client = reqwest::Client::builder().timeout(Duration::from_secs(15)).build()?;
    let mut req = client.request(method, format!("{}{path}", server.trim_end_matches('/'))).bearer_auth(token);
    if let Some(b) = body {
        req = req.json(&b);
    }
    let res = req.send().await.map_err(|e| anyhow!("Could not reach the server: {}", root_cause(&e)))?;
    let status = res.status();
    if status.is_success() {
        return res.json::<Value>().await.map_err(|_| anyhow!("The server sent something unexpected."));
    }
    if status == reqwest::StatusCode::UNAUTHORIZED {
        bail!("The server no longer knows this PC. Pair it again.");
    }
    #[derive(Deserialize)]
    struct Error {
        error: String,
    }
    match res.json::<Error>().await {
        Ok(e) => bail!("{}", e.error),
        Err(_) => bail!("The server said {status}."),
    }
}

fn root_cause(e: &(dyn std::error::Error + 'static)) -> String {
    let mut cur = e;
    while let Some(next) = cur.source() {
        cur = next;
    }
    cur.to_string()
}
