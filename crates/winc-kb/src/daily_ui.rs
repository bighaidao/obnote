//! `DailyNotesPlugin` 侧边栏日历视图声明式 UI 构建器。

use std::collections::HashSet;

use winc_plugin::{Align, GridCell, Tone, UiNode, UiNodeId, UiTree};

use crate::calendar::{Date, month_grid};

/// 构建每日日记插件的右侧边栏日历 [`UiTree`]。
pub(crate) fn build_calendar_tree(
    view_year: i32,
    view_month: u32,
    today: Date,
    active_date: Option<Date>,
    existing_days: &HashSet<Date>,
    week_start_sunday: bool,
) -> UiTree {
    let header = UiNode::HStack {
        id: UiNodeId::from_key("daily:header"),
        gap: 4.0,
        align: Align::Center,
        children: vec![
            UiNode::Label {
                id: UiNodeId::from_key("daily:month_label"),
                text: format!("{view_year:04}年 {view_month:02}月"),
                tone: Tone::Default,
                bold: true,
                small: false,
            },
            UiNode::Spacer,
            UiNode::Button {
                id: UiNodeId::from_key("daily:nav_prev"),
                label: "<".to_owned(),
                tone: Tone::Default,
                active: false,
                action_payload: "nav:prev_month".to_owned(),
            },
            UiNode::Button {
                id: UiNodeId::from_key("daily:nav_today"),
                label: "今天".to_owned(),
                tone: Tone::Accent,
                active: false,
                action_payload: "nav:today".to_owned(),
            },
            UiNode::Button {
                id: UiNodeId::from_key("daily:nav_next"),
                label: ">".to_owned(),
                tone: Tone::Default,
                active: false,
                action_payload: "nav:next_month".to_owned(),
            },
        ],
    };

    let weekday_labels: [&str; 7] = if week_start_sunday {
        ["日", "一", "二", "三", "四", "五", "六"]
    } else {
        ["一", "二", "三", "四", "五", "六", "日"]
    };

    let mut weekday_cells = Vec::with_capacity(8);
    weekday_cells.push(GridCell {
        id: UiNodeId::from_key("daily:wh:W"),
        label: "W".to_owned(),
        sub_label: None,
        tone: Tone::Success,
        highlight: false,
        dot_count: 0,
        muted: false,
        action_payload: None,
    });
    for (idx, &label) in weekday_labels.iter().enumerate() {
        weekday_cells.push(GridCell {
            id: UiNodeId::from_key(&format!("daily:wh:{idx}")),
            label: label.to_owned(),
            sub_label: None,
            tone: Tone::Muted,
            highlight: false,
            dot_count: 0,
            muted: true,
            action_payload: None,
        });
    }
    let weekday_grid = UiNode::Grid {
        id: UiNodeId::from_key("daily:weekdays"),
        columns: 8,
        gap: 2.0,
        cells: weekday_cells,
    };

    let weeks = month_grid(view_year, view_month, week_start_sunday);
    let mut day_cells = Vec::with_capacity(48);
    for (row_idx, week) in weeks.iter().enumerate() {
        day_cells.push(GridCell {
            id: UiNodeId::from_key(&format!("daily:week:{row_idx}")),
            label: week.iso_week.to_string(),
            sub_label: None,
            tone: Tone::Success,
            highlight: false,
            dot_count: 0,
            muted: false,
            action_payload: None,
        });
        for cell in &week.days {
            let ymd = cell.date.format_ymd();
            let is_today = cell.date == today;
            let is_active = active_date == Some(cell.date);
            let tone = if is_today {
                Tone::AccentFill
            } else if is_active {
                Tone::Accent
            } else if cell.in_current_month {
                Tone::Default
            } else {
                Tone::Muted
            };
            day_cells.push(GridCell {
                id: UiNodeId::from_key(&format!("daily:day:{ymd}")),
                label: cell.date.day.to_string(),
                sub_label: None,
                tone,
                highlight: is_today,
                dot_count: u8::from(existing_days.contains(&cell.date)),
                muted: !cell.in_current_month,
                action_payload: Some(format!("open:{ymd}")),
            });
        }
    }
    let days_grid = UiNode::Grid {
        id: UiNodeId::from_key("daily:days"),
        columns: 8,
        gap: 2.0,
        cells: day_cells,
    };

    UiTree::new(UiNode::VStack {
        id: UiNodeId::from_key("daily:root"),
        gap: 8.0,
        padding: 8.0,
        children: vec![header, UiNode::Divider, weekday_grid, days_grid],
    })
}
