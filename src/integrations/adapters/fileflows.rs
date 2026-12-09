//! FileFlows: queue and processing counts for the stats widget.
//! Ported from Homarr's stats/providers/fileflows.ts.

use serde_json::Value;

use super::util::thousands;
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth
        .insert("fileflows", AdapterAuth::Static(HttpAuth::None));
    r.test.insert("fileflows", |c| {
        Box::pin(async move { stats(c).await.map(|_| ()) })
    });
    r.stats.insert("fileflows", |c| Box::pin(stats(c)));
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let v: Value = c.json(c.get("/api/status")).await?;
    map(&v)
}

fn map(v: &Value) -> R<Vec<Stat>> {
    let n = |k: &str| {
        v[k].as_u64()
            .map(|n| thousands(n as f64))
            .ok_or_else(|| Error::Parse(format!("no {k} count")))
    };
    let mut out = vec![
        stat("Queued", n("queue")?),
        stat("Processing", n("processing")?),
        stat("Processed", n("processed")?),
    ];
    if let Some(t) = v["time"].as_str().filter(|t| !t.is_empty()) {
        out.push(stat("Processing time", t));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_status() {
        let s = map(&serde_json::json!({ "queue": 12, "processing": 1, "processed": 4000, "time": "2h 3m" })).unwrap();
        let vals: Vec<_> = s.iter().map(|s| s.value.as_str()).collect();
        assert_eq!(vals, ["12", "1", "4,000", "2h 3m"]);
        assert_eq!(
            map(&serde_json::json!({ "queue": 0, "processing": 0, "processed": 0, "time": null }))
                .unwrap()
                .len(),
            3
        );
    }
}
