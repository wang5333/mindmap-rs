//! 应用评价与打印系统命令（Module 12）：
//! `app.rateUs`、`print.map`、`print.printer`、`print.pageSize`、`print.scale`、
//! `print.split`、`print.background`、`print.monochrome`、`print.branch`、`print.zone`

use super::{Args, flag, index, required_topic, sheet, text, write_export};
use crate::{CommandError, Session};
use mm_export::{
    PdfImagePage, PrintPageOptions, pdf_from_jpegs, render_print_pages, text_image_page,
};
use mm_layout::{EstimateMeasurer, Metrics, layout_branch, layout_sheet};
use serde_json::{Map, Value, json};
use std::path::Path;

pub(super) const PRINT_CONFIG_KEY: &str = "printConfig";
const RATE_US_KEY: &str = "appRateUs";

const PAGE_SIZES: &[&str] = &["A3", "A4", "A5", "Letter", "Legal", "Tabloid", "B5"];
const ORIENTATIONS: &[&str] = &["portrait", "landscape"];
const MARGINS: &[&str] = &["none", "narrow", "normal", "wide"];
const DUPLEX_MODES: &[&str] = &["none", "longEdge", "shortEdge"];

pub(super) fn load_print_config(session: &Session) -> Map<String, Value> {
    session
        .preference(PRINT_CONFIG_KEY)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_else(|| {
            let mut m = Map::new();
            m.insert("printer".into(), json!("System Default"));
            m.insert("copies".into(), json!(1));
            m.insert("duplex".into(), json!("none"));
            m.insert("pageSize".into(), json!("A4"));
            m.insert("orientation".into(), json!("landscape"));
            m.insert("margins".into(), json!("normal"));
            m.insert("scaleMode".into(), json!("fit"));
            m.insert("scalePercent".into(), json!(100));
            m.insert("splitEnabled".into(), json!(false));
            m.insert("splitColumns".into(), json!(1));
            m.insert("splitRows".into(), json!(1));
            m.insert("background".into(), json!(true));
            m.insert("monochrome".into(), json!(false));
            m.insert(
                "watermark".into(),
                json!({ "enabled": false, "size": "medium", "tone": "light", "text": "Mindmap" }),
            );
            m
        })
}

pub(super) fn tiles_per_sheet(cfg: &Map<String, Value>) -> usize {
    let enabled = cfg
        .get("splitEnabled")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if !enabled {
        return 1;
    }
    let cols = cfg
        .get("splitColumns")
        .and_then(Value::as_u64)
        .and_then(|v| usize::try_from(v).ok())
        .unwrap_or(1)
        .max(1);
    let rows = cfg
        .get("splitRows")
        .and_then(Value::as_u64)
        .and_then(|v| usize::try_from(v).ok())
        .unwrap_or(1)
        .max(1);
    cols.saturating_mul(rows)
}

fn print_page_options(cfg: &Map<String, Value>) -> PrintPageOptions {
    let split_enabled = cfg
        .get("splitEnabled")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let cols = if split_enabled {
        cfg.get("splitColumns")
            .and_then(Value::as_u64)
            .and_then(|v| usize::try_from(v).ok())
            .unwrap_or(1)
            .clamp(1, 20)
    } else {
        1
    };
    let rows = if split_enabled {
        cfg.get("splitRows")
            .and_then(Value::as_u64)
            .and_then(|v| usize::try_from(v).ok())
            .unwrap_or(1)
            .clamp(1, 20)
    } else {
        1
    };
    PrintPageOptions {
        page_size: cfg
            .get("pageSize")
            .and_then(Value::as_str)
            .unwrap_or("A4")
            .to_string(),
        orientation: cfg
            .get("orientation")
            .and_then(Value::as_str)
            .unwrap_or("landscape")
            .to_string(),
        margins: cfg
            .get("margins")
            .and_then(Value::as_str)
            .unwrap_or("normal")
            .to_string(),
        scale_mode: cfg
            .get("scaleMode")
            .and_then(Value::as_str)
            .unwrap_or("fit")
            .to_string(),
        scale_percent: cfg
            .get("scalePercent")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(100),
        split_cols: cols,
        split_rows: rows,
        monochrome: cfg
            .get("monochrome")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        background: cfg
            .get("background")
            .and_then(Value::as_bool)
            .unwrap_or(true),
    }
}

fn render_sheet_pdf_pages(
    session: &Session,
    sheet_idx: usize,
    branch: Option<mm_model::TopicKey>,
    cfg: &Map<String, Value>,
) -> Result<Vec<PdfImagePage>, CommandError> {
    let layout = if branch.is_some() {
        layout_branch(
            session.doc(),
            sheet_idx,
            branch,
            &EstimateMeasurer,
            &Metrics::default(),
        )
    } else {
        layout_sheet(
            session.doc(),
            sheet_idx,
            &EstimateMeasurer,
            &Metrics::default(),
        )
    }
    .ok_or_else(|| CommandError::BadArgs("无法计算打印布局".into()))?;

    let opts = print_page_options(cfg);
    let image =
        |name: &str| -> Option<Vec<u8>> { session.package().entry_bytes(name).ok().flatten() };
    render_print_pages(session.doc(), &layout, &opts, &image).map_err(CommandError::BadArgs)
}

fn maybe_write_pdf(
    path_arg: Option<&str>,
    pages: &[PdfImagePage],
    overwrite: bool,
) -> Result<Option<(String, usize)>, CommandError> {
    let Some(path_str) = path_arg else {
        return Ok(None);
    };
    let path = Path::new(path_str);
    if !path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
    {
        return Err(CommandError::BadArgs("打印输出文件须以 .pdf 结尾".into()));
    }
    let bytes =
        pdf_from_jpegs(pages).ok_or_else(|| CommandError::BadArgs("没有可打印的页面".into()))?;
    write_export(path, &bytes, overwrite)?;
    Ok(Some((path_str.to_string(), bytes.len())))
}

/// 1. `app.rateUs`：评价应用（记录星级、评语或稍后提醒状态）。
pub(super) fn app_rate_us(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let rating = index(args, "rating");
    if let Some(r) = rating
        && !(1..=5).contains(&r)
    {
        return Err(CommandError::BadArgs("rating 必须是 1 到 5 的整数".into()));
    }
    let comment = text(args, "comment").map(str::trim).unwrap_or("");
    let dismissed = flag(args, "dismiss").unwrap_or(false);
    let submitted = rating.is_some();
    let state = json!({
        "submitted": submitted,
        "rating": rating,
        "comment": comment,
        "dismissed": dismissed,
        "storeUrl": "https://apps.apple.com/",
    });
    session.set_preference(RATE_US_KEY, state.clone())?;
    Ok(state)
}

/// 2. `print.map`：打印当前画布或当前文件全部画布（可选输出为 .pdf）。
pub(super) fn print_map(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let scope = text(args, "scope").unwrap_or("current");
    if !matches!(scope, "current" | "all") {
        return Err(CommandError::BadArgs(format!(
            "scope 仅支持 current 或 all，收到 {scope}"
        )));
    }
    let sheet_idx = sheet(session, args)?;
    let cfg = load_print_config(session);
    let indices: Vec<usize> = if scope == "all" {
        (0..session.doc().sheets().len()).collect()
    } else {
        vec![sheet_idx]
    };
    let overwrite = flag(args, "overwrite") == Some(true);
    let path_arg = text(args, "path");

    let tiles = tiles_per_sheet(&cfg);
    let mut pages = Vec::with_capacity(indices.len().saturating_mul(tiles));
    for &idx in &indices {
        pages.extend(render_sheet_pdf_pages(session, idx, None, &cfg)?);
    }
    let written = maybe_write_pdf(path_arg, &pages, overwrite)?;
    let copies = cfg.get("copies").and_then(Value::as_u64).unwrap_or(1);

    Ok(json!({
        "scope": scope,
        "sheets": indices.len(),
        "pagesPerCopy": pages.len(),
        "copies": copies,
        "printer": cfg.get("printer").cloned().unwrap_or(json!("System Default")),
        "monochrome": cfg.get("monochrome").cloned().unwrap_or(json!(false)),
        "background": cfg.get("background").cloned().unwrap_or(json!(true)),
        "path": written.as_ref().map(|(p, _)| p.as_str()),
        "bytes": written.as_ref().map(|(_, b)| *b),
        "settings": Value::Object(cfg),
    }))
}

/// 3. `print.printer`：选择打印机、打印份数与双面打印模式。
pub(super) fn print_printer(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let mut cfg = load_print_config(session);
    if let Some(name) = text(args, "printer") {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(CommandError::BadArgs("打印机名称不能为空".into()));
        }
        cfg.insert("printer".into(), json!(trimmed));
    }
    if let Some(copies) = index(args, "copies") {
        if !(1..=999).contains(&copies) {
            return Err(CommandError::BadArgs("copies 须在 1–999 之间".into()));
        }
        cfg.insert("copies".into(), json!(copies));
    }
    if let Some(duplex) = text(args, "duplex") {
        if !DUPLEX_MODES.contains(&duplex) {
            return Err(CommandError::BadArgs(format!(
                "duplex 仅支持 {}，收到 {duplex}",
                DUPLEX_MODES.join("/")
            )));
        }
        cfg.insert("duplex".into(), json!(duplex));
    }
    let out = json!({
        "printer": cfg.get("printer").cloned().unwrap_or(json!("System Default")),
        "copies": cfg.get("copies").cloned().unwrap_or(json!(1)),
        "duplex": cfg.get("duplex").cloned().unwrap_or(json!("none")),
    });
    session.set_preference(PRINT_CONFIG_KEY, Value::Object(cfg))?;
    Ok(out)
}

/// 4. `print.pageSize`：设置打印页面尺寸、方向与页边距。
pub(super) fn print_page_size(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let mut cfg = load_print_config(session);
    if let Some(size) = text(args, "size") {
        if !PAGE_SIZES.contains(&size) {
            return Err(CommandError::BadArgs(format!(
                "不支持的页面尺寸 {size}，可用：{}",
                PAGE_SIZES.join("、")
            )));
        }
        cfg.insert("pageSize".into(), json!(size));
    }
    if let Some(orientation) = text(args, "orientation") {
        if !ORIENTATIONS.contains(&orientation) {
            return Err(CommandError::BadArgs(format!(
                "orientation 仅支持 portrait 或 landscape，收到 {orientation}"
            )));
        }
        cfg.insert("orientation".into(), json!(orientation));
    }
    if let Some(margins) = text(args, "margins") {
        if !MARGINS.contains(&margins) {
            return Err(CommandError::BadArgs(format!(
                "margins 仅支持 {}，收到 {margins}",
                MARGINS.join("/")
            )));
        }
        cfg.insert("margins".into(), json!(margins));
    }
    let out = json!({
        "size": cfg.get("pageSize").cloned().unwrap_or(json!("A4")),
        "orientation": cfg.get("orientation").cloned().unwrap_or(json!("landscape")),
        "margins": cfg.get("margins").cloned().unwrap_or(json!("normal")),
    });
    session.set_preference(PRINT_CONFIG_KEY, Value::Object(cfg))?;
    Ok(out)
}

/// 5. `print.scale`：设置打印缩放模式（fit/actual/custom）与自定义百分比。
pub(super) fn print_scale(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let mut cfg = load_print_config(session);
    let mode = text(args, "mode").unwrap_or("fit");
    if !matches!(mode, "fit" | "actual" | "custom") {
        return Err(CommandError::BadArgs(format!(
            "mode 仅支持 fit/actual/custom，收到 {mode}"
        )));
    }
    let percent = match mode {
        "actual" => 100usize,
        "custom" => {
            let p = index(args, "percent").ok_or_else(|| {
                CommandError::BadArgs("mode=custom 时必须提供 percent（10–400）".into())
            })?;
            if !(10..=400).contains(&p) {
                return Err(CommandError::BadArgs("percent 须在 10–400 之间".into()));
            }
            p
        }
        _ => index(args, "percent").unwrap_or(100),
    };
    cfg.insert("scaleMode".into(), json!(mode));
    cfg.insert("scalePercent".into(), json!(percent));
    session.set_preference(PRINT_CONFIG_KEY, Value::Object(cfg))?;
    Ok(json!({ "mode": mode, "percent": percent }))
}

/// 6. `print.split`：设置拆分为多页打印（列数 × 行数）。
pub(super) fn print_split(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let mut cfg = load_print_config(session);
    let cols = index(args, "columns").unwrap_or(1);
    let rows = index(args, "rows").unwrap_or(1);
    if !(1..=20).contains(&cols) || !(1..=20).contains(&rows) {
        return Err(CommandError::BadArgs(
            "columns 和 rows 须在 1–20 之间".into(),
        ));
    }
    let enabled = flag(args, "enabled").unwrap_or(cols > 1 || rows > 1);
    cfg.insert("splitEnabled".into(), json!(enabled));
    cfg.insert("splitColumns".into(), json!(cols));
    cfg.insert("splitRows".into(), json!(rows));
    session.set_preference(PRINT_CONFIG_KEY, Value::Object(cfg))?;
    Ok(json!({
        "enabled": enabled,
        "columns": cols,
        "rows": rows,
        "totalPages": if enabled { cols * rows } else { 1 },
    }))
}

/// 7. `print.background`：开关打印画布背景色。
pub(super) fn print_background(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let mut cfg = load_print_config(session);
    let cur = cfg
        .get("background")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let enabled = flag(args, "enabled").unwrap_or(!cur);
    cfg.insert("background".into(), json!(enabled));
    session.set_preference(PRINT_CONFIG_KEY, Value::Object(cfg))?;
    Ok(json!({ "enabled": enabled }))
}

/// 8. `print.monochrome`：开关黑白打印模式。
pub(super) fn print_monochrome(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let mut cfg = load_print_config(session);
    let cur = cfg
        .get("monochrome")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let enabled = flag(args, "enabled").unwrap_or(!cur);
    cfg.insert("monochrome".into(), json!(enabled));
    session.set_preference(PRINT_CONFIG_KEY, Value::Object(cfg))?;
    Ok(json!({ "enabled": enabled }))
}

/// 9. `print.branch`：打印指定分支（可选输出为 .pdf）。
pub(super) fn print_branch(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let key = required_topic(session, args, "topic")?;
    let sheet_idx = session
        .doc()
        .sheet_of(key)
        .ok_or_else(|| CommandError::BadArgs("主题不在当前文档中".into()))?;
    let topic_id = session
        .doc()
        .topic(key)
        .map(|t| t.id.clone())
        .unwrap_or_default();
    let topic_count = session.doc().walk(key).count();
    let cfg = load_print_config(session);
    let pages = render_sheet_pdf_pages(session, sheet_idx, Some(key), &cfg)?;
    let overwrite = flag(args, "overwrite") == Some(true);
    let written = maybe_write_pdf(text(args, "path"), &pages, overwrite)?;

    Ok(json!({
        "topic": topic_id,
        "sheetIndex": sheet_idx,
        "topics": topic_count,
        "pagesPerCopy": pages.len(),
        "copies": cfg.get("copies").cloned().unwrap_or(json!(1)),
        "path": written.as_ref().map(|(p, _)| p.as_str()),
        "bytes": written.as_ref().map(|(_, b)| *b),
    }))
}

/// 10. `print.zone`：打印指定专区（可选输出为 .pdf）。
pub(super) fn print_zone(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let zone_id = text(args, "zone")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| CommandError::BadArgs("缺少专区 ID zone".into()))?;
    let sheet_obj = &session.doc().sheets()[sheet_idx];
    let zones = sheet_obj
        .extra
        .get("zones")
        .and_then(Value::as_array)
        .ok_or_else(|| CommandError::BadArgs("当前画布没有专区".into()))?;
    let zone = zones
        .iter()
        .find(|z| z.get("id").and_then(Value::as_str) == Some(zone_id))
        .ok_or_else(|| CommandError::BadArgs(format!("找不到专区 {zone_id}")))?;
    let title = zone
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("专区")
        .to_string();
    let item_ids: Vec<String> = zone
        .get("items")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    let mut lines: Vec<(usize, String)> = Vec::new();
    for id in &item_ids {
        let label = session
            .doc()
            .find(id)
            .and_then(|k| session.doc().topic(k))
            .map(|t| t.title_str().to_string())
            .unwrap_or_else(|| id.clone());
        lines.push((0, label));
    }
    if lines.is_empty() {
        lines.push((0, "(空专区)".into()));
    }

    let cfg = load_print_config(session);
    let page = text_image_page(&title, &lines).map_err(CommandError::BadArgs)?;
    let overwrite = flag(args, "overwrite") == Some(true);
    let written = maybe_write_pdf(text(args, "path"), &[page], overwrite)?;
    let tiles = tiles_per_sheet(&cfg);

    Ok(json!({
        "zone": zone_id,
        "title": title,
        "sheetIndex": sheet_idx,
        "items": item_ids.len(),
        "pagesPerCopy": tiles,
        "copies": cfg.get("copies").cloned().unwrap_or(json!(1)),
        "path": written.as_ref().map(|(p, _)| p.as_str()),
        "bytes": written.as_ref().map(|(_, b)| *b),
    }))
}
