//! 应用评价与打印系统命令（Module 12）：
//! `app.rateUs`、`print.map`、`print.printer`、`print.pageSize`、`print.scale`、
//! `print.split`、`print.background`、`print.monochrome`、`print.branch`、`print.zone`

use super::{Args, flag, index, required_topic, sheet, text, write_export};
use crate::{CommandError, Session};
use mm_export::{PdfImagePage, PrintPageOptions, pdf_from_jpegs};
use serde_json::{Map, Value, json};
use std::path::Path;
use std::process::Command;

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
        zone_rect: None,
    }
}

fn render_sheet_pdf_pages(
    session: &Session,
    sheet_idx: usize,
    branch: Option<mm_model::TopicKey>,
    cfg: &Map<String, Value>,
    zone: Option<mm_layout::Rect>,
) -> Result<(Vec<PdfImagePage>, mm_export::Adornments), CommandError> {
    let (layout, adornments) = match branch {
        Some(key) => super::export_helpers::branch_layout_adornments(session, sheet_idx, key)?,
        None => super::export_helpers::layout_with_adornments(session, sheet_idx)?,
    };
    let mut opts = print_page_options(cfg);
    opts.zone_rect = zone;
    let image =
        |name: &str| -> Option<Vec<u8>> { session.package().entry_bytes(name).ok().flatten() };
    let overlays = mm_export::Overlays {
        sheet_watermark: super::export_helpers::sheet_watermark_overlay(session, sheet_idx),
        strip_watermark: super::export_helpers::print_strip_watermark(session),
        print_watermark: super::export_helpers::print_watermark_overlay(cfg),
        branding: None,
    };
    let pages = mm_export::render_print_pages_full(
        session.doc(),
        &layout,
        &opts,
        &image,
        Some(&adornments),
        &overlays,
    )
    .map_err(CommandError::BadArgs)?;
    Ok((pages, adornments))
}

// ---- 系统打印队列（macOS/Unix 走 CUPS 的 lpstat/lp 命令行）----

/// 枚举系统打印机（真实系统接口）。Unix 用 `lpstat -a`，输出按行解析；
/// 失败时如实返回错误信息，不伪造设备列表。
pub(crate) fn enumerate_printers() -> Result<(Vec<String>, Option<String>), String> {
    #[cfg(target_os = "windows")]
    {
        // Windows 的 Get-Printer 依赖 PowerShell 执行策略，headless 环境无法验证，
        // 如实报告不支持。
        return Ok((Vec::new(), Some("windows 暂不支持打印机枚举".into())));
    }
    #[cfg(not(target_os = "windows"))]
    {
        let output = match Command::new("lpstat").arg("-a").output() {
            Ok(o) => o,
            Err(e) => return Err(format!("无法执行 lpstat：{e}")),
        };
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(format!("lpstat 失败：{stderr}"));
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        let printers: Vec<String> = stdout
            .lines()
            .filter_map(|line| line.split_whitespace().next())
            .filter(|name| !name.is_empty())
            .map(str::to_string)
            .collect();
        Ok((printers, None))
    }
}

/// 系统默认打印机（`lpstat -d`）。拿不到时返回 `None`。
fn default_printer() -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        None
    }
    #[cfg(not(target_os = "windows"))]
    {
        let output = Command::new("lpstat").arg("-d").output().ok()?;
        if !output.status.success() {
            return None;
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        // 形如 "system default destination: xxx"
        stdout
            .split(':')
            .nth(1)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }
}

/// 把 PDF 字节提交到系统打印队列。返回作业回执文本或明确错误。
/// 实现路径：写临时文件 → `lp -n <copies> [-d printer] <file>`。
/// 任何一步失败都如实报错；不存在的打印机会被 lp 拒绝并透传错误。
pub(crate) fn spool_pdf(
    bytes: &[u8],
    printer: Option<&str>,
    copies: u64,
    title: &str,
) -> Result<Value, CommandError> {
    #[cfg(target_os = "windows")]
    {
        let _ = (bytes, printer, copies, title);
        return Err(CommandError::BadArgs(
            "windows 暂不支持打印队列提交（macOS/Unix 经 lp 提交）".into(),
        ));
    }
    #[cfg(not(target_os = "windows"))]
    {
        if bytes.is_empty() || !bytes.starts_with(b"%PDF-") {
            return Err(CommandError::BadArgs("打印作业必须是 PDF 字节".into()));
        }
        // 打印机存在性校验：能枚举时按名字核对，枚举不到（无打印服务）则让 lp 自己报错。
        if let Some(name) = printer
            && name != "System Default"
            && let Ok((printers, _)) = enumerate_printers()
            && !printers.is_empty()
            && !printers.iter().any(|p| p == name)
        {
            return Err(CommandError::BadArgs(format!(
                "打印机 {name} 不存在，可用：{}",
                printers.join("、")
            )));
        }
        let dir = std::env::temp_dir().join(format!("mm-print-{}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|e| CommandError::Io(e.to_string()))?;
        let file = dir.join(format!("job-{}.pdf", uuidish()));
        std::fs::write(&file, bytes).map_err(|e| CommandError::Io(e.to_string()))?;
        let mut cmd = Command::new("lp");
        cmd.arg("-n").arg(copies.max(1).to_string());
        cmd.arg("-t").arg(title);
        if let Some(name) = printer.filter(|p| *p != "System Default") {
            cmd.arg("-d").arg(name);
        }
        cmd.arg(&file);
        let output = cmd.output().map_err(|e| {
            CommandError::BadArgs(format!("无法执行 lp（系统打印服务不可用？）：{e}"))
        })?;
        let _ = std::fs::remove_file(&file);
        if output.status.success() {
            let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
            return Ok(json!({
                "spooled": true,
                "receipt": stdout,
                "copies": copies,
                "printer": printer.unwrap_or("System Default"),
            }));
        }
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        Err(CommandError::BadArgs(format!("lp 拒绝打印作业：{stderr}")))
    }
}

fn uuidish() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos())
}

/// 打印命令共用的提交入口：`spool=true` 时把页面打成 PDF 经 lp 提交，
/// 成功/失败都如实体现在返回里；失败时整条命令报错。
fn maybe_spool(
    args: &Args,
    cfg: &Map<String, Value>,
    pages: &[PdfImagePage],
    job_title: &str,
) -> Result<Option<Value>, CommandError> {
    if flag(args, "spool") != Some(true) {
        return Ok(None);
    }
    let bytes =
        pdf_from_jpegs(pages).ok_or_else(|| CommandError::BadArgs("没有可打印的页面".into()))?;
    let printer = cfg.get("printer").and_then(Value::as_str).unwrap_or("");
    let printer = if printer.is_empty() || printer == "System Default" {
        default_printer()
    } else {
        Some(printer.to_string())
    };
    let copies = cfg.get("copies").and_then(Value::as_u64).unwrap_or(1);
    let receipt = spool_pdf(&bytes, printer.as_deref(), copies, job_title)?;
    Ok(Some(receipt))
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
    let mut rendered_relationships = 0usize;
    for &idx in &indices {
        let (sheet_pages, adornments) = render_sheet_pdf_pages(session, idx, None, &cfg, None)?;
        rendered_relationships += adornments.rendered_relationships;
        pages.extend(sheet_pages);
    }
    let spooled = maybe_spool(args, &cfg, &pages, "思维导图")?;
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
        "renderedRelationships": rendered_relationships,
        "spool": spooled.unwrap_or(Value::Null),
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
    // 真实系统接口枚举打印机（lpstat）；查询失败时如实回报，不伪造列表。
    let (available, enum_error) = match enumerate_printers() {
        Ok((list, note)) => (list, note),
        Err(e) => (Vec::new(), Some(e)),
    };
    let system_default = if available.is_empty() {
        None
    } else {
        default_printer()
    };
    let out = json!({
        "printer": cfg.get("printer").cloned().unwrap_or(json!("System Default")),
        "copies": cfg.get("copies").cloned().unwrap_or(json!(1)),
        "duplex": cfg.get("duplex").cloned().unwrap_or(json!("none")),
        "availablePrinters": available,
        "systemDefault": system_default,
        "enumerationNote": enum_error,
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
    let (pages, _) = render_sheet_pdf_pages(session, sheet_idx, Some(key), &cfg, None)?;
    let spooled = maybe_spool(args, &cfg, &pages, "分支打印")?;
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
        "spool": spooled.unwrap_or(Value::Null),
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

    // 专区范围（position/size，文件坐标系，原点在中心主题锚点，未经原版确认）。
    let pos = zone.get("position").filter(|p| p.is_object());
    let size = zone.get("size").filter(|p| p.is_object());
    let zx = pos
        .and_then(|p| p.get("x"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let zy = pos
        .and_then(|p| p.get("y"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let zw = size
        .and_then(|p| p.get("width"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let zh = size
        .and_then(|p| p.get("height"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let has_rect = zw > 0.0 && zh > 0.0;

    let cfg = load_print_config(session);
    // 计算布局得到专区在布局坐标里的矩形；专区没有有效范围时如实报错。
    let (layout, _) = super::export_helpers::layout_with_adornments(session, sheet_idx)?;
    let zone_rect = if has_rect {
        super::export_helpers::zone_rect_in_layout(&layout, zx, zy, zw, zh)
    } else {
        None
    };
    let Some(zone_rect) = zone_rect else {
        return Err(CommandError::BadArgs(format!(
            "专区 {zone_id} 没有有效的范围（position/size），无法按边界打印"
        )));
    };
    let (pages, _) = render_sheet_pdf_pages(session, sheet_idx, None, &cfg, Some(zone_rect))?;
    let spooled = maybe_spool(args, &cfg, &pages, &format!("专区打印：{title}"))?;
    let overwrite = flag(args, "overwrite") == Some(true);
    let written = maybe_write_pdf(text(args, "path"), &pages, overwrite)?;

    Ok(json!({
        "zone": zone_id,
        "title": title,
        "sheetIndex": sheet_idx,
        "items": item_ids.len(),
        "pagesPerCopy": pages.len(),
        "copies": cfg.get("copies").cloned().unwrap_or(json!(1)),
        "path": written.as_ref().map(|(p, _)| p.as_str()),
        "bytes": written.as_ref().map(|(_, b)| *b),
        "spool": spooled.unwrap_or(Value::Null),
    }))
}

/// 11. `print.gantt`：打印甘特图（真实时间轴渲染，与 gantt.exportImage 同一幅画）。
pub(super) fn print_gantt(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    let sheet_idx = sheet(session, args)?;
    let cfg = load_print_config(session);
    let page = &session.doc().sheets()[sheet_idx];
    let title = page.title.as_deref().unwrap_or("画布").to_string();
    let tasks = super::tools_ext::collect_gantt_tasks(session, sheet_idx);
    let task_count = tasks.len();
    let (svg, _, _) = mm_export::render_gantt_svg(&title, &tasks);

    let overwrite = flag(args, "overwrite") == Some(true);
    let (jpeg, width, height) = mm_export::svg_to_raster(&svg, mm_export::RasterFormat::Jpeg)
        .map_err(CommandError::BadArgs)?;
    let img = PdfImagePage {
        jpeg,
        width,
        height,
    };
    let pages = vec![img];
    let spooled = maybe_spool(args, &cfg, &pages, "甘特图")?;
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
        let bytes = pdf_from_jpegs(&pages)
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
        "spool": spooled.unwrap_or(Value::Null),
    }))
}

/// 12. `print.watermark`：设置打印/导出水印（大小 small/medium/large、深浅 light/dark）。
///
/// 配置会被 print.map/print.branch/print.zone 的页面渲染真实消费。
pub(super) fn print_watermark(session: &mut Session, args: &Args) -> Result<Value, CommandError> {
    const WATERMARK_SIZES: &[&str] = &["small", "medium", "large"];
    const WATERMARK_TONES: &[&str] = &["light", "dark"];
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
