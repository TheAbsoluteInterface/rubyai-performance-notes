//! All window chrome and panes for Ruby Notes: menu bar, ribbon, side
//! panels, tabs & split layout, note/canvas/graph/asset panes, welcome
//! screen, status bar, toasts, hover previews and tab dragging.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, Frame, Id, Layout, Margin, Order,
    Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2,
};

use crate::app::{
    Action, HoverPreviewState, LeftMode, Modal, RubyNotesApp, TabRectInfo,
};
use crate::binary;
use crate::canvas_view::{self, CanvasCtx};
use crate::dither::{self, Icon};
use crate::editor::{self, NoteCtx, NoteEvent};
use crate::graph_view::{self, GraphAction};
use crate::markdown::{self, LinkTarget};
use crate::reader::{ImageCache, ReaderCtx, ReaderOutput};
use crate::settings::{EditorMode, Settings};
use crate::theme::{self, Palette};
use crate::util;
use crate::vault::{FileKind, FolderNode, LinkResolution, Mention, Vault};
use crate::widgets;
use crate::workspace::{
    AssetTabState, SplitDir, TabKind,
};

// ---------------------------------------------------------------------------
// Menu helpers
// ---------------------------------------------------------------------------

fn menu_action(ui: &mut Ui, p: &Palette, label: &str, shortcut: &str, action: Action, actions: &mut Vec<Action>) {
    let text = widgets::body(label, 13.5, p.text);
    let mut button = egui::Button::new(text).frame(false);
    if !shortcut.is_empty() {
        button = button.shortcut_text(widgets::mono(shortcut, 10.5, p.text_faint));
    }
    if ui.add(button).clicked() {
        actions.push(action);
        ui.close();
    }
}

fn menu_sep(ui: &mut Ui, p: &Palette) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().max(160.0), 5.0), Sense::hover());
    dither::paint_dither_rule(ui.painter(), rect, p);
}

pub(crate) fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_owned()
    } else {
        let mut s: String = text.chars().take(max.saturating_sub(1)).collect();
        s.push('…');
        s
    }
}

// ---------------------------------------------------------------------------
// Top menu bar
// ---------------------------------------------------------------------------

impl RubyNotesApp {
    pub fn show_top_bar(&mut self, root: &mut Ui, actions: &mut Vec<Action>) {
        let p = self.palette;
        let has_vault = self.vault.is_some();
        let vault_label = self.vault_name();
        let active_rel = self.active_rel();
        let active_pane = self.workspace.active_pane;
        let vault_root = self.vault.as_ref().map(|v| v.root.clone());
        egui::Panel::top("ruby-top")
            .exact_size(31.0)
            .frame(Frame::NONE.fill(p.header).inner_margin(Margin::symmetric(8, 2)))
            .show(root, |ui| {
                ui.painter().line_segment(
                    [ui.max_rect().left_bottom(), ui.max_rect().right_bottom()],
                    Stroke::new(1.0, p.border),
                );
                ui.horizontal_centered(|ui| {
                    let (brand_rect, brand_resp) = ui.allocate_exact_size(vec2(132.0, 24.0), Sense::click());
                    self.textures.paint_logo(
                        ui.painter(),
                        Rect::from_min_size(brand_rect.min, Vec2::splat(21.0)),
                    );
                    ui.painter().text(
                        pos2(brand_rect.left() + 27.0, brand_rect.center().y),
                        Align2::LEFT_CENTER,
                        "RUBY NOTES",
                        theme::pixel_bold(11.0),
                        if brand_resp.hovered() { p.gold } else { p.text },
                    );
                    if brand_resp.clicked() {
                        actions.push(Action::OpenModal(Modal::VaultSwitcher));
                    }

                    ui.menu_button(widgets::px("File", 11.0, p.text_dim), |ui| {
                        ui.set_min_width(250.0);
                        menu_action(ui, &p, "New note", "Ctrl+N", Action::NewNote { folder: None }, actions);
                        menu_action(ui, &p, "New folder", "", Action::NewFolder { parent: None }, actions);
                        menu_action(ui, &p, "New canvas", "Ctrl+Shift+N", Action::NewCanvas { folder: None }, actions);
                        menu_sep(ui, &p);
                        menu_action(ui, &p, "Open today's daily note", "Ctrl+Shift+D", Action::OpenDaily { offset: 0 }, actions);
                        menu_action(ui, &p, "Templates…", "", Action::OpenModal(Modal::TemplatePicker), actions);
                        menu_sep(ui, &p);
                        menu_action(ui, &p, "Save", "Ctrl+S", Action::SaveActiveNote, actions);
                        menu_action(ui, &p, "Save all", "Ctrl+Shift+S", Action::SaveAll, actions);
                        menu_sep(ui, &p);
                        menu_action(ui, &p, "Export current note to HTML…", "", Action::ExportCurrentHtml, actions);
                        menu_action(ui, &p, "Export vault to HTML…", "", Action::ExportVaultHtml, actions);
                        menu_sep(ui, &p);
                        menu_action(ui, &p, "Switch vault…", "", Action::OpenModal(Modal::VaultSwitcher), actions);
                        menu_action(ui, &p, "Close vault", "", Action::CloseVault, actions);
                        menu_sep(ui, &p);
                        menu_action(ui, &p, "Save and quit", "Ctrl+Q", Action::Quit, actions);
                    });

                    ui.menu_button(widgets::px("Edit", 11.0, p.text_dim), |ui| {
                        ui.set_min_width(240.0);
                        menu_action(ui, &p, "Quick switcher…", "Ctrl+O", Action::OpenModal(Modal::QuickSwitcher), actions);
                        menu_action(ui, &p, "Command palette…", "Ctrl+P", Action::OpenModal(Modal::CommandPalette), actions);
                        menu_sep(ui, &p);
                        menu_action(ui, &p, "Find in note…", "Ctrl+F", Action::OpenFind { replace: false }, actions);
                        menu_action(ui, &p, "Find and replace…", "Ctrl+H", Action::OpenFind { replace: true }, actions);
                        menu_action(ui, &p, "Search in vault…", "Ctrl+Shift+F", Action::FocusSearchInput, actions);
                        menu_sep(ui, &p);
                        let rename_action = match &active_rel {
                            Some(r) => Action::RenamePath(r.clone()),
                            None => Action::Noop,
                        };
                        menu_action(ui, &p, "Rename current file…", "F2", rename_action, actions);
                        menu_action(ui, &p, "Bookmark current note", "", Action::BookmarkActive, actions);
                        let copy_action = match &active_rel {
                            Some(r) => Action::CopyPath(r.clone()),
                            None => Action::Noop,
                        };
                        menu_action(ui, &p, "Copy file path", "", copy_action, actions);
                    });

                    ui.menu_button(widgets::px("View", 11.0, p.text_dim), |ui| {
                        ui.set_min_width(250.0);
                        menu_action(ui, &p, "Toggle left sidebar", "", Action::ToggleLeft, actions);
                        menu_action(ui, &p, "Toggle right sidebar", "", Action::ToggleRight, actions);
                        menu_sep(ui, &p);
                        menu_action(ui, &p, "Files", "", Action::ShowLeftMode(LeftMode::Files), actions);
                        menu_action(ui, &p, "Search", "", Action::ShowLeftMode(LeftMode::Search), actions);
                        menu_action(ui, &p, "Bookmarks", "", Action::ShowLeftMode(LeftMode::Bookmarks), actions);
                        menu_action(ui, &p, "Tags", "", Action::ShowLeftMode(LeftMode::Tags), actions);
                        menu_sep(ui, &p);
                        menu_action(ui, &p, "Graph view", "Ctrl+G", Action::OpenGraph { local: false, center: None }, actions);
                        menu_action(ui, &p, "Local graph", "Ctrl+Shift+G", Action::OpenGraph { local: true, center: active_rel.clone() }, actions);
                        menu_sep(ui, &p);
                        menu_action(ui, &p, "Reading view", "Ctrl+E", Action::SetEditorMode(EditorMode::Reading), actions);
                        menu_action(ui, &p, "Live Preview", "", Action::SetEditorMode(EditorMode::Live), actions);
                        menu_action(ui, &p, "Source mode", "", Action::SetEditorMode(EditorMode::Source), actions);
                        menu_sep(ui, &p);
                        menu_action(ui, &p, "Split right", "Ctrl+\\", Action::SplitPane { pane: active_pane, dir: SplitDir::Horizontal, copy: true }, actions);
                        menu_action(ui, &p, "Split down", "Ctrl+Shift+\\", Action::SplitPane { pane: active_pane, dir: SplitDir::Vertical, copy: true }, actions);
                    });

                    ui.menu_button(widgets::px("Insert", 11.0, p.text_dim), |ui| {
                        ui.set_min_width(230.0);
                        menu_action(ui, &p, "Template…", "", Action::OpenModal(Modal::TemplatePicker), actions);
                        menu_action(ui, &p, "Wiki link", "", Action::EditorInsertLink, actions);
                        menu_action(ui, &p, "Table", "", Action::EditorInsertText("\n| Column 1 | Column 2 |\n| --- | --- |\n|  |  |\n".to_owned()), actions);
                        menu_action(ui, &p, "Callout", "", Action::EditorLineOp(editor::LineOp::Callout), actions);
                        menu_action(ui, &p, "Code block", "", Action::EditorLineOp(editor::LineOp::ToggleCodeBlock), actions);
                        menu_action(ui, &p, "Horizontal rule", "", Action::EditorLineOp(editor::LineOp::Rule), actions);
                        menu_action(ui, &p, "Math block", "", Action::EditorInsertText("\n$$\n\n$$\n".to_owned()), actions);
                        menu_action(ui, &p, "Today's date", "", Action::EditorInsertText(util::format_moment("YYYY-MM-DD", util::now_local())), actions);
                    });

                    ui.menu_button(widgets::px("Format", 11.0, p.text_dim), |ui| {
                        ui.set_min_width(240.0);
                        menu_action(ui, &p, "Bold", "Ctrl+B", Action::EditorWrap { before: "**".to_owned(), after: "**".to_owned() }, actions);
                        menu_action(ui, &p, "Italic", "Ctrl+I", Action::EditorWrap { before: "*".to_owned(), after: "*".to_owned() }, actions);
                        menu_action(ui, &p, "Inline code", "Ctrl+K", Action::EditorWrap { before: "`".to_owned(), after: "`".to_owned() }, actions);
                        menu_action(ui, &p, "Highlight", "", Action::EditorWrap { before: "==".to_owned(), after: "==".to_owned() }, actions);
                        menu_action(ui, &p, "Strikethrough", "", Action::EditorWrap { before: "~~".to_owned(), after: "~~".to_owned() }, actions);
                        menu_sep(ui, &p);
                        menu_action(ui, &p, "Heading 1", "", Action::EditorLineOp(editor::LineOp::Heading(1)), actions);
                        menu_action(ui, &p, "Heading 2", "", Action::EditorLineOp(editor::LineOp::Heading(2)), actions);
                        menu_action(ui, &p, "Heading 3", "", Action::EditorLineOp(editor::LineOp::Heading(3)), actions);
                        menu_sep(ui, &p);
                        menu_action(ui, &p, "Bullet list", "", Action::EditorLineOp(editor::LineOp::BulletList), actions);
                        menu_action(ui, &p, "Numbered list", "", Action::EditorLineOp(editor::LineOp::NumberedList), actions);
                        menu_action(ui, &p, "Task list", "", Action::EditorLineOp(editor::LineOp::TaskList), actions);
                        menu_action(ui, &p, "Quote", "", Action::EditorLineOp(editor::LineOp::Quote), actions);
                    });

                    ui.menu_button(widgets::px("Tools", 11.0, p.text_dim), |ui| {
                        ui.set_min_width(250.0);
                        menu_action(ui, &p, "Daily notes: Open today", "", Action::OpenDaily { offset: 0 }, actions);
                        menu_action(ui, &p, "Daily notes: Previous day", "", Action::OpenDaily { offset: -1 }, actions);
                        menu_action(ui, &p, "Daily notes: Next day", "", Action::OpenDaily { offset: 1 }, actions);
                        menu_sep(ui, &p);
                        menu_action(ui, &p, "Templates: Insert…", "", Action::OpenModal(Modal::TemplatePicker), actions);
                        menu_action(ui, &p, "Snapshots (file recovery)…", "", Action::OpenSnapshots, actions);
                        menu_action(ui, &p, "Workspaces…", "", Action::OpenModal(Modal::Workspaces), actions);
                        menu_sep(ui, &p);
                        menu_action(ui, &p, "Random note", "", Action::RandomNote, actions);
                        menu_action(ui, &p, "Refresh vault index", "", Action::RefreshVault, actions);
                        let reveal_action = match &vault_root {
                            Some(root) => Action::RevealPath(root.clone()),
                            None => Action::Noop,
                        };
                        menu_action(ui, &p, "Reveal vault folder", "", reveal_action, actions);
                        menu_sep(ui, &p);
                        menu_action(ui, &p, "Settings", "Ctrl+,", Action::OpenModal(Modal::Settings), actions);
                    });

                    ui.menu_button(widgets::px("Help", 11.0, p.text_dim), |ui| {
                        ui.set_min_width(210.0);
                        menu_action(ui, &p, "About Ruby Notes", "", Action::OpenModal(Modal::About), actions);
                        menu_action(ui, &p, "Keyboard shortcuts", "", Action::SetSettingsSection("hotkeys".to_owned()), actions);
                        menu_action(ui, &p, "Settings", "", Action::OpenModal(Modal::Settings), actions);
                    });

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(4.0);
                        if ui.add(egui::Button::new(widgets::px("Quit", 11.0, p.flame)).frame(false))
                            .on_hover_text("Save all and quit (Ctrl+Q)").clicked() {
                            actions.push(Action::Quit);
                        }
                        if ui.add(egui::Button::new(egui::RichText::new("Aa").font(theme::bold(15.0)).color(p.gold)).frame(false))
                            .on_hover_text("Fonts, text size and colors").clicked() {
                            actions.push(Action::OpenSettingsSection("appearance".to_owned()));
                        }
                        let text = format!("◆ {}", truncate(&vault_label, 22));
                        if ui
                            .add(egui::Button::new(widgets::pixel_if(11.0, p.gold, &text)).frame(false))
                            .on_hover_text("Switch vault")
                            .clicked()
                        {
                            actions.push(Action::OpenModal(Modal::VaultSwitcher));
                        }
                        ui.add_space(6.0);
                        if widgets::icon_button(ui, &p, Icon::Command, 13.0, false, "Command palette (Ctrl+P)").clicked() {
                            actions.push(Action::OpenModal(Modal::CommandPalette));
                        }
                        if has_vault && widgets::icon_button(ui, &p, Icon::Search, 13.0, false, "Quick switcher (Ctrl+O)").clicked() {
                            actions.push(Action::OpenModal(Modal::QuickSwitcher));
                        }
                        if has_vault && widgets::icon_button(ui, &p, Icon::Search, 13.0, false, "Search in vault (Ctrl+Shift+F)").clicked() {
                            actions.push(Action::FocusSearchInput);
                        }
                    });
                });
            });
    }

    pub fn show_ribbon(&mut self, root: &mut Ui, actions: &mut Vec<Action>) {
        let p = self.palette;
        let has_vault = self.vault.is_some();
        let left_visible = self.ui.left_visible;
        let left_mode = self.left_mode;
        let plugins = (
            self.settings.plugin_enabled("file-explorer"),
            self.settings.plugin_enabled("search"),
            self.settings.plugin_enabled("bookmarks"),
            self.settings.plugin_enabled("tags"),
            self.settings.plugin_enabled("graph"),
            self.settings.plugin_enabled("canvas"),
            self.settings.plugin_enabled("daily-notes"),
            self.settings.plugin_enabled("templates"),
            self.settings.plugin_enabled("command-palette"),
            self.settings.plugin_enabled("file-recovery"),
            self.settings.plugin_enabled("workspaces"),
        );
        egui::Panel::left("ruby-ribbon")
            .exact_size(46.0)
            .resizable(false)
            .frame(Frame::NONE.fill(p.header).inner_margin(Margin::symmetric(0, 5)))
            .show(root, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let (logo_rect, logo_resp) = ui.allocate_exact_size(vec2(46.0, 34.0), Sense::click());
                if logo_resp.hovered() {
                    ui.painter().rect_filled(logo_rect, CornerRadius::ZERO, p.panel_hi);
                }
                let r = Rect::from_center_size(logo_rect.center(), Vec2::splat(24.0));
                self.textures.paint_logo(ui.painter(), r);
                if logo_resp.clicked() {
                    actions.push(Action::OpenModal(Modal::VaultSwitcher));
                }
                logo_resp.on_hover_text("Ruby Notes — switch vault");

                let left_active = |mode: LeftMode| left_visible && left_mode == mode;
                if plugins.0 && widgets::ribbon_button(ui, &p, Icon::Files, left_active(LeftMode::Files), "Files (toggle sidebar)").clicked() {
                    actions.push(Action::RibbonLeftMode(LeftMode::Files));
                }
                if plugins.1 && widgets::ribbon_button(ui, &p, Icon::Search, left_active(LeftMode::Search), "Search in vault (Ctrl+Shift+F)").clicked() {
                    actions.push(Action::RibbonLeftMode(LeftMode::Search));
                }
                if plugins.2 && widgets::ribbon_button(ui, &p, Icon::Bookmark, left_active(LeftMode::Bookmarks), "Bookmarks").clicked() {
                    actions.push(Action::RibbonLeftMode(LeftMode::Bookmarks));
                }
                if plugins.3 && widgets::ribbon_button(ui, &p, Icon::Tag, left_active(LeftMode::Tags), "Tags").clicked() {
                    actions.push(Action::RibbonLeftMode(LeftMode::Tags));
                }

                let (rect, _) = ui.allocate_exact_size(vec2(46.0, 8.0), Sense::hover());
                dither::paint_dither_rule(ui.painter(), rect.shrink2(vec2(5.0, 3.0)), &p);

                if has_vault && plugins.4 {
                    if widgets::ribbon_button(ui, &p, Icon::Graph, false, "Graph view (Ctrl+G)").clicked() {
                        actions.push(Action::OpenGraph { local: false, center: None });
                    }
                }
                if has_vault && plugins.5 {
                    if widgets::ribbon_button(ui, &p, Icon::Canvas, false, "New canvas").clicked() {
                        actions.push(Action::NewCanvas { folder: None });
                    }
                }
                if has_vault && plugins.6 {
                    if widgets::ribbon_button(ui, &p, Icon::Daily, false, "Today's daily note (Ctrl+Shift+D)").clicked() {
                        actions.push(Action::OpenDaily { offset: 0 });
                    }
                }
                if has_vault && plugins.7 {
                    if widgets::ribbon_button(ui, &p, Icon::Template, false, "Insert template").clicked() {
                        actions.push(Action::OpenModal(Modal::TemplatePicker));
                    }
                }

                let (rect, _) = ui.allocate_exact_size(vec2(46.0, 8.0), Sense::hover());
                dither::paint_dither_rule(ui.painter(), rect.shrink2(vec2(5.0, 3.0)), &p);

                if plugins.8 && widgets::ribbon_button(ui, &p, Icon::Command, false, "Command palette (Ctrl+P)").clicked() {
                    actions.push(Action::OpenModal(Modal::CommandPalette));
                }
                if has_vault && plugins.9 && widgets::ribbon_button(ui, &p, Icon::History, false, "Snapshots (file recovery)").clicked() {
                    actions.push(Action::OpenSnapshots);
                }
                if has_vault && plugins.10 && widgets::ribbon_button(ui, &p, Icon::Workspace, false, "Workspaces").clicked() {
                    actions.push(Action::OpenModal(Modal::Workspaces));
                }
                if widgets::ribbon_button(ui, &p, Icon::Gear, false, "Settings (Ctrl+,)").clicked() {
                    actions.push(Action::OpenModal(Modal::Settings));
                }
                if widgets::ribbon_button(ui, &p, Icon::Help, false, "About Ruby Notes").clicked() {
                    actions.push(Action::OpenModal(Modal::About));
                }
            });
    }
}

// ---------------------------------------------------------------------------
// Left sidebar (Files / Search / Bookmarks / Tags)
// ---------------------------------------------------------------------------

impl RubyNotesApp {
    pub fn show_left_sidebar(&mut self, root: &mut Ui, actions: &mut Vec<Action>) {
        if !self.ui.left_visible || self.vault.is_none() {
            return;
        }
        let p = self.palette;
        let mode = self.left_mode;
        let active_note = self.workspace.active_note_rel();
        let selected = self.selected_file.clone();
        let show_all_ext = self.settings.files.show_all_extensions;
        let mut new_width = self.ui.left_width;
        egui::Panel::left("ruby-left")
            .resizable(true)
            .default_size(self.ui.left_width + 1.0)
            .size_range(230.0..=(root.available_width() * 0.31).clamp(230.0, 560.0))
            .frame(Frame::NONE.fill(p.panel).inner_margin(Margin::ZERO))
            .show(root, |ui| {
                let rect = ui.max_rect();
                self.textures.paint_grain(ui.painter(), rect, &p, 2.0);
                let bar = Rect::from_min_size(rect.min, vec2(rect.width(), 30.0));
                ui.painter().rect_filled(bar, CornerRadius::ZERO, p.header);
                ui.painter().line_segment([bar.left_bottom(), bar.right_bottom()], Stroke::new(1.0, p.border));
                ui.scope_builder(
                    UiBuilder::new()
                        .max_rect(bar.shrink2(vec2(4.0, 2.0)))
                        .layout(Layout::left_to_right(Align::Center)),
                    |ui| {
                        let modes = [LeftMode::Files, LeftMode::Search, LeftMode::Bookmarks, LeftMode::Tags];
                        // Budget all three gaps, or egui grows the panel on every frame.
                        let each = (ui.available_width() - 3.0 * ui.spacing().item_spacing.x) / 4.0;
                        for m in modes {
                            let enabled = match m {
                                LeftMode::Files => self.settings.plugin_enabled("file-explorer"),
                                LeftMode::Search => self.settings.plugin_enabled("search"),
                                LeftMode::Bookmarks => self.settings.plugin_enabled("bookmarks"),
                                LeftMode::Tags => self.settings.plugin_enabled("tags"),
                            };
                            if !enabled {
                                continue;
                            }
                            let (r, resp) = ui.allocate_exact_size(vec2(each, 26.0), Sense::click());
                            let active = m == mode;
                            if active {
                                ui.painter().rect_filled(r, CornerRadius::ZERO, p.panel);
                                ui.painter().rect_filled(
                                    Rect::from_min_size(r.left_bottom() - vec2(0.0, 2.0), vec2(r.width(), 2.0)),
                                    CornerRadius::ZERO,
                                    p.ember,
                                );
                            } else if resp.hovered() {
                                ui.painter().rect_filled(r, CornerRadius::ZERO, p.panel_hi);
                            }
                            dither::paint_icon(
                                ui.painter(),
                                Rect::from_center_size(r.center() - vec2(0.0, 1.0), Vec2::splat(15.0)),
                                m.icon(),
                                if active || resp.hovered() { p.gold } else { p.text_dim },
                            );
                            if resp.clicked() {
                                actions.push(Action::ShowLeftMode(m));
                            }
                            resp.on_hover_text(m.label());
                        }
                    },
                );
                let content_rect = Rect::from_min_max(pos2(rect.left(), bar.bottom() + 1.0), rect.max);
                ui.scope_builder(UiBuilder::new().max_rect(content_rect), |ui| match mode {
                    LeftMode::Files => {
                        if let Some(vault) = &self.vault {
                            files_panel(
                                ui,
                                &p,
                                vault,
                                &mut self.file_tree_state,
                                &selected,
                                active_note.as_deref(),
                                show_all_ext,
                                actions,
                            );
                        }
                    }
                    LeftMode::Search => self.show_search_panel(ui, actions),
                    LeftMode::Bookmarks => self.show_bookmarks_panel(ui, actions),
                    LeftMode::Tags => self.show_tags_panel(ui, actions),
                });
                ui.painter().rect_filled(
                    Rect::from_min_size(pos2(rect.right() - 1.0, rect.top()), vec2(1.0, rect.height())),
                    CornerRadius::ZERO,
                    p.border,
                );
                new_width = rect.width();
            });
        if (self.ui.left_width - new_width).abs() > 0.5 {
            self.ui.left_width = new_width;
            self.workspace.dirty = true;
        }
    }

    fn show_search_panel(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let p = self.palette;
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            let resp = widgets::text_input(
                ui,
                &p,
                &mut self.search.query,
                "Search notes…",
                (ui.available_width() - 8.0).max(80.0),
            );
            if resp.changed() {
                self.search.dirty = true;
                self.search.typed_at = self.last_time;
            }
            if self.search.focus {
                resp.request_focus();
                self.search.focus = false;
            }
        });
        ui.add_space(3.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            if widgets::button(ui, &p, "Aa", self.search.options.case_sensitive).clicked() {
                self.search.options.case_sensitive = !self.search.options.case_sensitive;
                self.search.dirty = true;
                self.search.typed_at = self.last_time - 1.0;
            }
            if widgets::button(ui, &p, ".*", self.search.options.regex).clicked() {
                self.search.options.regex = !self.search.options.regex;
                self.search.dirty = true;
                self.search.typed_at = self.last_time - 1.0;
            }
            if widgets::button(ui, &p, "W", self.search.options.whole_word).clicked() {
                self.search.options.whole_word = !self.search.options.whole_word;
                self.search.dirty = true;
                self.search.typed_at = self.last_time - 1.0;
            }
            if widgets::button(ui, &p, "BOOKMARK", false).clicked() {
                actions.push(Action::BookmarkSearch { query: self.search.query.clone() });
            }
        });
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.add(egui::Label::new(widgets::mono(
                "path: file: tag: -term OR /regex/",
                10.0,
                p.text_faint,
            )));
        });
        let (line_rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
        ui.painter().rect_filled(line_rect, CornerRadius::ZERO, p.border);

        if self.search.query.trim().is_empty() {
            ui.add_space(14.0);
            ui.vertical_centered(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::hover());
                dither::paint_icon(ui.painter(), r, Icon::Search, p.ember);
                ui.add_space(4.0);
                ui.add(egui::Label::new(widgets::pxb("SEARCH THE VAULT", 13.0, p.gold)));
                ui.add_space(4.0);
                ui.add(egui::Label::new(widgets::body(
                    "Find any line in any note. Operators:\npath:Folder   file:Name   tag:#topic\n-term   OR   /regex/   \"exact phrase\"",
                    12.5,
                    p.text_dim,
                )));
            });
            return;
        }
        let Some(outcome) = self.search.outcome.clone() else {
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                ui.add(egui::Label::new(widgets::body("Searching…", 12.5, p.text_faint)));
            });
            return;
        };
        if let Some(err) = &outcome.error {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                ui.add(egui::Label::new(widgets::body(err.clone(), 12.5, p.crimson)));
            });
            return;
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.add(egui::Label::new(widgets::mono(
                format!(
                    "{} match{} in {} file{}{}",
                    outcome.total_hits,
                    if outcome.total_hits == 1 { "" } else { "es" },
                    outcome.files_matched,
                    if outcome.files_matched == 1 { "" } else { "s" },
                    if outcome.truncated { " · showing first 200" } else { "" }
                ),
                11.0,
                p.text_dim,
            )));
        });
        ui.add_space(4.0);
        let max_w = (ui.available_width() - 16.0).max(100.0);
        ScrollArea::vertical()
            .id_salt("ruby-search-results")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for hit in &outcome.hits {
                    let title = hit
                        .rel
                        .file_stem()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_default();
                    let mut snippet = egui::text::LayoutJob::default();
                    snippet.wrap.max_width = max_w - 12.0;
                    let base = theme::body(12.0);
                    let mut fmt_before = egui::text::TextFormat::simple(base.clone(), p.text_dim);
                    fmt_before.background = Color32::TRANSPARENT;
                    snippet.append(&hit.before, 0.0, fmt_before);
                    let mut fmt_match = egui::text::TextFormat::simple(theme::bold(12.0), p.gold);
                    fmt_match.background = p.blood;
                    snippet.append(&hit.matched, 0.0, fmt_match);
                    let mut fmt_after = egui::text::TextFormat::simple(base, p.text_dim);
                    fmt_after.background = Color32::TRANSPARENT;
                    snippet.append(&hit.after, 0.0, fmt_after);
                    let galley = ui.fonts_mut(|f| f.layout_job(snippet));
                    let row_h = galley.size().y + 27.0;
                    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(rect, CornerRadius::ZERO, p.panel_hi);
                    }
                    ui.painter().text(
                        pos2(rect.left() + 9.0, rect.top() + 3.0),
                        Align2::LEFT_TOP,
                        truncate(&title, 28),
                        theme::pixel(11.0),
                        p.flame,
                    );
                    ui.painter().text(
                        pos2(rect.right() - 8.0, rect.top() + 3.0),
                        Align2::RIGHT_TOP,
                        format!(":{}", hit.line + 1),
                        theme::mono(10.5),
                        p.text_faint,
                    );
                    ui.painter().galley(pos2(rect.left() + 10.0, rect.top() + 22.0), galley, Color32::WHITE);
                    if resp.clicked() {
                        actions.push(Action::OpenPathAtLine {
                            rel: hit.rel.clone(),
                            line: hit.line,
                            col: Some(hit.col),
                        });
                    }
                }
                ui.add_space(30.0);
            });
    }

    fn show_bookmarks_panel(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let p = self.palette;
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            if widgets::button(ui, &p, "+ CURRENT", false).clicked() {
                actions.push(Action::BookmarkActive);
            }
            if widgets::button(ui, &p, "+ SEARCH", false).clicked() {
                actions.push(Action::BookmarkSearch { query: self.search.query.clone() });
            }
        });
        ui.add_space(4.0);
        if self.bookmarks.is_empty() {
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                ui.add(egui::Label::new(widgets::body(
                    "No bookmarks yet.\nBookmark notes, canvases or searches to pin them here.",
                    12.5,
                    p.text_dim,
                )));
            });
            return;
        }
        let bookmarks = self.bookmarks.clone();
        ScrollArea::vertical()
            .id_salt("ruby-bookmarks")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (i, bm) in bookmarks.iter().enumerate() {
                    let (icon, subtitle) = match &bm.kind {
                        crate::workspace::BookmarkKind::Note { path } => (Icon::Note, util::rel_display(path)),
                        crate::workspace::BookmarkKind::Canvas { path } => (Icon::Canvas, util::rel_display(path)),
                        crate::workspace::BookmarkKind::Heading { path, heading } => {
                            (Icon::Hash, format!("{} › {}", util::rel_display(path), heading))
                        }
                        crate::workspace::BookmarkKind::Search { query } => (Icon::Search, format!("search: {query}")),
                    };
                    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(rect, CornerRadius::ZERO, p.panel_hi);
                    }
                    dither::paint_icon(
                        ui.painter(),
                        Rect::from_min_size(pos2(rect.left() + 8.0, rect.top() + 9.0), Vec2::splat(15.0)),
                        icon,
                        p.ember,
                    );
                    ui.painter().text(
                        pos2(rect.left() + 30.0, rect.top() + 4.0),
                        Align2::LEFT_TOP,
                        truncate(&bm.title, 30),
                        theme::pixel(11.0),
                        p.gold,
                    );
                    ui.painter().text(
                        pos2(rect.left() + 30.0, rect.top() + 19.0),
                        Align2::LEFT_TOP,
                        truncate(&subtitle, 42),
                        theme::mono(10.0),
                        p.text_faint,
                    );
                    resp.context_menu(|ui| {
                        if ui.button("Open").clicked() {
                            actions.push(Action::OpenBookmark(i));
                            ui.close();
                        }
                        if ui.button("Remove bookmark").clicked() {
                            actions.push(Action::RemoveBookmark { key: bm.key() });
                            ui.close();
                        }
                    });
                    if resp.clicked() {
                        actions.push(Action::OpenBookmark(i));
                    }
                }
            });
    }

    fn show_tags_panel(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let p = self.palette;
        let mut tags: Vec<(String, usize)> = self
            .vault
            .as_ref()
            .map(|v| v.tags.values().map(|t| (t.name.clone(), t.count)).collect())
            .unwrap_or_default();
        if tags.is_empty() {
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                ui.add(egui::Label::new(widgets::body(
                    "No tags yet.\nType #tag anywhere in a note to create one.",
                    12.5,
                    p.text_dim,
                )));
            });
            return;
        }
        tags.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase())));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.add(egui::Label::new(widgets::mono(format!("{} tags", tags.len()), 11.0, p.text_dim)));
        });
        ui.add_space(2.0);
        ScrollArea::vertical()
            .id_salt("ruby-tags")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (tag, count) in &tags {
                    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(rect, CornerRadius::ZERO, p.panel_hi);
                    }
                    ui.painter().text(
                        pos2(rect.left() + 10.0, rect.center().y),
                        Align2::LEFT_CENTER,
                        format!("#{tag}"),
                        theme::pixel(11.0),
                        if resp.hovered() { p.gold } else { p.flame },
                    );
                    ui.painter().text(
                        pos2(rect.right() - 10.0, rect.center().y),
                        Align2::RIGHT_CENTER,
                        count.to_string(),
                        theme::mono(11.0),
                        p.text_faint,
                    );
                    if resp.clicked() {
                        actions.push(Action::OpenSearch(format!("tag:#{tag}")));
                    }
                }
                ui.add_space(24.0);
            });
    }
}

// ---------------------------------------------------------------------------
// File explorer
// ---------------------------------------------------------------------------

fn kind_icon(kind: FileKind) -> Icon {
    match kind {
        FileKind::Markdown => Icon::Note,
        FileKind::Canvas => Icon::Canvas,
        FileKind::Image => Icon::Eye,
        FileKind::Audio | FileKind::Video => Icon::Play,
        FileKind::Pdf | FileKind::Other => Icon::Files,
    }
}

fn dir_has_visible(dir: &FolderNode, show_all_ext: bool) -> bool {
    if show_all_ext {
        return true;
    }
    if dir.files.iter().any(|f| !matches!(FileKind::of(f), FileKind::Other)) {
        return true;
    }
    dir.dirs.values().any(|d| dir_has_visible(d, show_all_ext))
}

#[allow(clippy::too_many_arguments)]
fn files_panel(
    ui: &mut Ui,
    p: &Palette,
    vault: &Vault,
    collapsed: &mut HashMap<PathBuf, bool>,
    selected: &Option<PathBuf>,
    active: Option<&Path>,
    show_all_ext: bool,
    actions: &mut Vec<Action>,
) {
    ui.add_space(5.0);
    ui.horizontal(|ui| {
        ui.add_space(6.0);
        if widgets::icon_button(ui, p, Icon::Note, 13.0, false, "New note (Ctrl+N)").clicked() {
            actions.push(Action::NewNote { folder: None });
        }
        if widgets::icon_button(ui, p, Icon::FolderPlus, 13.0, false, "New folder").clicked() {
            actions.push(Action::NewFolder { parent: None });
        }
        if widgets::icon_button(ui, p, Icon::Canvas, 13.0, false, "New canvas (Ctrl+Shift+N)").clicked() {
            actions.push(Action::NewCanvas { folder: None });
        }
        if widgets::icon_button(ui, p, Icon::Refresh, 13.0, false, "Refresh vault index").clicked() {
            actions.push(Action::RefreshVault);
        }
        if widgets::icon_button(ui, p, Icon::Up, 13.0, false, "Collapse all folders").clicked() {
            collapse_all(&vault.tree, collapsed);
        }
    });
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::ZERO, p.border);
    ScrollArea::vertical()
        .id_salt("ruby-file-tree")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            show_tree_node(ui, &vault.tree, 0, collapsed, selected, active, show_all_ext, p, actions);
            ui.add_space(30.0);
        });
}

fn collapse_all(node: &FolderNode, collapsed: &mut HashMap<PathBuf, bool>) {
    for dir in node.dirs.values() {
        collapsed.insert(dir.rel.clone(), true);
        collapse_all(dir, collapsed);
    }
}

#[allow(clippy::too_many_arguments)]
fn show_tree_node(
    ui: &mut Ui,
    node: &FolderNode,
    depth: usize,
    collapsed: &mut HashMap<PathBuf, bool>,
    selected: &Option<PathBuf>,
    active: Option<&Path>,
    show_all_ext: bool,
    p: &Palette,
    actions: &mut Vec<Action>,
) {
    let indent = 8.0 + depth as f32 * 12.0;
    for dir in node.dirs.values() {
        if !dir_has_visible(dir, show_all_ext) {
            continue;
        }
        let is_collapsed = *collapsed.get(&dir.rel).unwrap_or(&false);
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(rect, CornerRadius::ZERO, p.panel_hi);
        }
        dither::paint_icon(
            ui.painter(),
            Rect::from_min_size(pos2(rect.left() + indent - 2.0, rect.top() + 5.0), Vec2::splat(12.0)),
            if is_collapsed { Icon::ChevronRight } else { Icon::ChevronDown },
            p.text_faint,
        );
        dither::paint_icon(
            ui.painter(),
            Rect::from_min_size(pos2(rect.left() + indent + 12.0, rect.top() + 4.0), Vec2::splat(14.0)),
            if is_collapsed { Icon::Files } else { Icon::FolderOpen },
            p.ember,
        );
        ui.painter().text(
            pos2(rect.left() + indent + 32.0, rect.center().y),
            Align2::LEFT_CENTER,
            truncate(&dir.name, 30),
            theme::pixel(11.0),
            p.text_dim,
        );
        if resp.clicked() {
            if is_collapsed {
                collapsed.remove(&dir.rel);
            } else {
                collapsed.insert(dir.rel.clone(), true);
            }
        }
        let dir_rel = dir.rel.clone();
        resp.context_menu(|ui| {
            if ui.button("New note here").clicked() {
                actions.push(Action::NewNote { folder: Some(dir_rel.clone()) });
                ui.close();
            }
            if ui.button("New folder here").clicked() {
                actions.push(Action::NewFolder { parent: Some(dir_rel.clone()) });
                ui.close();
            }
            if ui.button("New canvas here").clicked() {
                actions.push(Action::NewCanvas { folder: Some(dir_rel.clone()) });
                ui.close();
            }
            ui.separator();
            if ui.button("Rename…").clicked() {
                actions.push(Action::RenamePath(dir_rel.clone()));
                ui.close();
            }
            if ui.button("Delete…").clicked() {
                actions.push(Action::DeletePath { path: dir_rel.clone(), force: false });
                ui.close();
            }
            if ui.button("Copy path").clicked() {
                actions.push(Action::CopyPath(dir_rel.clone()));
                ui.close();
            }
            if ui.button("Reveal in file manager").clicked() {
                actions.push(Action::RevealPath(dir_rel.clone()));
                ui.close();
            }
        });
        if !is_collapsed {
            show_tree_node(ui, dir, depth + 1, collapsed, selected, active, show_all_ext, p, actions);
        }
    }
    for rel in &node.files {
        let kind = FileKind::of(rel);
        if !show_all_ext && matches!(kind, FileKind::Other) {
            continue;
        }
        let file_name = rel
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let label = if kind == FileKind::Markdown {
            rel.file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| file_name.clone())
        } else {
            file_name
        };
        let is_active = active == Some(rel.as_path());
        let is_selected = selected.as_ref() == Some(rel);
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
        if is_active {
            ui.painter().rect_filled(rect, CornerRadius::ZERO, p.selection);
            ui.painter().rect_filled(
                Rect::from_min_size(rect.left_top(), vec2(2.0, rect.height())),
                CornerRadius::ZERO,
                p.ember,
            );
        } else if resp.hovered() {
            ui.painter().rect_filled(rect, CornerRadius::ZERO, p.panel_hi);
        } else if is_selected {
            ui.painter().rect_filled(rect, CornerRadius::ZERO, p.panel);
        }
        let color = if is_active {
            p.gold
        } else if resp.hovered() {
            p.text
        } else {
            p.text_dim
        };
        dither::paint_icon(
            ui.painter(),
            Rect::from_min_size(pos2(rect.left() + indent + 12.0, rect.top() + 4.0), Vec2::splat(14.0)),
            kind_icon(kind),
            if is_active { p.gold } else { p.ember },
        );
        ui.painter().text(
            pos2(rect.left() + indent + 32.0, rect.center().y),
            Align2::LEFT_CENTER,
            truncate(&label, 32),
            theme::pixel(11.0),
            color,
        );
        let rel_copy = rel.clone();
        let parent = rel.parent().unwrap_or(Path::new("")).to_path_buf();
        resp.context_menu(|ui| {
            if ui.button("Open").clicked() {
                actions.push(Action::OpenPath { rel: rel_copy.clone(), new_tab: false });
                ui.close();
            }
            if ui.button("Open in new tab").clicked() {
                actions.push(Action::OpenPath { rel: rel_copy.clone(), new_tab: true });
                ui.close();
            }
            ui.separator();
            if kind == FileKind::Markdown {
                if ui.button("Bookmark").clicked() {
                    actions.push(Action::OpenPath { rel: rel_copy.clone(), new_tab: false });
                    actions.push(Action::BookmarkActive);
                    ui.close();
                }
                if ui.button("New note in this folder").clicked() {
                    actions.push(Action::NewNote { folder: Some(parent.clone()) });
                    ui.close();
                }
            }
            if ui.button("Rename…").clicked() {
                actions.push(Action::RenamePath(rel_copy.clone()));
                ui.close();
            }
            if ui.button("Duplicate").clicked() {
                actions.push(Action::DuplicatePath(rel_copy.clone()));
                ui.close();
            }
            if ui.button("Delete…").clicked() {
                actions.push(Action::DeletePath { path: rel_copy.clone(), force: false });
                ui.close();
            }
            ui.separator();
            if ui.button("Copy path").clicked() {
                actions.push(Action::CopyPath(rel_copy.clone()));
                ui.close();
            }
            if ui.button("Reveal in file manager").clicked() {
                actions.push(Action::RevealPath(rel_copy.clone()));
                ui.close();
            }
            if ui.button("Open externally").clicked() {
                actions.push(Action::OpenExternally(rel_copy.clone()));
                ui.close();
            }
        });
        if resp.clicked() {
            let new_tab = ui.input(|i| i.modifiers.command);
            actions.push(Action::OpenPath { rel: rel.clone(), new_tab });
        }
    }
}

// ---------------------------------------------------------------------------
// Right sidebar
// ---------------------------------------------------------------------------

struct RightData {
    rel: Option<PathBuf>,
    headings: Vec<markdown::HeadingInfo>,
    backlinks: Vec<(PathBuf, usize, String, String, bool)>,
    outgoing: Vec<(String, Option<PathBuf>, bool)>,
    unlinked: Vec<Mention>,
    properties: Vec<(String, String)>,
    stats: Option<(usize, u64, SystemTime)>,
    backlink_count: usize,
    other_kind: Option<String>,
    plain: String,
}

impl RubyNotesApp {
    pub fn show_right_sidebar(&mut self, root: &mut Ui, actions: &mut Vec<Action>) {
        if !self.ui.right_visible || self.vault.is_none() {
            return;
        }
        let p = self.palette;
        let mut data = RightData {
            rel: None,
            headings: Vec::new(),
            backlinks: Vec::new(),
            outgoing: Vec::new(),
            unlinked: Vec::new(),
            properties: Vec::new(),
            stats: None,
            backlink_count: 0,
            other_kind: None,
            plain: String::new(),
        };
        let active_rel = self.workspace.active_note_rel();
        if let (Some(rel), Some(vault)) = (&active_rel, &self.vault) {
            data.rel = Some(rel.clone());
            if let Some(note) = vault.notes.get(rel) {
                data.headings = note.headings.clone();
                data.stats = Some((note.words, note.size, note.modified));
                for b in vault.backlinks_for(rel) {
                    let context = vault
                        .read_text(&b.from)
                        .ok()
                        .and_then(|c| c.lines().nth(b.line).map(|l| l.trim().to_owned()))
                        .unwrap_or_else(|| b.link_label.clone());
                    data.backlinks.push((b.from.clone(), b.line, truncate(&context, 80), b.link_label.clone(), b.embed));
                }
                data.backlink_count = data.backlinks.len();
                for link in &note.links {
                    let resolved = match vault.resolve_link(rel, &link.target) {
                        LinkResolution::Note(t) | LinkResolution::Asset(t) => Some(t),
                        LinkResolution::Unresolved => None,
                    };
                    let mut label = link.target.clone();
                    if let Some(h) = &link.heading {
                        if !label.is_empty() {
                            label.push_str(" > ");
                        }
                        label.push_str(h);
                    }
                    data.outgoing.push((label, resolved, link.embed));
                }
            }
            if let Ok(content) = vault.read_text(rel) {
                data.plain = content.clone();
                let doc = markdown::parse(&content);
                if let Some(fm) = doc.frontmatter {
                    data.properties = fm;
                }
            }
            let need_unlinked = *self.ui.right_sections.get("unlinked").unwrap_or(&false);
            if need_unlinked {
                if let Some(note) = vault.notes.get(rel) {
                    let fresh = self
                        .unlinked_cache
                        .as_ref()
                        .map(|(r, m, _)| r == rel && *m == note.modified)
                        .unwrap_or(false);
                    if !fresh {
                        let mentions = vault.unlinked_mentions(rel);
                        self.unlinked_cache = Some((rel.clone(), note.modified, mentions));
                    }
                    if let Some((_, _, mentions)) = &self.unlinked_cache {
                        data.unlinked = mentions.clone();
                    }
                }
            }
        } else if let Some(tab) = self.workspace.active_tab() {
            data.other_kind = Some(match &tab.kind {
                TabKind::Canvas(c) => format!("Canvas · {} nodes · {} edges", c.doc.nodes.len(), c.doc.edges.len()),
                TabKind::Graph(g) => format!("Graph · {} nodes · {} edges", g.sim.data.nodes.len(), g.sim.data.edges.len()),
                TabKind::Asset(a) => format!("{} · {}", FileKind::of(&a.rel).label(), util::rel_display(&a.rel)),
                TabKind::Note(_) => String::new(),
            });
        }
        let mut new_width = self.ui.right_width;
        let sections = &mut self.ui.right_sections;
        egui::Panel::right("ruby-right")
            .resizable(true)
            .default_size(self.ui.right_width + 1.0)
            .size_range(230.0..=(root.available_width() - 380.0).clamp(230.0, 560.0))
            .frame(Frame::NONE.fill(p.panel).inner_margin(Margin::ZERO))
            .show(root, |ui| {
                let rect = ui.max_rect();
                self.textures.paint_grain(ui.painter(), rect, &p, 2.0);
                ui.painter().rect_filled(
                    Rect::from_min_size(rect.left_top(), vec2(1.0, rect.height())),
                    CornerRadius::ZERO,
                    p.border,
                );
                ScrollArea::vertical()
                    .id_salt("ruby-right-scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| match &data.rel {
                        Some(rel) => {
                            let collapsed = sections.entry("outline".to_owned()).or_insert(false);
                            widgets::section_header(ui, &p, Icon::BulletList, "OUTLINE", Some(&data.headings.len().to_string()), Some(collapsed));
                            if !*sections.get("outline").unwrap_or(&false) {
                                if data.headings.is_empty() {
                                    dim_row(ui, &p, "No headings in this note");
                                }
                                for h in &data.headings {
                                    let indent = 10.0 + (h.level.saturating_sub(1)) as f32 * 11.0;
                                    let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
                                    if resp.hovered() {
                                        ui.painter().rect_filled(row, CornerRadius::ZERO, p.panel_hi);
                                    }
                                    ui.painter().text(
                                        pos2(row.left() + indent, row.center().y),
                                        Align2::LEFT_CENTER,
                                        truncate(&h.text, 34),
                                        theme::pixel(if h.level <= 2 { 11.0 } else { 10.0 }),
                                        if resp.hovered() { p.gold } else if h.level <= 2 { p.text } else { p.text_dim },
                                    );
                                    if resp.clicked() {
                                        actions.push(Action::JumpActive {
                                            target: crate::workspace::JumpTarget::Heading(h.text.clone()),
                                        });
                                    }
                                }
                                ui.add_space(4.0);
                            }

                            let collapsed = sections.entry("backlinks".to_owned()).or_insert(false);
                            widgets::section_header(ui, &p, Icon::Link, "BACKLINKS", Some(&data.backlinks.len().to_string()), Some(collapsed));
                            if !*sections.get("backlinks").unwrap_or(&false) {
                                if data.backlinks.is_empty() {
                                    dim_row(ui, &p, "No backlinks found");
                                }
                                for (from, line, context, _label, embed) in &data.backlinks {
                                    let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::click());
                                    if resp.hovered() {
                                        ui.painter().rect_filled(row, CornerRadius::ZERO, p.panel_hi);
                                    }
                                    let title = from.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                                    dither::paint_icon(ui.painter(), Rect::from_min_size(pos2(row.left() + 8.0, row.top() + 6.0), Vec2::splat(13.0)), Icon::Note, p.ember);
                                    ui.painter().text(pos2(row.left() + 26.0, row.top() + 4.0), Align2::LEFT_TOP, truncate(&title, 24), theme::pixel(11.0), p.flame);
                                    ui.painter().text(pos2(row.right() - 8.0, row.top() + 4.0), Align2::RIGHT_TOP, format!(":{}", line + 1), theme::mono(10.0), p.text_faint);
                                    if *embed {
                                        ui.painter().text(pos2(row.right() - 44.0, row.top() + 4.0), Align2::RIGHT_TOP, "EMBED", theme::pixel(8.5), p.text_faint);
                                    }
                                    ui.painter().text(pos2(row.left() + 26.0, row.top() + 21.0), Align2::LEFT_TOP, truncate(context, 46), theme::body(11.5), p.text_dim);
                                    if resp.clicked() {
                                        actions.push(Action::OpenPathAtLine { rel: from.clone(), line: *line, col: None });
                                    }
                                }
                                ui.add_space(4.0);
                            }

                            let collapsed = sections.entry("outgoing".to_owned()).or_insert(true);
                            widgets::section_header(ui, &p, Icon::ArrowUpRight, "OUTGOING LINKS", Some(&data.outgoing.len().to_string()), Some(collapsed));
                            if !*sections.get("outgoing").unwrap_or(&true) {
                                if data.outgoing.is_empty() {
                                    dim_row(ui, &p, "No outgoing links");
                                }
                                for (target, resolved, embed) in &data.outgoing {
                                    let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
                                    if resp.hovered() {
                                        ui.painter().rect_filled(row, CornerRadius::ZERO, p.panel_hi);
                                    }
                                    dither::paint_icon(ui.painter(), Rect::from_min_size(pos2(row.left() + 8.0, row.top() + 4.0), Vec2::splat(13.0)), if *embed { Icon::Eye } else { Icon::ArrowUpRight }, if resolved.is_some() { p.ember } else { p.text_faint });
                                    ui.painter().text(
                                        pos2(row.left() + 27.0, row.center().y),
                                        Align2::LEFT_CENTER,
                                        truncate(target, 34),
                                        theme::body(12.5),
                                        if resolved.is_some() { p.flame } else { p.text_faint },
                                    );
                                    if let (Some(rel), true) = (resolved, resp.clicked()) {
                                        actions.push(Action::OpenPath { rel: rel.clone(), new_tab: false });
                                    }
                                }
                                ui.add_space(4.0);
                            }

                            let collapsed = sections.entry("unlinked".to_owned()).or_insert(true);
                            widgets::section_header(ui, &p, Icon::Search, "UNLINKED MENTIONS", None, Some(collapsed));
                            if !*sections.get("unlinked").unwrap_or(&true) {
                                if data.unlinked.is_empty() {
                                    dim_row(ui, &p, "No unlinked mentions");
                                }
                                for m in &data.unlinked {
                                    let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
                                    if resp.hovered() {
                                        ui.painter().rect_filled(row, CornerRadius::ZERO, p.panel_hi);
                                    }
                                    let title = m.from.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                                    ui.painter().text(pos2(row.left() + 10.0, row.top() + 4.0), Align2::LEFT_TOP, truncate(&title, 26), theme::pixel(11.0), p.text_dim);
                                    ui.painter().text(pos2(row.right() - 8.0, row.top() + 4.0), Align2::RIGHT_TOP, format!(":{}", m.line + 1), theme::mono(10.0), p.text_faint);
                                    ui.painter().text(pos2(row.left() + 10.0, row.top() + 20.0), Align2::LEFT_TOP, truncate(&m.context, 46), theme::body(11.5), p.text_faint);
                                    if resp.clicked() {
                                        actions.push(Action::OpenPathAtLine { rel: m.from.clone(), line: m.line, col: None });
                                    }
                                }
                                ui.add_space(4.0);
                            }

                            let collapsed = sections.entry("properties".to_owned()).or_insert(false);
                            widgets::section_header(ui, &p, Icon::Template, "PROPERTIES", None, Some(collapsed));
                            if !*sections.get("properties").unwrap_or(&false) {
                                if data.properties.is_empty() {
                                    dim_row(ui, &p, "No frontmatter properties");
                                }
                                for (k, v) in &data.properties {
                                    ui.horizontal(|ui| {
                                        ui.add_space(10.0);
                                        ui.add(egui::Label::new(widgets::mono(k, 11.0, p.text_dim)));
                                        ui.add(egui::Label::new(widgets::body(truncate(v, 28), 12.5, p.text)));
                                    });
                                }
                                ui.horizontal(|ui| {
                                    ui.add_space(8.0);
                                    if widgets::button(ui, &p, "EDIT AT TOP", false).clicked() {
                                        actions.push(Action::JumpActive {
                                            target: crate::workspace::JumpTarget::Char(0),
                                        });
                                    }
                                });
                                ui.add_space(4.0);
                            }

                            let collapsed = sections.entry("stats".to_owned()).or_insert(false);
                            widgets::section_header(ui, &p, Icon::Info, "NOTE INFO", None, Some(collapsed));
                            if !*sections.get("stats").unwrap_or(&false) {
                                if let Some((words, size, modified)) = &data.stats {
                                    let chars = data.plain.chars().count();
                                    let lines = util::line_count(&data.plain);
                                    let info = format!(
                                        "path   {}\nwords  {words}\nchars  {chars}\nlines  {lines}\nread   {} min\nsize   {}\nlinks  {}\nbacks  {}\nmod    {}",
                                        util::rel_display(rel),
                                        util::reading_minutes(*words),
                                        util::fmt_bytes(*size),
                                        data.outgoing.len(),
                                        data.backlink_count,
                                        util::system_time_to_local(*modified).format("%Y-%m-%d %H:%M"),
                                    );
                                    ui.horizontal(|ui| {
                                        ui.add_space(10.0);
                                        ui.add(egui::Label::new(widgets::mono(info, 11.0, p.text_dim)));
                                    });
                                }
                                ui.add_space(6.0);
                            }
                        }
                        None => {
                            ui.add_space(14.0);
                            ui.vertical_centered(|ui| {
                                let (r, _) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::hover());
                                dither::paint_icon(ui.painter(), r, Icon::Info, p.ember);
                                ui.add_space(4.0);
                                ui.add(egui::Label::new(widgets::px("NO NOTE SELECTED", 11.0, p.gold)));
                                ui.add_space(4.0);
                                if let Some(kind) = &data.other_kind {
                                    ui.add(egui::Label::new(widgets::body(kind.clone(), 12.5, p.text_dim)));
                                } else {
                                    ui.add(egui::Label::new(widgets::body(
                                        "Open a note to see its outline, backlinks and properties.",
                                        12.5,
                                        p.text_dim,
                                    )));
                                }
                            });
                        }
                    });
                new_width = rect.width();
            });
        if (self.ui.right_width - new_width).abs() > 0.5 {
            self.ui.right_width = new_width;
            self.workspace.dirty = true;
        }
    }
}

fn dim_row(ui: &mut Ui, p: &Palette, text: &str) {
    ui.horizontal(|ui| {
        ui.add_space(10.0);
        ui.add(egui::Label::new(widgets::body(text.to_owned(), 12.0, p.text_faint)));
    });
}

// ---------------------------------------------------------------------------
// Centre: split layout and panes
// ---------------------------------------------------------------------------

struct SepInfo {
    rect: Rect,
    path: Vec<usize>,
    idx: usize,
    dir: SplitDir,
    span: f32,
}

fn compute_layout(
    node: &crate::workspace::Node,
    rect: Rect,
    path: &mut Vec<usize>,
    out_panes: &mut Vec<(u64, Rect)>,
    out_seps: &mut Vec<SepInfo>,
) {
    use crate::workspace::Node;
    match node {
        Node::Pane(p) => out_panes.push((p.id, rect)),
        Node::Split { dir, children, fractions } => {
            let n = children.len();
            if n == 0 {
                return;
            }
            let gap = 4.0;
            let total: f32 = fractions.iter().map(|f| f.max(0.01)).sum::<f32>().max(0.01);
            let axis = if *dir == SplitDir::Horizontal { rect.width() } else { rect.height() };
            let avail = (axis - gap * (n.saturating_sub(1)) as f32).max(40.0 * n as f32);
            let mut pos = if *dir == SplitDir::Horizontal { rect.left() } else { rect.top() };
            for (i, child) in children.iter().enumerate() {
                let frac = fractions.get(i).copied().unwrap_or(1.0 / n as f32).max(0.01) / total;
                let size = (avail * frac).max(50.0);
                let child_rect = if *dir == SplitDir::Horizontal {
                    Rect::from_min_size(pos2(pos, rect.top()), vec2(size, rect.height()))
                } else {
                    Rect::from_min_size(pos2(rect.left(), pos), vec2(rect.width(), size))
                };
                path.push(i);
                compute_layout(child, child_rect, path, out_panes, out_seps);
                path.pop();
                pos += size;
                if i + 1 < n {
                    let sep_rect = if *dir == SplitDir::Horizontal {
                        Rect::from_min_size(pos2(pos, rect.top()), vec2(gap, rect.height()))
                    } else {
                        Rect::from_min_size(pos2(rect.left(), pos), vec2(rect.width(), gap))
                    };
                    out_seps.push(SepInfo {
                        rect: sep_rect,
                        path: path.clone(),
                        idx: i,
                        dir: *dir,
                        span: avail,
                    });
                    pos += gap;
                }
            }
        }
    }
}

fn adjust_split(root: &mut crate::workspace::Node, path: &[usize], child_idx: usize, delta_px: f32, span_px: f32) {
    use crate::workspace::Node;
    let mut node = root;
    for &idx in path {
        if let Node::Split { children, .. } = node {
            if let Some(child) = children.get_mut(idx) {
                node = child;
            } else {
                return;
            }
        } else {
            return;
        }
    }
    if let Node::Split { children, fractions, .. } = node {
        if child_idx + 1 >= children.len() || fractions.len() != children.len() {
            return;
        }
        let d = (delta_px / span_px.max(40.0)).clamp(-0.5, 0.5);
        let min = 0.08f32;
        let mut a = fractions[child_idx] + d;
        let mut b = fractions[child_idx + 1] - d;
        if a < min {
            let shift = min - a;
            a = min;
            b -= shift;
        }
        if b < min {
            let shift = min - b;
            b = min;
            a -= shift;
        }
        if a >= min && b >= min {
            fractions[child_idx] = a;
            fractions[child_idx + 1] = b;
        }
    }
}

impl RubyNotesApp {
    pub fn show_center(&mut self, root: &mut Ui, actions: &mut Vec<Action>) {
        let p = self.palette;
        egui::CentralPanel::default_margins()
            .frame(Frame::NONE.fill(p.bg).inner_margin(Margin::ZERO))
            .show(root, |ui| {
                if self.vault.is_none() {
                    self.show_welcome(ui, actions);
                    return;
                }
                let rect = ui.available_rect_before_wrap();
                ui.painter().rect_filled(rect, CornerRadius::ZERO, p.bg);
                self.textures.paint_grain(ui.painter(), rect, &p, 2.0);
                let mut panes: Vec<(u64, Rect)> = Vec::new();
                let mut seps: Vec<SepInfo> = Vec::new();
                compute_layout(&self.workspace.root, rect, &mut Vec::new(), &mut panes, &mut seps);
                for (pane_id, pane_rect) in &panes {
                    self.show_pane(ui, *pane_id, *pane_rect, actions);
                }
                let mut drags: Vec<(Vec<usize>, usize, f32, f32)> = Vec::new();
                for sep in &seps {
                    let resp = ui.interact(
                        sep.rect,
                        ui.id().with(("ruby-sep", sep.path.clone(), sep.idx)),
                        Sense::drag(),
                    );
                    let hot = resp.hovered() || resp.dragged();
                    let color = if hot { p.ember } else { p.border };
                    let half = if sep.dir == SplitDir::Horizontal {
                        vec2(1.5, sep.rect.height())
                    } else {
                        vec2(sep.rect.width(), 1.5)
                    };
                    ui.painter().rect_filled(Rect::from_center_size(sep.rect.center(), half), CornerRadius::ZERO, color);
                    if hot {
                        ui.ctx().set_cursor_icon(if sep.dir == SplitDir::Horizontal {
                            CursorIcon::ResizeHorizontal
                        } else {
                            CursorIcon::ResizeVertical
                        });
                    }
                    if resp.dragged() {
                        let d = if sep.dir == SplitDir::Horizontal {
                            resp.drag_delta().x
                        } else {
                            resp.drag_delta().y
                        };
                        if d != 0.0 {
                            drags.push((sep.path.clone(), sep.idx, d, sep.span));
                        }
                    }
                }
                for (path, idx, delta, span) in drags {
                    adjust_split(&mut self.workspace.root, &path, idx, delta, span);
                    self.workspace.dirty = true;
                }
                let time = self.last_time;
                self.save_dirty_canvases(time);
            });
    }

    fn show_pane(&mut self, ui: &mut Ui, pane_id: u64, rect: Rect, actions: &mut Vec<Action>) {
        let p = self.palette;
        let Some(pane) = self.workspace.pane(pane_id) else { return };
        let active_idx = pane.active;
        let tabs_info: Vec<(usize, String, Icon, bool, bool)> = pane
            .tabs
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let dirty = t.kind.note().map(|n| n.dirty).unwrap_or(false)
                    || t.kind.canvas().map(|c| c.dirty).unwrap_or(false);
                (i, t.kind.title(), t.kind.icon(), dirty, t.pinned)
            })
            .collect();
        let pane_active = self.workspace.active_pane == pane_id;

        if pane_active {
            ui.painter().rect_filled(
                Rect::from_min_size(rect.min, vec2(rect.width(), 2.0)),
                CornerRadius::ZERO,
                p.ember,
            );
        }
        let bar_h = 31.0;
        let bar_rect = Rect::from_min_size(rect.min + vec2(0.0, 2.0), vec2(rect.width(), bar_h));
        ui.painter().rect_filled(bar_rect, CornerRadius::ZERO, p.header);
        ui.painter().line_segment([bar_rect.left_bottom(), bar_rect.right_bottom()], Stroke::new(1.0, p.border));

        let mut tab_strip_actions: Vec<Action> = Vec::new();
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(bar_rect.shrink2(vec2(4.0, 2.0)))
                .layout(Layout::left_to_right(Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                for (idx, title, icon, dirty, pinned) in &tabs_info {
                    let short = truncate(title, 22);
                    let text_w = ui
                        .fonts_mut(|f| f.layout_no_wrap(short.clone(), theme::pixel(11.0), p.text).size().x);
                    let width = (text_w + 56.0).clamp(84.0, 236.0);
                    let (tab_rect, resp) = ui.allocate_exact_size(vec2(width, 27.0), Sense::click_and_drag());
                    let active = *idx == active_idx;
                    if active {
                        ui.painter().rect_filled(tab_rect, CornerRadius::ZERO, p.panel);
                        ui.painter().rect_filled(
                            Rect::from_min_size(tab_rect.left_top(), vec2(tab_rect.width(), 2.0)),
                            CornerRadius::ZERO,
                            if pane_active { p.ember } else { p.border_hot },
                        );
                        ui.painter().rect_stroke(tab_rect, CornerRadius::ZERO, Stroke::new(1.0, p.border), StrokeKind::Inside);
                    } else if resp.hovered() {
                        ui.painter().rect_filled(tab_rect, CornerRadius::ZERO, p.panel_hi);
                    }
                    dither::paint_icon(
                        ui.painter(),
                        Rect::from_min_size(pos2(tab_rect.left() + 8.0, tab_rect.center().y - 6.5), Vec2::splat(13.0)),
                        *icon,
                        if active { p.gold } else { p.text_dim },
                    );
                    let clip = ui.painter().with_clip_rect(Rect::from_min_max(
                        pos2(tab_rect.left() + 25.0, tab_rect.top()),
                        pos2(tab_rect.right() - 36.0, tab_rect.bottom()),
                    ));
                    clip.text(
                        pos2(tab_rect.left() + 26.0, tab_rect.center().y),
                        Align2::LEFT_CENTER,
                        &short,
                        theme::pixel(11.0),
                        if active { p.gold } else { p.text_dim },
                    );
                    if *dirty {
                        ui.painter().rect_filled(
                            Rect::from_center_size(pos2(tab_rect.right() - 31.0, tab_rect.center().y), Vec2::splat(5.0)),
                            CornerRadius::ZERO,
                            p.ember,
                        );
                    } else if *pinned {
                        dither::paint_icon(
                            ui.painter(),
                            Rect::from_center_size(pos2(tab_rect.right() - 31.0, tab_rect.center().y), Vec2::splat(10.0)),
                            Icon::Pin,
                            p.text_faint,
                        );
                    }
                    let close_rect = Rect::from_center_size(pos2(tab_rect.right() - 13.0, tab_rect.center().y), Vec2::splat(17.0));
                    let close_resp = ui.interact(close_rect, ui.id().with(("ruby-tab-close", pane_id, idx)), Sense::click());
                    if active || resp.hovered() || close_resp.hovered() {
                        dither::paint_icon(
                            ui.painter(),
                            close_rect.shrink(4.0),
                            Icon::Close,
                            if close_resp.hovered() { p.gold } else { p.text_faint },
                        );
                    }
                    self.tab_rects.push(TabRectInfo {
                        pane_id,
                        idx: *idx,
                        tab_rect,
                        pane_content_rect: rect,
                    });
                    let idx_c = *idx;
                    if close_resp.clicked() {
                        tab_strip_actions.push(Action::CloseTab { pane: pane_id, idx: idx_c });
                    } else if resp.middle_clicked() {
                        tab_strip_actions.push(Action::CloseTab { pane: pane_id, idx: idx_c });
                    } else if resp.clicked() {
                        tab_strip_actions.push(Action::ActivateTab { pane: pane_id, idx: idx_c });
                    } else if resp.drag_started() {
                        self.drag_tab = Some(crate::app::DragTab {
                            from_pane: pane_id,
                            from_idx: idx_c,
                            title: title.clone(),
                        });
                    }
                    resp.context_menu(|ui| {
                        if ui.button("Close").clicked() {
                            actions.push(Action::CloseTab { pane: pane_id, idx: idx_c });
                            ui.close();
                        }
                        if ui.button("Close others").clicked() {
                            actions.push(Action::CloseOtherTabs { pane: pane_id, idx: idx_c });
                            ui.close();
                        }
                        if ui.button("Close all").clicked() {
                            actions.push(Action::CloseAllTabs { pane: pane_id });
                            ui.close();
                        }
                        ui.separator();
                        if ui.button(if *pinned { "Unpin" } else { "Pin" }).clicked() {
                            actions.push(Action::PinTab { pane: pane_id, idx: idx_c });
                            ui.close();
                        }
                        if ui.button("Split right").clicked() {
                            actions.push(Action::ActivateTab { pane: pane_id, idx: idx_c });
                            actions.push(Action::SplitPane { pane: pane_id, dir: SplitDir::Horizontal, copy: true });
                            ui.close();
                        }
                        if ui.button("Split down").clicked() {
                            actions.push(Action::ActivateTab { pane: pane_id, idx: idx_c });
                            actions.push(Action::SplitPane { pane: pane_id, dir: SplitDir::Vertical, copy: true });
                            ui.close();
                        }
                        ui.separator();
                        if let Some(rel) = self
                            .workspace
                            .pane(pane_id)
                            .and_then(|pp| pp.tabs.get(idx_c))
                            .and_then(|t| t.kind.path().map(|p| p.to_path_buf()))
                        {
                            if ui.button("Copy path").clicked() {
                                actions.push(Action::CopyPath(rel.clone()));
                                ui.close();
                            }
                            if ui.button("Reveal in file manager").clicked() {
                                actions.push(Action::RevealPath(rel.clone()));
                                ui.close();
                            }
                            if ui.button("Open externally").clicked() {
                                actions.push(Action::OpenExternally(rel.clone()));
                                ui.close();
                            }
                            if ui.button("Bookmark").clicked() {
                                actions.push(Action::ActivateTab { pane: pane_id, idx: idx_c });
                                actions.push(Action::BookmarkActive);
                                ui.close();
                            }
                        }
                    });
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(2.0);
                    if widgets::icon_button(ui, &p, Icon::SplitRight, 12.0, false, "Split right").clicked() {
                        actions.push(Action::SplitPane { pane: pane_id, dir: SplitDir::Horizontal, copy: true });
                    }
                    if widgets::icon_button(ui, &p, Icon::SplitDown, 12.0, false, "Split down").clicked() {
                        actions.push(Action::SplitPane { pane: pane_id, dir: SplitDir::Vertical, copy: true });
                    }
                    if widgets::icon_button(ui, &p, Icon::Plus, 12.0, false, "New note in this pane").clicked() {
                        actions.push(Action::FocusPane(pane_id));
                        actions.push(Action::NewNote { folder: None });
                    }
                });
            },
        );
        actions.extend(tab_strip_actions);

        let content_rect = Rect::from_min_max(
            pos2(rect.left(), bar_rect.bottom() + 1.0),
            pos2(rect.right(), rect.bottom()),
        );
        self.tab_rects.push(TabRectInfo {
            pane_id,
            idx: usize::MAX,
            tab_rect: content_rect,
            pane_content_rect: content_rect,
        });
        if content_rect.height() < 30.0 {
            return;
        }
        let active_kind = self
            .workspace
            .pane(pane_id)
            .and_then(|pp| pp.tabs.get(active_idx))
            .map(|t| match &t.kind {
                TabKind::Note(_) => 0u8,
                TabKind::Canvas(_) => 1,
                TabKind::Graph(_) => 2,
                TabKind::Asset(_) => 3,
            });
        let Some(kind) = active_kind else {
            self.show_empty_pane(ui, content_rect, actions);
            return;
        };
        let mut page = ui.new_child(
            UiBuilder::new()
                .max_rect(content_rect)
                .id_salt(("ruby-pane-content", pane_id)),
        );
        let ui = &mut page;
        ui.set_clip_rect(content_rect);
        match kind {
            0 => self.show_note_pane(ui, pane_id, active_idx, actions),
            1 => self.show_canvas_pane(ui, pane_id, active_idx, actions),
            2 => self.show_graph_pane(ui, pane_id, active_idx, actions),
            3 => self.show_asset_pane(ui, pane_id, active_idx, actions),
            _ => {}
        }
    }

    fn show_empty_pane(&mut self, ui: &mut Ui, rect: Rect, actions: &mut Vec<Action>) {
        let p = self.palette;
        let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
        let ui = &mut child;
        ui.vertical_centered(|ui| {
            ui.add_space((rect.height() * 0.20).max(24.0));
            let (r, _) = ui.allocate_exact_size(Vec2::splat(92.0), Sense::hover());
            self.textures.paint_logo(ui.painter(), r);
            ui.add_space(10.0);
            ui.add(egui::Label::new(widgets::pxb("RUBY NOTES", 26.0, p.gold)));
            ui.add_space(4.0);
            ui.add(egui::Label::new(widgets::body("No note open. Start something.", 13.5, p.text_dim)));
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                let total_w = 380.0;
                ui.add_space(((ui.available_width() - total_w) * 0.5).max(0.0));
                if widgets::button(ui, &p, "NEW NOTE", true).clicked() {
                    actions.push(Action::NewNote { folder: None });
                }
                if widgets::button(ui, &p, "QUICK SWITCHER", false).clicked() {
                    actions.push(Action::OpenModal(Modal::QuickSwitcher));
                }
                if widgets::button(ui, &p, "DAILY", false).clicked() {
                    actions.push(Action::OpenDaily { offset: 0 });
                }
            });
            ui.add_space(16.0);
            ui.add(egui::Label::new(widgets::mono(
                "Ctrl+N new note · Ctrl+O quick switcher · Ctrl+P command palette · Ctrl+G graph",
                11.0,
                p.text_faint,
            )));
        });
    }

    fn show_note_pane(&mut self, ui: &mut Ui, pane_id: u64, idx: usize, actions: &mut Vec<Action>) {
        let time = self.last_time;
        let result = {
            let Some(vault) = self.vault.as_ref() else { return };
            let palette = &self.palette;
            let settings = &self.settings;
            let textures = &self.textures;
            let image_cache = &mut self.image_cache;
            let Some(tab) = self.workspace.pane_mut(pane_id).and_then(|p| p.tabs.get_mut(idx)) else {
                return;
            };
            let tab_id = tab.id;
            let TabKind::Note(note) = &mut tab.kind else { return };
            let mut nctx = NoteCtx {
                tab_id,
                palette,
                vault,
                settings,
                textures,
                image_cache,
                time,
            };
            let out = editor::show_note(ui, note, &mut nctx);
            let rel = note.rel.clone();
            let mut new_actions: Vec<Action> = Vec::new();
            let mut toasts: Vec<String> = Vec::new();
            for event in out.events {
                match event {
                    NoteEvent::OpenPath { rel, new_tab } => new_actions.push(Action::OpenPath { rel, new_tab }),
                    NoteEvent::OpenSearch(query) => new_actions.push(Action::OpenSearch(query)),
                    NoteEvent::OpenLink { target, new_tab } => match target {
                        LinkTarget::Url(url) => {
                            let _ = open::that(&url);
                        }
                        LinkTarget::Wiki { target, .. } => {
                            new_actions.push(Action::OpenPath { rel: PathBuf::from(target), new_tab });
                        }
                        LinkTarget::Tag(tag) => {
                            new_actions.push(Action::OpenSearch(format!("tag:#{tag}")));
                        }
                    },
                    NoteEvent::Toast(message) => toasts.push(message),
                }
            }
            if out.request_save && note.dirty {
                new_actions.push(Action::SaveNote(rel.clone()));
            }
            (new_actions, toasts, out.hover_link)
        };
        actions.extend(result.0);
        for t in result.1 {
            let color = self.palette.gold;
            self.toast(time, t, color);
        }
        if let Some((target, _rect)) = result.2 {
            if self.hover_preview.target.as_ref() != Some(&target) {
                self.hover_preview = HoverPreviewState {
                    target: Some(target),
                    since: time,
                    last_seen: time,
                };
            } else {
                self.hover_preview.last_seen = time;
            }
        }
    }

    fn show_canvas_pane(&mut self, ui: &mut Ui, pane_id: u64, idx: usize, actions: &mut Vec<Action>) {
        let time = self.last_time;
        let result = {
            let Some(vault) = self.vault.as_ref() else { return };
            let palette = self.palette;
            let settings = &self.settings;
            let textures = &self.textures;
            let image_cache = &mut self.image_cache;
            let active_note = self.workspace.active_note_rel();
            let Some(tab) = self.workspace.pane_mut(pane_id).and_then(|p| p.tabs.get_mut(idx)) else {
                return;
            };
            let TabKind::Canvas(canvas_tab) = &mut tab.kind else { return };
            let mut cctx = CanvasCtx {
                palette: &palette,
                vault,
                settings,
                textures,
                image_cache,
                time,
                active_note,
            };
            let acts = canvas_view::show_canvas(ui, canvas_tab, &mut cctx);
            let mut new_actions = Vec::new();
            let mut toasts = Vec::new();
            for act in acts {
                match act {
                    canvas_view::CanvasAction::OpenPath { rel, new_tab } => {
                        new_actions.push(Action::OpenPath { rel, new_tab })
                    }
                    canvas_view::CanvasAction::OpenUrl(url) => {
                        let _ = open::that(&url);
                    }
                    canvas_view::CanvasAction::Toast(message) => toasts.push(message),
                }
            }
            if canvas_tab.dirty && time - canvas_tab.last_edit_secs > 0.7 {
                new_actions.push(Action::SaveCanvasTab(canvas_tab.rel.clone()));
            }
            (new_actions, toasts)
        };
        actions.extend(result.0);
        for t in result.1 {
            let color = self.palette.gold;
            self.toast(time, t, color);
        }
    }

    fn show_graph_pane(&mut self, ui: &mut Ui, pane_id: u64, idx: usize, actions: &mut Vec<Action>) {
        let time = self.last_time;
        let result = {
            let Some(vault) = self.vault.as_ref() else { return };
            let palette = &self.palette;
            let settings = &self.settings;
            let textures = &self.textures;
            let Some(tab) = self.workspace.pane_mut(pane_id).and_then(|p| p.tabs.get_mut(idx)) else {
                return;
            };
            let TabKind::Graph(graph_tab) = &mut tab.kind else { return };
            let acts = graph_view::show_graph(ui, graph_tab, vault, settings, palette, textures, time);
            let mut new_actions = Vec::new();
            let mut toasts = Vec::new();
            for act in acts {
                match act {
                    GraphAction::OpenPath { rel, new_tab } => new_actions.push(Action::OpenPath { rel, new_tab }),
                    GraphAction::Toast(m) => toasts.push(m),
                }
            }
            (new_actions, toasts)
        };
        actions.extend(result.0);
        for t in result.1 {
            let color = self.palette.gold;
            self.toast(time, t, color);
        }
    }

    fn show_asset_pane(&mut self, ui: &mut Ui, pane_id: u64, idx: usize, actions: &mut Vec<Action>) {
        let result = {
            let Some(vault) = self.vault.as_ref() else { return };
            let palette = self.palette;
            let settings = &self.settings;
            let image_cache = &mut self.image_cache;
            let Some(tab) = self.workspace.pane_mut(pane_id).and_then(|p| p.tabs.get_mut(idx)) else {
                return;
            };
            let TabKind::Asset(asset) = &mut tab.kind else { return };
            show_asset_view(ui, asset, vault, &palette, settings, image_cache, actions)
        };
        for t in result {
            let color = self.palette.gold;
            self.toast(self.last_time, t, color);
        }
    }
}

// ---------------------------------------------------------------------------
// Welcome screen and bottom chrome
// ---------------------------------------------------------------------------

impl RubyNotesApp {
    fn show_welcome(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let p = self.palette;
        let rect = ui.max_rect();
        ui.painter().rect_filled(rect, CornerRadius::ZERO, p.bg);
        self.textures.paint_grain(ui.painter(), rect, &p, 2.0);
        let time = self.last_time;
        let flame = self.textures.flame(time as f32, self.settings.appearance.animations).clone();
        let band_h = (rect.height() * 0.26).clamp(110.0, 240.0);
        let band = Rect::from_min_size(rect.min, vec2(rect.width(), band_h));
        ui.painter().image(
            flame.id(),
            band,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(band.width() / (56.0 * 6.0), 1.0)),
            Color32::from_white_alpha(80),
        );
        self.textures.paint_heat_band(
            ui.painter(),
            Rect::from_min_size(pos2(rect.left(), rect.top() + band_h - 14.0), vec2(rect.width(), 14.0)),
            0.85,
        );
        let recent = self.global.recent_vaults.clone();
        ScrollArea::vertical()
            .id_salt("ruby-welcome")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space((rect.height() * 0.09).clamp(28.0, 90.0));
                ui.vertical_centered(|ui| {
                    let (logo_rect, _) = ui.allocate_exact_size(Vec2::splat(128.0), Sense::hover());
                    self.textures.paint_logo(ui.painter(), logo_rect);
                    ui.add_space(12.0);
                    ui.add(egui::Label::new(widgets::pxb("RUBY NOTES", 38.0, p.gold)));
                    ui.add_space(8.0);
                    ui.add(egui::Label::new(widgets::mono(
                        "OBSIDIAN-CLASS KNOWLEDGE VAULT · 100% RUST · EMBER PIXEL EDITION",
                        12.5,
                        p.flame,
                    )));
                    ui.add_space(6.0);
                    ui.add(egui::Label::new(widgets::body(
                        "Markdown notes, wiki links, graphs, canvas, daily notes, templates, search and MCP for agents.",
                        14.0,
                        p.text_dim,
                    )));
                    ui.add_space(24.0);
                    if let Some(user) = directories::UserDirs::new() {
                        let folder = user.document_dir().map(Path::to_path_buf)
                            .unwrap_or_else(|| user.home_dir().join("Documents")).join("Ruby Notes");
                        let label = if folder.is_dir() { "OPEN MY NOTES" } else { "START TAKING NOTES" };
                        if widgets::button(ui, &p, label, true).clicked() {
                            actions.push(Action::QuickStart(folder.clone()));
                        }
                        ui.add_space(4.0);
                        ui.label(widgets::mono(&folder.display().to_string(), 11.5, p.text_dim));
                        ui.add_space(12.0);
                    }
                    let button_w = 760.0f32.min(ui.available_width() - 24.0);
                    ui.allocate_ui_with_layout(vec2(button_w, 34.0), Layout::left_to_right(Align::Center), |ui| {
                        ui.add_space(((button_w - 610.0) * 0.5).max(0.0));
                        if widgets::button(ui, &p, "OPEN FOLDER AS VAULT", false).clicked() {
                            let start = self
                                .global
                                .last_vault
                                .clone()
                                .and_then(|p| p.parent().map(|x| x.to_path_buf()))
                                .or_else(|| directories::BaseDirs::new().map(|b| b.home_dir().to_path_buf()))
                                .unwrap_or_else(|| PathBuf::from("."));
                            actions.push(Action::OpenModal(Modal::FolderPicker(crate::app::FolderPickerState {
                                title: "Open folder as vault".to_owned(),
                                path: start,
                                purpose: crate::app::FolderPurpose::OpenVault,
                                error: None,
                            })));
                        }
                        if widgets::button(ui, &p, "CREATE NEW VAULT", false).clicked() {
                            let start = directories::BaseDirs::new()
                                .map(|b| b.home_dir().join("Documents"))
                                .filter(|p| p.is_dir())
                                .or_else(|| directories::BaseDirs::new().map(|b| b.home_dir().to_path_buf()))
                                .unwrap_or_else(|| PathBuf::from("."));
                            actions.push(Action::OpenModal(Modal::FolderPicker(crate::app::FolderPickerState {
                                title: "Choose where to create the vault".to_owned(),
                                path: start,
                                purpose: crate::app::FolderPurpose::CreateVaultParent,
                                error: None,
                            })));
                        }
                        if widgets::button(ui, &p, "SETTINGS", false).clicked() {
                            actions.push(Action::OpenModal(Modal::Settings));
                        }
                        if widgets::button(ui, &p, "ABOUT", false).clicked() {
                            actions.push(Action::OpenModal(Modal::About));
                        }
                    });
                    if !recent.is_empty() {
                        ui.add_space(24.0);
                        ui.add(egui::Label::new(widgets::px("RECENT VAULTS", 11.0, p.ember)));
                        ui.add_space(6.0);
                        for path in &recent {
                            let name = path
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_else(|| path.display().to_string());
                            let (row, resp) = ui.allocate_exact_size(vec2(button_w.min(540.0), 30.0), Sense::click());
                            if resp.hovered() {
                                ui.painter().rect_filled(row, CornerRadius::ZERO, p.panel_hi);
                                ui.painter().rect_stroke(row, CornerRadius::ZERO, Stroke::new(1.0, p.border_hot), StrokeKind::Inside);
                            } else {
                                ui.painter().rect_filled(row, CornerRadius::ZERO, p.panel);
                                ui.painter().rect_stroke(row, CornerRadius::ZERO, Stroke::new(1.0, p.border), StrokeKind::Inside);
                            }
                            dither::paint_icon(
                                ui.painter(),
                                Rect::from_min_size(pos2(row.left() + 8.0, row.top() + 7.0), Vec2::splat(16.0)),
                                Icon::Vault,
                                p.ember,
                            );
                            ui.painter().text(
                                pos2(row.left() + 32.0, row.center().y),
                                Align2::LEFT_CENTER,
                                truncate(&name, 28),
                                theme::pixel(12.0),
                                if resp.hovered() { p.gold } else { p.text },
                            );
                            ui.painter().text(
                                pos2(row.right() - 10.0, row.center().y),
                                Align2::RIGHT_CENTER,
                                truncate(&path.display().to_string(), 42),
                                theme::mono(10.5),
                                p.text_faint,
                            );
                            if resp.clicked() {
                                actions.push(Action::OpenVault(path.clone()));
                            }
                        }
                    }
                    ui.add_space(28.0);
                    ui.add(egui::Label::new(widgets::mono(
                        "EVERYTHING LOCAL · NO ELECTRON · NO JAVASCRIPT RUNTIME · YOUR NOTES STAY PLAIN MARKDOWN",
                        10.5,
                        p.text_faint,
                    )));
                    ui.add_space(40.0);
                });
            });
    }

    pub fn show_status_bar(&mut self, root: &mut Ui, actions: &mut Vec<Action>) {
        let p = self.palette;
        let vault_name = self.vault_name();
        let active = self.workspace.active_tab().map(|t| {
            let title = t.kind.title();
            let mode = match &t.kind {
                TabKind::Note(n) => Some(n.mode_override.unwrap_or(self.settings.editor.mode)),
                _ => None,
            };
            let dirty = t.kind.note().map(|n| n.dirty).unwrap_or(false)
                || t.kind.canvas().map(|c| c.dirty).unwrap_or(false);
            let words = t.kind.note().map(|n| n.word_count).unwrap_or(0);
            let chars = t.kind.note().map(|n| n.content.chars().count()).unwrap_or(0);
            let backlinks = t
                .kind
                .path()
                .and_then(|rel| self.vault.as_ref().map(|v| v.backlinks_for(rel).len()))
                .unwrap_or(0);
            let canvas_stats = t.kind.canvas().map(|c| (c.doc.nodes.len(), c.doc.edges.len()));
            let graph_stats = t.kind.graph().map(|g| (g.sim.data.nodes.len(), g.sim.data.edges.len()));
            (title, mode, dirty, words, chars, backlinks, canvas_stats, graph_stats)
        });
        let stats = self.vault.as_ref().map(|v| v.stats());
        egui::Panel::bottom("ruby-status")
            .exact_size(24.0)
            .frame(Frame::NONE.fill(p.header).inner_margin(Margin::symmetric(10, 2)))
            .show(root, |ui| {
                ui.painter().line_segment(
                    [ui.max_rect().left_top(), ui.max_rect().right_top()],
                    Stroke::new(1.0, p.border),
                );
                ui.horizontal_centered(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(13.0), Sense::hover());
                    dither::paint_icon(ui.painter(), r, Icon::Vault, p.ember);
                    ui.add(egui::Label::new(widgets::mono(format!("◆ {vault_name}"), 11.0, p.text_dim)));
                    if let Some(a) = &active {
                        ui.add(egui::Label::new(widgets::mono("›", 11.0, p.text_faint)));
                        ui.add(egui::Label::new(widgets::mono(truncate(&a.0, 26), 11.0, p.text)));
                        if let Some(mode) = a.1 {
                            ui.add_space(8.0);
                            for m in [EditorMode::Source, EditorMode::Live, EditorMode::Reading] {
                                if widgets::button(ui, &p, &m.label().to_uppercase(), mode == m).clicked() {
                                    actions.push(Action::SetEditorMode(m));
                                }
                            }
                            ui.add_space(6.0);
                            if widgets::button(ui, &p, if a.2 { "UNSAVED" } else { "SAVED" }, a.2).clicked() && a.2 {
                                actions.push(Action::SaveActiveNote);
                            }
                        } else if let Some((n, e)) = a.6 {
                            ui.add(egui::Label::new(widgets::mono(format!("{n} nodes · {e} edges"), 11.0, p.text_dim)));
                            if a.2 {
                                ui.add_space(6.0);
                                ui.add(egui::Label::new(widgets::mono("UNSAVED", 11.0, p.ember)));
                            }
                        } else if let Some((n, e)) = a.7 {
                            ui.add(egui::Label::new(widgets::mono(format!("{n} nodes · {e} edges"), 11.0, p.text_dim)));
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(2.0);
                        if let Some(st) = &stats {
                            ui.add(egui::Label::new(widgets::mono(
                                format!("{} notes · {} words · {} tags · {} orphans", st.notes, st.words, st.tags, st.orphans),
                                10.5,
                                p.text_faint,
                            )));
                            ui.add_space(8.0);
                        }
                        if let Some(a) = &active {
                            if a.1.is_some() {
                                ui.add(egui::Label::new(widgets::mono(
                                    format!("{} chars · {} min read", a.4, util::reading_minutes(a.3)),
                                    10.5,
                                    p.text_dim,
                                )));
                                ui.add_space(8.0);
                                ui.add(egui::Label::new(widgets::mono(format!("{} backlinks", a.5), 10.5, p.text_dim)));
                            }
                        }
                    });
                });
            });
    }

    pub fn show_toasts(&mut self, ctx: &egui::Context, time: f64) {
        self.toasts.retain(|t| time - t.born < 3.6);
        if self.toasts.is_empty() {
            return;
        }
        let p = self.palette;
        let toasts = self.toasts.clone();
        egui::Area::new(Id::new("ruby-toasts"))
            .order(Order::Foreground)
            .anchor(Align2::RIGHT_BOTTOM, vec2(-14.0, -34.0))
            .interactable(false)
            .show(ctx, |ui| {
                ui.with_layout(Layout::bottom_up(Align::RIGHT), |ui| {
                    for t in toasts.iter().rev() {
                        let age = (time - t.born).max(0.0);
                        let alpha = if age > 3.0 { ((3.6 - age) / 0.6).clamp(0.0, 1.0) } else { 1.0 };
                        let c = Color32::from_rgba_unmultiplied(t.color.r(), t.color.g(), t.color.b(), (alpha * 255.0) as u8);
                        Frame::NONE
                            .fill(p.panel)
                            .stroke(Stroke::new(1.0, c))
                            .inner_margin(Margin::symmetric(12, 7))
                            .corner_radius(CornerRadius::ZERO)
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let (r, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                                    dither::paint_icon(ui.painter(), r, Icon::Flame, c);
                                    ui.add(egui::Label::new(widgets::body(t.message.clone(), 12.5, p.text)));
                                });
                            });
                    }
                });
            });
    }

    pub fn show_hover_preview(&mut self, ctx: &egui::Context, time: f64) {
        let Some(target) = self.hover_preview.target.clone() else { return };
        if time - self.hover_preview.last_seen > 0.2 {
            self.hover_preview.target = None;
            return;
        }
        if time - self.hover_preview.since < 0.45 {
            return;
        }
        let Some(vault) = self.vault.as_ref() else { return };
        let note_rel = self.workspace.active_note_rel().unwrap_or_default();
        let rel = match &target {
            LinkTarget::Wiki { target, .. } if !target.is_empty() => {
                match vault.resolve_link(&note_rel, target) {
                    LinkResolution::Note(p) => Some(p),
                    _ => None,
                }
            }
            _ => None,
        };
        let Some(rel) = rel else { return };
        let need_load = self
            .hover_preview_doc
            .as_ref()
            .map(|(p, _)| p != &rel)
            .unwrap_or(true);
        if need_load {
            if let Ok(content) = vault.read_text(&rel) {
                self.hover_preview_doc = Some((rel.clone(), markdown::parse(&content)));
            } else {
                return;
            }
        }
        let Some((_, doc)) = &self.hover_preview_doc else { return };
        let blocks: Vec<markdown::Block> = doc.blocks.iter().take(14).cloned().collect();
        let pointer = ctx.pointer_latest_pos().unwrap_or(pos2(400.0, 300.0));
        let pos = pos2(
            (pointer.x + 20.0).min((self.window_size.0 - 440.0).max(10.0)),
            (pointer.y + 16.0).min((self.window_size.1 - 340.0).max(10.0)),
        );
        let p = self.palette;
        let settings = &self.settings;
        let image_cache = &mut self.image_cache;
        let title = rel
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        egui::Area::new(Id::new("ruby-hover-preview"))
            .order(Order::Foreground)
            .fixed_pos(pos)
            .interactable(false)
            .show(ctx, |ui| {
                Frame::NONE
                    .fill(p.panel)
                    .stroke(Stroke::new(1.0, p.border_hot))
                    .inner_margin(Margin::same(10))
                    .corner_radius(CornerRadius::ZERO)
                    .show(ui, |ui| {
                        ui.set_width(400.0);
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(Vec2::splat(15.0), Sense::hover());
                            dither::paint_icon(ui.painter(), r, Icon::Note, p.ember);
                            ui.add(egui::Label::new(widgets::pxb(&title, 13.0, p.gold)));
                        });
                        widgets::hairline(ui, &p);
                        ui.add_space(4.0);
                        ScrollArea::vertical()
                            .max_height(250.0)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                let mut rctx = ReaderCtx {
                                    palette: &p,
                                    vault,
                                    note_rel: &rel,
                                    settings,
                                    image_cache: &mut *image_cache,
                                    depth: 1,
                                };
                                let mut rout = ReaderOutput::default();
                                crate::reader::render_blocks(ui, &blocks, &mut rctx, &mut rout);
                            });
                    });
            });
    }

    pub fn finish_tab_drag(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        let Some(drag) = self.drag_tab.clone() else { return };
        let p = self.palette;
        if let Some(ptr) = ctx.pointer_latest_pos() {
            egui::Area::new(Id::new("ruby-drag-ghost"))
                .order(Order::Tooltip)
                .fixed_pos(ptr + vec2(10.0, 8.0))
                .interactable(false)
                .show(ctx, |ui| {
                    Frame::NONE
                        .fill(p.panel_hi)
                        .stroke(Stroke::new(1.0, p.border_hot))
                        .inner_margin(Margin::symmetric(8, 4))
                        .corner_radius(CornerRadius::ZERO)
                        .show(ui, |ui| {
                            ui.add(egui::Label::new(widgets::px(&drag.title, 11.0, p.gold)));
                        });
                });
        }
        let down = ctx.input(|i| i.pointer.primary_down());
        let released = ctx.input(|i| i.pointer.any_released());
        if !down && !released {
            self.drag_tab = None;
            return;
        }
        if released {
            if let Some(ptr) = ctx.pointer_latest_pos() {
                let mut target_tab: Option<(u64, usize)> = None;
                let mut target_pane: Option<u64> = None;
                for info in &self.tab_rects {
                    if info.idx != usize::MAX && info.tab_rect.contains(ptr) {
                        target_tab = Some((info.pane_id, info.idx));
                    }
                }
                if target_tab.is_none() {
                    for info in &self.tab_rects {
                        if info.idx == usize::MAX && info.tab_rect.contains(ptr) {
                            target_pane = Some(info.pane_id);
                        }
                    }
                }
                if let Some((pane, idx)) = target_tab {
                    if !(pane == drag.from_pane && idx == drag.from_idx) {
                        actions.push(Action::MoveTab {
                            from_pane: drag.from_pane,
                            from_idx: drag.from_idx,
                            to_pane: pane,
                            to_idx: idx,
                        });
                    }
                } else if let Some(pane) = target_pane {
                    let to_idx = self.workspace.pane(pane).map(|pp| pp.tabs.len()).unwrap_or(0);
                    let single = self
                        .workspace
                        .pane(drag.from_pane)
                        .map(|pp| pp.tabs.len() <= 1)
                        .unwrap_or(true);
                    if !(pane == drag.from_pane && single) {
                        actions.push(Action::MoveTab {
                            from_pane: drag.from_pane,
                            from_idx: drag.from_idx,
                            to_pane: pane,
                            to_idx,
                        });
                    }
                }
            }
            self.drag_tab = None;
        }
    }
}

// ---------------------------------------------------------------------------
// Asset viewer (images + zword-inspired Binary Peek)
// ---------------------------------------------------------------------------

fn show_asset_view(
    ui: &mut Ui,
    asset: &mut AssetTabState,
    vault: &Vault,
    p: &Palette,
    settings: &Settings,
    image_cache: &mut ImageCache,
    actions: &mut Vec<Action>,
) -> Vec<String> {
    let mut toasts = Vec::new();
    let _ = (settings, p);
    let rel = asset.rel.clone();
    let kind = FileKind::of(&rel);
    let entry_size = vault.entries.get(&rel).map(|e| e.size).unwrap_or(0);
    let meta_lines: Vec<(String, String)> = {
        let mut v = vec![
            ("Path".to_owned(), util::rel_display(&rel)),
            ("Kind".to_owned(), kind.label().to_owned()),
            ("Size".to_owned(), util::fmt_bytes(entry_size)),
        ];
        if let Some(entry) = vault.entries.get(&rel) {
            v.push((
                "Modified".to_owned(),
                util::system_time_to_local(entry.modified)
                    .format("%Y-%m-%d %H:%M")
                    .to_string(),
            ));
        }
        v
    };
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.add_space(12.0);
        let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
        dither::paint_icon(ui.painter(), icon_rect, kind_icon(kind), p.ember);
        ui.add(egui::Label::new(widgets::pxb(&asset.title(), 15.0, p.gold)));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(10.0);
            if widgets::button(ui, p, "REVEAL", false).clicked() {
                actions.push(Action::RevealPath(rel.clone()));
            }
            if widgets::button(ui, p, "OPEN EXTERNALLY", false).clicked() {
                actions.push(Action::OpenExternally(rel.clone()));
            }
        });
    });
    ui.add_space(2.0);
    widgets::hairline(ui, p);
    ui.add_space(6.0);

    if kind == FileKind::Image {
        if asset.image_texture.is_none() && asset.error.is_none() {
            match image_cache.texture(ui.ctx(), vault, &rel) {
                Some((tex, size)) => {
                    asset.image_texture = Some(tex);
                    asset.image_size = Some(size);
                }
                None => {
                    asset.error = Some(format!(
                        "Image could not be decoded: {} (SVG preview is not supported here; open externally)",
                        util::rel_display(&rel)
                    ));
                }
            }
        }
        let info = format!(
            "{}  ·  {}{}",
            kind.label().to_uppercase(),
            util::fmt_bytes(entry_size),
            asset
                .image_size
                .map(|s| format!("  ·  {}×{}", s[0], s[1]))
                .unwrap_or_default()
        );
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            ui.add(egui::Label::new(widgets::mono(info, 11.0, p.text_dim)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(10.0);
                if widgets::button(ui, p, "FIT", false).clicked() {
                    asset.fit = true;
                    asset.zoom = 1.0;
                }
                if widgets::button(ui, p, "+", false).clicked() {
                    asset.fit = false;
                    asset.zoom = (asset.zoom * 1.25).clamp(0.05, 8.0);
                }
                if widgets::button(ui, p, "−", false).clicked() {
                    asset.fit = false;
                    asset.zoom = (asset.zoom / 1.25).clamp(0.05, 8.0);
                }
            });
        });
        ui.add_space(4.0);
        if let Some(err) = &asset.error {
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                ui.add(egui::Label::new(widgets::body(err.clone(), 13.0, p.text_dim)));
            });
        } else if let Some(tex) = &asset.image_texture {
            let natural = asset.image_size.unwrap_or([1, 1]);
            ScrollArea::both()
                .id_salt(("ruby-image-view", &rel))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let max_w = (ui.available_width() - 24.0).max(80.0);
                    let max_h = (ui.available_height() - 40.0).max(80.0);
                    let nw = natural[0].max(1) as f32;
                    let nh = natural[1].max(1) as f32;
                    let scale = if asset.fit {
                        (max_w / nw).min(max_h / nh).min(1.0).max(0.02)
                    } else {
                        asset.zoom
                    };
                    let display = vec2((nw * scale).max(8.0), (nh * scale).max(8.0));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.add_space(((ui.available_width() - display.x) * 0.5).max(8.0));
                        let (rect, _) = ui.allocate_exact_size(display, Sense::hover());
                        ui.painter().image(
                            tex.id(),
                            rect,
                            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                        ui.painter().rect_stroke(rect, CornerRadius::ZERO, Stroke::new(1.0, p.border), StrokeKind::Inside);
                    });
                    ui.add_space(20.0);
                });
        } else {
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                ui.add(egui::Label::new(widgets::body("Loading image…", 13.0, p.text_faint)));
            });
        }
        return toasts;
    }

    if asset.summary.is_none() && asset.error.is_none() {
        match binary::inspect_file(&vault.abs(&rel)) {
            Ok(summary) => asset.summary = Some(summary),
            Err(e) => asset.error = Some(e),
        }
    }
    if let Some(err) = &asset.error {
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            ui.add(egui::Label::new(widgets::body(err.clone(), 13.0, p.crimson)));
        });
        return toasts;
    }
    let Some(summary) = asset.summary.clone() else { return toasts };

    ui.horizontal(|ui| {
        ui.add_space(12.0);
        ui.add(egui::Label::new(widgets::body(summary.format_line.clone(), 13.5, p.text)));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(10.0);
            for (view, label) in [
                (crate::workspace::AssetView::Preview, "OVERVIEW"),
                (crate::workspace::AssetView::Hex, "HEX"),
                (crate::workspace::AssetView::Strings, "STRINGS"),
            ] {
                if widgets::button(ui, p, label, asset.view == view).clicked() {
                    asset.view = view;
                }
            }
        });
    });
    ui.add_space(4.0);
    widgets::hairline(ui, p);
    ScrollArea::vertical()
        .id_salt(("ruby-asset-view", &rel))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(8.0);
            match asset.view {
                crate::workspace::AssetView::Preview => {
                    for (k, v) in meta_lines.iter().chain(summary.lines.iter()) {
                        ui.horizontal(|ui| {
                            ui.add_space(12.0);
                            ui.add_sized([130.0, 18.0], egui::Label::new(widgets::mono(k.clone(), 11.5, p.text_dim)));
                            ui.add(egui::Label::new(widgets::mono(v.clone(), 12.0, p.text)));
                        });
                    }
                    if let Some(text) = &summary.text_preview {
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.add_space(12.0);
                            ui.add(egui::Label::new(widgets::px("TEXT PREVIEW", 10.0, p.ember)));
                        });
                        Frame::NONE
                            .fill(p.code_bg)
                            .stroke(Stroke::new(1.0, p.border))
                            .inner_margin(Margin::same(10))
                            .corner_radius(CornerRadius::ZERO)
                            .show(ui, |ui| {
                                ui.add(egui::Label::new(widgets::mono(text.clone(), 12.0, p.text_dim)));
                            });
                    }
                    if !summary.sections.is_empty() {
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            ui.add_space(12.0);
                            ui.add(egui::Label::new(widgets::px(
                                &format!("SECTIONS · {}", summary.sections.len()),
                                10.0,
                                p.ember,
                            )));
                        });
                        ui.add_space(4.0);
                        for (i, (name, detail)) in summary.sections.iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.add_space(12.0);
                                ui.add_sized([120.0, 18.0], egui::Label::new(widgets::mono(format!("[{i:02}]"), 11.0, p.text_faint)));
                                ui.add_sized([140.0, 18.0], egui::Label::new(widgets::pixel_if(10.5, p.gold, name)));
                                ui.add(egui::Label::new(widgets::mono(detail.clone(), 11.5, p.text_dim)));
                            });
                        }
                    }
                    ui.add_space(20.0);
                }
                crate::workspace::AssetView::Hex => {
                    let mut job = egui::text::LayoutJob::default();
                    job.wrap.max_width = f32::INFINITY;
                    for row in &summary.hex {
                        let hex_part: String = row
                            .bytes
                            .iter()
                            .map(|b| format!("{b:02x}"))
                            .collect::<Vec<_>>()
                            .join(" ");
                        let line = format!("{:08x}  {:<47}  |{}|\n", row.offset, hex_part, row.ascii);
                        let fmt = egui::text::TextFormat::simple(theme::mono(12.0), p.text);
                        job.append(&line, 0.0, fmt);
                    }
                    ui.horizontal(|ui| {
                        ui.add_space(12.0);
                        ui.add(egui::Label::new(widgets::px(
                            &format!("FIRST {} BYTES", summary.hex.len() * 16),
                            10.0,
                            p.ember,
                        )));
                    });
                    ui.add_space(4.0);
                    ScrollArea::horizontal().id_salt("ruby-hex-scroll").show(ui, |ui| {
                        ui.add_space(12.0);
                        ui.add(egui::Label::new(job));
                    });
                    ui.add_space(20.0);
                }
                crate::workspace::AssetView::Strings => {
                    ui.horizontal(|ui| {
                        ui.add_space(12.0);
                        ui.add(egui::Label::new(widgets::px(
                            &format!("{} PRINTABLE STRINGS (≥ 4 CHARS)", summary.strings.len()),
                            10.0,
                            p.ember,
                        )));
                    });
                    ui.add_space(4.0);
                    if summary.strings.is_empty() {
                        ui.horizontal(|ui| {
                            ui.add_space(12.0);
                            ui.add(egui::Label::new(widgets::body(
                                "No printable strings found in the first 512 KiB.",
                                12.5,
                                p.text_dim,
                            )));
                        });
                    }
                    for (i, s) in summary.strings.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.add_space(12.0);
                            ui.add_sized([44.0, 18.0], egui::Label::new(widgets::mono(format!("{i:03}"), 10.5, p.text_faint)));
                            ui.add(egui::Label::new(widgets::mono(truncate(s, 140), 12.0, p.text)));
                        });
                    }
                    ui.add_space(20.0);
                }
            }
        });
    let _ = &mut toasts;
    toasts
}
