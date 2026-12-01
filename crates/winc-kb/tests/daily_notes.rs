//! `DailyNotesPlugin` 单元测试。

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::collections::{BTreeMap, HashMap};

use winc_kb::DailyNotesPlugin;
use winc_plugin::{
    HostBridge, HostCommand, InProcessBackend, Plugin, PluginContext, PluginHost, PluginValue,
    Tone, UiAction, UiEffect, UiNode, UiNodeId, UiTree, VaultEvent,
};

struct MockBridge {
    today: (i32, u32, u32),
    files: BTreeMap<String, String>,
    active: Option<String>,
}

impl MockBridge {
    fn new(today: (i32, u32, u32)) -> Self {
        Self {
            today,
            files: BTreeMap::new(),
            active: None,
        }
    }
}

impl HostBridge for MockBridge {
    fn local_date(&self) -> (i32, u32, u32) {
        self.today
    }

    fn list_dir(&self, rel_path: &str) -> Result<Vec<String>, winc_plugin::PluginError> {
        let prefix = if rel_path.is_empty() {
            String::new()
        } else {
            format!("{}/", rel_path.trim_matches('/'))
        };
        let mut entries = Vec::new();
        for key in self.files.keys() {
            if let Some(rest) = key.strip_prefix(&prefix)
                && !rest.contains('/')
            {
                entries.push(rest.to_owned());
            }
        }
        Ok(entries)
    }

    fn read_file(&self, rel_path: &str) -> Result<String, winc_plugin::PluginError> {
        self.files
            .get(rel_path)
            .cloned()
            .ok_or_else(|| winc_plugin::PluginError::Io(format!("not found: {rel_path}")))
    }

    fn file_exists(&self, rel_path: &str) -> bool {
        self.files.contains_key(rel_path)
    }

    fn active_file(&self) -> Option<String> {
        self.active.clone()
    }
}

fn find_header_label(tree: &UiTree) -> Option<String> {
    let UiNode::VStack { children, .. } = &tree.root else {
        return None;
    };
    let UiNode::HStack { children: hdr, .. } = children.first()? else {
        return None;
    };
    let UiNode::Label { text, .. } = hdr.first()? else {
        return None;
    };
    Some(text.clone())
}

fn find_days_cells(tree: &UiTree) -> Option<&[winc_plugin::GridCell]> {
    let UiNode::VStack { children, .. } = &tree.root else {
        return None;
    };
    let UiNode::Grid { cells, .. } = children.get(3)? else {
        return None;
    };
    Some(cells.as_slice())
}

fn make_config(entries: &[(&str, &str)]) -> PluginValue {
    let mut map = BTreeMap::new();
    for (k, v) in entries {
        map.insert((*k).to_owned(), PluginValue::String((*v).to_owned()));
    }
    PluginValue::Object(map)
}

#[test]
fn calendar_renders_dots_today_highlight_and_iso_weeks() {
    let mut bridge = MockBridge::new((2026, 11, 25));
    bridge
        .files
        .insert("20-Diary/2026-11-25.md".to_owned(), "# 2026-11-25".to_owned());
    bridge
        .files
        .insert("20-Diary/2026-11-20.md".to_owned(), "# 2026-11-20".to_owned());
    bridge
        .files
        .insert("20-Diary/readme.md".to_owned(), "ignore".to_owned());

    let mut plugin = DailyNotesPlugin::new();
    let cfg = PluginValue::Null;
    let mut ctx = PluginContext::new(&bridge, &cfg);
    plugin.on_load(&mut ctx).unwrap();

    let tree = plugin.render_view(&mut ctx, "calendar").unwrap();
    assert_eq!(find_header_label(&tree).as_deref(), Some("2026年 11月"));

    let cells = find_days_cells(&tree).unwrap();
    assert_eq!(cells.len(), 48);

    // 第一行第一列为 W44，第一行第 2 列为 2026-10-26（非本月置灰）
    assert_eq!(cells[0].label, "44");
    assert_eq!(cells[0].tone, Tone::Success);
    assert!(cells[0].action_payload.is_none());
    assert!(cells[1].muted);
    assert_eq!(cells[1].action_payload.as_deref(), Some("open:2026-10-26"));

    // 2026-11-25 应高亮且有 1 个圆点
    let cell_25 = cells
        .iter()
        .find(|c| c.action_payload.as_deref() == Some("open:2026-11-25"))
        .unwrap();
    assert!(cell_25.highlight);
    assert_eq!(cell_25.dot_count, 1);
    assert!(!cell_25.muted);

    // 2026-11-20 有圆点但非今日
    let cell_20 = cells
        .iter()
        .find(|c| c.action_payload.as_deref() == Some("open:2026-11-20"))
        .unwrap();
    assert!(!cell_20.highlight);
    assert_eq!(cell_20.dot_count, 1);

    // 2026-11-21 无日记文件
    let cell_21 = cells
        .iter()
        .find(|c| c.action_payload.as_deref() == Some("open:2026-11-21"))
        .unwrap();
    assert_eq!(cell_21.dot_count, 0);
}

#[test]
fn clicking_date_creates_from_template_and_opens_file() {
    let mut bridge = MockBridge::new((2026, 11, 25));
    bridge.files.insert(
        "templates/daily.md".to_owned(),
        "# {{title}}\nDate: {{date}}\n".to_owned(),
    );
    bridge
        .files
        .insert("20-Diary/2026-11-25.md".to_owned(), "existing".to_owned());

    let cfg = make_config(&[("template", "templates/daily.md")]);
    let mut host = PluginHost::new();
    let _pid = host
        .register(
            Box::new(InProcessBackend::new(DailyNotesPlugin::new())),
            cfg,
            &bridge,
        )
        .unwrap();
    let view_id = host.find_view("plugin:daily:calendar").unwrap();

    // 触发懒加载并渲染
    let _tree = host.render_view_if_dirty(view_id, &bridge).unwrap();

    // 点击不存在的日期：应先创建（带模板替换）再打开
    let effect = host
        .dispatch_ui_action(
            view_id,
            &UiAction::Click {
                node_id: UiNodeId::from_key("daily:day:2026-11-26"),
                payload: "open:2026-11-26".to_owned(),
            },
            &bridge,
        )
        .unwrap();
    assert_eq!(effect, UiEffect::Changed);
    let cmds = host.drain_commands();
    assert_eq!(
        cmds,
        vec![
            HostCommand::CreateFileIfAbsent {
                rel_path: "20-Diary/2026-11-26.md".to_owned(),
                content: "# 2026-11-26\nDate: 2026-11-26\n".to_owned(),
            },
            HostCommand::OpenFile {
                rel_path: "20-Diary/2026-11-26.md".to_owned(),
                preview: false,
            },
        ]
    );

    // 点击已存在的日期：仅打开，不重复创建
    host.dispatch_ui_action(
        view_id,
        &UiAction::Click {
            node_id: UiNodeId::from_key("daily:day:2026-11-25"),
            payload: "open:2026-11-25".to_owned(),
        },
        &bridge,
    )
    .unwrap();
    let cmds2 = host.drain_commands();
    assert_eq!(
        cmds2,
        vec![HostCommand::OpenFile {
            rel_path: "20-Diary/2026-11-25.md".to_owned(),
            preview: false,
        }]
    );
}

#[test]
fn month_navigation_commands_and_vault_events() {
    let mut bridge = MockBridge::new((2026, 11, 25));
    let cfg = make_config(&[]);
    let mut host = PluginHost::new();
    let pid = host
        .register(
            Box::new(InProcessBackend::new(DailyNotesPlugin::new())),
            cfg,
            &bridge,
        )
        .unwrap();
    let view_id = host.find_view("plugin:daily:calendar").unwrap();

    let _ = host.render_view_if_dirty(view_id, &bridge).unwrap();

    // 上一月 -> 2026-10，下一月 -> 2026-11，再下一月 -> 2026-12，今天 -> 2026-11
    host.dispatch_ui_action(
        view_id,
        &UiAction::Click {
            node_id: UiNodeId::from_key("daily:nav_prev"),
            payload: "nav:prev_month".to_owned(),
        },
        &bridge,
    )
    .unwrap();
    let tree_oct = host.render_view_if_dirty(view_id, &bridge).unwrap().unwrap();
    assert_eq!(find_header_label(&tree_oct).as_deref(), Some("2026年 10月"));

    host.dispatch_ui_action(
        view_id,
        &UiAction::Click {
            node_id: UiNodeId::from_key("daily:nav_next"),
            payload: "nav:next_month".to_owned(),
        },
        &bridge,
    )
    .unwrap();
    host.dispatch_ui_action(
        view_id,
        &UiAction::Click {
            node_id: UiNodeId::from_key("daily:nav_next"),
            payload: "nav:next_month".to_owned(),
        },
        &bridge,
    )
    .unwrap();
    let tree_dec = host.render_view_if_dirty(view_id, &bridge).unwrap().unwrap();
    assert_eq!(find_header_label(&tree_dec).as_deref(), Some("2026年 12月"));

    host.dispatch_ui_action(
        view_id,
        &UiAction::Click {
            node_id: UiNodeId::from_key("daily:nav_today"),
            payload: "nav:today".to_owned(),
        },
        &bridge,
    )
    .unwrap();
    let tree_today = host.render_view_if_dirty(view_id, &bridge).unwrap().unwrap();
    assert_eq!(find_header_label(&tree_today).as_deref(), Some("2026年 11月"));

    // 命令测试：open_today -> prev_day -> next_day
    let cmd_map: HashMap<String, _> = host
        .commands()
        .iter()
        .map(|c| (c.local_id.clone(), c.id))
        .collect();
    host.dispatch_command(cmd_map["open_today"], &bridge).unwrap();
    host.dispatch_command(cmd_map["prev_day"], &bridge).unwrap();
    host.dispatch_command(cmd_map["next_day"], &bridge).unwrap();
    host.dispatch_command(cmd_map["toggle_calendar"], &bridge).unwrap();

    let cmds = host.drain_commands();
    assert!(cmds.iter().any(|c| matches!(
        c,
        HostCommand::OpenFile { rel_path, .. } if rel_path == "20-Diary/2026-11-24.md"
    )));

    // VaultChanges 事件刷新已有日记圆点
    bridge
        .files
        .insert("20-Diary/2026-11-18.md".to_owned(), "new".to_owned());
    host.dispatch_event(
        &VaultEvent::VaultChanges {
            rel_paths: vec!["20-Diary/2026-11-18.md".to_owned()],
        },
        &bridge,
    );
    host.invalidate_view(view_id);
    let tree_updated = host.render_view_if_dirty(view_id, &bridge).unwrap().unwrap();
    let cell_18 = find_days_cells(&tree_updated)
        .unwrap()
        .iter()
        .find(|c| c.action_payload.as_deref() == Some("open:2026-11-18"))
        .unwrap();
    assert_eq!(cell_18.dot_count, 1);

    // 切换配置：week_start = sunday，folder = ""
    bridge.files.insert("2026-11-01.md".to_owned(), "root".to_owned());
    host.update_config(
        pid,
        make_config(&[("folder", ""), ("week_start", "sunday")]),
        &bridge,
    )
    .unwrap();
    let tree_sun = host.render_view_if_dirty(view_id, &bridge).unwrap().unwrap();
    let cells_sun = find_days_cells(&tree_sun).unwrap();
    assert_eq!(cells_sun[1].action_payload.as_deref(), Some("open:2026-11-01"));
    assert_eq!(cells_sun[1].dot_count, 1);
}
