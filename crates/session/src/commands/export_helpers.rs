//! 导出/打印渲染的公共助手（W2 新增模块）：
//! 附加物（关系线、外框、概要、标注、编号）计算、画布水印与署名叠加层、
//! 分支 PDF 渲染、范围裁切几何。各导出命令共用，避免每个命令各写一份。

use crate::{CommandError, Session};
use mm_export::{Adornments, Overlays, TextWatermark, adorn_sheet};
use mm_layout::{EstimateMeasurer, Metrics, Rect, SheetLayout, layout_sheet};
use mm_model::TopicKey;
use serde_json::{Value, json};

/// 计算一张画布的布局与附加物。附加物几何规则见 `mm_export::adorn` 模块文档。
pub(crate) fn layout_with_adornments(
    session: &Session,
    sheet_idx: usize,
) -> Result<(SheetLayout, Adornments), CommandError> {
    let layout = layout_sheet(
        session.doc(),
        sheet_idx,
        &EstimateMeasurer,
        &Metrics::default(),
    )
    .ok_or_else(|| CommandError::BadArgs("无法计算布局".into()))?;
    let styles = mm_style::resolve(session.doc(), sheet_idx);
    let adornments = adorn_sheet(
        session.doc(),
        sheet_idx,
        &layout,
        &EstimateMeasurer,
        &|key: TopicKey| styles.as_ref().and_then(|s| s.topic(key).cloned()),
    );
    Ok((layout, adornments))
}

/// 画布水印扩展内容 → 叠加层水印。图片型水印返回 `Ok(None)` 并在返回值里如实说明。
pub(crate) fn sheet_watermark_overlay(
    session: &Session,
    sheet_idx: usize,
) -> Option<TextWatermark> {
    let sheet = session.doc().sheets().get(sheet_idx)?;
    let exts = sheet.extra.get("extensions")?.as_array()?;
    for ext in exts {
        if ext.get("provider").and_then(Value::as_str) != Some("org.xmind.ui.watermark") {
            continue;
        }
        let content = ext.get("content")?;
        if content.get("kind").and_then(Value::as_str) == Some("image") {
            // 图片型水印还没有实现渲染，不能假装画上了。
            return None;
        }
        let text = content
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if text.is_empty() {
            return None;
        }
        let font_size = content
            .get("fontSize")
            .and_then(Value::as_f64)
            .unwrap_or(28.0)
            .clamp(6.0, 200.0) as f32;
        let color = content
            .get("color")
            .and_then(Value::as_str)
            .and_then(mm_layout::Color::parse)
            .unwrap_or(mm_layout::Color::BLACK);
        let opacity = content
            .get("opacity")
            .and_then(Value::as_f64)
            .unwrap_or(0.3)
            .clamp(0.0, 1.0) as f32;
        let rotation = content
            .get("rotationDegrees")
            .or_else(|| content.get("rotation"))
            .and_then(Value::as_f64)
            .unwrap_or(-30.0)
            .clamp(-180.0, 180.0) as f32;
        // 平铺密度（本软件自定的间距换算，未经原版确认）。
        let factor = match content.get("density").and_then(Value::as_str) {
            Some("sparse") => 3.2,
            Some("dense") => 1.7,
            _ => 2.4,
        };
        let est_w = text.chars().count() as f32 * font_size * 0.62;
        let cell = ((est_w * factor).max(120.0), (font_size * factor).max(80.0));
        return Some(TextWatermark {
            text: text.to_string(),
            font_size,
            color,
            opacity,
            rotation,
            cell,
        });
    }
    None
}

/// 画布水印存在但渲染不了（图片型）时的如实说明。文字型返回 `None`。
pub(crate) fn watermark_image_unsupported(
    session: &Session,
    sheet_idx: usize,
) -> Option<&'static str> {
    let sheet = session.doc().sheets().get(sheet_idx)?;
    let exts = sheet.extra.get("extensions")?.as_array()?;
    for ext in exts {
        if ext.get("provider").and_then(Value::as_str) == Some("org.xmind.ui.watermark")
            && ext
                .get("content")
                .and_then(|c| c.get("kind"))
                .and_then(Value::as_str)
                == Some("image")
        {
            return Some("图片型画布水印暂不渲染");
        }
    }
    None
}

const REMOVE_WATERMARK_KEY: &str = "exportRemoveWatermark";
const IMAGE_BRANDING_KEY: &str = "imageExportBranding";

/// 图片导出的叠加层：画布水印（可开关）与署名标识。
pub(crate) fn export_overlays(session: &Session, sheet_idx: usize, branding: bool) -> Overlays {
    // 偏好形状有布尔与对象两种历史写法（export.removeWatermark 存布尔），都认。
    let strip = match session.preference(REMOVE_WATERMARK_KEY) {
        Some(Value::Bool(b)) => *b,
        Some(v) => v.get("enabled").and_then(Value::as_bool).unwrap_or(false),
        None => false,
    };
    let branding_spec = if branding {
        session
            .preference(IMAGE_BRANDING_KEY)
            .filter(|v| v.get("enabled").and_then(Value::as_bool).unwrap_or(false))
            .map(|v| {
                let text = v
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or("Mindmap")
                    .to_string();
                let position = v
                    .get("position")
                    .and_then(Value::as_str)
                    .unwrap_or("bottomRight")
                    .to_string();
                (text, position)
            })
    } else {
        None
    };
    Overlays {
        sheet_watermark: sheet_watermark_overlay(session, sheet_idx),
        strip_watermark: strip,
        print_watermark: None,
        branding: branding_spec,
    }
}

/// 图片导出内容范围偏好。
pub(crate) fn image_content_mode(session: &Session) -> String {
    session
        .preference("imageExportContent")
        .and_then(Value::as_str)
        .unwrap_or("currentSheet")
        .to_string()
}

/// 打印/导出自定义水印（print.watermark 配置）→ 叠加层。
/// 字号三档与深浅色为本软件自定的原创档位，未经原版确认。
pub(crate) fn print_watermark_overlay(
    cfg: &serde_json::Map<String, Value>,
) -> Option<TextWatermark> {
    let wm = cfg.get("watermark").and_then(Value::as_object)?;
    if !wm.get("enabled").and_then(Value::as_bool).unwrap_or(false) {
        return None;
    }
    let text = wm
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or("Mindmap")
        .trim();
    if text.is_empty() {
        return None;
    }
    let font_size = match wm.get("size").and_then(Value::as_str) {
        Some("small") => 26.0,
        Some("large") => 64.0,
        _ => 44.0,
    };
    let dark = wm.get("tone").and_then(Value::as_str) == Some("dark");
    let color = if dark {
        mm_layout::Color::BLACK
    } else {
        mm_layout::Color::rgb(0xbd, 0xc1, 0xc6)
    };
    let opacity = if dark { 0.28 } else { 0.5 };
    let est_w = text.chars().count() as f32 * font_size * 0.62;
    Some(TextWatermark {
        text: text.to_string(),
        font_size,
        color,
        opacity,
        rotation: -30.0,
        cell: ((est_w * 2.2).max(140.0), (font_size * 2.4).max(90.0)),
    })
}

/// 打印时是否关闭画布水印（print.watermark 关闭 + export.removeWatermark 都尊重）。
pub(crate) fn print_strip_watermark(session: &Session) -> bool {
    match session.preference(REMOVE_WATERMARK_KEY) {
        Some(Value::Bool(b)) => *b,
        Some(v) => v.get("enabled").and_then(Value::as_bool).unwrap_or(false),
        None => false,
    }
}

/// 分支导出的 PDF：分支布局 + 附加物中落在分支范围内的部分。
/// 附加物端点在分支外时如实跳过（几何依赖全图画布坐标，近似按分支布局重算）。
pub(crate) fn branch_layout_adornments(
    session: &Session,
    sheet_idx: usize,
    branch: TopicKey,
) -> Result<(SheetLayout, Adornments), CommandError> {
    let layout = mm_layout::layout_branch(
        session.doc(),
        sheet_idx,
        Some(branch),
        &EstimateMeasurer,
        &Metrics::default(),
    )
    .ok_or_else(|| CommandError::BadArgs("无法计算分支布局".into()))?;
    // 分支布局里没有根画布外的上下文：外框/概要的范围按分支内可见兄弟计算，
    // 关系线端点不在分支内则如实跳过（adorn_sheet 已按存在性统计）。
    let styles = mm_style::resolve(session.doc(), sheet_idx);
    let adornments = adorn_sheet(
        session.doc(),
        sheet_idx,
        &layout,
        &EstimateMeasurer,
        &|key: TopicKey| styles.as_ref().and_then(|s| s.topic(key).cloned()),
    );
    Ok((layout, adornments))
}

/// 专区裁切：把专区范围（文件坐标，原点在中心主题锚点，未经原版确认）
/// 换算成布局坐标矩形。
pub(crate) fn zone_rect_in_layout(
    layout: &SheetLayout,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
) -> Option<Rect> {
    let root = layout.nodes.first()?;
    let ax = root.rect.x + root.rect.w / 2.0;
    let ay = root.rect.center_y();
    Some(Rect {
        x: ax + x as f32,
        y: ay + y as f32,
        w: width.max(1.0) as f32,
        h: height.max(1.0) as f32,
    })
}

/// 输出 JSON 里附加物的如实统计。
pub(crate) fn adornment_stats(ads: &Adornments) -> Value {
    json!({
        "renderedRelationships": ads.rendered_relationships,
        "renderedRelationshipTitles": ads.rendered_relationship_titles,
        "skippedRelationships": ads.skipped_relationships,
        "skippedRelationshipTitles": ads.skipped_relationship_titles,
        "skippedSummaries": ads.skipped_summaries,
        "skippedCallouts": ads.skipped_callouts,
        "skippedBoundaries": ads.skipped_boundaries,
    })
}
