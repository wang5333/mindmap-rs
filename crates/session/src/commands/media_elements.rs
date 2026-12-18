//! 媒体元素、自动填充、链接刷新、语音备注、自定义标记与图例、贴纸/插画/本地图片命令。

use super::{
    Args,
    fields::{Owner, set_extension, set_extension_with_refs, set_field},
    flag, id_of, index, required_topic, sheet, text,
};
use crate::{CommandError, Session};
use mm_model::Op;
use serde_json::{Map, Value, json};
use std::path::Path;

const CUSTOM_MARKERS_KEY: &str = "customMarkers";
const AUDIO_PLAYBACK_KEY: &str = "audioPlaybackState";
const AUDIO_EXT: &str = "org.xmind.ui.audionotes";
const ATTACHMENT_EXT: &str = "org.xmind.ui.attachment-meta";

// ---- 1. edit.autofill ----

pub(super) fn autofill(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let seed = required_topic(session, args, "topic")?;
    let count = index(args, "count").unwrap_or(3);
    if !(1..=50).contains(&count) {
        return Err(CommandError::BadArgs("count 必须在 1 到 50 之间".into()));
    }
    let pattern = text(args, "pattern").unwrap_or("auto");
    let target = text(args, "target").unwrap_or("children");
    if target != "children" && target != "siblings" {
        return Err(CommandError::BadArgs(format!(
            "target 应为 children 或 siblings，收到 {target}"
        )));
    }

    let seed_title = session
        .doc()
        .topic(seed)
        .map(|t| t.title_str().to_string())
        .unwrap_or_default();

    let (parent, mut insert_at) = if target == "siblings" {
        let p = session
            .doc()
            .topic(seed)
            .and_then(|t| t.parent())
            .ok_or_else(|| {
                CommandError::BadArgs("中心主题没有同级，请使用 target=children".into())
            })?;
        let pos = session
            .doc()
            .topic(p)
            .and_then(|t| t.children().iter().position(|&k| k == seed))
            .map_or(0, |i| i + 1);
        (p, pos)
    } else {
        let len = session.doc().topic(seed).map_or(0, |t| t.children().len());
        (seed, len)
    };

    let generated = generate_sequence(&seed_title, pattern, count)?;
    let mut created_ids = Vec::with_capacity(generated.len());
    for title in &generated {
        let (k, id) = session.new_topic(title.clone())?;
        session.apply(Op::Attach {
            topic: k,
            parent,
            index: insert_at,
        })?;
        insert_at += 1;
        created_ids.push(id);
    }

    Ok(json!({
        "seed": id_of(session, seed),
        "pattern": pattern,
        "target": target,
        "count": created_ids.len(),
        "ids": created_ids,
        "titles": generated,
    }))
}

fn generate_sequence(seed: &str, pattern: &str, count: usize) -> Result<Vec<String>, CommandError> {
    const WEEKDAYS: &[&str] = &[
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
    ];
    const MONTHS: &[&str] = &[
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    const QUARTERS: &[&str] = &["Q1", "Q2", "Q3", "Q4"];

    let mut out = Vec::with_capacity(count);
    let trimmed = seed.trim();

    match pattern {
        "weekday" => {
            let start = WEEKDAYS
                .iter()
                .position(|w| w.eq_ignore_ascii_case(trimmed))
                .unwrap_or(0);
            for i in 1..=count {
                out.push(WEEKDAYS[(start + i) % WEEKDAYS.len()].to_string());
            }
        }
        "month" => {
            let start = MONTHS
                .iter()
                .position(|m| m.eq_ignore_ascii_case(trimmed))
                .unwrap_or(0);
            for i in 1..=count {
                out.push(MONTHS[(start + i) % MONTHS.len()].to_string());
            }
        }
        "quarter" => {
            let start = QUARTERS
                .iter()
                .position(|q| q.eq_ignore_ascii_case(trimmed))
                .unwrap_or(0);
            for i in 1..=count {
                out.push(QUARTERS[(start + i) % QUARTERS.len()].to_string());
            }
        }
        "alpha" => {
            let base_byte = trimmed
                .bytes()
                .next()
                .filter(|b| b.is_ascii_alphabetic())
                .unwrap_or(b'A');
            let is_lower = base_byte.is_ascii_lowercase();
            let base_idx = (base_byte.to_ascii_uppercase() - b'A') as usize;
            for i in 1..=count {
                let c = ((base_idx + i) % 26) as u8 + if is_lower { b'a' } else { b'A' };
                out.push((c as char).to_string());
            }
        }
        "number" | "auto" => {
            if let Some(pos) = WEEKDAYS
                .iter()
                .position(|w| w.eq_ignore_ascii_case(trimmed))
                && pattern == "auto"
            {
                for i in 1..=count {
                    out.push(WEEKDAYS[(pos + i) % WEEKDAYS.len()].to_string());
                }
                return Ok(out);
            }
            if let Some(pos) = QUARTERS
                .iter()
                .position(|q| q.eq_ignore_ascii_case(trimmed))
                && pattern == "auto"
            {
                for i in 1..=count {
                    out.push(QUARTERS[(pos + i) % QUARTERS.len()].to_string());
                }
                return Ok(out);
            }
            let (prefix, start_num) = split_trailing_number(trimmed);
            let base = if prefix.is_empty() && start_num.is_none() {
                "Item ".to_string()
            } else if prefix.is_empty() {
                String::new()
            } else {
                prefix
            };
            let start = start_num.unwrap_or(1);
            for i in 1..=count {
                out.push(format!("{base}{}", start + i));
            }
        }
        other => {
            return Err(CommandError::BadArgs(format!(
                "pattern 应为 auto/number/alpha/weekday/month/quarter，收到 {other}"
            )));
        }
    }
    Ok(out)
}

fn split_trailing_number(s: &str) -> (String, Option<usize>) {
    let digit_start = s
        .char_indices()
        .rev()
        .take_while(|(_, c)| c.is_ascii_digit())
        .last()
        .map(|(idx, _)| idx);
    match digit_start {
        Some(idx) => {
            let num = s[idx..].parse::<usize>().ok();
            (s[..idx].to_string(), num)
        }
        None => (format!("{s} "), None),
    }
}

// ---- 2. link.refresh ----

/// 抓取网页元数据并把标题/描述/站点名/预览图写入 linkPreview 扩展的共享实现。
/// 预览图与 favicon 真实下载并打包进文件包；下载失败的单项如实降级为远端 URL，不阻断整体刷新。
pub(super) fn apply_fetched_preview(
    session: &mut Session,
    key: mm_model::TopicKey,
    base_ext: Option<Map<String, Value>>,
    meta: &Value,
    timeout_ms: u64,
) -> Result<(bool, Value, Vec<String>), CommandError> {
    let mut ext_map = base_ext.unwrap_or_default();
    let mut degraded = Vec::new();

    for key_name in ["title", "description", "siteName", "ogType"] {
        if let Some(v) = meta.get(key_name).and_then(Value::as_str)
            && !v.is_empty()
        {
            ext_map.insert(key_name.into(), json!(v));
        }
    }
    if let Some(embed_url) = meta.get("embedUrl").and_then(Value::as_str)
        && !embed_url.is_empty()
    {
        ext_map.insert("embedUrl".into(), json!(embed_url));
    }

    // 预览图：真实抓取并打包进文件包，失败降级为远端 URL。
    if let Some(image) = meta.get("imageUrl").and_then(Value::as_str)
        && !image.is_empty()
    {
        match super::link_fetch::fetch_binary(image, timeout_ms, "链接预览图") {
            Ok((bytes, _ct)) => {
                let ext_name = image.rsplit('.').next().unwrap_or("png");
                let clean_ext: String = ext_name
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric())
                    .take(5)
                    .collect();
                let ext_or_default = if clean_ext.is_empty() {
                    "png".to_string()
                } else {
                    clean_ext
                };
                let hint = format!("link-preview.{ext_or_default}");
                let (_entry, uri) = session.stage_resource(bytes, Some(&hint));
                ext_map.insert("imageUrl".into(), json!(uri));
            }
            Err(_) => {
                ext_map.insert("imageUrl".into(), json!(image));
                degraded.push("预览图下载失败，保留远端地址".into());
            }
        }
    }
    // favicon：同样真实抓取打包，失败仅省略该字段。
    if let Some(favicon) = meta.get("faviconUrl").and_then(Value::as_str)
        && !favicon.is_empty()
    {
        match super::link_fetch::fetch_binary(favicon, timeout_ms, "站点图标") {
            Ok((bytes, _ct)) => {
                let (_entry, uri) = session.stage_resource(bytes, Some("favicon.ico"));
                ext_map.insert("faviconUrl".into(), json!(uri));
            }
            Err(_) => {
                degraded.push("站点图标下载失败，已省略".into());
            }
        }
    }

    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
    ext_map.insert("refreshedAt".into(), json!(now_ms));
    ext_map.insert("refreshStatus".into(), json!("ok"));

    let next = Value::Object(ext_map);
    let changed = super::fields::set_extension(
        session,
        Owner::Topic(key),
        "org.xmind.ui.linkPreview",
        Some(next.clone()),
    )?;
    Ok((changed, next, degraded))
}

pub(super) fn link_refresh(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let href = session
        .doc()
        .topic(key)
        .and_then(|t| t.extra.get("href"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| CommandError::BadArgs("该主题没有链接可刷新".into()))?;

    let want_fetch = flag(args, "fetch").unwrap_or(false);

    if want_fetch && (href.starts_with("http://") || href.starts_with("https://")) {
        // 真实抓取管线：目标不可达、非 2xx 或非网页时明确报错（命令事务整体回滚）。
        let meta = super::link_fetch::fetch_link_metadata(&href, 10_000)?;
        let (changed, ext, degraded) = apply_fetched_preview(session, key, None, &meta, 10_000)?;
        return Ok(json!({
            "topic": id_of(session, key),
            "href": href,
            "kind": "web",
            "valid": true,
            "fetched": true,
            "title": meta.get("title"),
            "description": meta.get("description"),
            "siteName": meta.get("siteName"),
            "finalUrl": meta.get("finalUrl"),
            "httpStatus": meta.get("httpStatus"),
            "degraded": degraded,
            "changed": changed,
            "linkPreview": ext,
        }));
    }

    let (kind, valid, resolved_title) = if let Some(target_id) = href.strip_prefix("xmind:#") {
        let found = session.doc().find(target_id);
        let title = found
            .and_then(|k| session.doc().topic(k))
            .map(|t| t.title_str().to_string());
        ("topic", found.is_some(), title)
    } else if let Some(file_part) = href.strip_prefix("file://") {
        let p = Path::new(file_part);
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned());
        ("file", p.exists(), name)
    } else if href.starts_with("http://") || href.starts_with("https://") {
        let host = href
            .split("://")
            .nth(1)
            .and_then(|rest| rest.split('/').next())
            .map(str::to_string);
        ("web", host.is_some(), host)
    } else {
        ("other", !href.trim().is_empty(), None)
    };

    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));

    let mut preview = session
        .doc()
        .topic(key)
        .and_then(|t| t.extra.get("linkPreview"))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    preview.insert("refreshedAt".into(), json!(now_ms));
    preview.insert("status".into(), json!(if valid { "ok" } else { "missing" }));
    preview.insert("kind".into(), json!(kind));
    if let Some(title) = &resolved_title {
        preview.insert("title".into(), json!(title));
    }
    if kind == "web" {
        // 网页链接的预览缓存写入原版扩展 org.xmind.ui.linkPreview（docs/format/02 §13.2）。
        preview.insert(
            "refreshStatus".into(),
            json!(if valid { "ok" } else { "missing" }),
        );
        super::fields::set_extension(
            session,
            Owner::Topic(key),
            "org.xmind.ui.linkPreview",
            Some(Value::Object(preview)),
        )?;
    } else {
        set_field(
            session,
            Owner::Topic(key),
            "linkPreview",
            Some(Value::Object(preview)),
        )?;
    }

    Ok(json!({
        "topic": id_of(session, key),
        "href": href,
        "kind": kind,
        "valid": valid,
        "fetched": false,
        "title": resolved_title,
        "refreshedAt": now_ms,
    }))
}

const MAX_RESOURCE_BYTES: u64 = 64 * 1024 * 1024;

// ---- 3. insert.attachment ----

pub(super) fn insert_attachment(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let path_str = text(args, "path");
    let inline_name = text(args, "name");

    let (file_name, bytes, source_path) = match (path_str, inline_name) {
        (Some(p), _) => {
            let path = Path::new(p);
            let meta = std::fs::metadata(path)
                .map_err(|_| CommandError::BadArgs(format!("附件文件不存在或无法读取：{p}")))?;
            if !meta.is_file() {
                return Err(CommandError::BadArgs(format!("附件路径不是文件：{p}")));
            }
            if meta.len() > MAX_RESOURCE_BYTES {
                return Err(CommandError::BadArgs(format!(
                    "附件文件过大（{} 字节），超过单文件上限 {MAX_RESOURCE_BYTES} 字节",
                    meta.len()
                )));
            }
            let bytes = std::fs::read(path)?;
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "attachment.bin".into());
            (name, bytes, Some(p.to_string()))
        }
        (None, Some(name)) if !name.trim().is_empty() => {
            let bytes = text(args, "content").unwrap_or("").as_bytes().to_vec();
            (name.trim().to_string(), bytes, None)
        }
        _ => {
            return Err(CommandError::BadArgs(
                "必须提供本地文件 path 或附件名称 name".into(),
            ));
        }
    };

    let size_bytes = bytes.len() as u64;
    let (entry_path, href) = session.stage_resource(bytes, Some(&file_name));
    set_field(session, Owner::Topic(key), "href", Some(json!(href)))?;
    set_extension(
        session,
        Owner::Topic(key),
        ATTACHMENT_EXT,
        Some(json!({
            "name": file_name,
            "size": size_bytes,
            "sourcePath": source_path,
            "resource": href,
            "entry": entry_path,
            "embedded": true,
        })),
    )?;

    Ok(json!({
        "topic": id_of(session, key),
        "name": file_name,
        "href": href,
        "entry": entry_path,
        "size": size_bytes,
        "embedded": true,
    }))
}

// ---- 4. insert.audioNote ----

pub(super) fn insert_audio_note(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let path_str = text(args, "path");
    let explicit_duration = args.get("durationMs").and_then(Value::as_u64);
    let title = text(args, "title").unwrap_or("语音备注").to_string();

    let (resource, entry_path, embedded, duration_ms, bytes_len) = if let Some(p) = path_str {
        let path = Path::new(p);
        let meta = std::fs::metadata(path)
            .map_err(|_| CommandError::BadArgs(format!("音频文件不存在：{p}")))?;
        if !meta.is_file() {
            return Err(CommandError::BadArgs(format!("音频路径不是文件：{p}")));
        }
        if meta.len() > MAX_RESOURCE_BYTES {
            return Err(CommandError::BadArgs(format!(
                "音频文件过大（{} 字节），超过单文件上限 {MAX_RESOURCE_BYTES} 字节",
                meta.len()
            )));
        }
        let bytes = std::fs::read(path)?;
        let len = bytes.len() as u64;
        let detected_ms = detect_wav_duration_ms(&bytes);
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "audio.wav".into());
        let (entry, uri) = session.stage_resource(bytes, Some(&name));
        (
            uri,
            Some(entry),
            true,
            explicit_duration.or(detected_ms).unwrap_or(5000),
            len,
        )
    } else {
        (
            format!("xap:resources/{}_audio.m4a", session.fresh_id()),
            None,
            false,
            explicit_duration.unwrap_or(5000),
            0,
        )
    };

    let content = json!([{
        "name": "audio-note",
        "resource": resource,
        "title": title,
        "durationMs": duration_ms,
        "embedded": embedded,
    }]);
    if embedded {
        set_extension_with_refs(
            session,
            Owner::Topic(key),
            AUDIO_EXT,
            content,
            vec![resource.clone()],
        )?;
    } else {
        set_extension(session, Owner::Topic(key), AUDIO_EXT, Some(content))?;
    }

    Ok(json!({
        "topic": id_of(session, key),
        "resource": resource,
        "entry": entry_path,
        "title": title,
        "durationMs": duration_ms,
        "bytes": bytes_len,
        "embedded": embedded,
        "hasAudioBytes": embedded,
    }))
}

/// 纯 Rust 解析标准 RIFF/WAVE 头部，根据字节率与 data chunk 大小精确计算时长（毫秒）。
fn detect_wav_duration_ms(bytes: &[u8]) -> Option<u64> {
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return None;
    }
    let mut i = 12usize;
    let mut byte_rate: Option<u32> = None;
    let mut data_size: Option<u32> = None;
    while i + 8 <= bytes.len() {
        let id = &bytes[i..i + 4];
        let size = u32::from_le_bytes([bytes[i + 4], bytes[i + 5], bytes[i + 6], bytes[i + 7]]);
        let payload_start = i + 8;
        let payload_end = payload_start.saturating_add(size as usize).min(bytes.len());
        if id == b"fmt " && payload_end - payload_start >= 16 {
            let br = u32::from_le_bytes([
                bytes[payload_start + 8],
                bytes[payload_start + 9],
                bytes[payload_start + 10],
                bytes[payload_start + 11],
            ]);
            if br > 0 {
                byte_rate = Some(br);
            }
        } else if id == b"data" {
            data_size = Some((payload_end - payload_start) as u32);
        }
        i = payload_start.saturating_add(size as usize);
        if size % 2 == 1 {
            i = i.saturating_add(1);
        }
    }
    let br = u64::from(byte_rate?);
    let ds = u64::from(data_size?);
    Some(ds.saturating_mul(1000) / br)
}

// ---- 5. audio.play ----

pub(super) fn audio_play(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let audio_ext = session
        .doc()
        .topic(key)
        .and_then(|t| t.extra.get("extensions"))
        .and_then(Value::as_array)
        .and_then(|exts| {
            exts.iter()
                .find(|e| e.get("provider").and_then(Value::as_str) == Some(AUDIO_EXT))
        })
        .cloned()
        .ok_or_else(|| CommandError::BadArgs("该主题没有语音备注".into()))?;

    let action = text(args, "action").unwrap_or("play");
    if !matches!(action, "play" | "pause" | "stop" | "status") {
        return Err(CommandError::BadArgs(format!(
            "action 应为 play、pause、stop 或 status，收到 {action}"
        )));
    }
    let speed = args.get("speed").and_then(Value::as_f64).unwrap_or(1.0);
    if !(0.5..=2.0).contains(&speed) {
        return Err(CommandError::BadArgs("speed 必须在 0.5 到 2.0 之间".into()));
    }

    let playing = match action {
        "play" => true,
        "pause" | "stop" => false,
        _ => session
            .preference(AUDIO_PLAYBACK_KEY)
            .and_then(|v| v.get("playing"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
    };
    let duration_ms = audio_ext
        .pointer("/content/0/durationMs")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let resource = audio_ext
        .pointer("/content/0/resource")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();

    let state = json!({
        "topic": id_of(session, key),
        "action": action,
        "playing": playing,
        "speed": speed,
        "durationMs": duration_ms,
        "resource": resource,
    });
    session.set_preference(AUDIO_PLAYBACK_KEY, state.clone())?;
    Ok(state)
}

// ---- 6. marker.custom ----

pub(super) fn marker_custom(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let name = text(args, "name")
        .ok_or_else(|| CommandError::BadArgs("缺少自定义标记名称 name".into()))?
        .trim();
    if name.is_empty() {
        return Err(CommandError::BadArgs("自定义标记名称不能为空".into()));
    }
    let color = text(args, "color").unwrap_or("#4F46E5");
    let marker_id = text(args, "id")
        .map(str::to_string)
        .unwrap_or_else(|| format!("custom-{}", slugify(name)));

    let mut markers = session
        .doc()
        .topic(key)
        .and_then(|t| t.extra.get("markers"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if !markers
        .iter()
        .any(|m| m.get("markerId").and_then(Value::as_str) == Some(marker_id.as_str()))
    {
        markers.push(json!({ "markerId": marker_id }));
        set_field(
            session,
            Owner::Topic(key),
            "markers",
            Some(Value::Array(markers)),
        )?;
    }

    let mut catalog = session
        .preference(CUSTOM_MARKERS_KEY)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if !catalog
        .iter()
        .any(|m| m.get("id").and_then(Value::as_str) == Some(marker_id.as_str()))
    {
        catalog.push(json!({
            "id": marker_id,
            "name": name,
            "color": color,
        }));
        session.set_preference(CUSTOM_MARKERS_KEY, Value::Array(catalog.clone()))?;
    }

    Ok(json!({
        "topic": id_of(session, key),
        "markerId": marker_id,
        "name": name,
        "color": color,
        "customCount": catalog.len(),
    }))
}

// ---- 7. marker.legend ----

pub(super) fn marker_legend(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let prev = session.doc().sheets()[sheet_idx]
        .extra
        .get("legend")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let prev_visible = prev.get("visibility").and_then(Value::as_str) == Some("visible");
    let enabled = flag(args, "enabled").unwrap_or(!prev_visible);

    let mut next = prev;
    next.insert(
        "visibility".into(),
        json!(if enabled { "visible" } else { "hidden" }),
    );
    if let Some(marker_id) = text(args, "marker")
        && let Some(desc) = text(args, "description")
    {
        let mut descriptions = next
            .get("markers")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        descriptions.insert(marker_id.to_string(), json!({ "name": desc }));
        next.insert("markers".into(), Value::Object(descriptions));
    }

    set_field(
        session,
        Owner::Sheet(sheet_idx),
        "legend",
        Some(Value::Object(next.clone())),
    )?;

    Ok(json!({
        "sheetIndex": sheet_idx,
        "enabled": enabled,
        "legend": next,
    }))
}

// ---- 8. insert.sticker ----

pub(super) fn insert_sticker(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let sticker = text(args, "sticker")
        .ok_or_else(|| CommandError::BadArgs("缺少 sticker 标识".into()))?
        .trim();
    if sticker.is_empty() {
        return Err(CommandError::BadArgs("sticker 标识不能为空".into()));
    }
    let width = args.get("width").and_then(Value::as_u64).unwrap_or(64);
    let height = args.get("height").and_then(Value::as_u64).unwrap_or(64);
    let src = format!("xap:resources/stickers/{sticker}.svg");
    let mut img = Map::new();
    img.insert("src".into(), json!(src));
    img.insert("width".into(), json!(width));
    img.insert("height".into(), json!(height));
    img.insert("stickerId".into(), json!(sticker));
    set_field(
        session,
        Owner::Topic(key),
        "image",
        Some(Value::Object(img)),
    )?;

    Ok(json!({
        "topic": id_of(session, key),
        "sticker": sticker,
        "src": src,
        "width": width,
        "height": height,
    }))
}

// ---- 9. insert.illustration ----

pub(super) fn insert_illustration(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let illustration = text(args, "illustration")
        .ok_or_else(|| CommandError::BadArgs("缺少 illustration 标识".into()))?
        .trim();
    if illustration.is_empty() {
        return Err(CommandError::BadArgs("illustration 标识不能为空".into()));
    }
    let width = args.get("width").and_then(Value::as_u64).unwrap_or(160);
    let height = args.get("height").and_then(Value::as_u64).unwrap_or(120);
    let src = format!("xap:resources/illustrations/{illustration}.svg");
    let mut img = Map::new();
    img.insert("src".into(), json!(src));
    img.insert("width".into(), json!(width));
    img.insert("height".into(), json!(height));
    img.insert("illustrationId".into(), json!(illustration));
    set_field(
        session,
        Owner::Topic(key),
        "image",
        Some(Value::Object(img)),
    )?;

    Ok(json!({
        "topic": id_of(session, key),
        "illustration": illustration,
        "src": src,
        "width": width,
        "height": height,
    }))
}

// ---- 10. insert.localImage ----

pub(super) fn insert_local_image(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let path_str =
        text(args, "path").ok_or_else(|| CommandError::BadArgs("缺少本地图片 path".into()))?;
    let path = Path::new(path_str);
    let meta = std::fs::metadata(path)
        .map_err(|_| CommandError::BadArgs(format!("本地图片不存在：{path_str}")))?;
    if !meta.is_file() {
        return Err(CommandError::BadArgs(format!(
            "路径不是图片文件：{path_str}"
        )));
    }
    if meta.len() > MAX_RESOURCE_BYTES {
        return Err(CommandError::BadArgs(format!(
            "图片文件过大（{} 字节），超过单文件上限 {MAX_RESOURCE_BYTES} 字节",
            meta.len()
        )));
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if !matches!(
        ext.as_str(),
        "png" | "jpg" | "jpeg" | "svg" | "gif" | "webp"
    ) {
        return Err(CommandError::BadArgs(format!(
            "不支持的图片格式 .{ext}，支持 png/jpg/jpeg/svg/gif/webp"
        )));
    }
    let bytes = std::fs::read(path)?;
    let byte_len = bytes.len() as u64;
    let detected_dims = detect_image_dimensions(&bytes);
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| format!("image.{ext}"));
    let (entry_path, src) = session.stage_resource(bytes, Some(&file_name));
    let abs = std::path::absolute(path)?;
    let mut img = Map::new();
    img.insert("src".into(), json!(src));
    if let Some(w) = args
        .get("width")
        .and_then(Value::as_u64)
        .or_else(|| detected_dims.map(|(w, _)| w))
    {
        img.insert("width".into(), json!(w));
    }
    if let Some(h) = args
        .get("height")
        .and_then(Value::as_u64)
        .or_else(|| detected_dims.map(|(_, h)| h))
    {
        img.insert("height".into(), json!(h));
    }
    set_field(
        session,
        Owner::Topic(key),
        "image",
        Some(Value::Object(img)),
    )?;

    Ok(json!({
        "topic": id_of(session, key),
        "path": abs.display().to_string(),
        "src": src,
        "entry": entry_path,
        "bytes": byte_len,
        "format": ext,
        "embedded": true,
    }))
}

fn detect_image_dimensions(bytes: &[u8]) -> Option<(u64, u64)> {
    // PNG: 8 字节签名 + 4 字节长度 + "IHDR" + 4 字节宽 + 4 字节高
    if bytes.len() >= 24 && bytes.starts_with(b"\x89PNG\r\n\x1a\n") && &bytes[12..16] == b"IHDR" {
        let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        if w > 0 && h > 0 {
            return Some((u64::from(w), u64::from(h)));
        }
    }
    // GIF: "GIF87a"/"GIF89a" + 2 字节小端宽 + 2 字节小端高
    if bytes.len() >= 10 && (bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        let w = u16::from_le_bytes([bytes[6], bytes[7]]);
        let h = u16::from_le_bytes([bytes[8], bytes[9]]);
        if w > 0 && h > 0 {
            return Some((u64::from(w), u64::from(h)));
        }
    }
    // JPEG: 查找 SOF0/SOF1/SOF2 段读取宽高
    if bytes.len() >= 4 && bytes[0] == 0xFF && bytes[1] == 0xD8 {
        let mut i = 2;
        while i + 9 < bytes.len() {
            if bytes[i] != 0xFF {
                i += 1;
                continue;
            }
            while i < bytes.len() && bytes[i] == 0xFF {
                i += 1;
            }
            if i >= bytes.len() {
                break;
            }
            let marker = bytes[i];
            i += 1;
            if marker == 0xD9 || marker == 0xDA {
                break;
            }
            if i + 2 > bytes.len() {
                break;
            }
            let seg_len = usize::from(u16::from_be_bytes([bytes[i], bytes[i + 1]]));
            if seg_len < 2 || i + seg_len > bytes.len() {
                break;
            }
            if matches!(marker, 0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF)
                && seg_len >= 7
            {
                let h = u16::from_be_bytes([bytes[i + 3], bytes[i + 4]]);
                let w = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]);
                if w > 0 && h > 0 {
                    return Some((u64::from(w), u64::from(h)));
                }
            }
            i += seg_len;
        }
    }
    None
}

fn slugify(s: &str) -> String {
    let out: String = s
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = out.trim_matches('-');
    if trimmed.is_empty() {
        "marker".into()
    } else {
        trimmed.to_string()
    }
}
