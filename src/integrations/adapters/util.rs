//! Small helpers shared by adapters.

use serde_json::Value;

use crate::integrations::{Ctx, Error, R};

/// A number from JSON that may be an integer, a float, or a numeric string.
pub fn num(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(0.0),
        Value::String(s) => s.trim().parse().unwrap_or(0.0),
        Value::Bool(b) => f64::from(u8::from(*b)),
        _ => 0.0,
    }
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

pub fn expect_array(v: Value, what: &str) -> R<Vec<Value>> {
    match v {
        Value::Array(a) => Ok(a),
        _ => Err(Error::Parse(format!("expected a list of {what}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(thousands(1234567.0), "1,234,567");
        assert_eq!(bytes(1536.0), "1.5 KB");
        assert_eq!(num(&serde_json::json!("12.5")), 12.5);
        assert!(date(&serde_json::json!("2026-01-02T03:04:05Z")).is_some());
        assert!(date(&serde_json::json!("2026-01-02")).is_some());
    }
}
