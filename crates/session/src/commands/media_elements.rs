//! 媒体元素、自动填充、链接刷新、语音备注、自定义标记与图例、贴纸/插画/本地图片命令。

use super::{
    Args,
    fields::{Owner, array_field, set_array, set_extension, set_extension_with_refs, set_field},
    flag, id_of, index, required_topic, sheet, text,
};
use crate::{CommandError, Session};
use mm_model::Op;
use serde_json::{Map, Value, json};
use std::path::Path;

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

/// 解析音频资源字节：识别格式并尽量给出真实时长（毫秒）。
/// 返回 (format, duration_ms)。真实解码与出声属系统层，这里只做字节级校验。
pub(super) fn analyze_audio_bytes(bytes: &[u8]) -> (&'static str, Option<u64>) {
    // WAV/RIFF
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE" {
        return ("wav", detect_wav_duration_ms(bytes));
    }
    // MP3：帧同步 0xFFEx 或 ID3 标签头
    if bytes.len() >= 3 && &bytes[0..3] == b"ID3" {
        return ("mp3", None);
    }
    if bytes.len() >= 2 && bytes[0] == 0xFF && (bytes[1] & 0xE0) == 0xE0 {
        return ("mp3", None);
    }
    // M4A/MP4：ftyp box
    if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" {
        return ("m4a", detect_mp4_duration_ms(bytes));
    }
    // Ogg 容器
    if bytes.len() >= 4 && &bytes[0..4] == b"OggS" {
        return ("ogg", None);
    }
    // FLAC
    if bytes.len() >= 4 && &bytes[0..4] == b"fLaC" {
        return ("flac", None);
    }
    ("unknown", None)
}

/// 扫描 MP4/M4A 的 mvhd box 取时长（毫秒）。结构非法时返回 None。
fn detect_mp4_duration_ms(bytes: &[u8]) -> Option<u64> {
    let mut pos = 0usize;
    // 顶层与一层嵌套（moov 内）都扫，用显式区间栈而不是递归。
    let mut regions = vec![(pos, bytes.len(), false)];
    while let Some((start, end, inside_moov)) = regions.pop() {
        pos = start;
        while pos + 8 <= end.min(bytes.len()) {
            let size =
                u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]])
                    as usize;
            let kind = &bytes[pos + 4..pos + 8];
            if size < 8 || pos + size > bytes.len() {
                break;
            }
            match (kind, inside_moov) {
                (b"moov", false) => {
                    regions.push((pos + 8, pos + size, true));
                }
                (b"mvhd", true) => {
                    let body = pos + 8;
                    if body + 20 > bytes.len() {
                        return None;
                    }
                    let version = bytes[body];
                    let (timescale, duration) = if version == 1 {
                        if body + 32 > bytes.len() {
                            return None;
                        }
                        (
                            u32::from_be_bytes([
                                bytes[body + 20],
                                bytes[body + 21],
                                bytes[body + 22],
                                bytes[body + 23],
                            ]) as u64,
                            u64::from_be_bytes([
                                bytes[body + 24],
                                bytes[body + 25],
                                bytes[body + 26],
                                bytes[body + 27],
                                bytes[body + 28],
                                bytes[body + 29],
                                bytes[body + 30],
                                bytes[body + 31],
                            ]),
                        )
                    } else {
                        (
                            u32::from_be_bytes([
                                bytes[body + 12],
                                bytes[body + 13],
                                bytes[body + 14],
                                bytes[body + 15],
                            ]) as u64,
                            u32::from_be_bytes([
                                bytes[body + 16],
                                bytes[body + 17],
                                bytes[body + 18],
                                bytes[body + 19],
                            ]) as u64,
                        )
                    };
                    if timescale == 0 {
                        return None;
                    }
                    return Some(duration * 1000 / timescale);
                }
                _ => {}
            }
            pos += size;
        }
    }
    None
}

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

    let duration_ms = audio_ext
        .pointer("/content/0/durationMs")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let resource = audio_ext
        .pointer("/content/0/resource")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();

    // 引擎层真实校验：资源必须在包内可读，格式必须真实可识别。
    let entry = resource.strip_prefix("xap:");
    let (resource_ready, format, real_duration_ms) = match entry {
        Some(name) if !name.is_empty() => match session.package().entry_bytes(name) {
            Ok(Some(bytes)) => {
                let (fmt, dur) = analyze_audio_bytes(&bytes);
                (true, fmt, dur)
            }
            _ => (false, "missing", None),
        },
        _ => (false, "missing", None),
    };
    if matches!(action, "play") {
        if !resource_ready {
            return Err(CommandError::BadArgs(format!(
                "语音备注的音频资源 {resource} 不在文件包内或已损坏，无法播放"
            )));
        }
        if format == "unknown" {
            return Err(CommandError::BadArgs(
                "音频资源不是可识别的音频格式（wav/mp3/m4a/ogg/flac），拒绝播放".into(),
            ));
        }
    }

    let prev = session.preference(AUDIO_PLAYBACK_KEY).cloned();
    let prev_position = prev
        .as_ref()
        .and_then(|v| v.get("positionMs"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let playing = match action {
        "play" => true,
        "pause" | "stop" => false,
        _ => prev
            .as_ref()
            .and_then(|v| v.get("playing"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
    };
    let position_ms = match action {
        "play" => args.get("positionMs").and_then(Value::as_u64).unwrap_or(0),
        "stop" => 0,
        _ => args
            .get("positionMs")
            .and_then(Value::as_u64)
            .unwrap_or(prev_position),
    };

    let state = json!({
        "topic": id_of(session, key),
        "action": action,
        "playing": playing,
        "speed": speed,
        "positionMs": position_ms,
        "durationMs": duration_ms,
        "realDurationMs": real_duration_ms,
        "format": format,
        "resourceReady": resource_ready,
        "resource": resource,
        // 真实音频解码与输出属系统/桌面层，引擎层只校验资源并维护播放状态。
        "actualPlayback": false,
        "playbackHandoff": "desktop.audio_output",
    });
    session.set_preference(AUDIO_PLAYBACK_KEY, state.clone())?;
    Ok(state)
}

// ---- 6. marker.custom ----

const CUSTOM_GROUPS_FIELD: &str = "customMarkerGroups";

/// 校验并识别标记图片格式。返回 (格式扩展名, 真实图片字节)。
/// png/jpg 查魔数；svg 查 XML 声明与 <svg 标签；xrb 按 zip 容器解出第一张图片（仅支持 stored 条目，压缩条目如实报错）。
fn validate_marker_image(bytes: &[u8], ext_hint: &str) -> Result<(String, Vec<u8>), CommandError> {
    let ext = ext_hint.trim_start_matches('.').to_ascii_lowercase();
    match ext.as_str() {
        "png" => {
            if bytes.len() >= 8 && bytes[..8] == [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A] {
                Ok(("png".into(), bytes.to_vec()))
            } else {
                Err(CommandError::BadArgs(
                    "文件扩展名是 png 但内容不是有效的 PNG 图片".into(),
                ))
            }
        }
        "jpg" | "jpeg" => {
            if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
                Ok(("jpg".into(), bytes.to_vec()))
            } else {
                Err(CommandError::BadArgs(
                    "文件扩展名是 jpg 但内容不是有效的 JPEG 图片".into(),
                ))
            }
        }
        "svg" => {
            let head = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]);
            if head.contains("<svg") {
                Ok(("svg".into(), bytes.to_vec()))
            } else {
                Err(CommandError::BadArgs(
                    "文件扩展名是 svg 但内容不含 <svg> 元素".into(),
                ))
            }
        }
        "xrb" => extract_xrb_image(bytes),
        other => Err(CommandError::BadArgs(format!(
            "自定义标记只支持 png/jpg/svg/xrb，收到 .{other}"
        ))),
    }
}

/// xrb 资源包：zip 容器，取其中第一张 png/jpg/svg（stored 存储方式）。
fn extract_xrb_image(zip_bytes: &[u8]) -> Result<(String, Vec<u8>), CommandError> {
    if zip_bytes.len() < 4 || zip_bytes[0..2] != [0x50, 0x4B] {
        return Err(CommandError::BadArgs(
            "xrb 文件不是有效的 zip 资源包".into(),
        ));
    }
    let mut pos = 0usize;
    let mut deflated_found = false;
    while pos + 30 <= zip_bytes.len() {
        if zip_bytes[pos..pos + 4] != [0x50, 0x4B, 0x03, 0x04] {
            break;
        }
        let compression = u16::from_le_bytes([zip_bytes[pos + 8], zip_bytes[pos + 9]]);
        let size = u32::from_le_bytes([
            zip_bytes[pos + 18],
            zip_bytes[pos + 19],
            zip_bytes[pos + 20],
            zip_bytes[pos + 21],
        ]) as usize;
        let name_len = u16::from_le_bytes([zip_bytes[pos + 26], zip_bytes[pos + 27]]) as usize;
        let extra_len = u16::from_le_bytes([zip_bytes[pos + 28], zip_bytes[pos + 29]]) as usize;
        let name = String::from_utf8_lossy(
            &zip_bytes[pos + 30..(pos + 30 + name_len).min(zip_bytes.len())],
        )
        .into_owned();
        let data_start = pos + 30 + name_len + extra_len;
        if data_start + size > zip_bytes.len() {
            break;
        }
        let lower = name.to_ascii_lowercase();
        let ext = lower.rsplit('.').next().unwrap_or("");
        if matches!(ext, "png" | "jpg" | "jpeg" | "svg") {
            if compression == 0 {
                let body = zip_bytes[data_start..data_start + size].to_vec();
                let real_ext = if ext == "jpeg" { "jpg" } else { ext };
                // 解包后再按目标格式校验一次，防止包内伪装内容
                return validate_marker_image(&body, real_ext);
            }
            deflated_found = true;
        }
        pos = data_start + size;
    }
    if deflated_found {
        return Err(CommandError::BadArgs(
            "xrb 内的图片条目使用了压缩存储，当前导入器只支持 stored 条目（如实报错，不解压猜测）"
                .into(),
        ));
    }
    Err(CommandError::BadArgs(
        "xrb 资源包内没有找到 png/jpg/svg 图片".into(),
    ))
}

/// 程序化生成原创圆形徽标 SVG（自定义标记占位资源；非复制任何原版素材）。
fn generated_marker_svg(color: &str, name: &str) -> Vec<u8> {
    let initial: String = name
        .chars()
        .next()
        .map(|c| c.to_string())
        .unwrap_or_default();
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 16 16\"><circle cx=\"8\" cy=\"8\" r=\"7\" fill=\"{color}\"/><text x=\"8\" y=\"11\" text-anchor=\"middle\" font-size=\"8\" fill=\"#FFFFFF\" font-family=\"sans-serif\">{initial}</text></svg>"
    );
    svg.into_bytes()
}

fn read_custom_groups(session: &Session, sheet_idx: usize) -> Vec<Value> {
    session
        .doc()
        .sheets()
        .get(sheet_idx)
        .and_then(|sh| sh.extra.get(CUSTOM_GROUPS_FIELD))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn write_custom_groups(
    session: &mut Session,
    sheet_idx: usize,
    groups: Vec<Value>,
) -> Result<bool, CommandError> {
    if groups.is_empty() {
        set_field(session, Owner::Sheet(sheet_idx), CUSTOM_GROUPS_FIELD, None)
    } else {
        set_field(
            session,
            Owner::Sheet(sheet_idx),
            CUSTOM_GROUPS_FIELD,
            Some(Value::Array(groups)),
        )
    }
}

fn find_marker_group(groups: &[Value], marker_id: &str) -> Option<(usize, usize)> {
    for (gi, g) in groups.iter().enumerate() {
        if let Some(arr) = g.get("markers").and_then(Value::as_array) {
            for (mi, m) in arr.iter().enumerate() {
                if m.get("id").and_then(Value::as_str) == Some(marker_id) {
                    return Some((gi, mi));
                }
            }
        }
    }
    None
}

/// 主题所在画布序号。
fn sheet_of_key(session: &Session, key: mm_model::TopicKey) -> Result<usize, CommandError> {
    session
        .doc()
        .sheet_of(key)
        .ok_or(mm_model::ModelError::NoSuchSheet)
        .map_err(CommandError::from)
}

/// 确保分组存在并返回其下标；不存在时追加创建。
fn ensure_group(groups: &mut Vec<Value>, group: &str) -> usize {
    if let Some(idx) = groups
        .iter()
        .position(|g| g.get("id").and_then(Value::as_str) == Some(group))
    {
        return idx;
    }
    groups.push(json!({ "id": group, "markers": [] }));
    groups.len() - 1
}

/// 组内互斥地把自定义标记应用到主题：同一自定义组内的其他标记被替换。
fn apply_custom_marker_to_topic(
    session: &mut Session,
    key: mm_model::TopicKey,
    marker_id: &str,
) -> Result<bool, CommandError> {
    let sheet_idx = sheet_of_key(session, key)?;
    let groups = read_custom_groups(session, sheet_idx);
    let Some((gi, _)) = find_marker_group(&groups, marker_id) else {
        return Err(CommandError::BadArgs(format!(
            "标记 {marker_id} 不在本画布的 customMarkerGroups 中"
        )));
    };
    let same_group_ids: Vec<String> = groups[gi]
        .get("markers")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|m| m.get("id").and_then(Value::as_str).map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let owner = Owner::Topic(key);
    let mut items = array_field(session, owner, "markers")?;
    if items
        .iter()
        .any(|m| m.get("markerId").and_then(Value::as_str) == Some(marker_id))
    {
        return Ok(false);
    }
    let same_group = |m: &Value| {
        m.get("markerId")
            .and_then(Value::as_str)
            .is_some_and(|id| same_group_ids.iter().any(|g| g == id))
    };
    match items.iter().position(same_group) {
        Some(at) => {
            items.retain(|m| !same_group(m));
            items.insert(at, json!({ "markerId": marker_id }));
        }
        None => items.push(json!({ "markerId": marker_id })),
    }
    set_array(session, owner, "markers", items)
}

pub(super) fn marker_custom(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let action = text(args, "action");
    match action {
        Some("import") => marker_custom_import(session, args),
        Some("apply") => marker_custom_apply(session, args),
        Some("createGroup") => marker_custom_create_group(session, args),
        Some("renameGroup") => marker_custom_rename_group(session, args),
        Some("deleteGroup") => marker_custom_delete_group(session, args),
        Some("move") => marker_custom_move(session, args),
        Some("list") => marker_custom_list(session, args),
        Some(other) => Err(CommandError::BadArgs(format!(
            "action 仅支持 import/apply/createGroup/renameGroup/deleteGroup/move/list，收到 {other}"
        ))),
        None => marker_custom_legacy(session, args),
    }
}

/// 导入 png/jpg/svg/xrb 图片为自定义标记，字节真实打包进文件包。
fn marker_custom_import(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let path_str =
        text(args, "path").ok_or_else(|| CommandError::BadArgs("缺少标记图片路径 path".into()))?;
    let path = Path::new(path_str);
    let meta = std::fs::metadata(path)
        .map_err(|_| CommandError::BadArgs(format!("标记图片文件不存在：{path_str}")))?;
    if !meta.is_file() {
        return Err(CommandError::BadArgs(format!(
            "标记图片路径不是文件：{path_str}"
        )));
    }
    if meta.len() > 1024 * 1024 {
        return Err(CommandError::BadArgs("标记图片超过 1 MiB 上限".into()));
    }
    let raw = std::fs::read(path)?;
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (format, bytes) = validate_marker_image(&raw, &ext)?;

    let name = text(args, "name")
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            path.file_stem()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "标记".into())
        });
    let group = text(args, "group").unwrap_or("custom");
    let marker_id = text(args, "id")
        .map(str::to_string)
        .unwrap_or_else(|| format!("custom-{}", slugify(&name)));

    let mut groups = read_custom_groups(session, sheet_idx);
    if find_marker_group(&groups, &marker_id).is_some() && flag(args, "overwrite") != Some(true) {
        return Err(CommandError::BadArgs(format!(
            "标记 {marker_id} 已存在；确认覆盖请传 overwrite: true"
        )));
    }

    let file_name = format!("marker-{marker_id}.{format}");
    let (_entry, resource) = session.stage_resource(bytes, Some(&file_name));

    // 写 customMarkerGroups（docs/format/02 §11.3：[{id, markers:[{id, name, resource}]}]）。
    if let Some((gi, mi)) = find_marker_group(&groups, &marker_id) {
        if let Some(arr) = groups[gi].get_mut("markers").and_then(Value::as_array_mut)
            && let Some(slot) = arr.get_mut(mi)
        {
            *slot = json!({ "id": marker_id, "name": name, "resource": resource });
        }
    } else {
        let gi = ensure_group(&mut groups, group);
        if let Some(arr) = groups[gi].get_mut("markers").and_then(Value::as_array_mut) {
            arr.push(json!({ "id": marker_id, "name": name, "resource": resource }));
        }
    }
    write_custom_groups(session, sheet_idx, groups)?;

    Ok(json!({
        "sheetIndex": sheet_idx,
        "markerId": marker_id,
        "name": name,
        "group": group,
        "format": format,
        "resource": resource,
        "bytes": meta.len(),
    }))
}

fn marker_custom_apply(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let marker_id = text(args, "markerId")
        .or_else(|| text(args, "id"))
        .ok_or_else(|| CommandError::BadArgs("缺少 markerId".into()))?;
    let changed = apply_custom_marker_to_topic(session, key, marker_id)?;
    Ok(json!({
        "topic": id_of(session, key),
        "markerId": marker_id,
        "changed": changed,
    }))
}

fn marker_custom_create_group(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let group = text(args, "group")
        .map(str::trim)
        .filter(|g| !g.is_empty())
        .ok_or_else(|| CommandError::BadArgs("缺少非空分组名 group".into()))?;
    let mut groups = read_custom_groups(session, sheet_idx);
    if groups
        .iter()
        .any(|g| g.get("id").and_then(Value::as_str) == Some(group))
    {
        return Err(CommandError::BadArgs(format!("分组 {group} 已存在")));
    }
    groups.push(json!({ "id": group, "markers": [] }));
    write_custom_groups(session, sheet_idx, groups)?;
    Ok(json!({ "sheetIndex": sheet_idx, "group": group, "created": true }))
}

fn marker_custom_rename_group(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let group =
        text(args, "group").ok_or_else(|| CommandError::BadArgs("缺少原分组名 group".into()))?;
    let new_name = text(args, "newName")
        .or_else(|| text(args, "to"))
        .map(str::trim)
        .filter(|g| !g.is_empty())
        .ok_or_else(|| CommandError::BadArgs("缺少新分组名 newName".into()))?;
    let mut groups = read_custom_groups(session, sheet_idx);
    let Some(gi) = groups
        .iter()
        .position(|g| g.get("id").and_then(Value::as_str) == Some(group))
    else {
        return Err(CommandError::BadArgs(format!("分组 {group} 不存在")));
    };
    if group != new_name
        && groups
            .iter()
            .any(|g| g.get("id").and_then(Value::as_str) == Some(new_name))
    {
        return Err(CommandError::BadArgs(format!("分组 {new_name} 已存在")));
    }
    groups[gi]
        .as_object_mut()
        .map(|obj| obj.insert("id".into(), json!(new_name)));
    write_custom_groups(session, sheet_idx, groups)?;
    Ok(json!({ "sheetIndex": sheet_idx, "renamed": true, "from": group, "to": new_name }))
}

fn marker_custom_delete_group(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let group =
        text(args, "group").ok_or_else(|| CommandError::BadArgs("缺少分组名 group".into()))?;
    let mut groups = read_custom_groups(session, sheet_idx);
    let Some(gi) = groups
        .iter()
        .position(|g| g.get("id").and_then(Value::as_str) == Some(group))
    else {
        return Err(CommandError::BadArgs(format!("分组 {group} 不存在")));
    };
    let ids: Vec<String> = groups[gi]
        .get("markers")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|m| m.get("id").and_then(Value::as_str).map(str::to_string))
                .collect()
        })
        .unwrap_or_default();

    // 扫描画布实际引用（显式栈遍历）
    let root = session.doc().sheets()[sheet_idx].root;
    let mut in_use = Vec::new();
    for key in session.doc().walk(root) {
        if let Some(t) = session.doc().topic(key)
            && let Some(arr) = t.extra.get("markers").and_then(Value::as_array)
        {
            for m in arr {
                if let Some(id) = m.get("markerId").and_then(Value::as_str)
                    && ids.iter().any(|x| x == id)
                {
                    in_use.push((key, id.to_string()));
                }
            }
        }
    }
    if !in_use.is_empty() && flag(args, "force") != Some(true) {
        return Err(CommandError::BadArgs(format!(
            "分组 {group} 中的标记仍被 {} 处引用；确认删除并清除引用请传 force: true",
            in_use.len()
        )));
    }

    groups.remove(gi);
    write_custom_groups(session, sheet_idx, groups)?;
    // force：清除主题上的引用
    for (key, _) in in_use {
        let owner = Owner::Topic(key);
        let mut items = array_field(session, owner, "markers")?;
        items.retain(|m| {
            m.get("markerId")
                .and_then(Value::as_str)
                .is_none_or(|id| !ids.iter().any(|x| x == id))
        });
        set_array(session, owner, "markers", items)?;
    }
    // 资源字节保留在包内：数据不丢原则
    Ok(json!({
        "sheetIndex": sheet_idx,
        "group": group,
        "deleted": true,
        "removedReferences": true,
        "resourcesRetained": true,
    }))
}

fn marker_custom_move(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let marker_id = text(args, "markerId")
        .or_else(|| text(args, "id"))
        .ok_or_else(|| CommandError::BadArgs("缺少 markerId".into()))?;
    let to_group = text(args, "toGroup")
        .map(str::trim)
        .filter(|g| !g.is_empty())
        .ok_or_else(|| CommandError::BadArgs("缺少目标分组 toGroup".into()))?;
    let mut groups = read_custom_groups(session, sheet_idx);
    let Some((gi, mi)) = find_marker_group(&groups, marker_id) else {
        return Err(CommandError::BadArgs(format!("标记 {marker_id} 不存在")));
    };
    let marker = groups[gi]
        .get("markers")
        .and_then(Value::as_array)
        .and_then(|arr| arr.get(mi))
        .cloned()
        .ok_or_else(|| CommandError::Internal("读取标记失败".into()))?;
    let from_group = groups[gi]
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    if from_group == to_group {
        return Ok(json!({ "moved": false, "markerId": marker_id, "group": to_group }));
    }
    if let Some(arr) = groups[gi].get_mut("markers").and_then(Value::as_array_mut) {
        arr.remove(mi);
    }
    let tgt = ensure_group(&mut groups, to_group);
    if let Some(arr) = groups[tgt].get_mut("markers").and_then(Value::as_array_mut) {
        arr.push(marker);
    }
    write_custom_groups(session, sheet_idx, groups)?;
    Ok(json!({
        "sheetIndex": sheet_idx,
        "moved": true,
        "markerId": marker_id,
        "fromGroup": from_group,
        "toGroup": to_group,
    }))
}

fn marker_custom_list(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let groups = read_custom_groups(session, sheet_idx);
    Ok(json!({
        "sheetIndex": sheet_idx,
        "count": groups.len(),
        "groups": groups,
    }))
}

/// 兼容旧调用形态（name+color）：升级为真实分组 + 程序化原创矢量资源真实打包。
fn marker_custom_legacy(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let name = text(args, "name")
        .ok_or_else(|| CommandError::BadArgs("缺少自定义标记名称 name".into()))?
        .trim()
        .to_string();
    if name.is_empty() {
        return Err(CommandError::BadArgs("自定义标记名称不能为空".into()));
    }
    let color = text(args, "color").unwrap_or("#4F46E5");
    let marker_id = text(args, "id")
        .map(str::to_string)
        .unwrap_or_else(|| format!("custom-{}", slugify(&name)));
    let sheet_idx = sheet_of_key(session, key)?;

    let mut groups = read_custom_groups(session, sheet_idx);
    let mut resource = String::new();
    if let Some((gi, mi)) = find_marker_group(&groups, &marker_id) {
        resource = groups[gi]
            .get("markers")
            .and_then(Value::as_array)
            .and_then(|arr| arr.get(mi))
            .and_then(|m| m.get("resource"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
    }
    if resource.is_empty() {
        // 程序化生成原创 SVG 徽标（颜色参数化 + 首字符），真实打包进文件包。
        let svg_bytes = generated_marker_svg(color, &name);
        let file_name = format!("marker-{marker_id}.svg");
        let (_entry, uri) = session.stage_resource(svg_bytes, Some(&file_name));
        resource = uri;
        let gi = ensure_group(&mut groups, "custom");
        if let Some(arr) = groups[gi].get_mut("markers").and_then(Value::as_array_mut) {
            arr.push(json!({ "id": marker_id, "name": name, "resource": resource }));
        }
        write_custom_groups(session, sheet_idx, groups)?;
    }

    let changed = apply_custom_marker_to_topic(session, key, &marker_id)?;

    Ok(json!({
        "topic": id_of(session, key),
        "markerId": marker_id,
        "name": name,
        "color": color,
        "resource": resource,
        "changed": changed,
    }))
}

// ---- 7. marker.legend ----

/// 画布内全部主题实际使用的标记统计（显式栈遍历）：markerId → (使用次数, 首次出现的主题 id)。
fn collect_marker_usage(session: &Session, sheet_idx: usize) -> Vec<(String, u64, String)> {
    let doc = session.doc();
    let root = doc.sheets()[sheet_idx].root;
    let mut order: Vec<String> = Vec::new();
    let mut counts: std::collections::HashMap<String, (u64, String)> =
        std::collections::HashMap::new();
    for key in doc.walk(root) {
        let Some(t) = doc.topic(key) else {
            continue;
        };
        let Some(arr) = t.extra.get("markers").and_then(Value::as_array) else {
            continue;
        };
        for m in arr {
            let Some(id) = m.get("markerId").and_then(Value::as_str) else {
                continue;
            };
            match counts.get_mut(id) {
                Some((n, _)) => *n += 1,
                None => {
                    order.push(id.to_string());
                    counts.insert(id.to_string(), (1, t.id.clone()));
                }
            }
        }
    }
    order
        .into_iter()
        .filter_map(|id| counts.get(&id).map(|(n, topic)| (id, *n, topic.clone())))
        .collect()
}

pub(super) fn marker_legend(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let prev = session.doc().sheets()[sheet_idx]
        .extra
        .get("legend")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let prev_visible = prev.get("visibility").and_then(Value::as_str) == Some("visible");
    // enabled 未给时保持当前可见性（首次默认可见），移动位置或写说明不会误触开关。
    let enabled = flag(args, "enabled").unwrap_or(prev_visible || !prev.contains_key("visibility"));

    let mut next = prev;
    next.insert(
        "visibility".into(),
        json!(if enabled { "visible" } else { "hidden" }),
    );
    // 图例位置（可移动）：x/y 任一给出即更新，未给保留旧值。
    let x = args.get("x").and_then(Value::as_f64);
    let y = args.get("y").and_then(Value::as_f64);
    if x.is_some() || y.is_some() {
        let mut pos = next
            .get("position")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        if let Some(v) = x {
            pos.insert("x".into(), json!(v));
        }
        if let Some(v) = y {
            pos.insert("y".into(), json!(v));
        }
        next.insert("position".into(), Value::Object(pos));
    }
    // 说明文字覆盖表（保持旧键名 markers 兼容）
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

    // 真实统计画布使用的标记并生成图例条目：内容随使用情况实时计算。
    let usage = collect_marker_usage(session, sheet_idx);
    let custom_groups = read_custom_groups(session, sheet_idx);
    let descriptions = next
        .get("markers")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let mut entries = Vec::new();
    for (id, count, topic_id) in &usage {
        let custom_hit = find_marker_group(&custom_groups, id);
        let builtin_group = super::elements::marker_groups()
            .iter()
            .find(|(_, ids)| ids.iter().any(|x| x == id))
            .map(|(g, _)| *g);
        let (kind, default_name, group) = if let Some((gi, mi)) = custom_hit {
            let nm = custom_groups[gi]
                .get("markers")
                .and_then(Value::as_array)
                .and_then(|arr| arr.get(mi))
                .and_then(|m| m.get("name"))
                .and_then(Value::as_str)
                .unwrap_or(id)
                .to_string();
            let gid = custom_groups[gi]
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("custom")
                .to_string();
            ("custom", nm, gid)
        } else if let Some(g) = builtin_group {
            ("builtin", id.to_string(), g.to_string())
        } else {
            ("unknown", id.to_string(), String::new())
        };
        let display = descriptions
            .get(id)
            .and_then(|d| d.get("name"))
            .and_then(Value::as_str)
            .unwrap_or(&default_name)
            .to_string();
        entries.push(json!({
            "markerId": id,
            "kind": kind,
            "group": group,
            "count": count,
            "name": display,
            "firstTopic": topic_id,
        }));
    }
    next.insert("entries".into(), Value::Array(entries.clone()));

    set_field(
        session,
        Owner::Sheet(sheet_idx),
        "legend",
        Some(Value::Object(next.clone())),
    )?;

    Ok(json!({
        "sheetIndex": sheet_idx,
        "enabled": enabled,
        "count": entries.len(),
        "entries": entries,
        "legend": next,
        // 导出/画布上的图例绘制属渲染层接线（W2/桌面），引擎层如实报告边界。
        "renderedByExport": false,
        "renderHandoff": "export-and-desktop",
    }))
}

// ---- 8. insert.sticker ----

/// 贴纸/插画统一插入：从原创矢量素材库取真实 SVG 字节，打包进文件包并写 image 对象。
fn insert_art_asset(session: &mut Session, args: &Args, kind: &str) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let query_field = if kind == "sticker" {
        "sticker"
    } else {
        "illustration"
    };
    let raw = text(args, query_field)
        .unwrap_or_default()
        .trim()
        .to_string();
    if raw.is_empty() {
        return Err(CommandError::BadArgs(format!("缺少 {query_field} 标识")));
    }

    // 特殊指令：category/list 与关键词搜索如实返回真实目录内容。
    if raw == ":categories" {
        let categories = super::art_assets::categories_json(kind);
        return Ok(json!({
            "changed": false,
            "categories": categories,
        }));
    }
    if let Some(q) = raw.strip_prefix(":search ") {
        let catalog = if kind == "sticker" {
            super::art_assets::stickers()
        } else {
            super::art_assets::illustrations()
        };
        let hits = super::art_assets::search(catalog, q, text(args, "category"));
        return Ok(json!({
            "changed": false,
            "query": q,
            "count": hits.len(),
            "matches": hits.iter().map(|a| super::art_assets::asset_json(a)).collect::<Vec<_>>(),
        }));
    }

    let (svg_bytes, display_name) = if kind == "sticker" {
        super::art_assets::sticker_svg_bytes(&raw).ok_or_else(|| {
            let catalog = super::art_assets::stickers();
            let hint = super::art_assets::search(catalog, &raw, None);
            let suggestion = hint
                .first()
                .map(|a| format!("；相近的有 {}", a.id))
                .unwrap_or_default();
            CommandError::BadArgs(format!(
                "贴纸库中没有 {raw}{suggestion}；用 :categories 查看 13 类目录、:search <关键词> 检索"
            ))
        })?
    } else {
        super::art_assets::illustration_svg_bytes(&raw).ok_or_else(|| {
            CommandError::BadArgs(format!(
                "插画库中没有 {raw}；用 :categories 查看 12 类目录、:search <关键词> 检索"
            ))
        })?
    };

    let width = args
        .get("width")
        .and_then(Value::as_u64)
        .unwrap_or(if kind == "sticker" { 64 } else { 160 });
    let height = args
        .get("height")
        .and_then(Value::as_u64)
        .unwrap_or(if kind == "sticker" { 64 } else { 120 });

    // 真实打包 SVG 字节进文件包（数据随文件走）。
    let file_name = format!("{kind}-{raw}.svg");
    let (_entry, src) = session.stage_resource(svg_bytes, Some(&file_name));

    let mut img = Map::new();
    img.insert("src".into(), json!(src));
    img.insert("width".into(), json!(width));
    img.insert("height".into(), json!(height));
    img.insert("align".into(), json!("right"));
    img.insert(
        if kind == "sticker" {
            "stickerId"
        } else {
            "illustrationId"
        }
        .into(),
        json!(raw),
    );
    set_field(
        session,
        Owner::Topic(key),
        "image",
        Some(Value::Object(img)),
    )?;

    Ok(json!({
        "topic": id_of(session, key),
        query_field: raw,
        "name": display_name,
        "src": src,
        "width": width,
        "height": height,
        "packaged": true,
    }))
}

pub(super) fn insert_sticker(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    insert_art_asset(session, args, "sticker")
}

// ---- 9. insert.illustration ----

pub(super) fn insert_illustration(
    session: &mut Session,
    args: &Args,
) -> Result<Value, CommandError> {
    insert_art_asset(session, args, "illustration")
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

pub(crate) fn detect_image_dimensions(bytes: &[u8]) -> Option<(u64, u64)> {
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
    // ASCII 字母数字原样保留；其余字符用其 Unicode 码位十六进制转写，避免中文名全部坍缩成同一个 id。
    let mut out = String::new();
    for c in s.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if c.is_whitespace() || matches!(c, '-' | '_' | ' ') {
            out.push('-');
        } else {
            out.push_str(&format!("-u{:x}-", c as u32));
        }
    }
    while out.contains("--") {
        out = out.replace("--", "-");
    }
    let trimmed = out.trim_matches('-');
    if trimmed.is_empty() {
        "marker".into()
    } else {
        trimmed.to_string()
    }
}
