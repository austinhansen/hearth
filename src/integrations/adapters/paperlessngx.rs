//! Paperless-ngx: document archive statistics.
//! Ported from Homarr's paperless-ngx/paperless-ngx-integration.ts.
//!
//! Extra ("paperlessNgx", "stats"): `{ documentsTotal, documentsInbox, correspondentsCount,
//! tagsCount, documentTypesCount }`, as Homarr's PaperlessNgxStats.

use reqwest::Method;
use serde_json::{Value, json};

use super::util::{num, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("paperlessNgx", |c| Box::pin(test(c)));
    r.stats.insert("paperlessNgx", |c| Box::pin(stats(c)));
    r.extra.insert(("paperlessNgx", "stats"), |c, _| {
        Box::pin(paperless_stats(c))
    });
}

/// GET with `Authorization: Token <apiKey>` (the kind's declared auth).
async fn get(c: &Ctx, path: &str) -> R<Value> {
    c.json(c.authed(Method::GET, path)?).await
}

async fn test(c: Ctx) -> R<()> {
    get(&c, "/api/statistics/").await.map(|_| ())
}

fn count(v: &Value) -> R<f64> {
    v["count"]
        .as_f64()
        .ok_or_else(|| Error::Parse("no count in the answer".into()))
}

pub fn map_stats(
    statistics: &Value,
    tags: &Value,
    correspondents: &Value,
    document_types: &Value,
) -> R<Value> {
    let total = statistics["documents_total"]
        .as_f64()
        .ok_or_else(|| Error::Parse("no documents_total".into()))?;
    Ok(json!({
        "documentsTotal": total,
        // Paperless sends null when there's no inbox tag.
        "documentsInbox": num(&statistics["documents_inbox"]),
        "correspondentsCount": count(correspondents)?,
        "tagsCount": count(tags)?,
        "documentTypesCount": count(document_types)?,
    }))
}

async fn paperless_stats(c: Ctx) -> R<Value> {
    let (statistics, tags, correspondents, document_types) = tokio::try_join!(
        get(&c, "/api/statistics/"),
        get(&c, "/api/tags/"),
        get(&c, "/api/correspondents/"),
        get(&c, "/api/document_types/"),
    )?;
    map_stats(&statistics, &tags, &correspondents, &document_types)
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let s = paperless_stats(c).await?;
    Ok(vec![
        stat("Documents", thousands(num(&s["documentsTotal"]))),
        stat("Inbox", thousands(num(&s["documentsInbox"]))),
        stat("Tags", thousands(num(&s["tagsCount"]))),
        stat("Correspondents", thousands(num(&s["correspondentsCount"]))),
        stat("Document types", thousands(num(&s["documentTypesCount"]))),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_statistics_and_counts() {
        let s = map_stats(
            &json!({ "documents_total": 1520, "documents_inbox": null, "character_count": 99 }),
            &json!({ "count": 12, "next": null, "results": [] }),
            &json!({ "count": 40, "results": [] }),
            &json!({ "count": 7, "results": [] }),
        )
        .unwrap();
        assert_eq!(
            s,
            json!({ "documentsTotal": 1520.0, "documentsInbox": 0.0, "correspondentsCount": 40.0, "tagsCount": 12.0, "documentTypesCount": 7.0 })
        );
        assert!(
            map_stats(
                &json!({}),
                &json!({ "count": 1 }),
                &json!({ "count": 1 }),
                &json!({ "count": 1 })
            )
            .is_err()
        );
    }
}
