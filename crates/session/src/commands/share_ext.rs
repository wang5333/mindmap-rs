//! 打印甘特图/水印与分享协作命令（Module 13）：
//! `print.gantt`、`print.watermark`、`share.collaborate`、`share.email`、
//! `share.customizeMenu`、`share.gallery`、`share.social`、`share.publicLink`、
//! `share.embedLink`、`share.publish`

use super::print_ext::{PRINT_CONFIG_KEY, load_print_config, tiles_per_sheet};
use super::{Args, flag, index, sheet, text, write_export};
use crate::{CommandError, Session};
use mm_export::{pdf_from_jpegs, text_image_page};
use serde_json::{Map, Value, json};
use std::path::Path;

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
    let doc = session.doc();
    let page = &doc.sheets()[sheet_idx];
    let title = format!("甘特图 - {}", page.title.as_deref().unwrap_or("画布"));

    let mut lines: Vec<(usize, String)> = Vec::new();
    for key in doc.walk(page.root) {
        let Some(t) = doc.topic(key) else {
            continue;
        };
        let task_ext = t
            .extra
            .get("extensions")
            .and_then(Value::as_array)
            .and_then(|arr| {
                arr.iter().find(|e| {
                    e.get("provider").and_then(Value::as_str) == Some("org.xmind.ui.task")
                })
            });
        if let Some(ext) = task_ext {
            let status = ext
                .pointer("/content/status")
                .and_then(Value::as_str)
                .unwrap_or("todo");
            let progress = ext
                .pointer("/content/progress")
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            let pct = (progress * 100.0).round();
            lines.push((0, format!("{} [{} {}%]", t.title_str(), status, pct)));
        }
    }
    let task_count = lines.len();
    if lines.is_empty() {
        lines.push((0, "(当前画布暂无任务)".into()));
    }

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
        let img = text_image_page(&title, &lines).map_err(CommandError::BadArgs)?;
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

/// 3. `share.collaborate`：开启云端协作并可选邀请初始协作者。
pub(super) fn share_collaborate(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let mut state = load_share_state(session);
    let role = text(args, "role").unwrap_or("viewer");
    if !matches!(role, "editor" | "viewer") {
        return Err(CommandError::BadArgs(format!(
            "role 仅支持 editor 或 viewer，收到 {role}"
        )));
    }
    let mut collaborators: Vec<Value> = state
        .get("collaborators")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    if let Some(emails_val) = args.get("emails") {
        let arr = emails_val
            .as_array()
            .ok_or_else(|| CommandError::BadArgs("emails 必须是邮箱字符串数组".into()))?;
        for v in arr {
            let email = v
                .as_str()
                .ok_or_else(|| CommandError::BadArgs("emails 元素必须是字符串".into()))?
                .trim();
            if !is_valid_email(email) {
                return Err(CommandError::BadArgs(format!("无效邮箱地址：{email}")));
            }
            if let Some(existing) = collaborators
                .iter_mut()
                .find(|c| c.get("email").and_then(Value::as_str) == Some(email))
            {
                if let Some(obj) = existing.as_object_mut() {
                    obj.insert("role".into(), json!(role));
                }
            } else {
                collaborators.push(json!({ "email": email, "role": role, "status": "invited" }));
            }
        }
    }

    let cloud_id = state
        .get("cloudId")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| format!("cloud-{}", doc_slug(session)));
    let link = format!("xmind://m/{cloud_id}");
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
    }))
}

/// 4. `share.email`：通过 E-mail 分享当前导图。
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

/// 8. `share.publicLink`：生成或切换公开/私密分享链接。
pub(super) fn share_public_link(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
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
    let slug = doc_slug(session);
    let url = if visibility == "off" {
        Value::Null
    } else {
        json!(format!("xmind://m/{slug}?v={visibility}"))
    };

    let out = json!({
        "visibility": visibility,
        "active": visibility != "off",
        "url": url,
        "allowDownload": allow_download,
        "passwordProtected": password.is_some(),
        "expiresInDays": expires_days,
    });
    let mut state = load_share_state(session);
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

/// 10. `share.publish`：发布到网络、取消发布或设置允许编辑。
pub(super) fn share_publish(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let mut state = load_share_state(session);
    let cur_published = state
        .get("publish")
        .and_then(|v| v.get("published"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let published = flag(args, "published").unwrap_or(!cur_published);
    let allow_edit = flag(args, "allowEdit").unwrap_or(false);
    let allow_comment = flag(args, "allowComment").unwrap_or(true);
    let slug = text(args, "slug")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| doc_slug(session));

    let url = if published {
        json!(format!("xmind://web/{slug}"))
    } else {
        Value::Null
    };
    let out = json!({
        "published": published,
        "allowEdit": published && allow_edit,
        "allowComment": published && allow_comment,
        "slug": slug,
        "url": url,
    });
    state.insert("publish".into(), out.clone());
    save_share_state(session, state)?;
    Ok(out)
}
