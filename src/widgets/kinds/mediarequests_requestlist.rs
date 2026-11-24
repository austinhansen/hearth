//! The "mediaRequests-requestList" widget: the latest requests from Overseerr, Jellyseerr and
//! Seerr, pending first, with approve and decline for people allowed to interact. Ported from
//! Homarr's widgets/src/media-requests/list and api/router/widgets/media-requests.ts.
//!
//! Its actions also search and request new titles (Homarr's search button), which the stats
//! widget shares.

use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use serde_json::{Value, json};

use crate::integrations::{MediaRequestAction, REGISTRY};
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef, to_value};

const STATUSES: &[(&str, &str)] = &[
    ("pending", "Pending"),
    ("approved", "Approved"),
    ("declined", "Declined"),
    ("failed", "Failed"),
    ("completed", "Completed"),
];

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("mediaRequests-requestList", "Media requests list", "inbox")
            .describe("See the latest media requests from Seerr, Overseerr or Jellyseerr.")
            .integration_categories(&["mediaRequest"])
            .size(3, 2)
            .refresh(60)
            .opt(Opt::switch(
                "linksTargetNewTab",
                "Open links in new tab",
                true,
            ))
            .opt(Opt::multi_select(
                "statusFilter",
                "Statuses to show",
                &STATUSES.iter().map(|(k, _)| *k).collect::<Vec<_>>(),
                STATUSES,
            ))
            .opt(
                Opt::number(
                    "recentDays",
                    "Show only recent requests (days)",
                    0.0,
                    0.0,
                    365.0,
                )
                .help("0 shows requests of any age."),
            ),
    );
    r.data
        .insert("mediaRequests-requestList", |c| Box::pin(data(c)));
    r.actions
        .insert("mediaRequests-requestList", |c, p| Box::pin(action(c, p)));
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let mut out = c
        .each(
            &REGISTRY.media_requests,
            "mediaRequests",
            Duration::from_secs(60),
            |f, ctx| f(ctx),
        )
        .await;
    let mut statuses: Vec<String> = c.options["statusFilter"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| s.as_str().map(str::to_string))
        .collect();
    if statuses.is_empty() {
        statuses = STATUSES.iter().map(|(k, _)| k.to_string()).collect();
    }
    let days = c.opt_f64("recentDays").clamp(0.0, 365.0);
    let cutoff =
        (days > 0.0).then(|| Utc::now() - chrono::Duration::seconds((days * 86_400.0) as i64));
    for p in &mut out {
        if let Some(list) = &mut p.data {
            list.retain(|r| {
                statuses.contains(&r.status)
                    && cutoff.is_none_or(|cut| r.created_at.is_none_or(|t| t >= cut))
            });
        }
    }
    to_value(out)
}

/// Approve or decline a request, search for titles, or request one. Every action needs
/// "interact" on the integration it targets.
pub async fn action(c: Arc<WidgetCtx>, p: Value) -> Result<Value, String> {
    let id = p["integrationId"]
        .as_str()
        .ok_or("Say which integration.")?;
    let a = c.for_action(id)?;
    let ctx = a.ctx.clone();
    let act = match p["action"].as_str() {
        Some("search") => {
            let query = p["query"].as_str().unwrap_or("").trim().to_string();
            if query.is_empty() {
                return Ok(json!([]));
            }
            let f = REGISTRY
                .media_search
                .get(a.kind.as_str())
                .ok_or("This integration can't search.")?;
            return to_value(f(ctx, query).await.map_err(|e| e.to_string())?);
        }
        Some("approve") => MediaRequestAction::Approve {
            id: p["requestId"].as_i64().ok_or("Say which request.")?,
        },
        Some("decline") => MediaRequestAction::Decline {
            id: p["requestId"].as_i64().ok_or("Say which request.")?,
        },
        Some("request") => {
            let media_type = p["mediaType"]
                .as_str()
                .filter(|t| matches!(*t, "movie" | "tv"))
                .ok_or("Only movies and shows can be requested.")?;
            let seasons = p["seasons"].as_array().map(|s| {
                s.iter()
                    .filter_map(|n| n.as_u64().map(|n| n as u32))
                    .collect()
            });
            MediaRequestAction::Request {
                media_type: media_type.into(),
                id: p["mediaId"].as_i64().ok_or("Say which title.")?,
                seasons,
            }
        }
        _ => return Err("Unknown action.".into()),
    };
    let f = REGISTRY
        .media_request_action
        .get(a.kind.as_str())
        .ok_or("This integration can't do that.")?;
    f(ctx, act).await.map_err(|e| e.to_string())?;
    Ok(json!({ "ok": true }))
}
