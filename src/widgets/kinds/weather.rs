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

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let loc = &c.options["location"];
    let (lat, lon) = (
        loc["latitude"].as_f64().ok_or("Choose a place.")?,
        loc["longitude"].as_f64().ok_or("Choose a place.")?,
    );
    let f = c.opt_bool("isFormatFahrenheit");
    let mph = c.opt_bool("useImperialSpeed");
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
