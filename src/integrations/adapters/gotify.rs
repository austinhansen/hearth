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
}

fn authed(c: &Ctx, req: reqwest::RequestBuilder) -> R<reqwest::RequestBuilder> {
    Ok(req.basic_auth(c.secret("username")?, Some(c.secret("password")?)))
}

/// Homarr only checks /health, which answers without credentials; the current user
/// also proves the username and password work.
async fn test(c: Ctx) -> R<()> {
    c.ok(authed(&c, c.get("/current/user"))?).await
}

async fn notifications(c: Ctx) -> R<Vec<Notification>> {
    let messages = async {
        let req = authed(&c, c.get("/message").query(&[("limit", "100")]))?;
        c.json::<Value>(req).await
    };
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

async fn delete(c: Ctx, v: Value) -> R<Value> {
    let id = v["id"]
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| text(&v["id"]));
    let valid = !id.is_empty()
        && id.len() <= 20
        && !id.starts_with('0')
        && id.bytes().all(|b| b.is_ascii_digit());
    if !valid {
        return Err(Error::Other("That isn't a Gotify message ID.".into()));
    }
    c.ok(authed(
        &c,
        c.request(reqwest::Method::DELETE, &format!("/message/{id}")),
    )?)
    .await?;
    Ok(json!({ "ok": true }))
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
    }
}
