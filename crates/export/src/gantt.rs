//! 甘特图时间轴 SVG 渲染器：按任务真实起止日期、工期、进度、汇总状态与依赖关系
//! 绘制左侧任务列表与右侧日期刻度时间轴，供 `gantt.exportImage`（SVG/PNG/JPEG）
//! 与 `print.gantt`（PDF）共用。

use std::collections::HashMap;
use std::fmt::Write;

const DAY_MS: i64 = 86_400_000;
const FONT: &str = "system-ui, 'PingFang SC', 'Microsoft YaHei', sans-serif";

/// 单条甘特任务数据。
#[derive(Clone, Debug)]
pub struct GanttTask {
    pub id: String,
    pub title: String,
    pub depth: usize,
    pub start_ms: Option<i64>,
    pub due_ms: Option<i64>,
    pub duration_ms: Option<i64>,
    /// 归一化进度 `0.0..=1.0`。
    pub progress: f64,
    pub status: String,
    pub summary: bool,
    pub assignees: Vec<String>,
    /// 前置依赖：`(前置任务 ID, 依赖类型 FS/SS/FF/SF)`。
    pub dependencies: Vec<(String, String)>,
}

/// 时间刻度共享计算结果：渲染器与引擎视图模型（gantt.open/edit）共用，
/// 保证两边看到的时间轴完全一致。
#[derive(Clone, Debug)]
pub struct GanttScale {
    /// 每条任务解析后的 (start_ms, due_ms)，与输入任务一一对应。
    pub resolved: Vec<(i64, i64)>,
    /// 时间轴首日（UTC 天数序号）。
    pub min_day: i64,
    /// 时间轴末日后一天（不含）。
    pub max_day: i64,
    /// 每天像素宽。
    pub day_px: f64,
    /// 刻度间隔天数（1/2/7/14）。
    pub tick_step: i64,
}

/// 解析任务起止时间与时间轴刻度（与渲染器同一套规则）。
pub fn resolve_gantt_scale(tasks: &[GanttTask]) -> GanttScale {
    let mut resolved: Vec<(i64, i64)> = Vec::with_capacity(tasks.len());
    let mut anchor_ms: Option<i64> = None;
    for task in tasks {
        if let Some(s) = task.start_ms {
            anchor_ms = Some(anchor_ms.map_or(s, |a| a.min(s)));
        } else if let Some(d) = task.due_ms {
            let s = d - task.duration_ms.unwrap_or(DAY_MS).max(DAY_MS);
            anchor_ms = Some(anchor_ms.map_or(s, |a| a.min(s)));
        }
    }
    // 2026-01-01T00:00:00Z 兜底基准（仅当全部任务均未设置日期时使用）
    let fallback_start = anchor_ms.unwrap_or(1_767_225_600_000);
    for (idx, task) in tasks.iter().enumerate() {
        let dur = task.duration_ms.unwrap_or(DAY_MS).max(3_600_000);
        let (start, due) = match (task.start_ms, task.due_ms) {
            (Some(s), Some(d)) if d >= s => (s, d.max(s + 3_600_000)),
            (Some(s), Some(_)) => (s, s + dur),
            (Some(s), None) => (s, s + dur),
            (None, Some(d)) => (d - dur, d),
            (None, None) => {
                let s = fallback_start + (idx as i64) * DAY_MS;
                (s, s + dur)
            }
        };
        resolved.push((start, due));
    }

    let (min_ms, max_ms) = resolved
        .iter()
        .fold((i64::MAX, i64::MIN), |(lo, hi), &(s, d)| {
            (lo.min(s), hi.max(d))
        });
    let min_day = if resolved.is_empty() {
        floor_div(fallback_start, DAY_MS)
    } else {
        floor_div(min_ms, DAY_MS) - 1
    };
    let raw_max_day = if resolved.is_empty() {
        min_day + 7
    } else {
        floor_div(max_ms + DAY_MS - 1, DAY_MS) + 1
    };
    let max_day = raw_max_day.max(min_day + 7);
    let span_days = (max_day - min_day).max(1);
    let day_px: f64 = if span_days <= 14 {
        48.0
    } else if span_days <= 35 {
        28.0
    } else if span_days <= 90 {
        14.0
    } else {
        (960.0 / span_days as f64).clamp(4.0, 12.0)
    };
    let tick_step: i64 = if day_px >= 40.0 {
        1
    } else if day_px >= 20.0 {
        2
    } else if day_px >= 10.0 {
        7
    } else {
        14
    };
    GanttScale {
        resolved,
        min_day,
        max_day,
        day_px,
        tick_step,
    }
}

/// UTC 天数序号 → (年, 月, 日)。导出给引擎视图模型用。
pub fn gantt_civil_from_days(day: i64) -> (i64, u32, u32) {
    civil_from_days(day)
}

/// 渲染真实时间轴甘特图 SVG，返回 `(svg文本, 宽, 高)`。
pub fn render_gantt_svg(sheet_title: &str, tasks: &[GanttTask]) -> (String, u32, u32) {
    const TABLE_W: f64 = 340.0;
    const RIGHT_PAD: f64 = 36.0;
    const HEADER_H: f64 = 78.0;
    const ROW_H: f64 = 36.0;
    const BOTTOM_PAD: f64 = 24.0;

    // 时间刻度与任务解析：与引擎视图模型共享同一套计算（resolve_gantt_scale）。
    let scale = resolve_gantt_scale(tasks);
    let resolved = &scale.resolved;
    let min_day = scale.min_day;
    let max_day = scale.max_day;
    let day_px = scale.day_px;
    let span_days = (max_day - min_day).max(1);
    let timeline_w = (span_days as f64 * day_px).max(420.0);
    let total_w = (TABLE_W + timeline_w + RIGHT_PAD).ceil() as u32;
    let body_rows = tasks.len().max(1);
    let total_h = (HEADER_H + body_rows as f64 * ROW_H + BOTTOM_PAD).ceil() as u32;

    let origin_ms = min_day * DAY_MS;
    let ms_to_x = |ms: i64| -> f64 { TABLE_W + ((ms - origin_ms) as f64 / DAY_MS as f64) * day_px };

    let mut svg = String::with_capacity(4096);
    let _ = write!(
        svg,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{total_w}" height="{total_h}" viewBox="0 0 {total_w} {total_h}" font-family="{FONT}">"##
    );
    let _ = write!(
        svg,
        r##"<rect width="{total_w}" height="{total_h}" fill="#ffffff"/>"##
    );
    // 顶部标题栏
    let _ = write!(
        svg,
        r##"<rect x="0" y="0" width="{total_w}" height="44" fill="#f8fafc"/><line x1="0" y1="44" x2="{total_w}" y2="44" stroke="#e2e8f0" stroke-width="1"/>"##
    );
    let _ = write!(
        svg,
        r##"<text x="18" y="28" font-size="17" font-weight="bold" fill="#0f172a">Gantt Schedule — {} ({} tasks)</text>"##,
        crate::escape(sheet_title),
        tasks.len()
    );
    // 列头与时间轴刻度栏
    let _ = write!(
        svg,
        r##"<rect x="0" y="44" width="{total_w}" height="34" fill="#f1f5f9"/><line x1="0" y1="{HEADER_H:.0}" x2="{total_w}" y2="{HEADER_H:.0}" stroke="#cbd5e1" stroke-width="1"/>"##
    );
    let _ = write!(
        svg,
        r##"<text x="18" y="66" font-size="12" font-weight="600" fill="#475569">任务</text><text x="205" y="66" font-size="12" font-weight="600" fill="#475569">日期</text><text x="295" y="66" font-size="12" font-weight="600" fill="#475569">进度</text>"##
    );

    // 纵向日期刻度与网格线
    let tick_step = scale.tick_step;
    let grid_bottom = HEADER_H + body_rows as f64 * ROW_H;
    let mut day = min_day;
    while day <= max_day {
        let x = TABLE_W + (day - min_day) as f64 * day_px;
        let (y, m, d) = civil_from_days(day);
        let label = if tick_step >= 7 {
            format!("{y:04}-{m:02}-{d:02}")
        } else {
            format!("{m:02}-{d:02}")
        };
        let _ = write!(
            svg,
            r##"<line x1="{x:.1}" y1="44" x2="{x:.1}" y2="{grid_bottom:.1}" stroke="#e2e8f0" stroke-width="1"/>"##
        );
        if day < max_day {
            let _ = write!(
                svg,
                r##"<text x="{:.1}" y="66" font-size="11" fill="#64748b">{label}</text>"##,
                x + 4.0
            );
        }
        day += tick_step;
    }

    // 表格与时间轴分隔线
    let _ = write!(
        svg,
        r##"<line x1="{TABLE_W:.0}" y1="44" x2="{TABLE_W:.0}" y2="{grid_bottom:.1}" stroke="#cbd5e1" stroke-width="1.5"/>"##
    );

    // 3. 绘制每一行任务与真实日期位置条
    let mut bar_coords: HashMap<&str, (f64, f64, f64)> = HashMap::with_capacity(tasks.len());
    if tasks.is_empty() {
        let _ = write!(
            svg,
            r##"<text x="18" y="{:.1}" font-size="13" fill="#64748b">当前画布暂无任务</text>"##,
            HEADER_H + 22.0
        );
    } else {
        for (i, (task, &(start_ms, due_ms))) in tasks.iter().zip(resolved.iter()).enumerate() {
            let row_y = HEADER_H + i as f64 * ROW_H;
            if i % 2 == 1 {
                let _ = write!(
                    svg,
                    r##"<rect x="0" y="{row_y:.1}" width="{total_w}" height="{ROW_H:.1}" fill="#f8fafc" fill-opacity="0.7"/>"##
                );
            }
            let _ = write!(
                svg,
                r##"<line x1="0" y1="{:.1}" x2="{total_w}" y2="{:.1}" stroke="#f1f5f9" stroke-width="1"/>"##,
                row_y + ROW_H,
                row_y + ROW_H
            );

            // 左侧文字：缩进标题 + 日期区间 + 进度%
            let title_x = 16.0 + (task.depth.min(5) as f64) * 12.0;
            let short_title = truncate_chars(&task.title, 14);
            let title_weight = if task.summary { "700" } else { "400" };
            let _ = write!(
                svg,
                r##"<text x="{title_x:.1}" y="{:.1}" font-size="12.5" font-weight="{title_weight}" fill="#1e293b">{}</text>"##,
                row_y + 22.0,
                crate::escape(&short_title)
            );

            let (_, sm, sd) = civil_from_days(floor_div(start_ms, DAY_MS));
            let (_, dm, dd) = civil_from_days(floor_div(due_ms, DAY_MS));
            let date_text = format!("{sm:02}/{sd:02}-{dm:02}/{dd:02}");
            let _ = write!(
                svg,
                r##"<text x="202" y="{:.1}" font-size="11" fill="#64748b">{date_text}</text>"##,
                row_y + 22.0
            );

            let prog = normalize_progress(task.progress);
            let pct = (prog * 100.0).round() as u32;
            let _ = write!(
                svg,
                r##"<text x="296" y="{:.1}" font-size="11.5" fill="#334155">{pct}%</text>"##,
                row_y + 22.0
            );

            // 右侧时间轴任务条
            let x1 = ms_to_x(start_ms).max(TABLE_W + 2.0);
            let x2 = ms_to_x(due_ms).max(x1 + 10.0);
            let bar_w = (x2 - x1).max(10.0);
            let bar_y = row_y + 9.0;
            let bar_h = 18.0;
            let bar_mid_y = bar_y + bar_h / 2.0;
            bar_coords.insert(task.id.as_str(), (x1, x1 + bar_w, bar_mid_y));

            if task.summary {
                // 汇总任务深色横梁与两端尖角
                let _ = write!(
                    svg,
                    r##"<rect x="{x1:.1}" y="{:.1}" width="{bar_w:.1}" height="8" rx="2" fill="#334155"/><polygon points="{x1:.1},{:.1} {:.1},{:.1} {x1:.1},{:.1}" fill="#334155"/><polygon points="{:.1},{:.1} {:.1},{:.1} {:.1},{:.1}" fill="#334155"/>"##,
                    bar_y + 4.0,
                    bar_y + 12.0,
                    x1 + 6.0,
                    bar_y + 12.0,
                    bar_y + 18.0,
                    x1 + bar_w,
                    bar_y + 12.0,
                    x1 + bar_w - 6.0,
                    bar_y + 12.0,
                    x1 + bar_w,
                    bar_y + 18.0,
                );
            } else {
                let (track_fill, fill_color) = if task.status == "done" || prog >= 0.999 {
                    ("#bbf7d0", "#16a34a")
                } else if prog > 0.0 {
                    ("#bfdbfe", "#2563eb")
                } else {
                    ("#e2e8f0", "#6366f1")
                };
                let fill_w = (bar_w * prog).clamp(0.0, bar_w);
                let _ = write!(
                    svg,
                    r##"<rect x="{x1:.1}" y="{bar_y:.1}" width="{bar_w:.1}" height="{bar_h:.1}" rx="4" fill="{track_fill}" stroke="#94a3b8" stroke-width="0.6"/>"##
                );
                if fill_w > 0.5 {
                    let _ = write!(
                        svg,
                        r##"<rect x="{x1:.1}" y="{bar_y:.1}" width="{fill_w:.1}" height="{bar_h:.1}" rx="4" fill="{fill_color}"/>"##
                    );
                }
            }

            if !task.assignees.is_empty() {
                let label = truncate_chars(&task.assignees.join(","), 16);
                let _ = write!(
                    svg,
                    r##"<text x="{:.1}" y="{:.1}" font-size="10.5" fill="#475569">{}</text>"##,
                    x1 + bar_w + 6.0,
                    row_y + 22.0,
                    crate::escape(&label)
                );
            }
        }
    }

    // 4. 绘制任务依赖箭头连线（FS/SS/FF/SF）
    for task in tasks {
        let Some(&(dst_l, dst_r, dst_y)) = bar_coords.get(task.id.as_str()) else {
            continue;
        };
        for (pred_id, dep_type) in &task.dependencies {
            let Some(&(src_l, src_r, src_y)) = bar_coords.get(pred_id.as_str()) else {
                continue;
            };
            let (sx, dx) = match dep_type.as_str() {
                "SS" => (src_l, dst_l),
                "FF" => (src_r, dst_r),
                "SF" => (src_l, dst_r),
                _ => (src_r, dst_l), // FS 默认
            };
            let mid_x = (sx + 10.0).max((sx + dx) / 2.0);
            let _ = write!(
                svg,
                r##"<path d="M {sx:.1} {src_y:.1} L {mid_x:.1} {src_y:.1} L {mid_x:.1} {dst_y:.1} L {dx:.1} {dst_y:.1}" fill="none" stroke="#f97316" stroke-width="1.4"/><polygon points="{dx:.1},{dst_y:.1} {:.1},{:.1} {:.1},{:.1}" fill="#f97316"/>"##,
                dx - 5.0,
                dst_y - 3.5,
                dx - 5.0,
                dst_y + 3.5
            );
        }
    }

    svg.push_str("</svg>");
    (svg, total_w, total_h)
}

fn normalize_progress(raw: f64) -> f64 {
    if !raw.is_finite() || raw <= 0.0 {
        0.0
    } else if raw > 1.0 {
        (raw / 100.0).clamp(0.0, 1.0)
    } else {
        raw.clamp(0.0, 1.0)
    }
}

fn floor_div(a: i64, b: i64) -> i64 {
    a.div_euclid(b)
}

/// Howard Hinnant 算法：从 1970-01-01 起的整日数换算为公历 `(年, 月, 日)`。
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (year, m as u32, d as u32)
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}
