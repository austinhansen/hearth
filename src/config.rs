use std::env;
use std::path::PathBuf;

#[derive(Clone)]
pub struct Config {
    pub bind: String,
    /// Where Hearth keeps its SQLite database and uploaded backgrounds.
    pub data_dir: PathBuf,
    /// With a password set, changing the board needs a login.
    pub password: Option<String>,
    /// Require the login to see the board at all (needs `password`).
    pub private: bool,
}

fn var(name: &str) -> Option<String> {
    env::var(name)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn flag(name: &str) -> bool {
    var(name).is_some_and(|v| !matches!(v.to_ascii_lowercase().as_str(), "0" | "false" | "no" | "off"))
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let password = var("HEARTH_PASSWORD");
        let private = flag("HEARTH_PRIVATE");
        if private && password.is_none() {
            return Err("HEARTH_PRIVATE needs HEARTH_PASSWORD to be set".into());
        }
        Ok(Config {
            bind: var("HEARTH_BIND").unwrap_or_else(|| "0.0.0.0:7575".into()),
            data_dir: var("HEARTH_DATA_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("data")),
            password,
            private,
        })
    }
}
