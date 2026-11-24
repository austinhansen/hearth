//! This machine's resources, for the "system resources" and "system disks" widgets.

use std::sync::Mutex;
use std::time::Instant;

use serde::Serialize;
use sysinfo::{Components, Disks, Networks, System};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Resources {
    /// Percent, all cores.
    pub cpu: f32,
    pub cpu_cores: Vec<f32>,
    pub cpu_name: String,
    pub mem_used: u64,
    pub mem_total: u64,
    pub swap_used: u64,
    pub swap_total: u64,
    /// Bytes per second since the last reading.
    pub net_down: f64,
    pub net_up: f64,
    pub uptime: u64,
    pub load: [f64; 3],
    pub host: String,
    pub os: String,
    pub cpu_temp: Option<f32>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskInfo {
    pub name: String,
    pub mount: String,
    pub fs: String,
    pub total: u64,
    pub used: u64,
}

struct State {
    sys: System,
    nets: Networks,
    at: Instant,
    /// Last network rates, kept between readings closer together than a second.
    rates: (f64, f64),
}

pub struct Machine {
    state: Mutex<Option<State>>,
}

impl Default for Machine {
    fn default() -> Self {
        let state = System::new().ok().and_then(|mut sys| {
            sys.refresh_cpu_usage();
            sys.refresh_memory();
            Some(State {
                sys,
                nets: Networks::new_with_refreshed_list().ok()?,
                at: Instant::now(),
                rates: (0.0, 0.0),
            })
        });
        Machine {
            state: Mutex::new(state),
        }
    }
}

impl Machine {
    pub fn resources(&self) -> Option<Resources> {
        let mut guard = self.state.lock().unwrap();
        let st = guard.as_mut()?;
        let elapsed = st.at.elapsed();
        if elapsed >= sysinfo::MINIMUM_CPU_UPDATE_INTERVAL {
            st.sys.refresh_cpu_usage();
            st.sys.refresh_memory();
            let _ = st.nets.refresh(true);
            let secs = elapsed.as_secs_f64().max(0.001);
            let (rx, tx) = st.nets.iter().fold((0u64, 0u64), |(r, t), (_, n)| {
                (r + n.received(), t + n.transmitted())
            });
            st.rates = (rx as f64 / secs, tx as f64 / secs);
            st.at = Instant::now();
        }
        let load = System::load_average().map_or([0.0; 3], |l| [l.one, l.five, l.fifteen]);
        let cpu_temp = Components::new_with_refreshed_list().ok().and_then(|c| {
            c.iter()
                .filter(|c| {
                    let l = c.label().to_lowercase();
                    l.contains("cpu")
                        || l.contains("package")
                        || l.contains("tctl")
                        || l.contains("core")
                })
                .filter_map(|c| c.temperature())
                .reduce(f32::max)
        });
        Some(Resources {
            cpu: st.sys.global_cpu_usage(),
            cpu_cores: st.sys.cpus().iter().map(|c| c.usage()).collect(),
            cpu_name: st
                .sys
                .cpus()
                .first()
                .map(|c| c.brand().trim().to_string())
                .unwrap_or_default(),
            mem_used: st.sys.used_memory(),
            mem_total: st.sys.total_memory(),
            swap_used: st.sys.used_swap(),
            swap_total: st.sys.total_swap(),
            net_down: st.rates.0,
            net_up: st.rates.1,
            uptime: System::uptime().unwrap_or(0),
            load,
            host: System::host_name().unwrap_or_default(),
            os: System::long_os_version().unwrap_or_default(),
            cpu_temp,
        })
    }

    pub fn disks(&self) -> Vec<DiskInfo> {
        let Ok(disks) = Disks::new_with_refreshed_list() else {
            return Vec::new();
        };
        let mut seen = std::collections::HashSet::new();
        disks
            .iter()
            .filter(|d| d.total_space() > 0)
            // The same device mounted twice (bind mounts in containers) counts once.
            .filter(|d| seen.insert(d.name().to_string_lossy().to_string()))
            .map(|d| DiskInfo {
                name: d.name().to_string_lossy().to_string(),
                mount: d.mount_point().to_string_lossy().to_string(),
                fs: d.file_system().to_string_lossy().to_string(),
                total: d.total_space(),
                used: d.total_space().saturating_sub(d.available_space()),
            })
            .collect()
    }
}
