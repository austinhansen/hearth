//! The "bookmarks" widget: apps from the catalogue and direct links, as a list, grid or
//! icons, optionally sorted under group headings (Homarr's bookmarks widget).

use std::collections::HashSet;

use serde_json::{Map, Value, json};

use crate::widgets::{Opt, Registry, WidgetDef};

/// Direct links are stored in `items` as `url:<href>`, next to app ids.
pub const DIRECT_PREFIX: &str = "url:";
const MAX_URL: usize = 2048;
const MAX_ITEMS: usize = 500;
const MAX_GROUPS: usize = 50;

/// A web address as a person might type it, made absolute: `http(s)://…` as it is, or a
/// bare host such as `example.com/path` or `localhost:8080` with `https://` in front.
/// `None` for anything else (Homarr's normalizeBookmarkUrl).
pub fn normalize_url(value: &str) -> Option<String> {
    let v = value.trim();
    if v.is_empty() || v.len() > MAX_URL || v.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let lower = v.to_ascii_lowercase();
    if let Some(rest) = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
    {
        let host = rest.split(['/', '?', '#']).next().unwrap_or("");
        let host = host.rsplit('@').next().unwrap_or("");
        return (!host.is_empty() && !host.starts_with(':')).then(|| v.to_string());
    }
    if lower.contains("://") {
        return None;
    }
    let end = v.find(['/', '?', '#']).unwrap_or(v.len());
    let (authority, _) = v.split_at(end);
    let (host, port) = match authority.split_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (authority, None),
    };
    if port.is_some_and(|p| p.is_empty() || !p.chars().all(|c| c.is_ascii_digit())) {
        return None;
    }
    let label_ok = |l: &str| {
        !l.is_empty()
            && l.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    };
    let host_ok = host.eq_ignore_ascii_case("localhost")
        || (host.contains('.') && host.split('.').all(label_ok));
    host_ok.then(|| format!("https://{v}"))
}

/// A direct link as stored in `items` (`url:<href>`), from `url:…` or an `http(s)://`
/// address; `None` for anything else, such as an app id.
pub fn direct_item(value: &str) -> Option<String> {
    let v = value.trim();
    let raw = match v.strip_prefix(DIRECT_PREFIX) {
        Some(rest) => rest,
        None if v.to_ascii_lowercase().starts_with("http://")
            || v.to_ascii_lowercase().starts_with("https://") =>
        {
            v
        }
        None => return None,
    };
    normalize_url(raw).map(|u| format!("{DIRECT_PREFIX}{u}"))
}

/// Older saved options: Hearth's `hideIcons`/`hideHostnames`, and Homarr's legacy
/// `customUrls` (folded into `items` as direct links).
fn migrate(o: &mut Map<String, Value>) {
    for (old, new) in [("hideIcons", "hideIcon"), ("hideHostnames", "hideHostname")] {
        if let Some(v) = o.remove(old)
            && !o.contains_key(new)
        {
            o.insert(new.into(), v);
        }
    }
    if let Some(Value::Array(urls)) = o.remove("customUrls") {
        let mut items = match o.get("items") {
            Some(Value::Array(a)) => a.clone(),
            _ => Vec::new(),
        };
        for u in urls
            .iter()
            .filter_map(Value::as_str)
            .filter_map(normalize_url)
            .map(|u| format!("{DIRECT_PREFIX}{u}"))
        {
            if !items.iter().any(|i| i.as_str() == Some(&u)) {
                items.push(Value::String(u));
            }
        }
        o.insert("items".into(), Value::Array(items));
    }
}

/// Before saving: direct links normalized (bad ones dropped), no duplicates, groups that
/// name only this widget's bookmarks, and the title size in range.
fn clean(options: &mut Value) -> Result<(), String> {
    let mut seen = HashSet::new();
    let items: Vec<String> = options["items"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(Value::as_str)
        .filter_map(|v| {
            if v.starts_with(DIRECT_PREFIX) {
                direct_item(v)
            } else {
                let v = v.trim();
                (!v.is_empty()).then(|| v.to_string())
            }
        })
        .filter(|v| seen.insert(v.clone()))
        .take(MAX_ITEMS)
        .collect();

    let mut group_ids = HashSet::new();
    let mut grouped = HashSet::new();
    let groups: Vec<Value> = options["groups"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|g| {
            let id = g["id"].as_str()?.trim();
            let name: String = g["name"].as_str()?.trim().chars().take(64).collect();
            if id.is_empty()
                || id.len() > 64
                || name.is_empty()
                || !group_ids.insert(id.to_string())
            {
                return None;
            }
            let item_ids: Vec<&str> = g["itemIds"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default()
                .iter()
                .filter_map(Value::as_str)
                .filter(|i| seen.contains(*i) && grouped.insert(i.to_string()))
                .collect();
            Some(json!({ "id": id, "name": name, "itemIds": item_ids }))
        })
        .take(MAX_GROUPS)
        .collect();

    let size = options["titleSize"]
        .as_f64()
        .unwrap_or(11.0)
        .round()
        .clamp(8.0, 32.0);
    options["items"] = json!(items);
    options["groups"] = json!(groups);
    options["titleSize"] = json!(size as i64);
    Ok(())
}

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("bookmarks", "Bookmarks", "bookmark")
            .describe("Links to your apps and to any web address, optionally in groups.")
            .size(2, 2)
            .migrate(migrate)
            .opt(Opt::text("title", "Title", ""))
            .opt(Opt::switch("showTitle", "Show the title", true))
            .opt(Opt::slider("titleSize", "Title size", 11.0, 8.0, 32.0, 1.0).when("showTitle"))
            .opt(Opt::select(
                "layout",
                "Layout",
                "adaptive",
                &[
                    ("adaptive", "Adaptive"),
                    ("column", "Vertical"),
                    ("row", "Horizontal"),
                    ("grid", "Grid"),
                    ("gridHorizontal", "Horizontal grid"),
                    ("icons", "Icons"),
                ],
            ))
            .opt(Opt::select(
                "variant",
                "Style",
                "soft",
                &[
                    ("soft", "Soft"),
                    ("filled", "Filled"),
                    ("outline", "Outline"),
                    ("plain", "Plain"),
                ],
            ))
            .opt(Opt::select(
                "spacing",
                "Spacing",
                "xs",
                &[
                    ("xs", "Extra small"),
                    ("sm", "Small"),
                    ("md", "Medium"),
                    ("lg", "Large"),
                    ("xl", "Extra large"),
                ],
            ))
            .opt(Opt::switch("hideTitle", "Hide bookmark names", false))
            .opt(Opt::switch("hideIcon", "Hide icons", false))
            .opt(Opt::switch("hideHostname", "Hide addresses", false))
            .opt(
                Opt::switch("showFullUrls", "Show full addresses", false)
                    .help("Show each bookmark's whole address, with a button to copy it."),
            )
            .opt(Opt::switch("openNewTab", "Open in a new tab", true))
            .opt(Opt::switch("withBorder", "Show borders", false))
            .opt(Opt::switch("grow", "Stretch to fill the width", false))
            // Edited with the bookmarks list below (each bookmark picks its group).
            .opt(Opt::json("groups", "Groups", "", json!([])).hidden())
            .opt(Opt::apps("items", "Bookmarks")),
    );
    r.clean.insert("bookmarks", clean);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::REGISTRY;

    #[test]
    fn urls_normalize_like_homarr() {
        assert_eq!(
            normalize_url(" https://a.example/x "),
            Some("https://a.example/x".into())
        );
        assert_eq!(
            normalize_url("http://nas:5000"),
            Some("http://nas:5000".into())
        );
        assert_eq!(
            normalize_url("example.com/p?q=1"),
            Some("https://example.com/p?q=1".into())
        );
        assert_eq!(
            normalize_url("localhost:8080"),
            Some("https://localhost:8080".into())
        );
        for bad in [
            "",
            "jellyfin",
            "javascript:alert(1)",
            "ftp://x.y",
            "https://",
            "a b.com",
            "x.com:abc",
        ] {
            assert_eq!(normalize_url(bad), None, "{bad}");
        }
        assert_eq!(
            direct_item("url:example.com"),
            Some("url:https://example.com".into())
        );
        assert_eq!(
            direct_item("https://example.com"),
            Some("url:https://example.com".into())
        );
        assert_eq!(direct_item("example.com"), None);
        assert_eq!(direct_item("app-1"), None);
    }

    #[test]
    fn old_keys_and_custom_urls_migrate() {
        let def = REGISTRY.def("bookmarks").unwrap();
        let o = def.resolve_options(&json!({
            "hideIcons": true, "hideHostnames": true, "items": ["a"],
            "customUrls": ["example.com", "bad url"], "layout": "column",
        }));
        assert_eq!(o["hideIcon"], true);
        assert_eq!(o["hideHostname"], true);
        assert!(o.get("hideIcons").is_none());
        assert_eq!(o["items"], json!(["a", "url:https://example.com"]));
        assert_eq!(o["layout"], "column");
        // The new key wins over the old one.
        let o = def.resolve_options(&json!({ "hideIcons": true, "hideIcon": false }));
        assert_eq!(o["hideIcon"], false);
        assert_eq!(def.resolve_options(&json!({}))["layout"], "adaptive");
    }

    #[test]
    fn clean_checks_items_and_groups() {
        let def = REGISTRY.def("bookmarks").unwrap();
        let mut o = def.resolve_options(&json!({
            "items": ["a", "url:example.com", "url:nope", "a", "b"],
            "groups": [
                { "id": "g1", "name": " Media ", "itemIds": ["a", "url:https://example.com", "zzz"] },
                { "id": "g2", "name": "Again", "itemIds": ["a", "b"] },
                { "id": "g1", "name": "Duplicate id", "itemIds": [] },
                { "id": "g3", "name": "  ", "itemIds": [] },
            ],
            "titleSize": 99,
        }));
        clean(&mut o).unwrap();
        assert_eq!(o["items"], json!(["a", "url:https://example.com", "b"]));
        assert_eq!(
            o["groups"],
            json!([
                { "id": "g1", "name": "Media", "itemIds": ["a", "url:https://example.com"] },
                { "id": "g2", "name": "Again", "itemIds": ["b"] },
            ])
        );
        assert_eq!(o["titleSize"], 32);
    }

    #[test]
    fn api_values_accept_links() {
        let def = REGISTRY.def("bookmarks").unwrap();
        let v = crate::widgets::values::check(
            def,
            "items",
            &json!("https://example.com, url:x.org"),
            &[],
        )
        .unwrap();
        assert_eq!(
            v,
            crate::widgets::values::OptValue::Ready(json!([
                "url:https://example.com",
                "url:https://x.org"
            ]))
        );
    }
}
