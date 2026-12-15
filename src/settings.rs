//! Per-vault settings (stored in `<vault>/.ruby-notes/config.json`), global
//! app config (recent vaults) and the list of built-in core plugins.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::theme::ThemeKind;
use crate::vault::{ObsidianCompat, Vault};

pub const CONFIG_FILE: &str = "config.json";
pub const GLOBAL_APP_DIR: &str = "ruby-notes";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NewFileLocation {
    #[default]
    Root,
    Folder,
    SameFolder,
}

impl NewFileLocation {
    pub const ALL: [NewFileLocation; 3] = [
        NewFileLocation::Root,
        NewFileLocation::Folder,
        NewFileLocation::SameFolder,
    ];
    pub fn label(self) -> &'static str {
        match self {
            NewFileLocation::Root => "Vault root",
            NewFileLocation::Folder => "In the folder specified below",
            NewFileLocation::SameFolder => "Same folder as current file",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum EditorMode {
    Source,
    #[default]
    Live,
    Reading,
}

impl EditorMode {
    pub fn label(self) -> &'static str {
        match self {
            EditorMode::Source => "Source",
            EditorMode::Live => "Live Preview",
            EditorMode::Reading => "Reading",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct EditorSettings {
    pub mode: EditorMode,
    pub font_size: f32,
    pub font: crate::theme::NoteFont,
    pub line_numbers: bool,
    pub auto_save_ms: u64,
    pub readable_line_length: bool,
    pub show_inline_title: bool,
    pub brackets_auto_close: bool,
    pub wikilink_autocomplete: bool,
    pub indent_size: usize,
}

impl Default for EditorSettings {
    fn default() -> Self {
        Self {
            mode: EditorMode::Live,
            font_size: 15.0,
            font: crate::theme::NoteFont::default(),
            line_numbers: true,
            auto_save_ms: 1500,
            readable_line_length: true,
            show_inline_title: true,
            brackets_auto_close: true,
            wikilink_autocomplete: true,
            indent_size: 2,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct FilesSettings {
    pub new_file_location: NewFileLocation,
    pub new_file_folder: String,
    pub attachment_folder: String,
    pub confirm_delete: bool,
    pub always_update_links: bool,
    pub use_markdown_links: bool,
    pub show_all_extensions: bool,
    pub default_open_in_new_tab: bool,
}

impl Default for FilesSettings {
    fn default() -> Self {
        Self {
            new_file_location: NewFileLocation::Root,
            new_file_folder: String::new(),
            attachment_folder: String::new(),
            confirm_delete: true,
            always_update_links: true,
            use_markdown_links: false,
            show_all_extensions: false,
            default_open_in_new_tab: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceSettings {
    pub theme: ThemeKind,
    /// 0..100: strength of the dithered pixel grain and texture.
    pub dither: u8,
    pub animations: bool,
    pub pixel_ui: bool,
    pub show_banner: bool,
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        Self {
            theme: ThemeKind::Ember,
            dither: 70,
            animations: true,
            pixel_ui: true,
            show_banner: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct DailySettings {
    pub folder: String,
    pub format: String,
    pub template: String,
}

impl Default for DailySettings {
    fn default() -> Self {
        Self {
            folder: String::new(),
            format: "YYYY-MM-DD".to_owned(),
            template: String::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct TemplateSettings {
    pub folder: String,
    pub date_format: String,
    pub time_format: String,
}

impl Default for TemplateSettings {
    fn default() -> Self {
        Self {
            folder: "templates".to_owned(),
            date_format: "YYYY-MM-DD".to_owned(),
            time_format: "HH:mm".to_owned(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct GraphSettings {
    pub show_orphans: bool,
    pub show_arrows: bool,
    pub show_attachments: bool,
    pub local_depth: u32,
    pub link_force: f32,
    pub repel_force: f32,
    pub center_force: f32,
    pub node_size: f32,
}

impl Default for GraphSettings {
    fn default() -> Self {
        Self {
            show_orphans: true,
            show_arrows: true,
            show_attachments: false,
            local_depth: 2,
            link_force: 0.9,
            repel_force: 0.9,
            center_force: 0.35,
            node_size: 1.0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct CanvasSettings {
    pub snap_to_grid: bool,
    pub show_grid: bool,
    pub snap_size: f32,
    pub show_arrows: bool,
}

impl Default for CanvasSettings {
    fn default() -> Self {
        Self {
            snap_to_grid: false,
            show_grid: true,
            snap_size: 20.0,
            show_arrows: true,
        }
    }
}

pub const CORE_PLUGINS: &[(&str, &str, &str)] = &[
    ("file-explorer", "Files", "Browse every note and attachment in the vault."),
    ("search", "Search", "Full-text search with path:, file:, tag:, regex and operators."),
    ("quick-switcher", "Quick switcher", "Jump to or create a note by typing its name (Ctrl+O)."),
    ("command-palette", "Command palette", "Run any command from the keyboard (Ctrl+P)."),
    ("graph", "Graph view", "Interactive force-directed view of all notes and links."),
    ("backlinks", "Backlinks", "Linked mentions and unlinked mentions of the current note."),
    ("outline", "Outline", "Table of contents of the current note."),
    ("tags", "Tags", "All tags in the vault with counts."),
    ("bookmarks", "Bookmarks", "Pin notes, headings and searches for quick access."),
    ("canvas", "Canvas", "Infinite visual canvas of text cards, notes, links and groups."),
    ("daily-notes", "Daily notes", "Open or create today's note from a template."),
    ("templates", "Templates", "Insert reusable notes with date and title variables."),
    ("properties", "Properties", "View and edit YAML frontmatter as structured fields."),
    ("file-recovery", "File recovery", "Snapshots of every saved version, restorable in one click."),
    ("workspaces", "Workspaces", "Save and restore named window layouts."),
    ("random-note", "Random note", "Open a random note from the vault."),
    ("word-count", "Word count", "Words, characters and reading time in the status bar."),
    ("hover-preview", "Page preview", "Preview a linked note by hovering its link."),
    ("note-composer", "Note composer", "Extract or merge note content."),
    ("outgoing-links", "Outgoing links", "Links leaving the current note, with resolved state."),
];

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Settings {
    pub editor: EditorSettings,
    pub files: FilesSettings,
    pub appearance: AppearanceSettings,
    pub daily: DailySettings,
    pub templates: TemplateSettings,
    pub graph: GraphSettings,
    pub canvas: CanvasSettings,
    pub core_plugins: BTreeMap<String, bool>,
    pub imported_obsidian: bool,
}

impl Settings {
    pub fn load(vault: &Vault) -> Self {
        let path = vault.config_file(CONFIG_FILE);
        let mut settings: Settings = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        settings.ensure_plugin_defaults();
        if !settings.imported_obsidian {
            let compat = vault.obsidian_compat();
            if compat.found {
                settings.apply_obsidian(&compat);
                settings.imported_obsidian = true;
                let _ = settings.save(vault);
            }
        }
        settings
    }

    pub fn ensure_plugin_defaults(&mut self) {
        for (id, _, _) in CORE_PLUGINS {
            self.core_plugins.entry((*id).to_owned()).or_insert(true);
        }
    }

    pub fn plugin_enabled(&self, id: &str) -> bool {
        self.core_plugins.get(id).copied().unwrap_or(true)
    }

    pub fn set_plugin(&mut self, id: &str, on: bool) {
        self.core_plugins.insert(id.to_owned(), on);
    }

    pub fn apply_obsidian(&mut self, c: &ObsidianCompat) {
        if let Some(folder) = &c.attachment_folder {
            let f = folder.trim();
            self.files.attachment_folder = if f == "./" || f == "/" {
                String::new()
            } else {
                f.trim_start_matches("./").trim_end_matches('/').to_owned()
            };
        }
        if let Some(loc) = &c.new_file_location {
            self.files.new_file_location = match loc.as_str() {
                "folder" => NewFileLocation::Folder,
                "current" => NewFileLocation::SameFolder,
                _ => NewFileLocation::Root,
            };
        }
        if let Some(folder) = &c.new_file_folder {
            self.files.new_file_folder = folder.clone();
        }
        if let Some(v) = c.always_update_links {
            self.files.always_update_links = v;
        }
        if let Some(v) = c.use_markdown_links {
            self.files.use_markdown_links = v;
        }
        if let Some(v) = c.show_unsupported_files {
            self.files.show_all_extensions = v;
        }
        if let Some(folder) = &c.daily_folder {
            self.daily.folder = folder.clone();
        }
        if let Some(fmt) = &c.daily_format {
            if !fmt.trim().is_empty() {
                self.daily.format = fmt.clone();
            }
        }
        if let Some(tpl) = &c.daily_template {
            self.daily.template = tpl.clone();
        }
        if let Some(folder) = &c.template_folder {
            self.templates.folder = folder.clone();
        }
    }

    pub fn save(&self, vault: &Vault) -> Result<(), String> {
        let path = vault.config_file(CONFIG_FILE);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(&path, json).map_err(|e| format!("cannot save settings: {e}"))
    }

    /// Folder (vault-relative) for a new note, given the current note path.
    pub fn new_note_folder(&self, current: Option<&Path>) -> PathBuf {
        match self.files.new_file_location {
            NewFileLocation::Root => PathBuf::new(),
            NewFileLocation::Folder => {
                let f = self.files.new_file_folder.trim().trim_matches('/');
                if f.is_empty() {
                    PathBuf::new()
                } else {
                    PathBuf::from(f)
                }
            }
            NewFileLocation::SameFolder => current
                .and_then(|p| p.parent())
                .map(|p| p.to_path_buf())
                .unwrap_or_default(),
        }
    }

    pub fn attachment_folder_rel(&self, current: Option<&Path>) -> PathBuf {
        let f = self.files.attachment_folder.trim().trim_matches('/');
        if f.is_empty() {
            current
                .and_then(|p| p.parent())
                .map(|p| p.to_path_buf())
                .unwrap_or_default()
        } else {
            PathBuf::from(f)
        }
    }
}

// ---------------------------------------------------------------------------
// Global config (~/.config/ruby-notes/global.json)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowSize {
    pub width: f32,
    pub height: f32,
    pub maximized: bool,
}

impl Default for WindowSize {
    fn default() -> Self {
        Self {
            width: 1440.0,
            height: 900.0,
            maximized: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct GlobalConfig {
    pub recent_vaults: Vec<PathBuf>,
    pub last_vault: Option<PathBuf>,
    // Welcome screen preferences also seed newly created vaults.
    pub appearance: AppearanceSettings,
    pub note_font: crate::theme::NoteFont,
    pub note_size: Option<f32>,
    pub window: Option<WindowSize>,
}

pub fn global_dir() -> PathBuf {
    directories::BaseDirs::new()
        .map(|b| b.config_dir().join(GLOBAL_APP_DIR))
        .unwrap_or_else(|| PathBuf::from(".ruby-notes"))
}

pub fn load_global() -> GlobalConfig {
    let path = global_dir().join("global.json");
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save_global(config: &GlobalConfig) {
    let dir = global_dir();
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(json) = serde_json::to_string_pretty(config) {
        let _ = std::fs::write(dir.join("global.json"), json);
    }
}

pub fn push_recent(config: &mut GlobalConfig, vault: &Path) {
    let canonical = vault.canonicalize().unwrap_or_else(|_| vault.to_path_buf());
    config.recent_vaults.retain(|p| p != &canonical);
    config.recent_vaults.insert(0, canonical.clone());
    config.recent_vaults.truncate(12);
    config.last_vault = Some(canonical);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn obsidian_compat_is_imported() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".obsidian")).unwrap();
        std::fs::write(
            dir.path().join(".obsidian/app.json"),
            r#"{"attachmentFolderPath":"assets","newFileLocation":"folder","newFileFolderPath":"inbox","alwaysUpdateLinks":false,"useMarkdownLinks":true}"#,
        )
        .unwrap();
        std::fs::write(
            dir.path().join(".obsidian/daily-notes.json"),
            r#"{"folder":"journal","format":"YYYY/MM/DD","template":"daily"}"#,
        )
        .unwrap();
        std::fs::write(dir.path().join(".obsidian/templates.json"), r#"{"folder":"tpl"}"#).unwrap();
        let vault = Vault::open(dir.path()).unwrap();
        let settings = Settings::load(&vault);
        assert!(settings.imported_obsidian);
        assert_eq!(settings.files.attachment_folder, "assets");
        assert_eq!(settings.files.new_file_location, NewFileLocation::Folder);
        assert_eq!(settings.files.new_file_folder, "inbox");
        assert!(settings.files.use_markdown_links);
        assert!(!settings.files.always_update_links);
        assert_eq!(settings.daily.folder, "journal");
        assert_eq!(settings.daily.format, "YYYY/MM/DD");
        assert_eq!(settings.daily.template, "daily");
        assert_eq!(settings.templates.folder, "tpl");
    }

    #[test]
    fn new_note_folder_modes() {
        let mut s = Settings::default();
        s.files.new_file_location = NewFileLocation::Root;
        assert_eq!(s.new_note_folder(Some(Path::new("a/b.md"))), PathBuf::from(""));
        s.files.new_file_location = NewFileLocation::SameFolder;
        assert_eq!(s.new_note_folder(Some(Path::new("a/b.md"))), PathBuf::from("a"));
        s.files.new_file_location = NewFileLocation::Folder;
        s.files.new_file_folder = "inbox/".into();
        assert_eq!(s.new_note_folder(None), PathBuf::from("inbox"));
    }
}

#[cfg(test)]
mod appearance_tests {
    use super::*;
    use crate::theme::NoteFont;

    #[test]
    fn legacy_vault_keeps_settings_and_gets_monocraft() {
        let settings: Settings = serde_json::from_str(r#"{"appearance":{"theme":"crimson"},"editor":{"font_size":18.5}}"#).unwrap();
        assert_eq!(settings.editor.font, NoteFont::Monocraft);
        assert_eq!(settings.editor.font_size, 18.5);
        assert_eq!(settings.appearance.theme, ThemeKind::Crimson);
    }

    #[test]
    fn every_font_and_palette_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::open(dir.path()).unwrap();
        let mut settings = Settings::default();
        for theme in ThemeKind::ALL {
            for font in NoteFont::ALL {
                settings.editor.font = font;
                settings.appearance.theme = theme;
                settings.save(&vault).unwrap();
                let loaded = Settings::load(&vault);
                assert_eq!(loaded.editor.font, font);
                assert_eq!(loaded.appearance.theme, theme);
            }
        }
    }
}
