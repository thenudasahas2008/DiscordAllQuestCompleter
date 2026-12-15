use crate::discord::models::UserProfile;
use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::Read;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::ptr;
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};

const DISCORD_CHANNELS: &[(&str, &str)] = &[
    ("discord", "Discord Stable"),
    ("discordptb", "Discord PTB"),
    ("discordcanary", "Discord Canary"),
];

const DEVTOOLS_FLAG_KEY: &str = "DANGEROUS_ENABLE_DEVTOOLS_ONLY_ENABLE_IF_YOU_KNOW_WHAT_YOURE_DOING";
const ENCRYPTED_TOKEN_MARKER: &[u8] = b"dQw4w9WgXcQ:";
const LEVELDB_TABLE_MAGIC: u64 = 0xdb47_7524_8b80_fb57;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedAccountRecord {
    pub encrypted_token_b64: String,
    pub user: UserProfile,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedSession {
    pub version: u32,
    pub encrypted_token_b64: String,
    pub user: UserProfile,
    pub source: String,
    pub updated_at: String,
    #[serde(default)]
    pub accounts: Vec<SavedAccountRecord>,
}

#[derive(Debug, Clone)]
pub struct LoadedAccount {
    pub token: String,
    pub user: UserProfile,
    pub source: String,
}

#[derive(Debug, Clone)]
pub struct LoadedSession {
    pub token: String,
    pub user: UserProfile,
    pub source: String,
    pub accounts: Vec<LoadedAccount>,
}

#[derive(Debug, Clone)]
pub struct DiscoveredToken {
    pub token: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppPreferences {
    #[serde(default)]
    pub theme_idx: usize,
    #[serde(default = "default_true")]
    pub auto_enroll: bool,
    #[serde(default)]
    pub concurrent_mode: bool,
    #[serde(default = "default_true")]
    pub auto_claim: bool,
    #[serde(default)]
    pub auto_start: bool,
}

fn default_true() -> bool {
    true
}

impl Default for AppPreferences {
    fn default() -> Self {
        Self {
            theme_idx: 0,
            auto_enroll: true,
            concurrent_mode: false,
            auto_claim: true,
            auto_start: false,
        }
    }
}

pub fn app_data_dir() -> anyhow::Result<PathBuf> {
    let base = dirs::data_local_dir()
        .or_else(dirs::config_dir)
        .ok_or_else(|| anyhow::anyhow!("Unable to locate local AppData directory"))?;
    Ok(base.join("DiscordQuestCompleter"))
}

pub fn session_file_path() -> anyhow::Result<PathBuf> {
    Ok(app_data_dir()?.join("session.json"))
}

pub fn config_file_path() -> anyhow::Result<PathBuf> {
    Ok(app_data_dir()?.join("config.json"))
}

pub fn load_preferences() -> AppPreferences {
    let Ok(path) = config_file_path() else {
        return AppPreferences::default();
    };
    let Ok(raw) = fs::read_to_string(path) else {
        return AppPreferences::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

pub fn save_preferences(prefs: &AppPreferences) {
    let Ok(path) = config_file_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(prefs) {
        let _ = fs::write(path, json);
    }
}

pub fn dpapi_protect(plaintext: &[u8]) -> anyhow::Result<Vec<u8>> {
    if plaintext.is_empty() {
        return Ok(Vec::new());
    }
    let mut in_blob = CRYPT_INTEGER_BLOB {
        cbData: plaintext.len() as u32,
        pbData: plaintext.as_ptr() as *mut u8,
    };
    let mut out_blob = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: ptr::null_mut(),
    };

    // SAFETY: Valid pointers to stack-allocated blobs; CryptProtectData allocates out_blob.pbData via LocalAlloc.
    let ok = unsafe {
        CryptProtectData(
            &mut in_blob,
            ptr::null(),
            ptr::null(),
            ptr::null_mut(),
            ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
    };

    if ok == 0 || out_blob.pbData.is_null() {
        anyhow::bail!("Windows DPAPI CryptProtectData failed");
    }

    // SAFETY: out_blob.pbData is non-null and holds cbData bytes until LocalFree.
    let result = unsafe {
        let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
        let vec = slice.to_vec();
        LocalFree(out_blob.pbData as _);
        vec
    };
    Ok(result)
}

pub fn dpapi_unprotect(ciphertext: &[u8]) -> anyhow::Result<Vec<u8>> {
    if ciphertext.is_empty() {
        anyhow::bail!("Cannot decrypt empty DPAPI buffer");
    }
    let mut in_blob = CRYPT_INTEGER_BLOB {
        cbData: ciphertext.len() as u32,
        pbData: ciphertext.as_ptr() as *mut u8,
    };
    let mut out_blob = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: ptr::null_mut(),
    };

    // SAFETY: Valid pointers to stack-allocated blobs; CryptUnprotectData allocates out_blob.pbData via LocalAlloc.
    let ok = unsafe {
        CryptUnprotectData(
            &mut in_blob,
            ptr::null_mut(),
            ptr::null(),
            ptr::null_mut(),
            ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
    };

    if ok == 0 || out_blob.pbData.is_null() {
        anyhow::bail!("Windows DPAPI CryptUnprotectData failed");
    }

    // SAFETY: out_blob.pbData is non-null and holds cbData bytes until LocalFree.
    let result = unsafe {
        let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
        let vec = slice.to_vec();
        LocalFree(out_blob.pbData as _);
        vec
    };
    Ok(result)
}

pub fn load_saved_session() -> anyhow::Result<Option<LoadedSession>> {
    let path = session_file_path()?;
    if !path.exists() {
        return Ok(None);
    }
    let raw = fs::read_to_string(&path)?;
    let saved: SavedSession = serde_json::from_str(&raw)?;
    let encrypted = STANDARD.decode(saved.encrypted_token_b64.trim())?;
    let decrypted = dpapi_unprotect(&encrypted)?;
    let token = String::from_utf8(decrypted)?;
    if token.trim().is_empty() {
        return Ok(None);
    }

    let mut accounts = Vec::new();
    let mut seen_ids = HashSet::new();
    for rec in &saved.accounts {
        if let Ok(enc) = STANDARD.decode(rec.encrypted_token_b64.trim()) {
            if let Ok(dec) = dpapi_unprotect(&enc) {
                if let Ok(tok) = String::from_utf8(dec) {
                    let tok = tok.trim().to_string();
                    if !tok.is_empty() && seen_ids.insert(rec.user.id.clone()) {
                        accounts.push(LoadedAccount {
                            token: tok,
                            user: rec.user.clone(),
                            source: rec.source.clone(),
                        });
                    }
                }
            }
        }
    }
    if seen_ids.insert(saved.user.id.clone()) {
        accounts.insert(
            0,
            LoadedAccount {
                token: token.clone(),
                user: saved.user.clone(),
                source: saved.source.clone(),
            },
        );
    }

    Ok(Some(LoadedSession {
        token,
        user: saved.user,
        source: saved.source,
        accounts,
    }))
}

pub fn save_session(
    token: &str,
    user: &UserProfile,
    source: &str,
    extra_accounts: &[LoadedAccount],
) -> anyhow::Result<PathBuf> {
    let path = session_file_path()?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    let mut records = Vec::new();
    let mut seen_ids = HashSet::new();
    let encrypted = dpapi_protect(token.as_bytes())?;
    let active_b64 = STANDARD.encode(&encrypted);
    seen_ids.insert(user.id.clone());
    records.push(SavedAccountRecord {
        encrypted_token_b64: active_b64.clone(),
        user: user.clone(),
        source: source.to_string(),
    });

    for acc in extra_accounts {
        if seen_ids.insert(acc.user.id.clone()) {
            if let Ok(enc) = dpapi_protect(acc.token.as_bytes()) {
                records.push(SavedAccountRecord {
                    encrypted_token_b64: STANDARD.encode(enc),
                    user: acc.user.clone(),
                    source: acc.source.clone(),
                });
            }
        }
    }

    let payload = SavedSession {
        version: 2,
        encrypted_token_b64: active_b64,
        user: user.clone(),
        source: source.to_string(),
        updated_at: Utc::now().to_rfc3339(),
        accounts: records,
    };
    let json = serde_json::to_string_pretty(&payload)?;
    fs::write(&path, json)?;
    Ok(path)
}

pub fn clear_saved_session() -> anyhow::Result<()> {
    let path = session_file_path()?;
    if path.exists() {
        fs::remove_file(path)?;
    }
    Ok(())
}

/// Scans `%AppData%\discord*` (`Local State` + `Local Storage\leveldb`) for DPAPI+AES-256-GCM encrypted tokens.
pub fn discover_discord_tokens() -> (Vec<DiscoveredToken>, Vec<String>) {
    let mut results = Vec::new();
    let mut notes = Vec::new();
    let mut seen_tokens = HashSet::new();

    let Some(roaming) = dirs::config_dir() else {
        notes.push("Could not locate %APPDATA% directory.".to_string());
        return (results, notes);
    };

    for (dir_name, label) in DISCORD_CHANNELS {
        let base_dir = roaming.join(dir_name);
        if !base_dir.exists() {
            continue;
        }

        let local_state_path = base_dir.join("Local State");
        let leveldb_dir = base_dir.join("Local Storage").join("leveldb");
        if !leveldb_dir.exists() {
            notes.push(format!("{label}: Local Storage/leveldb not found."));
            continue;
        }

        let master_key = match read_master_key(&local_state_path) {
            Ok(k) => k,
            Err(e) => {
                notes.push(format!("{label}: Failed to read Local State key ({e})."));
                continue;
            }
        };

        let mut db_files = collect_leveldb_files(&leveldb_dir);
        // Scan newest modified files first so current sessions take precedence.
        db_files.sort_by(|a, b| {
            let ma = fs::metadata(a).and_then(|m| m.modified()).ok();
            let mb = fs::metadata(b).and_then(|m| m.modified()).ok();
            mb.cmp(&ma)
        });

        let mut found_in_channel = 0usize;
        for file_path in db_files {
            let Ok(bytes) = read_file_shared(&file_path) else {
                continue;
            };
            let is_wal_log = file_path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("log"))
                .unwrap_or(false);
            let mut blobs = extract_blobs_from_leveldb_file(&bytes);
            if is_wal_log {
                // WAL .log appends newer puts at the end; scan newest records first.
                blobs.reverse();
            }
            for blob_b64 in blobs {
                if let Ok(token) = decrypt_discord_token_blob(&blob_b64, &master_key) {
                    if is_plausible_discord_token(&token) && seen_tokens.insert(token.clone()) {
                        found_in_channel += 1;
                        results.push(DiscoveredToken {
                            token,
                            source: format!("{label} LevelDB"),
                        });
                    }
                }
            }
        }

        notes.push(format!(
            "{label}: Scanned LevelDB ({} candidate token(s)).",
            found_in_channel
        ));
    }

    (results, notes)
}

/// Fallback: ensures `DANGEROUS_ENABLE_DEVTOOLS_ONLY_ENABLE_IF_YOU_KNOW_WHAT_YOURE_DOING: true`
/// is set inside existing `%AppData%\discord*\settings.json` files without terminating Discord.
pub fn patch_discord_devtools_settings() -> Vec<String> {
    let mut patched = Vec::new();
    let Some(roaming) = dirs::config_dir() else {
        return patched;
    };

    for (dir_name, label) in DISCORD_CHANNELS {
        let base_dir = roaming.join(dir_name);
        if !base_dir.exists() {
            continue;
        }
        let settings_path = base_dir.join("settings.json");
        let existing = fs::read_to_string(&settings_path).ok();
        if let Ok(Some(updated_json)) = ensure_devtools_enabled_in_json(existing.as_deref()) {
            if fs::write(&settings_path, updated_json).is_ok() {
                patched.push(format!("{label} ({})", settings_path.display()));
            }
        }
    }

    patched
}

pub fn ensure_devtools_enabled_in_json(existing: Option<&str>) -> anyhow::Result<Option<String>> {
    let mut obj: Map<String, Value> = match existing {
        Some(text) if !text.trim().is_empty() => {
            serde_json::from_str(text).unwrap_or_else(|_| Map::new())
        }
        _ => Map::new(),
    };

    if obj.get(DEVTOOLS_FLAG_KEY).and_then(|v| v.as_bool()) == Some(true) {
        return Ok(None);
    }

    obj.insert(DEVTOOLS_FLAG_KEY.to_string(), Value::Bool(true));
    Ok(Some(serde_json::to_string_pretty(&obj)?))
}

fn read_master_key(local_state_path: &Path) -> anyhow::Result<[u8; 32]> {
    let text = fs::read_to_string(local_state_path)?;
    let parsed: Value = serde_json::from_str(&text)?;
    let enc_key_b64 = parsed["os_crypt"]["encrypted_key"]
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("Missing os_crypt.encrypted_key"))?;

    let decoded = STANDARD.decode(enc_key_b64)?;
    if decoded.len() <= 5 || &decoded[..5] != b"DPAPI" {
        anyhow::bail!("Unexpected encrypted_key prefix (expected DPAPI)");
    }

    let unprotected = dpapi_unprotect(&decoded[5..])?;
    let key: [u8; 32] = unprotected
        .try_into()
        .map_err(|_| anyhow::anyhow!("Invalid AES-256 master key length"))?;
    Ok(key)
}

fn collect_leveldb_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase());
        if matches!(ext.as_deref(), Some("ldb") | Some("log")) {
            out.push(path);
        }
    }
    out
}

pub fn extract_blobs_from_leveldb_file(bytes: &[u8]) -> Vec<String> {
    let mut blobs = extract_encrypted_blobs_from_bytes(bytes);

    // If this is a LevelDB .ldb SSTable, parse its index and Snappy-decompress data blocks.
    if bytes.len() >= 48 && bytes[bytes.len() - 8..] == LEVELDB_TABLE_MAGIC.to_le_bytes() {
        if let Some(sstable_blobs) = extract_blobs_from_sstable(bytes) {
            for b in sstable_blobs {
                if !blobs.contains(&b) {
                    blobs.push(b);
                }
            }
        }
    }

    blobs
}

fn extract_blobs_from_sstable(bytes: &[u8]) -> Option<Vec<String>> {
    if bytes.len() < 48 {
        return None;
    }
    let footer = &bytes[bytes.len() - 48..];
    if footer[40..48] != LEVELDB_TABLE_MAGIC.to_le_bytes() {
        return None;
    }

    // Footer holds metaindex_handle then index_handle (each: varint64 offset, varint64 size).
    let mut pos = 0usize;
    let (_meta_off, _meta_sz) = read_block_handle(&footer[..40], &mut pos)?;
    let (idx_off, idx_sz) = read_block_handle(&footer[..40], &mut pos)?;

    let index_block = read_sstable_block(bytes, idx_off, idx_sz)?;
    let data_handles = parse_index_block_handles(&index_block)?;

    let mut found = Vec::new();
    // Iterate reverse so newer/later blocks in the SSTable are checked first.
    for (offset, size) in data_handles.into_iter().rev() {
        if let Some(block) = read_sstable_block(bytes, offset, size) {
            for b in extract_encrypted_blobs_from_bytes(&block) {
                if !found.contains(&b) {
                    found.push(b);
                }
            }
        }
    }
    Some(found)
}

fn read_sstable_block(file: &[u8], offset: u64, size: u64) -> Option<Vec<u8>> {
    let off = usize::try_from(offset).ok()?;
    let sz = usize::try_from(size).ok()?;
    // Block is followed by 1-byte compression type + 4-byte CRC32C
    let end = off.checked_add(sz)?;
    let trailer_pos = end;
    if trailer_pos >= file.len() {
        return None;
    }
    let raw = &file[off..end];
    let compression_type = file[trailer_pos];
    match compression_type {
        0 => Some(raw.to_vec()),
        1 => snap::raw::Decoder::new().decompress_vec(raw).ok(),
        _ => None,
    }
}

fn parse_index_block_handles(block: &[u8]) -> Option<Vec<(u64, u64)>> {
    if block.len() < 4 {
        return None;
    }
    let num_restarts = u32::from_le_bytes(block[block.len() - 4..].try_into().ok()?) as usize;
    let restarts_bytes = num_restarts.checked_mul(4)?.checked_add(4)?;
    if restarts_bytes > block.len() {
        return None;
    }
    let entries = &block[..block.len() - restarts_bytes];
    let mut pos = 0usize;
    let mut handles = Vec::new();

    while pos < entries.len() {
        let _shared = read_varint64(entries, &mut pos)?;
        let non_shared = usize::try_from(read_varint64(entries, &mut pos)?).ok()?;
        let value_len = usize::try_from(read_varint64(entries, &mut pos)?).ok()?;

        pos = pos.checked_add(non_shared)?;
        let val_end = pos.checked_add(value_len)?;
        if val_end > entries.len() {
            break;
        }
        let val_slice = &entries[pos..val_end];
        pos = val_end;

        let mut vpos = 0usize;
        if let Some((off, sz)) = read_block_handle(val_slice, &mut vpos) {
            handles.push((off, sz));
        }
    }

    Some(handles)
}

fn read_block_handle(buf: &[u8], pos: &mut usize) -> Option<(u64, u64)> {
    let offset = read_varint64(buf, pos)?;
    let size = read_varint64(buf, pos)?;
    Some((offset, size))
}

fn read_varint64(buf: &[u8], pos: &mut usize) -> Option<u64> {
    let mut result = 0u64;
    let mut shift = 0u32;
    while *pos < buf.len() && shift <= 63 {
        let b = buf[*pos];
        *pos += 1;
        result |= ((b & 0x7f) as u64) << shift;
        if (b & 0x80) == 0 {
            return Some(result);
        }
        shift += 7;
    }
    None
}

pub fn extract_encrypted_blobs_from_bytes(bytes: &[u8]) -> Vec<String> {
    let mut blobs = Vec::new();
    let mut i = 0;
    while i + ENCRYPTED_TOKEN_MARKER.len() < bytes.len() {
        if let Some(pos) = bytes[i..]
            .windows(ENCRYPTED_TOKEN_MARKER.len())
            .position(|w| w == ENCRYPTED_TOKEN_MARKER)
        {
            let start = i + pos + ENCRYPTED_TOKEN_MARKER.len();
            let end = bytes[start..]
                .iter()
                .position(|&b| !(b.is_ascii_alphanumeric() || b == b'+' || b == b'/' || b == b'='))
                .map(|p| start + p)
                .unwrap_or(bytes.len());

            if end > start {
                if let Ok(b64) = std::str::from_utf8(&bytes[start..end]) {
                    if b64.len() >= 24 {
                        blobs.push(b64.to_string());
                    }
                }
            }
            i = end.max(start + 1);
        } else {
            break;
        }
    }
    blobs
}

pub fn decrypt_discord_token_blob(b64_blob: &str, master_key: &[u8; 32]) -> anyhow::Result<String> {
    let raw = STANDARD.decode(b64_blob)?;
    // Format: "v10" or "v11" (3 bytes) + 12-byte GCM nonce + ciphertext + 16-byte GCM tag
    if raw.len() < 3 + 12 + 16 {
        anyhow::bail!("Encrypted token blob too short");
    }
    if &raw[..3] != b"v10" && &raw[..3] != b"v11" {
        anyhow::bail!("Unsupported Chromium blob version prefix");
    }

    let nonce = Nonce::from_slice(&raw[3..15]);
    let cipher = Aes256Gcm::new_from_slice(master_key)?;
    let plaintext = cipher
        .decrypt(nonce, &raw[15..])
        .map_err(|_| anyhow::anyhow!("AES-GCM decryption failed"))?;

    let token = String::from_utf8(plaintext)?;
    Ok(token.trim().to_string())
}

fn read_file_shared(path: &Path) -> std::io::Result<Vec<u8>> {
    // FILE_SHARE_READ (1) | FILE_SHARE_WRITE (2) | FILE_SHARE_DELETE (4)
    // Allows reading active LevelDB .log/.ldb files while Discord.exe is running.
    let mut file = OpenOptions::new().read(true).share_mode(0x7).open(path)?;
    let mut buf = Vec::new();
    file.read_to_end(&mut buf)?;
    Ok(buf)
}

fn is_plausible_discord_token(token: &str) -> bool {
    token.len() >= 20 && token.len() <= 256 && !token.chars().any(char::is_whitespace)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aes_gcm::aead::Aead;

    #[test]
    fn dpapi_roundtrip_protects_and_unprotects_token() {
        let secret = b"test.discord.token_value_12345";
        let encrypted = dpapi_protect(secret).expect("dpapi protect");
        assert_ne!(encrypted.as_slice(), secret);
        let decrypted = dpapi_unprotect(&encrypted).expect("dpapi unprotect");
        assert_eq!(decrypted.as_slice(), secret);
    }

    #[test]
    fn extracts_and_decrypts_v10_discord_token_blob() {
        let master_key = [0x42u8; 32];
        let nonce_bytes = [0x11u8; 12];
        let cipher = Aes256Gcm::new_from_slice(&master_key).unwrap();
        let fake_token = "MTIzNDU2Nzg5MDEyMzQ1Njc4OQ.Gabcde.xyz1234567890_secret";
        let ciphertext = cipher
            .encrypt(Nonce::from_slice(&nonce_bytes), fake_token.as_bytes())
            .unwrap();

        let mut payload = Vec::new();
        payload.extend_from_slice(b"v10");
        payload.extend_from_slice(&nonce_bytes);
        payload.extend_from_slice(&ciphertext);
        let b64 = STANDARD.encode(payload);

        let mut raw_leveldb = b"\x00\x01random_prefix_dQw4w9WgXcQ:".to_vec();
        raw_leveldb.extend_from_slice(b64.as_bytes());
        raw_leveldb.extend_from_slice(b"\"trailing_garbage\x00");

        let found = extract_encrypted_blobs_from_bytes(&raw_leveldb);
        assert_eq!(found.len(), 1);

        let decrypted = decrypt_discord_token_blob(&found[0], &master_key).unwrap();
        assert_eq!(decrypted, fake_token);
    }

    #[test]
    fn patches_devtools_flag_preserving_existing_settings() {
        let original = r#"{"IS_MAXIMIZED":true,"MIN_WIDTH":940}"#;
        let updated = ensure_devtools_enabled_in_json(Some(original))
            .unwrap()
            .expect("should produce updated json");
        let parsed: Value = serde_json::from_str(&updated).unwrap();
        assert_eq!(parsed["IS_MAXIMIZED"], true);
        assert_eq!(parsed[DEVTOOLS_FLAG_KEY], true);

        // Already set -> None (no unnecessary rewrite)
        let second = ensure_devtools_enabled_in_json(Some(&updated)).unwrap();
        assert!(second.is_none());
    }

    fn write_varint64(out: &mut Vec<u8>, mut v: u64) {
        while v >= 0x80 {
            out.push(((v as u8) & 0x7f) | 0x80);
            v >>= 7;
        }
        out.push(v as u8);
    }

    #[test]
    fn extracts_token_from_snappy_compressed_leveldb_sstable() {
        let fake_b64 = "v10AAAAAAAAAAAAABBBBBBBBBBBBBBBBCCCCCCCCCCCCCCCC";
        let mut data_block = b"\"dQw4w9WgXcQ:".to_vec();
        data_block.extend_from_slice(fake_b64.as_bytes());
        data_block.push(b'"');
        data_block.extend_from_slice(&0u32.to_le_bytes());

        let compressed_data = snap::raw::Encoder::new()
            .compress_vec(&data_block)
            .expect("snappy compress");

        let mut sstable = Vec::new();
        let data_offset = 0u64;
        let data_size = compressed_data.len() as u64;
        sstable.extend_from_slice(&compressed_data);
        sstable.push(1); // compression type = 1 (Snappy)
        sstable.extend_from_slice(&[0u8; 4]); // CRC placeholder

        // Build Index Block containing 1 entry pointing to (data_offset, data_size)
        let mut handle_val = Vec::new();
        write_varint64(&mut handle_val, data_offset);
        write_varint64(&mut handle_val, data_size);

        let mut index_block = Vec::new();
        write_varint64(&mut index_block, 0); // shared
        write_varint64(&mut index_block, 1); // non_shared
        write_varint64(&mut index_block, handle_val.len() as u64);
        index_block.push(b'k');
        index_block.extend_from_slice(&handle_val);
        index_block.extend_from_slice(&0u32.to_le_bytes()); // num_restarts = 0

        let index_offset = sstable.len() as u64;
        let index_size = index_block.len() as u64;
        sstable.extend_from_slice(&index_block);
        sstable.push(0); // uncompressed index block
        sstable.extend_from_slice(&[0u8; 4]);

        // Footer (48 bytes)
        let mut footer = Vec::new();
        write_varint64(&mut footer, 0); // metaindex offset
        write_varint64(&mut footer, 0); // metaindex size
        write_varint64(&mut footer, index_offset);
        write_varint64(&mut footer, index_size);
        footer.resize(40, 0);
        footer.extend_from_slice(&LEVELDB_TABLE_MAGIC.to_le_bytes());
        sstable.extend_from_slice(&footer);

        // Raw byte scan finds nothing because payload is Snappy-compressed:
        assert!(extract_encrypted_blobs_from_bytes(&sstable).is_empty());

        // SSTable parser decompresses and extracts the blob:
        let found = extract_blobs_from_leveldb_file(&sstable);
        assert_eq!(found, vec![fake_b64.to_string()]);
    }
}
