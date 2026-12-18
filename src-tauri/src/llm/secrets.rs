use std::sync::Arc;

use keyring::{Entry, Error as KeyringError};

use super::LlmError;

pub const KEYRING_SERVICE: &str = "com.lexdesk.verdictdesk";
const KEY_ACCOUNT_PREFIX: &str = "llm-api-key:";

#[derive(Clone)]
pub struct SecretStore {
    service: Arc<str>,
}

impl Default for SecretStore {
    fn default() -> Self {
        Self::new()
    }
}

impl SecretStore {
    pub fn new() -> Self {
        Self {
            service: Arc::from(KEYRING_SERVICE),
        }
    }

    pub fn with_service(service: impl Into<String>) -> Self {
        Self {
            service: Arc::from(service.into()),
        }
    }

    fn entry(&self, provider_id: &str) -> Result<Entry, LlmError> {
        let provider_id = validate_provider_id(provider_id)?;
        Entry::new(&self.service, &format!("{KEY_ACCOUNT_PREFIX}{provider_id}")).map_err(|error| {
            LlmError::CredentialStore(format!("failed to open keyring entry: {error}"))
        })
    }

    pub fn save_api_key(&self, provider_id: &str, api_key: &str) -> Result<(), LlmError> {
        let trimmed = api_key.trim();
        if trimmed.is_empty() {
            return Err(LlmError::CredentialStore(
                "API key cannot be empty".to_string(),
            ));
        }
        let entry = self.entry(provider_id)?;
        entry.set_password(trimmed).map_err(|error| {
            LlmError::CredentialStore(format!(
                "failed to save API key in the OS credential store: {error}"
            ))
        })
    }

    pub fn get_api_key(&self, provider_id: &str) -> Result<Option<String>, LlmError> {
        let entry = self.entry(provider_id)?;
        match entry.get_password() {
            Ok(secret) => {
                let trimmed = secret.trim().to_string();
                if trimmed.is_empty() {
                    Ok(None)
                } else {
                    Ok(Some(trimmed))
                }
            }
            Err(KeyringError::NoEntry) => Ok(None),
            Err(error) => Err(LlmError::CredentialStore(format!(
                "failed to read API key from the OS credential store: {error}"
            ))),
        }
    }

    pub fn delete_api_key(&self, provider_id: &str) -> Result<(), LlmError> {
        let entry = self.entry(provider_id)?;
        match entry.delete_credential() {
            Ok(()) | Err(KeyringError::NoEntry) => Ok(()),
            Err(error) => Err(LlmError::CredentialStore(format!(
                "failed to delete API key from the OS credential store: {error}"
            ))),
        }
    }

    pub fn has_api_key(&self, provider_id: &str) -> bool {
        matches!(self.get_api_key(provider_id), Ok(Some(_)))
    }
}

fn validate_provider_id(provider_id: &str) -> Result<&str, LlmError> {
    let trimmed = provider_id.trim();
    if trimmed.is_empty()
        || !trimmed.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.')
        })
    {
        return Err(LlmError::CredentialStore(format!(
            "invalid provider id '{provider_id}' for credential storage"
        )));
    }
    Ok(trimmed)
}
