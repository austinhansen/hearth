//! Gotify: recent messages, with their application, and deleting a message.
//! Ported from Homarr's gotify/gotify-integration.ts.

use std::collections::HashMap;

use serde_json::{Value, json};

use super::util::{date, num, text};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("gotify", |c| Box::pin(test(c)));
    r.notifications
        .insert("gotify", |c| Box::pin(notifications(c)));
    r.stats.insert("gotify", |c| Box::pin(stats(c)));
    // Used by the notifications widget's delete button: { "id": "<message id>" }.
    r.extra.insert(("gotify", "deleteNotification"), |c, v| {
        Box::pin(delete(c, v))
    });
    // Used by the notifications widget's bulk deletion: the IDs of the listed messages
    // (`{ ids }`), and deleting several at once (`{ ids }` → `{ results }`, one outcome per ID:
    // "deleted", "refused" or "unconfirmed").
    r.extra.insert(("gotify", "notificationIds"), |c, _| {
        Box::pin(notification_ids(c))
    });
    r.extra.insert(("gotify", "deleteNotifications"), |c, v| {
        Box::pin(delete_many(c, v))
    });
}

fn authed(c: &Ctx, req: reqwest::RequestBuilder) -> R<reqwest::RequestBuilder> {
    Ok(req.basic_auth(c.secret("username")?, Some(c.secret("password")?)))
}

/// Homarr only checks /health, which answers without credentials; the current user
/// also proves the username and password work.
async fn test(c: Ctx) -> R<()> {
    c.ok(authed(&c, c.get("/current/user"))?).await
}

/// The latest hundred messages, as Gotify sends them.
async fn messages(c: &Ctx) -> R<Value> {
    let req = authed(c, c.get("/message").query(&[("limit", "100")]))?;
    c.json::<Value>(req).await
}

async fn notifications(c: Ctx) -> R<Vec<Notification>> {
    let messages = messages(&c);
    // Application names are a nicety; a failure there doesn't fail the list.
    let apps = async {
        let req = authed(&c, c.get("/application"))?;
        c.json::<Value>(req).await
    };
    let (messages, apps) = tokio::join!(messages, apps);
    map_messages(&c, &messages?, &apps.unwrap_or(Value::Null))
}

fn map_messages(c: &Ctx, messages: &Value, apps: &Value) -> R<Vec<Notification>> {
    let names: HashMap<i64, String> = apps
        .as_array()
        .into_iter()
        .flatten()
        .map(|a| (num(&a["id"]) as i64, text(&a["name"])))
        .collect();
    let list = messages["messages"]
        .as_array()
        .ok_or_else(|| Error::Parse("expected a list of messages".into()))?;
    Ok(list
        .iter()
        .map(|m| {
            let app = num(&m["appid"]) as i64;
            // Homarr keeps the application as a separate "source"; Hearth's notification
            // has no such field, so a message without a title takes the application's name.
            let title = match text(&m["title"]) {
                t if t.is_empty() => names.get(&app).cloned().unwrap_or_default(),
                t => t,
            };
            Notification {
                id: text(&m["id"]),
                revision: None,
                time: date(&m["date"]),
                title,
                body: text(&m["message"]),
                href: Some(format!(
                    "{}/#/messages/{app}",
                    c.external_url("").trim_end_matches('/')
                )),
            }
        })
        .collect())
}

/// A Gotify message ID: a positive whole number of at most 20 digits.
fn is_message_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 20
        && !id.starts_with('0')
        && id.bytes().all(|b| b.is_ascii_digit())
}

async fn delete(c: Ctx, v: Value) -> R<Value> {
    let id = v["id"]
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| text(&v["id"]));
    if !is_message_id(&id) {
        return Err(Error::Other("That isn't a Gotify message ID.".into()));
    }
    delete_one(&c, &id).await?;
    Ok(json!({ "ok": true }))
}

async fn delete_one(c: &Ctx, id: &str) -> R<()> {
    c.ok(authed(
        c,
        c.request(reqwest::Method::DELETE, &format!("/message/{id}")),
    )?)
    .await
}

/// The IDs of the messages Gotify lists now (the bulk deletion deletes only those).
async fn notification_ids(c: Ctx) -> R<Value> {
    Ok(json!({ "ids": message_ids(&messages(&c).await?)? }))
}

fn message_ids(messages: &Value) -> R<Vec<String>> {
    let list = messages["messages"]
        .as_array()
        .ok_or_else(|| Error::Parse("expected a list of messages".into()))?;
    Ok(list.iter().map(|m| text(&m["id"])).collect())
}

/// Delete several messages at once. Every ID is checked before any is deleted.
async fn delete_many(c: Ctx, v: Value) -> R<Value> {
    let ids: Vec<String> = v["ids"]
        .as_array()
        .into_iter()
        .flatten()
        .map(text)
        .collect();
    if ids.is_empty() || !ids.iter().all(|id| is_message_id(id)) {
        return Err(Error::Other("That isn't a Gotify message ID.".into()));
    }
    let results = futures::future::join_all(ids.iter().map(|id| delete_one(&c, id))).await;
    Ok(json!({ "results": results.iter().map(deletion_outcome).collect::<Vec<_>>() }))
}

/// Did Gotify delete the message, refuse to (a 4xx answer other than 408, so it surely
/// didn't), or is it unknown (a timeout, a lost connection, a server error)? Homarr's
/// isConfirmedRefusal.
fn deletion_outcome(r: &R<()>) -> &'static str {
    match r {
        Ok(()) => "deleted",
        Err(Error::Unauthorized | Error::NotFound) => "refused",
        Err(Error::Status(s)) if (400..500).contains(s) && *s != 408 => "refused",
        Err(_) => "unconfirmed",
    }
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    Ok(vec![stat(
        "Retrieved notifications",
        notifications(c).await?.len(),
    )])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn ctx() -> Ctx {
        Arc::new(Context {
            integ: Integration {
                id: "g".into(),
                name: "Gotify".into(),
                kind: "gotify".into(),
                url: "http://gotify.lan:8080".into(),
                external_url: "https://push.example.com/".into(),
                secrets: HashMap::new(),
            },
            client: reqwest::Client::new(),
        })
    }

    #[test]
    fn maps_messages() {
        let messages = json!({ "messages": [
            { "id": 25, "appid": 5, "date": "2026-11-20T10:15:00.123+01:00", "title": "Backup", "message": "**Done**", "priority": 2,
              "extras": { "client::display": { "contentType": "text/markdown" } } },
            { "id": 24, "appid": 7, "date": "2026-11-19T08:00:00Z", "title": "", "message": "Ping" }
        ], "paging": { "size": 2, "limit": 100 } });
        let apps = json!([{ "id": 5, "name": "Backups", "image": "image/abc.png" }, { "id": 7, "name": "Uptime" }]);
        let n = map_messages(&ctx(), &messages, &apps).unwrap();
        assert_eq!(n.len(), 2);
        assert_eq!(n[0].id, "25");
        assert_eq!(n[0].title, "Backup");
        assert_eq!(
            n[0].href.as_deref(),
            Some("https://push.example.com/#/messages/5")
        );
        assert_eq!(n[0].time.unwrap().timestamp_millis(), 1_795_166_100_123);
        assert_eq!(n[1].title, "Uptime");
        assert!(n[0].revision.is_none());
    }

    #[test]
    fn lists_message_ids() {
        let messages = json!({ "messages": [
            { "id": 25, "appid": 5, "date": "2026-11-20T10:15:00Z", "title": "Backup", "message": "Done" },
            { "id": 24, "appid": 7, "date": "2026-11-19T08:00:00Z", "title": "", "message": "Ping" }
        ], "paging": { "size": 2, "limit": 100 } });
        assert_eq!(message_ids(&messages).unwrap(), ["25", "24"]);
        assert!(message_ids(&json!({ "error": "Unauthorized" })).is_err());
    }

    #[test]
    fn checks_message_ids() {
        assert!(is_message_id("1"));
        assert!(is_message_id("12345678901234567890"));
        assert!(!is_message_id(""));
        assert!(!is_message_id("0"));
        assert!(!is_message_id("012"));
        assert!(!is_message_id("123456789012345678901"));
        assert!(!is_message_id("12a"));
        assert!(!is_message_id("../application"));
    }

    #[test]
    fn classifies_deletions() {
        assert_eq!(deletion_outcome(&Ok(())), "deleted");
        // A 4xx answer means Gotify surely didn't delete it.
        assert_eq!(deletion_outcome(&Err(Error::NotFound)), "refused");
        assert_eq!(deletion_outcome(&Err(Error::Unauthorized)), "refused");
        assert_eq!(deletion_outcome(&Err(Error::Status(400))), "refused");
        // A request timeout, a server error or a lost connection may still have deleted it.
        assert_eq!(deletion_outcome(&Err(Error::Status(408))), "unconfirmed");
        assert_eq!(deletion_outcome(&Err(Error::Status(502))), "unconfirmed");
        assert_eq!(deletion_outcome(&Err(Error::Timeout)), "unconfirmed");
        assert_eq!(deletion_outcome(&Err(Error::Connect)), "unconfirmed");
    }
}
