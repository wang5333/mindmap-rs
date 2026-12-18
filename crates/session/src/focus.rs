use std::time::{Duration, Instant};
use time::OffsetDateTime;
#[derive(Default)]
pub(crate) struct FocusClock {
    day: Option<time::Date>,
    elapsed: std::time::Duration,
    started: Option<std::time::Instant>,
}

impl FocusClock {
    /// 计算截至 now/tick 的累计专注时长。
    ///
    /// - 无 started 时运行时间为零。
    /// - 同日：elapsed + 运行时间。
    /// - 跨日：取运行时间与本日已过时长（now 距午夜的绝对值）的较小者。
    fn total(&self, now: OffsetDateTime, tick: Instant) -> Duration {
        let running = match self.started {
            Some(s) => tick.saturating_duration_since(s),
            None => Duration::ZERO,
        };

        match self.day {
            Some(d) if d == now.date() => self.elapsed.saturating_add(running),
            Some(_) => {
                // 跨日：本日已过时长 = |now - 当日午夜|
                let midnight = now.replace_time(time::Time::MIDNIGHT);
                let today_elapsed = (now - midnight).unsigned_abs();
                running.min(today_elapsed)
            }
            None => running,
        }
    }

    /// 获取当前本地时间，回退到 UTC。
    fn now() -> OffsetDateTime {
        OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc())
    }

    /// 返回累计专注秒数。
    pub(crate) fn seconds(&self) -> u64 {
        let now = Self::now();
        let tick = Instant::now();
        self.total(now, tick).as_secs()
    }

    /// 开始计时。若日期已变更则先清零累计值。
    pub(crate) fn start(&mut self) {
        if self.started.is_none() {
            let now = Self::now();
            if self.day != Some(now.date()) {
                self.elapsed = Duration::ZERO;
            }
            self.day = Some(now.date());
            self.started = Some(Instant::now());
        }
    }

    /// 停止计时，将运行时长累加到 elapsed 并清除 started。
    pub(crate) fn stop(&mut self) {
        if self.started.is_some() {
            let now = Self::now();
            let tick = Instant::now();
            let total = self.total(now, tick);
            self.started = None;
            self.day = Some(now.date());
            self.elapsed = total;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    use time::OffsetDateTime;

    /// 跨日场景：elapsed 已有大量累计，started 在昨天，
    /// now 在第二天中午，应取运行时间与本日已过时长的较小者。
    #[test]
    fn test_total_cross_midnight() {
        // 昨天 23:00 UTC
        let yesterday = OffsetDateTime::UNIX_EPOCH + time::Duration::hours(23);
        let start = Instant::now();
        let tick = start + Duration::from_secs(7200);
        let clock = FocusClock {
            day: Some(yesterday.date()),
            elapsed: Duration::from_secs(3600),
            started: Some(start),
        };

        // now 是今天 12:00 UTC（第二天中午）
        let now = OffsetDateTime::UNIX_EPOCH + time::Duration::hours(36); // 今天 12:00

        let result = clock.total(now, tick);

        // 本日已过时长 = 12h，运行时间 = 2h，取较小者 = 2h
        assert_eq!(result, Duration::from_secs(7200));
        let one_am = OffsetDateTime::UNIX_EPOCH + time::Duration::hours(25);
        assert_eq!(clock.total(one_am, tick), Duration::from_secs(3600));
    }

    /// 同日累计场景：elapsed 已有 30 分钟，started 在 tick 前 15 分钟，
    /// now 与 day 同日，应返回 elapsed + 运行时间 = 45 分钟。
    #[test]
    fn test_total_same_day_accumulate() {
        // 今天 08:00 UTC
        let today = OffsetDateTime::UNIX_EPOCH + time::Duration::hours(8);
        let start = Instant::now();
        let tick = start + Duration::from_secs(900);
        let clock = FocusClock {
            day: Some(today.date()),
            elapsed: Duration::from_secs(1800),
            started: Some(start),
        };

        // now 仍是今天 09:00 UTC
        let now = OffsetDateTime::UNIX_EPOCH + time::Duration::hours(9);

        let result = clock.total(now, tick);

        // 同日：elapsed(30min) + running(15min) = 45min
        assert_eq!(result, Duration::from_secs(2700));
    }
}
