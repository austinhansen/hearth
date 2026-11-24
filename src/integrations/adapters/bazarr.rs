//! Bazarr: missing subtitles, provider and health issues (its "badges"), for the bazarr
//! widget and stats. Ported from Homarr's bazarr/bazarr-integration.ts.

use serde_json::{Value, json};

use super::util::{num, opt_text, text, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("bazarr", |c| Box::pin(test(c)));
    r.extra
        .insert(("bazarr", "badges"), |c, _| Box::pin(badges_value(c)));
    r.stats.insert("bazarr", |c| Box::pin(stats(c)));
}

async fn get(c: &Ctx, path: &str) -> R<Value> {
    c.json(
        c.get(path)
            .header("X-API-KEY", c.secret("apiKey")?)
            .header("Accept", "application/json"),
    )
    .await
}

async fn test(c: Ctx) -> R<()> {
    let v = get(&c, "/api/system/status").await?;
    opt_text(&v["data"]["bazarr_version"])
        .map(|_| ())
        .ok_or_else(|| Error::Parse("no Bazarr version in the answer".into()))
}

/// Homarr's `BazarrBadges`, checked: counts are numbers, SignalR states are text.
fn badges(v: &Value) -> R<Value> {
    for k in ["episodes", "movies", "providers", "status", "announcements"] {
        if !v[k].is_number() {
            return Err(Error::Parse(format!("no {k} count in Bazarr's badges")));
        }
    }
    Ok(json!({
        "episodes": v["episodes"].clone(),
        "movies": v["movies"].clone(),
        "providers": v["providers"].clone(),
        "status": v["status"].clone(),
        "sonarr_signalr": text(&v["sonarr_signalr"]),
        "radarr_signalr": text(&v["radarr_signalr"]),
        "announcements": v["announcements"].clone(),
    }))
}

async fn badges_value(c: Ctx) -> R<Value> {
    badges(&get(&c, "/api/badges").await?)
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let b = badges_value(c).await?;
    Ok(vec![
        stat("Missing episode subtitles", thousands(num(&b["episodes"]))),
        stat("Missing movie subtitles", thousands(num(&b["movies"]))),
        stat("Providers", thousands(num(&b["providers"]))),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_badges() {
        let v = json!({ "episodes": 12, "movies": 3, "providers": 1, "status": 0,
                        "sonarr_signalr": "LIVE", "radarr_signalr": "", "announcements": 2 });
        let b = badges(&v).unwrap();
        assert_eq!(b["episodes"], 12.0);
        assert_eq!(b["sonarr_signalr"], "LIVE");
        assert_eq!(b["radarr_signalr"], "");
        assert!(badges(&json!({ "episodes": 1 })).is_err());
    }
}
