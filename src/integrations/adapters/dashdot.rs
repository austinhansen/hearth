//! Dash.: system health from dashdot's info and load endpoints.
//! Ported from Homarr's dashdot/dashdot-integration.ts.
//!
//! Dash. has no load average, so, like Homarr, we keep the CPU samples we read and average
//! those of the last 1, 5 and 15 minutes. A window without samples has no average, and
//! readings dashdot doesn't send (its CPU or RAM widget turned off) are unavailable.

use std::collections::{HashMap, VecDeque};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::util::{num, opt_num, text};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("dashDot", |c| Box::pin(test(c)));
    r.health_system.insert("dashDot", |c| Box::pin(system(c)));
    r.stats.insert("dashDot", |c| {
        Box::pin(async move { Ok(super::util::system_stats(&system(c).await?)) })
    });
}

/// Per-integration CPU samples (average load across cores), newest first.
static HISTORY: LazyLock<Mutex<HashMap<String, VecDeque<(Instant, f64)>>>> =
    LazyLock::new(Default::default);

async fn test(c: Ctx) -> R<()> {
    c.json::<Value>(c.get("/info")).await.map(|_| ())
}

/// Some endpoints answer an empty body when that part of dashdot is turned off.
async fn optional_json(c: &Ctx, path: &str) -> R<Option<Value>> {
    let body = c.text(c.get(path)).await?;
    if body.trim().is_empty() {
        return Ok(None);
    }
    Ok(Some(serde_json::from_str(&body)?))
}

async fn system(c: Ctx) -> R<SystemHealthMonitoring> {
    let (info, cpu, ram, storage) = tokio::try_join!(
        c.json::<Value>(c.get("/info")),
        optional_json(&c, "/load/cpu"),
        c.json::<Value>(c.get("/load/ram")),
        optional_json(&c, "/load/storage"),
    )?;
    let cpu = cpu.unwrap_or(Value::Array(vec![]));
    let now = Instant::now();
    let history = {
        let mut all = HISTORY.lock().unwrap();
        let h = all.entry(c.integ.id.clone()).or_default();
        record(h, now, average_load(&cpu))
    };
    map(&info, &cpu, &ram, storage.as_ref(), &history)
}

/// The longest load average window.
const WINDOW: Duration = Duration::from_secs(15 * 60);

/// A safety cap on kept samples: one a second for the whole window. The window, not the
/// count, bounds the history, so frequent refreshes never shorten the averages.
const MAX_SAMPLES: usize = 15 * 60;

/// Adds the newest CPU sample (if dashdot sent one), drops samples older than the window
/// and gives each kept sample's age, newest first.
fn record(
    h: &mut VecDeque<(Instant, f64)>,
    now: Instant,
    load: Option<f64>,
) -> Vec<(Duration, f64)> {
    if let Some(load) = load {
        h.push_front((now, load));
    }
    h.retain(|(at, _)| now.duration_since(*at) <= WINDOW);
    h.truncate(MAX_SAMPLES);
    h.iter()
        .map(|(at, l)| (now.duration_since(*at), *l))
        .collect()
}

/// The average load across cores, or None when dashdot sent no cores.
fn average_load(cores: &Value) -> Option<f64> {
    let cores = cores.as_array().filter(|a| !a.is_empty())?;
    Some(cores.iter().map(|c| num(&c["load"])).sum::<f64>() / cores.len() as f64)
}

/// The rounded mean of the samples at most `minutes` old, if there are any.
fn average_since(history: &[(Duration, f64)], minutes: u64) -> Option<f64> {
    let window = Duration::from_secs(minutes * 60);
    let samples: Vec<f64> = history
        .iter()
        .filter(|(age, _)| *age <= window)
        .map(|(_, l)| *l)
        .collect();
    (!samples.is_empty()).then(|| (samples.iter().sum::<f64>() / samples.len() as f64).round())
}

fn map(
    info: &Value,
    cpu: &Value,
    ram: &Value,
    storage: Option<&Value>,
    history: &[(Duration, f64)],
) -> R<SystemHealthMonitoring> {
    if !info["os"].is_object() || !info["ram"].is_object() {
        return Err(Error::Parse("no system info".into()));
    }
    let cores = cpu.as_array().map(Vec::as_slice).unwrap_or_default();
    // Not every core reports a temperature.
    let temps: Vec<f64> = cores
        .iter()
        .filter_map(|c| opt_num(&c["temp"]).filter(|t| *t >= 0.0))
        .collect();
    let temp = (!temps.is_empty()).then(|| temps.iter().sum::<f64>() / temps.len() as f64);
    let cpu_utilization = average_load(cpu);
    // An empty object when dashdot's RAM widget is turned off.
    let mem_used = opt_num(&ram["load"]);
    let mem_total = opt_num(&info["ram"]["size"]);
    let loads: Vec<f64> = storage
        .and_then(Value::as_array)
        .map(|a| a.iter().map(num).collect())
        .unwrap_or_default();
    let file_system = info["storage"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(i, s)| {
            let used = *loads.get(i)?;
            let size = num(&s["size"]);
            if !used.is_finite() || used < 0.0 || size <= 0.0 {
                return None;
            }
            let disks: Vec<String> = s["disks"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|d| text(&d["device"]))
                .collect();
            Some(FileSystem {
                device_name: format!("Storage {}: ({})", i + 1, disks.join(", ")),
                used: format!("{used}"),
                available: format!("{}", (size - used).max(0.0)),
                percentage: used / size * 100.0,
            })
        })
        .collect();
    let (brand, model) = (text(&info["cpu"]["brand"]), text(&info["cpu"]["model"]));
    let os = &info["os"];
    Ok(SystemHealthMonitoring {
        version: format!(
            "{} {} ({})",
            text(&os["distro"]),
            text(&os["release"]),
            text(&os["kernel"])
        ),
        cpu_model_name: if model.is_empty() {
            format!("Unknown Model ({brand})")
        } else {
            format!("{model} ({brand})")
        },
        cpu_utilization,
        mem_used_in_bytes: mem_used,
        mem_available_in_bytes: mem_used.zip(mem_total).map(|(used, total)| total - used),
        mem_total_in_bytes: mem_total,
        uptime: opt_num(&os["uptime"]),
        load_average: cpu_utilization.map(|_| LoadAverage {
            one: average_since(history, 1),
            five: average_since(history, 5),
            fifteen: average_since(history, 15),
        }),
        // Dash. doesn't report updates or whether a reboot is needed.
        reboot_required: None,
        available_pkg_updates: None,
        cpu_temp: temp,
        file_system,
        // Dash. doesn't report S.M.A.R.T. data.
        smart: vec![],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn maps_like_homarr_spec() {
        let info = json!({
            "os": { "distro": "Linux", "kernel": "6.0", "release": "1", "uptime": 60 },
            "cpu": { "brand": "Intel", "model": "Test CPU" },
            "ram": { "size": 16_000 },
            "storage": [{ "size": 1_000, "disks": [{ "device": "sda", "brand": "Test", "type": "SSD" }] }],
            "gpu": { "layout": [{ "brand": "Test GPU" }] }
        });
        let cpu = json!([{ "load": 10, "temp": 40 }, { "load": 20, "temp": 50 }]);
        let s = map(
            &info,
            &cpu,
            &json!({ "load": 4_000 }),
            Some(&json!([250])),
            &[(secs(0), 15.0), (secs(120), 25.0)],
        )
        .unwrap();
        assert_eq!(s.cpu_utilization, Some(15.0));
        assert_eq!(
            (s.mem_used_in_bytes, s.mem_available_in_bytes),
            (Some(4000.0), Some(12000.0))
        );
        assert_eq!(s.mem_total_in_bytes, Some(16000.0));
        assert_eq!(s.uptime, Some(60.0));
        // Dash. doesn't say, so these are unknown rather than "no".
        assert_eq!(s.reboot_required, None);
        assert_eq!(s.available_pkg_updates, None);
        assert_eq!(s.file_system[0].used, "250");
        assert_eq!(s.file_system[0].available, "750");
        assert_eq!(s.file_system[0].percentage, 25.0);
        assert_eq!(s.file_system[0].device_name, "Storage 1: (sda)");
        assert_eq!(s.cpu_model_name, "Test CPU (Intel)");
        assert_eq!(s.version, "Linux 1 (6.0)");
        assert_eq!(s.cpu_temp, Some(45.0));
        let la = s.load_average.unwrap();
        assert_eq!(
            (la.one, la.five, la.fifteen),
            (Some(15.0), Some(20.0), Some(20.0))
        );
    }

    fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn frequent_samples_still_cover_the_whole_window() {
        // A sample every 5 seconds for 20 minutes: far more than 100 samples.
        let start = Instant::now();
        let mut h = VecDeque::new();
        let mut history = vec![];
        for i in 0..=240u64 {
            let load = if i * 5 >= 20 * 60 - 60 { 90.0 } else { 10.0 };
            history = record(&mut h, start + secs(i * 5), Some(load));
        }
        // Samples back to 15 minutes are kept; older ones are dropped.
        assert_eq!(history.len(), 181);
        assert_eq!(history.last().unwrap().0, secs(15 * 60));
        // The last minute (13 samples at 90) shows up diluted over 5 and 15 minutes.
        assert_eq!(average_since(&history, 1), Some(90.0));
        assert_eq!(
            average_since(&history, 5),
            Some(((13.0 * 90.0 + 48.0 * 10.0) / 61.0_f64).round())
        );
        assert_eq!(
            average_since(&history, 15),
            Some(((13.0 * 90.0 + 168.0 * 10.0) / 181.0_f64).round())
        );
        // No new CPU sample: the history only ages.
        let aged = record(&mut h, start + secs(1200 + 60), None);
        assert_eq!(aged.first().unwrap().0, secs(60));
    }

    #[test]
    fn averages_load_over_minutes_of_samples() {
        let history = [(secs(10), 10.0), (secs(200), 30.0), (secs(600), 50.0)];
        assert_eq!(average_since(&history, 1), Some(10.0));
        assert_eq!(average_since(&history, 5), Some(20.0));
        assert_eq!(average_since(&history, 15), Some(30.0));
        // No sample in the last minute: that average is unknown, not 0.
        assert_eq!(average_since(&history[1..], 1), None);
        assert_eq!(average_since(&[], 15), None);
    }

    #[test]
    fn missing_readings_are_unavailable() {
        let info = json!({
            "os": { "distro": "D", "kernel": "k", "release": "r" },
            "cpu": { "brand": "AMD", "model": "X" },
            "ram": { "size": 10 }
        });
        // CPU and RAM widgets turned off in dashdot, and a core without a temperature.
        let s = map(&info, &json!([]), &json!({}), None, &[(secs(0), 5.0)]).unwrap();
        assert_eq!(s.cpu_utilization, None);
        assert_eq!(s.cpu_temp, None);
        assert!(s.load_average.is_none());
        assert_eq!(
            (s.mem_used_in_bytes, s.mem_available_in_bytes),
            (None, None)
        );
        assert_eq!(s.mem_total_in_bytes, Some(10.0));
        assert_eq!(s.uptime, None);
        let cpu = json!([{ "load": 10, "temp": null }, { "load": 30, "temp": 50 }]);
        let s = map(&info, &cpu, &json!({ "load": 0 }), None, &[]).unwrap();
        assert_eq!(s.cpu_temp, Some(50.0));
        assert_eq!(s.cpu_utilization, Some(20.0));
        assert_eq!(s.mem_used_in_bytes, Some(0.0));
        let la = s.load_average.unwrap();
        assert_eq!((la.one, la.five, la.fifteen), (None, None, None));
    }

    #[test]
    fn skips_unavailable_drives_and_disabled_cpu() {
        let info = json!({
            "os": { "distro": "D", "kernel": "k", "release": "r", "uptime": 1 },
            "cpu": { "brand": "AMD", "model": "" },
            "ram": { "size": 10 },
            "storage": [{ "size": 0, "disks": [] }, { "size": 100, "disks": [{ "device": "sdb" }] }]
        });
        let s = map(&info, &json!([]), &json!({}), Some(&json!([5, 50])), &[]).unwrap();
        assert_eq!(s.cpu_model_name, "Unknown Model (AMD)");
        assert_eq!(s.file_system.len(), 1);
        assert_eq!(s.file_system[0].device_name, "Storage 2: (sdb)");
        assert_eq!(s.cpu_utilization, None);
    }
}
