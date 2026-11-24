//! The "patchmon" widget: host patch status from PatchMon, with a compliance ring, colored
//! stats and the OS spread. Ported from Homarr's widgets/src/patchmon.

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef, to_value};

const MODES: &[(&str, &str)] = &[
    ("absolute", "Absolute count"),
    ("percent", "Percent of total hosts"),
];

/// One stat's threshold options, defaulting to Homarr's PATCHMON_STAT_COLOR_PRESETS.
struct Threshold {
    mode_key: &'static str,
    mode_label: &'static str,
    mode: &'static str,
    warn_key: &'static str,
    warn_label: &'static str,
    warn: f64,
    crit_key: &'static str,
    crit_label: &'static str,
    crit: f64,
}

const THRESHOLDS: &[Threshold] = &[
    Threshold {
        mode_key: "hostsNeedingUpdatesThresholdMode",
        mode_label: "Needs updates: compare as",
        mode: "absolute",
        warn_key: "hostsNeedingUpdatesWarningAt",
        warn_label: "Needs updates: warning at",
        warn: 1.0,
        crit_key: "hostsNeedingUpdatesCriticalAt",
        crit_label: "Needs updates: critical at",
        crit: 5.0,
    },
    Threshold {
        mode_key: "securityUpdatesThresholdMode",
        mode_label: "Security updates: compare as",
        mode: "absolute",
        warn_key: "securityUpdatesWarningAt",
        warn_label: "Security updates: warning at",
        warn: 1.0,
        crit_key: "securityUpdatesCriticalAt",
        crit_label: "Security updates: critical at",
        crit: 10.0,
    },
    Threshold {
        mode_key: "hostsWithSecurityUpdatesThresholdMode",
        mode_label: "Hosts with security updates: compare as",
        mode: "absolute",
        warn_key: "hostsWithSecurityUpdatesWarningAt",
        warn_label: "Hosts with security updates: warning at",
        warn: 1.0,
        crit_key: "hostsWithSecurityUpdatesCriticalAt",
        crit_label: "Hosts with security updates: critical at",
        crit: 1.0,
    },
    Threshold {
        mode_key: "upToDateHostsThresholdMode",
        mode_label: "Up-to-date hosts: compare as",
        mode: "percent",
        warn_key: "upToDateHostsWarningAt",
        warn_label: "Up-to-date hosts: yellow at or above",
        warn: 90.0,
        crit_key: "upToDateHostsCriticalAt",
        crit_label: "Up-to-date hosts: red below",
        crit: 90.0,
    },
    Threshold {
        mode_key: "totalOutdatedPackagesThresholdMode",
        mode_label: "Outdated packages: compare as",
        mode: "absolute",
        warn_key: "totalOutdatedPackagesWarningAt",
        warn_label: "Outdated packages: warning at",
        warn: 1.0,
        crit_key: "totalOutdatedPackagesCriticalAt",
        crit_label: "Outdated packages: critical at",
        crit: 50.0,
    },
];

pub fn register(r: &mut Registry) {
    let mut def = WidgetDef::new("patchmon", "PatchMon", "shield")
        .describe("Overview of host patch status from PatchMon.")
        .integrations(&["patchmon"])
        .max_integrations(1)
        .size(2, 2)
        .refresh(60)
        .opt(Opt::switch("showComplianceHero", "Show compliance ring", true).help("A ring with the share of hosts that are up to date."))
        .opt(Opt::switch("showTotalHosts", "Show total hosts", true).help("The number of monitored hosts."))
        .opt(Opt::switch("showHostsNeedingUpdates", "Show hosts needing updates", true).help("Hosts with at least one outdated package."))
        .opt(Opt::switch("showSecurityUpdates", "Show security updates", true).help("The number of security updates available."))
        .opt(Opt::switch("showUpToDateHosts", "Show up-to-date hosts", false).help("Hosts with no outdated packages."))
        .opt(Opt::switch("showHostsWithSecurityUpdates", "Show hosts with security updates", false).help("Hosts that need security patches."))
        .opt(Opt::switch("showRecentUpdates24h", "Show recent updates (24h)", false).help("Updates applied in the last 24 hours."))
        .opt(Opt::switch("showTotalOutdatedPackages", "Show outdated packages", false).help("Outdated packages across all hosts."))
        .opt(Opt::switch("showTotalRepos", "Show repositories", false).help("Active repositories being monitored."))
        .opt(Opt::switch("enableThresholdColors", "Color values by severity", true).help("Green, yellow or red depending on how many hosts are affected."))
        .opt(
            Opt::switch("useCustomThresholds", "Advanced thresholds", false)
                .help("Set your own warning and critical levels per stat, as counts or as a share of hosts.")
                .when("enableThresholdColors"),
        );
    for t in THRESHOLDS {
        def = def
            .opt(Opt::select(t.mode_key, t.mode_label, t.mode, MODES).when("useCustomThresholds"))
            .opt(
                Opt::number(t.warn_key, t.warn_label, t.warn, 0.0, 1_000_000.0)
                    .when("useCustomThresholds"),
            )
            .opt(
                Opt::number(t.crit_key, t.crit_label, t.crit, 0.0, 1_000_000.0)
                    .when("useCustomThresholds"),
            );
    }
    def = def
        .opt(
            Opt::switch("showOsDistribution", "Show OS distribution", false)
                .help("Monitored hosts by operating system."),
        )
        .opt(
            Opt::select(
                "osDisplayMode",
                "OS display",
                "bars",
                &[("bars", "Horizontal bars"), ("donut", "Donut chart")],
            )
            .when("showOsDistribution"),
        )
        .opt(
            Opt::select(
                "osDistributionLimit",
                "Operating systems shown",
                "0",
                &[
                    ("3", "Top 3"),
                    ("5", "Top 5"),
                    ("10", "Top 10"),
                    ("0", "All"),
                ],
            )
            .when("showOsDistribution"),
        )
        .opt(
            Opt::switch("showOsVersion", "Show OS version", true)
                .help("Add the version to each operating system when known.")
                .when("showOsDistribution"),
        );
    r.add(def);
    r.data.insert("patchmon", |c| Box::pin(data(c)));
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    to_value(super::coolify::each_extra(&c, "stats", Value::Null, Duration::from_secs(60)).await)
}
