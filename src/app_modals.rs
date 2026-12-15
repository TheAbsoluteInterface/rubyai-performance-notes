//! Modal dialogs and the command registry for Ruby Notes.

use std::path::PathBuf;

use egui::{
    Align, Align2, Color32, CornerRadius, Frame, Id, Key, Layout, Margin, Modifiers, Rect,
    ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};

use crate::app::{
    Action, CommandEntry, ConfirmAction, ConfirmState, ExportScope, ExportUi, FolderPickerState,
    FolderPurpose, LeftMode, Modal, PromptState, RubyNotesApp, SnapshotUi,
};
use crate::dither::Icon;
use crate::search;
use crate::settings::{EditorMode, NewFileLocation, CORE_PLUGINS};
use crate::templates;
use crate::theme::{self, ThemeKind};
use crate::util;
use crate::widgets;
use crate::workspace::SplitDir;

const BACKDROP: Color32 = Color32::from_black_alpha(200);

fn modal_show<R>(
    ctx: &egui::Context,
    p: &crate::theme::Palette,
    id: &str,
    width: f32,
    add: impl FnOnce(&mut Ui) -> R,
) -> (R, bool) {
    let resp = egui::Modal::new(Id::new(id))
        .frame(widgets::modal_frame(p))
        .backdrop_color(BACKDROP)
        .show(ctx, |ui| {
            ui.set_width(width);
            add(ui)
        });
    let close = resp.should_close();
    (resp.inner, close)
}

impl RubyNotesApp {
    pub fn show_modals(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        let modal = std::mem::replace(&mut self.modal, Modal::None);
        match modal {
            Modal::None => {}
            Modal::QuickSwitcher => {
                if self.quick_switcher_modal(ctx, actions) {
                    self.modal = Modal::QuickSwitcher;
                }
            }
            Modal::CommandPalette => {
                if self.command_palette_modal(ctx, actions) {
                    self.modal = Modal::CommandPalette;
                }
            }
            Modal::Prompt(mut state) => {
                let restore = Modal::Prompt(state.clone());
                if self.prompt_modal(ctx, &mut state, actions, restore) {
                    self.modal = Modal::Prompt(state);
                }
            }
            Modal::FolderPicker(mut state) => {
                let restore = Modal::FolderPicker(state.clone());
                if self.folder_picker_modal(ctx, &mut state, actions, restore) {
                    self.modal = Modal::FolderPicker(state);
                }
            }
            Modal::Settings => {
                if self.settings_modal(ctx, actions) {
                    self.modal = Modal::Settings;
                }
            }
            Modal::About => {
                if self.about_modal(ctx) {
                    self.modal = Modal::About;
                }
            }
            Modal::VaultSwitcher => {
                if self.vault_switcher_modal(ctx, actions) {
                    self.modal = Modal::VaultSwitcher;
                }
            }
            Modal::Snapshots(mut state) => {
                if self.snapshots_modal(ctx, &mut state, actions) {
                    self.modal = Modal::Snapshots(state);
                }
            }
            Modal::Export(mut state) => {
                if self.export_modal(ctx, &mut state, actions) {
                    self.modal = Modal::Export(state);
                }
            }
            Modal::Workspaces => {
                if self.workspaces_modal(ctx, actions) {
                    self.modal = Modal::Workspaces;
                }
            }
            Modal::Confirm(state) => {
                if self.confirm_modal(ctx, &state, actions) {
                    self.modal = Modal::Confirm(state);
                }
            }
            Modal::TemplatePicker => {
                if self.template_picker_modal(ctx, actions) {
                    self.modal = Modal::TemplatePicker;
                }
            }
        }
    }

    // -----------------------------------------------------------------------
    // Quick switcher
    // -----------------------------------------------------------------------

    fn quick_switcher_modal(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) -> bool {
        let p = self.palette;
        let Some(vault) = self.vault.as_ref() else { return false };
        let matches = search::quick_matches(vault, &self.quick.query, 40);
        let mut chosen: Option<usize> = None;
        let mut create_new = false;
        let quick = &mut self.quick;
        let query_for_create = quick.query.clone();
        let (_, close) = modal_show(ctx, &p, "ruby-quick", 620.0, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(15.0), Sense::hover());
                crate::dither::paint_icon(ui.painter(), r, Icon::Search, p.ember);
                ui.add(egui::Label::new(widgets::px("QUICK SWITCHER", 11.0, p.ember)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(egui::Label::new(widgets::mono("Ctrl+O", 10.5, p.text_faint)));
                });
            });
            ui.add_space(6.0);
            let resp = widgets::text_input(ui, &p, &mut quick.query, "Type a note name to open or create…", 596.0);
            if quick.focus {
                resp.request_focus();
                quick.focus = false;
            }
            let query_changed = resp.changed();
            if query_changed {
                quick.selected = 0;
            }
            let down = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown));
            let up = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp));
            let enter = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
            let len = matches.len();
            if !query_changed {
                if down && len > 0 {
                    quick.selected = (quick.selected + 1) % len;
                }
                if up && len > 0 {
                    quick.selected = (quick.selected + len - 1) % len;
                }
                if enter {
                    if len > 0 {
                        chosen = Some(quick.selected.min(len - 1));
                    } else if !quick.query.trim().is_empty() {
                        create_new = true;
                    }
                }
            }
            ui.add_space(6.0);
            ScrollArea::vertical()
                .id_salt("ruby-quick-list")
                .max_height(360.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if matches.is_empty() {
                        if !query_for_create.trim().is_empty() {
                            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
                            ui.painter().rect_filled(rect, CornerRadius::ZERO, if resp.hovered() { p.selection } else { p.panel_hi });
                            crate::dither::paint_icon(ui.painter(), Rect::from_min_size(pos2(rect.left() + 8.0, rect.top() + 7.0), Vec2::splat(15.0)), Icon::Plus, p.ember);
                            ui.painter().text(pos2(rect.left() + 32.0, rect.center().y), Align2::LEFT_CENTER, format!("Create new note: {}", query_for_create.trim()), theme::pixel(11.5), p.gold);
                            if resp.clicked() {
                                create_new = true;
                            }
                        } else {
                            ui.add_space(10.0);
                            ui.add(egui::Label::new(widgets::body("Start typing to find a note by name, path or alias.", 13.0, p.text_faint)));
                            ui.add_space(10.0);
                        }
                    }
                    for (i, m) in matches.iter().enumerate() {
                        let selected = i == quick.selected.min(len.saturating_sub(1));
                        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
                        if selected {
                            ui.painter().rect_filled(rect, CornerRadius::ZERO, p.selection);
                            ui.painter().rect_filled(Rect::from_min_size(rect.left_top(), vec2(2.0, rect.height())), CornerRadius::ZERO, p.ember);
                        } else if resp.hovered() {
                            ui.painter().rect_filled(rect, CornerRadius::ZERO, p.panel_hi);
                        }
                        crate::dither::paint_icon(ui.painter(), Rect::from_min_size(pos2(rect.left() + 8.0, rect.top() + 7.0), Vec2::splat(15.0)), Icon::Note, if selected { p.gold } else { p.ember });
                        let title = m.rel.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                        ui.painter().text(pos2(rect.left() + 32.0, rect.center().y), Align2::LEFT_CENTER, title, theme::pixel(12.0), if selected { p.gold } else { p.text });
                        let path = util::rel_display(&m.rel);
                        ui.painter().text(pos2(rect.right() - 10.0, rect.center().y), Align2::RIGHT_CENTER, path, theme::mono(10.5), p.text_faint);
                        if resp.clicked() {
                            chosen = Some(i);
                        }
                    }
                });
            ui.add_space(6.0);
            widgets::hairline(ui, &p);
            ui.horizontal(|ui| {
                ui.add(egui::Label::new(widgets::mono(
                    "↑↓ navigate · Enter open · Ctrl+Enter new tab · Esc close",
                    10.5,
                    p.text_faint,
                )));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(egui::Label::new(widgets::mono("type a new name to create it", 10.5, p.text_dim)));
                });
            });
        });
        if let Some(i) = chosen {
            if let Some(m) = matches.get(i) {
                let new_tab = ctx.input(|inp| inp.modifiers.command);
                actions.push(Action::OpenPath { rel: m.rel.clone(), new_tab });
            }
            return false;
        }
        if create_new {
            let q = query_for_create.trim().to_owned();
            if !q.is_empty() {
                actions.push(Action::CreateNoteQuick(q));
            }
            return false;
        }
        !close
    }

    // -----------------------------------------------------------------------
    // Command palette
    // -----------------------------------------------------------------------

    fn command_palette_modal(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) -> bool {
        let p = self.palette;
        let commands = self.commands();
        let mut chosen: Option<usize> = None;
        let state = &mut self.palette_state;
        let (_, close) = modal_show(ctx, &p, "ruby-palette", 640.0, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(15.0), Sense::hover());
                crate::dither::paint_icon(ui.painter(), r, Icon::Command, p.ember);
                ui.add(egui::Label::new(widgets::px("COMMAND PALETTE", 11.0, p.ember)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(egui::Label::new(widgets::mono("Ctrl+P", 10.5, p.text_faint)));
                });
            });
            ui.add_space(6.0);
            let resp = widgets::text_input(ui, &p, &mut state.query, "Type a command…", 616.0);
            if state.focus {
                resp.request_focus();
                state.focus = false;
            }
            let query_changed = resp.changed();
            if query_changed {
                state.selected = 0;
            }
            let mut filtered: Vec<(&CommandEntry, i64)> = commands
                .iter()
                .filter(|c| c.enabled || state.query.trim().is_empty())
                .filter_map(|c| {
                    let hay = format!("{} {}", c.title, c.category);
                    if state.query.trim().is_empty() {
                        Some((c, 0))
                    } else {
                        util::fuzzy(&state.query, &hay).map(|(score, _)| (c, score))
                    }
                })
                .collect();
            if !state.query.trim().is_empty() {
                filtered.sort_by(|a, b| b.1.cmp(&a.1));
            }
            filtered.truncate(80);
            let len = filtered.len();
            let down = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown));
            let up = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp));
            let enter = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
            if !query_changed {
                if down && len > 0 {
                    state.selected = (state.selected + 1) % len;
                }
                if up && len > 0 {
                    state.selected = (state.selected + len - 1) % len;
                }
                if enter && len > 0 {
                    chosen = Some(state.selected.min(len - 1));
                }
            }
            ui.add_space(6.0);
            ScrollArea::vertical()
                .id_salt("ruby-palette-list")
                .max_height(390.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if filtered.is_empty() {
                        ui.add_space(10.0);
                        ui.add(egui::Label::new(widgets::body("No commands match that.", 13.0, p.text_faint)));
                        ui.add_space(10.0);
                    }
                    for (i, (cmd, _)) in filtered.iter().enumerate() {
                        let selected = i == state.selected.min(len.saturating_sub(1));
                        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
                        if selected {
                            ui.painter().rect_filled(rect, CornerRadius::ZERO, p.selection);
                            ui.painter().rect_filled(Rect::from_min_size(rect.left_top(), vec2(2.0, rect.height())), CornerRadius::ZERO, p.ember);
                        } else if resp.hovered() {
                            ui.painter().rect_filled(rect, CornerRadius::ZERO, p.panel_hi);
                        }
                        ui.painter().text(pos2(rect.left() + 10.0, rect.center().y), Align2::LEFT_CENTER, &cmd.title, theme::body(13.5), if selected { p.gold } else if cmd.enabled { p.text } else { p.text_faint });
                        ui.painter().text(pos2(rect.left() + 330.0, rect.center().y), Align2::LEFT_CENTER, cmd.category.to_uppercase(), theme::pixel(8.5), p.flame);
                        if !cmd.hotkey.is_empty() {
                            ui.painter().text(pos2(rect.right() - 10.0, rect.center().y), Align2::RIGHT_CENTER, &cmd.hotkey, theme::mono(10.5), p.text_faint);
                        }
                        if resp.clicked() {
                            chosen = Some(i);
                        }
                    }
                });
            ui.add_space(6.0);
            widgets::hairline(ui, &p);
            ui.add(egui::Label::new(widgets::mono(
                "↑↓ navigate · Enter run · Esc close",
                10.5,
                p.text_faint,
            )));
        });
        if let Some(i) = chosen {
            if let Some((cmd, _)) = filtered_placeholder(&commands, &self.palette_state.query, i) {
                actions.push(cmd.action.clone());
            }
            return false;
        }
        !close
    }

    // -----------------------------------------------------------------------
    // Prompt (new note / folder / canvas / rename / new vault / workspace)
    // -----------------------------------------------------------------------

    fn prompt_modal(
        &mut self,
        ctx: &egui::Context,
        state: &mut PromptState,
        actions: &mut Vec<Action>,
        _restore: Modal,
    ) -> bool {
        let p = self.palette;
        let mut submit = false;
        let mut cancel = false;
        let (_, close) = modal_show(ctx, &p, "ruby-prompt", 440.0, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                crate::dither::paint_icon(ui.painter(), r, Icon::Pencil, p.ember);
                ui.add(egui::Label::new(widgets::px(&state.title.to_uppercase(), 11.0, p.ember)));
            });
            ui.add_space(6.0);
            let resp = widgets::text_input(ui, &p, &mut state.value, &state.hint, 412.0);
            if state.focus {
                resp.request_focus();
                state.focus = false;
            }
            if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                submit = true;
            }
            if let Some(err) = &state.error {
                ui.add_space(4.0);
                ui.add(egui::Label::new(widgets::body(err.clone(), 12.5, p.crimson)));
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if widgets::button(ui, &p, "CANCEL", false).clicked() {
                    cancel = true;
                }
                if widgets::button(ui, &p, "OK", true).clicked() {
                    submit = true;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(egui::Label::new(widgets::mono("Enter confirm · Esc cancel", 10.5, p.text_faint)));
                });
            });
        });
        if submit {
            actions.push(Action::SubmitPrompt(state.clone()));
            return false;
        }
        let _ = cancel;
        !close
    }

    fn folder_picker_modal(
        &mut self,
        ctx: &egui::Context,
        state: &mut FolderPickerState,
        actions: &mut Vec<Action>,
        _restore: Modal,
    ) -> bool {
        let p = self.palette;
        let mut entries: Vec<PathBuf> = Vec::new();
        let mut read_error: Option<String> = None;
        match std::fs::read_dir(&state.path) {
            Ok(rd) => {
                for entry in rd.flatten() {
                    let path = entry.path();
                    if path.is_dir() {
                        let name = entry.file_name().to_string_lossy().to_string();
                        if !name.starts_with('.') {
                            entries.push(path);
                        }
                    }
                }
                entries.sort();
            }
            Err(e) => read_error = Some(format!("Cannot read folder: {e}")),
        }
        let mut chosen: Option<PathBuf> = None;
        let mut go_up = false;
        let mut submit = false;
        let mut cancel = false;
        let (_, close) = modal_show(ctx, &p, "ruby-folder", 600.0, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                crate::dither::paint_icon(ui.painter(), r, Icon::Files, p.ember);
                ui.add(egui::Label::new(widgets::px(&state.title.to_uppercase(), 11.0, p.ember)));
            });
            ui.add_space(6.0);
            let mut path_text = state.path.display().to_string();
            let resp = widgets::text_input(ui, &p, &mut path_text, "Folder path", 430.0);
            if resp.changed() {
                state.path = PathBuf::from(path_text);
            }
            if widgets::button(ui, &p, "UP", false).clicked() {
                go_up = true;
            }
            if widgets::button(ui, &p, "HOME", false).clicked() {
                if let Some(base) = directories::BaseDirs::new() {
                    state.path = base.home_dir().to_path_buf();
                }
            }
            ui.add_space(4.0);
            Frame::NONE
                .fill(p.panel_lo)
                .stroke(Stroke::new(1.0, p.border))
                .inner_margin(Margin::same(2))
                .corner_radius(CornerRadius::ZERO)
                .show(ui, |ui| {
                    ScrollArea::vertical()
                        .id_salt("ruby-folder-list")
                        .max_height(280.0)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if let Some(err) = &read_error {
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    ui.add_space(8.0);
                                    ui.add(egui::Label::new(widgets::body(err.clone(), 12.5, p.crimson)));
                                });
                            }
                            if entries.is_empty() && read_error.is_none() {
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    ui.add_space(8.0);
                                    ui.add(egui::Label::new(widgets::body("No subfolders here.", 12.5, p.text_faint)));
                                });
                            }
                            for entry in &entries {
                                let name = entry.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                                let (rect, row_resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
                                if row_resp.hovered() {
                                    ui.painter().rect_filled(rect, CornerRadius::ZERO, p.panel_hi);
                                }
                                crate::dither::paint_icon(ui.painter(), Rect::from_min_size(pos2(rect.left() + 8.0, rect.top() + 6.0), Vec2::splat(14.0)), Icon::Files, p.ember);
                                ui.painter().text(pos2(rect.left() + 30.0, rect.center().y), Align2::LEFT_CENTER, name, theme::pixel(11.0), p.text_dim);
                                if row_resp.double_clicked() {
                                    chosen = Some(entry.clone());
                                } else if row_resp.clicked() {
                                    chosen = Some(entry.clone());
                                }
                            }
                        });
                });
            if let Some(err) = &state.error {
                ui.add_space(4.0);
                ui.add(egui::Label::new(widgets::body(err.clone(), 12.5, p.crimson)));
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if widgets::button(ui, &p, "CANCEL", false).clicked() {
                    cancel = true;
                }
                if widgets::button(ui, &p, "SELECT THIS FOLDER", true).clicked() {
                    submit = true;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(egui::Label::new(widgets::mono("click a folder to enter it", 10.5, p.text_faint)));
                });
            });
        });
        if go_up {
            if let Some(parent) = state.path.parent() {
                state.path = parent.to_path_buf();
            }
        } else if let Some(dir) = chosen {
            state.path = dir;
        }
        if submit {
            actions.push(Action::SubmitFolderPicker(state.clone()));
            return false;
        }
        let _ = cancel;
        !close
    }

    // -----------------------------------------------------------------------
    // Confirm / vault switcher / about / template picker
    // -----------------------------------------------------------------------

    fn confirm_modal(&mut self, ctx: &egui::Context, state: &ConfirmState, actions: &mut Vec<Action>) -> bool {
        let p = self.palette;
        let mut confirm = false;
        let mut cancel = false;
        let (_, close) = modal_show(ctx, &p, "ruby-confirm", 440.0, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                crate::dither::paint_icon(ui.painter(), r, Icon::Warning, p.crimson);
                ui.add(egui::Label::new(widgets::px(&state.title.to_uppercase(), 11.0, p.crimson)));
            });
            ui.add_space(8.0);
            for line in state.message.lines() {
                ui.add(egui::Label::new(widgets::body(line.to_owned(), 13.5, p.text)));
            }
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if widgets::button(ui, &p, "CANCEL", false).clicked() {
                    cancel = true;
                }
                if widgets::button(ui, &p, "DELETE", true).clicked() {
                    confirm = true;
                }
            });
        });
        if confirm {
            match &state.action {
                ConfirmAction::Delete { path, to_trash } => {
                    let _ = to_trash;
                    actions.push(Action::DeletePath { path: path.clone(), force: true });
                }
            }
            return false;
        }
        let _ = cancel;
        !close
    }

    fn vault_switcher_modal(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) -> bool {
        let p = self.palette;
        let mut close = false;
        let recent = self.global.recent_vaults.clone();
        let current = self.vault.as_ref().map(|v| v.root.clone());
        let home = directories::BaseDirs::new()
            .map(|b| b.home_dir().to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        let (_, should_close) = modal_show(ctx, &p, "ruby-vaults", 560.0, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(15.0), Sense::hover());
                crate::dither::paint_icon(ui.painter(), r, Icon::Vault, p.ember);
                ui.add(egui::Label::new(widgets::px("VAULT SWITCHER", 11.0, p.ember)));
            });
            ui.add_space(6.0);
            if let Some(cur) = &current {
                ui.horizontal(|ui| {
                    ui.add(egui::Label::new(widgets::px("CURRENT", 9.5, p.flame)));
                    ui.add(egui::Label::new(widgets::mono(cur.display().to_string(), 11.5, p.text_dim)));
                });
                ui.add_space(4.0);
            }
            widgets::hairline(ui, &p);
            ui.add_space(4.0);
            ui.add(egui::Label::new(widgets::px("RECENT VAULTS", 9.5, p.ember)));
            if recent.is_empty() {
                ui.add_space(4.0);
                ui.add(egui::Label::new(widgets::body("No recent vaults yet.", 12.5, p.text_faint)));
            }
            ScrollArea::vertical()
                .id_salt("ruby-vault-list")
                .max_height(240.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for path in &recent {
                        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                        let is_current = current.as_ref() == Some(path);
                        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
                        if is_current {
                            ui.painter().rect_filled(rect, CornerRadius::ZERO, p.selection);
                        } else if resp.hovered() {
                            ui.painter().rect_filled(rect, CornerRadius::ZERO, p.panel_hi);
                        }
                        crate::dither::paint_icon(ui.painter(), Rect::from_min_size(pos2(rect.left() + 8.0, rect.top() + 8.0), Vec2::splat(15.0)), Icon::Vault, if is_current { p.gold } else { p.ember });
                        ui.painter().text(pos2(rect.left() + 30.0, rect.center().y), Align2::LEFT_CENTER, name, theme::pixel(11.5), if is_current { p.gold } else { p.text });
                        ui.painter().text(pos2(rect.right() - 8.0, rect.center().y), Align2::RIGHT_CENTER, util::truncate_path(&path.display().to_string(), 50), theme::mono(10.0), p.text_faint);
                        if resp.clicked() && !is_current {
                            actions.push(Action::OpenVault(path.clone()));
                            close = true;
                        }
                    }
                });
            ui.add_space(8.0);
            widgets::hairline(ui, &p);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if widgets::button(ui, &p, "OPEN FOLDER…", true).clicked() {
                    let start = current.clone().and_then(|c| c.parent().map(|p| p.to_path_buf())).unwrap_or_else(|| home.clone());
                    actions.push(Action::OpenModal(Modal::FolderPicker(FolderPickerState {
                        title: "Open folder as vault".to_owned(),
                        path: start,
                        purpose: FolderPurpose::OpenVault,
                        error: None,
                    })));
                    close = true;
                }
                if widgets::button(ui, &p, "CREATE NEW VAULT…", false).clicked() {
                    actions.push(Action::OpenModal(Modal::FolderPicker(FolderPickerState {
                        title: "Choose where to create the vault".to_owned(),
                        path: home.clone(),
                        purpose: FolderPurpose::CreateVaultParent,
                        error: None,
                    })));
                    close = true;
                }
                if current.is_some() && widgets::button(ui, &p, "CLOSE VAULT", false).clicked() {
                    actions.push(Action::CloseVault);
                    close = true;
                }
            });
        });
        if close {
            return false;
        }
        !should_close
    }

    fn about_modal(&mut self, ctx: &egui::Context) -> bool {
        let p = self.palette;
        let (_, close) = modal_show(ctx, &p, "ruby-about", 560.0, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(56.0), Sense::hover());
                self.textures.paint_logo(ui.painter(), r);
                ui.vertical(|ui| {
                    ui.add(egui::Label::new(widgets::pxb("RUBY NOTES", 22.0, p.gold)));
                    ui.add(egui::Label::new(widgets::mono(
                        format!("v{} · OBSIDIAN-CLASS NOTES · 100% RUST", crate::app::VERSION),
                        10.5,
                        p.flame,
                    )));
                });
            });
            ui.add_space(8.0);
            widgets::hairline(ui, &p);
            ui.add_space(8.0);
            for line in [
                "A local-first Markdown knowledge vault with the full Obsidian workflow:",
                "• Markdown Live Preview, Source and Reading views with wiki links, embeds,",
                "  callouts, tasks, tables, code highlighting, math and HTML export",
                "• Force-directed graph view (global + local), tags, backlinks, unlinked",
                "  mentions, outline, bookmarks, properties and file recovery snapshots",
                "• Obsidian-compatible .canvas boards, daily notes and templates",
                "• Full-text search with operators, quick switcher and command palette",
                "• MCP stdio server (ruby-notes-mcp) and CLI so AI agents share the vault live",
                "",
                "Architecture translated from zword (engine + CLI + MCP + egui desktop).",
                "Fonts: Silkscreen, Inter, JetBrains Mono — SIL Open Font License 1.1.",
                "Icon: Epic Ruby Symbol 8×8. Theme: dithered ember pixel art.",
            ] {
                ui.add(egui::Label::new(widgets::body(line.to_owned(), 13.0, if line.starts_with('•') { p.text_dim } else { p.text })));
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if widgets::button(ui, &p, "CLOSE", true).clicked() {
                    ui.close();
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(egui::Label::new(widgets::mono("ruby-notes --help for the CLI", 10.5, p.text_faint)));
                });
            });
        });
        !close
    }

    fn template_picker_modal(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) -> bool {
        let p = self.palette;
        let templates_list = match &self.vault {
            Some(vault) => templates::list_templates(vault, &self.settings),
            None => Vec::new(),
        };
        let folder = self.settings.templates.folder.clone();
        let mut close = false;
        let (_, should_close) = modal_show(ctx, &p, "ruby-templates", 520.0, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                crate::dither::paint_icon(ui.painter(), r, Icon::Template, p.ember);
                ui.add(egui::Label::new(widgets::px("INSERT TEMPLATE", 11.0, p.ember)));
            });
            ui.add_space(4.0);
            ui.add(egui::Label::new(widgets::mono(
                format!("templates folder: {folder}/  ·  supports {{{{title}}}}, {{{{date}}}}, {{{{time}}}} and offsets"),
                10.5,
                p.text_faint,
            )));
            ui.add_space(6.0);
            widgets::hairline(ui, &p);
            if templates_list.is_empty() {
                ui.add_space(10.0);
                ui.add(egui::Label::new(widgets::body(
                    format!("No templates found. Create notes inside the “{folder}” folder to use them here."),
                    13.0,
                    p.text_dim,
                )));
                ui.add_space(10.0);
            }
            ScrollArea::vertical()
                .id_salt("ruby-template-list")
                .max_height(300.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for rel in &templates_list {
                        let name = rel.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
                        if resp.hovered() {
                            ui.painter().rect_filled(rect, CornerRadius::ZERO, p.panel_hi);
                        }
                        crate::dither::paint_icon(ui.painter(), Rect::from_min_size(pos2(rect.left() + 8.0, rect.top() + 7.0), Vec2::splat(15.0)), Icon::Template, p.ember);
                        ui.painter().text(pos2(rect.left() + 32.0, rect.center().y), Align2::LEFT_CENTER, name, theme::pixel(11.5), p.gold);
                        ui.painter().text(pos2(rect.right() - 8.0, rect.center().y), Align2::RIGHT_CENTER, util::rel_display(rel), theme::mono(10.5), p.text_faint);
                        if resp.clicked() {
                            actions.push(Action::InsertTemplate(rel.clone()));
                            close = true;
                        }
                    }
                });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if widgets::button(ui, &p, "CANCEL", false).clicked() {
                    ui.close();
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(egui::Label::new(widgets::mono("click a template to insert at the cursor", 10.5, p.text_faint)));
                });
            });
        });
        !close && !should_close
    }

    // -----------------------------------------------------------------------
    // Snapshots, export, workspaces
    // -----------------------------------------------------------------------

    fn snapshots_modal(&mut self, ctx: &egui::Context, state: &mut SnapshotUi, actions: &mut Vec<Action>) -> bool {
        let p = self.palette;
        let mut close = false;
        let (_, should_close) = modal_show(ctx, &p, "ruby-snapshots", 720.0, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                crate::dither::paint_icon(ui.painter(), r, Icon::History, p.ember);
                ui.add(egui::Label::new(widgets::px("FILE RECOVERY", 11.0, p.ember)));
                ui.add(egui::Label::new(widgets::mono(util::rel_display(&state.rel), 11.0, p.text_dim)));
            });
            ui.add_space(6.0);
            widgets::hairline(ui, &p);
            ui.add_space(6.0);
            ui.horizontal_top(|ui| {
                // Version list.
                ui.vertical(|ui| {
                    ui.set_width(220.0);
                    ScrollArea::vertical()
                        .id_salt("ruby-snapshot-list")
                        .max_height(360.0)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if state.list.is_empty() {
                                ui.add_space(8.0);
                                ui.add(egui::Label::new(widgets::body(
                                    "No saved versions yet. Snapshots are kept automatically each time a note is saved.",
                                    12.5,
                                    p.text_faint,
                                )));
                            }
                            for snap in &state.list {
                                let selected = state.selected.as_deref() == Some(snap.id.as_str());
                                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
                                if selected {
                                    ui.painter().rect_filled(rect, CornerRadius::ZERO, p.selection);
                                    ui.painter().rect_filled(Rect::from_min_size(rect.left_top(), vec2(2.0, rect.height())), CornerRadius::ZERO, p.ember);
                                } else if resp.hovered() {
                                    ui.painter().rect_filled(rect, CornerRadius::ZERO, p.panel_hi);
                                }
                                let when = util::system_time_to_local(snap.modified)
                                    .format("%Y-%m-%d %H:%M:%S")
                                    .to_string();
                                ui.painter().text(pos2(rect.left() + 10.0, rect.top() + 5.0), Align2::LEFT_TOP, when, theme::mono(11.0), if selected { p.gold } else { p.text });
                                ui.painter().text(pos2(rect.right() - 8.0, rect.top() + 5.0), Align2::RIGHT_TOP, util::fmt_bytes(snap.size), theme::mono(10.0), p.text_faint);
                                ui.painter().text(pos2(rect.left() + 10.0, rect.top() + 23.0), Align2::LEFT_TOP, crate::app_ui::truncate(&snap.preview, 34), theme::body(11.0), p.text_dim);
                                if resp.clicked() {
                                    actions.push(Action::SelectSnapshot { id: snap.id.clone() });
                                }
                            }
                        });
                });
                ui.add_space(8.0);
                {
                    let (sep_rect, _) = ui.allocate_exact_size(vec2(1.0, 380.0), Sense::hover());
                    ui.painter().rect_filled(sep_rect, CornerRadius::ZERO, p.border);
                }
                ui.add_space(4.0);
                // Preview.
                ui.vertical(|ui| {
                    ui.set_width(440.0);
                    match &state.preview {
                        Some(text) => {
                            Frame::NONE
                                .fill(p.code_bg)
                                .stroke(Stroke::new(1.0, p.border))
                                .inner_margin(Margin::same(10))
                                .corner_radius(CornerRadius::ZERO)
                                .show(ui, |ui| {
                                    ScrollArea::vertical()
                                        .id_salt("ruby-snapshot-preview")
                                        .max_height(340.0)
                                        .auto_shrink([false, false])
                                        .show(ui, |ui| {
                                            let mut job = egui::text::LayoutJob::default();
                                            job.wrap.max_width = 410.0;
                                            job.append(text, 0.0, egui::text::TextFormat::simple(theme::mono(12.0), p.text));
                                            ui.add(egui::Label::new(job));
                                        });
                                });
                        }
                        None => {
                            ui.add_space(20.0);
                            ui.add(egui::Label::new(widgets::body("Select a version to preview it.", 13.0, p.text_faint)));
                        }
                    }
                });
            });
            ui.add_space(8.0);
            widgets::hairline(ui, &p);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if widgets::button(ui, &p, "CLOSE", false).clicked() {
                    close = true;
                }
                if let Some(id) = state.selected.clone() {
                    if widgets::button(ui, &p, "RESTORE THIS VERSION", true).clicked() {
                        actions.push(Action::RestoreSnapshot { rel: state.rel.clone(), id: id.clone() });
                    }
                    if widgets::button(ui, &p, "DELETE SNAPSHOT", false).clicked() {
                        actions.push(Action::DeleteSnapshot { rel: state.rel.clone(), id });
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(egui::Label::new(widgets::mono("restoring keeps a snapshot of the current text too", 10.5, p.text_faint)));
                });
            });
        });
        !close && !should_close
    }

    fn export_modal(&mut self, ctx: &egui::Context, state: &mut ExportUi, actions: &mut Vec<Action>) -> bool {
        let p = self.palette;
        let mut close = false;
        let (_, should_close) = modal_show(ctx, &p, "ruby-export", 560.0, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                crate::dither::paint_icon(ui.painter(), r, Icon::Export, p.ember);
                ui.add(egui::Label::new(widgets::px("EXPORT TO HTML", 11.0, p.ember)));
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if widgets::button(ui, &p, "CURRENT NOTE", state.scope == ExportScope::Current).clicked() {
                    state.scope = ExportScope::Current;
                }
                if widgets::button(ui, &p, "WHOLE VAULT", state.scope == ExportScope::Vault).clicked() {
                    state.scope = ExportScope::Vault;
                }
            });
            ui.add_space(6.0);
            ui.add(egui::Label::new(widgets::body(
                match state.scope {
                    ExportScope::Current => "Exports the active note and the images it embeds as a standalone ember-themed page.",
                    ExportScope::Vault => "Exports every note, every attachment and an index page — ready to host anywhere.",
                },
                12.5,
                p.text_dim,
            )));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                widgets::text_input(ui, &p, &mut state.out_dir, "Output folder", 380.0);
                if widgets::button(ui, &p, "CHOOSE FOLDER…", false).clicked() {
                    let start = PathBuf::from(state.out_dir.trim());
                    let start = if start.is_dir() {
                        start
                    } else {
                        directories::BaseDirs::new()
                            .map(|b| b.home_dir().to_path_buf())
                            .unwrap_or_else(|| PathBuf::from("."))
                    };
                    actions.push(Action::OpenModal(Modal::FolderPicker(FolderPickerState {
                        title: "Choose export folder".to_owned(),
                        path: start,
                        purpose: FolderPurpose::ExportDir,
                        error: None,
                    })));
                }
            });
            if let Some(msg) = &state.message {
                ui.add_space(6.0);
                ui.add(egui::Label::new(widgets::body(
                    msg.clone(),
                    12.5,
                    if state.error { p.crimson } else { p.gold },
                )));
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if widgets::button(ui, &p, "CLOSE", false).clicked() {
                    close = true;
                }
                if widgets::button(ui, &p, "EXPORT", true).clicked() {
                    actions.push(Action::DoExport {
                        scope: state.scope,
                        out_dir: state.out_dir.clone(),
                    });
                }
            });
        });
        !close && !should_close
    }

    fn workspaces_modal(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) -> bool {
        let p = self.palette;
        let mut close = false;
        let names: Vec<String> = self.named_workspaces.keys().cloned().collect();
        let (_, should_close) = modal_show(ctx, &p, "ruby-workspaces", 560.0, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                crate::dither::paint_icon(ui.painter(), r, Icon::Workspace, p.ember);
                ui.add(egui::Label::new(widgets::px("WORKSPACES", 11.0, p.ember)));
            });
            ui.add_space(6.0);
            ui.add(egui::Label::new(widgets::body(
                "Save the current panes, tabs and sidebar layout under a name, then switch back to it any time.",
                12.5,
                p.text_dim,
            )));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                widgets::text_input(ui, &p, &mut self.workspace_name_input, "Workspace name", 340.0);
                if widgets::button(ui, &p, "SAVE CURRENT WORKSPACE", true).clicked() {
                    let name = self.workspace_name_input.trim().to_owned();
                    if !name.is_empty() {
                        actions.push(Action::SaveWorkspace(name));
                        self.workspace_name_input.clear();
                    }
                }
            });
            ui.add_space(8.0);
            widgets::hairline(ui, &p);
            ui.add_space(4.0);
            if names.is_empty() {
                ui.add_space(8.0);
                ui.add(egui::Label::new(widgets::body("No saved workspaces yet.", 13.0, p.text_faint)));
                ui.add_space(8.0);
            }
            ScrollArea::vertical()
                .id_salt("ruby-workspace-list")
                .max_height(280.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for name in &names {
                        ui.horizontal(|ui| {
                            ui.set_min_height(30.0);
                            let avail = ui.available_width();
                            ui.add_sized(
                                [(avail - 140.0).max(80.0), 24.0],
                                egui::Label::new(widgets::pixel_if(12.0, p.gold, name)),
                            );
                            if widgets::button(ui, &p, "LOAD", false).clicked() {
                                actions.push(Action::LoadWorkspace(name.clone()));
                            }
                            if widgets::button(ui, &p, "DELETE", false).clicked() {
                                actions.push(Action::DeleteWorkspace(name.clone()));
                            }
                        });
                    }
                });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if widgets::button(ui, &p, "CLOSE", false).clicked() {
                    close = true;
                }
            });
        });
        let _ = close;
        !should_close
    }
}

// Recompute the filtered command list to map a selected index back to a
// command entry (same ordering as inside the palette).
fn filtered_placeholder<'a>(commands: &'a [CommandEntry], query: &str, index: usize) -> Option<(&'a CommandEntry, i64)> {
    let q = query.trim();
    let mut filtered: Vec<(&CommandEntry, i64)> = commands
        .iter()
        .filter(|c| c.enabled || q.is_empty())
        .filter_map(|c| {
            let hay = format!("{} {}", c.title, c.category);
            if q.is_empty() {
                Some((c, 0))
            } else {
                util::fuzzy(q, &hay).map(|(score, _)| (c, score))
            }
        })
        .collect();
    if !q.is_empty() {
        filtered.sort_by(|a, b| b.1.cmp(&a.1));
    }
    filtered.get(index).copied()
}

// ---------------------------------------------------------------------------
// Settings modal
// ---------------------------------------------------------------------------

fn hint_row(ui: &mut Ui, p: &crate::theme::Palette, text: &str) {
    ui.horizontal(|ui| {
        ui.add_space(2.0);
        ui.add(egui::Label::new(widgets::body(text.to_owned(), 11.5, p.text_faint)));
    });
    ui.add_space(3.0);
}

fn s_toggle(ui: &mut Ui, p: &crate::theme::Palette, label: &str, hint: &str, value: &mut bool) -> bool {
    let changed = widgets::toggle(ui, p, value, label).changed();
    if !hint.is_empty() {
        hint_row(ui, p, hint);
    }
    changed
}

fn s_slider_f32(
    ui: &mut Ui,
    p: &crate::theme::Palette,
    label: &str,
    hint: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    step: f64,
    suffix: &str,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.add_sized([190.0, 20.0], egui::Label::new(widgets::body(label.to_owned(), 13.0, p.text)));
        let mut slider = egui::Slider::new(value, range).step_by(step);
        if !suffix.is_empty() {
            slider = slider.suffix(suffix);
        }
        if ui.add(slider).changed() {
            changed = true;
        }
    });
    if !hint.is_empty() {
        hint_row(ui, p, hint);
    }
    changed
}

fn s_slider_u64(
    ui: &mut Ui,
    p: &crate::theme::Palette,
    label: &str,
    hint: &str,
    value: &mut u64,
    range: std::ops::RangeInclusive<u64>,
    step: u64,
    suffix: &str,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.add_sized([190.0, 20.0], egui::Label::new(widgets::body(label.to_owned(), 13.0, p.text)));
        let mut slider = egui::Slider::new(value, range).step_by(step as f64);
        if !suffix.is_empty() {
            slider = slider.suffix(suffix);
        }
        if ui.add(slider).changed() {
            changed = true;
        }
    });
    if !hint.is_empty() {
        hint_row(ui, p, hint);
    }
    changed
}

fn s_input(
    ui: &mut Ui,
    p: &crate::theme::Palette,
    label: &str,
    hint: &str,
    field_hint: &str,
    value: &mut String,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.add_sized([190.0, 20.0], egui::Label::new(widgets::body(label.to_owned(), 13.0, p.text)));
        if widgets::text_input(ui, p, value, field_hint, 300.0).changed() {
            changed = true;
        }
    });
    if !hint.is_empty() {
        hint_row(ui, p, hint);
    }
    changed
}

fn settings_heading(ui: &mut Ui, p: &crate::theme::Palette, title: &str) {
    ui.add(egui::Label::new(widgets::pxb(title, 14.0, p.gold)));
    ui.add_space(2.0);
    widgets::hairline(ui, p);
    ui.add_space(6.0);
}

impl RubyNotesApp {
    fn settings_modal(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) -> bool {
        let p = self.palette;
        let mut close = false;
        let mut changed = false;
        let sections: [(&str, &str, Icon); 10] = [
            ("general", "General", Icon::Info),
            ("editor", "Editor", Icon::Pencil),
            ("files", "Files & links", Icon::Files),
            ("appearance", "Appearance", Icon::Flame),
            ("hotkeys", "Hotkeys", Icon::Command),
            ("plugins", "Core plugins", Icon::Gear),
            ("daily", "Daily notes", Icon::Daily),
            ("templates", "Templates", Icon::Template),
            ("graph", "Graph", Icon::Graph),
            ("canvas", "Canvas", Icon::Canvas),
        ];
        let vault_name = self.vault_name();
        let vault_root = self
            .vault
            .as_ref()
            .map(|v| v.root.display().to_string())
            .unwrap_or_else(|| "— no vault open —".to_owned());
        let vault_stats = self.vault.as_ref().map(|v| v.stats());
        let config_dir = self
            .vault
            .as_ref()
            .map(|v| v.config_dir.display().to_string())
            .unwrap_or_default();
        let obsidian_present = self
            .vault
            .as_ref()
            .map(|v| v.root.join(".obsidian").is_dir())
            .unwrap_or(false);
        let (_, should_close) = modal_show(ctx, &p, "ruby-settings", 800.0, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(15.0), Sense::hover());
                crate::dither::paint_icon(ui.painter(), r, Icon::Gear, p.ember);
                ui.add(egui::Label::new(widgets::px("SETTINGS", 11.0, p.ember)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(egui::Label::new(widgets::mono(vault_name.clone(), 11.0, p.text_faint)));
                });
            });
            ui.add_space(6.0);
            widgets::hairline(ui, &p);
            ui.add_space(6.0);
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(158.0);
                    for (id, label, icon) in sections {
                        let active = self.settings_section == id;
                        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
                        if active {
                            ui.painter().rect_filled(rect, CornerRadius::ZERO, p.selection);
                            ui.painter().rect_filled(Rect::from_min_size(rect.left_top(), vec2(2.0, rect.height())), CornerRadius::ZERO, p.ember);
                        } else if resp.hovered() {
                            ui.painter().rect_filled(rect, CornerRadius::ZERO, p.panel_hi);
                        }
                        crate::dither::paint_icon(ui.painter(), Rect::from_min_size(pos2(rect.left() + 8.0, rect.top() + 7.0), Vec2::splat(14.0)), icon, if active || resp.hovered() { p.gold } else { p.text_dim });
                        ui.painter().text(pos2(rect.left() + 30.0, rect.center().y), Align2::LEFT_CENTER, label, theme::pixel(11.0), if active { p.gold } else { p.text_dim });
                        if resp.clicked() {
                            self.settings_section = id.to_owned();
                        }
                    }
                    ui.add_space(6.0);
                    widgets::hairline(ui, &p);
                    ui.add_space(6.0);
                    if widgets::button(ui, &p, "VAULT SWITCHER", false).clicked() {
                        actions.push(Action::OpenModal(Modal::VaultSwitcher));
                    }
                    ui.add_space(3.0);
                    if widgets::button(ui, &p, "ABOUT RUBY NOTES", false).clicked() {
                        actions.push(Action::OpenModal(Modal::About));
                    }
                });
                ui.add_space(8.0);
                {
                    let (sep_rect, _) = ui.allocate_exact_size(vec2(1.0, 470.0), Sense::hover());
                    ui.painter().rect_filled(sep_rect, CornerRadius::ZERO, p.border);
                }
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.set_width(590.0);
                    ScrollArea::vertical()
                        .id_salt(("ruby-settings-scroll", &self.settings_section))
                        .max_height(470.0)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let s = &mut self.settings;
                            match self.settings_section.as_str() {
                                "general" => {
                                    settings_heading(ui, &p, "GENERAL");
                                    ui.add(egui::Label::new(widgets::body(format!("Vault: {vault_name}"), 13.5, p.text)));
                                    hint_row(ui, &p, &vault_root);
                                    if let Some(st) = &vault_stats {
                                        hint_row(
                                            ui,
                                            &p,
                                            &format!(
                                                "{} notes · {} files · {} words · {} links · {} tags · {} orphans · {} unresolved",
                                                st.notes, st.files, st.words, st.links, st.tags, st.orphans, st.unresolved
                                            ),
                                        );
                                    }
                                    if !config_dir.is_empty() {
                                        hint_row(ui, &p, &format!("App data: {}", util::truncate_path(&config_dir, 70)));
                                    }
                                    if obsidian_present {
                                        hint_row(ui, &p, "This vault has an .obsidian folder. Its app, appearance, daily-notes and templates settings were imported read-only; Ruby Notes never edits .obsidian.");
                                    }
                                    ui.add_space(6.0);
                                    ui.horizontal(|ui| {
                                        if widgets::button(ui, &p, "OPEN VAULT FOLDER", false).clicked() {
                                            if let Some(vault) = &self.vault {
                                                actions.push(Action::RevealPath(vault.root.clone()));
                                            }
                                        }
                                        if widgets::button(ui, &p, "REFRESH INDEX", false).clicked() {
                                            actions.push(Action::RefreshVault);
                                        }
                                    });
                                    ui.add_space(12.0);
                                    settings_heading(ui, &p, "AGENT ACCESS");
                                    hint_row(ui, &p, "AI agents share this vault live over MCP (stdio):");
                                    ui.horizontal(|ui| {
                                        ui.add_space(2.0);
                                        ui.add(egui::Label::new(widgets::mono(format!("ruby-notes-mcp --vault \"{}\"", util::truncate_path(&vault_root, 52)), 11.5, p.gold)));
                                    });
                                    hint_row(ui, &p, "or from a terminal: ruby-notes --vault <folder> search \"query\" --json");
                                    ui.add_space(12.0);
                                    settings_heading(ui, &p, "ABOUT");
                                    ui.add(egui::Label::new(widgets::body(format!("Ruby Notes {} · 100% Rust · Obsidian-class vault", crate::app::VERSION), 13.0, p.text_dim)));
                                    hint_row(ui, &p, "Architecture translated from zword: shared engine + CLI + MCP server + egui desktop client.");
                                }
                                "editor" => {
                                    settings_heading(ui, &p, "DEFAULT EDITING MODE");
                                    ui.horizontal(|ui| {
                                        for m in [EditorMode::Source, EditorMode::Live, EditorMode::Reading] {
                                            if widgets::button(ui, &p, &m.label().to_uppercase(), s.editor.mode == m).clicked() {
                                                s.editor.mode = m;
                                                changed = true;
                                            }
                                        }
                                    });
                                    hint_row(ui, &p, "Live Preview styles Markdown in place; Reading renders the page; Source shows raw Markdown.");
                                    ui.add_space(8.0);
                                    settings_heading(ui, &p, "TEXT");
                                    changed |= s_slider_f32(ui, &p, "Font size", "Base reading and editor text size.", &mut s.editor.font_size, 11.0..=26.0, 0.5, " px");
                                    {
                                        let mut v = s.editor.indent_size as u64;
                                        if s_slider_u64(ui, &p, "Indent size", "Spaces added by Tab and used for list continuation.", &mut v, 1..=8, 1, " spaces") {
                                            s.editor.indent_size = v.clamp(1, 8) as usize;
                                            changed = true;
                                        }
                                    }
                                    ui.add_space(6.0);
                                    settings_heading(ui, &p, "EDITOR");
                                    changed |= s_toggle(ui, &p, "Line numbers", "Show a pixel gutter with line numbers.", &mut s.editor.line_numbers);
                                    changed |= s_toggle(ui, &p, "Readable line length", "Center the editor and reader in a comfortable column.", &mut s.editor.readable_line_length);
                                    changed |= s_toggle(ui, &p, "Show inline title", "Display the file title above each note.", &mut s.editor.show_inline_title);
                                    changed |= s_toggle(ui, &p, "Wiki-link & tag autocomplete", "Suggest notes, tags and headings while typing [[ or #.", &mut s.editor.wikilink_autocomplete);
                                    ui.add_space(6.0);
                                    settings_heading(ui, &p, "SAVING");
                                    changed |= s_slider_u64(ui, &p, "Auto-save delay", "Idle time before an edited note is written to disk. 0 disables auto-save.", &mut s.editor.auto_save_ms, 0..=5000, 250, " ms");
                                }
                                "files" => {
                                    settings_heading(ui, &p, "NEW NOTE LOCATION");
                                    ui.horizontal(|ui| {
                                        for loc in NewFileLocation::ALL {
                                            if widgets::button(ui, &p, &loc.label().to_uppercase(), s.files.new_file_location == loc).clicked() {
                                                s.files.new_file_location = loc;
                                                changed = true;
                                            }
                                        }
                                    });
                                    changed |= s_input(ui, &p, "New note folder", "Used when the location above is “In the folder specified below”.", "e.g. inbox", &mut s.files.new_file_folder);
                                    changed |= s_input(ui, &p, "Attachment folder", "Where pasted/imported assets go. Empty = same folder as the note.", "e.g. assets", &mut s.files.attachment_folder);
                                    ui.add_space(8.0);
                                    settings_heading(ui, &p, "LINK BEHAVIOUR");
                                    changed |= s_toggle(ui, &p, "Always update internal links", "Rewrite [[wiki links]] when renaming or moving a note.", &mut s.files.always_update_links);
                                    changed |= s_toggle(ui, &p, "Use [[wiki links]]", "Prefer wiki links over Markdown links when inserting links.", &mut s.files.use_markdown_links);
                                    changed |= s_toggle(ui, &p, "Show all file extensions", "List unsupported file types in the file explorer too.", &mut s.files.show_all_extensions);
                                    changed |= s_toggle(ui, &p, "Confirm before deleting", "Ask before moving a file or folder to the trash.", &mut s.files.confirm_delete);
                                }
                                "appearance" => {
                                    changed |= appearance_picker(ui, &p, s);
                                    settings_heading(ui, &p, "DITHERING & MOTION");
                                    {
                                        let mut v = s.appearance.dither as u64;
                                        if s_slider_u64(ui, &p, "Dither intensity", "Strength of the ordered Bayer grain and textures.", &mut v, 0..=100, 5, " %") {
                                            s.appearance.dither = v.min(100) as u8;
                                            changed = true;
                                        }
                                    }
                                    changed |= s_toggle(ui, &p, "Animations", "Animated dithered flames and smooth transitions.", &mut s.appearance.animations);
                                }
                                "hotkeys" => {
                                    settings_heading(ui, &p, "KEYBOARD SHORTCUTS");
                                    let rows = [
                                        ("Ctrl+O", "Quick switcher (open or create a note)"),
                                        ("Ctrl+P / Ctrl+Shift+P", "Command palette"),
                                        ("Ctrl+N", "New note"),
                                        ("Ctrl+Shift+N", "New canvas"),
                                        ("Ctrl+S", "Save current note"),
                                        ("Ctrl+Shift+S", "Save all notes"),
                                        ("Ctrl+E", "Toggle Reading view"),
                                        ("Ctrl+F", "Find in note"),
                                        ("Ctrl+H", "Find and replace in note"),
                                        ("Ctrl+Shift+F", "Search the whole vault"),
                                        ("Ctrl+G", "Graph view"),
                                        ("Ctrl+Shift+G", "Local graph of the active note"),
                                        ("Ctrl+W", "Close tab"),
                                        ("Ctrl+Q", "Save all and quit"),
                                        ("Ctrl+Shift+T", "Reopen closed tab"),
                                        ("Ctrl+Tab / Ctrl+Shift+Tab", "Next / previous tab"),
                                        ("Ctrl+\\ / Ctrl+Shift+\\", "Split right / split down"),
                                        ("Ctrl+,", "Settings"),
                                        ("Ctrl+Shift+D", "Open today's daily note"),
                                        ("F2", "Rename current file"),
                                        ("Alt+Left / Alt+Right", "Navigate back / forward"),
                                        ("Ctrl+B / Ctrl+I / Ctrl+K", "Bold / italic / inline code (editor)"),
                                        ("Tab / Shift+Tab", "Indent / outdent (editor)"),
                                        ("[[ or #", "Autocomplete notes, headings and tags"),
                                        ("Enter", "Continue list or task items automatically"),
                                        ("Ctrl+Click", "Open a link in a new tab"),
                                        ("F5", "Export vault index? no — refresh view"),
                                        ("Ctrl++ / Ctrl+-", "Zoom the asset preview"),
                                        ("Delete / Backspace", "Delete selected card or edge on a canvas"),
                                        ("Double-click card", "Edit a canvas card"),
                                        ("Drag tab handle", "Move or reorder tabs between panes"),
                                        ("Drag split edge", "Resize panes"),
                                        ("Esc", "Close modal, popup or autocomplete"),
                                        ("Ctrl+Shift+P", "Command palette (alias)"),
                                    ];
                                    for (keys, desc) in rows {
                                        ui.horizontal(|ui| {
                                            ui.add_sized([210.0, 20.0], egui::Label::new(widgets::mono(keys.to_owned(), 11.0, p.gold)));
                                            ui.add(egui::Label::new(widgets::body(desc.to_owned(), 12.5, p.text_dim)));
                                        });
                                    }
                                }
                                "plugins" => {
                                    settings_heading(ui, &p, "CORE PLUGINS");
                                    hint_row(ui, &p, "Every Obsidian-style core module is built in Rust and can be toggled here. Toggling hides its ribbon buttons and panels; commands stay available.");
                                    ui.add_space(4.0);
                                    for (id, name, desc) in CORE_PLUGINS {
                                        let mut on = s.plugin_enabled(id);
                                        ui.horizontal(|ui| {
                                            if widgets::toggle(ui, &p, &mut on, name).changed() {
                                                s.set_plugin(id, on);
                                                changed = true;
                                            }
                                        });
                                        hint_row(ui, &p, desc);
                                    }
                                }
                                "daily" => {
                                    settings_heading(ui, &p, "DAILY NOTES");
                                    changed |= s_input(ui, &p, "Folder", "Vault-relative folder for daily notes. Empty = vault root.", "e.g. journal", &mut s.daily.folder);
                                    changed |= s_input(ui, &p, "Date format", "Moment-style tokens: YYYY MM DD etc. Slashes make subfolders.", "YYYY-MM-DD", &mut s.daily.format);
                                    changed |= s_input(ui, &p, "Template", "Template note name or path used when a daily note is created.", "e.g. daily", &mut s.daily.template);
                                    hint_row(ui, &p, "Example: format YYYY/MM/DD with folder journal creates journal/2026/12/15.md");
                                    ui.add_space(6.0);
                                    ui.horizontal(|ui| {
                                        if widgets::button(ui, &p, "OPEN TODAY'S DAILY NOTE", true).clicked() {
                                            actions.push(Action::OpenDaily { offset: 0 });
                                        }
                                    });
                                }
                                "templates" => {
                                    settings_heading(ui, &p, "TEMPLATES");
                                    changed |= s_input(ui, &p, "Templates folder", "Notes in this folder appear in the Insert template picker.", "templates", &mut s.templates.folder);
                                    changed |= s_input(ui, &p, "Default date format", "Used by {{date}} and {{date:...}} inside templates.", "YYYY-MM-DD", &mut s.templates.date_format);
                                    changed |= s_input(ui, &p, "Default time format", "Used by {{time}} and {{time:...}} inside templates.", "HH:mm", &mut s.templates.time_format);
                                    hint_row(ui, &p, "Variables: {{title}} {{date}} {{time}} {{date:dddd, MMMM D YYYY}} {{date+1d:YYYY-MM-DD}}");
                                }
                                "graph" => {
                                    settings_heading(ui, &p, "GRAPH VIEW");
                                    changed |= s_toggle(ui, &p, "Show orphans", "Include notes with no links by default.", &mut s.graph.show_orphans);
                                    changed |= s_toggle(ui, &p, "Show arrows", "Draw direction arrows along links.", &mut s.graph.show_arrows);
                                    changed |= s_toggle(ui, &p, "Show attachments", "Include embedded images and files as nodes.", &mut s.graph.show_attachments);
                                    ui.add_space(6.0);
                                    changed |= s_slider_f32(ui, &p, "Link force", "How strongly links pull nodes together.", &mut s.graph.link_force, 0.1..=2.5, 0.05, "");
                                    changed |= s_slider_f32(ui, &p, "Repel force", "How strongly nodes push each other away.", &mut s.graph.repel_force, 0.1..=2.5, 0.05, "");
                                    changed |= s_slider_f32(ui, &p, "Center force", "Gravity towards the middle of the view.", &mut s.graph.center_force, 0.0..=2.0, 0.05, "");
                                    changed |= s_slider_f32(ui, &p, "Node size", "Scale every node in the graph.", &mut s.graph.node_size, 0.5..=2.0, 0.05, "×");
                                    {
                                        let mut v = s.graph.local_depth as u64;
                                        if s_slider_u64(ui, &p, "Local graph depth", "Neighbourhood radius when focusing a note.", &mut v, 1..=5, 1, " hops") {
                                            s.graph.local_depth = v.clamp(1, 5) as u32;
                                            changed = true;
                                        }
                                    }
                                }
                                "canvas" => {
                                    settings_heading(ui, &p, "CANVAS");
                                    changed |= s_toggle(ui, &p, "Snap cards to grid", "Align card positions and sizes to the grid step while dragging.", &mut s.canvas.snap_to_grid);
                                    changed |= s_toggle(ui, &p, "Show dot grid", "Draw the pixel dot grid behind cards.", &mut s.canvas.show_grid);
                                    changed |= s_toggle(ui, &p, "Show edge arrows", "Draw arrowheads at the target end of connections.", &mut s.canvas.show_arrows);
                                    changed |= s_slider_f32(ui, &p, "Snap step", "Grid size used when snapping is enabled.", &mut s.canvas.snap_size, 5.0..=100.0, 5.0, " px");
                                }
                                _ => {}
                            }
                        });
                });
            });
            ui.add_space(8.0);
            widgets::hairline(ui, &p);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if widgets::button(ui, &p, "CLOSE", false).clicked() {
                    close = true;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(egui::Label::new(widgets::mono(
                        if self.vault.is_some() { "Changes apply immediately to this vault" } else { "Appearance applies to the welcome screen and new vaults" },
                        10.5,
                        p.text_faint,
                    )));
                });
            });
        });
        if changed {
            self.settings_dirty = true;
        }
        !close && !should_close
    }

    // -----------------------------------------------------------------------
    // Command registry (used by the command palette)
    // -----------------------------------------------------------------------

    pub fn commands(&self) -> Vec<CommandEntry> {
        let mut cmds: Vec<CommandEntry> = Vec::new();
        let has_vault = self.vault.is_some();
        let has_note = self.workspace.active_note().is_some();
        let active_rel = self.active_rel();
        let active_pane = self.workspace.active_pane;
        let mut push = |title: &str, category: &'static str, hotkey: &str, action: Action, enabled: bool| {
            cmds.push(CommandEntry {
                title: title.to_owned(),
                category,
                hotkey: hotkey.to_owned(),
                action,
                enabled,
            });
        };

        push("New note", "Notes", "Ctrl+N", Action::NewNote { folder: None }, has_vault);
        push("New folder", "Notes", "", Action::NewFolder { parent: None }, has_vault);
        push("New canvas", "Notes", "Ctrl+Shift+N", Action::NewCanvas { folder: None }, has_vault);
        push("Save current note", "Notes", "Ctrl+S", Action::SaveActiveNote, has_vault);
        push("Save all notes", "Notes", "Ctrl+Shift+S", Action::SaveAll, has_vault);
        push("Close tab", "Notes", "Ctrl+W", match self.workspace.pane(active_pane).and_then(|p| p.active_index()) {
            Some(idx) => Action::CloseTab { pane: active_pane, idx },
            None => Action::Noop,
        }, has_vault);
        push("Reopen closed tab", "Notes", "Ctrl+Shift+T", Action::ReopenClosedTab, has_vault);
        push("Split right", "Notes", "Ctrl+\\", Action::SplitPane { pane: active_pane, dir: SplitDir::Horizontal, copy: true }, has_vault);
        push("Split down", "Notes", "Ctrl+Shift+\\", Action::SplitPane { pane: active_pane, dir: SplitDir::Vertical, copy: true }, has_vault);
        push("Rename current file…", "Notes", "F2", active_rel.clone().map(Action::RenamePath).unwrap_or(Action::Noop), has_vault && active_rel.is_some());
        push("Duplicate current file", "Notes", "", active_rel.clone().map(Action::DuplicatePath).unwrap_or(Action::Noop), has_vault && active_rel.is_some());
        push("Delete current file…", "Notes", "", active_rel.clone().map(|p| Action::DeletePath { path: p, force: false }).unwrap_or(Action::Noop), has_vault && active_rel.is_some());

        push("Quick switcher…", "Navigation", "Ctrl+O", Action::OpenModal(Modal::QuickSwitcher), has_vault);
        push("Search in vault", "Navigation", "Ctrl+Shift+F", Action::FocusSearchInput, has_vault);
        push("Graph view", "Navigation", "Ctrl+G", Action::OpenGraph { local: false, center: None }, has_vault);
        push("Open local graph", "Navigation", "Ctrl+Shift+G", Action::OpenGraph { local: true, center: active_rel.clone() }, has_vault && active_rel.is_some());
        push("Open random note", "Navigation", "", Action::RandomNote, has_vault);
        push("Go back", "Navigation", "Alt+Left", Action::HistoryStep(true), has_vault);
        push("Go forward", "Navigation", "Alt+Right", Action::HistoryStep(false), has_vault);
        push("Next tab", "Navigation", "Ctrl+Tab", Action::NextTab(1), has_vault);
        push("Previous tab", "Navigation", "Ctrl+Shift+Tab", Action::NextTab(-1), has_vault);

        push("Toggle Reading view", "Editor", "Ctrl+E", Action::ToggleReading, has_note);
        push("Use Live Preview", "Editor", "", Action::SetEditorMode(EditorMode::Live), has_note);
        push("Use Source mode", "Editor", "", Action::SetEditorMode(EditorMode::Source), has_note);
        push("Toggle Source / Live Preview", "Editor", "", Action::ToggleSourceMode, has_note);
        push("Find in note…", "Editor", "Ctrl+F", Action::OpenFind { replace: false }, has_note);
        push("Find and replace…", "Editor", "Ctrl+H", Action::OpenFind { replace: true }, has_note);
        push("Bold", "Editor", "Ctrl+B", Action::EditorWrap { before: "**".to_owned(), after: "**".to_owned() }, has_note);
        push("Italic", "Editor", "Ctrl+I", Action::EditorWrap { before: "*".to_owned(), after: "*".to_owned() }, has_note);
        push("Inline code", "Editor", "Ctrl+K", Action::EditorWrap { before: "`".to_owned(), after: "`".to_owned() }, has_note);
        push("Strikethrough", "Editor", "", Action::EditorWrap { before: "~~".to_owned(), after: "~~".to_owned() }, has_note);
        push("Highlight", "Editor", "", Action::EditorWrap { before: "==".to_owned(), after: "==".to_owned() }, has_note);
        push("Insert wiki link", "Editor", "", Action::EditorInsertLink, has_note);
        push("Heading 1", "Editor", "", Action::EditorLineOp(crate::editor::LineOp::Heading(1)), has_note);
        push("Heading 2", "Editor", "", Action::EditorLineOp(crate::editor::LineOp::Heading(2)), has_note);
        push("Heading 3", "Editor", "", Action::EditorLineOp(crate::editor::LineOp::Heading(3)), has_note);
        push("Toggle bullet list", "Editor", "", Action::EditorLineOp(crate::editor::LineOp::BulletList), has_note);
        push("Toggle numbered list", "Editor", "", Action::EditorLineOp(crate::editor::LineOp::NumberedList), has_note);
        push("Toggle task list", "Editor", "", Action::EditorLineOp(crate::editor::LineOp::TaskList), has_note);
        push("Toggle blockquote", "Editor", "", Action::EditorLineOp(crate::editor::LineOp::Quote), has_note);
        push("Toggle code block", "Editor", "", Action::EditorLineOp(crate::editor::LineOp::ToggleCodeBlock), has_note);
        push("Insert callout", "Editor", "", Action::EditorLineOp(crate::editor::LineOp::Callout), has_note);
        push("Insert table", "Editor", "", Action::EditorInsertText("\\n| Column 1 | Column 2 |\\n| --- | --- |\\n|  |  |\\n".to_owned()), has_note);
        push("Insert horizontal rule", "Editor", "", Action::EditorLineOp(crate::editor::LineOp::Rule), has_note);
        push("Insert math block", "Editor", "", Action::EditorInsertText("\\n$$\\n\\n$$\\n".to_owned()), has_note);

        push("Open today's daily note", "Daily & templates", "Ctrl+Shift+D", Action::OpenDaily { offset: 0 }, has_vault);
        push("Open previous daily note", "Daily & templates", "", Action::OpenDaily { offset: -1 }, has_vault);
        push("Open next daily note", "Daily & templates", "", Action::OpenDaily { offset: 1 }, has_vault);
        push("Insert template…", "Daily & templates", "", Action::OpenModal(Modal::TemplatePicker), has_note);

        push("Toggle left sidebar", "Panels", "", Action::ToggleLeft, true);
        push("Toggle right sidebar", "Panels", "", Action::ToggleRight, true);
        push("Show files", "Panels", "", Action::ShowLeftMode(LeftMode::Files), has_vault);
        push("Show search", "Panels", "", Action::ShowLeftMode(LeftMode::Search), has_vault);
        push("Show bookmarks", "Panels", "", Action::ShowLeftMode(LeftMode::Bookmarks), has_vault);
        push("Show tags", "Panels", "", Action::ShowLeftMode(LeftMode::Tags), has_vault);

        push("Bookmark current note", "Vault", "", Action::BookmarkActive, has_vault && active_rel.is_some());
        push("Open snapshots (file recovery)…", "Vault", "", Action::OpenSnapshots, has_note);
        push("Workspaces…", "Vault", "", Action::OpenModal(Modal::Workspaces), has_vault);
        push("Switch vault…", "Vault", "", Action::OpenModal(Modal::VaultSwitcher), true);
        push("Close vault", "Vault", "", Action::CloseVault, has_vault);
        push("Refresh vault index", "Vault", "", Action::RefreshVault, has_vault);
        push("Reveal vault folder", "Vault", "", match self.vault.as_ref() {
            Some(v) => Action::RevealPath(v.root.clone()),
            None => Action::Noop,
        }, has_vault);
        push("Export current note to HTML…", "Vault", "", Action::ExportCurrentHtml, has_note);
        push("Export whole vault to HTML…", "Vault", "", Action::ExportVaultHtml, has_vault);

        push("Fonts, size and colors", "Appearance", "", Action::OpenSettingsSection("appearance".into()), true);
        for kind in ThemeKind::ALL {
            push(&format!("Theme: {}", kind.label()), "Appearance", "", Action::SetTheme(kind), true);
        }

        for (id, name, _) in CORE_PLUGINS {
            let on = self.settings.plugin_enabled(id);
            let title = format!("{} core plugin: {name}", if on { "Disable" } else { "Enable" });
            push(&title, "Plugins", "", Action::TogglePlugin((*id).to_owned()), true);
        }

        push("Open settings", "Help", "Ctrl+,", Action::OpenModal(Modal::Settings), true);
        push("Keyboard shortcuts", "Help", "", Action::OpenSettingsSection("hotkeys".to_owned()), true);
        push("About Ruby Notes", "Help", "", Action::OpenModal(Modal::About), true);
        push("Quit Ruby Notes", "Help", "Ctrl+Q", Action::Quit, true);
        cmds
    }
}


fn appearance_picker(ui: &mut Ui, p: &theme::Palette, s: &mut crate::settings::Settings) -> bool {
    let mut changed = false;
    settings_heading(ui, p, "NOTE FONT");
    ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt("note-font")
            .width(180.0)
            .selected_text(widgets::body(s.editor.font.label(), 14.0, p.text))
            .show_ui(ui, |ui| {
                for face in theme::NoteFont::ALL {
                    let label = egui::RichText::new(face.label()).font(face.font(14.0, false));
                    changed |= ui.selectable_value(&mut s.editor.font, face, label).changed();
                }
            });
        ui.add_space(4.0);
        changed |= ui.add(egui::Slider::new(&mut s.editor.font_size, 11.0..=26.0)
            .step_by(0.5).suffix(" px")).changed();
        if widgets::button(ui, p, "RESET FONT", false).clicked() {
            s.editor.font = theme::NoteFont::default();
            s.editor.font_size = crate::settings::EditorSettings::default().font_size;
            changed = true;
        }
    });
    ui.add_space(4.0);
    let (preview, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::hover());
    ui.painter().rect_filled(preview, 0.0, p.bg);
    ui.painter().text(preview.center(), Align2::CENTER_CENTER, "Aa  The quick brown fox.  0123",
        s.editor.font.font(s.editor.font_size, false), p.text);
    ui.add_space(6.0);
    settings_heading(ui, p, "COLOR SCHEME");
    for row in ThemeKind::ALL.chunks(3) {
        ui.horizontal(|ui| {
            let width = ((ui.available_width() - 2.0 * ui.spacing().item_spacing.x) / 3.0).floor();
            for &kind in row {
                let pal = kind.palette();
                let active = s.appearance.theme == kind;
                let (rect, response) = ui.allocate_exact_size(vec2(width, 45.0), Sense::click());
                let painter = ui.painter();
                painter.rect_filled(rect, 0.0, pal.bg);
                for (i, col) in [pal.blood, pal.crimson, pal.ember, pal.flame, pal.gold].iter().enumerate() {
                    let start = rect.min + vec2(9.0 + 13.0 * i as f32, 7.0);
                    painter.rect_filled(Rect::from_min_size(start, vec2(11.0, 9.0)), 0.0, *col);
                }
                painter.text(rect.min + vec2(9.0, 22.0), Align2::LEFT_TOP, kind.label(), theme::pixel(11.0), pal.gold);
                let border = if active { pal.ember } else if response.hovered() { p.gold } else { p.border };
                painter.rect_stroke(rect, 0.0, Stroke::new(if active { 2.0 } else { 1.0 }, border), StrokeKind::Inside);
                if active {
                    painter.text(rect.right_center() - vec2(10.0, 0.0), Align2::RIGHT_CENTER, "ON", theme::pixel(10.0), pal.text);
                }
                if response.on_hover_text(kind.label()).clicked() && !active {
                    s.appearance.theme = kind;
                    changed = true;
                }
            }
        });
    }
    ui.add_space(6.0);
    changed
}
