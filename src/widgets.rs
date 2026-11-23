//! The glanceable bits in the header: weather and this machine's resources.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::Value;
use sysinfo::{Disks, System};

use crate::settings::Settings;

// --- weather (Open-Meteo: free, no API key) ----------------------------------------------

#[derive(Clone, Serialize)]
pub struct Weather {
    pub place: String,
    pub temp: f64,
    pub feels: f64,
    pub high: f64,
    pub low: f64,
    pub code: i64,
    pub day: bool,
    pub unit: &'static str,
    pub summary: &'static str,
}

#[derive(Default)]
pub struct WeatherCache {
    entry: Mutex<Option<(Instant, String, Weather)>>,
}

const WEATHER_TTL: Duration = Duration::from_secs(600);

impl WeatherCache {
    pub async fn get(&self, client: &reqwest::Client, s: &Settings) -> Result<Weather, String> {
        let key = format!("{}:{}:{}", s.weather_lat, s.weather_lon, s.fahrenheit);
        if let Some((at, k, w)) = &*self.entry.lock().unwrap()
            && *k == key && at.elapsed() < WEATHER_TTL {
                return Ok(w.clone());
            }
        let url = format!(
            "https://api.open-meteo.com/v1/forecast?latitude={}&longitude={}\
             &current=temperature_2m,apparent_temperature,weather_code,is_day\
             &daily=temperature_2m_max,temperature_2m_min&forecast_days=1&timezone=auto{}",
            s.weather_lat,
            s.weather_lon,
            if s.fahrenheit { "&temperature_unit=fahrenheit" } else { "" }
        );
        let v: Value = client
            .get(url)
            .send()
            .await
            .map_err(|_| "Can't reach the weather service.".to_string())?
            .json()
            .await
            .map_err(|_| "The weather service sent something unexpected.".to_string())?;
        let c = &v["current"];
        let code = c["weather_code"].as_i64().ok_or("No weather for that place.")?;
        let w = Weather {
            place: s.weather_place.clone(),
            temp: c["temperature_2m"].as_f64().unwrap_or(0.0),
            feels: c["apparent_temperature"].as_f64().unwrap_or(0.0),
            high: v["daily"]["temperature_2m_max"][0].as_f64().unwrap_or(0.0),
            low: v["daily"]["temperature_2m_min"][0].as_f64().unwrap_or(0.0),
            code,
            day: c["is_day"].as_i64() == Some(1),
            unit: if s.fahrenheit { "°F" } else { "°C" },
            summary: wmo(code),
        };
        *self.entry.lock().unwrap() = Some((Instant::now(), key, w.clone()));
        Ok(w)
    }
}

/// WMO weather interpretation codes, as Open-Meteo reports them.
fn wmo(code: i64) -> &'static str {
    match code {
        0 => "Clear",
        1 => "Mostly clear",
        2 => "Partly cloudy",
        3 => "Overcast",
        45 | 48 => "Fog",
        51..=57 => "Drizzle",
        61..=67 => "Rain",
        71..=77 => "Snow",
        80..=82 => "Showers",
        85 | 86 => "Snow showers",
        95..=99 => "Thunderstorm",
        _ => "—",
    }
}

#[derive(Serialize)]
pub struct Place {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
}

pub async fn geocode(client: &reqwest::Client, q: &str) -> Result<Vec<Place>, String> {
    let v: Value = client
        .get("https://geocoding-api.open-meteo.com/v1/search")
        .query(&[("name", q), ("count", "6"), ("format", "json")])
        .send()
        .await
        .map_err(|_| "Can't reach the place search.".to_string())?
        .json()
        .await
        .map_err(|_| "The place search sent something unexpected.".to_string())?;
    Ok(v["results"]
        .as_array()
        .map(|rs| {
            rs.iter()
                .filter_map(|r| {
                    let parts: Vec<&str> = [&r["name"], &r["admin1"], &r["country"]]
                        .iter()
                        .filter_map(|p| p.as_str())
                        .collect();
                    Some(Place { name: parts.join(", "), lat: r["latitude"].as_f64()?, lon: r["longitude"].as_f64()? })
                })
                .collect()
        })
        .unwrap_or_default())
}

// --- system resources ------------------------------------------------------------------

#[derive(Serialize)]
pub struct Resources {
    pub cpu: f32,
    pub mem_used: u64,
    pub mem_total: u64,
    pub disk_used: u64,
    pub disk_total: u64,
    pub uptime: u64,
    pub load: f64,
}

/// This machine's readings; `None` where the platform doesn't offer them.
pub struct Machine {
    sys: Mutex<Option<(System, Instant)>>,
}

impl Default for Machine {
    fn default() -> Self {
        let sys = System::new().ok().map(|mut sys| {
            sys.refresh_cpu_usage();
            sys.refresh_memory();
            (sys, Instant::now())
        });
        Machine { sys: Mutex::new(sys) }
    }
}

impl Machine {
    pub fn read(&self, disk_path: &str) -> Option<Resources> {
        let mut guard = self.sys.lock().unwrap();
        let (sys, at) = guard.as_mut()?;
        // CPU usage is measured between two refreshes; skip refreshing when asked too often.
        if at.elapsed() >= sysinfo::MINIMUM_CPU_UPDATE_INTERVAL {
            sys.refresh_cpu_usage();
            sys.refresh_memory();
            *at = Instant::now();
        }
        let disks = Disks::new_with_refreshed_list().ok();
        // The disk mounted at the chosen path, or the closest mount above it.
        let disk = disks
            .as_ref()
            .map_or(&[][..], |d| &d[..])
            .iter()
            .filter(|d| std::path::Path::new(disk_path).starts_with(d.mount_point()))
            .max_by_key(|d| d.mount_point().as_os_str().len());
        let (disk_used, disk_total) =
            disk.map_or((0, 0), |d| (d.total_space().saturating_sub(d.available_space()), d.total_space()));
        Some(Resources {
            cpu: sys.global_cpu_usage(),
            mem_used: sys.used_memory(),
            mem_total: sys.total_memory(),
            disk_used,
            disk_total,
            uptime: System::uptime().unwrap_or(0),
            load: System::load_average().map_or(0.0, |l| l.one),
        })
    }
}
