//! Streamer.bot on this PC, for the platforms and tip pages it knows: YouTube, Kick, Streamlabs, StreamElements, Ko-fi and more.

use std::time::Duration;

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value as Json};
use sha2::{Digest, Sha256};
use tokio_tungstenite::tungstenite::Message;

use super::{amount, keep, lost, text, End, Teller};
use crate::engine::stream::LinkState;
use crate::stream::{chat_kind, Kind, Platform, StreamEvent};

/// Asked for one by one, so a version that doesn't know one of them still tells the rest.
const WANTS: &[(&str, &[&str])] = &[
    ("Twitch", &["Cheer", "Sub", "ReSub", "GiftSub", "GiftBomb", "Follow", "Raid", "RewardRedemption", "ChatMessage"]),
    ("YouTube", &["SuperChat", "SuperSticker", "NewSponsor", "MembershipGift", "NewSubscriber", "Message"]),
    ("Kick", &["KicksGifted", "Subscription", "Resubscription", "GiftSubscription", "Follow", "RewardRedemption", "ChatMessage"]),
    ("Streamlabs", &["Donation"]),
    ("StreamElements", &["Tip"]),
    ("Kofi", &["Donation"]),
    ("TipeeeStream", &["Donation"]),
    ("Fourthwall", &["Donation"]),
    ("Throne", &["GiftPurchased", "ContributionPurchased"]),
];

pub(super) async fn run(port: u16, password: Option<String>, tell: Teller) {
    let url = format!("ws://127.0.0.1:{port}/");
    keep(tell.clone(), || async {
        match session(&url, password.as_deref(), &tell).await {
            Ok(()) => End::Closed,
            Err(e) => e,
        }
    })
    .await;
}

fn answer(password: &str, salt: &str, challenge: &str) -> String {
    let hash = |s: String| STANDARD.encode(Sha256::digest(s.as_bytes()));
    hash(hash(format!("{password}{salt}")) + challenge)
}

async fn session(url: &str, password: Option<&str>, tell: &Teller) -> Result<(), End> {
    let (mut ws, _) = tokio::time::timeout(Duration::from_secs(10), tokio_tungstenite::connect_async(url)).await.map_err(|_| lost("timed out"))?.map_err(lost)?;
    let mut ask = Vec::new();
    for (source, kinds) in WANTS {
        ask.push(json!({ "request": "Subscribe", "id": format!("nyamote-{source}"), "events": { *source: kinds } }));
    }
    for a in ask {
        ws.send(Message::Text(a.to_string().into())).await.map_err(lost)?;
    }
    tell.state(LinkState::Connected { who: String::new() })?;
    while let Some(msg) = ws.next().await {
        let Message::Text(t) = msg.map_err(lost)? else { continue };
        let Ok(v) = serde_json::from_str::<Json>(&t) else { continue };
        if v["request"] == "Hello" {
            if let (Some(salt), Some(challenge)) = (v.pointer("/authentication/salt").and_then(Json::as_str), v.pointer("/authentication/challenge").and_then(Json::as_str)) {
                let Some(pw) = password else { return Err(End::SignIn("Streamer.bot wants its password.")) };
                let a = json!({ "request": "Authenticate", "id": "nyamote-login", "authentication": answer(pw, salt, challenge) });
                ws.send(Message::Text(a.to_string().into())).await.map_err(lost)?;
            }
        } else if v["id"] == "nyamote-login" {
            if v["status"] != "ok" {
                return Err(End::SignIn("Streamer.bot said no. Check the password."));
            }
            // What was asked before the password may have been refused.
            for (source, kinds) in WANTS {
                let a = json!({ "request": "Subscribe", "id": format!("nyamote-{source}"), "events": { *source: kinds } });
                ws.send(Message::Text(a.to_string().into())).await.map_err(lost)?;
            }
        } else if let Some(ev) = parse(&v) {
            tell.event(ev)?;
        }
    }
    Err(lost("closed"))
}

/// The first of these that is there, on top or one level down. Several tip pages don't say how their event looks.
fn find<'a>(d: &'a Json, keys: &[&str]) -> Option<&'a Json> {
    let here = |o: &'a Json| keys.iter().find_map(|k| o.get(*k).filter(|v| !v.is_null() && !v.is_object() && !v.is_array()));
    here(d).or_else(|| d.as_object()?.values().filter(|v| v.is_object()).find_map(here))
}

fn parse(v: &Json) -> Option<StreamEvent> {
    let d = v.get("data")?;
    let (source, kind) = (text(v, "/event/source"), text(v, "/event/type"));
    let platform = match source.to_ascii_lowercase().as_str() {
        "twitch" => Platform::Twitch,
        "youtube" => Platform::Youtube,
        "kick" => Platform::Kick,
        "streamlabs" | "streamelements" | "kofi" | "tipeeestream" | "fourthwall" | "throne" => Platform::Tips,
        _ => return None,
    };
    let any = |keys: &[&str]| find(d, keys).and_then(Json::as_str).unwrap_or_default().to_owned();
    let who = ["/user/name", "/targetUser/name", "/raider/name"].iter().map(|p| text(d, p)).find(|s| !s.is_empty()).unwrap_or_else(|| any(&["from_name", "fromName", "from", "username", "displayName", "name"]));
    let (mut n, mut words, mut currency) = (1, String::new(), String::new());
    let kind = match kind.as_str() {
        "Cheer" => {
            n = amount(d.get("bits"));
            Kind::Bits
        }
        // Each gift of a bomb comes by itself too.
        "GiftSub" if d["communityGiftId"].as_str().is_some_and(|s| !s.is_empty()) => return None,
        "Sub" | "ReSub" | "GiftSub" | "Subscription" | "Resubscription" | "NewSponsor" => Kind::Sub,
        "GiftBomb" | "GiftSubscription" | "MembershipGift" => {
            n = amount(find(d, &["total", "count", "giftCount", "quantity"]));
            Kind::Sub
        }
        "Follow" | "NewSubscriber" => Kind::Follow,
        "Raid" => {
            n = amount(d.get("viewers"));
            Kind::Raid
        }
        "RewardRedemption" => {
            words = [text(d, "/reward/title"), any(&["title", "rewardTitle"])].into_iter().find(|s| !s.is_empty())?;
            Kind::Reward
        }
        "ChatMessage" | "Message" => {
            words = ["/text", "/message", "/message/message"].iter().map(|p| text(d, p)).find(|s| !s.is_empty())?;
            chat_kind(&words)?
        }
        "SuperChat" | "SuperSticker" | "KicksGifted" | "Donation" | "Tip" | "GiftPurchased" | "ContributionPurchased" => {
            n = amount(find(d, &["decimalAmount", "amount", "tipAmount", "donationAmount", "total", "price", "kicks"]));
            currency = if platform == Platform::Kick { "KICKS".into() } else { any(&["currencyCode", "currency", "currency_code"]) };
            Kind::Tip
        }
        _ => return None,
    };
    // On top only: one level down, an "id" may be the person's, and then their next event would look like a repeat.
    let plain = |v: &Json| match v {
        Json::String(s) => Some(s.clone()).filter(|s| !s.is_empty()),
        Json::Number(n) => Some(n.to_string()),
        _ => None,
    };
    let own = |k: &&str| d.get(*k).and_then(plain);
    let id = ["messageId", "eventId", "redemptionId", "id", "donation_id", "transactionId", "kofi_transaction_id"].iter().find_map(own).unwrap_or_default();
    Some(StreamEvent { id, platform, relayed: true, kind, amount: n, currency, text: words, who, uid: d.pointer("/user/id").and_then(plain).unwrap_or_default(), sub: false, at: None })
}

#[cfg(test)]
mod tests {
    use super::super::tests_fake::*;
    use super::*;

    fn ev(source: &str, kind: &str, data: Json) -> Option<StreamEvent> {
        parse(&json!({ "timeStamp": "2026-12-29T10:00:00Z", "event": { "source": source, "type": kind }, "data": data }))
    }

    #[test]
    fn events_are_read() {
        let e = ev("YouTube", "SuperChat", json!({ "user": { "id": "1", "name": "Ash" }, "amount": "€5.00", "decimalAmount": 5.0, "microAmount": 5_000_000, "currencyCode": "EUR", "eventId": "x", "message": "hi" })).unwrap();
        assert_eq!((e.kind, e.amount, e.currency.as_str(), e.who.as_str(), e.id.as_str(), e.platform), (Kind::Tip, 5, "EUR", "Ash", "x", Platform::Youtube));
        let e = ev("StreamElements", "Tip", json!({ "donation": { "username": "Fox", "amount": 12.5, "currency": "USD" } })).unwrap();
        assert_eq!((e.kind, e.amount, e.currency.as_str(), e.who.as_str(), e.platform), (Kind::Tip, 12, "USD", "Fox", Platform::Tips));
        assert!(ev("Twitch", "GiftSub", json!({ "user": { "name": "Ash" }, "communityGiftId": "b1" })).is_none());
        assert_eq!(ev("Twitch", "GiftBomb", json!({ "user": { "name": "Ash" }, "total": 20, "id": "b1" })).unwrap().amount, 20);
        assert_eq!(ev("Twitch", "Follow", json!({ "targetUser": { "name": "Fox" } })).unwrap().who, "Fox");
        assert_eq!(ev("Kick", "RewardRedemption", json!({ "user": { "name": "Fox" }, "reward": { "title": "Ears" } })).unwrap().text, "Ears");
        assert!(ev("YouTube", "Message", json!({ "user": { "id": "1" }, "message": "hello" })).is_none());
        assert_eq!(ev("YouTube", "Message", json!({ "user": { "id": "1" }, "message": "!2" })).unwrap().kind, Kind::Chat);
        // The person's number is not the event's.
        let e = ev("YouTube", "SuperChat", json!({ "user": { "id": "UC1", "name": "Ash" }, "decimalAmount": 5.0 })).unwrap();
        assert_eq!((e.id.as_str(), e.uid.as_str()), ("", "UC1"));
        assert_eq!(ev("Streamlabs", "Donation", json!({ "id": 42, "name": "Ash", "amount": 5 })).unwrap().id, "42");
        assert!(ev("Obs", "SceneChanged", json!({})).is_none() && parse(&json!({ "status": "ok" })).is_none());
    }

    #[tokio::test]
    async fn signs_in_and_listens() {
        // From their page: base64(sha256(base64(sha256(password + salt)) + challenge)).
        let (url, mut said) = socket(vec![
            json!({ "request": "Hello", "authentication": { "salt": "s", "challenge": "c" } }).to_string(),
            json!({ "event": { "source": "Kofi", "type": "Donation" }, "data": { "from_name": "Ash", "amount": "3.00", "currency": "USD" } }).to_string(),
        ])
        .await;
        let port = url.rsplit(':').next().unwrap().trim_end_matches('/').parse().unwrap();
        let (tell, mut rx) = teller("bot");
        let task = tokio::spawn(run(port, Some("pw".into()), tell));
        assert_eq!(state(&mut rx).await, LinkState::Connecting);
        assert_eq!(state(&mut rx).await, LinkState::Connected { who: String::new() });
        assert_eq!(event(&mut rx).await.amount, 3);
        let mut login = None;
        while login.is_none() {
            let m = tokio::time::timeout(Duration::from_secs(5), said.recv()).await.unwrap().unwrap();
            assert!(!m.contains("pw\""), "the password itself is never sent");
            login = serde_json::from_str::<Json>(&m).ok().filter(|m| m["request"] == "Authenticate");
        }
        assert_eq!(login.unwrap()["authentication"], answer("pw", "s", "c"));
        task.abort();
    }
}
