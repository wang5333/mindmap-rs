//! 任务排期与工作日历计算（#237/#239/#240 的引擎核心）。
//!
//! 纯函数模块：输入是任务字段快照与日历设置，输出日期推算结果。
//! 不写文档，不写文件；调用方（task.rs / map_format.rs 后继实现）负责落成 Op。
//!
//! 数据形态：
//! - 周工作日：1–7 整数数组（ISO 周一=1…周日=7，对齐原版 `defaultWorkingDays`）；
//! - 例外规则：`{type: "WORKING_DAY"|"NON_WORKING_DAY", frequency, selectedDates,
//!   interval, effectiveRange}`（对齐原版 §13.3，旧版自定义键 `{date, working, repeat}`
//!   在读取侧兼容换算）；
//! - 推算规则（未经原版确认的本软件语义，注释如实标注）：
//!   FS：后续开始 ≥ 前置截止 +1ms；SS：后续开始 ≥ 前置开始；
//!   FF/SF：后续截止 ≥ 前置截止/前置开始（移动整个任务保持时长）；
//!   开启跳过非工作日时，落点在非工作日的时刻顺推到下一工作日开工时刻。

use serde_json::Value;

/// 一天毫秒数。
pub(super) const DAY_MS: u64 = 86_400_000;

/// 从毫秒时间戳取「自 1970-01-01 起的整日数」（UTC，向下取整语义只对非负值有意义，
/// 任务日期均为非负时间戳）。
pub(super) fn day_of(ms: u64) -> u64 {
    ms / DAY_MS
}

/// ISO 星期几：周一=1 … 周日=7。day 0（1970-01-01）是周四=4。
pub(super) fn weekday_of(day: u64) -> u64 {
    (day % 7 + 3) % 7 + 1
}

/// 公历 (年, 月, 日)。Howard Hinnant 算法，与 layout/export 中的实现一致。
pub(super) fn civil_from_days(z: u64) -> (i64, u32, u32) {
    let z = z as i64 + 719_468;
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

/// (年, 月, 日) 回算整日数；非法输入返回 `None`（2 月 30 日之类）。
pub(super) fn days_from_civil(y: i64, m: u32, d: u32) -> Option<u64> {
    if !(1..=12).contains(&m) || d == 0 {
        return None;
    }
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let dim = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if leap => 29,
        _ => 28,
    };
    if d > dim {
        return None;
    }
    let yy = if m <= 2 { y - 1 } else { y };
    let era = if yy >= 0 { yy } else { yy - 399 } / 400;
    let yoe = (yy - era * 400) as u64;
    let mp = if m > 2 { m - 3 } else { m + 9 } as u64;
    let doy = (153 * mp + 2) / 5 + u64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe as i64 - 719_468;
    u64::try_from(days).ok()
}

/// 某年某月的天数。
fn days_in_month(y: i64, m: u32) -> u32 {
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if leap => 29,
        _ => 28,
    }
}

/// 解析 `YYYY-MM-DD`。
pub(super) fn parse_date(text: &str) -> Option<u64> {
    let mut parts = text.split('-');
    let y: i64 = parts.next()?.parse().ok()?;
    let m: u32 = parts.next()?.parse().ok()?;
    let d: u32 = parts.next()?.parse().ok()?;
    parts.next().is_none().then_some(())?;
    days_from_civil(y, m, d)
}

/// 工作日历：周工作日 + 例外规则。全部用整日数（day 序号）表达，与毫秒无关。
#[derive(Clone, Debug, Default)]
pub(super) struct Calendar {
    /// ISO 周一=1…周日=7；空表示尚未配置（调用方决定缺省语义）。
    pub working_days: Vec<u64>,
    pub rules: Vec<CalendarRule>,
}

#[derive(Clone, Debug)]
pub(super) struct CalendarRule {
    /// true = 这一天按工作日算，false = 非工作日。
    pub working: bool,
    pub frequency: Frequency,
    /// 锚定日期（day 序号）。无日期锚的规则不参与计算。
    pub dates: Vec<u64>,
    /// 每隔几次（≥1，缺省 1）。
    pub interval: u64,
    /// 生效区间 [start, end]（day 序号，含端点）；None 表示不限。
    pub range: (Option<u64>, Option<u64>),
    /// 重复总次数上限（RRULE COUNT，含首次）；None 表示不限。
    pub count: Option<u64>,
    /// 重复终止日（RRULE UNTIL，day 序号，含当天）；None 表示不限。
    pub until: Option<u64>,
    /// 排除日期（EXDATE，day 序号）：这些日子即使命中重复也不生效。
    pub exdates: Vec<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Frequency {
    None,
    Daily,
    Weekly,
    MonthlyByDate,
    MonthlyByWeekday,
    Yearly,
}

impl Frequency {
    pub(super) fn parse(text: &str) -> Option<Self> {
        Some(match text.to_ascii_uppercase().as_str() {
            "NONE" | "" => Self::None,
            "DAILY" => Self::Daily,
            "WEEKLY" => Self::Weekly,
            "MONTHLY_BY_DATE" | "MONTHLY" => Self::MonthlyByDate,
            "MONTHLY_BY_WEEKDAY" => Self::MonthlyByWeekday,
            "YEARLY" => Self::Yearly,
            _ => return Option::None,
        })
    }
}

impl Calendar {
    /// 从画布扩展内容解析日历。支持两种形态：
    /// - 原版 `org.xmind.ui.working-day-settings`：`{defaultWorkingDays:[1..7], rules:[…]}`；
    /// - 旧版自定义 `org.xmind.ui.task.calendar`：`{workingDays:[0..6], exceptions:[{date,working,repeat}]}`。
    ///
    /// 解析失败（类型不对）的字段跳过；整数越界的日期丢弃。
    pub(super) fn from_json(content: &Value) -> Calendar {
        let mut cal = Calendar::default();
        // 周工作日：原版 1-7 / 旧版 0-6（0=周日）。
        if let Some(arr) = content.get("defaultWorkingDays").and_then(Value::as_array) {
            for v in arr {
                if let Some(d) = v.as_u64().filter(|d| (1..=7).contains(d)) {
                    cal.working_days.push(d);
                }
            }
        } else if let Some(arr) = content.get("workingDays").and_then(Value::as_array) {
            for v in arr {
                if let Some(d) = v.as_u64().filter(|d| *d <= 6) {
                    // 0=周日 → 7；1-6 → 同值（周一=1 … 周六=6）
                    cal.working_days.push(if d == 0 { 7 } else { d });
                }
            }
        }
        cal.working_days.sort_unstable();
        cal.working_days.dedup();

        // 例外规则
        if let Some(arr) = content.get("rules").and_then(Value::as_array) {
            for rule in arr {
                let working = matches!(
                    rule.get("type").and_then(Value::as_str),
                    Some("WORKING_DAY")
                );
                let frequency = rule
                    .get("frequency")
                    .and_then(Value::as_str)
                    .and_then(Frequency::parse)
                    .unwrap_or(Frequency::None);
                let interval = rule
                    .get("interval")
                    .and_then(Value::as_u64)
                    .unwrap_or(1)
                    .max(1);
                let dates: Vec<u64> = rule
                    .get("selectedDates")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .filter_map(parse_date)
                            .collect()
                    })
                    .unwrap_or_default();
                let range = rule.get("effectiveRange").map(|r| {
                    (
                        r.get("start").and_then(Value::as_str).and_then(parse_date),
                        r.get("end").and_then(Value::as_str).and_then(parse_date),
                    )
                });
                let count = rule.get("count").and_then(Value::as_u64).filter(|c| *c > 0);
                let until = rule
                    .get("until")
                    .and_then(Value::as_str)
                    .and_then(parse_date);
                let exdates: Vec<u64> = rule
                    .get("excludeDates")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .filter_map(parse_date)
                            .collect()
                    })
                    .unwrap_or_default();
                if !dates.is_empty() {
                    cal.rules.push(CalendarRule {
                        working,
                        frequency,
                        dates,
                        interval,
                        range: range.unwrap_or((None, None)),
                        count,
                        until,
                        exdates,
                    });
                }
            }
        } else if let Some(arr) = content.get("exceptions").and_then(Value::as_array) {
            for exc in arr {
                let Some(date) = exc.get("date").and_then(Value::as_str).and_then(parse_date)
                else {
                    continue;
                };
                let working = exc.get("working").and_then(Value::as_bool).unwrap_or(false);
                let frequency = exc
                    .get("repeat")
                    .and_then(Value::as_str)
                    .and_then(Frequency::parse)
                    .unwrap_or(Frequency::None);
                cal.rules.push(CalendarRule {
                    working,
                    frequency,
                    dates: vec![date],
                    interval: exc
                        .get("interval")
                        .and_then(Value::as_u64)
                        .unwrap_or(1)
                        .max(1),
                    range: (
                        exc.get("rangeStart")
                            .and_then(Value::as_str)
                            .and_then(parse_date),
                        exc.get("rangeEnd")
                            .and_then(Value::as_str)
                            .and_then(parse_date),
                    ),
                    count: exc.get("count").and_then(Value::as_u64).filter(|c| *c > 0),
                    until: exc
                        .get("until")
                        .and_then(Value::as_str)
                        .and_then(parse_date),
                    exdates: exc
                        .get("excludeDates")
                        .and_then(Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(Value::as_str)
                                .filter_map(parse_date)
                                .collect()
                        })
                        .unwrap_or_default(),
                });
            }
        }
        cal
    }

    /// 某一天是否工作日。规则优先于周设置；多条规则命中时日期锚精确命中者优先，
    /// 其余按在列表中出现顺序后者覆盖前者（与常见日历软件一致，未经原版确认）。
    pub(super) fn is_working(&self, day: u64) -> bool {
        let mut result = self.working_days.contains(&weekday_of(day));
        for rule in &self.rules {
            if rule.applies(day) {
                result = rule.working;
            }
        }
        result
    }

    /// 从 `day`（含）起找下一个工作日。上限 10 年，找不到返回 `None`（日历配置异常）。
    pub(super) fn next_working(&self, day: u64) -> Option<u64> {
        (day..).take(3660).find(|&d| self.is_working(d))
    }

    /// 把毫秒时刻对齐到工作时刻：落在工作日则原样；否则顺推到下一工作日 00:00。
    /// 用于跳过非工作日的排期（未经原版确认的对齐语义）。
    pub(super) fn align_working_ms(&self, ms: u64) -> Option<u64> {
        let day = day_of(ms);
        if self.is_working(day) {
            return Some(ms);
        }
        self.next_working(day + 1).map(|d| d * DAY_MS)
    }

    /// 推算 due：从 start 起按 `duration` 毫秒排期。关闭跳过时按毫秒直加；
    /// 开启跳过时按工作日计：时长折合整天数（不足一天按一天），从 start 所在
    /// 工作日数起，due 是最后一个计入工作日的当天结束时刻（23:59:59.999）。
    /// 任务排期按天粒度，未经原版确认。
    pub(super) fn due_after(&self, start: u64, duration: u64, skip: bool) -> Option<u64> {
        if !skip {
            return Some(start + duration);
        }
        let days_needed = duration.div_ceil(DAY_MS).max(1);
        let mut counted = 0u64;
        let mut day = day_of(start);
        if !self.is_working(day) {
            day = self.next_working(day + 1)?;
        }
        for _ in 0..3660u64 {
            if self.is_working(day) {
                counted += 1;
                if counted >= days_needed {
                    return Some((day + 1) * DAY_MS - 1);
                }
            }
            day += 1;
        }
        None
    }

    /// 推算 start：due 往前数 `duration` 对应的工作日（skip 开启时），
    /// 返回第一天计入工作日的开始时刻（00:00）；关闭跳过时毫秒直减。
    pub(super) fn start_before(&self, due: u64, duration: u64, skip: bool) -> Option<u64> {
        if !skip {
            return Some(due.saturating_sub(duration));
        }
        let days_needed = duration.div_ceil(DAY_MS).max(1);
        let mut counted = 0u64;
        let mut day = day_of(due);
        if !self.is_working(day) {
            // 截止日在非工作日时，先回退到前一个工作日。
            for _ in 0..3660u64 {
                day = day.saturating_sub(1);
                if day == 0 || self.is_working(day) {
                    break;
                }
            }
        }
        for _ in 0..3660u64 {
            if self.is_working(day) {
                counted += 1;
                if counted >= days_needed {
                    return Some(day * DAY_MS);
                }
            }
            if day == 0 {
                return None;
            }
            day -= 1;
        }
        None
    }
}

impl CalendarRule {
    /// 这条规则是否命中某一天：生效区间、UNTIL 终止、EXDATE 排除、COUNT 次数上限。
    fn applies(&self, day: u64) -> bool {
        if let (Some(start), _) = self.range
            && day < start
        {
            return false;
        }
        if let (_, Some(end)) = self.range
            && day > end
        {
            return false;
        }
        if let Some(until) = self.until
            && day > until
        {
            return false;
        }
        if self.exdates.contains(&day) {
            return false;
        }
        self.dates.iter().any(|&anchor| self.hits(anchor, day))
            && self
                .count
                .is_none_or(|limit| self.occurrence_index(day).is_some_and(|i| i < limit))
    }

    /// 这一天是规则序列中的第几次发生（0 起）；不在序列中返回 None。
    /// 迭代计数，上限 36600 次（约 100 年的日频规则）。
    fn occurrence_index(&self, day: u64) -> Option<u64> {
        if self.frequency == Frequency::None {
            return self.dates.contains(&day).then_some(0);
        }
        // 找到能命中这一天的锚定（多锚规则逐锚判定取首个命中）。
        let anchor = self.dates.iter().copied().find(|&a| self.hits(a, day))?;
        // 从锚定日起按频率步进数到目标日。
        let mut idx = 0u64;
        let mut cursor = anchor;
        for _ in 0..36_600u64 {
            if cursor == day {
                return Some(idx);
            }
            if cursor > day {
                return None;
            }
            idx += 1;
            cursor = self.step_forward(anchor, idx)?;
        }
        None
    }

    /// 序列中第 n 次（0 起）发生的日期；超出可算范围返回 None。
    fn step_forward(&self, anchor: u64, n: u64) -> Option<u64> {
        let step = n.saturating_mul(self.interval);
        match self.frequency {
            Frequency::None => (n == 0).then_some(anchor),
            Frequency::Daily => anchor.checked_add(step),
            Frequency::Weekly => anchor.checked_add(step.checked_mul(7)?),
            Frequency::MonthlyByDate | Frequency::MonthlyByWeekday => {
                let (y, m, d) = civil_from_days(anchor);
                let total = (y * 12 + i64::from(m) - 1).checked_add(i64::try_from(step).ok()?)?;
                let yy = total.div_euclid(12);
                let mm = u32::try_from(total.rem_euclid(12)).ok()? + 1;
                if self.frequency == Frequency::MonthlyByDate {
                    days_from_civil(yy, mm, d.min(days_in_month(yy, mm)))
                } else {
                    // 同月内第 N 个同星期：锚定日的 ordinal 与 weekday。
                    let weekday = weekday_of(anchor);
                    let ordinal = u64::from(d - 1) / 7;
                    let first = days_from_civil(yy, mm, 1)?;
                    let mut candidate = first;
                    while weekday_of(candidate) != weekday {
                        candidate += 1;
                    }
                    candidate += ordinal * 7;
                    let (cy, cm, _) = civil_from_days(candidate);
                    (cy == yy && cm == mm).then_some(candidate)
                }
            }
            Frequency::Yearly => {
                let (y, m, d) = civil_from_days(anchor);
                days_from_civil(y.checked_add(i64::try_from(step).ok()?)?, m, d)
                    .or_else(|| days_from_civil(y.checked_add(i64::try_from(step).ok()?)?, m, 28))
            }
        }
    }

    fn hits(&self, anchor: u64, day: u64) -> bool {
        match self.frequency {
            Frequency::None => day == anchor,
            Frequency::Daily => day >= anchor && (day - anchor).is_multiple_of(self.interval),
            Frequency::Weekly => {
                day >= anchor
                    && weekday_of(day) == weekday_of(anchor)
                    && ((day - anchor) / 7).is_multiple_of(self.interval)
            }
            Frequency::MonthlyByDate => {
                if day < anchor {
                    return false;
                }
                let (ay, am, ad) = civil_from_days(anchor);
                let (y, m, d) = civil_from_days(day);
                if d != ad {
                    return false;
                }
                let months = (y - ay) * 12 + m as i64 - am as i64;
                months >= 0 && (months as u64).is_multiple_of(self.interval)
            }
            Frequency::MonthlyByWeekday => {
                // 每月第 N 个星期 X：锚定日的 (ordinal, weekday)，目标日同序同星期。
                if day < anchor {
                    return false;
                }
                let (ay, am, ad) = civil_from_days(anchor);
                let (y, m, d) = civil_from_days(day);
                if weekday_of(day) != weekday_of(anchor) {
                    return false;
                }
                let ordinal = u64::from(ad - 1) / 7;
                if u64::from(d - 1) / 7 != ordinal {
                    return false;
                }
                let months = (y - ay) * 12 + m as i64 - am as i64;
                months >= 0 && (months as u64).is_multiple_of(self.interval)
            }
            Frequency::Yearly => {
                if day < anchor {
                    return false;
                }
                let (ay, am, ad) = civil_from_days(anchor);
                let (y, m, d) = civil_from_days(day);
                if m != am || d != ad {
                    return false;
                }
                (y - ay) >= 0 && ((y - ay) as u64).is_multiple_of(self.interval)
            }
        }
    }
}

/// 开启跳过时对齐到工作时刻，关闭时原样返回。
pub(super) fn align_or(cal: &Calendar, ms: u64, skip: bool) -> u64 {
    if skip {
        cal.align_working_ms(ms).unwrap_or(ms)
    } else {
        ms
    }
}
