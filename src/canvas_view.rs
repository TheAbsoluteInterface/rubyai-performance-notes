//! Interactive Obsidian Canvas view: pannable/zoomable canvas of text,
//! file, link and group cards connected by bezier edges.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::text::{ByteIndex, LayoutJob, TextFormat};
use egui::{
    Align2, Color32, CornerRadius, FontId, Frame, Galley, Id, Layout, Margin, Pos2,
    Rect, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, Vec2, pos2, vec2,
};

use crate::canvas::{
    self, CanvasDoc, CanvasNode, SIDES, opposite_side, paint_color, side_vector,
};
use crate::dither::{self, Icon, Textures};
use crate::markdown::{self, Block, BuildOpts};
use crate::reader::ImageCache;
use crate::settings::Settings;
use crate::theme::{self, Palette};
use crate::util;
use crate::vault::{FileKind, LinkResolution, Vault};
use crate::widgets;
use crate::workspace::{CanvasDrag, CanvasTabState};

pub struct CanvasCtx<'a> {
    pub palette: &'a Palette,
    pub vault: &'a Vault,
    pub settings: &'a Settings,
    pub textures: &'a Textures,
    pub image_cache: &'a mut ImageCache,
    pub time: f64,
    pub active_note: Option<PathBuf>,
}

#[derive(Clone, Debug)]
pub enum CanvasAction {
    OpenPath { rel: PathBuf, new_tab: bool },
    OpenUrl(String),
    Toast(String),
}

fn to_screen(rect: Rect, tab: &CanvasTabState, world: Vec2) -> Pos2 {
    rect.min + tab.pan + world * tab.zoom
}

fn to_world(rect: Rect, tab: &CanvasTabState, screen: Pos2) -> Vec2 {
    (screen - rect.min - tab.pan) / tab.zoom.max(0.01)
}

fn node_world_rect(n: &CanvasNode) -> Rect {
    Rect::from_min_size(pos2(n.x, n.y), vec2(n.width, n.height))
}

fn node_screen_rect(rect: Rect, tab: &CanvasTabState, n: &CanvasNode) -> Rect {
    Rect::from_min_max(
        to_screen(rect, tab, pos2(n.x, n.y).to_vec2()),
        to_screen(rect, tab, pos2(n.x + n.width, n.y + n.height).to_vec2()),
    )
}

fn fit_canvas(rect: Rect, tab: &mut CanvasTabState) {
    let (min, max) = tab.doc.bounds();
    if !min.x.is_finite() || !max.x.is_finite() || tab.doc.nodes.is_empty() {
        tab.pan = rect.size() * 0.5 - vec2(120.0, 90.0);
        tab.zoom = 1.0;
        tab.needs_fit = false;
        return;
    }
    let center = (min + max) * 0.5;
    let extent = (max - min).max(vec2(280.0, 180.0));
    let zoom = (rect.width() / (extent.x + 160.0))
        .min(rect.height() / (extent.y + 160.0))
        .clamp(0.12, 1.6);
    tab.zoom = zoom;
    tab.pan = rect.size() * 0.5 - center * zoom;
    tab.needs_fit = false;
}

fn touch(tab: &mut CanvasTabState, time: f64) {
    tab.dirty = true;
    tab.last_edit_secs = time;
}

fn side_anchor(rect: Rect, side: &str) -> Pos2 {
    match side {
        "top" => pos2(rect.center().x, rect.top()),
        "bottom" => pos2(rect.center().x, rect.bottom()),
        "left" => pos2(rect.left(), rect.center().y),
        _ => pos2(rect.right(), rect.center().y),
    }
}

fn sample_edge(from: Pos2, from_side: &str, to: Pos2, to_side: &str) -> Vec<Pos2> {
    let dist = (to - from).length().max(40.0);
    let bend = (dist * 0.38).clamp(30.0, 180.0);
    let p1 = from + side_vector(from_side) * bend;
    let p2 = to + side_vector(to_side) * bend;
    let mut pts = Vec::with_capacity(21);
    for i in 0..=20 {
        let t = i as f32 / 20.0;
        let u = 1.0 - t;
        let x = u * u * u * from.x + 3.0 * u * u * t * p1.x + 3.0 * u * t * t * p2.x + t * t * t * to.x;
        let y = u * u * u * from.y + 3.0 * u * u * t * p1.y + 3.0 * u * t * t * p2.y + t * t * t * to.y;
        pts.push(pos2(x, y));
    }
    pts
}

fn dist_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let len2 = ab.length_sq();
    if len2 <= 0.0001 {
        return (p - a).length();
    }
    let t = ((p - a).dot(ab) / len2).clamp(0.0, 1.0);
    let proj = a + ab * t;
    (p - proj).length()
}

fn hit_node(doc: &CanvasDoc, world: Vec2, selected_group_ok: bool) -> Option<String> {
    // Non-group cards, topmost first.
    for n in doc.nodes.iter().rev() {
        if n.kind == "group" {
            continue;
        }
        if node_world_rect(n).contains(pos2(world.x, world.y)) {
            return Some(n.id.clone());
        }
    }
    // Groups: only their title strip or border band, so cards inside remain
    // clickable.
    for n in doc.nodes.iter().rev() {
        if n.kind != "group" {
            continue;
        }
        let r = node_world_rect(n);
        if !r.contains(pos2(world.x, world.y)) {
            continue;
        }
        let near_top = world.y <= r.top() + 30.0;
        let near_border = (world.x - r.left()).abs() < 12.0
            || (r.right() - world.x).abs() < 12.0
            || (world.y - r.top()).abs() < 12.0
            || (r.bottom() - world.y).abs() < 12.0;
        if near_top || near_border || selected_group_ok {
            return Some(n.id.clone());
        }
    }
    None
}

fn canvas_size(screen: Rect, zoom: f32) -> f32 {
    // Keep handles usable at every zoom.
    (screen.width().min(screen.height()) * 0.04).clamp(7.0, 14.0) * zoom.sqrt().clamp(0.85, 1.4)
}

// handle positions in screen space
fn handle_rects(tab: &CanvasTabState, rect: Rect, node: &CanvasNode) -> Vec<(String, Rect)> {
    let srect = node_screen_rect(rect, tab, node);
    let hs = (canvas_size(srect, tab.zoom) + 3.0).clamp(9.0, 16.0);
    let mut out = Vec::new();
    if node.kind != "group" {
        for side in SIDES {
            let c = side_anchor(srect, side);
            out.push((side.to_owned(), Rect::from_center_size(c, Vec2::splat(hs * 0.8))));
        }
    }
    out
}

fn resize_handle_rect(srect: Rect) -> Rect {
    Rect::from_center_size(srect.right_bottom() - vec2(2.0, 2.0), Vec2::splat(11.0))
}

fn hit_edges(doc: &CanvasDoc, rect: Rect, tab: &CanvasTabState, pointer: Pos2) -> Option<String> {
    let mut best: Option<(f32, String)> = None;
    for edge in &doc.edges {
        let (Some(a), Some(b)) = (doc.node(&edge.from_node), doc.node(&edge.to_node)) else {
            continue;
        };
        let ar = node_screen_rect(rect, tab, a);
        let br = node_screen_rect(rect, tab, b);
        let from = side_anchor(ar, &edge.from_side);
        let to = side_anchor(br, &edge.to_side);
        let pts = sample_edge(from, &edge.from_side, to, &edge.to_side);
        let mut dist = f32::INFINITY;
        for w in pts.windows(2) {
            dist = dist.min(dist_to_segment(pointer, w[0], w[1]));
        }
        if dist < 9.0 && best.as_ref().map(|b| dist < b.0).unwrap_or(true) {
            best = Some((dist, edge.id.clone()));
        }
    }
    best.map(|b| b.1)
}

fn side_towards(world: Vec2, target: &CanvasNode) -> &'static str {
    let center = vec2(target.x + target.width * 0.5, target.y + target.height * 0.5);
    let d = world - center;
    if d.x.abs() > d.y.abs() {
        if d.x < 0.0 { "left" } else { "right" }
    } else if d.y < 0.0 {
        "top"
    } else {
        "bottom"
    }
}

fn append_job(dst: &mut LayoutJob, src: LayoutJob) {
    let offset = dst.text.len();
    dst.text.push_str(&src.text);
    for mut sec in src.sections {
        sec.byte_range = ByteIndex(sec.byte_range.start.0 + offset)
            ..ByteIndex(sec.byte_range.end.0 + offset);
        dst.sections.push(sec);
    }
}

fn append_plain(dst: &mut LayoutJob, text: &str, font: FontId, color: Color32, background: Color32) {
    let mut fmt = TextFormat::simple(font, color);
    fmt.background = background;
    dst.append(text, 0.0, fmt);
}

fn canvas_text_galley(ui: &Ui, text: &str, max_width: f32, p: &Palette, zoom: f32, face: theme::NoteFont) -> Arc<Galley> {
    let scale = zoom.clamp(0.7, 1.35);
    let width = max_width.max(60.0);
    let doc = markdown::parse(text);
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;

    let body_size = 13.0 * scale;
    let mut first = true;
    let push_block = |job: &mut LayoutJob, block: &Block, first: &mut bool| {
        if !*first {
            append_plain(job, "\n", theme::body(body_size * 0.5), p.text, Color32::TRANSPARENT);
        }
        *first = false;
        match block {
            Block::Heading { level, inlines, .. } => {
                let mut opts = BuildOpts::heading(p, *level, width);
                opts.size = (opts.size * 0.62 * scale).max(10.0);
                let built = markdown::build_job(inlines, &opts);
                append_job(job, built.job);
            }
            Block::Paragraph { inlines, .. } => {
                let opts = BuildOpts::body(p, body_size, width, face);
                let built = markdown::build_job(inlines, &opts);
                append_job(job, built.job);
            }
            Block::Code { code, .. } => {
                append_plain(
                    job,
                    code,
                    theme::mono(11.0 * scale),
                    p.gold,
                    p.code_bg,
                );
            }
            Block::Quote { blocks, .. } | Block::Callout { blocks, .. } => {
                for b in blocks.iter().take(3) {
                    if let Block::Paragraph { inlines, .. } = b {
                        let mut opts = BuildOpts::body(p, body_size, width, face);
                        opts.color = p.text_dim;
                        append_job(job, markdown::build_job(inlines, &opts).job);
                        append_plain(job, "\n", theme::body(4.0), p.text, Color32::TRANSPARENT);
                    }
                }
            }
            Block::List { items, .. } => {
                for item in items.iter().take(12) {
                    append_plain(
                        job,
                        if item.task == Some(true) { "[x] " } else if item.task == Some(false) { "[ ] " } else { "• " },
                        theme::bold(body_size),
                        p.ember,
                        Color32::TRANSPARENT,
                    );
                    for b in &item.blocks {
                        if let Block::Paragraph { inlines, .. } = b {
                            let opts = BuildOpts::body(p, body_size, width, face);
                            append_job(job, markdown::build_job(inlines, &opts).job);
                        }
                    }
                    append_plain(job, "\n", theme::body(body_size * 0.5), p.text, Color32::TRANSPARENT);
                }
            }
            Block::Table { headers, rows, .. } => {
                let mut line = String::new();
                for h in headers {
                    line.push_str(&markdown::inlines_plain(h));
                    line.push_str("  ");
                }
                for row in rows.iter().take(10) {
                    line.push('\n');
                    for cell in row {
                        line.push_str(&markdown::inlines_plain(cell));
                        line.push_str("  ");
                    }
                }
                append_plain(job, &line, theme::mono(11.0 * scale), p.text_dim, Color32::TRANSPARENT);
            }
            Block::Rule { .. } => {
                append_plain(job, "────────", theme::mono(11.0 * scale), p.ember, Color32::TRANSPARENT);
            }
            Block::Math { code, .. } => {
                append_plain(job, code, theme::mono(12.0 * scale), p.gold, p.code_bg);
            }
            Block::Html { raw, .. } => {
                append_plain(job, raw, theme::mono(11.0 * scale), p.text_faint, Color32::TRANSPARENT);
            }
        }
    };

    for block in doc.blocks.iter().take(28) {
        push_block(&mut job, block, &mut first);
    }
    if job.text.is_empty() {
        append_plain(
            &mut job,
            "Empty card — double-click to edit",
            face.font(body_size, false),
            p.text_faint,
            Color32::TRANSPARENT,
        );
    }
    if let Some(pairs) = &doc.frontmatter {
        let _ = pairs;
    }
    ui.fonts_mut(|f| f.layout_job(job))
}

fn plain_galley(ui: &Ui, text: &str, _size: f32, color: Color32, width: f32, font: FontId) -> Arc<Galley> {
    let mut job = LayoutJob::default();
    job.wrap.max_width = width.max(40.0);
    let mut fmt = TextFormat::simple(font, color);
    fmt.background = Color32::TRANSPARENT;
    job.append(text, 0.0, fmt);
    ui.fonts_mut(|f| f.layout_job(job))
}

fn paint_image_fit(
    painter: &egui::Painter,
    clip: Rect,
    tex: &egui::TextureHandle,
    natural: [usize; 2],
    area: Rect,
) {
    let nw = natural[0].max(1) as f32;
    let nh = natural[1].max(1) as f32;
    let scale = (area.width() / nw).min(area.height() / nh).max(0.01);
    let size = vec2(nw * scale, nh * scale);
    let dst = Rect::from_center_size(area.center(), size);
    let clipped_painter = painter.with_clip_rect(clip.intersect(area));
    clipped_painter.image(
        tex.id(),
        dst,
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        Color32::WHITE,
    );
}

pub fn show_canvas(
    ui: &mut Ui,
    tab: &mut CanvasTabState,
    ctx: &mut CanvasCtx,
) -> Vec<CanvasAction> {
    let mut actions: Vec<CanvasAction> = Vec::new();
    let p = *ctx.palette;
    let rect = ui.available_rect_before_wrap();
    if rect.width() < 40.0 || rect.height() < 40.0 {
        return actions;
    }
    if tab.needs_fit {
        fit_canvas(rect, tab);
    }
    let bg_resp = ui.allocate_rect(rect, Sense::click_and_drag());
    let pointer = ui.ctx().pointer_latest_pos().filter(|pos| rect.contains(*pos));
    let hover_world = pointer.map(|pos| to_world(rect, tab, pos));

    // Keyboard: delete selection.
    if !ui.ctx().egui_wants_keyboard_input() && tab.editing_text.is_none() {
        if ui.input(|i| i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace)) {
            let mut changed = false;
            if let Some(id) = tab.selected_node.take() {
                tab.doc.remove_node(&id);
                changed = true;
            } else if let Some(id) = tab.selected_edge.take() {
                tab.doc.remove_edge(&id);
                changed = true;
            }
            if changed {
                touch(tab, ctx.time);
            }
        }
    }

    // Hit tests.
    let selected_node_id = tab.selected_node.clone();
    let hovered_resize = selected_node_id.as_ref().and_then(|id| {
        let node = tab.doc.node(id)?;
        let srect = node_screen_rect(rect, tab, node);
        pointer
            .filter(|pos| resize_handle_rect(srect).contains(*pos))
            .map(|_| id.clone())
    });
    let hovered_handle: Option<(String, String)> = selected_node_id.as_ref().and_then(|id| {
        let node = tab.doc.node(id)?;
        pointer.and_then(|pos| {
            handle_rects(tab, rect, node)
                .into_iter()
                .find(|(_, r)| r.contains(pos))
                .map(|(side, _)| (id.clone(), side))
        })
    });
    let hovered_node = hover_world.and_then(|w| hit_node(&tab.doc, w, false));

    // Drags.
    if bg_resp.drag_started() {
        tab.panning = false;
        if let Some((id, side)) = hovered_handle.clone() {
            tab.selected_node = Some(id.clone());
            tab.selected_edge = None;
            tab.drag = Some(CanvasDrag::Connect { from: id, side });
        } else if let Some(id) = hovered_resize.clone() {
            if let Some(n) = tab.doc.node(&id) {
                tab.drag = Some(CanvasDrag::Resize {
                    id,
                    start_size: vec2(n.width, n.height),
                    grab: hover_world.unwrap_or(Vec2::ZERO),
                });
            }
        } else if let Some(id) = hovered_node.clone() {
            if let Some(n) = tab.doc.node(&id) {
                let grab = hover_world.unwrap_or(Vec2::ZERO) - vec2(n.x, n.y);
                tab.selected_node = Some(id.clone());
                tab.selected_edge = None;
                tab.editing_text = None;
                tab.drag = Some(CanvasDrag::Node { id, grab });
            }
        } else {
            tab.panning = true;
        }
    }
    if bg_resp.dragged() {
        let snap = ctx.settings.canvas.snap_to_grid;
        let snap_size = ctx.settings.canvas.snap_size.max(1.0);
        let world = hover_world.unwrap_or(Vec2::ZERO);
        match tab.drag.clone() {
            Some(CanvasDrag::Node { id, grab }) => {
                if let Some(n) = tab.doc.node_mut(&id) {
                    let mut pos = world - grab;
                    if snap {
                        pos = vec2(
                            (pos.x / snap_size).round() * snap_size,
                            (pos.y / snap_size).round() * snap_size,
                        );
                    }
                    n.x = pos.x;
                    n.y = pos.y;
                    touch(tab, ctx.time);
                }
            }
            Some(CanvasDrag::Resize { id, start_size, grab }) => {
                if let Some(n) = tab.doc.node_mut(&id) {
                    let delta = world - grab;
                    let mut size = (start_size + delta).max(vec2(90.0, 60.0));
                    if snap {
                        size = vec2(
                            (size.x / snap_size).round() * snap_size,
                            (size.y / snap_size).round() * snap_size,
                        );
                    }
                    n.width = size.x;
                    n.height = size.y;
                    touch(tab, ctx.time);
                }
            }
            Some(CanvasDrag::Connect { .. }) => {}
            None => {
                if tab.panning {
                    tab.pan += bg_resp.drag_delta();
                }
            }
        }
    }
    if bg_resp.drag_stopped() {
        if let Some(CanvasDrag::Connect { from, side }) = tab.drag.clone() {
            if let Some(world) = hover_world {
                if let Some(to_id) = hit_node(&tab.doc, world, false) {
                    if to_id != from {
                        let to_side = tab
                            .doc
                            .node(&to_id)
                            .map(|n| side_towards(world, n).to_owned())
                            .unwrap_or_else(|| opposite_side(&side).to_owned());
                        let eid = tab.doc.add_edge(&from, &side, &to_id, &to_side);
                        tab.selected_edge = Some(eid);
                        tab.selected_node = None;
                        touch(tab, ctx.time);
                    }
                }
            }
        }
        tab.drag = None;
        tab.panning = false;
    }

    // Clicks and double-clicks.
    if bg_resp.clicked() {
        if let Some(id) = hovered_node.clone() {
            tab.selected_node = Some(id);
            tab.selected_edge = None;
        } else if let Some(pos) = pointer {
            if let Some(eid) = hit_edges(&tab.doc, rect, tab, pos) {
                tab.selected_edge = Some(eid);
                tab.selected_node = None;
            } else {
                let was_editing = tab.editing_text.is_some();
                tab.selected_node = None;
                tab.selected_edge = None;
                if was_editing {
                    tab.editing_text = None;
                }
            }
        }
    }
    if bg_resp.double_clicked() {
        if let Some(id) = hovered_node.clone() {
            let kind = tab.doc.node(&id).map(|n| n.kind.clone()).unwrap_or_default();
            if kind == "file" {
                if let Some(node) = tab.doc.node(&id) {
                    if let Some(file) = &node.file {
                        match ctx.vault.resolve_link(Path::new(""), file) {
                            LinkResolution::Note(rel) | LinkResolution::Asset(rel) => {
                                let new_tab = ui.input(|i| i.modifiers.command);
                                actions.push(CanvasAction::OpenPath { rel, new_tab });
                            }
                            LinkResolution::Unresolved => {
                                tab.editing_text = Some(id.clone());
                            }
                        }
                    }
                }
            } else if kind == "link" {
                if let Some(node) = tab.doc.node(&id) {
                    if let Some(url) = &node.url {
                        if url.starts_with("http://") || url.starts_with("https://") {
                            actions.push(CanvasAction::OpenUrl(url.clone()));
                        } else {
                            tab.editing_text = Some(id.clone());
                        }
                    }
                }
            } else {
                tab.editing_text = Some(id.clone());
            }
        }
    }

    // Scroll zoom around the pointer.
    if bg_resp.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        let pinch = ui.input(|i| i.zoom_delta());
        let mut factor = pinch;
        if scroll.abs() > 0.01 && pinch == 1.0 {
            factor *= (scroll * 0.0022).exp();
        }
        if (factor - 1.0).abs() > 1e-4 {
            if let Some(pos) = pointer {
                let before = to_world(rect, tab, pos);
                tab.zoom = (tab.zoom * factor).clamp(0.08, 3.0);
                let after = to_world(rect, tab, pos);
                tab.pan += (before - after) * tab.zoom;
            } else {
                tab.zoom = (tab.zoom * factor).clamp(0.08, 3.0);
            }
        }
    }

    // -----------------------------------------------------------------------
    // Painting
    // -----------------------------------------------------------------------
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::ZERO, p.bg);
    ctx.textures.paint_grain(&painter, rect, &p, 2.0);

    if ctx.settings.canvas.show_grid && tab.zoom >= 0.28 {
        let step = 40.0f32;
        let wmin = to_world(rect, tab, rect.left_top());
        let wmax = to_world(rect, tab, rect.right_bottom());
        let gx0 = (wmin.x / step).floor() as i32;
        let gx1 = (wmax.x / step).ceil() as i32;
        let gy0 = (wmin.y / step).floor() as i32;
        let gy1 = (wmax.y / step).ceil() as i32;
        if (gx1 - gx0) * (gy1 - gy0) < 6000 {
            for gy in gy0..=gy1 {
                for gx in gx0..=gx1 {
                    let sp = to_screen(rect, tab, vec2(gx as f32 * step, gy as f32 * step));
                    let major = gx.rem_euclid(4) == 0 && gy.rem_euclid(4) == 0;
                    painter.rect_filled(
                        Rect::from_min_size(sp, Vec2::splat(if major { 2.0 } else { 1.0 })),
                        CornerRadius::ZERO,
                        if major { p.border } else { p.blood },
                    );
                }
            }
        }
    }

    // Order: groups behind, then the rest.
    let mut order: Vec<usize> = (0..tab.doc.nodes.len())
        .filter(|&i| tab.doc.nodes[i].kind == "group")
        .collect();
    order.extend((0..tab.doc.nodes.len()).filter(|&i| tab.doc.nodes[i].kind != "group"));

    for idx in order {
        let node = tab.doc.nodes[idx].clone();
        let srect = node_screen_rect(rect, tab, &node);
        if !srect.intersects(rect.expand(30.0)) {
            continue;
        }
        let selected = tab.selected_node.as_deref() == Some(node.id.as_str());
        let hovered = hovered_node.as_deref() == Some(node.id.as_str());
        let accent = paint_color(node.color.as_deref(), &p);
        let has_color = node.color.as_deref().map(|c| !c.trim().is_empty()).unwrap_or(false);

        if node.kind == "group" {
            let fill = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), if selected { 36 } else { 18 });
            painter.rect_filled(srect, CornerRadius::ZERO, fill);
            painter.rect_stroke(
                srect,
                CornerRadius::ZERO,
                Stroke::new(if selected { 2.0 } else { 1.0 }, if selected { p.border_hot } else { accent }),
                StrokeKind::Inside,
            );
            let label = node.label.clone().unwrap_or_else(|| "Group".to_owned());
            let galley = ui.fonts_mut(|f| {
                f.layout_no_wrap(label, theme::pixel(12.0), if selected { p.gold } else { accent })
            });
            let label_pos = pos2(srect.left() + 10.0, srect.top() + 8.0);
            let bg = Rect::from_min_size(label_pos, galley.size()).expand(4.0);
            painter.rect_filled(bg, CornerRadius::ZERO, Color32::from_black_alpha(140));
            painter.galley(label_pos, galley, Color32::WHITE);
            if selected {
                let r = resize_handle_rect(srect);
                painter.rect_filled(r, CornerRadius::ZERO, p.gold);
                painter.rect_stroke(r, CornerRadius::ZERO, Stroke::new(1.0, p.bg), StrokeKind::Inside);
            }
            continue;
        }

        // Card drop shadow, body, border.
        painter.rect_filled(srect.translate(vec2(3.0, 3.0)), CornerRadius::ZERO, p.panel_lo);
        let fill = if selected || hovered { p.panel_hi } else { p.panel };
        painter.rect_filled(srect, CornerRadius::ZERO, fill);
        let border = if selected {
            p.border_hot
        } else if has_color {
            accent
        } else {
            p.border
        };
        painter.rect_stroke(
            srect,
            CornerRadius::ZERO,
            Stroke::new(if selected { 2.0 } else { 1.0 }, border),
            StrokeKind::Inside,
        );
        if has_color {
            painter.rect_filled(
                Rect::from_min_max(srect.left_top(), pos2(srect.left() + 4.0, srect.bottom())),
                CornerRadius::ZERO,
                accent,
            );
        }
        // Pixel corner ticks.
        for corner in [
            srect.left_top(),
            pos2(srect.right() - 4.0, srect.top()),
            pos2(srect.left(), srect.bottom() - 4.0),
            pos2(srect.right() - 4.0, srect.bottom() - 4.0),
        ] {
            painter.rect_filled(Rect::from_min_size(corner, Vec2::splat(4.0)), CornerRadius::ZERO, if selected { p.gold } else { accent });
        }

        let pad = (12.0 * tab.zoom).clamp(7.0, 16.0);
        let inner = srect.shrink(pad);
        if inner.width() < 12.0 || inner.height() < 12.0 {
            continue;
        }
        let clip_painter = painter.with_clip_rect(inner.intersect(rect));
        match node.kind.as_str() {
            "text" => {
                let text = node.text.clone().unwrap_or_default();
                let galley = canvas_text_galley(ui, &text, inner.width(), &p, tab.zoom, ctx.settings.editor.font);
                clip_painter.galley(inner.min, galley, Color32::WHITE);
            }
            "file" => {
                let file = node.file.clone().unwrap_or_default();
                let resolved = ctx.vault.resolve_link(Path::new(""), &file);
                match resolved {
                    LinkResolution::Asset(rel) | LinkResolution::Note(rel) => {
                        let kind = ctx
                            .vault
                            .entries
                            .get(&rel)
                            .map(|e| e.kind)
                            .unwrap_or_else(|| FileKind::of(&rel));
                        if kind == FileKind::Image {
                            if let Some((tex, natural)) = ctx.image_cache.texture(ui.ctx(), ctx.vault, &rel) {
                                let title_h = 22.0;
                                let img_area = Rect::from_min_max(
                                    inner.min,
                                    pos2(inner.right(), (inner.bottom() - title_h).max(inner.top() + 10.0)),
                                );
                                paint_image_fit(&painter, inner, &tex, natural, img_area);
                                painter.text(
                                    pos2(inner.left(), inner.bottom()),
                                    Align2::LEFT_BOTTOM,
                                    rel.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
                                    theme::pixel(10.0),
                                    p.text_dim,
                                );
                            } else {
                                clip_painter.text(
                                    inner.left_top(),
                                    Align2::LEFT_TOP,
                                    format!("Image: {}", util::rel_display(&rel)),
                                    theme::body(13.0),
                                    p.text_dim,
                                );
                            }
                        } else if kind == FileKind::Markdown {
                            let title = rel
                                .file_stem()
                                .map(|s| s.to_string_lossy().to_string())
                                .unwrap_or_default();
                            let mut y = inner.top();
                            let title_galley = ui.fonts_mut(|f| {
                                f.layout_no_wrap(title.clone(), theme::pixel_bold((13.0 * tab.zoom).clamp(10.0, 18.0)), p.gold)
                            });
                            clip_painter.galley(pos2(inner.left(), y), title_galley.clone(), Color32::WHITE);
                            y += title_galley.size().y + 6.0;
                            let excerpt = ctx
                                .vault
                                .notes
                                .get(&rel)
                                .map(|n| n.excerpt.clone())
                                .unwrap_or_else(|| ctx.vault.read_text(&rel).unwrap_or_default());
                            if y < inner.bottom() - 8.0 {
                                let body_galley = plain_galley(
                                    ui,
                                    &excerpt,
                                    (12.5 * tab.zoom).clamp(10.5, 16.0),
                                    p.text_dim,
                                    inner.width(),
                                    theme::body((12.5 * tab.zoom).clamp(10.5, 16.0)),
                                );
                                clip_painter.galley(pos2(inner.left(), y), body_galley, Color32::WHITE);
                            }
                            painter.text(
                                pos2(inner.left(), inner.bottom()),
                                Align2::LEFT_BOTTOM,
                                util::rel_display(&rel),
                                theme::mono(10.0),
                                p.text_faint,
                            );
                        } else {
                            clip_painter.text(
                                inner.left_top(),
                                Align2::LEFT_TOP,
                                format!("{} · {}", kind.label(), util::rel_display(&rel)),
                                theme::mono(12.0),
                                p.text_dim,
                            );
                        }
                    }
                    LinkResolution::Unresolved => {
                        clip_painter.text(
                            inner.left_top(),
                            Align2::LEFT_TOP,
                            format!("Missing file: {file}"),
                            theme::body(13.0),
                            p.text_faint,
                        );
                    }
                }
            }
            "link" => {
                let url = node.url.clone().unwrap_or_default();
                dither::paint_icon(
                    &painter,
                    Rect::from_min_size(inner.min, Vec2::splat(18.0)),
                    Icon::Link,
                    p.flame,
                );
                let text_rect = Rect::from_min_max(inner.min + vec2(26.0, 0.0), inner.max);
                let galley = plain_galley(
                    ui,
                    &url,
                    13.0 * tab.zoom.clamp(0.8, 1.2),
                    p.gold,
                    text_rect.width(),
                    theme::body(13.0 * tab.zoom.clamp(0.8, 1.2)),
                );
                clip_painter.with_clip_rect(text_rect.intersect(rect)).galley(text_rect.min, galley, Color32::WHITE);
            }
            other => {
                clip_painter.text(
                    inner.left_top(),
                    Align2::LEFT_TOP,
                    format!("[{other}]"),
                    theme::body(13.0),
                    p.text_dim,
                );
            }
        }

        // Selection handles.
        if selected {
            for (side, hrect) in handle_rects(tab, rect, &node) {
                let active_side = hovered_handle.as_ref().map(|(_, s)| s == &side).unwrap_or(false);
                painter.rect_filled(hrect, CornerRadius::ZERO, if active_side { p.gold } else { p.bg });
                painter.rect_stroke(
                    hrect,
                    CornerRadius::ZERO,
                    Stroke::new(1.0, if active_side { p.gold } else { p.ember }),
                    StrokeKind::Inside,
                );
            }
            let r = resize_handle_rect(srect);
            painter.rect_filled(r, CornerRadius::ZERO, p.gold);
            painter.rect_stroke(r, CornerRadius::ZERO, Stroke::new(1.0, p.bg), StrokeKind::Inside);
        }
    }

    // Connect preview.
    if let Some(CanvasDrag::Connect { from, side }) = tab.drag.clone() {
        if let (Some(from_node), Some(ptr)) = (tab.doc.node(&from), pointer) {
            let fs = node_screen_rect(rect, tab, from_node);
            let start = side_anchor(fs, &side);
            painter.line_segment([start, ptr], Stroke::new(2.0, p.gold));
            painter.rect_filled(
                Rect::from_center_size(ptr, Vec2::splat(7.0)),
                CornerRadius::ZERO,
                p.gold,
            );
            if let Some(target_id) = hovered_node.as_ref() {
                if target_id != &from {
                    if let Some(tn) = tab.doc.node(target_id) {
                        let ts = node_screen_rect(rect, tab, tn);
                        painter.rect_stroke(
                            ts.expand(3.0),
                            CornerRadius::ZERO,
                            Stroke::new(2.0, p.gold),
                            StrokeKind::Outside,
                        );
                    }
                }
            }
            // Highlight all handles of nodes as drop targets.
            for hn in &tab.doc.nodes {
                if hn.kind == "group" || hn.id == from {
                    continue;
                }
                let hs = node_screen_rect(rect, tab, hn);
                painter.rect_stroke(hs, CornerRadius::ZERO, Stroke::new(1.0, p.ember), StrokeKind::Outside);
            }
        }
    }

    // Edges (drawn above cards so they remain visible).
    let mut edge_label_jobs: Vec<(Pos2, String, Color32, f32)> = Vec::new();
    for edge in &tab.doc.edges {
        let (Some(a), Some(b)) = (tab.doc.node(&edge.from_node), tab.doc.node(&edge.to_node)) else {
            continue;
        };
        let ar = node_screen_rect(rect, tab, a);
        let br = node_screen_rect(rect, tab, b);
        let from = side_anchor(ar, &edge.from_side);
        let to = side_anchor(br, &edge.to_side);
        let pts = sample_edge(from, &edge.from_side, to, &edge.to_side);
        let selected = tab.selected_edge.as_deref() == Some(edge.id.as_str());
        let hovered = pointer
            .map(|pos| hit_edges(&tab.doc, rect, tab, pos).as_deref() == Some(edge.id.as_str()))
            .unwrap_or(false);
        let color = match edge.color.as_deref().filter(|c| !c.trim().is_empty()) {
            Some(code) => canvas::preset_color(code, &p),
            None => {
                if selected {
                    p.gold
                } else if hovered {
                    p.flame
                } else {
                    p.ember
                }
            }
        };
        let width = if selected { 3.0 } else if hovered { 2.4 } else { 1.7 };
        let stroke = Stroke::new(width, color);
        for w in pts.windows(2) {
            painter.line_segment([w[0], w[1]], stroke);
        }
        // Arrowheads.
        let arrow = |tip: Pos2, from_pt: Pos2, color: Color32| {
            let dir = (tip - from_pt).normalized();
            let perp = vec2(-dir.y, dir.x);
            let size = 10.0 + tab.zoom.min(1.5) * 2.0;
            painter.line_segment([tip, tip - dir * size + perp * size * 0.45], Stroke::new(width, color));
            painter.line_segment([tip, tip - dir * size - perp * size * 0.45], Stroke::new(width, color));
        };
        if edge.to_end.as_deref() != Some("none") && pts.len() >= 2 {
            arrow(to, pts[pts.len() - 2], color);
        }
        if edge.from_end.as_deref() == Some("arrow") && pts.len() >= 2 {
            arrow(from, pts[1], color);
        }
        if let Some(label) = &edge.label {
            if !label.is_empty() {
                let mid = pts[pts.len() / 2];
                edge_label_jobs.push((mid, label.clone(), if selected { p.gold } else { p.text_dim }, width));
            }
        }
    }
    for (mid, label, color, _w) in edge_label_jobs {
        let galley = ui.fonts_mut(|f| f.layout_no_wrap(label, theme::pixel(10.5), color));
        let pos = pos2(mid.x - galley.size().x * 0.5, mid.y - galley.size().y * 0.5);
        painter.rect_filled(
            Rect::from_min_size(pos, galley.size()).expand(4.0),
            CornerRadius::ZERO,
            p.panel,
        );
        painter.galley(pos, galley, Color32::WHITE);
    }

    // -----------------------------------------------------------------------
    // Floating toolbar
    // -----------------------------------------------------------------------
    let mut pending_select: Option<String> = None;
    let mut toolbar_actions: Vec<CanvasAction> = Vec::new();
    egui::Area::new(Id::new(("ruby-canvas-toolbar", ui.id())))
        .order(egui::Order::Middle)
        .fixed_pos(pos2(rect.left() + 12.0, rect.top() + 12.0))
        .show(ui.ctx(), |ui| {
            Frame::NONE
                .fill(p.panel)
                .stroke(Stroke::new(1.0, p.border))
                .inner_margin(Margin::same(8))
                .corner_radius(CornerRadius::ZERO)
                .show(ui, |ui| {
                    let world_center = to_world(rect, tab, rect.center());
                    ui.horizontal(|ui| {
                        ui.add(egui::Label::new(widgets::px("CANVAS", 11.0, p.gold)));
                        ui.add(egui::Label::new(widgets::mono(
                            format!("{} nodes · {} edges", tab.doc.nodes.len(), tab.doc.edges.len()),
                            10.5,
                            p.text_faint,
                        )));
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if widgets::button(ui, &p, "+ TEXT", false).clicked() {
                            let id = tab.doc.add_text(world_center.x - 150.0, world_center.y - 80.0, "New card\n\nDouble-click to edit.");
                            pending_select = Some(id);
                            touch(tab, ctx.time);
                        }
                        if widgets::button(ui, &p, "+ NOTE", false).clicked() {
                            match &ctx.active_note {
                                Some(rel) => {
                                    let id = tab.doc.add_file(
                                        world_center.x - 160.0,
                                        world_center.y - 110.0,
                                        &util::rel_display(rel),
                                        None,
                                    );
                                    pending_select = Some(id);
                                    touch(tab, ctx.time);
                                }
                                None => toolbar_actions.push(CanvasAction::Toast(
                                    "Open a note first to place it on the canvas".to_owned(),
                                )),
                            }
                        }
                        if widgets::button(ui, &p, "+ LINK", false).clicked() {
                            let id = tab.doc.add_link(
                                world_center.x - 160.0,
                                world_center.y - 60.0,
                                "https://example.com",
                            );
                            pending_select = Some(id.clone());
                            tab.editing_text = Some(id);
                            touch(tab, ctx.time);
                        }
                        if widgets::button(ui, &p, "+ GROUP", false).clicked() {
                            let id = tab.doc.add_group(
                                world_center.x - 240.0,
                                world_center.y - 160.0,
                                480.0,
                                320.0,
                                "Group",
                            );
                            pending_select = Some(id);
                            touch(tab, ctx.time);
                        }
                    });
                    ui.add_space(2.0);
                    ui.horizontal(|ui| {
                        if widgets::button(ui, &p, "−", false).clicked() {
                            tab.zoom = (tab.zoom * 0.8).clamp(0.08, 3.0);
                        }
                        ui.add(egui::Label::new(widgets::mono(
                            format!("{:.0}%", tab.zoom * 100.0),
                            11.0,
                            p.text_dim,
                        )));
                        if widgets::button(ui, &p, "+", false).clicked() {
                            tab.zoom = (tab.zoom * 1.25).clamp(0.08, 3.0);
                        }
                        if widgets::button(ui, &p, "FIT", false).clicked() {
                            tab.needs_fit = true;
                        }
                        if ctx.settings.canvas.snap_to_grid {
                            widgets::badge(ui, &p, "SNAP", p.gold);
                        }
                        if ctx.settings.canvas.show_grid {
                            widgets::badge(ui, &p, "GRID", p.ember);
                        }
                    });
                    if let Some(sel) = tab.selected_node.clone() {
                        ui.add_space(2.0);
                        ui.horizontal(|ui| {
                            ui.add(egui::Label::new(widgets::mono("Colour", 10.5, p.text_dim)));
                            let current = tab.doc.node(&sel).and_then(|n| n.color.clone());
                            if widgets::button(ui, &p, "×", current.is_none()).clicked() {
                                if let Some(n) = tab.doc.node_mut(&sel) {
                                    n.color = None;
                                    touch(tab, ctx.time);
                                }
                            }
                            for code in ["1", "2", "3", "4", "5", "6"] {
                                let col = canvas::preset_color(code, &p);
                                let (rect_sw, resp) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::click());
                                ui.painter().rect_filled(rect_sw, CornerRadius::ZERO, col);
                                let is_cur = current.as_deref() == Some(code);
                                ui.painter().rect_stroke(
                                    rect_sw,
                                    CornerRadius::ZERO,
                                    Stroke::new(if is_cur { 2.0 } else { 1.0 }, if is_cur { p.gold } else { p.border }),
                                    StrokeKind::Inside,
                                );
                                if resp.clicked() {
                                    if let Some(n) = tab.doc.node_mut(&sel) {
                                        n.color = Some(code.to_owned());
                                        touch(tab, ctx.time);
                                    }
                                }
                            }
                        });
                        ui.horizontal(|ui| {
                            if widgets::button(ui, &p, "EDIT", false).clicked() {
                                tab.editing_text = Some(sel.clone());
                            }
                            if widgets::button(ui, &p, "DELETE", false).clicked() {
                                tab.doc.remove_node(&sel);
                                tab.selected_node = None;
                                tab.editing_text = None;
                                touch(tab, ctx.time);
                            }
                        });
                    }
                });
        });
    if let Some(id) = pending_select {
        tab.selected_node = Some(id);
        tab.selected_edge = None;
    }
    actions.extend(toolbar_actions);

    // -----------------------------------------------------------------------
    // Editing panel (bottom centre)
    // -----------------------------------------------------------------------
    if let Some(id) = tab.editing_text.clone() {
        let exists = tab.doc.node(&id).is_some();
        if !exists {
            tab.editing_text = None;
        } else {
            let kind = tab.doc.node(&id).map(|n| n.kind.clone()).unwrap_or_default();
            let (title, hint, multiline) = match kind.as_str() {
                "text" => ("EDIT CARD", "Markdown…", true),
                "file" => ("FILE PATH", "folder/Note.md", false),
                "link" => ("LINK URL", "https://…", false),
                "group" => ("GROUP LABEL", "Group name", false),
                _ => ("EDIT NODE", "", false),
            };
            let mut close = false;
            egui::Area::new(Id::new(("ruby-canvas-editor", ui.id())))
                .order(egui::Order::Foreground)
                .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -54.0))
                .show(ui.ctx(), |ui| {
                    Frame::NONE
                        .fill(p.panel)
                        .stroke(Stroke::new(1.0, p.border_hot))
                        .inner_margin(Margin::same(10))
                        .corner_radius(CornerRadius::ZERO)
                        .show(ui, |ui| {
                            ui.set_width(480.0);
                            ui.horizontal(|ui| {
                                ui.add(egui::Label::new(widgets::px(title, 11.0, p.ember)));
                                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                                    if widgets::button(ui, &p, "DONE", true).clicked() {
                                        close = true;
                                    }
                                });
                            });
                            if let Some(node) = tab.doc.node_mut(&id) {
                                let field: &mut String = match kind.as_str() {
                                    "text" => node.text.get_or_insert_with(String::new),
                                    "file" => node.file.get_or_insert_with(String::new),
                                    "link" => node.url.get_or_insert_with(String::new),
                                    "group" => node.label.get_or_insert_with(String::new),
                                    _ => node.text.get_or_insert_with(String::new),
                                };
                                let changed = if multiline {
                                    ui.add(
                                        TextEdit::multiline(field)
                                            .desired_rows(7)
                                            .desired_width(460.0)
                                            .hint_text(hint)
                                            .font(theme::body(13.5))
                                            .text_color(p.text)
                                            .background_color(p.panel_lo),
                                    )
                                    .changed()
                                } else {
                                    ui.add(
                                        TextEdit::singleline(field)
                                            .desired_width(460.0)
                                            .hint_text(hint)
                                            .font(theme::body(13.5))
                                            .text_color(p.text)
                                            .background_color(p.panel_lo),
                                    )
                                    .changed()
                                };
                                if changed {
                                    touch(tab, ctx.time);
                                }
                            }
                        });
                });
            if close {
                tab.editing_text = None;
            }
        }
    }

    // Corner hint.
    painter.text(
        pos2(rect.right() - 12.0, rect.bottom() - 10.0),
        Align2::RIGHT_BOTTOM,
        "double-click to edit · drag handles to connect · Del removes · scroll zooms",
        theme::mono(10.5),
        p.text_faint,
    );
    let _ = ScrollArea::vertical();
    actions
}
