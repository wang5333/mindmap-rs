use crate::{FormatError, json, read, write};
use mm_model::Document;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

pub(crate) const CONTENT_JSON: &str = "content.json";
const CONTENT_XML: &str = "content.xml";
const MANIFEST_JSON: &str = "manifest.json";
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

    let mut diagnostics = Vec::new();
    let mut document = None;
    let (generation, access) = if has(CONTENT_JSON) {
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
            generation,
            access,
        },
        document,
        diagnostics,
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
            generation: Generation::Json,
            access: Access::Editable,
        }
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

    /// 读出某个条目解压后的内容（优先返回尚未落盘的暂存资源）。
    pub fn entry_bytes(&self, name: &str) -> Result<Option<Vec<u8>>, FormatError> {
        if let Some(staged) = self.staged.get(name) {
            return Ok(Some(staged.clone()));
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

    /// 把文档写成新的文件包。重写 `content.json`，写入新增暂存资源并同步更新 `manifest.json`，
    /// 其余未改动条目直接复制原始压缩数据。
    pub fn write(&self, doc: &Document) -> Result<Vec<u8>, FormatError> {
        if let Access::ReadOnly(reason) = &self.access {
            return Err(FormatError::ReadOnly(reason.clone()));
        }
        let content = write::content_json(doc)?;
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        let mut out = ZipWriter::new(Cursor::new(Vec::new()));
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
