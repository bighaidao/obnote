//! `winc-plugin` 内核与 SDK 集成单元测试。

#![allow(clippy::missing_panics_doc)]

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use winc_plugin::{
    ActivationTrigger, Align, CommandSpec, EventMask, GridCell, HostBridge, HostCommand,
    InProcessBackend, NotifyLevel, Plugin, PluginContext, PluginError, PluginHost, PluginManifest,
    PluginState, PluginValue, SettingField, SettingKind, SettingSchema, Tone, UiAction, UiEffect,
    UiNode, UiNodeId, UiTree, VaultEvent, ViewSlot, ViewSpec,
};

struct MockBridge {
    active: Option<String>,
}

impl MockBridge {
    fn new() -> Self {
        Self {
            active: Some("2026-11-25.md".to_owned()),
        }
    }
}

impl HostBridge for MockBridge {
    fn local_date(&self) -> (i32, u32, u32) {
        (2026, 11, 25)
    }

    fn list_dir(&self, _rel_path: &str) -> Result<Vec<String>, PluginError> {
        Ok(vec!["2026-11-25.md".to_owned()])
    }

    fn read_file(&self, rel_path: &str) -> Result<String, PluginError> {
        Ok(format!("# {rel_path}"))
    }

    fn file_exists(&self, rel_path: &str) -> bool {
        rel_path == "2026-11-25.md"
    }

    fn active_file(&self) -> Option<String> {
        self.active.clone()
    }
}

struct TestCounters {
    loads: AtomicU32,
    unloads: AtomicU32,
    renders: AtomicU32,
    events: AtomicU32,
}

impl TestCounters {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            loads: AtomicU32::new(0),
            unloads: AtomicU32::new(0),
            renders: AtomicU32::new(0),
            events: AtomicU32::new(0),
        })
    }
}

struct DemoPlugin {
    id: &'static str,
    triggers: Vec<ActivationTrigger>,
    mask: EventMask,
    counters: Arc<TestCounters>,
    fail_commands: bool,
}

impl Plugin for DemoPlugin {
    fn manifest(&self) -> PluginManifest {
        PluginManifest {
            id: self.id.to_owned(),
            name: "Demo".to_owned(),
            version: "0.1.0".to_owned(),
            description: "测试插件".to_owned(),
            commands: vec![CommandSpec {
                id: "open-today".to_owned(),
                title: "打开今日".to_owned(),
                default_shortcut: Some("Cmd+Shift+D".to_owned()),
            }],
            views: vec![ViewSpec {
                id: "calendar".to_owned(),
                title: "日历".to_owned(),
                slot: ViewSlot::RightSidebar,
            }],
            activation: self.triggers.clone(),
            settings: SettingSchema::new(vec![SettingField {
                key: "folder".to_owned(),
                label: "日记目录".to_owned(),
                description: None,
                kind: SettingKind::Text,
                default: PluginValue::from("Daily"),
            }]),
        }
    }

    fn on_load(&mut self, ctx: &mut PluginContext<'_>) -> Result<(), PluginError> {
        self.counters.loads.fetch_add(1, Ordering::Relaxed);
        let (y, m, d) = ctx.local_date();
        ctx.notify(NotifyLevel::Info, format!("loaded {y}-{m:02}-{d:02}"));
        Ok(())
    }

    fn on_unload(&mut self, _ctx: &mut PluginContext<'_>) {
        self.counters.unloads.fetch_add(1, Ordering::Relaxed);
    }

    fn event_mask(&self) -> EventMask {
        self.mask
    }

    fn on_event(
        &mut self,
        _ctx: &mut PluginContext<'_>,
        _event: &VaultEvent,
    ) -> Result<(), PluginError> {
        self.counters.events.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    fn on_command(
        &mut self,
        ctx: &mut PluginContext<'_>,
        command_id: &str,
    ) -> Result<UiEffect, PluginError> {
        if self.fail_commands {
            return Err(PluginError::Internal("boom".to_owned()));
        }
        if command_id == "open-today" {
            let folder = ctx.config().get("folder").and_then(PluginValue::as_str).unwrap_or("Daily");
            ctx.open_file(format!("{folder}/2026-11-25.md"), false);
            return Ok(UiEffect::Changed);
        }
        Err(PluginError::InvalidAction(command_id.to_owned()))
    }

    fn render_view(
        &mut self,
        _ctx: &mut PluginContext<'_>,
        _view_id: &str,
    ) -> Result<UiTree, PluginError> {
        let count = self.counters.renders.fetch_add(1, Ordering::Relaxed) + 1;
        Ok(UiTree::new(UiNode::VStack {
            id: UiNodeId::from_key("root"),
            gap: 4.0,
            padding: 8.0,
            children: vec![
                UiNode::HStack {
                    id: UiNodeId::from_key("hdr"),
                    gap: 4.0,
                    align: Align::Center,
                    children: vec![UiNode::Label {
                        id: UiNodeId::from_key("title"),
                        text: format!("render #{count}"),
                        tone: Tone::Accent,
                        bold: true,
                        small: false,
                    }],
                },
                UiNode::Grid {
                    id: UiNodeId::from_key("cal"),
                    columns: 7,
                    gap: 2.0,
                    cells: vec![GridCell {
                        id: UiNodeId::from_key("day:2026-11-25"),
                        label: "25".to_owned(),
                        sub_label: None,
                        tone: Tone::AccentFill,
                        highlight: true,
                        dot_count: 1,
                        muted: false,
                        action_payload: Some("2026-11-25".to_owned()),
                    }],
                },
            ],
        }))
    }

    fn on_ui_action(
        &mut self,
        ctx: &mut PluginContext<'_>,
        _view_id: &str,
        action: &UiAction,
    ) -> Result<UiEffect, PluginError> {
        let UiAction::Click { payload, .. } = action;
        ctx.open_file(format!("{payload}.md"), false);
        Ok(UiEffect::Changed)
    }
}

#[test]
fn fnv1a_node_id_is_deterministic_and_distinct() {
    let a1 = UiNodeId::from_key("day:2026-11-25");
    let a2 = UiNodeId::from_key("day:2026-11-25");
    let b = UiNodeId::from_key("day:2026-11-26");
    assert_eq!(a1, a2);
    assert_ne!(a1, b);
    assert_ne!(a1.0, 0);
}

#[test]
fn event_mask_bit_operations() {
    let mask = EventMask::FILE_OPEN | EventMask::FILE_SAVE;
    assert!(mask.intersects(EventMask::FILE_OPEN));
    assert!(mask.contains(EventMask::FILE_OPEN | EventMask::FILE_SAVE));
    assert!(!mask.intersects(EventMask::WORKSPACE_SWITCH));
    assert_eq!(
        (mask & EventMask::FILE_SAVE).bits(),
        EventMask::FILE_SAVE.bits()
    );
}

#[test]
fn lazy_activation_command_dirty_cache_and_unload() {
    let bridge = MockBridge::new();
    let counters = TestCounters::new();
    let mut host = PluginHost::new();

    let mut cfg = BTreeMap::new();
    cfg.insert("folder".to_owned(), PluginValue::from("Journal"));

    let Ok(pid) = host.register(
        Box::new(InProcessBackend::new(DemoPlugin {
            id: "daily",
            triggers: vec![
                ActivationTrigger::OnCommand("open-today".to_owned()),
                ActivationTrigger::OnEvent(EventMask::FILE_SAVE),
            ],
            mask: EventMask::FILE_SAVE,
            counters: Arc::clone(&counters),
            fail_commands: false,
        })),
        PluginValue::Object(cfg),
        &bridge,
    ) else {
        panic!("register failed");
    };

    assert_eq!(host.plugin_state(pid), Some(PluginState::Registered));
    assert_eq!(counters.loads.load(Ordering::Relaxed), 0);
    assert!(host.interested(EventMask::FILE_SAVE));
    assert!(!host.interested(EventMask::FILE_OPEN));

    // Unrelated event does not activate or dispatch.
    host.dispatch_event(
        &VaultEvent::FileOpen {
            rel_path: "a.md".to_owned(),
        },
        &bridge,
    );
    assert_eq!(host.plugin_state(pid), Some(PluginState::Registered));
    assert_eq!(counters.events.load(Ordering::Relaxed), 0);

    // Command triggers lazy activation.
    let Some(cmd_id) = host.find_command("plugin:daily:open-today") else {
        panic!("missing command");
    };
    assert!(host.dispatch_command(cmd_id, &bridge).is_ok());
    assert_eq!(host.plugin_state(pid), Some(PluginState::Active));
    assert_eq!(counters.loads.load(Ordering::Relaxed), 1);

    let cmds = host.drain_commands();
    assert!(cmds.iter().any(|c| matches!(
        c,
        HostCommand::OpenFile { rel_path, preview: false } if rel_path == "Journal/2026-11-25.md"
    )));

    // Dirty-flag view rendering cache.
    let Some(view_id) = host.find_view("plugin:daily:calendar") else {
        panic!("missing view");
    };
    let Ok(first) = host.render_view_if_dirty(view_id, &bridge) else {
        panic!("first render failed");
    };
    assert!(first.is_some());
    let Ok(second) = host.render_view_if_dirty(view_id, &bridge) else {
        panic!("second render failed");
    };
    assert!(second.is_none());
    assert_eq!(counters.renders.load(Ordering::Relaxed), 1);

    // UI action returns UiEffect::Changed -> marks dirty again.
    let action = UiAction::Click {
        node_id: UiNodeId::from_key("day:2026-11-25"),
        payload: "2026-11-25".to_owned(),
    };
    assert_eq!(
        host.dispatch_ui_action(view_id, &action, &bridge),
        Ok(UiEffect::Changed)
    );
    let Ok(third) = host.render_view_if_dirty(view_id, &bridge) else {
        panic!("third render failed");
    };
    assert!(third.is_some());
    assert_eq!(counters.renders.load(Ordering::Relaxed), 2);

    // Subscribed event dispatches when active.
    host.dispatch_event(
        &VaultEvent::FileSave {
            rel_path: "2026-11-25.md".to_owned(),
        },
        &bridge,
    );
    assert_eq!(counters.events.load(Ordering::Relaxed), 1);

    // Unload cleans up state and active_mask.
    assert!(host.unload(pid, &bridge).is_ok());
    assert_eq!(host.plugin_state(pid), Some(PluginState::Disabled));
    assert_eq!(counters.unloads.load(Ordering::Relaxed), 1);
    assert!(!host.interested(EventMask::FILE_SAVE));
}

#[test]
fn circuit_breaker_trips_after_five_consecutive_errors() {
    let bridge = MockBridge::new();
    let counters = TestCounters::new();
    let mut host = PluginHost::new();

    let Ok(pid) = host.register(
        Box::new(InProcessBackend::new(DemoPlugin {
            id: "faulty",
            triggers: vec![ActivationTrigger::OnStartup],
            mask: EventMask::VAULT_CHANGES,
            counters,
            fail_commands: true,
        })),
        PluginValue::Null,
        &bridge,
    ) else {
        panic!("register failed");
    };

    assert_eq!(host.plugin_state(pid), Some(PluginState::Active));
    assert!(host.interested(EventMask::VAULT_CHANGES));

    let Some(cmd_id) = host.find_command("plugin:faulty:open-today") else {
        panic!("missing command");
    };

    for _ in 0..4 {
        assert!(host.dispatch_command(cmd_id, &bridge).is_err());
        assert_eq!(host.plugin_state(pid), Some(PluginState::Active));
    }

    // 5th consecutive error trips circuit breaker.
    assert!(host.dispatch_command(cmd_id, &bridge).is_err());
    assert_eq!(host.plugin_state(pid), Some(PluginState::Faulted));
    assert!(!host.interested(EventMask::VAULT_CHANGES));
    assert!(host.last_error(pid).is_some());

    // Subsequent calls are rejected immediately without running plugin.
    assert!(host.dispatch_command(cmd_id, &bridge).is_err());
}
