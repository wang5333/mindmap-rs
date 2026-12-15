use crate::{FormatError, json, read, write};
use mm_model::Document;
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
            generation: Generation::Json,
            access: Access::Editable,
        }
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

    /// 读出某个条目解压后的内容。
    pub fn entry_bytes(&self, name: &str) -> Result<Option<Vec<u8>>, FormatError> {
        let Some(source) = self.source.as_deref() else {
            return Ok(None);
        };
        if !self.entries.iter().any(|e| e.name == name) {
            return Ok(None);
        }
        let mut archive = ZipArchive::new(Cursor::new(source))?;
        read_entry(&mut archive, name).map(Some)
    }

    /// 把文档写成新的文件包。只重写 `content.json`，其余条目复制原始压缩数据。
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
                for i in 0..archive.len() {
                    let file = archive.by_index_raw(i)?;
                    if file.name() == CONTENT_JSON {
                        drop(file);
                        out.start_file(CONTENT_JSON, options)?;
                        out.write_all(&content)?;
                    } else {
                        out.raw_copy_file(file)?;
                    }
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
                out.start_file(MANIFEST_JSON, options)?;
                out.write_all(br#"{"file-entries":{"content.json":{},"metadata.json":{}}}"#)?;
            }
        }
        Ok(out.finish()?.into_inner())
    }
}
