//! OrbitWatch (a Hearth extra; Homarr has no OrbitWatch integration): who's reading or
//! listening in BookOrbit right now, and how much over the past week.
//!
//! OrbitWatch's JSON API: `GET /api/activity` lists current activity, each item with `kind`
//! "read" or "listen"; `GET /api/stats?days=7` has `totals { seconds, sessions, books, users }`.
//! Basic auth when OrbitWatch has a login set, none otherwise.

use reqwest::Method;
use serde_json::Value;

use super::util::{expect_array, num, text, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("orbitWatch", |c| Box::pin(test(c)));
    r.stats.insert("orbitWatch", |c| Box::pin(stats(c)));
}

async fn get(c: &Ctx, path: &str) -> R<Value> {
    let req = c.authed(Method::GET, path)?;
    c.json(req).await
}

async fn test(c: Ctx) -> R<()> {
    get(&c, "/api/activity").await.map(|_| ())
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let (activity, week) =
        tokio::try_join!(get(&c, "/api/activity"), get(&c, "/api/stats?days=7"))?;
    Ok(summarize(expect_array(activity, "activity")?, &week))
}

pub fn summarize(activity: Vec<Value>, week: &Value) -> Vec<Stat> {
    let listening = activity.iter().filter(|i| i["kind"] == "listen").count();
    let reading = activity.len() - listening;
    let t = &week["totals"];
    let mut out = vec![
        stat("Reading now", reading),
        stat("Listening now", listening),
        stat("Hours this week", thousands(num(&t["seconds"]) / 3600.0)),
        stat("Books this week", thousands(num(&t["books"]))),
    ];
    if let Some(first) = activity.first() {
        let who = first["display_name"]
            .as_str()
            .filter(|s| !s.is_empty())
            .or(first["username"].as_str())
            .unwrap_or("");
        out.push(stat("Latest", format!("{who}: {}", text(&first["title"]))));
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn counts_reading_and_listening() {
        let activity = vec![
            json!({ "kind": "listen", "display_name": "Sam", "username": "sam", "title": "Dune" }),
            json!({ "kind": "read", "display_name": "", "username": "alex", "title": "Emma" }),
            json!({ "kind": "read", "username": "kit", "title": "Ulysses" }),
        ];
        let week =
            json!({ "totals": { "seconds": 45000, "sessions": 30, "books": 6, "users": 3 } });
        let s = summarize(activity, &week);
        let get = |l: &str| s.iter().find(|x| x.label == l).unwrap().value.clone();
        assert_eq!(get("Reading now"), "2");
        assert_eq!(get("Listening now"), "1");
        assert_eq!(get("Hours this week"), "13");
        assert_eq!(get("Books this week"), "6");
        assert_eq!(get("Latest"), "Sam: Dune");
    }

    #[test]
    fn nobody_active() {
        let s = summarize(vec![], &json!({ "totals": {} }));
        assert_eq!(s.len(), 4);
    }
}
