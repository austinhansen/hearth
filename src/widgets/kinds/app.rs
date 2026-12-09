//! The "app" widget: one app from the catalogue, with its status light.
//!
//! An app can be linked to a Docker container (Homarr's `dockerContainer` option, app/docker):
//! the tile then shows the container's state instead of the ping, and administrators get a
//! button to start or stop it. Docker is for administrators only, as in the Docker widget
//! ([`dockercontainers`]); other people see the ping as before.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use super::dockercontainers;
use crate::integrations;
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("app", "App", "app")
            .describe("A link to one of your apps, with its icon and whether it's up.")
            .size(1, 1)
            // Only items linked to a container load anything (see `data`).
            .refresh(30)
            .opt(Opt::app("appId", "App"))
            .opt(Opt::select(
                "openIn",
                "Open in",
                "sameTab",
                &[("sameTab", "This tab"), ("newTab", "A new tab")],
            ))
            .opt(Opt::switch("showTitle", "Show the name", true))
            .opt(Opt::select(
                "descriptionDisplayMode",
                "Description",
                "tooltip",
                &[
                    ("normal", "Under the name"),
                    ("tooltip", "On hover"),
                    ("hidden", "Hidden"),
                ],
            ))
            .opt(Opt::select(
                "layout",
                "Layout",
                "column",
                &[
                    ("column", "Icon above"),
                    ("row", "Icon beside"),
                    ("row-reverse", "Icon after"),
                ],
            ))
            .opt(Opt::switch("pingEnabled", "Show whether it's up", true))
            .opt(Opt::text("dockerContainer", "Docker container", "").help(
                "The name of the app's container, to show its state and start or stop it. Only administrators see and control containers. While editing, the app suggests a container when one matches.",
            )),
    );
    r.data.insert("app", |c| Box::pin(data(c)));
    r.actions.insert("app", |c, p| Box::pin(action(c, p)));
}

// --- suggesting a container (Homarr's container-option.ts) ------------------------------------

/// What an app is known by, to match it with a container.
#[derive(Default)]
pub struct AppHints<'a> {
    pub name: &'a str,
    pub href: Option<&'a str>,
    pub ping_url: Option<&'a str>,
}

fn normalize(s: &str) -> String {
    s.chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_ascii_lowercase()
}

/// How well a container matches: its name (3), the subdomain of a URL (2), a published port
/// (1). Apps behind a reverse proxy share at most their name or subdomain with the container,
/// so a port is the weakest hint.
fn score(app: &AppHints, name: &str, public_ports: &[u16]) -> u8 {
    let name = normalize(name);
    if normalize(app.name) == name {
        return 3;
    }
    let urls: Vec<reqwest::Url> = [app.href, app.ping_url]
        .into_iter()
        .flatten()
        .filter_map(|u| reqwest::Url::parse(u).ok())
        .collect();
    let sub = |u: &reqwest::Url| {
        u.host_str()
            .and_then(|h| h.split('.').next())
            .map(normalize)
    };
    if urls
        .iter()
        .any(|u| sub(u).as_deref() == Some(name.as_str()))
    {
        return 2;
    }
    if urls
        .iter()
        .any(|u| u.port().is_some_and(|p| public_ports.contains(&p)))
    {
        return 1;
    }
    0
}

/// The container that most likely runs the app, from Docker's container list; none when two
/// match equally well.
pub fn suggest<'a>(app: &AppHints, containers: &'a [Value]) -> Option<&'a str> {
    let mut best: Option<&str> = None;
    let mut best_score = 0;
    let mut tied = false;
    for c in containers {
        let Some(name) = dockercontainers::container_name(c) else {
            continue;
        };
        let ports: Vec<u16> = c["Ports"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| p["PublicPort"].as_u64())
            .filter_map(|p| u16::try_from(p).ok())
            .collect();
        let s = score(app, name, &ports);
        if s > best_score {
            best = Some(name);
            best_score = s;
            tied = false;
        } else if s > 0 && s == best_score {
            tied = true;
        }
    }
    if tied { None } else { best }
}

// --- the linked container --------------------------------------------------------------------

/// The cache key of Docker's container list, shared by app items (see [`integrations::invalidate`]).
const CACHE_PREFIX: &str = "docker";

async fn containers(c: &WidgetCtx) -> Result<Value, String> {
    let fut = async {
        match dockercontainers::list(c).await {
            Ok(Ok(list)) => Ok(json!({ "containers": list })),
            Ok(Err(unavailable)) => Ok(json!({ "unavailable": unavailable })),
            Err(e) => Err(integrations::Error::Other(e)),
        }
    };
    integrations::cached(
        format!("{CACHE_PREFIX}:containers"),
        Duration::from_secs(10),
        fut,
    )
    .await
    .map_err(|e| e.to_string())
}

fn find<'a>(list: &'a Value, name: &str) -> Option<&'a Value> {
    list["containers"]
        .as_array()?
        .iter()
        .find(|c| dockercontainers::container_name(c) == Some(name))
}

/// The linked container's state, for people who may use Docker; nothing for everyone else.
async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let name = c.opt_str("dockerContainer").trim();
    if name.is_empty() || !dockercontainers::may_use_docker(&c) {
        return Ok(Value::Null);
    }
    let list = containers(&c).await?;
    if let Some(m) = list["unavailable"].as_str() {
        return Ok(json!({ "name": name, "unavailable": m }));
    }
    Ok(match find(&list, name) {
        Some(ct) => json!({ "name": name, "state": ct["State"], "status": ct["Status"] }),
        None => json!({ "name": name, "notFound": true }),
    })
}

async fn action(c: Arc<WidgetCtx>, p: Value) -> Result<Value, String> {
    match p["op"].as_str().unwrap_or("") {
        // The container to suggest while editing (Homarr's suggestDockerContainer).
        "suggest" => {
            if !dockercontainers::may_use_docker(&c) {
                return Ok(Value::Null);
            }
            let list = containers(&c).await?;
            let app = &p["app"];
            let hints = AppHints {
                name: app["name"].as_str().unwrap_or(""),
                href: app["href"].as_str(),
                ping_url: app["pingUrl"].as_str(),
            };
            let all = list["containers"].as_array().cloned().unwrap_or_default();
            Ok(json!({ "suggestion": suggest(&hints, &all) }))
        }
        // Start or stop the linked container, with the Docker widget's permission check.
        op @ ("start" | "stop") => {
            let name = c.opt_str("dockerContainer").trim();
            if name.is_empty() {
                return Err("Link a container in this item's settings first.".into());
            }
            if !dockercontainers::may_use_docker(&c) {
                return Err("Only administrators can control Docker containers.".into());
            }
            let list = containers(&c).await?;
            let id = find(&list, name)
                .and_then(|ct| ct["Id"].as_str())
                .ok_or_else(|| format!("There's no container named {name}."))?
                .to_string();
            let out = dockercontainers::lifecycle(&c, op, &[id]).await;
            integrations::invalidate(CACHE_PREFIX);
            out
        }
        _ => Err("Unknown action.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn container(name: &str, ports: &[u16]) -> Value {
        let ports: Vec<Value> = ports.iter().map(|p| json!({ "PublicPort": p })).collect();
        json!({ "Names": [format!("/{name}")], "Ports": ports })
    }

    #[test]
    fn suggests_the_likely_container() {
        let list = [
            container("jellyfin", &[8096]),
            container("sonarr", &[8989]),
            container("radarr", &[7878]),
        ];
        let app = |name, href| AppHints {
            name,
            href,
            ping_url: None,
        };
        // By name, ignoring case and punctuation.
        assert_eq!(suggest(&app("Jelly-Fin", None), &list), Some("jellyfin"));
        // By the subdomain of its link.
        assert_eq!(
            suggest(&app("TV", Some("https://sonarr.home.lan")), &list),
            Some("sonarr")
        );
        // By a published port.
        assert_eq!(
            suggest(&app("Movies", Some("http://10.0.0.2:7878")), &list),
            Some("radarr")
        );
        assert_eq!(suggest(&app("Nothing", Some("not a url")), &list), None);
        // A tie gives no suggestion.
        let twins = [container("a", &[80]), container("b", &[80])];
        assert_eq!(suggest(&app("x", Some("http://h:80/")), &twins), None);
        // ... unless a better match breaks it.
        let twins = [
            container("a", &[8080]),
            container("b", &[8080]),
            container("c", &[]),
        ];
        assert_eq!(
            suggest(&app("C", Some("http://h:8080/")), &twins),
            Some("c")
        );
    }

    #[test]
    fn finds_containers_by_name() {
        let list =
            json!({ "containers": [container("web", &[]), { "Names": ["/db"], "Id": "abc" }] });
        assert_eq!(find(&list, "db").unwrap()["Id"], "abc");
        assert!(find(&list, "/db").is_none());
        assert!(find(&json!({ "unavailable": "x" }), "db").is_none());
        let def = crate::widgets::REGISTRY.def("app").unwrap();
        assert_eq!(def.resolve_options(&json!({}))["dockerContainer"], "");
    }
}
