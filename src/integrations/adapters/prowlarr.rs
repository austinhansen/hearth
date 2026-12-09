//! Prowlarr: indexers and their health, "test all", version and stats.
//! Ported from Homarr's prowlarr/prowlarr-integration.ts.

use std::collections::HashSet;

use reqwest::Method;
use serde_json::Value;

use super::radarr::{arr_test, arr_version};
use super::util::{expect_array, get_with_key, num, text, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth.insert(
        "prowlarr",
        AdapterAuth::Static(HttpAuth::Header {
            name: "X-Api-Key",
            prefix: "",
            secret: "apiKey",
        }),
    );
    r.test.insert("prowlarr", |c| Box::pin(arr_test(c)));
    r.version.insert("prowlarr", |c| {
        Box::pin(arr_version(c, "/api/v1/system/status"))
    });
    r.indexers.insert("prowlarr", |c| Box::pin(indexers(c)));
    r.indexers_test_all
        .insert("prowlarr", |c| Box::pin(test_all(c)));
    r.stats.insert("prowlarr", |c| Box::pin(stats(c)));
}

/// Indexers with a status entry are failing (Prowlarr lists only those it has disabled for a while).
fn map(indexers: &[Value], statuses: &[Value]) -> Vec<Indexer> {
    let failing: HashSet<i64> = statuses
        .iter()
        .map(|s| num(&s["indexerId"]) as i64)
        .collect();
    indexers
        .iter()
        .map(|i| {
            let id = num(&i["id"]) as i64;
            Indexer {
                id: id.to_string(),
                name: text(&i["name"]),
                url: i["indexerUrls"][0].as_str().unwrap_or("").to_string(),
                enabled: i["enable"].as_bool().unwrap_or(false),
                status: Some(!failing.contains(&id)),
            }
        })
        .collect()
}

async fn indexers(c: Ctx) -> R<Vec<Indexer>> {
    let (list, status) = tokio::try_join!(
        get_with_key(&c, "/api/v1/indexer", &[]),
        get_with_key(&c, "/api/v1/indexerstatus", &[])
    )?;
    Ok(map(
        &expect_array(list, "indexers")?,
        &expect_array(status, "indexer statuses")?,
    ))
}

async fn test_all(c: Ctx) -> R<()> {
    let req = c
        .request(Method::POST, "/api/v1/indexer/testall")
        .header("X-Api-Key", c.secret("apiKey")?);
    c.ok(req).await
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let list = indexers(c).await?;
    Ok(vec![stat("Indexers", thousands(list.len() as f64))])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn maps_indexers_with_status() {
        let list = vec![
            json!({ "id": 1, "name": "Good", "indexerUrls": ["https://good.example/"], "enable": true }),
            json!({ "id": 2, "name": "Bad", "indexerUrls": [], "enable": true }),
            json!({ "id": 3, "name": "Off", "indexerUrls": ["https://off.example/"], "enable": false }),
        ];
        let status = vec![json!({ "indexerId": 2, "disabledTill": "2026-01-01T00:00:00Z" })];
        let i = map(&list, &status);
        assert_eq!(i.len(), 3);
        assert_eq!(
            (i[0].id.as_str(), i[0].url.as_str(), i[0].status),
            ("1", "https://good.example/", Some(true))
        );
        assert_eq!((i[1].url.as_str(), i[1].status), ("", Some(false)));
        assert!(!i[2].enabled);
    }
}
