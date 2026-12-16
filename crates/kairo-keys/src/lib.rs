//! # kairo-keys
//!
//! Stores your API keys in the **operating system's keyring**:
//! - Linux: the Secret Service (GNOME Keyring, KWallet)
//! - Windows: Credential Manager
//! - macOS: Keychain (for contributors developing on a Mac)
//!
//! Keys are never written to Kairo's settings file, logs or crash reports.
//! [`ApiKey`] hides its value when printed, so `println!("{key:?}")` shows
//! `ApiKey(***)`.

/// The name Kairo's entries appear under in the keyring.
pub const SERVICE: &str = "dev.kairo.desktop";

/// Errors from the keyring.
#[derive(Debug, thiserror::Error)]
pub enum KeyError {
    /// The OS keyring isn't available (e.g. no Secret Service running on a minimal Linux).
    #[error("the system keyring is not available: {0}")]
    Unavailable(String),
    /// Any other keyring failure.
    #[error("keyring error: {0}")]
    Other(String),
}

impl From<keyring::Error> for KeyError {
    fn from(e: keyring::Error) -> Self {
        match e {
            keyring::Error::PlatformFailure(_) | keyring::Error::NoStorageAccess(_) => {
                KeyError::Unavailable(e.to_string())
            }
            other => KeyError::Other(other.to_string()),
        }
    }
}

/// A secret API key. Prints as `ApiKey(***)` so it can't leak through logs.
#[derive(Clone, PartialEq, Eq)]
pub struct ApiKey(String);

impl ApiKey {
    /// Wrap a key. Surrounding whitespace is trimmed (pasted keys often have a newline).
    pub fn new(s: impl Into<String>) -> Self {
        Self(s.into().trim().to_string())
    }

    /// Use the key, for example to set an HTTP header. Keep the borrow short.
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// Show only the last 4 characters ("…a1b2"), for Settings screens.
    pub fn hint(&self) -> String {
        let tail: String = self
            .0
            .chars()
            .rev()
            .take(4)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        format!("…{tail}")
    }
}

impl std::fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ApiKey(***)")
    }
}

/// Reads and writes keys for provider profiles. One entry per profile id.
#[derive(Debug, Clone)]
pub struct KeyStore {
    service: String,
}

impl Default for KeyStore {
    fn default() -> Self {
        Self {
            service: SERVICE.to_string(),
        }
    }
}

impl KeyStore {
    /// A store under a custom service name (useful for tests and dev builds).
    pub fn with_service(service: impl Into<String>) -> Self {
        Self {
            service: service.into(),
        }
    }

    fn entry(&self, profile_id: &str) -> Result<keyring::Entry, KeyError> {
        Ok(keyring::Entry::new(&self.service, profile_id)?)
    }

    /// Save (or replace) the key for a profile.
    pub fn set(&self, profile_id: &str, key: &ApiKey) -> Result<(), KeyError> {
        self.entry(profile_id)?.set_password(key.expose())?;
        Ok(())
    }

    /// Read the key for a profile. `Ok(None)` if none was saved.
    pub fn get(&self, profile_id: &str) -> Result<Option<ApiKey>, KeyError> {
        match self.entry(profile_id)?.get_password() {
            Ok(s) => Ok(Some(ApiKey(s))),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// Delete the key for a profile. Deleting a missing key is fine.
    pub fn delete(&self, profile_id: &str) -> Result<(), KeyError> {
        match self.entry(profile_id)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_never_shows_the_key() {
        let k = ApiKey::new("sk-secret-123456\n");
        assert_eq!(format!("{k:?}"), "ApiKey(***)");
        assert_eq!(k.expose(), "sk-secret-123456");
        assert_eq!(k.hint(), "…3456");
    }
}
