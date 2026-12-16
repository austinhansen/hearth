//! Speedtest Tracker: latest result, averages and recent results for its widget.
//! Ported from Homarr's speedtest-tracker/speedtest-tracker-integration.ts and types.
//!
//! The API takes the token as a bearer header. Speedtest Tracker answers 404 for the latest
//! result until a first test has run. Its `created_at` is the server's local wall time
//! ("2026-05-18 18:30:01"). Where a test's raw output carries an ISO timestamp, results are
//! passed on in UTC; otherwise the wall time goes out without a zone, so browsers read it as
//! local time, as Homarr does.

use chrono::{DateTime, NaiveDateTime, SecondsFormat, Utc};
use reqwest::StatusCode;
use serde_json::{Value, json};

use super::util::{num, thousands};
use crate::integrations::*;

/// A week of tests every 30 minutes (336), the widget's longest range. Speedtest Tracker
/// allows up to 500 per page.
const RECENT_RESULTS_LIMIT: usize = 400;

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

/// Speedtest Tracker reads `page[size]` since November 2025; earlier versions also need
/// `per_page` as the upper limit.
fn page_query(size: usize) -> [(&'static str, String); 2] {
    [
        ("page[size]", size.to_string()),
        ("per_page", size.to_string()),
    ]
}

async fn test(c: Ctx) -> R<()> {
    // The results list also answers on a fresh install, where /results/latest returns 404.
    c.ok(get(&c, "/api/v1/results")?.query(&page_query(1)))
        .await
}

async fn latest(c: &Ctx) -> R<Value> {
    let res = get(c, "/api/v1/results/latest")?.send().await?;
    if res.status() == StatusCode::NOT_FOUND {
        return Ok(Value::Null);
    }
    if !res.status().is_success() {
        return Err(Error::from_status(res.status()));
    }
    let v: Value = res.json().await?;
    map_result(&v["data"], None)
}

/// Speedtest Tracker doesn't cast its float columns, so some databases (PostgreSQL) send them
/// as strings.
fn number_like(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => {
            let t = s.trim();
            let digits = t.strip_prefix('-').unwrap_or(t);
            let (int, frac) = digits.split_once('.').unwrap_or((digits, "0"));
            let ok = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
            (ok(int) && ok(frac)).then(|| t.parse().ok()).flatten()
        }
        _ => None,
    }
}

fn opt_text(v: &Value) -> Option<&str> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty())
}

fn wall_time(created_at: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(&created_at.replacen(' ', "T", 1), "%Y-%m-%dT%H:%M:%S%.f").ok()
}

fn raw_timestamp(r: &Value) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(r["data"]["timestamp"].as_str()?)
        .ok()
        .map(|d| d.with_timezone(&Utc))
}

/// The server's offset from UTC, in milliseconds rounded to 15 minutes, from the first result
/// whose raw output has a timestamp to compare its wall time with.
fn utc_offset_ms(results: &[Value]) -> Option<i64> {
    const STEP_MS: f64 = 15.0 * 60.0 * 1000.0;
    let r = results.iter().find(|r| raw_timestamp(r).is_some())?;
    let wall = wall_time(r["created_at"].as_str()?)?.and_utc();
    let offset = (wall - raw_timestamp(r)?).num_milliseconds() as f64;
    Some(((offset / STEP_MS).round() * STEP_MS) as i64)
}

fn iso(d: DateTime<Utc>) -> String {
    d.to_rfc3339_opts(SecondsFormat::Secs, true)
}

/// `SpeedtestTrackerResult`. Of the raw speedtest output, only what the widget shows is kept:
/// the rest includes the internal and external IP and MAC address of the testing machine.
fn map_result(r: &Value, utc_offset_ms: Option<i64>) -> R<Value> {
    let (Some(id), Some(created_at)) = (r["id"].as_i64(), r["created_at"].as_str()) else {
        return Err(Error::Parse("unexpected speed test result".into()));
    };
    let created = match (raw_timestamp(r), utc_offset_ms, wall_time(created_at)) {
        (Some(t), _, _) => iso(t),
        (None, Some(offset), Some(wall)) => {
            iso(wall.and_utc() - chrono::Duration::milliseconds(offset))
        }
        _ => created_at.replacen(' ', "T", 1),
    };
    // Bytes per second, for versions that don't send the bit rates.
    let bandwidth = |k: &str| number_like(&r[k]).filter(|b| *b >= 0.0);
    let bits = |k: &str, bytes: &str| {
        r[k].as_f64()
            .or_else(|| bandwidth(bytes).map(|b| (b * 8.0).round()))
    };
    let d = &r["data"];
    let location = [
        opt_text(&d["server"]["location"]),
        opt_text(&d["server"]["country"]),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(", ");
    let result_url = opt_text(&d["result"]["url"])
        .filter(|u| reqwest::Url::parse(u).is_ok_and(|u| matches!(u.scheme(), "http" | "https")));
    let mut out = json!({
        "id": id,
        "ping": number_like(&r["ping"]),
        "download_bits": bits("download_bits", "download"),
        "upload_bits": bits("upload_bits", "upload"),
        "healthy": r["healthy"].as_bool(),
        "created_at": created,
        "details": {
            "jitter": d["ping"]["jitter"].as_f64(),
            "packetLoss": d["packetLoss"].as_f64(),
            "isp": opt_text(&d["isp"]),
            "serverName": opt_text(&d["server"]["name"]),
            "serverLocation": Some(location).filter(|l| !l.is_empty()),
            "resultUrl": result_url,
        },
    });
    // completed, failed, skipped or one in progress (started, checking, running, …).
    if let Some(status) = r["status"].as_str() {
        out["status"] = json!(status);
    }
    if let Some(scheduled) = r["scheduled"].as_bool() {
        out["scheduled"] = json!(scheduled);
    }
    Ok(out)
}

/// Tests without a status come from versions that only stored completed tests.
fn is_completed(r: &Value) -> bool {
    match r["status"].as_str() {
        Some(s) => s == "completed",
        None => !r["download_bits"].is_null(),
    }
}

/// All-time statistics; null before the first test.
fn map_stats(v: &Value) -> R<Value> {
    let d = &v["data"];
    if d["total_results"].as_f64().is_some_and(|n| n <= 0.0) {
        return Ok(Value::Null);
    }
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
    let list = v["data"]
        .as_array()
        .ok_or_else(|| Error::Parse("expected a list of results".into()))?;
    let offset = utc_offset_ms(list);
    list.iter().map(|r| map_result(r, offset)).collect()
}

/// The newest tests of any status, newest first.
async fn recent(c: &Ctx) -> R<Vec<Value>> {
    let sort = [("sort", "-created_at")];
    let query = page_query(RECENT_RESULTS_LIMIT);
    let mut res = get(c, "/api/v1/results")?
        .query(&query)
        .query(&sort)
        .send()
        .await?;
    // API_MAX_RESULTS can lower the largest page Speedtest Tracker accepts, and a larger page
    // fails with 422. Without a page size it sends its default page, which keeps to that limit.
    if res.status() == StatusCode::UNPROCESSABLE_ENTITY {
        res = get(c, "/api/v1/results")?.query(&sort).send().await?;
    }
    if !res.status().is_success() {
        return Err(Error::from_status(res.status()));
    }
    map_results(&res.json().await?)
}

async fn stats_data(c: &Ctx) -> R<Value> {
    map_stats(&c.json::<Value>(get(c, "/api/v1/stats")?).await?)
}

/// `SpeedtestTrackerDashboardData`: `{ latestResult, stats, recentResults, isPartial? }`.
async fn dashboard(c: Ctx) -> R<Value> {
    // Sequential on purpose. Every API request updates one shared rate-limit row, and on SQLite
    // with the default database cache, concurrent requests can fail at once with "database is
    // locked" (HTTP 500).
    let stats = stats_data(&c).await;
    let recent = recent(&c).await;
    combine(stats, recent)
}

/// What's left when part of a refresh fails: the parts that worked, marked partial. Only when
/// nothing worked is it an error.
fn combine(stats: R<Value>, recent: R<Vec<Value>>) -> R<Value> {
    let mut failure = None;
    let stats = stats.unwrap_or_else(|e| {
        failure = Some(e);
        Value::Null
    });
    let recent = recent.unwrap_or_else(|e| {
        failure.get_or_insert(e);
        Vec::new()
    });
    if let Some(e) = failure.take_if(|_| stats.is_null() && recent.is_empty()) {
        return Err(e);
    }
    // The newest completed test, so a running or failed test doesn't hide the last values.
    let latest = recent
        .iter()
        .find(|r| is_completed(r))
        .cloned()
        .unwrap_or(Value::Null);
    let mut out = json!({ "latestResult": latest, "stats": stats, "recentResults": recent });
    if failure.is_some() {
        out["isPartial"] = json!(true);
    }
    Ok(out)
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
        let r = map_result(&latest["data"], None).unwrap();
        assert_eq!(r["created_at"], "2026-05-18T18:30:01");
        assert_eq!(r["download_bits"], 940000000.0);
        assert_eq!(r["healthy"], true);
        assert!(r.get("status").is_none());
        assert!(is_completed(&r));

        let unhealthy = map_result(&json!({ "id": 2, "ping": null, "download_bits": null, "healthy": null, "created_at": "2026-05-18 19:00:00" }), None).unwrap();
        assert_eq!(unhealthy["ping"], Value::Null);
        assert_eq!(unhealthy["upload_bits"], Value::Null);
        assert!(!is_completed(&unhealthy));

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

    #[test]
    fn stats_are_null_before_the_first_test() {
        let fresh = json!({ "data": {
            "ping": { "avg": null, "min": null, "max": null },
            "download": { "avg": null, "min": null, "max": null },
            "upload": { "avg": null, "min": null, "max": null },
            "total_results": 0
        }});
        assert_eq!(map_stats(&fresh).unwrap(), Value::Null);
    }

    /// Status, details, string floats (PostgreSQL) and byte rates from newer versions.
    #[test]
    fn maps_status_details_and_number_strings() {
        let r = map_result(
            &json!({
                "id": 7, "ping": " 8.25 ", "download": "285000000", "upload": 229000000.5,
                "download_bits": null, "healthy": true, "status": "completed", "scheduled": true,
                "created_at": "2026-12-10 14:00:00",
                "data": {
                    "timestamp": "2026-12-10T13:00:05Z",
                    "isp": " Homarr Fiber ", "packetLoss": 0,
                    "ping": { "jitter": 0.4 },
                    "server": { "name": "Demo", "location": "Amsterdam", "country": "Netherlands" },
                    "result": { "url": "https://www.speedtest.net/result/c/0000" },
                    "interface": { "internalIp": "10.0.0.2", "macAddr": "00:11:22:33:44:55" }
                }
            }),
            None,
        )
        .unwrap();
        assert_eq!(r["ping"], 8.25);
        assert_eq!(r["download_bits"], 2_280_000_000.0);
        assert_eq!(r["upload_bits"], 1_832_000_004.0);
        assert_eq!(r["status"], "completed");
        assert_eq!(r["scheduled"], true);
        assert_eq!(r["created_at"], "2026-12-10T13:00:05Z");
        assert_eq!(
            r["details"],
            json!({ "jitter": 0.4, "packetLoss": 0.0, "isp": "Homarr Fiber", "serverName": "Demo",
                    "serverLocation": "Amsterdam, Netherlands", "resultUrl": "https://www.speedtest.net/result/c/0000" })
        );
        assert!(!r.to_string().contains("10.0.0.2"));

        let failed = map_result(
            &json!({ "id": 8, "ping": "n/a", "download": -1, "healthy": null, "status": "failed",
                     "created_at": "2026-12-10 15:00:00",
                     "data": { "result": { "url": "javascript:alert(1)" }, "server": { "name": " " } } }),
            None,
        )
        .unwrap();
        assert_eq!(failed["ping"], Value::Null);
        assert_eq!(failed["download_bits"], Value::Null);
        assert_eq!(failed["details"]["resultUrl"], Value::Null);
        assert_eq!(failed["details"]["serverName"], Value::Null);
        assert!(!is_completed(&failed));
        assert_eq!(number_like(&json!("1e3")), None);
        assert_eq!(number_like(&json!("-2.5")), Some(-2.5));
    }

    /// Tests without a raw timestamp borrow the server's UTC offset from one that has it.
    #[test]
    fn places_wall_times_in_utc() {
        let list = json!({ "data": [
            { "id": 2, "ping": 9, "download_bits": 1, "upload_bits": 1, "healthy": true, "status": "failed",
              "created_at": "2026-12-10 15:00:00" },
            { "id": 1, "ping": 9, "download_bits": 1, "upload_bits": 1, "healthy": true, "status": "completed",
              "created_at": "2026-12-10 14:00:07", "data": { "timestamp": "2026-12-10T08:30:00+00:00" } }
        ]});
        let results = map_results(&list).unwrap();
        // 14:00:07 local is 08:30:00 UTC: UTC+5:30, rounded to the quarter hour.
        assert_eq!(results[0]["created_at"], "2026-12-10T09:30:00Z");
        assert_eq!(results[1]["created_at"], "2026-12-10T08:30:00Z");
    }

    #[test]
    fn keeps_what_worked_when_part_of_a_refresh_fails() {
        let completed = json!({ "id": 1, "download_bits": 5, "status": "completed" });
        let running = json!({ "id": 2, "download_bits": null, "status": "running" });
        let ok = combine(
            Ok(Value::Null),
            Ok(vec![running.clone(), completed.clone()]),
        )
        .unwrap();
        assert_eq!(ok["latestResult"], completed);
        assert!(ok.get("isPartial").is_none());

        let partial = combine(Err(Error::Timeout), Ok(vec![completed.clone()])).unwrap();
        assert_eq!(partial["isPartial"], true);
        assert_eq!(partial["stats"], Value::Null);

        let stats_only = combine(Ok(json!({ "total_results": 3 })), Err(Error::Timeout)).unwrap();
        assert_eq!(stats_only["isPartial"], true);
        assert_eq!(stats_only["latestResult"], Value::Null);

        assert!(combine(Err(Error::Timeout), Err(Error::Connect)).is_err());
        // Nothing failed and nothing ran yet: an empty dashboard, not an error.
        assert!(combine(Ok(Value::Null), Ok(vec![])).is_ok());
    }

    /// A pretend Speedtest Tracker that answers one request at a time and notes how many were
    /// open at once. Answers `/api/v1/results` with 422 while `page[size]` is too large.
    async fn fake_tracker() -> (
        String,
        std::sync::Arc<std::sync::Mutex<(usize, usize, Vec<String>)>>,
    ) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        // (open now, most open at once, request lines)
        let seen = std::sync::Arc::new(std::sync::Mutex::new((0usize, 0usize, Vec::new())));
        let state = seen.clone();
        tokio::spawn(async move {
            loop {
                let (mut s, _) = listener.accept().await.unwrap();
                let state = state.clone();
                tokio::spawn(async move {
                    let mut req = Vec::new();
                    while !req.ends_with(b"\r\n\r\n") {
                        let mut b = [0u8; 1];
                        if s.read_exact(&mut b).await.is_err() {
                            return;
                        }
                        req.push(b[0]);
                    }
                    let line = String::from_utf8_lossy(&req)
                        .lines()
                        .next()
                        .unwrap_or("")
                        .to_string();
                    {
                        let mut st = state.lock().unwrap();
                        st.0 += 1;
                        st.1 = st.1.max(st.0);
                        st.2.push(line.clone());
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(40)).await;
                    let (status, body) = if line.contains("/api/v1/stats") {
                        (
                            "200 OK",
                            json!({ "data": {
                            "ping": { "avg": 9, "min": 8, "max": 10 },
                            "download": { "avg": 1, "min": 1, "max": 1 },
                            "upload": { "avg": 1, "min": 1, "max": 1 },
                            "total_results": 2 } }),
                        )
                    } else if line.contains("page%5Bsize%5D=400") {
                        ("422 Unprocessable Entity", json!({ "message": "too many" }))
                    } else {
                        (
                            "200 OK",
                            json!({ "data": [
                            { "id": 2, "ping": null, "download_bits": null, "upload_bits": null, "healthy": null,
                              "status": "failed", "created_at": "2026-12-10 15:00:00" },
                            { "id": 1, "ping": 9, "download_bits": 1000, "upload_bits": 500, "healthy": true,
                              "status": "completed", "created_at": "2026-12-10 14:00:00" } ] }),
                        )
                    };
                    state.lock().unwrap().0 -= 1;
                    let body = body.to_string();
                    let res = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = s.write_all(res.as_bytes()).await;
                });
            }
        });
        (format!("http://{addr}"), seen)
    }

    fn ctx(url: &str) -> Ctx {
        std::sync::Arc::new(Context {
            integ: Integration {
                id: "st".into(),
                name: "Speedtest".into(),
                kind: "speedtestTracker".into(),
                url: url.into(),
                external_url: String::new(),
                secrets: [("apiKey".to_string(), "token".to_string())]
                    .into_iter()
                    .collect(),
            },
            client: reqwest::Client::builder().no_proxy().build().unwrap(),
        })
    }

    #[tokio::test]
    async fn requests_the_dashboard_one_at_a_time() {
        let (url, seen) = fake_tracker().await;
        let d = dashboard(ctx(&url)).await.unwrap();
        assert_eq!(d["latestResult"]["id"], 1);
        assert_eq!(d["recentResults"].as_array().unwrap().len(), 2);
        assert_eq!(d["stats"]["total_results"], 2.0);
        let st = seen.lock().unwrap();
        assert_eq!(st.1, 1, "requests overlapped: {:?}", st.2);
        assert!(st.2[0].starts_with("GET /api/v1/stats "));
        assert!(st.2[1].contains("page%5Bsize%5D=400&per_page=400&sort=-created_at"));
        // After the 422, the default page.
        assert!(st.2[2].starts_with("GET /api/v1/results?sort=-created_at "));
        assert_eq!(st.2.len(), 3);
    }
}
