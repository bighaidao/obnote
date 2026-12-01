//! `winc-plugin`：零外部依赖的插件内核与 SDK。
//!
//! 本 crate 仅依赖 Rust 标准库（`std`），提供：
//! - [`value`]：轻量级配置值 [`PluginValue`] 与设置表单 [`SettingSchema`]；
//! - [`ui`]：与渲染器解耦的声明式 [`UiTree`] 中间表示；
//! - [`event`]：[`EventMask`] 位掩码、[`VaultEvent`] 与 [`HostCommand`]；
//! - [`plugin`]：[`Plugin`]、[`PluginBackend`]、[`HostBridge`] 与 [`PluginContext`]；
//! - [`host`]：[`PluginHost`] 生命周期管理、懒加载、脏视图缓存与熔断器。

#![deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

pub mod event;
pub mod host;
pub mod plugin;
pub mod ui;
pub mod value;

pub use event::{EventMask, HostCommand, NotifyLevel, TextEdit, VaultEvent};
pub use host::{PluginHost, PluginState, RegisteredCommand, RegisteredView};
pub use plugin::{
    ActivationTrigger, CommandSpec, HostBridge, InProcessBackend, Plugin, PluginBackend,
    PluginCommandId, PluginContext, PluginError, PluginId, PluginManifest, PluginViewId, ViewSlot,
    ViewSpec,
};
pub use ui::{Align, GridCell, Tone, UiAction, UiEffect, UiNode, UiNodeId, UiTree};
pub use value::{PluginValue, SettingField, SettingKind, SettingSchema};
