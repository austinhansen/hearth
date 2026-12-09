//! slskd (Soulseek): downloads, listed only.
//! Ported from Homarr's download-client/slskd/slskd-integration.ts. slskd can't pause or
//! stop transfers through this API, so, as in Homarr, the controls do nothing.

use serde_json::Value;

use super::util::{date, num, text};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth.insert(
        "slskd",
        AdapterAuth::Static(HttpAuth::Header {
            name: "X-API-Key",
            prefix: "",
            secret: "apiKey",
        }),
    );
    r.test.insert("slskd", |c| Box::pin(test(c)));
    r.downloads
        .insert("slskd", |c, q| Box::pin(downloads(c, q)));
    r.download_action
        .insert("slskd", |_, _| Box::pin(async { Ok(()) }));
    r.stats.insert("slskd", |c| Box::pin(stats(c)));
}

async fn get(c: &Ctx, path: &str) -> R<Value> {
    c.json(c.get(path).header("X-API-Key", c.secret("apiKey")?))
        .await
}

async fn test(c: Ctx) -> R<()> {
    get(&c, "/api/v0/server").await.map(|_| ())
}

/// slskd's transfer states, in its enum order
/// (src/slskd/Core/Data/Migrations/Z04012025_TransferStateMigration.cs).
fn download_state(csv: &str) -> &'static str {
    let parts: Vec<&str> = csv
        .split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    let has = |s: &str| parts.contains(&s);
    if has("InProgress") {
        "downloading"
    } else if ["Errored", "Aborted", "TimedOut", "Rejected", "Cancelled"]
        .iter()
        .any(|s| has(s))
    {
        "failed"
    } else if has("Queued") || has("Initializing") {
        "processing"
    } else if has("Completed") || has("Succeeded") {
        // Last: the failure states above come combined with "Completed".
        "completed"
    } else {
        "unknown"
    }
}

/// "hh:mm:ss" (seconds may have a fraction, hours may carry "d." days) to milliseconds.
fn remaining_ms(s: &str) -> f64 {
    let parts: Vec<&str> = s.split(':').collect();
    if parts.len() != 3 {
        return 0.0;
    }
    let hours = match parts[0].split_once('.') {
        Some((d, h)) => d.parse::<f64>().unwrap_or(0.0) * 24.0 + h.parse::<f64>().unwrap_or(0.0),
        None => parts[0].parse().unwrap_or(0.0),
    };
    let mins: f64 = parts[1].parse().unwrap_or(0.0);
    let secs: f64 = parts[2].parse().unwrap_or(0.0);
    (hours * 3600.0 + mins * 60.0 + secs) * 1000.0
}

fn map(users: &Value, limit: usize) -> DownloadClientJobsAndStatus {
    let files: Vec<&Value> = users
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|u| u["directories"].as_array().into_iter().flatten())
        .flat_map(|d| d["files"].as_array().into_iter().flatten())
        .collect();
    let items = files
        .iter()
        .take(limit)
        .enumerate()
        .map(|(index, f)| {
            let full = text(&f["filename"]);
            // The name includes the remote path; keep what's after the last backslash.
            let name = full.rsplit('\\').next().unwrap_or(&full).to_string();
            DownloadClientItem {
                id: text(&f["id"]),
                index,
                name,
                kind: "miscellaneous".into(),
                size: num(&f["size"]),
                time: f["remainingTime"].as_str().map(remaining_ms).unwrap_or(0.0),
                added: date(&f["requestedAt"]).map(|d| d.timestamp() as f64 * 1000.0),
                state: download_state(f["state"].as_str().unwrap_or("")).into(),
                progress: num(&f["percentComplete"]) / 100.0,
                ..Default::default()
            }
        })
        .collect();
    DownloadClientJobsAndStatus {
        status: DownloadClientStatus {
            // slskd can't be paused, and only shares upload, which isn't a download.
            paused: false,
            rates: Rates {
                down: files.iter().map(|f| num(&f["averageSpeed"])).sum(),
                up: Some(0.0),
            },
            types: vec!["miscellaneous".into()],
        },
        items,
    }
}

async fn downloads(c: Ctx, q: DownloadsQuery) -> R<DownloadClientJobsAndStatus> {
    Ok(map(&get(&c, "/api/v0/transfers/downloads").await?, q.limit))
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let data = downloads(
        c,
        DownloadsQuery {
            limit: 1,
            ..Default::default()
        },
    )
    .await?;
    Ok(super::sabnzbd::download_stats(&data.status))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn maps_transfers() {
        let v = json!([{ "username": "u", "directories": [{ "directory": "x", "files": [
            { "id": "f1", "filename": "@@music\\Artist\\Album\\01 Song.flac", "size": 1000, "percentComplete": 50,
              "averageSpeed": 100.5, "remainingTime": "00:01:05.5", "state": "InProgress",
              "requestedAt": "2026-01-02T03:04:05.123" },
            { "id": "f2", "filename": "x\\done.mp3", "size": 10, "percentComplete": 100,
              "averageSpeed": 0, "state": "Completed, Succeeded", "requestedAt": "2026-01-02T03:04:05Z" },
            { "id": "f3", "filename": "x\\bad.mp3", "size": 10, "percentComplete": 3,
              "averageSpeed": 0, "state": "Completed, Errored", "requestedAt": "2026-01-02T03:04:05Z" }
        ]}]}]);
        let d = map(&v, 10);
        assert_eq!(d.status.rates.down, 100.5);
        assert_eq!(d.items.len(), 3);
        assert_eq!(d.items[0].name, "01 Song.flac");
        assert_eq!(d.items[0].time, 65_500.0);
        assert_eq!(d.items[0].progress, 0.5);
        assert!(d.items[0].added.is_some());
        let states: Vec<_> = d.items.iter().map(|i| i.state.as_str()).collect();
        assert_eq!(states, ["downloading", "completed", "failed"]);
        assert_eq!(map(&v, 1).items.len(), 1);
    }

    #[test]
    fn states_and_times() {
        assert_eq!(download_state("Queued, Remotely"), "processing");
        assert_eq!(download_state("Requested"), "unknown");
        assert_eq!(remaining_ms("1.02:00:00"), 26.0 * 3_600_000.0);
        assert_eq!(remaining_ms(""), 0.0);
    }
}
