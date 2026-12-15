//! Reading view: renders parsed Markdown blocks with egui in the ember
//! pixel style. Clickable links use a custom galley hit test so inline
//! formatting, wrapping and links all work inside one paragraph.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::text::{LayoutJob, TextFormat};
use egui::{
    Align, Align2, Color32, Context, CornerRadius, CursorIcon, Frame, Galley, Layout, Margin, Rect,
    Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};

use crate::dither::{self, Icon};
use crate::markdown::{
    self, Align as MdAlign, Block, BuildOpts, BuiltJob, Document, Inline, LinkRange, LinkTarget,
};
use crate::settings::Settings;
use crate::theme::{self, Palette};
use crate::util;
use crate::vault::{LinkResolution, Vault};
use crate::widgets;

// ---------------------------------------------------------------------------
// Image cache
// ---------------------------------------------------------------------------

pub struct ImageCache {
    entries: HashMap<PathBuf, Option<(egui::TextureHandle, [usize; 2])>>,
}

impl Default for ImageCache {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
        }
    }
}

impl ImageCache {
    pub fn texture(
        &mut self,
        ctx: &Context,
        vault: &Vault,
        rel: &Path,
    ) -> Option<(egui::TextureHandle, [usize; 2])> {
        if let Some(found) = self.entries.get(rel) {
            return found.clone();
        }
        let abs = vault.abs(rel);
        let ext = rel
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_lowercase())
            .unwrap_or_default();
        let result = if ext == "svg" {
            None
        } else {
            image::open(&abs).ok().map(|img| {
                let rgba = img.to_rgba8();
                let size = [rgba.width() as usize, rgba.height() as usize];
                let color = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                let tex = ctx.load_texture(
                    format!("ruby-image:{}", util::rel_display(rel)),
                    color,
                    egui::TextureOptions::LINEAR,
                );
                (tex, size)
            })
        };
        self.entries.insert(rel.to_path_buf(), result.clone());
        result
    }

    pub fn invalidate(&mut self, rel: &Path) {
        self.entries.remove(rel);
    }
}

// ---------------------------------------------------------------------------
// Reader context and output
// ---------------------------------------------------------------------------

pub struct ReaderCtx<'a> {
    pub palette: &'a Palette,
    pub vault: &'a Vault,
    pub note_rel: &'a Path,
    pub settings: &'a Settings,
    pub image_cache: &'a mut ImageCache,
    pub depth: u8,
}

#[derive(Clone, Debug)]
pub enum ReaderEvent {
    OpenLink { target: LinkTarget, new_tab: bool },
    OpenPath { rel: PathBuf, new_tab: bool },
    ToggleTask { line: usize },
    CopyCode { code: String },
    Toast { message: String },
}

#[derive(Default)]
pub struct ReaderOutput {
    pub events: Vec<ReaderEvent>,
    pub hover_link: Option<(LinkTarget, Rect)>,
}

pub fn render_document(ui: &mut Ui, doc: &Document, ctx: &mut ReaderCtx) -> ReaderOutput {
    let mut out = ReaderOutput::default();
    let p = ctx.palette;

    if let Some(pairs) = &doc.frontmatter {
        if !pairs.is_empty() {
            Frame::NONE
                .fill(p.panel_hi)
                .stroke(Stroke::new(1.0, p.border))
                .inner_margin(Margin::same(10))
                .corner_radius(CornerRadius::ZERO)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                        dither::paint_icon(ui.painter(), r, Icon::Template, p.ember);
                        ui.add(egui::Label::new(widgets::px("PROPERTIES", 10.0, p.ember)));
                    });
                    ui.add_space(2.0);
                    for (key, value) in pairs {
                        ui.horizontal(|ui| {
                            ui.add_sized(
                                [130.0, 18.0],
                                egui::Label::new(widgets::mono(key, 12.0, p.text_dim)),
                            );
                            if key.eq_ignore_ascii_case("tags") || key.eq_ignore_ascii_case("tag") {
                                for tag in value.split(',').map(str::trim).filter(|t| !t.is_empty()) {
                                    widgets::badge(ui, p, &format!("#{}", tag.trim_start_matches('#')), p.gold);
                                }
                            } else {
                                ui.add(egui::Label::new(widgets::body(value, 13.5, p.text)));
                            }
                        });
                    }
                });
            ui.add_space(12.0);
        }
    }

    if doc.blocks.is_empty() {
        ui.add(egui::Label::new(widgets::body(
            "This note is empty. Switch to Live Preview (Ctrl+E) to start writing.",
            14.0,
            p.text_faint,
        )));
    }
    render_blocks(ui, &doc.blocks, ctx, &mut out);
    out
}

pub fn render_blocks(ui: &mut Ui, blocks: &[Block], ctx: &mut ReaderCtx, out: &mut ReaderOutput) {
    for block in blocks {
        render_block(ui, block, ctx, out);
    }
}

fn body_size(ctx: &ReaderCtx) -> f32 {
    ctx.settings.editor.font_size.clamp(11.0, 26.0)
}

fn render_block(ui: &mut Ui, block: &Block, ctx: &mut ReaderCtx, out: &mut ReaderOutput) {
    let p = ctx.palette;
    let width = ui.available_width().max(160.0);
    match block {
        Block::Heading { level, inlines, .. } => {
            ui.add_space(if *level <= 2 { 10.0 } else { 6.0 });
            let opts = BuildOpts::heading(p, *level, width);
            let built = markdown::build_job(inlines, &opts);
            render_job(ui, built, ctx, out);
            if *level <= 2 {
                let (rect, _) = ui.allocate_exact_size(vec2(width, 6.0), Sense::hover());
                dither::paint_dither_rule(ui.painter(), rect, p);
                ui.add_space(2.0);
            }
        }
        Block::Paragraph { inlines, .. } => {
            render_paragraph(ui, inlines, ctx, out);
            ui.add_space(4.0);
        }
        Block::Code { lang, code, .. } => {
            render_code_block(ui, lang, code, ctx, out);
            ui.add_space(8.0);
        }
        Block::Quote { blocks, .. } => {
            let start = ui.cursor().min;
            ui.horizontal_top(|ui| {
                ui.add_space(12.0);
                ui.vertical(|ui| {
                    ui.set_width((ui.available_width() - 4.0).max(40.0));
                    render_blocks(ui, blocks, ctx, out);
                });
            });
            let end_y = ui.cursor().min.y.max(start.y + 10.0);
            ui.painter().rect_filled(
                Rect::from_min_max(pos2(start.x + 2.0, start.y + 2.0), pos2(start.x + 5.0, end_y - 4.0)),
                CornerRadius::ZERO,
                p.crimson,
            );
            ui.add_space(4.0);
        }
        Block::Callout { kind, title, blocks, .. } => {
            let accent = callout_color(kind, p);
            let icon = callout_icon(kind);
            let header = if title.is_empty() {
                kind.to_uppercase()
            } else {
                title.to_uppercase()
            };
            let inner = Frame::NONE
                .fill(p.panel_hi)
                .stroke(Stroke::new(1.0, p.border))
                .inner_margin(Margin {
                    left: 16,
                    right: 12,
                    top: 10,
                    bottom: 8,
                })
                .corner_radius(CornerRadius::ZERO)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                        dither::paint_icon(ui.painter(), r, icon, accent);
                        ui.add(egui::Label::new(widgets::px(&header, 11.0, accent)));
                    });
                    ui.add_space(3.0);
                    render_blocks(ui, blocks, ctx, out);
                });
            let rect = inner.response.rect;
            ui.painter().rect_filled(
                Rect::from_min_max(rect.left_top(), pos2(rect.left() + 4.0, rect.bottom())),
                CornerRadius::ZERO,
                accent,
            );
            ui.add_space(8.0);
        }
        Block::List { ordered, start, items, .. } => {
            for (i, item) in items.iter().enumerate() {
                ui.horizontal_top(|ui| {
                    let (gutter, resp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
                    match item.task {
                        Some(done) => {
                            draw_task_box(ui, gutter, done, resp.hovered(), p);
                            if resp.clicked() {
                                out.events.push(ReaderEvent::ToggleTask { line: item.line });
                            }
                        }
                        None => {
                            if *ordered {
                                ui.painter().text(
                                    pos2(gutter.right() - 5.0, gutter.top() + 1.0),
                                    Align2::RIGHT_TOP,
                                    format!("{}.", start + i as u64),
                                    theme::pixel(11.0),
                                    p.flame,
                                );
                            } else {
                                let c = gutter.center();
                                ui.painter().rect_filled(
                                    Rect::from_center_size(c, vec2(5.0, 5.0)),
                                    CornerRadius::ZERO,
                                    if i % 2 == 0 { p.ember } else { p.gold },
                                );
                            }
                        }
                    }
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width());
                        render_blocks(ui, &item.blocks, ctx, out);
                    });
                });
                ui.add_space(1.0);
            }
            ui.add_space(4.0);
        }
        Block::Table { headers, aligns, rows, line } => {
            render_table(ui, headers, aligns, rows, *line, ctx, out);
            ui.add_space(8.0);
        }
        Block::Rule { .. } => {
            ui.add_space(6.0);
            let (rect, _) = ui.allocate_exact_size(vec2(width, 10.0), Sense::hover());
            dither::paint_dither_rule(ui.painter(), rect, p);
            ui.add_space(6.0);
        }
        Block::Math { code, .. } => {
            Frame::NONE
                .fill(p.code_bg)
                .stroke(Stroke::new(1.0, p.border))
                .inner_margin(Margin::same(10))
                .corner_radius(CornerRadius::ZERO)
                .show(ui, |ui| {
                    ui.add(egui::Label::new(widgets::px("MATH", 9.0, p.flame)));
                    let mut job = LayoutJob::default();
                    job.wrap.max_width = ui.available_width();
                    for (i, l) in code.split('\n').enumerate() {
                        if i > 0 {
                            job.append("\n", 0.0, TextFormat::simple(theme::mono(14.0), p.gold));
                        }
                        job.append(l, 0.0, TextFormat::simple(theme::mono(14.0), p.gold));
                    }
                    ui.add(egui::Label::new(job));
                });
            ui.add_space(8.0);
        }
        Block::Html { raw, .. } => {
            Frame::NONE
                .fill(p.code_bg)
                .stroke(Stroke::new(1.0, p.border))
                .inner_margin(Margin::same(10))
                .corner_radius(CornerRadius::ZERO)
                .show(ui, |ui| {
                    ui.add(egui::Label::new(widgets::px("HTML", 9.0, p.flame)));
                    let mut job = LayoutJob::default();
                    job.wrap.max_width = ui.available_width();
                    job.append(raw, 0.0, TextFormat::simple(theme::mono(12.5), p.text_dim));
                    ui.add(egui::Label::new(job));
                });
            ui.add_space(8.0);
        }
    }
}

fn callout_color(kind: &str, p: &Palette) -> Color32 {
    match kind {
        "tip" | "hint" | "important" | "success" | "check" | "done" => p.gold,
        "warning" | "caution" | "attention" | "failure" | "fail" | "missing" | "danger"
        | "error" | "bug" => p.crimson,
        "question" | "help" | "faq" => p.flame,
        "quote" | "cite" => p.text_dim,
        _ => p.ember,
    }
}

fn callout_icon(kind: &str) -> Icon {
    match kind {
        "tip" | "hint" | "important" => Icon::Flame,
        "success" | "check" | "done" => Icon::Check,
        "question" | "help" | "faq" => Icon::Help,
        "warning" | "caution" | "attention" | "danger" | "error" => Icon::Warning,
        "failure" | "fail" | "missing" | "bug" => Icon::X,
        "quote" | "cite" => Icon::Quote,
        "todo" => Icon::Task,
        "example" => Icon::Template,
        _ => Icon::Info,
    }
}

fn draw_task_box(ui: &mut Ui, rect: Rect, done: bool, hovered: bool, p: &Palette) {
    let box_rect = Rect::from_center_size(rect.center(), Vec2::splat(15.0));
    let painter = ui.painter();
    painter.rect_filled(
        box_rect,
        CornerRadius::ZERO,
        if done { p.gold } else { p.panel_lo },
    );
    painter.rect_stroke(
        box_rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, if hovered { p.border_hot } else { p.ember }),
        StrokeKind::Inside,
    );
    if done {
        dither::paint_icon(painter, box_rect.shrink(1.0), Icon::Check, p.bg);
    }
}

// ---------------------------------------------------------------------------
// Inline rendering
// ---------------------------------------------------------------------------

fn render_paragraph(ui: &mut Ui, inlines: &[Inline], ctx: &mut ReaderCtx, out: &mut ReaderOutput) {
    let mut run: Vec<Inline> = Vec::new();
    for inline in inlines {
        match inline {
            Inline::Image { src, alt, width: w, height: h, .. } => {
                flush_run(ui, &mut run, ctx, out);
                render_image(ui, src, alt, *w, *h, ctx, out);
            }
            Inline::Link { target, embed: true, heading, .. } => {
                flush_run(ui, &mut run, ctx, out);
                render_embed(ui, target, heading.as_deref(), ctx, out);
            }
            other => run.push(other.clone()),
        }
    }
    flush_run(ui, &mut run, ctx, out);
}

fn flush_run(ui: &mut Ui, run: &mut Vec<Inline>, ctx: &mut ReaderCtx, out: &mut ReaderOutput) {
    if run.is_empty() {
        return;
    }
    let width = ui.available_width().max(120.0);
    let opts = BuildOpts::body(ctx.palette, body_size(ctx), width, ctx.settings.editor.font);
    let built = markdown::build_job(run, &opts);
    render_job(ui, built, ctx, out);
    run.clear();
}

fn link_at<'a>(built: &'a BuiltJob, galley: &Galley, pos: Vec2) -> Option<&'a LinkRange> {
    let cursor = galley.cursor_from_pos(pos);
    let byte = util::char_to_byte(&built.job.text, cursor.index.0);
    built.links.iter().find(|r| byte >= r.start && byte < r.end)
}

fn describe_target(target: &LinkTarget) -> String {
    match target {
        LinkTarget::Wiki { target, heading, embed } => {
            let mut s = if target.is_empty() {
                "current note".to_owned()
            } else {
                target.clone()
            };
            if let Some(h) = heading {
                s.push_str(" > ");
                s.push_str(h);
            }
            if *embed {
                s.push_str(" (embed)");
            }
            s
        }
        LinkTarget::Url(url) => url.clone(),
        LinkTarget::Tag(tag) => format!("#{tag}"),
    }
}

pub fn emit_for_target(target: &LinkTarget, ctx: &ReaderCtx, new_tab: bool, out: &mut ReaderOutput) {
    match target {
        LinkTarget::Tag(tag) => {
            out.events.push(ReaderEvent::OpenLink {
                target: LinkTarget::Tag(tag.clone()),
                new_tab,
            });
        }
        LinkTarget::Url(url) => {
            out.events.push(ReaderEvent::OpenLink {
                target: LinkTarget::Url(url.clone()),
                new_tab,
            });
        }
        LinkTarget::Wiki { target, heading, .. } => {
            if target.is_empty() {
                if let Some(h) = heading {
                    out.events.push(ReaderEvent::Toast {
                        message: format!("Heading: {h}"),
                    });
                }
                return;
            }
            match ctx.vault.resolve_link(ctx.note_rel, target) {
                LinkResolution::Note(rel) => {
                    out.events.push(ReaderEvent::OpenPath { rel, new_tab });
                    if let Some(h) = heading {
                        out.events.push(ReaderEvent::Toast {
                            message: format!("Heading: {h}"),
                        });
                    }
                }
                LinkResolution::Asset(rel) => {
                    out.events.push(ReaderEvent::OpenPath { rel, new_tab });
                }
                LinkResolution::Unresolved => {
                    out.events.push(ReaderEvent::Toast {
                        message: format!("Unresolved link: [[{target}]]"),
                    });
                }
            }
        }
    }
}

fn render_job(ui: &mut Ui, built: BuiltJob, ctx: &mut ReaderCtx, out: &mut ReaderOutput) {
    let p = ctx.palette;
    let galley = ui.fonts_mut(|f| f.layout_job(built.job.clone()));
    let size = galley.size();
    if size.x <= 0.0 || size.y <= 0.0 {
        return;
    }
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        ui.painter().galley(rect.min, galley.clone(), Color32::WHITE);
    }
    let pointer = ui.ctx().pointer_latest_pos();
    let hovered_link = pointer
        .filter(|pos| rect.contains(*pos))
        .and_then(|pos| link_at(&built, &galley, pos - rect.min));
    if let Some(link) = hovered_link {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        let tip = format!("Open {}", describe_target(&link.target));
        let _ = resp.clone().on_hover_text(tip);
        out.hover_link = Some((link.target.clone(), rect));
        if resp.clicked() {
            let new_tab = ui.input(|i| i.modifiers.command);
            let target = link.target.clone();
            emit_for_target(&target, ctx, new_tab, out);
        }
    }
    let _ = p;
}

// ---------------------------------------------------------------------------
// Images and embeds
// ---------------------------------------------------------------------------

fn render_image(
    ui: &mut Ui,
    src: &str,
    alt: &str,
    width: Option<u32>,
    height: Option<u32>,
    ctx: &mut ReaderCtx,
    out: &mut ReaderOutput,
) {
    let p = ctx.palette;
    let avail = ui.available_width().max(100.0);
    if src.starts_with("http://") || src.starts_with("https://") {
        let resp = Frame::NONE
            .fill(p.panel_hi)
            .stroke(Stroke::new(1.0, p.border))
            .inner_margin(Margin::same(10))
            .corner_radius(CornerRadius::ZERO)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                    dither::paint_icon(ui.painter(), r, Icon::Link, p.flame);
                    ui.add(egui::Label::new(widgets::mono(src, 12.0, p.flame)));
                });
            })
            .response
            .interact(Sense::click());
        if resp.clicked() {
            out.events.push(ReaderEvent::OpenLink {
                target: LinkTarget::Url(src.to_owned()),
                new_tab: true,
            });
        }
        ui.add_space(6.0);
        return;
    }
    let resolved = ctx.vault.resolve_link(ctx.note_rel, src);
    let rel = match resolved {
        LinkResolution::Asset(rel) | LinkResolution::Note(rel) => Some(rel),
        LinkResolution::Unresolved => None,
    };
    let mut rendered = false;
    if let Some(rel) = &rel {
        let ext = rel
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_lowercase())
            .unwrap_or_default();
        if markdown::IMAGE_EXTS.contains(&ext.as_str()) && ext != "svg" {
            if let Some((tex, size)) = ctx.image_cache.texture(ui.ctx(), ctx.vault, rel) {
                let nat = vec2(size[0].max(1) as f32, size[1].max(1) as f32);
                let mut w = width.map(|v| v as f32).unwrap_or(nat.x);
                let mut h = height.map(|v| v as f32).unwrap_or_else(|| {
                    if width.is_some() {
                        nat.y * (w / nat.x)
                    } else {
                        nat.y
                    }
                });
                if w > avail {
                    let scale = avail / w;
                    w *= scale;
                    h *= scale;
                }
                let display = vec2(w.max(8.0), h.max(8.0));
                let (rect, resp) = ui.allocate_exact_size(display, Sense::click());
                if ui.is_rect_visible(rect) {
                    ui.painter().image(
                        tex.id(),
                        rect,
                        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                    ui.painter().rect_stroke(
                        rect,
                        CornerRadius::ZERO,
                        Stroke::new(1.0, p.border),
                        StrokeKind::Inside,
                    );
                    // Pixel corner ticks.
                    for corner in [
                        rect.left_top(),
                        pos2(rect.right() - 4.0, rect.top()),
                        pos2(rect.left(), rect.bottom() - 4.0),
                        pos2(rect.right() - 4.0, rect.bottom() - 4.0),
                    ] {
                        ui.painter().rect_filled(
                            Rect::from_min_size(corner, Vec2::splat(4.0)),
                            CornerRadius::ZERO,
                            p.ember,
                        );
                    }
                }
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                if resp.clicked() {
                    let new_tab = ui.input(|i| i.modifiers.command);
                    out.events.push(ReaderEvent::OpenPath {
                        rel: rel.clone(),
                        new_tab,
                    });
                }
                if !alt.is_empty() {
                    ui.add(egui::Label::new(widgets::body(alt, 11.5, p.text_faint)));
                }
                ui.add_space(6.0);
                rendered = true;
            }
        }
    }
    if !rendered {
        let missing = rel.is_none();
        let label = if missing {
            format!("Missing image: {src}")
        } else {
            format!("Image preview unavailable: {}", rel.as_ref().map(|r| util::rel_display(r)).unwrap_or_default())
        };
        ui.horizontal(|ui| {
            Frame::NONE
                .fill(p.panel_hi)
                .stroke(Stroke::new(1.0, p.border))
                .inner_margin(Margin::symmetric(10, 6))
                .corner_radius(CornerRadius::ZERO)
                .show(ui, |ui| {
                    ui.add(egui::Label::new(widgets::body(label, 12.5, p.text_dim)));
                });
            if let Some(rel) = &rel {
                if widgets::button(ui, p, "OPEN", false).clicked() {
                    let new_tab = ui.input(|i| i.modifiers.command);
                    out.events.push(ReaderEvent::OpenPath {
                        rel: rel.clone(),
                        new_tab,
                    });
                }
            }
        });
        ui.add_space(6.0);
    }
}

fn render_embed(
    ui: &mut Ui,
    target: &str,
    heading: Option<&str>,
    ctx: &mut ReaderCtx,
    out: &mut ReaderOutput,
) {
    let p = ctx.palette;
    let resolution = ctx.vault.resolve_link(ctx.note_rel, target);
    match resolution {
        LinkResolution::Note(rel) => {
            let content = ctx.vault.read_text(&rel).unwrap_or_default();
            let doc = markdown::parse(&content);
            let title = rel
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "Note".to_owned());
            let depth = ctx.depth;
            let frame = Frame::NONE
                .fill(p.panel)
                .stroke(Stroke::new(1.0, p.border))
                .inner_margin(Margin {
                    left: 16,
                    right: 12,
                    top: 8,
                    bottom: 8,
                })
                .corner_radius(CornerRadius::ZERO)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(15.0), Sense::hover());
                        dither::paint_icon(ui.painter(), r, Icon::Note, p.ember);
                        ui.add(egui::Label::new(widgets::pxb(&title, 13.0, p.gold)));
                        if let Some(h) = heading {
                            if !h.is_empty() {
                                ui.add(egui::Label::new(widgets::mono(
                                    format!("# {h}"),
                                    12.0,
                                    p.text_dim,
                                )));
                            }
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::button(ui, p, "OPEN", false).clicked() {
                                let new_tab = ui.input(|i| i.modifiers.command);
                                out.events.push(ReaderEvent::OpenPath {
                                    rel: rel.clone(),
                                    new_tab,
                                });
                            }
                        });
                    });
                    widgets::hairline(ui, p);
                    ui.add_space(4.0);
                    if depth >= 3 {
                        ui.add(egui::Label::new(widgets::body(
                            "Embedding too deep — open the note to read it.",
                            12.5,
                            p.text_faint,
                        )));
                    } else {
                        let max_blocks = if depth == 0 { 16 } else { 6 };
                        let blocks: Vec<Block> = doc.blocks.iter().take(max_blocks).cloned().collect();
                        let mut child = ReaderCtx {
                            palette: ctx.palette,
                            vault: ctx.vault,
                            note_rel: &rel,
                            settings: ctx.settings,
                            image_cache: &mut *ctx.image_cache,
                            depth: depth + 1,
                        };
                        render_blocks(ui, &blocks, &mut child, out);
                        if doc.blocks.len() > max_blocks {
                            ui.add(egui::Label::new(widgets::body(
                                format!(
                                    "… {} more blocks in {}",
                                    doc.blocks.len() - max_blocks,
                                    title
                                ),
                                12.0,
                                p.text_faint,
                            )));
                        }
                    }
                });
            let rect = frame.response.rect;
            ui.painter().rect_filled(
                Rect::from_min_max(rect.left_top(), pos2(rect.left() + 4.0, rect.bottom())),
                CornerRadius::ZERO,
                p.ember,
            );
            ui.add_space(8.0);
        }
        LinkResolution::Asset(rel) => {
            let ext = rel
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_lowercase())
                .unwrap_or_default();
            if markdown::IMAGE_EXTS.contains(&ext.as_str()) {
                let display = util::rel_display(&rel);
                render_image(ui, &display, "", None, None, ctx, out);
            } else {
                ui.horizontal(|ui| {
                    Frame::NONE
                        .fill(p.panel_hi)
                        .stroke(Stroke::new(1.0, p.border))
                        .inner_margin(Margin::symmetric(10, 6))
                        .corner_radius(CornerRadius::ZERO)
                        .show(ui, |ui| {
                            ui.add(egui::Label::new(widgets::body(
                                format!("Embedded file: {}", util::rel_display(&rel)),
                                12.5,
                                p.text_dim,
                            )));
                        });
                    if widgets::button(ui, p, "OPEN", false).clicked() {
                        let new_tab = ui.input(|i| i.modifiers.command);
                        out.events.push(ReaderEvent::OpenPath {
                            rel: rel.clone(),
                            new_tab,
                        });
                    }
                });
                ui.add_space(6.0);
            }
        }
        LinkResolution::Unresolved => {
            Frame::NONE
                .fill(p.panel_hi)
                .stroke(Stroke::new(1.0, p.border))
                .inner_margin(Margin::symmetric(10, 6))
                .corner_radius(CornerRadius::ZERO)
                .show(ui, |ui| {
                    ui.add(egui::Label::new(widgets::body(
                        format!("Embed target not found: {target}"),
                        12.5,
                        p.text_faint,
                    )));
                });
            ui.add_space(6.0);
        }
    }
}

// ---------------------------------------------------------------------------
// Code blocks and tables
// ---------------------------------------------------------------------------

fn render_code_block(
    ui: &mut Ui,
    lang: &str,
    code: &str,
    ctx: &mut ReaderCtx,
    out: &mut ReaderOutput,
) {
    let p = ctx.palette;
    let size = (body_size(ctx) * 0.86).max(11.0);
    let frame = Frame::NONE
        .fill(p.code_bg)
        .stroke(Stroke::new(1.0, p.border))
        .inner_margin(Margin::symmetric(14, 8))
        .corner_radius(CornerRadius::ZERO)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.add(egui::Label::new(widgets::px(markdown::lang_label(lang), 9.0, p.flame)));
                ui.add(egui::Label::new(widgets::mono(
                    format!("{} lines", code.lines().count()),
                    11.0,
                    p.text_faint,
                )));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::button(ui, p, "COPY", false).clicked() {
                        out.events.push(ReaderEvent::CopyCode {
                            code: code.to_owned(),
                        });
                    }
                });
            });
            ui.add_space(4.0);
            let max_w = ui.available_width().max(120.0);
            let job = markdown::highlight_code(lang, code, p, size, max_w);
            let galley = ui.fonts_mut(|f| f.layout_job(job));
            let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
            if ui.is_rect_visible(rect) {
                ui.painter().galley(rect.min, galley, Color32::WHITE);
            }
        });
    let rect = frame.response.rect;
    ui.painter().rect_filled(
        Rect::from_min_max(rect.left_top(), pos2(rect.left() + 3.0, rect.bottom())),
        CornerRadius::ZERO,
        p.ember,
    );
}

fn render_table(
    ui: &mut Ui,
    headers: &[Vec<Inline>],
    _aligns: &[MdAlign],
    rows: &[Vec<Vec<Inline>>],
    line: usize,
    ctx: &mut ReaderCtx,
    out: &mut ReaderOutput,
) {
    let p = ctx.palette;
    let size = body_size(ctx);
    egui::ScrollArea::horizontal()
        .id_salt(("ruby-table-scroll", line))
        .show(ui, |ui| {
            egui::Grid::new(("ruby-table-grid", line))
                .num_columns(headers.len().max(1))
                .spacing(vec2(0.0, 0.0))
                .show(ui, |ui| {
                    for (col, cell) in headers.iter().enumerate() {
                        let _ = col;
                        Frame::NONE
                            .fill(p.panel_hi)
                            .stroke(Stroke::new(1.0, p.border))
                            .inner_margin(Margin::symmetric(10, 6))
                            .corner_radius(CornerRadius::ZERO)
                            .show(ui, |ui| {
                                render_table_cell(ui, cell, true, size, p, ctx.settings.editor.font);
                            });
                    }
                    ui.end_row();
                    for row in rows {
                        for cell in row {
                            Frame::NONE
                                .fill(p.panel)
                                .stroke(Stroke::new(1.0, p.border))
                                .inner_margin(Margin::symmetric(10, 5))
                                .corner_radius(CornerRadius::ZERO)
                                .show(ui, |ui| {
                                    render_table_cell(ui, cell, false, size, p, ctx.settings.editor.font);
                                });
                        }
                        ui.end_row();
                    }
                });
        });
    let _ = out;
}

fn render_table_cell(
    ui: &mut Ui,
    inlines: &[Inline],
    header: bool,
    size: f32,
    p: &Palette,
    face: theme::NoteFont,
) {
    let max_w = 280.0;
    let job = if header {
        let mut job = LayoutJob::default();
        job.wrap.max_width = max_w;
        let text = markdown::inlines_plain(inlines);
        job.append(
            &text,
            0.0,
            TextFormat::simple(theme::pixel(10.5), p.gold),
        );
        job
    } else {
        let opts = BuildOpts::body(p, size, max_w, face);
        markdown::build_job(inlines, &opts).job
    };
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let size = galley.size();
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter().galley(rect.min, galley, Color32::WHITE);
    }
}

impl ReaderOutput {
    pub fn text_copy_events(&self) -> Vec<String> {
        self.events
            .iter()
            .filter_map(|e| match e {
                ReaderEvent::CopyCode { code } => Some(code.clone()),
                _ => None,
            })
            .collect()
    }
}

// Re-export types used by editor.rs.
pub use self::ReaderEvent as Event;
pub type BuiltJobUsed = BuiltJob;
pub use crate::markdown::BuiltJob as JobType;
#[allow(dead_code)]
type _ArcGalley = Arc<Galley>;
