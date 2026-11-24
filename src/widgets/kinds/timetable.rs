//! The "timetable" widget: the next departures from a Swiss public-transport stop, from
//! search.ch's timetable API (as Homarr does). No integration needed.
//!
//! Homarr picks the station from a search-as-you-type list; Hearth's settings take the
//! station's name (or its search.ch id) and resolve it with the same completion endpoint.
//! A custom base URL must resolve to public addresses only, and the request is pinned to the
//! addresses that were checked, so DNS can't point it at the local network afterwards.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Datelike, NaiveDate, NaiveDateTime, TimeZone, Utc, Weekday};
use serde_json::{Value, json};

use crate::integrations::{self, Error};
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef};

pub const DEFAULT_BASE_URL: &str = "https://search.ch";
const MAX_RESPONSE_BYTES: usize = 512 * 1024;
const MAX_STATIONS: usize = 100;
const LIMIT: usize = 50;
const STATION_TYPES: &[&str] = &[
    "bus",
    "tram",
    "train",
    "ship",
    "cablecar",
    "funicular",
    "chairlift",
];

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("timetable", "Timetable", "clock")
            .describe("The next departures from a public-transport stop in Switzerland.")
            .size(1, 1)
            .refresh(60)
            .opt(Opt::text("baseUrl", "Search.ch address", DEFAULT_BASE_URL).help("A custom address must resolve to a public IP address. Private and local hosts are refused."))
            .opt(Opt::text("station", "Station", "").help("The stop's name, like Bern or Zürich HB.")),
    );
    r.data.insert("timetable", |c| Box::pin(data(c)));
}

// --- the base URL ------------------------------------------------------------------------------

pub fn normalize_base_url(raw: &str) -> Result<String, String> {
    let raw = raw.trim();
    if raw.len() > 2048 {
        return Err("The timetable address is too long.".into());
    }
    let url = reqwest::Url::parse(raw)
        .map_err(|_| "The timetable address isn't a valid URL.".to_string())?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("The timetable address must start with http:// or https://.".into());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("The timetable address must not contain a username or password.".into());
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err("The timetable address must not contain a query or fragment.".into());
    }
    Ok(url.as_str().trim_end_matches('/').to_string())
}

/// Addresses no public timetable service lives at (Homarr's block list).
pub fn is_blocked(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, c, _] = v4.octets();
            a == 0
                || a == 10
                || (a == 100 && (64..128).contains(&b))
                || a == 127
                || (a == 169 && b == 254)
                || (a == 172 && (16..32).contains(&b))
                || (a == 192 && b == 0 && c == 0)
                || (a == 192 && b == 0 && c == 2)
                || (a == 192 && b == 88 && c == 99)
                || (a == 192 && b == 168)
                || (a == 198 && (b == 18 || b == 19))
                || (a == 198 && b == 51 && c == 100)
                || (a == 203 && b == 0 && c == 113)
                || a >= 224
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_blocked(IpAddr::V4(v4));
            }
            let s = v6.segments();
            v6.is_unspecified()
                || v6.is_loopback()
                || (s[0..6] == [0, 0, 0, 0, 0, 0])
                || (s[0] == 0x64 && s[1] == 0xff9b)
                || (s[0] == 0x100 && s[1..4] == [0, 0, 0])
                || (s[0] == 0x2001 && s[1] < 0x200)
                || (s[0] == 0x2001 && s[1] == 0xdb8)
                || s[0] == 0x2002
                || (s[0] & 0xfe00) == 0xfc00
                || (s[0] & 0xffc0) == 0xfe80
                || (s[0] & 0xffc0) == 0xfec0
                || (s[0] & 0xff00) == 0xff00
        }
    }
}

fn is_internal_name(host: &str) -> bool {
    !host.contains('.')
        || host == "localhost"
        || [".localhost", ".local", ".internal", ".lan", ".home.arpa"]
            .iter()
            .any(|s| host.ends_with(s))
}

/// The HTTP client for a base URL: the shared one for search.ch, or one pinned to vetted
/// public addresses for anything else.
async fn client_for(c: &WidgetCtx, base: &str) -> Result<reqwest::Client, String> {
    if base == DEFAULT_BASE_URL {
        return Ok(c.st.client.clone());
    }
    let url = reqwest::Url::parse(base).map_err(|e| e.to_string())?;
    let host = url
        .host_str()
        .unwrap_or("")
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.')
        .to_lowercase();
    let port = url.port_or_known_default().unwrap_or(443);
    let addrs: Vec<SocketAddr> = match host.parse::<IpAddr>() {
        Ok(ip) => vec![SocketAddr::new(ip, port)],
        Err(_) => {
            if is_internal_name(&host) {
                return Err("The timetable address must use a public host.".into());
            }
            tokio::net::lookup_host((host.as_str(), port))
                .await
                .map_err(|_| "The timetable address's host could not be found.".to_string())?
                .collect()
        }
    };
    if addrs.is_empty() || addrs.iter().any(|a| is_blocked(a.ip())) {
        return Err(
            "The timetable address must not point at a private or internal address.".into(),
        );
    }
    reqwest::Client::builder()
        .user_agent(concat!("Hearth/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .resolve_to_addrs(&host, &addrs)
        .build()
        .map_err(|e| e.to_string())
}

async fn get_json(client: &reqwest::Client, url: String) -> integrations::R<Value> {
    let res = integrations::send(client.get(url)).await?;
    let bytes = res.bytes().await?;
    if bytes.len() > MAX_RESPONSE_BYTES {
        return Err(Error::Parse(format!(
            "the answer is larger than {MAX_RESPONSE_BYTES} bytes"
        )));
    }
    Ok(serde_json::from_slice(&bytes)?)
}

// --- Swiss local time --------------------------------------------------------------------------

fn last_sunday(year: i32, month: u32) -> NaiveDate {
    let mut d = NaiveDate::from_ymd_opt(year, month + 1, 1)
        .unwrap()
        .pred_opt()
        .unwrap();
    while d.weekday() != Weekday::Sun {
        d = d.pred_opt().unwrap();
    }
    d
}

/// Zurich's offset from UTC at an instant: CET, or CEST between the last Sundays of March and
/// October (01:00 UTC both).
pub fn zurich_offset(at: DateTime<Utc>) -> chrono::FixedOffset {
    let y = at.year();
    let start = last_sunday(y, 3).and_hms_opt(1, 0, 0).unwrap().and_utc();
    let end = last_sunday(y, 10).and_hms_opt(1, 0, 0).unwrap().and_utc();
    let hours = if at >= start && at < end { 2 } else { 1 };
    chrono::FixedOffset::east_opt(hours * 3600).unwrap()
}

/// A Zurich wall-clock time ("2026-01-02 13:05:00") as UTC.
pub fn zurich_to_utc(s: &str) -> Option<DateTime<Utc>> {
    let naive = NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S")
        .or_else(|_| NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S"))
        .ok()?;
    // Guess with standard time, then correct with the offset in force at that instant.
    let guess = naive.and_utc() - chrono::Duration::hours(1);
    let offset = zurich_offset(guess);
    offset
        .from_local_datetime(&naive)
        .single()
        .map(|d| d.with_timezone(&Utc))
}

// --- parsing -----------------------------------------------------------------------------------

/// Stations from the completion endpoint, only stop types Homarr supports, with ids.
pub fn parse_stations(v: &Value) -> Result<Vec<(String, String)>, String> {
    let list = v.as_array().ok_or("search.ch sent something unexpected.")?;
    Ok(list
        .iter()
        .take(MAX_STATIONS)
        .filter(|s| {
            s["iconclass"]
                .as_str()
                .is_some_and(|c| STATION_TYPES.iter().any(|t| c.ends_with(t)))
        })
        .filter_map(|s| {
            Some((
                s["id"].as_str()?.to_string(),
                s["label"].as_str()?.to_string(),
            ))
        })
        .collect())
}

pub fn parse_board(v: &Value, limit: usize) -> Result<Vec<Value>, String> {
    let list = v["connections"]
        .as_array()
        .ok_or("search.ch sent no departures.")?;
    list.iter()
        .take(limit)
        .map(|c| {
            let time = c["time"].as_str().and_then(zurich_to_utc).ok_or("search.ch sent a departure without a time.")?;
            let color = c["color"].as_str().unwrap_or("").split('~').next().unwrap_or("");
            let line = c["line"].as_str().map(|l| json!({ "name": l, "color": if color.is_empty() { Value::Null } else { format!("#{color}").into() } }));
            let delay = c["dep_delay"].as_str().and_then(|d| d.trim().trim_start_matches('+').parse::<i64>().ok()).unwrap_or(0);
            let platform = c["track"].as_str().filter(|t| !t.is_empty()).map(|t| json!({ "name": t.replace('!', ""), "hasChanged": t.contains('!') }));
            Ok(json!({
                "timestamp": time.to_rfc3339(),
                "line": line,
                "location": c["terminal"]["name"].as_str().unwrap_or(""),
                "delay": delay,
                "platform": platform,
            }))
        })
        .collect()
}

fn enc(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

// --- loading -----------------------------------------------------------------------------------

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let base = normalize_base_url(c.opt_str("baseUrl"))?;
    // Homarr stores { value, label }; Hearth takes text. Accept both.
    let station = &c.options["station"];
    let (given_id, given_label) = match station {
        Value::Object(o) => (
            o.get("value")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            o.get("label")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
        ),
        v => (String::new(), v.as_str().unwrap_or("").trim().to_string()),
    };
    if given_id.is_empty() && given_label.is_empty() {
        return Err("No station selected. Enter one in this widget's settings.".into());
    }
    let client = client_for(&c, &base)
        .await
        .map_err(|e| format!("The timetable source is unavailable: {e}"))?;

    let (id, name) = if !given_id.is_empty() {
        (
            given_id,
            if given_label.is_empty() {
                "".into()
            } else {
                given_label
            },
        )
    } else if given_label.bytes().all(|b| b.is_ascii_digit()) {
        (given_label.clone(), given_label)
    } else {
        let url = format!(
            "{base}/timetable/api/completion.json?term={}&show_ids=1&nofavorites=1",
            enc(&given_label)
        );
        let cl = client.clone();
        let v: Value = integrations::cached(
            format!("timetable:stations:{base}:{given_label}"),
            Duration::from_secs(86_400),
            async move { get_json(&cl, url).await },
        )
        .await
        .map_err(|e| format!("Can't search for the station: {e}"))?;
        parse_stations(&v)?
            .into_iter()
            .next()
            .ok_or_else(|| format!("No stop called \u{201c}{given_label}\u{201d} was found."))?
    };

    let now = Utc::now();
    let local = now.with_timezone(&zurich_offset(now));
    let url = format!(
        "{base}/timetable/api/stationboard.json?stop={}&limit={LIMIT}&show_delays=1&show_tracks=1&date={}&time={}",
        enc(&id),
        enc(&local.format("%m/%d/%Y").to_string()),
        enc(&local.format("%H:%M").to_string()),
    );
    let v: Value = integrations::cached(
        format!("timetable:board:{base}:{id}"),
        Duration::from_secs(60),
        async move { get_json(&client, url).await },
    )
    .await
    .map_err(|e| format!("Can't load the departures: {e}"))?;
    let name = if name.is_empty() {
        v["stop"]["name"].as_str().unwrap_or(&id).to_string()
    } else {
        name
    };
    Ok(json!({
        "station": { "id": id, "name": name },
        "timestamp": now.to_rfc3339(),
        "entries": parse_board(&v, LIMIT)?,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_base_urls() {
        assert_eq!(
            normalize_base_url("https://search.ch/").unwrap(),
            "https://search.ch"
        );
        for bad in [
            "file:///etc/passwd",
            "https://user:secret@example.com",
            "https://example.com?redirect=/admin",
        ] {
            assert!(normalize_base_url(bad).is_err(), "{bad}");
        }
        assert!(is_blocked("10.1.2.3".parse().unwrap()));
        assert!(is_blocked("::ffff:192.168.1.1".parse().unwrap()));
        assert!(is_blocked("fd00::1".parse().unwrap()));
        assert!(!is_blocked("93.184.216.34".parse().unwrap()));
        assert!(!is_blocked("2606:2800:220:1::1".parse().unwrap()));
        assert!(
            is_internal_name("nas") && is_internal_name("x.lan") && !is_internal_name("search.ch")
        );
    }

    #[test]
    fn converts_swiss_time() {
        // Winter: UTC+1. Summer: UTC+2.
        assert_eq!(
            zurich_to_utc("2026-01-15 08:30:00").unwrap().to_rfc3339(),
            "2026-01-15T07:30:00+00:00"
        );
        assert_eq!(
            zurich_to_utc("2026-07-15 08:30:00").unwrap().to_rfc3339(),
            "2026-07-15T06:30:00+00:00"
        );
    }

    #[test]
    fn parses_stations_and_departures() {
        let s = json!([
            { "id": "8507000", "label": "Bern", "iconclass": "sl-icon-type-train" },
            { "label": "Bern, Bahnhof", "iconclass": "sl-icon-type-bus" },
            { "id": "x", "label": "Bern (address)", "iconclass": "sl-icon-type-adr" }
        ]);
        assert_eq!(
            parse_stations(&s).unwrap(),
            vec![("8507000".to_string(), "Bern".to_string())]
        );

        let b = json!({ "stop": { "name": "Bern" }, "connections": [
            { "time": "2026-01-15 08:30:00", "line": "IC1", "color": "eb0000~fff~", "terminal": { "name": "Zürich HB" }, "track": "7!", "dep_delay": "+2" },
            { "time": "2026-01-15 08:32:00", "color": "", "terminal": { "name": "Thun" } }
        ] });
        let e = parse_board(&b, 10).unwrap();
        assert_eq!(e[0]["line"], json!({ "name": "IC1", "color": "#eb0000" }));
        assert_eq!(e[0]["platform"], json!({ "name": "7", "hasChanged": true }));
        assert_eq!(e[0]["delay"], 2);
        assert_eq!(e[0]["location"], "Zürich HB");
        assert_eq!(e[1]["line"], Value::Null);
        assert_eq!(e[1]["platform"], Value::Null);
        assert_eq!(e[1]["delay"], 0);
    }
}
