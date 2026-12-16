//! The "dockerContainers" widget: containers on the Docker host Hearth can reach, with their
//! state, health check, CPU and memory, and start, stop, restart and remove for administrators.
//! Ported from Homarr's widgets/src/docker, request-handler/src/docker.ts and
//! api/router/docker/docker-router.ts.
//!
//! Talks to the Docker Engine API over the Unix socket (`/var/run/docker.sock`, or
//! `DOCKER_HOST=unix:///path`) with a minimal HTTP/1.1 client, or over HTTP when
//! `DOCKER_HOST=tcp://host:port`. Like Homarr, everything here is for administrators only.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use futures::future::join_all;
use serde_json::{Value, json};

use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef};

const DEFAULT_SOCKET: &str = "/var/run/docker.sock";
const TIMEOUT: Duration = Duration::from_secs(5);

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("dockerContainers", "Docker stats", "server")
            .describe("Stats of your containers. Only administrators can see and control them.")
            .size(1, 1)
            .refresh_interval(30)
            .opt(Opt::multi_select(
                "columns",
                "Columns",
                &[
                    "name",
                    "state",
                    "host",
                    "cpuUsage",
                    "memoryUsage",
                    "actions",
                ],
                &[
                    ("name", "Name"),
                    ("state", "State"),
                    ("host", "Host"),
                    ("cpuUsage", "CPU"),
                    ("memoryUsage", "Memory"),
                    ("actions", "Actions"),
                    ("health", "Health check"),
                ],
            ))
            .opt(Opt::switch("enableRowSorting", "Enable row sorting", false))
            .opt(Opt::select(
                "defaultSort",
                "Sort by",
                "name",
                &[
                    ("name", "Name"),
                    ("state", "State"),
                    ("health", "Health check"),
                    ("cpuUsage", "CPU usage"),
                    ("memoryUsage", "Memory usage"),
                ],
            ))
            .opt(Opt::switch("descendingDefaultSort", "Descending", false))
            .opt(Opt::multi_text("containerFilter", "Containers to filter"))
            .opt(Opt::switch(
                "filterIsWhitelist",
                "Filter as a whitelist",
                false,
            ))
            .opt(Opt::switch("filterCaseSensitive", "Case sensitive", true))
            .opt(
                Opt::switch("filterAllowWildcards", "Allow wildcards", false)
                    .help("Use * for zero or more characters."),
            )
            .opts(Opt::table_layout()),
    );
    r.data.insert("dockerContainers", |c| Box::pin(data(c)));
    r.actions
        .insert("dockerContainers", |c, p| Box::pin(action(c, p)));
}

// --- where Docker is ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
enum Endpoint {
    Unix(String),
    Http(String),
}

impl Endpoint {
    fn from_env(docker_host: Option<&str>) -> Result<Self, String> {
        match docker_host.map(str::trim).filter(|h| !h.is_empty()) {
            None => Ok(Endpoint::Unix(DEFAULT_SOCKET.into())),
            Some(h) => {
                if let Some(p) = h.strip_prefix("unix://") {
                    Ok(Endpoint::Unix(p.into()))
                } else if let Some(a) = h
                    .strip_prefix("tcp://")
                    .or_else(|| h.strip_prefix("http://"))
                {
                    Ok(Endpoint::Http(format!(
                        "http://{}",
                        a.trim_end_matches('/')
                    )))
                } else {
                    Err(format!(
                        "DOCKER_HOST is set to \"{h}\", which Hearth can't use. Set it to unix:///var/run/docker.sock or tcp://host:2375."
                    ))
                }
            }
        }
    }

    fn host(&self) -> String {
        match self {
            Endpoint::Unix(_) => "local".into(),
            Endpoint::Http(u) => u.trim_start_matches("http://").to_string(),
        }
    }
}

fn endpoint() -> Result<Endpoint, String> {
    Endpoint::from_env(std::env::var("DOCKER_HOST").ok().as_deref())
}

#[derive(Debug)]
enum DockerError {
    /// The socket or host can't be reached: say how to mount it.
    Unavailable(String),
    Status(u16, String),
    Other(String),
}

impl DockerError {
    fn message(&self) -> String {
        match self {
            DockerError::Unavailable(m) | DockerError::Other(m) => m.clone(),
            DockerError::Status(s, m) if m.is_empty() => {
                format!("Docker answered with an error ({s}).")
            }
            DockerError::Status(_, m) => format!("Docker said: {m}"),
        }
    }
}

const MOUNT_HELP: &str = "Mount the Docker socket into Hearth's container to see your containers: add \
\"/var/run/docker.sock:/var/run/docker.sock\" under volumes in your Compose file (or pass \
-v /var/run/docker.sock:/var/run/docker.sock to docker run), or set DOCKER_HOST to unix:///path/to/docker.sock or tcp://host:2375.";

async fn call(c: &WidgetCtx, method: &str, path: &str) -> Result<Value, DockerError> {
    let ep = endpoint().map_err(DockerError::Unavailable)?;
    let (status, body) = match &ep {
        Endpoint::Unix(socket) => tokio::time::timeout(TIMEOUT, unix_request(socket, method, path))
            .await
            .map_err(|_| DockerError::Other("Docker took too long to answer.".into()))??,
        Endpoint::Http(base) => {
            let m = reqwest::Method::from_bytes(method.as_bytes())
                .map_err(|e| DockerError::Other(e.to_string()))?;
            let res =
                c.st.client
                    .request(m, format!("{base}{path}"))
                    .timeout(TIMEOUT)
                    .send()
                    .await
                    .map_err(|e| {
                        DockerError::Unavailable(format!(
                            "Can't reach Docker at {base} ({e}). {MOUNT_HELP}"
                        ))
                    })?;
            let status = res.status().as_u16();
            (
                status,
                res.bytes()
                    .await
                    .map_err(|e| DockerError::Other(e.to_string()))?
                    .to_vec(),
            )
        }
    };
    let json: Value = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&body).unwrap_or(Value::Null)
    };
    match status {
        200..=299 | 304 => Ok(json),
        s => Err(DockerError::Status(
            s,
            json["message"].as_str().unwrap_or("").to_string(),
        )),
    }
}

/// One HTTP/1.1 request over a Unix socket, read to the end (the request closes the connection).
async fn unix_request(
    socket: &str,
    method: &str,
    path: &str,
) -> Result<(u16, Vec<u8>), DockerError> {
    use std::io::ErrorKind;
    let stream = tokio::net::UnixStream::connect(socket).await.map_err(|e| match e.kind() {
        ErrorKind::NotFound | ErrorKind::ConnectionRefused => {
            DockerError::Unavailable(format!("There's no Docker socket at {socket}. {MOUNT_HELP}"))
        }
        ErrorKind::PermissionDenied => DockerError::Unavailable(format!(
            "Hearth isn't allowed to open {socket}. Run Hearth as a user in the docker group, or as root. {MOUNT_HELP}"
        )),
        _ => DockerError::Unavailable(format!("Can't open {socket} ({e}). {MOUNT_HELP}")),
    })?;
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: docker\r\nUser-Agent: Hearth\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    let io = |e: std::io::Error| DockerError::Other(format!("The Docker connection failed ({e})."));
    let mut sent = 0;
    let bytes = req.as_bytes();
    while sent < bytes.len() {
        stream.writable().await.map_err(io)?;
        match stream.try_write(&bytes[sent..]) {
            Ok(n) => sent += n,
            Err(e) if e.kind() == ErrorKind::WouldBlock => continue,
            Err(e) => return Err(io(e)),
        }
    }
    let mut buf = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    loop {
        stream.readable().await.map_err(io)?;
        match stream.try_read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(e) if e.kind() == ErrorKind::WouldBlock => continue,
            Err(e) => return Err(io(e)),
        }
    }
    parse_response(&buf)
        .ok_or_else(|| DockerError::Other("Docker sent a response Hearth couldn't read.".into()))
}

/// Status and body of a raw HTTP/1.1 response, decoding chunked bodies.
fn parse_response(raw: &[u8]) -> Option<(u16, Vec<u8>)> {
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = std::str::from_utf8(&raw[..split]).ok()?;
    let body = &raw[split + 4..];
    let mut lines = head.split("\r\n");
    let status: u16 = lines.next()?.split_whitespace().nth(1)?.parse().ok()?;
    let chunked = lines.any(|l| {
        let l = l.to_ascii_lowercase();
        l.starts_with("transfer-encoding:") && l.contains("chunked")
    });
    if !chunked {
        return Some((status, body.to_vec()));
    }
    let mut out = Vec::new();
    let mut rest = body;
    loop {
        let eol = rest.windows(2).position(|w| w == b"\r\n")?;
        let size_line = std::str::from_utf8(&rest[..eol]).ok()?;
        let size = usize::from_str_radix(size_line.split(';').next()?.trim(), 16).ok()?;
        rest = &rest[eol + 2..];
        if size == 0 {
            break;
        }
        out.extend_from_slice(rest.get(..size)?);
        rest = rest.get(size + 2..).unwrap_or(&[]);
    }
    Some((status, out))
}

// --- containers ---------------------------------------------------------------------------------

/// CPU counters from the previous poll, for when Docker's one-shot stats have no baseline.
static CPU_COUNTERS: LazyLock<Mutex<HashMap<String, (f64, f64, Instant)>>> =
    LazyLock::new(Default::default);

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

/// Percent of the host's CPU, from Docker's counters (Homarr's calculateCpuUsage).
fn cpu_usage(stats: &Value, previous: Option<(f64, f64)>) -> f64 {
    let cpu = &stats["cpu_stats"];
    let total = num(&cpu["cpu_usage"]["total_usage"]);
    if num(&cpu["online_cpus"]) == 0.0 || total == 0.0 {
        return 0.0;
    }
    let pre = &stats["precpu_stats"];
    let (prev_total, prev_system) = if num(&pre["system_cpu_usage"]) > 0.0 {
        (
            num(&pre["cpu_usage"]["total_usage"]),
            num(&pre["system_cpu_usage"]),
        )
    } else {
        previous.unwrap_or((0.0, 0.0))
    };
    let cpu_delta = total - prev_total;
    let system_delta = num(&cpu["system_cpu_usage"]) - prev_system;
    if system_delta <= 0.0 || cpu_delta < 0.0 {
        return 0.0;
    }
    cpu_delta / system_delta * 100.0
}

/// Memory in use, without the page cache (Homarr's calculateMemoryUsage).
fn memory_usage(stats: &Value) -> f64 {
    let m = &stats["memory_stats"];
    let usage = num(&m["usage"]);
    if usage == 0.0 {
        return 0.0;
    }
    let s = &m["stats"];
    let cache = ["cache", "total_inactive_file", "inactive_file"]
        .iter()
        .find_map(|k| s[*k].as_f64())
        .unwrap_or(0.0);
    usage - cache
}

/// The image name without registry, tag or digest: "lscr.io/linuxserver/sonarr:latest" → "sonarr".
fn image_name(image: &str) -> String {
    let no_digest = image.split('@').next().unwrap_or(image);
    let last = no_digest.rsplit('/').next().unwrap_or(no_digest);
    last.split(':').next().unwrap_or(last).to_string()
}

/// A running container's health check (Homarr's readContainerHealth): "none", "starting",
/// "healthy" or "unhealthy". None when the container isn't running or its health is unknown.
fn container_health(c: &Value) -> Option<&'static str> {
    const STATES: [&str; 4] = ["none", "starting", "healthy", "unhealthy"];
    if c["State"] != "running" {
        return None;
    }
    if let Some(s) = c["Health"]["Status"].as_str()
        && let Some(state) = STATES.iter().find(|h| **h == s)
    {
        return Some(state);
    }
    let status = c["Status"].as_str().unwrap_or("");
    // Docker Engine before API v1.52 reports health as a suffix, when available.
    if let Some(inner) = status
        .strip_suffix(')')
        .and_then(|s| s.rsplit_once('('))
        .map(|(_, inner)| inner.strip_prefix("health: ").unwrap_or(inner))
        && let Some(state) = STATES[1..].iter().find(|h| **h == inner)
    {
        return Some(state);
    }
    // Docker formats running containers without a health check as "Up <duration>".
    if c.get("Health").is_none() && plain_uptime(status) {
        return Some("none");
    }
    None
}

/// "Up 3 hours", "Up Less than a second", "Up About a minute", … with nothing after it.
fn plain_uptime(status: &str) -> bool {
    let Some(rest) = status.strip_prefix("Up ") else {
        return false;
    };
    if matches!(
        rest,
        "Less than a second" | "About a minute" | "About an hour"
    ) {
        return true;
    }
    let Some((n, unit)) = rest.split_once(' ') else {
        return false;
    };
    !n.is_empty()
        && n.bytes().all(|b| b.is_ascii_digit())
        && matches!(
            unit,
            "second" | "seconds" | "minutes" | "hours" | "days" | "weeks" | "months" | "years"
        )
}

fn map_container(c: &Value, host: &str, cpu: f64, memory: f64) -> Value {
    let name = container_name(c).unwrap_or("Unknown");
    let image = c["Image"].as_str().unwrap_or("");
    json!({
        "id": c["Id"],
        "name": name,
        "host": host,
        "state": c["State"],
        "status": c["Status"],
        "health": container_health(c),
        "image": image,
        "iconUrl": format!("https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/svg/{}.svg", image_name(image)),
        "cpuUsage": cpu,
        "memoryUsage": memory,
        "ports": c["Ports"],
    })
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    if !may_use_docker(&c) {
        return Ok(json!({ "admin": false }));
    }
    let host = endpoint().map(|e| e.host()).unwrap_or_default();
    let list = match call(&c, "GET", "/containers/json?all=true").await {
        Ok(v) => v,
        Err(DockerError::Unavailable(m)) => return Ok(json!({ "admin": true, "unavailable": m })),
        Err(e) => return Err(e.message()),
    };
    let containers = list.as_array().cloned().unwrap_or_default();
    let stats = join_all(containers.iter().map(|ct| {
        let c = c.clone();
        let id = ct["Id"].as_str().unwrap_or("").to_string();
        let running = ct["State"] == "running";
        async move {
            if !running {
                return Value::Null;
            }
            call(
                &c,
                "GET",
                &format!("/containers/{id}/stats?stream=false&one-shot=true"),
            )
            .await
            .unwrap_or(Value::Null)
        }
    }))
    .await;
    let mut counters = CPU_COUNTERS.lock().unwrap();
    counters.retain(|_, (_, _, at)| at.elapsed() < Duration::from_secs(600));
    let out: Vec<Value> = containers
        .iter()
        .zip(stats.iter())
        .map(|(ct, s)| {
            let id = ct["Id"].as_str().unwrap_or("").to_string();
            let cpu = cpu_usage(s, counters.get(&id).map(|(t, sy, _)| (*t, *sy)));
            let (total, system) = (
                num(&s["cpu_stats"]["cpu_usage"]["total_usage"]),
                num(&s["cpu_stats"]["system_cpu_usage"]),
            );
            if total > 0.0 && system > 0.0 {
                counters.insert(id, (total, system, Instant::now()));
            }
            map_container(ct, &host, cpu, memory_usage(s))
        })
        .collect();
    Ok(json!({ "admin": true, "containers": out }))
}

async fn action(c: Arc<WidgetCtx>, p: Value) -> Result<Value, String> {
    let act = p["action"].as_str().unwrap_or("");
    let ids: Vec<String> = p["ids"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect();
    lifecycle(&c, act, &ids).await
}

/// Is this viewer allowed to see and control Docker containers? Administrators only, as in
/// Homarr.
pub fn may_use_docker(c: &WidgetCtx) -> bool {
    c.viewer.is_admin()
}

/// Docker's containers (as the Engine API lists them), without stats, for administrators.
/// `Ok(Err(message))` when Docker can't be reached.
pub async fn list(c: &WidgetCtx) -> Result<Result<Vec<Value>, String>, String> {
    if !may_use_docker(c) {
        return Err("Only administrators can see Docker containers.".into());
    }
    match call(c, "GET", "/containers/json?all=true").await {
        Ok(v) => Ok(Ok(v.as_array().cloned().unwrap_or_default())),
        Err(DockerError::Unavailable(m)) => Ok(Err(m)),
        Err(e) => Err(e.message()),
    }
}

/// A container's name as people know it, without Docker's leading slash.
pub fn container_name(c: &Value) -> Option<&str> {
    c["Names"][0].as_str().map(|n| n.trim_start_matches('/'))
}

/// Start, stop, restart or remove containers, for administrators only.
pub async fn lifecycle(c: &WidgetCtx, act: &str, ids: &[String]) -> Result<Value, String> {
    if !may_use_docker(c) {
        return Err("Only administrators can control Docker containers.".into());
    }
    if ids.is_empty() {
        return Err("Choose at least one container.".into());
    }
    let mut errors = Vec::new();
    for id in ids {
        if id.is_empty()
            || !id
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' || ch == '.')
        {
            return Err("That isn't a container id.".into());
        }
        let (method, path) = match act {
            "start" | "stop" | "restart" => ("POST", format!("/containers/{id}/{act}")),
            "remove" => ("DELETE", format!("/containers/{id}")),
            _ => return Err("Unknown action.".into()),
        };
        if let Err(e) = call(c, method, &path).await {
            errors.push(e.message());
        }
    }
    if errors.is_empty() {
        Ok(json!({ "ok": true }))
    } else {
        let verb = match act {
            "start" => "started",
            "stop" => "stopped",
            "restart" => "restarted",
            _ => "removed",
        };
        Err(format!(
            "Some containers couldn't be {verb}. {}",
            errors.join(" ")
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_docker_host() {
        assert_eq!(
            Endpoint::from_env(None).unwrap(),
            Endpoint::Unix(DEFAULT_SOCKET.into())
        );
        assert_eq!(
            Endpoint::from_env(Some("unix:///run/user/1000/docker.sock")).unwrap(),
            Endpoint::Unix("/run/user/1000/docker.sock".into())
        );
        assert_eq!(
            Endpoint::from_env(Some("tcp://10.0.0.2:2375")).unwrap(),
            Endpoint::Http("http://10.0.0.2:2375".into())
        );
        assert!(Endpoint::from_env(Some("ssh://me@box")).is_err());
    }

    #[test]
    fn parses_plain_and_chunked_responses() {
        let plain = b"HTTP/1.1 204 No Content\r\nApi-Version: 1.45\r\n\r\n";
        assert_eq!(parse_response(plain), Some((204, vec![])));
        let chunked = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\n\r\n5\r\n[{\"a\"\r\n3\r\n:1}\r\n1\r\n]\r\n0\r\n\r\n";
        let (status, body) = parse_response(chunked).unwrap();
        assert_eq!(status, 200);
        assert_eq!(body, b"[{\"a\":1}]");
    }

    #[test]
    fn calculates_cpu_and_memory() {
        let stats = json!({
            "cpu_stats": { "online_cpus": 4, "cpu_usage": { "total_usage": 2_000 }, "system_cpu_usage": 20_000 },
            "precpu_stats": { "cpu_usage": { "total_usage": 1_000 }, "system_cpu_usage": 10_000 },
            "memory_stats": { "usage": 500, "stats": { "inactive_file": 100 } }
        });
        assert_eq!(cpu_usage(&stats, None), 10.0);
        assert_eq!(memory_usage(&stats), 400.0);
        // One-shot stats have no baseline: use the previous poll's counters.
        let one_shot = json!({
            "cpu_stats": { "online_cpus": 4, "cpu_usage": { "total_usage": 2_000 }, "system_cpu_usage": 20_000 },
            "precpu_stats": { "cpu_usage": { "total_usage": 0 }, "system_cpu_usage": 0 }
        });
        assert_eq!(cpu_usage(&one_shot, Some((1_500.0, 15_000.0))), 10.0);
        assert_eq!(cpu_usage(&Value::Null, None), 0.0);
        assert_eq!(memory_usage(&Value::Null), 0.0);
    }

    #[test]
    fn maps_containers() {
        let c = json!({ "Id": "abc", "Names": ["/sonarr"], "Image": "lscr.io/linuxserver/sonarr:latest", "State": "running",
            "Status": "Up 2 hours", "Ports": [] });
        let v = map_container(&c, "local", 1.5, 1024.0);
        assert_eq!(v["name"], "sonarr");
        assert_eq!(
            v["iconUrl"],
            "https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/svg/sonarr.svg"
        );
        assert_eq!(image_name("postgres@sha256:abc"), "postgres");
        assert_eq!(image_name("redis"), "redis");
        assert_eq!(v["health"], "none");
    }

    #[test]
    fn reads_container_health() {
        let health = |v: Value| container_health(&v);
        // Docker Engine API v1.52+ reports a Health object.
        assert_eq!(
            health(
                json!({ "State": "running", "Status": "Up 2 hours (healthy)", "Health": { "Status": "unhealthy" } })
            ),
            Some("unhealthy")
        );
        assert_eq!(
            health(
                json!({ "State": "running", "Status": "Up 5 seconds", "Health": { "Status": "none" } })
            ),
            Some("none")
        );
        // Older engines put it at the end of Status.
        assert_eq!(
            health(json!({ "State": "running", "Status": "Up 10 seconds (health: starting)" })),
            Some("starting")
        );
        assert_eq!(
            health(json!({ "State": "running", "Status": "Up 3 days (healthy)" })),
            Some("healthy")
        );
        assert_eq!(
            health(json!({ "State": "running", "Status": "Up 1 second (unhealthy)" })),
            Some("unhealthy")
        );
        // Without a health check, legacy engines show only the uptime.
        for status in [
            "Up 1 second",
            "Up 45 minutes",
            "Up Less than a second",
            "Up About a minute",
            "Up About an hour",
        ] {
            assert_eq!(
                health(json!({ "State": "running", "Status": status })),
                Some("none"),
                "{status}"
            );
        }
        // Unknown: paused, an unrecognised suffix, or a Health object without a known status.
        assert_eq!(
            health(json!({ "State": "running", "Status": "Up 2 hours (Paused)" })),
            None
        );
        assert_eq!(
            health(json!({ "State": "running", "Status": "Up 2 hours", "Health": {} })),
            None
        );
        assert_eq!(
            health(json!({ "State": "running", "Status": "Up 1 minute" })),
            None
        );
        assert_eq!(
            health(
                json!({ "State": "exited", "Status": "Exited (0) 2 hours ago", "Health": { "Status": "healthy" } })
            ),
            None
        );
    }
}
