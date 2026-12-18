use std::fs;
use std::path::{Path, PathBuf};

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use keyring::{Entry, Error as KeyringError};
use rand::rngs::OsRng;
use rand::RngCore;

use crate::error::AppError;

const KEYRING_ACCOUNT: &str = "pii-master-key:v1";
const NONCE_LEN: usize = 12;
const KEY_LEN: usize = 32;

#[derive(Clone)]
pub struct PiiCrypto {
    key: [u8; KEY_LEN],
}

impl PiiCrypto {
    pub fn with_key(key: [u8; KEY_LEN]) -> Self {
        Self { key }
    }

    pub fn generate() -> Self {
        let mut key = [0u8; KEY_LEN];
        OsRng.fill_bytes(&mut key);
        Self { key }
    }

    pub fn from_base64(encoded: &str) -> Result<Self, AppError> {
        let decoded = STANDARD
            .decode(encoded.trim())
            .map_err(|error| AppError::Crypto(format!("invalid master key encoding: {error}")))?;
        if decoded.len() != KEY_LEN {
            return Err(AppError::Crypto(format!(
                "master key must be {KEY_LEN} bytes, got {}",
                decoded.len()
            )));
        }
        let mut key = [0u8; KEY_LEN];
        key.copy_from_slice(&decoded);
        Ok(Self { key })
    }

    pub fn to_base64(&self) -> String {
        STANDARD.encode(self.key)
    }

    pub fn encrypt(&self, plaintext: &str) -> Result<Vec<u8>, AppError> {
        let cipher = Aes256Gcm::new_from_slice(&self.key)
            .map_err(|error| AppError::Crypto(format!("failed to initialize AES-256-GCM: {error}")))?;
        let mut nonce_bytes = [0u8; NONCE_LEN];
        OsRng.fill_bytes(&mut nonce_bytes);
        let nonce = Nonce::from_slice(&nonce_bytes);
        let ciphertext = cipher
            .encrypt(nonce, plaintext.as_bytes())
            .map_err(|error| AppError::Crypto(format!("failed to encrypt PII value: {error}")))?;
        let mut blob = Vec::with_capacity(NONCE_LEN + ciphertext.len());
        blob.extend_from_slice(&nonce_bytes);
        blob.extend_from_slice(&ciphertext);
        Ok(blob)
    }

    pub fn decrypt(&self, blob: &[u8]) -> Result<String, AppError> {
        if blob.len() <= NONCE_LEN {
            return Err(AppError::Crypto(
                "encrypted PII payload is too short".to_string(),
            ));
        }
        let cipher = Aes256Gcm::new_from_slice(&self.key)
            .map_err(|error| AppError::Crypto(format!("failed to initialize AES-256-GCM: {error}")))?;
        let (nonce_bytes, ciphertext) = blob.split_at(NONCE_LEN);
        let nonce = Nonce::from_slice(nonce_bytes);
        let plaintext = cipher
            .decrypt(nonce, ciphertext)
            .map_err(|error| AppError::Crypto(format!("failed to decrypt PII value: {error}")))?;
        String::from_utf8(plaintext)
            .map_err(|error| AppError::Crypto(format!("decrypted PII is not valid UTF-8: {error}")))
    }
}

pub struct MasterKeyStore {
    key_file: PathBuf,
}

impl MasterKeyStore {
    pub fn new(key_file: PathBuf) -> Self {
        Self { key_file }
    }

    pub fn load_or_create(&self) -> Result<PiiCrypto, AppError> {
        match Entry::new(crate::llm::secrets::KEYRING_SERVICE, KEYRING_ACCOUNT) {
            Ok(entry) => match entry.get_password() {
                Ok(encoded) => {
                    if let Ok(crypto) = PiiCrypto::from_base64(&encoded) {
                        return Ok(crypto);
                    }
                    let crypto = PiiCrypto::generate();
                    entry.set_password(&crypto.to_base64()).map_err(|error| {
                        AppError::Crypto(format!(
                            "failed to repair PII master key in OS keyring: {error}"
                        ))
                    })?;
                    return Ok(crypto);
                }
                Err(KeyringError::NoEntry) => {
                    let crypto = PiiCrypto::generate();
                    entry.set_password(&crypto.to_base64()).map_err(|error| {
                        AppError::Crypto(format!(
                            "failed to store PII master key in OS keyring: {error}"
                        ))
                    })?;
                    return Ok(crypto);
                }
                Err(_) => {}
            },
            Err(_) => {}
        }
        self.load_or_create_file_key()
    }

    fn load_or_create_file_key(&self) -> Result<PiiCrypto, AppError> {
        if let Ok(existing) = fs::read_to_string(&self.key_file) {
            if let Ok(crypto) = PiiCrypto::from_base64(&existing) {
                return Ok(crypto);
            }
        }
        if let Some(parent) = self.key_file.parent() {
            fs::create_dir_all(parent).map_err(|error| {
                AppError::Crypto(format!(
                    "failed to create key storage directory '{}': {error}",
                    parent.display()
                ))
            })?;
        }
        let crypto = PiiCrypto::generate();
        write_private_key_file(&self.key_file, &crypto.to_base64())?;
        Ok(crypto)
    }
}

fn write_private_key_file(path: &Path, encoded: &str) -> Result<(), AppError> {
    fs::write(path, encoded).map_err(|error| {
        AppError::Crypto(format!(
            "failed to persist fallback PII key at '{}': {error}",
            path.display()
        ))
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let permissions = fs::Permissions::from_mode(0o600);
        fs::set_permissions(path, permissions).map_err(|error| {
            AppError::Crypto(format!(
                "failed to restrict fallback PII key permissions: {error}"
            ))
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aes_256_gcm_roundtrip_and_tamper_detection() -> Result<(), AppError> {
        let crypto = PiiCrypto::with_key([7u8; 32]);
        let blob = crypto.encrypt("Иванов Иван Иванович")?;
        assert!(blob.len() > 12);
        assert_ne!(&blob[12..], "Иванов Иван Иванович".as_bytes());
        let restored = crypto.decrypt(&blob)?;
        assert_eq!(restored, "Иванов Иван Иванович");

        let other = PiiCrypto::with_key([9u8; 32]);
        assert!(other.decrypt(&blob).is_err());

        let mut tampered = blob.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 0x55;
        assert!(crypto.decrypt(&tampered).is_err());
        Ok(())
    }

    #[test]
    fn random_nonces_produce_distinct_ciphertexts() -> Result<(), AppError> {
        let crypto = PiiCrypto::generate();
        let first = crypto.encrypt("same")?;
        let second = crypto.encrypt("same")?;
        assert_ne!(first, second);
        assert_eq!(crypto.decrypt(&first)?, "same");
        assert_eq!(crypto.decrypt(&second)?, "same");
        Ok(())
    }
}
