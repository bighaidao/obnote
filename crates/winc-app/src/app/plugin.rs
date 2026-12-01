//! 插件宿主适配层：桥接 [`PluginHost`]、沙箱文件系统、命令执行与右侧边栏状态。

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use winc_config::Json;
use winc_core::{Change, EditKind, Transaction};
use winc_plugin::{
    EventMask, HostBridge, HostCommand, NotifyLevel, PluginCommandId, PluginError, PluginValue,
    PluginViewId, UiAction, UiNodeId, VaultEvent, ViewSlot,
};

use super::*;
use crate::app::lifecycle::notice::NoticeKind;
use crate::theme::{DEFAULT_PANEL_WIDTH, MIN_PANEL_WIDTH};

/// 右侧边栏的界面状态：宽度、是否展开、当前显示的插件视图与滚动偏移。
pub(crate) struct RightSidebar {
    /// 右侧边栏宽度（逻辑像素）。
    pub(in crate::app) width: f32,
    /// 右侧边栏是否展开。
    pub(in crate::app) visible: bool,
    /// 当前显示的插件视图 ID（局部或全局 ID）。
    pub(in crate::app) view: Option<String>,
    /// 当前插件视图的滚动偏移（逻辑像素）。
    pub(crate) scroll: f32,
}

impl Default for RightSidebar {
    fn default() -> Self {
        Self {
            width: DEFAULT_PANEL_WIDTH,
            visible: false,
            view: None,
            scroll: 0.0,
        }
    }
}

/// 将 [`PluginValue`] 转换为 [`winc_config::Json`]。
#[must_use]
#[allow(dead_code)]
pub(crate) fn plugin_value_to_json(value: &PluginValue) -> Json {
    match value {
        PluginValue::Null => Json::Null,
        PluginValue::Bool(b) => Json::Bool(*b),
        #[allow(clippy::cast_precision_loss)]
        PluginValue::Int(i) => Json::Number(*i as f64),
        PluginValue::Float(f) => Json::Number(*f),
        PluginValue::String(s) => Json::String(s.clone()),
        PluginValue::Array(items) => Json::Array(items.iter().map(plugin_value_to_json).collect()),
        PluginValue::Object(map) => {
            let obj = map
                .iter()
                .map(|(k, v)| (k.clone(), plugin_value_to_json(v)))
                .collect();
            Json::Object(obj)
        }
    }
}

/// 将 [`winc_config::Json`] 转换为 [`PluginValue`]。
#[must_use]
pub(crate) fn json_to_plugin_value(json: &Json) -> PluginValue {
    match json {
        Json::Null => PluginValue::Null,
        Json::Bool(b) => PluginValue::Bool(*b),
        #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
        Json::Number(n) => {
            if n.is_finite()
                && n.fract() == 0.0
                && *n >= i64::MIN as f64
                && *n <= i64::MAX as f64
            {
                PluginValue::Int(*n as i64)
            } else {
                PluginValue::Float(*n)
            }
        }
        Json::String(s) => PluginValue::String(s.clone()),
        Json::Array(items) => {
            PluginValue::Array(items.iter().map(json_to_plugin_value).collect())
        }
        Json::Object(map) => {
            let obj: BTreeMap<String, PluginValue> = map
                .iter()
                .map(|(k, v)| (k.clone(), json_to_plugin_value(v)))
                .collect();
            PluginValue::Object(obj)
        }
    }
}

/// 面向插件的沙箱宿主桥接器：所有文件访问严格限制在当前工作区根目录之内。
pub(crate) struct AppHostBridge {
    root: Option<PathBuf>,
    active_rel: Option<String>,
}

impl AppHostBridge {
    /// 构造桥接器，捕获当前工作区根目录与活动文件相对路径。
    #[must_use]
    pub(crate) fn new(root: Option<PathBuf>, active_rel: Option<String>) -> Self {
        Self { root, active_rel }
    }

    /// 将工作区相对路径解析为沙箱内的规范物理路径，拒绝绝对路径、`..` 与符号链接逃逸。
    #[allow(
        clippy::disallowed_methods,
        reason = "沙箱校验需要规范化本机路径并拦截符号链接逃逸"
    )]
    fn resolve_sandboxed(&self, rel_path: &str, allow_missing: bool) -> Result<PathBuf, PluginError> {
        let root = self
            .root
            .as_deref()
            .ok_or_else(|| PluginError::Io("当前未打开工作区目录".to_owned()))?;

        if rel_path.starts_with('/') || rel_path.starts_with('\\') {
            return Err(PluginError::Io(format!("禁止访问绝对路径: {rel_path}")));
        }

        let rel = Path::new(rel_path);
        if rel.is_absolute() {
            return Err(PluginError::Io(format!("禁止访问绝对路径: {rel_path}")));
        }

        let mut clean = PathBuf::new();
        for comp in rel.components() {
            match comp {
                Component::Normal(part) => clean.push(part),
                Component::CurDir => {}
                Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                    return Err(PluginError::Io(format!("禁止越界路径组件: {rel_path}")));
                }
            }
        }

        let joined = if clean.as_os_str().is_empty() {
            root.to_path_buf()
        } else {
            root.join(&clean)
        };

        if winc_backend::is_remote(root) {
            return Ok(joined);
        }

        let canon_root = std::fs::canonicalize(root)
            .map_err(|e| PluginError::Io(format!("无法解析工作区根目录: {e}")))?;

        if joined.exists() || std::fs::symlink_metadata(&joined).is_ok() {
            let canon_target = std::fs::canonicalize(&joined)
                .map_err(|e| PluginError::Io(format!("无法解析目标路径: {e}")))?;
            if !canon_target.starts_with(&canon_root) {
                return Err(PluginError::Io(format!(
                    "拒绝访问工作区外的符号链接: {rel_path}"
                )));
            }
            return Ok(canon_target);
        }

        if !allow_missing {
            return Err(PluginError::Io(format!("路径不存在: {rel_path}")));
        }

        // 目标尚不存在时，向上找到最近已存在的祖先目录校验其未逃逸出工作区。
        let mut ancestor = joined.as_path();
        while !ancestor.exists() {
            ancestor = ancestor
                .parent()
                .ok_or_else(|| PluginError::Io(format!("无效父目录: {rel_path}")))?;
        }
        let canon_ancestor = std::fs::canonicalize(ancestor)
            .map_err(|e| PluginError::Io(format!("无法解析祖先目录: {e}")))?;
        if !canon_ancestor.starts_with(&canon_root) {
            return Err(PluginError::Io(format!(
                "拒绝在工作区外创建路径: {rel_path}"
            )));
        }

        Ok(joined)
    }
}

impl HostBridge for AppHostBridge {
    fn local_date(&self) -> (i32, u32, u32) {
        let (y, m, d, _, _, _) = crate::system::local_time();
        let month = u32::try_from(m.clamp(1, 12)).unwrap_or(1);
        let day = u32::try_from(d.clamp(1, 31)).unwrap_or(1);
        (y, month, day)
    }

    fn list_dir(&self, rel_path: &str) -> Result<Vec<String>, PluginError> {
        let dir = self.resolve_sandboxed(rel_path, false)?;
        let entries = winc_backend::fs::read_dir(&dir)
            .map_err(|e| PluginError::Io(format!("读取目录失败 ({rel_path}): {e}")))?;
        let mut names = Vec::new();
        for entry in entries {
            let entry =
                entry.map_err(|e| PluginError::Io(format!("读取目录项失败 ({rel_path}): {e}")))?;
            if let Some(name) = entry.name.to_str() {
                names.push(name.to_owned());
            }
        }
        names.sort();
        Ok(names)
    }

    fn read_file(&self, rel_path: &str) -> Result<String, PluginError> {
        let path = self.resolve_sandboxed(rel_path, false)?;
        winc_backend::fs::read_to_string(&path)
            .map_err(|e| PluginError::Io(format!("读取文件失败 ({rel_path}): {e}")))
    }

    fn file_exists(&self, rel_path: &str) -> bool {
        self.resolve_sandboxed(rel_path, false)
            .is_ok_and(|path| winc_backend::fs::exists(&path))
    }

    fn active_file(&self) -> Option<String> {
        self.active_rel.clone()
    }
}

impl App {
    /// 构造面向插件的只读宿主桥接器。
    pub(crate) fn host_bridge(&self) -> AppHostBridge {
        let root = self.editor.root().map(Path::to_path_buf);
        let active_rel = root.as_deref().and_then(|root_path| {
            let active = self.editor.active()?.path.as_deref()?;
            let rel = active.strip_prefix(root_path).ok()?;
            Some(rel.to_string_lossy().replace('\\', "/"))
        });
        AppHostBridge::new(root, active_rel)
    }

    /// 注册内置插件（如 `winc_kb::DailyNotesPlugin`）。
    pub(crate) fn register_builtin_plugins(&mut self) {
        let plugin = winc_kb::DailyNotesPlugin::new();
        let manifest_id = winc_plugin::Plugin::manifest(&plugin).id;
        let config = self
            .config
            .plugin_config(&manifest_id)
            .map(json_to_plugin_value)
            .unwrap_or_default();
        let bridge = self.host_bridge();
        let _ = self.plugins.register(
            Box::new(winc_plugin::InProcessBackend::new(plugin)),
            config,
            &bridge,
        );
        self.drain_plugin_commands();
    }

    /// 返回当前右侧边栏应展示的插件视图 ID（若无可用视图则返回 `None`）。
    pub(crate) fn active_plugin_view_id(&self) -> Option<PluginViewId> {
        if let Some(target) = self.right_sidebar.view.as_deref() {
            if let Some(id) = self.plugins.find_view(target) {
                return Some(id);
            }
            if let Some(view) = self
                .plugins
                .views()
                .iter()
                .find(|v| v.local_id == target || v.full_id == target)
            {
                return Some(view.id);
            }
        }
        self.plugins
            .views()
            .iter()
            .find(|v| v.slot == ViewSlot::RightSidebar)
            .map(|v| v.id)
    }

    /// 向插件系统派发工作区事件，并立即执行插件产生的宿主命令。
    pub(crate) fn dispatch_plugin_event(&mut self, event: &VaultEvent) {
        if !self.plugins.interested(event.event_mask()) {
            return;
        }
        let bridge = self.host_bridge();
        self.plugins.dispatch_event(event, &bridge);
        self.drain_plugin_commands();
    }

    /// 触发指定已注册的插件命令，并执行产生的宿主命令。
    pub(crate) fn run_plugin_command(&mut self, cmd_id: PluginCommandId) {
        let bridge = self.host_bridge();
        if let Err(err) = self.plugins.dispatch_command(cmd_id, &bridge) {
            self.notify(NoticeKind::Error, err.to_string());
        }
        self.drain_plugin_commands();
        self.request_redraw();
    }

    /// 派发插件视图上的 UI 点击交互，并执行产生的宿主命令。
    pub(crate) fn dispatch_plugin_ui_action(
        &mut self,
        view_id: PluginViewId,
        node_id: UiNodeId,
        payload: String,
    ) {
        let bridge = self.host_bridge();
        let action = UiAction::Click { node_id, payload };
        match self.plugins.dispatch_ui_action(view_id, &action, &bridge) {
            Ok(winc_plugin::UiEffect::Changed) => {
                if let Some(cache) = self.plugin_view_caches.get_mut(&view_id) {
                    cache.dirty = true;
                }
            }
            Ok(winc_plugin::UiEffect::Unchanged) => {}
            Err(err) => {
                self.notify(NoticeKind::Error, err.to_string());
            }
        }
        self.drain_plugin_commands();
        self.request_redraw();
    }

    /// 取出并执行 [`PluginHost`] 队列中的所有待处理 [`HostCommand`]。
    #[allow(
        clippy::disallowed_methods,
        reason = "CreateFileIfAbsent 需要原子 create_new 避免并发覆盖"
    )]
    pub(crate) fn drain_plugin_commands(&mut self) {
        let commands = self.plugins.drain_commands();
        if commands.is_empty() {
            return;
        }
        let bridge = self.host_bridge();
        for cmd in commands {
            match cmd {
                HostCommand::OpenFile { rel_path, preview } => {
                    match bridge.resolve_sandboxed(&rel_path, true) {
                        Ok(path) => {
                            if preview {
                                self.preview_path(&path);
                            } else {
                                self.open_path(&path);
                            }
                        }
                        Err(err) => self.notify(NoticeKind::Error, err.to_string()),
                    }
                }
                HostCommand::CreateFileIfAbsent { rel_path, content } => {
                    match bridge.resolve_sandboxed(&rel_path, true) {
                        Ok(path) => {
                            if !winc_backend::fs::exists(&path) {
                                if let Some(parent) = path.parent()
                                    && let Err(err) = winc_backend::fs::create_dir_all(parent)
                                {
                                    self.notify(NoticeKind::Error, err.to_string());
                                    continue;
                                }
                                let created = if winc_backend::is_remote(&path) {
                                    winc_backend::fs::write(&path, content.as_bytes())
                                } else {
                                    use std::io::Write as _;
                                    std::fs::OpenOptions::new()
                                        .write(true)
                                        .create_new(true)
                                        .open(&path)
                                        .and_then(|mut f| f.write_all(content.as_bytes()))
                                };
                                match created {
                                    Ok(()) => {
                                        if self.plugins.interested(EventMask::FILE_CREATE) {
                                            let ev = VaultEvent::FileCreate { rel_path };
                                            self.plugins.dispatch_event(&ev, &bridge);
                                        }
                                    }
                                    Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                                    }
                                    Err(err) => self.notify(NoticeKind::Error, err.to_string()),
                                }
                            }
                        }
                        Err(err) => self.notify(NoticeKind::Error, err.to_string()),
                    }
                }
                HostCommand::Notify { level, message } => {
                    let kind = match level {
                        NotifyLevel::Info => NoticeKind::Info,
                        NotifyLevel::Warning => NoticeKind::Warning,
                        NotifyLevel::Error => NoticeKind::Error,
                    };
                    self.notify(kind, message);
                }
                HostCommand::InvalidateView(view_id) => {
                    self.plugins.invalidate_view(view_id);
                    if let Some(cache) = self.plugin_view_caches.get_mut(&view_id) {
                        cache.dirty = true;
                    }
                    self.request_redraw();
                }
                HostCommand::SpawnJob { .. } => {}
                HostCommand::ApplyTextEdits { edits } => {
                    self.apply_plugin_text_edits(edits);
                }
            }
        }
    }

    fn apply_plugin_text_edits(&mut self, mut edits: Vec<winc_plugin::TextEdit>) {
        let Some(doc) = self.editor.active_mut() else {
            return;
        };
        if doc.readonly_reason().is_some() {
            return;
        }
        let Some(rope) = doc.text().rope() else {
            return;
        };
        edits.sort_by_key(|a| std::cmp::Reverse(a.start_byte));
        let len_bytes = rope.len_bytes();
        let mut changes = Vec::with_capacity(edits.len());
        for edit in edits {
            let start_b = edit.start_byte.min(len_bytes);
            let end_b = edit.end_byte.clamp(start_b, len_bytes);
            let start_c = rope.byte_to_char(start_b);
            let end_c = rope.byte_to_char(end_b);
            let removed = rope.slice(start_c..end_c).to_string();
            changes.push(Change {
                start: start_c,
                removed,
                inserted: edit.new_text,
            });
        }
        if !changes.is_empty() {
            let sel = doc.selection;
            doc.apply(Transaction::new(changes, sel, sel, EditKind::Other));
            self.request_redraw();
        }
    }

    /// 切换右侧边栏的显示与隐藏。
    pub(in crate::app) fn toggle_right_sidebar(&mut self) {
        let next = !self.right_sidebar.visible;
        self.set_right_sidebar(next);
    }

    /// 设置右侧边栏的显示状态，并持久化到 [`State`]。
    pub(in crate::app) fn set_right_sidebar(&mut self, visible: bool) {
        if visible && self.right_sidebar.view.is_none() {
            let default_view = self
                .plugins
                .find_view("plugin:daily:daily:calendar")
                .or_else(|| self.active_plugin_view_id())
                .and_then(|id| {
                    self.plugins
                        .views()
                        .iter()
                        .find(|v| v.id == id)
                        .map(|v| v.local_id.clone())
                })
                .or_else(|| Some("daily:calendar".to_owned()));
            self.right_sidebar.view = default_view;
        }
        self.right_sidebar.visible = visible;
        let view = self.right_sidebar.view.clone();
        self.update_state(move |state| {
            state.right_sidebar_open = visible;
            state.right_sidebar_view = view;
        });
        self.relayout();
        self.request_redraw();
    }

    /// 将当前右侧边栏宽度记入 [`State`]。
    pub(in crate::app) fn remember_right_sidebar_width(&mut self) {
        let width = self.right_sidebar.width.round();
        self.update_state(move |state| state.right_sidebar_width = Some(width));
    }

    /// 从 [`State`] 恢复右侧边栏的开关、宽度与当前视图。
    pub(crate) fn restore_right_sidebar(&mut self) {
        self.right_sidebar.visible = self.state.right_sidebar_open;
        if let Some(width) = self.state.right_sidebar_width {
            self.right_sidebar.width = width.max(MIN_PANEL_WIDTH);
        }
        if let Some(view) = &self.state.right_sidebar_view {
            self.right_sidebar.view = Some(view.clone());
        } else if self.right_sidebar.visible {
            self.right_sidebar.view = Some("daily:calendar".to_owned());
        }
    }

    /// 右侧边栏是否处于打开状态。
    pub(crate) fn right_sidebar_open(&self) -> bool {
        self.right_sidebar.visible
    }
}
