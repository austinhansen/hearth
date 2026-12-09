//! Tdarr: transcoding statistics, workers and queue for the media transcoding widget.
//! Ported from Homarr's media-transcoding/tdarr-integration.ts.
//!
//! The API key is optional (Tdarr only checks it when authentication is turned on).

use reqwest::RequestBuilder;
use serde_json::{Value, json};

use super::util::{num, text};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("tdarr", |c| Box::pin(test(c)));
    r.transcoding
        .insert("tdarr", |c, input| Box::pin(transcoding(c, input)));
    r.stats.insert("tdarr", |c| Box::pin(stats(c)));
}

/// Homarr's Tdarr stats metrics, from the transcoding statistics.
const STATS: &[(&str, &str)] = &[
    ("totalFileCount", "Files"),
    ("totalTranscodeCount", "Transcodes"),
    ("failedTranscodeCount", "Failed transcodes"),
];

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    Ok(count_metrics(&statistics(&c).await?, STATS))
}

fn with_key(c: &Ctx, req: RequestBuilder) -> RequestBuilder {
    match c.secret("apiKey") {
        Ok(key) => req.header("X-Api-Key", key),
        Err(_) => req,
    }
}

async fn test(c: Ctx) -> R<()> {
    let req = with_key(
        &c,
        c.post("/api/v2/is-server-alive")
            .header("accept", "application/json"),
    );
    c.json::<Value>(req).await.map(|_| ())
}

/// Homarr's MediaTranscoding: `{ queue, workers, statistics }`. Input: `{ pageOffset, pageSize }`.
async fn transcoding(c: Ctx, input: Value) -> R<Value> {
    let offset = input["pageOffset"].as_u64().unwrap_or(0);
    let size = input["pageSize"].as_u64().unwrap_or(10).max(1);
    let (queue, workers, statistics) =
        tokio::try_join!(queue(&c, offset, size), workers(&c), statistics(&c))?;
    Ok(json!({ "queue": queue, "workers": workers, "statistics": statistics }))
}

async fn statistics(c: &Ctx) -> R<Value> {
    let req = with_key(
        c,
        c.post("/api/v2/stats/get-pies")
            .header("accept", "application/json"),
    )
    .json(&json!({ "data": { "libraryId": "" } }));
    map_statistics(&c.json::<Value>(req).await?)
}

async fn workers(c: &Ctx) -> R<Value> {
    let v: Value = c.json(with_key(c, c.get("/api/v2/get-nodes"))).await?;
    Ok(map_workers(&v))
}

async fn status_table(c: &Ctx, table: &str, start: u64, size: u64) -> R<Value> {
    let body = json!({ "data": { "start": start, "pageSize": size, "filters": [], "sorts": [], "opts": { "table": table } } });
    c.json(with_key(c, c.post("/api/v2/client/status-tables")).json(&body))
        .await
}

async fn queue(c: &Ctx, offset: u64, size: u64) -> R<Value> {
    let transcodes = status_table(c, "table1", offset, size).await?;
    let total = num(&transcodes["totalCount"]) as u64;
    let checks = status_table(c, "table4", offset.saturating_sub(total), size).await?;
    Ok(map_queue(&transcodes, &checks, offset, size))
}

/// The count of a named pie segment (Tdarr leaves out empty ones).
fn segment(list: &Value, name: &str) -> f64 {
    list.as_array()
        .into_iter()
        .flatten()
        .find(|s| s["name"] == name)
        .map(|s| num(&s["value"]))
        .unwrap_or(0.0)
}

fn segments(v: &Value) -> Value {
    Value::Array(
        v.as_array()
            .into_iter()
            .flatten()
            .map(|s| json!({ "name": text(&s["name"]), "value": num(&s["value"]) }))
            .collect(),
    )
}

fn map_statistics(v: &Value) -> R<Value> {
    let p = &v["pieStats"];
    if !p.is_object() {
        return Err(Error::Parse("no pie statistics".into()));
    }
    let (transcode, health) = (&p["status"]["transcode"], &p["status"]["healthcheck"]);
    Ok(json!({
        "libraryName": "All",
        "totalFileCount": num(&p["totalFiles"]),
        "totalTranscodeCount": num(&p["totalTranscodeCount"]),
        "totalHealthCheckCount": num(&p["totalHealthCheckCount"]),
        "failedTranscodeCount": segment(transcode, "Transcode error"),
        "failedHealthCheckCount": segment(health, "Error"),
        "stagedTranscodeCount": segment(transcode, "Transcode success"),
        "stagedHealthCheckCount": segment(health, "Queued"),
        // sizeDiff is in GB.
        "totalSavedSpace": num(&p["sizeDiff"]) * 1e9,
        "transcodeStatus": segments(transcode),
        "healthCheckStatus": segments(health),
        "videoCodecs": segments(&p["video"]["codecs"]),
        "videoContainers": segments(&p["video"]["containers"]),
        "videoResolutions": segments(&p["video"]["resolutions"]),
        "audioCodecs": segments(&p["audio"]["codecs"]),
        "audioContainers": segments(&p["audio"]["containers"]),
    }))
}

fn gb(v: &Value) -> Value {
    match v.as_f64() {
        Some(n) if n != 0.0 => json!(n * 1e9),
        _ => Value::Null,
    }
}

fn map_workers(nodes: &Value) -> Value {
    let workers = nodes
        .as_object()
        .into_iter()
        .flat_map(|o| o.values())
        .flat_map(|n| {
            n["workers"]
                .as_object()
                .into_iter()
                .flat_map(|w| w.values())
        })
        .map(|w| {
            json!({
                "id": text(&w["_id"]),
                "filePath": text(&w["file"]),
                "fps": num(&w["fps"]),
                "percentage": num(&w["percentage"]),
                "ETA": text(&w["ETA"]),
                "jobType": text(&w["job"]["type"]),
                "status": text(&w["status"]),
                "step": text(&w["lastPluginDetails"]["number"]),
                "originalSize": num(&w["originalfileSizeInGbytes"]) * 1e9,
                "estimatedSize": gb(&w["estSize"]),
                "outputSize": gb(&w["outputFileSizeInGbytes"]),
            })
        })
        .collect();
    Value::Array(workers)
}

fn queue_items(table: &Value, kind: &str) -> Vec<Value> {
    table["array"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|i| {
            json!({
                "id": text(&i["_id"]),
                "healthCheck": text(&i["HealthCheck"]),
                "transcode": text(&i["TranscodeDecisionMaker"]),
                "filePath": text(&i["file"]),
                // file_size is in MB.
                "fileSize": (num(&i["file_size"]) * 1e6).floor(),
                "container": text(&i["container"]),
                "codec": text(&i["video_codec_name"]),
                "resolution": text(&i["video_resolution"]),
                "type": kind,
            })
        })
        .collect()
}

fn map_queue(transcodes: &Value, checks: &Value, offset: u64, size: u64) -> Value {
    let mut items = queue_items(transcodes, "transcode");
    items.extend(queue_items(checks, "health-check"));
    items.truncate(size as usize);
    let total = num(&transcodes["totalCount"]) + num(&checks["totalCount"]);
    json!({
        "array": items,
        "totalCount": total,
        "startIndex": offset,
        "endIndex": offset as i64 + items.len() as i64 - 1,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_statistics() {
        let v = json!({ "pieStats": {
            "totalFiles": 120, "totalTranscodeCount": 40, "sizeDiff": 1.5, "totalHealthCheckCount": 100,
            "status": {
                "transcode": [{ "name": "Transcode success", "value": 30 }, { "name": "Transcode error", "value": 2 }],
                "healthcheck": [{ "name": "Queued", "value": 5 }]
            },
            "video": { "codecs": [{ "name": "hevc", "value": 80 }], "containers": [], "resolutions": [{ "name": "1080p", "value": 100 }] },
            "audio": { "codecs": [], "containers": [] }
        }});
        let s = map_statistics(&v).unwrap();
        assert_eq!(s["totalSavedSpace"], 1.5e9);
        assert_eq!(s["failedTranscodeCount"], 2.0);
        assert_eq!(s["stagedTranscodeCount"], 30.0);
        assert_eq!(s["failedHealthCheckCount"], 0.0);
        assert_eq!(s["stagedHealthCheckCount"], 5.0);
        assert_eq!(s["videoCodecs"][0]["name"], "hevc");
        assert_eq!(s["videoContainers"], json!([]));
        let stats = count_metrics(&s, STATS);
        let got: Vec<_> = stats
            .iter()
            .map(|m| (m.key.as_str(), m.label.as_str(), m.raw.clone()))
            .collect();
        assert_eq!(
            got,
            [
                ("totalFileCount", "Files", Some(json!(120.0))),
                ("totalTranscodeCount", "Transcodes", Some(json!(40.0))),
                (
                    "failedTranscodeCount",
                    "Failed transcodes",
                    Some(json!(2.0))
                ),
            ]
        );
    }

    #[test]
    fn maps_workers_across_nodes() {
        let v = json!({ "node1": { "_id": "node1", "nodeName": "a", "nodePaused": false, "workers": {
            "w1": { "_id": "w1", "file": "/media/a.mkv", "fps": 30, "percentage": 42.5, "ETA": "0:10:00",
                    "job": { "type": "transcode" }, "status": "Processing", "lastPluginDetails": { "number": "2" },
                    "originalfileSizeInGbytes": 2, "estSize": 1, "workerType": "transcodegpu" }
        }}});
        let w = map_workers(&v);
        assert_eq!(w[0]["originalSize"], 2e9);
        assert_eq!(w[0]["estimatedSize"], 1e9);
        assert_eq!(w[0]["outputSize"], Value::Null);
        assert_eq!(w[0]["step"], "2");
    }

    #[test]
    fn combines_queue_tables() {
        let item = |id: &str| {
            json!({ "_id": id, "HealthCheck": "Queued", "TranscodeDecisionMaker": "Queued", "file": "x.mkv",
            "file_size": 1.5, "container": "mkv", "video_codec_name": "h264", "video_resolution": "720p" })
        };
        let t1 = json!({ "array": [item("a"), item("b")], "totalCount": 2 });
        let t4 = json!({ "array": [item("c"), item("d")], "totalCount": 7 });
        let q = map_queue(&t1, &t4, 0, 3);
        assert_eq!(q["array"].as_array().unwrap().len(), 3);
        assert_eq!(q["array"][2]["type"], "health-check");
        assert_eq!(q["array"][0]["fileSize"], 1_500_000.0);
        assert_eq!(q["totalCount"], 9.0);
        assert_eq!(q["endIndex"], 2);
    }
}
