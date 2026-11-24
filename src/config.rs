use std::env;
use std::path::PathBuf;

#[derive(Clone)]
pub struct Config {
    pub bind: String,
    /// Where Hearth keeps its SQLite database, secret key and uploaded images.
    pub data_dir: PathBuf,
    /// 64 hex characters to encrypt integration secrets with; generated if unset.
    pub secret_key: Option<String>,
}

fn var(name: &str) -> Option<String> {
    env::var(name)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        if var("HEARTH_PASSWORD").is_some() {
            eprintln!(
                "hearth: HEARTH_PASSWORD is no longer used; create users under Manage instead"
            );
        }
        Ok(Config {
            bind: var("HEARTH_BIND").unwrap_or_else(|| "0.0.0.0:7575".into()),
            data_dir: var("HEARTH_DATA_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("data")),
            secret_key: var("HEARTH_SECRET_KEY"),
        })
    }
}
