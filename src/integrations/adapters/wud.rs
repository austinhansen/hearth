//! What's Up Docker (wud): watched containers and the ones with image updates.
//! Ported from Homarr's wud/wud-integration.ts and wud-types.ts.
//!
//! Authenticates with a personal access token (bearer), or a username and password (basic),
//! or not at all; `c.authed` picks the mode from the secrets that are set.

use reqwest::Method;
use serde_json::{Value, json};

use super::util::{expect_array, opt_text, text, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("wud", |c| Box::pin(test(c)));
    r.extra
        .insert(("wud", "stats"), |c, _| Box::pin(stats_json(c)));
    r.stats.insert("wud", |c| Box::pin(stats(c)));
}

async fn containers(c: &Ctx) -> R<Vec<Value>> {
    let req = c
        .authed(Method::GET, "/api/containers")?
        .timeout(std::time::Duration::from_secs(10));
    let v: Value = c.json(req).await?;
    let list = expect_array(v, "containers")?;
    // Homarr's schema requires these on every container; anything else isn't WUD.
    if list.iter().any(|x| {
        !x["id"].is_string() || !x["name"].is_string() || !x["updateAvailable"].is_boolean()
    }) {
        return Err(Error::Parse("Invalid WUD containers response".into()));
    }
    Ok(list)
}

async fn test(c: Ctx) -> R<()> {
    containers(&c).await.map(|_| ())
}

/// Homarr's `WudStats`: `{ totalContainers, updatesAvailable, updates[] }`.
pub fn map_stats(containers: &[Value]) -> Value {
    let updates: Vec<Value> = containers
        .iter()
        .filter(|x| x["updateAvailable"] == true)
        .map(|x| {
            json!({
                "id": text(&x["id"]),
                "name": opt_text(&x["displayName"]).unwrap_or_else(|| text(&x["name"])),
                "currentVersion": opt_text(&x["image"]["tag"]["value"]),
                "newVersion": opt_text(&x["updateKind"]["remoteValue"]).or_else(|| opt_text(&x["result"]["tag"])),
                "link": opt_text(&x["link"]),
            })
        })
        .collect();
    json!({
        "totalContainers": containers.len(),
        "updatesAvailable": updates.len(),
        "updates": updates,
    })
}

async fn stats_json(c: Ctx) -> R<Value> {
    Ok(map_stats(&containers(&c).await?))
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let s = stats_json(c).await?;
    Ok(vec![
        stat(
            "Containers",
            thousands(s["totalContainers"].as_f64().unwrap_or(0.0)),
        ),
        stat(
            "Updates available",
            thousands(s["updatesAvailable"].as_f64().unwrap_or(0.0)),
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_containers_like_homarr() {
        let sample = json!([
            {
                "id": "1", "name": "homeassistant", "displayName": "Home Assistant", "updateAvailable": true,
                "link": "https://github.com/home-assistant/core/releases/tag/2024.1.0",
                "image": { "tag": { "value": "2023.12.0" } }, "updateKind": { "remoteValue": "2024.1.0" }
            },
            { "id": "2", "name": "traefik", "updateAvailable": false },
            { "id": "3", "name": "grafana", "updateAvailable": true, "image": { "tag": { "value": "10.0.0" } }, "result": { "tag": "10.1.0" } }
        ]);
        let s = map_stats(sample.as_array().unwrap());
        assert_eq!(s["totalContainers"], 3);
        assert_eq!(s["updatesAvailable"], 2);
        assert_eq!(
            s["updates"],
            json!([
                { "id": "1", "name": "Home Assistant", "currentVersion": "2023.12.0", "newVersion": "2024.1.0",
                  "link": "https://github.com/home-assistant/core/releases/tag/2024.1.0" },
                { "id": "3", "name": "grafana", "currentVersion": "10.0.0", "newVersion": "10.1.0", "link": null }
            ])
        );
    }
}
