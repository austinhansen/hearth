//! ntfy: the messages cached for one topic.
//! Ported from Homarr's ntfy/ntfy-integration.ts.

use std::collections::HashMap;

use reqwest::{Method, Url};
use serde_json::Value;

use super::util::{num, opt_text, text, unix};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("ntfy", |c| Box::pin(test(c)));
    r.notifications
        .insert("ntfy", |c| Box::pin(notifications(c)));
    r.stats.insert("ntfy", |c| Box::pin(stats(c)));
}

async fn test(c: Ctx) -> R<()> {
    let req = c.authed(Method::GET, "/v1/account")?;
    c.ok(req).await
}

async fn notifications(c: Ctx) -> R<Vec<Notification>> {
    let topic = c.secret("topic")?.to_string();
    let path = format!("/{}/json", urlencode(&topic));
    let req = c.authed(Method::GET, &path)?.query(&[("poll", "1")]);
    let body = c.text(req).await?;
    // Default title: the topic's address without the scheme, as Homarr shows it.
    let fallback = |topic: &str| {
        Url::parse(&c.external_url(&format!("/{topic}")))
            .map(|u| format!("{}{}", u.host_str().unwrap_or(""), u.path()))
            .unwrap_or_else(|_| topic.to_string())
    };
    parse_stream(&body, fallback)
}

/// The JSON lines of a poll, replayed: deletes remove earlier messages of the same
/// sequence, and a later message replaces an earlier one (ntfy's message updates).
fn parse_stream(body: &str, fallback_title: impl Fn(&str) -> String) -> R<Vec<Notification>> {
    let mut order: Vec<String> = Vec::new();
    let mut by_seq: HashMap<String, Value> = HashMap::new();
    for line in body.lines().filter(|l| !l.trim().is_empty()) {
        let v: Value = serde_json::from_str(line)?;
        let event = v["event"].as_str().unwrap_or("");
        if event != "message" && event != "message_delete" {
            continue; // open, keepalive, and clear (marks read without changing content)
        }
        let seq = opt_text(&v["sequence_id"]).unwrap_or_else(|| text(&v["id"]));
        let key = serde_json::to_string(&(text(&v["topic"]), seq)).unwrap_or_default();
        order.retain(|k| k != &key);
        by_seq.remove(&key);
        if event == "message" {
            order.push(key.clone());
            by_seq.insert(key, v);
        }
    }
    Ok(order
        .iter()
        .filter_map(|k| by_seq.get(k))
        .map(|v| {
            let topic = text(&v["topic"]);
            Notification {
                id: text(&v["id"]),
                revision: None,
                time: unix(num(&v["time"])),
                title: v["title"]
                    .as_str()
                    .map(str::to_string)
                    .unwrap_or_else(|| fallback_title(&topic)),
                body: text(&v["message"]),
                href: None,
            }
        })
        .collect())
}

fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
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

    #[test]
    fn replays_the_stream() {
        let body = r#"{"id":"a1","time":1763600000,"event":"open","topic":"alerts"}
{"id":"m1","time":1763600001,"event":"message","topic":"alerts","message":"Backup done","title":"Backups"}
{"id":"m2","time":1763600002,"event":"message","topic":"alerts","message":"Disk 80%"}
{"id":"m3","time":1763600003,"event":"message","topic":"alerts","message":"Disk 90%","sequence_id":"m2"}
{"id":"m4","time":1763600004,"event":"message","topic":"alerts","message":"Gone soon"}
{"id":"d1","time":1763600005,"event":"message_delete","topic":"alerts","sequence_id":"m4"}
{"id":"c1","time":1763600006,"event":"message_clear","topic":"alerts","sequence_id":"m1"}

"#;
        let n = parse_stream(body, |t| format!("ntfy.sh/{t}")).unwrap();
        assert_eq!(n.len(), 2);
        assert_eq!(
            (n[0].id.as_str(), n[0].title.as_str(), n[0].body.as_str()),
            ("m1", "Backups", "Backup done")
        );
        assert_eq!(
            (n[1].id.as_str(), n[1].title.as_str(), n[1].body.as_str()),
            ("m3", "ntfy.sh/alerts", "Disk 90%")
        );
        assert_eq!(n[1].time.unwrap().timestamp(), 1763600003);
    }

    #[test]
    fn encodes_topics() {
        assert_eq!(urlencode("my topic/x"), "my%20topic%2Fx");
    }
}
