//! Cross-platform atomic JSON storage for unlimited grab queues and settings.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

use crate::core::crypto::{decrypt_local_secret, encrypt_local_secret, generate_local_key_hex};
use crate::models::{GrabConfig, GrabItem};

fn default_true() -> bool {
    true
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
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            last_username: String::new(),
            remember_username: true,
            remember_password: false,
            encrypted_password: String::new(),
            grab_config: GrabConfig::default(),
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

    pub fn load_or_create_keystore(&self) -> Result<String, String> {
        if let Ok(content) = fs::read_to_string(&self.keystore_path) {
            let trimmed = content.trim();
            if trimmed.len() == 64 {
                return Ok(trimmed.to_string());
            }
        }
        let key_hex = generate_local_key_hex();
        if let Some(parent) = self.keystore_path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("创建密钥目录失败: {e}"))?;
        }
        fs::write(&self.keystore_path, key_hex.as_bytes())
            .map_err(|e| format!("写入本地密钥失败: {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&self.keystore_path, fs::Permissions::from_mode(0o600));
        }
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

    fn atomic_write_json<T: Serialize>(path: &Path, data: &T) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {e}"))?;
        }
        let json = serde_json::to_vec_pretty(data).map_err(|e| format!("序列化失败: {e}"))?;
        let tmp = path.with_extension("json.tmp");
        let mut file = fs::File::create(&tmp).map_err(|e| format!("创建临时文件失败: {e}"))?;
        file.write_all(&json).map_err(|e| format!("写入失败: {e}"))?;
        file.sync_all().ok();
        drop(file);
        fs::rename(&tmp, path).map_err(|e| {
            let _ = fs::remove_file(&tmp);
            format!("替换文件失败: {e}")
        })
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
        Self::atomic_write_json(&path, &items)
    }

    pub fn load_settings(&self) -> AppSettings {
        let Ok(bytes) = fs::read(&self.settings_path) else {
            return AppSettings::default();
        };
        serde_json::from_slice(&bytes).unwrap_or_default()
    }

    pub fn save_settings(&self, settings: &AppSettings) -> Result<(), String> {
        Self::atomic_write_json(&self.settings_path, settings)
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
}
