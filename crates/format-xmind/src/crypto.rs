//! Xmind `.xmind` 文件包密码保护（兼容原版 27.01 格式规范）：
//! - 分组密码：`AES/CBC/PKCS5Padding`（FIPS-197 AES-128/192/256 + CBC + PKCS#7 填充）
//! - 密钥派生：`PBKDF2WithHmacSHA512`（RFC-2898 + RFC-2104 HMAC-SHA512）
//! - 写出默认参数：128 位密钥、1024 轮迭代、每条目独立 8 字节随机 salt 与 16 字节随机 iv。
//! - 全部纯 Rust 实现，无 `unsafe`，不依赖外部原生加密库。

use crate::FormatError;
use serde_json::{Value, json};
use sha2::{Digest, Sha256, Sha512};

/// 计算字节切片的 SHA-256 小写十六进制摘要（64 字符）。
pub fn sha256_hex(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// RFC-2104 HMAC-SHA256，返回 64 字符小写十六进制摘要。
pub fn hmac_sha256_hex(key: &[u8], msg: &[u8]) -> String {
    const BLOCK: usize = 64;
    let mut k_block = [0u8; BLOCK];
    if key.len() > BLOCK {
        let hashed = Sha256::digest(key);
        k_block[..32].copy_from_slice(&hashed);
    } else {
        k_block[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; BLOCK];
    let mut opad = [0x5cu8; BLOCK];
    for i in 0..BLOCK {
        ipad[i] ^= k_block[i];
        opad[i] ^= k_block[i];
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(msg);
    let inner_hash = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_hash);
    let digest = outer.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

const DEFAULT_KEY_BITS: usize = 128;
const DEFAULT_ITERATIONS: u32 = 1024;
const MAX_ITERATIONS: u32 = 1_000_000;
const SALT_LEN: usize = 8;
const IV_LEN: usize = 16;

/// 使用 Xmind 标准参数加密单个条目，返回 `(密文字节, manifest 中的 encryption-data 对象)`。
pub(crate) fn encrypt_entry(
    plaintext: &[u8],
    password: &str,
) -> Result<(Vec<u8>, Value), FormatError> {
    let mut salt = [0u8; SALT_LEN];
    let mut iv = [0u8; IV_LEN];
    getrandom::fill(&mut salt).map_err(|e| FormatError::Crypto(format!("生成随机盐失败：{e}")))?;
    getrandom::fill(&mut iv).map_err(|e| FormatError::Crypto(format!("生成随机向量失败：{e}")))?;

    let key = pbkdf2_hmac_sha512(
        password.as_bytes(),
        &salt,
        DEFAULT_ITERATIONS,
        DEFAULT_KEY_BITS / 8,
    );
    let ciphertext = aes_cbc_encrypt(&key, &iv, plaintext)?;
    let enc_data = json!({
        "size": DEFAULT_KEY_BITS,
        "iteration-count": DEFAULT_ITERATIONS,
        "algorithm-name": "AES/CBC/PKCS5Padding",
        "key-derivation-name": "PBKDF2WithHmacSHA512",
        "salt": base64_encode(&salt),
        "iv": base64_encode(&iv),
    });
    Ok((ciphertext, enc_data))
}

/// 根据 `manifest.json` 中的 `encryption-data` 解密单个条目。
pub(crate) fn decrypt_entry(
    ciphertext: &[u8],
    enc_data: &Value,
    password: &str,
) -> Result<Vec<u8>, FormatError> {
    let obj = enc_data
        .as_object()
        .ok_or_else(|| FormatError::Crypto("encryption-data 必须是 JSON 对象".into()))?;
    let algo = obj
        .get("algorithm-name")
        .and_then(Value::as_str)
        .unwrap_or("AES/CBC/PKCS5Padding");
    if !matches!(algo, "AES/CBC/PKCS5Padding" | "AES/CBC/PKCS7Padding") {
        return Err(FormatError::Crypto(format!("不支持的加密算法：{algo}")));
    }
    let kdf = obj
        .get("key-derivation-name")
        .and_then(Value::as_str)
        .unwrap_or("PBKDF2WithHmacSHA512");
    if kdf != "PBKDF2WithHmacSHA512" {
        return Err(FormatError::Crypto(format!(
            "暂不支持的密钥派生方式：{kdf}"
        )));
    }
    let key_bits = obj
        .get("size")
        .and_then(Value::as_u64)
        .and_then(|v| usize::try_from(v).ok())
        .unwrap_or(DEFAULT_KEY_BITS);
    if !matches!(key_bits, 128 | 192 | 256) {
        return Err(FormatError::Crypto(format!(
            "不支持的 AES 密钥位数：{key_bits}"
        )));
    }
    let iterations = obj
        .get("iteration-count")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .unwrap_or(DEFAULT_ITERATIONS);
    if iterations == 0 || iterations > MAX_ITERATIONS {
        return Err(FormatError::Crypto(format!(
            "非法的 PBKDF2 迭代次数：{iterations}"
        )));
    }
    let salt_b64 = obj
        .get("salt")
        .and_then(Value::as_str)
        .ok_or_else(|| FormatError::Crypto("encryption-data 缺少 salt".into()))?;
    let salt = base64_decode(salt_b64)?;

    let iv = match obj.get("iv").and_then(Value::as_str) {
        Some(iv_b64) if !iv_b64.is_empty() => {
            let decoded = base64_decode(iv_b64)?;
            if decoded.len() != IV_LEN {
                return Err(FormatError::Crypto(format!(
                    "IV 长度应为 16 字节，收到 {}",
                    decoded.len()
                )));
            }
            let mut arr = [0u8; IV_LEN];
            arr.copy_from_slice(&decoded);
            arr
        }
        _ => [0u8; IV_LEN],
    };

    let key = pbkdf2_hmac_sha512(password.as_bytes(), &salt, iterations, key_bits / 8);
    aes_cbc_decrypt(&key, &iv, ciphertext)
}

// ---- RFC-2104 HMAC-SHA512 & RFC-2898 PBKDF2 ----

fn hmac_sha512(key: &[u8], data: &[u8]) -> [u8; 64] {
    const BLOCK: usize = 128;
    let mut k_block = [0u8; BLOCK];
    if key.len() > BLOCK {
        let hashed = Sha512::digest(key);
        k_block[..64].copy_from_slice(&hashed);
    } else {
        k_block[..key.len()].copy_from_slice(key);
    }

    let mut ipad = [0x36u8; BLOCK];
    let mut opad = [0x5cu8; BLOCK];
    for i in 0..BLOCK {
        ipad[i] ^= k_block[i];
        opad[i] ^= k_block[i];
    }

    let mut inner = Sha512::new();
    inner.update(ipad);
    inner.update(data);
    let inner_hash = inner.finalize();

    let mut outer = Sha512::new();
    outer.update(opad);
    outer.update(inner_hash);
    let out = outer.finalize();
    let mut result = [0u8; 64];
    result.copy_from_slice(&out);
    result
}

fn pbkdf2_hmac_sha512(password: &[u8], salt: &[u8], iterations: u32, dk_len: usize) -> Vec<u8> {
    let mut dk = Vec::with_capacity(dk_len);
    let mut block_index = 1u32;
    while dk.len() < dk_len {
        let mut salt_idx = Vec::with_capacity(salt.len() + 4);
        salt_idx.extend_from_slice(salt);
        salt_idx.extend_from_slice(&block_index.to_be_bytes());
        let mut u = hmac_sha512(password, &salt_idx);
        let mut t = u;
        for _ in 1..iterations {
            u = hmac_sha512(password, &u);
            for i in 0..64 {
                t[i] ^= u[i];
            }
        }
        let take = (dk_len - dk.len()).min(64);
        dk.extend_from_slice(&t[..take]);
        block_index = block_index.saturating_add(1);
    }
    dk
}

// ---- FIPS-197 AES-128 / 192 / 256 + CBC + PKCS#7 ----

const SBOX: [u8; 256] = [
    0x63, 0x7c, 0x77, 0x7b, 0xf2, 0x6b, 0x6f, 0xc5, 0x30, 0x01, 0x67, 0x2b, 0xfe, 0xd7, 0xab, 0x76,
    0xca, 0x82, 0xc9, 0x7d, 0xfa, 0x59, 0x47, 0xf0, 0xad, 0xd4, 0xa2, 0xaf, 0x9c, 0xa4, 0x72, 0xc0,
    0xb7, 0xfd, 0x93, 0x26, 0x36, 0x3f, 0xf7, 0xcc, 0x34, 0xa5, 0xe5, 0xf1, 0x71, 0xd8, 0x31, 0x15,
    0x04, 0xc7, 0x23, 0xc3, 0x18, 0x96, 0x05, 0x9a, 0x07, 0x12, 0x80, 0xe2, 0xeb, 0x27, 0xb2, 0x75,
    0x09, 0x83, 0x2c, 0x1a, 0x1b, 0x6e, 0x5a, 0xa0, 0x52, 0x3b, 0xd6, 0xb3, 0x29, 0xe3, 0x2f, 0x84,
    0x53, 0xd1, 0x00, 0xed, 0x20, 0xfc, 0xb1, 0x5b, 0x6a, 0xcb, 0xbe, 0x39, 0x4a, 0x4c, 0x58, 0xcf,
    0xd0, 0xef, 0xaa, 0xfb, 0x43, 0x4d, 0x33, 0x85, 0x45, 0xf9, 0x02, 0x7f, 0x50, 0x3c, 0x9f, 0xa8,
    0x51, 0xa3, 0x40, 0x8f, 0x92, 0x9d, 0x38, 0xf5, 0xbc, 0xb6, 0xda, 0x21, 0x10, 0xff, 0xf3, 0xd2,
    0xcd, 0x0c, 0x13, 0xec, 0x5f, 0x97, 0x44, 0x17, 0xc4, 0xa7, 0x7e, 0x3d, 0x64, 0x5d, 0x19, 0x73,
    0x60, 0x81, 0x4f, 0xdc, 0x22, 0x2a, 0x90, 0x88, 0x46, 0xee, 0xb8, 0x14, 0xde, 0x5e, 0x0b, 0xdb,
    0xe0, 0x32, 0x3a, 0x0a, 0x49, 0x06, 0x24, 0x5c, 0xc2, 0xd3, 0xac, 0x62, 0x91, 0x95, 0xe4, 0x79,
    0xe7, 0xc8, 0x37, 0x6d, 0x8d, 0xd5, 0x4e, 0xa9, 0x6c, 0x56, 0xf4, 0xea, 0x65, 0x7a, 0xae, 0x08,
    0xba, 0x78, 0x25, 0x2e, 0x1c, 0xa6, 0xb4, 0xc6, 0xe8, 0xdd, 0x74, 0x1f, 0x4b, 0xbd, 0x8b, 0x8a,
    0x70, 0x3e, 0xb5, 0x66, 0x48, 0x03, 0xf6, 0x0e, 0x61, 0x35, 0x57, 0xb9, 0x86, 0xc1, 0x1d, 0x9e,
    0xe1, 0xf8, 0x98, 0x11, 0x69, 0xd9, 0x8e, 0x94, 0x9b, 0x1e, 0x87, 0xe9, 0xce, 0x55, 0x28, 0xdf,
    0x8c, 0xa1, 0x89, 0x0d, 0xbf, 0xe6, 0x42, 0x68, 0x41, 0x99, 0x2d, 0x0f, 0xb0, 0x54, 0xbb, 0x16,
];

const INV_SBOX: [u8; 256] = [
    0x52, 0x09, 0x6a, 0xd5, 0x30, 0x36, 0xa5, 0x38, 0xbf, 0x40, 0xa3, 0x9e, 0x81, 0xf3, 0xd7, 0xfb,
    0x7c, 0xe3, 0x39, 0x82, 0x9b, 0x2f, 0xff, 0x87, 0x34, 0x8e, 0x43, 0x44, 0xc4, 0xde, 0xe9, 0xcb,
    0x54, 0x7b, 0x94, 0x32, 0xa6, 0xc2, 0x23, 0x3d, 0xee, 0x4c, 0x95, 0x0b, 0x42, 0xfa, 0xc3, 0x4e,
    0x08, 0x2e, 0xa1, 0x66, 0x28, 0xd9, 0x24, 0xb2, 0x76, 0x5b, 0xa2, 0x49, 0x6d, 0x8b, 0xd1, 0x25,
    0x72, 0xf8, 0xf6, 0x64, 0x86, 0x68, 0x98, 0x16, 0xd4, 0xa4, 0x5c, 0xcc, 0x5d, 0x65, 0xb6, 0x92,
    0x6c, 0x70, 0x48, 0x50, 0xfd, 0xed, 0xb9, 0xda, 0x5e, 0x15, 0x46, 0x57, 0xa7, 0x8d, 0x9d, 0x84,
    0x90, 0xd8, 0xab, 0x00, 0x8c, 0xbc, 0xd3, 0x0a, 0xf7, 0xe4, 0x58, 0x05, 0xb8, 0xb3, 0x45, 0x06,
    0xd0, 0x2c, 0x1e, 0x8f, 0xca, 0x3f, 0x0f, 0x02, 0xc1, 0xaf, 0xbd, 0x03, 0x01, 0x13, 0x8a, 0x6b,
    0x3a, 0x91, 0x11, 0x41, 0x4f, 0x67, 0xdc, 0xea, 0x97, 0xf2, 0xcf, 0xce, 0xf0, 0xb4, 0xe6, 0x73,
    0x96, 0xac, 0x74, 0x22, 0xe7, 0xad, 0x35, 0x85, 0xe2, 0xf9, 0x37, 0xe8, 0x1c, 0x75, 0xdf, 0x6e,
    0x47, 0xf1, 0x1a, 0x71, 0x1d, 0x29, 0xc5, 0x89, 0x6f, 0xb7, 0x62, 0x0e, 0xaa, 0x18, 0xbe, 0x1b,
    0xfc, 0x56, 0x3e, 0x4b, 0xc6, 0xd2, 0x79, 0x20, 0x9a, 0xdb, 0xc0, 0xfe, 0x78, 0xcd, 0x5a, 0xf4,
    0x1f, 0xdd, 0xa8, 0x33, 0x88, 0x07, 0xc7, 0x31, 0xb1, 0x12, 0x10, 0x59, 0x27, 0x80, 0xec, 0x5f,
    0x60, 0x51, 0x7f, 0xa9, 0x19, 0xb5, 0x4a, 0x0d, 0x2d, 0xe5, 0x7a, 0x9f, 0x93, 0xc9, 0x9c, 0xef,
    0xa0, 0xe0, 0x3b, 0x4d, 0xae, 0x2a, 0xf5, 0xb0, 0xc8, 0xeb, 0xbb, 0x3c, 0x83, 0x53, 0x99, 0x61,
    0x17, 0x2b, 0x04, 0x7e, 0xba, 0x77, 0xd6, 0x26, 0xe1, 0x69, 0x14, 0x63, 0x55, 0x21, 0x0c, 0x7d,
];

const RCON: [u8; 10] = [0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80, 0x1b, 0x36];

struct AesKey {
    rounds: usize,
    round_keys: Vec<[u8; 16]>,
}

impl AesKey {
    fn new(key: &[u8]) -> Result<Self, FormatError> {
        let (nk, rounds) = match key.len() {
            16 => (4usize, 10usize),
            24 => (6usize, 12usize),
            32 => (8usize, 14usize),
            n => return Err(FormatError::Crypto(format!("非法 AES 密钥长度：{n} 字节"))),
        };
        let total_words = 4 * (rounds + 1);
        let mut w = vec![[0u8; 4]; total_words];
        for i in 0..nk {
            w[i] = [key[4 * i], key[4 * i + 1], key[4 * i + 2], key[4 * i + 3]];
        }
        for i in nk..total_words {
            let mut temp = w[i - 1];
            if i % nk == 0 {
                temp = [
                    SBOX[usize::from(temp[1])] ^ RCON[i / nk - 1],
                    SBOX[usize::from(temp[2])],
                    SBOX[usize::from(temp[3])],
                    SBOX[usize::from(temp[0])],
                ];
            } else if nk > 6 && i % nk == 4 {
                temp = [
                    SBOX[usize::from(temp[0])],
                    SBOX[usize::from(temp[1])],
                    SBOX[usize::from(temp[2])],
                    SBOX[usize::from(temp[3])],
                ];
            }
            let prev = w[i - nk];
            w[i] = [
                prev[0] ^ temp[0],
                prev[1] ^ temp[1],
                prev[2] ^ temp[2],
                prev[3] ^ temp[3],
            ];
        }
        let mut round_keys = Vec::with_capacity(rounds + 1);
        for r in 0..=rounds {
            let mut rk = [0u8; 16];
            for c in 0..4 {
                rk[4 * c..4 * c + 4].copy_from_slice(&w[4 * r + c]);
            }
            round_keys.push(rk);
        }
        Ok(Self { rounds, round_keys })
    }

    fn encrypt_block(&self, input: &[u8; 16]) -> [u8; 16] {
        let mut s = *input;
        add_round_key(&mut s, &self.round_keys[0]);
        for r in 1..self.rounds {
            sub_bytes(&mut s);
            shift_rows(&mut s);
            mix_columns(&mut s);
            add_round_key(&mut s, &self.round_keys[r]);
        }
        sub_bytes(&mut s);
        shift_rows(&mut s);
        add_round_key(&mut s, &self.round_keys[self.rounds]);
        s
    }

    fn decrypt_block(&self, input: &[u8; 16]) -> [u8; 16] {
        let mut s = *input;
        add_round_key(&mut s, &self.round_keys[self.rounds]);
        for r in (1..self.rounds).rev() {
            inv_shift_rows(&mut s);
            inv_sub_bytes(&mut s);
            add_round_key(&mut s, &self.round_keys[r]);
            inv_mix_columns(&mut s);
        }
        inv_shift_rows(&mut s);
        inv_sub_bytes(&mut s);
        add_round_key(&mut s, &self.round_keys[0]);
        s
    }
}

fn add_round_key(s: &mut [u8; 16], rk: &[u8; 16]) {
    for i in 0..16 {
        s[i] ^= rk[i];
    }
}

fn sub_bytes(s: &mut [u8; 16]) {
    for b in s.iter_mut() {
        *b = SBOX[usize::from(*b)];
    }
}

fn inv_sub_bytes(s: &mut [u8; 16]) {
    for b in s.iter_mut() {
        *b = INV_SBOX[usize::from(*b)];
    }
}

fn shift_rows(s: &mut [u8; 16]) {
    let t = *s;
    // row 1 shift left 1
    s[1] = t[5];
    s[5] = t[9];
    s[9] = t[13];
    s[13] = t[1];
    // row 2 shift left 2
    s[2] = t[10];
    s[6] = t[14];
    s[10] = t[2];
    s[14] = t[6];
    // row 3 shift left 3
    s[3] = t[15];
    s[7] = t[3];
    s[11] = t[7];
    s[15] = t[11];
}

fn inv_shift_rows(s: &mut [u8; 16]) {
    let t = *s;
    // row 1 shift right 1
    s[1] = t[13];
    s[5] = t[1];
    s[9] = t[5];
    s[13] = t[9];
    // row 2 shift right 2
    s[2] = t[10];
    s[6] = t[14];
    s[10] = t[2];
    s[14] = t[6];
    // row 3 shift right 3
    s[3] = t[7];
    s[7] = t[11];
    s[11] = t[15];
    s[15] = t[3];
}

fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut p = 0u8;
    for _ in 0..8 {
        if (b & 1) != 0 {
            p ^= a;
        }
        let hi = (a & 0x80) != 0;
        a <<= 1;
        if hi {
            a ^= 0x1b;
        }
        b >>= 1;
    }
    p
}

fn mix_columns(s: &mut [u8; 16]) {
    for c in 0..4 {
        let i = 4 * c;
        let (a0, a1, a2, a3) = (s[i], s[i + 1], s[i + 2], s[i + 3]);
        s[i] = gf_mul(a0, 2) ^ gf_mul(a1, 3) ^ a2 ^ a3;
        s[i + 1] = a0 ^ gf_mul(a1, 2) ^ gf_mul(a2, 3) ^ a3;
        s[i + 2] = a0 ^ a1 ^ gf_mul(a2, 2) ^ gf_mul(a3, 3);
        s[i + 3] = gf_mul(a0, 3) ^ a1 ^ a2 ^ gf_mul(a3, 2);
    }
}

fn inv_mix_columns(s: &mut [u8; 16]) {
    for c in 0..4 {
        let i = 4 * c;
        let (a0, a1, a2, a3) = (s[i], s[i + 1], s[i + 2], s[i + 3]);
        s[i] = gf_mul(a0, 14) ^ gf_mul(a1, 11) ^ gf_mul(a2, 13) ^ gf_mul(a3, 9);
        s[i + 1] = gf_mul(a0, 9) ^ gf_mul(a1, 14) ^ gf_mul(a2, 11) ^ gf_mul(a3, 13);
        s[i + 2] = gf_mul(a0, 13) ^ gf_mul(a1, 9) ^ gf_mul(a2, 14) ^ gf_mul(a3, 11);
        s[i + 3] = gf_mul(a0, 11) ^ gf_mul(a1, 13) ^ gf_mul(a2, 9) ^ gf_mul(a3, 14);
    }
}

fn aes_cbc_encrypt(key: &[u8], iv: &[u8; 16], plaintext: &[u8]) -> Result<Vec<u8>, FormatError> {
    let aes = AesKey::new(key)?;
    let pad_len = 16 - (plaintext.len() % 16);
    let mut padded = Vec::with_capacity(plaintext.len() + pad_len);
    padded.extend_from_slice(plaintext);
    padded.resize(plaintext.len() + pad_len, pad_len as u8);

    let mut out = Vec::with_capacity(padded.len());
    let mut prev = *iv;
    for chunk in padded.as_chunks::<16>().0 {
        let mut block = [0u8; 16];
        for i in 0..16 {
            block[i] = chunk[i] ^ prev[i];
        }
        let enc = aes.encrypt_block(&block);
        out.extend_from_slice(&enc);
        prev = enc;
    }
    Ok(out)
}

fn aes_cbc_decrypt(key: &[u8], iv: &[u8; 16], ciphertext: &[u8]) -> Result<Vec<u8>, FormatError> {
    if ciphertext.is_empty() || !ciphertext.len().is_multiple_of(16) {
        return Err(FormatError::Crypto("密码错误或密文长度不合法".into()));
    }
    let aes = AesKey::new(key)?;
    let mut out = Vec::with_capacity(ciphertext.len());
    let mut prev = *iv;
    for chunk in ciphertext.as_chunks::<16>().0 {
        let mut dec = aes.decrypt_block(chunk);
        for i in 0..16 {
            dec[i] ^= prev[i];
        }
        out.extend_from_slice(&dec);
        prev = *chunk;
    }
    let pad = *out
        .last()
        .ok_or_else(|| FormatError::Crypto("密码错误或密文为空".into()))?;
    let pad_usize = usize::from(pad);
    if pad_usize == 0 || pad_usize > 16 || pad_usize > out.len() {
        return Err(FormatError::Crypto("密码错误或密文已损坏".into()));
    }
    let split = out.len() - pad_usize;
    let mut diff = 0u8;
    for &b in &out[split..] {
        diff |= b ^ pad;
    }
    if diff != 0 {
        return Err(FormatError::Crypto("密码错误或密文已损坏".into()));
    }
    out.truncate(split);
    Ok(out)
}

// ---- RFC-4648 Base64 ----

const B64_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64_encode(input: &[u8]) -> String {
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 {
            u32::from(chunk[1])
        } else {
            0
        };
        let b2 = if chunk.len() > 2 {
            u32::from(chunk[2])
        } else {
            0
        };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64_TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(B64_TABLE[((n >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(B64_TABLE[((n >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(B64_TABLE[(n & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn base64_decode(input: &str) -> Result<Vec<u8>, FormatError> {
    let clean: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if !clean.len().is_multiple_of(4) {
        return Err(FormatError::Crypto("Base64 长度不合法".into()));
    }
    let val = |b: u8| -> Result<u8, FormatError> {
        match b {
            b'A'..=b'Z' => Ok(b - b'A'),
            b'a'..=b'z' => Ok(b - b'a' + 26),
            b'0'..=b'9' => Ok(b - b'0' + 52),
            b'+' => Ok(62),
            b'/' => Ok(63),
            _ => Err(FormatError::Crypto("Base64 包含非法字符".into())),
        }
    };
    let mut out = Vec::with_capacity(clean.len() / 4 * 3);
    for chunk in clean.as_chunks::<4>().0 {
        let v0 = u32::from(val(chunk[0])?);
        let v1 = u32::from(val(chunk[1])?);
        let pad2 = chunk[2] == b'=';
        let pad3 = chunk[3] == b'=';
        let v2 = if pad2 { 0 } else { u32::from(val(chunk[2])?) };
        let v3 = if pad3 { 0 } else { u32::from(val(chunk[3])?) };
        let n = (v0 << 18) | (v1 << 12) | (v2 << 6) | v3;
        out.push(((n >> 16) & 0xff) as u8);
        if !pad2 {
            out.push(((n >> 8) & 0xff) as u8);
        }
        if !pad3 {
            out.push((n & 0xff) as u8);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fips_197_aes_128_and_256_vectors() {
        // FIPS-197 Appendix B: AES-128
        let key128 = [
            0x2b, 0x7e, 0x15, 0x16, 0x28, 0xae, 0xd2, 0xa6, 0xab, 0xf7, 0x15, 0x88, 0x09, 0xcf,
            0x4f, 0x3c,
        ];
        let pt = [
            0x32, 0x43, 0xf6, 0xa8, 0x88, 0x5a, 0x30, 0x8d, 0x31, 0x31, 0x98, 0xa2, 0xe0, 0x37,
            0x07, 0x34,
        ];
        let expected = [
            0x39, 0x25, 0x84, 0x1d, 0x02, 0xdc, 0x09, 0xfb, 0xdc, 0x11, 0x85, 0x97, 0x19, 0x6a,
            0x0b, 0x32,
        ];
        let aes = AesKey::new(&key128).ok();
        assert!(aes.is_some());
        if let Some(aes) = aes {
            let ct = aes.encrypt_block(&pt);
            assert_eq!(ct, expected);
            assert_eq!(aes.decrypt_block(&ct), pt);
        }

        // FIPS-197 Appendix C.3: AES-256
        let key256: [u8; 32] = std::array::from_fn(|i| i as u8);
        let pt256: [u8; 16] = [
            0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd,
            0xee, 0xff,
        ];
        let expected256: [u8; 16] = [
            0x8e, 0xa2, 0xb7, 0xca, 0x51, 0x67, 0x45, 0xbf, 0xea, 0xfc, 0x49, 0x90, 0x4b, 0x49,
            0x60, 0x89,
        ];
        if let Ok(aes256) = AesKey::new(&key256) {
            let ct = aes256.encrypt_block(&pt256);
            assert_eq!(ct, expected256);
            assert_eq!(aes256.decrypt_block(&ct), pt256);
        } else {
            unreachable!();
        }
    }

    #[test]
    fn rfc_4231_hmac_sha512_and_entry_roundtrip() {
        // RFC 4231 Test Case 2: key = "Jefe", data = "what do ya want for nothing?"
        let mac = hmac_sha512(b"Jefe", b"what do ya want for nothing?");
        assert_eq!(&mac[..8], &[0x16, 0x4b, 0x7a, 0x7b, 0xfc, 0xf8, 0x19, 0xe2]);

        let plaintext = br#"[{"id":"s1","rootTopic":{"id":"r1","title":"top secret"}}]"#;
        let enc = encrypt_entry(plaintext, "correct-horse-battery-staple");
        assert!(enc.is_ok());
        if let Ok((ct, meta)) = enc {
            assert_ne!(ct, plaintext);
            assert!(!String::from_utf8_lossy(&ct).contains("top secret"));
            let dec = decrypt_entry(&ct, &meta, "correct-horse-battery-staple");
            assert_eq!(dec.ok().as_deref(), Some(plaintext.as_slice()));
            assert!(decrypt_entry(&ct, &meta, "wrong-password").is_err());
        }
    }
}
