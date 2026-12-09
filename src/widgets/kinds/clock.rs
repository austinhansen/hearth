//! The "clock" widget: time and date, in this browser's zone or a chosen one, with the weather
//! in a corner if wanted.

use std::sync::Arc;

use serde_json::{Map, Value, json};

use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef};

/// Homarr's colour names for the weather corner by day and by night (Mantine's palette;
/// static/widgets/clock.js turns them into colours).
const WEATHER_COLORS: &[(&str, &str)] = &[
    ("red", "Red"),
    ("pink", "Pink"),
    ("grape", "Grape"),
    ("violet", "Violet"),
    ("indigo", "Indigo"),
    ("blue", "Blue"),
    ("cyan", "Cyan"),
    ("teal", "Teal"),
    ("green", "Green"),
    ("lime", "Lime"),
    ("yellow", "Yellow"),
    ("orange", "Orange"),
    ("gray", "Gray"),
];

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("clock", "Clock", "clock")
            .describe("The time and date, here or anywhere.")
            .size(2, 1)
            .refresh(600)
            .migrate(migrate)
            .opt(Opt::switch("customTitleToggle", "Show a title", false))
            .opt(Opt::text("customTitle", "Title", "").when("customTitleToggle"))
            // Hidden, as in Homarr: only the fallback for items saved before the time format.
            .opt(Opt::switch("is24HourFormat", "24-hour time", true).hidden())
            .opt(Opt::select(
                "customTimeFormat",
                "Time format",
                "HH:mm",
                &[
                    ("HH:mm", "13:45"),
                    ("HH:mm:ss", "13:45:30"),
                    ("h:mm A", "1:45 PM"),
                    ("h:mm:ss A", "1:45:30 PM"),
                ],
            ))
            .opt(Opt::switch(
                "useCustomTimezone",
                "Use another time zone",
                false,
            ))
            .opt(Opt::timezone("timezone", "Time zone", "Europe/London").when("useCustomTimezone"))
            .opt(Opt::switch("showDate", "Show the date", true))
            .opt(
                Opt::select(
                    "dateFormat",
                    "Date format",
                    "dddd, MMMM D",
                    &[
                        ("dddd, MMMM D", "Monday, January 5"),
                        ("dddd, D MMMM", "Monday, 5 January"),
                        ("MMM D, YYYY", "Jan 5, 2026"),
                        ("D MMM YYYY", "5 Jan 2026"),
                        ("MMM D", "Jan 5"),
                        ("D MMM", "5 Jan"),
                        ("YYYY-MM-DD", "2026-01-05"),
                        ("DD/MM/YYYY", "05/01/2026"),
                        ("MM/DD/YYYY", "01/05/2026"),
                        ("DD/MM", "05/01"),
                        ("MM/DD", "01/05"),
                    ],
                )
                .when("showDate"),
            )
            .opt(
                Opt::switch("showWeather", "Show the weather", false)
                    .help("The current weather in a corner, unless the clock is very small."),
            )
            .opt(Opt::location("weatherLocation", "Weather place").when("showWeather"))
            .opt(Opt::switch("isWeatherFormatFahrenheit", "Fahrenheit", false).when("showWeather"))
            .opt(
                Opt::switch("animateWeatherIcon", "Animate the weather icon", false)
                    .when("showWeather"),
            )
            .opt(
                Opt::switch(
                    "colorWeatherByDayNight",
                    "Colour the weather by day and night",
                    false,
                )
                .when("showWeather"),
            )
            .opt(
                Opt::select("dayWeatherColor", "Day colour", "orange", WEATHER_COLORS)
                    .when("showWeather&colorWeatherByDayNight"),
            )
            .opt(
                Opt::select("nightWeatherColor", "Night colour", "blue", WEATHER_COLORS)
                    .when("showWeather&colorWeatherByDayNight"),
            ),
    );
    r.data.insert("clock", |c| Box::pin(data(c)));
}

/// Items saved before the time format had `is24HourFormat` and Hearth's own `showSeconds`:
/// give them the format those amount to.
fn migrate(m: &mut Map<String, Value>) {
    if m.get("customTimeFormat").is_some_and(|v| !v.is_null())
        || !(m.contains_key("is24HourFormat") || m.contains_key("showSeconds"))
    {
        return;
    }
    let flag = |k: &str, d: bool| m.get(k).and_then(Value::as_bool).unwrap_or(d);
    let format = match (flag("is24HourFormat", true), flag("showSeconds", false)) {
        (true, false) => "HH:mm",
        (true, true) => "HH:mm:ss",
        (false, false) => "h:mm A",
        (false, true) => "h:mm:ss A",
    };
    m.insert("customTimeFormat".into(), json!(format));
}

/// The weather corner's data: the weather widget's (same call and cache) for the clock's
/// place. Nothing while the corner is off.
async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    if !c.opt_bool("showWeather") {
        return Ok(Value::Null);
    }
    let f = c.opt_bool("isWeatherFormatFahrenheit");
    super::weather::at_location(&c, &c.options["weatherLocation"], f, false).await
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use crate::widgets::REGISTRY;

    fn resolve(saved: Value) -> Value {
        REGISTRY.def("clock").unwrap().resolve_options(&saved)
    }

    #[test]
    fn old_items_keep_their_time_format() {
        assert_eq!(resolve(json!({}))["customTimeFormat"], "HH:mm");
        for (h24, secs, want) in [
            (true, false, "HH:mm"),
            (true, true, "HH:mm:ss"),
            (false, false, "h:mm A"),
            (false, true, "h:mm:ss A"),
        ] {
            let o = resolve(json!({ "is24HourFormat": h24, "showSeconds": secs }));
            assert_eq!(o["customTimeFormat"], want, "{h24} {secs}");
            assert!(o.get("showSeconds").is_none());
        }
        // A chosen format wins over the old switches.
        let o = resolve(json!({ "is24HourFormat": false, "customTimeFormat": "HH:mm:ss" }));
        assert_eq!(o["customTimeFormat"], "HH:mm:ss");
    }

    #[test]
    fn weather_corner_options() {
        let o = resolve(json!({ "showWeather": true }));
        assert_eq!(o["showWeather"], true);
        assert_eq!(o["isWeatherFormatFahrenheit"], false);
        assert_eq!(o["dayWeatherColor"], "orange");
        assert_eq!(o["nightWeatherColor"], "blue");
        assert!(o["weatherLocation"]["latitude"].is_f64());
        let def = REGISTRY.def("clock").unwrap();
        let shown = serde_json::to_value(&def.options).unwrap();
        let hidden: Vec<&str> = shown
            .as_array()
            .unwrap()
            .iter()
            .filter(|o| o["hidden"] == true)
            .map(|o| o["key"].as_str().unwrap())
            .collect();
        assert_eq!(hidden, ["is24HourFormat"]);
    }
}
