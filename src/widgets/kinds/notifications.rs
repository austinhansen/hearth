//! The "notifications" widget: recent notifications from ntfy, Gotify, Nextcloud, Home
//! Assistant and friends, newest first. Gotify messages can be deleted and Home Assistant
//! notifications dismissed by people allowed to interact, one at a time or all at once.
//! Ported from Homarr's widgets/src/notifications and api/router/widgets/notifications.ts.
//!
//! The refresh button sends `{ refresh: true }`. Every successful action drops the cached
//! results of the item's integrations, so the next load asks the services again. Anyone who
//! can see the board may refresh, at most once every five seconds per integration, as in Homarr.
//!
//! With `playSound` on, the browser chimes when a new notification arrives (Homarr's
//! notification-sound.ts, in static/widgets/notifications.js). It's off by default, and a
//! tab stays silent until someone clicks "Enable and test sound" there. The first load is
//! silent; after that a notification chimes when its ID wasn't listed before, or when its
//! revision changed (an Uptime Kuma monitor that went down again). For Gotify, whose message
//! IDs only grow, a higher ID chimes. Widgets showing the same integration share what they've
//! seen, so a message chimes once per tab, and they keep loading while the tab is hidden.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::integrations::{self, REGISTRY};
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef, to_value};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("notifications", "Notifications", "bell")
            .describe("Display notification history from an integration.")
            .integration_categories(&["notifications"])
            .size(2, 2)
            .min(1, 1)
            .refresh(60)
            .opt(Opt::switch("hideLogos", "Hide logos", false))
            .opt(Opt::switch(
                "playSound",
                "Play sound for new notifications",
                false,
            ))
            .opt(Opt::select(
                "messageFormat",
                "Message format",
                "auto",
                &[
                    ("auto", "Automatic"),
                    ("plain", "Plain text"),
                    ("markdown", "Markdown"),
                    ("html", "HTML"),
                ],
            )),
    );
    r.data.insert("notifications", |c| Box::pin(data(c)));
    r.actions
        .insert("notifications", |c, p| Box::pin(action(c, p)));
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    to_value(
        c.each(
            &REGISTRY.notifications,
            "notifications",
            Duration::from_secs(30),
            |f, ctx| f(ctx),
        )
        .await,
    )
}

/// The shortest time between two forced refreshes of one integration.
const FORCED_REFRESH_MIN_INTERVAL: Duration = Duration::from_secs(5);

/// When each integration was last refreshed on request.
static FORCED: LazyLock<Mutex<HashMap<String, Instant>>> = LazyLock::new(Default::default);

/// May these integrations be refreshed now? If so, remember that they were.
fn allow_forced_refresh(last: &mut HashMap<String, Instant>, ids: &[&str], now: Instant) -> bool {
    let recent = |id: &&str| {
        last.get(*id)
            .is_some_and(|t| now.duration_since(*t) < FORCED_REFRESH_MIN_INTERVAL)
    };
    if ids.iter().any(recent) {
        return false;
    }
    last.retain(|_, t| now.duration_since(*t) < FORCED_REFRESH_MIN_INTERVAL);
    for id in ids {
        last.insert(id.to_string(), now);
    }
    true
}

/// `{ integrationId, notificationId }`: delete (Gotify) or dismiss (Home Assistant) one
/// notification, through the adapter's `deleteNotification` or `dismissNotification` extra.
/// `{ deleteAll: [{ integrationId, notifications: [{ id, revision? }] }] }`: delete many at
/// once (see [`delete_all`]).
/// `{ refresh: true }`: fetch fresh notifications on the next load.
async fn action(c: Arc<WidgetCtx>, p: Value) -> Result<Value, String> {
    if p.get("deleteAll").is_some() {
        return delete_all(&c, &p["deleteAll"]).await;
    }
    if p["refresh"] == true {
        let ids: Vec<&str> = c.integrations.iter().map(|a| a.id.as_str()).collect();
        if !allow_forced_refresh(&mut FORCED.lock().unwrap(), &ids, Instant::now()) {
            return Err(
                "The notifications were refreshed a moment ago. Try again in a few seconds.".into(),
            );
        }
        return Ok(json!({ "ok": true }));
    }
    let integration = p["integrationId"]
        .as_str()
        .ok_or("Say which integration.")?;
    let id = p["notificationId"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 512)
        .ok_or("Say which notification.")?;
    let a = c.for_action(integration)?;
    let f = REGISTRY
        .extra
        .iter()
        .find(|((kind, name), _)| {
            *kind == a.kind && (*name == "deleteNotification" || *name == "dismissNotification")
        })
        .map(|(_, f)| f)
        .ok_or("This integration can't delete notifications.")?;
    f(a.ctx.clone(), json!({ "id": id }))
        .await
        .map_err(|e| e.to_string())?;
    integrations::invalidate(&a.id);
    Ok(json!({ "ok": true }))
}

// --- bulk deletion -------------------------------------------------------------------------

/// The most notifications one bulk deletion takes (Homarr's MAX_BULK_NOTIFICATIONS).
const MAX_BULK_NOTIFICATIONS: usize = 1_000;
/// Notifications deleted at a time, per integration.
const BULK_BATCH_SIZE: usize = 4;
/// No more deletions are sent after this long.
const BULK_DELETE_TIMEOUT: Duration = Duration::from_secs(30);
/// After a deletion that couldn't be confirmed, the service may still be working through it,
/// so another bulk deletion of the same messages waits this long.
const BULK_DELETE_LOCK: Duration = Duration::from_secs(90);

/// A notification to delete, with the revision it was listed with (Home Assistant).
#[derive(Clone, Debug, PartialEq)]
struct Target {
    id: String,
    revision: Option<String>,
}

/// How one integration's bulk deletion went.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct BulkOutcome {
    /// Another bulk deletion of the same messages was running, so nothing was done.
    busy: bool,
    /// Some notifications weren't deleted: they changed, or the service refused.
    has_failures: bool,
    /// The service may still delete messages it didn't confirm.
    unconfirmed: bool,
}

impl BulkOutcome {
    fn merge(self, o: BulkOutcome) -> BulkOutcome {
        BulkOutcome {
            busy: self.busy || o.busy,
            has_failures: self.has_failures || o.has_failures,
            unconfirmed: self.unconfirmed || o.unconfirmed,
        }
    }
}

/// Bulk deletions in progress (`None`), or held after an unconfirmed one (until when), by
/// [`collection_key`].
static BULK_LOCKS: LazyLock<Mutex<HashMap<String, Option<Instant>>>> =
    LazyLock::new(Default::default);
/// When Gotify's message list was last read for a bulk deletion, by [`collection_key`].
static BULK_ADMISSIONS: LazyLock<Mutex<HashMap<String, Instant>>> = LazyLock::new(Default::default);

/// Integrations that point at the same messages share a key: the kind, the address, and for
/// Gotify the user (Homarr's getCollectionKey).
fn collection_key(kind: &str, url: &str, username: Option<&str>) -> String {
    let endpoint = url.split(['?', '#']).next().unwrap_or(url);
    json!([kind, endpoint.trim_end_matches('/'), username]).to_string()
}

/// Start a bulk deletion of these messages, unless one is running or was left unconfirmed
/// less than [`BULK_DELETE_LOCK`] ago.
fn acquire_bulk_lock(
    locks: &mut HashMap<String, Option<Instant>>,
    key: &str,
    now: Instant,
) -> bool {
    locks.retain(|_, until| until.is_none_or(|t| t > now));
    if locks.contains_key(key) {
        return false;
    }
    locks.insert(key.to_string(), None);
    true
}

fn release_bulk_lock(
    locks: &mut HashMap<String, Option<Instant>>,
    key: &str,
    unconfirmed: bool,
    now: Instant,
) {
    if unconfirmed {
        locks.insert(key.to_string(), Some(now + BULK_DELETE_LOCK));
    } else {
        locks.remove(key);
    }
}

/// Holds a bulk deletion's lock, and lets go of it however the deletion ends.
struct BulkLock {
    key: String,
    unconfirmed: bool,
}

impl Drop for BulkLock {
    fn drop(&mut self) {
        if let Ok(mut locks) = BULK_LOCKS.lock() {
            release_bulk_lock(&mut locks, &self.key, self.unconfirmed, Instant::now());
        }
    }
}

/// `[{ integrationId, notifications: [{ id, revision? }] }]`, checked.
fn parse_groups(v: &Value) -> Result<Vec<(String, Vec<Target>)>, String> {
    let groups = v
        .as_array()
        .filter(|g| !g.is_empty())
        .ok_or("Say which notifications to delete.")?;
    let mut out: Vec<(String, Vec<Target>)> = Vec::new();
    for g in groups {
        let integration = g["integrationId"]
            .as_str()
            .ok_or("Say which integration.")?;
        if out.iter().any(|(id, _)| id == integration) {
            return Err("The same integration is listed twice.".into());
        }
        out.push((integration.to_string(), parse_targets(&g["notifications"])?));
    }
    if out.iter().map(|(_, t)| t.len()).sum::<usize>() > MAX_BULK_NOTIFICATIONS {
        return Err(format!(
            "Delete at most {MAX_BULK_NOTIFICATIONS} notifications at once."
        ));
    }
    Ok(out)
}

fn parse_targets(v: &Value) -> Result<Vec<Target>, String> {
    let list = v
        .as_array()
        .filter(|l| !l.is_empty())
        .ok_or("Say which notifications to delete.")?;
    if list.len() > MAX_BULK_NOTIFICATIONS {
        return Err(format!(
            "Delete at most {MAX_BULK_NOTIFICATIONS} notifications at once."
        ));
    }
    let mut out: Vec<Target> = Vec::with_capacity(list.len());
    for n in list {
        let id = n["id"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 512)
            .ok_or("Say which notification.")?;
        let revision = match &n["revision"] {
            Value::Null => None,
            Value::String(r) if r.len() == 64 => Some(r.clone()),
            _ => {
                return Err(
                    "That notification's revision isn't valid. Refresh and try again.".into(),
                );
            }
        };
        if out.iter().any(|t| t.id == id) {
            return Err("The same notification is listed twice.".into());
        }
        out.push(Target {
            id: id.to_string(),
            revision,
        });
    }
    Ok(out)
}

/// Are all the targets among the messages the service lists now?
fn verify_listed(targets: &[Target], listed: &[String]) -> Result<(), String> {
    if targets.iter().all(|t| listed.contains(&t.id)) {
        Ok(())
    } else {
        Err("The Gotify messages changed. Refresh before deleting.".into())
    }
}

/// Delete the targets [`BULK_BATCH_SIZE`] at a time. With `check_revisions`, each batch first
/// asks `current` for the listed notifications' revisions and skips any that changed (or have
/// none). `delete` returns one outcome per ID: "deleted", "refused" or anything else for
/// unconfirmed. It stops at the deadline, and after a deletion it couldn't confirm.
async fn run_batches<C, CF, D, DF>(
    targets: &[Target],
    deadline: tokio::time::Instant,
    check_revisions: bool,
    mut current: C,
    mut delete: D,
) -> BulkOutcome
where
    C: FnMut() -> CF,
    CF: Future<Output = Result<HashMap<String, Option<String>>, String>>,
    D: FnMut(Vec<String>) -> DF,
    DF: Future<Output = Result<Vec<String>, String>>,
{
    let mut out = BulkOutcome::default();
    for batch in targets.chunks(BULK_BATCH_SIZE) {
        if tokio::time::Instant::now() >= deadline {
            out.has_failures = true;
            break;
        }
        let mut ids: Vec<String> = batch.iter().map(|t| t.id.clone()).collect();
        if check_revisions {
            let Ok(Ok(listed)) = tokio::time::timeout_at(deadline, current()).await else {
                out.has_failures = true;
                break;
            };
            ids = batch
                .iter()
                .filter(|t| t.revision.is_some() && listed.get(&t.id) == Some(&t.revision))
                .map(|t| t.id.clone())
                .collect();
            if ids.len() != batch.len() {
                out.has_failures = true;
            }
            if ids.is_empty() {
                continue;
            }
        }
        let sent = ids.len();
        match tokio::time::timeout_at(deadline, delete(ids)).await {
            Ok(Ok(results)) => {
                for i in 0..sent {
                    match results.get(i).map(String::as_str) {
                        Some("deleted") => {}
                        Some("refused") => out.has_failures = true,
                        _ => {
                            out.has_failures = true;
                            out.unconfirmed = true;
                        }
                    }
                }
            }
            // The adapter turned the batch down before sending anything.
            Ok(Err(_)) => {
                out.has_failures = true;
                break;
            }
            // Gave up waiting; the service may still be deleting them.
            Err(_) => {
                out.has_failures = true;
                out.unconfirmed = true;
            }
        }
        if out.unconfirmed {
            break;
        }
    }
    out
}

/// An adapter's extra capability, by kind and name.
fn extra(
    kind: &str,
    name: &str,
) -> Option<fn(integrations::Ctx, Value) -> integrations::BoxFut<Value>> {
    REGISTRY
        .extra
        .iter()
        .find(|((k, n), _)| *k == kind && *n == name)
        .map(|(_, f)| *f)
}

/// The outcomes in an adapter's `{ results: [...] }`.
fn outcomes(v: &Value) -> Vec<String> {
    v["results"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| r.as_str().unwrap_or("").to_string())
        .collect()
}

/// Delete the listed Gotify messages and dismiss the listed Home Assistant notifications, as
/// Homarr's deleteNotifications: each integration in batches of four, for at most 30 seconds,
/// one bulk deletion of the same messages at a time. Gotify messages must all still be listed;
/// Home Assistant notifications that changed since they were listed are skipped. Every
/// integration's cached list is dropped afterwards, so the next load shows what's left.
///
/// Returns `{ busy, hasFailures, unconfirmed }` over all the integrations.
async fn delete_all(c: &WidgetCtx, v: &Value) -> Result<Value, String> {
    let groups = parse_groups(v)?;
    // Check every integration before deleting anything.
    let mut work = Vec::with_capacity(groups.len());
    for (integration, targets) in groups {
        let a = c.for_action(&integration)?;
        if a.kind != "gotify" && a.kind != "homeAssistant" {
            return Err(format!("{} can't delete notifications.", a.name));
        }
        work.push((a, targets));
    }
    let deadline = tokio::time::Instant::now() + BULK_DELETE_TIMEOUT;
    let results = futures::future::join_all(
        work.iter()
            .map(|(a, targets)| delete_for_integration(a, targets, deadline)),
    )
    .await;
    let mut total = BulkOutcome::default();
    for r in results {
        total = total.merge(r.unwrap_or(BulkOutcome {
            has_failures: true,
            ..Default::default()
        }));
    }
    Ok(json!({
        "busy": total.busy,
        "hasFailures": total.has_failures,
        "unconfirmed": total.unconfirmed,
    }))
}

async fn delete_for_integration(
    a: &crate::widgets::Attached,
    targets: &[Target],
    deadline: tokio::time::Instant,
) -> Result<BulkOutcome, String> {
    let gotify = a.kind == "gotify";
    let username = if gotify {
        a.ctx.secret("username").ok()
    } else {
        None
    };
    let key = collection_key(&a.kind, &a.ctx.integ.url, username);
    if !acquire_bulk_lock(&mut BULK_LOCKS.lock().unwrap(), &key, Instant::now()) {
        return Ok(BulkOutcome {
            busy: true,
            ..Default::default()
        });
    }
    let mut lock = BulkLock {
        key: key.clone(),
        unconfirmed: false,
    };
    let out = async {
        let delete_name = if gotify {
            "deleteNotifications"
        } else {
            "dismissNotifications"
        };
        let delete_fn =
            extra(&a.kind, delete_name).ok_or("This integration can't delete notifications.")?;
        if gotify {
            if !allow_forced_refresh(
                &mut BULK_ADMISSIONS.lock().unwrap(),
                &[key.as_str()],
                Instant::now(),
            ) {
                return Err("Wait five seconds before deleting again.".to_string());
            }
            let list_fn = extra(&a.kind, "notificationIds")
                .ok_or("This integration can't list its messages.")?;
            let listed = match tokio::time::timeout_at(
                deadline,
                list_fn(a.ctx.clone(), Value::Null),
            )
            .await
            {
                Ok(Ok(v)) => v["ids"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|id| id.as_str().map(str::to_string))
                    .collect::<Vec<_>>(),
                _ => return Err("Couldn't check the Gotify message list. Try again.".to_string()),
            };
            verify_listed(targets, &listed)?;
        }
        let current = || async {
            let f = REGISTRY
                .notifications
                .get(a.kind.as_str())
                .ok_or("This integration can't list its notifications.")?;
            let list = f(a.ctx.clone()).await.map_err(|e| e.to_string())?;
            Ok(list.into_iter().map(|n| (n.id, n.revision)).collect())
        };
        let delete = |ids: Vec<String>| async move {
            let v = delete_fn(a.ctx.clone(), json!({ "ids": ids }))
                .await
                .map_err(|e| e.to_string())?;
            Ok(outcomes(&v))
        };
        Ok(run_batches(targets, deadline, !gotify, current, delete).await)
    }
    .await;
    integrations::invalidate(&a.id);
    lock.unconfirmed = out.as_ref().is_ok_and(|o| o.unconfirmed);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_is_an_option_and_off_by_default() {
        let d = crate::widgets::REGISTRY.def("notifications").unwrap();
        // Homarr's spec renders the widget with these options.
        let o = d.resolve_options(&json!({}));
        assert_eq!(o["hideLogos"], false);
        assert_eq!(o["playSound"], false);
        assert_eq!(o["messageFormat"], "auto");
        let saved = d.resolve_options(&json!({ "playSound": true }));
        assert_eq!(saved["playSound"], true);
    }

    /// The renderer is where the sound plays: when this fails, static/widgets/notifications.js
    /// no longer reads the option, offers the enable button, or keeps loading in the background.
    #[test]
    fn renderer_plays_sound_only_when_asked() {
        let js = include_str!("../../../static/widgets/notifications.js");
        assert!(js.contains("o.playSound"));
        assert!(js.contains("Enable and test sound"));
        assert!(js.contains("ctx.pollInBackground"));
        // Notifications are tracked per integration, at most 5,000 IDs each (Homarr's
        // maximumTrackedNotificationIds).
        assert!(js.contains("MAX_TRACKED = 5000"));
        let board = include_str!("../../../static/board.js");
        assert!(board.contains("pollInBackground"));
    }

    #[test]
    fn forced_refreshes_are_spaced_per_integration() {
        let mut last = HashMap::new();
        let t0 = Instant::now();
        assert!(allow_forced_refresh(&mut last, &["gotify", "ntfy"], t0));
        // Again within five seconds, for either integration: refused.
        let soon = t0 + Duration::from_secs(2);
        assert!(!allow_forced_refresh(&mut last, &["gotify"], soon));
        assert!(!allow_forced_refresh(&mut last, &["ntfy", "other"], soon));
        // A refusal doesn't count as a refresh, and other integrations aren't held up.
        assert!(!last.contains_key("other"));
        assert!(allow_forced_refresh(&mut last, &["other"], soon));
        // Five seconds on, allowed again.
        assert!(allow_forced_refresh(
            &mut last,
            &["gotify", "ntfy"],
            t0 + FORCED_REFRESH_MIN_INTERVAL
        ));
    }

    const REV_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const REV_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    fn target(id: &str, revision: Option<&str>) -> Target {
        Target {
            id: id.into(),
            revision: revision.map(str::to_string),
        }
    }

    fn far() -> tokio::time::Instant {
        tokio::time::Instant::now() + Duration::from_secs(30)
    }

    #[test]
    fn parses_bulk_deletions() {
        // The request Homarr's widget sends for a Gotify and a Home Assistant integration.
        let groups = parse_groups(&json!([
            { "integrationId": "gotify", "notifications": [{ "id": "gotify-message" }] },
            { "integrationId": "home-assistant", "notifications": [{ "id": "ha-message", "revision": REV_A }] }
        ]))
        .unwrap();
        assert_eq!(groups.len(), 2);
        assert_eq!(
            groups[0],
            ("gotify".into(), vec![target("gotify-message", None)])
        );
        assert_eq!(groups[1].1, vec![target("ha-message", Some(REV_A))]);
    }

    #[test]
    fn refuses_bad_bulk_deletions() {
        let one = |n: Value| parse_groups(&json!([{ "integrationId": "g", "notifications": n }]));
        assert!(parse_groups(&json!([])).is_err());
        assert!(parse_groups(&json!(null)).is_err());
        assert!(one(json!([])).is_err());
        assert!(one(json!([{ "id": "" }])).is_err());
        assert!(one(json!([{ "id": "x".repeat(513) }])).is_err());
        assert!(one(json!([{ "id": "1", "revision": "short" }])).is_err());
        assert_eq!(
            one(json!([{ "id": "1" }, { "id": "1" }])).unwrap_err(),
            "The same notification is listed twice."
        );
        assert!(
            parse_groups(&json!([
                { "integrationId": "g", "notifications": [{ "id": "1" }] },
                { "integrationId": "g", "notifications": [{ "id": "2" }] }
            ]))
            .is_err()
        );
        // At most a thousand at once, across all integrations.
        let many = |from: usize, n: usize| -> Value {
            (from..from + n)
                .map(|i| json!({ "id": i.to_string() }))
                .collect()
        };
        assert!(one(many(1, MAX_BULK_NOTIFICATIONS)).is_ok());
        assert!(one(many(1, MAX_BULK_NOTIFICATIONS + 1)).is_err());
        assert!(
            parse_groups(&json!([
                { "integrationId": "a", "notifications": many(1, 600) },
                { "integrationId": "b", "notifications": many(1, 401) }
            ]))
            .is_err()
        );
    }

    #[test]
    fn shares_keys_between_integrations_of_the_same_messages() {
        assert_eq!(
            collection_key("gotify", "http://gotify.lan/", Some("me")),
            collection_key("gotify", "http://gotify.lan", Some("me"))
        );
        assert_ne!(
            collection_key("gotify", "http://gotify.lan", Some("me")),
            collection_key("gotify", "http://gotify.lan", Some("you"))
        );
        assert_ne!(
            collection_key("gotify", "http://ha.lan", None),
            collection_key("homeAssistant", "http://ha.lan", None)
        );
    }

    #[test]
    fn runs_one_bulk_deletion_at_a_time() {
        let mut locks = HashMap::new();
        let t0 = Instant::now();
        assert!(acquire_bulk_lock(&mut locks, "k", t0));
        assert!(!acquire_bulk_lock(&mut locks, "k", t0));
        assert!(acquire_bulk_lock(&mut locks, "other", t0));
        release_bulk_lock(&mut locks, "k", false, t0);
        assert!(acquire_bulk_lock(&mut locks, "k", t0));
        // After an unconfirmed deletion, the lock is held for 90 seconds.
        release_bulk_lock(&mut locks, "k", true, t0);
        assert!(!acquire_bulk_lock(
            &mut locks,
            "k",
            t0 + Duration::from_secs(89)
        ));
        assert!(acquire_bulk_lock(&mut locks, "k", t0 + BULK_DELETE_LOCK));
    }

    #[test]
    fn deletes_only_listed_gotify_messages() {
        let listed = vec!["25".to_string(), "24".to_string()];
        assert!(verify_listed(&[target("25", None)], &listed).is_ok());
        assert!(verify_listed(&[target("25", None), target("23", None)], &listed).is_err());
    }

    #[tokio::test]
    async fn deletes_in_batches_of_four() {
        let targets: Vec<Target> = (1..=10).map(|i| target(&i.to_string(), None)).collect();
        let sent = Mutex::new(Vec::new());
        let out = run_batches(
            &targets,
            far(),
            false,
            || async { unreachable!("Gotify isn't asked for revisions") },
            |ids: Vec<String>| {
                sent.lock().unwrap().push(ids.clone());
                async move { Ok(ids.iter().map(|_| "deleted".to_string()).collect()) }
            },
        )
        .await;
        assert_eq!(out, BulkOutcome::default());
        let sent = sent.into_inner().unwrap();
        assert_eq!(sent.iter().map(Vec::len).collect::<Vec<_>>(), [4, 4, 2]);
        assert_eq!(sent[2], ["9", "10"]);
    }

    #[tokio::test]
    async fn skips_changed_home_assistant_notifications() {
        let targets = vec![
            target("same", Some(REV_A)),
            target("changed", Some(REV_A)),
            target("gone", Some(REV_A)),
            target("unrevised", None),
        ];
        let sent = Mutex::new(Vec::new());
        let out = run_batches(
            &targets,
            far(),
            true,
            || async {
                Ok(HashMap::from([
                    ("same".to_string(), Some(REV_A.to_string())),
                    ("changed".to_string(), Some(REV_B.to_string())),
                    ("unrevised".to_string(), Some(REV_A.to_string())),
                ]))
            },
            |ids: Vec<String>| {
                sent.lock().unwrap().push(ids.clone());
                async move { Ok(ids.iter().map(|_| "deleted".to_string()).collect()) }
            },
        )
        .await;
        assert_eq!(sent.into_inner().unwrap(), [["same"]]);
        assert!(out.has_failures);
        assert!(!out.unconfirmed);
    }

    #[tokio::test]
    async fn stops_after_an_unconfirmed_deletion() {
        let targets: Vec<Target> = (1..=8).map(|i| target(&i.to_string(), None)).collect();
        let calls = Mutex::new(0);
        let out = run_batches(
            &targets,
            far(),
            false,
            || async { Ok(HashMap::new()) },
            |ids: Vec<String>| {
                *calls.lock().unwrap() += 1;
                async move {
                    let mut r: Vec<String> = ids.iter().map(|_| "deleted".to_string()).collect();
                    r[1] = "unconfirmed".into();
                    Ok(r)
                }
            },
        )
        .await;
        assert_eq!(*calls.lock().unwrap(), 1);
        assert_eq!(
            out,
            BulkOutcome {
                busy: false,
                has_failures: true,
                unconfirmed: true
            }
        );
    }

    #[tokio::test]
    async fn keeps_going_after_a_refusal() {
        let targets: Vec<Target> = (1..=5).map(|i| target(&i.to_string(), None)).collect();
        let calls = Mutex::new(0);
        let out = run_batches(
            &targets,
            far(),
            false,
            || async { Ok(HashMap::new()) },
            |ids: Vec<String>| {
                *calls.lock().unwrap() += 1;
                async move { Ok(ids.iter().map(|_| "refused".to_string()).collect()) }
            },
        )
        .await;
        assert_eq!(*calls.lock().unwrap(), 2);
        assert!(out.has_failures);
        assert!(!out.unconfirmed);
    }

    #[tokio::test]
    async fn sends_nothing_after_the_deadline() {
        let targets = vec![target("1", None)];
        let out = run_batches(
            &targets,
            tokio::time::Instant::now(),
            false,
            || async { Ok(HashMap::new()) },
            |_: Vec<String>| async { unreachable!("nothing is sent after the deadline") },
        )
        .await;
        assert!(out.has_failures);
        assert!(!out.unconfirmed);
    }

    #[test]
    fn merges_outcomes() {
        let busy = BulkOutcome {
            busy: true,
            ..Default::default()
        };
        let failed = BulkOutcome {
            has_failures: true,
            ..Default::default()
        };
        assert_eq!(
            busy.merge(failed),
            BulkOutcome {
                busy: true,
                has_failures: true,
                unconfirmed: false
            }
        );
    }
}
