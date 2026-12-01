//! 插件核心特征（Trait）、清单、类型化标识与宿主桥接上下文。
//!
//! 本模块定义了插件与宿主之间的传输无关边界：
//! - [`Plugin`]：供 Rust 进程内插件实现的业务接口；
//! - [`PluginBackend`]：供 [`crate::PluginHost`] 驱动的统一后端抽象；
//! - [`HostBridge`] 与 [`PluginContext`]：向插件提供只读查询与命令队列能力。

use std::fmt;

use crate::event::{EventMask, HostCommand, NotifyLevel, TextEdit, VaultEvent};
use crate::ui::{Tone, UiAction, UiEffect, UiNode, UiNodeId, UiTree};
use crate::value::{PluginValue, SettingSchema};

/// 已注册插件的唯一数字标识。
#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug, Ord, PartialOrd)]
pub struct PluginId(pub u32);

/// 宿主驻留后的插件命令唯一标识。
#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug, Ord, PartialOrd)]
pub struct PluginCommandId(pub u32);

/// 宿主驻留后的插件视图唯一标识。
#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug, Ord, PartialOrd)]
pub struct PluginViewId(pub u32);

/// 插件视图在宿主界面中的停靠槽位。
#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
pub enum ViewSlot {
    /// 左侧边栏。
    LeftSidebar,
    /// 右侧边栏。
    RightSidebar,
}

/// 插件声明的命令规格。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandSpec {
    /// 插件内局部命令 ID（宿主会驻留为 `plugin:<plugin_id>:<id>`）。
    pub id: String,
    /// 命令面板展示标题。
    pub title: String,
    /// 可选默认快捷键描述。
    pub default_shortcut: Option<String>,
}

/// 插件声明的侧边栏视图规格。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewSpec {
    /// 插件内局部视图 ID（宿主会驻留为 `plugin:<plugin_id>:<id>`）。
    pub id: String,
    /// 视图标题。
    pub title: String,
    /// 期望停靠的侧边栏槽位。
    pub slot: ViewSlot,
}

/// 插件懒加载激活触发条件。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActivationTrigger {
    /// 宿主启动并注册插件后立即激活。
    OnStartup,
    /// 当指定局部命令首次被触发时激活。
    OnCommand(String),
    /// 当指定局部视图首次被打开或渲染时激活。
    OnViewOpen(String),
    /// 当匹配指定 [`EventMask`] 的工作区事件首次到达时激活。
    OnEvent(EventMask),
}

/// 插件静态元数据清单，在冷启动阶段即可注册而无需激活插件实例。
#[derive(Clone, Debug, PartialEq)]
pub struct PluginManifest {
    /// 全局唯一插件 ID（例如 `"daily-notes"`）。
    pub id: String,
    /// 面向用户的插件名称。
    pub name: String,
    /// 语义化版本号。
    pub version: String,
    /// 简短功能描述。
    pub description: String,
    /// 提供的命令列表。
    pub commands: Vec<CommandSpec>,
    /// 提供的视图列表。
    pub views: Vec<ViewSpec>,
    /// 懒加载激活条件列表。
    pub activation: Vec<ActivationTrigger>,
    /// 设置表单定义。
    pub settings: SettingSchema,
}

/// 插件执行或宿主桥接过程中产生的错误类型。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PluginError {
    /// 配置缺失或格式不合法。
    Config(String),
    /// 文件读写或目录遍历等 I/O 失败。
    Io(String),
    /// 无效的命令、视图或 UI 交互载荷。
    InvalidAction(String),
    /// 插件内部逻辑错误或后端异常。
    Internal(String),
}

impl fmt::Display for PluginError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Config(msg) => write!(f, "插件配置错误: {msg}"),
            Self::Io(msg) => write!(f, "插件 I/O 错误: {msg}"),
            Self::InvalidAction(msg) => write!(f, "无效插件操作: {msg}"),
            Self::Internal(msg) => write!(f, "插件内部错误: {msg}"),
        }
    }
}

impl std::error::Error for PluginError {}

/// 宿主提供给插件的同步只读查询桥接接口（由 `winc-app` 实现）。
pub trait HostBridge {
    /// 获取本地当前日期 `(年, 月, 日)`，其中月为 `1..=12`，日为 `1..=31`。
    fn local_date(&self) -> (i32, u32, u32);

    /// 列出指定相对路径目录下的条目名称。
    ///
    /// # Errors
    ///
    /// 当路径不存在、无权访问或不是目录时返回 [`PluginError::Io`]。
    fn list_dir(&self, rel_path: &str) -> Result<Vec<String>, PluginError>;

    /// 读取指定相对路径文件的 UTF-8 文本内容。
    ///
    /// # Errors
    ///
    /// 当文件不存在、读取失败或非合法 UTF-8 时返回 [`PluginError::Io`]。
    fn read_file(&self, rel_path: &str) -> Result<String, PluginError>;

    /// 判断指定相对路径文件或目录是否存在。
    fn file_exists(&self, rel_path: &str) -> bool;

    /// 获取当前活动编辑器打开文件的相对路径（若无则返回 `None`）。
    fn active_file(&self) -> Option<String>;
}

/// 传递给插件回调的执行上下文，封装只读桥接、插件配置与出站命令队列。
pub struct PluginContext<'a> {
    bridge: &'a dyn HostBridge,
    config: &'a PluginValue,
    commands: Vec<HostCommand>,
}

impl<'a> PluginContext<'a> {
    /// 构造新的 [`PluginContext`]。
    #[must_use]
    pub const fn new(bridge: &'a dyn HostBridge, config: &'a PluginValue) -> Self {
        Self {
            bridge,
            config,
            commands: Vec::new(),
        }
    }

    /// 获取当前插件的配置值引用。
    #[must_use]
    pub const fn config(&self) -> &PluginValue {
        self.config
    }

    /// 获取本地当前日期 `(年, 月, 日)`。
    #[must_use]
    pub fn local_date(&self) -> (i32, u32, u32) {
        self.bridge.local_date()
    }

    /// 列出指定相对路径目录下的条目名称。
    ///
    /// # Errors
    ///
    /// 透传 [`HostBridge::list_dir`] 的错误。
    pub fn list_dir(&self, rel_path: &str) -> Result<Vec<String>, PluginError> {
        self.bridge.list_dir(rel_path)
    }

    /// 读取指定相对路径文件的 UTF-8 文本内容。
    ///
    /// # Errors
    ///
    /// 透传 [`HostBridge::read_file`] 的错误。
    pub fn read_file(&self, rel_path: &str) -> Result<String, PluginError> {
        self.bridge.read_file(rel_path)
    }

    /// 判断指定相对路径文件是否存在。
    #[must_use]
    pub fn file_exists(&self, rel_path: &str) -> bool {
        self.bridge.file_exists(rel_path)
    }

    /// 获取当前活动文件路径。
    #[must_use]
    pub fn active_file(&self) -> Option<String> {
        self.bridge.active_file()
    }

    /// 向出站队列追加一条原始 [`HostCommand`]。
    pub fn emit(&mut self, command: HostCommand) {
        self.commands.push(command);
    }

    /// 请求宿主打开指定相对路径文件。
    pub fn open_file(&mut self, rel_path: impl Into<String>, preview: bool) {
        self.emit(HostCommand::OpenFile {
            rel_path: rel_path.into(),
            preview,
        });
    }

    /// 请求宿主在目标文件不存在时创建并写入初始内容。
    pub fn create_file_if_absent(&mut self, rel_path: impl Into<String>, content: impl Into<String>) {
        self.emit(HostCommand::CreateFileIfAbsent {
            rel_path: rel_path.into(),
            content: content.into(),
        });
    }

    /// 请求宿主展示一条通知提示。
    pub fn notify(&mut self, level: NotifyLevel, message: impl Into<String>) {
        self.emit(HostCommand::Notify {
            level,
            message: message.into(),
        });
    }

    /// 请求宿主将指定插件视图标记为脏并触发重绘。
    pub fn invalidate_view(&mut self, view_id: PluginViewId) {
        self.emit(HostCommand::InvalidateView(view_id));
    }

    /// 请求宿主调度一个后台异步任务。
    pub fn spawn_job(&mut self, job_key: impl Into<String>, payload: impl Into<String>) {
        self.emit(HostCommand::SpawnJob {
            job_key: job_key.into(),
            payload: payload.into(),
        });
    }

    /// 请求宿主对当前活动文档应用文本编辑。
    pub fn apply_text_edits(&mut self, edits: Vec<TextEdit>) {
        self.emit(HostCommand::ApplyTextEdits { edits });
    }

    /// 取出并清空当前累积的所有出站 [`HostCommand`]。
    pub fn take_commands(&mut self) -> Vec<HostCommand> {
        std::mem::take(&mut self.commands)
    }
}

/// 进程内 Rust 插件必须实现的核心接口。
pub trait Plugin {
    /// 返回插件静态清单。
    fn manifest(&self) -> PluginManifest;

    /// 插件首次被激活加载时调用。
    ///
    /// # Errors
    ///
    /// 初始化失败时返回 [`PluginError`]。
    fn on_load(&mut self, _ctx: &mut PluginContext<'_>) -> Result<(), PluginError> {
        Ok(())
    }

    /// 插件被卸载前调用，用于清理状态。
    fn on_unload(&mut self, _ctx: &mut PluginContext<'_>) {}

    /// 当宿主更新了该插件配置时调用。
    ///
    /// # Errors
    ///
    /// 新配置校验失败时返回 [`PluginError`]。
    fn on_config_changed(&mut self, _ctx: &mut PluginContext<'_>) -> Result<(), PluginError> {
        Ok(())
    }

    /// 返回当前插件感兴趣的工作区事件掩码。
    fn event_mask(&self) -> EventMask {
        EventMask::NONE
    }

    /// 接收匹配 [`Self::event_mask`] 的工作区事件。
    ///
    /// # Errors
    ///
    /// 处理事件失败时返回 [`PluginError`]。
    fn on_event(
        &mut self,
        _ctx: &mut PluginContext<'_>,
        _event: &VaultEvent,
    ) -> Result<(), PluginError> {
        Ok(())
    }

    /// 执行已注册的局部命令。
    ///
    /// # Errors
    ///
    /// 命令未知或执行失败时返回 [`PluginError`]。
    fn on_command(
        &mut self,
        _ctx: &mut PluginContext<'_>,
        _command_id: &str,
    ) -> Result<UiEffect, PluginError> {
        Ok(UiEffect::Unchanged)
    }

    /// 接收后台任务完成结果。
    ///
    /// # Errors
    ///
    /// 处理任务结果失败时返回 [`PluginError`]。
    fn on_job_done(
        &mut self,
        _ctx: &mut PluginContext<'_>,
        _job_key: &str,
        _result: Result<&str, &str>,
    ) -> Result<UiEffect, PluginError> {
        Ok(UiEffect::Unchanged)
    }

    /// 渲染指定局部视图 ID 对应的声明式 [`UiTree`]。
    ///
    /// # Errors
    ///
    /// 视图 ID 未知或渲染失败时返回 [`PluginError`]。
    fn render_view(
        &mut self,
        _ctx: &mut PluginContext<'_>,
        view_id: &str,
    ) -> Result<UiTree, PluginError> {
        Ok(UiTree::new(UiNode::Label {
            id: UiNodeId::from_key(view_id),
            text: String::new(),
            tone: Tone::Muted,
            bold: false,
            small: true,
        }))
    }

    /// 处理指定视图上的用户 UI 交互动作。
    ///
    /// # Errors
    ///
    /// 交互载荷非法或处理失败时返回 [`PluginError`]。
    fn on_ui_action(
        &mut self,
        _ctx: &mut PluginContext<'_>,
        _view_id: &str,
        _action: &UiAction,
    ) -> Result<UiEffect, PluginError> {
        Ok(UiEffect::Unchanged)
    }
}

/// 传输无关的插件后端边界（供进程内、Stdio RPC、Wasm 后端统一实现）。
pub trait PluginBackend {
    /// 返回插件静态清单。
    fn manifest(&self) -> PluginManifest;

    /// 激活加载插件。
    ///
    /// # Errors
    ///
    /// 加载失败时返回 [`PluginError`]。
    fn on_load(&mut self, ctx: &mut PluginContext<'_>) -> Result<(), PluginError>;

    /// 卸载插件。
    fn on_unload(&mut self, ctx: &mut PluginContext<'_>);

    /// 通知插件配置已变更。
    ///
    /// # Errors
    ///
    /// 配置无效时返回 [`PluginError`]。
    fn on_config_changed(&mut self, ctx: &mut PluginContext<'_>) -> Result<(), PluginError>;

    /// 返回当前后端订阅的事件掩码。
    fn event_mask(&self) -> EventMask;

    /// 派发工作区事件。
    ///
    /// # Errors
    ///
    /// 处理失败时返回 [`PluginError`]。
    fn on_event(
        &mut self,
        ctx: &mut PluginContext<'_>,
        event: &VaultEvent,
    ) -> Result<(), PluginError>;

    /// 派发命令调用。
    ///
    /// # Errors
    ///
    /// 执行失败时返回 [`PluginError`]。
    fn on_command(
        &mut self,
        ctx: &mut PluginContext<'_>,
        command_id: &str,
    ) -> Result<UiEffect, PluginError>;

    /// 派发后台任务完成回调。
    ///
    /// # Errors
    ///
    /// 处理失败时返回 [`PluginError`]。
    fn on_job_done(
        &mut self,
        ctx: &mut PluginContext<'_>,
        job_key: &str,
        result: Result<&str, &str>,
    ) -> Result<UiEffect, PluginError>;

    /// 渲染指定视图。
    ///
    /// # Errors
    ///
    /// 渲染失败时返回 [`PluginError`]。
    fn render_view(
        &mut self,
        ctx: &mut PluginContext<'_>,
        view_id: &str,
    ) -> Result<UiTree, PluginError>;

    /// 派发 UI 交互动作。
    ///
    /// # Errors
    ///
    /// 处理失败时返回 [`PluginError`]。
    fn on_ui_action(
        &mut self,
        ctx: &mut PluginContext<'_>,
        view_id: &str,
        action: &UiAction,
    ) -> Result<UiEffect, PluginError>;
}

/// 进程内 Rust 插件的零开销 [`PluginBackend`] 适配器。
pub struct InProcessBackend<P: Plugin> {
    plugin: P,
}

impl<P: Plugin> InProcessBackend<P> {
    /// 包装一个实现了 [`Plugin`] 的实例。
    #[must_use]
    pub const fn new(plugin: P) -> Self {
        Self { plugin }
    }
}

impl<P: Plugin> PluginBackend for InProcessBackend<P> {
    fn manifest(&self) -> PluginManifest {
        self.plugin.manifest()
    }

    fn on_load(&mut self, ctx: &mut PluginContext<'_>) -> Result<(), PluginError> {
        self.plugin.on_load(ctx)
    }

    fn on_unload(&mut self, ctx: &mut PluginContext<'_>) {
        self.plugin.on_unload(ctx);
    }

    fn on_config_changed(&mut self, ctx: &mut PluginContext<'_>) -> Result<(), PluginError> {
        self.plugin.on_config_changed(ctx)
    }

    fn event_mask(&self) -> EventMask {
        self.plugin.event_mask()
    }

    fn on_event(
        &mut self,
        ctx: &mut PluginContext<'_>,
        event: &VaultEvent,
    ) -> Result<(), PluginError> {
        self.plugin.on_event(ctx, event)
    }

    fn on_command(
        &mut self,
        ctx: &mut PluginContext<'_>,
        command_id: &str,
    ) -> Result<UiEffect, PluginError> {
        self.plugin.on_command(ctx, command_id)
    }

    fn on_job_done(
        &mut self,
        ctx: &mut PluginContext<'_>,
        job_key: &str,
        result: Result<&str, &str>,
    ) -> Result<UiEffect, PluginError> {
        self.plugin.on_job_done(ctx, job_key, result)
    }

    fn render_view(
        &mut self,
        ctx: &mut PluginContext<'_>,
        view_id: &str,
    ) -> Result<UiTree, PluginError> {
        self.plugin.render_view(ctx, view_id)
    }

    fn on_ui_action(
        &mut self,
        ctx: &mut PluginContext<'_>,
        view_id: &str,
        action: &UiAction,
    ) -> Result<UiEffect, PluginError> {
        self.plugin.on_ui_action(ctx, view_id, action)
    }
}
