//! RubyNotesApp: application state, session persistence, global keyboard
//! shortcuts, the action dispatcher and vault lifecycle.
//!
//! The UI lives in `app_ui.rs`, modals and the command registry in
//! `app_modals.rs`. All three share the engine in this crate.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::Duration;

use egui::{Color32, Key, KeyboardShortcut, Modifiers, Rect};

use crate::canvas;
use crate::dither::{Icon, Textures};
use crate::editor::{self, LineOp};
use crate::export;
use crate::markdown;
use crate::markdown::LinkTarget;
use crate::reader::ImageCache;
use crate::search::{SearchOptions, SearchOutcome};
use crate::settings::{self, EditorMode, GlobalConfig, Settings, WindowSize};
use crate::templates;
use crate::theme::{self, Palette, ThemeKind};
use crate::util;
use crate::vault::{self, Mention, SnapshotInfo, Vault, VaultWatcher};
use crate::workspace::{
    self, Bookmark, BookmarkKind, JumpTarget, SavedWorkspace, SplitDir, TabKind, UiPrefs, Workspace,
};

pub const APP_NAME: &str = "Ruby Notes";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const TITLE: &str = "Ruby Notes";

// ---------------------------------------------------------------------------
// Launch options
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct LaunchOptions {
    pub vault: Option<PathBuf>,
    /// Vault-relative note (or any file) to open on launch.
    pub open_note: Option<String>,
    /// `graph`, `local-graph`, `reading`, `daily`, `quick`, `palette`,
    /// `settings[:section]`, `search:<query>`, `canvas:<path>`, `welcome`.
    pub view: Option<String>,
    /// Save a PNG screenshot after `screenshot_frames` frames and exit.
    pub screenshot: Option<PathBuf>,
    pub screenshot_frames: u32,
    /// Wall-clock delay before the screenshot is taken (for live-sync QA).
    pub screenshot_delay_ms: u64,
    pub width: f32,
    pub height: f32,
}

// ---------------------------------------------------------------------------
// Small UI state types shared with app_ui.rs and app_modals.rs
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeftMode {
    Files,
    Search,
    Bookmarks,
    Tags,
}

impl LeftMode {
    pub fn as_str(self) -> &'static str {
        match self {
            LeftMode::Files => "files",
            LeftMode::Search => "search",
            LeftMode::Bookmarks => "bookmarks",
            LeftMode::Tags => "tags",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s {
            "search" => LeftMode::Search,
            "bookmarks" => LeftMode::Bookmarks,
            "tags" => LeftMode::Tags,
            _ => LeftMode::Files,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            LeftMode::Files => "Files",
            LeftMode::Search => "Search",
            LeftMode::Bookmarks => "Bookmarks",
            LeftMode::Tags => "Tags",
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            LeftMode::Files => Icon::Files,
            LeftMode::Search => Icon::Search,
            LeftMode::Bookmarks => Icon::Bookmark,
            LeftMode::Tags => Icon::Tag,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportScope {
    Current,
    Vault,
}

#[derive(Clone, Debug)]
pub enum PromptKind {
    NewNote { folder: PathBuf },
    NewFolder { parent: PathBuf },
    NewCanvas { folder: PathBuf },
    Rename { path: PathBuf },
    NewVault { parent: PathBuf },
    NewWorkspace,
}

#[derive(Clone, Debug)]
pub struct PromptState {
    pub kind: PromptKind,
    pub title: String,
    pub hint: String,
    pub value: String,
    pub error: Option<String>,
    pub focus: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderPurpose {
    OpenVault,
    CreateVaultParent,
    ExportDir,
}

#[derive(Clone, Debug)]
pub struct FolderPickerState {
    pub title: String,
    pub path: PathBuf,
    pub purpose: FolderPurpose,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
pub enum ConfirmAction {
    Delete { path: PathBuf, to_trash: bool },
}

#[derive(Clone, Debug)]
pub struct ConfirmState {
    pub title: String,
    pub message: String,
    pub action: ConfirmAction,
}

#[derive(Clone, Debug)]
pub struct SnapshotUi {
    pub rel: PathBuf,
    pub list: Vec<SnapshotInfo>,
    pub selected: Option<String>,
    pub preview: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ExportUi {
    pub scope: ExportScope,
    pub out_dir: String,
    pub message: Option<String>,
    pub error: bool,
}

#[derive(Clone, Debug, Default)]
pub struct QuickState {
    pub query: String,
    pub selected: usize,
    pub focus: bool,
}

#[derive(Clone, Debug, Default)]
pub struct PaletteState {
    pub query: String,
    pub selected: usize,
    pub focus: bool,
}

#[derive(Clone, Debug)]
pub struct Toast {
    pub message: String,
    pub born: f64,
    pub color: Color32,
}

#[derive(Clone, Debug)]
pub struct DragTab {
    pub from_pane: u64,
    pub from_idx: usize,
    pub title: String,
}

#[derive(Clone, Debug)]
pub struct TabRectInfo {
    pub pane_id: u64,
    pub idx: usize,
    pub tab_rect: Rect,
    pub pane_content_rect: Rect,
}

#[derive(Clone, Debug, Default)]
pub struct HoverPreviewState {
    pub target: Option<LinkTarget>,
    pub since: f64,
    pub last_seen: f64,
}

#[derive(Clone, Debug)]
pub struct SearchUi {
    pub query: String,
    pub options: SearchOptions,
    pub outcome: Option<SearchOutcome>,
    pub dirty: bool,
    pub typed_at: f64,
    pub focus: bool,
}

impl Default for SearchUi {
    fn default() -> Self {
        Self {
            query: String::new(),
            options: SearchOptions::default(),
            outcome: None,
            dirty: false,
            typed_at: 0.0,
            focus: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct CommandEntry {
    pub title: String,
    pub category: &'static str,
    pub hotkey: String,
    pub action: Action,
    pub enabled: bool,
}

#[derive(Clone, Debug)]
pub enum Modal {
    None,
    QuickSwitcher,
    CommandPalette,
    Prompt(PromptState),
    FolderPicker(FolderPickerState),
    Settings,
    About,
    VaultSwitcher,
    Snapshots(SnapshotUi),
    Export(ExportUi),
    Workspaces,
    Confirm(ConfirmState),
    TemplatePicker,
}

// ---------------------------------------------------------------------------
// Actions
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub enum Action {
    Noop,
    OpenPath { rel: PathBuf, new_tab: bool },
    OpenPathAtLine { rel: PathBuf, line: usize, col: Option<usize> },
    OpenPathHeading { rel: PathBuf, heading: String },
    JumpActive { target: JumpTarget },
    OpenGraph { local: bool, center: Option<PathBuf> },
    OpenSearch(String),
    FocusPane(u64),
    ActivateTab { pane: u64, idx: usize },
    CloseTab { pane: u64, idx: usize },
    CloseOtherTabs { pane: u64, idx: usize },
    CloseAllTabs { pane: u64 },
    SplitPane { pane: u64, dir: SplitDir, copy: bool },
    PinTab { pane: u64, idx: usize },
    MoveTab { from_pane: u64, from_idx: usize, to_pane: u64, to_idx: usize },
    ReopenClosedTab,
    NextTab(i32),
    HistoryStep(bool),
    NewNote { folder: Option<PathBuf> },
    NewCanvas { folder: Option<PathBuf> },
    NewFolder { parent: Option<PathBuf> },
    RenamePath(PathBuf),
    DeletePath { path: PathBuf, force: bool },
    DuplicatePath(PathBuf),
    SaveActiveNote,
    SaveNote(PathBuf),
    SaveCanvasTab(PathBuf),
    SaveAll,
    ExportCurrentHtml,
    ExportVaultHtml,
    DoExport { scope: ExportScope, out_dir: String },
    BookmarkActive,
    BookmarkSearch { query: String },
    RemoveBookmark { key: String },
    OpenBookmark(usize),
    ToggleLeft,
    ToggleRight,
    ShowLeftMode(LeftMode),
    RibbonLeftMode(LeftMode),
    OpenModal(Modal),
    OpenSettingsSection(String),
    CreateNoteQuick(String),
    CloseModal,
    SubmitPrompt(PromptState),
    SubmitFolderPicker(FolderPickerState),
    SetSettingsSection(String),
    ToggleReading,
    SetEditorMode(EditorMode),
    ToggleSourceMode,
    EditorLineOp(LineOp),
    EditorWrap { before: String, after: String },
    EditorInsertLink,
    EditorInsertText(String),
    InsertTemplate(PathBuf),
    OpenDaily { offset: i32 },
    RandomNote,
    TogglePlugin(String),
    SetTheme(ThemeKind),
    OpenSnapshots,
    SelectSnapshot { id: String },
    RestoreSnapshot { rel: PathBuf, id: String },
    DeleteSnapshot { rel: PathBuf, id: String },
    LoadWorkspace(String),
    SaveWorkspace(String),
    DeleteWorkspace(String),
    QuickStart(PathBuf),
    OpenVault(PathBuf),
    FolderChosen { path: PathBuf, purpose: FolderPurpose },
    CreateVault { parent: PathBuf, name: String },
    CloseVault,
    RefreshVault,
    CopyPath(PathBuf),
    RevealPath(PathBuf),
    OpenExternally(PathBuf),
    Quit,
    OpenFind { replace: bool },
    NextMatch(i32),
    ReplaceCurrent,
    ReplaceAll,
    FocusSearchInput,
}

// ---------------------------------------------------------------------------
// The application
// ---------------------------------------------------------------------------

pub struct RubyNotesApp {
    pub options: LaunchOptions,
    pub palette: Palette,
    pub textures: Textures,
    pub settings: Settings,
    pub global: GlobalConfig,
    pub vault: Option<Vault>,
    pub watcher: Option<VaultWatcher>,
    pub workspace: Workspace,
    pub ui: UiPrefs,
    pub left_mode: LeftMode,
    pub image_cache: ImageCache,
    pub modal: Modal,
    pub settings_section: String,
    pub search: SearchUi,
    pub quick: QuickState,
    pub palette_state: PaletteState,
    /// Folders collapsed in the file explorer (true = collapsed).
    pub file_tree_state: HashMap<PathBuf, bool>,
    pub selected_file: Option<PathBuf>,
    pub bookmarks: Vec<Bookmark>,
    pub named_workspaces: BTreeMap<String, SavedWorkspace>,
    pub workspace_name_input: String,
    pub toasts: Vec<Toast>,
    pub drag_tab: Option<DragTab>,
    pub tab_rects: Vec<TabRectInfo>,
    pub hover_preview: HoverPreviewState,
    pub hover_preview_doc: Option<(PathBuf, markdown::Document)>,
    pub fs_pending: HashMap<PathBuf, f64>,
    pub unlinked_cache: Option<(PathBuf, std::time::SystemTime, Vec<Mention>)>,
    pub last_session_save: f64,
    pub frame_count: u32,
    pub screenshot_requested: bool,
    pub settings_dirty: bool,
    pub window_size: (f32, f32),
    pub last_time: f64,
    pub first_frame_time: f64,
    pub closing: bool,
}

fn apply_welcome_defaults(settings: &mut Settings, global: &GlobalConfig) {
    settings.appearance = global.appearance.clone();
    settings.editor.font = global.note_font;
    if let Some(size) = global.note_size {
        settings.editor.font_size = size;
    }
}

pub fn window_icon() -> Option<egui::IconData> {
    let bytes = include_bytes!("../assets/epic_ruby_8x8.png");
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let resized = image::imageops::resize(&img, 256, 256, image::imageops::FilterType::Nearest);
    Some(egui::IconData {
        rgba: resized.into_raw(),
        width: 256,
        height: 256,
    })
}

pub fn run_gui(options: LaunchOptions) -> eframe::Result {
    let window = settings::load_global().window;
    let width = if options.width > 0.0 { options.width } else { window.as_ref().map_or(1440.0, |w| w.width) };
    let height = if options.height > 0.0 { options.height } else { window.as_ref().map_or(900.0, |w| w.height) };
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(TITLE)
        .with_app_id("ruby-notes")
        .with_inner_size([width, height])
        .with_min_inner_size([940.0, 580.0]);
    if let Some(icon) = window_icon() {
        viewport = viewport.with_icon(icon);
    }
    let native_options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    let opts = options.clone();
    eframe::run_native(
        TITLE,
        native_options,
        Box::new(move |cc| Ok(Box::new(RubyNotesApp::new(cc, opts.clone())))),
    )
}

impl RubyNotesApp {
    pub fn new(cc: &eframe::CreationContext<'_>, options: LaunchOptions) -> Self {
        let ctx = &cc.egui_ctx;
        theme::install_fonts(ctx);
        let global = settings::load_global();
        let palette = theme::EMBER;
        theme::apply_style(ctx, &palette, true);
        let textures = Textures::new(ctx, &palette, 70, true);
        let width = if options.width > 0.0 { options.width } else { global.window.as_ref().map(|w| w.width).unwrap_or(1440.0) };
        let height = if options.height > 0.0 { options.height } else { global.window.as_ref().map(|w| w.height).unwrap_or(900.0) };
        let mut app = Self {
            options: options.clone(),
            palette,
            textures,
            settings: Settings::default(),
            global,
            vault: None,
            watcher: None,
            workspace: Workspace::new(),
            ui: UiPrefs::default(),
            left_mode: LeftMode::Files,
            image_cache: ImageCache::default(),
            modal: Modal::None,
            settings_section: "general".to_owned(),
            search: SearchUi::default(),
            quick: QuickState::default(),
            palette_state: PaletteState::default(),
            file_tree_state: HashMap::new(),
            selected_file: None,
            bookmarks: Vec::new(),
            named_workspaces: BTreeMap::new(),
            workspace_name_input: String::new(),
            toasts: Vec::new(),
            drag_tab: None,
            tab_rects: Vec::new(),
            hover_preview: HoverPreviewState::default(),
            hover_preview_doc: None,
            fs_pending: HashMap::new(),
            unlinked_cache: None,
            last_session_save: 0.0,
            frame_count: 0,
            screenshot_requested: false,
            settings_dirty: false,
            window_size: (width, height),
            last_time: 0.0,
            first_frame_time: 0.0,
            closing: false,
        };

        apply_welcome_defaults(&mut app.settings, &app.global);
        let vault_path = options
            .vault
            .clone()
            .or_else(|| app.global.last_vault.clone().filter(|p| {
                p.is_dir() && options.view.as_deref() != Some("welcome")
            }));
        match vault_path {
            Some(path) => {
                app.open_vault_internal(ctx, &path, options.open_note.clone(), options.view.clone());
            }
            None => {
                app.apply_settings(ctx);
                if let Some(view) = &options.view {
                    if view.starts_with("settings") {
                        app.settings_section = view.split_once(':').map(|(_, s)| s.to_owned()).unwrap_or_else(|| "general".to_owned());
                        app.modal = Modal::Settings;
                    } else if view == "about" {
                        app.modal = Modal::About;
                    }
                }
            }
        }
        app.settings_dirty = false;
        app
    }

    pub fn apply_settings(&mut self, ctx: &egui::Context) {
        self.palette = *self.settings.appearance.theme.palette();
        self.textures = Textures::new(
            ctx,
            &self.palette,
            self.settings.appearance.dither,
            self.settings.appearance.animations,
        );
        theme::apply_style(ctx, &self.palette, self.settings.appearance.animations);
        if let Some(vault) = &self.vault {
            let _ = self.settings.save(vault);
        }
    }

    pub fn open_vault(&mut self, ctx: &egui::Context, path: &Path) -> bool {
        let open_note = None;
        let view = None;
        self.open_vault_internal(ctx, path, open_note, view)
    }

    fn open_vault_internal(
        &mut self,
        ctx: &egui::Context,
        path: &Path,
        open_note: Option<String>,
        view: Option<String>,
    ) -> bool {
        if self.vault.is_some() && !self.persist_session() {
            return false;
        }
        let vault = match Vault::open(path) {
            Ok(v) => v,
            Err(e) => {
                self.toast_error(self.last_time, e);
                return false;
            }
        };
        let fresh = !vault.config_file(settings::CONFIG_FILE).exists();
        let mut settings = Settings::load(&vault);
        if fresh {
            apply_welcome_defaults(&mut settings, &self.global);
        }
        let workspace_path = vault.config_file(workspace::WORKSPACE_FILE);
        let workspace_existed = workspace_path.exists();
        let (workspace, ui) = Workspace::load_from_disk(&vault, &settings);
        self.bookmarks = workspace::load_bookmarks(&vault);
        self.named_workspaces = workspace::load_named_workspaces(&vault);
        self.watcher = vault::watch_vault(&vault.root).ok();
        self.ui = ui;
        self.left_mode = LeftMode::from_str(&self.ui.left_mode);
        self.settings = settings;
        self.workspace = workspace;
        self.file_tree_state.clear();
        self.selected_file = None;
        self.fs_pending.clear();
        self.unlinked_cache = None;
        self.hover_preview = HoverPreviewState::default();
        self.hover_preview_doc = None;
        self.image_cache = ImageCache::default();
        self.drag_tab = None;
        self.modal = Modal::None;
        settings::push_recent(&mut self.global, &vault.root);
        settings::save_global(&self.global);
        self.vault = Some(vault);
        self.apply_settings(ctx);
        self.toast_ok(self.last_time, format!("Opened vault {}", self.vault_name()));

        let mut init: Vec<Action> = Vec::new();
        if let Some(note) = open_note {
            let rel = PathBuf::from(note.trim_start_matches('/'));
            if self.vault.is_some() {
                if let Some(resolved) = self.resolve_any(&rel) {
                    init.push(Action::OpenPath { rel: resolved, new_tab: false });
                } else {
                    init.push(Action::OpenPath { rel, new_tab: false });
                }
            }
        }
        if let Some(view) = view {
            let v = view.trim();
            if let Some(rest) = v.strip_prefix("canvas:") {
                init.push(Action::OpenPath { rel: PathBuf::from(rest), new_tab: false });
            } else if let Some(rest) = v.strip_prefix("search:") {
                init.push(Action::OpenSearch(rest.to_owned()));
            } else if v == "graph" {
                init.push(Action::OpenGraph { local: false, center: None });
            } else if v == "local-graph" {
                let center = self
                    .workspace
                    .active_note_rel()
                    .or_else(|| self.vault.as_ref().and_then(|v| v.notes.keys().next().cloned()));
                init.push(Action::OpenGraph { local: true, center });
            } else if v == "reading" {
                init.push(Action::SetEditorMode(EditorMode::Reading));
            } else if v == "daily" {
                init.push(Action::OpenDaily { offset: 0 });
            } else if v == "quick" {
                init.push(Action::OpenModal(Modal::QuickSwitcher));
            } else if v == "palette" {
                init.push(Action::OpenModal(Modal::CommandPalette));
            } else if v == "about" {
                init.push(Action::OpenModal(Modal::About));
            } else if v == "workspaces" {
                init.push(Action::OpenModal(Modal::Workspaces));
            } else if v == "templates" {
                init.push(Action::OpenModal(Modal::TemplatePicker));
            } else if v == "snapshots" {
                init.push(Action::OpenSnapshots);
            } else if v == "export" {
                init.push(Action::ExportCurrentHtml);
            } else if v == "export-vault" {
                init.push(Action::ExportVaultHtml);
            } else if v == "vaults" {
                init.push(Action::OpenModal(Modal::VaultSwitcher));
            } else if let Some(sec) = v.strip_prefix("settings:") {
                init.push(Action::SetSettingsSection(sec.to_owned()));
                init.push(Action::OpenModal(Modal::Settings));
            } else if v == "settings" {
                init.push(Action::OpenModal(Modal::Settings));
            }
        }
        // A brand-new session (no workspace file) with notes and no explicit
        // view opens the first note so the editor is never blank by accident.
        if !workspace_existed && init.is_empty() {
            if let Some(vault) = &self.vault {
                if let Some(first) = vault.notes.keys().next().cloned() {
                    init.push(Action::OpenPath { rel: first, new_tab: false });
                }
            }
        }
        self.process_actions(ctx, &mut init);
        self.update_title(ctx);
        true
    }

    pub fn vault_name(&self) -> String {
        self.vault
            .as_ref()
            .and_then(|v| v.root.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "No vault".to_owned())
    }

    pub fn update_title(&self, ctx: &egui::Context) {
        let title = match &self.vault {
            Some(v) => {
                let note = self
                    .workspace
                    .active_note()
                    .map(|n| format!("{} — ", n.title()))
                    .unwrap_or_default();
                format!("{note}{} · {APP_NAME}", v.root.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default())
            }
            None => format!("{APP_NAME} — Obsidian-class notes, 100% Rust"),
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
    }

    fn flush_edits(&mut self) -> Option<usize> {
        let saved = self.vault.as_mut().map_or(0, |vault| self.workspace.save_all_dirty(vault));
        if let Some(path) = self.workspace.unsaved_path() {
            let message = format!("Could not save {}. Your edits are still open. Check disk space and permissions, then retry.", path.display());
            self.toast_error(self.last_time, message);
            return None;
        }
        Some(saved)
    }

    pub fn persist_session(&mut self) -> bool {
        if self.flush_edits().is_none() {
            return false;
        }
        if let Some(vault) = self.vault.as_mut() {
            let _ = self.settings.save(vault);
            let _ = self.workspace.save_to_disk(vault, &self.ui);
        }
        self.global.window = Some(WindowSize {
            width: self.window_size.0,
            height: self.window_size.1,
            maximized: false,
        });
        settings::save_global(&self.global);
        self.last_session_save = self.last_time;
        true
    }

    // -----------------------------------------------------------------------
    // Toasts
    // -----------------------------------------------------------------------

    pub fn toast(&mut self, time: f64, message: impl Into<String>, color: Color32) {
        self.toasts.push(Toast {
            message: message.into(),
            born: time,
            color,
        });
        if self.toasts.len() > 8 {
            self.toasts.remove(0);
        }
    }

    pub fn toast_ok(&mut self, time: f64, message: impl Into<String>) {
        let color = self.palette.gold;
        self.toast(time, message, color);
    }

    pub fn toast_error(&mut self, time: f64, message: impl Into<String>) {
        let color = self.palette.crimson;
        self.toast(time, message, color);
    }

    // -----------------------------------------------------------------------
    // Watcher: external edits (another process, an agent over MCP, or a
    // sync tool) appear in the open tabs within a fraction of a second.
    // -----------------------------------------------------------------------

    fn poll_watcher(&mut self, time: f64) {
        let mut events: Vec<PathBuf> = Vec::new();
        if let Some(watcher) = &self.watcher {
            while let Ok(vault::VaultFsEvent::Changed(paths)) = watcher.rx.try_recv() {
                events.extend(paths);
            }
        }
        for rel in events {
            self.fs_pending.insert(rel, time);
        }
        let due: Vec<PathBuf> = self
            .fs_pending
            .iter()
            .filter(|(_, t)| time - **t >= 0.30)
            .map(|(p, _)| p.clone())
            .collect();
        if due.is_empty() {
            return;
        }
        for rel in &due {
            self.fs_pending.remove(rel);
        }
        let Some(vault) = self.vault.as_mut() else { return };
        let changed = vault.rescan();
        if changed.is_empty() {
            return;
        }
        let changed_set: std::collections::HashSet<PathBuf> = changed.iter().cloned().collect();
        let mut warnings: Vec<String> = Vec::new();
        let mut reloaded = 0usize;
        for pane in self.workspace.iter_panes_mut() {
            for tab in pane.tabs.iter_mut() {
                match &mut tab.kind {
                    TabKind::Note(note) => {
                        if !changed_set.contains(&note.rel) {
                            continue;
                        }
                        if !vault.entries.contains_key(&note.rel) {
                            continue;
                        }
                        if note.dirty {
                            // Keep the local buffer; the user is editing.
                            let label = note.title();
                            if !warnings.contains(&label) {
                                warnings.push(label);
                            }
                            continue;
                        }
                        if let Ok(disk) = vault.read_text(&note.rel) {
                            if disk != note.saved {
                                note.content = disk.clone();
                                note.saved = disk;
                                note.word_count = util::word_count(&note.content);
                                note.dirty = false;
                                reloaded += 1;
                            }
                        }
                    }
                    TabKind::Canvas(canvas_tab) => {
                        if canvas_tab.dirty || !changed_set.contains(&canvas_tab.rel) {
                            continue;
                        }
                        if let Ok(doc) = canvas::load_canvas(vault, &canvas_tab.rel) {
                            let json = serde_json::to_string(&doc).unwrap_or_default();
                            if json != canvas_tab.saved_json {
                                canvas_tab.doc = doc;
                                canvas_tab.saved_json = json;
                                canvas_tab.needs_fit = false;
                            }
                        }
                    }
                    TabKind::Asset(asset) => {
                        if changed_set.contains(&asset.rel) {
                            self.image_cache.invalidate(&asset.rel);
                            asset.image_texture = None;
                            asset.fit = true;
                            reloaded += 1;
                        }
                    }
                    TabKind::Graph(_) => {}
                }
            }
        }
        self.unlinked_cache = None;
        if reloaded > 0 {
            self.toast_ok(time, format!("Synced {reloaded} changed file(s) from disk"));
        }
        for label in warnings {
            self.toast_error(time, format!("{label} changed on disk while you were editing"));
        }
    }

    // -----------------------------------------------------------------------
    // Global keyboard shortcuts (no modal open)
    // -----------------------------------------------------------------------

    fn take_shortcuts(&mut self, ctx: &egui::Context) -> Vec<Action> {
        let mut actions: Vec<Action> = Vec::new();
        let active_pane = self.workspace.active_pane;
        let active_idx = self
            .workspace
            .pane(active_pane)
            .and_then(|p| p.active_index());
        let active_rel = self.workspace.active_tab().and_then(|t| t.kind.path().map(|p| p.to_path_buf()));
        let active_is_note = self.workspace.active_note().is_some();
        let has_vault = self.vault.is_some();

        ctx.input_mut(|i| {
            macro_rules! sc {
                ($m:expr, $k:expr) => {
                    i.consume_shortcut(&KeyboardShortcut::new($m, $k))
                };
            }
            if sc!(Modifiers::COMMAND, Key::P) || sc!(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::P) {
                actions.push(Action::OpenModal(Modal::CommandPalette));
            }
            if has_vault && sc!(Modifiers::COMMAND, Key::O) {
                actions.push(Action::OpenModal(Modal::QuickSwitcher));
            }
            if has_vault && sc!(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::F) {
                actions.push(Action::FocusSearchInput);
            }
            if has_vault && sc!(Modifiers::COMMAND, Key::N) {
                actions.push(Action::NewNote { folder: None });
            }
            if has_vault && sc!(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::N) {
                actions.push(Action::NewCanvas { folder: None });
            }
            if has_vault && sc!(Modifiers::COMMAND, Key::S) {
                actions.push(Action::SaveActiveNote);
            }
            if has_vault && sc!(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::S) {
                actions.push(Action::SaveAll);
            }
            if active_is_note && sc!(Modifiers::COMMAND, Key::E) {
                actions.push(Action::ToggleReading);
            }
            if let (Some(idx), true) = (active_idx, sc!(Modifiers::COMMAND, Key::W)) {
                actions.push(Action::CloseTab { pane: active_pane, idx });
            }
            if has_vault && sc!(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::T) {
                actions.push(Action::ReopenClosedTab);
            }
            if sc!(Modifiers::COMMAND, Key::Comma) {
                actions.push(Action::OpenModal(Modal::Settings));
            }
            if has_vault && sc!(Modifiers::COMMAND, Key::G) {
                actions.push(Action::OpenGraph { local: false, center: None });
            }
            if has_vault && sc!(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::G) {
                actions.push(Action::OpenGraph { local: true, center: active_rel.clone() });
            }
            if active_is_note && sc!(Modifiers::COMMAND, Key::F) {
                actions.push(Action::OpenFind { replace: false });
            }
            if active_is_note && sc!(Modifiers::COMMAND, Key::H) {
                actions.push(Action::OpenFind { replace: true });
            }
            if active_is_note && sc!(Modifiers::COMMAND, Key::Backslash) {
                actions.push(Action::SplitPane { pane: active_pane, dir: SplitDir::Horizontal, copy: true });
            }
            if active_is_note && sc!(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::Backslash) {
                actions.push(Action::SplitPane { pane: active_pane, dir: SplitDir::Vertical, copy: true });
            }
            if has_vault && sc!(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::D) {
                actions.push(Action::OpenDaily { offset: 0 });
            }
            if sc!(Modifiers::COMMAND, Key::Tab) {
                actions.push(Action::NextTab(1));
            }
            if sc!(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::Tab) {
                actions.push(Action::NextTab(-1));
            }
            if sc!(Modifiers::ALT, Key::ArrowLeft) {
                actions.push(Action::HistoryStep(true));
            }
            if sc!(Modifiers::ALT, Key::ArrowRight) {
                actions.push(Action::HistoryStep(false));
            }
            if i.consume_key(Modifiers::NONE, Key::F2) {
                if let Some(rel) = &active_rel {
                    if active_is_note {
                        actions.push(Action::RenamePath(rel.clone()));
                    }
                }
            }
        });
        actions
    }

    // -----------------------------------------------------------------------
    // Screenshot (QA / docs)
    // -----------------------------------------------------------------------

    fn handle_screenshot(&mut self, ctx: &egui::Context) {
        let Some(path) = self.options.screenshot.clone() else { return };
        let frames = self.options.screenshot_frames.max(3);
        let elapsed_ms = ((self.last_time - self.first_frame_time).max(0.0) * 1000.0) as u64;
        if !self.screenshot_requested && (self.frame_count < frames || elapsed_ms < self.options.screenshot_delay_ms) {
            ctx.request_repaint_after(Duration::from_millis(120));
            return;
        }
        if self.screenshot_requested {
            return;
        }
        self.screenshot_requested = true;
        let ctx2 = ctx.clone();
        ctx.request_screenshot(move |image| {
            if let Err(e) = save_color_image(&path, &image) {
                eprintln!("ruby-notes: screenshot failed: {e}");
            } else {
                eprintln!("ruby-notes: screenshot saved to {}", path.display());
            }
            ctx2.send_viewport_cmd(egui::ViewportCommand::Close);
        });
    }

    // -----------------------------------------------------------------------
    // The main per-frame loop
    // -----------------------------------------------------------------------

    pub fn frame(&mut self, root: &mut egui::Ui) {
        let ctx = root.ctx().clone();
        let ctx = &ctx;
        let time = ctx.input(|i| i.time);
        self.last_time = time;
        if self.first_frame_time <= 0.0 {
            self.first_frame_time = time.max(0.001);
        }
        let screen = ctx.input(|i| i.viewport_rect());
        if screen.width() > 1.0 && screen.height() > 1.0 {
            self.window_size = (screen.width(), screen.height());
        }
        self.frame_count += 1;

        self.poll_watcher(time);
        if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::Q))) {
            self.closing = true;
        }

        // Shortcuts run before the UI so palettes and modals appear the
        // same frame the shortcut is pressed.
        if matches!(self.modal, Modal::None) {
            let mut pre = self.take_shortcuts(ctx);
            if !pre.is_empty() {
                self.process_actions(ctx, &mut pre);
            }
        }

        let mut actions: Vec<Action> = Vec::new();
        self.tab_rects.clear();

        self.show_top_bar(root, &mut actions);
        self.show_status_bar(root, &mut actions);
        self.show_ribbon(root, &mut actions);
        self.show_left_sidebar(root, &mut actions);
        self.show_right_sidebar(root, &mut actions);
        self.show_center(root, &mut actions);
        self.show_modals(ctx, &mut actions);
        self.show_toasts(ctx, time);
        self.show_hover_preview(ctx, time);
        self.finish_tab_drag(ctx, &mut actions);

        self.process_actions(ctx, &mut actions);

        // Debounced search execution.
        self.update_search(time);

        // Session autosave.
        if self.workspace.dirty && time - self.last_session_save > 0.8 {
            if let Some(vault) = self.vault.as_ref() {
                let _ = self.workspace.save_to_disk(vault, &self.ui);
            }
            self.workspace.dirty = false;
            self.last_session_save = time;
            settings::save_global(&self.global);
        }
        if self.settings_dirty {
            self.settings_dirty = false;
            if self.vault.is_none() {
                self.global.appearance = self.settings.appearance.clone();
                self.global.note_font = self.settings.editor.font;
                self.global.note_size = Some(self.settings.editor.font_size);
                settings::save_global(&self.global);
            }
            self.apply_settings(ctx);
        }

        self.handle_screenshot(ctx);

        if self.settings.appearance.animations {
            ctx.request_repaint_after(Duration::from_millis(80));
        } else if !self.toasts.is_empty() || self.workspace.unsaved_path().is_some() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        if self.options.screenshot.is_some() && self.frame_count < self.options.screenshot_frames.max(3) {
            ctx.request_repaint();
        }
        let native_close = ctx.input(|i| i.viewport().close_requested());
        if native_close || self.closing {
            self.closing = false;
            if !self.persist_session() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                ctx.request_repaint();
            } else if !native_close {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    pub fn update_search(&mut self, time: f64) {
        if !self.search.dirty {
            return;
        }
        if time - self.search.typed_at < 0.16 {
            return;
        }
        self.search.dirty = false;
        let Some(vault) = &self.vault else {
            self.search.outcome = None;
            return;
        };
        let outcome = crate::search::search_vault(
            vault,
            &self.search.query,
            &self.search.options,
            200,
        );
        self.search.outcome = Some(outcome);
    }

    // -----------------------------------------------------------------------
    // Path helpers
    // -----------------------------------------------------------------------

    pub fn active_rel(&self) -> Option<PathBuf> {
        self.workspace.active_tab().and_then(|t| t.kind.path().map(|p| p.to_path_buf()))
    }

    pub fn resolve_any(&self, rel: &Path) -> Option<PathBuf> {
        let vault = self.vault.as_ref()?;
        let direct = util::clean_rel(rel);
        if vault.entries.contains_key(&direct) {
            return Some(direct);
        }
        let key = util::rel_key(&direct);
        if let Some(p) = vault.by_rel_lower.get(&key) {
            return Some(p.clone());
        }
        if let Some(p) = vault.by_rel_noext_lower.get(&key) {
            return Some(p.clone());
        }
        let with_md = format!("{key}.md");
        if let Some(p) = vault.by_rel_lower.get(&with_md) {
            return Some(p.clone());
        }
        match vault.resolve_link(Path::new(""), rel.to_string_lossy().as_ref()) {
            vault::LinkResolution::Note(p) | vault::LinkResolution::Asset(p) => Some(p),
            vault::LinkResolution::Unresolved => None,
        }
    }

    pub fn default_new_note_folder(&self) -> PathBuf {
        let current = self.active_rel();
        self.settings.new_note_folder(current.as_deref())
    }
}

impl eframe::App for RubyNotesApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.frame(ui);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.persist_session();
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        let c = self.palette.bg;
        [c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0, 1.0]
    }
}

fn save_color_image(path: &Path, image: &egui::ColorImage) -> Result<(), String> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let [w, h] = image.resolution();
    let mut rgba: Vec<u8> = Vec::with_capacity(w * h * 4);
    for p in image.pixels() {
        rgba.extend_from_slice(&p.to_array());
    }
    image::save_buffer(path, &rgba, w as u32, h as u32, image::ExtendedColorType::Rgba8)
        .map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Action dispatcher
// ---------------------------------------------------------------------------

impl RubyNotesApp {
    pub fn process_actions(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        let time = self.last_time;
        let list: Vec<Action> = std::mem::take(actions);
        for action in list {
            self.process_action(ctx, action, time);
        }
    }

    fn process_action(&mut self, ctx: &egui::Context, action: Action, time: f64) {
        match action {
            Action::Noop => {}
            Action::OpenPath { rel, new_tab } => {
                if self.vault.is_none() {
                    return;
                }
                let rel = match self.resolve_any(&rel) {
                    Some(r) => r,
                    None => {
                        // A canvas may be requested before it exists on
                        // disk; everything else is missing.
                        if rel.extension().and_then(|e| e.to_str()) == Some("canvas") {
                            rel
                        } else {
                            self.toast_error(time, format!("Not found: {}", rel.display()));
                            return;
                        }
                    }
                };
                let kind = self
                    .vault
                    .as_ref()
                    .and_then(|v| v.entries.get(&rel))
                    .map(|e| e.kind);
                self.selected_file = Some(rel.clone());
                if kind == Some(vault::FileKind::Markdown) && new_tab {
                    self.open_note_new_tab(&rel);
                } else if let Some(vault) = &self.vault {
                    if kind == Some(vault::FileKind::Canvas) {
                        self.workspace.open_canvas(vault, &rel);
                    } else if kind == Some(vault::FileKind::Markdown) {
                        self.workspace.open_note(vault, &rel, true);
                    } else {
                        self.workspace.open_asset(&rel);
                    }
                    self.workspace.ensure_active_valid();
                }
                self.update_title(ctx);
            }
            Action::OpenPathAtLine { rel, line, col } => {
                if self.vault.is_none() {
                    return;
                }
                if let Some(resolved) = self.resolve_any(&rel) {
                    self.selected_file = Some(resolved.clone());
                    if let Some(vault) = &self.vault {
                        if vault.entries.get(&resolved).map(|e| e.kind) == Some(vault::FileKind::Markdown) {
                            self.workspace.open_note(vault, &resolved, true);
                        }
                    }
                    if let Some(note) = self.workspace.active_note_mut() {
                        if note.rel == resolved {
                            if matches!(note.mode_override, Some(EditorMode::Reading))
                                || (note.mode_override.is_none() && self.settings.editor.mode == EditorMode::Reading)
                            {
                                note.mode_override = Some(EditorMode::Live);
                            }
                            match col {
                                Some(c) => {
                                    note.ui.pending_select = Some((c, c));
                                    note.pending_jump = Some(JumpTarget::Char(c));
                                }
                                None => {
                                    note.ui.pending_select = None;
                                    note.pending_jump = Some(JumpTarget::Line(line));
                                }
                            }
                        }
                    }
                }
                self.update_title(ctx);
            }
            Action::OpenPathHeading { rel, heading } => {
                if let Some(resolved) = self.resolve_any(&rel) {
                    if let Some(vault) = &self.vault {
                        self.workspace.open_note(vault, &resolved, true);
                    }
                    if let Some(note) = self.workspace.active_note_mut() {
                        if note.rel == resolved {
                            if matches!(note.mode_override, Some(EditorMode::Reading))
                                || (note.mode_override.is_none() && self.settings.editor.mode == EditorMode::Reading)
                            {
                                note.mode_override = Some(EditorMode::Live);
                            }
                            note.ui.pending_select = None;
                            note.pending_jump = Some(JumpTarget::Heading(heading));
                        }
                    }
                }
                self.update_title(ctx);
            }
            Action::JumpActive { target } => {
                if let Some(note) = self.workspace.active_note_mut() {
                    if matches!(note.mode_override, Some(EditorMode::Reading))
                        || (note.mode_override.is_none() && self.settings.editor.mode == EditorMode::Reading)
                    {
                        note.mode_override = Some(EditorMode::Live);
                    }
                    note.ui.pending_select = None;
                    note.pending_jump = Some(target);
                }
            }
            Action::OpenGraph { local, center } => {
                if self.vault.is_none() {
                    return;
                }
                if local && center.is_none() {
                    self.toast_error(time, "Open a note first to see its local graph");
                    return;
                }
                let (pane, idx) = self.workspace.open_graph(&self.settings, local);
                if local {
                    if let Some(tab) = self
                        .workspace
                        .pane_mut(pane)
                        .and_then(|p| p.tabs.get_mut(idx))
                    {
                        if let TabKind::Graph(g) = &mut tab.kind {
                            g.center = center;
                            g.local = true;
                            g.needs_fit = true;
                            g.fitted = false;
                        }
                    }
                }
                self.workspace.focus_tab(pane, idx, false, None);
                self.update_title(ctx);
            }
            Action::OpenSearch(query) => {
                self.search.query = query;
                self.search.dirty = true;
                self.search.focus = true;
                self.search.typed_at = time - 1.0;
                self.left_mode = LeftMode::Search;
                self.ui.left_visible = true;
                self.ui.left_mode = "search".to_owned();
                self.workspace.dirty = true;
            }
            Action::FocusSearchInput => {
                self.search.focus = true;
                self.left_mode = LeftMode::Search;
                self.ui.left_visible = true;
                self.ui.left_mode = "search".to_owned();
                self.workspace.dirty = true;
            }
            Action::FocusPane(id) => {
                if self.workspace.pane(id).is_some() {
                    self.workspace.active_pane = id;
                    self.workspace.dirty = true;
                }
            }
            Action::ActivateTab { pane, idx } => {
                let rel = self
                    .workspace
                    .pane(pane)
                    .and_then(|p| p.tabs.get(idx))
                    .and_then(|t| t.kind.path().map(|p| p.to_path_buf()));
                let is_note = self
                    .workspace
                    .pane(pane)
                    .and_then(|p| p.tabs.get(idx))
                    .map(|t| matches!(t.kind, TabKind::Note(_)))
                    .unwrap_or(false);
                self.workspace
                    .focus_tab(pane, idx, is_note, if is_note { rel.as_deref() } else { None });
                if let Some(rel) = rel {
                    self.selected_file = Some(rel);
                }
                self.update_title(ctx);
            }
            Action::CloseTab { pane, idx } => {
                self.close_tab_internal(pane, idx);
                self.update_title(ctx);
            }
            Action::CloseOtherTabs { pane, idx } => {
                let keep_id = self
                    .workspace
                    .pane(pane)
                    .and_then(|p| p.tabs.get(idx))
                    .map(|t| t.id);
                let targets: Vec<usize> = self
                    .workspace
                    .pane(pane)
                    .map(|p| {
                        p.tabs
                            .iter()
                            .enumerate()
                            .filter(|(i, _)| *i != idx)
                            .map(|(i, _)| i)
                            .collect()
                    })
                    .unwrap_or_default();
                for i in targets.into_iter().rev() {
                    self.close_tab_internal(pane, i);
                }
                if let Some(keep) = keep_id {
                    if let Some(p) = self.workspace.pane_mut(pane) {
                        if let Some(pos) = p.tabs.iter().position(|t| t.id == keep) {
                            p.active = pos;
                        }
                    }
                }
                self.update_title(ctx);
            }
            Action::CloseAllTabs { pane } => {
                let count = self.workspace.pane(pane).map(|p| p.tabs.len()).unwrap_or(0);
                for i in (0..count).rev() {
                    self.close_tab_internal(pane, i);
                }
                self.update_title(ctx);
            }
            Action::SplitPane { pane, dir, copy } => {
                let new_pane = if copy {
                    if let Some(vault) = &self.vault {
                        self.workspace.split_pane(pane, dir, vault, &self.settings)
                    } else {
                        None
                    }
                } else {
                    self.workspace.split_move_tab(pane, dir)
                };
                if new_pane.is_some() {
                    self.workspace.dirty = true;
                }
            }
            Action::PinTab { pane, idx } => {
                self.workspace.toggle_pin(pane, idx);
            }
            Action::MoveTab { from_pane, from_idx, to_pane, to_idx } => {
                self.workspace.move_tab(from_pane, from_idx, to_pane, to_idx);
            }
            Action::ReopenClosedTab => {
                if let Some(vault) = &self.vault {
                    self.workspace.reopen_closed_tab(vault, &self.settings);
                }
                self.update_title(ctx);
            }
            Action::NextTab(delta) => {
                let pane_id = self.workspace.active_pane;
                let Some(pane) = self.workspace.pane(pane_id) else { return };
                let len = pane.tabs.len();
                if len <= 1 {
                    return;
                }
                let cur = pane.active as i32;
                let next = ((cur + delta) % len as i32 + len as i32) as usize % len;
                let rel = pane.tabs[next].kind.path().map(|p| p.to_path_buf());
                let is_note = matches!(pane.tabs[next].kind, TabKind::Note(_));
                self.workspace.focus_tab(
                    pane_id,
                    next,
                    is_note,
                    if is_note { rel.as_deref() } else { None },
                );
                if let Some(rel) = rel {
                    self.selected_file = Some(rel);
                }
                self.update_title(ctx);
            }
            Action::HistoryStep(back) => {
                let pane_id = self.workspace.active_pane;
                let target = if let Some(pane) = self.workspace.pane_mut(pane_id) {
                    if back {
                        pane.history_back()
                    } else {
                        pane.history_forward()
                    }
                } else {
                    None
                };
                if let Some(rel) = target {
                    if let Some(vault) = &self.vault {
                        self.workspace.open_note_flag(vault, &rel, true, false);
                    }
                }
                self.update_title(ctx);
            }
            Action::NewNote { folder } => {
                if self.vault.is_none() {
                    return;
                }
                let folder = folder.unwrap_or_else(|| self.default_new_note_folder());
                self.modal = Modal::Prompt(PromptState {
                    kind: PromptKind::NewNote { folder },
                    title: "New note".to_owned(),
                    hint: "Note name".to_owned(),
                    value: String::new(),
                    error: None,
                    focus: true,
                });
            }
            Action::NewCanvas { folder } => {
                if self.vault.is_none() {
                    return;
                }
                let folder = folder.unwrap_or_else(|| self.default_new_note_folder());
                self.modal = Modal::Prompt(PromptState {
                    kind: PromptKind::NewCanvas { folder },
                    title: "New canvas".to_owned(),
                    hint: "Canvas name".to_owned(),
                    value: String::new(),
                    error: None,
                    focus: true,
                });
            }
            Action::NewFolder { parent } => {
                if self.vault.is_none() {
                    return;
                }
                let parent = parent.unwrap_or_else(|| self.default_new_note_folder());
                self.modal = Modal::Prompt(PromptState {
                    kind: PromptKind::NewFolder { parent },
                    title: "New folder".to_owned(),
                    hint: "Folder name".to_owned(),
                    value: String::new(),
                    error: None,
                    focus: true,
                });
            }
            Action::RenamePath(path) => {
                let file_name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                let value = if util::is_markdown(&path) {
                    path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
                } else {
                    file_name
                };
                self.modal = Modal::Prompt(PromptState {
                    kind: PromptKind::Rename { path },
                    title: "Rename".to_owned(),
                    hint: "New name".to_owned(),
                    value,
                    error: None,
                    focus: true,
                });
            }
            Action::DeletePath { path, force } => {
                if force || !self.settings.files.confirm_delete {
                    self.delete_execute(&path, true, time);
                } else {
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| path.display().to_string());
                    self.modal = Modal::Confirm(ConfirmState {
                        title: "Delete".to_owned(),
                        message: format!(
                            "Move “{name}” to the vault trash?\nIt can be recovered from .ruby-notes/trash."
                        ),
                        action: ConfirmAction::Delete { path, to_trash: true },
                    });
                }
            }
            Action::DuplicatePath(path) => {
                let Some(vault) = self.vault.as_ref() else { return };
                let Some(entry) = vault.entries.get(&path) else { return };
                if entry.is_dir {
                    return;
                }
                let parent = path.parent().unwrap_or(Path::new("")).to_path_buf();
                let stem = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default();
                let ext = path
                    .extension()
                    .map(|e| format!(".{}", e.to_string_lossy()))
                    .unwrap_or_default();
                let new_name = format!("{stem} copy{ext}");
                let new_rel = vault.unique_child(&parent, &new_name);
                let bytes = match vault.read_bytes(&path) {
                    Ok(b) => b,
                    Err(e) => {
                        self.toast_error(time, e);
                        return;
                    }
                };
                let result = if util::is_markdown(&path) {
                    let text = String::from_utf8_lossy(&bytes).into_owned();
                    self.vault
                        .as_mut()
                        .map(|v| v.write_note(&new_rel, &text))
                        .unwrap_or_else(|| Err("vault closed".to_owned()))
                } else {
                    self.vault
                        .as_mut()
                        .map(|v| v.write_bytes(&new_rel, &bytes))
                        .unwrap_or_else(|| Err("vault closed".to_owned()))
                };
                match result {
                    Ok(()) => {
                        self.toast_ok(time, format!("Duplicated as {}", new_rel.display()));
                        self.selected_file = Some(new_rel);
                    }
                    Err(e) => self.toast_error(time, e),
                }
            }
            Action::SaveActiveNote => {
                if self.workspace.active_note().is_some() {
                    self.save_active_note();
                    if !self.workspace.active_note().is_some_and(|n| n.dirty) {
                        self.toast_ok(time, "Note saved");
                    }
                } else if let Some(rel) = self
                    .workspace
                    .active_tab()
                    .and_then(|t| t.kind.canvas().map(|c| c.rel.clone()))
                {
                    self.save_canvas_by_rel(&rel);
                } else {
                    self.save_all(time);
                }
            }
            Action::SaveNote(rel) => {
                if self.save_note_by_rel(&rel) {
                    self.toast_ok(time, format!("Saved {}", rel.display()));
                }
            }
            Action::SaveCanvasTab(rel) => {
                self.save_canvas_by_rel(&rel);
            }
            Action::SaveAll => {
                self.save_all(time);
            }
            Action::ExportCurrentHtml => {
                let Some(rel) = self.workspace.active_note_rel() else {
                    self.toast_error(time, "Open a note to export");
                    return;
                };
                if !util::is_markdown(&rel) {
                    self.toast_error(time, "Only Markdown notes can be exported");
                    return;
                }
                let default_dir = self
                    .vault
                    .as_ref()
                    .map(|v| v.root.join("exports"))
                    .unwrap_or_default();
                self.modal = Modal::Export(ExportUi {
                    scope: ExportScope::Current,
                    out_dir: default_dir.display().to_string(),
                    message: None,
                    error: false,
                });
            }
            Action::ExportVaultHtml => {
                let Some(vault) = &self.vault else { return };
                let default_dir = vault.root.join("ruby-export");
                self.modal = Modal::Export(ExportUi {
                    scope: ExportScope::Vault,
                    out_dir: default_dir.display().to_string(),
                    message: None,
                    error: false,
                });
            }
            Action::DoExport { scope, out_dir } => {
                let out = PathBuf::from(out_dir.trim());
                if out.as_os_str().is_empty() {
                    self.set_export_result("Choose an output folder".to_owned(), true);
                    return;
                }
                let Some(vault) = &self.vault else { return };
                let palette = self.palette;
                let result = match scope {
                    ExportScope::Current => match self.workspace.active_note_rel() {
                        Some(rel) => export::export_note(vault, &rel, &out, &palette)
                            .map(|p| format!("Exported to {}", p.display())),
                        None => Err("No note open".to_owned()),
                    },
                    ExportScope::Vault => export::export_vault(vault, &out, &palette)
                        .map(|r| format!("Exported {} notes and {} assets to {}", r.notes, r.assets, out.display())),
                };
                match result {
                    Ok(msg) => {
                        self.set_export_result(msg.clone(), false);
                        self.toast_ok(time, msg);
                    }
                    Err(e) => {
                        self.set_export_result(e.clone(), true);
                        self.toast_error(time, e);
                    }
                }
            }
            Action::BookmarkActive => {
                let Some(rel) = self.active_rel() else {
                    self.toast_error(time, "No open item to bookmark");
                    return;
                };
                let kind = self
                    .vault
                    .as_ref()
                    .and_then(|v| v.entries.get(&rel))
                    .map(|e| e.kind);
                let bookmark_kind = match kind {
                    Some(vault::FileKind::Canvas) => BookmarkKind::Canvas { path: rel.clone() },
                    Some(vault::FileKind::Markdown) | None => BookmarkKind::Note { path: rel.clone() },
                    _ => {
                        self.toast_error(time, "Only notes and canvases can be bookmarked");
                        return;
                    }
                };
                let title = rel
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default();
                let bookmark = Bookmark {
                    kind: bookmark_kind,
                    title: title.clone(),
                    added: util::unix_millis() as u64,
                };
                if self.bookmarks.iter().any(|b| b.key() == bookmark.key()) {
                    self.toast_ok(time, format!("“{title}” is already bookmarked"));
                    return;
                }
                self.bookmarks.push(bookmark);
                if let Some(vault) = &self.vault {
                    workspace::save_bookmarks(vault, &self.bookmarks);
                }
                self.toast_ok(time, format!("Bookmarked “{title}”"));
            }
            Action::BookmarkSearch { query } => {
                let query = query.trim().to_owned();
                if query.is_empty() {
                    self.toast_error(time, "Search something first to bookmark it");
                    return;
                }
                let bm = Bookmark {
                    kind: BookmarkKind::Search { query: query.clone() },
                    title: query.clone(),
                    added: util::unix_millis() as u64,
                };
                if !self.bookmarks.iter().any(|b| b.key() == bm.key()) {
                    self.bookmarks.push(bm);
                    if let Some(vault) = &self.vault {
                        workspace::save_bookmarks(vault, &self.bookmarks);
                    }
                    self.toast_ok(time, format!("Bookmarked search “{query}”"));
                }
            }
            Action::RemoveBookmark { key } => {
                self.bookmarks.retain(|b| b.key() != key);
                if let Some(vault) = &self.vault {
                    workspace::save_bookmarks(vault, &self.bookmarks);
                }
            }
            Action::OpenBookmark(idx) => {
                let Some(bm) = self.bookmarks.get(idx).cloned() else { return };
                let next = match bm.kind {
                    BookmarkKind::Note { path } => Action::OpenPath { rel: path, new_tab: false },
                    BookmarkKind::Canvas { path } => Action::OpenPath { rel: path, new_tab: false },
                    BookmarkKind::Heading { path, heading } => Action::OpenPathHeading { rel: path, heading },
                    BookmarkKind::Search { query } => Action::OpenSearch(query),
                };
                let mut one = vec![next];
                self.process_actions(ctx, &mut one);
            }
            Action::ToggleLeft => {
                self.ui.left_visible = !self.ui.left_visible;
                self.workspace.dirty = true;
            }
            Action::ToggleRight => {
                self.ui.right_visible = !self.ui.right_visible;
                self.workspace.dirty = true;
            }
            Action::ShowLeftMode(mode) => {
                self.left_mode = mode;
                self.ui.left_visible = true;
                self.ui.left_mode = mode.as_str().to_owned();
                if mode == LeftMode::Search {
                    self.search.focus = true;
                }
                self.workspace.dirty = true;
            }
            Action::RibbonLeftMode(mode) => {
                if self.ui.left_visible && self.left_mode == mode {
                    self.ui.left_visible = false;
                } else {
                    self.left_mode = mode;
                    self.ui.left_visible = true;
                    if mode == LeftMode::Search {
                        self.search.focus = true;
                    }
                }
                self.ui.left_mode = self.left_mode.as_str().to_owned();
                self.workspace.dirty = true;
            }
            Action::OpenModal(modal) => {
                if self.vault.is_none()
                    && !matches!(
                        modal,
                        Modal::Settings | Modal::About | Modal::FolderPicker(_) | Modal::Prompt(_)
                    )
                {
                    // Most tools need a vault; the vault switcher and
                    // settings work from the welcome screen too.
                    if !matches!(modal, Modal::VaultSwitcher) {
                        return;
                    }
                }
                match &modal {
                    Modal::QuickSwitcher => {
                        self.quick = QuickState {
                            query: String::new(),
                            selected: 0,
                            focus: true,
                        };
                    }
                    Modal::CommandPalette => {
                        self.palette_state = PaletteState {
                            query: String::new(),
                            selected: 0,
                            focus: true,
                        };
                    }
                    Modal::Workspaces => {
                        self.workspace_name_input.clear();
                    }
                    _ => {}
                }
                self.modal = modal;
            }
            Action::CloseModal => {
                self.modal = Modal::None;
            }
            Action::SetSettingsSection(section) => {
                self.settings_section = section;
            }
            Action::OpenSettingsSection(section) => {
                self.settings_section = section;
                if let Modal::QuickSwitcher | Modal::CommandPalette | Modal::None = self.modal {
                    self.modal = Modal::Settings;
                } else {
                    self.modal = Modal::Settings;
                }
            }
            Action::CreateNoteQuick(name) => {
                let name = name.trim().to_owned();
                if name.is_empty() {
                    return;
                }
                let folder = self.default_new_note_folder();
                let name_path = PathBuf::from(&name);
                let (parent, file_stem) = match name_path.file_name().and_then(|n| n.to_str()) {
                    Some(file) if name.contains('/') => {
                        let parent_rel = name_path.parent().unwrap_or(Path::new("")).to_path_buf();
                        (folder.join(util::clean_rel(&parent_rel)), file.to_owned())
                    }
                    _ => (folder, name.clone()),
                };
                let result = self
                    .vault
                    .as_mut()
                    .ok_or_else(|| "vault closed".to_owned())
                    .and_then(|v| v.create_note(&parent, &file_stem, ""));
                match result {
                    Ok(rel) => {
                        let mut one = vec![Action::OpenPath { rel, new_tab: false }];
                        self.process_actions(ctx, &mut one);
                    }
                    Err(e) => self.toast_error(time, e),
                }
            }
            Action::SubmitPrompt(state) => {
                self.submit_prompt(ctx, state, time);
            }
            Action::SubmitFolderPicker(state) => {
                self.submit_folder_picker(ctx, state, time);
            }
            Action::FolderChosen { path, purpose } => {
                let state = FolderPickerState {
                    title: String::new(),
                    path,
                    purpose,
                    error: None,
                };
                self.submit_folder_picker(ctx, state, time);
            }
            Action::ToggleReading => {
                if let Some(note) = self.workspace.active_note_mut() {
                    let current = note.mode_override.unwrap_or(self.settings.editor.mode);
                    note.mode_override = Some(if current == EditorMode::Reading {
                        EditorMode::Live
                    } else {
                        EditorMode::Reading
                    });
                }
            }
            Action::SetEditorMode(mode) => {
                if let Some(note) = self.workspace.active_note_mut() {
                    note.mode_override = Some(mode);
                }
            }
            Action::ToggleSourceMode => {
                if let Some(note) = self.workspace.active_note_mut() {
                    let current = note.mode_override.unwrap_or(self.settings.editor.mode);
                    note.mode_override = Some(if current == EditorMode::Source {
                        EditorMode::Live
                    } else {
                        EditorMode::Source
                    });
                }
            }
            Action::EditorLineOp(op) => {
                if let Some(note) = self.workspace.active_note_mut() {
                    editor::command_apply_line_op(note, op, time);
                }
            }
            Action::EditorWrap { before, after } => {
                if let Some(note) = self.workspace.active_note_mut() {
                    editor::command_wrap(note, &before, &after, time);
                }
            }
            Action::EditorInsertLink => {
                if let Some(note) = self.workspace.active_note_mut() {
                    editor::command_insert_link(note, time);
                }
            }
            Action::EditorInsertText(text) => {
                if let Some(note) = self.workspace.active_note_mut() {
                    editor::command_insert_text(note, &text, time);
                }
            }
            Action::InsertTemplate(template_rel) => {
                let rendered = match (&self.vault, self.workspace.active_note()) {
                    (Some(vault), Some(note)) => templates::render_template_named(
                        vault,
                        &self.settings,
                        &util::rel_display(&template_rel),
                        &note.title(),
                        util::now_local(),
                    ),
                    _ => Err("Open a note first to insert a template".to_owned()),
                };
                match rendered {
                    Ok(text) => {
                        if let Some(note) = self.workspace.active_note_mut() {
                            editor::command_insert_text(note, &text, time);
                        }
                        self.modal = Modal::None;
                        self.toast_ok(time, "Template inserted");
                    }
                    Err(e) => self.toast_error(time, e),
                }
            }
            Action::OpenDaily { offset } => {
                let dt = util::now_local() + chrono::Duration::days(offset as i64);
                let result = match (self.vault.as_mut(), &self.settings) {
                    (Some(vault), settings) => templates::open_daily(vault, settings, dt),
                    _ => Err("Open a vault first".to_owned()),
                };
                match result {
                    Ok((rel, created)) => {
                        self.toast_ok(
                            time,
                            if created {
                                format!("Created daily note {}", rel.display())
                            } else {
                                format!("Opened daily note {}", rel.display())
                            },
                        );
                        let mut one = vec![Action::OpenPath { rel, new_tab: false }];
                        self.process_actions(ctx, &mut one);
                    }
                    Err(e) => self.toast_error(time, e),
                }
            }
            Action::RandomNote => {
                let rels: Vec<PathBuf> = self
                    .vault
                    .as_ref()
                    .map(|v| v.notes.keys().cloned().collect())
                    .unwrap_or_default();
                if rels.is_empty() {
                    self.toast_error(time, "The vault has no notes yet");
                    return;
                }
                let nanos = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.subsec_nanos() as usize)
                    .unwrap_or(0);
                let rel = rels[nanos % rels.len()].clone();
                let mut one = vec![Action::OpenPath { rel, new_tab: false }];
                self.process_actions(ctx, &mut one);
            }
            Action::TogglePlugin(id) => {
                let current = self.settings.plugin_enabled(&id);
                self.settings.set_plugin(&id, !current);
                self.settings_dirty = true;
                self.toast_ok(time, format!("Plugin “{id}” {}", if current { "disabled" } else { "enabled" }));
            }
            Action::SetTheme(theme) => {
                self.settings.appearance.theme = theme;
                self.settings_dirty = true;
            }
            Action::OpenSnapshots => {
                let Some(rel) = self.workspace.active_note_rel() else {
                    self.toast_error(time, "Open a note to view its versions");
                    return;
                };
                let list = self
                    .vault
                    .as_ref()
                    .map(|v| v.snapshots(&rel))
                    .unwrap_or_default();
                let selected = list.first().map(|s| s.id.clone());
                let preview = selected
                    .as_ref()
                    .and_then(|id| self.vault.as_ref().and_then(|v| v.snapshot_content(&rel, id)));
                self.modal = Modal::Snapshots(SnapshotUi {
                    rel,
                    list,
                    selected,
                    preview,
                });
            }
            Action::SelectSnapshot { id } => {
                if let Modal::Snapshots(ui) = &mut self.modal {
                    ui.selected = Some(id.clone());
                    ui.preview = self
                        .vault
                        .as_ref()
                        .and_then(|v| v.snapshot_content(&ui.rel, &id));
                }
            }
            Action::RestoreSnapshot { rel, id } => {
                let result = self
                    .vault
                    .as_mut()
                    .ok_or_else(|| "vault closed".to_owned())
                    .and_then(|v| v.restore_snapshot(&rel, &id));
                match result {
                    Ok(()) => {
                        self.reload_note_tab_from_disk(&rel);
                        self.refresh_snapshot_modal(&rel);
                        self.toast_ok(time, format!("Restored {}", rel.display()));
                    }
                    Err(e) => self.toast_error(time, e),
                }
            }
            Action::DeleteSnapshot { rel, id } => {
                let ok = self
                    .vault
                    .as_ref()
                    .map(|v| v.delete_snapshot(&rel, &id))
                    .unwrap_or(false);
                if ok {
                    self.refresh_snapshot_modal(&rel);
                    self.toast_ok(time, "Snapshot deleted");
                } else {
                    self.toast_error(time, "Snapshot could not be deleted");
                }
            }
            Action::LoadWorkspace(name) => {
                let Some(saved) = self.named_workspaces.get(&name).cloned() else {
                    self.toast_error(time, format!("Workspace “{name}” not found"));
                    return;
                };
                if self.flush_edits().is_none() { return; }
                let Some(vault) = self.vault.as_ref() else { return };
                let (ws, ui) = Workspace::from_saved(&saved, vault, &self.settings);
                self.workspace = ws;
                self.ui = ui;
                self.left_mode = LeftMode::from_str(&self.ui.left_mode);
                self.modal = Modal::None;
                self.workspace.dirty = true;
                self.toast_ok(time, format!("Loaded workspace “{name}”"));
                self.update_title(ctx);
            }
            Action::SaveWorkspace(name) => {
                let name = name.trim().to_owned();
                if name.is_empty() {
                    self.toast_error(time, "Workspace name is required");
                    return;
                }
                let saved = self.workspace.to_saved(&self.ui);
                self.named_workspaces.insert(name.clone(), saved);
                if let Some(vault) = &self.vault {
                    if let Err(e) = workspace::save_named_workspaces(vault, &self.named_workspaces) {
                        self.toast_error(time, e);
                        return;
                    }
                }
                self.toast_ok(time, format!("Saved workspace “{name}”"));
            }
            Action::DeleteWorkspace(name) => {
                self.named_workspaces.remove(&name);
                if let Some(vault) = &self.vault {
                    let _ = workspace::save_named_workspaces(vault, &self.named_workspaces);
                }
                self.toast_ok(time, format!("Deleted workspace “{name}”"));
            }
            Action::QuickStart(path) => {
                match prepare_personal_vault(&path) {
                    Ok(()) => { self.open_vault(ctx, &path); }
                    Err(e) => self.toast_error(time, format!("Cannot start in {}: {e}", path.display())),
                }
            }
            Action::OpenVault(path) => {
                self.modal = Modal::None;
                self.open_vault(ctx, &path);
            }
            Action::CreateVault { parent, name } => {
                let name = util::sanitize_file_name(&name);
                let dir = parent.join(&name);
                if let Err(e) = std::fs::create_dir_all(&dir) {
                    self.toast_error(time, format!("Cannot create vault folder: {e}"));
                    return;
                }
                self.modal = Modal::None;
                self.open_vault(ctx, &dir);
            }
            Action::CloseVault => {
                if !self.persist_session() { return; }
                self.global.last_vault = None;
                settings::save_global(&self.global);
                self.vault = None;
                self.watcher = None;
                self.workspace = Workspace::new();
                self.settings = Settings::default();
                apply_welcome_defaults(&mut self.settings, &self.global);
                self.bookmarks.clear();
                self.named_workspaces.clear();
                self.file_tree_state.clear();
                self.selected_file = None;
                self.unlinked_cache = None;
                self.hover_preview = HoverPreviewState::default();
                self.hover_preview_doc = None;
                self.modal = Modal::None;
                self.apply_settings(ctx);
                self.update_title(ctx);
                self.toast_ok(time, "Vault closed");
            }
            Action::RefreshVault => {
                if let Some(vault) = &mut self.vault {
                    vault.rescan();
                    let stats = vault.stats();
                    self.unlinked_cache = None;
                    self.toast_ok(time, format!("Vault refreshed: {} notes, {} files", stats.notes, stats.files));
                }
            }
            Action::CopyPath(path) => {
                let text = self
                    .vault
                    .as_ref()
                    .map(|v| v.abs(&path).display().to_string())
                    .unwrap_or_else(|| path.display().to_string());
                ctx.copy_text(text.clone());
                self.toast_ok(time, format!("Copied path: {text}"));
            }
            Action::RevealPath(path) => {
                let target = self
                    .vault
                    .as_ref()
                    .map(|v| {
                        let abs = v.abs(&path);
                        if abs.is_dir() { abs } else { abs.parent().map(|p| p.to_path_buf()).unwrap_or(abs) }
                    })
                    .unwrap_or(path);
                if let Err(e) = open::that(&target) {
                    self.toast_error(time, format!("Cannot open file manager: {e}"));
                }
            }
            Action::OpenExternally(path) => {
                if let Some(vault) = &self.vault {
                    let abs = vault.abs(&path);
                    if let Err(e) = open::that(&abs) {
                        self.toast_error(time, format!("Cannot open {}: {e}", abs.display()));
                    }
                }
            }
            Action::OpenFind { replace } => {
                if let Some(note) = self.workspace.active_note_mut() {
                    note.find.open = true;
                    note.find.replace_mode = replace;
                    note.find.focus_query = true;
                    note.find.dirty = true;
                }
            }
            Action::NextMatch(delta) => {
                if let Some(note) = self.workspace.active_note_mut() {
                    if note.find.dirty {
                        editor::recompute_find(&note.content, &mut note.find);
                    }
                    editor::find_step(note, delta as isize);
                }
            }
            Action::ReplaceCurrent => {
                if let Some(note) = self.workspace.active_note_mut() {
                    editor::replace_current(note);
                }
            }
            Action::ReplaceAll => {
                if let Some(note) = self.workspace.active_note_mut() {
                    editor::replace_all(note);
                }
            }
            Action::Quit => {
                self.closing = true;
            }
        }
    }

    // -----------------------------------------------------------------------
    // Action helpers
    // -----------------------------------------------------------------------

    fn open_note_new_tab(&mut self, rel: &Path) {
        let rel = util::clean_rel(rel);
        let Some(content) = self.vault.as_ref().and_then(|v| v.read_text(&rel).ok()) else {
            return;
        };
        let pane_id = self.workspace.active_pane;
        let tab_id = self.workspace.alloc_id();
        let tab = workspace::Tab::new(
            tab_id,
            TabKind::Note(workspace::NoteTabState::new(rel.clone(), content)),
        );
        if let Some(pane) = self.workspace.pane_mut(pane_id) {
            pane.push_tab(tab, true);
            pane.history_push(rel.clone());
            self.workspace.dirty = true;
        }
    }

    pub fn save_active_note(&mut self) {
        let time = self.last_time;
        let Some(note) = self.workspace.active_note_mut() else { return };
        if !note.dirty {
            return;
        }
        let rel = note.rel.clone();
        let content = note.content.clone();
        if let Some(vault) = self.vault.as_mut() {
            match vault.write_note(&rel, &content) {
                Ok(()) => {
                    if let Some(note) = self.workspace.active_note_mut() {
                        note.saved = content;
                        note.dirty = false;
                        note.last_saved_secs = time;
                    }
                }
                Err(e) => {
                    self.toast_error(time, e);
                }
            }
        }
    }

    pub fn save_note_by_rel(&mut self, rel: &Path) -> bool {
        let time = self.last_time;
        let mut saved = false;
        let mut error = None;
        let mut pane_list = self.workspace.iter_panes_mut();
        for pane in pane_list.iter_mut() {
            for tab in pane.tabs.iter_mut() {
                if let TabKind::Note(note) = &mut tab.kind {
                    if note.rel == rel && note.dirty {
                        match self.vault.as_mut() {
                            Some(vault) => match vault.write_note(&note.rel, &note.content) {
                                Ok(()) => {
                                    note.saved = note.content.clone();
                                    note.dirty = false;
                                    note.last_saved_secs = time;
                                    saved = true;
                                }
                                Err(e) => error = Some(e),
                            },
                            None => {}
                        }
                    }
                }
            }
        }
        if let Some(e) = error {
            self.toast_error(time, e);
        }
        saved
    }

    pub fn save_canvas_by_rel(&mut self, rel: &Path) {
        let time = self.last_time;
        let Some(vault) = self.vault.as_ref() else { return };
        let mut error = None;
        for pane in self.workspace.iter_panes_mut() {
            for tab in &mut pane.tabs {
                if let TabKind::Canvas(c) = &mut tab.kind {
                    if c.rel == rel && c.dirty {
                        match canvas::save_canvas(vault, &c.rel, &c.doc) {
                            Ok(()) => {
                                c.dirty = false;
                                c.saved_json = serde_json::to_string(&c.doc).unwrap_or_default();
                                c.last_save_secs = time;
                            }
                            Err(e) => {
                                c.last_edit_secs = time; // Back off rather than retrying every frame.
                                error = Some(e);
                            }
                        }
                    }
                }
            }
        }
        if let Some(e) = error {
            self.toast_error(time, e);
        }
    }

    pub fn save_dirty_canvases(&mut self, time: f64) {
        let dirty: Vec<PathBuf> = self
            .workspace
            .iter_panes()
            .iter()
            .flat_map(|p| p.tabs.iter())
            .filter_map(|t| match &t.kind {
                TabKind::Canvas(c) if c.dirty && time - c.last_edit_secs > 0.7 => Some(c.rel.clone()),
                _ => None,
            })
            .collect();
        for rel in dirty {
            self.save_canvas_by_rel(&rel);
        }
    }

    pub fn save_all(&mut self, time: f64) {
        if let Some(saved) = self.flush_edits() {
            self.toast_ok(time, if saved > 0 { format!("Saved {saved} file(s)") } else { "Everything is already saved".to_owned() });
        }
    }

    fn close_tab_internal(&mut self, pane: u64, idx: usize) {
        // Save unsaved note/canvas buffers before closing so nothing is lost.
        let save_target = self
            .workspace
            .pane(pane)
            .and_then(|p| p.tabs.get(idx))
            .map(|t| match &t.kind {
                TabKind::Note(n) if n.dirty => Some((true, n.rel.clone())),
                TabKind::Canvas(c) if c.dirty => Some((false, c.rel.clone())),
                _ => None,
            })
            .flatten();
        if let Some((is_note, rel)) = save_target {
            if is_note {
                self.save_note_by_rel(&rel);
            } else {
                self.save_canvas_by_rel(&rel);
            }
        }
        if !self.workspace.pane(pane).and_then(|p| p.tabs.get(idx)).is_some_and(|t| t.kind.is_dirty()) {
            self.workspace.close_tab(pane, idx);
        }
    }

    fn reload_note_tab_from_disk(&mut self, rel: &Path) {
        let content = self.vault.as_ref().and_then(|v| v.read_text(rel).ok());
        if let Some(content) = content {
            for pane in self.workspace.iter_panes_mut() {
                for tab in pane.tabs.iter_mut() {
                    if let TabKind::Note(note) = &mut tab.kind {
                        if note.rel == rel {
                            note.content = content.clone();
                            note.saved = content.clone();
                            note.dirty = false;
                            note.word_count = util::word_count(&note.content);
                            note.pending_jump = None;
                            note.ui.pending_select = None;
                        }
                    }
                }
            }
        }
    }

    fn refresh_snapshot_modal(&mut self, rel: &Path) {
        let list = self
            .vault
            .as_ref()
            .map(|v| v.snapshots(rel))
            .unwrap_or_default();
        if let Modal::Snapshots(ui) = &mut self.modal {
            ui.list = list;
            if ui.selected.as_ref().map(|id| ui.list.iter().all(|s| &s.id != id)).unwrap_or(false) {
                ui.selected = None;
                ui.preview = None;
            }
        }
    }

    fn delete_execute(&mut self, path: &Path, to_trash: bool, time: f64) {
        let result = self
            .vault
            .as_mut()
            .ok_or_else(|| "vault closed".to_owned())
            .and_then(|v| v.delete_path(path, to_trash));
        match result {
            Ok(()) => {
                // Close tabs for the deleted path (or anything under it).
                for pane in self.workspace.iter_panes_mut() {
                    pane.tabs.retain(|tab| match tab.kind.path() {
                        Some(p) => !(p == path || p.starts_with(path)),
                        None => true,
                    });
                    if pane.active >= pane.tabs.len() {
                        pane.active = pane.tabs.len().saturating_sub(1);
                    }
                }
                self.workspace.ensure_active_valid();
                // Drop bookmarks pointing into the deleted path.
                let before = self.bookmarks.len();
                self.bookmarks.retain(|b| match &b.kind {
                    BookmarkKind::Note { path: p } | BookmarkKind::Canvas { path: p } => {
                        !(p == path || p.starts_with(path))
                    }
                    BookmarkKind::Heading { path: p, .. } => !(p == path || p.starts_with(path)),
                    BookmarkKind::Search { .. } => true,
                });
                if self.bookmarks.len() != before {
                    if let Some(vault) = &self.vault {
                        workspace::save_bookmarks(vault, &self.bookmarks);
                    }
                }
                self.unlinked_cache = None;
                self.toast_ok(
                    time,
                    if to_trash {
                        format!("Moved {} to trash", path.display())
                    } else {
                        format!("Deleted {}", path.display())
                    },
                );
                self.update_title_ctx_dummy();
            }
            Err(e) => self.toast_error(time, e),
        }
    }

    fn update_title_ctx_dummy(&mut self) {
        // The real title refresh happens on the next frame's top bar.
    }

    fn submit_prompt(&mut self, ctx: &egui::Context, state: PromptState, time: f64) {
        let fail = |app: &mut Self, msg: String, mut state: PromptState| {
            state.error = Some(msg);
            state.focus = true;
            app.modal = Modal::Prompt(state);
        };
        let value = state.value.trim().to_owned();
        match &state.kind {
            PromptKind::NewNote { folder } => {
                if value.is_empty() {
                    fail(self, "A note name is required".to_owned(), state);
                    return;
                }
                let folder = folder.clone();
                let result = self
                    .vault
                    .as_mut()
                    .ok_or_else(|| "vault closed".to_owned())
                    .and_then(|v| v.create_note(&folder, &value, ""));
                match result {
                    Ok(rel) => {
                        self.modal = Modal::None;
                        self.selected_file = Some(rel.clone());
                        let mut one = vec![Action::OpenPath { rel, new_tab: false }];
                        self.process_actions(ctx, &mut one);
                    }
                    Err(e) => fail(self, e, state),
                }
            }
            PromptKind::NewFolder { parent } => {
                if value.is_empty() {
                    fail(self, "A folder name is required".to_owned(), state);
                    return;
                }
                let parent = parent.clone();
                let result = self
                    .vault
                    .as_mut()
                    .ok_or_else(|| "vault closed".to_owned())
                    .and_then(|v| v.create_folder(&parent, &value));
                match result {
                    Ok(rel) => {
                        self.modal = Modal::None;
                        self.file_tree_state.remove(&parent);
                        self.toast_ok(time, format!("Created folder {}", rel.display()));
                    }
                    Err(e) => fail(self, e, state),
                }
            }
            PromptKind::NewCanvas { folder } => {
                if value.is_empty() {
                    fail(self, "A canvas name is required".to_owned(), state);
                    return;
                }
                let folder = folder.clone();
                let file_name = util::sanitize_file_name(&value);
                let file_name = if file_name.to_lowercase().ends_with(".canvas") {
                    file_name
                } else {
                    format!("{file_name}.canvas")
                };
                let result: Result<PathBuf, String> = match self.vault.as_mut() {
                    Some(vault) => {
                        let rel = vault.unique_child(&folder, &file_name);
                        vault
                            .write_bytes(&rel, b"{\n  \"nodes\": [],\n  \"edges\": []\n}\n")
                            .map(|()| rel)
                    }
                    None => Err("vault closed".to_owned()),
                };
                match result {
                    Ok(rel) => {
                        self.modal = Modal::None;
                        let mut one = vec![Action::OpenPath { rel, new_tab: false }];
                        self.process_actions(ctx, &mut one);
                    }
                    Err(e) => fail(self, e, state),
                }
            }
            PromptKind::Rename { path } => {
                if value.is_empty() {
                    fail(self, "A new name is required".to_owned(), state);
                    return;
                }
                let old = path.clone();
                let sanitized = util::sanitize_file_name(&value);
                let new_name = if util::is_markdown(&old) {
                    util::ensure_md(&sanitized)
                } else if Path::new(&sanitized).extension().is_some() {
                    sanitized
                } else {
                    let ext = old.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
                    format!("{sanitized}{ext}")
                };
                let parent = old.parent().unwrap_or(Path::new("")).to_path_buf();
                let new = parent.join(&new_name);
                if new == old {
                    self.modal = Modal::None;
                    return;
                }
                let update_links = self.settings.files.always_update_links;
                let result = self
                    .vault
                    .as_mut()
                    .ok_or_else(|| "vault closed".to_owned())
                    .and_then(|v| v.rename_path(&old, &new, update_links));
                match result {
                    Ok(()) => {
                        self.rewrite_open_paths_after_rename(&old, &new);
                        self.modal = Modal::None;
                        self.toast_ok(time, format!("Renamed to {}", new.display()));
                    }
                    Err(e) => fail(self, e, state),
                }
            }
            PromptKind::NewVault { parent } => {
                if value.is_empty() {
                    fail(self, "A vault name is required".to_owned(), state);
                    return;
                }
                let parent = parent.clone();
                self.modal = Modal::None;
                let mut one = vec![Action::CreateVault { parent, name: value }];
                self.process_actions(ctx, &mut one);
            }
            PromptKind::NewWorkspace => {
                if value.is_empty() {
                    fail(self, "A workspace name is required".to_owned(), state);
                    return;
                }
                let saved = self.workspace.to_saved(&self.ui);
                self.named_workspaces.insert(value.clone(), saved);
                if let Some(vault) = &self.vault {
                    let _ = workspace::save_named_workspaces(vault, &self.named_workspaces);
                }
                self.workspace_name_input.clear();
                self.modal = Modal::Workspaces;
                self.toast_ok(time, format!("Saved workspace “{value}”"));
            }
        }
    }

    fn submit_folder_picker(&mut self, ctx: &egui::Context, state: FolderPickerState, time: f64) {
        if !state.path.is_dir() {
            let mut st = state;
            st.error = Some("That folder does not exist".to_owned());
            self.modal = Modal::FolderPicker(st);
            return;
        }
        let path = state.path;
        match state.purpose {
            FolderPurpose::OpenVault => {
                self.modal = Modal::None;
                if !self.open_vault(ctx, &path) {
                    // open_vault already toasted the error.
                }
            }
            FolderPurpose::CreateVaultParent => {
                self.modal = Modal::Prompt(PromptState {
                    kind: PromptKind::NewVault { parent: path },
                    title: "New vault".to_owned(),
                    hint: "Vault name".to_owned(),
                    value: String::new(),
                    error: None,
                    focus: true,
                });
            }
            FolderPurpose::ExportDir => {
                if let Modal::Export(ui) = &mut self.modal {
                    ui.out_dir = path.display().to_string();
                    ui.message = None;
                } else {
                    self.modal = Modal::Export(ExportUi {
                        scope: ExportScope::Vault,
                        out_dir: path.display().to_string(),
                        message: None,
                        error: false,
                    });
                }
                let _ = time;
            }
        }
    }

    fn set_export_result(&mut self, msg: String, error: bool) {
        if let Modal::Export(ui) = &mut self.modal {
            ui.message = Some(msg);
            ui.error = error;
        }
    }

    fn rewrite_open_paths_after_rename(&mut self, old: &Path, new: &Path) {
        let remap = |p: &PathBuf| -> PathBuf {
            if p == old {
                new.to_path_buf()
            } else if let Ok(rest) = p.strip_prefix(old) {
                new.join(rest)
            } else {
                p.clone()
            }
        };
        for pane in self.workspace.iter_panes_mut() {
            for tab in pane.tabs.iter_mut() {
                match &mut tab.kind {
                    TabKind::Note(n) => n.rel = remap(&n.rel),
                    TabKind::Canvas(c) => c.rel = remap(&c.rel),
                    TabKind::Asset(a) => a.rel = remap(&a.rel),
                    TabKind::Graph(_) => {}
                }
            }
        }
        for b in self.bookmarks.iter_mut() {
            match &mut b.kind {
                BookmarkKind::Note { path } | BookmarkKind::Canvas { path } => *path = remap(path),
                BookmarkKind::Heading { path, .. } => *path = remap(path),
                BookmarkKind::Search { .. } => {}
            }
        }
        if let Some(sel) = &self.selected_file {
            self.selected_file = Some(remap(sel));
        }
        self.unlinked_cache = None;
        if let Some(vault) = &self.vault {
            workspace::save_bookmarks(vault, &self.bookmarks);
        }
        self.update_title_ctx_dummy();
    }

    /// Used by the editor after reading-view link clicks (app_ui.rs).
    pub fn open_link_target(&mut self, ctx: &egui::Context, target: LinkTarget, new_tab: bool) {
        match target {
            LinkTarget::Url(url) => {
                if let Err(e) = open::that(&url) {
                    let t = self.last_time;
                    self.toast_error(t, format!("Cannot open URL: {e}"));
                }
            }
            LinkTarget::Tag(tag) => {
                self.search.query = format!("tag:#{tag}");
                self.search.dirty = true;
                self.search.focus = true;
                self.search.typed_at = self.last_time - 1.0;
                self.left_mode = LeftMode::Search;
                self.ui.left_visible = true;
                self.ui.left_mode = "search".to_owned();
                self.workspace.dirty = true;
            }
            LinkTarget::Wiki { target, .. } => {
                let rel = PathBuf::from(&target);
                let mut one = vec![Action::OpenPath { rel, new_tab }];
                self.process_actions(ctx, &mut one);
            }
        }
    }

    pub fn workspace_title_for(&self, pane: u64, idx: usize) -> Option<(String, Icon, bool, bool)> {
        let pane = self.workspace.pane(pane)?;
        let tab = pane.tabs.get(idx)?;
        let dirty = tab.kind.note().map(|n| n.dirty).unwrap_or(false)
            || tab.kind.canvas().map(|c| c.dirty).unwrap_or(false);
        Some((tab.kind.title(), tab.kind.icon(), dirty, tab.pinned))
    }
}

// Only seed a folder created by this click, never an existing collection.
fn prepare_personal_vault(path: &Path) -> std::io::Result<()> {
    use std::fs;
    use std::io::Write;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    match fs::create_dir(path) {
        Ok(()) => fs::File::create_new(path.join("Welcome.md"))?
            .write_all(include_bytes!("../assets/Welcome.md")),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && path.is_dir() => Ok(()),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod startup_tests {
    use super::*;

    #[test]
    fn quick_start_never_replaces_notes_or_recreates_deleted_guide() {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join("Documents/Ruby Notes");
        let guide = path.join("Welcome.md");
        prepare_personal_vault(&path).unwrap();
        assert!(guide.is_file());
        std::fs::write(&guide, "My notes").unwrap();
        prepare_personal_vault(&path).unwrap();
        assert_eq!(std::fs::read_to_string(&guide).unwrap(), "My notes");
        std::fs::remove_file(&guide).unwrap();
        prepare_personal_vault(&path).unwrap();
        assert!(!guide.exists());
    }
}
