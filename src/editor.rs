//! The note editor: Live Preview (syntax-styled Markdown in the buffer),
//! Source mode, line numbers, find/replace, formatting commands, list
//! continuation, indentation and wiki/tag autocomplete. Reading view
//! rendering lives in `reader.rs`.

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::Arc;

use egui::text::{ByteIndex, CCursor, CCursorRange, LayoutJob, LayoutSection, TextFormat};
use egui::{
    Align, Align2, Color32, Context, CornerRadius, CursorIcon, FontId, Frame, Galley, Id, Key,
    KeyboardShortcut, Layout, Margin, Modifiers, Rect, ScrollArea, Sense, Shape, Stroke, StrokeKind,
    TextEdit, Ui, Vec2, pos2, vec2,
};
use regex::RegexBuilder;

use crate::dither::{self, Icon};
use crate::markdown::{self, Block, Document, LinkTarget};
use crate::reader::{ImageCache, ReaderCtx, ReaderEvent};
use crate::search;
use crate::settings::{EditorMode, EditorSettings, Settings};
use crate::theme::{self, Palette};
use crate::util;
use crate::vault::{LinkResolution, Vault};
use crate::widgets;
use crate::workspace::{AutoItem, AutoKind, JumpTarget, NoteTabState};

// ---------------------------------------------------------------------------
// Context and events
// ---------------------------------------------------------------------------

pub struct NoteCtx<'a> {
    pub tab_id: u64,
    pub palette: &'a Palette,
    pub vault: &'a Vault,
    pub settings: &'a Settings,
    pub textures: &'a dither::Textures,
    pub image_cache: &'a mut ImageCache,
    pub time: f64,
}

#[derive(Clone, Debug)]
pub enum NoteEvent {
    OpenPath { rel: PathBuf, new_tab: bool },
    OpenSearch(String),
    OpenLink { target: LinkTarget, new_tab: bool },
    Toast(String),
}

#[derive(Default)]
pub struct NoteOutput {
    pub events: Vec<NoteEvent>,
    pub hover_link: Option<(LinkTarget, Rect)>,
    pub request_save: bool,
    pub edited: bool,
}

impl NoteOutput {
    fn toast(&mut self, message: impl Into<String>) {
        self.events.push(NoteEvent::Toast(message.into()));
    }
}

// ---------------------------------------------------------------------------
// Layout job cache
// ---------------------------------------------------------------------------

#[derive(Clone, PartialEq, Eq)]
struct JobKey {
    content_hash: u64,
    cursor_line: usize,
    palette_sig: u64,
    size_bits: u32,
    font: theme::NoteFont,
    mode: u8,
    width_bits: u32,
    ppp_bits: u32,
    matches_sig: u64,
}

#[derive(Default)]
pub struct EditorCache {
    key: Option<JobKey>,
    galley: Option<Arc<Galley>>,
}

fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x1000_0000_01b3);
    }
    h
}

fn hash_str(s: &str) -> u64 {
    hash_bytes(s.as_bytes())
}

fn palette_sig(p: &Palette) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for c in [
        p.bg, p.panel, p.panel_hi, p.header, p.ember, p.flame, p.gold, p.crimson, p.blood,
        p.text, p.text_dim, p.text_faint, p.border, p.border_hot, p.selection, p.code_bg,
        p.active_bg, p.bg_grain,
    ] {
        h ^= u32::from_le_bytes(c.to_array()) as u64;
        h = h.wrapping_mul(0x1000_0000_01b3);
    }
    h
}

fn hash_matches(matches: &[(usize, usize)]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &(a, b) in matches {
        h ^= a as u64;
        h = h.wrapping_mul(0x1000_0000_01b3);
        h ^= b as u64;
        h = h.wrapping_mul(0x1000_0000_01b3);
    }
    h
}

// ---------------------------------------------------------------------------
// Top-level note view
// ---------------------------------------------------------------------------

pub fn show_note(ui: &mut Ui, tab: &mut NoteTabState, ctx: &mut NoteCtx) -> NoteOutput {
    let mut out = NoteOutput::default();
    let p = ctx.palette;
    let mode = tab.mode_override.unwrap_or(ctx.settings.editor.mode);

    if ctx.settings.editor.show_inline_title {
        let title = tab.title();
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add_space(18.0);
            ui.add(egui::Label::new(widgets::pxb(&title, 22.0, p.gold)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(16.0);
                widgets::badge(ui, p, mode.label().to_uppercase().as_str(), p.flame);
                if !tab.dirty {
                    widgets::badge(ui, p, "SAVED", p.text_faint);
                } else {
                    widgets::badge(ui, p, "UNSAVED", p.ember);
                }
            });
        });
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
        ui.painter().rect_filled(
            Rect::from_min_max(pos2(rect.left() + 16.0, rect.top()), pos2(rect.right() - 16.0, rect.top() + 1.0)),
            CornerRadius::ZERO,
            p.border,
        );
        dither::paint_dither_rule(ui.painter(), rect, p);
    }

    if tab.find.open {
        show_find_bar(ui, tab, ctx, &mut out);
    }

    match mode {
        EditorMode::Reading => {
            let doc = markdown::parse(&tab.content);
            let readable = ctx.settings.editor.readable_line_length;
            ScrollArea::vertical()
                .id_salt(("ruby-reading", ctx.tab_id))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    centered_column(ui, readable, 780.0, |ui| {
                        ui.add_space(14.0);
                        let mut rctx = ReaderCtx {
                            palette: ctx.palette,
                            vault: ctx.vault,
                            note_rel: &tab.rel,
                            settings: ctx.settings,
                            image_cache: &mut *ctx.image_cache,
                            depth: 0,
                        };
                        let rout = crate::reader::render_document(ui, &doc, &mut rctx);
                        out.hover_link = rout.hover_link;
                        for event in rout.events {
                            match event {
                                ReaderEvent::OpenPath { rel, new_tab } => {
                                    out.events.push(NoteEvent::OpenPath { rel, new_tab });
                                }
                                ReaderEvent::OpenLink { target, new_tab } => match &target {
                                    LinkTarget::Tag(tag) => {
                                        out.events.push(NoteEvent::OpenSearch(format!("tag:#{tag}")));
                                    }
                                    _ => {
                                        out.events.push(NoteEvent::OpenLink { target, new_tab });
                                    }
                                },
                                ReaderEvent::ToggleTask { line } => {
                                    if toggle_task_line(&mut tab.content, line) {
                                        tab.dirty = true;
                                        tab.last_edit_secs = ctx.time;
                                        tab.word_count = util::word_count(&tab.content);
                                        out.edited = true;
                                    }
                                }
                                ReaderEvent::CopyCode { code } => {
                                    ui.ctx().copy_text(code);
                                    out.toast("Copied code to clipboard");
                                }
                                ReaderEvent::Toast { message } => out.toast(message),
                            }
                        }
                        ui.add_space(60.0);
                    });
                });
        }
        EditorMode::Source | EditorMode::Live => {
            show_editor(ui, tab, ctx, mode, &mut out);
        }
    }
    out
}

fn centered_column(ui: &mut Ui, readable: bool, max_width: f32, add: impl FnOnce(&mut Ui)) {
    let avail = ui.available_width().max(240.0);
    let content_w = if readable {
        (avail - 32.0).min(max_width).max(200.0)
    } else {
        (avail - 32.0).max(200.0)
    };
    let margin = ((avail - content_w) * 0.5).max(16.0);
    ui.horizontal_top(|ui| {
        ui.add_space(margin);
        ui.vertical(|ui| {
            ui.set_width(content_w);
            add(ui);
        });
    });
}

fn toggle_task_line(content: &mut String, line: usize) -> bool {
    let (start, end) = util::line_char_range(content, line);
    let a = util::char_to_byte(content, start);
    let b = util::char_to_byte(content, end);
    let line_text = content[a..b].to_owned();
    for (needle, replacement) in [("[ ]", "[x]"), ("[x]", "[ ]"), ("[X]", "[ ]")] {
        if let Some(pos) = line_text.find(needle) {
            let byte_pos = a + pos;
            content.replace_range(byte_pos..byte_pos + 3, replacement);
            return true;
        }
    }
    false
}

// ---------------------------------------------------------------------------
// Find / replace bar
// ---------------------------------------------------------------------------

pub fn recompute_find(content: &str, find: &mut crate::workspace::FindState) {
    find.matches.clear();
    find.error = None;
    find.dirty = false;
    if find.query.is_empty() {
        find.current = 0;
        return;
    }
    if find.regex {
        let mut builder = RegexBuilder::new(&find.query);
        builder.case_insensitive(!find.case_sensitive).multi_line(true);
        match builder.build() {
            Ok(re) => {
                for m in re.find_iter(content) {
                    if m.end() > m.start() {
                        find.matches.push((
                            util::byte_to_char(content, m.start()),
                            util::byte_to_char(content, m.end()),
                        ));
                    }
                }
            }
            Err(e) => find.error = Some(e.to_string()),
        }
    } else {
        let haystack: String;
        let needle: String;
        if find.case_sensitive {
            haystack = content.to_owned();
            needle = find.query.clone();
        } else {
            haystack = content.to_lowercase();
            needle = find.query.to_lowercase();
        }
        if !needle.is_empty() {
            let mut from = 0usize;
            while from <= haystack.len() {
                let Some(rel) = haystack[from..].find(&needle) else { break };
                let start = from + rel;
                let end = start + needle.len();
                find.matches.push((
                    util::byte_to_char(content, start.min(content.len())),
                    util::byte_to_char(content, end.min(content.len())),
                ));
                from = end.max(start + 1);
            }
        }
    }
    if find.current >= find.matches.len() {
        find.current = 0;
    }
}

fn goto_match(tab: &mut NoteTabState, index: usize) {
    if tab.find.matches.is_empty() {
        return;
    }
    let idx = index % tab.find.matches.len();
    tab.find.current = idx;
    let (start, end) = tab.find.matches[idx];
    tab.ui.pending_select = Some((start, end));
    tab.pending_jump = Some(JumpTarget::Char(start));
    if matches!(tab.mode_override, Some(EditorMode::Reading)) {
        tab.mode_override = Some(EditorMode::Live);
    } else if tab.mode_override.is_none() && tab.find.open {
        // Ensure we are in an editable mode so the selection is visible.
        // Reading is detected below by the caller through pending_jump; the
        // caller fixes the mode when it sees a pending jump in Reading.
    }
}

fn show_find_bar(ui: &mut Ui, tab: &mut NoteTabState, ctx: &mut NoteCtx, out: &mut NoteOutput) {
    let p = ctx.palette;
    if tab.find.dirty {
        recompute_find(&tab.content, &mut tab.find);
    }
    Frame::NONE
        .fill(p.panel_hi)
        .stroke(Stroke::new(1.0, p.border))
        .inner_margin(Margin::symmetric(12, 6))
        .corner_radius(CornerRadius::ZERO)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let query_resp = if tab.find.focus_query {
                    let r = widgets::text_input(ui, p, &mut tab.find.query, "Find in note…", 220.0);
                    r.request_focus();
                    tab.find.focus_query = false;
                    r
                } else {
                    widgets::text_input(ui, p, &mut tab.find.query, "Find in note…", 220.0)
                };
                if query_resp.changed() {
                    tab.find.dirty = true;
                }
                if ui.input(|i| i.key_pressed(Key::Enter)) && query_resp.has_focus() {
                    let delta = if ui.input(|i| i.modifiers.shift) { -1isize } else { 1isize };
                    find_step(tab, delta);
                }
                if widgets::button(ui, p, if tab.find.case_sensitive { "Aa" } else { "aa" }, tab.find.case_sensitive).clicked() {
                    tab.find.case_sensitive = !tab.find.case_sensitive;
                    tab.find.dirty = true;
                }
                if widgets::button(ui, p, ".*", tab.find.regex).clicked() {
                    tab.find.regex = !tab.find.regex;
                    tab.find.dirty = true;
                }
                if widgets::icon_button(ui, p, Icon::Up, 12.0, false, "Previous match (Shift+Enter)").clicked() {
                    find_step(tab, -1);
                }
                if widgets::icon_button(ui, p, Icon::Down, 12.0, false, "Next match (Enter)").clicked() {
                    find_step(tab, 1);
                }
                let count = if let Some(err) = &tab.find.error {
                    format!("ERR: {}", truncate(&err.to_string(), 40))
                } else if tab.find.matches.is_empty() {
                    "0/0".to_owned()
                } else {
                    format!("{}/{}", tab.find.current + 1, tab.find.matches.len())
                };
                ui.add(egui::Label::new(widgets::mono(count, 12.0, p.text_dim)));
                if widgets::button(ui, p, "REPLACE", tab.find.replace_mode).clicked() {
                    tab.find.replace_mode = !tab.find.replace_mode;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::icon_button(ui, p, Icon::Close, 12.0, false, "Close find bar").clicked() {
                        tab.find.open = false;
                    }
                });
            });
            if tab.find.replace_mode {
                ui.horizontal(|ui| {
                    widgets::text_input(ui, p, &mut tab.find.replace, "Replace with…", 220.0);
                    if widgets::button(ui, p, "REPLACE", false).clicked() {
                        replace_current(tab);
                    }
                    if widgets::button(ui, p, "ALL", false).clicked() {
                        replace_all(tab);
                    }
                });
            }
        });
    let _ = (ctx, out);
}

fn truncate(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

pub fn find_step(tab: &mut NoteTabState, delta: isize) {
    if tab.find.matches.is_empty() {
        return;
    }
    let len = tab.find.matches.len() as isize;
    let next = ((tab.find.current as isize + delta) % len + len) % len;
    goto_match(tab, next as usize);
}

pub fn replace_current(tab: &mut NoteTabState) {
    if tab.find.matches.is_empty() {
        return;
    }
    if tab.find.current >= tab.find.matches.len() {
        tab.find.current = 0;
    }
    let (start, end) = tab.find.matches[tab.find.current];
    let a = util::char_to_byte(&tab.content, start);
    let b = util::char_to_byte(&tab.content, end);
    let replacement = tab.find.replace.clone();
    tab.content.replace_range(a..b, &replacement);
    tab.dirty = true;
    tab.word_count = util::word_count(&tab.content);
    tab.find.dirty = true;
    recompute_find(&tab.content, &mut tab.find);
    if !tab.find.matches.is_empty() {
        tab.find.current = tab.find.current.min(tab.find.matches.len() - 1);
        let (s, e) = tab.find.matches[tab.find.current];
        tab.ui.pending_select = Some((s, e));
        tab.pending_jump = Some(JumpTarget::Char(s));
    }
}

pub fn replace_all(tab: &mut NoteTabState) {
    if tab.find.matches.is_empty() {
        return;
    }
    let matches = tab.find.matches.clone();
    let replacement = tab.find.replace.clone();
    for &(start, end) in matches.iter().rev() {
        let a = util::char_to_byte(&tab.content, start);
        let b = util::char_to_byte(&tab.content, end);
        tab.content.replace_range(a..b, &replacement);
    }
    tab.dirty = true;
    tab.word_count = util::word_count(&tab.content);
    tab.find.current = 0;
    tab.find.dirty = true;
    recompute_find(&tab.content, &mut tab.find);
    tab.pending_jump = Some(JumpTarget::Char(0));
}

// ---------------------------------------------------------------------------
// Editor view
// ---------------------------------------------------------------------------

struct KeyOutcome {
    consumed_enter: bool,
}

fn show_editor(ui: &mut Ui, tab: &mut NoteTabState, ctx: &mut NoteCtx, mode: EditorMode, out: &mut NoteOutput) {
    let p = *ctx.palette;
    let size = ctx.settings.editor.font_size.clamp(11.0, 28.0);
    let readable = ctx.settings.editor.readable_line_length;
    let numbered = ctx.settings.editor.line_numbers;
    let editor_id = ui.make_persistent_id(("ruby-editor", ctx.tab_id));
    let editor_focused = ui.memory(|m| m.has_focus(editor_id));

    let key_outcome = if editor_focused {
        handle_editor_keys(ui, tab, ctx, out)
    } else {
        KeyOutcome {
            consumed_enter: false,
        }
    };
    let enter_pressed = editor_focused
        && !key_outcome.consumed_enter
        && ui.input(|i| i.key_pressed(Key::Enter))
        && !ui.input(|i| i.modifiers.shift);

    // Resolve any pending jump / selection into a target char index.
    let jump_target: Option<usize> = if let Some(target) = tab.pending_jump.take() {
        Some(resolve_jump(tab, &target))
    } else if let Some((start, _)) = tab.ui.pending_select.take() {
        tab.ui.pending_select = None;
        Some(start)
    } else {
        None
    };

    let starts = util::line_starts(&tab.content);
    let cursor_line = util::byte_to_line(
        &starts,
        util::char_to_byte(&tab.content, tab.cursor_char),
    );
    let before_hash = hash_str(&tab.content);
    let readable_max = 820.0f32;
    let find_active = tab.find.open && !tab.find.query.is_empty() && !tab.find.matches.is_empty();
    let find_matches = tab.find.matches.clone();
    let find_current = tab.find.current;
    let settings_editor = ctx.settings.editor.clone();
    let first_focus = !tab.ui.initialised;
    let mut cache = std::mem::take(&mut tab.cache);
    let time = ctx.time;
    let mut caret_pos: Option<egui::Pos2> = None;
    let mut focused_after = false;

    ScrollArea::vertical()
        .id_salt(("ruby-note-scroll", ctx.tab_id))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            centered_column(ui, readable, readable_max, |ui| {
                ui.add_space(16.0);
                let width = ui.available_width();
                let digits = util::line_count(&tab.content).max(10).to_string().len();
                let gutter_w = if numbered {
                    12.0 + digits as f32 * (size * 0.62)
                } else {
                    0.0
                };
                let column_w = (width - gutter_w).max(140.0);

                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let (gutter_rect, _) = ui.allocate_exact_size(vec2(gutter_w, 0.0), Sense::hover());
                    let painter = ui.painter().clone();
                    let active_ink = painter.add(Shape::Noop);

                    let mut layouter = |ui: &Ui, buf: &dyn egui::TextBuffer, wrap_width: f32| -> Arc<Galley> {
                        let text = buf.as_str();
                        let wrap = if wrap_width.is_finite() && wrap_width > 1.0 {
                            wrap_width
                        } else {
                            column_w
                        };
                        let key = JobKey {
                            content_hash: hash_str(text),
                            cursor_line,
                            palette_sig: palette_sig(&p),
                            size_bits: size.to_bits(),
                            font: settings_editor.font,
                            mode: if matches!(mode, EditorMode::Source) { 0 } else { 1 },
                            width_bits: wrap.to_bits(),
                            ppp_bits: ui.ctx().pixels_per_point().to_bits(),
                            matches_sig: hash_matches(&find_matches) ^ ((find_current as u64) << 32),
                        };
                        if cache.key.as_ref() != Some(&key) || cache.galley.is_none() {
                            let job = if matches!(mode, EditorMode::Source) {
                                build_source_job(
                                    text,
                                    settings_editor.font,
                                    size,
                                    &p,
                                    wrap,
                                    if find_active { &find_matches } else { &[] },
                                    find_current,
                                )
                            } else {
                                build_live_job(
                                    text,
                                    cursor_line,
                                    size,
                                    &p,
                                    wrap,
                                    &settings_editor,
                                    if find_active { &find_matches } else { &[] },
                                    find_current,
                                )
                            };
                            let galley = ui.fonts_mut(|f| f.layout_job(job));
                            cache.galley = Some(galley);
                            cache.key = Some(key);
                        }
                        cache.galley.clone().unwrap()
                    };

                    let editor = TextEdit::multiline(&mut tab.content)
                        .id(editor_id)
                        .desired_width(column_w)
                        .desired_rows(20)
                        .frame(Frame::NONE)
                        .margin(Margin::symmetric(if numbered { 10 } else { 0 }, 0))
                        .lock_focus(true)
                        .layouter(&mut layouter)
                        .show(ui);
                    drop(layouter);
                    tab.cache = cache;

                    let response = editor.response.response.clone();
                    if let Some(range) = editor.cursor_range {
                        tab.cursor_char = range.primary.index.0;
                        let sorted = range.as_sorted_char_range();
                        tab.selection = if sorted.start == sorted.end {
                            None
                        } else {
                            Some((sorted.start.0, sorted.end.0))
                        };
                    }

                    if let Some(target) = jump_target {
                        let mut state = editor.state.clone();
                        let range = if let Some((s, e)) = tab.ui.pending_select.take() {
                            CCursorRange::two(CCursor::new(s), CCursor::new(e))
                        } else {
                            CCursorRange::one(CCursor::new(target))
                        };
                        state.cursor.set_char_range(Some(range));
                        state.store(ui.ctx(), editor_id);
                        response.request_focus();
                        tab.cursor_char = target;
                        let sorted = range.as_sorted_char_range();
                        tab.selection = if sorted.start == sorted.end {
                            None
                        } else {
                            Some((sorted.start.0, sorted.end.0))
                        };
                        let rect = editor
                            .galley
                            .pos_from_cursor(CCursor::new(target))
                            .translate(editor.galley_pos.to_vec2());
                        ui.scroll_to_rect(rect, Some(Align::Center));
                    }
                    if first_focus {
                        response.request_focus();
                        tab.ui.initialised = true;
                    }
                    focused_after = response.has_focus();

                    // Caret position for autocomplete popups.
                    let caret = editor
                        .galley
                        .pos_from_cursor(CCursor::new(tab.cursor_char.min(tab.content.chars().count())))
                        .translate(editor.galley_pos.to_vec2());
                    caret_pos = Some(pos2(caret.left(), caret.bottom() + 2.0));
                    tab.ui.caret_popup_pos = caret_pos;

                    // Active line + line numbers, painted under/next to the text.
                    let galley_pos = editor.galley_pos;
                    let rows = &editor.galley.rows;
                    let cursor = CCursor::new(tab.cursor_char.min(tab.content.chars().count()));
                    let current_row = editor.galley.layout_from_cursor(cursor).row;
                    if let Some(row) = rows.get(current_row) {
                        painter.set(
                            active_ink,
                            Shape::rect_filled(
                                Rect::from_min_max(
                                    pos2(gutter_rect.left(), galley_pos.y + row.pos.y),
                                    pos2(
                                        gutter_rect.left() + gutter_w + column_w,
                                        galley_pos.y + row.pos.y + row.size.y,
                                    ),
                                ),
                                CornerRadius::ZERO,
                                p.panel,
                            ),
                        );
                    }
                    if numbered {
                        let clip = painter.clip_rect();
                        let first = rows.partition_point(|r| {
                            galley_pos.y + r.pos.y + r.size.y < clip.top()
                        });
                        let mut line_no = 1 + rows[..first].iter().filter(|r| r.ends_with_newline).count();
                        let current_line_no =
                            Some(current_row).map(|i| 1 + rows[..i].iter().filter(|r| r.ends_with_newline).count());
                        let number_font = theme::mono(size * 0.72);
                        for row in rows.iter().skip(first) {
                            let y = galley_pos.y + row.pos.y;
                            if y > clip.bottom() {
                                break;
                            }
                            let is_current = Some(line_no) == current_line_no;
                            painter.text(
                                pos2(gutter_rect.right() - 6.0, y + 1.0),
                                Align2::RIGHT_TOP,
                                line_no.to_string(),
                                number_font.clone(),
                                if is_current { p.ember } else { p.text_faint },
                            );
                            if row.ends_with_newline {
                                line_no += 1;
                            }
                        }
                        // Dithered gutter rule.
                        painter.rect_filled(
                            Rect::from_min_max(
                                pos2(gutter_rect.right() - 1.0, galley_pos.y),
                                pos2(gutter_rect.right(), galley_pos.y + editor.galley.size().y.max(40.0)),
                            ),
                            CornerRadius::ZERO,
                            p.border,
                        );
                    }
                });
                ui.add_space(80.0);
            });
        });

    // Content change detection.
    if hash_str(&tab.content) != before_hash {
        tab.dirty = true;
        tab.last_edit_secs = time;
        tab.word_count = util::word_count(&tab.content);
        out.edited = true;
        if enter_pressed {
            auto_continue_list(ui, tab, editor_id);
        }
    }

    // Autocomplete popup (wiki links, tags, headings).
    if focused_after && ctx.settings.editor.wikilink_autocomplete {
        update_autocomplete(ui, tab, ctx, time);
        render_autocomplete(ui, tab, ctx, caret_pos);
    } else if !focused_after {
        tab.autocomplete.kind = None;
        tab.autocomplete.items.clear();
    }

    // Auto-save request.
    if tab.dirty && ctx.settings.editor.auto_save_ms > 0 && time - tab.last_edit_secs >= ctx.settings.editor.auto_save_ms as f64 / 1000.0 {
        out.request_save = true;
    }
}

// ---------------------------------------------------------------------------
// Jump targets
// ---------------------------------------------------------------------------

fn resolve_jump(tab: &NoteTabState, target: &JumpTarget) -> usize {
    let max = tab.content.chars().count();
    match target {
        JumpTarget::Char(c) => (*c).min(max),
        JumpTarget::Line(line) => util::line_start_char(&tab.content, *line),
        JumpTarget::Heading(h) => {
            let needle = h.trim().trim_start_matches('#').trim().to_lowercase();
            for (i, line) in tab.content.lines().enumerate() {
                if let Some((_, _, text)) = heading_info(line) {
                    if text.trim().to_lowercase() == needle {
                        return util::line_start_char(&tab.content, i);
                    }
                }
            }
            0
        }
    }
}

// ---------------------------------------------------------------------------
// Live Preview / Source layout jobs
// ---------------------------------------------------------------------------

fn heading_info(line: &str) -> Option<(usize, u8, &str)> {
    let t = line.trim_start();
    let spaces = line.len() - t.len();
    let level = t.chars().take_while(|&c| c == '#').count();
    if level == 0 || level > 6 {
        return None;
    }
    let rest = &t[level..];
    if !(rest.is_empty() || rest.starts_with(' ') || rest.starts_with('\t')) {
        return None;
    }
    let ws = rest.len() - rest.trim_start_matches([' ', '\t']).len();
    let marker_end = spaces + level + ws;
    Some((marker_end, level as u8, &line[marker_end..]))
}

fn build_source_job(
    text: &str,
    font: theme::NoteFont,
    size: f32,
    p: &Palette,
    width: f32,
    matches: &[(usize, usize)],
    current: usize,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    job.break_on_newline = true;
    let mut fmt = TextFormat::simple(font.font(size, false), p.text);
    fmt.background = Color32::TRANSPARENT;
    job.append(text, 0.0, fmt);
    if !matches.is_empty() {
        let byte_matches: Vec<(usize, usize)> = matches
            .iter()
            .map(|&(s, e)| (util::char_to_byte(text, s), util::char_to_byte(text, e)))
            .collect();
        apply_match_overlays(&mut job, &byte_matches, current, p);
    }
    job
}

fn apply_match_overlays(job: &mut LayoutJob, matches: &[(usize, usize)], current: usize, p: &Palette) {
    if matches.is_empty() {
        return;
    }
    let mut out: Vec<LayoutSection> = Vec::with_capacity(job.sections.len() + matches.len() * 2);
    for section in job.sections.drain(..) {
        let rs = section.byte_range.start.0;
        let re = section.byte_range.end.0;
        let mut cuts: Vec<usize> = vec![rs, re];
        for &(ms, me) in matches {
            if me <= rs || ms >= re {
                continue;
            }
            cuts.push(ms.clamp(rs, re));
            cuts.push(me.clamp(rs, re));
        }
        cuts.sort_unstable();
        cuts.dedup();
        for pair in cuts.windows(2) {
            if pair[0] >= pair[1] {
                continue;
            }
            let mut sec = section.clone();
            sec.byte_range = ByteIndex(pair[0])..ByteIndex(pair[1]);
            if let Some(mi) = matches
                .iter()
                .position(|&(ms, me)| pair[0] >= ms && pair[1] <= me && pair[0] < me)
            {
                if mi == current {
                    sec.format.background = p.crimson;
                    sec.format.color = p.text;
                } else {
                    sec.format.background = p.selection;
                }
            }
            out.push(sec);
        }
    }
    job.sections = out;
}

#[derive(Clone)]
#[allow(dead_code)]
struct TextStyleSpec {
    font: FontId,
    bold_font: FontId,
    mono: FontId,
    mono_bold: FontId,
    size: f32,
    color: Color32,
    marker: Color32,
    link: Color32,
    code: Color32,
    code_bg: Color32,
    strike: Color32,
    tag: Color32,
    underline: Color32,
}

impl TextStyleSpec {
    fn body(face: theme::NoteFont, p: &Palette, size: f32, marker: Color32) -> Self {
        Self {
            font: face.font(size, false),
            bold_font: face.font(size, true),
            mono: theme::mono((size * 0.9).max(10.0)),
            mono_bold: theme::mono_bold((size * 0.9).max(10.0)),
            size,
            color: p.text,
            marker,
            link: p.flame,
            code: p.gold,
            code_bg: p.code_bg,
            strike: p.text_dim,
            tag: p.gold,
            underline: p.ember,
        }
    }
}

fn push_fmt(
    job: &mut LayoutJob,
    text: &str,
    st: &TextStyleSpec,
    bold: bool,
    italic: bool,
    strike: bool,
    highlight: bool,
    code: bool,
    color_override: Option<Color32>,
) {
    if text.is_empty() {
        return;
    }
    let font = if code {
        if bold { st.mono_bold.clone() } else { st.mono.clone() }
    } else if bold {
        st.bold_font.clone()
    } else {
        st.font.clone()
    };
    let mut fmt = TextFormat::simple(font, color_override.unwrap_or(if code { st.code } else { st.color }));
    fmt.italics = italic;
    if strike {
        fmt.strikethrough = Stroke::new(1.0, st.strike);
    }
    if highlight {
        fmt.background = theme::CRIMSON.blood;
    }
    if code {
        fmt.background = st.code_bg;
    }
    job.append(text, 0.0, fmt);
}

fn push_marker(job: &mut LayoutJob, text: &str, st: &TextStyleSpec) {
    if text.is_empty() {
        return;
    }
    let fmt = TextFormat::simple(st.font.clone(), st.marker);
    job.append(text, 0.0, fmt);
}

fn push_inline_styled(job: &mut LayoutJob, text: &str, st: &TextStyleSpec, p: &Palette) {
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut plain_start = 0usize;

    fn flush_plain(job: &mut LayoutJob, text: &str, from: usize, to: usize, st: &TextStyleSpec) {
        if to > from {
            push_fmt(job, &text[from..to], st, false, false, false, false, false, None);
        }
    }

    while i < len {
        let rest = &text[i..];
        let ch = rest.chars().next().unwrap();
        let ch_len = ch.len_utf8();
        // Bold **...**
        if rest.starts_with("**") {
            if let Some(close) = text[i + 2..].find("**") {
                let close_abs = i + 2 + close;
                if close_abs > i + 2 {
                    flush_plain(job, text, plain_start, i, st);
                    push_marker(job, "**", st);
                    let inner = &text[i + 2..close_abs];
                    push_fmt(job, inner, st, true, false, false, false, false, None);
                    push_marker(job, "**", st);
                    i = close_abs + 2;
                    plain_start = i;
                    continue;
                }
            }
        }
        if rest.starts_with("__") {
            if let Some(close) = text[i + 2..].find("__") {
                let close_abs = i + 2 + close;
                if close_abs > i + 2 {
                    flush_plain(job, text, plain_start, i, st);
                    push_marker(job, "__", st);
                    let inner = &text[i + 2..close_abs];
                    push_fmt(job, inner, st, true, false, false, false, false, None);
                    push_marker(job, "__", st);
                    i = close_abs + 2;
                    plain_start = i;
                    continue;
                }
            }
        }
        // Italic *...*
        if ch == '*' && !rest.starts_with("**") {
            if let Some(close) = text[i + 1..].find('*') {
                let close_abs = i + 1 + close;
                if !text[i + 1..close_abs].ends_with('*') && close_abs > i + 1 {
                    flush_plain(job, text, plain_start, i, st);
                    push_marker(job, "*", st);
                    push_fmt(job, &text[i + 1..close_abs], st, false, true, false, false, false, None);
                    push_marker(job, "*", st);
                    i = close_abs + 1;
                    plain_start = i;
                    continue;
                }
            }
        }
        if ch == '_' {
            let prev_ok = i == 0 || !text[..i].chars().next_back().map(|c| c.is_alphanumeric()).unwrap_or(false);
            if prev_ok {
                if let Some(close) = text[i + 1..].find('_') {
                    let close_abs = i + 1 + close;
                    if close_abs > i + 1 {
                        flush_plain(job, text, plain_start, i, st);
                        push_marker(job, "_", st);
                        push_fmt(job, &text[i + 1..close_abs], st, false, true, false, false, false, None);
                        push_marker(job, "_", st);
                        i = close_abs + 1;
                        plain_start = i;
                        continue;
                    }
                }
            }
        }
        // Inline code
        if ch == '`' {
            if let Some(close) = text[i + 1..].find('`') {
                let close_abs = i + 1 + close;
                flush_plain(job, text, plain_start, i, st);
                push_marker(job, "`", st);
                push_fmt(job, &text[i + 1..close_abs], st, false, false, false, false, true, None);
                push_marker(job, "`", st);
                i = close_abs + 1;
                plain_start = i;
                continue;
            }
        }
        // Highlight ==...==
        if rest.starts_with("==") {
            if let Some(close) = text[i + 2..].find("==") {
                let close_abs = i + 2 + close;
                if close_abs > i + 2 {
                    flush_plain(job, text, plain_start, i, st);
                    push_marker(job, "==", st);
                    push_fmt(job, &text[i + 2..close_abs], st, false, false, false, true, false, None);
                    push_marker(job, "==", st);
                    i = close_abs + 2;
                    plain_start = i;
                    continue;
                }
            }
        }
        // Strike ~~...~~
        if rest.starts_with("~~") {
            if let Some(close) = text[i + 2..].find("~~") {
                let close_abs = i + 2 + close;
                if close_abs > i + 2 {
                    flush_plain(job, text, plain_start, i, st);
                    push_marker(job, "~~", st);
                    push_fmt(job, &text[i + 2..close_abs], st, false, false, true, false, false, None);
                    push_marker(job, "~~", st);
                    i = close_abs + 2;
                    plain_start = i;
                    continue;
                }
            }
        }
        // Comments %%...%%
        if rest.starts_with("%%") {
            if let Some(close) = text[i + 2..].find("%%") {
                let close_abs = i + 2 + close;
                flush_plain(job, text, plain_start, i, st);
                let fmt = TextFormat::simple(st.font.clone(), st.marker);
                job.append(&text[i..close_abs + 2], 0.0, fmt);
                i = close_abs + 2;
                plain_start = i;
                continue;
            }
        }
        // Wiki links [[target#heading|alias]] / ![[...]]
        if rest.starts_with("[[") || rest.starts_with("![[") {
            let open = if rest.starts_with("![[") { i + 3 } else { i + 2 };
            if let Some(close) = text[open..].find("]]") {
                let close_abs = open + close;
                flush_plain(job, text, plain_start, i, st);
                if open == i + 3 {
                    push_marker(job, "!", st);
                }
                push_marker(job, "[[", st);
                let inner = &text[open..close_abs];
                let (target_part, alias) = match inner.split_once('|') {
                    Some((a, b)) => (a, Some(b)),
                    None => (inner, None),
                };
                let (target, heading) = match target_part.split_once('#') {
                    Some((t, h)) => (t, Some(h)),
                    None => (target_part, None),
                };
                if !target.is_empty() {
                    let mut fmt = TextFormat::simple(st.bold_font.clone(), st.link);
                    fmt.underline = Stroke::new(1.0, st.underline);
                    job.append(target, 0.0, fmt);
                }
                if let Some(h) = heading {
                    push_marker(job, "#", st);
                    let fmt = TextFormat::simple(st.bold_font.clone(), st.tag);
                    job.append(h, 0.0, fmt);
                }
                if let Some(a) = alias {
                    push_marker(job, "|", st);
                    let fmt = TextFormat::simple(st.font.clone(), st.color);
                    job.append(a, 0.0, fmt);
                }
                push_marker(job, "]]", st);
                i = close_abs + 2;
                plain_start = i;
                continue;
            }
        }
        // Markdown links / images [text](url)
        if ch == '[' || rest.starts_with("![") {
            let open = if ch == '!' { i + 1 } else { i };
            if let Some(close_bracket) = text[open + 1..].find(']') {
                let close_abs = open + 1 + close_bracket;
                if text[close_abs + 1..].starts_with('(') {
                    if let Some(close_paren) = text[close_abs + 2..].find(')') {
                        let end = close_abs + 2 + close_paren;
                        flush_plain(job, text, plain_start, i, st);
                        if ch == '!' {
                            push_marker(job, "!", st);
                        }
                        push_marker(job, "[", st);
                        let mut fmt = TextFormat::simple(st.bold_font.clone(), st.link);
                        fmt.underline = Stroke::new(1.0, st.underline);
                        job.append(&text[open + 1..close_abs], 0.0, fmt);
                        push_marker(job, "](", st);
                        let fmt = TextFormat::simple(st.mono.clone(), st.strike);
                        job.append(&text[close_abs + 2..end], 0.0, fmt);
                        push_marker(job, ")", st);
                        i = end + 1;
                        plain_start = i;
                        continue;
                    }
                }
            }
        }
        // Tags
        if ch == '#' {
            let prev_ok = i == 0
                || text[..i]
                    .chars()
                    .next_back()
                    .map(|c| c.is_whitespace() || matches!(c, '(' | '[' | '{' | '>'))
                    .unwrap_or(true);
            let mut end = i + 1;
            while end < len {
                let c = text[end..].chars().next().unwrap();
                if c.is_alphanumeric() || matches!(c, '_' | '-' | '/') {
                    end += c.len_utf8();
                } else {
                    break;
                }
            }
            let tag = &text[i + 1..end];
            if prev_ok && !tag.is_empty() && tag.chars().any(|c| c.is_alphabetic()) {
                flush_plain(job, text, plain_start, i, st);
                let fmt = TextFormat::simple(st.bold_font.clone(), st.tag);
                job.append(&text[i..end], 0.0, fmt);
                i = end;
                plain_start = i;
                continue;
            }
        }
        // Inline math $...$
        if ch == '$' && i + 1 < len && !rest.starts_with("$$") {
            if let Some(close) = text[i + 1..].find('$') {
                let close_abs = i + 1 + close;
                if close_abs > i + 1 {
                    flush_plain(job, text, plain_start, i, st);
                    push_marker(job, "$", st);
                    push_fmt(job, &text[i + 1..close_abs], st, false, false, false, false, true, Some(p.gold));
                    push_marker(job, "$", st);
                    i = close_abs + 1;
                    plain_start = i;
                    continue;
                }
            }
        }
        i += ch_len;
    }
    flush_plain(job, text, plain_start, len, st);
}

fn parse_list_prefix(line: &str) -> Option<(usize, usize, bool, u64, char, Option<usize>)> {
    // Returns (indent_bytes, marker_end_bytes, ordered, number, delim, task_end_bytes)
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
        i += 1;
    }
    let indent_end = i;
    let rest = &line[i..];
    let mut end;
    let mut ordered = false;
    let mut number = 0u64;
    let mut delim = ' ';
    if let Some(first) = rest.chars().next() {
        if matches!(first, '-' | '*' | '+') {
            let after = &rest[1..];
            if after.is_empty() {
                return None;
            }
            if after.starts_with(' ') || after.starts_with('\t') {
                end = i + 1;
                while end < bytes.len() && (bytes[end] == b' ' || bytes[end] == b'\t') {
                    end += 1;
                }
            } else {
                return None;
            }
        } else if first.is_ascii_digit() {
            let digits = rest.chars().take_while(|c| c.is_ascii_digit()).count();
            let after = &rest[digits..];
            if let Some(c) = after.chars().next() {
                if c == '.' || c == ')' {
                    let after2 = &after[1..];
                    if after2.starts_with(' ') || after2.starts_with('\t') {
                        ordered = true;
                        number = rest[..digits].parse().unwrap_or(1);
                        delim = c;
                        end = i + digits + 1;
                        while end < bytes.len() && (bytes[end] == b' ' || bytes[end] == b'\t') {
                            end += 1;
                        }
                    } else {
                        return None;
                    }
                } else {
                    return None;
                }
            } else {
                return None;
            }
        } else {
            return None;
        }
    } else {
        return None;
    }
    let mut task_end = None;
    if line[end..].starts_with("[ ] ") || line[end..].starts_with("[x] ") || line[end..].starts_with("[X] ") {
        task_end = Some(end + 4);
    } else if matches!(&line[end..], "[ ]" | "[x]" | "[X]") {
        task_end = Some(bytes.len());
    }
    Some((indent_end, end, ordered, number, delim, task_end))
}

fn build_live_job(
    text: &str,
    cursor_line: usize,
    size: f32,
    p: &Palette,
    width: f32,
    editor_settings: &EditorSettings,
    matches: &[(usize, usize)],
    current: usize,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    job.break_on_newline = true;

    let mut in_code = false;
    let mut code_lang = String::new();
    let mut in_frontmatter = false;
    let mut front_seen = false;
    let lines: Vec<&str> = text.split('\n').collect();

    for (idx, raw_line) in lines.iter().enumerate() {
        let line = *raw_line;
        let is_cursor = idx == cursor_line;
        let marker_color = if is_cursor { p.text_dim } else { p.text_faint };
        let base_style = TextStyleSpec::body(editor_settings.font, p, size, marker_color);
        let trimmed = line.trim_start();
        let mut line_font = base_style.font.clone();

        // Frontmatter block.
        if idx == 0 && line.trim() == "---" && !front_seen {
            in_frontmatter = true;
            front_seen = true;
            push_marker(&mut job, line, &TextStyleSpec::body(editor_settings.font, p, size, p.text_faint));
            append_newline(&mut job, &base_style, line_font.clone(), idx + 1 < lines.len());
            continue;
        }
        if in_frontmatter {
            let st = TextStyleSpec::body(editor_settings.font, p, size, p.text_faint);
            if line.trim() == "---" || line.trim() == "..." {
                in_frontmatter = false;
            }
            push_marker(&mut job, line, &st);
            append_newline(&mut job, &st, st.font.clone(), idx + 1 < lines.len());
            continue;
        }

        // Fences.
        let fence_char = trimmed.chars().next().filter(|c| *c == '`' || *c == '~');
        let fence_len = fence_char
            .map(|c| trimmed.chars().take_while(|&x| x == c).count())
            .unwrap_or(0);
        if fence_len >= 3 && !in_code {
            in_code = true;
            code_lang = trimmed[fence_len..]
                .trim()
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_matches(|c| c == '{' || c == '}' || c == '.')
                .to_owned();
            let st = TextStyleSpec::body(editor_settings.font, p, size, p.text_faint);
            let fmt = TextFormat::simple(theme::mono(size * 0.86), p.text_faint);
            job.append(line, 0.0, fmt);
            append_newline(&mut job, &st, theme::mono(size * 0.86), idx + 1 < lines.len());
            continue;
        }
        if in_code && fence_len >= 3 && fence_char.is_some() && trimmed[fence_len..].trim().is_empty() {
            in_code = false;
            let st = TextStyleSpec::body(editor_settings.font, p, size, p.text_faint);
            let fmt = TextFormat::simple(theme::mono(size * 0.86), p.text_faint);
            job.append(line, 0.0, fmt);
            append_newline(&mut job, &st, theme::mono(size * 0.86), idx + 1 < lines.len());
            continue;
        }
        if in_code {
            let code_size = (size * 0.86).max(10.0);
            let code_job = markdown::highlight_code(&code_lang, line, p, code_size, f32::INFINITY);
            for section in &code_job.sections {
                let piece = &code_job.text[section.byte_range.start.0..section.byte_range.end.0];
                let mut fmt = section.format.clone();
                fmt.background = p.code_bg;
                job.append(piece, 0.0, fmt);
            }
            append_newline(&mut job, &base_style, theme::mono(code_size), idx + 1 < lines.len());
            continue;
        }

        // Headings.
        if let Some((marker_end, level, heading_text)) = heading_info(line) {
            let hashes_len = line.trim_start().chars().take_while(|&c| c == '#').count();
            let leading_spaces = line.len() - line.trim_start().len();
            let hash_end = leading_spaces + hashes_len;
            // Style the leading hashes + whitespace.
            let hash_fmt = TextFormat::simple(theme::pixel_bold((size * 0.9).max(11.0)), p.ember);
            job.append(&line[..hash_end], 0.0, hash_fmt);
            push_marker(&mut job, &line[hash_end..marker_end], &base_style);
            let (hsize, hfont, hbold, hcolor): (f32, FontId, FontId, Color32) = match level {
                1 => (24.0, theme::pixel_bold(24.0), theme::pixel_bold(24.0), p.gold),
                2 => (19.0, theme::pixel_bold(19.0), theme::pixel_bold(19.0), p.gold),
                3 => (16.0, theme::pixel_bold(16.0), theme::pixel_bold(16.0), p.flame),
                4 => (16.0, theme::bold(16.0), theme::bold(16.0), p.text),
                5 => (15.0, theme::bold(15.0), theme::bold(15.0), p.text),
                _ => (13.0, theme::bold(13.0), theme::bold(13.0), p.text_dim),
            };
            let hstyle = TextStyleSpec {
                font: hfont.clone(),
                bold_font: hbold.clone(),
                mono: theme::mono((hsize * 0.72).max(10.0)),
                mono_bold: theme::mono_bold((hsize * 0.72).max(10.0)),
                size: hsize,
                color: hcolor,
                marker: marker_color,
                link: p.flame,
                code: p.gold,
                code_bg: p.code_bg,
                strike: p.text_dim,
                tag: p.gold,
                underline: p.ember,
            };
            push_inline_styled(&mut job, heading_text, &hstyle, p);
            line_font = hfont;
            append_newline(&mut job, &hstyle, line_font.clone(), idx + 1 < lines.len());
            continue;
        }

        // Horizontal rule.
        let compact: String = line.chars().filter(|c| !c.is_whitespace()).collect();
        if compact.len() >= 3
            && matches!(compact.chars().next(), Some('-' | '*' | '_'))
            && compact.chars().all(|c| c == compact.chars().next().unwrap())
        {
            let fmt = TextFormat::simple(theme::mono(size * 0.8), p.ember);
            job.append(line, 0.0, fmt);
            append_newline(&mut job, &base_style, line_font.clone(), idx + 1 < lines.len());
            continue;
        }

        // Blockquote prefix.
        let trimmed_quote = line.trim_start();
        if trimmed_quote.starts_with('>') {
            let lead = line.len() - trimmed_quote.len();
            push_marker(&mut job, &line[..lead], &base_style);
            let mut prefix_end = lead + 1;
            if line[prefix_end..].starts_with(' ') {
                prefix_end += 1;
            }
            let fmt = TextFormat::simple(theme::bold(size), p.ember);
            job.append(&line[lead..prefix_end], 0.0, fmt);
            let mut qstyle = TextStyleSpec::body(editor_settings.font, p, size, marker_color);
            qstyle.color = p.text_dim;
            push_inline_styled(&mut job, &line[prefix_end..], &qstyle, p);
            append_newline(&mut job, &qstyle, line_font.clone(), idx + 1 < lines.len());
            continue;
        }

        // List markers and tasks.
        if let Some((indent_end, marker_end, _ordered, _number, _delim, task_end)) = parse_list_prefix(line) {
            job.append(&line[..indent_end], 0.0, TextFormat::simple(base_style.font.clone(), base_style.color));
            let fmt = TextFormat::simple(theme::bold(size), p.flame);
            job.append(&line[indent_end..marker_end], 0.0, fmt);
            let mut rest_from = marker_end;
            if let Some(task_end) = task_end {
                // "[ ] " / "[x] "
                let task_slice = &line[marker_end..task_end];
                if task_slice.len() >= 3 {
                    push_marker(&mut job, "[", &base_style);
                    let mark = &task_slice[1..2];
                    let checked = mark == "x" || mark == "X";
                    let fmt = TextFormat::simple(
                        theme::bold(size),
                        if checked { p.ember } else { p.text_dim },
                    );
                    job.append(mark, 0.0, fmt);
                    push_marker(&mut job, "]", &base_style);
                    job.append(&line[marker_end + 3..task_end], 0.0, TextFormat::simple(base_style.font.clone(), base_style.color));
                }
                rest_from = task_end;
            }
            push_inline_styled(&mut job, &line[rest_from..], &base_style, p);
            append_newline(&mut job, &base_style, line_font.clone(), idx + 1 < lines.len());
            continue;
        }

        // Ordinary line.
        push_inline_styled(&mut job, line, &base_style, p);
        append_newline(&mut job, &base_style, line_font.clone(), idx + 1 < lines.len());
    }

    if !matches.is_empty() {
        let byte_matches: Vec<(usize, usize)> = matches
            .iter()
            .map(|&(s, e)| (util::char_to_byte(text, s), util::char_to_byte(text, e)))
            .collect();
        apply_match_overlays(&mut job, &byte_matches, current, p);
    }
    job
}

fn append_newline(job: &mut LayoutJob, st: &TextStyleSpec, font: FontId, more_lines: bool) {
    if !more_lines {
        return;
    }
    let mut fmt = TextFormat::simple(font, st.color);
    fmt.background = Color32::TRANSPARENT;
    job.append("\n", 0.0, fmt);
}

// The caller appends each line, then `append_newline` inserts the separator.
// Because the separator is inserted after each line, the final split element
// would add one newline too many; trim it at the end by tracking the source
// length. To keep this simple and exact, rebuild with a post-trim below.

// ---------------------------------------------------------------------------
// Editing helpers: keyboard, formatting, indentation, list continuation
// ---------------------------------------------------------------------------

fn handle_editor_keys(ui: &mut Ui, tab: &mut NoteTabState, ctx: &mut NoteCtx, out: &mut NoteOutput) -> KeyOutcome {
    let mut outcome = KeyOutcome {
        consumed_enter: false,
    };

    // Autocomplete navigation.
    if tab.autocomplete.kind.is_some() && !tab.autocomplete.items.is_empty() {
        let len = tab.autocomplete.items.len();
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown)) {
            tab.autocomplete.selected = (tab.autocomplete.selected + 1) % len;
            return outcome;
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp)) {
            tab.autocomplete.selected = (tab.autocomplete.selected + len - 1) % len;
            return outcome;
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            tab.autocomplete.kind = None;
            tab.autocomplete.items.clear();
            return outcome;
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
            outcome.consumed_enter = true;
            accept_autocomplete(ui, tab, ctx);
            return outcome;
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Tab)) {
            accept_autocomplete(ui, tab, ctx);
            return outcome;
        }
    }

    // Tab / Shift+Tab indentation.
    let shift = ui.input(|i| i.modifiers.shift);
    if shift && ui.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::Tab)) {
        indent_selection(tab, true, ctx.settings.editor.indent_size, ctx.time);
        return outcome;
    }
    if !shift && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Tab)) {
        indent_selection(tab, false, ctx.settings.editor.indent_size, ctx.time);
        return outcome;
    }

    // Formatting shortcuts.
    let bold = ui.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::B)));
    if bold {
        wrap_selection(tab, "**", "**", ctx.time);
        return outcome;
    }
    let italic = ui.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::I)));
    if italic {
        wrap_selection(tab, "*", "*", ctx.time);
        return outcome;
    }
    let code = ui.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::K)));
    if code {
        wrap_selection(tab, "`", "`", ctx.time);
        return outcome;
    }
    let _ = out;
    outcome
}

fn wrap_selection(tab: &mut NoteTabState, before: &str, after: &str, now: f64) {
    let (start, end) = tab.selection.unwrap_or((tab.cursor_char, tab.cursor_char));
    let a = util::char_to_byte(&tab.content, start);
    let b = util::char_to_byte(&tab.content, end);
    let selected = tab.content[a..b].to_owned();
    let mut new_content = String::with_capacity(tab.content.len() + before.len() + after.len());
    new_content.push_str(&tab.content[..a]);
    new_content.push_str(before);
    new_content.push_str(&selected);
    new_content.push_str(after);
    new_content.push_str(&tab.content[b..]);
    tab.content = new_content;
    tab.dirty = true;
    tab.last_edit_secs = now;
    tab.last_edit_secs = now;
    tab.last_edit_secs = now;
    tab.word_count = util::word_count(&tab.content);
    if selected.is_empty() {
        let pos = start + before.chars().count();
        tab.pending_jump = Some(JumpTarget::Char(pos));
        tab.ui.pending_select = None;
    } else {
        let pos = start + before.chars().count();
        let sel_end = pos + selected.chars().count();
        tab.ui.pending_select = Some((pos, sel_end));
        tab.pending_jump = Some(JumpTarget::Char(pos));
    }
}

fn insert_link(tab: &mut NoteTabState, now: f64) {
    let (start, end) = tab.selection.unwrap_or((tab.cursor_char, tab.cursor_char));
    let a = util::char_to_byte(&tab.content, start);
    let b = util::char_to_byte(&tab.content, end);
    let selected = tab.content[a..b].to_owned();
    let label = if selected.is_empty() { "link text".to_owned() } else { selected.clone() };
    let insert = format!("[{label}](url)");
    let mut new_content = String::with_capacity(tab.content.len() + insert.len());
    new_content.push_str(&tab.content[..a]);
    new_content.push_str(&insert);
    new_content.push_str(&tab.content[b..]);
    tab.content = new_content;
    tab.dirty = true;
    tab.last_edit_secs = now;
    tab.word_count = util::word_count(&tab.content);
    // Select "url" inside the parentheses.
    let url_start = start + 1 + label.chars().count() + 2;
    let url_end = url_start + 3;
    tab.ui.pending_select = Some((url_start, url_end));
    tab.pending_jump = Some(JumpTarget::Char(url_start));
}

fn indent_selection(tab: &mut NoteTabState, outdent: bool, indent_size: usize, now: f64) {
    let indent_size = indent_size.max(1);
    let (sel_start, sel_end) = tab
        .selection
        .unwrap_or((tab.cursor_char, tab.cursor_char));
    let had_selection = tab.selection.is_some();
    let content = &tab.content;
    let starts = util::line_starts(content);
    let first_line = util::byte_to_line(&starts, util::char_to_byte(content, sel_start));
    let last_line = util::byte_to_line(&starts, util::char_to_byte(content, sel_end));
    let cursor = tab.cursor_char;
    let mut new_content = String::with_capacity(content.len() + 32);
    let mut delta_before_cursor: isize = 0;
    let mut delta_before_sel_start: isize = 0;
    let mut delta_before_sel_end: isize = 0;
    let mut byte_pos = 0usize;
    let total_lines = util::line_count(content);
    for line_idx in 0..total_lines {
        let line_end = if line_idx + 1 < total_lines {
            starts[line_idx + 1]
        } else {
            content.len()
        };
        let line = &content[byte_pos..line_end];
        let (line_body, newline) = match line.strip_suffix('\n') {
            Some(body) => (body, "\n"),
            None => (line, ""),
        };
        let line_start_char = util::byte_to_char(content, byte_pos);
        let in_range = line_idx >= first_line && line_idx <= last_line;
        let mut delta: isize = 0;
        if in_range {
            if outdent {
                let strip = line_body.chars().take(indent_size).take_while(|c| *c == ' ').count();
                delta = -(strip as isize);
            } else {
                delta = indent_size as isize;
            }
        }
        // Track offsets at the boundaries (a selection end at the very start of
        // a new line does not include that line's indentation).
        if line_start_char < cursor {
            delta_before_cursor += delta;
        }
        if line_start_char < sel_start {
            delta_before_sel_start += delta;
        }
        if line_start_char < sel_end {
            delta_before_sel_end += delta;
        }
        if in_range && delta != 0 {
            if outdent {
                let strip = (-delta) as usize;
                new_content.push_str(&line_body[strip..]);
                new_content.push_str(newline);
            } else {
                new_content.push_str(&" ".repeat(indent_size));
                new_content.push_str(line_body);
                new_content.push_str(newline);
            }
        } else {
            new_content.push_str(line);
        }
        byte_pos = line_end;
    }
    if new_content != tab.content {
        tab.content = new_content;
        tab.dirty = true;
        tab.last_edit_secs = now;
        tab.word_count = util::word_count(&tab.content);
        let new_cursor = (cursor as isize + delta_before_cursor).max(0) as usize;
        let new_start = (sel_start as isize + delta_before_sel_start).max(0) as usize;
        let new_end = (sel_end as isize + delta_before_sel_end).max(0) as usize;
        tab.pending_jump = Some(JumpTarget::Char(new_cursor));
        tab.ui.pending_select = if had_selection && new_end > new_start {
            Some((new_start, new_end))
        } else {
            None
        };
    }
}

fn auto_continue_list(ui: &Ui, tab: &mut NoteTabState, _editor_id: Id) {
    let cursor = tab.cursor_char;
    let starts = util::line_starts(&tab.content);
    let cur_line = util::byte_to_line(&starts, util::char_to_byte(&tab.content, cursor));
    if cur_line == 0 {
        return;
    }
    let (prev_start, prev_end) = util::line_char_range(&tab.content, cur_line - 1);
    let prev_line = util::slice_chars(&tab.content, prev_start, prev_end).to_owned();
    let Some((indent_end, marker_end, ordered, number, delim, task_end)) = parse_list_prefix(&prev_line) else {
        return;
    };
    let indent = &prev_line[..indent_end];
    let after_marker_start = task_end.unwrap_or(marker_end);
    let after_marker = prev_line[after_marker_start..].trim();
    let (cur_start, cur_end) = util::line_char_range(&tab.content, cur_line);
    if after_marker.is_empty() {
        // Empty item: leave the list by clearing the just-created marker line
        // and the previous marker.
        let cur_text = util::slice_chars(&tab.content, cur_start, cur_end).to_owned();
        if cur_text.trim().is_empty() {
            // Remove the previous marker text.
            let a = util::char_to_byte(&tab.content, prev_start + indent.chars().count());
            let b = util::char_to_byte(&tab.content, prev_end);
            tab.content.replace_range(a..b, "");
            tab.cursor_char = prev_start + indent.chars().count();
            let _ = ui;
            tab.pending_jump = Some(JumpTarget::Char(tab.cursor_char));
            tab.dirty = true;
        }
        return;
    }
    let new_marker = if ordered {
        format!("{indent}{}{delim} ", number + 1)
    } else {
        format!("{indent}{} ", &prev_line[indent_end..indent_end + 1])
    };
    let insert = if task_end.is_some() {
        format!("{new_marker}[ ] ")
    } else {
        new_marker
    };
    let byte = util::char_to_byte(&tab.content, cursor);
    tab.content.insert_str(byte, &insert);
    let new_cursor = cursor + insert.chars().count();
    tab.cursor_char = new_cursor;
    tab.pending_jump = Some(JumpTarget::Char(new_cursor));
    tab.dirty = true;
    tab.word_count = util::word_count(&tab.content);
}

// ---------------------------------------------------------------------------
// Autocomplete
// ---------------------------------------------------------------------------

fn update_autocomplete(ui: &Ui, tab: &mut NoteTabState, ctx: &mut NoteCtx, now: f64) {
    let _ = ui;
    let cursor = tab.cursor_char;
    let byte = util::char_to_byte(&tab.content, cursor);
    let before = &tab.content[..byte];
    let line_start_byte = before.rfind('\n').map(|i| i + 1).unwrap_or(0);
    let line_before = before[line_start_byte..].to_owned();
    let line_start_char = util::byte_to_char(&tab.content, line_start_byte);
    let note_rel = tab.rel.clone();

    let mut result: Option<(AutoKind, String, usize, Vec<AutoItem>)> = None;

    // Wiki-link trigger.
    if let Some(open_rel) = line_before.rfind("[[") {
        let after_open = &line_before[open_rel + 2..];
        if !after_open.contains("]]") {
            let token_start_char = line_start_char + line_before[..open_rel].chars().count() + 2;
            if let Some(hash_pos) = after_open.find('#') {
                let target = &after_open[..hash_pos];
                let query = &after_open[hash_pos + 1..];
                let mut items = Vec::new();
                if let LinkResolution::Note(rel) = ctx.vault.resolve_link(&note_rel, target) {
                    if let Some(note) = ctx.vault.notes.get(&rel) {
                        for heading in &note.headings {
                            if query.is_empty() || util::fuzzy(query, &heading.text).is_some() {
                                items.push(AutoItem {
                                    insert: heading.text.clone(),
                                    label: heading.text.clone(),
                                    detail: format!("H{}", heading.level),
                                });
                            }
                        }
                    }
                }
                result = Some((
                    AutoKind::Heading,
                    query.to_string(),
                    token_start_char + after_open[..hash_pos].chars().count() + 1,
                    items,
                ));
            } else if !after_open.contains('|') {
                let query = after_open;
                let quick = search::quick_matches(ctx.vault, query, 12);
                let items: Vec<AutoItem> = quick
                    .into_iter()
                    .map(|m| {
                        let note = ctx.vault.notes.get(&m.rel);
                        let stem = note.map(|n| n.stem.clone()).unwrap_or_default();
                        let unique = ctx
                            .vault
                            .by_stem
                            .get(&stem.to_lowercase())
                            .map(|v| v.len() == 1)
                            .unwrap_or(true);
                        let insert = if unique {
                            stem.clone()
                        } else {
                            util::rel_display(&m.rel.with_extension(""))
                        };
                        AutoItem {
                            insert,
                            label: stem,
                            detail: util::rel_display(&m.rel),
                        }
                    })
                    .collect();
                result = Some((AutoKind::WikiLink, query.to_string(), token_start_char, items));
            }
        }
    }

    // Tag trigger: token ending at cursor that starts with '#'.
    if result.is_none() {
        let token: String = line_before
            .chars()
            .rev()
            .take_while(|c| !c.is_whitespace())
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        if token.starts_with('#') {
            let query = &token[1..];
            let token_start_char = cursor - query.chars().count();
            let items: Vec<AutoItem> = ctx
                .vault
                .tags
                .iter()
                .filter(|(key, _)| query.is_empty() || util::fuzzy(query, key).is_some())
                .take(12)
                .map(|(_, tag)| AutoItem {
                    insert: tag.name.clone(),
                    label: format!("#{}", tag.name),
                    detail: format!("{} notes", tag.count),
                })
                .collect();
            if !items.is_empty() {
                result = Some((AutoKind::Tag, query.to_string(), token_start_char, items));
            }
        }
    }

    match result {
        Some((kind, query, token_start, items)) => {
            set_auto(tab, kind, query, token_start, items, now);
        }
        None => {
            tab.autocomplete.kind = None;
            tab.autocomplete.items.clear();
        }
    }
}

fn set_auto(
    tab: &mut NoteTabState,
    kind: AutoKind,
    query: String,
    token_start: usize,
    items: Vec<AutoItem>,
    now: f64,
) {
    let auto = &mut tab.autocomplete;
    let same = auto.kind == Some(kind) && auto.query == query;
    auto.kind = Some(kind);
    auto.query = query;
    auto.token_start = token_start;
    auto.updated_secs = now;
    auto.items = items;
    if !same {
        auto.selected = 0;
    } else if auto.selected >= auto.items.len() {
        auto.selected = 0;
    }
}

fn accept_autocomplete(ui: &Ui, tab: &mut NoteTabState, ctx: &mut NoteCtx) {
    let _ = ui;
    accept_autocomplete_impl(tab, ctx);
}

fn accept_autocomplete_impl(tab: &mut NoteTabState, ctx: &mut NoteCtx) {
    let _ = ctx;
    let auto = tab.autocomplete.clone();
    let Some(kind) = auto.kind else { return };
    let Some(item) = auto.items.get(auto.selected).cloned() else {
        tab.autocomplete.kind = None;
        return;
    };
    let cursor = tab.cursor_char;
    let start = auto.token_start.min(cursor);
    let before_byte = util::char_to_byte(&tab.content, start);
    let after_byte = util::char_to_byte(&tab.content, cursor);
    let mut insert = item.insert.clone();
    let after_cursor = &tab.content[after_byte..];
    let mut back = 0usize;
    if kind == AutoKind::WikiLink && !after_cursor.starts_with("]]") {
        insert.push_str("]]");
        back = 2;
    }
    let mut new_content = String::with_capacity(tab.content.len() + insert.len());
    new_content.push_str(&tab.content[..before_byte]);
    new_content.push_str(&insert);
    new_content.push_str(&tab.content[after_byte..]);
    tab.content = new_content;
    let inserted_chars = insert.chars().count();
    let final_cursor = start + inserted_chars - back;
    tab.dirty = true;
    tab.word_count = util::word_count(&tab.content);
    tab.autocomplete.kind = None;
    tab.autocomplete.items.clear();
    tab.pending_jump = Some(JumpTarget::Char(final_cursor));
    tab.ui.pending_select = None;
}

fn render_autocomplete(ui: &mut Ui, tab: &mut NoteTabState, ctx: &mut NoteCtx, caret_pos: Option<egui::Pos2>) {
    let auto = tab.autocomplete.clone();
    if auto.kind.is_none() || auto.items.is_empty() {
        return;
    }
    let Some(pos) = caret_pos else { return };
    let p = ctx.palette;
    let mut clicked: Option<usize> = None;
    let area = egui::Area::new(Id::new(("ruby-autocomplete", ctx.tab_id)))
        .order(egui::Order::Foreground)
        .fixed_pos(pos2(pos.x, pos.y + 2.0))
        .show(ui.ctx(), |ui| {
            Frame::NONE
                .fill(p.panel)
                .stroke(Stroke::new(1.0, p.border_hot))
                .inner_margin(Margin::same(6))
                .corner_radius(CornerRadius::ZERO)
                .show(ui, |ui| {
                    ui.set_width(360.0);
                    ui.add(egui::Label::new(widgets::px(
                        match auto.kind.unwrap_or(AutoKind::WikiLink) {
                            AutoKind::WikiLink => "LINK NOTE",
                            AutoKind::Tag => "TAG",
                            AutoKind::Heading => "HEADING",
                        },
                        9.0,
                        p.ember,
                    )));
                    for (i, item) in auto.items.iter().take(10).enumerate() {
                        let selected = i == auto.selected;
                        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
                        if selected {
                            ui.painter().rect_filled(rect, CornerRadius::ZERO, p.selection);
                        } else if resp.hovered() {
                            ui.painter().rect_filled(rect, CornerRadius::ZERO, p.panel_hi);
                        }
                        ui.painter().text(
                            pos2(rect.left() + 6.0, rect.center().y),
                            Align2::LEFT_CENTER,
                            &item.label,
                            theme::body(13.0),
                            if selected { p.gold } else { p.text },
                        );
                        ui.painter().text(
                            pos2(rect.right() - 6.0, rect.center().y),
                            Align2::RIGHT_CENTER,
                            &item.detail,
                            theme::mono(10.5),
                            p.text_faint,
                        );
                        if resp.clicked() {
                            clicked = Some(i);
                        }
                    }
                });
        });
    let _ = area;
    if let Some(i) = clicked {
        tab.autocomplete.selected = i;
        accept_autocomplete(ui, tab, ctx);
    }
}

// ---------------------------------------------------------------------------
// Public commands used by the app (command palette, menus, shortcuts)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineOp {
    Heading(u8),
    BulletList,
    NumberedList,
    TaskList,
    Quote,
    ToggleCodeBlock,
    Rule,
    Table,
    Callout,
}

/// Toggle a line prefix on every selected line.
fn line_indices(content: &str, start: usize, end: usize) -> (usize, usize) {
    let starts = util::line_starts(content);
    let first = util::byte_to_line(&starts, util::char_to_byte(content, start));
    let last = util::byte_to_line(&starts, util::char_to_byte(content, end));
    (first, last)
}

pub fn apply_line_op(tab: &mut NoteTabState, op: LineOp, now: f64) {
    let (sel_start, sel_end) = tab
        .selection
        .unwrap_or((tab.cursor_char, tab.cursor_char));
    let (first, last) = line_indices(&tab.content, sel_start, sel_end);
    let content = tab.content.clone();
    let starts = util::line_starts(&content);
    let mut new_content = String::with_capacity(content.len() + 64);
    let mut byte_pos = 0usize;
    let total_lines = util::line_count(&content);
    let mut cursor_line_start_char = tab.cursor_char;
    let mut new_cursor: Option<usize> = None;

    for line_idx in 0..total_lines {
        let line_end = if line_idx + 1 < total_lines {
            starts[line_idx + 1]
        } else {
            content.len()
        };
        let line = &content[byte_pos..line_end];
        let (body, nl) = match line.strip_suffix('\n') {
            Some(b) => (b, "\n"),
            None => (line, ""),
        };
        let in_range = line_idx >= first && line_idx <= last;
        let mut out_line = body.to_owned();
        if in_range {
            match op {
                LineOp::Heading(level) => {
                    let existing = heading_info(body).map(|(_, l, _)| l);
                    let stripped = strip_heading(body);
                    if existing == Some(level) {
                        out_line = stripped;
                    } else {
                        out_line = format!("{} {}", "#".repeat(level as usize), stripped);
                    }
                }
                LineOp::BulletList => {
                    let stripped = strip_list_markers(body);
                    if body.trim_start().starts_with("- ") || body.trim_start().starts_with("* ") || body.trim_start().starts_with("+ ") {
                        out_line = stripped;
                    } else {
                        out_line = format!("- {}", stripped);
                    }
                }
                LineOp::NumberedList => {
                    let stripped = strip_list_markers(body);
                    out_line = format!("{}. {}", line_idx - first + 1, stripped);
                }
                LineOp::TaskList => {
                    let trimmed = body.trim_start();
                    if let Some(rest) = trimmed.strip_prefix("- [ ] ").or_else(|| trimmed.strip_prefix("- [x] ")) {
                        let indent = &body[..body.len() - trimmed.len()];
                        out_line = format!("{indent}- {rest}");
                    } else {
                        let stripped = strip_list_markers(body);
                        out_line = format!("- [ ] {stripped}");
                    }
                }
                LineOp::Quote => {
                    let trimmed = body.trim_start();
                    if let Some(rest) = trimmed.strip_prefix("> ") {
                        out_line = rest.to_owned();
                    } else if trimmed == ">" {
                        out_line = String::new();
                    } else {
                        out_line = format!("> {body}");
                    }
                }
                LineOp::ToggleCodeBlock => {
                    out_line = body.to_owned();
                }
                LineOp::Rule => {
                    if line_idx == first {
                        out_line = "---".to_owned();
                    }
                }
                LineOp::Table => {
                    out_line = body.to_owned();
                }
                LineOp::Callout => {
                    if line_idx == first {
                        out_line = format!("> [!note] Title\n> {body}");
                    } else {
                        out_line = format!("> {body}");
                    }
                }
            }
        }
        if line_idx == first {
            cursor_line_start_char = util::byte_to_char(&content, byte_pos);
            new_cursor = Some(new_content.chars().count());
        }
        new_content.push_str(&out_line);
        new_content.push_str(nl);
        byte_pos = line_end;
    }

    if let LineOp::ToggleCodeBlock = op {
        wrap_selection(tab, "```\n", "\n```", now);
        return;
    }
    if let LineOp::Table = op {
        insert_block_at_cursor(tab, "\n| Column 1 | Column 2 |\n| --- | --- |\n|  |  |\n", now);
        return;
    }
    if new_content != tab.content {
        tab.content = new_content;
        tab.dirty = true;
        tab.last_edit_secs = now;
        tab.word_count = util::word_count(&tab.content);
        let target = new_cursor.unwrap_or(cursor_line_start_char);
        tab.pending_jump = Some(JumpTarget::Char(target));
        tab.ui.pending_select = None;
    }
}

fn strip_heading(line: &str) -> String {
    let trimmed = line.trim_start();
    let hashes = trimmed.chars().take_while(|&c| c == '#').count();
    if hashes > 0 && (trimmed[hashes..].starts_with(' ') || trimmed.len() == hashes) {
        trimmed[hashes..].trim_start().to_owned()
    } else {
        line.to_owned()
    }
}

fn strip_list_markers(line: &str) -> String {
    let trimmed = line.trim_start();
    let indent = &line[..line.len() - trimmed.len()];
    let rest = if let Some(r) = trimmed
        .strip_prefix("- ")
        .or_else(|| trimmed.strip_prefix("* "))
        .or_else(|| trimmed.strip_prefix("+ "))
    {
        r
    } else {
        let digits = trimmed.chars().take_while(|c| c.is_ascii_digit()).count();
        if digits > 0 {
            let after = &trimmed[digits..];
            if let Some(r) = after
                .strip_prefix(". ")
                .or_else(|| after.strip_prefix(") "))
            {
                r
            } else {
                trimmed
            }
        } else {
            trimmed
        }
    };
    let rest = rest
        .strip_prefix("[ ] ")
        .or_else(|| rest.strip_prefix("[x] "))
        .or_else(|| rest.strip_prefix("[X] "))
        .unwrap_or(rest);
    format!("{indent}{rest}")
}

fn insert_block_at_cursor(tab: &mut NoteTabState, text: &str, now: f64) {
    let pos = tab.cursor_char;
    let byte = util::char_to_byte(&tab.content, pos);
    tab.content.insert_str(byte, text);
    tab.dirty = true;
    tab.last_edit_secs = now;
    tab.word_count = util::word_count(&tab.content);
    let new_cursor = pos + text.chars().count();
    tab.pending_jump = Some(JumpTarget::Char(new_cursor));
    tab.ui.pending_select = None;
}

/// Commands the app exposes for the active note tab.
pub fn command_insert_link(tab: &mut NoteTabState, now: f64) {
    insert_link(tab, now);
}

pub fn command_apply_line_op(tab: &mut NoteTabState, op: LineOp, now: f64) {
    apply_line_op(tab, op, now);
}

pub fn command_wrap(tab: &mut NoteTabState, before: &str, after: &str, now: f64) {
    wrap_selection(tab, before, after, now);
}

pub fn command_insert_text(tab: &mut NoteTabState, text: &str, now: f64) {
    insert_block_at_cursor(tab, text, now);
}

/// Produce an HTML-free plain-text excerpt of the document for previews.
pub fn excerpt_blocks(blocks: &[Block], max_chars: usize) -> String {
    let text = markdown::blocks_plain(blocks);
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(max_chars)
        .collect()
}

#[allow(dead_code)]
fn _keep_document_type(_d: &Document) {}

#[allow(dead_code)]
fn _keep_ctx_type(_c: &Context) -> RefCell<()> {
    RefCell::new(())
}

#[allow(dead_code)]
fn _keep_cursor(_c: CursorIcon, _v: Vec2) {}

#[allow(dead_code)]
fn _keep_stroke_kind(_s: StrokeKind, _f: Frame, _l: Layout) {}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::EditorSettings;
    use crate::workspace::NoteTabState;
    use crate::theme::EMBER;

    fn sample() -> String {
        "---\ntags: [ember, rust]\naliases: [Start]\n---\n# Welcome to Ruby Notes\n\nA **bold** move with *italics*, `code`, ==mark==, ~~gone~~ and [[Home|the start]].\n\n> [!tip] Hint\n> quoted text\n\n- [ ] open task\n- [x] done task\n1. numbered\n\n```rust\nfn main() { println!(\"hi\"); }\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n---\n\nEnd. #tag $x^2$\n".to_owned()
    }

    #[test]
    fn live_job_preserves_every_character() {
        let text = sample();
        let job = build_live_job(&text, 4, 15.0, &EMBER, 800.0, &EditorSettings::default(), &[], 0);
        assert_eq!(job.text, text);
        // Also with an empty-line-heavy note and trailing newline.
        for t in ["", "\n", "a\n\n\nb\n", "# H1\n\n\n## H2\n- item\n", "---\na: 1\n---\nbody"] {
            let job = build_live_job(t, 0, 14.0, &EMBER, 600.0, &EditorSettings::default(), &[], 0);
            assert_eq!(job.text, t, "mismatch for {t:?}");
        }
    }

    #[test]
    fn source_job_preserves_text_and_highlights_matches() {
        let text = "fn main() { let x = 1; }\n// second line";
        let mut job = build_source_job(text, theme::NoteFont::default(), 14.0, &EMBER, 900.0, &[(14, 15), (18, 19)], 1);
        assert_eq!(job.text, text);
        assert!(job.sections.len() >= 4);
        apply_match_overlays(&mut job, &[(14, 15)], 0, &EMBER);
    }

    fn tab(content: &str) -> NoteTabState {
        NoteTabState::new(PathBuf::from("Test.md"), content.to_owned())
    }

    #[test]
    fn find_replace_roundtrip() {
        let mut t = tab("alpha beta alpha gamma alpha");
        t.find.open = true;
        t.find.query = "alpha".into();
        t.find.replace = "omega".into();
        recompute_find(&t.content, &mut t.find);
        assert_eq!(t.find.matches.len(), 3);
        replace_current(&mut t);
        assert_eq!(t.content, "omega beta alpha gamma alpha");
        assert_eq!(t.find.matches.len(), 2);
        replace_all(&mut t);
        assert_eq!(t.content, "omega beta omega gamma omega");
        // Regex mode
        let mut t = tab("one 1 two 22 three 333");
        t.find.query = r"\d+".into();
        t.find.regex = true;
        recompute_find(&t.content, &mut t.find);
        assert_eq!(t.find.matches.len(), 3);
        // Invalid regex reports an error instead of panicking.
        t.find.query = "(".into();
        recompute_find(&t.content, &mut t.find);
        assert!(t.find.error.is_some());
    }

    #[test]
    fn wrap_and_line_ops() {
        let mut t = tab("hello world");
        t.selection = Some((6, 11));
        wrap_selection(&mut t, "**", "**", 0.0);
        assert_eq!(t.content, "hello **world**");
        assert_eq!(t.ui.pending_select, Some((8, 13)));
        let mut t = tab("Title");
        apply_line_op(&mut t, LineOp::Heading(2), 0.0);
        assert_eq!(t.content, "## Title");
        apply_line_op(&mut t, LineOp::Heading(2), 0.0);
        assert_eq!(t.content, "Title");
        apply_line_op(&mut t, LineOp::BulletList, 0.0);
        assert_eq!(t.content, "- Title");
        apply_line_op(&mut t, LineOp::TaskList, 0.0);
        assert_eq!(t.content, "- [ ] Title");
        apply_line_op(&mut t, LineOp::Quote, 0.0);
        assert_eq!(t.content, "> - [ ] Title");
        let mut t = tab("line one\nline two\nline three");
        t.selection = Some((0, 18));
        indent_selection(&mut t, false, 2, 0.0);
        assert_eq!(t.content, "  line one\n  line two\n  line three");
        assert_eq!(t.ui.pending_select, Some((0, 22)));
        // Simulate the editor applying the pending cursor/selection next frame.
        t.selection = t.ui.pending_select;
        t.cursor_char = 0;
        indent_selection(&mut t, true, 2, 0.0);
        assert_eq!(t.content, "line one\nline two\nline three");
    }

    #[test]
    fn autocomplete_accept_inserts_wikilink() {
        let mut t = tab("See [[Ge");
        t.cursor_char = t.content.chars().count();
        t.autocomplete.kind = Some(AutoKind::WikiLink);
        t.autocomplete.token_start = 6;
        t.autocomplete.selected = 0;
        t.autocomplete.items = vec![AutoItem {
            insert: "Getting Started".to_owned(),
            label: "Getting Started".to_owned(),
            detail: "Guides/Getting Started.md".to_owned(),
        }];
        let tmp = tempfile::tempdir().unwrap();
        let vault = Vault::open(tmp.path()).unwrap();
        let mut image_cache = ImageCache::default();
        let textures = dtex();
        let settings = Settings::default();
        let palette = EMBER;
        let mut ctx = NoteCtx {
            tab_id: 1,
            palette: &palette,
            vault: &vault,
            settings: &settings,
            textures: &textures,
            image_cache: &mut image_cache,
            time: 0.0,
        };
        accept_autocomplete_direct(&mut t, &mut ctx);
        assert_eq!(t.content, "See [[Getting Started]]");
        assert_eq!(t.pending_jump, Some(JumpTarget::Char(21)));
    }

    fn dtex() -> crate::dither::Textures {
        let ctx = egui::Context::default();
        crate::dither::Textures::new(&ctx, &EMBER, 50, false)
    }

    fn accept_autocomplete_direct(tab: &mut NoteTabState, ctx: &mut NoteCtx) {
        // `accept_autocomplete` takes a `&Ui` only for symmetry; pass no UI by
        // inlining its logic through the public helper below.
        accept_autocomplete_impl(tab, ctx);
    }
}
