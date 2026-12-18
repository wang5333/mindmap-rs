//! 链接与图片属性引擎命令。
//!
//! 依据 `docs/format/02-content-json.md`：
//! - `href`：
//!   - 附件：`xap:...`（禁止被普通链接命令直接覆写）
//!   - 主题链接：`xmind:#<topicId>`（可选 `backlink: true` 同时给目标添加返回链接，一步撤销）
//!   - 本地文件/文件夹链接：`file:///...`（`insert.folderLink` 规范化并保留尾部 `/`）
//! - `org.xmind.ui.linkPreview` 扩展：`{mode: "embed"|"preview", embedWidth, embedHeight, ...}`
//!   - embed 宽高范围 `100..=1920`，默认 `480×271`；
//!   - `mode: "icon"` 时移除 `mode` 键（若扩展内无其他键则移除整个扩展，否则保留其余字段）。
//! - `image` 对象：`src`、`width`、`height`、`align`、`lockRatio`、`borderColor`、`borderWidth`、
//!   `shadowVisible`、`opacity`、`isMathJaxImage`；
//!   - 拒绝修改 `isMathJaxImage == true` 的公式渲染图，修改时保留 `image` 内所有其他字段。

use super::fields::{
    Owner, extension, field, object_field, set_extension, set_field, unknown_shape,
};
use super::{Args, flag, id_of, required_topic, text};
use crate::{CommandError, Session};
use mm_model::TopicKey;
use serde_json::{Map, Value, json};

const EXT_LINK_PREVIEW: &str = "org.xmind.ui.linkPreview";
const FIELD_HREF: &str = "href";
const FIELD_IMAGE: &str = "image";

const EMBED_DEFAULT_WIDTH: u64 = 480;
const EMBED_DEFAULT_HEIGHT: u64 = 271;
const EMBED_MIN_SIZE: f64 = 100.0;
const EMBED_MAX_SIZE: f64 = 1920.0;

fn href_of(session: &Session, key: TopicKey) -> Option<&str> {
    field(session, Owner::Topic(key), FIELD_HREF).and_then(Value::as_str)
}

fn refuse_attachment(session: &Session, key: TopicKey) -> Result<(), CommandError> {
    if href_of(session, key).is_some_and(|h| h.starts_with("xap:")) {
        return Err(CommandError::BadArgs(
            "不能直接改动包内附件链接，移除附件请用 attachment.remove".into(),
        ));
    }
    Ok(())
}

fn is_web_href(href: &str) -> bool {
    let lower = href.to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

fn opt_f64(args: &Args, name: &str) -> Result<Option<f64>, CommandError> {
    match args.get(name) {
        None => Ok(None),
        Some(v) => v
            .as_f64()
            .map(Some)
            .ok_or_else(|| CommandError::BadArgs(format!("{name} 必须是数字"))),
    }
}

fn json_number_from_f64(value: f64) -> Result<Value, CommandError> {
    if !value.is_finite() {
        return Err(CommandError::BadArgs("数值必须是有限数".into()));
    }
    if value.fract() == 0.0 && value >= 0.0 && value <= (u64::MAX as f64) {
        Ok(json!(value as u64))
    } else {
        Ok(json!(value))
    }
}

fn validate_embed_dim(name: &str, value: f64) -> Result<f64, CommandError> {
    if !value.is_finite() || !(EMBED_MIN_SIZE..=EMBED_MAX_SIZE).contains(&value) {
        return Err(CommandError::BadArgs(format!(
            "{name} 必须是 {EMBED_MIN_SIZE} 到 {EMBED_MAX_SIZE} 之间的有限数"
        )));
    }
    Ok(value)
}

fn percent_encode_path(path: &str) -> String {
    let bytes = path.as_bytes();
    let mut out = String::with_capacity(path.len());
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'%'
            && let (Some(&h1), Some(&h2)) = (bytes.get(i + 1), bytes.get(i + 2))
            && h1.is_ascii_hexdigit()
            && h2.is_ascii_hexdigit()
        {
            out.push('%');
            out.push(h1 as char);
            out.push(h2 as char);
            i += 3;
            continue;
        }
        let keep =
            b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b'/' | b':');
        if keep {
            out.push(b as char);
        } else {
            out.push('%');
            let hi = (b >> 4) & 0x0F;
            let lo = b & 0x0F;
            out.push(
                char::from_digit(u32::from(hi), 16)
                    .unwrap_or('0')
                    .to_ascii_uppercase(),
            );
            out.push(
                char::from_digit(u32::from(lo), 16)
                    .unwrap_or('0')
                    .to_ascii_uppercase(),
            );
        }
        i += 1;
    }
    out
}

fn has_non_file_scheme(input: &str) -> bool {
    let bytes = input.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return false;
    }
    if let Some(colon) = input.find(':') {
        let scheme = &input[..colon];
        if !scheme.is_empty()
            && scheme
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
        {
            return !scheme.eq_ignore_ascii_case("file");
        }
    }
    false
}

fn normalize_file_uri(raw: &str, is_folder: bool) -> Result<String, CommandError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CommandError::BadArgs("本地路径不能为空".into()));
    }
    if has_non_file_scheme(trimmed) {
        return Err(CommandError::BadArgs(
            "请提供本地绝对路径或 file: URI".into(),
        ));
    }

    let path_part = if trimmed.len() >= 5 && trimmed[..5].eq_ignore_ascii_case("file:") {
        let rest_slash = trimmed[5..].replace('\\', "/");
        if let Some(after) = rest_slash.strip_prefix("//localhost/") {
            format!("/{after}")
        } else if let Some(after) = rest_slash.strip_prefix("///") {
            format!("/{after}")
        } else if let Some(after) = rest_slash.strip_prefix("//") {
            format!("/{after}")
        } else if rest_slash.starts_with('/') {
            rest_slash
        } else {
            format!("/{rest_slash}")
        }
    } else {
        let slash = trimmed.replace('\\', "/");
        let bytes = slash.as_bytes();
        if bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && bytes[2] == b'/'
        {
            format!("/{slash}")
        } else if slash.starts_with('/') {
            slash
        } else {
            return Err(CommandError::BadArgs(
                "本地路径必须是绝对路径或 file: URI".into(),
            ));
        }
    };

    let mut encoded = percent_encode_path(&path_part);
    if is_folder {
        if !encoded.ends_with('/') {
            encoded.push('/');
        }
    } else if encoded.len() > 1 && encoded.ends_with('/') {
        return Err(CommandError::BadArgs(
            "文件链接路径不能以 / 结尾，文件夹请用 insert.folderLink".into(),
        ));
    }

    Ok(format!("file://{encoded}"))
}

fn require_editable_image(
    session: &Session,
    key: TopicKey,
) -> Result<Map<String, Value>, CommandError> {
    let img = object_field(session, Owner::Topic(key), FIELD_IMAGE)?
        .ok_or_else(|| CommandError::BadArgs("该主题没有图片".into()))?;
    if img.get("isMathJaxImage").and_then(Value::as_bool) == Some(true) {
        return Err(CommandError::BadArgs(
            "不能用图片属性命令修改公式渲染图".into(),
        ));
    }
    Ok(img)
}

fn validate_hex_color(color: &str) -> Result<(), CommandError> {
    if !color.starts_with('#') || (color.len() != 7 && color.len() != 9) {
        return Err(CommandError::BadArgs(format!(
            "边框颜色必须为 #RRGGBB 或 #RRGGBBAA，收到 {color}"
        )));
    }
    if mm_style::Color::parse(color).is_none() {
        return Err(CommandError::BadArgs(format!("非法颜色 {color}")));
    }
    Ok(())
}

/// 1. `insert.topicLink`：插入主题链接，可选同时给目标主题添加返回链接（一步撤销）。
pub(super) fn insert_topic_link(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let source = required_topic(session, args, "topic")?;
    let target = required_topic(session, args, "target")?;
    let backlink = flag(args, "backlink").unwrap_or(false);

    refuse_attachment(session, source)?;
    if backlink {
        refuse_attachment(session, target)?;
    }

    let source_id = id_of(session, source);
    let target_id = id_of(session, target);
    let source_href = format!("xmind:#{target_id}");
    let target_href = format!("xmind:#{source_id}");

    let mut changed = false;
    changed |= set_field(
        session,
        Owner::Topic(source),
        FIELD_HREF,
        Some(Value::String(source_href.clone())),
    )?;
    changed |= set_extension(session, Owner::Topic(source), EXT_LINK_PREVIEW, None)?;

    if backlink && target != source {
        changed |= set_field(
            session,
            Owner::Topic(target),
            FIELD_HREF,
            Some(Value::String(target_href)),
        )?;
        changed |= set_extension(session, Owner::Topic(target), EXT_LINK_PREVIEW, None)?;
    }

    Ok(json!({
        "topic": source_id,
        "target": target_id,
        "href": source_href,
        "backlink": backlink && target != source,
        "changed": changed,
    }))
}

fn insert_local_link_impl(
    session: &mut Session,
    args: &Args,
    is_folder: bool,
) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let raw = text(args, "path").ok_or_else(|| CommandError::BadArgs("缺少 path 参数".into()))?;
    let normalized = normalize_file_uri(raw, is_folder)?;

    refuse_attachment(session, key)?;
    let owner = Owner::Topic(key);
    let mut changed = false;
    changed |= set_field(
        session,
        owner,
        FIELD_HREF,
        Some(Value::String(normalized.clone())),
    )?;
    changed |= set_extension(session, owner, EXT_LINK_PREVIEW, None)?;

    Ok(json!({
        "topic": id_of(session, key),
        "href": normalized,
        "changed": changed,
    }))
}

/// 2. `insert.fileLink`：插入本地文件链接。
pub(super) fn insert_file_link(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    insert_local_link_impl(session, args, false)
}

/// 3. `insert.folderLink`：插入本地文件夹链接（保留尾部 `/`）。
pub(super) fn insert_folder_link(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    insert_local_link_impl(session, args, true)
}

/// 4. `link.webDisplayMode`：设置网页链接显示方式（`icon` / `preview` / `embed`）。
pub(super) fn link_web_display_mode(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let mode = text(args, "mode").ok_or_else(|| CommandError::BadArgs("缺少 mode 参数".into()))?;
    if !matches!(mode, "icon" | "preview" | "embed") {
        return Err(CommandError::BadArgs(format!(
            "mode 仅支持 icon、preview 或 embed，收到 {mode}"
        )));
    }
    let want_fetch = super::flag(args, "fetch").unwrap_or(false);

    let req_w = opt_f64(args, "embedWidth")?
        .map(|v| validate_embed_dim("embedWidth", v))
        .transpose()?;
    let req_h = opt_f64(args, "embedHeight")?
        .map(|v| validate_embed_dim("embedHeight", v))
        .transpose()?;

    refuse_attachment(session, key)?;
    let href =
        href_of(session, key).ok_or_else(|| CommandError::BadArgs("该主题没有网页链接".into()))?;
    if !is_web_href(href) {
        return Err(CommandError::BadArgs(
            "link.webDisplayMode 仅适用于 http:// 或 https:// 网页链接".into(),
        ));
    }
    let href_owned = href.to_string();

    // preview/embed 显示方式依赖链接卡片内容：fetch:true 时真实抓取目标页元数据并缓存，
    // 目标不可达或不是网页时明确报错（命令事务整体回滚，扩展保持原状）。
    let mut fetched_meta: Option<Value> = None;
    if want_fetch && matches!(mode, "preview" | "embed") {
        fetched_meta = Some(super::link_fetch::fetch_link_metadata(&href_owned, 10_000)?);
    }

    let owner = Owner::Topic(key);
    let mut ext_map = match extension(session, owner, EXT_LINK_PREVIEW)? {
        None => Map::new(),
        Some((_, Value::Object(map))) => map,
        Some(_) => return Err(unknown_shape(EXT_LINK_PREVIEW)),
    };

    let next_ext = match mode {
        "icon" => {
            ext_map.shift_remove("mode");
            if ext_map.is_empty() {
                None
            } else {
                Some(Value::Object(ext_map))
            }
        }
        "preview" => {
            ext_map.insert("mode".into(), Value::String("preview".into()));
            if let Some(w) = req_w {
                ext_map.insert("embedWidth".into(), json_number_from_f64(w)?);
            }
            if let Some(h) = req_h {
                ext_map.insert("embedHeight".into(), json_number_from_f64(h)?);
            }
            Some(Value::Object(ext_map))
        }
        "embed" => {
            ext_map.insert("mode".into(), Value::String("embed".into()));
            if let Some(w) = req_w {
                ext_map.insert("embedWidth".into(), json_number_from_f64(w)?);
            } else if !ext_map.contains_key("embedWidth") {
                ext_map.insert("embedWidth".into(), json!(EMBED_DEFAULT_WIDTH));
            }
            if let Some(h) = req_h {
                ext_map.insert("embedHeight".into(), json_number_from_f64(h)?);
            } else if !ext_map.contains_key("embedHeight") {
                ext_map.insert("embedHeight".into(), json!(EMBED_DEFAULT_HEIGHT));
            }
            Some(Value::Object(ext_map))
        }
        _ => unreachable!(),
    };

    // 抓取成功的元数据（标题/描述/站点名/预览图）写入扩展并打包预览图。
    if let Some(meta) = &fetched_meta {
        let base = match next_ext.clone() {
            Some(Value::Object(m)) => m,
            _ => Map::new(),
        };
        // 先写 mode/尺寸，再叠加抓取元数据。
        let (applied, merged, degraded) =
            super::media_elements::apply_fetched_preview(session, key, Some(base), meta, 10_000)?;
        return Ok(json!({
            "topic": id_of(session, key),
            "mode": mode,
            "changed": applied,
            "fetched": true,
            "degraded": degraded,
            "linkPreview": merged,
        }));
    }

    let changed = set_extension(session, owner, EXT_LINK_PREVIEW, next_ext.clone())?;
    Ok(json!({
        "topic": id_of(session, key),
        "mode": mode,
        "changed": changed,
        "fetched": false,
        "linkPreview": next_ext,
    }))
}

/// 5. `link.resetEmbedSize`：将网页嵌入尺寸重置为默认 `480×271`。
pub(super) fn link_reset_embed_size(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    refuse_attachment(session, key)?;
    let href =
        href_of(session, key).ok_or_else(|| CommandError::BadArgs("该主题没有网页链接".into()))?;
    if !is_web_href(href) {
        return Err(CommandError::BadArgs(
            "link.resetEmbedSize 仅适用于 http:// 或 https:// 网页链接".into(),
        ));
    }

    let owner = Owner::Topic(key);
    let mut ext_map = match extension(session, owner, EXT_LINK_PREVIEW)? {
        Some((_, Value::Object(map))) => map,
        None => {
            return Err(CommandError::BadArgs("该主题没有 linkPreview 扩展".into()));
        }
        Some(_) => return Err(unknown_shape(EXT_LINK_PREVIEW)),
    };

    ext_map.insert("embedWidth".into(), json!(EMBED_DEFAULT_WIDTH));
    ext_map.insert("embedHeight".into(), json!(EMBED_DEFAULT_HEIGHT));
    let next_val = Value::Object(ext_map);
    let changed = set_extension(session, owner, EXT_LINK_PREVIEW, Some(next_val.clone()))?;
    Ok(json!({
        "topic": id_of(session, key),
        "embedWidth": EMBED_DEFAULT_WIDTH,
        "embedHeight": EMBED_DEFAULT_HEIGHT,
        "changed": changed,
        "linkPreview": next_val,
    }))
}

/// 6. `image.size`：设置图片宽、高或锁定纵横比。
pub(super) fn image_size(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let width = opt_f64(args, "width")?;
    let height = opt_f64(args, "height")?;
    let lock_ratio = flag(args, "lockRatio");

    if width.is_none() && height.is_none() && lock_ratio.is_none() {
        return Err(CommandError::BadArgs(
            "至少需要提供 width、height 或 lockRatio 之一".into(),
        ));
    }
    if let Some(w) = width
        && (!w.is_finite() || w <= 0.0)
    {
        return Err(CommandError::BadArgs("width 必须是大于 0 的有限数".into()));
    }
    if let Some(h) = height
        && (!h.is_finite() || h <= 0.0)
    {
        return Err(CommandError::BadArgs("height 必须是大于 0 的有限数".into()));
    }

    let mut img = require_editable_image(session, key)?;
    if let Some(w) = width {
        img.insert("width".into(), json_number_from_f64(w)?);
    }
    if let Some(h) = height {
        img.insert("height".into(), json_number_from_f64(h)?);
    }
    if let Some(lock) = lock_ratio {
        img.insert("lockRatio".into(), Value::Bool(lock));
    }

    let next_val = Value::Object(img);
    let changed = set_field(
        session,
        Owner::Topic(key),
        FIELD_IMAGE,
        Some(next_val.clone()),
    )?;
    Ok(json!({
        "topic": id_of(session, key),
        "changed": changed,
        "image": next_val,
    }))
}

/// 7. `image.resetSize`：重设图片尺寸（移除 `width` 与 `height`，保留其他字段）。
pub(super) fn image_reset_size(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let mut img = require_editable_image(session, key)?;
    img.shift_remove("width");
    img.shift_remove("height");

    let next_val = Value::Object(img);
    let changed = set_field(
        session,
        Owner::Topic(key),
        FIELD_IMAGE,
        Some(next_val.clone()),
    )?;
    Ok(json!({
        "topic": id_of(session, key),
        "changed": changed,
        "image": next_val,
    }))
}

/// 8. `image.border`：设置图片边框颜色与粗细。
pub(super) fn image_border(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let border_color = text(args, "borderColor");
    let border_width = opt_f64(args, "borderWidth")?;

    if border_color.is_none() && border_width.is_none() {
        return Err(CommandError::BadArgs(
            "至少需要提供 borderColor 或 borderWidth 之一".into(),
        ));
    }
    if let Some(c) = border_color {
        validate_hex_color(c)?;
    }
    if let Some(w) = border_width
        && (!w.is_finite() || w < 0.0)
    {
        return Err(CommandError::BadArgs(
            "borderWidth 必须是大于等于 0 的有限数".into(),
        ));
    }

    let mut img = require_editable_image(session, key)?;
    if let Some(c) = border_color {
        img.insert("borderColor".into(), Value::String(c.to_string()));
    }
    if let Some(w) = border_width {
        img.insert("borderWidth".into(), json_number_from_f64(w)?);
    }

    let next_val = Value::Object(img);
    let changed = set_field(
        session,
        Owner::Topic(key),
        FIELD_IMAGE,
        Some(next_val.clone()),
    )?;
    Ok(json!({
        "topic": id_of(session, key),
        "changed": changed,
        "image": next_val,
        // 边框的 SVG/光栅渲染输出属渲染层（W2 地盘）接线；状态模型与布局输入已在引擎层就绪。
        "renderHandoff": "export-render-pipeline",
    }))
}

/// 9. `image.shadow`：开关图片阴影。
pub(super) fn image_shadow(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let visible = flag(args, "shadowVisible")
        .ok_or_else(|| CommandError::BadArgs("缺少布尔参数 shadowVisible".into()))?;

    let mut img = require_editable_image(session, key)?;
    img.insert("shadowVisible".into(), Value::Bool(visible));

    let next_val = Value::Object(img);
    let changed = set_field(
        session,
        Owner::Topic(key),
        FIELD_IMAGE,
        Some(next_val.clone()),
    )?;
    Ok(json!({
        "topic": id_of(session, key),
        "changed": changed,
        "image": next_val,
        "renderHandoff": "export-render-pipeline",
    }))
}

/// 10. `image.opacity`：设置图片不透明度（`0.0..=1.0`）。
pub(super) fn image_opacity(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let opacity = opt_f64(args, "opacity")?
        .ok_or_else(|| CommandError::BadArgs("缺少数字参数 opacity".into()))?;
    if !opacity.is_finite() || !(0.0..=1.0).contains(&opacity) {
        return Err(CommandError::BadArgs(
            "opacity 必须是 0.0 到 1.0 之间的有限数".into(),
        ));
    }

    let mut img = require_editable_image(session, key)?;
    img.insert("opacity".into(), json!(opacity));

    let next_val = Value::Object(img);
    let changed = set_field(
        session,
        Owner::Topic(key),
        FIELD_IMAGE,
        Some(next_val.clone()),
    )?;
    Ok(json!({
        "topic": id_of(session, key),
        "changed": changed,
        "image": next_val,
        "renderHandoff": "export-render-pipeline",
    }))
}

// ---- image.change（P1 #267：真实资源替换管线，自 tools_ext 迁入） ----

/// 识别图片字节格式与扩展名是否匹配。返回真实格式（png/jpg/gif/svg/webp）。
fn image_format_of(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() >= 8 && bytes[..8] == [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A] {
        return Some("png");
    }
    if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        return Some("jpg");
    }
    if bytes.len() >= 6 && (bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        return Some("gif");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("webp");
    }
    if bytes.len() < 4096 {
        let head = String::from_utf8_lossy(bytes);
        if head.contains("<svg") {
            return Some("svg");
        }
    }
    None
}

/// `image.change`：真实替换图片资源——读字节、校验格式、打包进文件包、更新引用与尺寸；
/// 旧资源字节按数据不丢原则保留在包内。全部或失败，不留半个状态。
pub(super) fn image_change(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let existing = require_editable_image(session, key)?;

    // 先完成全部读取与校验，再动文档状态。
    let (new_src, entry_path, embedded, detected) = match (text(args, "path"), text(args, "src")) {
        (Some(p), _) => {
            let path = std::path::Path::new(p);
            let meta = std::fs::metadata(path)
                .map_err(|_| CommandError::BadArgs(format!("新图片文件不存在：{p}")))?;
            if !meta.is_file() {
                return Err(CommandError::BadArgs(format!("新图片路径不是文件：{p}")));
            }
            if meta.len() > 64 * 1024 * 1024 {
                return Err(CommandError::BadArgs(format!(
                    "图片文件过大（{} 字节），超过单文件上限",
                    meta.len()
                )));
            }
            if meta.len() == 0 {
                return Err(CommandError::BadArgs("图片文件是空文件".into()));
            }
            let bytes = std::fs::read(path)?;
            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            let Some(format) = image_format_of(&bytes) else {
                return Err(CommandError::BadArgs(format!(
                    "文件内容不是可识别的图片（png/jpg/gif/svg/webp）：{p}"
                )));
            };
            let ext_matches = matches!(
                (ext.as_str(), format),
                ("png", "png")
                    | ("jpg", "jpg")
                    | ("jpeg", "jpg")
                    | ("gif", "gif")
                    | ("webp", "webp")
                    | ("svg", "svg")
                    | ("", _)
            );
            if !ext_matches {
                return Err(CommandError::BadArgs(format!(
                    "文件扩展名是 .{ext} 但内容是 {format} 格式，请修正后再试"
                )));
            }
            let detected = super::media_elements::detect_image_dimensions(&bytes);
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| format!("image.{format}"));
            let (entry, uri) = session.stage_resource(bytes, Some(&name));
            (uri, Some(entry), true, detected)
        }
        (None, Some(src)) if !src.trim().is_empty() => (src.trim().to_string(), None, false, None),
        _ => {
            return Err(CommandError::BadArgs("必须提供新图片 path 或 src".into()));
        }
    };

    let mut next = existing;
    next.insert("src".into(), json!(new_src));
    next.shift_remove("stickerId");
    next.shift_remove("illustrationId");
    // 尺寸：显式参数优先，其次真实解码尺寸，最后保留原值
    let w = args
        .get("width")
        .and_then(Value::as_u64)
        .or_else(|| detected.map(|(w, _)| w));
    let h = args
        .get("height")
        .and_then(Value::as_u64)
        .or_else(|| detected.map(|(_, h)| h));
    if let Some(w) = w {
        next.insert("width".into(), json!(w));
    }
    if let Some(h) = h {
        next.insert("height".into(), json!(h));
    }

    let changed = set_field(
        session,
        Owner::Topic(key),
        FIELD_IMAGE,
        Some(Value::Object(next.clone())),
    )?;
    Ok(json!({
        "topic": id_of(session, key),
        "changed": changed,
        "src": new_src,
        "entry": entry_path,
        "embedded": embedded,
        "bytesReplaced": embedded,
        "oldResourceRetained": embedded,
        "detectedSize": detected.map(|(w, h)| json!({ "width": w, "height": h })),
        "image": next,
    }))
}
