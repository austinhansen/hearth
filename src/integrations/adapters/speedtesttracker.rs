//! Speedtest Tracker: latest result, averages and recent results for its widget.
//! Ported from Homarr's speedtest-tracker/speedtest-tracker-integration.ts and types.
//!
//! The API takes the token as a bearer header. Speedtest Tracker answers 404 for the latest
//! result until a first test has run. Timestamps are the server's local wall time
//! ("2026-05-18 18:30:01"); they're passed on without a zone so browsers read them as
//! local time, as Homarr does.

use serde_json::{Value, json};

use super::util::{num, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth.insert(
        "speedtestTracker",
        AdapterAuth::Static(HttpAuth::Bearer("apiKey")),
    );
    r.test.insert("speedtestTracker", |c| Box::pin(test(c)));
    r.extra.insert(("speedtestTracker", "dashboard"), |c, _| {
        Box::pin(dashboard(c))
    });
    r.stats.insert("speedtestTracker", |c| Box::pin(stats(c)));
}

fn get(c: &Ctx, path: &str) -> R<reqwest::RequestBuilder> {
    Ok(c.get(path)
        .bearer_auth(c.secret("apiKey")?)
        .header("Accept", "application/json"))
}

async fn test(c: Ctx) -> R<()> {
    c.ok(get(&c, "/api/v1/results/latest")?).await
}

async fn latest(c: &Ctx) -> R<Value> {
    let res = get(c, "/api/v1/results/latest")?.send().await?;
    if res.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(Value::Null);
    }
    if !res.status().is_success() {
        return Err(Error::from_status(res.status()));
    }
    let v: Value = res.json().await?;
    map_result(&v["data"])
}

/// `SpeedtestTrackerResult`, with `created_at` as an ISO local time.
fn map_result(r: &Value) -> R<Value> {
    if !r["id"].is_number() || !r["created_at"].is_string() {
        return Err(Error::Parse("unexpected speed test result".into()));
    }
    let created = r["created_at"].as_str().unwrap_or("").replacen(' ', "T", 1);
    Ok(json!({
        "id": r["id"],
        "ping": r["ping"].as_f64(),
        "download_bits": r["download_bits"].as_f64(),
        "upload_bits": r["upload_bits"].as_f64(),
        "healthy": r["healthy"].as_bool(),
        "created_at": created,
    }))
}

fn map_stats(v: &Value) -> R<Value> {
    let d = &v["data"];
    if !d["ping"]["avg"].is_number()
        || !d["download"]["avg"].is_number()
        || !d["upload"]["avg"].is_number()
    {
        return Err(Error::Parse("unexpected speed test stats".into()));
    }
    let band = |b: &Value| {
        let mut o = json!({ "avg": num(&b["avg"]), "min": num(&b["min"]), "max": num(&b["max"]) });
        if let Some(bits) = b["avg_bits"].as_f64() {
            o["avg_bits"] = json!(bits);
        }
        o
    };
    Ok(json!({
        "ping": { "avg": num(&d["ping"]["avg"]), "min": num(&d["ping"]["min"]), "max": num(&d["ping"]["max"]) },
        "download": band(&d["download"]),
        "upload": band(&d["upload"]),
        "total_results": num(&d["total_results"]),
    }))
}

fn map_results(v: &Value) -> R<Vec<Value>> {
    v["data"]
        .as_array()
        .ok_or_else(|| Error::Parse("expected a list of results".into()))?
        .iter()
        .map(map_result)
        .collect()
}

/// `SpeedtestTrackerDashboardData`: `{ latestResult, stats, recentResults }`.
async fn dashboard(c: Ctx) -> R<Value> {
    let stats_req = get(&c, "/api/v1/stats")?;
    let recent_req =
        get(&c, "/api/v1/results")?.query(&[("result_count", "30"), ("sort", "-created_at")]);
    let (latest, stats, recent) = tokio::try_join!(
        latest(&c),
        c.json::<Value>(stats_req),
        c.json::<Value>(recent_req)
    )?;
    Ok(
        json!({ "latestResult": latest, "stats": map_stats(&stats)?, "recentResults": map_results(&recent)? }),
    )
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let l = latest(&c).await?;
    let rate = |k: &str| {
        l[k].as_f64()
            .map(|b| format!("{:.1} Mbps", b / 1_000_000.0))
            .unwrap_or_else(|| "–".into())
    };
    Ok(vec![
        stat(
            "Latency",
            l["ping"]
                .as_f64()
                .map(|p| format!("{} ms", thousands(p)))
                .unwrap_or_else(|| "–".into()),
        ),
        stat("Download", rate("download_bits")),
        stat("Upload", rate("upload_bits")),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_results_and_stats() {
        let latest = json!({ "data": { "id": 1, "ping": 12.4, "download_bits": 940000000, "upload_bits": 41000000,
                                        "healthy": true, "created_at": "2026-05-18 18:30:01", "server_name": "x" } });
        let r = map_result(&latest["data"]).unwrap();
        assert_eq!(r["created_at"], "2026-05-18T18:30:01");
        assert_eq!(r["download_bits"], 940000000.0);
        assert_eq!(r["healthy"], true);

        let unhealthy = map_result(&json!({ "id": 2, "ping": null, "download_bits": null, "healthy": null, "created_at": "2026-05-18 19:00:00" })).unwrap();
        assert_eq!(unhealthy["ping"], Value::Null);
        assert_eq!(unhealthy["upload_bits"], Value::Null);

        let stats = json!({ "data": {
            "ping": { "avg": 13.2, "min": 9.1, "max": 30 },
            "download": { "avg": 112500000, "avg_bits": 900000000, "min": 1, "max": 2 },
            "upload": { "avg": 5000000, "min": 1, "max": 2 },
            "total_results": 120
        }});
        let s = map_stats(&stats).unwrap();
        assert_eq!(s["download"]["avg_bits"], 900000000.0);
        assert!(s["upload"].get("avg_bits").is_none());
        assert_eq!(s["total_results"], 120.0);

        let list = json!({ "data": [latest["data"].clone()], "meta": { "current_page": 1, "last_page": 1, "total": 1 } });
        assert_eq!(map_results(&list).unwrap().len(), 1);
    }
}
