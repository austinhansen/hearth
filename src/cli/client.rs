//! Talking to a running Hearth: where it is, the API token, and JSON over HTTP.

use std::path::PathBuf;

use reqwest::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub type CliResult<T> = Result<T, String>;

/// What `hearth login` saves.
#[derive(Serialize, Deserialize, Default)]
pub struct Saved {
    pub url: String,
    pub token: String,
}

/// `$HEARTH_CLI_CONFIG`, else `$XDG_CONFIG_HOME/hearth/cli.json`, else `~/.config/hearth/cli.json`.
pub fn config_path() -> CliResult<PathBuf> {
    if let Some(p) = std::env::var_os("HEARTH_CLI_CONFIG") {
        return Ok(PathBuf::from(p));
    }
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .ok_or("can't tell where to keep the login: set HEARTH_CLI_CONFIG")?;
    Ok(base.join("hearth").join("cli.json"))
}

pub fn load_saved() -> Option<Saved> {
    let text = std::fs::read_to_string(config_path().ok()?).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn save(s: &Saved) -> CliResult<PathBuf> {
    let path = config_path()?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("can't create {}: {e}", dir.display()))?;
    }
    let text = serde_json::to_string_pretty(s).unwrap();
    write_private(&path, &text).map_err(|e| format!("can't write {}: {e}", path.display()))?;
    Ok(path)
}

/// Write a file only its owner can read: it holds a token.
fn write_private(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(path)?.write_all(text.as_bytes())
}

pub fn forget() -> CliResult<bool> {
    let path = config_path()?;
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("can't remove {}: {e}", path.display())),
    }
}

pub fn normalize_url(url: &str) -> CliResult<String> {
    let url = url.trim().trim_end_matches('/');
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err(format!(
            "“{url}” isn't an address: use one like http://localhost:7575"
        ));
    }
    Ok(url.to_string())
}

pub fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(concat!("hearth-cli/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(60))
        // Home servers often have self-signed certificates.
        .danger_accept_invalid_certs(true)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("HTTP client")
}

pub struct Client {
    pub url: String,
    token: String,
    http: reqwest::Client,
}

impl Client {
    /// From `--server`/`--token` (or `HEARTH_URL`/`HEARTH_TOKEN`), else what `hearth login` saved.
    pub fn connect(url: Option<String>, token: Option<String>) -> CliResult<Self> {
        let saved = load_saved();
        let url = url.or_else(|| saved.as_ref().map(|s| s.url.clone()));
        let token = token.or_else(|| saved.as_ref().map(|s| s.token.clone()));
        let (Some(url), Some(token)) = (url, token) else {
            return Err("not logged in. Run `hearth login <address> --token <API token>` first (see `hearth login --help`), \
                        or set HEARTH_URL and HEARTH_TOKEN."
                .into());
        };
        Ok(Client {
            url: normalize_url(&url)?,
            token,
            http: http(),
        })
    }

    pub fn with(url: &str, token: &str) -> CliResult<Self> {
        Ok(Client {
            url: normalize_url(url)?,
            token: token.to_string(),
            http: http(),
        })
    }

    pub async fn call(&self, method: Method, path: &str, body: Option<&Value>) -> CliResult<Value> {
        let mut req = self
            .http
            .request(method.clone(), format!("{}{path}", self.url))
            .bearer_auth(&self.token);
        if let Some(b) = body {
            req = req.json(b);
        }
        let res = req
            .send()
            .await
            .map_err(|e| format!("can't reach Hearth at {}: {e}", self.url))?;
        let status = res.status();
        let text = res.text().await.unwrap_or_default();
        let json: Value = if text.is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&text).unwrap_or(Value::String(text))
        };
        if status.is_success() {
            return Ok(json);
        }
        let msg = json["error"]
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| match status {
                StatusCode::NOT_FOUND => format!("{method} {path} isn't something Hearth has"),
                _ => json
                    .as_str()
                    .unwrap_or("no details")
                    .chars()
                    .take(300)
                    .collect(),
            });
        Err(format!("{msg} (HTTP {})", status.as_u16()))
    }

    pub async fn get(&self, path: &str) -> CliResult<Value> {
        self.call(Method::GET, path, None).await
    }
    pub async fn post(&self, path: &str, body: &Value) -> CliResult<Value> {
        self.call(Method::POST, path, Some(body)).await
    }
    pub async fn patch(&self, path: &str, body: &Value) -> CliResult<Value> {
        self.call(Method::PATCH, path, Some(body)).await
    }
    pub async fn delete(&self, path: &str) -> CliResult<Value> {
        self.call(Method::DELETE, path, None).await
    }
}

/// Percent-encode one path segment or query value.
pub fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}
