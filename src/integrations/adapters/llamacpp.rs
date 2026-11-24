//! llama.cpp (llama-server): health, loaded model, generation speed and slots.
//! Ported from Homarr's llama-cpp/llamacpp-integration.ts and llamacpp-types.ts.
//!
//! `/health` and `/v1/models` are always there. `/metrics` exists only when the server was
//! started with `--metrics`, and `/slots` isn't in every build; without them the widget shows
//! what it can.

use std::time::Duration;

use serde_json::{Value, json};

use super::util::{opt_text, text, thousands};
use crate::integrations::*;

const TIMEOUT: Duration = Duration::from_secs(10);

pub fn register(r: &mut Registry) {
    r.test.insert("llamacpp", |c| Box::pin(test(c)));
    r.extra
        .insert(("llamacpp", "stats"), |c, _| Box::pin(stats_json(c)));
    r.stats.insert("llamacpp", |c| Box::pin(stats(c)));
}

fn parse_health(v: &Value) -> R<String> {
    v["status"]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| Error::Parse("Invalid llama.cpp /health response".into()))
}

async fn health(c: &Ctx) -> R<String> {
    let v: Value = c.json(c.get("/health").timeout(TIMEOUT)).await?;
    parse_health(&v)
}

async fn test(c: Ctx) -> R<()> {
    health(&c).await.map(|_| ())
}

/// Prometheus text format to (name, value) pairs; labels are dropped, comments skipped.
pub fn parse_metrics(text: &str) -> Vec<(String, f64)> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let (head, value) = l.rsplit_once(char::is_whitespace)?;
            let head = head.trim();
            let name = match head.find('{') {
                Some(i) if head.ends_with('}') => &head[..i],
                Some(_) => return None,
                None => head,
            };
            let valid = name
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == '_' || c == ':')
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == ':');
            let v: f64 = value.parse().ok()?;
            (valid && v.is_finite()).then(|| (name.to_string(), v))
        })
        .collect()
}

fn metric(m: &[(String, f64)], name: &str) -> Option<f64> {
    m.iter().find(|(n, _)| n == name).map(|(_, v)| *v)
}

fn avg(tokens: Option<f64>, secs: Option<f64>) -> Option<f64> {
    match (tokens, secs) {
        (Some(t), Some(s)) if s > 0.0 => Some(t / s),
        _ => None,
    }
}

pub fn map_model(m: &Value) -> Value {
    let id = text(&m["id"]);
    let file = id.rsplit('/').next().unwrap_or(&id);
    let name = if file.to_lowercase().ends_with(".gguf") {
        &file[..file.len() - 5]
    } else {
        file
    };
    json!({
        "id": id,
        "name": name,
        "contextSize": m["meta"]["n_ctx"].as_f64(),
        "parameterCount": m["meta"]["n_params"].as_f64(),
        "fileSizeBytes": m["meta"]["size"].as_f64(),
        "quantization": opt_text(&m["meta"]["ftype"]),
    })
}

/// The slot using the most context, as `{ usedTokens, contextSize, percent }`.
pub fn context_usage(slots: Option<&Vec<Value>>) -> Value {
    let mut best: Option<(f64, f64)> = None;
    for s in slots.into_iter().flatten() {
        let (Some(ctx), Some(used)) = (s["n_ctx"].as_f64(), s["n_prompt_tokens"].as_f64()) else {
            continue;
        };
        if ctx > 0.0 && used >= 0.0 && best.is_none_or(|(u, _)| used > u) {
            best = Some((used, ctx));
        }
    }
    match best {
        Some((used, ctx)) => {
            let pct = ((used / ctx * 1000.0).round() / 10.0).clamp(0.0, 100.0);
            json!({ "usedTokens": used, "contextSize": ctx, "percent": pct })
        }
        None => Value::Null,
    }
}

pub fn slots_summary(slots: Option<&Vec<Value>>) -> Value {
    let Some(slots) = slots.filter(|s| !s.is_empty()) else {
        return Value::Null;
    };
    let (mut total, mut processing, mut decoding) = (0, 0, 0);
    let mut speculative: Option<bool> = None;
    for s in slots.iter().filter(|s| s.is_object()) {
        total += 1;
        if s["is_processing"] == true {
            processing += 1;
            if s["next_token"].as_array().is_some_and(|a| !a.is_empty()) {
                decoding += 1;
            }
        }
        match s["speculative"].as_bool() {
            Some(true) => speculative = Some(true),
            Some(false) if speculative != Some(true) => speculative = Some(false),
            _ => {}
        }
    }
    if total == 0 {
        return Value::Null;
    }
    json!({ "total": total, "processing": processing, "decoding": decoding, "speculative": speculative })
}

/// The in-flight request's task id and generated tokens so far.
fn per_request(slots: Option<&Vec<Value>>) -> (Option<f64>, Option<f64>) {
    slots
        .into_iter()
        .flatten()
        .find(|s| s["is_processing"] == true)
        .map(|s| {
            (
                s["id_task"].as_f64(),
                s["next_token"][0]["n_decoded"].as_f64(),
            )
        })
        .unwrap_or((None, None))
}

/// Homarr's `LlamacppStats`.
pub fn map_stats(
    health: &str,
    model: Value,
    metrics: &[(String, f64)],
    slots: Option<&Vec<Value>>,
) -> Value {
    let m = |n: &str| metric(metrics, &format!("llamacpp:{n}"));
    let (prompt, cached) = (m("prompt_tokens_total"), m("prompt_tokens_cached_total"));
    let hit_rate = match (prompt, cached) {
        (Some(p), Some(c)) if p + c > 0.0 => Some((c / (p + c) * 100.0).round()),
        _ => None,
    };
    let (task_id, decoded) = per_request(slots);
    json!({
        "health": health,
        "model": model,
        "contextUsage": context_usage(slots),
        "slots": slots_summary(slots),
        "metrics": {
            "generationSpeedTps": m("predicted_tokens_seconds"),
            "promptSpeedTps": m("prompt_tokens_seconds"),
            "avgGenerationSpeedTps": avg(m("tokens_predicted_total"), m("tokens_predicted_seconds_total")),
            "avgPromptSpeedTps": avg(prompt, m("prompt_seconds_total")),
            "requestsProcessing": m("requests_processing"),
            "requestsDeferred": m("requests_deferred"),
            "tokensProcessed": prompt,
            "tokensGenerated": m("tokens_predicted_total"),
            "promptCacheHitRate": hit_rate,
            "requestDecodedTokens": decoded,
            "taskId": task_id,
            "specDraftTokens": m("spec_decode_num_draft_tokens_total"),
            "specAcceptedTokens": m("spec_decode_num_accepted_tokens_total"),
            "specDrafts": m("spec_decode_num_drafts_total"),
        },
    })
}

async fn stats_json(c: Ctx) -> R<Value> {
    let (health, models) = tokio::try_join!(
        health(&c),
        c.json::<Value>(c.get("/v1/models").timeout(TIMEOUT))
    )?;
    let models = models["data"]
        .as_array()
        .ok_or_else(|| Error::Parse("Invalid llama.cpp /v1/models response".into()))?;
    let first = models.first();
    let model_q: Vec<(&str, String)> = first
        .map(|m| vec![("model", text(&m["id"]))])
        .unwrap_or_default();
    let (metrics, slots) = tokio::join!(
        async {
            c.get("/metrics")
                .query(&model_q)
                .timeout(TIMEOUT)
                .send()
                .await
        },
        async {
            c.get("/slots")
                .query(&model_q)
                .timeout(TIMEOUT)
                .send()
                .await
        },
    );
    // /metrics answers 501 unless llama-server runs with --metrics; that's fine.
    let metrics = match metrics? {
        r if r.status().is_success() => parse_metrics(&r.text().await?),
        _ => Vec::new(),
    };
    let slots: Option<Vec<Value>> = match slots {
        Ok(r) if r.status().is_success() => r
            .json::<Value>()
            .await
            .ok()
            .and_then(|v| v.as_array().cloned()),
        _ => None,
    };
    Ok(map_stats(
        &health,
        first.map(map_model).unwrap_or(Value::Null),
        &metrics,
        slots.as_ref(),
    ))
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let s = stats_json(c).await?;
    let n = |k: &str| {
        s["metrics"][k]
            .as_f64()
            .map(thousands)
            .unwrap_or_else(|| "–".into())
    };
    Ok(vec![
        stat("Health", text(&s["health"])),
        stat("Tokens generated", n("tokensGenerated")),
        stat("Requests processing", n("requestsProcessing")),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    const METRICS: &str = "# HELP llamacpp:prompt_tokens_total Total number of tokens processed\n\
# TYPE llamacpp:prompt_tokens_total counter\n\
llamacpp:prompt_tokens_total 69834\n\
llamacpp:prompt_seconds_total 23278\n\
llamacpp:prompt_tokens_cached_total 12000\n\
llamacpp:tokens_predicted_total 12161\n\
llamacpp:tokens_predicted_seconds_total 380.03125\n\
llamacpp:requests_processing 1\n\
llamacpp:requests_deferred 0\n\
llamacpp:predicted_tokens_seconds 32.8472\n\
llamacpp:prompt_tokens_seconds 1500.5\n\
llamacpp:spec_decode_num_draft_tokens_total 128\n\
llamacpp:spec_decode_num_accepted_tokens_total 96\n\
llamacpp:spec_decode_num_drafts_total 16\n\
llamacpp:requests_by_status{status=\"ok\"} 5\n\
broken line here\n";

    #[test]
    fn parses_prometheus_text() {
        let m = parse_metrics(METRICS);
        assert_eq!(m.len(), 13);
        assert_eq!(metric(&m, "llamacpp:prompt_tokens_total"), Some(69834.0));
        assert_eq!(metric(&m, "llamacpp:requests_by_status"), Some(5.0));
    }

    #[test]
    fn maps_stats_like_homarr() {
        let model = map_model(&json!({
            "id": "/root/models/unsloth/Qwen3.8-27B-UD-Q4_K_XL.gguf",
            "meta": { "n_ctx": 131072, "n_params": 27320697856u64, "size": 17912397824u64, "ftype": "Q4_K - Small" }
        }));
        assert_eq!(model["name"], "Qwen3.8-27B-UD-Q4_K_XL");
        assert_eq!(model["quantization"], "Q4_K - Small");
        let slots = json!([{
            "id": 0, "n_ctx": 131072, "n_prompt_tokens": 101076, "is_processing": true, "speculative": false,
            "id_task": 7, "next_token": [{ "n_decoded": 42, "n_remain": 100 }]
        }]);
        let s = map_stats("ok", model, &parse_metrics(METRICS), slots.as_array());
        assert_eq!(s["health"], "ok");
        assert_eq!(
            s["contextUsage"],
            json!({ "usedTokens": 101076.0, "contextSize": 131072.0, "percent": 77.1 })
        );
        assert_eq!(
            s["slots"],
            json!({ "total": 1, "processing": 1, "decoding": 1, "speculative": false })
        );
        let m = &s["metrics"];
        assert_eq!(m["promptCacheHitRate"], 15.0);
        assert_eq!(m["generationSpeedTps"], 32.8472);
        assert!((m["avgGenerationSpeedTps"].as_f64().unwrap() - 12161.0 / 380.03125).abs() < 1e-9);
        assert_eq!(m["taskId"], 7.0);
        assert_eq!(m["requestDecodedTokens"], 42.0);
        assert_eq!(m["specDrafts"], 16.0);
    }

    #[test]
    fn degrades_without_metrics_or_slots() {
        let s = map_stats("loading model", Value::Null, &[], None);
        assert_eq!(s["contextUsage"], Value::Null);
        assert_eq!(s["slots"], Value::Null);
        assert_eq!(s["metrics"]["promptCacheHitRate"], Value::Null);
        assert!(parse_health(&json!({ "nope": 1 })).is_err());
    }
}
