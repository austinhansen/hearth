//! The "weather" widget: current conditions and a forecast from Open-Meteo (no API key).

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::integrations;
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("weather", "Weather", "weather")
            .describe("Current weather and a forecast for a place.")
            .size(2, 1)
            .refresh(600)
            .opt(Opt::location("location", "Place"))
            .opt(Opt::switch("isFormatFahrenheit", "Fahrenheit", false))
            .opt(Opt::switch(
                "disableTemperatureDecimals",
                "Round temperatures",
                false,
            ))
            .opt(Opt::switch("animateIcons", "Animate weather icons", false))
            .opt(Opt::switch("showCity", "Show the place name", false))
            .opt(Opt::switch("showHumidity", "Show humidity", false))
            .opt(Opt::switch(
                "showCurrentWindSpeed",
                "Show wind speed",
                false,
            ))
            .opt(Opt::switch("useImperialSpeed", "Wind in mph", false).when("showCurrentWindSpeed"))
            .opt(Opt::switch("hasForecast", "Show a forecast", false))
            .opt(
                Opt::slider("forecastDayCount", "Forecast days", 3.0, 1.0, 7.0, 1.0)
                    .when("hasForecast"),
            )
            .opt(
                Opt::select(
                    "dateFormat",
                    "Forecast date format",
                    "dddd, MMMM D",
                    &[
                        ("dddd, MMMM D", "Monday, January 31"),
                        ("dddd, D MMMM", "Monday, 31 January"),
                        ("MMM D", "Jan 31"),
                        ("D MMM", "31 Jan"),
                        ("DD/MM/YYYY", "31/01/2026"),
                        ("MM/DD/YYYY", "01/31/2026"),
                        ("DD/MM", "31/01"),
                        ("MM/DD", "01/31"),
                    ],
                )
                .when("hasForecast"),
            ),
    );
    r.data.insert("weather", |c| Box::pin(data(c)));
}

// --- the weather in a board's header -----------------------------------------------------------
//
// The header shows the weather widget's data with the widget's own options, so anything the
// widget gains, the header gains: its settings are built from the widget's options here, and
// the `header_draws_every_option` test fails until static/board.js draws a new one.

/// Weather widget options the header does another way: whether there's a forecast is the
/// header's own setting (now, or now and the days ahead).
const HEADER_SKIPS: &[&str] = &["hasForecast"];

/// The header weather's settings, as the settings form takes them: every weather widget option
/// but `HEADER_SKIPS`, with defaults that suit a one-line bar, then the header's own options.
pub fn header_options() -> Vec<Value> {
    let def = crate::widgets::REGISTRY
        .def("weather")
        .expect("the weather widget is registered");
    let mut out: Vec<Value> = def
        .options
        .iter()
        .filter(|o| !HEADER_SKIPS.contains(&o.key))
        .map(|o| {
            let mut v = serde_json::to_value(o).unwrap_or_default();
            // Shown only while a skipped switch is on: the header has no such switch.
            if v["when"]
                .as_str()
                .is_some_and(|w| HEADER_SKIPS.contains(&w))
            {
                v.as_object_mut().map(|m| m.remove("when"));
            }
            match o.key {
                // No place until one is chosen: the header stays hidden until then.
                "location" => {
                    v["default"] = Value::Null;
                    v["help"] = json!("Where the header's weather is for.");
                }
                // Whole degrees fit the bar.
                "disableTemperatureDecimals" => v["default"] = json!(true),
                // The short weekday alone fits the bar, and is what it always showed.
                "dateFormat" => {
                    v["default"] = json!("ddd");
                    if let Some(c) = v["choices"].as_array_mut() {
                        c.insert(0, json!(["ddd", "Mon"]));
                    }
                }
                _ => {}
            }
            v
        })
        .collect();
    for (key, label) in [
        ("showFeelsLike", "Show what it feels like"),
        ("showTodayRange", "Show today's high and low"),
        ("showUv", "Show the UV index"),
    ] {
        out.push(serde_json::to_value(Opt::switch(key, label, true)).unwrap_or_default());
    }
    out
}

/// Saved header weather options with the header's defaults filled in and unknown keys dropped.
pub fn header_resolve(saved: &Value) -> Value {
    let mut out = serde_json::Map::new();
    for o in header_options() {
        let key = o["key"].as_str().unwrap_or_default().to_string();
        let v = saved
            .get(&key)
            .filter(|v| !v.is_null())
            .cloned()
            .unwrap_or_else(|| o["default"].clone());
        out.insert(key, v);
    }
    Value::Object(out)
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let f = c.opt_bool("isFormatFahrenheit");
    let mph = c.opt_bool("useImperialSpeed");
    at_location(&c, &c.options["location"], f, mph).await
}

/// The weather at a place (a location option's value) from Open-Meteo, cached for ten minutes
/// by coordinates and units. The clock's weather corner shares it.
pub async fn at_location(c: &WidgetCtx, loc: &Value, f: bool, mph: bool) -> Result<Value, String> {
    let (lat, lon) = (
        loc["latitude"].as_f64().ok_or("Choose a place.")?,
        loc["longitude"].as_f64().ok_or("Choose a place.")?,
    );
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat}&longitude={lon}\
         &current=temperature_2m,apparent_temperature,relative_humidity_2m,weather_code,is_day,wind_speed_10m,uv_index\
         &daily=weather_code,temperature_2m_max,temperature_2m_min,sunrise,sunset,uv_index_max&forecast_days=7&timezone=auto{}{}",
        if f {
            "&temperature_unit=fahrenheit"
        } else {
            ""
        },
        if mph { "&wind_speed_unit=mph" } else { "" },
    );
    let client = c.st.client.clone();
    // "uv" in the key: answers cached before UV was asked for don't have it.
    let key = format!("weather:uv:{lat}:{lon}:{f}:{mph}");
    let v: Value = integrations::cached(key, Duration::from_secs(600), async move {
        let res = integrations::send(client.get(url)).await?;
        Ok(res.json::<Value>().await?)
    })
    .await
    .map_err(|e| format!("Can't load the weather: {e}"))?;
    let cur = &v["current"];
    let d = &v["daily"];
    let days = d["time"].as_array().map_or(0, |a| a.len());
    let forecast: Vec<Value> = (0..days)
        .map(|i| {
            json!({
                "date": d["time"][i],
                "code": d["weather_code"][i],
                "max": d["temperature_2m_max"][i],
                "min": d["temperature_2m_min"][i],
                "sunrise": d["sunrise"][i],
                "sunset": d["sunset"][i],
                "uvMax": d["uv_index_max"][i],
            })
        })
        .collect();
    Ok(json!({
        "place": loc["name"],
        "unit": if f { "°F" } else { "°C" },
        "speedUnit": if mph { "mph" } else { "km/h" },
        "current": {
            "temp": cur["temperature_2m"],
            "feels": cur["apparent_temperature"],
            "humidity": cur["relative_humidity_2m"],
            "wind": cur["wind_speed_10m"],
            "code": cur["weather_code"],
            "isDay": cur["is_day"] == 1,
            "uv": cur["uv_index"],
        },
        "forecast": forecast,
    }))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    /// Options the server applies when it loads the weather, so the header gets them for free.
    const APPLIED_BY_THE_LOADER: &[&str] = &["location", "isFormatFahrenheit", "useImperialSpeed"];

    /// Every option the weather widget has reaches the header: when this fails, a new weather
    /// widget option needs drawing in the header too (headerWeather in static/board.js), or a
    /// place in HEADER_SKIPS if the header does it another way.
    #[test]
    fn header_draws_every_option() {
        let board_js = include_str!("../../../static/board.js");
        for o in super::header_options() {
            let key = o["key"].as_str().unwrap();
            if APPLIED_BY_THE_LOADER.contains(&key) {
                continue;
            }
            assert!(
                board_js.contains(&format!("o.{key}")),
                "The header weather (static/board.js) doesn't use the weather option “{key}”."
            );
        }
    }

    /// Homarr's shared temperature formatting (common/temperature.ts), in the widget and the
    /// header alike: the saved precision with toFixed, no minus sign on a reading that rounds
    /// to zero ("-0.0°" was shown for -0.04), and "?" for a missing reading.
    #[test]
    fn temperatures_honor_precision_without_negative_zero() {
        for (file, js) in [
            (
                "weather.js",
                include_str!("../../../static/widgets/weather.js"),
            ),
            ("board.js", include_str!("../../../static/board.js")),
        ] {
            for needle in [
                "const digits = o.disableTemperatureDecimals ? 0 : 1;",
                "(Number(s) === 0 ? (0).toFixed(digits) : s)",
                "!Number.isFinite(v)) return \"?\";",
            ] {
                assert!(js.contains(needle), "{file} lacks {needle}");
            }
            assert!(
                !js.contains("Math.round(v) : Number(v).toFixed(1)"),
                "{file}"
            );
        }
    }

    #[test]
    fn header_options_suit_a_bar() {
        let opts = super::header_options();
        let keys: Vec<&str> = opts.iter().map(|o| o["key"].as_str().unwrap()).collect();
        assert!(!keys.contains(&"hasForecast"));
        assert!(keys.contains(&"animateIcons") && keys.contains(&"showUv"));
        // forecastDayCount was shown only with hasForecast; the header always offers it.
        let days = opts
            .iter()
            .find(|o| o["key"] == "forecastDayCount")
            .unwrap();
        assert!(days.get("when").is_none());

        let a = super::header_resolve(&json!({ "showUv": false, "junk": 1 }));
        assert_eq!(a["showUv"], false);
        assert_eq!(a["showFeelsLike"], true);
        assert_eq!(a["disableTemperatureDecimals"], true);
        assert_eq!(a["dateFormat"], "ddd");
        assert!(a["location"].is_null());
        assert!(a.get("junk").is_none());
    }
}
