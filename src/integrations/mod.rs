//! Integrations: connections to the services people run (Sonarr, Pi-hole, Jellyfin, …).
//!
//! `defs` lists every kind Homarr supports, with its secrets and categories. Each kind has
//! a file in `adapters/` whose `register` fills in the capabilities it supports (calendar,
//! downloads, DNS hole, …) in the `Registry`. Widgets ask the registry for a capability by
//! kind, so adding an integration never touches widget code and vice versa.

pub mod adapters;
pub mod defs;
pub mod store;
pub mod types;

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use reqwest::{Method, RequestBuilder, Response, StatusCode};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

pub use types::*;

// --- definitions -------------------------------------------------------------------------

/// How to authenticate arbitrary HTTP requests (used by the generic stats and custom API
/// widgets, and as a default for adapters).
#[derive(Debug)]
pub enum HttpAuth {
    None,
    /// The adapter does its own authentication.
    Adapter,
    Bearer(&'static str),
    Header {
        name: &'static str,
        prefix: &'static str,
        secret: &'static str,
    },
    Query {
        name: &'static str,
        secret: &'static str,
    },
    Basic {
        user: &'static str,
        fixed_user: &'static str,
        pass: &'static str,
    },
    /// Pick by which secrets are present (the first mode whose secrets all exist, most first).
    Modes(&'static [(&'static [&'static str], HttpAuth)]),
}

#[derive(Debug)]
pub struct Def {
    pub kind: &'static str,
    pub name: &'static str,
    pub icon: &'static str,
    /// Alternative sets of secrets; an integration must have exactly one complete set.
    pub secrets: &'static [&'static [&'static str]],
    pub optional_secrets: &'static [&'static str],
    pub categories: &'static [&'static str],
    pub default_port: u16,
    // Carried over from Homarr's definitions for parity; nothing reads it yet.
    #[allow(dead_code)]
    pub default_url: &'static str,
    pub http_auth: HttpAuth,
}

pub fn def(kind: &str) -> Option<&'static Def> {
    defs::DEFS.iter().find(|d| d.kind == kind)
}

/// Kinds people can create (the mock integration is for development only).
pub fn creatable() -> impl Iterator<Item = &'static Def> {
    defs::DEFS
        .iter()
        .filter(|d| d.kind != "mock" || cfg!(debug_assertions))
}

/// Human labels for secret kinds.
pub fn secret_label(kind: &str) -> &'static str {
    match kind {
        "apiKey" => "API key",
        "username" => "Username",
        "password" => "Password",
        "tokenId" => "Token ID",
        "realm" => "Realm",
        "personalAccessToken" => "Personal access token",
        "fenrusDashboardToken" => "Fenrus dashboard token",
        "topic" => "Topic",
        "opnsenseApiKey" => "API key",
        "opnsenseApiSecret" => "API secret",
        "patchmonApiKey" => "API key",
        "patchmonApiSecret" => "API secret",
        "url" => "Calendar address",
        "privateKey" => "Private key",
        "githubAppId" => "GitHub app ID",
        "githubInstallationId" => "GitHub installation ID",
        "slug" => "Status page slug",
        "wazuhIndexerUrl" => "Indexer address",
        "wazuhIndexerUsername" => "Indexer username",
        "wazuhIndexerPassword" => "Indexer password",
        "totpSecret" => "TOTP secret",
        _ => "Secret",
    }
}

/// Secrets shown in the clear in the edit form (usernames, ids); the rest are write-only.
pub fn secret_is_public(kind: &str) -> bool {
    matches!(
        kind,
        "username"
            | "tokenId"
            | "realm"
            | "topic"
            | "patchmonApiKey"
            | "githubAppId"
            | "githubInstallationId"
            | "slug"
            | "wazuhIndexerUrl"
            | "wazuhIndexerUsername"
    )
}

pub fn secret_is_multiline(kind: &str) -> bool {
    kind == "privateKey"
}

// --- errors ------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", content = "detail", rename_all = "camelCase")]
pub enum Error {
    /// The credentials were refused.
    Unauthorized,
    NotFound,
    Status(u16),
    Connect,
    Timeout,
    Tls,
    /// The answer wasn't in the expected shape.
    Parse(String),
    /// This integration can't do what was asked.
    Unsupported,
    MissingSecret(String),
    Other(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Unauthorized => write!(
                f,
                "The credentials were refused. Check the API key, username or password."
            ),
            Error::NotFound => write!(
                f,
                "Nothing answers at that address. Check the URL and any base path."
            ),
            Error::Status(s) => write!(f, "The service answered with an error ({s})."),
            Error::Connect => write!(
                f,
                "Can't connect. Check the address and that the service is running."
            ),
            Error::Timeout => write!(f, "The service took too long to answer."),
            Error::Tls => write!(f, "The secure connection failed."),
            Error::Parse(what) => write!(f, "The service sent something unexpected ({what})."),
            Error::Unsupported => write!(f, "This integration doesn't support that."),
            Error::MissingSecret(k) => {
                write!(f, "The {} is missing.", secret_label(k).to_lowercase())
            }
            Error::Other(m) => write!(f, "{m}"),
        }
    }
}

impl From<reqwest::Error> for Error {
    fn from(e: reqwest::Error) -> Self {
        if e.is_timeout() {
            Error::Timeout
        } else if e.is_connect() {
            if format!("{e:?}").contains("certificate") {
                Error::Tls
            } else {
                Error::Connect
            }
        } else if e.is_decode() {
            Error::Parse(e.to_string())
        } else if let Some(s) = e.status() {
            Error::from_status(s)
        } else {
            Error::Other(e.to_string())
        }
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error::Parse(e.to_string())
    }
}

impl Error {
    pub fn from_status(s: StatusCode) -> Self {
        match s.as_u16() {
            401 | 403 => Error::Unauthorized,
            404 => Error::NotFound,
            n => Error::Status(n),
        }
    }
}

pub type R<T> = Result<T, Error>;
pub type BoxFut<T> = Pin<Box<dyn Future<Output = R<T>> + Send>>;

// --- a running integration -----------------------------------------------------------------

/// An integration with its secrets decrypted, ready to call.
#[derive(Clone, Debug)]
pub struct Integration {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub url: String,
    pub external_url: String,
    pub secrets: HashMap<String, String>,
}

/// What adapters receive: the integration plus an HTTP client.
pub struct Context {
    pub integ: Integration,
    pub client: reqwest::Client,
}

pub type Ctx = Arc<Context>;

impl Context {
    pub fn kind(&self) -> &str {
        &self.integ.kind
    }

    /// `path` appended to the integration's address (which may include a base path).
    pub fn url(&self, path: &str) -> String {
        format!("{}{}", self.integ.url.trim_end_matches('/'), path)
    }

    /// For links people click: the external address if one is set.
    pub fn external_url(&self, path: &str) -> String {
        let base = if self.integ.external_url.is_empty() {
            &self.integ.url
        } else {
            &self.integ.external_url
        };
        format!("{}{}", base.trim_end_matches('/'), path)
    }

    pub fn secret(&self, kind: &str) -> R<&str> {
        self.integ
            .secrets
            .get(kind)
            .map(String::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| Error::MissingSecret(kind.into()))
    }

    pub fn has_secret(&self, kind: &str) -> bool {
        self.integ.secrets.get(kind).is_some_and(|s| !s.is_empty())
    }

    pub fn get(&self, path: &str) -> RequestBuilder {
        self.client.get(self.url(path))
    }

    pub fn post(&self, path: &str) -> RequestBuilder {
        self.client.post(self.url(path))
    }

    pub fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.client.request(method, self.url(path))
    }

    /// A request authenticated the way Homarr's definition declares for this kind. Kinds
    /// whose adapter authenticates get no authentication here; see [`authed_request`].
    pub fn authed(&self, method: Method, path: &str) -> R<RequestBuilder> {
        let def = def(&self.integ.kind).ok_or(Error::Unsupported)?;
        apply_auth(self, &def.http_auth, self.request(method, path))
    }

    /// Send, check the status, and parse JSON.
    pub async fn json<T: DeserializeOwned>(&self, req: RequestBuilder) -> R<T> {
        let res = send(req).await?;
        let bytes = res.bytes().await?;
        serde_json::from_slice(&bytes).map_err(|e| Error::Parse(e.to_string()))
    }

    /// Send and check the status, ignoring the body.
    pub async fn ok(&self, req: RequestBuilder) -> R<()> {
        send(req).await.map(|_| ())
    }

    pub async fn text(&self, req: RequestBuilder) -> R<String> {
        Ok(send(req).await?.text().await?)
    }
}

pub async fn send(req: RequestBuilder) -> R<Response> {
    let res = req.send().await?;
    if !res.status().is_success() {
        return Err(Error::from_status(res.status()));
    }
    Ok(res)
}

/// How a kind whose declared authentication is [`HttpAuth::Adapter`] authenticates arbitrary
/// requests (Homarr's `getHttpAuthenticationAsync`), for the Custom API widget.
pub enum AdapterAuth {
    /// Fixed, from the secrets, like a declared authentication.
    Static(HttpAuth),
    /// Worked out by the adapter: a login, a session cookie, a token.
    Dynamic(fn(Ctx, RequestBuilder) -> BoxFut<RequestBuilder>),
}

/// Can arbitrary requests to this kind be authenticated (by its definition or its adapter)?
pub fn http_capable(kind: &str) -> bool {
    def(kind).is_some_and(|d| {
        !matches!(d.http_auth, HttpAuth::Adapter) || REGISTRY.http_auth.contains_key(d.kind)
    })
}

/// A request to any path, authenticated as the definition declares or, for kinds whose
/// adapter authenticates, as the adapter does it.
pub async fn authed_request(c: &Ctx, method: Method, path: &str) -> R<RequestBuilder> {
    let d = def(c.kind()).ok_or(Error::Unsupported)?;
    if !matches!(d.http_auth, HttpAuth::Adapter) {
        return c.authed(method, path);
    }
    let req = c.request(method, path);
    match REGISTRY.http_auth.get(d.kind).ok_or(Error::Unsupported)? {
        AdapterAuth::Static(a) => apply_auth(c, a, req),
        AdapterAuth::Dynamic(f) => f(c.clone(), req).await,
    }
}

fn apply_auth(c: &Context, auth: &HttpAuth, req: RequestBuilder) -> R<RequestBuilder> {
    Ok(match auth {
        HttpAuth::None | HttpAuth::Adapter => req,
        HttpAuth::Bearer(k) => req.bearer_auth(c.secret(k)?),
        HttpAuth::Header {
            name,
            prefix,
            secret,
        } => req.header(*name, format!("{prefix}{}", c.secret(secret)?)),
        HttpAuth::Query { name, secret } => req.query(&[(*name, c.secret(secret)?)]),
        HttpAuth::Basic {
            user,
            fixed_user,
            pass,
        } => {
            let u = if fixed_user.is_empty() {
                c.secret(user).unwrap_or("")
            } else {
                fixed_user
            };
            req.basic_auth(u, Some(c.secret(pass)?))
        }
        HttpAuth::Modes(modes) => {
            let best = modes
                .iter()
                .filter(|(needs, _)| needs.iter().all(|k| c.has_secret(k)))
                .max_by_key(|(needs, _)| needs.len());
            match best {
                Some((_, a)) => apply_auth(c, a, req)?,
                None => req,
            }
        }
    })
}

// --- capabilities ------------------------------------------------------------------------

type Map<F> = HashMap<&'static str, F>;

/// Everything integrations can do, keyed by integration kind. Filled in by `adapters`.
#[derive(Default)]
pub struct Registry {
    /// Check the address and credentials. Kinds without one get a plain authenticated GET.
    pub test: Map<fn(Ctx) -> BoxFut<()>>,
    pub version: Map<fn(Ctx) -> BoxFut<ServiceVersion>>,
    pub calendar: Map<fn(Ctx, CalendarQuery) -> BoxFut<Vec<CalendarEvent>>>,
    pub downloads: Map<fn(Ctx, DownloadsQuery) -> BoxFut<DownloadClientJobsAndStatus>>,
    pub download_action: Map<fn(Ctx, DownloadAction) -> BoxFut<()>>,
    pub dns_summary: Map<fn(Ctx) -> BoxFut<DnsHoleSummary>>,
    pub dns_toggle: Map<fn(Ctx, DnsToggle) -> BoxFut<()>>,
    pub media_sessions: Map<fn(Ctx, CurrentSessionsInput) -> BoxFut<Vec<StreamSession>>>,
    pub media_requests: Map<fn(Ctx) -> BoxFut<Vec<MediaRequest>>>,
    pub media_request_stats: Map<fn(Ctx) -> BoxFut<MediaRequestStats>>,
    pub media_request_action: Map<fn(Ctx, MediaRequestAction) -> BoxFut<()>>,
    pub media_search: Map<fn(Ctx, String) -> BoxFut<Vec<SearchResult>>>,
    pub media_releases: Map<fn(Ctx) -> BoxFut<Vec<MediaRelease>>>,
    pub organizer_missing: Map<fn(Ctx, usize) -> BoxFut<MediaList<MissingMediaItem>>>,
    pub organizer_queue: Map<fn(Ctx, usize) -> BoxFut<MediaList<QueuedMediaItem>>>,
    pub indexers: Map<fn(Ctx) -> BoxFut<Vec<Indexer>>>,
    pub indexers_test_all: Map<fn(Ctx) -> BoxFut<()>>,
    pub health_system: Map<fn(Ctx) -> BoxFut<SystemHealthMonitoring>>,
    pub health_cluster: Map<fn(Ctx) -> BoxFut<Value>>,
    pub notifications: Map<fn(Ctx) -> BoxFut<Vec<Notification>>>,
    pub smart_home_state: Map<fn(Ctx, String) -> BoxFut<Value>>,
    pub smart_home_action: Map<fn(Ctx, Value) -> BoxFut<Value>>,
    pub network_controller: Map<fn(Ctx) -> BoxFut<Value>>,
    pub firewall: Map<fn(Ctx) -> BoxFut<Value>>,
    pub transcoding: Map<fn(Ctx, Value) -> BoxFut<Value>>,
    pub ups: Map<fn(Ctx) -> BoxFut<Value>>,
    pub vpn: Map<fn(Ctx) -> BoxFut<Value>>,
    /// Headline numbers for the generic "stats" widget.
    pub stats: Map<fn(Ctx) -> BoxFut<Vec<Stat>>>,
    /// Integration-specific data for widgets made for one service (Immich, Uptime Kuma,
    /// Beszel, …), keyed by (kind, name). The widget and the adapter agree on the shape.
    pub extra: HashMap<(&'static str, &'static str), fn(Ctx, Value) -> BoxFut<Value>>,
    /// How kinds whose adapter authenticates sign arbitrary requests (see [`AdapterAuth`]).
    pub http_auth: Map<AdapterAuth>,
}

pub static REGISTRY: LazyLock<Registry> = LazyLock::new(|| {
    let mut r = Registry::default();
    adapters::register_all(&mut r);
    r
});

/// Test an integration: its own check if it has one, else an authenticated GET of its address.
pub async fn test(ctx: Ctx) -> R<()> {
    if let Some(f) = REGISTRY.test.get(ctx.integ.kind.as_str()) {
        return f(ctx).await;
    }
    let req = ctx.authed(Method::GET, "")?;
    ctx.ok(req).await
}

// --- caching -----------------------------------------------------------------------------

/// Results shared by every widget and viewer for a few seconds, so ten open tabs don't call
/// Sonarr ten times. Keyed by integration id, capability and arguments.
static CACHE: LazyLock<Mutex<HashMap<String, (Instant, Value)>>> = LazyLock::new(Default::default);

pub async fn cached<T, F>(key: String, ttl: Duration, fut: F) -> R<T>
where
    T: Serialize + DeserializeOwned,
    F: Future<Output = R<T>>,
{
    if let Some((at, v)) = CACHE.lock().unwrap().get(&key)
        && at.elapsed() < ttl
        && let Ok(t) = serde_json::from_value(v.clone())
    {
        return Ok(t);
    }
    let t = fut.await?;
    if let Ok(v) = serde_json::to_value(&t) {
        let mut c = CACHE.lock().unwrap();
        if c.len() > 2000 {
            c.retain(|_, (at, _)| at.elapsed() < Duration::from_secs(600));
        }
        c.insert(key, (Instant::now(), v));
    }
    Ok(t)
}

/// Forget cached results for an integration (after it changes, or after an action).
pub fn invalidate(integration_id: &str) {
    let prefix = format!("{integration_id}:");
    CACHE.lock().unwrap().retain(|k, _| !k.starts_with(&prefix));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_def_is_well_formed() {
        assert!(defs::DEFS.len() > 80);
        for d in defs::DEFS {
            assert!(!d.categories.is_empty(), "{} has no category", d.kind);
            assert!(!d.secrets.is_empty(), "{} has no secret options", d.kind);
        }
        assert!(def("sonarr").is_some() && def("qBittorrent").is_some());
    }

    #[test]
    fn registry_builds() {
        let _ = &*REGISTRY;
    }

    fn ctx(kind: &str, secrets: &[(&str, &str)]) -> Ctx {
        Arc::new(Context {
            integ: Integration {
                id: "i".into(),
                name: "n".into(),
                kind: kind.into(),
                url: "http://svc.lan:8989/base".into(),
                external_url: String::new(),
                secrets: secrets
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
            },
            client: reqwest::Client::new(),
        })
    }

    #[tokio::test]
    async fn adapters_authenticate_arbitrary_requests() {
        // Sonarr's adapter signs with X-Api-Key, though its definition says "adapter".
        let c = ctx("sonarr", &[("apiKey", "k")]);
        let req = authed_request(&c, Method::GET, "/api/v3/system/status")
            .await
            .unwrap()
            .build()
            .unwrap();
        assert_eq!(req.headers()["X-Api-Key"], "k");
        assert_eq!(
            req.url().as_str(),
            "http://svc.lan:8989/base/api/v3/system/status"
        );
        // Proxmox combines four secrets into one token (no network needed).
        let c = ctx(
            "proxmox",
            &[
                ("username", "u"),
                ("realm", "pam"),
                ("tokenId", "t"),
                ("apiKey", "s"),
            ],
        );
        let req = authed_request(&c, Method::GET, "/api2/json/version")
            .await
            .unwrap()
            .build()
            .unwrap();
        assert_eq!(req.headers()["Authorization"], "PVEAPIToken=u@pam!t=s");
        // Kinds that can't sign arbitrary requests say so.
        let c = ctx("ical", &[("url", "x")]);
        assert!(matches!(
            authed_request(&c, Method::GET, "/").await,
            Err(Error::Unsupported)
        ));
        // Declared authentication still works as before.
        assert!(http_capable("sonarr") && !http_capable("truenas"));
    }
}
