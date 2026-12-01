//! 插件宿主管理器：负责注册、懒加载激活、事件位掩码分发、脏视图缓存与熔断器。

use std::collections::HashMap;

use crate::event::{EventMask, HostCommand, VaultEvent};
use crate::plugin::{
    ActivationTrigger, HostBridge, PluginBackend, PluginCommandId, PluginContext, PluginError,
    PluginId, PluginManifest, PluginViewId, ViewSlot,
};
use crate::ui::{UiAction, UiEffect, UiTree};
use crate::value::PluginValue;

/// 连续错误达到该阈值后触发熔断器自动禁用插件。
const MAX_CONSECUTIVE_ERRORS: u32 = 5;

/// 插件生命周期运行态。
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum PluginState {
    /// 仅注册了静态清单，尚未触发 `on_load`。
    Registered,
    /// 已激活运行中。
    Active,
    /// 已被用户或宿主主动卸载禁用。
    Disabled,
    /// 连续错误达到熔断阈值后自动禁用。
    Faulted,
}

/// 宿主驻留后的命令元数据。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegisteredCommand {
    /// 宿主分配的数字命令 ID。
    pub id: PluginCommandId,
    /// 所属插件 ID。
    pub plugin_id: PluginId,
    /// 驻留后的全局唯一命令名，格式为 `"plugin:<manifest_id>:<cmd_id>"`。
    pub full_id: String,
    /// 插件内局部命令 ID。
    pub local_id: String,
    /// 命令展示标题。
    pub title: String,
    /// 默认快捷键。
    pub default_shortcut: Option<String>,
}

/// 宿主驻留后的视图元数据。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegisteredView {
    /// 宿主分配的数字视图 ID。
    pub id: PluginViewId,
    /// 所属插件 ID。
    pub plugin_id: PluginId,
    /// 驻留后的全局唯一视图名，格式为 `"plugin:<manifest_id>:<view_id>"`。
    pub full_id: String,
    /// 插件内局部视图 ID。
    pub local_id: String,
    /// 视图展示标题。
    pub title: String,
    /// 停靠槽位。
    pub slot: ViewSlot,
}

struct PluginSlot {
    manifest: PluginManifest,
    backend: Box<dyn PluginBackend>,
    config: PluginValue,
    state: PluginState,
    consecutive_errors: u32,
    last_error: Option<String>,
    view_ids: Vec<PluginViewId>,
}

/// 插件宿主核心调度器，管理插件全生命周期与出站命令队列。
#[derive(Default)]
pub struct PluginHost {
    plugins: Vec<PluginSlot>,
    plugin_by_name: HashMap<String, usize>,
    commands: Vec<RegisteredCommand>,
    command_by_full_id: HashMap<String, PluginCommandId>,
    views: Vec<RegisteredView>,
    view_by_full_id: HashMap<String, PluginViewId>,
    view_dirty: Vec<bool>,
    active_mask: EventMask,
    outbound_commands: Vec<HostCommand>,
}

impl PluginHost {
    /// 创建空的 [`PluginHost`]。
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// 注册一个插件后端实例。
    ///
    /// 若插件清单包含 [`ActivationTrigger::OnStartup`]，将在注册时立即激活；
    /// 否则仅保留静态元数据等待懒加载。
    ///
    /// # Errors
    ///
    /// 当插件 ID 重复或 `OnStartup` 激活失败时返回 [`PluginError`]。
    pub fn register(
        &mut self,
        backend: Box<dyn PluginBackend>,
        config: PluginValue,
        bridge: &dyn HostBridge,
    ) -> Result<PluginId, PluginError> {
        let manifest = backend.manifest();
        if self.plugin_by_name.contains_key(&manifest.id) {
            return Err(PluginError::InvalidAction(format!(
                "插件 ID 重复注册: {}",
                manifest.id
            )));
        }

        let slot_idx = self.plugins.len();
        let Ok(raw_id) = u32::try_from(slot_idx) else {
            return Err(PluginError::Internal("插件数量超出上限".to_owned()));
        };
        let plugin_id = PluginId(raw_id);

        for cmd in &manifest.commands {
            let full_id = format!("plugin:{}:{}", manifest.id, cmd.id);
            let Ok(cmd_idx) = u32::try_from(self.commands.len()) else {
                return Err(PluginError::Internal("插件命令数量超出上限".to_owned()));
            };
            let cmd_id = PluginCommandId(cmd_idx);
            self.command_by_full_id.insert(full_id.clone(), cmd_id);
            self.commands.push(RegisteredCommand {
                id: cmd_id,
                plugin_id,
                full_id,
                local_id: cmd.id.clone(),
                title: cmd.title.clone(),
                default_shortcut: cmd.default_shortcut.clone(),
            });
        }

        let mut view_ids = Vec::with_capacity(manifest.views.len());
        for view in &manifest.views {
            let full_id = format!("plugin:{}:{}", manifest.id, view.id);
            let Ok(view_idx) = u32::try_from(self.views.len()) else {
                return Err(PluginError::Internal("插件视图数量超出上限".to_owned()));
            };
            let view_id = PluginViewId(view_idx);
            self.view_by_full_id.insert(full_id.clone(), view_id);
            self.views.push(RegisteredView {
                id: view_id,
                plugin_id,
                full_id,
                local_id: view.id.clone(),
                title: view.title.clone(),
                slot: view.slot,
            });
            self.view_dirty.push(true);
            view_ids.push(view_id);
        }

        let startup = manifest
            .activation
            .iter()
            .any(|trigger| matches!(trigger, ActivationTrigger::OnStartup));

        self.plugin_by_name.insert(manifest.id.clone(), slot_idx);
        self.plugins.push(PluginSlot {
            manifest,
            backend,
            config,
            state: PluginState::Registered,
            consecutive_errors: 0,
            last_error: None,
            view_ids,
        });

        if startup {
            self.activate_slot(slot_idx, bridge)?;
        } else {
            self.recompute_active_mask();
        }
        Ok(plugin_id)
    }

    /// 热路径 1 周期位测试：判断是否有活跃或待懒加载插件订阅了 `mask`。
    #[must_use]
    pub const fn interested(&self, mask: EventMask) -> bool {
        self.active_mask.intersects(mask)
    }

    /// 返回当前缓存的全局事件掩码。
    #[must_use]
    pub const fn active_mask(&self) -> EventMask {
        self.active_mask
    }

    /// 向订阅了对应事件掩码的插件派发 [`VaultEvent`]。
    pub fn dispatch_event(&mut self, event: &VaultEvent, bridge: &dyn HostBridge) {
        let mask = event.event_mask();
        if !self.interested(mask) {
            return;
        }

        for idx in 0..self.plugins.len() {
            let should_activate = self.plugins.get(idx).is_some_and(|slot| {
                slot.state == PluginState::Registered
                    && slot.manifest.activation.iter().any(|t| match t {
                        ActivationTrigger::OnEvent(m) => m.intersects(mask),
                        _ => false,
                    })
            });

            if should_activate && self.activate_slot(idx, bridge).is_err() {
                continue;
            }

            let subscribed = self.plugins.get(idx).is_some_and(|slot| {
                slot.state == PluginState::Active && slot.backend.event_mask().intersects(mask)
            });
            if !subscribed {
                continue;
            }

            let res = {
                let Some(slot) = self.plugins.get_mut(idx) else {
                    continue;
                };
                let mut ctx = PluginContext::new(bridge, &slot.config);
                let out = slot.backend.on_event(&mut ctx, event);
                let cmds = ctx.take_commands();
                (out, cmds)
            };
            self.collect_commands(res.1);
            self.handle_slot_result(idx, res.0);
        }
    }

    /// 执行已注册的插件命令（必要时触发懒加载激活）。
    ///
    /// # Errors
    ///
    /// 当命令不存在、插件已禁用或熔断、或命令执行失败时返回 [`PluginError`]。
    pub fn dispatch_command(
        &mut self,
        cmd_id: PluginCommandId,
        bridge: &dyn HostBridge,
    ) -> Result<(), PluginError> {
        let cmd_idx = usize::try_from(cmd_id.0)
            .map_err(|_| PluginError::InvalidAction("命令 ID 越界".to_owned()))?;
        let (plugin_idx, local_id) = {
            let cmd = self
                .commands
                .get(cmd_idx)
                .ok_or_else(|| PluginError::InvalidAction("未知插件命令 ID".to_owned()))?;
            let p_idx = usize::try_from(cmd.plugin_id.0)
                .map_err(|_| PluginError::Internal("插件索引越界".to_owned()))?;
            (p_idx, cmd.local_id.clone())
        };

        self.ensure_active(plugin_idx, bridge)?;

        let (res, cmds) = {
            let slot = self
                .plugins
                .get_mut(plugin_idx)
                .ok_or_else(|| PluginError::Internal("插件槽位缺失".to_owned()))?;
            let mut ctx = PluginContext::new(bridge, &slot.config);
            let res = slot.backend.on_command(&mut ctx, &local_id);
            (res, ctx.take_commands())
        };
        self.collect_commands(cmds);

        match res {
            Ok(effect) => {
                self.record_success(plugin_idx);
                if effect == UiEffect::Changed {
                    self.mark_plugin_views_dirty(plugin_idx);
                }
                Ok(())
            }
            Err(err) => {
                self.record_error(plugin_idx, &err);
                Err(err)
            }
        }
    }

    /// 仅当视图处于脏状态时才调用 `render_view` 并清除脏标记；否则返回 `Ok(None)` 复用缓存。
    ///
    /// # Errors
    ///
    /// 当视图不存在、插件已禁用或熔断、或渲染失败时返回 [`PluginError`]。
    pub fn render_view_if_dirty(
        &mut self,
        view_id: PluginViewId,
        bridge: &dyn HostBridge,
    ) -> Result<Option<UiTree>, PluginError> {
        let view_idx = usize::try_from(view_id.0)
            .map_err(|_| PluginError::InvalidAction("视图 ID 越界".to_owned()))?;
        let is_dirty = self.view_dirty.get(view_idx).copied().unwrap_or(false);
        if !is_dirty {
            return Ok(None);
        }

        let (plugin_idx, local_id) = {
            let view = self
                .views
                .get(view_idx)
                .ok_or_else(|| PluginError::InvalidAction("未知插件视图 ID".to_owned()))?;
            let p_idx = usize::try_from(view.plugin_id.0)
                .map_err(|_| PluginError::Internal("插件索引越界".to_owned()))?;
            (p_idx, view.local_id.clone())
        };

        self.ensure_active(plugin_idx, bridge)?;

        let (res, cmds) = {
            let slot = self
                .plugins
                .get_mut(plugin_idx)
                .ok_or_else(|| PluginError::Internal("插件槽位缺失".to_owned()))?;
            let mut ctx = PluginContext::new(bridge, &slot.config);
            let res = slot.backend.render_view(&mut ctx, &local_id);
            (res, ctx.take_commands())
        };
        self.collect_commands(cmds);

        match res {
            Ok(tree) => {
                self.record_success(plugin_idx);
                if let Some(flag) = self.view_dirty.get_mut(view_idx) {
                    *flag = false;
                }
                Ok(Some(tree))
            }
            Err(err) => {
                self.record_error(plugin_idx, &err);
                Err(err)
            }
        }
    }

    /// 向指定视图派发用户交互事件；若返回 [`UiEffect::Changed`] 则自动标脏该视图。
    ///
    /// # Errors
    ///
    /// 当视图不存在、插件不可用或交互处理失败时返回 [`PluginError`]。
    pub fn dispatch_ui_action(
        &mut self,
        view_id: PluginViewId,
        action: &UiAction,
        bridge: &dyn HostBridge,
    ) -> Result<UiEffect, PluginError> {
        let view_idx = usize::try_from(view_id.0)
            .map_err(|_| PluginError::InvalidAction("视图 ID 越界".to_owned()))?;
        let (plugin_idx, local_id) = {
            let view = self
                .views
                .get(view_idx)
                .ok_or_else(|| PluginError::InvalidAction("未知插件视图 ID".to_owned()))?;
            let p_idx = usize::try_from(view.plugin_id.0)
                .map_err(|_| PluginError::Internal("插件索引越界".to_owned()))?;
            (p_idx, view.local_id.clone())
        };

        self.ensure_active(plugin_idx, bridge)?;

        let (res, cmds) = {
            let slot = self
                .plugins
                .get_mut(plugin_idx)
                .ok_or_else(|| PluginError::Internal("插件槽位缺失".to_owned()))?;
            let mut ctx = PluginContext::new(bridge, &slot.config);
            let res = slot.backend.on_ui_action(&mut ctx, &local_id, action);
            (res, ctx.take_commands())
        };
        self.collect_commands(cmds);

        match res {
            Ok(effect) => {
                self.record_success(plugin_idx);
                if effect == UiEffect::Changed {
                    self.invalidate_view(view_id);
                }
                Ok(effect)
            }
            Err(err) => {
                self.record_error(plugin_idx, &err);
                Err(err)
            }
        }
    }

    /// 派发后台异步任务完成回调。
    ///
    /// # Errors
    ///
    /// 当插件不存在、未激活或回调处理失败时返回 [`PluginError`]。
    pub fn dispatch_job_done(
        &mut self,
        plugin_id: PluginId,
        job_key: &str,
        result: Result<&str, &str>,
        bridge: &dyn HostBridge,
    ) -> Result<(), PluginError> {
        let plugin_idx = usize::try_from(plugin_id.0)
            .map_err(|_| PluginError::InvalidAction("插件 ID 越界".to_owned()))?;
        self.ensure_active(plugin_idx, bridge)?;

        let (res, cmds) = {
            let slot = self
                .plugins
                .get_mut(plugin_idx)
                .ok_or_else(|| PluginError::InvalidAction("未知插件 ID".to_owned()))?;
            let mut ctx = PluginContext::new(bridge, &slot.config);
            let res = slot.backend.on_job_done(&mut ctx, job_key, result);
            (res, ctx.take_commands())
        };
        self.collect_commands(cmds);

        match res {
            Ok(effect) => {
                self.record_success(plugin_idx);
                if effect == UiEffect::Changed {
                    self.mark_plugin_views_dirty(plugin_idx);
                }
                Ok(())
            }
            Err(err) => {
                self.record_error(plugin_idx, &err);
                Err(err)
            }
        }
    }

    /// 更新指定插件的配置；若插件已激活则通知其 `on_config_changed` 并标脏其视图。
    ///
    /// # Errors
    ///
    /// 当插件不存在或新配置校验失败时返回 [`PluginError`]。
    pub fn update_config(
        &mut self,
        plugin_id: PluginId,
        config: PluginValue,
        bridge: &dyn HostBridge,
    ) -> Result<(), PluginError> {
        let plugin_idx = usize::try_from(plugin_id.0)
            .map_err(|_| PluginError::InvalidAction("插件 ID 越界".to_owned()))?;
        let state = self
            .plugins
            .get(plugin_idx)
            .ok_or_else(|| PluginError::InvalidAction("未知插件 ID".to_owned()))?
            .state;

        if let Some(slot) = self.plugins.get_mut(plugin_idx) {
            slot.config = config;
        }
        if state != PluginState::Active {
            return Ok(());
        }

        let (res, cmds) = {
            let slot = self
                .plugins
                .get_mut(plugin_idx)
                .ok_or_else(|| PluginError::Internal("插件槽位缺失".to_owned()))?;
            let mut ctx = PluginContext::new(bridge, &slot.config);
            let res = slot.backend.on_config_changed(&mut ctx);
            (res, ctx.take_commands())
        };
        self.collect_commands(cmds);

        match res {
            Ok(()) => {
                self.record_success(plugin_idx);
                self.mark_plugin_views_dirty(plugin_idx);
                Ok(())
            }
            Err(err) => {
                self.record_error(plugin_idx, &err);
                Err(err)
            }
        }
    }

    /// 显式将指定视图标记为脏。
    pub fn invalidate_view(&mut self, view_id: PluginViewId) {
        if let Ok(idx) = usize::try_from(view_id.0)
            && let Some(flag) = self.view_dirty.get_mut(idx)
        {
            *flag = true;
        }
    }

    /// 卸载指定插件并清理其事件订阅与活跃状态。
    ///
    /// # Errors
    ///
    /// 当插件 ID 不存在时返回 [`PluginError::InvalidAction`]。
    pub fn unload(
        &mut self,
        plugin_id: PluginId,
        bridge: &dyn HostBridge,
    ) -> Result<(), PluginError> {
        let plugin_idx = usize::try_from(plugin_id.0)
            .map_err(|_| PluginError::InvalidAction("插件 ID 越界".to_owned()))?;
        let was_active = self
            .plugins
            .get(plugin_idx)
            .ok_or_else(|| PluginError::InvalidAction("未知插件 ID".to_owned()))?
            .state
            == PluginState::Active;

        if was_active {
            let cmds = {
                let slot = self
                    .plugins
                    .get_mut(plugin_idx)
                    .ok_or_else(|| PluginError::Internal("插件槽位缺失".to_owned()))?;
                let mut ctx = PluginContext::new(bridge, &slot.config);
                slot.backend.on_unload(&mut ctx);
                ctx.take_commands()
            };
            self.collect_commands(cmds);
        }

        if let Some(slot) = self.plugins.get_mut(plugin_idx) {
            slot.state = PluginState::Disabled;
        }
        self.recompute_active_mask();
        Ok(())
    }

    /// 取出并清空所有待宿主执行的 [`HostCommand`]。
    pub fn drain_commands(&mut self) -> Vec<HostCommand> {
        std::mem::take(&mut self.outbound_commands)
    }

    /// 查询所有已注册命令。
    #[must_use]
    pub fn commands(&self) -> &[RegisteredCommand] {
        &self.commands
    }

    /// 查询所有已注册视图。
    #[must_use]
    pub fn views(&self) -> &[RegisteredView] {
        &self.views
    }

    /// 按全局命令 ID（`"plugin:<manifest_id>:<cmd_id>"`）查找命令。
    #[must_use]
    pub fn find_command(&self, full_id: &str) -> Option<PluginCommandId> {
        self.command_by_full_id.get(full_id).copied()
    }

    /// 按全局视图 ID（`"plugin:<manifest_id>:<view_id>"`）查找视图。
    #[must_use]
    pub fn find_view(&self, full_id: &str) -> Option<PluginViewId> {
        self.view_by_full_id.get(full_id).copied()
    }

    /// 查询指定插件的当前运行态。
    #[must_use]
    pub fn plugin_state(&self, plugin_id: PluginId) -> Option<PluginState> {
        usize::try_from(plugin_id.0)
            .ok()
            .and_then(|idx| self.plugins.get(idx))
            .map(|slot| slot.state)
    }

    /// 查询指定插件最近一次记录的错误信息。
    #[must_use]
    pub fn last_error(&self, plugin_id: PluginId) -> Option<&str> {
        usize::try_from(plugin_id.0)
            .ok()
            .and_then(|idx| self.plugins.get(idx))
            .and_then(|slot| slot.last_error.as_deref())
    }

    fn ensure_active(
        &mut self,
        plugin_idx: usize,
        bridge: &dyn HostBridge,
    ) -> Result<(), PluginError> {
        let state = self
            .plugins
            .get(plugin_idx)
            .ok_or_else(|| PluginError::Internal("插件槽位缺失".to_owned()))?
            .state;

        match state {
            PluginState::Active => Ok(()),
            PluginState::Registered => self.activate_slot(plugin_idx, bridge),
            PluginState::Disabled => Err(PluginError::InvalidAction("插件已禁用".to_owned())),
            PluginState::Faulted => Err(PluginError::Internal("插件已触发熔断器被禁用".to_owned())),
        }
    }

    fn activate_slot(
        &mut self,
        plugin_idx: usize,
        bridge: &dyn HostBridge,
    ) -> Result<(), PluginError> {
        let (res, cmds) = {
            let slot = self
                .plugins
                .get_mut(plugin_idx)
                .ok_or_else(|| PluginError::Internal("插件槽位缺失".to_owned()))?;
            let mut ctx = PluginContext::new(bridge, &slot.config);
            let res = slot.backend.on_load(&mut ctx);
            (res, ctx.take_commands())
        };
        self.collect_commands(cmds);

        match res {
            Ok(()) => {
                if let Some(slot) = self.plugins.get_mut(plugin_idx) {
                    slot.state = PluginState::Active;
                    slot.consecutive_errors = 0;
                    slot.last_error = None;
                }
                self.mark_plugin_views_dirty(plugin_idx);
                self.recompute_active_mask();
                Ok(())
            }
            Err(err) => {
                self.record_error(plugin_idx, &err);
                Err(err)
            }
        }
    }

    fn collect_commands(&mut self, commands: Vec<HostCommand>) {
        for cmd in commands {
            if let HostCommand::InvalidateView(view_id) = cmd {
                self.invalidate_view(view_id);
            }
            self.outbound_commands.push(cmd);
        }
    }

    fn mark_plugin_views_dirty(&mut self, plugin_idx: usize) {
        let Some(slot) = self.plugins.get(plugin_idx) else {
            return;
        };
        for &view_id in &slot.view_ids {
            if let Ok(v_idx) = usize::try_from(view_id.0)
                && let Some(flag) = self.view_dirty.get_mut(v_idx)
            {
                *flag = true;
            }
        }
    }

    fn handle_slot_result(&mut self, plugin_idx: usize, res: Result<(), PluginError>) {
        match res {
            Ok(()) => self.record_success(plugin_idx),
            Err(err) => self.record_error(plugin_idx, &err),
        }
    }

    fn record_success(&mut self, plugin_idx: usize) {
        if let Some(slot) = self.plugins.get_mut(plugin_idx) {
            slot.consecutive_errors = 0;
        }
    }

    fn record_error(&mut self, plugin_idx: usize, err: &PluginError) {
        let mut tripped = false;
        if let Some(slot) = self.plugins.get_mut(plugin_idx) {
            slot.consecutive_errors = slot.consecutive_errors.saturating_add(1);
            slot.last_error = Some(err.to_string());
            if slot.consecutive_errors >= MAX_CONSECUTIVE_ERRORS {
                slot.state = PluginState::Faulted;
                tripped = true;
            }
        }
        if tripped {
            self.recompute_active_mask();
        }
    }

    fn recompute_active_mask(&mut self) {
        let mut mask = EventMask::NONE;
        for slot in &self.plugins {
            match slot.state {
                PluginState::Active => {
                    mask |= slot.backend.event_mask();
                }
                PluginState::Registered => {
                    for trigger in &slot.manifest.activation {
                        if let ActivationTrigger::OnEvent(trigger_mask) = trigger {
                            mask |= *trigger_mask;
                        }
                    }
                }
                PluginState::Disabled | PluginState::Faulted => {}
            }
        }
        self.active_mask = mask;
    }
}
