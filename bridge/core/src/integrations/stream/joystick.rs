//! Joystick.tv: signing in through the browser (PKCE, no secret here), and its gateway socket. Read-only.

use std::sync::Arc;
use std::time::Duration;

use axum::extract::{Query, State};
use axum::response::Html;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use futures_util::{SinkExt, StreamExt};
use reqwest::StatusCode;
use serde::Deserialize;
use serde_json::{json, Value as Json};
use sha2::{Digest, Sha256};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{Error as WsError, Message};

use super::{amount, http, keep, lost, random_text, text, time, Accounts, End, Hosts, Login, Teller};
use crate::engine::stream::LinkState;
use crate::stream::{chat_kind, Kind, Platform, StreamEvent};

const SCOPES: &str = "stream:read%20chat:read%20identity:read";
/// Its server says hello every few seconds.
const SILENT: Duration = Duration::from_secs(60);
const AGAIN: &str = "Sign in to Joystick.tv again.";

pub(super) async fn run(hosts: Hosts, accounts: Arc<Accounts>, tell: Teller) {
    if accounts.get().joystick.is_none() {
        match sign_in(&hosts, &tell).await {
            Ok(login) => accounts.change(|b| b.joystick = Some(login)),
            Err(End::Closed) => return,
            Err(End::SignIn(why)) => return drop(tell.state(LinkState::Failed { why: why.into() })),
            Err(End::Lost(e)) => {
                tracing::debug!("signing in to Joystick.tv: {e}");
                return drop(tell.state(LinkState::Failed { why: "Joystick.tv didn't answer. Try again.".into() }));
            }
        }
    }
    keep(tell.clone(), || async {
        match session(&hosts, &accounts, &tell).await {
            Ok(()) => End::Closed,
            Err(e) => e,
        }
    })
    .await;
}

#[derive(Deserialize)]
struct Back {
    #[serde(default)]
    code: String,
    #[serde(default)]
    state: String,
}

/// The wearer allows it on Joystick.tv's own page, which then comes back to a small page on this PC.
async fn sign_in(h: &Hosts, tell: &Teller) -> Result<Login, End> {
    let (verifier, state) = (random_text(), random_text());
    let l = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.map_err(lost)?;
    let redirect = format!("http://127.0.0.1:{}/callback", l.local_addr().map_err(lost)?.port());
    let (tx, mut rx) = mpsc::unbounded_channel::<Back>();
    // Only an answer with our own number counts; anything else gets the same page and changes nothing.
    let app = axum::Router::new().route("/callback", axum::routing::get(|State((tx, own)): State<(mpsc::UnboundedSender<Back>, String)>, Query(b): Query<Back>| async move {
        let mine = b.state == own;
        let ok = mine && !b.code.is_empty();
        if mine {
            let _ = tx.send(b);
        }
        Html(if ok { "<!doctype html><title>Nyamote</title><p>Done. You can close this page." } else { "<!doctype html><title>Nyamote</title><p>That didn't work. Go back to Nyamote and try again." })
    })).with_state((tx, state.clone()));
    let page = tokio::spawn(async move { axum::serve(l, app).await });
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let url = format!(
        "{}/api/oauth/authorize?response_type=code&client_id={}&scope={SCOPES}&redirect_uri={}&state={state}&code_challenge={challenge}&code_challenge_method=S256",
        h.joystick_site,
        h.joystick_client,
        redirect.replace(':', "%3A").replace('/', "%2F"),
    );
    tell.state(LinkState::Browser { url })?;
    let back = tokio::time::timeout(Duration::from_secs(600), rx.recv()).await;
    // Let the page reach the browser first.
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(2)).await;
        page.abort();
    });
    let code = back.map_err(|_| End::SignIn("Nobody answered. Try again."))?.map(|b| b.code).filter(|c| !c.is_empty()).ok_or(End::SignIn("Joystick.tv said no. Try again."))?;
    let form = [("grant_type", "authorization_code"), ("code", &code), ("redirect_uri", &redirect), ("client_id", &h.joystick_client), ("code_verifier", &verifier)];
    let r = http().post(format!("{}/api/oauth/token", h.joystick_api)).header("Accept", "application/json").form(&form).send().await?;
    tokens(&r.error_for_status()?.json().await?).ok_or_else(|| lost("no token"))
}

fn tokens(v: &Json) -> Option<Login> {
    let (access, refresh) = (text(v, "/access_token"), text(v, "/refresh_token"));
    (!access.is_empty() && !refresh.is_empty()).then(|| Login { access: Some(access), refresh: Some(refresh), ..Login::default() })
}

async fn valid(h: &Hosts, accounts: &Accounts) -> Result<Login, End> {
    let c = http();
    for fresh in [false, true] {
        let Some(login) = accounts.get().joystick else { return Err(End::SignIn(AGAIN)) };
        if fresh {
            let form = [("grant_type", "refresh_token".to_owned()), ("refresh_token", login.refresh.clone().unwrap_or_default()), ("client_id", h.joystick_client.clone())];
            let r = c.post(format!("{}/api/oauth/token", h.joystick_api)).header("Accept", "application/json").form(&form).send().await?;
            if matches!(r.status(), StatusCode::BAD_REQUEST | StatusCode::UNAUTHORIZED) {
                accounts.change(|b| b.joystick = None);
                return Err(End::SignIn(AGAIN));
            }
            let new = tokens(&r.error_for_status()?.json().await?).ok_or_else(|| lost("no token"))?;
            // At once: using the old one again would end the sign-in.
            accounts.change(|b| b.joystick = Some(Login { id: login.id, name: login.name, ..new }));
        }
        let access = accounts.get().joystick.and_then(|l| l.access).unwrap_or_default();
        let r = c.get(format!("{}/api/v1/me/identity", h.joystick_api)).bearer_auth(access).send().await?;
        if r.status() == StatusCode::UNAUTHORIZED {
            continue;
        }
        let v: Json = r.error_for_status()?.json().await?;
        let (id, name) = (text(&v, "/channel_id"), text(&v, "/username"));
        if id.is_empty() {
            return Err(lost("no channel"));
        }
        accounts.change(|b| {
            if let Some(l) = &mut b.joystick {
                (l.id, l.name) = (id, name);
            }
        });
        return accounts.get().joystick.ok_or(End::SignIn(AGAIN));
    }
    Err(End::SignIn(AGAIN))
}

async fn session(h: &Hosts, accounts: &Accounts, tell: &Teller) -> Result<(), End> {
    let login = valid(h, accounts).await?;
    // The token is in the address, so the address never goes into an error.
    let hide = |e: WsError| lost(match e { WsError::Http(r) => format!("HTTP {}", r.status()), WsError::Io(e) => e.to_string(), _ => "socket".into() });
    let mut req = format!("{}?token={}", h.joystick_ws, login.access.clone().unwrap_or_default()).into_client_request().map_err(hide)?;
    req.headers_mut().insert("Sec-WebSocket-Protocol", "actioncable-v1-json".parse().map_err(lost)?);
    let (mut ws, _) = tokio::time::timeout(Duration::from_secs(20), tokio_tungstenite::connect_async(req)).await.map_err(|_| lost("timed out"))?.map_err(hide)?;
    let gateway = json!({ "channel": "GatewayChannel", "event_version": "v2" }).to_string();
    ws.send(Message::Text(json!({ "command": "subscribe", "identifier": gateway }).to_string().into())).await.map_err(hide)?;
    loop {
        let msg = match tokio::time::timeout(SILENT, ws.next()).await {
            Err(_) => return Err(lost("silent")),
            Ok(None) | Ok(Some(Ok(Message::Close(_)))) => return Err(lost("closed")),
            Ok(Some(Err(e))) => return Err(hide(e)),
            Ok(Some(Ok(Message::Text(t)))) => t,
            Ok(Some(Ok(_))) => continue,
        };
        let Ok(v) = serde_json::from_str::<Json>(&msg) else { continue };
        match v["type"].as_str() {
            Some("confirm_subscription") => tell.state(LinkState::Connected { who: login.name.clone() })?,
            Some("reject_subscription") => return Err(End::SignIn(AGAIN)),
            _ => {
                if let Some(ev) = v.get("message").and_then(|m| parse(m, &login.id)) {
                    tell.event(ev)?;
                }
            }
        }
    }
}

/// `own`: the wearer's channel. The socket could carry others.
fn parse(m: &Json, own: &str) -> Option<StreamEvent> {
    if own.is_empty() || m["channel_id"].as_str() != Some(own) {
        return None;
    }
    let d = &m["data"];
    let (mut n, mut words, mut who, mut sub) = (1, String::new(), text(d, "/who"), false);
    let kind = match m["type"].as_str()? {
        "tipped" => {
            n = amount(d.get("how_much"));
            Kind::Tokens
        }
        "followed" => Kind::Follow,
        "subscribed" | "resubscribed" => Kind::Sub,
        "gifted_subscriptions" => {
            n = amount(d.get("how_much"));
            Kind::Sub
        }
        "new_message" => {
            (words, who) = (text(d, "/text"), text(d, "/author/username"));
            sub = d.pointer("/author/badges/subscriber").and_then(Json::as_bool) == Some(true);
            chat_kind(&words)?
        }
        _ => return None,
    };
    Some(StreamEvent { id: text(m, "/id"), platform: Platform::Joystick, relayed: false, kind, amount: n, currency: String::new(), text: words, who, uid: String::new(), sub, at: time(&text(m, "/occurred_at")) })
}

#[cfg(test)]
mod tests {
    use super::super::tests_fake::*;
    use super::*;
    use axum::extract::Form;
    use axum::routing::{get, post};
    use std::collections::HashMap;

    fn tip(channel: &str) -> Json {
        json!({ "v": 2, "type": "tipped", "id": "e1", "channel_id": channel, "occurred_at": "2026-12-29T10:00:00Z", "text": "Fox tipped 50 tokens", "data": { "who": "Fox", "how_much": 50, "tip_menu_item": "Hydrate" } })
    }

    #[test]
    fn events_are_read_from_the_own_channel_only() {
        let e = parse(&tip("mine"), "mine").unwrap();
        assert_eq!((e.kind, e.amount, e.who.as_str(), e.id.as_str()), (Kind::Tokens, 50, "Fox", "e1"));
        assert!(parse(&tip("other"), "mine").is_none() && parse(&tip(""), "").is_none());
        let say = |t: &str| parse(&json!({ "type": "new_message", "channel_id": "m", "data": { "author": { "username": "Fox" }, "text": t } }), "m").map(|e| (e.kind, e.who));
        assert_eq!((say("hi all"), say("!ears"), say("2")), (None, Some((Kind::Command, "Fox".into())), Some((Kind::Chat, "Fox".into()))));
        let sub = |badges: Json| parse(&json!({ "type": "new_message", "channel_id": "m", "data": { "author": { "username": "Fox", "badges": badges }, "text": "!join 1234" } }), "m").unwrap().sub;
        assert_eq!([sub(json!({ "subscriber": true })), sub(json!({ "subscriber": false, "mod": true })), sub(json!(null))], [true, false, false]);
    }

    #[tokio::test]
    async fn signs_in_through_the_browser_and_listens() {
        let app = axum::Router::new()
            .route("/api/oauth/token", post(|Form(b): Form<HashMap<String, String>>| async move {
                assert!(b["grant_type"] == "authorization_code" && b["code"] == "good" && b["code_verifier"].len() == 43 && !b.contains_key("client_secret"));
                axum::Json(json!({ "access_token": "a1", "refresh_token": "r1", "expires_in": 14400 }))
            }))
            .route("/api/v1/me/identity", get(|| async { axum::Json(json!({ "channel_id": "mine", "username": "ash" })) }));
        let base = serve(app).await;
        let (ws, mut said) = socket(vec![
            json!({ "type": "welcome" }).to_string(),
            json!({ "type": "confirm_subscription", "identifier": "x" }).to_string(),
            json!({ "identifier": "x", "message": tip("other") }).to_string(),
            json!({ "identifier": "x", "message": tip("mine") }).to_string(),
        ])
        .await;
        let hosts = Hosts { joystick_api: base, joystick_ws: ws, joystick_client: "us".into(), ..Hosts::default() };
        let accounts = Arc::new(Accounts::default());
        let (tell, mut rx) = teller("joystick");
        let task = tokio::spawn(run(hosts, accounts.clone(), tell));
        let LinkState::Browser { url } = state(&mut rx).await else { panic!() };
        assert!(url.starts_with("https://joystick.tv/api/oauth/authorize?") && url.contains("code_challenge_method=S256"));
        let part = |k: &str| url.split(['?', '&']).find_map(|p| p.strip_prefix(&format!("{k}="))).unwrap().to_owned();
        let back = part("redirect_uri").replace("%3A", ":").replace("%2F", "/");
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        // Someone else's answer changes nothing.
        let r = http.get(format!("{back}?code=bad&state=guess")).send().await.unwrap().text().await.unwrap();
        assert!(r.contains("didn't work"));
        http.get(format!("{back}?code=good&state={}", part("state"))).send().await.unwrap();
        assert_eq!(state(&mut rx).await, LinkState::Connecting);
        assert_eq!(state(&mut rx).await, LinkState::Connected { who: "ash".into() });
        assert_eq!(event(&mut rx).await.amount, 50);
        assert!(said.recv().await.unwrap().contains("GatewayChannel"));
        assert_eq!(accounts.get().joystick.unwrap().id, "mine");
        task.abort();
    }
}
