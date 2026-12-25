//! Cross-platform atomic JSON storage for unlimited grab queues and settings.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

use crate::core::crypto::{decrypt_local_secret, encrypt_local_secret, generate_local_key_hex};
use crate::models::{GrabChannel, GrabConfig, GrabItem};

fn default_true() -> bool {
    true
}

fn default_ui_scale() -> f32 {
    1.0
}

fn default_scroll_speed() -> f32 {
    1.5
}

fn default_search_page_size() -> usize {
    30
}

fn default_keepalive_interval_secs() -> u64 {
    60
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub last_username: String,
    #[serde(default = "default_true")]
    pub remember_username: bool,
    #[serde(default)]
    pub remember_password: bool,
    #[serde(default)]
    pub encrypted_password: String,
    #[serde(default)]
    pub grab_config: GrabConfig,
    #[serde(default = "default_ui_scale")]
    pub ui_scale: f32,
    #[serde(default = "default_scroll_speed")]
    pub scroll_speed: f32,
    #[serde(default)]
    pub compact_ui: bool,
    #[serde(default)]
    pub always_show_scrollbar: bool,
    #[serde(default)]
    pub default_channel: GrabChannel,
    #[serde(default = "default_search_page_size")]
    pub search_page_size: usize,
    #[serde(default = "default_true")]
    pub keepalive_enabled: bool,
    #[serde(default = "default_keepalive_interval_secs")]
    pub keepalive_interval_secs: u64,
    #[serde(default = "default_true")]
    pub verify_ssl: bool,
    #[serde(default)]
    pub disable_drop_course: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            last_username: String::new(),
            remember_username: true,
            remember_password: false,
            encrypted_password: String::new(),
            grab_config: GrabConfig::default(),
            ui_scale: default_ui_scale(),
            scroll_speed: default_scroll_speed(),
            compact_ui: false,
            always_show_scrollbar: false,
            default_channel: GrabChannel::Auto,
            search_page_size: default_search_page_size(),
            keepalive_enabled: true,
            keepalive_interval_secs: default_keepalive_interval_secs(),
            verify_ssl: true,
            disable_drop_course: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct AppStorage {
    pub base_dir: PathBuf,
    queues_dir: PathBuf,
    settings_path: PathBuf,
    keystore_path: PathBuf,
}

impl AppStorage {
    pub fn default_storage() -> Self {
        let base_dir = ProjectDirs::from("cn", "JLUSmartCourse", "JLUSmartCourse")
            .map(|p| p.data_dir().to_path_buf())
            .unwrap_or_else(|| PathBuf::from(".jlu_smart_course"));
        Self::new(base_dir)
    }

    pub fn new(base_dir: PathBuf) -> Self {
        let queues_dir = base_dir.join("queues");
        let settings_path = base_dir.join("settings.json");
        let keystore_path = base_dir.join(".keystore");
        let _ = fs::create_dir_all(&queues_dir);
        Self {
            base_dir,
            queues_dir,
            settings_path,
            keystore_path,
        }
    }

    fn create_file(path: &Path, restricted: bool) -> Result<fs::File, String> {
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        if restricted {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        #[cfg(not(unix))]
        let _ = restricted;
        opts.open(path).map_err(|e| format!("创建文件失败: {e}"))
    }

    fn write_file_restricted(path: &Path, bytes: &[u8]) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {e}"))?;
        }
        let mut file = Self::create_file(path, true)?;
        file.write_all(bytes)
            .map_err(|e| format!("写入文件失败: {e}"))?;
        file.sync_all().ok();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
        }
        Ok(())
    }

    pub fn load_or_create_keystore(&self) -> Result<String, String> {
        if let Ok(content) = fs::read_to_string(&self.keystore_path) {
            let trimmed = content.trim();
            if trimmed.len() == 64 {
                return Ok(trimmed.to_string());
            }
        }
        let key_hex = generate_local_key_hex();
        Self::write_file_restricted(&self.keystore_path, key_hex.as_bytes())?;
        Ok(key_hex)
    }

    pub fn encrypt_password_for_storage(&self, plain: &str) -> Result<String, String> {
        if plain.is_empty() {
            return Ok(String::new());
        }
        let key_hex = self.load_or_create_keystore()?;
        encrypt_local_secret(plain, &key_hex)
    }

    pub fn decrypt_password_from_storage(&self, enc: &str) -> String {
        if enc.trim().is_empty() {
            return String::new();
        }
        let Ok(key_hex) = self.load_or_create_keystore() else {
            return String::new();
        };
        decrypt_local_secret(enc, &key_hex).unwrap_or_default()
    }

    fn atomic_replace(tmp: &Path, path: &Path) -> Result<(), String> {
        match fs::rename(tmp, path) {
            Ok(()) => Ok(()),
            #[cfg(windows)]
            Err(_) if path.exists() => {
                let bak = path.with_extension("json.bak");
                let _ = fs::remove_file(&bak);
                fs::rename(path, &bak).map_err(|e| {
                    let _ = fs::remove_file(tmp);
                    format!("备份旧文件失败: {e}")
                })?;
                match fs::rename(tmp, path) {
                    Ok(()) => {
                        let _ = fs::remove_file(&bak);
                        Ok(())
                    }
                    Err(e) => {
                        let _ = fs::rename(&bak, path);
                        let _ = fs::remove_file(tmp);
                        Err(format!("替换文件失败: {e}"))
                    }
                }
            }
            Err(e) => {
                let _ = fs::remove_file(tmp);
                Err(format!("替换文件失败: {e}"))
            }
        }
    }

    fn atomic_write_json<T: Serialize>(path: &Path, data: &T, restricted: bool) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {e}"))?;
        }
        let json = serde_json::to_vec_pretty(data).map_err(|e| format!("序列化失败: {e}"))?;
        let tmp = path.with_extension("json.tmp");
        let mut file = Self::create_file(&tmp, restricted)?;
        file.write_all(&json).map_err(|e| format!("写入失败: {e}"))?;
        file.sync_all().ok();
        drop(file);
        #[cfg(unix)]
        if restricted {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
        }
        Self::atomic_replace(&tmp, path)
    }

    fn sanitize(s: &str, fallback: &str) -> String {
        let src = if s.is_empty() { fallback } else { s };
        src.chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
            .collect()
    }

    fn queue_path(&self, student_id: &str, batch_id: &str) -> PathBuf {
        let s = Self::sanitize(student_id, "guest");
        let b = Self::sanitize(batch_id, "default");
        self.queues_dir.join(format!("{s}__{b}.json"))
    }

    pub fn load_queue(&self, student_id: &str, batch_id: &str) -> Vec<GrabItem> {
        let path = self.queue_path(student_id, batch_id);
        let Ok(bytes) = fs::read(path) else {
            return Vec::new();
        };
        serde_json::from_slice(&bytes).unwrap_or_default()
    }

    pub fn save_queue(&self, student_id: &str, batch_id: &str, items: &[GrabItem]) -> Result<(), String> {
        let path = self.queue_path(student_id, batch_id);
        Self::atomic_write_json(&path, &items, false)
    }

    pub fn load_settings(&self) -> AppSettings {
        let Ok(bytes) = fs::read(&self.settings_path) else {
            return AppSettings::default();
        };
        serde_json::from_slice(&bytes).unwrap_or_default()
    }

    pub fn save_settings(&self, settings: &AppSettings) -> Result<(), String> {
        Self::atomic_write_json(&self.settings_path, settings, true)
    }

    pub fn export_logs(&self, content: &str) -> Result<PathBuf, String> {
        let logs_dir = self.base_dir.join("logs");
        fs::create_dir_all(&logs_dir).map_err(|e| format!("创建日志目录失败: {e}"))?;
        let ts = chrono::Local::now().format("%Y%m%d_%H%M%S");
        let path = logs_dir.join(format!("jlu_grab_{ts}.txt"));
        fs::write(&path, content.as_bytes()).map_err(|e| format!("导出日志失败: {e}"))?;
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_encrypted_password_storage_lifecycle() {
        let tmp = std::env::temp_dir().join(format!("jlu_sc_store_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let store = AppStorage::new(tmp.clone());

        let enc = store.encrypt_password_for_storage("MyCampusPwd@123").unwrap();
        assert!(!enc.is_empty());
        assert!(!enc.contains("MyCampusPwd"));

        let mut settings = store.load_settings();
        settings.last_username = "19260416".into();
        settings.remember_username = true;
        settings.remember_password = true;
        settings.encrypted_password = enc;
        store.save_settings(&settings).unwrap();

        let reloaded = store.load_settings();
        assert_eq!(reloaded.last_username, "19260416");
        assert!(reloaded.remember_password);
        assert_eq!(
            store.decrypt_password_from_storage(&reloaded.encrypted_password),
            "MyCampusPwd@123"
        );

        // Clear password
        let mut cleared = reloaded;
        cleared.remember_password = false;
        cleared.encrypted_password.clear();
        store.save_settings(&cleared).unwrap();
        assert_eq!(store.decrypt_password_from_storage(&store.load_settings().encrypted_password), "");

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_settings_backward_compat_and_ui_prefs() {
        let legacy_json = r#"{"last_username":"20240001","remember_username":true}"#;
        let legacy: AppSettings = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(legacy.last_username, "20240001");
        assert!((legacy.ui_scale - 1.0).abs() < 1e-6);
        assert!((legacy.scroll_speed - 1.5).abs() < 1e-6);
        assert!(!legacy.compact_ui);
        assert!(!legacy.always_show_scrollbar);
        assert_eq!(legacy.default_channel, GrabChannel::Auto);
        assert_eq!(legacy.search_page_size, 30);
        assert!(legacy.keepalive_enabled);
        assert_eq!(legacy.keepalive_interval_secs, 60);
        assert!(legacy.verify_ssl);
        assert!(!legacy.disable_drop_course);
        assert_eq!(legacy.grab_config.max_concurrency, 2);
        assert_eq!(legacy.grab_config.lanes_per_course, 1);
        assert_eq!(legacy.grab_config.rush_interval_min_ms, 250);
        assert_eq!(legacy.grab_config.rush_interval_max_ms, 500);
        assert_eq!(legacy.grab_config.scavenge_interval_min_ms, 800);
        assert_eq!(legacy.grab_config.scavenge_interval_max_ms, 1500);
        assert!(!legacy.grab_config.auto_confirm_301);
        assert!(!legacy.grab_config.auto_promote_direct_to_favorite);
        assert!(!legacy.grab_config.auto_unfavorite_enrolled_for_slot);
        assert!(legacy.grab_config.favorite_limit.is_none());

        let modified = AppSettings {
            ui_scale: 1.25,
            scroll_speed: 2.5,
            compact_ui: true,
            always_show_scrollbar: true,
            default_channel: GrabChannel::Direct,
            search_page_size: 50,
            keepalive_enabled: false,
            keepalive_interval_secs: 120,
            verify_ssl: false,
            disable_drop_course: true,
            ..legacy
        };
        let encoded = serde_json::to_string(&modified).unwrap();
        let decoded: AppSettings = serde_json::from_str(&encoded).unwrap();
        assert!((decoded.ui_scale - 1.25).abs() < 1e-6);
        assert!((decoded.scroll_speed - 2.5).abs() < 1e-6);
        assert!(decoded.compact_ui);
        assert!(decoded.always_show_scrollbar);
        assert_eq!(decoded.default_channel, GrabChannel::Direct);
        assert_eq!(decoded.search_page_size, 50);
        assert!(!decoded.keepalive_enabled);
        assert_eq!(decoded.keepalive_interval_secs, 120);
        assert!(!decoded.verify_ssl);
        assert!(decoded.disable_drop_course);
    }
}
