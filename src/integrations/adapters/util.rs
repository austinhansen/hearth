//! Small helpers shared by adapters.

use serde_json::Value;

use crate::integrations::{Ctx, Error, R, Stat, SystemHealthMonitoring, metric};

/// A number from JSON that may be an integer, a float, or a numeric string.
pub fn num(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(0.0),
        Value::String(s) => s.trim().parse().unwrap_or(0.0),
        Value::Bool(b) => f64::from(u8::from(*b)),
        _ => 0.0,
    }
}

/// A number from JSON (or a numeric string), or None when it isn't there.
pub fn opt_num(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
    .filter(|n: &f64| n.is_finite())
}

pub fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

pub fn opt_text(v: &Value) -> Option<String> {
    v.as_str().filter(|s| !s.is_empty()).map(str::to_string)
}

/// Parse an RFC 3339 / ISO 8601 date, as most APIs send them.
pub fn date(v: &Value) -> Option<chrono::DateTime<chrono::Utc>> {
    let s = v.as_str()?;
    chrono::DateTime::parse_from_rfc3339(s)
        .map(|d| d.with_timezone(&chrono::Utc))
        .ok()
        .or_else(|| {
            chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f")
                .ok()
                .map(|n| n.and_utc())
        })
        .or_else(|| {
            chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d")
                .ok()
                .and_then(|d| d.and_hms_opt(0, 0, 0))
                .map(|n| n.and_utc())
        })
}

pub fn unix(secs: f64) -> Option<chrono::DateTime<chrono::Utc>> {
    chrono::DateTime::from_timestamp(secs as i64, 0)
}

/// Thousands separators for headline numbers.
pub fn thousands(n: f64) -> String {
    let neg = n < 0.0;
    let s = (n.abs().round() as u64).to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if neg { format!("-{out}") } else { out }
}

pub fn bytes(n: f64) -> String {
    let units = ["B", "KB", "MB", "GB", "TB", "PB"];
    let mut v = n;
    let mut i = 0;
    while v >= 1024.0 && i < units.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 || v >= 100.0 {
        format!("{v:.0} {}", units[i])
    } else {
        format!("{v:.1} {}", units[i])
    }
}

/// GET a path with an `X-Api-Key` header (the *arr family, Overseerr, …) and parse JSON.
pub async fn get_with_key(c: &Ctx, path: &str, query: &[(&str, String)]) -> R<Value> {
    let key = c.secret("apiKey")?;
    c.json(c.get(path).header("X-Api-Key", key).query(query))
        .await
}

/// An identifier that goes into a URL path (Homarr's `integrationPathIdSchema`): letters,
/// digits, `-` and `_` only, so it stays within one path segment. `what` names it in the
/// error, e.g. "note id".
pub fn path_id<'a>(id: &'a str, what: &str) -> R<&'a str> {
    if id.is_empty()
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(Error::Other(format!("That {what} isn't valid.")));
    }
    Ok(id)
}

pub fn expect_array(v: Value, what: &str) -> R<Vec<Value>> {
    match v {
        Value::Array(a) => Ok(a),
        _ => Err(Error::Parse(format!("expected a list of {what}"))),
    }
}

/// Homarr's stats metrics for the system health integrations (Dash., Glances,
/// OpenMediaVault, Synology, TrueNAS, Unraid), from their system info. None of them report
/// network speeds here, so those two are null, as in Homarr when `network` is missing.
/// Readings the integration didn't send are null too.
pub fn system_stats(s: &SystemHealthMonitoring) -> Vec<Stat> {
    let percent = s.memory().map(|(used, total)| used / total * 100.0);
    vec![
        metric("cpu", "CPU", "percent", s.cpu_utilization),
        metric("memoryUsed", "Memory used", "bytes", s.mem_used_in_bytes),
        metric(
            "memoryAvailable",
            "Memory available",
            "bytes",
            s.mem_available_in_bytes,
        ),
        metric("memoryPercent", "Memory", "percent", percent),
        metric("networkDown", "Network download", "bytesPerSecond", None),
        metric("networkUp", "Network upload", "bytesPerSecond", None),
        metric("cpuTemp", "CPU temperature", "celsius", s.cpu_temp),
        metric("uptime", "Uptime", "seconds", s.uptime),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_ids_stay_in_one_segment() {
        for ok in ["abc", "a1-B2_c3", "0e7f6a3c-1d2b-4c5e-9f00-123456789abc"] {
            assert_eq!(path_id(ok, "website id").unwrap(), ok);
        }
        for bad in ["", "../admin", "a/b", "a?b=1", "a%2Fb", "a b", "a.b", "ä"] {
            assert!(path_id(bad, "website id").is_err(), "{bad}");
        }
    }

    #[test]
    fn system_stats_follow_homarr() {
        let s = SystemHealthMonitoring {
            cpu_utilization: Some(12.5),
            mem_used_in_bytes: Some(3.0),
            mem_available_in_bytes: Some(1.0),
            uptime: Some(90.0),
            cpu_temp: Some(48.0),
            ..Default::default()
        };
        let stats = system_stats(&s);
        let keys: Vec<&str> = stats.iter().map(|m| m.key.as_str()).collect();
        assert_eq!(
            keys,
            [
                "cpu",
                "memoryUsed",
                "memoryAvailable",
                "memoryPercent",
                "networkDown",
                "networkUp",
                "cpuTemp",
                "uptime"
            ]
        );
        assert_eq!(stats[3].raw, Some(serde_json::json!(75.0)));
        assert_eq!(stats[3].label, "Memory");
        assert_eq!(stats[4].raw, Some(Value::Null));
        assert_eq!(stats[7].unit, "seconds");

        // No memory reported: the percentage is unknown, not a division by zero.
        let empty = system_stats(&SystemHealthMonitoring::default());
        assert_eq!(empty[3].raw, Some(Value::Null));
        assert_eq!(empty[6].raw, Some(Value::Null));
        // Readings that weren't received stay unknown rather than 0.
        for i in [0, 1, 2, 7] {
            assert_eq!(empty[i].raw, Some(Value::Null));
        }
    }

    #[test]
    fn formats() {
        assert_eq!(thousands(1234567.0), "1,234,567");
        assert_eq!(bytes(1536.0), "1.5 KB");
        assert_eq!(num(&serde_json::json!("12.5")), 12.5);
        assert_eq!(opt_num(&serde_json::json!(" 7 ")), Some(7.0));
        assert_eq!(opt_num(&serde_json::json!(0)), Some(0.0));
        assert_eq!(opt_num(&Value::Null), None);
        assert_eq!(opt_num(&serde_json::json!("n/a")), None);
        assert!(date(&serde_json::json!("2026-01-02T03:04:05Z")).is_some());
        assert!(date(&serde_json::json!("2026-01-02")).is_some());
    }
}
