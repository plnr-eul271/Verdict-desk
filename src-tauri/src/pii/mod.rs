pub mod crypto;
pub mod detect;
pub mod vault;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

use rusqlite::Connection;

use crate::error::AppError;
use crate::models::{
    PiiMatch, PiiScanResult, PiiVaultEntry, RemovePiiTokenResult, UnmaskResult,
};
use crypto::{MasterKeyStore, PiiCrypto};
use detect::{mask_text_with_existing, normalize_value, token_prefix, MaskedEntry};
use vault::{
    ensure_case_exists, load_case_vault, remove_vault_token, store_masked_entries,
    store_vault_entry, unmask_text, vault_tokens, vault_value_map,
};

pub const DEFAULT_MANUAL_ENTITY_TYPE: &str = "PERSON";

enum KeySource {
    Store(MasterKeyStore),
    Fixed(PiiCrypto),
}

pub struct PiiShield {
    source: KeySource,
    cached: Mutex<Option<PiiCrypto>>,
}

#[derive(Debug, Clone)]
pub struct OutboundMasked {
    pub text: String,
    pub redacted_count: usize,
    pub shield_enforced: bool,
    pub entries: Vec<PiiVaultEntry>,
}

impl PiiShield {
    pub fn new(key_file: PathBuf) -> Self {
        Self {
            source: KeySource::Store(MasterKeyStore::new(key_file)),
            cached: Mutex::new(None),
        }
    }

    pub fn from_crypto(crypto: PiiCrypto) -> Self {
        Self {
            source: KeySource::Fixed(crypto),
            cached: Mutex::new(None),
        }
    }

    pub fn crypto(&self) -> Result<PiiCrypto, AppError> {
        if let KeySource::Fixed(crypto) = &self.source {
            return Ok(crypto.clone());
        }
        if let Ok(guard) = self.cached.lock() {
            if let Some(crypto) = guard.as_ref() {
                return Ok(crypto.clone());
            }
        }
        let crypto = match &self.source {
            KeySource::Store(store) => store.load_or_create()?,
            KeySource::Fixed(crypto) => crypto.clone(),
        };
        if let Ok(mut guard) = self.cached.lock() {
            *guard = Some(crypto.clone());
        }
        Ok(crypto)
    }

    pub fn scan_text(
        &self,
        connection: Option<&Connection>,
        case_id: Option<&str>,
        text: &str,
        persist: bool,
        shield_enforced: bool,
        shield_locked: bool,
    ) -> Result<PiiScanResult, AppError> {
        let crypto = self.crypto()?;
        let mut existing_entries: Vec<PiiVaultEntry> = Vec::new();
        if let (Some(connection), Some(case_id)) = (connection, case_id) {
            if persist || case_has_vault(connection, case_id)? {
                if persist {
                    ensure_case_exists(connection, case_id, "PII Shield")?;
                }
                existing_entries = load_case_vault(connection, case_id, &crypto)?;
            }
        }
        let existing_map: HashMap<(String, String), String> =
            vault_value_map(&existing_entries);
        let existing_tokens = vault_tokens(&existing_entries);
        let masked = mask_text_with_existing(text, &existing_map, &existing_tokens);

        let entries = if persist {
            match (connection, case_id) {
                (Some(connection), Some(case_id)) => {
                    let mut stored = store_masked_entries(
                        connection,
                        case_id,
                        &crypto,
                        &masked.entries,
                    )?;
                    if stored.is_empty() {
                        stored = existing_entries;
                    }
                    stored
                }
                _ => ephemeral_entries(&masked.entries),
            }
        } else {
            ephemeral_entries(&masked.entries)
        };

        let redacted_count = masked.matches.len();
        Ok(PiiScanResult {
            case_id: case_id.map(str::to_string),
            masked_text: masked.masked_text,
            matches: masked.matches,
            entries,
            redacted_count,
            shield_enforced,
            shield_locked,
        })
    }

    pub fn scan_in_memory(&self, text: &str) -> Result<detect::MaskedText, AppError> {
        let _ = self.crypto()?;
        Ok(detect::mask_text(text))
    }

    pub fn add_manual(
        &self,
        connection: &Connection,
        case_id: &str,
        text: &str,
        value: &str,
        entity_type: Option<&str>,
    ) -> Result<PiiScanResult, AppError> {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            return Err(AppError::Pii(
                "manual PII value cannot be empty".to_string(),
            ));
        }
        let crypto = self.crypto()?;
        ensure_case_exists(connection, case_id, "PII Shield")?;
        let existing_entries = load_case_vault(connection, case_id, &crypto)?;
        let existing_map = vault_value_map(&existing_entries);
        let existing_tokens = vault_tokens(&existing_entries);

        let entity_type = entity_type
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or(DEFAULT_MANUAL_ENTITY_TYPE);
        let prefix = token_prefix(entity_type).to_string();
        let lookup = (prefix.clone(), normalize_value(trimmed));
        let token = if let Some(existing) = existing_map.get(&lookup) {
            existing.clone()
        } else {
            let mut candidate = detect::next_token(&prefix, &existing_tokens);
            let mut reserved = existing_tokens.clone();
            while reserved.iter().any(|item| item == &candidate) {
                reserved.push(candidate.clone());
                candidate = detect::next_token(&prefix, &reserved);
            }
            store_vault_entry(connection, case_id, &crypto, &candidate, &prefix, trimmed)?;
            candidate
        };

        let mut matches = Vec::new();
        let mut masked_text = String::with_capacity(text.len());
        let mut cursor = 0usize;
        for (start, found) in text.match_indices(trimmed) {
            masked_text.push_str(&text[cursor..start]);
            masked_text.push_str(&token);
            cursor = start + found.len();
            matches.push(PiiMatch {
                token: token.clone(),
                masked_preview: "•••".to_string(),
                entity_type: prefix.clone(),
                start_offset: start,
                end_offset: cursor,
            });
        }
        masked_text.push_str(&text[cursor..]);

        let entries = load_case_vault(connection, case_id, &crypto)?;
        let redacted_count = matches.len();
        Ok(PiiScanResult {
            case_id: Some(case_id.to_string()),
            masked_text,
            matches,
            entries,
            redacted_count,
            shield_enforced: true,
            shield_locked: false,
        })
    }

    pub fn unmask(
        &self,
        connection: &Connection,
        case_id: &str,
        text: &str,
    ) -> Result<UnmaskResult, AppError> {
        let crypto = self.crypto()?;
        unmask_text(connection, case_id, &crypto, text)
    }

    pub fn remove_token(
        &self,
        connection: &Connection,
        case_id: &str,
        token: &str,
    ) -> Result<RemovePiiTokenResult, AppError> {
        let crypto = self.crypto()?;
        remove_vault_token(connection, case_id, &crypto, token)
    }

    pub fn list_vault(
        &self,
        connection: &Connection,
        case_id: &str,
    ) -> Result<Vec<PiiVaultEntry>, AppError> {
        let crypto = self.crypto()?;
        load_case_vault(connection, case_id, &crypto)
    }

    pub fn enforce_outbound(
        &self,
        connection: &Connection,
        case_id: &str,
        text: &str,
        shield_enabled: bool,
        shield_locked: bool,
    ) -> Result<OutboundMasked, AppError> {
        if !shield_enabled && !shield_locked {
            return Ok(OutboundMasked {
                text: text.to_string(),
                redacted_count: 0,
                shield_enforced: false,
                entries: Vec::new(),
            });
        }
        let result = self.scan_text(
            Some(connection),
            Some(case_id),
            text,
            true,
            true,
            shield_locked,
        )?;
        Ok(OutboundMasked {
            text: result.masked_text,
            redacted_count: result.redacted_count,
            shield_enforced: true,
            entries: result.entries,
        })
    }
}

fn case_has_vault(connection: &Connection, case_id: &str) -> Result<bool, AppError> {
    let exists: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM pii_vault WHERE case_id = ?1)",
        [case_id],
        |row| row.get(0),
    )?;
    Ok(exists)
}

fn ephemeral_entries(entries: &[MaskedEntry]) -> Vec<PiiVaultEntry> {
    entries
        .iter()
        .map(|entry| PiiVaultEntry {
            id: entry.token.clone(),
            case_id: String::new(),
            token: entry.token.clone(),
            entity_type: entry.entity_type.clone(),
            original_value: entry.original_value.clone(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    fn temp_db() -> Result<(db::DbState, PathBuf), AppError> {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "verdict-desk-pii-shield-{}-{nonce}",
            std::process::id()
        ));
        let state = db::initialize(&dir)?;
        Ok((state, dir))
    }

    #[test]
    fn full_roundtrip_with_existing_vault_tokens() -> Result<(), AppError> {
        let (state, dir) = temp_db()?;
        let connection = state.connection()?;
        let shield = PiiShield::from_crypto(PiiCrypto::with_key([5u8; 32]));
        let source = "Гр. Иванов И.И., ИНН 7707083893, тел. +7 (999) 123-45-67, cadastral 25:28:010015:123.";
        let first = shield.scan_text(Some(&connection), Some("case-rt"), source, true, true, true)?;
        assert!(first.masked_text.contains("[PERSON_1]"));
        assert!(first.masked_text.contains("[INN_1]"));

        let second_source = "Петрова А.С., ИНН 500100732259.";
        let second = shield.scan_text(Some(&connection), Some("case-rt"), second_source, true, true, true)?;
        assert!(second.masked_text.contains("[PERSON_2]"), "{}", second.masked_text);
        assert!(second.masked_text.contains("[INN_2]"), "{}", second.masked_text);

        let restored = shield.unmask(&connection, "case-rt", &second.masked_text)?;
        assert_eq!(restored.restored_text, second_source);

        let first_restored = shield.unmask(&connection, "case-rt", &first.masked_text)?;
        assert_eq!(first_restored.restored_text, source);

        drop(connection);
        drop(state);
        let _ = std::fs::remove_dir_all(dir);
        Ok(())
    }

    #[test]
    fn manual_add_and_remove_token() -> Result<(), AppError> {
        let (state, dir) = temp_db()?;
        let connection = state.connection()?;
        let shield = PiiShield::from_crypto(PiiCrypto::with_key([8u8; 32]));
        let text = "Редкая фамилия Кюхельбеккер указана в акте.";
        let result = shield.add_manual(
            &connection,
            "case-manual",
            text,
            "Кюхельбеккер",
            Some("PERSON"),
        )?;
        assert!(result.masked_text.contains("[PERSON_1]"));
        let restored = shield.unmask(&connection, "case-manual", &result.masked_text)?;
        assert_eq!(restored.restored_text, text);
        let removed = shield.remove_token(&connection, "case-manual", "[PERSON_1]")?;
        assert!(removed.removed);
        assert_eq!(removed.original_value, "Кюхельбеккер");
        drop(connection);
        drop(state);
        let _ = std::fs::remove_dir_all(dir);
        Ok(())
    }

    #[test]
    fn outbound_hook_masks_when_locked() -> Result<(), AppError> {
        let (state, dir) = temp_db()?;
        let connection = state.connection()?;
        let shield = PiiShield::from_crypto(PiiCrypto::with_key([13u8; 32]));
        let masked = shield.enforce_outbound(
            &connection,
            "case-out",
            "Иванов И.И. просит проверить ООО «Ромашка».",
            true,
            true,
        )?;
        assert!(masked.shield_enforced);
        assert!(!masked.text.contains("Иванов"));
        assert!(!masked.text.contains("Ромашка"));
        drop(connection);
        drop(state);
        let _ = std::fs::remove_dir_all(dir);
        Ok(())
    }
}
