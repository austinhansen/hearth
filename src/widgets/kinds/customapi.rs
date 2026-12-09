//! The "customApi" widget: call any path on an integration's API, authenticated the way the
//! integration declares, or as its adapter does for kinds that authenticate themselves
//! (`integrations::authed_request`), and show fields from the answer.
//!
//! Homarr's current custom widget runs JSX templates from separately managed "custom widget
//! definitions". Hearth keeps the idea Homarr's first version had (a request plus a display
//! type) and binds it to an integration instead of storing its own credentials. Like Homarr's
//! integration sources, it answers only people with full access to that integration, since an
//! arbitrary request can read anything the credentials can.

use std::sync::Arc;
use std::time::Duration;

use reqwest::Method;
use serde_json::{Value, json};

use crate::auth;
use crate::integrations::{self, Error, defs};
use crate::permissions::Access;
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef};

const MAX_BODY: usize = 1024 * 1024;
const MAX_ROWS: usize = 200;

pub fn register(r: &mut Registry) {
    let mut def = WidgetDef::new("customApi", "Custom API", "plug")
        .describe("Shows values from any endpoint of an integration's API.")
        .size(3, 2)
        // The renderer refreshes at the chosen interval; this is the fallback.
        .refresh(3600)
        .opt(Opt::text("path", "Path", "/").help("The endpoint on the integration, like /api/v3/system/status. A query string is allowed."))
        .opt(Opt::select("method", "Method", "GET", &[("GET", "GET"), ("POST", "POST")]))
        .opt(Opt::textarea("body", "Request body (JSON)", "").help("Sent with POST requests only."))
        .opt(Opt::select(
            "displayType",
            "Show as",
            "singleValue",
            &[("singleValue", "A single value"), ("fields", "Fields"), ("list", "A list"), ("table", "A table"), ("json", "The raw answer")],
        ))
        .opt(Opt::text("dataPath", "Data path", "").help("Where the value (or the object, or the list) is in the answer, like data.items or stats.0.count. Empty uses the whole answer."))
        .opt(Opt::multi_text("fields", "Fields").help("One per line as Label=path, like Version=version. For lists and tables, paths are relative to each entry; the first field is a list entry's title."))
        .opt(Opt::text("label", "Label", "").help("Shown under a single value."))
        .opt(Opt::text("unit", "Unit", "").help("Shown after a single value, like ms or %."))
        .opt(Opt::slider("refreshInterval", "Refresh interval (seconds)", 30.0, 1.0, 3600.0, 1.0));
    def.integrations = defs::DEFS
        .iter()
        .filter(|d| integrations::http_capable(d.kind) && d.kind != "mock")
        .map(|d| d.kind)
        .collect();
    def.integrations_required = true;
    def.max_integrations = Some(1);
    r.add(def);
    r.data.insert("customApi", |c| Box::pin(data(c)));
}

/// A path on the integration: relative, without a scheme, fragment or `..` segments.
pub fn check_path(p: &str) -> Result<String, String> {
    let p = p.trim();
    let p = if p.is_empty() { "/" } else { p };
    let path_part = p.split('?').next().unwrap_or("");
    let bad = !p.starts_with('/')
        || p.starts_with("//")
        || p.contains('#')
        || p.contains('\\')
        || p.chars().any(char::is_control)
        || path_part
            .split('/')
            .any(|s| s == ".." || s.eq_ignore_ascii_case("%2e%2e"));
    if bad {
        return Err(
            "The path must start with / and stay on the integration (no .., # or full addresses)."
                .into(),
        );
    }
    Ok(p.to_string())
}

/// Follow a dot path (`data.items.0.name`, `data.items[0].name`) into JSON.
pub fn pick<'a>(v: &'a Value, path: &str) -> &'a Value {
    let path = path.trim();
    if path.is_empty() || path == "$" || path == "." {
        return v;
    }
    let normalized = path
        .trim_start_matches("$.")
        .replace('[', ".")
        .replace(']', "");
    normalized
        .split('.')
        .filter(|s| !s.is_empty())
        .fold(v, |cur, key| match cur {
            Value::Array(a) => key
                .parse::<usize>()
                .ok()
                .and_then(|i| a.get(i))
                .unwrap_or(&Value::Null),
            Value::Object(o) => o.get(key).unwrap_or(&Value::Null),
            _ => &Value::Null,
        })
}

/// `Label=path` entries (a bare path is its own label).
pub fn parse_fields(v: &Value) -> Vec<(String, String)> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(|s| match s.split_once('=') {
            Some((label, path)) => (label.trim().to_string(), path.trim().to_string()),
            None => (s.trim().to_string(), s.trim().to_string()),
        })
        .collect()
}

/// A value for display: strings as they are, numbers and booleans as text, the rest as JSON.
fn show(v: &Value) -> Value {
    match v {
        Value::Null => Value::Null,
        Value::String(_) | Value::Number(_) | Value::Bool(_) => v.clone(),
        other => Value::String(other.to_string().chars().take(500).collect()),
    }
}

/// What the renderer needs for the chosen display type, picked out of the answer.
pub fn shape(display: &str, answer: &Value, data_path: &str, fields: &[(String, String)]) -> Value {
    let data = pick(answer, data_path);
    match display {
        "fields" => {
            let rows: Vec<Value> = if fields.is_empty() {
                data.as_object()
                    .into_iter()
                    .flatten()
                    .take(MAX_ROWS)
                    .map(|(k, v)| json!({ "label": k, "value": show(v) }))
                    .collect()
            } else {
                fields
                    .iter()
                    .map(|(label, path)| json!({ "label": label, "value": show(pick(data, path)) }))
                    .collect()
            };
            json!({ "displayType": "fields", "fields": rows })
        }
        "list" | "table" => {
            let Some(items) = data.as_array() else {
                return json!({ "displayType": display, "error": "The data path doesn't lead to a list." });
            };
            let columns: Vec<(String, String)> = if fields.is_empty() {
                // Without fields, use the keys of the first entry (or the entries themselves).
                items.first().and_then(Value::as_object).map_or_else(
                    || vec![("Value".to_string(), String::new())],
                    |o| o.keys().take(8).map(|k| (k.clone(), k.clone())).collect(),
                )
            } else {
                fields.to_vec()
            };
            let rows: Vec<Value> = items
                .iter()
                .take(MAX_ROWS)
                .map(|it| Value::Array(columns.iter().map(|(_, p)| show(pick(it, p))).collect()))
                .collect();
            json!({
                "displayType": display,
                "columns": columns.iter().map(|(l, _)| l.clone()).collect::<Vec<_>>(),
                "rows": rows,
                "total": items.len(),
            })
        }
        "json" => {
            json!({ "displayType": "json", "raw": serde_json::to_string_pretty(data).unwrap_or_default().chars().take(20_000).collect::<String>() })
        }
        _ => json!({ "displayType": "singleValue", "value": show(data) }),
    }
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let a = c
        .integrations
        .first()
        .ok_or("Choose an integration in this widget's settings.")?;
    let access = auth::integration_access(&c.st.pool, &c.viewer, &a.id)
        .await
        .map_err(|e| e.to_string())?;
    if access != Some(Access::Full) {
        return Err(
            "Only people with full access to this integration can see its custom API data.".into(),
        );
    }
    let path = check_path(c.opt_str("path"))?;
    let method = if c.opt_str("method") == "POST" {
        Method::POST
    } else {
        Method::GET
    };
    let body = c.opt_str("body").trim().to_string();
    let body: Option<Value> = if method == Method::POST && !body.is_empty() {
        Some(
            serde_json::from_str(&body)
                .map_err(|e| format!("The request body isn't valid JSON: {e}"))?,
        )
    } else {
        None
    };
    let ttl = Duration::from_secs(c.opt_f64("refreshInterval").clamp(1.0, 3600.0) as u64);
    let ctx = a.ctx.clone();
    let key = format!(
        "{}:customApi:{method}:{path}:{}",
        a.id,
        body.as_ref().map(Value::to_string).unwrap_or_default()
    );
    let answer: Value = integrations::cached(key, ttl, async move {
        let mut req = integrations::authed_request(&ctx, method, &path).await?;
        if let Some(b) = &body {
            req = req.json(b);
        }
        let res = integrations::send(req).await?;
        let bytes = res.bytes().await?;
        if bytes.len() > MAX_BODY {
            return Err(Error::Parse("the answer is larger than 1 MB".into()));
        }
        // Not every endpoint answers JSON; show text as a single string.
        Ok(serde_json::from_slice(&bytes).unwrap_or_else(|_| {
            Value::String(
                String::from_utf8_lossy(&bytes)
                    .chars()
                    .take(20_000)
                    .collect(),
            )
        }))
    })
    .await
    .map_err(|e| e.to_string())?;
    let fields = parse_fields(&c.options["fields"]);
    Ok(shape(
        c.opt_str("displayType"),
        &answer,
        c.opt_str("dataPath"),
        &fields,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer() -> Value {
        json!({ "version": "4.0.1", "stats": [{ "count": 12 }], "items": [
            { "name": "a", "size": 1, "tags": ["x"] },
            { "name": "b", "size": 2 }
        ] })
    }

    #[test]
    fn accepts_integrations_whose_adapter_authenticates() {
        let def = crate::widgets::REGISTRY.def("customApi").unwrap();
        let has = |k: &str| def.integrations.contains(&k);
        for kind in [
            "sonarr",
            "radarr",
            "jellyfin",
            "homeAssistant",
            "proxmox",
            "piHole",
            "adGuardHome",
            "openmediavault",
            "synology",
            "immich",
            "overseerr",
            "beszel",
        ] {
            assert!(has(kind), "{kind}");
        }
        // These can't sign arbitrary HTTP requests (Homarr's integrationHttpUnavailableReasons).
        for kind in ["ical", "truenas", "mock"] {
            assert!(!has(kind), "{kind}");
        }
        // Every kind whose adapter authenticates says how, but those two.
        for d in defs::DEFS {
            if matches!(d.http_auth, integrations::HttpAuth::Adapter) {
                assert_eq!(
                    integrations::http_capable(d.kind),
                    !["ical", "truenas"].contains(&d.kind),
                    "{}",
                    d.kind
                );
            }
        }
    }

    #[test]
    fn checks_paths() {
        assert_eq!(check_path("").unwrap(), "/");
        assert!(check_path("/api/v1/status?x=1").is_ok());
        for bad in [
            "http://evil",
            "//evil.com/x",
            "/api/../admin",
            "/a#b",
            "api",
        ] {
            assert!(check_path(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn picks_values() {
        let a = answer();
        assert_eq!(pick(&a, "stats.0.count"), &json!(12));
        assert_eq!(pick(&a, "items[1].name"), &json!("b"));
        assert_eq!(pick(&a, "$.version"), &json!("4.0.1"));
        assert_eq!(pick(&a, "nope.deeper"), &Value::Null);
    }

    #[test]
    fn shapes_each_display_type() {
        let a = answer();
        assert_eq!(
            shape("singleValue", &a, "version", &[]),
            json!({ "displayType": "singleValue", "value": "4.0.1" })
        );
        let fields = parse_fields(&json!(["Version=version", "Count = stats.0.count"]));
        let f = shape("fields", &a, "", &fields);
        assert_eq!(f["fields"][1], json!({ "label": "Count", "value": 12 }));
        let t = shape("table", &a, "items", &[]);
        assert_eq!(t["columns"], json!(["name", "size", "tags"]));
        assert_eq!(t["rows"][0], json!(["a", 1, "[\"x\"]"]));
        assert_eq!(t["rows"][1][2], Value::Null);
        let l = shape("list", &a, "items", &parse_fields(&json!(["Name=name"])));
        assert_eq!(l["rows"], json!([["a"], ["b"]]));
        assert!(shape("list", &a, "version", &[])["error"].is_string());
        assert!(
            shape("json", &a, "stats", &[])["raw"]
                .as_str()
                .unwrap()
                .contains("\"count\": 12")
        );
    }
}
