//! Central server keys (`CentralServerKeyCache.cs`, `ServerConsole.RefreshPublicKey`).
//!
//! The master key is compiled in. The rotating central public key is downloaded from
//! `{StandardUrl}v5/publickey.php?major={Major}` (JSON `{key, signature}`), verified against the
//! master key and cached under `internal/KeyCache` + `internal/KeySignatureCache`.
//! HTTP is done by the server crate; this module only validates and persists.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::ecdsa::{self, PublicKey};

pub const MASTER_PUBLIC_KEY: &str = "-----BEGIN PUBLIC KEY-----\r\nMIGbMBAGByqGSM49AgEGBSuBBAAjA4GGAAQAbL0YvrhVB2meqCq5XzjAJD8Ii0hb\r\nBHdIQ587N583cP8twjDhcITjZhBHJPJDuA85XdpgG04HwT0SD3WcAvoQXBUAUsG1\r\nLS9TR4urHwfgfroq4tH2HAQE6ZxFZeIFSglLO8nxySim4yKBj96HLG624lzKvzoD\r\nId+GOwjcd3XskOq9Dwc=\r\n-----END PUBLIC KEY-----";

const CACHE: &str = "internal/KeyCache";
const CACHE_SIG: &str = "internal/KeySignatureCache";

pub fn master_key() -> &'static PublicKey {
    use std::sync::OnceLock;
    static K: OnceLock<PublicKey> = OnceLock::new();
    K.get_or_init(|| PublicKey::from_pem(MASTER_PUBLIC_KEY).expect("embedded master key is valid"))
}

/// Holder for the current central public key, swappable at runtime.
#[derive(Default)]
pub struct CentralKey {
    current: arc_swap_lite::ArcCell<PublicKey>,
}

impl CentralKey {
    pub fn get(&self) -> Option<Arc<PublicKey>> {
        self.current.load()
    }
    pub fn set(&self, k: PublicKey) {
        self.current.store(Arc::new(k));
    }
}

/// `CentralServerKeyCache.ReadCache`: returns the PEM if the cached signature is valid.
pub fn read_cache(app_folder: &Path) -> Option<String> {
    let key_lines = std::fs::read_to_string(app_folder.join(CACHE)).ok()?;
    let sig = std::fs::read_to_string(app_folder.join(CACHE_SIG)).ok()?;
    let sig = sig.lines().next()?;
    // C#: lines aggregated with "\r\n" then Trim().
    let text = key_lines.lines().fold(String::new(), |mut acc, l| {
        acc.push_str(l);
        acc.push_str("\r\n");
        acc
    });
    let text = text.trim().to_string();
    if ecdsa::verify_b64(&text, sig, master_key()) {
        Some(text)
    } else if ecdsa::verify_b64(&key_lines, sig, master_key()) {
        // The central serves LF keys; the C# CRLF rebuild above never verifies those and
        // falls back to downloading. Accept the exact cached bytes too.
        Some(key_lines)
    } else {
        tracing::error!("Invalid signature of Central Server Key in cache!");
        None
    }
}

/// `CentralServerKeyCache.SaveCache`.
pub fn save_cache(app_folder: &Path, key: &str, signature: &str) -> std::io::Result<bool> {
    if !ecdsa::verify_b64(key, signature, master_key()) {
        tracing::error!("Invalid signature of Central Server Key!");
        return Ok(false);
    }
    let dir: PathBuf = app_folder.join("internal");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(app_folder.join(CACHE), key)?;
    std::fs::write(app_folder.join(CACHE_SIG), signature)?;
    Ok(true)
}

/// Validates a `publickey.php` response; returns the parsed key on success.
pub fn validate_download(key: &str, signature: &str) -> Option<PublicKey> {
    if !ecdsa::verify_b64(key, signature, master_key()) {
        tracing::error!("Can't refresh central server public key - invalid signature!");
        return None;
    }
    PublicKey::from_pem(key).ok()
}

/// Minimal RwLock-backed Arc cell (reads are cheap clones of an Arc).
mod arc_swap_lite {
    use std::sync::{Arc, RwLock};

    pub struct ArcCell<T>(RwLock<Option<Arc<T>>>);

    impl<T> Default for ArcCell<T> {
        fn default() -> Self {
            Self(RwLock::new(None))
        }
    }

    impl<T> ArcCell<T> {
        pub fn load(&self) -> Option<Arc<T>> {
            self.0.read().unwrap_or_else(|e| e.into_inner()).clone()
        }
        pub fn store(&self, v: Arc<T>) {
            *self.0.write().unwrap_or_else(|e| e.into_inner()) = Some(v);
        }
    }
}
