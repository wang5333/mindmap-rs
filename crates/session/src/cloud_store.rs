//! 真实持久化云端存储、离线同步队列、自托管 HTTP 同步与跨会话共享仓库。
//!
//! 职责：
//! 1. 将 `.xmind` 完整文件包或上传字节内容寻址（SHA-256）原子落盘到 `<storeDir>/blobs/`，
//!    写入后立即读回核对 SHA-256 与字节长度，确认一致再更新 `<storeDir>/index.json`。
//! 2. 支持自托管 HTTP/HTTPS 同步端点（`endpoint` + `tokenEnv`），通过真实网络请求上传并核对
//!    远端返回的 SHA-256，绝不伪造连接成功。
//! 3. 离线模式下将变更写入 `<storeDir>/queue/` 与 `pendingQueue`，重连时逐项冲刷并校验，
//!    若端点不可达或校验失败则保留队列不丢失。
//! 4. 统一管理持久化云端文件、回收站、多画布拆包、文档版本历史及协作共享状态。

use crate::ai_provider::http_post_json;
use crate::{CommandError, Session, store};
use mm_format_xmind::sha256_hex;
use mm_model::{Document, Topic};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const INDEX_FILE: &str = "index.json";
const CLOUD_STORE_ROOT_PREF: &str = "cloud.storeRoot";
const CLOUD_ENDPOINT_PREF: &str = "cloud.endpoint";
const CLOUD_TOKEN_ENV_PREF: &str = "cloud.tokenEnv";
const MAX_UPLOAD_BYTES: usize = 64 * 1024 * 1024;

static EPHEMERAL_SEQ: AtomicU64 = AtomicU64::new(1);

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// 分配一个仅属于当前 Session 的临时持久化目录（用于未配置外部目录时的单会话真实落盘）。
pub(crate) fn alloc_ephemeral_dir() -> PathBuf {
    let seq = EPHEMERAL_SEQ.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "mm-cloud-ephemeral-{}-{seq}-{}",
        std::process::id(),
        now_ms()
    ))
}

/// 解析当前会话使用的真实持久化仓库目录，必要时自动创建。
///
/// 优先级：
/// 1. 显式传入的 `explicit_dir`（同时记入 `cloud.storeRoot` 偏好）；
/// 2. 偏好 `cloud.storeRoot`；
/// 3. 环境变量 `MINDMAP_CLOUD_ROOT`；
/// 4. 偏好文件路径同级的 `cloud-store` 目录；
/// 5. 当前会话隔离的真实磁盘临时仓库目录（保证任何调用都真实写盘与校验，且测试间零污染）。
pub(crate) fn resolve_store_dir(
    session: &mut Session,
    explicit_dir: Option<&str>,
) -> Result<PathBuf, CommandError> {
    if let Some(raw) = explicit_dir.map(str::trim).filter(|s| !s.is_empty()) {
        let dir = PathBuf::from(raw);
        ensure_store_layout(&dir)?;
        session.set_preference(CLOUD_STORE_ROOT_PREF, json!(dir.display().to_string()))?;
        return Ok(dir);
    }
    if let Some(pref) = session
        .preference(CLOUD_STORE_ROOT_PREF)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let dir = PathBuf::from(pref);
        ensure_store_layout(&dir)?;
        return Ok(dir);
    }
    if let Ok(env_dir) = std::env::var("MINDMAP_CLOUD_ROOT") {
        let trimmed = env_dir.trim();
        if !trimmed.is_empty() {
            let dir = PathBuf::from(trimmed);
            ensure_store_layout(&dir)?;
            return Ok(dir);
        }
    }
    if let Some(prefs_dir) = session.prefs_dir() {
        let dir = prefs_dir.join("cloud-store");
        ensure_store_layout(&dir)?;
        return Ok(dir);
    }
    let dir = session.ensure_ephemeral_cloud_dir();
    ensure_store_layout(&dir)?;
    Ok(dir)
}

/// 只读查找当前已绑定的仓库目录（不会副作用创建目录）。
pub(crate) fn peek_store_dir(session: &Session) -> Option<PathBuf> {
    if let Some(pref) = session
        .preference(CLOUD_STORE_ROOT_PREF)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(PathBuf::from(pref));
    }
    if let Ok(env_dir) = std::env::var("MINDMAP_CLOUD_ROOT") {
        let trimmed = env_dir.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed));
        }
    }
    if let Some(prefs_dir) = session.prefs_dir() {
        return Some(prefs_dir.join("cloud-store"));
    }
    session.ephemeral_cloud_dir().map(Path::to_path_buf)
}

/// 需要跨重启保留的用户数据（最近打开列表等）使用的持久化目录。
/// 与 [`peek_store_dir`] 的关键差别：**绝不回落到会话级临时目录**
/// （`ephemeral_cloud_dir` 进程退出即被删除，写进去等于没写）。
/// 依次为：显式云存储偏好 → `MINDMAP_CLOUD_ROOT` 环境变量 → 偏好目录下 cloud-store。
pub(crate) fn persistent_store_dir(session: &Session) -> Option<PathBuf> {
    if let Some(pref) = session
        .preference(CLOUD_STORE_ROOT_PREF)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(PathBuf::from(pref));
    }
    if let Ok(env_dir) = std::env::var("MINDMAP_CLOUD_ROOT") {
        let trimmed = env_dir.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(trimmed));
        }
    }
    session.prefs_dir().map(|d| d.join("cloud-store"))
}

/// 判断云端后端是否可用（显式配置了可写目录/HTTP 端点，或默认持久化目录可写）。
pub(crate) fn is_cloud_available(session: &Session) -> bool {
    if configured_endpoint(session).is_some() {
        return true;
    }
    if let Some(dir) = peek_store_dir(session) {
        return dir.exists() || dir.parent().is_some_and(Path::exists);
    }
    true
}

pub(crate) fn configured_endpoint(session: &Session) -> Option<String> {
    session
        .preference(CLOUD_ENDPOINT_PREF)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

pub(crate) fn configured_token_env(session: &Session) -> Option<String> {
    session
        .preference(CLOUD_TOKEN_ENV_PREF)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

pub(crate) fn set_http_endpoint(
    session: &mut Session,
    endpoint: Option<&str>,
    token_env: Option<&str>,
) -> Result<(), CommandError> {
    match endpoint.map(str::trim) {
        Some("") => session.set_preference(CLOUD_ENDPOINT_PREF, Value::Null)?,
        Some(ep) => {
            if !ep.starts_with("http://") && !ep.starts_with("https://") {
                return Err(CommandError::BadArgs(
                    "云端 endpoint 必须以 http:// 或 https:// 开头".into(),
                ));
            }
            session.set_preference(CLOUD_ENDPOINT_PREF, json!(ep.trim_end_matches('/')))?;
        }
        None => {}
    }
    if let Some(env_name) = token_env.map(str::trim) {
        if env_name.is_empty() {
            session.set_preference(CLOUD_TOKEN_ENV_PREF, Value::Null)?;
        } else {
            session.set_preference(CLOUD_TOKEN_ENV_PREF, json!(env_name))?;
        }
    }
    Ok(())
}

fn ensure_store_layout(root: &Path) -> Result<(), CommandError> {
    std::fs::create_dir_all(root.join("blobs"))?;
    std::fs::create_dir_all(root.join("queue"))?;
    Ok(())
}

/// 从 `<root>/index.json` 读取仓库索引，不存在时返回默认结构。
pub(crate) fn load_index(root: &Path) -> Result<Map<String, Value>, CommandError> {
    let path = root.join(INDEX_FILE);
    let raw = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(default_index()),
        Err(e) => return Err(e.into()),
    };
    let parsed: Value = serde_json::from_slice(&raw)
        .map_err(|e| CommandError::Io(format!("云端索引文件已损坏（{}）：{e}", path.display())))?;
    let mut map = parsed
        .as_object()
        .cloned()
        .ok_or_else(|| CommandError::Io("云端索引根节点必须是 JSON 对象".into()))?;
    for (k, v) in default_index() {
        map.entry(k).or_insert(v);
    }
    Ok(map)
}

/// 原子写回 `<root>/index.json`（内部写临时文件 + `sync_all` + 读回比对 + rename）。
pub(crate) fn save_index(root: &Path, index: &Map<String, Value>) -> Result<(), CommandError> {
    ensure_store_layout(root)?;
    let bytes = serde_json::to_vec_pretty(&Value::Object(index.clone()))
        .map_err(|e| CommandError::Internal(format!("序列化云端索引失败：{e}")))?;
    store::write_atomic(&root.join(INDEX_FILE), &bytes)?;
    Ok(())
}

fn default_index() -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("schemaVersion".into(), json!(1));
    m.insert("fileSeq".into(), json!(0));
    m.insert("revision".into(), json!(0));
    m.insert("syncStatus".into(), json!("connected"));
    m.insert("folders".into(), json!(["/"]));
    m.insert("files".into(), json!([]));
    m.insert("pendingQueue".into(), json!([]));
    m.insert("versions".into(), json!({}));
    m.insert("shares".into(), json!({}));
    m
}

pub(crate) fn next_seq(index: &mut Map<String, Value>, key: &str) -> u64 {
    let cur = index.get(key).and_then(Value::as_u64).unwrap_or(0);
    let next = cur + 1;
    index.insert(key.into(), json!(next));
    next
}

pub(crate) fn index_files(index: &Map<String, Value>) -> Vec<Value> {
    index
        .get("files")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

pub(crate) fn index_pending_queue(index: &Map<String, Value>) -> Vec<Value> {
    index
        .get("pendingQueue")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// 统计当前仓库中的真实待同步队列条目数。
pub(crate) fn pending_queue_count(session: &Session) -> usize {
    let Some(root) = peek_store_dir(session) else {
        return 0;
    };
    load_index(&root)
        .map(|idx| index_pending_queue(&idx).len())
        .unwrap_or(0)
}

/// 原子写入内容寻址 blob，并读回全量字节校验 SHA-256 与长度完全一致。
pub(crate) fn put_blob_verified(
    root: &Path,
    bytes: &[u8],
) -> Result<(String, PathBuf), CommandError> {
    if bytes.len() > MAX_UPLOAD_BYTES {
        return Err(CommandError::BadArgs(format!(
            "上传内容超过上限（最大 {} MiB，当前 {} 字节）",
            MAX_UPLOAD_BYTES / (1024 * 1024),
            bytes.len()
        )));
    }
    ensure_store_layout(root)?;
    let sha = sha256_hex(bytes);
    let blob_path = root.join("blobs").join(format!("{sha}.bin"));
    let needs_write = match std::fs::read(&blob_path) {
        Ok(existing) => existing.len() != bytes.len() || sha256_hex(&existing) != sha,
        Err(_) => true,
    };
    if needs_write {
        store::write_atomic(&blob_path, bytes)?;
    }
    let verify = std::fs::read(&blob_path)?;
    if verify.len() != bytes.len() || sha256_hex(&verify) != sha {
        return Err(CommandError::Io(
            "云端写入后读回校验失败：SHA-256 或字节数不匹配".into(),
        ));
    }
    Ok((sha, blob_path))
}

/// 读回 blob 并强制校验 SHA-256，缺失或损坏直接报错。
pub(crate) fn get_blob_verified(root: &Path, expected_sha: &str) -> Result<Vec<u8>, CommandError> {
    let blob_path = root.join("blobs").join(format!("{expected_sha}.bin"));
    let bytes = std::fs::read(&blob_path).map_err(|e| {
        CommandError::BadArgs(format!("云端实体文件缺失或不可读（{expected_sha}）：{e}"))
    })?;
    let actual = sha256_hex(&bytes);
    if actual != expected_sha {
        return Err(CommandError::Io(format!(
            "云端实体文件校验失败：期望 SHA-256 {expected_sha}，实际 {actual}"
        )));
    }
    Ok(bytes)
}

/// 校验某个 blob 仍存在且 SHA-256 完好。
pub(crate) fn verify_blob_exists(root: &Path, expected_sha: &str) -> Result<usize, CommandError> {
    let bytes = get_blob_verified(root, expected_sha)?;
    Ok(bytes.len())
}

/// 写入离线队列暂存字节。
pub(crate) fn put_queue_blob(root: &Path, bytes: &[u8]) -> Result<(String, PathBuf), CommandError> {
    ensure_store_layout(root)?;
    let sha = sha256_hex(bytes);
    let path = root.join("queue").join(format!("{sha}.bin"));
    store::write_atomic(&path, bytes)?;
    Ok((sha, path))
}

/// 清理不再被 `files`、`versions`、`pendingQueue`、`shares` 引用的孤儿 blob 文件。
pub(crate) fn gc_unreferenced_blobs(root: &Path, index: &Map<String, Value>) -> usize {
    let mut keep: HashSet<String> = HashSet::new();
    for f in index_files(index) {
        if let Some(sha) = f.get("sha256").and_then(Value::as_str) {
            keep.insert(sha.to_string());
        }
    }
    for q in index_pending_queue(index) {
        if let Some(sha) = q.get("sha256").and_then(Value::as_str) {
            keep.insert(sha.to_string());
        }
    }
    if let Some(versions) = index.get("versions").and_then(Value::as_object) {
        for arr in versions.values().filter_map(Value::as_array) {
            for item in arr {
                if let Some(sha) = item.get("sha256").and_then(Value::as_str) {
                    keep.insert(sha.to_string());
                }
            }
        }
    }
    if let Some(shares) = index.get("shares").and_then(Value::as_object) {
        for item in shares.values() {
            if let Some(sha) = item.get("sha256").and_then(Value::as_str) {
                keep.insert(sha.to_string());
            }
        }
    }
    let mut removed = 0usize;
    if let Ok(entries) = std::fs::read_dir(root.join("blobs")) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) == Some("bin")
                && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
                && !keep.contains(stem)
                && std::fs::remove_file(&path).is_ok()
            {
                removed += 1;
            }
        }
    }
    removed
}

/// 构建 HTTP 认证请求头（仅从环境变量读取令牌，不持久化明文密钥）。
fn auth_headers(token_env: Option<&str>) -> Vec<(String, String)> {
    let mut headers = Vec::new();
    if let Some(env_name) = token_env
        && let Ok(val) = std::env::var(env_name)
    {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            headers.push(("Authorization".into(), format!("Bearer {trimmed}")));
        }
    }
    headers
}

/// 探测自托管 HTTP 云端服务连通性（POST `<endpoint>/health`）。
pub(crate) fn probe_http_endpoint(
    endpoint: &str,
    token_env: Option<&str>,
) -> Result<Value, CommandError> {
    let url = format!("{}/health", endpoint.trim_end_matches('/'));
    let headers = auth_headers(token_env);
    http_post_json(&url, &headers, &json!({ "client": "mindmap-rs" }), 10_000)
}

pub(crate) struct HttpUpload<'a> {
    pub file_id: &'a str,
    pub title: &'a str,
    pub space: &'a str,
    pub folder: &'a str,
    pub bytes: &'a [u8],
    pub expected_sha: &'a str,
}

/// 将字节上传到自托管 HTTP 云端服务并核对远端回执 SHA-256。
pub(crate) fn upload_to_http_endpoint(
    endpoint: &str,
    token_env: Option<&str>,
    req: &HttpUpload<'_>,
) -> Result<Value, CommandError> {
    let url = format!("{}/files/upload", endpoint.trim_end_matches('/'));
    let headers = auth_headers(token_env);
    let body = json!({
        "fileId": req.file_id,
        "title": req.title,
        "space": req.space,
        "folder": req.folder,
        "byteSize": req.bytes.len(),
        "sha256": req.expected_sha,
        "dataBase64": mm_export::base64(req.bytes),
    });
    let resp = http_post_json(&url, &headers, &body, 30_000)?;
    let remote_sha = resp
        .get("sha256")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if remote_sha != req.expected_sha {
        return Err(CommandError::Io(format!(
            "远端云端服务校验不一致：本地 SHA-256={}，远端返回={remote_sha}",
            req.expected_sha
        )));
    }
    Ok(resp)
}

/// 冲刷离线待同步队列：逐条验证字节并落盘（及上传自托管 HTTP 端点），失败则保留未上传项。
pub(crate) fn flush_pending_queue(
    root: &Path,
    index: &mut Map<String, Value>,
    endpoint: Option<&str>,
    token_env: Option<&str>,
) -> Result<usize, CommandError> {
    let queue = index_pending_queue(index);
    if queue.is_empty() {
        return Ok(0);
    }
    if let Some(ep) = endpoint {
        probe_http_endpoint(ep, token_env)?;
    }

    let mut files = index_files(index);
    let mut flushed = 0usize;
    let mut remaining = Vec::new();
    let mut first_err: Option<CommandError> = None;

    for (idx_pos, item) in queue.iter().enumerate() {
        let sha = item
            .get("sha256")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let file_id = item
            .get("fileId")
            .and_then(Value::as_str)
            .unwrap_or("cloud-0");
        let title = item
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("未命名导图");
        let space = item
            .get("space")
            .and_then(Value::as_str)
            .unwrap_or("myWorks");
        let folder = item.get("folder").and_then(Value::as_str).unwrap_or("/");
        let team_id = item.get("teamId").cloned().unwrap_or(Value::Null);
        let sheet_count = item.get("sheetCount").and_then(Value::as_u64).unwrap_or(1);
        let topic_count = item.get("topicCount").and_then(Value::as_u64).unwrap_or(1);
        let source = item
            .get("source")
            .and_then(Value::as_str)
            .unwrap_or("saveToCloud");

        let queue_path = root.join("queue").join(format!("{sha}.bin"));
        let bytes = match std::fs::read(&queue_path) {
            Ok(b) if sha256_hex(&b) == sha => b,
            Ok(_) => {
                first_err = Some(CommandError::Io(format!("离线队列文件 {sha} 校验损坏")));
                remaining.extend_from_slice(&queue[idx_pos..]);
                break;
            }
            Err(e) => {
                first_err = Some(CommandError::Io(format!(
                    "读取离线队列文件 {sha} 失败：{e}"
                )));
                remaining.extend_from_slice(&queue[idx_pos..]);
                break;
            }
        };

        if let Some(ep) = endpoint
            && let Err(e) = upload_to_http_endpoint(
                ep,
                token_env,
                &HttpUpload {
                    file_id,
                    title,
                    space,
                    folder,
                    bytes: &bytes,
                    expected_sha: sha,
                },
            )
        {
            first_err = Some(e);
            remaining.extend_from_slice(&queue[idx_pos..]);
            break;
        }

        let (stored_sha, blob_path) = match put_blob_verified(root, &bytes) {
            Ok(pair) => pair,
            Err(e) => {
                first_err = Some(e);
                remaining.extend_from_slice(&queue[idx_pos..]);
                break;
            }
        };
        let rev = next_seq(index, "revision");
        let existing_idx = files
            .iter()
            .position(|f| f.get("id").and_then(Value::as_str) == Some(file_id));
        if let Some(pos) = existing_idx {
            if let Some(obj) = files[pos].as_object_mut() {
                obj.insert("title".into(), json!(title));
                obj.insert("space".into(), json!(space));
                obj.insert("folder".into(), json!(folder));
                obj.insert("teamId".into(), team_id);
                obj.insert("sheetCount".into(), json!(sheet_count));
                obj.insert("topicCount".into(), json!(topic_count));
                obj.insert("byteSize".into(), json!(bytes.len()));
                obj.insert("sha256".into(), json!(stored_sha));
                obj.insert("blobPath".into(), json!(blob_path.display().to_string()));
                obj.insert("revision".into(), json!(rev));
                obj.insert("synced".into(), json!(true));
                obj.insert("updatedAtMs".into(), json!(now_ms()));
            }
        } else {
            files.push(json!({
                "id": file_id,
                "title": title,
                "space": space,
                "folder": folder,
                "teamId": team_id,
                "sheetCount": sheet_count,
                "topicCount": topic_count,
                "byteSize": bytes.len(),
                "sha256": stored_sha,
                "blobPath": blob_path.display().to_string(),
                "starred": false,
                "trashed": false,
                "revision": rev,
                "source": source,
                "synced": true,
                "updatedAtMs": now_ms(),
            }));
        }
        let _ = std::fs::remove_file(&queue_path);
        flushed += 1;
    }

    index.insert("files".into(), json!(files));
    index.insert("pendingQueue".into(), json!(remaining));
    save_index(root, index)?;

    if let Some(err) = first_err {
        return Err(err);
    }
    Ok(flushed)
}

/// 将当前会话序列化为完整的 `.xmind` ZIP 字节流（含已暂存附件与加密保护）。
pub(crate) fn serialize_session_package(session: &Session) -> Result<Vec<u8>, CommandError> {
    if !session.is_readable() {
        return session
            .package()
            .source()
            .map(<[u8]>::to_vec)
            .ok_or_else(|| CommandError::BadArgs("当前只读文件没有原始字节可序列化".into()));
    }
    if let Some((pw, hint)) = session.active_encryption() {
        Ok(session
            .package()
            .write_encrypted(session.doc(), &pw, hint.as_deref())?)
    } else {
        Ok(session.package().write(session.doc())?)
    }
}

/// 将当前文档中指定的画布下标列表切分为独立 `.xmind` 包，完整保留层级、样式、关系线与包内资源。
pub(crate) fn extract_sheets_package(
    session: &Session,
    sheet_indices: &[usize],
) -> Result<(Vec<u8>, usize), CommandError> {
    if sheet_indices.is_empty() {
        return Err(CommandError::BadArgs("切分画布列表不能为空".into()));
    }
    let src_doc = session.doc();
    let mut out = Document::new();
    let mut topic_count = 0usize;

    for &sheet_idx in sheet_indices {
        let src_sheet = src_doc
            .sheets()
            .get(sheet_idx)
            .ok_or(mm_model::ModelError::NoSuchSheet)?;
        let mut key_map = HashMap::new();
        for old_key in src_doc.walk(src_sheet.root) {
            let orig = src_doc
                .topic(old_key)
                .ok_or(mm_model::ModelError::NoSuchTopic)?;
            let mut copy = Topic::new(orig.id.clone(), orig.title.clone());
            copy.folded = orig.folded;
            copy.structure = orig.structure.clone();
            copy.extra = orig.extra.clone();
            copy.order_locked = orig.order_locked;
            copy.pinned = orig.pinned;
            let new_key = out.alloc(copy)?;
            key_map.insert(old_key, new_key);
            topic_count += 1;
            if let Some(old_parent) = orig.parent() {
                let new_parent = *key_map
                    .get(&old_parent)
                    .ok_or_else(|| CommandError::Internal("切分画布时缺少父主题".into()))?;
                out.link(new_parent, orig.slot().clone(), new_key)?;
            }
        }
        let new_root = *key_map
            .get(&src_sheet.root)
            .ok_or_else(|| CommandError::Internal("切分画布时缺少中心主题".into()))?;
        let mut cloned = src_sheet.clone();
        cloned.root = new_root;
        out.push_sheet(cloned)?;
    }

    let bytes = if let Some((pw, hint)) = session.active_encryption() {
        session
            .package()
            .write_encrypted(&out, &pw, hint.as_deref())?
    } else {
        session.package().write(&out)?
    };
    Ok((bytes, topic_count))
}
