//! Youtarr: library and last-run figures for the Stats widget.
//! Ported from Homarr's stats/providers/youtarr.ts.
//!
//! Every call sends the API key in the `x-api-key` header.

use reqwest::Method;
use serde::Deserialize;

use super::util::{bytes, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("youtarr", |c| Box::pin(test(c)));
    r.stats.insert("youtarr", |c| Box::pin(stats(c)));
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Summary {
    version: String,
    yt_dlp: YtDlp,
    library: Library,
    /// Null until Youtarr has finished a download run.
    last_run: Option<LastRun>,
}

#[derive(Deserialize)]
struct YtDlp {
    version: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Library {
    channels: u64,
    videos: u64,
    storage_bytes: u64,
}

#[derive(Deserialize)]
struct LastRun {
    downloaded: u64,
    failed: u64,
}

async fn summary(c: &Ctx) -> R<Summary> {
    let v: serde_json::Value = c
        .json(c.authed(Method::GET, "/api/status/summary")?)
        .await?;
    serde_json::from_value(v).map_err(|e| Error::Parse(format!("Invalid Youtarr summary: {e}")))
}

async fn test(c: Ctx) -> R<()> {
    summary(&c).await.map(|_| ())
}

/// Homarr's metrics and labels; the last-run ones are left out until a run has finished,
/// and the yt-dlp version when Youtarr doesn't know it.
fn map_stats(s: &Summary) -> Vec<Stat> {
    let mut out = vec![
        stat("Channels", thousands(s.library.channels as f64)),
        stat("Videos", thousands(s.library.videos as f64)),
        stat("Storage used", bytes(s.library.storage_bytes as f64)),
    ];
    if let Some(run) = &s.last_run {
        out.push(stat(
            "Downloaded in last run",
            thousands(run.downloaded as f64),
        ));
        out.push(stat("Failed in last run", thousands(run.failed as f64)));
    }
    out.push(stat("Version", &s.version));
    if let Some(v) = &s.yt_dlp.version {
        out.push(stat("yt-dlp version", v));
    }
    out
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    Ok(map_stats(&summary(&c).await?))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn labels(stats: &[Stat]) -> Vec<(&str, &str)> {
        stats
            .iter()
            .map(|s| (s.label.as_str(), s.value.as_str()))
            .collect()
    }

    #[test]
    fn maps_a_summary_after_a_run() {
        let s: Summary = serde_json::from_value(json!({
            "version": "1.50.0",
            "ytDlp": { "version": "2025.06.30", "updateAvailable": false },
            "library": { "channels": 12, "videos": 3456, "storageBytes": 2_199_023_255_552u64 },
            "lastRun": { "downloaded": 8, "failed": 1, "finishedAt": "2026-01-01T12:00:00Z" }
        }))
        .unwrap();
        assert_eq!(
            labels(&map_stats(&s)),
            vec![
                ("Channels", "12"),
                ("Videos", "3,456"),
                ("Storage used", "2.0 TB"),
                ("Downloaded in last run", "8"),
                ("Failed in last run", "1"),
                ("Version", "1.50.0"),
                ("yt-dlp version", "2025.06.30"),
            ]
        );
    }

    #[test]
    fn leaves_out_the_last_run_before_one_finishes() {
        let s: Summary = serde_json::from_value(json!({
            "version": "1.50.0",
            "ytDlp": { "version": null },
            "library": { "channels": 0, "videos": 0, "storageBytes": 0 },
            "lastRun": null
        }))
        .unwrap();
        assert_eq!(
            labels(&map_stats(&s)),
            vec![
                ("Channels", "0"),
                ("Videos", "0"),
                ("Storage used", "0 B"),
                ("Version", "1.50.0"),
            ]
        );
    }

    #[test]
    fn rejects_other_shapes() {
        assert!(serde_json::from_value::<Summary>(json!({ "version": "1" })).is_err());
        assert!(
            serde_json::from_value::<Summary>(json!({
                "version": "1", "ytDlp": { "version": null },
                "library": { "channels": -1, "videos": 0, "storageBytes": 0 }, "lastRun": null
            }))
            .is_err()
        );
    }
}
