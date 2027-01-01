//! Recent readings of each system health integration, kept in memory for the Health
//! monitoring widget's history charts. Ported from Homarr's health-monitoring/model.ts
//! (`createHealthSample`, `appendHealthSample`).
//!
//! Homarr collects the samples in the browser while a board is open. Hearth records them on
//! the server, as the Metric graph widget does with stats: every reading a widget fetches
//! becomes a sample, so the history is shared by every board that shows the integration and
//! survives a page reload (not a restart). Not a widget.

use std::collections::{HashMap, VecDeque};
use std::sync::{LazyLock, Mutex};

use serde::Serialize;

use super::systeminfo::{percentage, reading};
use crate::integrations::SystemHealthMonitoring;

/// How far back the history goes: the longest window the widget offers.
pub const WINDOW_MS: i64 = 15 * 60 * 1000;
/// Readings closer together than this are merged into the later one.
const BUCKET_MS: i64 = 5000;
/// The most samples one system keeps: one a second over the window, as Homarr's `maxSamples`.
const MAX_SAMPLES: usize = (WINDOW_MS / 1000) as usize + 1;

/// One observation of a system. A reading the provider didn't send is `None`; a sample with
/// `unavailable` set marks a time the integration couldn't be reached (a gap in the chart).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sample {
    /// Milliseconds since the epoch.
    pub time: i64,
    pub unavailable: bool,
    /// Percent.
    pub cpu: Option<f64>,
    /// Memory in use, in percent of the installed memory, so systems compare on one scale.
    pub memory: Option<f64>,
    /// CPU temperature, °C.
    pub temperature: Option<f64>,
}

impl Sample {
    /// Homarr's `createHealthSample`.
    pub fn new(time: i64, health: Option<&SystemHealthMonitoring>) -> Self {
        let memory = health.and_then(|h| {
            let used = reading(h.mem_used_in_bytes)?;
            let total = used + reading(h.mem_available_in_bytes)?;
            (total > 0.0).then_some(used / total * 100.0)
        });
        Sample {
            time,
            unavailable: health.is_none(),
            cpu: health.and_then(|h| percentage(h.cpu_utilization)),
            memory,
            temperature: health.and_then(|h| h.cpu_temp).filter(|t| t.is_finite()),
        }
    }

    /// Whether the same readings are present (not equal): merging two samples must not hide
    /// a reading appearing or going away.
    fn same_shape(&self, other: &Sample) -> bool {
        self.unavailable == other.unavailable
            && self.cpu.is_some() == other.cpu.is_some()
            && self.memory.is_some() == other.memory.is_some()
            && self.temperature.is_some() == other.temperature.is_some()
    }
}

/// Homarr's `appendHealthSample`: add `sample` to `history`, dropping what's older than the
/// window, keeping the latest sample per five seconds, and marking a long silence (more than
/// three refreshes, at least 30 seconds) as a gap rather than drawing a line across it.
/// Samples from before the newest one are ignored.
pub fn append(history: &mut VecDeque<Sample>, sample: Sample, refresh_secs: u64) {
    let previous = history.back().cloned();
    if previous.as_ref().is_some_and(|p| p.time >= sample.time) {
        return;
    }
    let cutoff = sample.time - WINDOW_MS;
    while history.front().is_some_and(|s| s.time < cutoff) {
        history.pop_front();
    }
    if let Some(p) = &previous {
        if p.time.div_euclid(BUCKET_MS) == sample.time.div_euclid(BUCKET_MS)
            && p.same_shape(&sample)
        {
            history.pop_back();
        }
        let silence = (refresh_secs as i64 * 3000).max(30_000);
        if sample.time - p.time > silence {
            history.push_back(Sample::new(sample.time - 1, None));
        }
    }
    history.push_back(sample);
    while history.len() > MAX_SAMPLES {
        history.pop_front();
    }
}

#[derive(Default)]
struct Entry {
    samples: VecDeque<Sample>,
    /// The latest reading and when it was received.
    last_good: Option<(i64, SystemHealthMonitoring)>,
    /// When the last reading was recorded, and what it was (as JSON), to tell a cached copy
    /// from a new reading.
    last_seen: Option<(i64, String)>,
}

impl Entry {
    /// When anything was last recorded for this integration.
    fn newest(&self) -> i64 {
        let sample = self.samples.back().map_or(i64::MIN, |s| s.time);
        let good = self.last_good.as_ref().map_or(i64::MIN, |(at, _)| *at);
        sample.max(good)
    }
}

/// Every integration's recent readings, by integration id.
#[derive(Default)]
struct Store(HashMap<String, Entry>);

static STORE: LazyLock<Mutex<Store>> = LazyLock::new(Default::default);

/// What a widget shows for one integration after recording its latest result.
#[derive(Debug)]
pub struct Observed {
    /// The reading to show: the new one, or the last one received when this fetch failed.
    pub health: Option<SystemHealthMonitoring>,
    /// When `health` was received (ms).
    pub updated_at: Option<i64>,
    /// `health` is an earlier reading: the integration couldn't be reached just now.
    pub stale: bool,
    pub history: Vec<Sample>,
}

/// Record what an integration returned at `now` (`None` when it failed) and return what to
/// show. A reading identical to the one recorded less than `cache_ms` ago is taken to be the
/// same cached copy and adds no sample, as Homarr keeps real observations only. When a fetch
/// fails, the last reading is shown as stale for at most the history window; after that the
/// system is simply unavailable.
pub fn observe(
    integration_id: &str,
    health: Option<&SystemHealthMonitoring>,
    now: i64,
    cache_ms: i64,
    refresh_secs: u64,
) -> Observed {
    STORE.lock().unwrap_or_else(|e| e.into_inner()).observe(
        integration_id,
        health,
        now,
        cache_ms,
        refresh_secs,
    )
}

impl Store {
    fn observe(
        &mut self,
        integration_id: &str,
        health: Option<&SystemHealthMonitoring>,
        now: i64,
        cache_ms: i64,
        refresh_secs: u64,
    ) -> Observed {
        // Integrations nobody has shown for a whole window (deleted, or taken off every
        // widget) are forgotten.
        self.0
            .retain(|id, e| id == integration_id || now - e.newest() <= WINDOW_MS);
        let entry = self.0.entry(integration_id.to_string()).or_default();
        match health {
            Some(h) => {
                let json = serde_json::to_string(h).unwrap_or_default();
                let cached = entry
                    .last_seen
                    .as_ref()
                    .is_some_and(|(at, seen)| *seen == json && now - at < cache_ms);
                if !cached {
                    append(&mut entry.samples, Sample::new(now, Some(h)), refresh_secs);
                    entry.last_seen = Some((now, json));
                    entry.last_good = Some((now, h.clone()));
                }
            }
            None => {
                append(&mut entry.samples, Sample::new(now, None), refresh_secs);
                if entry
                    .last_good
                    .as_ref()
                    .is_some_and(|(at, _)| now - at > WINDOW_MS)
                {
                    entry.last_good = None;
                    entry.last_seen = None;
                }
            }
        }
        let (updated_at, shown) = match (health, &entry.last_good) {
            (Some(h), Some((at, _))) => (Some(*at), Some(h.clone())),
            (Some(h), None) => (Some(now), Some(h.clone())),
            (None, Some((at, h))) => (Some(*at), Some(h.clone())),
            (None, None) => (None, None),
        };
        Observed {
            stale: health.is_none() && shown.is_some(),
            health: shown,
            updated_at,
            history: entry.samples.iter().cloned().collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn health(cpu: f64) -> SystemHealthMonitoring {
        SystemHealthMonitoring {
            cpu_utilization: Some(cpu),
            mem_used_in_bytes: Some(1.0),
            mem_available_in_bytes: Some(3.0),
            cpu_temp: Some(40.0),
            ..Default::default()
        }
    }

    #[test]
    fn samples_keep_missing_readings_apart_from_zero() {
        let s = Sample::new(1, Some(&health(0.0)));
        assert_eq!(s.cpu, Some(0.0));
        assert_eq!(s.memory, Some(25.0));
        assert_eq!(s.temperature, Some(40.0));
        let s = Sample::new(1, Some(&SystemHealthMonitoring::default()));
        assert!(!s.unavailable);
        assert_eq!((s.cpu, s.memory, s.temperature), (None, None, None));
        assert!(Sample::new(1, None).unavailable);
    }

    #[test]
    fn appends_merge_within_five_seconds_and_mark_gaps() {
        let mut h = VecDeque::new();
        let at = |t| Sample::new(t, Some(&health(t as f64 / 1000.0)));
        append(&mut h, at(10_000), 10);
        // Same five-second slot, same readings present: the later one replaces it.
        append(&mut h, at(12_000), 10);
        assert_eq!(h.iter().map(|s| s.time).collect::<Vec<_>>(), [12_000]);
        // An outage in the same slot is kept, so the gap shows.
        append(&mut h, Sample::new(14_000, None), 10);
        assert_eq!(h.len(), 2);
        // Older samples are ignored.
        append(&mut h, at(13_000), 10);
        assert_eq!(h.len(), 2);
        // A minute of silence becomes a gap before the next reading.
        append(&mut h, at(80_000), 10);
        let shape: Vec<_> = h.iter().map(|s| (s.time, s.unavailable)).collect();
        assert_eq!(
            shape,
            [
                (12_000, false),
                (14_000, true),
                (79_999, true),
                (80_000, false)
            ]
        );
        // Samples older than the window drop off.
        append(&mut h, at(80_000 + WINDOW_MS - 1000), 10);
        assert_eq!(h.front().unwrap().time, 79_999);
    }

    #[test]
    fn observe_ignores_cached_copies_and_keeps_the_last_reading() {
        let mut store = Store::default();
        let id = "i1";
        let o = store.observe(id, Some(&health(10.0)), 100_000, 8000, 10);
        assert_eq!(
            (o.history.len(), o.updated_at, o.stale),
            (1, Some(100_000), false)
        );
        // The same reading again inside the cache time is the cached copy.
        let o = store.observe(id, Some(&health(10.0)), 103_000, 8000, 10);
        assert_eq!((o.history.len(), o.updated_at), (1, Some(100_000)));
        // A new reading is recorded.
        let o = store.observe(id, Some(&health(20.0)), 110_000, 8000, 10);
        assert_eq!((o.history.len(), o.updated_at), (2, Some(110_000)));
        // A failure shows the last reading, marked stale, and leaves a gap in the history.
        let o = store.observe(id, None, 120_000, 8000, 10);
        assert!(o.stale);
        assert_eq!(o.updated_at, Some(110_000));
        assert_eq!(o.health.unwrap().cpu_utilization, Some(20.0));
        assert!(o.history.last().unwrap().unavailable);
        // Never reached: nothing to show.
        let o = store.observe("never", None, 1000, 8000, 10);
        assert!(o.health.is_none() && !o.stale && o.updated_at.is_none());
    }

    #[test]
    fn stale_readings_expire_after_the_window() {
        let mut store = Store::default();
        store.observe("a", Some(&health(10.0)), 0, 8000, 10);
        let o = store.observe("a", None, WINDOW_MS, 8000, 10);
        assert!(o.stale && o.health.is_some());
        // Older than the window: unavailable, not a reading from long ago.
        let o = store.observe("a", None, WINDOW_MS + 1, 8000, 10);
        assert!(!o.stale);
        assert!(o.health.is_none() && o.updated_at.is_none());
        // A new reading shows again.
        let o = store.observe("a", Some(&health(10.0)), WINDOW_MS + 2, 8000, 10);
        assert_eq!(o.updated_at, Some(WINDOW_MS + 2));
    }

    #[test]
    fn the_store_forgets_unseen_integrations_and_caps_samples() {
        let mut store = Store::default();
        store.observe("gone", Some(&health(1.0)), 0, 8000, 10);
        store.observe("kept", Some(&health(1.0)), 10_000, 8000, 10);
        store.observe("kept", None, WINDOW_MS + 5000, 8000, 10);
        assert!(!store.0.contains_key("gone"));
        assert!(store.0.contains_key("kept"));
        // A sample every second for longer than the window keeps one per second at most.
        let reading = health(1.0);
        let mut h = VecDeque::new();
        for i in 0..(MAX_SAMPLES as i64 + 50) {
            let s = Sample::new(i * 1000, (i % 2 == 0).then_some(&reading));
            append(&mut h, s, 1);
        }
        assert!(h.len() <= MAX_SAMPLES);
    }
}
