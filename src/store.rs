//! Sessão cifrada em repouso e preferências do Larin.
//!
//! No Android a chave vive no AndroidKeyStore, chamado do Rust via
//! JNI, sem nenhum arquivo Java nosso. Fora do Android, só para
//! desenvolvimento no computador, a chave fica num arquivo 0600 ao
//! lado da sessão. Sair apaga a sessão e a chave do Keystore.

use crate::cloud::{self, Device, Session};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;

static DATA_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);
#[cfg(target_os = "android")]
pub static ANDROID_VM: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
#[cfg(target_os = "android")]
pub static ANDROID_ACTIVITY: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

pub fn set_data_dir(dir: PathBuf) {
    if let Ok(mut guard) = DATA_DIR.lock() {
        *guard = Some(dir);
    }
}

pub fn data_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("LARIN_DATA_DIR") {
        return PathBuf::from(dir);
    }
    if let Some(dir) = DATA_DIR.lock().ok().and_then(|g| g.clone()) {
        return dir;
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".local/share/larin")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Prefs {
    pub glass: bool,
    pub oled: bool,
    /// None segue o sistema.
    pub lang: Option<String>,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            glass: false,
            oled: false,
            lang: None,
        }
    }
}

fn prefs_path() -> PathBuf {
    data_dir().join("prefs.json")
}
fn session_path() -> PathBuf {
    data_dir().join("session.enc")
}

pub fn load_prefs() -> Prefs {
    std::fs::read_to_string(prefs_path())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn save_prefs(prefs: &Prefs) {
    let _ = std::fs::create_dir_all(data_dir());
    if let Ok(text) = serde_json::to_string(prefs) {
        let _ = std::fs::write(prefs_path(), text);
    }
}

pub fn has_session() -> bool {
    session_path().exists()
}

pub fn save_session(session: &Session) -> cloud::Result<()> {
    let plain = serde_json::to_string(session).map_err(|e| cloud::Error::Parse(e.to_string()))?;
    let sealed = seal_local(&plain)?;
    std::fs::create_dir_all(data_dir()).map_err(|e| cloud::Error::Fail(e.to_string()))?;
    std::fs::write(session_path(), sealed).map_err(|e| cloud::Error::Fail(e.to_string()))
}

pub fn load_session() -> cloud::Result<Session> {
    let sealed =
        std::fs::read_to_string(session_path()).map_err(|e| cloud::Error::Fail(e.to_string()))?;
    let plain = open_local(sealed.trim())?;
    serde_json::from_str(&plain).map_err(|e| cloud::Error::Parse(e.to_string()))
}

pub fn clear_session() {
    clear_devices_cache();
    let _ = std::fs::remove_file(session_path());
    #[cfg(target_os = "android")]
    crate::keystore::delete_key();
    #[cfg(not(target_os = "android"))]
    {
        let _ = std::fs::remove_file(data_dir().join("local.key"));
    }
}

#[cfg(target_os = "android")]
fn seal_local(plain: &str) -> cloud::Result<String> {
    crate::keystore::encrypt(plain)
}

#[cfg(target_os = "android")]
fn open_local(sealed: &str) -> cloud::Result<String> {
    crate::keystore::decrypt(sealed)
}

#[cfg(not(target_os = "android"))]
fn local_key() -> cloud::Result<Vec<u8>> {
    let path = data_dir().join("local.key");
    if let Ok(bytes) = std::fs::read(&path) {
        if bytes.len() == 32 {
            return Ok(bytes);
        }
    }
    std::fs::create_dir_all(data_dir()).map_err(|e| cloud::Error::Fail(e.to_string()))?;
    let mut key = vec![0u8; 32];
    use std::io::Read;
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut key))
        .map_err(|e| cloud::Error::Fail(e.to_string()))?;
    std::fs::write(&path, &key).map_err(|e| cloud::Error::Fail(e.to_string()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(key)
}

#[cfg(not(target_os = "android"))]
fn seal_local(plain: &str) -> cloud::Result<String> {
    cloud::seal(&local_key()?, plain)
}

#[cfg(not(target_os = "android"))]
fn open_local(sealed: &str) -> cloud::Result<String> {
    cloud::open(&local_key()?, sealed)
}

fn devices_cache_path() -> PathBuf {
    data_dir().join("devices.json")
}

/// Ultima lista de aparelhos, para a tela nascer cheia ao abrir.
/// Estado guardado e substituido assim que a nuvem responde.
pub fn load_devices_cache() -> Vec<Device> {
    std::fs::read_to_string(devices_cache_path())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn save_devices_cache(devices: &[Device]) {
    let _ = std::fs::create_dir_all(data_dir());
    if let Ok(text) = serde_json::to_string(devices) {
        let _ = std::fs::write(devices_cache_path(), text);
    }
}

pub fn clear_devices_cache() {
    let _ = std::fs::remove_file(devices_cache_path());
    let _ = std::fs::remove_file(data_dir().join("home.txt"));
}

pub fn load_home_name() -> Option<String> {
    std::fs::read_to_string(data_dir().join("home.txt"))
        .ok()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
}

pub fn save_home_name(name: &str) {
    let _ = std::fs::create_dir_all(data_dir());
    let _ = std::fs::write(data_dir().join("home.txt"), name);
}
