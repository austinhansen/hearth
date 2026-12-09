//! Coolify: projects, applications, services and servers of a Coolify instance.
//! Ported from Homarr's coolify/coolify-integration.ts and coolify-types.ts.
//!
//! Authenticates with an API token as a bearer. The instance info keeps Coolify's own
//! snake_case resource fields (as Homarr does) and adds the project and environment each
//! resource belongs to, so the widget can link straight to it.

use std::collections::HashMap;
use std::time::Duration;

use reqwest::RequestBuilder;
use serde_json::{Value, json};

use super::util::{expect_array, opt_text, text, thousands};
use crate::integrations::*;

const PROJECT_DETAIL_CONCURRENCY: usize = 4;
const PROJECT_DETAIL_TIMEOUT: Duration = Duration::from_secs(5);

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth
        .insert("coolify", AdapterAuth::Static(HttpAuth::Bearer("apiKey")));
    r.test.insert("coolify", |c| Box::pin(test(c)));
    r.version.insert("coolify", |c| Box::pin(version(c)));
    r.extra.insert(("coolify", "instanceInfo"), |c, _| {
        Box::pin(instance_info(c))
    });
    r.stats.insert("coolify", |c| Box::pin(stats(c)));
}

fn auth(c: &Ctx, req: RequestBuilder) -> R<RequestBuilder> {
    Ok(req.bearer_auth(c.secret("apiKey")?))
}

async fn get(c: &Ctx, path: &str) -> R<Value> {
    c.json(auth(c, c.get(path))?).await
}

async fn test(c: Ctx) -> R<()> {
    c.ok(c.get("/api/health")).await?;
    c.ok(auth(&c, c.get("/api/v1/version"))?).await
}

async fn version_text(c: &Ctx) -> R<String> {
    Ok(c.text(auth(c, c.get("/api/v1/version"))?)
        .await?
        .trim()
        .to_string())
}

async fn version(c: Ctx) -> R<ServiceVersion> {
    Ok(ServiceVersion {
        version: version_text(&c).await?,
    })
}

/// Projects with their environments, four at a time. A project whose details fail keeps
/// its summary (without environments), as in Homarr.
async fn projects_with_environments(c: &Ctx) -> R<Vec<Value>> {
    let projects = expect_array(get(c, "/api/v1/projects").await?, "projects")?;
    let mut out = Vec::with_capacity(projects.len());
    for batch in projects.chunks(PROJECT_DETAIL_CONCURRENCY) {
        let details = futures::future::join_all(batch.iter().map(|p| {
            let path = format!("/api/v1/projects/{}", text(&p["uuid"]));
            async move {
                let req = auth(c, c.get(&path))?.timeout(PROJECT_DETAIL_TIMEOUT);
                c.json::<Value>(req).await
            }
        }))
        .await;
        for (p, d) in batch.iter().zip(details) {
            out.push(match d {
                Ok(mut d) if d.is_object() => {
                    if d["description"].is_null() {
                        d["description"] = p["description"].clone();
                    }
                    d
                }
                _ => p.clone(),
            });
        }
    }
    Ok(out)
}

struct EnvContext {
    project_name: Value,
    project_uuid: Value,
    environment_name: Value,
    environment_uuid: Value,
}

fn add_context(resource: &mut Value, envs: &HashMap<i64, EnvContext>) {
    let ctx = resource["environment_id"]
        .as_i64()
        .and_then(|id| envs.get(&id));
    if let (Some(ctx), Some(o)) = (ctx, resource.as_object_mut()) {
        o.insert("projectName".into(), ctx.project_name.clone());
        o.insert("projectUuid".into(), ctx.project_uuid.clone());
        o.insert("environmentName".into(), ctx.environment_name.clone());
        o.insert("environmentUuid".into(), ctx.environment_uuid.clone());
    }
}

/// Homarr's `CoolifyInstanceInfo` from the raw lists. `projects` is null when they couldn't
/// be listed at all.
pub fn build_instance_info(
    version: String,
    mut applications: Vec<Value>,
    mut services: Vec<Value>,
    projects: Option<Vec<Value>>,
    servers: Vec<Value>,
) -> Value {
    let mut envs = HashMap::new();
    for p in projects.iter().flatten() {
        for e in p["environments"].as_array().into_iter().flatten() {
            if let Some(id) = e["id"].as_i64() {
                envs.insert(
                    id,
                    EnvContext {
                        project_name: p["name"].clone(),
                        project_uuid: p["uuid"].clone(),
                        environment_name: e["name"].clone(),
                        environment_uuid: if e["uuid"].is_string() {
                            e["uuid"].clone()
                        } else {
                            Value::Null
                        },
                    },
                );
            }
        }
    }
    for a in &mut applications {
        add_context(a, &envs);
    }
    for s in &mut services {
        // A service's address is its own, or its first application's that has one.
        if opt_text(&s["fqdn"]).is_none() {
            let fqdn = s["applications"]
                .as_array()
                .into_iter()
                .flatten()
                .find_map(|a| opt_text(&a["fqdn"]))
                .map(Value::String)
                .unwrap_or(Value::Null);
            s["fqdn"] = fqdn;
        }
        add_context(s, &envs);
    }
    json!({
        "version": version,
        "projects": projects,
        "applications": applications,
        "services": services,
        "servers": servers,
    })
}

async fn instance_info(c: Ctx) -> R<Value> {
    let (version, applications, services, projects, servers) = tokio::join!(
        version_text(&c),
        get(&c, "/api/v1/applications"),
        get(&c, "/api/v1/services"),
        projects_with_environments(&c),
        get(&c, "/api/v1/servers"),
    );
    Ok(build_instance_info(
        version?,
        expect_array(applications?, "applications")?,
        expect_array(services?, "services")?,
        // Without projects the widget still shows every resource's status.
        projects.ok(),
        expect_array(servers?, "servers")?,
    ))
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let info = instance_info(c).await?;
    let n = |k: &str| thousands(info[k].as_array().map_or(0, Vec::len) as f64);
    Ok(vec![
        stat("Applications", n("applications")),
        stat("Services", n("services")),
        stat("Servers", n("servers")),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_project_context_to_resources() {
        let projects = vec![json!({
            "id": 1, "uuid": "proj-uuid-1", "name": "My Project",
            "environments": [
                { "id": 1, "uuid": "env-uuid-1", "name": "production", "project_id": 1 },
                { "id": 2, "uuid": "env-uuid-2", "name": "staging", "project_id": 1 }
            ]
        })];
        let apps = vec![
            json!({ "uuid": "app-uuid-1", "name": "my-app", "status": "running", "environment_id": 1 }),
            json!({ "uuid": "app-uuid-2", "name": "other-app", "status": "stopped", "environment_id": 2 }),
        ];
        let services = vec![json!({
            "uuid": "service-uuid-1", "name": "postgres", "status": "running:healthy", "environment_id": 1,
            "applications": [{ "uuid": "a", "name": "db" }, { "uuid": "b", "name": "web", "fqdn": "https://pg.example.com" }]
        })];
        let servers =
            vec![json!({ "uuid": "server-uuid-1", "name": "Server 1", "is_reachable": true })];
        let info = build_instance_info("4.0.0".into(), apps, services, Some(projects), servers);
        assert_eq!(info["version"], "4.0.0");
        assert_eq!(info["applications"][0]["projectName"], "My Project");
        assert_eq!(info["applications"][0]["environmentUuid"], "env-uuid-1");
        assert_eq!(info["applications"][1]["environmentName"], "staging");
        assert_eq!(info["applications"][1]["status"], "stopped");
        assert_eq!(info["services"][0]["fqdn"], "https://pg.example.com");
        assert_eq!(info["services"][0]["projectUuid"], "proj-uuid-1");
    }

    #[test]
    fn keeps_statuses_without_projects() {
        let info = build_instance_info(
            "4".into(),
            vec![json!({ "uuid": "app-uuid-1", "name": "my-app", "status": "running" })],
            vec![json!({ "uuid": "service-uuid-1", "name": "postgres", "status": "stopped" })],
            None,
            vec![],
        );
        assert_eq!(info["projects"], Value::Null);
        assert_eq!(info["applications"][0]["status"], "running");
        assert_eq!(info["services"][0]["status"], "stopped");
        assert!(info["applications"][0].get("projectName").is_none());
    }
}
