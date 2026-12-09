//! Scrutiny: drive health counts for the stats widget.
//! Ported from Homarr's stats/providers/scrutiny.ts.

use serde_json::Value;

use super::util::thousands;
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth
        .insert("scrutiny", AdapterAuth::Static(HttpAuth::None));
    r.test.insert("scrutiny", |c| {
        Box::pin(async move { stats(c).await.map(|_| ()) })
    });
    r.stats.insert("scrutiny", |c| Box::pin(stats(c)));
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let (summary, settings) = tokio::try_join!(
        c.json::<Value>(c.get("/api/summary")),
        c.json::<Value>(c.get("/api/settings"))
    )?;
    map(&summary, &settings)
}

/// Scrutiny's device_status values.
const PASSED: i64 = 0;
const FAILED_BOTH: i64 = 3;

fn map(summary: &Value, settings: &Value) -> R<Vec<Stat>> {
    let threshold = settings["settings"]["metrics"]["status_threshold"]
        .as_i64()
        .ok_or_else(|| Error::Parse("no status threshold".into()))?;
    let devices = summary["data"]["summary"]
        .as_object()
        .ok_or_else(|| Error::Parse("no device summary".into()))?;
    let statuses: Vec<i64> = devices
        .values()
        .filter(|d| d["device"]["archived"] != true)
        .map(|d| d["device"]["device_status"].as_i64().unwrap_or(-1))
        .collect();
    let failed = statuses
        .iter()
        .filter(|&&s| {
            if threshold == FAILED_BOTH {
                s > PASSED && s <= FAILED_BOTH
            } else {
                s == threshold || s == FAILED_BOTH
            }
        })
        .count();
    let unknown = statuses
        .iter()
        .filter(|&&s| !(PASSED..=FAILED_BOTH).contains(&s))
        .count();
    let passed = statuses.len().saturating_sub(failed + unknown);
    Ok(vec![
        stat("Passed devices", thousands(passed as f64)),
        stat("Failed devices", thousands(failed as f64)),
        stat("Unknown devices", thousands(unknown as f64)),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn counts_devices_against_threshold() {
        let summary = json!({ "data": { "summary": {
            "a": { "device": { "archived": false, "device_status": 0 } },
            "b": { "device": { "archived": false, "device_status": 1 } },
            "c": { "device": { "archived": false, "device_status": 2 } },
            "d": { "device": { "archived": false, "device_status": 3 } },
            "e": { "device": { "archived": true, "device_status": 3 } },
            "f": { "device": { "archived": false, "device_status": 9 } }
        }}});
        let vals = |t: i64| {
            map(
                &summary,
                &json!({ "settings": { "metrics": { "status_threshold": t } } }),
            )
            .unwrap()
            .into_iter()
            .map(|s| s.value)
            .collect::<Vec<_>>()
        };
        assert_eq!(vals(3), ["1", "3", "1"]);
        assert_eq!(vals(1), ["2", "2", "1"]);
    }
}
