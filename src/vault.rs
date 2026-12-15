//! The observable vault engine: scans folders, indexes Markdown notes
//! (headings, tags, wiki links, aliases), resolves Obsidian links, keeps
//! backlinks and provides file operations with snapshots, trash and link
//! rewriting. The GUI, CLI and MCP server all share this one engine.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::markdown::{self, HeadingInfo, LinkUse};
use crate::util;

pub const CONFIG_DIR: &str = ".ruby-notes";
pub const DEFAULT_CONFIG: &str = ".obsidian";
const MAX_SNAPSHOTS_PER_NOTE: usize = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Markdown,
    Canvas,
    Image,
    Audio,
    Video,
    Pdf,
    Other,
}

impl FileKind {
    pub fn of(path: &Path) -> Self {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_lowercase())
            .unwrap_or_default();
        if util::is_markdown(path) {
            FileKind::Markdown
        } else if ext == "canvas" {
            FileKind::Canvas
        } else if markdown::IMAGE_EXTS.contains(&ext.as_str()) || ext == "svg" {
            FileKind::Image
        } else if markdown::AUDIO_EXTS.contains(&ext.as_str()) {
            FileKind::Audio
        } else if markdown::VIDEO_EXTS.contains(&ext.as_str()) {
            FileKind::Video
        } else if ext == "pdf" {
            FileKind::Pdf
        } else {
            FileKind::Other
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            FileKind::Markdown => "note",
            FileKind::Canvas => "canvas",
            FileKind::Image => "image",
            FileKind::Audio => "audio",
            FileKind::Video => "video",
            FileKind::Pdf => "pdf",
            FileKind::Other => "file",
        }
    }
}

#[derive(Clone, Debug)]
pub struct FileEntry {
    pub rel: PathBuf,
    pub name: String,
    pub kind: FileKind,
    pub size: u64,
    pub modified: SystemTime,
    pub is_dir: bool,
}

#[derive(Clone, Debug)]
pub struct NoteMeta {
    pub rel: PathBuf,
    pub stem: String,
    pub aliases: Vec<String>,
    pub cssclasses: Vec<String>,
    pub headings: Vec<HeadingInfo>,
    pub tags: Vec<String>,
    pub links: Vec<LinkUse>,
    pub words: usize,
    pub excerpt: String,
    pub modified: SystemTime,
    pub size: u64,
}

#[derive(Clone, Debug)]
pub struct Backlink {
    pub from: PathBuf,
    pub line: usize,
    pub context: String,
    pub link_label: String,
    pub embed: bool,
}

#[derive(Clone, Debug)]
pub struct Mention {
    pub from: PathBuf,
    pub line: usize,
    pub context: String,
}

#[derive(Clone, Debug)]
pub struct TagInfo {
    pub name: String,
    pub count: usize,
    pub notes: Vec<PathBuf>,
}

#[derive(Clone, Debug, Default)]
pub struct FolderNode {
    pub name: String,
    pub rel: PathBuf,
    pub dirs: BTreeMap<String, FolderNode>,
    pub files: Vec<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkResolution {
    Note(PathBuf),
    Asset(PathBuf),
    Unresolved,
}

impl LinkResolution {
    pub fn path(&self) -> Option<&Path> {
        match self {
            LinkResolution::Note(p) | LinkResolution::Asset(p) => Some(p),
            LinkResolution::Unresolved => None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct VaultStats {
    pub files: usize,
    pub notes: usize,
    pub words: usize,
    pub links: usize,
    pub unresolved: usize,
    pub tags: usize,
    pub orphans: usize,
    pub total_bytes: u64,
}

#[derive(Clone, Debug)]
pub struct SnapshotInfo {
    pub id: String,
    pub modified: SystemTime,
    pub size: u64,
    pub preview: String,
}

/// Obsidian `.obsidian/*.json` settings, read (never written) so an
/// existing vault keeps its habits when opened in Ruby Notes.
#[derive(Clone, Debug, Default)]
pub struct ObsidianCompat {
    pub found: bool,
    pub attachment_folder: Option<String>,
    pub new_file_location: Option<String>,
    pub new_file_folder: Option<String>,
    pub always_update_links: Option<bool>,
    pub use_markdown_links: Option<bool>,
    pub show_unsupported_files: Option<bool>,
    pub daily_folder: Option<String>,
    pub daily_format: Option<String>,
    pub daily_template: Option<String>,
    pub template_folder: Option<String>,
}

pub struct Vault {
    pub root: PathBuf,
    pub config_dir: PathBuf,
    pub entries: BTreeMap<PathBuf, FileEntry>,
    pub tree: FolderNode,
    pub notes: BTreeMap<PathBuf, NoteMeta>,
    pub by_stem: HashMap<String, Vec<PathBuf>>,
    pub by_rel_lower: HashMap<String, PathBuf>,
    pub by_rel_noext_lower: HashMap<String, PathBuf>,
    pub by_alias: HashMap<String, Vec<PathBuf>>,
    pub backlinks: HashMap<PathBuf, Vec<Backlink>>,
    pub tags: BTreeMap<String, TagInfo>,
    pub unresolved: HashMap<String, Vec<(PathBuf, usize)>>,
    /// Fingerprint (content hash) of every indexed note to skip re-parsing.
    note_hashes: HashMap<PathBuf, u64>,
}

impl Vault {
    pub fn open(root: &Path) -> Result<Self, String> {
        let root = root
            .canonicalize()
            .map_err(|e| format!("cannot open vault {}: {e}", root.display()))?;
        if !root.is_dir() {
            return Err(format!("{} is not a folder", root.display()));
        }
        let config_dir = root.join(CONFIG_DIR);
        for sub in ["", "snapshots", "trash"] {
            let dir = if sub.is_empty() {
                config_dir.clone()
            } else {
                config_dir.join(sub)
            };
            std::fs::create_dir_all(&dir)
                .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        }
        let mut vault = Vault {
            root,
            config_dir,
            entries: BTreeMap::new(),
            tree: FolderNode::default(),
            notes: BTreeMap::new(),
            by_stem: HashMap::new(),
            by_rel_lower: HashMap::new(),
            by_rel_noext_lower: HashMap::new(),
            by_alias: HashMap::new(),
            backlinks: HashMap::new(),
            tags: BTreeMap::new(),
            unresolved: HashMap::new(),
            note_hashes: HashMap::new(),
        };
        vault.rescan();
        Ok(vault)
    }

    pub fn config_file(&self, name: &str) -> PathBuf {
        self.config_dir.join(name)
    }

    pub fn abs(&self, rel: &Path) -> PathBuf {
        self.root.join(rel)
    }

    fn is_skipped_dir(name: &str) -> bool {
        name.starts_with('.') || name == "node_modules"
    }

    /// Walk the vault, parse changed Markdown files and rebuild every
    /// derived index. Returns the relative paths that were added, changed,
    /// or removed.
    pub fn rescan(&mut self) -> Vec<PathBuf> {
        let mut found: BTreeMap<PathBuf, FileEntry> = BTreeMap::new();
        let walker = walkdir::WalkDir::new(&self.root)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| {
                if e.depth() == 0 {
                    return true;
                }
                if e.file_type().is_dir() {
                    let name = e.file_name().to_string_lossy();
                    !Self::is_skipped_dir(&name)
                } else {
                    true
                }
            });
        for entry in walker.flatten() {
            if !entry.file_type().is_file() {
                continue;
            }
            let Ok(rel) = entry.path().strip_prefix(&self.root) else {
                continue;
            };
            let rel = util::clean_rel(rel);
            if rel.as_os_str().is_empty() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') && !name.eq_ignore_ascii_case(".gitkeep") {
                continue;
            }
            let meta = entry.metadata().ok();
            let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
            let modified = meta
                .as_ref()
                .and_then(|m| m.modified().ok())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            found.insert(
                rel.clone(),
                FileEntry {
                    rel,
                    name,
                    kind: FileKind::of(entry.path()),
                    size,
                    modified,
                    is_dir: false,
                },
            );
        }

        let mut changed: Vec<PathBuf> = Vec::new();
        // Removed entries.
        let removed: Vec<PathBuf> = self
            .entries
            .keys()
            .filter(|p| !found.contains_key(*p))
            .cloned()
            .collect();
        for rel in &removed {
            changed.push(rel.clone());
            self.notes.remove(rel);
            self.note_hashes.remove(rel);
        }
        // Added or modified files.
        let previous = self.entries.clone();
        for (rel, entry) in &found {
            let old = previous.get(rel);
            let meta_changed = old
                .map(|o| o.size != entry.size || o.modified != entry.modified)
                .unwrap_or(true);
            if entry.kind == FileKind::Markdown {
                if meta_changed || !self.notes.contains_key(rel) {
                    match std::fs::read(self.abs(rel)) {
                        Ok(bytes) => {
                            let content = String::from_utf8_lossy(&bytes);
                            let hash = content_hash(&content);
                            if self.note_hashes.get(rel).copied() != Some(hash)
                                || !self.notes.contains_key(rel)
                            {
                                let note = parse_note(rel, &content, entry.modified, entry.size);
                                self.notes.insert(rel.clone(), note);
                                self.note_hashes.insert(rel.clone(), hash);
                                changed.push(rel.clone());
                            }
                        }
                        Err(_) => {
                            self.notes.remove(rel);
                            self.note_hashes.remove(rel);
                        }
                    }
                }
            } else if meta_changed {
                changed.push(rel.clone());
            }
        }
        self.entries = found;
        self.rebuild_derived();
        changed.sort();
        changed.dedup();
        changed
    }

    /// Re-parse one note from `content` and rebuild derived maps without a
    /// full filesystem walk (used right after our own writes).
    pub fn reindex_note(&mut self, rel: &Path, content: &str) {
        let rel = util::clean_rel(rel);
        let abs = self.abs(&rel);
        let meta = std::fs::metadata(&abs).ok();
        let size = meta.as_ref().map(|m| m.len()).unwrap_or(content.len() as u64);
        let modified = meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .unwrap_or(SystemTime::now());
        let note = parse_note(&rel, content, modified, size);
        self.notes.insert(rel.clone(), note);
        self.note_hashes.insert(rel.clone(), content_hash(content));
        self.entries.insert(
            rel.clone(),
            FileEntry {
                name: rel.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
                rel: rel.clone(),
                kind: FileKind::Markdown,
                size,
                modified,
                is_dir: false,
            },
        );
        self.rebuild_derived();
    }

    fn rebuild_derived(&mut self) {
        // Folder tree.
        let mut tree = FolderNode {
            name: self
                .root
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "vault".to_owned()),
            rel: PathBuf::new(),
            dirs: BTreeMap::new(),
            files: Vec::new(),
        };
        for (rel, entry) in &self.entries {
            let mut node = &mut tree;
            let comps: Vec<String> = rel
                .iter()
                .map(|c| c.to_string_lossy().to_string())
                .collect();
            if comps.is_empty() {
                continue;
            }
            for comp in &comps[..comps.len() - 1] {
                let child_rel = node.rel.join(comp);
                node = node.dirs.entry(comp.clone()).or_insert_with(|| FolderNode {
                    name: comp.clone(),
                    rel: child_rel,
                    dirs: BTreeMap::new(),
                    files: Vec::new(),
                });
            }
            let _ = entry;
            node.files.push(rel.clone());
        }
        sort_tree(&mut tree);
        self.tree = tree;

        // Lookup maps.
        self.by_stem.clear();
        self.by_rel_lower.clear();
        self.by_rel_noext_lower.clear();
        self.by_alias.clear();
        for (rel, entry) in &self.entries {
            let rel_lower = util::rel_key(rel);
            self.by_rel_lower.insert(rel_lower.clone(), rel.clone());
            let noext = strip_md_ext(rel);
            self.by_rel_noext_lower
                .insert(util::rel_key(&noext), rel.clone());
            if entry.kind == FileKind::Markdown {
                let stem = rel
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                self.by_stem.entry(stem).or_default().push(rel.clone());
            }
        }
        for (rel, note) in &self.notes {
            for alias in &note.aliases {
                self.by_alias
                    .entry(alias.to_lowercase())
                    .or_default()
                    .push(rel.clone());
            }
        }

        // Backlinks, tags, unresolved links.
        self.backlinks.clear();
        self.tags.clear();
        self.unresolved.clear();
        let notes_snapshot: Vec<(PathBuf, NoteMeta)> = self
            .notes
            .iter()
            .map(|(p, m)| (p.clone(), m.clone()))
            .collect();

        let mut tag_map: BTreeMap<String, (String, HashSet<PathBuf>)> = BTreeMap::new();
        for (rel, note) in &notes_snapshot {
            for tag in &note.tags {
                let key = tag.to_lowercase();
                let entry = tag_map
                    .entry(key)
                    .or_insert_with(|| (tag.clone(), HashSet::new()));
                entry.1.insert(rel.clone());
            }
            for link in &note.links {
                if link.target.trim().is_empty() {
                    // Same-note heading link [[#Heading]]: no backlink.
                    continue;
                }
                match self.resolve_link(rel, &link.target) {
                    LinkResolution::Note(target) if target != *rel => {
                        let context = note
                            .excerpt
                            .clone();
                        let _ = context;
                        self.backlinks.entry(target).or_default().push(Backlink {
                            from: rel.clone(),
                            line: link.line,
                            context: link_context_in(rel, link.line, &link.label),
                            link_label: link.label.clone(),
                            embed: link.embed,
                        });
                    }
                    LinkResolution::Note(target) => {
                        let _ = target;
                    }
                    LinkResolution::Asset(_) => {}
                    LinkResolution::Unresolved => {
                        // Only wiki links are reported as unresolved (plain
                        // relative markdown links may be external paths).
                        if link.wiki {
                            self.unresolved
                                .entry(link.target.to_lowercase())
                                .or_default()
                                .push((rel.clone(), link.line));
                        }
                    }
                }
            }
        }
        for (_, list) in self.backlinks.iter_mut() {
            list.sort_by(|a, b| a.from.cmp(&b.from).then(a.line.cmp(&b.line)));
            list.dedup_by(|a, b| a.from == b.from && a.line == b.line && a.link_label == b.link_label);
        }
        for (key, (name, notes)) in tag_map {
            let mut list: Vec<PathBuf> = notes.into_iter().collect();
            list.sort();
            self.tags.insert(
                key,
                TagInfo {
                    name,
                    count: list.len(),
                    notes: list,
                },
            );
        }
        for list in self.unresolved.values_mut() {
            list.sort();
            list.dedup();
        }
    }

    pub fn read_text(&self, rel: &Path) -> Result<String, String> {
        let abs = self.abs(rel);
        match std::fs::read(&abs) {
            Ok(bytes) => Ok(String::from_utf8_lossy(&bytes).into_owned()),
            Err(e) => Err(format!("cannot read {}: {e}", rel.display())),
        }
    }

    pub fn read_bytes(&self, rel: &Path) -> Result<Vec<u8>, String> {
        std::fs::read(self.abs(rel)).map_err(|e| format!("cannot read {}: {e}", rel.display()))
    }

    /// Write a note atomically, snapshotting the previous version, and
    /// refresh the index for it.
    pub fn write_note(&mut self, rel: &Path, content: &str) -> Result<(), String> {
        let rel = util::clean_rel(rel);
        let abs = self.abs(&rel);
        if let Some(parent) = abs.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
        }
        if let Ok(old) = std::fs::read_to_string(&abs) {
            if old != content {
                self.write_snapshot(&rel, &old);
            }
        }
        atomic_write(&abs, content.as_bytes())?;
        self.reindex_note(&rel, content);
        Ok(())
    }

    /// Write raw bytes (canvas, imported files).
    pub fn write_bytes(&mut self, rel: &Path, bytes: &[u8]) -> Result<(), String> {
        let rel = util::clean_rel(rel);
        let abs = self.abs(&rel);
        if let Some(parent) = abs.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
        }
        atomic_write(&abs, bytes)?;
        let now = SystemTime::now();
        let entry = FileEntry {
            name: rel.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
            rel: rel.clone(),
            kind: FileKind::of(&rel),
            size: bytes.len() as u64,
            modified: now,
            is_dir: false,
        };
        self.entries.insert(rel.clone(), entry);
        if FileKind::of(&rel) == FileKind::Markdown {
            let content = String::from_utf8_lossy(bytes).into_owned();
            self.reindex_note(&rel, &content);
        } else {
            self.rebuild_derived();
        }
        Ok(())
    }

    /// Create a Markdown note; if the name is taken, append ` 1`, ` 2`, …
    pub fn create_note(&mut self, parent_rel: &Path, name: &str, content: &str) -> Result<PathBuf, String> {
        let parent_rel = util::clean_rel(parent_rel);
        let file_name = util::sanitize_file_name(name);
        let file_name = util::ensure_md(&file_name);
        let rel = self.unique_child(&parent_rel, &file_name);
        self.write_note(&rel, content)?;
        Ok(rel)
    }

    /// Create a non-Markdown file with a unique name, writing `bytes`.
    pub fn create_binary(&mut self, parent_rel: &Path, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
        let parent_rel = util::clean_rel(parent_rel);
        let file_name = util::sanitize_file_name(name);
        let rel = self.unique_child(&parent_rel, &file_name);
        self.write_bytes(&rel, bytes)?;
        Ok(rel)
    }

    pub fn unique_child(&self, parent_rel: &Path, file_name: &str) -> PathBuf {
        let candidate = parent_rel.join(file_name);
        if !self.abs(&candidate).exists() {
            return candidate;
        }
        let path = Path::new(file_name);
        let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
        for n in 1..10_000 {
            let candidate = parent_rel.join(format!("{stem} {n}{ext}"));
            if !self.abs(&candidate).exists() {
                return candidate;
            }
        }
        parent_rel.join(format!("{stem} {}{ext}", util::unix_millis()))
    }

    pub fn create_folder(&mut self, parent_rel: &Path, name: &str) -> Result<PathBuf, String> {
        let parent_rel = util::clean_rel(parent_rel);
        let name = util::sanitize_file_name(name);
        let mut rel = parent_rel.join(&name);
        let mut n = 1;
        while self.abs(&rel).exists() {
            rel = parent_rel.join(format!("{name} {n}"));
            n += 1;
        }
        std::fs::create_dir_all(self.abs(&rel))
            .map_err(|e| format!("cannot create folder: {e}"))?;
        self.rescan();
        Ok(rel)
    }

    pub fn delete_path(&mut self, rel: &Path, to_trash: bool) -> Result<(), String> {
        let rel = util::clean_rel(rel);
        let abs = self.abs(&rel);
        if !abs.exists() {
            return Err(format!("{} does not exist", rel.display()));
        }
        if to_trash {
            let trash = self.config_dir.join("trash");
            std::fs::create_dir_all(&trash).map_err(|e| e.to_string())?;
            let name = rel
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "item".to_owned());
            let mut dest = trash.join(format!("{}-{name}", util::unix_millis()));
            let mut n = 1;
            while dest.exists() {
                dest = trash.join(format!("{}-{n}-{name}", util::unix_millis()));
                n += 1;
            }
            std::fs::rename(&abs, &dest).map_err(|e| format!("cannot move to trash: {e}"))?;
        } else if abs.is_dir() {
            std::fs::remove_dir_all(&abs).map_err(|e| format!("cannot delete folder: {e}"))?;
        } else {
            std::fs::remove_file(&abs).map_err(|e| format!("cannot delete file: {e}"))?;
        }
        self.rescan();
        Ok(())
    }

    /// Rename or move a file/folder; optionally rewrites wiki links across
    /// the vault so they point at the new name.
    pub fn rename_path(&mut self, old: &Path, new: &Path, update_links: bool) -> Result<(), String> {
        let old = util::clean_rel(old);
        let new = util::clean_rel(new);
        if old == new {
            return Ok(());
        }
        if new.as_os_str().is_empty() {
            return Err("empty destination".to_owned());
        }
        let old_abs = self.abs(&old);
        let new_abs = self.abs(&new);
        if !old_abs.exists() {
            return Err(format!("{} does not exist", old.display()));
        }
        if new_abs.exists() {
            return Err(format!("{} already exists", new.display()));
        }
        if let Some(parent) = new_abs.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::rename(&old_abs, &new_abs).map_err(|e| format!("cannot rename: {e}"))?;
        // Carry the snapshot history with the file so File recovery keeps
        // working under the new name.
        let old_snaps = self.snapshot_dir(&old);
        let new_snaps = self.snapshot_dir(&new);
        if old_snaps.is_dir() {
            if !new_snaps.exists() {
                let _ = std::fs::rename(&old_snaps, &new_snaps);
            } else if let Ok(entries) = std::fs::read_dir(&old_snaps) {
                let _ = std::fs::create_dir_all(&new_snaps);
                for entry in entries.flatten() {
                    let dest = new_snaps.join(entry.file_name());
                    if !dest.exists() {
                        let _ = std::fs::rename(entry.path(), dest);
                    }
                }
                let _ = std::fs::remove_dir_all(&old_snaps);
            }
        }
        self.rescan();
        if update_links {
            let _ = self.rewrite_links_for_rename(&old, &new);
        }
        Ok(())
    }

    fn rewrite_links_for_rename(&mut self, old: &Path, new: &Path) -> Result<usize, String> {
        let old_is_md = util::is_markdown(old);
        let new_is_md = util::is_markdown(new);
        let old_stem = old.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let new_stem = new.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let old_file = old.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let new_file = new.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let old_noext = util::rel_key(&strip_md_ext(old));
        let new_noext = util::rel_display(&strip_md_ext(new));
        let old_with_ext = util::rel_key(old);
        let new_with_ext = util::rel_display(new);

        let mut changes: Vec<(PathBuf, String)> = Vec::new();
        let rels: Vec<PathBuf> = self.notes.keys().cloned().collect();
        for rel in rels {
            let Ok(content) = self.read_text(&rel) else { continue };
            let mut out = String::with_capacity(content.len() + 16);
            let mut i = 0usize;
            let bytes = content.as_bytes();
            let mut changed = false;
            while i < bytes.len() {
                if bytes[i] == b'[' && i + 1 < bytes.len() && bytes[i + 1] == b'[' {
                    if let Some(close_rel) = content[i + 2..].find("]]") {
                        let close = i + 2 + close_rel;
                        let inner = &content[i + 2..close];
                        let (target_part, rest) = match inner.find('|') {
                            Some(p) => (&inner[..p], &inner[p..]),
                            None => (inner, ""),
                        };
                        let (target, hash_rest) = match target_part.find('#') {
                            Some(p) => (&target_part[..p], &target_part[p..]),
                            None => (target_part, ""),
                        };
                        let trimmed = target.trim();
                        let lower = trimmed.to_lowercase();
                        let matches_name = if old_is_md && new_is_md {
                            lower == old_stem.to_lowercase()
                                || lower == old_noext
                                || lower == old_with_ext
                                || lower == old_file.to_lowercase()
                        } else {
                            lower == old_file.to_lowercase()
                                || lower == old_with_ext
                                || lower == old_noext
                        };
                        if matches_name && !trimmed.is_empty() {
                            let replacement_target = if trimmed.contains('/') || old_is_md != new_is_md {
                                if new_is_md {
                                    new_noext.clone()
                                } else {
                                    new_with_ext.clone()
                                }
                            } else if new_is_md {
                                new_stem.clone()
                            } else {
                                new_file.clone()
                            };
                            out.push_str("[[");
                            out.push_str(&replacement_target);
                            out.push_str(hash_rest);
                            out.push_str(rest);
                            out.push_str("]]");
                            i = close + 2;
                            changed = true;
                            continue;
                        }
                    }
                }
                // Markdown link destinations.
                if bytes[i] == b']' && i + 1 < bytes.len() && bytes[i + 1] == b'(' {
                    if let Some(close_rel) = content[i + 2..].find(')') {
                        let close = i + 2 + close_rel;
                        let dest = &content[i + 2..close];
                        let (dest_path, anchor) = match dest.find('#') {
                            Some(p) => (&dest[..p], &dest[p..]),
                            None => (dest, ""),
                        };
                        let lower = dest_path.to_lowercase();
                        let matches = lower == old_with_ext
                            || lower == old_noext
                            || lower == old_file.to_lowercase()
                            || (old_is_md && lower == old_stem.to_lowercase());
                        if matches && !dest_path.is_empty() {
                            let replacement = if new_is_md { new_noext.clone() } else { new_with_ext.clone() };
                            out.push_str("](");
                            out.push_str(&replacement);
                            out.push_str(anchor);
                            out.push(')');
                            i = close + 1;
                            changed = true;
                            continue;
                        }
                    }
                }
                let ch = content[i..].chars().next().unwrap();
                out.push(ch);
                i += ch.len_utf8();
            }
            if changed && out != content {
                changes.push((rel, out));
            }
        }
        let count = changes.len();
        for (rel, content) in changes {
            let _ = self.write_note(&rel, &content);
        }
        Ok(count)
    }

    // -----------------------------------------------------------------------
    // Link resolution
    // -----------------------------------------------------------------------

    pub fn resolve_link(&self, from: &Path, target: &str) -> LinkResolution {
        let target = target.trim();
        if target.is_empty() {
            return LinkResolution::Note(from.to_path_buf());
        }
        // Ignore URL-ish and external targets.
        let lower_target = target.to_lowercase();
        if lower_target.contains("://") || lower_target.starts_with("mailto:") {
            return LinkResolution::Unresolved;
        }
        let cleaned = target
            .trim_start_matches("./")
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_owned();
        if cleaned.is_empty() {
            return LinkResolution::Note(from.to_path_buf());
        }
        let cleaned_lower = cleaned.to_lowercase();
        let has_ext = Path::new(&cleaned)
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| !e.is_empty())
            .unwrap_or(false);

        // 1. Vault-relative path (with or without .md).
        if let Some(p) = self.by_rel_lower.get(&cleaned_lower) {
            return self.classify(p);
        }
        if let Some(p) = self.by_rel_noext_lower.get(&cleaned_lower) {
            return self.classify(p);
        }
        if !has_ext {
            let with_md = format!("{cleaned_lower}.md");
            if let Some(p) = self.by_rel_lower.get(&with_md) {
                return self.classify(p);
            }
        }
        // 2. Relative to the current note's folder (and walk up).
        let mut base = from.parent().unwrap_or(Path::new("")).to_path_buf();
        loop {
            let joined = util::clean_rel(&base.join(&cleaned));
            let key = util::rel_key(&joined);
            if let Some(p) = self.by_rel_lower.get(&key) {
                return self.classify(p);
            }
            if let Some(p) = self.by_rel_noext_lower.get(&key) {
                return self.classify(p);
            }
            if !has_ext {
                if let Some(p) = self.by_rel_lower.get(&format!("{key}.md")) {
                    return self.classify(p);
                }
            }
            if base.as_os_str().is_empty() {
                break;
            }
            base = base.parent().unwrap_or(Path::new("")).to_path_buf();
        }

        // 3. By basename / stem, anywhere in the vault.
        let file_name_lower = Path::new(&cleaned)
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_else(|| cleaned_lower.clone());
        let mut candidates: Vec<&PathBuf> = Vec::new();
        if has_ext {
            for (rel, _) in &self.entries {
                if rel
                    .file_name()
                    .map(|n| n.to_string_lossy().eq_ignore_ascii_case(&file_name_lower))
                    .unwrap_or(false)
                {
                    candidates.push(rel);
                }
            }
        } else {
            if let Some(list) = self.by_stem.get(&file_name_lower) {
                candidates.extend(list.iter());
            }
            for (rel, _) in &self.entries {
                if rel
                    .file_name()
                    .map(|n| n.to_string_lossy().eq_ignore_ascii_case(&file_name_lower))
                    .unwrap_or(false)
                    && !candidates.contains(&rel)
                {
                    candidates.push(rel);
                }
            }
        }
        // Path-suffix matches for nested targets.
        if candidates.is_empty() && cleaned.contains('/') {
            let suffix = format!("/{cleaned_lower}");
            for rel in self.entries.keys() {
                let key = util::rel_key(rel);
                if key.ends_with(&suffix) {
                    candidates.push(rel);
                }
            }
            if candidates.is_empty() && !has_ext {
                let suffix = format!("/{cleaned_lower}.md");
                for (key, rel) in &self.by_rel_lower {
                    if key.ends_with(&suffix) {
                        candidates.push(rel);
                    }
                }
            }
        }
        if candidates.is_empty() {
            return LinkResolution::Unresolved;
        }
        let from_dir = from.parent().unwrap_or(Path::new(""));
        candidates.sort_by_key(|rel| {
            let same_dir = rel.parent().unwrap_or(Path::new("")) == from_dir;
            let depth = rel.components().count();
            (!same_dir, depth, util::rel_key(rel))
        });
        self.classify(candidates[0])
    }

    fn classify(&self, rel: &PathBuf) -> LinkResolution {
        match self.entries.get(rel).map(|e| e.kind) {
            Some(FileKind::Markdown) => LinkResolution::Note(rel.clone()),
            Some(_) => LinkResolution::Asset(rel.clone()),
            None => LinkResolution::Unresolved,
        }
    }

    pub fn backlinks_for(&self, rel: &Path) -> &[Backlink] {
        self.backlinks
            .get(rel)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    pub fn outgoing(&self, rel: &Path) -> &[LinkUse] {
        self.notes.get(rel).map(|n| n.links.as_slice()).unwrap_or(&[])
    }

    /// Unlinked mentions of the note's title / aliases in other notes.
    pub fn unlinked_mentions(&self, rel: &Path) -> Vec<Mention> {
        let Some(note) = self.notes.get(rel) else {
            return Vec::new();
        };
        let mut needles: Vec<String> = vec![note.stem.clone()];
        needles.extend(note.aliases.iter().cloned());
        needles.retain(|n| n.chars().count() >= 3);
        if needles.is_empty() {
            return Vec::new();
        }
        let already: HashSet<PathBuf> = self
            .backlinks_for(rel)
            .iter()
            .map(|b| b.from.clone())
            .collect();
        let mut out = Vec::new();
        for (other_rel, _) in &self.notes {
            if other_rel == rel || already.contains(other_rel) {
                continue;
            }
            let Ok(content) = self.read_text(other_rel) else { continue };
            let lower = content.to_lowercase();
            for needle in &needles {
                let needle_lower = needle.to_lowercase();
                if let Some(pos) = lower.find(&needle_lower) {
                    let line_idx = content[..pos].matches('\n').count();
                    let line_text = content.lines().nth(line_idx).unwrap_or("").trim();
                    if line_text.contains("[[") || line_text.contains("](") {
                        continue;
                    }
                    out.push(Mention {
                        from: other_rel.clone(),
                        line: line_idx,
                        context: truncate_chars(line_text, 160),
                    });
                    break;
                }
            }
            if out.len() >= 60 {
                break;
            }
        }
        out
    }

    pub fn stats(&self) -> VaultStats {
        let mut stats = VaultStats {
            files: self.entries.len(),
            notes: self.notes.len(),
            tags: self.tags.len(),
            ..Default::default()
        };
        let mut linked_from: HashSet<&PathBuf> = HashSet::new();
        for (rel, note) in &self.notes {
            stats.words += note.words;
            stats.links += note.links.len();
            if !self.backlinks_for(rel).is_empty() {
                linked_from.insert(rel);
            }
        }
        for (_, list) in &self.backlinks {
            for b in list {
                linked_from.insert(&b.from);
            }
        }
        stats.orphans = self
            .notes
            .keys()
            .filter(|rel| !linked_from.contains(rel))
            .count();
        stats.unresolved = self.unresolved.values().map(|v| v.len()).sum();
        for entry in self.entries.values() {
            stats.total_bytes += entry.size;
        }
        stats
    }

    // -----------------------------------------------------------------------
    // Snapshots (file recovery) and trash
    // -----------------------------------------------------------------------

    fn snapshot_dir(&self, rel: &Path) -> PathBuf {
        self.config_dir
            .join("snapshots")
            .join(format!("{:016x}", fnv1a(util::rel_key(rel).as_bytes())))
    }

    fn write_snapshot(&self, rel: &Path, content: &str) {
        if content.trim().is_empty() {
            return;
        }
        let dir = self.snapshot_dir(rel);
        if std::fs::create_dir_all(&dir).is_err() {
            return;
        }
        let stamp = util::unix_millis();
        let mut n = 0u32;
        let name = loop {
            let candidate = format!("{stamp:013}-{n:04}.md");
            if !dir.join(&candidate).exists() {
                break candidate;
            }
            n += 1;
        };
        let _ = std::fs::write(dir.join(&name), content);
        // Cap the history.
        if let Ok(read) = std::fs::read_dir(&dir) {
            let mut files: Vec<(String, PathBuf)> = read
                .flatten()
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().to_string();
                    if name.ends_with(".md") {
                        Some((name, e.path()))
                    } else {
                        None
                    }
                })
                .collect();
            files.sort();
            if files.len() > MAX_SNAPSHOTS_PER_NOTE {
                for (_, path) in files.iter().take(files.len() - MAX_SNAPSHOTS_PER_NOTE) {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
    }

    pub fn snapshots(&self, rel: &Path) -> Vec<SnapshotInfo> {
        let dir = self.snapshot_dir(rel);
        let Ok(read) = std::fs::read_dir(&dir) else {
            return Vec::new();
        };
        let mut out: Vec<SnapshotInfo> = read
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().to_string();
                if !name.ends_with(".md") {
                    return None;
                }
                let path = e.path();
                let meta = e.metadata().ok();
                let content = std::fs::read_to_string(&path).unwrap_or_default();
                Some(SnapshotInfo {
                    id: name.clone(),
                    modified: meta
                        .as_ref()
                        .and_then(|m| m.modified().ok())
                        .unwrap_or(SystemTime::UNIX_EPOCH),
                    size: meta.as_ref().map(|m| m.len()).unwrap_or(0),
                    preview: truncate_chars(&content.replace('\n', " "), 120),
                })
            })
            .collect();
        out.sort_by(|a, b| b.id.cmp(&a.id));
        out
    }

    pub fn snapshot_content(&self, rel: &Path, id: &str) -> Option<String> {
        if id.contains('/') || id.contains('\\') || id.contains("..") {
            return None;
        }
        std::fs::read_to_string(self.snapshot_dir(rel).join(id)).ok()
    }

    pub fn restore_snapshot(&mut self, rel: &Path, id: &str) -> Result<(), String> {
        let content = self
            .snapshot_content(rel, id)
            .ok_or_else(|| "snapshot not found".to_owned())?;
        self.write_note(rel, &content)
    }

    pub fn delete_snapshot(&self, rel: &Path, id: &str) -> bool {
        if id.contains('/') || id.contains('\\') || id.contains("..") {
            return false;
        }
        let path = self.snapshot_dir(rel).join(id);
        if path.exists() {
            std::fs::remove_file(path).is_ok()
        } else {
            false
        }
    }

    pub fn trash_entries(&self) -> Vec<(String, u64)> {
        let dir = self.config_dir.join("trash");
        let Ok(read) = std::fs::read_dir(&dir) else {
            return Vec::new();
        };
        let mut out: Vec<(String, u64)> = read
            .flatten()
            .map(|e| {
                let name = e.file_name().to_string_lossy().to_string();
                let size = e.metadata().map(|m| m.len()).unwrap_or(0);
                (name, size)
            })
            .collect();
        out.sort();
        out
    }

    /// Read `.obsidian` settings if the vault came from Obsidian.
    pub fn obsidian_compat(&self) -> ObsidianCompat {
        let cfg = self.root.join(DEFAULT_CONFIG);
        let mut compat = ObsidianCompat::default();
        let read_json = |name: &str| -> Option<serde_json::Value> {
            let text = std::fs::read_to_string(cfg.join(name)).ok()?;
            serde_json::from_str(&text).ok()
        };
        let app = read_json("app.json");
        let daily = read_json("daily-notes.json");
        let templates = read_json("templates.json");
        compat.found = app.is_some() || daily.is_some() || templates.is_some();
        if let Some(app) = &app {
            compat.attachment_folder = app["attachmentFolderPath"].as_str().map(str::to_owned);
            compat.new_file_location = app["newFileLocation"].as_str().map(str::to_owned);
            compat.new_file_folder = app["newFileFolderPath"].as_str().map(str::to_owned);
            compat.always_update_links = app["alwaysUpdateLinks"].as_bool();
            compat.use_markdown_links = app["useMarkdownLinks"].as_bool();
            compat.show_unsupported_files = app["showUnsupportedFiles"].as_bool();
        }
        if let Some(d) = &daily {
            compat.daily_folder = d["folder"].as_str().map(str::to_owned);
            compat.daily_format = d["format"].as_str().map(str::to_owned);
            compat.daily_template = d["template"].as_str().map(str::to_owned);
        }
        if let Some(t) = &templates {
            compat.template_folder = t["folder"].as_str().map(str::to_owned);
        }
        compat
    }
}

fn sort_tree(node: &mut FolderNode) {
    node.files.sort_by(|a, b| {
        let an = a.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        let bn = b.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        an.cmp(&bn).then(a.cmp(b))
    });
    for dir in node.dirs.values_mut() {
        sort_tree(dir);
    }
}

fn strip_md_ext(path: &Path) -> PathBuf {
    if util::is_markdown(path) {
        path.with_extension("")
    } else {
        path.to_path_buf()
    }
}

pub fn parse_note(rel: &Path, content: &str, modified: SystemTime, size: u64) -> NoteMeta {
    let doc = markdown::parse(content);
    let scan = markdown::scan(&doc);
    let mut aliases = Vec::new();
    let mut cssclasses = Vec::new();
    if let Some(fm) = &doc.frontmatter {
        for (key, value) in fm {
            let k = key.to_lowercase();
            if k == "aliases" || k == "alias" {
                for part in value.split(',') {
                    let part = part.trim().trim_matches('"').trim_matches('\'');
                    if !part.is_empty() {
                        aliases.push(part.to_owned());
                    }
                }
            } else if k == "cssclasses" || k == "cssclass" {
                for part in value.split(',') {
                    let part = part.trim().trim_matches('"').trim_matches('\'');
                    if !part.is_empty() {
                        cssclasses.push(part.to_owned());
                    }
                }
            }
        }
    }
    NoteMeta {
        rel: rel.to_path_buf(),
        stem: rel
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default(),
        aliases,
        cssclasses,
        headings: scan.headings,
        tags: scan.tags,
        links: scan.links,
        words: scan.words,
        excerpt: scan.excerpt,
        modified,
        size,
    }
}

fn link_context_in(rel: &Path, line: usize, _label: &str) -> String {
    // Best-effort short context; callers with the content in hand can
    // refine it. Reading one line keeps rebuild_derived O(1) per link.
    let _ = (rel, line);
    String::new()
}

fn truncate_chars(text: &str, max: usize) -> String {
    let mut out: String = text.chars().take(max).collect();
    if text.chars().count() > max {
        out.push('…');
    }
    out
}

pub fn content_hash(content: &str) -> u64 {
    fnv1a(content.as_bytes())
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

pub(crate) fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path.parent().unwrap_or(Path::new("."));
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "file".to_owned());
    let tmp = parent.join(format!(".{file_name}.{}.tmp", util::unix_millis()));
    std::fs::write(&tmp, bytes).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("cannot replace {}: {e}", path.display())
    })?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Filesystem watcher
// ---------------------------------------------------------------------------

pub enum VaultFsEvent {
    Changed(Vec<PathBuf>),
}

pub struct VaultWatcher {
    _watcher: notify::RecommendedWatcher,
    pub rx: std::sync::mpsc::Receiver<VaultFsEvent>,
}

/// Watch a vault recursively; events carry clean vault-relative paths and
/// ignore our own config directory.
pub fn watch_vault(root: &Path) -> Result<VaultWatcher, String> {
    use notify::{Event, EventKind, RecursiveMode, Watcher};
    let (tx, rx) = std::sync::mpsc::channel();
    let root_owned = root.to_path_buf();
    let mut watcher = notify::recommended_watcher(move |res: Result<Event, notify::Error>| {
        let Ok(event) = res else { return };
        if matches!(event.kind, EventKind::Access(_)) {
            return;
        }
        let mut rels = Vec::new();
        for path in event.paths {
            if let Ok(rel) = path.strip_prefix(&root_owned) {
                let rel = util::clean_rel(rel);
                if rel.as_os_str().is_empty() {
                    continue;
                }
                if rel
                    .components()
                    .next()
                    .map(|c| c.as_os_str() == CONFIG_DIR || c.as_os_str() == DEFAULT_CONFIG)
                    .unwrap_or(false)
                {
                    continue;
                }
                if rel
                    .file_name()
                    .map(|n| n.to_string_lossy().starts_with('.') && n.to_string_lossy().ends_with(".tmp"))
                    .unwrap_or(false)
                {
                    continue;
                }
                rels.push(rel);
            }
        }
        if !rels.is_empty() {
            let _ = tx.send(VaultFsEvent::Changed(rels));
        }
    })
    .map_err(|e| format!("watcher: {e}"))?;
    watcher
        .watch(root, RecursiveMode::Recursive)
        .map_err(|e| format!("watch {}: {e}", root.display()))?;
    Ok(VaultWatcher {
        _watcher: watcher,
        rx,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_vault() -> (tempfile::TempDir, Vault) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("Alpha.md"), "# Alpha\n\nLinks to [[Beta]] and [[Missing]]. #project\n").unwrap();
        std::fs::write(dir.path().join("Beta.md"), "---\naliases: [B, Second]\n---\n# Beta\n\nBack to [[Alpha|the start]].\n").unwrap();
        std::fs::create_dir_all(dir.path().join("folder")).unwrap();
        std::fs::write(dir.path().join("folder/Alpha.md"), "Namesake in a folder.\n").unwrap();
        std::fs::write(dir.path().join("folder/Daily.md"), "- [ ] task #daily/sub\n").unwrap();
        let vault = Vault::open(dir.path()).unwrap();
        (dir, vault)
    }

    #[test]
    fn indexes_notes_backlinks_and_tags() {
        let (_dir, vault) = temp_vault();
        assert_eq!(vault.notes.len(), 4);
        let alpha = PathBuf::from("Alpha.md");
        let beta = PathBuf::from("Beta.md");
        assert_eq!(vault.backlinks_for(&beta).len(), 1);
        assert_eq!(vault.backlinks_for(&alpha).len(), 1); // Beta -> Alpha
        assert_eq!(vault.backlinks_for(&PathBuf::from("folder/Alpha.md")).len(), 0);
        assert!(vault.tags.contains_key("project"));
        assert_eq!(vault.tags["project"].count, 1);
        assert!(vault.unresolved.contains_key("missing"));
        assert_eq!(vault.notes[&beta].aliases, vec!["B", "Second"]);
    }

    #[test]
    fn resolves_links_in_obsidian_order() {
        let (_dir, vault) = temp_vault();
        assert_eq!(
            vault.resolve_link(Path::new("Alpha.md"), "Beta"),
            LinkResolution::Note(PathBuf::from("Beta.md"))
        );
        assert_eq!(
            vault.resolve_link(Path::new("Alpha.md"), "folder/Alpha"),
            LinkResolution::Note(PathBuf::from("folder/Alpha.md"))
        );
        assert_eq!(
            vault.resolve_link(Path::new("Alpha.md"), "Alpha"),
            LinkResolution::Note(PathBuf::from("Alpha.md"))
        );
        assert_eq!(
            vault.resolve_link(Path::new("Alpha.md"), "Nope"),
            LinkResolution::Unresolved
        );
    }

    #[test]
    fn write_snapshot_and_restore() {
        let (_dir, mut vault) = temp_vault();
        let rel = PathBuf::from("Alpha.md");
        vault.write_note(&rel, "Changed once").unwrap();
        vault.write_note(&rel, "Changed twice").unwrap();
        let snaps = vault.snapshots(&rel);
        assert!(!snaps.is_empty());
        let oldest = snaps.last().unwrap().id.clone();
        vault.restore_snapshot(&rel, &oldest).unwrap();
        assert_eq!(vault.read_text(&rel).unwrap(), "# Alpha\n\nLinks to [[Beta]] and [[Missing]]. #project\n");
    }

    #[test]
    fn rename_rewrites_wiki_links() {
        let (_dir, mut vault) = temp_vault();
        vault
            .rename_path(Path::new("Beta.md"), Path::new("Gamma.md"), true)
            .unwrap();
        let alpha = vault.read_text(Path::new("Alpha.md")).unwrap();
        assert!(alpha.contains("[[Gamma]]"), "alpha was: {alpha}");
        let gamma = vault.read_text(Path::new("Gamma.md")).unwrap();
        assert!(gamma.contains("[[Alpha|the start]]"));
    }

    #[test]
    fn create_note_is_unique_and_creates_missing_suffixes() {
        let (_dir, mut vault) = temp_vault();
        let a = vault.create_note(Path::new(""), "New Note", "one").unwrap();
        let b = vault.create_note(Path::new(""), "New Note", "two").unwrap();
        assert_eq!(a, PathBuf::from("New Note.md"));
        assert_eq!(b, PathBuf::from("New Note 1.md"));
        let c = vault.create_note(Path::new(""), "NoExt", "three").unwrap();
        assert_eq!(c, PathBuf::from("NoExt.md"));
    }
}
