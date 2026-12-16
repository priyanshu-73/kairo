//! Settings read from environment variables (see `.env.example`).

/// Runtime configuration.
#[derive(Debug, Clone)]
pub struct Config {
    /// Address to listen on, e.g. `0.0.0.0:8080`.
    pub bind: String,
}

impl Config {
    /// Read from the environment, with development defaults.
    pub fn from_env() -> anyhow::Result<Self> {
        Ok(Self {
            bind: std::env::var("API_BIND").unwrap_or_else(|_| "0.0.0.0:8080".into()),
        })
    }
}
