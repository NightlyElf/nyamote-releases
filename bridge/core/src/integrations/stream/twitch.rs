//! Twitch: signing in with a code (no password and no secret here), and its EventSub socket. Read-only.

use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use reqwest::StatusCode;
use serde_json::{json, Value as Json};
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::Message;

use super::{amount, http, keep, lost, text, time, Accounts, End, Hosts, Login, Teller};
use crate::engine::stream::LinkState;
use crate::stream::{chat_kind, Kind, Platform, StreamEvent};

const SCOPES: &str = "user:read:chat bits:read channel:read:subscriptions moderator:read:followers channel:read:redemptions";
/// Twitch wants apps to check their sign-in every hour.
const CHECK: Duration = Duration::from_secs(3600);
const AGAIN: &str = "Sign in to Twitch again.";

pub(super) async fn run(hosts: Hosts, accounts: Arc<Accounts>, tell: Teller) {
    if accounts.get().twitch.is_none() {
        match sign_in(&hosts, &tell).await {
            Ok(login) => accounts.change(|b| b.twitch = Some(login)),
            Err(End::Closed) => return,
            Err(End::SignIn(why)) => return drop(tell.state(LinkState::Failed { why: why.into() })),
            Err(End::Lost(e)) => {
                tracing::debug!("signing in to Twitch: {e}");
                return drop(tell.state(LinkState::Failed { why: "Twitch didn't answer. Try again.".into() }));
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

/// The wearer types a short code on Twitch's own page.
async fn sign_in(h: &Hosts, tell: &Teller) -> Result<Login, End> {
    let c = http();
    let r = c.post(format!("{}/oauth2/device", h.twitch_id)).form(&[("client_id", h.twitch_client.as_str()), ("scopes", SCOPES)]).send().await?;
    if !r.status().is_success() {
        return Err(End::Lost(format!("HTTP {}", r.status())));
    }
    let v: Json = r.json().await?;
    let (device, code, url) = (text(&v, "/device_code"), text(&v, "/user_code"), text(&v, "/verification_uri"));
    // The page is opened in the browser, so it has to be Twitch's.
    if device.is_empty() || code.is_empty() || !url.starts_with("https://www.twitch.tv/") {
        return Err(lost("an answer without a code"));
    }
    tell.state(LinkState::Code { code, url })?;
    let until = Instant::now() + Duration::from_secs(v["expires_in"].as_u64().unwrap_or(1800).min(3600));
    let mut every = Duration::from_secs(v["interval"].as_u64().unwrap_or(5).clamp(1, 30));
    while Instant::now() < until {
        tokio::time::sleep(every).await;
        let form = [("client_id", h.twitch_client.as_str()), ("scopes", SCOPES), ("device_code", device.as_str()), ("grant_type", "urn:ietf:params:oauth:grant-type:device_code")];
        let Ok(r) = c.post(format!("{}/oauth2/token", h.twitch_id)).form(&form).send().await else { continue };
        let ok = r.status().is_success();
        let v: Json = r.json().await.unwrap_or_default();
        if ok {
            return tokens(&v).ok_or_else(|| lost("no token"));
        }
        match text(&v, "/message").as_str() {
            "authorization_pending" => {}
            "slow_down" => every += Duration::from_secs(5),
            _ => return Err(End::SignIn("Twitch said no. Try again.")),
        }
    }
    Err(End::SignIn("The code ran out. Try again."))
}

fn tokens(v: &Json) -> Option<Login> {
    let (access, refresh) = (text(v, "/access_token"), text(v, "/refresh_token"));
    (!access.is_empty() && !refresh.is_empty()).then(|| Login { access: Some(access), refresh: Some(refresh), ..Login::default() })
}

/// A sign-in that works now, with the channel's name. An old one is made new first.
async fn valid(h: &Hosts, accounts: &Accounts) -> Result<Login, End> {
    let c = http();
    for fresh in [false, true] {
        let Some(login) = accounts.get().twitch else { return Err(End::SignIn(AGAIN)) };
        if fresh {
            let form = [("client_id", h.twitch_client.clone()), ("grant_type", "refresh_token".into()), ("refresh_token", login.refresh.clone().unwrap_or_default())];
            let r = c.post(format!("{}/oauth2/token", h.twitch_id)).form(&form).send().await?;
            if matches!(r.status(), StatusCode::BAD_REQUEST | StatusCode::UNAUTHORIZED) {
                accounts.change(|b| b.twitch = None);
                return Err(End::SignIn(AGAIN));
            }
            let new = tokens(&r.error_for_status()?.json().await?).ok_or_else(|| lost("no token"))?;
            // At once: the old one is used up.
            accounts.change(|b| b.twitch = Some(Login { id: login.id, name: login.name, ..new }));
        }
        let access = accounts.get().twitch.and_then(|l| l.access).unwrap_or_default();
        let r = c.get(format!("{}/oauth2/validate", h.twitch_id)).header("Authorization", format!("OAuth {access}")).send().await?;
        if r.status() == StatusCode::UNAUTHORIZED {
            continue;
        }
        let v: Json = r.error_for_status()?.json().await?;
        accounts.change(|b| {
            if let Some(l) = &mut b.twitch {
                (l.id, l.name) = (text(&v, "/user_id"), text(&v, "/login"));
            }
        });
        return accounts.get().twitch.ok_or(End::SignIn(AGAIN));
    }
    Err(End::SignIn(AGAIN))
}

fn wants(id: &str) -> [(&'static str, &'static str, Json); 8] {
    let own = json!({ "broadcaster_user_id": id });
    [
        ("channel.chat.message", "1", json!({ "broadcaster_user_id": id, "user_id": id })),
        ("channel.cheer", "1", own.clone()),
        ("channel.subscribe", "1", own.clone()),
        ("channel.subscription.message", "1", own.clone()),
        ("channel.subscription.gift", "1", own.clone()),
        ("channel.follow", "2", json!({ "broadcaster_user_id": id, "moderator_user_id": id })),
        ("channel.raid", "1", json!({ "to_broadcaster_user_id": id })),
        ("channel.channel_points_custom_reward_redemption.add", "1", own),
    ]
}

async fn session(h: &Hosts, accounts: &Accounts, tell: &Teller) -> Result<(), End> {
    let mut login = valid(h, accounts).await?;
    let open = |url: String| async move {
        match tokio::time::timeout(Duration::from_secs(20), tokio_tungstenite::connect_async(url)).await {
            Ok(Ok((ws, _))) => Ok(ws),
            Ok(Err(e)) => Err(lost(e)),
            Err(_) => Err(lost("timed out")),
        }
    };
    let mut ws = open(h.twitch_ws.clone()).await?;
    let mut quiet = Duration::from_secs(30);
    let mut check = Instant::now() + CHECK;
    // After a move to another address the subscriptions come along.
    let mut moved = false;
    loop {
        let msg = tokio::select! {
            m = tokio::time::timeout(quiet, ws.next()) => match m {
                Err(_) => return Err(lost("silent")),
                Ok(None) | Ok(Some(Ok(Message::Close(_)))) => return Err(lost("closed")),
                Ok(Some(Err(e))) => return Err(lost(e)),
                Ok(Some(Ok(Message::Text(t)))) => t,
                Ok(Some(Ok(_))) => continue,
            },
            _ = tokio::time::sleep_until(check) => {
                login = valid(h, accounts).await?;
                check = Instant::now() + CHECK;
                continue;
            }
        };
        let Ok(v) = serde_json::from_str::<Json>(&msg) else { continue };
        match text(&v, "/metadata/message_type").as_str() {
            "session_welcome" => {
                let s = v["payload"]["session"]["keepalive_timeout_seconds"].as_u64().unwrap_or(10);
                quiet = Duration::from_secs(s.clamp(5, 600) + 10);
                if !std::mem::take(&mut moved) {
                    subscribe(h, &login, &text(&v, "/payload/session/id")).await?;
                }
                tell.state(LinkState::Connected { who: login.name.clone() })?;
            }
            "session_reconnect" => {
                let url = text(&v, "/payload/session/reconnect_url");
                if !same_host(&url, &h.twitch_ws) {
                    return Err(lost("sent elsewhere"));
                }
                ws = open(url).await?;
                moved = true;
            }
            "revocation" if text(&v, "/payload/subscription/status") == "authorization_revoked" => {
                accounts.change(|b| b.twitch = None);
                return Err(End::SignIn(AGAIN));
            }
            "notification" => {
                if let Some(ev) = parse(&v) {
                    tell.event(ev)?;
                }
            }
            _ => {}
        }
    }
}

fn same_host(a: &str, b: &str) -> bool {
    let host = |u: &str| u.split('/').take(3).collect::<Vec<_>>().join("/");
    host(a) == host(b)
}

/// Not every channel has bits, subs or channel points, so a no to one of them is fine. Chat has them all.
async fn subscribe(h: &Hosts, login: &Login, session: &str) -> Result<(), End> {
    let (c, token) = (http(), login.access.clone().unwrap_or_default());
    let all = wants(&login.id).map(|(kind, version, condition)| {
        let body = json!({ "type": kind, "version": version, "condition": condition, "transport": { "method": "websocket", "session_id": session } });
        let r = c.post(format!("{}/helix/eventsub/subscriptions", h.twitch_api)).header("Client-Id", &h.twitch_client).bearer_auth(&token).json(&body);
        async move { (kind, r.send().await.map(|r| r.status())) }
    });
    for (kind, status) in futures_util::future::join_all(all).await {
        let status = status?;
        if !status.is_success() {
            tracing::debug!("Twitch: {kind}: {status}");
            if kind == "channel.chat.message" {
                return Err(End::Lost(format!("chat: {status}")));
            }
        }
    }
    Ok(())
}

fn parse(v: &Json) -> Option<StreamEvent> {
    let e = v.pointer("/payload/event")?;
    let (mut kind, mut n, mut words) = (Kind::Follow, 1, String::new());
    let mut who = text(e, "/user_name");
    let mut sub = false;
    match text(v, "/metadata/subscription_type").as_str() {
        "channel.chat.message" => {
            (words, who) = (text(e, "/message/text"), text(e, "/chatter_user_name"));
            kind = chat_kind(&words)?;
            sub = e["badges"].as_array().is_some_and(|b| b.iter().any(|b| matches!(b["set_id"].as_str(), Some("subscriber" | "founder"))));
        }
        "channel.cheer" => (kind, n) = (Kind::Bits, amount(e.get("bits"))),
        // A gift tells itself, once for all of them.
        "channel.subscribe" if e["is_gift"].as_bool() == Some(true) => return None,
        "channel.subscribe" | "channel.subscription.message" => kind = Kind::Sub,
        "channel.subscription.gift" => (kind, n) = (Kind::Sub, amount(e.get("total"))),
        "channel.follow" => {}
        "channel.raid" => (kind, n, who) = (Kind::Raid, amount(e.get("viewers")), text(e, "/from_broadcaster_user_name")),
        "channel.channel_points_custom_reward_redemption.add" => (kind, words) = (Kind::Reward, text(e, "/reward/title")),
        _ => return None,
    }
    if e["is_anonymous"].as_bool() == Some(true) {
        who.clear();
    }
    Some(StreamEvent {
        id: text(v, "/metadata/message_id"),
        platform: Platform::Twitch,
        relayed: false,
        kind,
        amount: n,
        currency: String::new(),
        text: words,
        who,
        uid: String::new(),
        sub,
        at: time(&text(v, "/metadata/message_timestamp")),
    })
}

#[cfg(test)]
mod tests {
    use super::super::tests_fake::*;
    use super::*;
    use axum::extract::{Form, State};
    use axum::routing::{get, post};
    use std::collections::HashMap;
    use std::sync::Mutex;

    fn note(kind: &str, event: Json) -> Json {
        json!({ "metadata": { "message_id": kind, "message_type": "notification", "message_timestamp": "2026-12-29T10:00:00.123456789Z", "subscription_type": kind }, "payload": { "event": event } })
    }

    #[test]
    fn events_are_read() {
        let p = |k: &str, e: Json| parse(&note(k, e)).map(|e| (e.kind, e.amount, e.text, e.who));
        assert_eq!(p("channel.cheer", json!({ "bits": 250, "user_name": "Ash", "is_anonymous": false })), Some((Kind::Bits, 250, String::new(), "Ash".into())));
        assert_eq!(p("channel.cheer", json!({ "bits": 5, "user_name": null, "is_anonymous": true })), Some((Kind::Bits, 5, String::new(), String::new())));
        assert_eq!(p("channel.subscribe", json!({ "user_name": "Ash", "is_gift": true })), None);
        assert_eq!(p("channel.subscription.gift", json!({ "user_name": "Ash", "total": 5 })), Some((Kind::Sub, 5, String::new(), "Ash".into())));
        assert_eq!(p("channel.raid", json!({ "from_broadcaster_user_name": "Fox", "viewers": 40 })), Some((Kind::Raid, 40, String::new(), "Fox".into())));
        assert_eq!(p("channel.channel_points_custom_reward_redemption.add", json!({ "user_name": "Ash", "reward": { "title": "Ears" } })), Some((Kind::Reward, 1, "Ears".into(), "Ash".into())));
        assert_eq!(p("channel.chat.message", json!({ "chatter_user_name": "Ash", "message": { "text": "hello there" } })), None, "chat stays where it is");
        assert_eq!(p("channel.chat.message", json!({ "chatter_user_name": "Ash", "message": { "text": "!ears" } })), Some((Kind::Command, 1, "!ears".into(), "Ash".into())));
        let sub = |badge: &str| parse(&note("channel.chat.message", json!({ "chatter_user_name": "Ash", "badges": [{ "set_id": badge, "id": "1" }], "message": { "text": "!join 1234" } }))).unwrap().sub;
        assert_eq!(["subscriber", "founder", "moderator"].map(sub), [true, true, false]);
        assert_eq!(parse(&note("channel.follow", json!({ "user_name": "Ash" }))).unwrap().at, Some(1_798_538_400_123));
    }

    #[derive(Default)]
    struct Fake {
        asked: u32,
        subs: Vec<String>,
        refreshed: Vec<String>,
    }

    /// Signs in after one "not yet", and says no to the first access token, as after four hours.
    #[tokio::test]
    async fn signs_in_refreshes_and_listens() {
        let fake = Arc::new(Mutex::new(Fake::default()));
        type F = State<Arc<Mutex<Fake>>>;
        let app = axum::Router::new()
            .route("/oauth2/device", post(|| async { axum::Json(json!({ "device_code": "dev", "user_code": "ABCDEFGH", "verification_uri": "https://www.twitch.tv/activate?device-code=ABCDEFGH", "expires_in": 60, "interval": 1 })) }))
            .route("/oauth2/token", post(|State(f): F, Form(b): Form<HashMap<String, String>>| async move {
                assert!(!b.contains_key("client_secret") && b["client_id"] == "us");
                let mut f = f.lock().unwrap();
                if b["grant_type"] == "refresh_token" {
                    f.refreshed.push(b["refresh_token"].clone());
                    return (StatusCode::OK, axum::Json(json!({ "access_token": "a2", "refresh_token": "r2" })));
                }
                f.asked += 1;
                if f.asked == 1 { (StatusCode::BAD_REQUEST, axum::Json(json!({ "status": 400, "message": "authorization_pending" }))) } else { (StatusCode::OK, axum::Json(json!({ "access_token": "a1", "refresh_token": "r1" }))) }
            }))
            .route("/oauth2/validate", get(|h: axum::http::HeaderMap| async move {
                if h["authorization"] == "OAuth a2" { (StatusCode::OK, axum::Json(json!({ "user_id": "7", "login": "ash" }))) } else { (StatusCode::UNAUTHORIZED, axum::Json(json!({}))) }
            }))
            .route("/helix/eventsub/subscriptions", post(|State(f): F, axum::Json(b): axum::Json<Json>| async move {
                assert_eq!(b["transport"]["session_id"], "s1");
                let kind = text(&b, "/type");
                f.lock().unwrap().subs.push(kind.clone());
                if kind == "channel.cheer" { StatusCode::FORBIDDEN } else { StatusCode::ACCEPTED }
            }))
            .with_state(fake.clone());
        let base = serve(app).await;
        let (ws, _said) = socket(vec![
            json!({ "metadata": { "message_type": "session_welcome" }, "payload": { "session": { "id": "s1", "keepalive_timeout_seconds": 10 } } }).to_string(),
            note("channel.follow", json!({ "user_name": "Fox" })).to_string(),
        ])
        .await;
        let hosts = Hosts { twitch_id: base.clone(), twitch_api: base, twitch_ws: ws, twitch_client: "us".into(), ..Hosts::default() };
        let accounts = Arc::new(Accounts::default());
        let (tell, mut rx) = teller("twitch");
        let task = tokio::spawn(run(hosts, accounts.clone(), tell));
        assert!(matches!(state(&mut rx).await, LinkState::Code { code, .. } if code == "ABCDEFGH"));
        assert_eq!(state(&mut rx).await, LinkState::Connecting);
        assert_eq!(state(&mut rx).await, LinkState::Connected { who: "ash".into() });
        let ev = event(&mut rx).await;
        assert_eq!((ev.kind, ev.who.as_str(), ev.platform), (Kind::Follow, "Fox", Platform::Twitch));
        let l = accounts.get().twitch.unwrap();
        assert_eq!((l.access.as_deref(), l.refresh.as_deref(), l.id.as_str()), (Some("a2"), Some("r2"), "7"));
        let f = fake.lock().unwrap();
        assert_eq!((f.refreshed.as_slice(), f.subs.len()), (["r1".to_owned()].as_slice(), 8));
        task.abort();
    }

    #[tokio::test]
    async fn a_refused_sign_in_is_forgotten() {
        let app = axum::Router::new().route("/oauth2/validate", get(|| async { StatusCode::UNAUTHORIZED })).route("/oauth2/token", post(|| async { StatusCode::BAD_REQUEST }));
        let hosts = Hosts { twitch_id: serve(app).await, twitch_client: "us".into(), ..Hosts::default() };
        let accounts = Arc::new(Accounts::default());
        accounts.change(|b| b.twitch = Some(Login { access: Some("old".into()), refresh: Some("old".into()), ..Login::default() }));
        let (tell, mut rx) = teller("twitch");
        run(hosts, accounts.clone(), tell).await;
        assert_eq!(state(&mut rx).await, LinkState::Connecting);
        assert!(matches!(state(&mut rx).await, LinkState::Failed { .. }));
        assert!(accounts.get().twitch.is_none());
    }
}
