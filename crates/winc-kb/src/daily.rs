//! 每日日记与侧边栏日历插件（[`DailyNotesPlugin`]）。
//!
//! 复刻 Obsidian Calendar + Daily Notes 核心工作流：
//! - 右侧边栏月历视图，含 ISO 周数、今日高亮、已有日记圆点标记与前后月导航；
//! - 支持模板变量替换（`{{date}}`、`{{title}}`）与命令面板快捷打开今日/前日/后日日记。

use std::collections::HashSet;

use winc_plugin::{
    ActivationTrigger, CommandSpec, EventMask, Plugin, PluginContext, PluginError, PluginManifest,
    PluginValue, SettingField, SettingKind, SettingSchema, UiAction, UiEffect, UiTree, VaultEvent,
    ViewSlot, ViewSpec,
};

use crate::calendar::Date;
use crate::daily_ui::build_calendar_tree;

const DEFAULT_FOLDER: &str = "20-Diary";
const DEFAULT_WEEK_START: &str = "monday";

/// 每日日记与侧边栏日历插件。
#[derive(Debug)]
pub struct DailyNotesPlugin {
    view_year: i32,
    view_month: u32,
    today: Date,
    active_date: Option<Date>,
    existing_days: HashSet<Date>,
    folder: String,
    template: String,
    week_start_sunday: bool,
}

impl Default for DailyNotesPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl DailyNotesPlugin {
    /// 创建 [`DailyNotesPlugin`] 实例。
    #[must_use]
    pub fn new() -> Self {
        let fallback = Date {
            year: 1970,
            month: 1,
            day: 1,
        };
        Self {
            view_year: fallback.year,
            view_month: fallback.month,
            today: fallback,
            active_date: None,
            existing_days: HashSet::new(),
            folder: DEFAULT_FOLDER.to_owned(),
            template: String::new(),
            week_start_sunday: false,
        }
    }

    fn sync_config(&mut self, ctx: &PluginContext<'_>) {
        let cfg = ctx.config();
        self.folder = cfg
            .get("folder")
            .and_then(PluginValue::as_str)
            .map_or_else(|| DEFAULT_FOLDER.to_owned(), str::to_owned);
        self.template = cfg
            .get("template")
            .and_then(PluginValue::as_str)
            .map_or_else(String::new, str::to_owned);
        let week_start = cfg
            .get("week_start")
            .and_then(PluginValue::as_str)
            .unwrap_or(DEFAULT_WEEK_START);
        self.week_start_sunday = week_start == "sunday";
    }

    fn refresh_today(&mut self, ctx: &PluginContext<'_>) {
        let (y, m, d) = ctx.local_date();
        if let Some(date) = Date::new(y, m, d) {
            self.today = date;
        }
    }

    fn scan_existing_days(&mut self, ctx: &PluginContext<'_>) {
        self.existing_days.clear();
        let dir = self.normalized_folder();
        let Ok(entries) = ctx.list_dir(dir) else {
            return;
        };
        for entry in entries {
            if let Some(stem) = entry.strip_suffix(".md")
                && let Some(date) = Date::parse_ymd(stem)
            {
                self.existing_days.insert(date);
            }
        }
    }

    fn normalized_folder(&self) -> &str {
        self.folder.trim().trim_matches('/')
    }

    fn diary_rel_path(&self, date: Date) -> String {
        let ymd = date.format_ymd();
        let folder = self.normalized_folder();
        if folder.is_empty() {
            format!("{ymd}.md")
        } else {
            format!("{folder}/{ymd}.md")
        }
    }

    fn parse_diary_path(&self, rel_path: &str) -> Option<Date> {
        let normalized = rel_path.trim_matches('/');
        let folder = self.normalized_folder();
        let file_name = if folder.is_empty() {
            if normalized.contains('/') {
                return None;
            }
            normalized
        } else {
            let prefix = format!("{folder}/");
            let rest = normalized.strip_prefix(&prefix)?;
            if rest.contains('/') {
                return None;
            }
            rest
        };
        let stem = file_name.strip_suffix(".md")?;
        Date::parse_ymd(stem)
    }

    fn is_path_in_diary_folder(&self, rel_path: &str) -> bool {
        let normalized = rel_path.trim_matches('/');
        let folder = self.normalized_folder();
        if folder.is_empty() {
            !normalized.contains('/') && normalized.ends_with(".md")
        } else {
            normalized == folder || normalized.starts_with(&format!("{folder}/"))
        }
    }

    fn build_initial_content(&self, ctx: &PluginContext<'_>, date: Date) -> String {
        let ymd = date.format_ymd();
        let tpl_path = self.template.trim();
        if !tpl_path.is_empty()
            && let Ok(tpl) = ctx.read_file(tpl_path)
        {
            return tpl.replace("{{date}}", &ymd).replace("{{title}}", &ymd);
        }
        format!("# {ymd}\n\n")
    }

    fn open_date(&mut self, ctx: &mut PluginContext<'_>, date: Date) {
        let rel_path = self.diary_rel_path(date);
        if !ctx.file_exists(&rel_path) {
            let content = self.build_initial_content(ctx, date);
            ctx.create_file_if_absent(&rel_path, content);
            self.existing_days.insert(date);
        }
        self.active_date = Some(date);
        ctx.open_file(rel_path, false);
    }
}

impl Plugin for DailyNotesPlugin {
    fn manifest(&self) -> PluginManifest {
        PluginManifest {
            id: "daily".to_owned(),
            name: "每日日记与日历".to_owned(),
            version: "0.1.0".to_owned(),
            description: "提供右侧边栏月历视图与每日日记快捷创建、导航能力。".to_owned(),
            commands: vec![
                CommandSpec {
                    id: "open_today".to_owned(),
                    title: "打开今日日记".to_owned(),
                    default_shortcut: None,
                },
                CommandSpec {
                    id: "prev_day".to_owned(),
                    title: "打开前一天日记".to_owned(),
                    default_shortcut: None,
                },
                CommandSpec {
                    id: "next_day".to_owned(),
                    title: "打开后一天日记".to_owned(),
                    default_shortcut: None,
                },
                CommandSpec {
                    id: "toggle_calendar".to_owned(),
                    title: "切换日历视图".to_owned(),
                    default_shortcut: None,
                },
            ],
            views: vec![ViewSpec {
                id: "calendar".to_owned(),
                title: "日历".to_owned(),
                slot: ViewSlot::RightSidebar,
            }],
            activation: vec![
                ActivationTrigger::OnViewOpen("calendar".to_owned()),
                ActivationTrigger::OnCommand("open_today".to_owned()),
                ActivationTrigger::OnCommand("prev_day".to_owned()),
                ActivationTrigger::OnCommand("next_day".to_owned()),
            ],
            settings: SettingSchema::new(vec![
                SettingField {
                    key: "folder".to_owned(),
                    label: "日记目录".to_owned(),
                    description: Some("存放每日日记的相对目录路径".to_owned()),
                    kind: SettingKind::Text,
                    default: PluginValue::String(DEFAULT_FOLDER.to_owned()),
                },
                SettingField {
                    key: "template".to_owned(),
                    label: "日记模板路径".to_owned(),
                    description: Some("新建日记时使用的模板文件相对路径（支持 {{date}} 与 {{title}}）".to_owned()),
                    kind: SettingKind::Text,
                    default: PluginValue::String(String::new()),
                },
                SettingField {
                    key: "week_start".to_owned(),
                    label: "每周起始日".to_owned(),
                    description: Some("日历每周第一列显示的星期".to_owned()),
                    kind: SettingKind::Select(vec!["monday".to_owned(), "sunday".to_owned()]),
                    default: PluginValue::String(DEFAULT_WEEK_START.to_owned()),
                },
            ]),
        }
    }

    fn on_load(&mut self, ctx: &mut PluginContext<'_>) -> Result<(), PluginError> {
        self.sync_config(ctx);
        self.refresh_today(ctx);
        self.view_year = self.today.year;
        self.view_month = self.today.month;
        self.active_date = ctx
            .active_file()
            .as_deref()
            .and_then(|path| self.parse_diary_path(path));
        self.scan_existing_days(ctx);
        Ok(())
    }

    fn on_config_changed(&mut self, ctx: &mut PluginContext<'_>) -> Result<(), PluginError> {
        self.sync_config(ctx);
        self.scan_existing_days(ctx);
        Ok(())
    }

    fn event_mask(&self) -> EventMask {
        EventMask::VAULT_CHANGES | EventMask::WORKSPACE_SWITCH | EventMask::FILE_OPEN
    }

    fn on_event(
        &mut self,
        ctx: &mut PluginContext<'_>,
        event: &VaultEvent,
    ) -> Result<(), PluginError> {
        match event {
            VaultEvent::WorkspaceSwitch { .. } => {
                self.refresh_today(ctx);
                self.view_year = self.today.year;
                self.view_month = self.today.month;
                self.active_date = ctx
                    .active_file()
                    .as_deref()
                    .and_then(|path| self.parse_diary_path(path));
                self.scan_existing_days(ctx);
            }
            VaultEvent::VaultChanges { rel_paths } => {
                if rel_paths
                    .iter()
                    .any(|path| self.is_path_in_diary_folder(path))
                {
                    self.scan_existing_days(ctx);
                }
            }
            VaultEvent::FileOpen { rel_path } => {
                self.active_date = self.parse_diary_path(rel_path);
            }
            _ => {}
        }
        Ok(())
    }

    fn on_command(
        &mut self,
        ctx: &mut PluginContext<'_>,
        command_id: &str,
    ) -> Result<UiEffect, PluginError> {
        match command_id {
            "open_today" => {
                self.refresh_today(ctx);
                self.view_year = self.today.year;
                self.view_month = self.today.month;
                self.open_date(ctx, self.today);
                Ok(UiEffect::Changed)
            }
            "prev_day" => {
                self.refresh_today(ctx);
                let base = self.active_date.unwrap_or(self.today);
                let target = base.prev_day();
                self.view_year = target.year;
                self.view_month = target.month;
                self.open_date(ctx, target);
                Ok(UiEffect::Changed)
            }
            "next_day" => {
                self.refresh_today(ctx);
                let base = self.active_date.unwrap_or(self.today);
                let target = base.next_day();
                self.view_year = target.year;
                self.view_month = target.month;
                self.open_date(ctx, target);
                Ok(UiEffect::Changed)
            }
            "toggle_calendar" => Ok(UiEffect::Unchanged),
            _ => Err(PluginError::InvalidAction(format!("未知命令: {command_id}"))),
        }
    }

    fn render_view(
        &mut self,
        ctx: &mut PluginContext<'_>,
        view_id: &str,
    ) -> Result<UiTree, PluginError> {
        if view_id != "calendar" {
            return Err(PluginError::InvalidAction(format!("未知视图: {view_id}")));
        }
        self.refresh_today(ctx);
        Ok(build_calendar_tree(
            self.view_year,
            self.view_month,
            self.today,
            self.active_date,
            &self.existing_days,
            self.week_start_sunday,
        ))
    }

    fn on_ui_action(
        &mut self,
        ctx: &mut PluginContext<'_>,
        view_id: &str,
        action: &UiAction,
    ) -> Result<UiEffect, PluginError> {
        if view_id != "calendar" {
            return Err(PluginError::InvalidAction(format!("未知视图: {view_id}")));
        }
        let UiAction::Click { payload, .. } = action;
        match payload.as_str() {
            "nav:prev_month" => {
                let (y, m) = Date::prev_year_month(self.view_year, self.view_month);
                self.view_year = y;
                self.view_month = m;
                Ok(UiEffect::Changed)
            }
            "nav:next_month" => {
                let (y, m) = Date::next_year_month(self.view_year, self.view_month);
                self.view_year = y;
                self.view_month = m;
                Ok(UiEffect::Changed)
            }
            "nav:today" => {
                self.refresh_today(ctx);
                self.view_year = self.today.year;
                self.view_month = self.today.month;
                Ok(UiEffect::Changed)
            }
            _ => {
                let Some(ymd) = payload.strip_prefix("open:") else {
                    return Err(PluginError::InvalidAction(format!(
                        "未知日历交互载荷: {payload}"
                    )));
                };
                let Some(date) = Date::parse_ymd(ymd) else {
                    return Err(PluginError::InvalidAction(format!(
                        "非法日期格式: {ymd}"
                    )));
                };
                self.open_date(ctx, date);
                Ok(UiEffect::Changed)
            }
        }
    }
}
