use std::collections::HashMap;

use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use uuid::Uuid;

use super::crypto::PiiCrypto;
use super::detect::{normalize_value, MaskedEntry};
use crate::error::AppError;
use crate::models::{PiiVaultEntry, RemovePiiTokenResult, UnmaskResult};

pub fn load_case_vault(
    connection: &Connection,
    case_id: &str,
    crypto: &PiiCrypto,
) -> Result<Vec<PiiVaultEntry>, AppError> {
    let mut statement = connection.prepare(
        "SELECT id, token, encrypted_value, entity_type FROM pii_vault WHERE case_id = ?1 ORDER BY token",
    )?;
    let rows = statement.query_map([case_id], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, Vec<u8>>(2)?,
            row.get::<_, String>(3)?,
        ))
    })?;
    let mut entries = Vec::new();
    for row in rows {
        let (id, token, encrypted, entity_type) = row?;
        let original_value = crypto.decrypt(&encrypted)?;
        entries.push(PiiVaultEntry {
            id,
            case_id: case_id.to_string(),
            token,
            entity_type,
            original_value,
        });
    }
    Ok(entries)
}

pub fn vault_value_map(entries: &[PiiVaultEntry]) -> HashMap<(String, String), String> {
    entries
        .iter()
        .map(|entry| {
            (
                (
                    entry.entity_type.clone(),
                    normalize_value(&entry.original_value),
                ),
                entry.token.clone(),
            )
        })
        .collect()
}

pub fn vault_tokens(entries: &[PiiVaultEntry]) -> Vec<String> {
    entries.iter().map(|entry| entry.token.clone()).collect()
}

pub fn store_vault_entry(
    connection: &Connection,
    case_id: &str,
    crypto: &PiiCrypto,
    token: &str,
    entity_type: &str,
    original_value: &str,
) -> Result<PiiVaultEntry, AppError> {
    let existing: Option<(String, Vec<u8>, String)> = connection
        .query_row(
            "SELECT id, encrypted_value, entity_type FROM pii_vault WHERE case_id = ?1 AND token = ?2",
            params![case_id, token],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    if let Some((id, encrypted, stored_type)) = existing {
        let stored_value = crypto.decrypt(&encrypted)?;
        if normalize_value(&stored_value) == normalize_value(original_value) {
            return Ok(PiiVaultEntry {
                id,
                case_id: case_id.to_string(),
                token: token.to_string(),
                entity_type: stored_type,
                original_value: stored_value,
            });
        }
        return Err(AppError::Pii(format!(
            "PII token {token} is already assigned to a different value in case {case_id}"
        )));
    }

    let id = Uuid::new_v4().to_string();
    let encrypted = crypto.encrypt(original_value)?;
    connection.execute(
        "INSERT INTO pii_vault (id, case_id, token, encrypted_value, entity_type) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![id, case_id, token, encrypted, entity_type],
    )?;
    Ok(PiiVaultEntry {
        id,
        case_id: case_id.to_string(),
        token: token.to_string(),
        entity_type: entity_type.to_string(),
        original_value: original_value.to_string(),
    })
}

pub fn store_masked_entries(
    connection: &Connection,
    case_id: &str,
    crypto: &PiiCrypto,
    entries: &[MaskedEntry],
) -> Result<Vec<PiiVaultEntry>, AppError> {
    let mut stored = Vec::with_capacity(entries.len());
    for entry in entries {
        let stored_entry = store_vault_entry(
            connection,
            case_id,
            crypto,
            &entry.token,
            &entry.entity_type,
            &entry.original_value,
        )?;
        stored.push(stored_entry);
    }
    Ok(stored)
}

pub fn unmask_text(
    connection: &Connection,
    case_id: &str,
    crypto: &PiiCrypto,
    text: &str,
) -> Result<UnmaskResult, AppError> {
    let entries = load_case_vault(connection, case_id, crypto)?;
    let map: HashMap<String, String> = entries
        .into_iter()
        .map(|entry| (entry.token, entry.original_value))
        .collect();
    let mut restored = String::with_capacity(text.len());
    let mut unresolved = Vec::new();
    let mut replaced_count = 0usize;
    let mut cursor = 0usize;
    let bytes = text.as_bytes();
    while cursor < text.len() {
        let Some(open_relative) = text[cursor..].find('[') else {
            restored.push_str(&text[cursor..]);
            break;
        };
        let open = cursor + open_relative;
        restored.push_str(&text[cursor..open]);
        let Some(close_relative) = text[open..].find(']') else {
            restored.push_str(&text[open..]);
            break;
        };
        let close = open + close_relative;
        let candidate = &text[open..=close];
        if let Some(original) = map.get(candidate) {
            restored.push_str(original);
            replaced_count += 1;
            cursor = close + 1;
        } else if is_token_like(candidate) {
            if !unresolved.iter().any(|item| item == candidate) {
                unresolved.push(candidate.to_string());
            }
            restored.push_str(candidate);
            cursor = close + 1;
        } else {
            restored.push('[');
            cursor = open + 1;
        }
        if cursor > bytes.len() {
            break;
        }
    }
    Ok(UnmaskResult {
        restored_text: restored,
        replaced_count,
        unresolved_tokens: unresolved,
    })
}

fn is_token_like(candidate: &str) -> bool {
    let inner = match candidate.strip_prefix('[').and_then(|value| value.strip_suffix(']')) {
        Some(inner) => inner,
        None => return false,
    };
    let Some((prefix, number)) = inner.rsplit_once('_') else {
        return false;
    };
    !prefix.is_empty()
        && prefix
            .chars()
            .all(|character| character.is_ascii_uppercase() || character == '_')
        && !number.is_empty()
        && number.chars().all(|character| character.is_ascii_digit())
}

pub fn remove_vault_token(
    connection: &Connection,
    case_id: &str,
    crypto: &PiiCrypto,
    token: &str,
) -> Result<RemovePiiTokenResult, AppError> {
    let existing: Option<Vec<u8>> = connection
        .query_row(
            "SELECT encrypted_value FROM pii_vault WHERE case_id = ?1 AND token = ?2",
            params![case_id, token],
            |row| row.get(0),
        )
        .optional()?;
    let Some(encrypted) = existing else {
        return Ok(RemovePiiTokenResult {
            token: token.to_string(),
            original_value: String::new(),
            removed: false,
        });
    };
    let original_value = crypto.decrypt(&encrypted)?;
    connection.execute(
        "DELETE FROM pii_vault WHERE case_id = ?1 AND token = ?2",
        params![case_id, token],
    )?;
    Ok(RemovePiiTokenResult {
        token: token.to_string(),
        original_value,
        removed: true,
    })
}

pub fn ensure_case_exists(
    connection: &Connection,
    case_id: &str,
    fallback_title: &str,
) -> Result<(), AppError> {
    let exists: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM cases WHERE id = ?1)",
        [case_id],
        |row| row.get(0),
    )?;
    if exists {
        return Ok(());
    }
    let now = Utc::now().to_rfc3339();
    connection.execute(
        "INSERT INTO cases (id, title, category, status, created_at, updated_at, is_standalone) VALUES (?1, ?2, 'standalone', 'in_progress', ?3, ?3, 1)",
        params![case_id, fallback_title, now],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    fn temp_db() -> Result<(crate::db::DbState, std::path::PathBuf), AppError> {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "verdict-desk-pii-{}-{nonce}",
            std::process::id()
        ));
        let state = db::initialize(&dir)?;
        Ok((state, dir))
    }

    #[test]
    fn vault_roundtrip_masks_and_unmasks_with_aes_gcm() -> Result<(), AppError> {
        let (state, dir) = temp_db()?;
        let connection = state.connection()?;
        ensure_case_exists(&connection, "case-1", "Test case")?;
        let crypto = PiiCrypto::with_key([3u8; 32]);

        let entry = store_vault_entry(
            &connection,
            "case-1",
            &crypto,
            "[PERSON_1]",
            "PERSON",
            "Иванов Иван Иванович",
        )?;
        assert_eq!(entry.token, "[PERSON_1]");

        let stored_blob: Vec<u8> = connection.query_row(
            "SELECT encrypted_value FROM pii_vault WHERE case_id = 'case-1' AND token = '[PERSON_1]'",
            [],
            |row| row.get(0),
        )?;
        assert_ne!(stored_blob, "Иванов Иван Иванович".as_bytes());
        assert!(!String::from_utf8_lossy(&stored_blob).contains("Иванов"));

        let unmasked = unmask_text(
            &connection,
            "case-1",
            &crypto,
            "Заявитель [PERSON_1] просит проверить [MISSING_9].",
        )?;
        assert_eq!(
            unmasked.restored_text,
            "Заявитель Иванов Иван Иванович просит проверить [MISSING_9]."
        );
        assert_eq!(unmasked.replaced_count, 1);
        assert_eq!(unmasked.unresolved_tokens, vec!["[MISSING_9]"]);

        let removed = remove_vault_token(&connection, "case-1", &crypto, "[PERSON_1]")?;
        assert!(removed.removed);
        assert_eq!(removed.original_value, "Иванов Иван Иванович");
        let remaining = load_case_vault(&connection, "case-1", &crypto)?;
        assert!(remaining.is_empty());

        drop(connection);
        drop(state);
        let _ = std::fs::remove_dir_all(dir);
        Ok(())
    }

    #[test]
    fn mask_unmask_roundtrip_on_full_document() -> Result<(), AppError> {
        let (state, dir) = temp_db()?;
        let connection = state.connection()?;
        ensure_case_exists(&connection, "case-2", "Roundtrip")?;
        let crypto = PiiCrypto::with_key([11u8; 32]);
        let source = "Иванов И.И., ИНН 7707083893, тел. +7 (999) 123-45-67, почта ivanov@example.ru, кадастр 25:28:010015:123.";
        let masked = super::super::detect::mask_text(source);
        store_masked_entries(&connection, "case-2", &crypto, &masked.entries)?;
        let restored = unmask_text(&connection, "case-2", &crypto, &masked.masked_text)?;
        assert_eq!(restored.restored_text, source);
        assert!(restored.unresolved_tokens.is_empty());

        drop(connection);
        drop(state);
        let _ = std::fs::remove_dir_all(dir);
        Ok(())
    }
}
