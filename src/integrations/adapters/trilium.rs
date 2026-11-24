//! Trilium: version, note count and database size from ETAPI metrics.
//! Ported from Homarr's stats/providers/trilium.ts.

use serde_json::Value;

use super::util::{bytes, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("trilium", |c| {
        Box::pin(async move { stats(c).await.map(|_| ()) })
    });
    r.stats.insert("trilium", |c| Box::pin(stats(c)));
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    // The declared auth: the ETAPI token as the raw Authorization header.
    let v: Value = c
        .json(
            c.authed(reqwest::Method::GET, "/etapi/metrics")?
                .query(&[("format", "json")]),
        )
        .await?;
    map_stats(&v)
}

fn map_stats(v: &Value) -> R<Vec<Stat>> {
    let version = v["version"]["app"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Error::Parse("no version".into()))?;
    let notes = v["database"]["activeNotes"]
        .as_f64()
        .ok_or_else(|| Error::Parse("no note count".into()))?;
    let size = v["statistics"]["databaseSizeBytes"]
        .as_f64()
        .ok_or_else(|| Error::Parse("no database size".into()))?;
    Ok(vec![
        stat("Version", version),
        stat("Notes", thousands(notes)),
        stat("Database size", bytes(size)),
    ])
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn maps_metrics() {
        let v = json!({
            "version": { "app": "0.94.0", "db": 231 },
            "database": { "activeNotes": 1532, "totalNotes": 1600 },
            "statistics": { "databaseSizeBytes": 10485760 }
        });
        let s = super::map_stats(&v).unwrap();
        assert_eq!(s[0].value, "0.94.0");
        assert_eq!(s[1].value, "1,532");
        assert_eq!(s[2].value, "10.0 MB");
    }
}
