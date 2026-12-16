//! Option values from scripts and agents: check each against its widget's definition, and
//! accept the forms a person would type ("true", "2,3", an app's name, a place name) as well
//! as plain JSON. Mistakes come back as messages that list what's allowed.

use serde_json::{Value, json};

use super::{Input, Opt, WidgetDef};
use crate::catalog::App;

/// A checked value, or a place name still to be looked up.
#[derive(Debug, PartialEq)]
pub enum OptValue {
    Ready(Value),
    Place(String),
}

/// How to write a value for each kind of option, for `/api/widgets`.
pub fn formats() -> Value {
    json!({
        "switch": "true or false",
        "text": "text",
        "textarea": "text",
        "number": "a number between min and max",
        "slider": "a number between min and max",
        "select": "one of the choices' values (the first of each pair)",
        "multiSelect": "a list of choice values: a JSON array, or one string with commas",
        "orderedMultiSelect": "a list of choice values in the order to use them: a JSON array, or one string with commas",
        "multiText": "a list of strings: a JSON array, or one string with commas",
        "location": "a place name to look up, \"lat,lon[,name]\", or {\"name\",\"latitude\",\"longitude\"}",
        "app": "an app's id or name",
        "apps": "a list of app ids or names and web addresses (https://… or url:https://…): a JSON array, or one string with commas",
        "timezone": "an IANA name such as Europe/Paris",
        "json": "a JSON value, or text holding one",
        "dateTimeEventList": "a JSON array of {label, targetUtc (ISO 8601), timeZone (IANA), startUtc?, recurrence: none|yearly}, or text holding one",
    })
}

/// The option `key` of `def`, or a message listing the options there are.
pub fn find<'a>(def: &'a WidgetDef, key: &str) -> Result<&'a Opt, String> {
    def.options.iter().find(|o| o.key == key).ok_or_else(|| {
        let keys: Vec<&str> = def.options.iter().map(|o| o.key).collect();
        format!(
            "Widget {} has no option “{key}”. Options: {}.",
            def.kind,
            if keys.is_empty() {
                "none".to_string()
            } else {
                keys.join(", ")
            }
        )
    })
}

/// Check `value` for option `key` of `def`. `null` means the default.
pub fn check(def: &WidgetDef, key: &str, value: &Value, apps: &[App]) -> Result<OptValue, String> {
    let opt = find(def, key)?;
    if value.is_null() {
        return Ok(OptValue::Ready(opt.default.clone()));
    }
    let shown = match value {
        Value::String(s) => s.clone(),
        v => v.to_string(),
    };
    let bad = |what: &str| format!("Option {key} needs {what}, not {}.", short(&shown));
    let ready = |v: Value| Ok(OptValue::Ready(v));
    match &opt.input {
        Input::Switch => match value {
            Value::Bool(b) => ready(json!(b)),
            _ => match shown.trim().to_ascii_lowercase().as_str() {
                "true" | "yes" | "on" | "1" => ready(json!(true)),
                "false" | "no" | "off" | "0" => ready(json!(false)),
                _ => Err(bad("true or false")),
            },
        },
        Input::Number { min, max, .. } | Input::Slider { min, max, .. } => {
            let n = match value {
                Value::Number(n) => n.as_f64(),
                _ => shown.trim().parse::<f64>().ok(),
            }
            .filter(|n| n.is_finite())
            .ok_or_else(|| bad("a number"))?;
            if n < *min || n > *max {
                return Err(format!("Option {key} goes from {min} to {max}, not {n}."));
            }
            // Whole numbers stay whole: 7, not 7.0.
            if n.fract() == 0.0 && n.abs() < 9e15 {
                ready(json!(n as i64))
            } else {
                ready(json!(n))
            }
        }
        Input::Select { choices } => {
            let allowed: Vec<&str> = choices.iter().map(|(v, _)| v.as_str()).collect();
            if !allowed.contains(&shown.as_str()) {
                return Err(format!("Option {key} is one of: {}.", quoted(&allowed)));
            }
            ready(json!(shown))
        }
        Input::MultiSelect { choices } | Input::OrderedMultiSelect { choices } => {
            let allowed: Vec<&str> = choices.iter().map(|(v, _)| v.as_str()).collect();
            let mut picked = list(value);
            if matches!(opt.input, Input::OrderedMultiSelect { .. }) {
                let mut seen = Vec::new();
                picked.retain(|p| {
                    let new = !seen.contains(p);
                    seen.push(p.clone());
                    new
                });
            }
            if let Some(wrong) = picked.iter().find(|p| !allowed.contains(&p.as_str())) {
                return Err(format!(
                    "Option {key} takes a list of: {} (“{wrong}” isn't one).",
                    quoted(&allowed)
                ));
            }
            ready(json!(picked))
        }
        Input::MultiText => ready(json!(list(value))),
        Input::App => ready(json!(app_id(apps, &shown)?)),
        Input::Apps => {
            let ids: Result<Vec<String>, String> = list(value)
                .iter()
                .map(|a| match crate::widgets::kinds::bookmarks::direct_item(a) {
                    Some(item) => Ok(item),
                    None => app_id(apps, a),
                })
                .collect();
            ready(json!(ids?))
        }
        Input::Location => location(value, &shown).map_err(|e| format!("Option {key}: {e}")),
        // What's inside is checked by the widget's own clean step when the item is saved.
        Input::Json { .. } | Input::DateTimeEventList { .. } => match value {
            Value::String(s) if s.trim().is_empty() => ready(opt.default.clone()),
            Value::String(s) => serde_json::from_str(s)
                .map(OptValue::Ready)
                .map_err(|e| format!("Option {key} isn't valid JSON: {e}.")),
            v => ready(v.clone()),
        },
        Input::Text | Input::Textarea | Input::Timezone => match value {
            Value::String(_) | Value::Number(_) | Value::Bool(_) => ready(json!(shown)),
            _ => Err(bad("text")),
        },
    }
}

/// A list: a JSON array, a string holding one, or comma-separated text.
fn list(value: &Value) -> Vec<String> {
    let items = |a: &Vec<Value>| {
        a.iter()
            .map(|x| {
                x.as_str()
                    .map(str::to_string)
                    .unwrap_or_else(|| x.to_string())
            })
            .collect()
    };
    match value {
        Value::Array(a) => items(a),
        Value::String(s) => match serde_json::from_str::<Value>(s) {
            Ok(Value::Array(a)) => items(&a),
            _ => s
                .split(',')
                .map(|p| p.trim().to_string())
                .filter(|p| !p.is_empty())
                .collect(),
        },
        v => vec![v.to_string()],
    }
}

fn app_id(apps: &[App], which: &str) -> Result<String, String> {
    let which = which.trim();
    apps.iter()
        .find(|a| a.id == which)
        .or_else(|| apps.iter().find(|a| a.name.eq_ignore_ascii_case(which)))
        .map(|a| a.id.clone())
        .ok_or_else(|| {
            if apps.is_empty() {
                format!("There's no app “{which}”: there are no apps yet. Add one first (POST /api/apps).")
            } else {
                let names: Vec<&str> = apps.iter().map(|a| a.name.as_str()).collect();
                format!("There's no app “{which}”. Apps: {}.", names.join(", "))
            }
        })
}

fn location(value: &Value, shown: &str) -> Result<OptValue, String> {
    let obj = match value {
        Value::Object(_) => Some(value.clone()),
        Value::String(s) => serde_json::from_str::<Value>(s)
            .ok()
            .filter(Value::is_object),
        _ => None,
    };
    if let Some(o) = obj {
        let (Some(lat), Some(lon)) = (o["latitude"].as_f64(), o["longitude"].as_f64()) else {
            return Err("a place needs latitude and longitude".into());
        };
        return Ok(OptValue::Ready(place(
            o["name"].as_str().unwrap_or(""),
            lat,
            lon,
        )?));
    }
    let parts: Vec<&str> = shown.splitn(3, ',').map(str::trim).collect();
    if let [lat, lon, rest @ ..] = parts.as_slice()
        && let (Ok(lat), Ok(lon)) = (lat.parse::<f64>(), lon.parse::<f64>())
    {
        return Ok(OptValue::Ready(place(
            rest.first().copied().unwrap_or(""),
            lat,
            lon,
        )?));
    }
    if shown.trim().chars().count() < 2 {
        return Err("give a place name, or lat,lon".into());
    }
    Ok(OptValue::Place(shown.trim().to_string()))
}

fn place(name: &str, lat: f64, lon: f64) -> Result<Value, String> {
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        return Err(format!(
            "{lat},{lon} isn't on Earth: latitude is -90 to 90, longitude -180 to 180"
        ));
    }
    Ok(json!({ "name": name, "latitude": lat, "longitude": lon }))
}

/// Choices for a message, quoted: some contain commas.
fn quoted(choices: &[&str]) -> String {
    choices
        .iter()
        .map(|c| format!("“{c}”"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn short(s: &str) -> String {
    let s: String = s.chars().take(60).collect();
    format!("“{s}”")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::Opt;

    fn def() -> WidgetDef {
        WidgetDef::new("test", "Test", "x")
            .opt(Opt::switch("on", "On", false))
            .opt(Opt::number("n", "N", 5.0, 1.0, 10.0))
            .opt(Opt::select(
                "mode",
                "Mode",
                "a",
                &[("a", "A"), ("b, c", "B")],
            ))
            .opt(Opt::multi_select(
                "pick",
                "Pick",
                &[],
                &[("x", "X"), ("y", "Y")],
            ))
            .opt(Opt::ordered_multi_select(
                "order",
                "Order",
                &[],
                &[("x", "X"), ("y", "Y")],
            ))
            .opt(Opt::app("appId", "App"))
            .opt(Opt::apps("items", "Apps"))
            .opt(Opt::location("location", "Where"))
            .opt(Opt::text("title", "Title", ""))
    }

    fn app(id: &str, name: &str) -> App {
        App {
            id: id.into(),
            name: name.into(),
            description: String::new(),
            icon_url: String::new(),
            href: String::new(),
            ping_url: String::new(),
        }
    }

    fn ok(key: &str, v: Value) -> Value {
        match check(&def(), key, &v, &[app("a1", "Jellyfin"), app("a2", "Plex")]).unwrap() {
            OptValue::Ready(v) => v,
            OptValue::Place(p) => json!({ "place": p }),
        }
    }

    fn err(key: &str, v: Value) -> String {
        check(&def(), key, &v, &[]).unwrap_err()
    }

    #[test]
    fn takes_json_or_typed_text() {
        assert_eq!(ok("on", json!("yes")), json!(true));
        assert_eq!(ok("on", json!(false)), json!(false));
        assert_eq!(ok("n", json!("7")), json!(7));
        assert_eq!(ok("n", json!(7.5)), json!(7.5));
        assert_eq!(ok("n", json!(null)), json!(5.0));
        assert_eq!(ok("pick", json!("x, y")), json!(["x", "y"]));
        assert_eq!(ok("pick", json!(["y"])), json!(["y"]));
        // An ordered list keeps its order, once each.
        assert_eq!(ok("order", json!("y, x, y")), json!(["y", "x"]));
        assert!(err("order", json!(["z"])).contains("“z” isn't one"));
        assert_eq!(ok("appId", json!("jellyfin")), json!("a1"));
        assert_eq!(ok("items", json!("Plex,a1")), json!(["a2", "a1"]));
        assert_eq!(ok("title", json!(12)), json!("12"));
    }

    #[test]
    fn places_by_name_coordinates_or_json() {
        assert_eq!(
            ok("location", json!("Lisbon")),
            json!({ "place": "Lisbon" })
        );
        assert_eq!(
            ok("location", json!("38.7, -9.1, Home"))["name"],
            json!("Home")
        );
        assert_eq!(
            ok(
                "location",
                json!({ "name": "X", "latitude": 1, "longitude": 2 })
            )["latitude"],
            json!(1.0)
        );
        assert!(err("location", json!("95,0")).contains("isn't on Earth"));
    }

    #[test]
    fn mistakes_say_what_would_work() {
        assert!(err("colour", json!("red")).contains("Options: on, n, mode"));
        assert!(err("n", json!(11)).contains("goes from 1 to 10"));
        assert!(err("mode", json!("z")).contains("“b, c”"));
        assert!(err("pick", json!("x,z")).contains("“z” isn't one"));
        assert!(err("on", json!("maybe")).contains("true or false"));
        assert!(err("appId", json!("Sonarr")).contains("no apps yet"));
    }
}
