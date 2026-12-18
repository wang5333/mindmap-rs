//! 网格/矩阵样式、富文本笔记、语音/方程/图片旋转与嵌入链接引擎命令（Module D）：
//! - 网格与矩阵样式：`style.grid.cellFill`、`style.grid.cellBorder`、`style.matrix.borders`
//! - 富文本笔记与多媒体：`note.richText`、`audio.remove`、`insert.equation`、`equation.resize`、`image.rotateLeft`
//! - 嵌入链接与链接操作：`insert.embedLink`、`link.open`

use super::fields::{
    Owner, extension, field, object_field, set_extension, set_field, unknown_shape,
};
use super::{Args, id_of, required_topic, text};
use crate::{CommandError, Session};
use mm_model::TopicKey;
use serde_json::{Map, Value, json};

const EXTENDED_STYLE_PROVIDER: &str = "org.xmind.ui.extended-style";
const AUDIO_NOTES_PROVIDER: &str = "org.xmind.ui.audionotes";
const EQUATION_PROVIDER: &str = "org.xmind.ui.equation";
const MATHJAX_PROVIDER: &str = "org.xmind.ui.mathJax";
const LINK_PREVIEW_PROVIDER: &str = "org.xmind.ui.linkPreview";

const LINE_PATTERNS: &[&str] = &[
    "none",
    "solid",
    "dash",
    "dot",
    "dash-dot",
    "dash-dot-dot",
    "round-dot",
    "handdrawn-solid",
    "handdrawn-dash",
];

const FILL_PATTERNS: &[&str] = &[
    "none",
    "solid",
    "solid-hand-drawn",
    "hachure",
    "hachure-left-hand",
    "hachure-thin",
    "crossing",
    "crossing-thin",
];

const EMBED_DEFAULT_WIDTH: u64 = 480;
const EMBED_DEFAULT_HEIGHT: u64 = 271;
const EMBED_MIN_SIZE: f64 = 100.0;
const EMBED_MAX_SIZE: f64 = 1920.0;

fn one_of(value: &str, choices: &[&str], what: &str) -> Result<String, CommandError> {
    if choices.contains(&value) {
        Ok(value.to_string())
    } else {
        Err(CommandError::BadArgs(format!(
            "{value} 不是有效的{what}，可用：{}",
            choices.join("、")
        )))
    }
}

fn color_or_none(value: &str) -> Result<String, CommandError> {
    let hex = value.strip_prefix('#').unwrap_or("");
    if value == "none"
        || ((hex.len() == 6 || hex.len() == 8) && hex.chars().all(|c| c.is_ascii_hexdigit()))
    {
        Ok(value.to_string())
    } else {
        Err(CommandError::BadArgs(format!(
            "{value} 不是有效的颜色（#RRGGBB、#RRGGBBAA 或 none）"
        )))
    }
}

fn length(value: &str) -> Result<String, CommandError> {
    let number = value.strip_suffix("pt").unwrap_or(value);
    let well_formed = !number.is_empty()
        && number.chars().all(|c| c.is_ascii_digit() || c == '.')
        && number.matches('.').count() <= 1
        && !number.starts_with('.')
        && !number.ends_with('.');
    if well_formed && number.parse::<f64>().is_ok() {
        Ok(value.to_string())
    } else {
        Err(CommandError::BadArgs(format!(
            "{value} 不是有效的长度（如 2、1.5、2pt）"
        )))
    }
}

fn opt_prop(
    args: &Args,
    name: &str,
    check: fn(&str) -> Result<String, CommandError>,
) -> Result<Option<Option<String>>, CommandError> {
    match text(args, name) {
        None => Ok(None),
        Some("") => Ok(Some(None)),
        Some(raw) => Ok(Some(Some(check(raw)?))),
    }
}

fn opt_f64(args: &Args, name: &str) -> Result<Option<f64>, CommandError> {
    match args.get(name) {
        None => Ok(None),
        Some(v) => v
            .as_f64()
            .filter(|n| n.is_finite())
            .map(Some)
            .ok_or_else(|| CommandError::BadArgs(format!("{name} 必须是有限数字"))),
    }
}

fn json_number_from_f64(value: f64) -> Value {
    if value.fract() == 0.0 && value >= 0.0 && value <= (u64::MAX as f64) {
        json!(value as u64)
    } else {
        json!(value)
    }
}

fn update_extended_style_many(
    session: &mut Session,
    owner: Owner,
    updates: &[(&str, Option<Value>)],
) -> Result<(bool, Value), CommandError> {
    let mut map = match extension(session, owner, EXTENDED_STYLE_PROVIDER)? {
        None => Map::new(),
        Some((_, Value::Object(m))) => m,
        Some(_) => return Err(unknown_shape(EXTENDED_STYLE_PROVIDER)),
    };
    let prev = map.clone();
    for (k, v) in updates {
        match v {
            Some(val) => {
                map.insert((*k).to_string(), val.clone());
            }
            None => {
                map.shift_remove(*k);
            }
        }
    }
    if map == prev {
        return Ok((false, Value::Object(map)));
    }
    let next_ext = (!map.is_empty()).then(|| Value::Object(map.clone()));
    let changed = set_extension(session, owner, EXTENDED_STYLE_PROVIDER, next_ext)?;
    Ok((changed, Value::Object(map)))
}

/// 1. `style.grid.cellFill`：设置或清除网格单元格填充颜色与填充方式。
pub(super) fn grid_cell_fill(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let mut updates = Vec::new();
    if let Some(v) = opt_prop(args, "color", color_or_none)? {
        updates.push(("grid-cell-fill-color", v.map(Value::String)));
    }
    if let Some(v) = opt_prop(args, "pattern", |s| one_of(s, FILL_PATTERNS, "填充方式"))? {
        updates.push(("grid-cell-fill-pattern", v.map(Value::String)));
    }
    if updates.is_empty() {
        return Err(CommandError::BadArgs(
            "color 和 pattern 至少提供一个".into(),
        ));
    }
    let (changed, content) = update_extended_style_many(session, Owner::Topic(key), &updates)?;
    Ok(json!({ "changed": changed, "content": content }))
}

/// 2. `style.grid.cellBorder`：设置或清除网格单元格边框颜色、粗细与线型。
pub(super) fn grid_cell_border(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let mut updates = Vec::new();
    if let Some(v) = opt_prop(args, "color", color_or_none)? {
        updates.push(("grid-cell-border-line-color", v.map(Value::String)));
    }
    if let Some(v) = opt_prop(args, "width", length)? {
        updates.push(("grid-cell-border-line-width", v.map(Value::String)));
    }
    if let Some(v) = opt_prop(args, "pattern", |s| one_of(s, LINE_PATTERNS, "线型"))? {
        updates.push(("grid-cell-border-line-pattern", v.map(Value::String)));
    }
    if updates.is_empty() {
        return Err(CommandError::BadArgs(
            "color、width、pattern 至少提供一个".into(),
        ));
    }
    let (changed, content) = update_extended_style_many(session, Owner::Topic(key), &updates)?;
    Ok(json!({ "changed": changed, "content": content }))
}

/// 3. `style.matrix.borders`：设置或清除矩阵单元格边框合并方式（`merged` / `unmerged`）。
pub(super) fn matrix_borders(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let value = match text(args, "value") {
        None | Some("") => None,
        Some(raw) => Some(Value::String(one_of(
            raw,
            &["merged", "unmerged"],
            "矩阵边框模式",
        )?)),
    };
    let (changed, content) = update_extended_style_many(
        session,
        Owner::Topic(key),
        &[("matrix-cell-merging", value.clone())],
    )?;
    Ok(json!({ "value": value, "changed": changed, "content": content }))
}

fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

/// 4. `note.richText`：写入富文本笔记（同步生成 `plain`、`ops` 与 `realHTML`）；空数组移除笔记。
pub(super) fn note_rich_text(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let ops_arr = args
        .get("ops")
        .and_then(Value::as_array)
        .ok_or_else(|| CommandError::BadArgs("ops 必须是富文本操作数组".into()))?;

    if ops_arr.is_empty() {
        let changed = set_field(session, Owner::Topic(key), "notes", None)?;
        return Ok(json!({ "changed": changed, "plain": null, "html": null }));
    }

    let mut plain = String::new();
    let mut html_body = String::new();
    let mut normalized_ops = Vec::with_capacity(ops_arr.len());

    for item in ops_arr {
        let obj = item
            .as_object()
            .ok_or_else(|| CommandError::BadArgs("ops 每项必须是对象".into()))?;
        let insert = obj
            .get("insert")
            .and_then(Value::as_str)
            .ok_or_else(|| CommandError::BadArgs("ops 每项必须包含字符串字段 insert".into()))?;
        plain.push_str(insert);

        let mut norm_op = Map::new();
        norm_op.insert("insert".into(), Value::String(insert.to_string()));

        let mut piece = escape_html(insert).replace('\n', "<br/>");
        if let Some(attrs_val) = obj.get("attributes") {
            let attrs = attrs_val
                .as_object()
                .ok_or_else(|| CommandError::BadArgs("attributes 必须是对象".into()))?;
            let mut norm_attrs = Map::new();
            if let Some(b) = attrs.get("bold").and_then(Value::as_bool)
                && b
            {
                norm_attrs.insert("bold".into(), Value::Bool(true));
                piece = format!("<strong>{piece}</strong>");
            }
            if let Some(i) = attrs.get("italic").and_then(Value::as_bool)
                && i
            {
                norm_attrs.insert("italic".into(), Value::Bool(true));
                piece = format!("<em>{piece}</em>");
            }
            if let Some(u) = attrs.get("underline").and_then(Value::as_bool)
                && u
            {
                norm_attrs.insert("underline".into(), Value::Bool(true));
                piece = format!("<u>{piece}</u>");
            }
            if let Some(st) = attrs.get("strike").and_then(Value::as_bool)
                && st
            {
                norm_attrs.insert("strike".into(), Value::Bool(true));
                piece = format!("<s>{piece}</s>");
            }
            if let Some(link) = attrs.get("link").and_then(Value::as_str) {
                let lower = link.to_ascii_lowercase();
                if !lower.starts_with("http://") && !lower.starts_with("https://") {
                    return Err(CommandError::BadArgs(format!(
                        "富文本链接仅支持 http:// 或 https://，收到 {link}"
                    )));
                }
                norm_attrs.insert("link".into(), Value::String(link.to_string()));
                piece = format!(r#"<a href="{}">{piece}</a>"#, escape_html(link));
            }
            if let Some(list) = attrs.get("list").and_then(Value::as_str) {
                let valid = one_of(list, &["bullet", "ordered"], "列表类型")?;
                norm_attrs.insert("list".into(), Value::String(valid.clone()));
                let tag = if valid == "ordered" { "ol" } else { "ul" };
                piece = format!("<{tag}><li>{piece}</li></{tag}>");
            }
            if !norm_attrs.is_empty() {
                norm_op.insert("attributes".into(), Value::Object(norm_attrs));
            }
        }
        html_body.push_str(&piece);
        normalized_ops.push(Value::Object(norm_op));
    }

    let html = format!("<p>{html_body}</p>");
    let notes_val = json!({
        "plain": { "content": plain },
        "ops": { "ops": normalized_ops },
        "realHTML": { "content": html },
    });
    let changed = set_field(session, Owner::Topic(key), "notes", Some(notes_val))?;
    Ok(json!({
        "changed": changed,
        "plain": plain,
        "html": html,
    }))
}

/// 5. `audio.remove`：移除主题上的语音备注扩展（`org.xmind.ui.audionotes`），保留包内共享资源。
pub(super) fn audio_remove(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let owner = Owner::Topic(key);
    if extension(session, owner, AUDIO_NOTES_PROVIDER)?.is_none() {
        return Err(CommandError::BadArgs("该主题没有语音备注".into()));
    }
    let changed = set_extension(session, owner, AUDIO_NOTES_PROVIDER, None)?;
    Ok(json!({ "topic": id_of(session, key), "changed": changed }))
}

/// 6. `insert.equation`：真实排版 LaTeX 为矢量 SVG 并以 isMathJaxImage 图片打包（`org.xmind.ui.mathJax`）。
pub(super) fn insert_equation(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let latex = text(args, "latex")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| CommandError::BadArgs("latex 不能为空".into()))?;
    let size = text(args, "size");
    if let Some(sz) = size
        && !matches!(sz, "small" | "medium" | "large")
    {
        return Err(CommandError::BadArgs(format!(
            "size 仅支持 small/medium/large，收到 {sz}"
        )));
    }

    // 真实排版：LaTeX 子集 → 几何精确 SVG（无占位图，失败如实报错且不写任何状态）。
    let font = super::equation_typeset::font_size_for(size);
    let (svg, w_em, h_em, _baseline) = super::equation_typeset::typeset_latex(latex, font)
        .map_err(|e| CommandError::BadArgs(format!("公式排版失败：{e}")))?;
    let width_px = (w_em * font * 10.0).round() / 10.0;
    let height_px = (h_em * font * 10.0).round() / 10.0;

    // 打包 SVG 字节为图片资源（xap 引用随文件走）。
    let file_name = format!("mathjax-{}.svg", session.fresh_id());
    let (_entry, src) = session.stage_resource(svg.into_bytes(), Some(&file_name));

    let owner = Owner::Topic(key);
    let mut img = Map::new();
    img.insert("src".into(), json!(src));
    img.insert("width".into(), json!(width_px));
    img.insert("height".into(), json!(height_px));
    img.insert("align".into(), json!("right"));
    img.insert("lockRatio".into(), json!(true));
    img.insert("isMathJaxImage".into(), json!(true));
    set_field(session, owner, "image", Some(Value::Object(img)))?;

    // 公式源写入 mathJax 扩展（docs/format/02 §13：{content: <LaTeX>}）
    let mut ext = Map::new();
    ext.insert("content".into(), Value::String(latex.to_string()));
    if let Some(sz) = size {
        ext.insert("size".into(), Value::String(sz.to_string()));
    }
    set_extension(
        session,
        owner,
        MATHJAX_PROVIDER,
        Some(Value::Object(ext.clone())),
    )?;
    // 兼容旧实现写入的错误扩展名：清理之（不迁移其他键）
    let _ = set_extension(session, owner, EQUATION_PROVIDER, None)?;

    Ok(json!({
        "topic": id_of(session, key),
        "changed": true,
        "latex": latex,
        "src": src,
        "width": width_px,
        "height": height_px,
        "typeset": true,
        "vector": true,
        "packaged": true,
    }))
}

/// 7. `equation.resize`：按目标尺寸重新排版（缩放字号），同步更新 mathJax 图片与包内资源。
pub(super) fn equation_resize(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let width = opt_f64(args, "width")?;
    let height = opt_f64(args, "height")?;
    if width.is_none() && height.is_none() {
        return Err(CommandError::BadArgs("width 和 height 至少提供一个".into()));
    }
    if let Some(w) = width
        && w <= 0.0
    {
        return Err(CommandError::BadArgs("width 必须大于 0".into()));
    }
    if let Some(h) = height
        && h <= 0.0
    {
        return Err(CommandError::BadArgs("height 必须大于 0".into()));
    }

    let owner = Owner::Topic(key);
    let ext_existing = extension(session, owner, MATHJAX_PROVIDER)?;
    let img_existing = object_field(session, owner, "image")?;
    let has_mathjax_img = img_existing
        .as_ref()
        .and_then(|m| m.get("isMathJaxImage"))
        .and_then(Value::as_bool)
        == Some(true);

    if ext_existing.is_none() && !has_mathjax_img {
        return Err(CommandError::BadArgs("该主题没有方程".into()));
    }
    let Some((_, ext_val)) = ext_existing else {
        return Err(CommandError::BadArgs(
            "该主题只有公式图片但缺少 mathJax 公式源，无法重新排版".into(),
        ));
    };
    let Value::Object(ext_map) = ext_val else {
        return Err(unknown_shape(MATHJAX_PROVIDER));
    };
    let latex = ext_map
        .get("content")
        .and_then(Value::as_str)
        .ok_or_else(|| unknown_shape(MATHJAX_PROVIDER))?
        .to_string();
    let size_name = ext_map
        .get("size")
        .and_then(Value::as_str)
        .map(str::to_string);

    // 由目标尺寸反推字号缩放（宽度优先，其次高度），重新排版并重打包资源。
    let base_font = super::equation_typeset::font_size_for(size_name.as_deref());
    let (_, w_em, h_em, _) = super::equation_typeset::typeset_latex(&latex, base_font)
        .map_err(|e| CommandError::BadArgs(format!("公式排版失败：{e}")))?;
    let base_w = w_em * base_font;
    let base_h = h_em * base_font;
    let scale = if let Some(w) = width {
        w / base_w
    } else {
        height.unwrap_or(base_h) / base_h
    };
    if !(scale.is_finite() && scale > 0.01 && scale < 100.0) {
        return Err(CommandError::BadArgs(format!(
            "目标尺寸导致的缩放比例 {scale:.3} 超出合理范围"
        )));
    }
    let new_font = base_font * scale;
    let (svg, w2, h2, _) = super::equation_typeset::typeset_latex(&latex, new_font)
        .map_err(|e| CommandError::BadArgs(format!("公式排版失败：{e}")))?;
    let final_w = width.unwrap_or(w2 * new_font);
    let final_h = height.unwrap_or(h2 * new_font);

    let file_name = format!("mathjax-{}.svg", session.fresh_id());
    let (_entry, src) = session.stage_resource(svg.into_bytes(), Some(&file_name));

    let mut img = img_existing.unwrap_or_default();
    img.insert("src".into(), json!(src));
    img.insert("width".into(), json_number_from_f64(final_w));
    img.insert("height".into(), json_number_from_f64(final_h));
    img.insert("align".into(), json!("right"));
    img.insert("lockRatio".into(), json!(true));
    img.insert("isMathJaxImage".into(), json!(true));
    set_field(session, owner, "image", Some(Value::Object(img)))?;

    Ok(json!({
        "topic": id_of(session, key),
        "width": final_w,
        "height": final_h,
        "scale": (scale * 1000.0).round() / 1000.0,
        "retypeset": true,
        "src": src,
        "changed": true,
    }))
}

/// 8. `image.rotateLeft`：将主题图片逆时针旋转 90°（拒绝公式渲染图）。
pub(super) fn image_rotate_left(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let owner = Owner::Topic(key);
    let mut img = object_field(session, owner, "image")?
        .ok_or_else(|| CommandError::BadArgs("该主题没有图片".into()))?;
    if img.get("isMathJaxImage").and_then(Value::as_bool) == Some(true) {
        return Err(CommandError::BadArgs("不能旋转公式渲染图".into()));
    }

    let current = img.get("rotation").and_then(Value::as_i64).unwrap_or(0);
    let next_angle = (current - 90).rem_euclid(360);
    if next_angle == 0 {
        img.shift_remove("rotation");
    } else {
        img.insert("rotation".into(), json!(next_angle));
    }

    let next_val = Value::Object(img);
    let changed = set_field(session, owner, "image", Some(next_val.clone()))?;
    Ok(json!({
        "topic": id_of(session, key),
        "rotation": next_angle,
        "changed": changed,
        "image": next_val,
    }))
}

fn validate_web_url(url: &str) -> Result<String, CommandError> {
    let trimmed = url.trim();
    let lower = trimmed.to_ascii_lowercase();
    if (lower.starts_with("http://") || lower.starts_with("https://"))
        && trimmed.len() > lower.find("://").map_or(0, |i| i + 3)
    {
        Ok(trimmed.to_string())
    } else {
        Err(CommandError::BadArgs(format!(
            "嵌入链接必须是有效的 http:// 或 https:// 网址，收到 {url}"
        )))
    }
}

fn refuse_attachment(session: &Session, key: TopicKey) -> Result<(), CommandError> {
    if field(session, Owner::Topic(key), "href")
        .and_then(Value::as_str)
        .is_some_and(|h| h.starts_with("xap:"))
    {
        return Err(CommandError::BadArgs(
            "不能直接改动包内附件链接，移除附件请用 attachment.remove".into(),
        ));
    }
    Ok(())
}

/// 9. `insert.embedLink`：插入网页嵌入链接（同时设置 `href` 与 `org.xmind.ui.linkPreview` 的 `mode: "embed"`）。
pub(super) fn insert_embed_link(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let raw_url = text(args, "url").ok_or_else(|| CommandError::BadArgs("缺少 url 参数".into()))?;
    let url = validate_web_url(raw_url)?;
    let mut width = match opt_f64(args, "width")? {
        None => EMBED_DEFAULT_WIDTH as f64,
        Some(w) if (EMBED_MIN_SIZE..=EMBED_MAX_SIZE).contains(&w) => w,
        Some(_) => {
            return Err(CommandError::BadArgs(
                "width 必须在 100 到 1920 之间".into(),
            ));
        }
    };
    let mut height = match opt_f64(args, "height")? {
        None => EMBED_DEFAULT_HEIGHT as f64,
        Some(h) if (EMBED_MIN_SIZE..=EMBED_MAX_SIZE).contains(&h) => h,
        Some(_) => {
            return Err(CommandError::BadArgs(
                "height 必须在 100 到 1920 之间".into(),
            ));
        }
    };
    // 默认真实抓取：离线目标明确报错且不写入任何东西；fetch:false 显式离线插入并如实汇报。
    let want_fetch = super::flag(args, "fetch").unwrap_or(true);

    refuse_attachment(session, key)?;
    let owner = Owner::Topic(key);

    let mut fetched_meta: Option<Value> = None;
    let mut oembed_hit = false;
    if want_fetch {
        let meta = super::link_fetch::fetch_link_metadata(&url, 10_000)?;
        // 页面声明了 oEmbed JSON 端点时真实请求它（再失败不阻断，降级为 og 元数据）。
        if let Some(endpoint) = meta.get("oembedEndpoint").and_then(Value::as_str)
            && let Ok(oembed) = super::link_fetch::fetch_oembed(endpoint, 10_000)
        {
            oembed_hit = true;
            let mut merged = match meta.as_object().cloned() {
                Some(m) => m,
                None => Map::new(),
            };
            if let Some(t) = oembed.get("title").and_then(Value::as_str) {
                merged.insert("title".into(), json!(t));
            }
            if let Some(thumb) = oembed.get("thumbnail_url").and_then(Value::as_str) {
                merged.insert(
                    "imageUrl".into(),
                    json!(super::link_fetch::resolve_url(&url, thumb)),
                );
            }
            if let Some(html) = oembed.get("html").and_then(Value::as_str)
                && let Some(src_pos) = html.find("src=")
            {
                let tail = &html[src_pos + 4..];
                let tail = tail.trim_start_matches(['"', '\'', ' ']);
                let end = tail
                    .find(|c| ['"', '\'', ' ', '>'].contains(&c))
                    .unwrap_or(tail.len());
                let src = &tail[..end];
                if !src.is_empty() {
                    merged.insert(
                        "embedUrl".into(),
                        json!(super::link_fetch::resolve_url(&url, src)),
                    );
                }
            }
            if oembed.get("type").and_then(Value::as_str) == Some("video") {
                merged.insert("embedMediaKind".into(), json!("video"));
            }
            if args.get("width").is_none()
                && let Some(w) = oembed.get("width").and_then(Value::as_f64)
                && (EMBED_MIN_SIZE..=EMBED_MAX_SIZE).contains(&w)
            {
                width = w;
            }
            if args.get("height").is_none()
                && let Some(h) = oembed.get("height").and_then(Value::as_f64)
                && (EMBED_MIN_SIZE..=EMBED_MAX_SIZE).contains(&h)
            {
                height = h;
            }
            fetched_meta = Some(Value::Object(merged));
        }
        if fetched_meta.is_none() {
            fetched_meta = Some(meta);
        }
    }

    let mut ext_map = match extension(session, owner, LINK_PREVIEW_PROVIDER)? {
        None => Map::new(),
        Some((_, Value::Object(m))) => m,
        Some(_) => return Err(unknown_shape(LINK_PREVIEW_PROVIDER)),
    };
    ext_map.shift_remove("refreshStatus");
    ext_map.insert("mode".into(), Value::String("embed".into()));
    ext_map.insert("embedWidth".into(), json_number_from_f64(width));
    ext_map.insert("embedHeight".into(), json_number_from_f64(height));
    let mut degraded: Vec<String> = Vec::new();
    if let Some(meta) = &fetched_meta {
        for k in [
            "title",
            "description",
            "siteName",
            "embedUrl",
            "embedMediaKind",
        ] {
            if let Some(v) = meta.get(k).and_then(Value::as_str)
                && !v.is_empty()
            {
                ext_map.insert(k.into(), json!(v));
            }
        }
        // 缩略图/预览图真实抓取打包，失败降级为远端地址。
        if let Some(image) = meta.get("imageUrl").and_then(Value::as_str)
            && !image.is_empty()
        {
            match super::link_fetch::fetch_binary(image, 10_000, "嵌入缩略图") {
                Ok((bytes, _ct)) => {
                    let (_e, uri) = session.stage_resource(bytes, Some("embed-thumb.png"));
                    ext_map.insert("imageUrl".into(), json!(uri));
                }
                Err(_) => {
                    ext_map.insert("imageUrl".into(), json!(image));
                    degraded.push("缩略图下载失败，保留远端地址".into());
                }
            }
        }
    }

    let mut changed = false;
    changed |= set_field(session, owner, "href", Some(Value::String(url.clone())))?;
    changed |= set_extension(
        session,
        owner,
        LINK_PREVIEW_PROVIDER,
        Some(Value::Object(ext_map.clone())),
    )?;

    Ok(json!({
        "topic": id_of(session, key),
        "href": url,
        "fetched": fetched_meta.is_some(),
        "oembed": oembed_hit,
        "degraded": degraded,
        "changed": changed,
        "linkPreview": Value::Object(ext_map),
    }))
}

/// 11. `insert.webVideo`：嵌入网页视频——真实抓取 og:video 播放入口与缩略图（docs/format/02 §13 `org.xmind.ui.webVideo`）。
pub(super) fn insert_web_video(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let raw_url =
        text(args, "url").ok_or_else(|| CommandError::BadArgs("缺少视频网址 url".into()))?;
    let url = validate_web_url(raw_url)?;
    let width = args.get("width").and_then(Value::as_u64).unwrap_or(560);
    let height = args.get("height").and_then(Value::as_u64).unwrap_or(315);
    let autoplay = super::flag(args, "autoplay").unwrap_or(false);
    let want_fetch = super::flag(args, "fetch").unwrap_or(true);
    let manual_thumb = text(args, "thumbnail").map(str::to_string);

    refuse_attachment(session, key)?;
    let owner = Owner::Topic(key);

    let lower = url.to_ascii_lowercase();
    let provider = if lower.contains("youtube.com") || lower.contains("youtu.be") {
        "youtube"
    } else if lower.contains("vimeo.com") {
        "vimeo"
    } else if lower.contains("bilibili.com") {
        "bilibili"
    } else {
        "web"
    };

    // 真实抓取：og:video（播放入口）、og:image（缩略图）、og:title。
    let mut meta: Option<Value> = None;
    if want_fetch {
        meta = Some(super::link_fetch::fetch_link_metadata(&url, 10_000)?);
    }

    let mut thumb_xap: Option<String> = None;
    let mut degraded: Vec<String> = Vec::new();
    let thumb_remote = manual_thumb.or_else(|| {
        meta.as_ref()
            .and_then(|m| m.get("imageUrl").and_then(Value::as_str))
            .map(str::to_string)
    });
    if let Some(remote) = thumb_remote.as_deref().filter(|s| !s.is_empty()) {
        if remote.starts_with("http://") || remote.starts_with("https://") {
            match super::link_fetch::fetch_binary(remote, 10_000, "视频缩略图") {
                Ok((bytes, _ct)) => {
                    let (_e, uri) = session.stage_resource(bytes, Some("video-thumb.png"));
                    thumb_xap = Some(uri);
                }
                Err(_) => {
                    degraded.push("缩略图下载失败，保留远端地址".into());
                    thumb_xap = Some(remote.to_string());
                }
            }
        } else {
            thumb_xap = Some(remote.to_string());
        }
    }

    let embed_url = meta
        .as_ref()
        .and_then(|m| m.get("embedUrl").and_then(Value::as_str))
        .map(str::to_string);
    let title = meta
        .as_ref()
        .and_then(|m| m.get("title").and_then(Value::as_str))
        .map(str::to_string);

    // org.xmind.ui.webVideo 扩展：{url, thumbnail, embedUrl}（docs/format/02 §13）。
    let mut wv = Map::new();
    wv.insert("url".into(), json!(url));
    if let Some(t) = &thumb_xap {
        wv.insert("thumbnail".into(), json!(t));
    }
    if let Some(e) = &embed_url {
        wv.insert("embedUrl".into(), json!(e));
    }
    if let Some(t) = &title {
        wv.insert("title".into(), json!(t));
    }
    wv.insert("provider".into(), json!(provider));

    // linkPreview 同步视频模式，供画布嵌入显示。
    let mut preview = match extension(session, owner, LINK_PREVIEW_PROVIDER)? {
        None => Map::new(),
        Some((_, Value::Object(m))) => m,
        Some(_) => return Err(unknown_shape(LINK_PREVIEW_PROVIDER)),
    };
    preview.insert("mode".into(), json!("video"));
    preview.insert("embedMediaKind".into(), json!("video"));
    preview.insert("embedInteractionMode".into(), json!("direct"));
    preview.insert("embedWidth".into(), json!(width));
    preview.insert("embedHeight".into(), json!(height));
    preview.insert("autoplay".into(), json!(autoplay));
    if let Some(t) = &title {
        preview.insert("title".into(), json!(t));
    }
    if let Some(t) = &thumb_xap {
        preview.insert("imageUrl".into(), json!(t));
    }
    if let Some(e) = &embed_url {
        preview.insert("embedUrl".into(), json!(e));
    }

    let mut changed = false;
    changed |= set_field(session, owner, "href", Some(Value::String(url.clone())))?;
    changed |= set_extension(
        session,
        owner,
        "org.xmind.ui.webVideo",
        Some(Value::Object(wv.clone())),
    )?;
    changed |= set_extension(
        session,
        owner,
        LINK_PREVIEW_PROVIDER,
        Some(Value::Object(preview.clone())),
    )?;

    Ok(json!({
        "topic": id_of(session, key),
        "url": url,
        "provider": provider,
        "width": width,
        "height": height,
        "autoplay": autoplay,
        "fetched": meta.is_some(),
        "thumbnail": thumb_xap,
        "embedUrl": embed_url,
        "title": title,
        "degraded": degraded,
        "changed": changed,
        "webVideo": wv,
        "linkPreview": preview,
    }))
}

fn classify_href(href: &str) -> &'static str {
    let lower = href.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        "web"
    } else if lower.starts_with("xmind:#") {
        "topic"
    } else if lower.starts_with("file:") {
        "file"
    } else if lower.starts_with("xap:") {
        "attachment"
    } else {
        "other"
    }
}

/// 10. `link.open`：打开 / 复制 / 编辑 / 移除主题链接。
pub(super) fn link_open(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let action = text(args, "action").unwrap_or("open");
    if !matches!(action, "open" | "copy" | "edit" | "remove") {
        return Err(CommandError::BadArgs(format!(
            "action 仅支持 open、copy、edit 或 remove，收到 {action}"
        )));
    }

    let owner = Owner::Topic(key);
    let existing_href = field(session, owner, "href")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| CommandError::BadArgs("该主题没有链接".into()))?;

    match action {
        "open" => {
            let confirmed = super::flag(args, "confirmed") == Some(true);
            let want_trust = super::flag(args, "trust") == Some(true);
            if confirmed && want_trust {
                super::import_ext::trust_security_target(session, &existing_href)?;
            }
            let verdict = super::import_ext::evaluate_security_target(session, &existing_href);
            if verdict.risk == "high" && verdict.requires_prompt && !confirmed {
                return Err(CommandError::BadArgs(format!(
                    "安全拦截：{}（目标：{}）。如确需打开，请传 confirmed: true 或先通过 file.securityPrompt 加入白名单",
                    verdict.warning.unwrap_or("高风险外部资源"),
                    existing_href
                )));
            }
            let allowed = !verdict.requires_prompt || confirmed;
            let preview = extension(session, owner, LINK_PREVIEW_PROVIDER)?.map(|(_, v)| v);
            Ok(json!({
                "topic": id_of(session, key),
                "action": action,
                "href": existing_href,
                "kind": classify_href(&existing_href),
                "linkPreview": preview,
                "opened": allowed,
                "launched": false,
                "handoff": if allowed { "desktop.system_open" } else { "blocked" },
                "blockedBySecurity": !allowed,
                "requiresPrompt": !allowed,
                "security": verdict.to_json(),
                "changed": false,
            }))
        }
        "copy" => {
            let preview = extension(session, owner, LINK_PREVIEW_PROVIDER)?.map(|(_, v)| v);
            Ok(json!({
                "topic": id_of(session, key),
                "action": action,
                "href": existing_href,
                "copyPayload": existing_href,
                "copied": true,
                "handoff": "desktop.clipboard",
                "kind": classify_href(&existing_href),
                "linkPreview": preview,
                "changed": false,
            }))
        }
        "edit" => {
            refuse_attachment(session, key)?;
            let new_url = text(args, "url")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| CommandError::BadArgs("edit 操作需要提供非空 url".into()))?;
            if new_url.starts_with("xap:") {
                return Err(CommandError::BadArgs("不能直接写入包内附件协议".into()));
            }
            let changed = set_field(
                session,
                owner,
                "href",
                Some(Value::String(new_url.to_string())),
            )?;
            Ok(json!({
                "topic": id_of(session, key),
                "action": "edit",
                "href": new_url,
                "kind": classify_href(new_url),
                "changed": changed,
            }))
        }
        "remove" => {
            refuse_attachment(session, key)?;
            let mut changed = false;
            changed |= set_field(session, owner, "href", None)?;
            changed |= set_extension(session, owner, LINK_PREVIEW_PROVIDER, None)?;
            Ok(json!({
                "topic": id_of(session, key),
                "action": "remove",
                "href": Value::Null,
                "changed": changed,
            }))
        }
        _ => unreachable!(),
    }
}
