//! The interactive Graph view: force-directed note graph with pan, zoom,
//! node dragging, filters, local graph mode and click-to-open.

use std::path::PathBuf;

use egui::{
    Color32, CornerRadius, CursorIcon, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};

use crate::dither::{self, Icon, Textures};
use crate::graph::{GraphFilter, GraphParams, build_graph};
use crate::settings::Settings;
use crate::theme::Palette;
use crate::util;
use crate::widgets;
use crate::workspace::GraphTabState;

#[derive(Clone, Debug)]
pub enum GraphAction {
    OpenPath { rel: PathBuf, new_tab: bool },
    Toast(String),
}

fn world_to_screen(rect: Rect, tab: &GraphTabState, world: Vec2) -> Pos2 {
    rect.center() + tab.pan + world * tab.zoom
}

fn screen_to_world(rect: Rect, tab: &GraphTabState, screen: Pos2) -> Vec2 {
    (screen - rect.center() - tab.pan) / tab.zoom.max(0.0001)
}

fn fit_view(rect: Rect, tab: &mut GraphTabState) {
    let (min, max) = tab.sim.bounds();
    if !min.x.is_finite() || !max.x.is_finite() {
        tab.pan = Vec2::ZERO;
        tab.zoom = 1.0;
        tab.fitted = true;
        tab.needs_fit = false;
        return;
    }
    let center = (min + max) * 0.5;
    let extent = (max - min).max(vec2(200.0, 140.0));
    let sx = rect.width() / (extent.x + 180.0);
    let sy = rect.height() / (extent.y + 180.0);
    tab.zoom = sx.min(sy).clamp(0.05, 2.5);
    tab.pan = -center * tab.zoom;
    tab.fitted = true;
    tab.needs_fit = false;
}

pub fn show_graph(
    ui: &mut Ui,
    tab: &mut GraphTabState,
    vault: &crate::vault::Vault,
    settings: &Settings,
    p: &Palette,
    textures: &Textures,
    time: f64,
) -> Vec<GraphAction> {
    let mut actions: Vec<GraphAction> = Vec::new();

    // Local graphs need a center note.
    if tab.local && tab.center.is_none() {
        let rect = ui.available_rect_before_wrap();
        ui.painter().rect_filled(rect, CornerRadius::ZERO, p.bg);
        textures.paint_grain(ui.painter(), rect, p, 2.0);
        ui.allocate_rect(rect, Sense::hover());
        ui.vertical_centered(|ui| {
            ui.add_space(rect.height() * 0.35);
            ui.add(egui::Label::new(widgets::pxb("LOCAL GRAPH", 22.0, p.gold)));
            ui.add_space(6.0);
            ui.add(egui::Label::new(widgets::body(
                "Open a note, then run “Open local graph” (Ctrl+Shift+G) to see its neighbourhood.",
                14.0,
                p.text_dim,
            )));
        });
        return actions;
    }

    // Build/refresh the graph data when the vault or filter changed.
    let filter = GraphFilter {
        query: tab.filter_text.clone(),
        show_orphans: tab.show_orphans,
        show_attachments: tab.show_attachments,
        local: if tab.local {
            tab.center.clone().map(|c| (c, tab.local_depth))
        } else {
            None
        },
        show_tags: false,
    };
    let data = build_graph(vault, &filter, tab.center.as_ref());
    let signature = data.signature();
    let params = GraphParams::from_settings(&settings.graph);
    let params_changed = (tab.sim.params.link_force - params.link_force).abs() > 1e-4
        || (tab.sim.params.repel_force - params.repel_force).abs() > 1e-4
        || (tab.sim.params.center_force - params.center_force).abs() > 1e-4;
    if tab.sim.signature != signature || tab.sim.data.nodes.len() != data.nodes.len() && data.nodes.is_empty() {
        tab.sim.set_data(data, params);
        tab.needs_fit = !tab.fitted;
    } else if params_changed {
        tab.sim.params = params;
        tab.sim.reheat();
    } else {
        tab.sim.data = data;
    }

    // Run the simulation and ask for repaints while it is warm.
    if tab.sim.step() {
        ui.ctx().request_repaint();
    }

    let rect = ui.available_rect_before_wrap();
    let response = ui.allocate_rect(rect, Sense::click_and_drag());
    if tab.needs_fit || !tab.fitted {
        fit_view(rect, tab);
    }

    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::ZERO, p.bg);
    textures.paint_grain(&painter, rect, p, 2.0);

    // Dithered world grid dots.
    let grid_step = 64.0f32;
    let world_min = screen_to_world(rect, tab, rect.left_top());
    let world_max = screen_to_world(rect, tab, rect.right_bottom());
    let gx0 = (world_min.x / grid_step).floor() as i32;
    let gx1 = (world_max.x / grid_step).ceil() as i32;
    let gy0 = (world_min.y / grid_step).floor() as i32;
    let gy1 = (world_max.y / grid_step).ceil() as i32;
    if (gx1 - gx0) * (gy1 - gy0) < 4000 {
        for gy in gy0..=gy1 {
            for gx in gx0..=gx1 {
                let wp = vec2(gx as f32 * grid_step, gy as f32 * grid_step);
                let sp = world_to_screen(rect, tab, wp);
                if rect.contains(sp) {
                    let size = if (gx + gy).rem_euclid(2) == 0 { 2.0 } else { 1.0 };
                    painter.rect_filled(
                        Rect::from_min_size(sp, Vec2::splat(size)),
                        CornerRadius::ZERO,
                        p.border,
                    );
                }
            }
        }
    }

    let pointer = ui.ctx().pointer_latest_pos().filter(|pos| rect.contains(*pos));
    let hovered = pointer.and_then(|pos| {
        let world = screen_to_world(rect, tab, pos);
        tab.sim
            .node_at(world, 16.0 / tab.zoom.max(0.2))
            .map(|idx| (idx, pos, world))
    });

    // Scroll zoom around the pointer.
    if response.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        let pinch = ui.input(|i| i.zoom_delta());
        let mut factor = pinch;
        if scroll.abs() > 0.01 && pinch == 1.0 {
            factor *= (scroll * 0.0022).exp();
        }
        if (factor - 1.0).abs() > 1e-4 {
            if let Some(pos) = pointer {
                let before = screen_to_world(rect, tab, pos);
                tab.zoom = (tab.zoom * factor).clamp(0.04, 4.0);
                let after = screen_to_world(rect, tab, pos);
                tab.pan += (after - before) * tab.zoom;
            } else {
                tab.zoom = (tab.zoom * factor).clamp(0.04, 4.0);
            }
        }
    }

    // Drag: node under pointer or pan background.
    if response.drag_started() {
        if let Some((idx, _, world)) = hovered {
            let rel = tab.sim.data.nodes[idx].rel.clone();
            tab.sim.pinned.insert(rel.clone());
            tab.drag_node = Some(rel);
            tab.sim.pos.insert(tab.sim.data.nodes[idx].rel.clone(), world);
            tab.sim.vel.insert(tab.sim.data.nodes[idx].rel.clone(), Vec2::ZERO);
        } else {
            tab.panning = true;
        }
    }
    if response.dragged() {
        let delta = response.drag_delta();
        if let Some(rel) = tab.drag_node.clone() {
            if delta.length_sq() > 0.0 {
                if let Some(pos) = tab.sim.pos.get_mut(&rel) {
                    *pos += delta / tab.zoom.max(0.05);
                }
                if let Some(vel) = tab.sim.vel.get_mut(&rel) {
                    *vel = Vec2::ZERO;
                }
            }
        } else if tab.panning {
            tab.pan += delta;
        }
    }
    if response.drag_stopped() {
        if let Some(rel) = tab.drag_node.take() {
            tab.sim.pinned.remove(&rel);
            tab.sim.reheat();
        }
        tab.panning = false;
    }

    let active_idx = tab
        .sim
        .data
        .index
        .get(tab.center.as_ref().unwrap_or(&PathBuf::new()))
        .copied();
    let hovered_idx = hovered.map(|(i, _, _)| i);

    // Edges.
    for &(a, b) in &tab.sim.data.edges {
        let na = &tab.sim.data.nodes[a];
        let nb = &tab.sim.data.nodes[b];
        let (Some(pa), Some(pb)) = (tab.sim.pos.get(&na.rel), tab.sim.pos.get(&nb.rel)) else {
            continue;
        };
        let sa = world_to_screen(rect, tab, *pa);
        let sb = world_to_screen(rect, tab, *pb);
        let hot = Some(a) == hovered_idx
            || Some(b) == hovered_idx
            || Some(a) == active_idx
            || Some(b) == active_idx;
        let color = if hot { p.gold } else { p.blood };
        let stroke = Stroke::new(if hot { 1.8 } else { 1.1 }, color);
        painter.line_segment([sa, sb], stroke);
        if tab.show_arrows && (sa - sb).length() > 24.0 {
            let dir = (sb - sa).normalized();
            let perp = vec2(-dir.y, dir.x);
            let tip = sa + (sb - sa) * 0.62;
            let size = 5.0 + tab.zoom.min(2.0);
            painter.line_segment([tip, tip - dir * size + perp * size * 0.5], stroke);
            painter.line_segment([tip, tip - dir * size - perp * size * 0.5], stroke);
        }
    }

    // Nodes.
    let node_scale = settings.graph.node_size.clamp(0.4, 2.2);
    let show_labels = tab.show_labels && (tab.zoom >= 0.55 || tab.sim.data.nodes.len() <= 80);
    for (i, node) in tab.sim.data.nodes.iter().enumerate() {
        let Some(pos) = tab.sim.pos.get(&node.rel) else { continue };
        let sp = world_to_screen(rect, tab, *pos);
        if !rect.expand(40.0).contains(sp) {
            continue;
        }
        let base = (4.2 + (node.degree as f32).sqrt() * 2.0).min(13.0) * node_scale;
        let size = (base * tab.zoom.sqrt().clamp(0.7, 1.8)).max(3.5);
        let half = size * 0.5;
        let node_rect = Rect::from_center_size(sp, Vec2::splat(size));
        let is_active = Some(i) == active_idx || node.is_active;
        let is_hovered = Some(i) == hovered_idx;
        let fill = if is_active {
            p.gold
        } else if is_hovered {
            p.gold
        } else if node.kind == crate::vault::FileKind::Markdown {
            p.ember
        } else {
            p.flame
        };
        // Dithered halo for the active/local center node.
        if is_active {
            painter.rect_stroke(
                Rect::from_center_size(sp, Vec2::splat(size + 8.0)),
                CornerRadius::ZERO,
                Stroke::new(1.0, p.ember),
                StrokeKind::Outside,
            );
        }
        painter.rect_filled(node_rect.expand(1.5), CornerRadius::ZERO, p.blood);
        painter.rect_filled(node_rect, CornerRadius::ZERO, fill);
        if is_hovered || is_active {
            painter.rect_stroke(
                node_rect.expand(3.0),
                CornerRadius::ZERO,
                Stroke::new(1.0, p.border_hot),
                StrokeKind::Outside,
            );
        }
        if show_labels || is_hovered || is_active {
            let label = truncate_label(&node.title, 28);
            let font_size = (10.5 + tab.zoom.log2().clamp(-1.0, 1.0) * 2.0).clamp(9.0, 14.0);
            let galley = ui.fonts_mut(|f| {
                f.layout_no_wrap(
                    label,
                    crate::theme::pixel(font_size),
                    if is_active { p.gold } else if is_hovered { p.text } else { p.text_dim },
                )
            });
            let text_pos = pos2(sp.x - galley.size().x * 0.5, sp.y + half + 5.0);
            let bg_rect = Rect::from_min_size(text_pos, galley.size()).expand(2.0);
            painter.rect_filled(bg_rect, CornerRadius::ZERO, Color32::from_black_alpha(160));
            painter.galley(text_pos, galley, Color32::WHITE);
            let _ = half;
        }
    }

    // Interaction: hover cursor, click to open, double click to focus local.
    if let Some((idx, pos, _)) = hovered {
        ui.ctx().set_cursor_icon(if response.dragged() {
            CursorIcon::Grabbing
        } else {
            CursorIcon::PointingHand
        });
        let node = &tab.sim.data.nodes[idx];
        let tip = format!(
            "{}  ·  {} link{}  ·  click to open, drag to move",
            util::rel_display(&node.rel),
            node.degree,
            if node.degree == 1 { "" } else { "s" }
        );
        let _ = pos;
        if response.clicked() {
            let new_tab = ui.input(|i| i.modifiers.command);
            actions.push(GraphAction::OpenPath {
                rel: node.rel.clone(),
                new_tab,
            });
        }
        response.clone().on_hover_text(tip);
    } else if response.hovered() {
        ui.ctx().set_cursor_icon(if response.dragged() {
            CursorIcon::Grabbing
        } else {
            CursorIcon::Default
        });
    }
    if response.double_clicked() {
        if let Some((idx, _, _)) = hovered {
            let rel = tab.sim.data.nodes[idx].rel.clone();
            tab.center = Some(rel.clone());
            tab.local = true;
            tab.needs_fit = true;
            tab.fitted = false;
            actions.push(GraphAction::Toast(format!(
                "Local graph centered on {}",
                rel.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
            )));
        }
    }

    // --- Floating controls -------------------------------------------------
    let controls_pos = pos2(rect.left() + 12.0, rect.top() + 12.0);
    let mut toggle_controls = false;
    let mut fit_clicked = false;
    let mut zoom_factor = 1.0f32;
    let mut reheat = false;
    egui::Area::new(egui::Id::new(("ruby-graph-controls", ui.id())))
        .order(egui::Order::Middle)
        .fixed_pos(controls_pos)
        .show(ui.ctx(), |ui| {
            egui::Frame::NONE
                .fill(p.panel)
                .stroke(Stroke::new(1.0, p.border))
                .inner_margin(egui::Margin::same(8))
                .corner_radius(CornerRadius::ZERO)
                .show(ui, |ui| {
                    ui.set_width(240.0);
                    ui.horizontal(|ui| {
                        if widgets::icon_button(ui, p, Icon::Filter, 13.0, tab.show_controls, "Toggle graph controls").clicked() {
                            toggle_controls = true;
                        }
                        ui.add(egui::Label::new(widgets::px(
                            if tab.local { "LOCAL GRAPH" } else { "GRAPH" },
                            11.0,
                            p.gold,
                        )));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add(egui::Label::new(widgets::mono(
                                format!("{} nodes · {} edges", tab.sim.data.nodes.len(), tab.sim.data.edges.len()),
                                10.5,
                                p.text_faint,
                            )));
                        });
                    });
                    if tab.show_controls {
                        ui.add_space(4.0);
                        widgets::text_input(ui, p, &mut tab.filter_text, "Search notes…", 220.0);
                        ui.add_space(2.0);
                        ui.horizontal_wrapped(|ui| {
                            widgets::toggle(ui, p, &mut tab.show_orphans, "Orphans");
                            widgets::toggle(ui, p, &mut tab.show_attachments, "Attachments");
                        });
                        ui.horizontal_wrapped(|ui| {
                            widgets::toggle(ui, p, &mut tab.show_arrows, "Arrows");
                            widgets::toggle(ui, p, &mut tab.show_labels, "Labels");
                        });
                        if tab.local {
                            ui.horizontal(|ui| {
                                ui.add(egui::Label::new(widgets::mono("Depth", 11.0, p.text_dim)));
                                let mut depth = tab.local_depth as i32;
                                if ui.add(egui::Slider::new(&mut depth, 1..=5).show_value(false)).changed() {
                                    tab.local_depth = depth.clamp(1, 5) as u32;
                                    tab.needs_fit = true;
                                }
                                ui.add(egui::Label::new(widgets::mono(format!("{}", tab.local_depth), 11.0, p.gold)));
                            });
                        }
                        ui.add_space(2.0);
                        ui.horizontal(|ui| {
                            if widgets::button(ui, p, "−", false).clicked() {
                                zoom_factor = 0.8;
                            }
                            if widgets::button(ui, p, "+", false).clicked() {
                                zoom_factor = 1.25;
                            }
                            if widgets::button(ui, p, "FIT", false).clicked() {
                                fit_clicked = true;
                            }
                            if widgets::button(ui, p, "REHEAT", false).clicked() {
                                reheat = true;
                            }
                        });
                    }
                });
        });
    if toggle_controls {
        tab.show_controls = !tab.show_controls;
    }
    if fit_clicked {
        tab.needs_fit = true;
        tab.fitted = false;
    }
    if reheat {
        tab.sim.reheat();
    }
    if zoom_factor != 1.0 {
        tab.zoom = (tab.zoom * zoom_factor).clamp(0.04, 4.0);
    }

    // Key hints in the corner.
    painter.text(
        pos2(rect.right() - 12.0, rect.bottom() - 10.0),
        egui::Align2::RIGHT_BOTTOM,
        "scroll zoom · drag pan/move · click open · double-click focus",
        crate::theme::mono(10.5),
        p.text_faint,
    );
    let _ = (time, dither::Icon::Graph);
    actions
}

fn truncate_label(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_owned()
    } else {
        let mut s: String = text.chars().take(max.saturating_sub(1)).collect();
        s.push('…');
        s
    }
}
