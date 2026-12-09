//! The "countdown" widget: time left until one or more dates. Runs in the browser
//! (static/widgets/countdown.js works out yearly repeats in each event's time zone).
//!
//! Events follow Homarr's `dateTimeEventList`:
//! `{ id, label, targetUtc, timeZone, startUtc?, recurrence: "none" | "yearly" }`.

use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{Map, Value, json};

use crate::widgets::{Opt, Registry, WidgetDef};

/// Homarr's `maximumCountdownEvents`.
pub const MAX_EVENTS: usize = 20;
const MAX_LABEL: usize = 64;

/// Items saved before events: one `title` and one `target` become a single event in the
/// browser's zone at the time (unknown here, so UTC; the instant is unchanged).
fn migrate(o: &mut Map<String, Value>) {
    let title = o.remove("title");
    let target = o.remove("target");
    if o.contains_key("events") {
        return;
    }
    let Some(target) = target
        .as_ref()
        .and_then(Value::as_str)
        .filter(|t| !t.is_empty())
    else {
        return;
    };
    let label = title
        .as_ref()
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .unwrap_or("Countdown");
    o.insert(
        "events".into(),
        json!([{ "id": "migrated", "label": label, "targetUtc": target, "timeZone": "UTC", "recurrence": "none" }]),
    );
}

fn instant(v: &Value, what: &str, label: &str) -> Result<String, String> {
    let s = v
        .as_str()
        .ok_or_else(|| format!("Event “{label}” needs a {what}."))?;
    DateTime::parse_from_rfc3339(s.trim())
        .map(|d| {
            d.with_timezone(&Utc)
                .to_rfc3339_opts(SecondsFormat::Millis, true)
        })
        .map_err(|_| format!("Event “{label}”: {what} “{s}” isn't an ISO 8601 date with a zone, such as 2026-12-31T20:00:00Z."))
}

fn valid_zone(z: &str) -> bool {
    !z.is_empty()
        && z.len() <= 64
        && z.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '+'))
}

/// Check the events and store them normalized: trimmed labels, UTC instants, unique ids.
fn clean(options: &mut Value) -> Result<(), String> {
    let events = match &options["events"] {
        Value::Array(a) => a.clone(),
        Value::Null => Vec::new(),
        _ => return Err("Events must be a list.".into()),
    };
    if events.len() > MAX_EVENTS {
        return Err(format!("A countdown holds at most {MAX_EVENTS} events."));
    }
    let mut ids = Vec::new();
    let mut out = Vec::new();
    for (i, e) in events.iter().enumerate() {
        let label = e["label"].as_str().unwrap_or("").trim();
        if label.is_empty() {
            return Err(format!("Event {} needs a name.", i + 1));
        }
        let label: String = label.chars().take(MAX_LABEL).collect();
        let target = instant(&e["targetUtc"], "date", &label)?;
        let zone = e["timeZone"].as_str().unwrap_or("UTC").trim();
        if !valid_zone(zone) {
            return Err(format!(
                "Event “{label}”: “{zone}” isn't a time zone name such as Europe/Paris."
            ));
        }
        let recurrence = match e["recurrence"].as_str().unwrap_or("none") {
            r @ ("none" | "yearly") => r,
            r => {
                return Err(format!(
                    "Event “{label}”: repeat is none or yearly, not “{r}”."
                ));
            }
        };
        let mut id = e["id"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.chars().take(64).collect::<String>())
            .unwrap_or_else(crate::db::new_id);
        if ids.contains(&id) {
            id = crate::db::new_id();
        }
        ids.push(id.clone());
        let mut ev = json!({ "id": id, "label": label, "targetUtc": target, "timeZone": zone, "recurrence": recurrence });
        if recurrence == "none" && !e["startUtc"].is_null() {
            ev["startUtc"] = json!(instant(&e["startUtc"], "start", &label)?);
        }
        out.push(ev);
    }
    options["events"] = Value::Array(out);
    Ok(())
}

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("countdown", "Countdown", "hourglass")
            .describe("Days, hours and minutes until one or more dates.")
            .size(2, 1)
            .migrate(migrate)
            .opt(
                Opt::date_time_event_list("events", "Events", MAX_EVENTS).help(
                    "Each event counts down in its own time zone. Yearly events start again after each date; February 29 waits for leap years.",
                ),
            )
            .opt(Opt::switch("showProgress", "Show progress", true))
            .opt(Opt::switch("showSeconds", "Show seconds", false).help(
                "Count down to the second, even for events days away.",
            )),
    );
    r.clean.insert("countdown", clean);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::REGISTRY;

    #[test]
    fn migrates_a_single_target_into_an_event() {
        let def = REGISTRY.def("countdown").unwrap();
        let o = def.resolve_options(&json!({ "title": "Launch", "target": "2026-07-15T13:00:00.000Z", "showSeconds": true }));
        assert_eq!(
            o,
            json!({
                "events": [{ "id": "migrated", "label": "Launch", "targetUtc": "2026-07-15T13:00:00.000Z", "timeZone": "UTC", "recurrence": "none" }],
                "showProgress": true,
                "showSeconds": true,
            })
        );
        // No target: no event. Already migrated: left alone.
        assert_eq!(
            def.resolve_options(&json!({ "title": "x", "target": null }))["events"],
            json!([])
        );
        let e = json!([{ "id": "a", "label": "B", "targetUtc": "2027-01-01T00:00:00Z", "timeZone": "UTC", "recurrence": "yearly" }]);
        assert_eq!(
            def.resolve_options(&json!({ "events": e, "target": "2026-01-01T00:00:00Z" }))["events"],
            e
        );
    }

    #[test]
    fn cleans_events() {
        let mut o = json!({ "events": [
            { "id": "a", "label": "  Birthday ", "targetUtc": "2026-07-15T09:00:00-04:00", "timeZone": "America/New_York", "recurrence": "yearly", "startUtc": "2026-01-01T00:00:00Z" },
            { "id": "a", "label": "Deadline", "targetUtc": "2026-08-01T00:00:00Z", "timeZone": "UTC", "startUtc": "2026-07-01T00:00:00Z" },
            { "label": "No id", "targetUtc": "2026-08-01T00:00:00Z" },
        ]});
        clean(&mut o).unwrap();
        let ev = o["events"].as_array().unwrap();
        assert_eq!(
            ev[0],
            json!({ "id": "a", "label": "Birthday", "targetUtc": "2026-07-15T13:00:00.000Z", "timeZone": "America/New_York", "recurrence": "yearly" })
        );
        assert_ne!(ev[1]["id"], "a");
        assert_eq!(ev[1]["recurrence"], "none");
        assert_eq!(ev[1]["startUtc"], "2026-07-01T00:00:00.000Z");
        assert_eq!(ev[2]["timeZone"], "UTC");
        assert!(!ev[2]["id"].as_str().unwrap().is_empty());
    }

    #[test]
    fn rejects_bad_events() {
        let bad = [
            json!({ "label": "", "targetUtc": "2026-08-01T00:00:00Z" }),
            json!({ "label": "x", "targetUtc": "2026-08-01T00:00" }),
            json!({ "label": "x", "targetUtc": "2026-08-01T00:00:00Z", "timeZone": "Not a zone!" }),
            json!({ "label": "x", "targetUtc": "2026-08-01T00:00:00Z", "recurrence": "weekly" }),
        ];
        for e in bad {
            assert!(clean(&mut json!({ "events": [e] })).is_err(), "{e}");
        }
        let many: Vec<Value> = (0..=MAX_EVENTS)
            .map(|i| json!({ "id": i.to_string(), "label": "x", "targetUtc": "2026-08-01T00:00:00Z" }))
            .collect();
        assert!(clean(&mut json!({ "events": many })).is_err());
    }
}
