//! The "airQuality" widget: air quality index, UV, pollutants and pollen for a place, from
//! Open-Meteo's air-quality API (no key), mapped like Homarr's air-quality request handler.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Map, Value, json};

use crate::integrations::{self, Error};
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("airQuality", "Air quality and UV", "wind")
            .describe("Air quality, UV index, pollutants and pollen for a place.")
            .size(2, 1)
            .refresh(900)
            .opt(Opt::location("location", "Place"))
            .opt(Opt::select(
                "aqiStandard",
                "AQI standard",
                "auto",
                &[
                    ("auto", "Automatic for your language"),
                    ("european", "European AQI"),
                    ("us", "US AQI"),
                ],
            ))
            .opt(Opt::switch("showUv", "Show the UV index", true))
            .opt(Opt::switch(
                "showPollutants",
                "Show pollutant concentrations",
                true,
            ))
            .opt(Opt::switch(
                "showPollen",
                "Show pollen concentrations",
                true,
            )),
    );
    r.data.insert("airQuality", |c| Box::pin(data(c)));
}

const FORECAST_DAYS: usize = 7;

const VARIABLES: &[&str] = &[
    "european_aqi",
    "us_aqi",
    "uv_index",
    "pm10",
    "pm2_5",
    "carbon_monoxide",
    "nitrogen_dioxide",
    "sulphur_dioxide",
    "ozone",
    "european_aqi_pm2_5",
    "european_aqi_pm10",
    "european_aqi_nitrogen_dioxide",
    "european_aqi_ozone",
    "european_aqi_sulphur_dioxide",
    "us_aqi_pm2_5",
    "us_aqi_pm10",
    "us_aqi_nitrogen_dioxide",
    "us_aqi_carbon_monoxide",
    "us_aqi_ozone",
    "us_aqi_sulphur_dioxide",
    "alder_pollen",
    "birch_pollen",
    "grass_pollen",
    "mugwort_pollen",
    "olive_pollen",
    "ragweed_pollen",
];

/// Pollutant keys in Homarr's shape, and the Open-Meteo suffix for each.
const POLLUTANTS: &[(&str, &str)] = &[
    ("pm2_5", "pm2_5"),
    ("pm10", "pm10"),
    ("ozone", "ozone"),
    ("nitrogenDioxide", "nitrogen_dioxide"),
    ("sulphurDioxide", "sulphur_dioxide"),
    ("carbonMonoxide", "carbon_monoxide"),
];

const POLLEN: &[&str] = &["alder", "birch", "grass", "mugwort", "olive", "ragweed"];

/// Open-Meteo sends local wall-clock times ("2026-01-02T13:00") for `timezone=auto`; turn them
/// into UTC instants with the location's offset.
fn to_utc(local: &str, offset_secs: i64) -> Result<String, String> {
    let naive = chrono::NaiveDateTime::parse_from_str(local, "%Y-%m-%dT%H:%M")
        .or_else(|_| chrono::NaiveDateTime::parse_from_str(local, "%Y-%m-%dT%H:%M:%S"))
        .map_err(|_| format!("Invalid air quality timestamp: {local}"))?;
    let utc = naive - chrono::Duration::seconds(offset_secs);
    Ok(utc
        .and_utc()
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
}

/// A field from the `current` block, or the `index`-th value from the `hourly` block.
fn get(block: &Value, field: &str, index: Option<usize>) -> Value {
    let v = &block[field];
    let x = match index {
        Some(i) => &v[i],
        None => v,
    };
    if x.is_number() {
        x.clone()
    } else {
        Value::Null
    }
}

fn point(block: &Value, index: Option<usize>, observed_at: String) -> Value {
    let pollutants: Map<String, Value> = POLLUTANTS
        .iter()
        .map(|(k, f)| (k.to_string(), get(block, f, index)))
        .collect();
    let eu: Map<String, Value> = POLLUTANTS
        .iter()
        .map(|(k, f)| {
            (
                k.to_string(),
                if *k == "carbonMonoxide" {
                    Value::Null
                } else {
                    get(block, &format!("european_aqi_{f}"), index)
                },
            )
        })
        .collect();
    let us: Map<String, Value> = POLLUTANTS
        .iter()
        .map(|(k, f)| (k.to_string(), get(block, &format!("us_aqi_{f}"), index)))
        .collect();
    let pollen: Map<String, Value> = POLLEN
        .iter()
        .map(|p| (p.to_string(), get(block, &format!("{p}_pollen"), index)))
        .collect();
    json!({
        "observedAt": observed_at,
        "europeanAqi": get(block, "european_aqi", index),
        "usAqi": get(block, "us_aqi", index),
        "uvIndex": get(block, "uv_index", index),
        "pollutants": pollutants,
        "europeanSubIndices": eu,
        "usSubIndices": us,
        "pollen": pollen,
    })
}

fn max_nullable(current: Value, candidate: &Value) -> Value {
    match (current.as_f64(), candidate.as_f64()) {
        (_, None) => current,
        (None, Some(_)) => candidate.clone(),
        (Some(a), Some(b)) => {
            if b > a {
                candidate.clone()
            } else {
                current
            }
        }
    }
}

/// Daily maximums per local date, in order, at most seven days.
fn daily(hourly: &Value) -> Vec<Value> {
    let mut days: Vec<Value> = Vec::new();
    for (i, t) in hourly["time"].as_array().into_iter().flatten().enumerate() {
        let date: String = t.as_str().unwrap_or("").chars().take(10).collect();
        if days.last().is_none_or(|d| d["date"] != date.as_str()) {
            days.push(json!({ "date": date, "europeanAqiMax": null, "usAqiMax": null, "uvIndexMax": null, "pm2_5Max": null, "pm10Max": null }));
        }
        let d = days.last_mut().unwrap();
        for (key, field) in [
            ("europeanAqiMax", "european_aqi"),
            ("usAqiMax", "us_aqi"),
            ("uvIndexMax", "uv_index"),
            ("pm2_5Max", "pm2_5"),
            ("pm10Max", "pm10"),
        ] {
            d[key] = max_nullable(d[key].take(), &hourly[field][i]);
        }
    }
    days.truncate(FORECAST_DAYS);
    days
}

pub fn normalize(v: &Value) -> Result<Value, String> {
    let tz = v["timezone"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or("Open-Meteo sent no time zone.")?;
    let offset = v["utc_offset_seconds"]
        .as_i64()
        .ok_or("Open-Meteo sent no UTC offset.")?;
    let current = &v["current"];
    let hourly = &v["hourly"];
    let times = hourly["time"]
        .as_array()
        .ok_or("Open-Meteo sent no hourly forecast.")?;
    let hours = times
        .iter()
        .enumerate()
        .map(|(i, t)| {
            Ok(point(
                hourly,
                Some(i),
                to_utc(t.as_str().unwrap_or(""), offset)?,
            ))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let now = to_utc(
        current["time"]
            .as_str()
            .ok_or("Open-Meteo sent no current reading.")?,
        offset,
    )?;
    Ok(json!({
        "timezone": tz,
        "utcOffsetSeconds": offset,
        "current": point(current, None, now),
        "hourly": hours,
        "daily": daily(hourly),
    }))
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let loc = &c.options["location"];
    let (Some(lat), Some(lon)) = (loc["latitude"].as_f64(), loc["longitude"].as_f64()) else {
        return Err("Choose a place in this widget's settings.".into());
    };
    let vars = VARIABLES.join(",");
    let url = format!(
        "https://air-quality-api.open-meteo.com/v1/air-quality?latitude={lat}&longitude={lon}&current={vars}&hourly={vars}&forecast_days={FORECAST_DAYS}&timezone=auto"
    );
    let client = c.st.client.clone();
    let v: Value = integrations::cached(
        format!("airquality:{lat}:{lon}"),
        Duration::from_secs(900),
        async move {
            let res = integrations::send(client.get(url)).await?;
            res.json::<Value>().await.map_err(Error::from)
        },
    )
    .await
    .map_err(|e| format!("Can't load air quality: {e}"))?;
    let mut out = normalize(&v)?;
    out["place"] = loc["name"].clone();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    fn sample() -> serde_json::Value {
        let mut current = json!({ "time": "2026-03-01T12:00", "european_aqi": 32, "us_aqi": 51, "uv_index": 2.5, "pm2_5": 8.1, "pm10": 12.0, "grass_pollen": null, "birch_pollen": 4.2 });
        current["european_aqi_pm10"] = json!(10);
        current["european_aqi_ozone"] = json!(30);
        current["us_aqi_carbon_monoxide"] = json!(3);
        json!({
            "timezone": "Europe/Paris",
            "utc_offset_seconds": 3600,
            "current": current,
            "hourly": {
                "time": ["2026-03-01T23:00", "2026-03-02T00:00", "2026-03-02T01:00"],
                "european_aqi": [20, null, 41],
                "us_aqi": [40, 60, null],
                "uv_index": [0, 0, 0],
                "pm2_5": [5, 6, 7],
                "pm10": [9, 8, 7]
            }
        })
    }

    #[test]
    fn normalizes_points_and_days() {
        let out = super::normalize(&sample()).unwrap();
        let cur = &out["current"];
        assert_eq!(cur["observedAt"], "2026-03-01T11:00:00.000Z");
        assert_eq!(cur["europeanAqi"], 32);
        assert_eq!(cur["pollutants"]["pm2_5"], 8.1);
        assert_eq!(cur["europeanSubIndices"]["ozone"], 30);
        assert_eq!(cur["europeanSubIndices"]["carbonMonoxide"], json!(null));
        assert_eq!(cur["usSubIndices"]["carbonMonoxide"], 3);
        assert_eq!(cur["pollen"]["birch"], 4.2);
        assert_eq!(cur["pollen"]["grass"], json!(null));
        assert_eq!(out["hourly"][1]["observedAt"], "2026-03-01T23:00:00.000Z");
        let days = out["daily"].as_array().unwrap();
        assert_eq!(days.len(), 2);
        assert_eq!(days[0]["date"], "2026-03-01");
        assert_eq!(days[1]["europeanAqiMax"], 41);
        assert_eq!(days[1]["usAqiMax"], 60);
        assert_eq!(days[1]["pm10Max"], 8);
    }
}
