//! AES-ECB + PKCS7 password encryption matching JLU icourses cryptojs.js.

use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, BlockEncryptMut, KeyInit};
use aes::{Aes128, Aes192, Aes256};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use once_cell::sync::Lazy;
use rand::RngCore;
use regex::Regex;

static AES_KEY_PATTERNS: Lazy<Vec<Regex>> = Lazy::new(|| {
    vec![
        Regex::new(r#"loginVue\.loginForm\.aesKey\s*=\s*["']([^"']+)["']"#).unwrap(),
        Regex::new(r#"aesKey\s*[:=]\s*["']([A-Za-z0-9+/=]{16,32})["']"#).unwrap(),
    ]
});

static DEFAULT_BATCH_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?s)var\s+batch\s*=\s*(\{.*?\});").unwrap());

/// Extract embedded AES key from icourses profile index.html.
pub fn extract_aes_key(html: &str) -> Result<String, String> {
    for re in AES_KEY_PATTERNS.iter() {
        if let Some(caps) = re.captures(html) {
            if let Some(m) = caps.get(1) {
                return Ok(m.as_str().trim().to_string());
            }
        }
    }
    Err("未能从选课登录页面提取到 AES 加密密钥（aesKey）".to_string())
}

/// Extract embedded default batch JSON object from profile index.html.
pub fn extract_default_batch_json(html: &str) -> Option<String> {
    DEFAULT_BATCH_RE
        .captures(html)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().trim().to_string())
}

/// Encrypt password with AES-ECB + PKCS7 padding + Base64.
pub fn encrypt_password(password: &str, aes_key: &str) -> Result<String, String> {
    let key = aes_key.as_bytes();
    let plain = password.as_bytes();
    let mut buf = vec![0u8; plain.len() + 16];

    let encrypted_len = match key.len() {
        16 => {
            let cipher = ecb::Encryptor::<Aes128>::new_from_slice(key)
                .map_err(|e| format!("初始化 AES-128 失败: {e}"))?;
            cipher
                .encrypt_padded_b2b_mut::<Pkcs7>(plain, &mut buf)
                .map_err(|e| format!("AES-128 加密失败: {e}"))?
                .len()
        }
        24 => {
            let cipher = ecb::Encryptor::<Aes192>::new_from_slice(key)
                .map_err(|e| format!("初始化 AES-192 失败: {e}"))?;
            cipher
                .encrypt_padded_b2b_mut::<Pkcs7>(plain, &mut buf)
                .map_err(|e| format!("AES-192 加密失败: {e}"))?
                .len()
        }
        32 => {
            let cipher = ecb::Encryptor::<Aes256>::new_from_slice(key)
                .map_err(|e| format!("初始化 AES-256 失败: {e}"))?;
            cipher
                .encrypt_padded_b2b_mut::<Pkcs7>(plain, &mut buf)
                .map_err(|e| format!("AES-256 加密失败: {e}"))?
                .len()
        }
        other => return Err(format!("无效的 AES 密钥长度: {other} 字节")),
    };

    Ok(STANDARD.encode(&buf[..encrypted_len]))
}

/// Generate a random 32-byte key encoded as 64 lowercase hex characters.
pub fn generate_local_key_hex() -> String {
    let mut key = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut key);
    key.iter().map(|b| format!("{b:02x}")).collect()
}

fn decode_hex_key(key_hex: &str) -> Result<[u8; 32], String> {
    let s = key_hex.trim();
    if s.len() != 64 {
        return Err("本地密钥长度无效".to_string());
    }
    let mut out = [0u8; 32];
    for i in 0..32 {
        out[i] = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16)
            .map_err(|_| "本地密钥格式损坏".to_string())?;
    }
    Ok(out)
}

/// Encrypt a local secret with AES-256-ECB + PKCS7 and a 16-byte random salt prefix.
pub fn encrypt_local_secret(plaintext: &str, key_hex: &str) -> Result<String, String> {
    if plaintext.is_empty() {
        return Ok(String::new());
    }
    let key = decode_hex_key(key_hex)?;
    let mut salt = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut salt);

    let mut payload = Vec::with_capacity(16 + plaintext.len());
    payload.extend_from_slice(&salt);
    payload.extend_from_slice(plaintext.as_bytes());

    let mut buf = vec![0u8; payload.len() + 16];
    let cipher = ecb::Encryptor::<Aes256>::new_from_slice(&key)
        .map_err(|e| format!("初始化本地加密失败: {e}"))?;
    let encrypted = cipher
        .encrypt_padded_b2b_mut::<Pkcs7>(&payload, &mut buf)
        .map_err(|e| format!("加密本地密码失败: {e}"))?;
    Ok(STANDARD.encode(encrypted))
}

/// Decrypt a local secret produced by `encrypt_local_secret`.
pub fn decrypt_local_secret(encoded: &str, key_hex: &str) -> Result<String, String> {
    let trimmed = encoded.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let key = decode_hex_key(key_hex)?;
    let mut raw = STANDARD
        .decode(trimmed)
        .map_err(|e| format!("密文 Base64 解码失败: {e}"))?;
    let cipher = ecb::Decryptor::<Aes256>::new_from_slice(&key)
        .map_err(|e| format!("初始化本地解密失败: {e}"))?;
    let plain = cipher
        .decrypt_padded_mut::<Pkcs7>(&mut raw)
        .map_err(|_| "解密本地密码失败".to_string())?;
    if plain.len() < 16 {
        return Err("密文数据不完整".to_string());
    }
    String::from_utf8(plain[16..].to_vec()).map_err(|e| format!("UTF-8 解码失败: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_encrypt_password_roundtrip() {
        let key = "MWMqg2tPcDkxcm11";
        let pwd = "MySecretPassword!2026";
        let encoded = encrypt_password(pwd, key).unwrap();
        let mut raw = STANDARD.decode(encoded).unwrap();
        let dec = ecb::Decryptor::<Aes128>::new_from_slice(key.as_bytes()).unwrap();
        let plain = dec.decrypt_padded_mut::<Pkcs7>(&mut raw).unwrap();
        assert_eq!(std::str::from_utf8(plain).unwrap(), pwd);
    }

    #[test]
    fn test_extract_aes_key() {
        let html = r#"<script>loginVue.loginForm.aesKey = "MWMqg2tPcDkxcm11";</script>"#;
        assert_eq!(extract_aes_key(html).unwrap(), "MWMqg2tPcDkxcm11");
    }

    #[test]
    fn test_local_secret_roundtrip_and_random_salt() {
        let key_hex = generate_local_key_hex();
        let secret = "Jlu#Pass2026!";
        let c1 = encrypt_local_secret(secret, &key_hex).unwrap();
        let c2 = encrypt_local_secret(secret, &key_hex).unwrap();
        assert_ne!(c1, c2);
        assert_eq!(decrypt_local_secret(&c1, &key_hex).unwrap(), secret);
        assert_eq!(decrypt_local_secret(&c2, &key_hex).unwrap(), secret);
        assert_eq!(decrypt_local_secret("", &key_hex).unwrap(), "");
    }
}
