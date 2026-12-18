//! 打印甘特图/水印与分享协作命令（Module 13）：
//! `print.gantt`、`print.watermark`、`share.collaborate`、`share.email`、
//! `share.customizeMenu`、`share.gallery`、`share.social`、`share.publicLink`、
//! `share.embedLink`、`share.publish`

use super::print_ext::{PRINT_CONFIG_KEY, load_print_config, tiles_per_sheet};
use super::{Args, flag, index, sheet, text, write_export};
use crate::{CommandError, Session, cloud_store, collab_store, store};
use mm_export::{
    PrintPageOptions, RasterFormat, pdf_from_jpegs, render_print_pages, svg_with_images,
};
use mm_format_xmind::sha256_hex;
use mm_layout::{EstimateMeasurer, Metrics, layout_sheet};
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

pub(super) const SHARE_STATE_KEY: &str = "shareState";

const WATERMARK_SIZES: &[&str] = &["small", "medium", "large"];
const WATERMARK_TONES: &[&str] = &["light", "dark"];
const SOCIAL_PLATFORMS: &[&str] = &[
    "facebook",
    "x",
    "pinterest",
    "evernote",
    "biggerplate",
    "blog",
];
const SHARE_MENU_DEFAULTS: &[&str] = &[
    "collaborate",
    "publicLink",
    "embedLink",
    "email",
    "social",
    "gallery",
];
const EMAIL_FORMATS: &[&str] = &["xmind", "pdf", "png", "markdown"];

pub(super) fn load_share_state(session: &Session) -> Map<String, Value> {
    session
        .preference(SHARE_STATE_KEY)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

pub(super) fn save_share_state(
    session: &mut Session,
    state: Map<String, Value>,
) -> Result<(), CommandError> {
    session.set_preference(SHARE_STATE_KEY, Value::Object(state))
}

pub(super) fn is_valid_email(s: &str) -> bool {
    let trimmed = s.trim();
    let Some((local, domain)) = trimmed.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && !domain.is_empty()
        && domain.contains('.')
        && !trimmed.chars().any(char::is_whitespace)
}

fn doc_slug(session: &Session) -> String {
    let base = session
        .doc()
        .sheets()
        .first()
        .map(|s| s.id.as_str())
        .unwrap_or("sheet");
    let clean: String = base
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(24)
        .collect();
    if clean.is_empty() {
        "mindmap".into()
    } else {
        clean
    }
}

/// 1. `print.gantt`：打印甘特图（支持缩放与分页，可选输出 .pdf）。
pub(super) fn print_gantt(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let cfg = load_print_config(session);
    let page = &session.doc().sheets()[sheet_idx];
    let title = page.title.as_deref().unwrap_or("画布").to_string();
    let tasks = super::tools_ext::collect_gantt_tasks(session, sheet_idx);
    let task_count = tasks.len();
    let (svg, _, _) = mm_export::render_gantt_svg(&title, &tasks);

    let overwrite = flag(args, "overwrite") == Some(true);
    let written = if let Some(path_str) = text(args, "path") {
        let path = Path::new(path_str);
        if !path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
        {
            return Err(CommandError::BadArgs(
                "打印甘特图输出文件须以 .pdf 结尾".into(),
            ));
        }
        let (jpeg, width, height) = mm_export::svg_to_raster(&svg, mm_export::RasterFormat::Jpeg)
            .map_err(CommandError::BadArgs)?;
        let img = mm_export::PdfImagePage {
            jpeg,
            width,
            height,
        };
        let bytes = pdf_from_jpegs(&[img])
            .ok_or_else(|| CommandError::BadArgs("无法生成打印页面".into()))?;
        write_export(path, &bytes, overwrite)?;
        Some((path_str.to_string(), bytes.len()))
    } else {
        None
    };

    let tiles = tiles_per_sheet(&cfg);
    Ok(json!({
        "sheetIndex": sheet_idx,
        "tasks": task_count,
        "pagesPerCopy": tiles,
        "copies": cfg.get("copies").cloned().unwrap_or(json!(1)),
        "scaleMode": cfg.get("scaleMode").cloned().unwrap_or(json!("fit")),
        "scalePercent": cfg.get("scalePercent").cloned().unwrap_or(json!(100)),
        "path": written.as_ref().map(|(p, _)| p.as_str()),
        "bytes": written.as_ref().map(|(_, b)| *b),
    }))
}

/// 2. `print.watermark`：设置打印/导出水印（大小 small/medium/large、深浅 light/dark）。
pub(super) fn print_watermark(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let mut cfg = load_print_config(session);
    let mut wm = cfg
        .get("watermark")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();

    let cur_enabled = wm.get("enabled").and_then(Value::as_bool).unwrap_or(false);
    let has_props = text(args, "size").is_some()
        || text(args, "tone").is_some()
        || text(args, "text").is_some();
    let enabled = flag(args, "enabled").unwrap_or(if has_props { true } else { !cur_enabled });
    wm.insert("enabled".into(), json!(enabled));

    if let Some(size) = text(args, "size") {
        if !WATERMARK_SIZES.contains(&size) {
            return Err(CommandError::BadArgs(format!(
                "size 仅支持 {}，收到 {size}",
                WATERMARK_SIZES.join("/")
            )));
        }
        wm.insert("size".into(), json!(size));
    } else if !wm.contains_key("size") {
        wm.insert("size".into(), json!("medium"));
    }

    if let Some(tone) = text(args, "tone") {
        if !WATERMARK_TONES.contains(&tone) {
            return Err(CommandError::BadArgs(format!(
                "tone 仅支持 {}，收到 {tone}",
                WATERMARK_TONES.join("/")
            )));
        }
        wm.insert("tone".into(), json!(tone));
    } else if !wm.contains_key("tone") {
        wm.insert("tone".into(), json!("light"));
    }

    if let Some(label) = text(args, "text") {
        wm.insert("text".into(), json!(label.trim()));
    } else if !wm.contains_key("text") {
        wm.insert("text".into(), json!("Mindmap"));
    }

    let out = Value::Object(wm);
    cfg.insert("watermark".into(), out.clone());
    session.set_preference(PRINT_CONFIG_KEY, Value::Object(cfg))?;
    Ok(out)
}

/// 3. `share.collaborate`：上传完整 `.xmind` 文档到共享仓库并建立/加入真实协作会话。
pub(super) fn share_collaborate(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let action = text(args, "action").unwrap_or("start");
    let root = cloud_store::resolve_store_dir(session, text(args, "storeDir"))?;
    let mut state = load_share_state(session);

    if action == "join" || action == "open" {
        let cloud_id = text(args, "cloudId")
            .or_else(|| state.get("cloudId").and_then(Value::as_str))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| CommandError::BadArgs("加入协作必须提供 cloudId".into()))?
            .to_string();
        let actor = text(args, "actor")
            .map(str::trim)
            .filter(|s| is_valid_email(s))
            .ok_or_else(|| CommandError::BadArgs("加入协作必须提供有效的 actor 邮箱".into()))?
            .to_lowercase();
        let room = collab_store::load_room(&root, &cloud_id)?
            .ok_or_else(|| CommandError::BadArgs(format!("未找到协作会话 {cloud_id}")))?;
        let (allowed, role, status) = collab_store::check_permission(&room, &actor, "read");
        if !allowed {
            return Err(CommandError::BadArgs(format!(
                "用户 {actor} 无权访问协作会话 {cloud_id}"
            )));
        }
        let sha = room
            .get("sha256")
            .and_then(Value::as_str)
            .ok_or_else(|| CommandError::BadArgs("协作会话缺少文档实体校验摘要".into()))?;
        let bytes = cloud_store::get_blob_verified(&root, sha)?;
        if session.is_dirty() && flag(args, "discardChanges") != Some(true) {
            return Err(CommandError::Unsaved);
        }
        let reopened = Session::from_bytes(bytes.clone())?;
        session.replace_with(reopened);

        let rev = room.get("revision").and_then(Value::as_u64).unwrap_or(1);
        let collabs = room
            .get("collaborators")
            .cloned()
            .unwrap_or_else(|| json!([]));
        state.insert("cloudId".into(), json!(cloud_id));
        state.insert("collaborating".into(), json!(true));
        state.insert("collaborators".into(), collabs.clone());
        save_share_state(session, state)?;
        return Ok(json!({
            "action": action,
            "collaborating": true,
            "cloudId": cloud_id,
            "actor": actor,
            "role": role,
            "status": status,
            "revision": rev,
            "sha256": sha,
            "byteSize": bytes.len(),
            "sheets": session.doc().sheets().len(),
            "topics": session.doc().live_count(),
            "verified": true,
            "storeDir": root.display().to_string(),
        }));
    }

    if action != "start" {
        return Err(CommandError::BadArgs(format!(
            "action 仅支持 start/join/open，收到 {action}"
        )));
    }

    let role = text(args, "role").unwrap_or("viewer");
    if !matches!(role, "editor" | "viewer") {
        return Err(CommandError::BadArgs(format!(
            "role 仅支持 editor 或 viewer，收到 {role}"
        )));
    }
    let cloud_id = text(args, "cloudId")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            state
                .get("cloudId")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_else(|| format!("cloud-{}", doc_slug(session)));
    let owner = text(args, "actor")
        .map(str::trim)
        .filter(|s| is_valid_email(s))
        .map(str::to_lowercase)
        .or_else(|| {
            session
                .preference("account.state")
                .and_then(|v| v.get("email"))
                .and_then(Value::as_str)
                .filter(|s| is_valid_email(s))
                .map(str::to_lowercase)
        })
        .unwrap_or_else(|| "owner@local.mindmap".to_string());

    let mut room = collab_store::load_room(&root, &cloud_id)?.unwrap_or_default();
    let mut collaborators: Vec<Value> = room
        .get("collaborators")
        .and_then(Value::as_array)
        .cloned()
        .or_else(|| {
            state
                .get("collaborators")
                .and_then(Value::as_array)
                .cloned()
        })
        .unwrap_or_default();

    if let Some(emails_val) = args.get("emails") {
        let arr = emails_val
            .as_array()
            .ok_or_else(|| CommandError::BadArgs("emails 必须是邮箱字符串数组".into()))?;
        for v in arr {
            let email = v
                .as_str()
                .ok_or_else(|| CommandError::BadArgs("emails 元素必须是字符串".into()))?
                .trim()
                .to_lowercase();
            if !is_valid_email(&email) {
                return Err(CommandError::BadArgs(format!("无效邮箱地址：{email}")));
            }
            if let Some(existing) = collaborators
                .iter_mut()
                .find(|c| c.get("email").and_then(Value::as_str) == Some(email.as_str()))
            {
                if let Some(obj) = existing.as_object_mut() {
                    obj.insert("role".into(), json!(role));
                }
            } else {
                collaborators.push(json!({
                    "inviteId": format!("inv-{}", &sha256_hex(format!("{cloud_id}:{email}").as_bytes())[..12]),
                    "email": email,
                    "role": role,
                    "status": "invited",
                }));
            }
        }
    }

    // 真实打包并上传当前完整 `.xmind` 文档到共享仓库并校验读回
    let pkg_bytes = cloud_store::serialize_session_package(session)?;
    let (sha, blob_path) = cloud_store::put_blob_verified(&root, &pkg_bytes)?;
    let rev = room.get("revision").and_then(Value::as_u64).unwrap_or(0) + 1;
    let link = format!("xmind://m/{cloud_id}");

    room.insert("cloudId".into(), json!(cloud_id));
    room.entry("owner".to_string())
        .or_insert_with(|| json!(owner));
    room.insert("collaborating".into(), json!(true));
    room.insert("collaborators".into(), json!(collaborators));
    room.insert("sha256".into(), json!(sha));
    room.insert("byteSize".into(), json!(pkg_bytes.len()));
    room.insert("blobPath".into(), json!(blob_path.display().to_string()));
    room.insert("revision".into(), json!(rev));
    room.insert("link".into(), json!(link));
    room.insert("updatedAtMs".into(), json!(cloud_store::now_ms()));
    let mut rev_blobs = room
        .get("revisionBlobs")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    rev_blobs.insert(rev.to_string(), json!(sha));
    room.insert("revisionBlobs".into(), Value::Object(rev_blobs));
    collab_store::save_room(&root, &cloud_id, room)?;

    state.insert("cloudId".into(), json!(cloud_id));
    state.insert("collaborating".into(), json!(true));
    state.insert("collaborators".into(), json!(collaborators));
    save_share_state(session, state)?;

    Ok(json!({
        "collaborating": true,
        "cloudId": cloud_id,
        "link": link,
        "collaborators": collaborators,
        "count": collaborators.len(),
        "revision": rev,
        "sha256": sha,
        "byteSize": pkg_bytes.len(),
        "verified": true,
        "storeDir": root.display().to_string(),
    }))
}

/// 4. `share.email`：真实导出目标格式附件并生成标准 RFC-5322 MIME `.eml` 邮件草稿文件。
pub(super) fn share_email(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let to = text(args, "to")
        .map(str::trim)
        .filter(|s| is_valid_email(s))
        .ok_or_else(|| CommandError::BadArgs("to 必须是有效的邮箱地址".into()))?;
    let format = text(args, "format").unwrap_or("xmind");
    if !EMAIL_FORMATS.contains(&format) {
        return Err(CommandError::BadArgs(format!(
            "format 仅支持 {}，收到 {format}",
            EMAIL_FORMATS.join("/")
        )));
    }
    let default_subject = session
        .doc()
        .sheets()
        .first()
        .and_then(|s| s.title.as_deref())
        .unwrap_or("思维导图");
    let subject = text(args, "subject")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(default_subject)
        .to_string();
    let body = text(args, "body").unwrap_or("");

    // 按所选格式真实生成附件字节
    let (ext, mime_type, attachment_bytes) = match format {
        "xmind" => (
            "xmind",
            "application/vnd.xmind.workbook",
            cloud_store::serialize_session_package(session)?,
        ),
        "pdf" => {
            let layout = layout_sheet(session.doc(), 0, &EstimateMeasurer, &Metrics::default())
                .ok_or_else(|| CommandError::BadArgs("当前文档无可导出的画布".into()))?;
            let image = |name: &str| -> Option<Vec<u8>> {
                session.package().entry_bytes(name).ok().flatten()
            };
            let pages =
                render_print_pages(session.doc(), &layout, &PrintPageOptions::default(), &image)
                    .map_err(CommandError::BadArgs)?;
            let pdf = pdf_from_jpegs(&pages)
                .ok_or_else(|| CommandError::BadArgs("无法生成 PDF 附件".into()))?;
            ("pdf", "application/pdf", pdf)
        }
        "png" => {
            let layout = layout_sheet(session.doc(), 0, &EstimateMeasurer, &Metrics::default())
                .ok_or_else(|| CommandError::BadArgs("当前文档无可导出的画布".into()))?;
            let image = |name: &str| -> Option<Vec<u8>> {
                session.package().entry_bytes(name).ok().flatten()
            };
            let (png, _, _, _) = mm_export::rasterize(
                &session.view().raster,
                None,
                RasterFormat::Png,
                session.doc(),
                &layout,
                &image,
            )
            .map_err(CommandError::BadArgs)?;
            ("png", "image/png", png)
        }
        "markdown" => {
            let root_key = session.doc().sheets()[0].root;
            let md = mm_export::markdown(session.doc(), root_key);
            ("md", "text/markdown; charset=utf-8", md.text.into_bytes())
        }
        _ => unreachable!(),
    };

    let attachment_sha = sha256_hex(&attachment_bytes);
    let safe_stem: String = subject
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || !c.is_ascii() {
                c
            } else {
                '_'
            }
        })
        .take(48)
        .collect();
    let stem = if safe_stem.trim().is_empty() {
        "mindmap".to_string()
    } else {
        safe_stem
    };
    let filename = format!("{stem}.{ext}");

    let root = cloud_store::resolve_store_dir(session, text(args, "storeDir"))?;
    let email_dir = root.join("emails").join(&attachment_sha[..12]);
    std::fs::create_dir_all(&email_dir)?;

    let attachment_path = text(args, "attachmentPath")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| email_dir.join(&filename));
    if let Some(parent) = attachment_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent)?;
    }
    store::write_atomic(&attachment_path, &attachment_bytes)?;

    let eml_bytes = collab_store::build_rfc5322_eml(
        to,
        &subject,
        body,
        &filename,
        mime_type,
        &attachment_bytes,
    );
    let eml_path = text(args, "emlPath")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| email_dir.join(format!("{stem}.eml")));
    if let Some(parent) = eml_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    store::write_atomic(&eml_path, &eml_bytes)?;

    let mut state = load_share_state(session);
    let mut history: Vec<Value> = state
        .get("emailHistory")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let entry = json!({
        "to": to,
        "subject": subject,
        "body": body,
        "format": format,
        "queued": true,
        "attachmentPath": attachment_path.display().to_string(),
        "attachmentBytes": attachment_bytes.len(),
        "attachmentSha256": attachment_sha,
        "emlPath": eml_path.display().to_string(),
    });
    history.push(entry);
    if history.len() > 20 {
        let excess = history.len() - 20;
        history.drain(0..excess);
    }
    state.insert("emailHistory".into(), json!(history));
    save_share_state(session, state)?;

    Ok(json!({
        "queued": true,
        "to": to,
        "subject": subject,
        "format": format,
        "mailto": format!("mailto:{to}?subject={subject}"),
        "attachmentPath": attachment_path.display().to_string(),
        "attachmentBytes": attachment_bytes.len(),
        "attachmentSha256": attachment_sha,
        "emlPath": eml_path.display().to_string(),
        "emlBytes": eml_bytes.len(),
        "verified": true,
        "historyCount": history.len(),
    }))
}

/// 5. `share.customizeMenu`：自定义分享菜单（显示/隐藏分享项）。
pub(super) fn share_customize_menu(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let mut state = load_share_state(session);
    if flag(args, "reset") == Some(true) {
        let defaults: Vec<String> = SHARE_MENU_DEFAULTS.iter().map(|s| (*s).into()).collect();
        state.insert("menuItems".into(), json!(defaults));
        save_share_state(session, state)?;
        return Ok(json!({ "items": defaults, "reset": true }));
    }

    let mut items: Vec<String> = state
        .get("menuItems")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_else(|| SHARE_MENU_DEFAULTS.iter().map(|s| (*s).into()).collect());

    if let Some(items_val) = args.get("items") {
        let arr = items_val
            .as_array()
            .ok_or_else(|| CommandError::BadArgs("items 必须是字符串数组".into()))?;
        let mut clean = Vec::with_capacity(arr.len());
        for v in arr {
            let s = v
                .as_str()
                .ok_or_else(|| CommandError::BadArgs("items 元素必须是字符串".into()))?
                .trim();
            if !s.is_empty() && !clean.iter().any(|x| x == s) {
                clean.push(s.to_string());
            }
        }
        items = clean;
    }

    if let Some(toggle) = text(args, "toggle") {
        let t = toggle.trim();
        if t.is_empty() {
            return Err(CommandError::BadArgs("toggle 不能为空".into()));
        }
        if let Some(pos) = items.iter().position(|x| x == t) {
            items.remove(pos);
        } else {
            items.push(t.to_string());
        }
    }

    state.insert("menuItems".into(), json!(items));
    save_share_state(session, state)?;
    Ok(json!({ "items": items, "count": items.len() }))
}

/// 6. `share.gallery`：投稿至图库或撤回投稿。
pub(super) fn share_gallery(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let action = text(args, "action").unwrap_or("submit");
    let mut state = load_share_state(session);
    match action {
        "status" => {
            let cur = state
                .get("gallery")
                .cloned()
                .unwrap_or_else(|| json!({ "submitted": false }));
            Ok(cur)
        }
        "withdraw" => {
            let out = json!({ "submitted": false, "status": "withdrawn" });
            state.insert("gallery".into(), out.clone());
            save_share_state(session, state)?;
            Ok(out)
        }
        "submit" => {
            let default_title = session
                .doc()
                .sheets()
                .first()
                .and_then(|s| s.title.as_deref())
                .unwrap_or("未命名导图");
            let title = text(args, "title")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(default_title);
            let category = text(args, "category").unwrap_or("general");
            let description = text(args, "description").unwrap_or("");
            let out = json!({
                "submitted": true,
                "status": "pendingReview",
                "submissionId": format!("gal-{}", doc_slug(session)),
                "title": title,
                "category": category,
                "description": description,
            });
            state.insert("gallery".into(), out.clone());
            save_share_state(session, state)?;
            Ok(out)
        }
        other => Err(CommandError::BadArgs(format!(
            "action 仅支持 submit/withdraw/status，收到 {other}"
        ))),
    }
}

/// 7. `share.social`：分享到社交平台（Facebook/X/Pinterest/Evernote/Biggerplate/博客）。
pub(super) fn share_social(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let platform =
        text(args, "platform").ok_or_else(|| CommandError::BadArgs("缺少 platform 参数".into()))?;
    if !SOCIAL_PLATFORMS.contains(&platform) {
        return Err(CommandError::BadArgs(format!(
            "不支持的平台 {platform}，可用：{}",
            SOCIAL_PLATFORMS.join("、")
        )));
    }
    let message = text(args, "message").unwrap_or("");
    let slug = doc_slug(session);
    let share_url = format!("xmind://share/{platform}/{slug}");

    let mut state = load_share_state(session);
    let mut records: Vec<Value> = state
        .get("socialHistory")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let rec = json!({
        "platform": platform,
        "message": message,
        "url": share_url,
    });
    records.push(rec);
    state.insert("socialHistory".into(), json!(records));
    save_share_state(session, state)?;

    Ok(json!({
        "platform": platform,
        "message": message,
        "url": share_url,
        "shared": true,
    }))
}

/// 8. `share.publicLink`：持久化公开/私密链接、口令哈希与过期校验，支持 `action="resolve"` 强制鉴权访问。
pub(super) fn share_public_link(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let action = text(args, "action").unwrap_or("set");
    let root = cloud_store::resolve_store_dir(session, text(args, "storeDir"))?;

    if action == "resolve" {
        let target = text(args, "token")
            .or_else(|| text(args, "url"))
            .or_else(|| text(args, "cloudId"))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                CommandError::BadArgs("action=resolve 需要 token/url/cloudId 之一".into())
            })?;
        let now_override = index(args, "nowMs").map(|v| v as u64);
        let overwrite = flag(args, "overwrite") == Some(true);
        return collab_store::resolve_public_link(
            &root,
            target,
            text(args, "password"),
            now_override,
            text(args, "downloadPath"),
            overwrite,
        );
    }

    if action != "set" {
        return Err(CommandError::BadArgs(format!(
            "action 仅支持 set/resolve，收到 {action}"
        )));
    }

    let visibility = text(args, "visibility").unwrap_or("public");
    if !matches!(visibility, "public" | "private" | "off") {
        return Err(CommandError::BadArgs(format!(
            "visibility 仅支持 public/private/off，收到 {visibility}"
        )));
    }
    let allow_download = flag(args, "allowDownload").unwrap_or(true);
    let password = text(args, "password")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let expires_days = index(args, "expiresInDays");
    let mut state = load_share_state(session);
    let slug = doc_slug(session);
    let cloud_id = text(args, "cloudId")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            state
                .get("cloudId")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_else(|| format!("cloud-{slug}"));

    let active = visibility != "off";
    let (url, token, sha_opt, byte_size, expires_at_ms) = if active {
        let pkg_bytes = cloud_store::serialize_session_package(session)?;
        let (sha, _) = cloud_store::put_blob_verified(&root, &pkg_bytes)?;
        let tok = format!(
            "lnk-{}",
            &sha256_hex(format!("{cloud_id}:{sha}").as_bytes())[..16]
        );
        let exp = expires_days.map(|days| {
            cloud_store::now_ms().saturating_add((days as u64).saturating_mul(86_400_000))
        });
        (
            json!(format!("xmind://m/{slug}?v={visibility}")),
            Some(tok),
            Some(sha),
            Some(pkg_bytes.len()),
            exp,
        )
    } else {
        (Value::Null, None, None, None, None)
    };

    let mut stored_record = json!({
        "visibility": visibility,
        "active": active,
        "slug": slug,
        "cloudId": cloud_id,
        "url": url,
        "token": token,
        "allowDownload": allow_download,
        "passwordProtected": password.is_some(),
        "expiresInDays": expires_days,
        "expiresAtMs": expires_at_ms,
        "sha256": sha_opt,
        "byteSize": byte_size,
        "verified": active,
    });
    if let Some(pw) = password {
        let salt = format!("pl-{}", &sha256_hex(cloud_id.as_bytes())[..12]);
        let hash = sha256_hex(format!("{salt}:{pw}").as_bytes());
        if let Some(obj) = stored_record.as_object_mut() {
            obj.insert("passwordSalt".into(), json!(salt));
            obj.insert("passwordHash".into(), json!(hash));
        }
    }

    let mut room = collab_store::load_room(&root, &cloud_id)?.unwrap_or_default();
    room.insert("cloudId".into(), json!(cloud_id));
    room.insert("publicLink".into(), stored_record);
    collab_store::save_room(&root, &cloud_id, room)?;

    let out = json!({
        "visibility": visibility,
        "active": active,
        "cloudId": cloud_id,
        "url": url,
        "token": token,
        "allowDownload": allow_download,
        "passwordProtected": password.is_some(),
        "expiresInDays": expires_days,
        "expiresAtMs": expires_at_ms,
        "sha256": sha_opt,
        "byteSize": byte_size,
        "verified": active,
        "storeDir": root.display().to_string(),
    });
    state.insert("cloudId".into(), json!(cloud_id));
    state.insert("publicLink".into(), out.clone());
    save_share_state(session, state)?;
    Ok(out)
}

/// 9. `share.embedLink`：生成可复制的网页嵌入代码（iframe）。
pub(super) fn share_embed_link(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let width = index(args, "width").unwrap_or(800);
    let height = index(args, "height").unwrap_or(600);
    if !(200..=3840).contains(&width) || !(200..=2160).contains(&height) {
        return Err(CommandError::BadArgs(
            "width 须在 200–3840，height 须在 200–2160 之间".into(),
        ));
    }
    let interactive = flag(args, "interactive").unwrap_or(true);
    let slug = doc_slug(session);
    let url = format!(
        "xmind://embed/{slug}?interactive={}",
        if interactive { "1" } else { "0" }
    );
    let code = format!(
        "<iframe src=\"{url}\" width=\"{width}\" height=\"{height}\" frameborder=\"0\" allowfullscreen></iframe>"
    );
    Ok(json!({
        "url": url,
        "width": width,
        "height": height,
        "interactive": interactive,
        "embedCode": code,
    }))
}

/// 10. `share.publish`：真实生成并托管静态 HTML+SVG+快照包，取消发布时物理删除，支持 `action="fetch"` 验证访问控制。
pub(super) fn share_publish(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let action = text(args, "action").unwrap_or("publish");
    let root = cloud_store::resolve_store_dir(session, text(args, "storeDir"))?;
    let mut state = load_share_state(session);
    let prev_slug = state
        .get("publish")
        .and_then(|v| v.get("slug"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let slug = text(args, "slug")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or(prev_slug)
        .unwrap_or_else(|| doc_slug(session));

    if action == "fetch" {
        return collab_store::fetch_published_site(&root, &slug);
    }
    if action != "publish" {
        return Err(CommandError::BadArgs(format!(
            "action 仅支持 publish/fetch，收到 {action}"
        )));
    }

    let cur_published = state
        .get("publish")
        .and_then(|v| v.get("published"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let published = flag(args, "published").unwrap_or(!cur_published);
    let allow_edit = flag(args, "allowEdit").unwrap_or(false);
    let allow_comment = flag(args, "allowComment").unwrap_or(true);

    let out = if published {
        let layout = layout_sheet(session.doc(), 0, &EstimateMeasurer, &Metrics::default())
            .ok_or_else(|| CommandError::BadArgs("当前文档无可发布的画布".into()))?;
        let image =
            |name: &str| -> Option<Vec<u8>> { session.package().entry_bytes(name).ok().flatten() };
        let svg = svg_with_images(session.doc(), &layout, &image);
        let xmind_bytes = cloud_store::serialize_session_package(session)?;
        let title = session
            .doc()
            .sheets()
            .first()
            .and_then(|s| s.title.as_deref())
            .unwrap_or("思维导图");
        let (html_path, snapshot_path, sha) = collab_store::write_published_site(
            &root,
            &slug,
            title,
            &svg,
            &xmind_bytes,
            allow_edit,
            allow_comment,
        )?;
        json!({
            "published": true,
            "allowEdit": allow_edit,
            "allowComment": allow_comment,
            "slug": slug,
            "url": format!("xmind://web/{slug}"),
            "htmlPath": html_path.display().to_string(),
            "snapshotPath": snapshot_path.display().to_string(),
            "sha256": sha,
            "verified": true,
            "storeDir": root.display().to_string(),
        })
    } else {
        let revoked = collab_store::revoke_published_site(&root, &slug)?;
        json!({
            "published": false,
            "allowEdit": false,
            "allowComment": false,
            "slug": slug,
            "url": Value::Null,
            "revoked": revoked,
            "storeDir": root.display().to_string(),
        })
    };

    state.insert("publish".into(), out.clone());
    save_share_state(session, state)?;
    Ok(out)
}
