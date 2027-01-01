//! The shared system model: one system health reading projected into what the views show,
//! with what each provider can and can't report. Ported from Homarr's
//! widgets/src/health-monitoring/model.ts (`projectHealthSystem`).
//!
//! Not a widget. The System info table (beszelsystemtable.rs) builds its rows from it, and
//! other system views can too. A reading the provider didn't send stays `None`: a view shows
//! it as unavailable rather than as zero.

use serde::Serialize;

use super::healthmonitoring::{names_match, same_device, visible_matches};
use crate::integrations::{FileSystem, SmartDisk, SystemHealthMonitoring};

/// Integration kinds that report one system's health (Homarr's
/// `healthMonitoringSystemIntegrationKinds`, plus Hearth's ReCasaOS). Proxmox reports a
/// cluster instead, so it isn't here.
pub const SYSTEM_KINDS: &[&str] = &[
    "openmediavault",
    "dashDot",
    "truenas",
    "unraid",
    "glances",
    "synology",
    "recasaos",
];

/// What a provider's load average means.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LoadUnit {
    /// Classic run-queue load, compared with the CPU count.
    Load,
    /// Average CPU use over the period, in percent (Dash.).
    Percent,
    /// The provider has no load average.
    None,
}

/// What a provider's storage health verdicts are about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum HealthScope {
    Disk,
    Pool,
    Volume,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Capabilities {
    pub load_unit: LoadUnit,
    pub health_scope: HealthScope,
    /// Reports available package updates.
    pub updates: bool,
    /// Reports whether a reboot is needed.
    pub reboot: bool,
}

/// Homarr's `getSystemCapabilities`.
pub fn capabilities(kind: &str) -> Capabilities {
    let c = |load_unit, health_scope, updates, reboot| Capabilities {
        load_unit,
        health_scope,
        updates,
        reboot,
    };
    use HealthScope as S;
    use LoadUnit as L;
    match kind {
        "openmediavault" => c(L::Load, S::Disk, true, true),
        "dashDot" => c(L::Percent, S::None, false, false),
        "truenas" => c(L::None, S::Pool, false, false),
        "unraid" | "glances" => c(L::None, S::Disk, false, false),
        "synology" => c(L::Load, S::Volume, true, true),
        "recasaos" => c(L::Load, S::Volume, true, true),
        _ => c(L::None, S::None, false, false),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Verdict {
    Healthy,
    Attention,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Memory {
    pub used: f64,
    pub available: f64,
    pub total: f64,
    pub percent: f64,
}

/// A file system, with the S.M.A.R.T. result of its disk when there is one, or a disk
/// without a file system.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Volume {
    pub id: String,
    pub name: String,
    pub percent: Option<f64>,
    pub used: Option<f64>,
    pub free: Option<f64>,
    pub total: Option<f64>,
    pub health: Verdict,
    pub temperature: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AlertKind {
    Reboot,
    Updates,
    Storage,
    Cpu,
    Memory,
    Capacity,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Alert {
    #[serde(rename = "type")]
    pub kind: AlertKind,
    pub count: u64,
}

/// Percentages at which CPU, memory and a volume count as an alert.
#[derive(Clone, Copy, Debug)]
pub struct Thresholds {
    pub cpu: f64,
    pub memory: f64,
    pub storage: f64,
}

impl Default for Thresholds {
    fn default() -> Self {
        Thresholds {
            cpu: 90.0,
            memory: 90.0,
            storage: 90.0,
        }
    }
}

/// Homarr's `HealthSystemSnapshot`: one observation of a system, ready to show.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub capabilities: Capabilities,
    /// False when there was no reading at all.
    pub available: bool,
    pub cpu_percent: Option<f64>,
    pub memory: Option<Memory>,
    /// CPU temperature, °C.
    pub temperature: Option<f64>,
    pub volumes: Vec<Volume>,
    /// The volume with the highest known use.
    pub fullest_volume: Option<Volume>,
    pub storage_health: Verdict,
    pub alerts: Vec<Alert>,
}

/// A finite, non-negative reading.
pub fn reading(v: Option<f64>) -> Option<f64> {
    v.filter(|v| v.is_finite() && *v >= 0.0)
}

/// A reading between 0 and 100.
pub fn percentage(v: Option<f64>) -> Option<f64> {
    reading(v).filter(|v| *v <= 100.0)
}

fn bytes(s: &str) -> Option<f64> {
    reading(s.trim().parse().ok())
}

fn memory(h: &SystemHealthMonitoring) -> Option<Memory> {
    let used = reading(h.mem_used_in_bytes)?;
    let available = reading(h.mem_available_in_bytes)?;
    let total = used + available;
    (total.is_finite() && total > 0.0).then_some(Memory {
        used,
        available,
        total,
        percent: used / total * 100.0,
    })
}

fn verdict(smart: Option<&SmartDisk>) -> Verdict {
    match smart.and_then(|s| s.healthy) {
        Some(true) => Verdict::Healthy,
        Some(false) => Verdict::Attention,
        None => Verdict::Unknown,
    }
}

fn volume(id: String, fs: Option<&FileSystem>, smart: Option<&SmartDisk>) -> Volume {
    let name = match (fs, smart) {
        (Some(f), Some(s)) if same_device(&s.device_name, &f.device_name) => s.device_name.clone(),
        (Some(f), _) => f.device_name.clone(),
        (None, Some(s)) => s.device_name.clone(),
        (None, None) => String::new(),
    };
    let used = fs.and_then(|f| bytes(&f.used));
    let free = fs.and_then(|f| bytes(&f.available));
    let total = used
        .zip(free)
        .map(|(u, f)| u + f)
        .filter(|t| t.is_finite() && *t > 0.0);
    Volume {
        id,
        name,
        percent: percentage(fs.map(|f| f.percentage)),
        used,
        free,
        total,
        health: verdict(smart),
        temperature: smart.and_then(|s| s.temperature).filter(|t| t.is_finite()),
    }
}

/// Homarr's `canSelectStorageVolumes`: the providers whose volumes people can choose. Others
/// always show every volume they report.
pub fn can_select_volumes(kind: &str) -> bool {
    matches!(kind, "openmediavault" | "synology")
}

/// Homarr's `projectHealthSystem`. `visible` limits the volumes as the health widget's
/// "Visible storage volumes" option does (device names, optionally `<integration id>:<name>`),
/// for the providers [`can_select_volumes`] allows; empty shows them all.
pub fn project(
    kind: &str,
    integration_id: &str,
    health: Option<&SystemHealthMonitoring>,
    visible: &[String],
    thresholds: Thresholds,
) -> Snapshot {
    let caps = capabilities(kind);
    let visible = if can_select_volumes(kind) {
        visible
    } else {
        &[]
    };
    let Some(h) = health else {
        return Snapshot {
            capabilities: caps,
            available: false,
            cpu_percent: None,
            memory: None,
            temperature: None,
            volumes: Vec::new(),
            fullest_volume: None,
            storage_health: Verdict::Unknown,
            alerts: Vec::new(),
        };
    };
    // Device names (sda1, nvme0n1p2) are matched across their forms only for providers whose
    // health verdicts are per disk; pool and volume names (TrueNAS, Synology) must be equal.
    let fuzzy = caps.health_scope == HealthScope::Disk;
    let same = |a: &str, b: &str| if fuzzy { names_match(a, b) } else { a == b };
    let shown = |name: &str| {
        visible.is_empty()
            || visible.iter().any(|v| {
                if fuzzy {
                    visible_matches(v, integration_id, name)
                } else {
                    match v.split_once(':') {
                        Some((id, n)) => id == integration_id && n == name,
                        None => v == name,
                    }
                }
            })
    };
    let smart: Vec<&SmartDisk> = h.smart.iter().filter(|s| shown(&s.device_name)).collect();
    let mut matched = vec![false; smart.len()];
    let mut volumes: Vec<Volume> = h
        .file_system
        .iter()
        .filter(|f| shown(&f.device_name))
        .enumerate()
        .map(|(i, f)| {
            let s = smart
                .iter()
                .position(|s| same(&s.device_name, &f.device_name));
            if let Some(at) = s {
                matched[at] = true;
            }
            volume(
                format!("filesystem:{}:{i}", f.device_name),
                Some(f),
                s.map(|at| smart[at]),
            )
        })
        .collect();
    for (i, s) in smart.iter().enumerate() {
        if !matched[i] {
            volumes.push(volume(
                format!("smart:{}:{i}", s.device_name),
                None,
                Some(s),
            ));
        }
    }
    let fullest_volume = volumes
        .iter()
        .filter(|v| v.percent.is_some())
        .fold(None::<&Volume>, |best, v| match best {
            Some(b) if b.percent >= v.percent => Some(b),
            _ => Some(v),
        })
        .cloned();
    let unhealthy = smart.iter().filter(|s| s.healthy == Some(false)).count() as u64;
    let storage_health = if unhealthy > 0 {
        Verdict::Attention
    } else if !volumes.is_empty() && volumes.iter().all(|v| v.health == Verdict::Healthy) {
        Verdict::Healthy
    } else {
        Verdict::Unknown
    };
    let cpu_percent = percentage(h.cpu_utilization);
    let memory = memory(h);

    let mut alerts = Vec::new();
    let mut alert = |kind, count| alerts.push(Alert { kind, count });
    if caps.reboot && h.reboot_required == Some(true) {
        alert(AlertKind::Reboot, 1);
    }
    if let Some(n) = h.available_pkg_updates.filter(|n| caps.updates && *n > 0) {
        alert(AlertKind::Updates, n);
    }
    if unhealthy > 0 {
        alert(AlertKind::Storage, unhealthy);
    }
    // A disk that needs attention already has its own alert.
    let full = volumes
        .iter()
        .filter(|v| v.health != Verdict::Attention)
        .filter(|v| v.percent.is_some_and(|p| p >= thresholds.storage))
        .count() as u64;
    if full > 0 {
        alert(AlertKind::Capacity, full);
    }
    if cpu_percent.is_some_and(|c| c >= thresholds.cpu) {
        alert(AlertKind::Cpu, 1);
    }
    if memory
        .as_ref()
        .is_some_and(|m| m.percent >= thresholds.memory)
    {
        alert(AlertKind::Memory, 1);
    }

    Snapshot {
        capabilities: caps,
        available: true,
        cpu_percent,
        memory,
        temperature: h.cpu_temp.filter(|t| t.is_finite()),
        volumes,
        fullest_volume,
        storage_health,
        alerts,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fs(name: &str, used: &str, available: &str, percentage: f64) -> FileSystem {
        FileSystem {
            device_name: name.into(),
            used: used.into(),
            available: available.into(),
            percentage,
        }
    }

    fn smart(name: &str, healthy: Option<bool>) -> SmartDisk {
        SmartDisk {
            device_name: name.into(),
            temperature: Some(35.0),
            overall_status: String::new(),
            healthy,
        }
    }

    #[test]
    fn every_system_kind_has_capabilities() {
        // Each kind is listed, not left to the "unknown provider" fallback (Dash. reports no
        // storage health, but it does report its load).
        for kind in SYSTEM_KINDS {
            assert_ne!(capabilities(kind), capabilities("unknown"), "{kind}");
        }
        assert_eq!(capabilities("dashDot").load_unit, LoadUnit::Percent);
        assert_eq!(capabilities("glances").load_unit, LoadUnit::None);
        assert_eq!(capabilities("beszel"), capabilities("unknown"));
    }

    #[test]
    fn no_reading_is_unavailable() {
        let s = project("synology", "i1", None, &[], Thresholds::default());
        assert!(!s.available);
        assert_eq!(s.cpu_percent, None);
        assert_eq!(s.memory, None);
        assert_eq!(s.storage_health, Verdict::Unknown);
    }

    #[test]
    fn projects_readings_volumes_and_alerts() {
        let h = SystemHealthMonitoring {
            cpu_utilization: Some(95.0),
            mem_used_in_bytes: Some(3.0),
            mem_available_in_bytes: Some(1.0),
            cpu_temp: Some(51.0),
            reboot_required: Some(true),
            available_pkg_updates: Some(3),
            file_system: vec![
                fs("/dev/sda1", "60", "40", 60.0),
                fs("/dev/sdb1", "95", "5", 95.0),
            ],
            smart: vec![
                smart("/dev/sda", Some(true)),
                smart("/dev/sdb", Some(true)),
                smart("/dev/sdc", Some(false)),
            ],
            ..Default::default()
        };
        let s = project("openmediavault", "i1", Some(&h), &[], Thresholds::default());
        assert!(s.available);
        assert_eq!(s.cpu_percent, Some(95.0));
        assert_eq!(s.memory.as_ref().map(|m| m.percent), Some(75.0));
        assert_eq!(s.memory.as_ref().map(|m| m.total), Some(4.0));
        assert_eq!(s.temperature, Some(51.0));
        // Two file systems, plus the disk without one.
        assert_eq!(
            s.volumes
                .iter()
                .map(|v| v.name.as_str())
                .collect::<Vec<_>>(),
            ["/dev/sda", "/dev/sdb", "/dev/sdc"]
        );
        assert_eq!(s.volumes[0].total, Some(100.0));
        assert_eq!(s.volumes[2].percent, None);
        assert_eq!(s.fullest_volume.as_ref().unwrap().name, "/dev/sdb");
        assert_eq!(s.storage_health, Verdict::Attention);
        let kinds: Vec<_> = s.alerts.iter().map(|a| (a.kind, a.count)).collect();
        assert_eq!(
            kinds,
            [
                (AlertKind::Reboot, 1),
                (AlertKind::Updates, 3),
                (AlertKind::Storage, 1),
                (AlertKind::Capacity, 1),
                (AlertKind::Cpu, 1),
            ]
        );

        // A provider that doesn't report updates or reboots gets no alerts for them, and one
        // whose volumes can't be chosen ignores the visible-volume filter, as upstream.
        let s = project(
            "unraid",
            "i1",
            Some(&h),
            &["sda".into()],
            Thresholds::default(),
        );
        assert_eq!(s.volumes.len(), 3);
        assert!(
            s.alerts
                .iter()
                .all(|a| !matches!(a.kind, AlertKind::Reboot | AlertKind::Updates))
        );
        // OpenMediaVault's can be chosen: the filter keeps only the chosen disk, and the
        // full volume it hides no longer raises an alert.
        let s = project(
            "openmediavault",
            "i1",
            Some(&h),
            &["sda".into()],
            Thresholds::default(),
        );
        assert_eq!(s.volumes.len(), 1);
        assert_eq!(s.storage_health, Verdict::Healthy);
        assert!(s.alerts.iter().all(|a| a.kind != AlertKind::Capacity));
    }

    #[test]
    fn only_disk_scoped_providers_match_device_names_loosely() {
        let h = SystemHealthMonitoring {
            file_system: vec![fs("sda1", "1", "1", 50.0)],
            smart: vec![smart("sda", Some(false))],
            ..Default::default()
        };
        // OpenMediaVault's verdicts are per disk: the partition takes its disk's result.
        let s = project("openmediavault", "i1", Some(&h), &[], Thresholds::default());
        assert_eq!(s.volumes.len(), 1);
        assert_eq!(s.volumes[0].name, "sda");
        assert_eq!(s.volumes[0].health, Verdict::Attention);
        let s = project(
            "openmediavault",
            "i1",
            Some(&h),
            &["/dev/sda".into()],
            Thresholds::default(),
        );
        assert_eq!(s.volumes.len(), 1);
        // Synology's are per volume: different names are different things.
        let s = project("synology", "i1", Some(&h), &[], Thresholds::default());
        assert_eq!(s.volumes.len(), 2);
        assert_eq!(
            (s.volumes[0].name.as_str(), s.volumes[0].health),
            ("sda1", Verdict::Unknown)
        );
        assert_eq!(s.volumes[1].name, "sda");
        let s = project(
            "synology",
            "i1",
            Some(&h),
            &["/dev/sda".into()],
            Thresholds::default(),
        );
        assert!(s.volumes.is_empty());
        let s = project(
            "synology",
            "i1",
            Some(&h),
            &["i1:sda1".into()],
            Thresholds::default(),
        );
        assert_eq!(s.volumes.len(), 1);
    }

    #[test]
    fn missing_and_invalid_readings_stay_unknown() {
        let h = SystemHealthMonitoring {
            cpu_utilization: Some(140.0),
            mem_used_in_bytes: Some(1.0),
            mem_available_in_bytes: None,
            cpu_temp: Some(f64::NAN),
            file_system: vec![fs("tank", "x", "", f64::NAN)],
            ..Default::default()
        };
        let s = project("truenas", "i1", Some(&h), &[], Thresholds::default());
        assert_eq!(s.cpu_percent, None);
        assert_eq!(s.memory, None);
        assert_eq!(s.temperature, None);
        assert_eq!(s.volumes[0].percent, None);
        assert_eq!(s.volumes[0].total, None);
        assert_eq!(s.fullest_volume, None);
        assert!(s.alerts.is_empty());
    }
}
