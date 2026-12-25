//! Password encryption for JLU icourses login (AES-ECB-PKCS7) and authenticated
//! local secret storage (`v2:` AES-256-CTR + RFC 4493 AES-256-CMAC Encrypt-then-MAC).

use aes::cipher::{
    block_padding::Pkcs7, BlockDecryptMut, BlockEncrypt, BlockEncryptMut, KeyInit,
};
use aes::{Aes128, Aes192, Aes256, Block};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use once_cell::sync::Lazy;
use rand::rngs::OsRng;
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

const V2_PREFIX: &str = "v2:";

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

/// Encrypt password with AES-ECB + PKCS7 padding + Base64 (matching JLU icourses cryptojs.js).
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

/// Generate a random 32-byte key from OS CSPRNG encoded as 64 lowercase hex characters.
pub fn generate_local_key_hex() -> String {
    let mut key = [0u8; 32];
    OsRng.fill_bytes(&mut key);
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

fn xor_block(dst: &mut [u8; 16], src: &[u8; 16]) {
    for (d, s) in dst.iter_mut().zip(src.iter()) {
        *d ^= *s;
    }
}

fn cmac_subkey(input: &[u8; 16]) -> [u8; 16] {
    let mut out = [0u8; 16];
    let mut carry = 0u8;
    for i in (0..16).rev() {
        let b = input[i];
        out[i] = (b << 1) | carry;
        carry = (b >> 7) & 1;
    }
    if (input[0] & 0x80) != 0 {
        out[15] ^= 0x87;
    }
    out
}

/// RFC 4493 AES-256-CMAC authentication tag.
fn aes256_cmac(key: &[u8; 32], data: &[u8]) -> [u8; 16] {
    let cipher = Aes256::new_from_slice(key).expect("fixed 32-byte AES-256 key");
    let mut l = [0u8; 16];
    cipher.encrypt_block(Block::from_mut_slice(&mut l));
    let k1 = cmac_subkey(&l);
    let k2 = cmac_subkey(&k1);

    let n = if data.is_empty() {
        1
    } else {
        data.len().div_ceil(16)
    };
    let complete = !data.is_empty() && data.len().is_multiple_of(16);

    let mut x = [0u8; 16];
    for i in 0..(n - 1) {
        let mut blk = [0u8; 16];
        blk.copy_from_slice(&data[i * 16..(i + 1) * 16]);
        xor_block(&mut x, &blk);
        cipher.encrypt_block(Block::from_mut_slice(&mut x));
    }

    let mut m_last = [0u8; 16];
    if complete {
        m_last.copy_from_slice(&data[(n - 1) * 16..]);
        xor_block(&mut m_last, &k1);
    } else {
        let rem = &data[(n - 1) * 16..];
        m_last[..rem.len()].copy_from_slice(rem);
        m_last[rem.len()] = 0x80;
        xor_block(&mut m_last, &k2);
    }

    xor_block(&mut x, &m_last);
    cipher.encrypt_block(Block::from_mut_slice(&mut x));
    x
}

fn aes256_ctr_xor(key: &[u8; 32], nonce: &[u8; 16], data: &[u8]) -> Vec<u8> {
    let cipher = Aes256::new_from_slice(key).expect("fixed 32-byte AES-256 key");
    let mut counter = u128::from_be_bytes(*nonce);
    let mut out = Vec::with_capacity(data.len());
    for chunk in data.chunks(16) {
        let mut ks = counter.to_be_bytes();
        cipher.encrypt_block(Block::from_mut_slice(&mut ks));
        for (i, &b) in chunk.iter().enumerate() {
            out.push(b ^ ks[i]);
        }
        counter = counter.wrapping_add(1);
    }
    out
}

fn derive_v2_keys(master: &[u8; 32]) -> ([u8; 32], [u8; 32]) {
    let cipher = Aes256::new_from_slice(master).expect("fixed 32-byte AES-256 key");
    let enc_block = |label: &[u8; 16]| -> [u8; 16] {
        let mut b = *label;
        cipher.encrypt_block(Block::from_mut_slice(&mut b));
        b
    };
    let mut enc_key = [0u8; 32];
    enc_key[..16].copy_from_slice(&enc_block(b"JLU_SC_ENC_KEY_0"));
    enc_key[16..].copy_from_slice(&enc_block(b"JLU_SC_ENC_KEY_1"));
    let mut mac_key = [0u8; 32];
    mac_key[..16].copy_from_slice(&enc_block(b"JLU_SC_MAC_KEY_0"));
    mac_key[16..].copy_from_slice(&enc_block(b"JLU_SC_MAC_KEY_1"));
    (enc_key, mac_key)
}

fn ct_eq_16(a: &[u8], b: &[u8; 16]) -> bool {
    if a.len() != 16 {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Encrypt a local secret using `v2:` AES-256-CTR + AES-256-CMAC (Encrypt-then-MAC)
/// with a 16-byte CSPRNG nonce.
pub fn encrypt_local_secret(plaintext: &str, key_hex: &str) -> Result<String, String> {
    if plaintext.is_empty() {
        return Ok(String::new());
    }
    let master = decode_hex_key(key_hex)?;
    let (enc_key, mac_key) = derive_v2_keys(&master);
    let mut nonce = [0u8; 16];
    OsRng.fill_bytes(&mut nonce);

    let ciphertext = aes256_ctr_xor(&enc_key, &nonce, plaintext.as_bytes());
    let mut mac_input = Vec::with_capacity(16 + ciphertext.len());
    mac_input.extend_from_slice(&nonce);
    mac_input.extend_from_slice(&ciphertext);
    let tag = aes256_cmac(&mac_key, &mac_input);

    let mut packet = mac_input;
    packet.extend_from_slice(&tag);
    Ok(format!("{V2_PREFIX}{}", STANDARD.encode(packet)))
}

fn decrypt_local_secret_v1_ecb(encoded: &str, key: &[u8; 32]) -> Result<String, String> {
    let mut raw = STANDARD
        .decode(encoded)
        .map_err(|e| format!("密文 Base64 解码失败: {e}"))?;
    let cipher = ecb::Decryptor::<Aes256>::new_from_slice(key)
        .map_err(|e| format!("初始化本地解密失败: {e}"))?;
    let plain = cipher
        .decrypt_padded_mut::<Pkcs7>(&mut raw)
        .map_err(|_| "解密本地密码失败".to_string())?;
    if plain.len() < 16 {
        return Err("密文数据不完整".to_string());
    }
    String::from_utf8(plain[16..].to_vec()).map_err(|e| format!("UTF-8 解码失败: {e}"))
}

/// Decrypt a local secret produced by `encrypt_local_secret` (`v2:` AEAD-style CTR+CMAC),
/// with read-only backward compatibility for legacy v1 AES-256-ECB ciphertexts.
pub fn decrypt_local_secret(encoded: &str, key_hex: &str) -> Result<String, String> {
    let trimmed = encoded.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let master = decode_hex_key(key_hex)?;
    if let Some(b64) = trimmed.strip_prefix(V2_PREFIX) {
        let packet = STANDARD
            .decode(b64)
            .map_err(|e| format!("密文 Base64 解码失败: {e}"))?;
        if packet.len() < 32 {
            return Err("密文数据不完整".to_string());
        }
        let (enc_key, mac_key) = derive_v2_keys(&master);
        let mac_len = packet.len() - 16;
        let mac_input = &packet[..mac_len];
        let tag = &packet[mac_len..];
        let expected_tag = aes256_cmac(&mac_key, mac_input);
        if !ct_eq_16(tag, &expected_tag) {
            return Err("本地密码密文校验失败（可能已被篡改或密钥不匹配）".to_string());
        }
        let mut nonce = [0u8; 16];
        nonce.copy_from_slice(&mac_input[..16]);
        let ciphertext = &mac_input[16..];
        let plain = aes256_ctr_xor(&enc_key, &nonce, ciphertext);
        String::from_utf8(plain).map_err(|e| format!("UTF-8 解码失败: {e}"))
    } else {
        decrypt_local_secret_v1_ecb(trimmed, &master)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex_to_bytes(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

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
    fn test_cmac_rfc4493_vectors() {
        let key_vec = hex_to_bytes("603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4");
        let mut key = [0u8; 32];
        key.copy_from_slice(&key_vec);

        let tag_empty = aes256_cmac(&key, &[]);
        assert_eq!(
            tag_empty.as_slice(),
            hex_to_bytes("028962f61b7bf89efc6b551f4667d983").as_slice()
        );

        let msg16 = hex_to_bytes("6bc1bee22e409f96e93d7e117393172a");
        let tag_16 = aes256_cmac(&key, &msg16);
        assert_eq!(
            tag_16.as_slice(),
            hex_to_bytes("28a7023f452e8f82bd4bf28d8c37c35c").as_slice()
        );
    }

    #[test]
    fn test_local_secret_roundtrip_and_random_nonce() {
        let key_hex = generate_local_key_hex();
        let secret = "Jlu#Pass2026!";
        let c1 = encrypt_local_secret(secret, &key_hex).unwrap();
        let c2 = encrypt_local_secret(secret, &key_hex).unwrap();
        assert!(c1.starts_with(V2_PREFIX));
        assert!(c2.starts_with(V2_PREFIX));
        assert_ne!(c1, c2);
        assert_eq!(decrypt_local_secret(&c1, &key_hex).unwrap(), secret);
        assert_eq!(decrypt_local_secret(&c2, &key_hex).unwrap(), secret);
        assert_eq!(decrypt_local_secret("", &key_hex).unwrap(), "");
    }

    #[test]
    fn test_local_secret_tamper_detection() {
        let key_hex = generate_local_key_hex();
        let enc = encrypt_local_secret("SuperSecret#42", &key_hex).unwrap();
        let mut raw = STANDARD.decode(enc.strip_prefix(V2_PREFIX).unwrap()).unwrap();
        raw[0] ^= 0x01; // flip nonce bit
        let tampered = format!("{V2_PREFIX}{}", STANDARD.encode(&raw));
        assert!(decrypt_local_secret(&tampered, &key_hex).is_err());

        let mut raw2 = STANDARD.decode(enc.strip_prefix(V2_PREFIX).unwrap()).unwrap();
        let last = raw2.len() - 1;
        raw2[last] ^= 0x80; // flip tag bit
        let tampered_tag = format!("{V2_PREFIX}{}", STANDARD.encode(&raw2));
        assert!(decrypt_local_secret(&tampered_tag, &key_hex).is_err());
    }

    #[test]
    fn test_local_secret_legacy_v1_compat() {
        let key_hex = generate_local_key_hex();
        let key = decode_hex_key(&key_hex).unwrap();
        let mut payload = vec![0xABu8; 16];
        payload.extend_from_slice(b"LegacyPwd!2025");
        let mut buf = vec![0u8; payload.len() + 16];
        let enc = ecb::Encryptor::<Aes256>::new_from_slice(&key)
            .unwrap()
            .encrypt_padded_b2b_mut::<Pkcs7>(&payload, &mut buf)
            .unwrap();
        let legacy_b64 = STANDARD.encode(enc);
        assert_eq!(decrypt_local_secret(&legacy_b64, &key_hex).unwrap(), "LegacyPwd!2025");
    }
}
