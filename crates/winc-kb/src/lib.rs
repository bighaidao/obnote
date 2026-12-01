//! `winc-kb`：obnote 个人知识库一等插件集合。
//!
//! 本 crate 仅依赖 [`winc_plugin`] 与 Rust 标准库，无任何外部第三方依赖，当前提供：
//! - [`calendar`]：零依赖公历日期与 ISO-8601 周数计算；
//! - [`daily`]：[`DailyNotesPlugin`] 每日日记与侧边栏日历插件。

#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

pub mod calendar;
pub mod daily;
mod daily_ui;

pub use calendar::{Date, GridDay, MonthWeek, month_grid};
pub use daily::DailyNotesPlugin;
