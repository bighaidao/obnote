//! 零依赖公历日期与 ISO-8601 周数计算模块。
//!
//! 提供公历 [`Date`] 结构、闰年与月天数判定、星期几（周一为 0）、ISO-8601 周数（W01..W53）、
//! 日期/月份前后翻页、`YYYY-MM-DD` 格式化与解析，以及 6×7 月历网格 [`month_grid`]。

use std::fmt;

/// 公历日期（年、月、日）。
#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug, Ord, PartialOrd)]
pub struct Date {
    /// 年份（例如 `2026`）。
    pub year: i32,
    /// 月份（`1..=12`）。
    pub month: u32,
    /// 日期（`1..=31`）。
    pub day: u32,
}

impl Date {
    /// 构造并校验公历日期；若月或日超出合法范围则返回 `None`。
    #[must_use]
    pub const fn new(year: i32, month: u32, day: u32) -> Option<Self> {
        if month < 1 || month > 12 {
            return None;
        }
        let max_day = Self::days_in_month(year, month);
        if day < 1 || day > max_day {
            return None;
        }
        Some(Self { year, month, day })
    }

    /// 判断给定公历年份是否为闰年。
    #[must_use]
    pub const fn is_leap_year(year: i32) -> bool {
        (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
    }

    /// 返回指定年月包含的天数；若月份不在 `1..=12` 范围内则返回 `0`。
    #[must_use]
    pub const fn days_in_month(year: i32, month: u32) -> u32 {
        match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 => {
                if Self::is_leap_year(year) {
                    29
                } else {
                    28
                }
            }
            _ => 0,
        }
    }

    /// 计算星期几，返回 `0..=6`（`0` 表示周一，`6` 表示周日）。
    ///
    /// 使用 Howard Hinnant 线性日历算法（`days_from_civil`）计算，适用于所有公历年份。
    #[must_use]
    pub const fn weekday_mon0(self) -> u32 {
        // 1970-01-01 为周四（周一基准下为 3）
        let days = self.to_days_since_epoch();
        let w = (days + 3).rem_euclid(7);
        w as u32
    }

    /// 计算当前日期所属的 ISO-8601 周数（`1..=53`）。
    ///
    /// ISO-8601 规定每周从周一开始，每年第 1 周为包含该年第一个周四的周。
    #[must_use]
    pub const fn iso_week_number(self) -> u32 {
        let wd = self.weekday_mon0() as i64;
        // 当前周的周四（必定与该周同属一个 ISO 周年）
        let thursday = Self::from_days_since_epoch(self.to_days_since_epoch() + (3 - wd));
        let jan1 = Self {
            year: thursday.year,
            month: 1,
            day: 1,
        };
        let doy0 = thursday.to_days_since_epoch() - jan1.to_days_since_epoch();
        (doy0 / 7 + 1) as u32
    }

    /// 返回前一天日期。
    #[must_use]
    pub const fn prev_day(self) -> Self {
        Self::from_days_since_epoch(self.to_days_since_epoch() - 1)
    }

    /// 返回后一天日期。
    #[must_use]
    pub const fn next_day(self) -> Self {
        Self::from_days_since_epoch(self.to_days_since_epoch() + 1)
    }

    /// 返回上一年的上一月对应日期（若当月天数少于原日则向下夹紧至月末）。
    #[must_use]
    pub const fn prev_month(self) -> Self {
        let (year, month) = Self::prev_year_month(self.year, self.month);
        let max_day = Self::days_in_month(year, month);
        let day = if self.day > max_day { max_day } else { self.day };
        Self { year, month, day }
    }

    /// 返回下一月对应日期（若目标月天数少于原日则向下夹紧至月末）。
    #[must_use]
    pub const fn next_month(self) -> Self {
        let (year, month) = Self::next_year_month(self.year, self.month);
        let max_day = Self::days_in_month(year, month);
        let day = if self.day > max_day { max_day } else { self.day };
        Self { year, month, day }
    }

    /// 计算给定 `(年, 月)` 的上一月 `(年, 月)`。
    #[must_use]
    pub const fn prev_year_month(year: i32, month: u32) -> (i32, u32) {
        if month <= 1 {
            (year - 1, 12)
        } else {
            (year, month - 1)
        }
    }

    /// 计算给定 `(年, 月)` 的下一月 `(年, 月)`。
    #[must_use]
    pub const fn next_year_month(year: i32, month: u32) -> (i32, u32) {
        if month >= 12 {
            (year + 1, 1)
        } else {
            (year, month + 1)
        }
    }

    /// 格式化为标准 `YYYY-MM-DD` 字符串。
    #[must_use]
    pub fn format_ymd(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    /// 严格解析 `YYYY-MM-DD` 格式字符串；格式或日期不合法时返回 `None`。
    #[must_use]
    pub fn parse_ymd(s: &str) -> Option<Self> {
        let bytes = s.as_bytes();
        if bytes.len() != 10 {
            return None;
        }
        if bytes.get(4).copied() != Some(b'-') || bytes.get(7).copied() != Some(b'-') {
            return None;
        }
        let year_str = s.get(0..4)?;
        let month_str = s.get(5..7)?;
        let day_str = s.get(8..10)?;
        if !year_str.bytes().all(|b| b.is_ascii_digit())
            || !month_str.bytes().all(|b| b.is_ascii_digit())
            || !day_str.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        let year = year_str.parse::<i32>().ok()?;
        let month = month_str.parse::<u32>().ok()?;
        let day = day_str.parse::<u32>().ok()?;
        Self::new(year, month, day)
    }

    /// 将公历日期转换为距 `1970-01-01` 的有符号天数（Howard Hinnant 算法）。
    const fn to_days_since_epoch(self) -> i64 {
        let y = self.year as i64 - if self.month <= 2 { 1 } else { 0 };
        let era = if y >= 0 { y } else { y - 399 } / 400;
        let yoe = y - era * 400;
        let m = self.month as i64;
        let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + self.day as i64 - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }

    /// 将距 `1970-01-01` 的有符号天数还原为公历日期（Howard Hinnant 算法）。
    const fn from_days_since_epoch(days: i64) -> Self {
        let z = days + 719_468;
        let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = (y + if m <= 2 { 1 } else { 0 }) as i32;
        Self {
            year,
            month: m as u32,
            day: d as u32,
        }
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

/// 月历网格中的单日单元格数据。
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct GridDay {
    /// 该单元格对应的公历日期。
    pub date: Date,
    /// 是否属于当前展示月份（非本月用于置灰展示）。
    pub in_current_month: bool,
}

/// 月历网格中的单行（1 个 ISO 周数 + 7 天）。
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct MonthWeek {
    /// 该行对应的 ISO-8601 周数（`1..=53`）。
    pub iso_week: u32,
    /// 该行的 7 个日期单元格。
    pub days: [GridDay; 7],
}

/// 生成固定 6 行 × 7 列的月历网格数据。
///
/// - 当 `week_start_sunday` 为 `false` 时，每行从周一开始（周一..周日）；
/// - 当 `week_start_sunday` 为 `true` 时，每行从周日开始（周日..周六）。
#[must_use]
pub fn month_grid(year: i32, month: u32, week_start_sunday: bool) -> [MonthWeek; 6] {
    let first = Date::new(year, month, 1).unwrap_or(Date {
        year,
        month: 1,
        day: 1,
    });
    let mon0 = first.weekday_mon0();
    let leading_days = if week_start_sunday {
        (mon0 + 1) % 7
    } else {
        mon0
    };

    let mut cursor = Date::from_days_since_epoch(first.to_days_since_epoch() - i64::from(leading_days));
    let placeholder_day = GridDay {
        date: cursor,
        in_current_month: false,
    };
    let mut weeks = [MonthWeek {
        iso_week: 1,
        days: [placeholder_day; 7],
    }; 6];

    for week in &mut weeks {
        for slot in &mut week.days {
            *slot = GridDay {
                date: cursor,
                in_current_month: cursor.year == year && cursor.month == month,
            };
            cursor = cursor.next_day();
        }
        // 取该行中周四所在日期计算 ISO 周数，保证无论周一或周日起始都准确对应主体周
        let thursday_idx = if week_start_sunday { 4 } else { 3 };
        let iso_week = week
            .days
            .get(thursday_idx)
            .map_or(1, |cell| cell.date.iso_week_number());
        week.iso_week = iso_week;
    }

    weeks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leap_year_and_month_days() {
        assert!(Date::is_leap_year(2024));
        assert!(Date::is_leap_year(2000));
        assert!(!Date::is_leap_year(1900));
        assert!(!Date::is_leap_year(2026));

        assert_eq!(Date::days_in_month(2024, 2), 29);
        assert_eq!(Date::days_in_month(2026, 2), 28);
        assert_eq!(Date::days_in_month(2026, 11), 30);
        assert_eq!(Date::days_in_month(2026, 12), 31);
        assert_eq!(Date::days_in_month(2026, 13), 0);
    }

    #[test]
    fn iso_week_numbers_and_year_boundaries() {
        // 2026-11-25 为周三，属于 2026 年 W48
        let d = Date::new(2026, 11, 25);
        assert!(d.is_some());
        if let Some(date) = d {
            assert_eq!(date.weekday_mon0(), 2);
            assert_eq!(date.iso_week_number(), 48);
        }

        // 2020-12-31 为周四，属于 2020 年 W53
        if let Some(d2020) = Date::new(2020, 12, 31) {
            assert_eq!(d2020.iso_week_number(), 53);
        }
        // 2021-01-01 为周五，仍属于 2020 年 W53
        if let Some(d2021_01_01) = Date::new(2021, 1, 1) {
            assert_eq!(d2021_01_01.iso_week_number(), 53);
        }
        // 2021-01-04 为周一，进入 2021 年 W01
        if let Some(d2021_01_04) = Date::new(2021, 1, 4) {
            assert_eq!(d2021_01_04.iso_week_number(), 1);
        }
        // 2024-12-30 为周一，已进入 2025 年 W01
        if let Some(d2024_12_30) = Date::new(2024, 12, 30) {
            assert_eq!(d2024_12_30.iso_week_number(), 1);
        }
    }

    #[test]
    fn date_navigation_and_parsing() {
        let Some(d) = Date::new(2024, 3, 1) else {
            return;
        };
        assert_eq!(d.prev_day(), Date { year: 2024, month: 2, day: 29 });
        assert_eq!(d.prev_day().next_day(), d);

        let Some(jan31) = Date::new(2026, 1, 31) else {
            return;
        };
        assert_eq!(jan31.next_month(), Date { year: 2026, month: 2, day: 28 });
        assert_eq!(jan31.prev_month(), Date { year: 2025, month: 12, day: 31 });

        assert_eq!(jan31.format_ymd(), "2026-01-31");
        assert_eq!(Date::parse_ymd("2026-01-31"), Some(jan31));
        assert_eq!(Date::parse_ymd("2026-02-29"), None);
        assert_eq!(Date::parse_ymd("2026/01/31"), None);
        assert_eq!(Date::parse_ymd("2026-1-31"), None);
    }

    #[test]
    fn month_grid_monday_and_sunday_start() {
        // 2026-11-01 为周日
        let mon_grid = month_grid(2026, 11, false);
        assert_eq!(mon_grid.len(), 6);
        let first_mon_row = mon_grid.first();
        assert!(first_mon_row.is_some());
        if let Some(row) = first_mon_row {
            // 周一起始：2026-10-26 (Mon) .. 2026-11-01 (Sun)，W44
            assert_eq!(row.iso_week, 44);
            assert_eq!(row.days.first().map(|c| c.date), Date::new(2026, 10, 26));
            assert_eq!(row.days.first().map(|c| c.in_current_month), Some(false));
            assert_eq!(row.days.get(6).map(|c| c.date), Date::new(2026, 11, 1));
            assert_eq!(row.days.get(6).map(|c| c.in_current_month), Some(true));
        }

        let sun_grid = month_grid(2026, 11, true);
        if let Some(row) = sun_grid.first() {
            // 周日起始：第一格直接是 2026-11-01 (Sun)
            assert_eq!(row.days.first().map(|c| c.date), Date::new(2026, 11, 1));
            assert_eq!(row.days.first().map(|c| c.in_current_month), Some(true));
        }
    }
}
