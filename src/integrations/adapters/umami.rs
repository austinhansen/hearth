//! Umami (web analytics): websites, visitor stats, events, top pages and referrers.
//! Ported from Homarr's umami/umami-integration.ts.
//!
//! Self-hosted Umami takes a username and password (exchanged for a token at `/auth/login`);
//! Umami Cloud takes an API key in `x-umami-api-key`. The integration's address includes the
//! API base (`https://api.umami.is/v1`, or `https://host/api` when self-hosted).

use std::collections::BTreeMap;

use chrono::{DateTime, Datelike, Duration, Local, Months, TimeZone, Timelike, Utc};
use futures::future::join_all;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde_json::{Value, json};

use super::util::{num, path_id, text, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth.insert("umami", AdapterAuth::Dynamic(http_auth));
    r.test.insert("umami", |c| Box::pin(test(c)));
    r.stats.insert("umami", |c| Box::pin(stats(c)));
    r.extra.insert(("umami", "websites"), |c, _| {
        Box::pin(async move { Ok(json!(websites(&c, &auth(&c).await?).await?)) })
    });
    r.extra
        .insert(("umami", "widget"), |c, a| Box::pin(widget(c, a)));
    r.extra
        .insert(("umami", "eventNames"), |c, a| Box::pin(event_names(c, a)));
}

// Umami event type for custom events (1 = page view, 2 = custom event).
const CUSTOM_EVENT_TYPE: i64 = 2;
const EVENT_NAME_LIMIT: usize = 5_000;
const EVENT_PAGE_SIZE: usize = 5_000;
const EVENT_PAGE_MAX: usize = 20;
const EVENT_SERIES_CONCURRENCY: usize = 3;

pub const TIME_FRAMES: &[&str] = &["today", "24h", "7d", "30d", "month", "lastMonth"];

async fn auth(c: &Ctx) -> R<HeaderMap> {
    let mut h = HeaderMap::new();
    let (name, value) = if c.has_secret("apiKey") {
        ("x-umami-api-key", c.secret("apiKey")?.to_string())
    } else {
        let body = json!({ "username": c.secret("username")?, "password": c.secret("password")? });
        let v: Value = c.json(c.post("/auth/login").json(&body)).await?;
        let token = v["token"]
            .as_str()
            .ok_or_else(|| Error::Parse("no token in the login answer".into()))?;
        ("authorization", format!("Bearer {token}"))
    };
    h.insert(
        HeaderName::from_static(name),
        HeaderValue::from_str(&value).map_err(|_| Error::Unauthorized)?,
    );
    Ok(h)
}

async fn get(c: &Ctx, h: &HeaderMap, path: &str, q: &[(&str, String)]) -> R<Value> {
    c.json(c.get(path).headers(h.clone()).query(q)).await
}

/// Self-hosted answers with an array, Umami Cloud with `{ data: [...] }`.
pub fn data_array(v: &Value) -> Vec<Value> {
    match v {
        Value::Array(a) => a.clone(),
        _ => v["data"].as_array().cloned().unwrap_or_default(),
    }
}

pub fn map_website(v: &Value) -> Value {
    json!({ "id": text(&v["id"]), "name": text(&v["name"]), "domain": text(&v["domain"]) })
}

async fn websites(c: &Ctx, h: &HeaderMap) -> R<Vec<Value>> {
    let v = get(c, h, "/websites", &[]).await?;
    if !v.is_array() && !v["data"].is_array() {
        return Err(Error::Parse("expected a list of websites".into()));
    }
    Ok(data_array(&v).iter().map(map_website).collect())
}

async fn test(c: Ctx) -> R<()> {
    let h = auth(&c).await?;
    c.ok(c.get("/websites").headers(h)).await
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let h = auth(&c).await?;
    let n = websites(&c, &h).await?.len();
    Ok(vec![stat("Websites", thousands(n as f64))])
}

// --- time ranges -----------------------------------------------------------------------------

/// The window for a time frame, as Umami's own presets draw it: each "last N" includes the
/// current period. Uses the server's local time zone, as Homarr does.
pub fn time_range<Tz: TimeZone>(frame: &str, now: DateTime<Tz>) -> (i64, i64, &'static str) {
    let tz = now.timezone();
    let day_start = |d: chrono::NaiveDate| {
        tz.from_local_datetime(&d.and_hms_opt(0, 0, 0).unwrap())
            .earliest()
            .map(|t| t.timestamp_millis())
            .unwrap_or(0)
    };
    let today = now.date_naive();
    let end_of_today = day_start(today + Duration::days(1)) - 1;
    match frame {
        "today" => (day_start(today), end_of_today, "hour"),
        "7d" => (day_start(today - Duration::days(7)), end_of_today, "day"),
        "30d" => (day_start(today - Duration::days(30)), end_of_today, "day"),
        "month" | "lastMonth" => {
            let first = today.with_day0(0).unwrap();
            let (start, end) = if frame == "month" {
                (first, first + Months::new(1))
            } else {
                (first - Months::new(1), first)
            };
            (day_start(start), day_start(end) - 1, "day")
        }
        _ => {
            let hour = now
                .with_minute(0)
                .and_then(|t| t.with_second(0))
                .and_then(|t| t.with_nanosecond(0))
                .unwrap();
            (
                (hour.clone() - Duration::hours(24)).timestamp_millis(),
                (hour + Duration::hours(1)).timestamp_millis() - 1,
                "hour",
            )
        }
    }
}

/// Self-hosted Umami sends "YYYY-MM-DD HH:MM:SS" (UTC); Umami Cloud sends ISO 8601.
pub fn parse_date(s: &str) -> Option<i64> {
    if s.contains('T') {
        DateTime::parse_from_rfc3339(s)
            .map(|d| d.timestamp_millis())
            .ok()
            .or_else(|| {
                chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f")
                    .ok()
                    .map(|n| n.and_utc().timestamp_millis())
            })
    } else {
        chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S")
            .ok()
            .map(|n| n.and_utc().timestamp_millis())
    }
}

/// The bucket an event's time falls in, in self-hosted Umami's format.
pub fn bucket(created: &str, unit: &str) -> Option<String> {
    let d = DateTime::<Utc>::from_timestamp_millis(parse_date(created)?)?;
    Some(match unit {
        "hour" => d.format("%Y-%m-%d %H:00:00").to_string(),
        "month" => d.format("%Y-%m-01 00:00:00").to_string(),
        _ => d.format("%Y-%m-%d 00:00:00").to_string(),
    })
}

// --- metrics -------------------------------------------------------------------------------

/// `[{x, y}]`, with a missing `x` (direct traffic) as "".
pub fn map_metrics(v: &Value) -> Vec<Value> {
    v.as_array()
        .into_iter()
        .flatten()
        .map(|m| json!({ "x": m["x"].as_str().unwrap_or(""), "y": num(&m["y"]) }))
        .collect()
}

/// Metrics never fail the widget: an error reads as no data, as in Homarr.
async fn metrics(
    c: &Ctx,
    h: &HeaderMap,
    site: &str,
    range: (i64, i64),
    kind: &str,
    limit: Option<usize>,
) -> Vec<Value> {
    let mut q = vec![
        ("startAt", range.0.to_string()),
        ("endAt", range.1.to_string()),
        ("type", kind.to_string()),
    ];
    if let Some(l) = limit {
        q.push(("limit", l.to_string()));
    }
    match get(c, h, &format!("/websites/{site}/metrics"), &q).await {
        Ok(v) => map_metrics(&v),
        Err(_) => Vec::new(),
    }
}

/// A website id as it goes into `/websites/{id}/…`: kept within one path segment, as Homarr's
/// `encodeIntegrationPathId` does, whether it came from the widget or from Umami's list.
fn website_id(id: &str) -> R<&str> {
    path_id(id, "website id")
}

/// Distinct event names over the last 30 days, sorted. Args: `{ websiteId }`.
async fn event_names(c: Ctx, args: Value) -> R<Value> {
    let site = website_id(args["websiteId"].as_str().unwrap_or_default())?.to_string();
    let h = auth(&c).await?;
    let now = Utc::now().timestamp_millis();
    let m = metrics(
        &c,
        &h,
        &site,
        (now - 30 * 86_400_000, now),
        "event",
        Some(EVENT_NAME_LIMIT),
    )
    .await;
    Ok(json!(names_from_metrics(&m)))
}

pub fn names_from_metrics(m: &[Value]) -> Vec<String> {
    let mut names: Vec<String> = m
        .iter()
        .filter_map(|x| x["x"].as_str())
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect();
    names.sort();
    names.dedup();
    names
}

/// One page of `/events`: either aggregated buckets (done), or raw records to count.
pub enum EventPage {
    Buckets(Vec<Value>),
    Records(Vec<Value>),
    Unknown,
}

pub fn classify_events(v: &Value) -> EventPage {
    let rows = data_array(v);
    match rows.first() {
        None => EventPage::Records(rows),
        Some(f) if f.get("x").is_some() && f.get("y").is_some() => EventPage::Buckets(
            rows.iter()
                .map(|p| json!({ "x": text(&p["x"]), "y": num(&p["y"]) }))
                .collect(),
        ),
        Some(f) if f.get("createdAt").is_some() => EventPage::Records(rows),
        _ => EventPage::Unknown,
    }
}

pub fn count_records(rows: &[Value], event: &str, unit: &str, buckets: &mut BTreeMap<String, f64>) {
    for r in rows {
        if r["eventType"].as_i64() != Some(CUSTOM_EVENT_TYPE)
            || r["eventName"].as_str() != Some(event)
        {
            continue;
        }
        if let Some(b) = r["createdAt"].as_str().and_then(|s| bucket(s, unit)) {
            *buckets.entry(b).or_default() += 1.0;
        }
    }
}

/// An event's count per bucket, paging through raw records when the instance doesn't aggregate.
async fn event_series(
    c: &Ctx,
    h: &HeaderMap,
    site: &str,
    range: (i64, i64),
    unit: &str,
    event: &str,
) -> Option<Vec<Value>> {
    let mut buckets = BTreeMap::new();
    let mut previous_first: Option<String> = None;
    for page in 1.. {
        let q = [
            ("startAt", range.0.to_string()),
            ("endAt", range.1.to_string()),
            ("unit", unit.to_string()),
            ("timezone", "UTC".to_string()),
            ("event", event.to_string()),
            ("eventName", event.to_string()),
            ("page", page.to_string()),
            ("pageSize", EVENT_PAGE_SIZE.to_string()),
        ];
        let v = get(c, h, &format!("/websites/{site}/events"), &q)
            .await
            .ok()?;
        match classify_events(&v) {
            EventPage::Buckets(points) => {
                return if points.is_empty() {
                    None
                } else {
                    Some(points)
                };
            }
            EventPage::Unknown => return None,
            EventPage::Records(rows) => {
                if rows.is_empty() || page > EVENT_PAGE_MAX {
                    break;
                }
                let first = rows[0]["id"].as_str().map(String::from).or_else(|| {
                    rows[0]["createdAt"]
                        .as_str()
                        .map(|t| format!("{}@{t}", text(&rows[0]["sessionId"])))
                });
                // Some instances ignore paging and send the first page again.
                if page > 1 && first.is_some() && first == previous_first {
                    break;
                }
                previous_first = first;
                count_records(&rows, event, unit, &mut buckets);
                if rows.len() < EVENT_PAGE_SIZE {
                    break;
                }
            }
        }
    }
    if buckets.is_empty() {
        return None;
    }
    Some(
        buckets
            .into_iter()
            .map(|(x, y)| json!({ "x": x, "y": y }))
            .collect(),
    )
}

// --- the widget's data -----------------------------------------------------------------------

/// The stats header and chart: totals and per-bucket visitors (and one event's counts).
pub fn visitor_stats(
    website: &Value,
    frame: &str,
    stats: &Value,
    pageviews: &Value,
    event: Option<(&str, &[Value], Option<&[Value]>)>,
) -> Value {
    let visits = num(&stats["visits"]);
    let event_counts: Option<BTreeMap<i64, f64>> = event.and_then(|(_, _, s)| s).map(|s| {
        s.iter()
            .filter_map(|p| Some((parse_date(p["x"].as_str()?)?, num(&p["y"]))))
            .collect()
    });
    let has_series = event.is_some_and(|(_, _, s)| s.is_some());
    let points: Vec<Value> = pageviews["sessions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| {
            let x = text(&p["x"]);
            let mut o = json!({ "timestamp": x, "visitors": num(&p["y"]) });
            if has_series {
                let n = parse_date(&x)
                    .and_then(|t| event_counts.as_ref()?.get(&t).copied())
                    .unwrap_or(0.0);
                o["events"] = json!(n);
            }
            o
        })
        .collect();
    let event_count = event.map(|(name, m, _)| {
        m.iter()
            .find(|i| i["x"] == name)
            .map(|i| num(&i["y"]))
            .unwrap_or(0.0)
    });
    json!({
        "domain": website["domain"],
        "websiteName": website["name"],
        "websiteId": website["id"],
        "totalVisitors": num(&stats["visitors"]),
        "totalPageviews": num(&stats["pageviews"]),
        "totalVisits": visits,
        "bounceRate": if visits > 0.0 { (num(&stats["bounces"]) / visits * 100.0).round() } else { 0.0 },
        "avgDuration": if visits > 0.0 { (num(&stats["totaltime"]) / visits).round() } else { 0.0 },
        "dataPoints": points,
        "timeFrame": frame,
        "eventCount": event_count,
    })
}

/// Pick the website by ID, or else by name or domain (the option is free text in Hearth).
pub fn find_website<'a>(sites: &'a [Value], wanted: &str) -> Option<&'a Value> {
    let w = wanted.trim();
    sites.iter().find(|s| s["id"] == w).or_else(|| {
        let l = w.to_lowercase();
        sites.iter().find(|s| {
            text(&s["name"]).to_lowercase() == l || text(&s["domain"]).to_lowercase() == l
        })
    })
}

/// Everything the widget shows, in one call. Args: `{ websiteId, timeFrame, viewMode, eventName,
/// eventNames, topCount, tops }` (`tops`: also load top pages and referrers). Without a website
/// (or an unknown one) it returns `{ websites }` so the widget can list them.
async fn widget(c: Ctx, args: Value) -> R<Value> {
    let h = auth(&c).await?;
    let sites = websites(&c, &h).await?;
    let wanted = args["websiteId"].as_str().unwrap_or("");
    let Some(site) = find_website(&sites, wanted).cloned() else {
        return Ok(json!({ "websites": sites, "unknownWebsite": !wanted.trim().is_empty() }));
    };
    let id = text(&site["id"]);
    website_id(&id)?;
    let frame = args["timeFrame"]
        .as_str()
        .filter(|f| TIME_FRAMES.contains(f))
        .unwrap_or("24h");
    let view = args["viewMode"].as_str().unwrap_or("chart");
    let event = args["eventName"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && view == "chart");
    let event_list: Vec<String> = if view == "events" {
        let mut v: Vec<String> = args["eventNames"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect();
        v.sort();
        v.dedup();
        v
    } else {
        Vec::new()
    };
    let top = (num(&args["topCount"]) as usize).clamp(1, 500);
    let tops = args["tops"].as_bool().unwrap_or(false);
    let (start, end, unit) = time_range(frame, Local::now());
    let range = (start, end);

    let range_q = [("startAt", start.to_string()), ("endAt", end.to_string())];
    let pv_q = [
        ("startAt", start.to_string()),
        ("endAt", end.to_string()),
        ("unit", unit.to_string()),
        ("timezone", "UTC".to_string()),
    ];
    let (stats_path, pageviews_path) = (
        format!("/websites/{id}/stats"),
        format!("/websites/{id}/pageviews"),
    );
    let (stats, pageviews, event_metrics, event_one, active, pages, referrers) = tokio::join!(
        get(&c, &h, &stats_path, &range_q),
        get(&c, &h, &pageviews_path, &pv_q),
        async {
            match event {
                Some(_) => Some(metrics(&c, &h, &id, range, "event", None).await),
                None => None,
            }
        },
        async {
            match event {
                Some(e) => event_series(&c, &h, &id, range, unit, e).await,
                None => None,
            }
        },
        async {
            get(&c, &h, &format!("/websites/{id}/active"), &[])
                .await
                .map(|v| num(&v["visitors"]))
                .unwrap_or(0.0)
        },
        async {
            if tops || view == "topPages" {
                Some(metrics(&c, &h, &id, range, "path", Some(top)).await)
            } else {
                None
            }
        },
        async {
            if tops || view == "topReferrers" {
                Some(metrics(&c, &h, &id, range, "referrer", Some(top)).await)
            } else {
                None
            }
        },
    );
    let (stats, pageviews) = (stats?, pageviews?);
    let mut series = Vec::new();
    for chunk in event_list.chunks(EVENT_SERIES_CONCURRENCY) {
        let got = join_all(
            chunk
                .iter()
                .map(|e| event_series(&c, &h, &id, range, unit, e)),
        )
        .await;
        for (e, points) in chunk.iter().zip(got) {
            series.push(json!({ "eventName": e, "dataPoints": points.unwrap_or_default() }));
        }
    }
    let event_arg = event.map(|e| {
        (
            e,
            event_metrics.as_deref().unwrap_or(&[]),
            event_one.as_deref(),
        )
    });
    Ok(json!({
        "visitorStats": visitor_stats(&site, frame, &stats, &pageviews, event_arg),
        "activeVisitors": active,
        "eventSeries": if view == "events" { json!(series) } else { Value::Null },
        "topPages": pages,
        "topReferrers": referrers,
    }))
}

/// Authenticate a Custom API request as this adapter does its own.
fn http_auth(c: Ctx, req: reqwest::RequestBuilder) -> BoxFut<reqwest::RequestBuilder> {
    Box::pin(async move { Ok(req.headers(auth(&c).await?)) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::FixedOffset;

    #[test]
    fn websites_in_both_envelopes() {
        let self_hosted =
            json!([{ "id": "a", "name": "Blog", "domain": "blog.example.com", "extra": 1 }]);
        let cloud = json!({ "data": [{ "id": "a", "name": "Blog", "domain": "blog.example.com" }], "count": 1 });
        assert_eq!(
            data_array(&self_hosted)
                .iter()
                .map(map_website)
                .collect::<Vec<_>>(),
            data_array(&cloud)
                .iter()
                .map(map_website)
                .collect::<Vec<_>>()
        );
        let sites = vec![map_website(&self_hosted[0])];
        assert!(find_website(&sites, "a").is_some());
        assert!(find_website(&sites, " blog.EXAMPLE.com").is_some());
        assert!(find_website(&sites, "nope").is_none());
    }

    #[test]
    fn website_ids_stay_in_one_path_segment() {
        // Umami's website ids are UUIDs.
        let id = "02d89813-7a72-41e1-87f0-8d668f85008b";
        assert_eq!(website_id(id).unwrap(), id);
        // An id from the widget or from Umami's list can't reach another endpoint.
        for bad in ["", "../users", "a/active", "a?x=1", "a#b", "a%2F..", "a.b"] {
            assert!(website_id(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn event_names_sorted_without_blanks() {
        // From Homarr's umami-integration.spec.ts.
        let m = map_metrics(
            &json!([{ "x": "signup", "y": 12 }, { "x": "purchase", "y": 3 }, { "x": "signup", "y": 1 }]),
        );
        assert_eq!(names_from_metrics(&m), vec!["purchase", "signup"]);
        let m = map_metrics(
            &json!([{ "x": "beta", "y": 1 }, { "x": null, "y": 5 }, { "x": "alpha", "y": 2 }]),
        );
        assert_eq!(names_from_metrics(&m), vec!["alpha", "beta"]);
        assert_eq!(m[1]["x"], "");
    }

    #[test]
    fn counts_raw_event_records_per_hour() {
        let raw = |i: usize, name: &str, hour: u32| json!({ "id": format!("event-{i}"), "sessionId": format!("s{i}"), "eventType": 2, "eventName": name, "createdAt": format!("2026-08-09T{hour:02}:30:00.000Z") });
        let page = json!({ "data": [raw(1, "signup", 10), raw(2, "signup", 10), raw(3, "signup", 11), raw(4, "other", 11)] });
        let EventPage::Records(rows) = classify_events(&page) else {
            panic!("expected records")
        };
        let mut b = BTreeMap::new();
        count_records(&rows, "signup", "hour", &mut b);
        assert_eq!(b.get("2026-08-09 10:00:00"), Some(&2.0));
        assert_eq!(b.get("2026-08-09 11:00:00"), Some(&1.0));
        let agg = json!([{ "x": "2026-08-09 10:00:00", "y": 4 }]);
        assert!(matches!(classify_events(&agg), EventPage::Buckets(p) if p.len() == 1));
    }

    #[test]
    fn dates_from_both_hostings_join() {
        assert_eq!(
            parse_date("2026-08-09 10:00:00"),
            parse_date("2026-08-09T10:00:00Z")
        );
        assert_eq!(
            bucket("2026-08-09T10:59:00Z", "day").unwrap(),
            "2026-08-09 00:00:00"
        );
    }

    #[test]
    fn stats_and_chart() {
        let site = json!({ "id": "a", "name": "Blog", "domain": "blog.example.com" });
        let stats = json!({ "pageviews": 50, "visitors": 20, "visits": 25, "bounces": 10, "totaltime": 1000 });
        let pv = json!({ "pageviews": [], "sessions": [{ "x": "2026-08-09 10:00:00", "y": 3 }, { "x": "2026-08-09 11:00:00", "y": 4 }] });
        let metrics = vec![json!({ "x": "signup", "y": 7 })];
        let series = vec![json!({ "x": "2026-08-09T10:00:00Z", "y": 2 })];
        let v = visitor_stats(
            &site,
            "24h",
            &stats,
            &pv,
            Some(("signup", &metrics, Some(&series))),
        );
        assert_eq!(v["bounceRate"], 40.0);
        assert_eq!(v["avgDuration"], 40.0);
        assert_eq!(v["eventCount"], 7.0);
        assert_eq!(v["dataPoints"][0]["events"], 2.0);
        assert_eq!(v["dataPoints"][1]["events"], 0.0);
        let v = visitor_stats(&site, "24h", &stats, &pv, None);
        assert!(v["dataPoints"][0].get("events").is_none() && v["eventCount"].is_null());
    }

    #[test]
    fn ranges_match_umami_presets() {
        let tz = FixedOffset::east_opt(0).unwrap();
        let now = tz.with_ymd_and_hms(2026, 3, 15, 13, 20, 0).unwrap();
        let ms = |y, m, d, h| {
            tz.with_ymd_and_hms(y, m, d, h, 0, 0)
                .unwrap()
                .timestamp_millis()
        };
        assert_eq!(
            time_range("24h", now),
            (ms(2026, 3, 14, 13), ms(2026, 3, 15, 14) - 1, "hour")
        );
        assert_eq!(
            time_range("today", now),
            (ms(2026, 3, 15, 0), ms(2026, 3, 16, 0) - 1, "hour")
        );
        assert_eq!(time_range("7d", now).0, ms(2026, 3, 8, 0));
        assert_eq!(
            time_range("month", now),
            (ms(2026, 3, 1, 0), ms(2026, 4, 1, 0) - 1, "day")
        );
        assert_eq!(
            time_range("lastMonth", now),
            (ms(2026, 2, 1, 0), ms(2026, 3, 1, 0) - 1, "day")
        );
    }
}
