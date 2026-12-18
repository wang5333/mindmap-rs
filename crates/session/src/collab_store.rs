//! 跨会话持久化协作、权限鉴权、实时同步冲突检测、RFC-5322 邮件草稿与静态网页发布托管。
//!
//! 所有状态均持久化至 `cloud_store` 仓库（`<storeDir>/index.json`、`<storeDir>/blobs/`、
//! `<storeDir>/published/<slug>/`、`<storeDir>/emails/`），确保不同用户/会话连接同一目录时
//! 具备真实文档字节传输、邀请确认、角色鉴权、实时版本同步与撤回物理删除。

use crate::cloud_store;
use crate::{CommandError, Session, store};
use mm_format_xmind::sha256_hex;
use mm_model::{Document, Op, Topic, TopicKey};
use serde_json::{Map, Value, json};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

/// 从仓库 `index.json` 中读取指定 `cloudId` 的共享协作房间。
pub(crate) fn load_room(
    root: &Path,
    cloud_id: &str,
) -> Result<Option<Map<String, Value>>, CommandError> {
    let index = cloud_store::load_index(root)?;
    Ok(index
        .get("shares")
        .and_then(Value::as_object)
        .and_then(|m| m.get(cloud_id))
        .and_then(Value::as_object)
        .cloned())
}

/// 原子写回指定 `cloudId` 的共享协作房间至 `<root>/index.json`。
pub(crate) fn save_room(
    root: &Path,
    cloud_id: &str,
    room: Map<String, Value>,
) -> Result<(), CommandError> {
    let mut index = cloud_store::load_index(root)?;
    let mut shares = index
        .get("shares")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    shares.insert(cloud_id.to_string(), Value::Object(room));
    index.insert("shares".into(), Value::Object(shares));
    cloud_store::save_index(root, &index)
}

/// 读取当前协作权限角色；支持 `"owner"` / `"editor"` / `"viewer"`，未在列表或已拒绝返回 `None`。
pub(crate) fn member_role(room: &Map<String, Value>, email: &str) -> Option<(String, String)> {
    let target = email.trim().to_lowercase();
    if room
        .get("owner")
        .and_then(Value::as_str)
        .is_some_and(|o| o.eq_ignore_ascii_case(&target))
    {
        // 如果协作者列表里显式降级或转移了 owner，以协作者列表为准
        if let Some(arr) = room.get("collaborators").and_then(Value::as_array)
            && let Some(entry) = arr.iter().find(|c| {
                c.get("email")
                    .and_then(Value::as_str)
                    .is_some_and(|e| e.eq_ignore_ascii_case(&target))
            })
        {
            let role = entry
                .get("role")
                .and_then(Value::as_str)
                .unwrap_or("owner")
                .to_string();
            let status = entry
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("accepted")
                .to_string();
            return Some((role, status));
        }
        return Some(("owner".to_string(), "accepted".to_string()));
    }
    let arr = room.get("collaborators").and_then(Value::as_array)?;
    let entry = arr.iter().find(|c| {
        c.get("email")
            .and_then(Value::as_str)
            .is_some_and(|e| e.eq_ignore_ascii_case(&target))
    })?;
    let role = entry
        .get("role")
        .and_then(Value::as_str)
        .unwrap_or("viewer")
        .to_string();
    let status = entry
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("invited")
        .to_string();
    Some((role, status))
}

/// 严格校验成员权限：`read`（任意未拒绝成员）、`write`（owner 或 accepted editor）、`admin`（仅 owner）。
pub(crate) fn check_permission(
    room: &Map<String, Value>,
    actor: &str,
    permission: &str,
) -> (bool, Option<String>, Option<String>) {
    let Some((role, status)) = member_role(room, actor) else {
        return (false, None, None);
    };
    if status == "declined" || status == "removed" {
        return (false, Some(role), Some(status));
    }
    let allowed = match permission {
        "read" => matches!(role.as_str(), "owner" | "editor" | "viewer"),
        "write" => role == "owner" || (role == "editor" && status == "accepted"),
        "admin" => role == "owner",
        _ => false,
    };
    (allowed, Some(role), Some(status))
}

/// 列出指定邮箱在共享仓库中的所有协作邀请。
pub(crate) fn list_invites_for_email(root: &Path, email: &str) -> Result<Vec<Value>, CommandError> {
    let target = email.trim().to_lowercase();
    let index = cloud_store::load_index(root)?;
    let mut out = Vec::new();
    if let Some(shares) = index.get("shares").and_then(Value::as_object) {
        for (cloud_id, room_val) in shares {
            if let Some(arr) = room_val.get("collaborators").and_then(Value::as_array) {
                for c in arr {
                    if c.get("email")
                        .and_then(Value::as_str)
                        .is_some_and(|e| e.eq_ignore_ascii_case(&target))
                    {
                        out.push(json!({
                            "cloudId": cloud_id,
                            "inviteId": c.get("inviteId").cloned().unwrap_or(Value::Null),
                            "email": target,
                            "role": c.get("role").cloned().unwrap_or(json!("viewer")),
                            "status": c.get("status").cloned().unwrap_or(json!("invited")),
                            "message": c.get("message").cloned().unwrap_or(json!("")),
                            "owner": room_val.get("owner").cloned().unwrap_or(Value::Null),
                        }));
                    }
                }
            }
        }
    }
    Ok(out)
}

/// 收集文档中每个主题的 `(id -> (parent_id, title))` 快照，用于真实变更对比与冲突检测。
pub(crate) fn snapshot_topics(doc: &Document) -> HashMap<String, (Option<String>, Option<String>)> {
    let mut map = HashMap::new();
    for sheet in doc.sheets() {
        for key in doc.walk(sheet.root) {
            if let Some(t) = doc.topic(key) {
                let parent_id = t
                    .parent()
                    .and_then(|pk| doc.topic(pk))
                    .map(|p| p.id.clone());
                map.insert(t.id.clone(), (parent_id, t.title.clone()));
            }
        }
    }
    map
}

fn index_doc_keys(doc: &Document) -> HashMap<String, TopicKey> {
    let mut map = HashMap::new();
    for sheet in doc.sheets() {
        for key in doc.walk(sheet.root) {
            if let Some(t) = doc.topic(key) {
                map.insert(t.id.clone(), key);
            }
        }
    }
    map
}

/// 计算两个文档快照之间被新增或修改的主题 ID 集合。
pub(crate) fn diff_changed_topics(
    base: &Document,
    updated: &Document,
) -> (BTreeSet<String>, BTreeSet<String>) {
    let before = snapshot_topics(base);
    let after = snapshot_topics(updated);
    let mut modified = BTreeSet::new();
    let mut added = BTreeSet::new();
    for (id, (parent, title)) in &after {
        match before.get(id) {
            None => {
                added.insert(id.clone());
            }
            Some((old_parent, old_title)) => {
                if old_parent != parent || old_title != title {
                    modified.insert(id.clone());
                }
            }
        }
    }
    for id in before.keys() {
        if !after.contains_key(id) {
            modified.insert(id.clone());
        }
    }
    (modified, added)
}

/// 将无冲突的本地新增主题与独立标题修改合并进服务端最新文档（显式遍历，不丢任何一方改动）。
pub(crate) fn merge_non_conflicting(
    server_doc: &mut Document,
    base_doc: &Document,
    local_doc: &Document,
) -> Result<usize, CommandError> {
    let base_map = snapshot_topics(base_doc);
    let mut server_keys = index_doc_keys(server_doc);
    let mut applied = 0usize;

    // 1. 合并本地修改了标题的既有主题
    for sheet in local_doc.sheets() {
        for key in local_doc.walk(sheet.root) {
            let Some(local_t) = local_doc.topic(key) else {
                continue;
            };
            if let Some((_, old_title)) = base_map.get(&local_t.id)
                && old_title != &local_t.title
                && let Some(&srv_key) = server_keys.get(&local_t.id)
            {
                let _ = server_doc.apply(Op::SetTitle {
                    topic: srv_key,
                    title: local_t.title.clone(),
                })?;
                applied += 1;
            }
        }
    }

    // 2. 按前序把本地新增的主题挂接到服务端对应父节点下
    for sheet in local_doc.sheets() {
        for key in local_doc.walk(sheet.root) {
            let Some(local_t) = local_doc.topic(key) else {
                continue;
            };
            if server_keys.contains_key(&local_t.id) {
                continue;
            }
            let Some(parent_key) = local_t.parent() else {
                continue;
            };
            let Some(parent_id) = local_doc.topic(parent_key).map(|p| p.id.clone()) else {
                continue;
            };
            let Some(&srv_parent) = server_keys.get(&parent_id) else {
                continue;
            };
            let mut copy = Topic::new(local_t.id.clone(), local_t.title.clone());
            copy.folded = local_t.folded;
            copy.structure = local_t.structure.clone();
            copy.extra = local_t.extra.clone();
            let new_key = server_doc.alloc(copy)?;
            let idx = server_doc
                .topic(srv_parent)
                .map(|p| p.children().len())
                .unwrap_or(0);
            let _ = server_doc.apply(Op::Attach {
                topic: new_key,
                parent: srv_parent,
                index: idx,
            })?;
            server_keys.insert(local_t.id.clone(), new_key);
            applied += 1;
        }
    }
    Ok(applied)
}

/// 生成标准 RFC-5322 + MIME `multipart/mixed` `.eml` 邮件草稿字节（内嵌 Base64 真实附件）。
pub(crate) fn build_rfc5322_eml(
    to: &str,
    subject: &str,
    body: &str,
    filename: &str,
    mime_type: &str,
    attachment_bytes: &[u8],
) -> Vec<u8> {
    let boundary = format!("----=_MindMapRS_{}", &sha256_hex(attachment_bytes)[..16]);
    let b64_raw = mm_export::base64(attachment_bytes);
    let mut b64_wrapped = String::with_capacity(b64_raw.len() + b64_raw.len() / 76 * 2 + 4);
    for chunk in b64_raw.as_bytes().chunks(76) {
        if let Ok(line) = std::str::from_utf8(chunk) {
            b64_wrapped.push_str(line);
            b64_wrapped.push_str("\r\n");
        }
    }
    let safe_subject = subject.replace(['\r', '\n'], " ");
    let safe_to = to.replace(['\r', '\n'], "");
    let safe_file = filename.replace(['\r', '\n', '"'], "_");
    let text_body = if body.is_empty() {
        format!("请查收附件导图：{safe_file}")
    } else {
        body.replace("\r\n", "\n").replace('\n', "\r\n")
    };

    let eml = format!(
        "To: {safe_to}\r\n\
         Subject: {safe_subject}\r\n\
         MIME-Version: 1.0\r\n\
         Content-Type: multipart/mixed; boundary=\"{boundary}\"\r\n\
         \r\n\
         --{boundary}\r\n\
         Content-Type: text/plain; charset=utf-8\r\n\
         Content-Transfer-Encoding: 8bit\r\n\
         \r\n\
         {text_body}\r\n\
         \r\n\
         --{boundary}\r\n\
         Content-Type: {mime_type}; name=\"{safe_file}\"\r\n\
         Content-Disposition: attachment; filename=\"{safe_file}\"\r\n\
         Content-Transfer-Encoding: base64\r\n\
         \r\n\
         {b64_wrapped}\
         --{boundary}--\r\n"
    );
    eml.into_bytes()
}

/// 生成并持久化发布静态网页站点快照（`index.html` + `snapshot.xmind` + `meta.json`）。
pub(crate) fn write_published_site(
    root: &Path,
    slug: &str,
    title: &str,
    svg: &str,
    xmind_bytes: &[u8],
    allow_edit: bool,
    allow_comment: bool,
) -> Result<(PathBuf, PathBuf, String), CommandError> {
    let safe_slug: String = slug
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(64)
        .collect();
    if safe_slug.is_empty() {
        return Err(CommandError::BadArgs(
            "slug 必须包含字母、数字、连字符或下划线".into(),
        ));
    }
    let site_dir = root.join("published").join(&safe_slug);
    std::fs::create_dir_all(&site_dir)?;

    let (sha, _) = cloud_store::put_blob_verified(root, xmind_bytes)?;
    let snapshot_path = site_dir.join("snapshot.xmind");
    store::write_atomic(&snapshot_path, xmind_bytes)?;

    let esc_title = title
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;");
    let html = format!(
        "<!DOCTYPE html>\n\
         <html lang=\"zh-CN\">\n\
         <head>\n\
           <meta charset=\"utf-8\">\n\
           <meta name=\"mindmap-allow-edit\" content=\"{allow_edit}\">\n\
           <meta name=\"mindmap-allow-comment\" content=\"{allow_comment}\">\n\
           <meta name=\"mindmap-sha256\" content=\"{sha}\">\n\
           <title>{esc_title}</title>\n\
           <style>body{{margin:0;padding:24px;background:#f7f8fa;font-family:system-ui,sans-serif}}main{{max-width:100%;overflow:auto;background:#fff;border-radius:12px;padding:16px;box-shadow:0 2px 12px rgba(0,0,0,.06)}}</style>\n\
         </head>\n\
         <body>\n\
           <main data-slug=\"{safe_slug}\" data-allow-edit=\"{allow_edit}\" data-allow-comment=\"{allow_comment}\">\n\
             {svg}\n\
           </main>\n\
         </body>\n\
         </html>\n"
    );
    let html_path = site_dir.join("index.html");
    store::write_atomic(&html_path, html.as_bytes())?;

    let meta = json!({
        "slug": safe_slug,
        "title": title,
        "published": true,
        "allowEdit": allow_edit,
        "allowComment": allow_comment,
        "sha256": sha,
        "byteSize": xmind_bytes.len(),
        "htmlPath": html_path.display().to_string(),
        "snapshotPath": snapshot_path.display().to_string(),
        "publishedAtMs": cloud_store::now_ms(),
    });
    let meta_bytes = serde_json::to_vec_pretty(&meta)
        .map_err(|e| CommandError::Internal(format!("序列化发布元数据失败：{e}")))?;
    store::write_atomic(&site_dir.join("meta.json"), &meta_bytes)?;

    let mut index = cloud_store::load_index(root)?;
    let mut published_map = index
        .get("published")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    published_map.insert(safe_slug, meta);
    index.insert("published".into(), Value::Object(published_map));
    cloud_store::save_index(root, &index)?;

    Ok((html_path, snapshot_path, sha))
}

/// 物理撤回并删除已发布的静态网页与快照文件。
pub(crate) fn revoke_published_site(root: &Path, slug: &str) -> Result<bool, CommandError> {
    let safe_slug: String = slug
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(64)
        .collect();
    let site_dir = root.join("published").join(&safe_slug);
    let existed = site_dir.exists();
    if existed {
        std::fs::remove_dir_all(&site_dir)?;
    }
    let mut index = cloud_store::load_index(root)?;
    let mut published_map = index
        .get("published")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let removed_meta = published_map.remove(&safe_slug).is_some();
    index.insert("published".into(), Value::Object(published_map));
    cloud_store::save_index(root, &index)?;
    Ok(existed || removed_meta)
}

/// 读取已发布的站点快照元数据，已撤回或不存在时返回明确错误。
pub(crate) fn fetch_published_site(root: &Path, slug: &str) -> Result<Value, CommandError> {
    let safe_slug: String = slug
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(64)
        .collect();
    let index = cloud_store::load_index(root)?;
    let entry = index
        .get("published")
        .and_then(Value::as_object)
        .and_then(|m| m.get(&safe_slug))
        .cloned()
        .ok_or_else(|| CommandError::BadArgs(format!("发布页面 {safe_slug} 不存在或已取消发布")))?;
    let html_path = entry
        .get("htmlPath")
        .and_then(Value::as_str)
        .ok_or_else(|| CommandError::BadArgs("发布页面缺少 HTML 文件路径".into()))?;
    let html = std::fs::read_to_string(html_path)
        .map_err(|e| CommandError::BadArgs(format!("发布页面已不可访问：{e}")))?;
    Ok(json!({
        "slug": safe_slug,
        "published": true,
        "allowEdit": entry["allowEdit"],
        "allowComment": entry["allowComment"],
        "sha256": entry["sha256"],
        "htmlPath": html_path,
        "htmlBytes": html.len(),
        "containsSvg": html.contains("<svg"),
    }))
}

/// 根据公开链接记录强制执行过期时间、口令哈希与下载权限校验。
pub(crate) fn resolve_public_link(
    root: &Path,
    token_or_slug: &str,
    password: Option<&str>,
    now_override_ms: Option<u64>,
    download_path: Option<&str>,
    overwrite: bool,
) -> Result<Value, CommandError> {
    let index = cloud_store::load_index(root)?;
    let shares = index
        .get("shares")
        .and_then(Value::as_object)
        .ok_or_else(|| CommandError::BadArgs("尚未找到任何公开分享链接".into()))?;

    let mut matched: Option<(String, Value)> = None;
    for (cloud_id, room) in shares {
        if let Some(pl) = room.get("publicLink").and_then(Value::as_object) {
            let url = pl.get("url").and_then(Value::as_str).unwrap_or("");
            let tok = pl.get("token").and_then(Value::as_str).unwrap_or("");
            let slug = pl.get("slug").and_then(Value::as_str).unwrap_or("");
            if token_or_slug == tok
                || token_or_slug == url
                || token_or_slug == slug
                || token_or_slug == cloud_id
            {
                matched = Some((cloud_id.clone(), Value::Object(pl.clone())));
                break;
            }
        }
    }

    let (cloud_id, pl) = matched
        .ok_or_else(|| CommandError::BadArgs(format!("分享链接无效或不存在：{token_or_slug}")))?;
    if !pl.get("active").and_then(Value::as_bool).unwrap_or(false) {
        return Err(CommandError::BadArgs("该分享链接已被关闭或吊销".into()));
    }
    let now = now_override_ms.unwrap_or_else(cloud_store::now_ms);
    if let Some(expires_at) = pl.get("expiresAtMs").and_then(Value::as_u64)
        && now > expires_at
    {
        return Err(CommandError::BadArgs("该分享链接已过期，无法访问".into()));
    }
    if pl
        .get("passwordProtected")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        let expected_hash = pl
            .get("passwordHash")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let provided = password
            .ok_or_else(|| CommandError::BadArgs("该私密链接受密码保护，请提供 password".into()))?;
        let salt = pl.get("passwordSalt").and_then(Value::as_str).unwrap_or("");
        let actual = sha256_hex(format!("{salt}:{provided}").as_bytes());
        if actual != expected_hash {
            return Err(CommandError::BadArgs("分享链接访问密码错误".into()));
        }
    }

    let allow_download = pl
        .get("allowDownload")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let sha = pl
        .get("sha256")
        .and_then(Value::as_str)
        .ok_or_else(|| CommandError::BadArgs("分享链接缺少文档实体校验摘要".into()))?;
    let bytes = cloud_store::get_blob_verified(root, sha)?;

    let mut downloaded_to: Option<String> = None;
    if let Some(out_path) = download_path.map(str::trim).filter(|s| !s.is_empty()) {
        if !allow_download {
            return Err(CommandError::BadArgs("该分享链接已禁止下载原文件".into()));
        }
        let target = Path::new(out_path);
        if let Some(parent) = target.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        store::write_file(target, &bytes, overwrite)?;
        downloaded_to = Some(out_path.to_string());
    }

    let parsed = Session::from_bytes(bytes.clone())?;
    Ok(json!({
        "accessible": true,
        "cloudId": cloud_id,
        "visibility": pl["visibility"],
        "allowDownload": allow_download,
        "sha256": sha,
        "byteSize": bytes.len(),
        "sheets": parsed.doc().sheets().len(),
        "topics": parsed.doc().live_count(),
        "downloadedPath": downloaded_to,
        "verified": true,
    }))
}
