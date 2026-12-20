//! 时钟注入（产品文档 5.4）：今天只用于计算，不写入对象；测试用 `FixedClock`。

use chrono::{DateTime, FixedOffset, Local, NaiveDate, SecondsFormat, TimeZone, Utc};

/// 时间戳统一格式：UTC、毫秒精度、`Z` 结尾（技术方案 2.4-6）。
/// 同一格式下字典序即时间序。
pub fn format_utc(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// 解析 RFC 3339 时间戳并归一到 UTC。
pub fn parse_utc(s: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|d| d.with_timezone(&Utc))
}

/// 时钟。所有“今天 / 本地日期”的计算都经它，投影因此是纯函数。
pub trait Clock: Send + Sync {
    fn now_utc(&self) -> DateTime<Utc>;
    fn today_local(&self) -> NaiveDate;
    /// 某一 UTC 时刻在本地时区对应的日历日期（今日已完成、回顾口径用）。
    fn local_date(&self, utc: &DateTime<Utc>) -> NaiveDate;
    /// 当前时间的统一格式时间戳。
    fn stamp(&self) -> String {
        format_utc(self.now_utc())
    }
}

/// 系统时钟：UTC 取系统时间，本地日期取系统时区。
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_utc(&self) -> DateTime<Utc> {
        Utc::now()
    }

    fn today_local(&self) -> NaiveDate {
        Local::now().date_naive()
    }

    fn local_date(&self, utc: &DateTime<Utc>) -> NaiveDate {
        utc.with_timezone(&Local).date_naive()
    }
}

/// 测试用固定时钟：时刻与相对 UTC 的偏移都固定，不受跑测试机器时区影响。
#[derive(Debug, Clone)]
pub struct FixedClock {
    now: DateTime<Utc>,
    offset: FixedOffset,
}

impl FixedClock {
    /// 由 UTC 时刻与本地偏移（秒，东为正）构造。
    pub fn from_utc(now: DateTime<Utc>, offset_secs: i32) -> Option<FixedClock> {
        let offset = FixedOffset::east_opt(offset_secs)?;
        Some(FixedClock { now, offset })
    }

    /// 由本地时间各分量与本地偏移（秒，东为正）构造；对应 UTC 时刻一并算出。
    #[allow(clippy::too_many_arguments)]
    pub fn from_local(
        year: i32,
        month: u32,
        day: u32,
        hour: u32,
        minute: u32,
        second: u32,
        offset_secs: i32,
    ) -> Option<FixedClock> {
        let offset = FixedOffset::east_opt(offset_secs)?;
        let local = offset
            .with_ymd_and_hms(year, month, day, hour, minute, second)
            .single()?;
        Some(FixedClock {
            now: local.with_timezone(&Utc),
            offset,
        })
    }
}

impl Clock for FixedClock {
    fn now_utc(&self) -> DateTime<Utc> {
        self.now
    }

    fn today_local(&self) -> NaiveDate {
        self.now.with_timezone(&self.offset).date_naive()
    }

    fn local_date(&self, utc: &DateTime<Utc>) -> NaiveDate {
        utc.with_timezone(&self.offset).date_naive()
    }
}
