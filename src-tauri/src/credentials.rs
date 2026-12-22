//! Operating-system credential storage for secrets.
//!
//! The Hugging Face token belongs in the Windows Credential Manager, not in
//! the SQLite settings database. A legacy SQLite value is migrated only after
//! the OS credential store has accepted it.

use keyring::Entry;

const SERVICE: &str = "Basalt Station";
const USER: &str = "huggingface-token";
const LEGACY_KEY: &str = "hf_token";

fn entry() -> Result<Entry, String> {
    Entry::new(SERVICE, USER).map_err(|error| error.to_string())
}

fn legacy_token() -> Option<String> {
    let conn = crate::db::open().ok()?;
    crate::db::meta_get(&conn, LEGACY_KEY).filter(|token| !token.trim().is_empty())
}

fn remove_legacy_token() -> Result<(), String> {
    let conn = crate::db::open().map_err(|error| error.to_string())?;
    conn.execute("DELETE FROM meta WHERE key = ?1", [LEGACY_KEY])
        .map_err(|error| error.to_string())?;
    Ok(())
}

/// Return the saved token, migrating a legacy database value when possible.
/// If the OS store is temporarily unavailable, the legacy value remains a
/// fallback so existing authenticated downloads do not silently stop working.
pub fn get() -> Option<String> {
    if let Ok(entry) = entry() {
        if let Ok(token) = entry.get_password() {
            if !token.trim().is_empty() {
                if legacy_token().is_some() {
                    if let Err(error) = remove_legacy_token() {
                        eprintln!("could not remove legacy Hugging Face token: {error}");
                    }
                }
                return Some(token);
            }
        }
    }

    let legacy = legacy_token()?;
    let token = legacy.trim().to_string();
    if let Ok(entry) = entry() {
        if entry.set_password(&token).is_ok() {
            if let Err(error) = remove_legacy_token() {
                eprintln!("could not remove legacy Hugging Face token: {error}");
            } else {
                return Some(token);
            }
        }
    }
    // Keep the old value if migration failed; do not lose authentication.
    Some(token)
}

/// Save or clear a token in the OS credential store. The legacy database value
/// is removed only after the corresponding OS operation succeeds.
pub fn set(value: &str) -> Result<(), String> {
    let token = value.trim();
    let entry = entry()?;
    if token.is_empty() {
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => {}
            Err(error) => return Err(error.to_string()),
        }
        return remove_legacy_token();
    }

    entry
        .set_password(token)
        .map_err(|error| error.to_string())?;
    remove_legacy_token()
}
