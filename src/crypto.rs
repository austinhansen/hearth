//! Encryption for integration secrets at rest (AES-256-GCM).
//!
//! The key comes from `HEARTH_SECRET_KEY` (64 hex characters), or is generated once and
//! kept in `<data dir>/secret.key`. Losing the key means re-entering every integration's
//! secrets; it is not needed to read anything else.

use std::path::Path;

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};

pub struct SecretBox {
    cipher: Aes256Gcm,
}

fn from_hex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect()
}

fn to_hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

impl SecretBox {
    pub fn load(data_dir: &Path, env_key: Option<&str>) -> Result<Self, String> {
        let hex = match env_key {
            Some(k) => k.trim().to_string(),
            None => {
                let path = data_dir.join("secret.key");
                match std::fs::read_to_string(&path) {
                    Ok(k) => k.trim().to_string(),
                    Err(_) => {
                        let k = crate::db::random_hex(32);
                        std::fs::write(&path, &k)
                            .map_err(|e| format!("can't write {}: {e}", path.display()))?;
                        #[cfg(unix)]
                        {
                            use std::os::unix::fs::PermissionsExt;
                            let _ = std::fs::set_permissions(
                                &path,
                                std::fs::Permissions::from_mode(0o600),
                            );
                        }
                        k
                    }
                }
            }
        };
        let key = from_hex(&hex)
            .filter(|k| k.len() == 32)
            .ok_or("the secret key must be 64 hex characters (32 bytes)")?;
        let cipher = Aes256Gcm::new_from_slice(&key).map_err(|_| "invalid secret key")?;
        Ok(SecretBox { cipher })
    }

    /// `hex(nonce) . hex(ciphertext)`
    pub fn seal(&self, plain: &str) -> String {
        let mut nonce = [0u8; 12];
        getrandom::fill(&mut nonce).expect("randomness available");
        let n = Nonce::try_from(&nonce[..]).expect("12-byte nonce");
        let ct = self
            .cipher
            .encrypt(&n, plain.as_bytes())
            .expect("encryption cannot fail");
        format!("{}.{}", to_hex(&nonce), to_hex(&ct))
    }

    pub fn open(&self, sealed: &str) -> Option<String> {
        let (n, ct) = sealed.split_once('.')?;
        let nonce = from_hex(n).filter(|n| n.len() == 12)?;
        let n = Nonce::try_from(&nonce[..]).ok()?;
        let plain = self.cipher.decrypt(&n, from_hex(ct)?.as_slice()).ok()?;
        String::from_utf8(plain).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let dir = std::env::temp_dir();
        let b = SecretBox::load(&dir, Some(&"ab".repeat(32))).unwrap();
        let sealed = b.seal("hunter2");
        assert_ne!(sealed, b.seal("hunter2"), "nonces differ");
        assert_eq!(b.open(&sealed).as_deref(), Some("hunter2"));
        assert_eq!(b.open("00.00"), None);
    }
}
