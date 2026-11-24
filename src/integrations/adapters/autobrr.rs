//! autobrr: push counts, filters and indexers for the stats widget.
//! Ported from Homarr's stats/providers/autobrr.ts; as in Homarr, the connection test is
//! fetching the stats.

use reqwest::Method;
use serde_json::Value;

use super::util::thousands;
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("autobrr", |c| {
        Box::pin(async move { stats(c).await.map(|_| ()) })
    });
    r.stats.insert("autobrr", |c| Box::pin(stats(c)));
}

/// GET with the `apikey` query parameter Homarr declares for autobrr.
async fn get(c: &Ctx, path: &str) -> R<Value> {
    c.json(c.authed(Method::GET, path)?).await
}

fn count(v: &Value, key: &str) -> R<f64> {
    v[key]
        .as_u64()
        .map(|n| n as f64)
        .ok_or_else(|| Error::Parse(format!("no {key} in autobrr's stats")))
}

fn list_len(v: &Value, what: &str) -> R<usize> {
    v.as_array()
        .map(Vec::len)
        .ok_or_else(|| Error::Parse(format!("expected a list of {what}")))
}

fn map(stats: &Value, filters: &Value, indexers: &Value) -> R<Vec<Stat>> {
    Ok(vec![
        stat(
            "Approved pushes",
            thousands(count(stats, "push_approved_count")?),
        ),
        stat(
            "Rejected pushes",
            thousands(count(stats, "push_rejected_count")?),
        ),
        stat("Filters", thousands(list_len(filters, "filters")? as f64)),
        stat(
            "Indexers",
            thousands(list_len(indexers, "indexers")? as f64),
        ),
    ])
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let (s, f, i) = tokio::try_join!(
        get(&c, "/api/release/stats"),
        get(&c, "/api/filters"),
        get(&c, "/api/release/indexers")
    )?;
    map(&s, &f, &i)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn maps_stats() {
        let s = json!({ "total_count": 10, "filtered_count": 5, "push_approved_count": 1234, "push_rejected_count": 7 });
        let out = map(&s, &json!([{ "id": 1 }, { "id": 2 }]), &json!(["a"])).unwrap();
        let v: Vec<_> = out
            .iter()
            .map(|s| (s.label.as_str(), s.value.as_str()))
            .collect();
        assert_eq!(
            v,
            [
                ("Approved pushes", "1,234"),
                ("Rejected pushes", "7"),
                ("Filters", "2"),
                ("Indexers", "1")
            ]
        );
        assert!(map(&json!({}), &json!([]), &json!([])).is_err());
    }
}
