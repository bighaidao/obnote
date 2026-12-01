//! 插件视图渲染器：保留式 `UiTree` 布局缓存与右侧边栏绘制。

use winc_plugin::{Align, GridCell, PluginViewId, Tone, UiNode, UiNodeId, UiTree};
use cpui_render::{Color, Font, Frame, Rect};

use super::*;
use crate::app::{App, Hover};
use crate::theme::{RADIUS_ROW, SIDEBAR_HEADER, TOP_BAR_END};

/// 缓存键：决定已排版结果是否可跨帧直接重放。
#[derive(Clone, Copy, PartialEq)]
struct LayoutKey {
    tree_gen: u64,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    scroll_y: f32,
    palette_gen: u64,
    font_gen: u64,
}

/// 预排版的绘制图元：重放阶段零字符串分配、零字体测量。
#[derive(Clone)]
enum DrawOp {
    Rect {
        rect: Rect,
        color: Color,
    },
    Rounded {
        rect: Rect,
        color: Color,
        radius: f32,
    },
    Text {
        x: f32,
        y: f32,
        size: f32,
        text: String,
        color: Color,
        clip: Rect,
    },
}

/// 单个插件视图的保留式布局缓存。
struct CachedViewLayout {
    key: LayoutKey,
    draw_ops: Vec<DrawOp>,
    hits: Vec<(Rect, UiNodeId, String)>,
}

/// 每个插件视图持有的保留式 [`UiTree`] 与布局缓存。
pub(crate) struct PluginViewCache {
    /// 视图数据是否已脏，需要重新向插件请求 `render_view`。
    pub(crate) dirty: bool,
    tree_gen: u64,
    tree: Option<UiTree>,
    layout: Option<CachedViewLayout>,
}

impl Default for PluginViewCache {
    fn default() -> Self {
        Self {
            dirty: true,
            tree_gen: 0,
            tree: None,
            layout: None,
        }
    }
}

/// 绘制右侧边栏开关按钮（仅当 `layout.right_sidebar_button` 非空时绘制）。
pub(in crate::view) fn draw_right_sidebar_button(app: &App, frame: &mut Frame<'_>) {
    let button = app.layout.right_sidebar_button;
    if button.w <= 0.0 || button.h <= 0.0 {
        return;
    }
    let p = &*app.palette;
    let open = app.right_sidebar_open();
    let hovered = app.pointer.hover == Hover::RightSidebarButton;
    let clip = if open {
        app.layout.window
    } else {
        app.layout.top_bar
    };
    draw_button(frame, p, button, clip, hovered, open);
    let color = if open {
        p.accent
    } else if hovered {
        p.text
    } else {
        p.text_muted
    };
    icons::right_sidebar(frame, center(button), open, color, button.intersect(clip));
}

/// 绘制独立右侧边栏卡片与其中的插件视图。
pub(in crate::view) fn draw_right_sidebar(app: &mut App, frame: &mut Frame<'_>) {
    let area = app.layout.right_sidebar;
    if area.w <= 0.0 || area.h <= 0.0 {
        return;
    }
    let p = &*app.palette;

    // 标题行与左侧栏第二行对齐。
    let header = Rect::new(area.x, TOP_BAR_END, area.w, SIDEBAR_HEADER);
    let view_id = app.active_plugin_view_id();
    let title = view_id
        .and_then(|id| app.plugins.views().iter().find(|v| v.id == id))
        .map_or("插件视图", |v| v.title.as_str());

    ui_text(
        frame,
        app,
        header.x + 14.0,
        header,
        title,
        p.text,
        header,
    );
    frame.rect(
        Rect::new(area.x + 12.0, header.bottom() - 1.0, (area.w - 24.0).max(0.0), 1.0),
        p.border,
    );

    let body = Rect::new(
        area.x,
        header.bottom(),
        area.w,
        (area.bottom() - header.bottom()).max(0.0),
    );
    let Some(view_id) = view_id else {
        let span = Rect::new(area.x, TOP_BAR_END, area.w, (area.bottom() - TOP_BAR_END).max(0.0));
        draw_empty_state(app, frame, (body, span), "暂无插件视图", None);
        return;
    };

    draw_plugin_view(app, frame, view_id, body);
}

/// 使用保留式 [`PluginViewCache`] 渲染插件视图；数据与视口未变时直接重放缓存图元。
fn draw_plugin_view(app: &mut App, frame: &mut Frame<'_>, view_id: PluginViewId, bounds: Rect) {
    if bounds.w <= 0.0 || bounds.h <= 0.0 {
        return;
    }

    let needs_tree = app
        .plugin_view_caches
        .get(&view_id)
        .is_none_or(|c| c.dirty || c.tree.is_none());

    if needs_tree {
        let bridge = app.host_bridge();
        match app.plugins.render_view_if_dirty(view_id, &bridge) {
            Ok(Some(tree)) => {
                let cache = app.plugin_view_caches.entry(view_id).or_default();
                cache.tree = Some(tree);
                cache.tree_gen = cache.tree_gen.saturating_add(1);
                cache.dirty = false;
            }
            Ok(None) => {
                if let Some(cache) = app.plugin_view_caches.get_mut(&view_id) {
                    cache.dirty = false;
                }
            }
            Err(err) => {
                let span = bounds;
                draw_empty_state(app, frame, (bounds, span), "视图渲染失败", Some(&err.to_string()));
                app.drain_plugin_commands();
                return;
            }
        }
        app.drain_plugin_commands();
    }

    let palette_gen = std::ptr::from_ref(&*app.palette) as usize as u64;
    let font_gen =
        u64::from(app.fonts.ui.to_bits()) | (u64::from(app.fonts.ui_small.to_bits()) << 32);
    let scroll_y = app.right_sidebar.scroll;

    let mut cache = app.plugin_view_caches.remove(&view_id).unwrap_or_default();
    let Some(tree) = cache.tree.as_ref() else {
        app.plugin_view_caches.insert(view_id, cache);
        return;
    };

    let key = LayoutKey {
        tree_gen: cache.tree_gen,
        x: bounds.x,
        y: bounds.y,
        w: bounds.w,
        h: bounds.h,
        scroll_y,
        palette_gen,
        font_gen,
    };

    let rebuild_layout = cache
        .layout
        .as_ref()
        .is_none_or(|cached| cached.key != key);

    if rebuild_layout {
        let mut builder = LayoutBuilder::new(app, frame, bounds, scroll_y);
        builder.layout_node(&tree.root, bounds);
        cache.layout = Some(CachedViewLayout {
            key,
            draw_ops: builder.draw_ops,
            hits: builder.hits,
        });
    }

    if let Some(cached) = &cache.layout {
        frame.within(bounds, |frame| {
            for op in &cached.draw_ops {
                match op {
                    DrawOp::Rect { rect, color } => frame.rect(*rect, *color),
                    DrawOp::Rounded {
                        rect,
                        color,
                        radius,
                    } => frame.rounded(*rect, *radius, *color),
                    DrawOp::Text {
                        x,
                        y,
                        size,
                        text,
                        color,
                        clip,
                    } => {
                        frame.text(Font::ui(*size), (*x, *y), text, *color, *clip);
                    }
                }
            }
        });
        app.hits.plugin.reserve(cached.hits.len());
        for (rect, node_id, payload) in &cached.hits {
            let clipped = rect.intersect(bounds);
            if clipped.w > 0.0 && clipped.h > 0.0 {
                app.hits
                    .plugin
                    .push((clipped, view_id, *node_id, payload.clone()));
            }
        }
    }
    app.plugin_view_caches.insert(view_id, cache);
}

struct LayoutBuilder<'a, 'f> {
    app: &'a App,
    frame: &'a mut Frame<'f>,
    bounds: Rect,
    scroll_y: f32,
    draw_ops: Vec<DrawOp>,
    hits: Vec<(Rect, UiNodeId, String)>,
}

impl<'a, 'f> LayoutBuilder<'a, 'f> {
    fn new(app: &'a App, frame: &'a mut Frame<'f>, bounds: Rect, scroll_y: f32) -> Self {
        Self {
            app,
            frame,
            bounds,
            scroll_y,
            draw_ops: Vec::new(),
            hits: Vec::new(),
        }
    }

    fn tone_color(&self, tone: Tone) -> Color {
        let p = &*self.app.palette;
        match tone {
            Tone::Default => p.text,
            Tone::Muted => p.text_muted,
            Tone::Accent => p.accent,
            Tone::AccentFill => p.accent_fill,
            Tone::Success => p.git_added,
            Tone::Warning => p.warning,
            Tone::Danger => p.error,
        }
    }

    fn measure_node_height(&mut self, node: &UiNode, avail_w: f32) -> f32 {
        match node {
            UiNode::VStack {
                gap,
                padding,
                children,
                ..
            } => {
                let inner_w = (avail_w - padding * 2.0).max(0.0);
                let mut h = padding * 2.0;
                for (i, child) in children.iter().enumerate() {
                    if i > 0 {
                        h += *gap;
                    }
                    h += self.measure_node_height(child, inner_w);
                }
                h
            }
            UiNode::HStack { children, .. } => {
                let mut max_h = 0.0_f32;
                for child in children {
                    let ch = match child {
                        UiNode::Button { .. } => 24.0,
                        UiNode::Label { small, .. } => {
                            if *small {
                                18.0
                            } else {
                                22.0
                            }
                        }
                        UiNode::Spacer | UiNode::Divider => 1.0,
                        other => self.measure_node_height(other, avail_w),
                    };
                    max_h = max_h.max(ch);
                }
                max_h.max(22.0)
            }
            UiNode::Label { small, .. } => {
                if *small {
                    18.0
                } else {
                    22.0
                }
            }
            UiNode::Button { .. } => 24.0,
            UiNode::Divider => 9.0,
            UiNode::Spacer => 8.0,
            UiNode::ScrollList { items, .. } => {
                let mut h = 0.0_f32;
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        h += 4.0;
                    }
                    h += self.measure_node_height(item, avail_w);
                }
                h
            }
            UiNode::Grid {
                columns,
                gap,
                cells,
                ..
            } => {
                let cols = (*columns).max(1);
                let rows = cells.len().div_ceil(cols);
                let cell_h = 34.0;
                if rows == 0 {
                    0.0
                } else {
                    rows as f32 * cell_h + (rows - 1) as f32 * *gap
                }
            }
        }
    }

    fn layout_node(&mut self, node: &UiNode, rect: Rect) -> f32 {
        match node {
            UiNode::VStack {
                gap,
                padding,
                children,
                ..
            } => {
                let inner = rect.inset(*padding, *padding);
                let mut y = inner.y;
                for (i, child) in children.iter().enumerate() {
                    if i > 0 {
                        y += *gap;
                    }
                    let ch = self.measure_node_height(child, inner.w);
                    let child_rect = Rect::new(inner.x, y, inner.w, ch);
                    let used = self.layout_node(child, child_rect);
                    y += used;
                }
                (y - rect.y + *padding).max(0.0)
            }
            UiNode::HStack {
                gap,
                align,
                children,
                ..
            } => self.layout_hstack(rect, *gap, *align, children),
            UiNode::Label {
                text,
                tone,
                small,
                ..
            } => {
                let size = if *small {
                    self.app.fonts.ui_small
                } else {
                    self.app.fonts.ui
                };
                let color = self.tone_color(*tone);
                let baseline = ui_baseline(self.app, rect, size);
                self.draw_ops.push(DrawOp::Text {
                    x: rect.x,
                    y: baseline,
                    size,
                    text: text.clone(),
                    color,
                    clip: rect.intersect(self.bounds),
                });
                rect.h
            }
            UiNode::Button {
                id,
                label,
                tone,
                active,
                action_payload,
            } => {
                self.layout_button(rect, *id, label, *tone, *active, action_payload);
                rect.h
            }
            UiNode::Divider => {
                let line = Rect::new(rect.x, (rect.y + rect.h / 2.0).round(), rect.w, 1.0);
                self.draw_ops.push(DrawOp::Rect {
                    rect: line,
                    color: self.app.palette.border,
                });
                rect.h
            }
            UiNode::Spacer => rect.h,
            UiNode::ScrollList { items, .. } => {
                let mut y = rect.y - self.scroll_y;
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        y += 4.0;
                    }
                    let ih = self.measure_node_height(item, rect.w);
                    let item_rect = Rect::new(rect.x, y, rect.w, ih);
                    self.layout_node(item, item_rect);
                    y += ih;
                }
                rect.h
            }
            UiNode::Grid {
                columns,
                gap,
                cells,
                ..
            } => self.layout_grid(rect, *columns, *gap, cells),
        }
    }

    fn layout_hstack(&mut self, rect: Rect, gap: f32, align: Align, children: &[UiNode]) -> f32 {
        if children.is_empty() {
            return rect.h;
        }
        let mut spacer_count = 0usize;
        let mut fixed_w = 0.0_f32;
        let mut widths = Vec::with_capacity(children.len());

        for child in children {
            let w = match child {
                UiNode::Spacer => {
                    spacer_count += 1;
                    0.0
                }
                UiNode::Label { text, small, .. } => {
                    let size = if *small {
                        self.app.fonts.ui_small
                    } else {
                        self.app.fonts.ui
                    };
                    self.frame.measure(Font::ui(size), text)
                }
                UiNode::Button { label, .. } => {
                    (self.frame.measure(Font::ui(self.app.fonts.ui_small), label) + 16.0)
                        .max(26.0)
                }
                _ => 24.0,
            };
            fixed_w += w;
            widths.push(w);
        }

        let total_gap = gap * children.len().saturating_sub(1) as f32;
        let spacer_w = if spacer_count > 0 {
            ((rect.w - fixed_w - total_gap) / spacer_count as f32).max(0.0)
        } else {
            0.0
        };

        let mut x = rect.x;
        for (i, child) in children.iter().enumerate() {
            if i > 0 {
                x += gap;
            }
            let w = if matches!(child, UiNode::Spacer) {
                spacer_w
            } else {
                widths.get(i).copied().unwrap_or(0.0)
            };
            let ch = self.measure_node_height(child, w).min(rect.h);
            let cy = match align {
                Align::Start => rect.y,
                Align::Center => rect.y + (rect.h - ch) / 2.0,
                Align::End => rect.bottom() - ch,
            };
            let child_rect = Rect::new(x, cy, w, ch);
            self.layout_node(child, child_rect);
            x += w;
        }
        rect.h
    }

    fn layout_button(
        &mut self,
        rect: Rect,
        id: UiNodeId,
        label: &str,
        tone: Tone,
        active: bool,
        payload: &str,
    ) {
        let p = &*self.app.palette;
        let bg = if active || tone == Tone::AccentFill {
            p.accent_fill
        } else {
            p.group_bg
        };
        let fg = if active || tone == Tone::AccentFill {
            p.text_on_accent
        } else {
            self.tone_color(tone)
        };
        self.draw_ops.push(DrawOp::Rounded {
            rect,
            color: bg,
            radius: RADIUS_ROW,
        });
        let size = self.app.fonts.ui_small;
        let tw = self.frame.measure(Font::ui(size), label);
        let tx = rect.x + ((rect.w - tw) / 2.0).max(4.0);
        let ty = ui_baseline(self.app, rect, size);
        self.draw_ops.push(DrawOp::Text {
            x: tx,
            y: ty,
            size,
            text: label.to_owned(),
            color: fg,
            clip: rect.intersect(self.bounds),
        });
        self.hits.push((rect, id, payload.to_owned()));
    }

    fn layout_grid(
        &mut self,
        rect: Rect,
        columns: usize,
        gap: f32,
        cells: &[GridCell],
    ) -> f32 {
        let cols = columns.max(1);
        let total_gap = gap * (cols - 1) as f32;
        let cell_w = ((rect.w - total_gap) / cols as f32).max(12.0);
        let cell_h = 34.0_f32;
        let p = &*self.app.palette;

        for (idx, cell) in cells.iter().enumerate() {
            let row = idx / cols;
            let col = idx % cols;
            let cx = rect.x + col as f32 * (cell_w + gap);
            let cy = rect.y + row as f32 * (cell_h + gap);
            let cell_rect = Rect::new(cx, cy, cell_w, cell_h);

            if cell.highlight {
                let bg = if cell.tone == Tone::AccentFill {
                    p.accent_fill
                } else {
                    p.selected
                };
                self.draw_ops.push(DrawOp::Rounded {
                    rect: cell_rect,
                    color: bg,
                    radius: RADIUS_ROW,
                });
            }

            let fg = if cell.highlight && cell.tone == Tone::AccentFill {
                p.text_on_accent
            } else if cell.muted {
                p.text_dim
            } else {
                self.tone_color(cell.tone)
            };

            let label_row = if cell.sub_label.is_some() {
                Rect::new(cell_rect.x, cell_rect.y + 2.0, cell_rect.w, 16.0)
            } else {
                Rect::new(cell_rect.x, cell_rect.y, cell_rect.w, cell_rect.h - 6.0)
            };
            let size = self.app.fonts.ui_small;
            let tw = self.frame.measure(Font::ui(size), &cell.label);
            let tx = cell_rect.x + ((cell_rect.w - tw) / 2.0).max(1.0);
            let ty = ui_baseline(self.app, label_row, size);
            self.draw_ops.push(DrawOp::Text {
                x: tx,
                y: ty,
                size,
                text: cell.label.clone(),
                color: fg,
                clip: cell_rect.intersect(self.bounds),
            });

            if let Some(sub) = &cell.sub_label {
                let sub_row = Rect::new(cell_rect.x, cell_rect.y + 16.0, cell_rect.w, 12.0);
                let sub_size = (size - 2.0).max(9.0);
                let sw = self.frame.measure(Font::ui(sub_size), sub);
                let sx = cell_rect.x + ((cell_rect.w - sw) / 2.0).max(1.0);
                let sy = ui_baseline(self.app, sub_row, sub_size);
                self.draw_ops.push(DrawOp::Text {
                    x: sx,
                    y: sy,
                    size: sub_size,
                    text: sub.clone(),
                    color: if cell.muted { p.text_dim } else { p.text_muted },
                    clip: cell_rect.intersect(self.bounds),
                });
            }

            if cell.dot_count > 0 {
                let count = usize::from(cell.dot_count.min(3));
                let dot_r = 3.0_f32;
                let dot_gap = 2.5_f32;
                let total_w = count as f32 * dot_r + count.saturating_sub(1) as f32 * dot_gap;
                let start_x = cell_rect.x + (cell_rect.w - total_w) / 2.0;
                let dot_y = cell_rect.bottom() - 5.0;
                let dot_color = if cell.highlight && cell.tone == Tone::AccentFill {
                    p.text_on_accent
                } else {
                    p.accent
                };
                for d in 0..count {
                    let dx = start_x + d as f32 * (dot_r + dot_gap);
                    self.draw_ops.push(DrawOp::Rounded {
                        rect: Rect::new(dx, dot_y, dot_r, dot_r),
                        color: dot_color,
                        radius: dot_r / 2.0,
                    });
                }
            }

            if let Some(payload) = &cell.action_payload {
                self.hits.push((cell_rect, cell.id, payload.clone()));
            }
        }

        let rows = cells.len().div_ceil(cols);
        if rows == 0 {
            0.0
        } else {
            rows as f32 * cell_h + (rows - 1) as f32 * gap
        }
    }
}
