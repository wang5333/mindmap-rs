use crate::{FormatError, crypto, json, read, write};
use mm_model::Document;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

pub(crate) const CONTENT_JSON: &str = "content.json";
const CONTENT_XML: &str = "content.xml";
const MANIFEST_JSON: &str = "manifest.json";
const THUMBNAIL_PNG: &str = "Thumbnails/thumbnail.png";
const MAX_ENTRIES: usize = 20_000;
const MAX_CONTENT_BYTES: u64 = 1 << 30;

/// 文件属于哪一代格式。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Generation {
    /// 以 `content.json` 为主数据。
    Json,
    /// 只有 `content.xml` 的早期格式。
    LegacyXml,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Access {
    Editable,
    /// 只能查看和原样另存。
    ReadOnly(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryInfo {
    pub name: String,
    pub size: u64,
    pub compressed_size: u64,
    pub crc32: u32,
}

/// 打开文件时发现的、用户应该知道的情况。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub code: &'static str,
    pub message: String,
}

/// 一个 `.xmind` 文件包。持有原始字节，写回时未改动的条目直接复制。
#[derive(Clone, Debug)]
pub struct Package {
    source: Option<Vec<u8>>,
    entries: Vec<EntryInfo>,
    staged: BTreeMap<String, Vec<u8>>,
    /// 打开加密包时解密出的非 content.json 条目明文（例如 resources/...、metadata.json）。
    decrypted: BTreeMap<String, Vec<u8>>,
    encrypted_source: bool,
    password_hint: Option<String>,
    generation: Generation,
    access: Access,
}

pub struct Opened {
    pub package: Package,
    /// 看不懂内容时为 `None`，这时文件只能原样另存。
    pub document: Option<Document>,
    pub diagnostics: Vec<Diagnostic>,
}

/// 打开一个文件包。只有连 ZIP 目录都读不出来时才报错，
/// 其余看不懂的情况一律只读打开。
pub fn open(bytes: Vec<u8>) -> Result<Opened, FormatError> {
    let mut archive = ZipArchive::new(Cursor::new(bytes.as_slice()))
        .map_err(|e| FormatError::NotZip(e.to_string()))?;
    if archive.len() > MAX_ENTRIES {
        return Err(FormatError::TooManyEntries(archive.len()));
    }
    let mut entries = Vec::with_capacity(archive.len());
    for i in 0..archive.len() {
        let file = archive.by_index_raw(i)?;
        entries.push(EntryInfo {
            name: file.name().to_string(),
            size: file.size(),
            compressed_size: file.compressed_size(),
            crc32: file.crc32(),
        });
    }
    let has = |name: &str| entries.iter().any(|e| e.name == name);
    let manifest_meta = if has(MANIFEST_JSON) {
        read_entry(&mut archive, MANIFEST_JSON)
            .ok()
            .and_then(|raw| parse_manifest_meta(&raw))
    } else {
        None
    };
    let is_encrypted_pkg = manifest_meta.as_ref().is_some_and(|m| m.is_encrypted);
    let password_hint = manifest_meta.as_ref().and_then(|m| m.password_hint.clone());

    let mut diagnostics = Vec::new();
    let mut document = None;
    let (generation, access) = if is_encrypted_pkg {
        (
            Generation::Json,
            Access::ReadOnly("文件已加密保护，请提供密码并通过 file.openEncrypted 打开".into()),
        )
    } else if has(CONTENT_JSON) {
        match load_document(&mut archive, has(MANIFEST_JSON)) {
            Ok(built) => {
                diagnostics = built.diagnostics;
                document = Some(built.doc);
                let access = match built.blockers.is_empty() {
                    true => Access::Editable,
                    false => Access::ReadOnly(built.blockers.join("；")),
                };
                (Generation::Json, access)
            }
            Err(reason) => (Generation::Unknown, Access::ReadOnly(reason)),
        }
    } else if has(CONTENT_XML) {
        (
            Generation::LegacyXml,
            Access::ReadOnly("早期 XML 格式，目前只支持原样另存".into()),
        )
    } else {
        (
            Generation::Unknown,
            Access::ReadOnly("文件包里没有 content.json".into()),
        )
    };
    drop(archive);

    Ok(Opened {
        package: Package {
            source: Some(bytes),
            entries,
            staged: BTreeMap::new(),
            decrypted: BTreeMap::new(),
            encrypted_source: is_encrypted_pkg,
            password_hint,
            generation,
            access,
        },
        document,
        diagnostics,
    })
}

/// 使用指定密码打开并解密受密码保护的 `.xmind` 文件包（兼容原版 AES-CBC + PBKDF2-HMAC-SHA512）。
/// 若文件未加密则按普通方式打开。密码错误、填充错误或解密后非有效 JSON 一律返回 `FormatError::Crypto`。
pub fn open_with_password(bytes: Vec<u8>, password: &str) -> Result<Opened, FormatError> {
    let mut archive = ZipArchive::new(Cursor::new(bytes.as_slice()))
        .map_err(|e| FormatError::NotZip(e.to_string()))?;
    if archive.len() > MAX_ENTRIES {
        return Err(FormatError::TooManyEntries(archive.len()));
    }
    let mut entries = Vec::with_capacity(archive.len());
    for i in 0..archive.len() {
        let file = archive.by_index_raw(i)?;
        entries.push(EntryInfo {
            name: file.name().to_string(),
            size: file.size(),
            compressed_size: file.compressed_size(),
            crc32: file.crc32(),
        });
    }
    let has = |name: &str| entries.iter().any(|e| e.name == name);
    let manifest_meta = if has(MANIFEST_JSON) {
        let raw = read_entry(&mut archive, MANIFEST_JSON)?;
        parse_manifest_meta(&raw)
    } else {
        None
    };

    let Some(meta) = manifest_meta.filter(|m| m.is_encrypted) else {
        drop(archive);
        return open(bytes);
    };

    if !has(CONTENT_JSON) {
        return Err(FormatError::Crypto("加密文件包缺少 content.json".into()));
    }
    let raw_content = read_entry(&mut archive, CONTENT_JSON)?;
    let plain_content = match meta.encrypted_entries.get(CONTENT_JSON) {
        Some(enc_data) => crypto::decrypt_entry(&raw_content, enc_data, password)?,
        None => raw_content,
    };
    let value = json::parse(&plain_content).map_err(|e| match e {
        FormatError::TooDeep { depth, max } => FormatError::TooDeep { depth, max },
        _ => FormatError::Crypto("密码错误或文件内容已损坏".into()),
    })?;
    let built = read::build(value)
        .map_err(|reason| FormatError::Crypto(format!("解密后无法解析导图结构：{reason}")))?;

    let mut decrypted = BTreeMap::new();
    for (name, enc_data) in &meta.encrypted_entries {
        if name == CONTENT_JSON || !has(name) {
            continue;
        }
        let cipher = read_entry(&mut archive, name)?;
        let plain = crypto::decrypt_entry(&cipher, enc_data, password)?;
        decrypted.insert(name.clone(), plain);
    }
    drop(archive);

    let access = match built.blockers.is_empty() {
        true => Access::Editable,
        false => Access::ReadOnly(built.blockers.join("；")),
    };
    Ok(Opened {
        package: Package {
            source: Some(bytes),
            entries,
            staged: BTreeMap::new(),
            decrypted,
            encrypted_source: true,
            password_hint: meta.password_hint,
            generation: Generation::Json,
            access,
        },
        document: Some(built.doc),
        diagnostics: built.diagnostics,
    })
}

struct ManifestMeta {
    is_encrypted: bool,
    password_hint: Option<String>,
    encrypted_entries: BTreeMap<String, serde_json::Value>,
}

fn parse_manifest_meta(raw: &[u8]) -> Option<ManifestMeta> {
    let root = serde_json::from_slice::<serde_json::Value>(raw).ok()?;
    let password_hint = root
        .get("password-hint")
        .or_else(|| root.pointer("/file-entries/content.json/encryption-data/password-hint"))
        .and_then(serde_json::Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let mut encrypted_entries = BTreeMap::new();
    if let Some(entries) = root
        .get("file-entries")
        .and_then(serde_json::Value::as_object)
    {
        for (name, val) in entries {
            if let Some(enc) = val.get("encryption-data")
                && enc.is_object()
            {
                encrypted_entries.insert(name.clone(), enc.clone());
            }
        }
    }
    let is_encrypted = !encrypted_entries.is_empty();
    Some(ManifestMeta {
        is_encrypted,
        password_hint,
        encrypted_entries,
    })
}

/// 读出并解析 `content.json`。失败时返回给用户看的原因。
fn load_document(
    archive: &mut ZipArchive<Cursor<&[u8]>>,
    has_manifest: bool,
) -> Result<read::Built, String> {
    let bytes = read_entry(archive, CONTENT_JSON).map_err(|e| e.to_string())?;
    let value = match json::parse(&bytes) {
        Ok(value) => value,
        Err(FormatError::TooDeep { depth, max }) => {
            return Err(format!("内容嵌套 {depth} 层，超过上限 {max} 层"));
        }
        Err(e) => {
            // 推测：有密码的文件会在清单里登记加密信息，内容本身不再是 JSON。
            // 这一判断来自公开资料，还没有用原版生成的加密样本验证。
            let protected = has_manifest
                && read_entry(archive, MANIFEST_JSON)
                    .is_ok_and(|m| String::from_utf8_lossy(&m).contains("encryption-data"));
            return Err(match protected {
                true => "文件可能有密码保护，暂不支持打开".into(),
                false => format!("content.json 无法解析（{e}）"),
            });
        }
    };
    read::build(value)
}

fn read_entry(archive: &mut ZipArchive<Cursor<&[u8]>>, name: &str) -> Result<Vec<u8>, FormatError> {
    let file = archive.by_name(name)?;
    if file.size() > MAX_CONTENT_BYTES {
        return Err(FormatError::TooLarge {
            name: name.into(),
            limit: MAX_CONTENT_BYTES,
        });
    }
    let mut bytes = Vec::with_capacity(usize::try_from(file.size()).unwrap_or(0));
    // 条目头里的大小可以伪造，读取时再限一次。
    file.take(MAX_CONTENT_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_CONTENT_BYTES {
        return Err(FormatError::TooLarge {
            name: name.into(),
            limit: MAX_CONTENT_BYTES,
        });
    }
    Ok(bytes)
}

impl Package {
    /// 新文档的空包。写出的三个条目沿用常见的现代文件布局，尚未用原版确认能打开。
    pub fn blank() -> Self {
        Self {
            source: None,
            entries: Vec::new(),
            staged: BTreeMap::new(),
            decrypted: BTreeMap::new(),
            encrypted_source: false,
            password_hint: None,
            generation: Generation::Json,
            access: Access::Editable,
        }
    }

    /// 打开时的源文件包是否带有 `encryption-data` 真实加密。
    pub fn is_encrypted(&self) -> bool {
        self.encrypted_source
    }

    /// 从 `manifest.json` 读出的密码提示。
    pub fn password_hint(&self) -> Option<&str> {
        self.password_hint.as_deref()
    }

    /// 将真实资源字节暂存到文件包 `resources/` 下，返回 `(条目路径, xap:URI)`。
    /// 条目名由内容 SHA-256 前缀与净化后的文件名组成，防止冲突并保留可读后缀。
    pub fn stage_resource(&mut self, bytes: Vec<u8>, hint_name: Option<&str>) -> (String, String) {
        let digest = Sha256::digest(&bytes);
        let mut prefix = String::with_capacity(16);
        for b in &digest[..8] {
            let _ = std::fmt::Write::write_fmt(&mut prefix, format_args!("{b:02x}"));
        }
        let clean = hint_name
            .map(sanitize_resource_filename)
            .filter(|s| !s.is_empty());
        let filename = match clean {
            Some(name) => format!("{prefix}_{name}"),
            None => {
                let mut full = String::with_capacity(64);
                for b in &digest {
                    let _ = std::fmt::Write::write_fmt(&mut full, format_args!("{b:02x}"));
                }
                full
            }
        };
        let entry_path = format!("resources/{filename}");
        self.staged.insert(entry_path.clone(), bytes);
        let uri = format!("xap:{entry_path}");
        (entry_path, uri)
    }

    /// 显式暂存一条 `resources/` 下的包内资源（用于合并文件迁移既有资源等场景）。
    pub fn stage_entry(&mut self, entry_path: String, bytes: Vec<u8>) -> Result<(), FormatError> {
        let Some(name) = entry_path.strip_prefix("resources/") else {
            return Err(FormatError::ReadOnly(format!(
                "非法资源条目路径（必须位于 resources/ 下）：{entry_path}"
            )));
        };
        if matches!(name, "" | "." | "..")
            || name.contains(['/', '\\'])
            || name.chars().any(char::is_control)
        {
            return Err(FormatError::ReadOnly(format!(
                "非法资源文件名：{entry_path}"
            )));
        }
        self.staged.insert(entry_path, bytes);
        Ok(())
    }

    /// 是否存在尚未落盘的暂存资源条目。
    pub fn has_staged(&self) -> bool {
        !self.staged.is_empty()
    }

    pub fn generation(&self) -> Generation {
        self.generation
    }

    pub fn access(&self) -> &Access {
        &self.access
    }

    pub fn entries(&self) -> &[EntryInfo] {
        &self.entries
    }

    /// 打开时的原始字节。没有改动的文档另存时直接写这份数据。
    pub fn source(&self) -> Option<&[u8]> {
        self.source.as_deref()
    }

    /// 读出某个条目解压后的内容（优先返回暂存资源，其次已解密条目，最后原始未加密条目）。
    pub fn entry_bytes(&self, name: &str) -> Result<Option<Vec<u8>>, FormatError> {
        if let Some(staged) = self.staged.get(name) {
            return Ok(Some(staged.clone()));
        }
        if let Some(plain) = self.decrypted.get(name) {
            return Ok(Some(plain.clone()));
        }
        let Some(source) = self.source.as_deref() else {
            return Ok(None);
        };
        if !self.entries.iter().any(|e| e.name == name) {
            return Ok(None);
        }
        let mut archive = ZipArchive::new(Cursor::new(source))?;
        read_entry(&mut archive, name).map(Some)
    }

    /// 把文档写成未加密的文件包。若原包是加密包（例如刚移除密码），会把所有已解密条目写为明文并清除 `encryption-data`。
    pub fn write(&self, doc: &Document) -> Result<Vec<u8>, FormatError> {
        if let Access::ReadOnly(reason) = &self.access {
            return Err(FormatError::ReadOnly(reason.clone()));
        }
        let content = write::content_json(doc)?;
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        let mut out = ZipWriter::new(Cursor::new(Vec::new()));
        if self.encrypted_source {
            let mut written_entries = Vec::new();
            out.start_file(CONTENT_JSON, options)?;
            out.write_all(&content)?;
            written_entries.push(CONTENT_JSON.to_string());

            let meta_bytes = self
                .decrypted
                .get("metadata.json")
                .cloned()
                .unwrap_or_else(|| {
                    format!(
                        r#"{{"creator":{{"name":"mindmap-rs","version":"{}"}}}}"#,
                        env!("CARGO_PKG_VERSION")
                    )
                    .into_bytes()
                });
            out.start_file("metadata.json", options)?;
            out.write_all(&meta_bytes)?;
            written_entries.push("metadata.json".to_string());

            for (name, bytes) in &self.decrypted {
                if name == CONTENT_JSON
                    || name == "metadata.json"
                    || name == MANIFEST_JSON
                    || self.staged.contains_key(name)
                {
                    continue;
                }
                out.start_file(name, options)?;
                out.write_all(bytes)?;
                written_entries.push(name.clone());
            }
            for (name, bytes) in &self.staged {
                out.start_file(name, options)?;
                out.write_all(bytes)?;
            }
            let manifest = build_manifest_bytes(&written_entries, &self.staged);
            out.start_file(MANIFEST_JSON, options)?;
            out.write_all(&manifest)?;
            return Ok(out.finish()?.into_inner());
        }
        match self.source.as_deref() {
            Some(source) => {
                let mut archive = ZipArchive::new(Cursor::new(source))?;
                let mut saw_manifest = false;
                let mut existing_names = Vec::with_capacity(archive.len());
                for i in 0..archive.len() {
                    let file = archive.by_index_raw(i)?;
                    let name = file.name().to_string();
                    existing_names.push(name.clone());
                    if name == CONTENT_JSON {
                        drop(file);
                        out.start_file(CONTENT_JSON, options)?;
                        out.write_all(&content)?;
                    } else if name == MANIFEST_JSON {
                        saw_manifest = true;
                        if self.staged.is_empty() {
                            out.raw_copy_file(file)?;
                        } else {
                            drop(file);
                            let raw_manifest = read_entry(&mut archive, MANIFEST_JSON)?;
                            let updated = update_manifest_bytes(&raw_manifest, &self.staged);
                            out.start_file(MANIFEST_JSON, options)?;
                            out.write_all(&updated)?;
                        }
                    } else if self.staged.contains_key(&name) {
                        drop(file);
                    } else {
                        out.raw_copy_file(file)?;
                    }
                }
                for (name, bytes) in &self.staged {
                    out.start_file(name, options)?;
                    out.write_all(bytes)?;
                }
                if !saw_manifest && !self.staged.is_empty() {
                    let manifest = build_manifest_bytes(&existing_names, &self.staged);
                    out.start_file(MANIFEST_JSON, options)?;
                    out.write_all(&manifest)?;
                }
            }
            None => {
                out.start_file(CONTENT_JSON, options)?;
                out.write_all(&content)?;
                out.start_file("metadata.json", options)?;
                out.write_all(
                    format!(
                        r#"{{"creator":{{"name":"mindmap-rs","version":"{}"}}}}"#,
                        env!("CARGO_PKG_VERSION")
                    )
                    .as_bytes(),
                )?;
                for (name, bytes) in &self.staged {
                    out.start_file(name, options)?;
                    out.write_all(bytes)?;
                }
                let base = [CONTENT_JSON.to_string(), "metadata.json".to_string()];
                let manifest = build_manifest_bytes(&base, &self.staged);
                out.start_file(MANIFEST_JSON, options)?;
                out.write_all(&manifest)?;
            }
        }
        Ok(out.finish()?.into_inner())
    }

    /// 把文档加密写为兼容原版 Xmind 27.01 的 `.xmind` 文件包（AES-128-CBC + PBKDF2-HMAC-SHA512）。
    /// `content.json`、`metadata.json` 及所有包内资源逐条用独立随机 salt/iv 加密，
    /// `manifest.json` 登记每个条目的 `encryption-data` 及可选 `password-hint`；跳过未加密旧缩略图以防泄露。
    pub fn write_encrypted(
        &self,
        doc: &Document,
        password: &str,
        password_hint: Option<&str>,
    ) -> Result<Vec<u8>, FormatError> {
        if let Access::ReadOnly(reason) = &self.access {
            return Err(FormatError::ReadOnly(reason.clone()));
        }
        if password.is_empty() {
            return Err(FormatError::Crypto("加密密码不能为空".into()));
        }
        let content = write::content_json(doc)?;
        let mut plain_entries: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        let mut passthrough_entries: BTreeMap<String, Vec<u8>> = BTreeMap::new();

        // 收集原包条目（如果是加密源包则取 decrypted，否则读未加密字节）
        if let Some(source) = self.source.as_deref() {
            let mut archive = ZipArchive::new(Cursor::new(source))?;
            for i in 0..archive.len() {
                let name = archive.by_index_raw(i)?.name().to_string();
                if name == CONTENT_JSON || name == MANIFEST_JSON || name == THUMBNAIL_PNG {
                    continue;
                }
                if name == CONTENT_XML {
                    let raw = read_entry(&mut archive, &name)?;
                    passthrough_entries.insert(name, raw);
                    continue;
                }
                if let Some(plain) = self.decrypted.get(&name) {
                    plain_entries.insert(name, plain.clone());
                } else if !self.encrypted_source {
                    let raw = read_entry(&mut archive, &name)?;
                    plain_entries.insert(name, raw);
                }
            }
        }
        for (name, bytes) in &self.decrypted {
            if name != CONTENT_JSON && name != MANIFEST_JSON && name != THUMBNAIL_PNG {
                plain_entries
                    .entry(name.clone())
                    .or_insert_with(|| bytes.clone());
            }
        }
        plain_entries.insert(CONTENT_JSON.to_string(), content);
        plain_entries
            .entry("metadata.json".to_string())
            .or_insert_with(|| {
                format!(
                    r#"{{"creator":{{"name":"mindmap-rs","version":"{}"}}}}"#,
                    env!("CARGO_PKG_VERSION")
                )
                .into_bytes()
            });
        for (name, bytes) in &self.staged {
            plain_entries.insert(name.clone(), bytes.clone());
        }

        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        let mut out = ZipWriter::new(Cursor::new(Vec::new()));
        let mut file_entries = serde_json::Map::new();

        for (name, plain) in &plain_entries {
            let (cipher, enc_data) = crypto::encrypt_entry(plain, password)?;
            out.start_file(name, options)?;
            out.write_all(&cipher)?;
            file_entries.insert(
                name.clone(),
                serde_json::json!({ "encryption-data": enc_data }),
            );
        }
        for (name, raw) in &passthrough_entries {
            out.start_file(name, options)?;
            out.write_all(raw)?;
        }

        let mut manifest_obj = serde_json::Map::new();
        manifest_obj.insert(
            "file-entries".into(),
            serde_json::Value::Object(file_entries),
        );
        if let Some(hint) = password_hint.map(str::trim).filter(|s| !s.is_empty()) {
            manifest_obj.insert("password-hint".into(), serde_json::json!(hint));
        }
        let manifest_bytes = serde_json::to_vec(&serde_json::Value::Object(manifest_obj))?;
        out.start_file(MANIFEST_JSON, options)?;
        out.write_all(&manifest_bytes)?;
        Ok(out.finish()?.into_inner())
    }
}

fn sanitize_resource_filename(raw: &str) -> String {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or(raw).trim();
    let cleaned: String = base
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        })
        .take(120)
        .collect();
    let trimmed = cleaned.trim_matches('.');
    if matches!(trimmed, "" | "." | "..") {
        String::new()
    } else {
        trimmed.to_string()
    }
}

fn build_manifest_bytes(existing: &[String], staged: &BTreeMap<String, Vec<u8>>) -> Vec<u8> {
    let mut file_entries = serde_json::Map::new();
    for name in existing {
        if name != MANIFEST_JSON {
            file_entries.insert(name.clone(), serde_json::json!({}));
        }
    }
    for name in staged.keys() {
        file_entries.insert(name.clone(), serde_json::json!({}));
    }
    let obj = serde_json::json!({ "file-entries": file_entries });
    serde_json::to_vec(&obj)
        .unwrap_or_else(|_| br#"{"file-entries":{"content.json":{},"metadata.json":{}}}"#.to_vec())
}

fn update_manifest_bytes(raw: &[u8], staged: &BTreeMap<String, Vec<u8>>) -> Vec<u8> {
    let mut root = serde_json::from_slice::<serde_json::Value>(raw)
        .ok()
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    let mut file_entries = root
        .get("file-entries")
        .and_then(serde_json::Value::as_object)
        .cloned()
        .unwrap_or_default();
    for name in staged.keys() {
        file_entries
            .entry(name.clone())
            .or_insert_with(|| serde_json::json!({}));
    }
    root.insert(
        "file-entries".into(),
        serde_json::Value::Object(file_entries),
    );
    serde_json::to_vec(&serde_json::Value::Object(root)).unwrap_or_else(|_| raw.to_vec())
}

/// 受损 ZIP 包抢救结果：包含成功解压的条目字节和无法读取的损坏条目说明。
pub struct SalvagedZip {
    pub entries: BTreeMap<String, Vec<u8>>,
    pub failed: Vec<String>,
}

/// 逐条抢救受损 ZIP 包中所有可读条目。
/// 若连 ZIP 目录都打不开则返回 `FormatError::NotZip`。
pub fn salvage_zip_entries(bytes: &[u8]) -> Result<SalvagedZip, FormatError> {
    let mut archive =
        ZipArchive::new(Cursor::new(bytes)).map_err(|e| FormatError::NotZip(e.to_string()))?;
    if archive.len() > MAX_ENTRIES {
        return Err(FormatError::TooManyEntries(archive.len()));
    }
    let mut names = Vec::with_capacity(archive.len());
    for i in 0..archive.len() {
        match archive.by_index_raw(i) {
            Ok(f) => names.push(f.name().to_string()),
            Err(e) => names.push(format!("<corrupt-entry-{i}:{e}>")),
        }
    }
    let mut entries = BTreeMap::new();
    let mut failed = Vec::new();
    for name in names {
        if name.starts_with("<corrupt-entry-") {
            failed.push(name);
            continue;
        }
        match read_entry(&mut archive, &name) {
            Ok(data) => {
                entries.insert(name, data);
            }
            Err(e) => {
                failed.push(format!("{name}（读取失败：{e}）"));
            }
        }
    }
    Ok(SalvagedZip { entries, failed })
}
