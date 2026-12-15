//! Tabs, splittable panes and everything persisted with a vault's session:
//! workspace.json, named workspaces and bookmarks.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use egui::Vec2;
use serde::{Deserialize, Serialize};

use crate::binary::BinarySummary;
use crate::canvas::{self, CanvasDoc};
use crate::dither::Icon;
use crate::editor::EditorCache;
use crate::graph::GraphSim;
use crate::settings::{EditorMode, Settings};
use crate::util;
use crate::vault::{FileKind, Vault};

// ---------------------------------------------------------------------------
// Per-tab state
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct FindState {
    pub open: bool,
    pub replace_mode: bool,
    pub query: String,
    pub replace: String,
    pub case_sensitive: bool,
    pub regex: bool,
    pub matches: Vec<(usize, usize)>, // char ranges within the note
    pub current: usize,
    pub dirty: bool,
    pub focus_query: bool,
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoKind {
    WikiLink,
    Tag,
    Heading,
}

#[derive(Clone, Debug, Default)]
pub struct AutoCompleteState {
    pub kind: Option<AutoKind>,
    pub query: String,
    /// Char index where the token being completed starts (after `[[` or `#`).
    pub token_start: usize,
    pub selected: usize,
    pub items: Vec<AutoItem>,
    pub updated_secs: f64,
}

#[derive(Clone, Debug)]
pub struct AutoItem {
    pub insert: String,
    pub label: String,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JumpTarget {
    Line(usize),
    Heading(String),
    Char(usize),
}

#[derive(Clone, Debug, Default)]
pub struct NoteUiState {
    pub show_properties: bool,
    pub pending_scroll_line: Option<usize>,
    pub last_scroll_offset: f32,
    pub initialised: bool,
    pub caret_popup_pos: Option<egui::Pos2>,
    pub pending_select: Option<(usize, usize)>,
}

pub struct NoteTabState {
    pub rel: PathBuf,
    pub content: String,
    pub saved: String,
    pub dirty: bool,
    pub mode_override: Option<EditorMode>,
    pub cursor_char: usize,
    pub selection: Option<(usize, usize)>,
    pub pending_jump: Option<JumpTarget>,
    pub find: FindState,
    pub last_edit_secs: f64,
    pub last_saved_secs: f64,
    pub autocomplete: AutoCompleteState,
    pub word_count: usize,
    pub ui: NoteUiState,
    pub cache: EditorCache,
    pub external_change_pending: bool,
}

impl NoteTabState {
    pub fn new(rel: PathBuf, content: String) -> Self {
        let word_count = util::word_count(&content);
        Self {
            rel,
            saved: content.clone(),
            content,
            dirty: false,
            mode_override: None,
            cursor_char: 0,
            selection: None,
            pending_jump: None,
            find: FindState::default(),
            last_edit_secs: 0.0,
            last_saved_secs: 0.0,
            autocomplete: AutoCompleteState::default(),
            word_count,
            ui: NoteUiState::default(),
            cache: EditorCache::default(),
            external_change_pending: false,
        }
    }

    pub fn title(&self) -> String {
        self.rel
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "Untitled".to_owned())
    }
}

// ---------------------------------------------------------------------------
// Graph / Canvas / Asset tab state
// ---------------------------------------------------------------------------

pub struct GraphTabState {
    pub local: bool,
    pub sim: GraphSim,
    pub pan: Vec2,
    pub zoom: f32,
    pub filter_text: String,
    pub show_orphans: bool,
    pub show_attachments: bool,
    pub show_arrows: bool,
    pub show_controls: bool,
    pub show_labels: bool,
    pub fitted: bool,
    pub needs_fit: bool,
    pub drag_node: Option<PathBuf>,
    pub panning: bool,
    pub last_active: Option<PathBuf>,
    pub local_depth: u32,
    pub center: Option<PathBuf>,
}

impl GraphTabState {
    pub fn new(local: bool, settings: &Settings) -> Self {
        Self {
            local,
            sim: GraphSim::default(),
            pan: Vec2::ZERO,
            zoom: 1.0,
            filter_text: String::new(),
            show_orphans: settings.graph.show_orphans,
            show_attachments: settings.graph.show_attachments,
            show_arrows: settings.graph.show_arrows,
            show_controls: true,
            show_labels: true,
            fitted: false,
            needs_fit: true,
            drag_node: None,
            panning: false,
            last_active: None,
            local_depth: settings.graph.local_depth,
            center: None,
        }
    }
}

#[derive(Clone, Debug)]
pub enum CanvasDrag {
    Node { id: String, grab: Vec2 },
    Resize { id: String, start_size: Vec2, grab: Vec2 },
    Connect { from: String, side: String },
}

pub struct CanvasTabState {
    pub rel: PathBuf,
    pub doc: CanvasDoc,
    pub pan: Vec2,
    pub zoom: f32,
    pub selected_node: Option<String>,
    pub selected_edge: Option<String>,
    pub editing_text: Option<String>,
    pub editing_label: Option<String>,
    pub drag: Option<CanvasDrag>,
    pub panning: bool,
    pub dirty: bool,
    pub last_save_secs: f64,
    pub needs_fit: bool,
    pub saved_json: String,
    pub pending_delete: bool,
    pub connect_target: Option<(String, String)>,
    pub snap_selected: Option<(String, String)>,
    pub last_edit_secs: f64,
}

impl CanvasTabState {
    pub fn new(rel: PathBuf, doc: CanvasDoc) -> Self {
        let saved_json = serde_json::to_string(&doc).unwrap_or_default();
        Self {
            rel,
            doc,
            pan: Vec2::ZERO,
            zoom: 1.0,
            selected_node: None,
            selected_edge: None,
            editing_text: None,
            editing_label: None,
            drag: None,
            panning: false,
            dirty: false,
            last_save_secs: 0.0,
            needs_fit: true,
            saved_json,
            pending_delete: false,
            connect_target: None,
            snap_selected: None,
            last_edit_secs: 0.0,
        }
    }

    pub fn title(&self) -> String {
        self.rel
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "Canvas".to_owned())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetView {
    Preview,
    Hex,
    Strings,
}

pub struct AssetTabState {
    pub rel: PathBuf,
    pub summary: Option<BinarySummary>,
    pub error: Option<String>,
    pub zoom: f32,
    pub fit: bool,
    pub image_texture: Option<egui::TextureHandle>,
    pub image_size: Option<[usize; 2]>,
    pub loading: bool,
    pub view: AssetView,
}

impl AssetTabState {
    pub fn new(rel: PathBuf) -> Self {
        Self {
            rel,
            summary: None,
            error: None,
            zoom: 1.0,
            fit: true,
            image_texture: None,
            image_size: None,
            loading: false,
            view: AssetView::Preview,
        }
    }

    pub fn title(&self) -> String {
        self.rel
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "File".to_owned())
    }
}

// ---------------------------------------------------------------------------
// Tabs, panes, layout tree
// ---------------------------------------------------------------------------

pub enum TabKind {
    Note(NoteTabState),
    Canvas(CanvasTabState),
    Graph(GraphTabState),
    Asset(AssetTabState),
}

impl TabKind {
    pub fn is_dirty(&self) -> bool {
        match self {
            Self::Note(n) => n.dirty,
            Self::Canvas(c) => c.dirty,
            _ => false,
        }
    }

    pub fn title(&self) -> String {
        match self {
            TabKind::Note(s) => s.title(),
            TabKind::Canvas(s) => s.title(),
            TabKind::Graph(s) => {
                if s.local {
                    "Local graph".to_owned()
                } else {
                    "Graph".to_owned()
                }
            }
            TabKind::Asset(s) => s.title(),
        }
    }

    pub fn icon(&self) -> Icon {
        match self {
            TabKind::Note(_) => Icon::Note,
            TabKind::Canvas(_) => Icon::Canvas,
            TabKind::Graph(_) => Icon::Graph,
            TabKind::Asset(s) => {
                match FileKind::of(&s.rel) {
                    FileKind::Image => Icon::Eye,
                    FileKind::Canvas => Icon::Canvas,
                    _ => Icon::Files,
                }
            }
        }
    }

    pub fn path(&self) -> Option<&Path> {
        match self {
            TabKind::Note(s) => Some(&s.rel),
            TabKind::Canvas(s) => Some(&s.rel),
            TabKind::Asset(s) => Some(&s.rel),
            TabKind::Graph(_) => None,
        }
    }

    pub fn note(&self) -> Option<&NoteTabState> {
        match self {
            TabKind::Note(s) => Some(s),
            _ => None,
        }
    }

    pub fn note_mut(&mut self) -> Option<&mut NoteTabState> {
        match self {
            TabKind::Note(s) => Some(s),
            _ => None,
        }
    }

    pub fn canvas(&self) -> Option<&CanvasTabState> {
        match self {
            TabKind::Canvas(s) => Some(s),
            _ => None,
        }
    }

    pub fn canvas_mut(&mut self) -> Option<&mut CanvasTabState> {
        match self {
            TabKind::Canvas(s) => Some(s),
            _ => None,
        }
    }

    pub fn graph(&self) -> Option<&GraphTabState> {
        match self {
            TabKind::Graph(s) => Some(s),
            _ => None,
        }
    }

    pub fn graph_mut(&mut self) -> Option<&mut GraphTabState> {
        match self {
            TabKind::Graph(s) => Some(s),
            _ => None,
        }
    }

    pub fn asset(&self) -> Option<&AssetTabState> {
        match self {
            TabKind::Asset(s) => Some(s),
            _ => None,
        }
    }

    pub fn asset_mut(&mut self) -> Option<&mut AssetTabState> {
        match self {
            TabKind::Asset(s) => Some(s),
            _ => None,
        }
    }
}

pub struct Tab {
    pub id: u64,
    pub kind: TabKind,
    pub pinned: bool,
}

impl Tab {
    pub fn new(id: u64, kind: TabKind) -> Self {
        Self {
            id,
            kind,
            pinned: false,
        }
    }
}

pub struct Pane {
    pub id: u64,
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub history: Vec<PathBuf>,
    pub history_idx: usize,
}

impl Pane {
    pub fn new(id: u64) -> Self {
        Self {
            id,
            tabs: Vec::new(),
            active: 0,
            history: Vec::new(),
            history_idx: 0,
        }
    }

    pub fn active_index(&self) -> Option<usize> {
        if self.tabs.is_empty() || self.active >= self.tabs.len() {
            None
        } else {
            Some(self.active)
        }
    }

    pub fn active_tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
    }

    pub fn active_tab_mut(&mut self) -> Option<&mut Tab> {
        self.tabs.get_mut(self.active)
    }

    pub fn push_tab(&mut self, tab: Tab, focus: bool) -> usize {
        self.tabs.push(tab);
        let index = self.tabs.len() - 1;
        if focus {
            self.active = index;
        }
        index
    }

    pub fn history_push(&mut self, rel: PathBuf) {
        if self.history.get(self.history_idx) == Some(&rel) {
            return;
        }
        self.history.truncate(self.history_idx + 1);
        self.history.push(rel);
        self.history_idx = self.history.len().saturating_sub(1);
    }

    pub fn history_back(&mut self) -> Option<PathBuf> {
        if self.history_idx == 0 {
            return None;
        }
        self.history_idx -= 1;
        self.history.get(self.history_idx).cloned()
    }

    pub fn history_forward(&mut self) -> Option<PathBuf> {
        if self.history_idx + 1 >= self.history.len() {
            return None;
        }
        self.history_idx += 1;
        self.history.get(self.history_idx).cloned()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SplitDir {
    Horizontal,
    Vertical,
}

pub enum Node {
    Pane(Pane),
    Split {
        dir: SplitDir,
        children: Vec<Node>,
        fractions: Vec<f32>,
    },
}

impl Node {
    pub fn pane_ids(&self, out: &mut Vec<u64>) {
        match self {
            Node::Pane(p) => out.push(p.id),
            Node::Split { children, .. } => {
                for c in children {
                    c.pane_ids(out);
                }
            }
        }
    }

    pub fn find_pane(&self, id: u64) -> Option<&Pane> {
        match self {
            Node::Pane(p) => (p.id == id).then_some(p),
            Node::Split { children, .. } => children.iter().find_map(|c| c.find_pane(id)),
        }
    }

    pub fn find_pane_mut(&mut self, id: u64) -> Option<&mut Pane> {
        match self {
            Node::Pane(p) => (p.id == id).then_some(p),
            Node::Split { children, .. } => children.iter_mut().find_map(|c| c.find_pane_mut(id)),
        }
    }

    pub fn collect_panes_mut<'a>(&'a mut self, out: &mut Vec<&'a mut Pane>) {
        match self {
            Node::Pane(p) => out.push(p),
            Node::Split { children, .. } => {
                for c in children {
                    c.collect_panes_mut(out);
                }
            }
        }
    }

    pub fn first_pane_id(&self) -> u64 {
        match self {
            Node::Pane(p) => p.id,
            Node::Split { children, .. } => children
                .first()
                .map(|c| c.first_pane_id())
                .unwrap_or(0),
        }
    }
}

fn split_tree(root: Node, target: u64, new_pane: Pane, dir: SplitDir) -> (Node, bool) {
    match root {
        Node::Pane(p) if p.id == target => (
            Node::Split {
                dir,
                children: vec![Node::Pane(p), Node::Pane(new_pane)],
                fractions: vec![0.5, 0.5],
            },
            true,
        ),
        Node::Pane(p) => (Node::Pane(p), false),
        Node::Split {
            dir: outer,
            children,
            fractions,
        } => {
            let mut found = false;
            let mut np = Some(new_pane);
            let mut out = Vec::with_capacity(children.len());
            for child in children {
                if !found && child.find_pane(target).is_some() {
                    let (c, ok) = split_tree(child, target, np.take().unwrap(), dir);
                    found |= ok;
                    out.push(c);
                } else {
                    out.push(child);
                }
            }
            (
                Node::Split {
                    dir: outer,
                    children: out,
                    fractions,
                },
                found,
            )
        }
    }
}

fn normalize(fractions: &mut [f32]) {
    let total: f32 = fractions.iter().map(|f| f.max(0.01)).sum();
    if total > 0.0 {
        for f in fractions.iter_mut() {
            *f = f.max(0.01) / total;
        }
    }
}

fn remove_pane_owned(node: Node, id: u64) -> (Option<Node>, bool) {
    match node {
        Node::Pane(p) => {
            if p.id == id {
                (None, true)
            } else {
                (Some(Node::Pane(p)), false)
            }
        }
        Node::Split {
            dir,
            children,
            fractions,
        } => {
            let mut removed = false;
            let mut out_children = Vec::new();
            let mut out_fracs = Vec::new();
            for (child, frac) in children.into_iter().zip(fractions.into_iter()) {
                let (maybe_child, r) = remove_pane_owned(child, id);
                removed |= r;
                if let Some(c) = maybe_child {
                    out_children.push(c);
                    out_fracs.push(frac);
                }
            }
            if out_children.is_empty() {
                (None, removed)
            } else if out_children.len() == 1 {
                (Some(out_children.pop().unwrap()), removed)
            } else {
                normalize(&mut out_fracs);
                (
                    Some(Node::Split {
                        dir,
                        children: out_children,
                        fractions: out_fracs,
                    }),
                    removed,
                )
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Serialisation
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SavedTab {
    pub kind: String,
    pub path: Option<String>,
    pub pinned: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SavedNode {
    Pane {
        id: u64,
        tabs: Vec<SavedTab>,
        active: usize,
    },
    Split {
        dir: SplitDir,
        children: Vec<SavedNode>,
        fractions: Vec<f32>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct UiPrefs {
    pub left_visible: bool,
    pub left_mode: String,
    pub left_width: f32,
    pub right_visible: bool,
    pub right_width: f32,
    pub right_sections: BTreeMap<String, bool>,
    pub graph_controls_open: bool,
}

impl Default for UiPrefs {
    fn default() -> Self {
        let mut sections = BTreeMap::new();
        sections.insert("outline".to_owned(), true);
        sections.insert("backlinks".to_owned(), true);
        sections.insert("outgoing".to_owned(), false);
        sections.insert("unlinked".to_owned(), false);
        sections.insert("properties".to_owned(), true);
        sections.insert("stats".to_owned(), true);
        Self {
            left_visible: true,
            left_mode: "files".to_owned(),
            left_width: 284.0,
            right_visible: true,
            right_width: 300.0,
            right_sections: sections,
            graph_controls_open: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SavedWorkspace {
    pub layout: Option<SavedNode>,
    pub active_pane: u64,
    pub next_id: u64,
    pub ui: UiPrefs,
}

pub const WORKSPACE_FILE: &str = "workspace.json";
pub const NAMED_WORKSPACES_FILE: &str = "workspaces.json";
pub const BOOKMARKS_FILE: &str = "bookmarks.json";

pub fn saved_tab_for_kind(kind: &TabKind, pinned: bool) -> SavedTab {
    match kind {
        TabKind::Note(s) => SavedTab {
            kind: "note".to_owned(),
            path: Some(util::rel_display(&s.rel)),
            pinned,
        },
        TabKind::Canvas(s) => SavedTab {
            kind: "canvas".to_owned(),
            path: Some(util::rel_display(&s.rel)),
            pinned,
        },
        TabKind::Graph(s) => SavedTab {
            kind: if s.local { "graph-local".to_owned() } else { "graph".to_owned() },
            path: None,
            pinned,
        },
        TabKind::Asset(s) => SavedTab {
            kind: "asset".to_owned(),
            path: Some(util::rel_display(&s.rel)),
            pinned,
        },
    }
}

fn saved_node(node: &Node) -> SavedNode {
    match node {
        Node::Pane(p) => SavedNode::Pane {
            id: p.id,
            tabs: p
                .tabs
                .iter()
                .map(|t| saved_tab_for_kind(&t.kind, t.pinned))
                .collect(),
            active: p.active,
        },
        Node::Split {
            dir,
            children,
            fractions,
        } => SavedNode::Split {
            dir: *dir,
            children: children.iter().map(saved_node).collect(),
            fractions: fractions.clone(),
        },
    }
}

// ---------------------------------------------------------------------------
// Workspace runtime
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct ClosedTab {
    pub pane_id: u64,
    pub saved: SavedTab,
    pub index: usize,
}

pub struct Workspace {
    pub root: Node,
    pub active_pane: u64,
    pub next_id: u64,
    pub closed: Vec<ClosedTab>,
    pub dirty: bool,
}

impl Default for Workspace {
    fn default() -> Self {
        Self::new()
    }
}

impl Workspace {
    pub fn new() -> Self {
        let id = 1u64;
        Self {
            root: Node::Pane(Pane::new(id)),
            active_pane: id,
            next_id: 2,
            closed: Vec::new(),
            dirty: false,
        }
    }

    pub fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn pane_ids(&self) -> Vec<u64> {
        let mut out = Vec::new();
        self.root.pane_ids(&mut out);
        out
    }

    pub fn pane(&self, id: u64) -> Option<&Pane> {
        self.root.find_pane(id)
    }

    pub fn pane_mut(&mut self, id: u64) -> Option<&mut Pane> {
        self.root.find_pane_mut(id)
    }

    pub fn active_pane(&self) -> Option<&Pane> {
        self.pane(self.active_pane)
    }

    pub fn active_pane_mut(&mut self) -> Option<&mut Pane> {
        self.pane_mut(self.active_pane)
    }

    pub fn ensure_active_valid(&mut self) {
        let ids = self.pane_ids();
        if !ids.contains(&self.active_pane) {
            self.active_pane = ids.first().copied().unwrap_or(1);
        }
    }

    pub fn iter_panes(&self) -> Vec<&Pane> {
        let mut out = Vec::new();
        collect_panes(&self.root, &mut out);
        out
    }

    pub fn iter_panes_mut(&mut self) -> Vec<&mut Pane> {
        let mut out = Vec::new();
        collect_panes_mut(&mut self.root, &mut out);
        out
    }

    pub fn active_tab(&self) -> Option<&Tab> {
        self.active_pane().and_then(|p| p.active_tab())
    }

    pub fn active_tab_mut(&mut self) -> Option<&mut Tab> {
        let id = self.active_pane;
        self.pane_mut(id).and_then(|p| p.active_tab_mut())
    }

    pub fn active_note(&self) -> Option<&NoteTabState> {
        self.active_tab().and_then(|t| t.kind.note())
    }

    pub fn active_note_mut(&mut self) -> Option<&mut NoteTabState> {
        self.active_tab_mut().and_then(|t| t.kind.note_mut())
    }

    pub fn active_note_rel(&self) -> Option<PathBuf> {
        self.active_note().map(|n| n.rel.clone())
    }

    pub fn active_canvas_mut(&mut self) -> Option<&mut CanvasTabState> {
        self.active_tab_mut().and_then(|t| t.kind.canvas_mut())
    }

    pub fn active_graph_mut(&mut self) -> Option<&mut GraphTabState> {
        self.active_tab_mut().and_then(|t| t.kind.graph_mut())
    }

    pub fn active_asset_mut(&mut self) -> Option<&mut AssetTabState> {
        self.active_tab_mut().and_then(|t| t.kind.asset_mut())
    }

    pub fn note_tabs(&self) -> Vec<(u64, usize, PathBuf)> {
        let mut out = Vec::new();
        for pane in self.iter_panes() {
            for (idx, tab) in pane.tabs.iter().enumerate() {
                if let TabKind::Note(n) = &tab.kind {
                    out.push((pane.id, idx, n.rel.clone()));
                }
            }
        }
        out
    }

    pub fn find_note_tab(&self, rel: &Path) -> Option<(u64, usize)> {
        for pane in self.iter_panes() {
            for (idx, tab) in pane.tabs.iter().enumerate() {
                if let Some(p) = tab.kind.path() {
                    if p == rel && matches!(tab.kind, TabKind::Note(_)) {
                        return Some((pane.id, idx));
                    }
                }
                if let TabKind::Asset(a) = &tab.kind {
                    if a.rel == rel {
                        return Some((pane.id, idx));
                    }
                }
            }
        }
        None
    }

    pub fn focus_tab(&mut self, pane_id: u64, idx: usize, push_history: bool, rel: Option<&Path>) {
        if let Some(pane) = self.pane_mut(pane_id) {
            if idx < pane.tabs.len() {
                pane.active = idx;
                if push_history {
                    if let Some(rel) = rel {
                        pane.history_push(rel.to_path_buf());
                    }
                }
            }
        }
        self.active_pane = pane_id;
        self.dirty = true;
    }

    pub fn open_note(&mut self, vault: &Vault, rel: &Path, focus_existing: bool) -> Option<(u64, usize)> {
        self.open_note_flag(vault, rel, focus_existing, true)
    }

    /// Open a note; `push_history` is false when navigating Back/Forward.
    pub fn open_note_flag(
        &mut self,
        vault: &Vault,
        rel: &Path,
        focus_existing: bool,
        push_history: bool,
    ) -> Option<(u64, usize)> {
        let rel = util::clean_rel(rel);
        if focus_existing {
            if let Some((pane_id, idx)) = self.find_note_tab(&rel) {
                self.focus_tab(pane_id, idx, push_history, Some(&rel));
                return Some((pane_id, idx));
            }
        }
        let content = vault.read_text(&rel).ok()?;
        let tab = Tab::new(0, TabKind::Note(NoteTabState::new(rel.clone(), content)));
        self.add_tab_to_active(tab, &rel, push_history)
    }

    fn add_tab_to_active(&mut self, mut tab: Tab, history_rel: &Path, push_history: bool) -> Option<(u64, usize)> {
        let pane_id = self.active_pane;
        if self.pane(pane_id).is_none() {
            return None;
        }
        let id = self.alloc_id();
        tab.id = id;
        let pane = self.pane_mut(pane_id)?;
        let idx = pane.push_tab(tab, true);
        if push_history {
            pane.history_push(history_rel.to_path_buf());
        }
        self.dirty = true;
        Some((pane_id, idx))
    }

    /// Reopen the most recently closed tab into its old pane (or the active
    /// pane when that pane no longer exists).
    pub fn reopen_closed_tab(&mut self, vault: &Vault, settings: &Settings) -> Option<(u64, usize)> {
        let closed = self.closed.pop()?;
        let id = self.alloc_id();
        let tab = load_saved_tab(&closed.saved, vault, settings, id)?;
        let target = if self.pane(closed.pane_id).is_some() {
            closed.pane_id
        } else {
            self.active_pane
        };
        let pane = self.pane_mut(target)?;
        let idx = closed.index.min(pane.tabs.len());
        pane.tabs.insert(idx, tab);
        pane.active = idx;
        self.active_pane = target;
        self.dirty = true;
        Some((target, idx))
    }

    pub fn open_canvas(&mut self, vault: &Vault, rel: &Path) -> Option<(u64, usize)> {
        let rel = util::clean_rel(rel);
        for pane in self.iter_panes() {
            for (idx, tab) in pane.tabs.iter().enumerate() {
                if let TabKind::Canvas(c) = &tab.kind {
                    if c.rel == rel {
                        let pane_id = pane.id;
                        self.focus_tab(pane_id, idx, false, None);
                        return Some((pane_id, idx));
                    }
                }
            }
        }
        let doc = canvas::load_canvas(vault, &rel).unwrap_or_default();
        let tab = Tab::new(0, TabKind::Canvas(CanvasTabState::new(rel.clone(), doc)));
        let pane_id = self.active_pane;
        let id = self.alloc_id();
        let mut tab = tab;
        tab.id = id;
        let pane = self.pane_mut(pane_id)?;
        let idx = pane.push_tab(tab, true);
        self.dirty = true;
        Some((pane_id, idx))
    }

    pub fn open_graph(&mut self, settings: &Settings, local: bool) -> (u64, usize) {
        for pane in self.iter_panes() {
            for (idx, tab) in pane.tabs.iter().enumerate() {
                if let TabKind::Graph(g) = &tab.kind {
                    if g.local == local {
                        let pane_id = pane.id;
                        self.focus_tab(pane_id, idx, false, None);
                        return (pane_id, idx);
                    }
                }
            }
        }
        let id = self.alloc_id();
        let tab = Tab::new(id, TabKind::Graph(GraphTabState::new(local, settings)));
        let pane_id = self.active_pane;
        if let Some(pane) = self.pane_mut(pane_id) {
            let idx = pane.push_tab(tab, true);
            self.dirty = true;
            (pane_id, idx)
        } else {
            (pane_id, 0)
        }
    }

    pub fn open_asset(&mut self, rel: &Path) -> Option<(u64, usize)> {
        let rel = util::clean_rel(rel);
        for pane in self.iter_panes() {
            for (idx, tab) in pane.tabs.iter().enumerate() {
                if let TabKind::Asset(a) = &tab.kind {
                    if a.rel == rel {
                        let pane_id = pane.id;
                        self.focus_tab(pane_id, idx, false, None);
                        return Some((pane_id, idx));
                    }
                }
            }
        }
        let pane_id = self.active_pane;
        let id = self.alloc_id();
        let tab = Tab::new(id, TabKind::Asset(AssetTabState::new(rel)));
        let pane = self.pane_mut(pane_id)?;
        let idx = pane.push_tab(tab, true);
        self.dirty = true;
        Some((pane_id, idx))
    }

    /// Open any vault file: Markdown notes in the editor, canvases on the
    /// canvas, everything else in the asset viewer.
    pub fn open_path(&mut self, vault: &Vault, rel: &Path) -> Option<(u64, usize)> {
        let kind = vault
            .entries
            .get(rel)
            .map(|e| e.kind)
            .unwrap_or_else(|| FileKind::of(rel));
        match kind {
            FileKind::Markdown => self.open_note(vault, rel, true),
            FileKind::Canvas => self.open_canvas(vault, rel),
            _ => self.open_asset(rel),
        }
    }

    pub fn close_tab(&mut self, pane_id: u64, idx: usize) -> Option<ClosedTab> {
        let (closed, empty) = {
            let pane = self.pane_mut(pane_id)?;
            if idx >= pane.tabs.len() {
                return None;
            }
            let tab = pane.tabs.remove(idx);
            pane.active = pane.active.min(pane.tabs.len().saturating_sub(1));
            let saved = saved_tab_for_kind(&tab.kind, tab.pinned);
            let closed = ClosedTab {
                pane_id,
                saved,
                index: idx,
            };
            (closed, pane.tabs.is_empty())
        };
        self.closed.push(closed.clone());
        if self.closed.len() > 40 {
            self.closed.remove(0);
        }
        if empty && self.pane_ids().len() > 1 {
            self.remove_pane(pane_id);
        }
        self.ensure_active_valid();
        self.dirty = true;
        Some(closed)
    }

    pub fn remove_pane(&mut self, pane_id: u64) {
        let root = std::mem::replace(&mut self.root, Node::Pane(Pane::new(0)));
        let (maybe, _) = remove_pane_owned(root, pane_id);
        self.root = match maybe {
            Some(node) => node,
            None => {
                let id = self.alloc_id();
                Node::Pane(Pane::new(id))
            }
        };
        if matches!(&self.root, Node::Pane(p) if p.id == 0) {
            let id = self.alloc_id();
            self.root = Node::Pane(Pane::new(id));
        }
        self.ensure_active_valid();
    }

    /// Split `pane_id` and show a copy of its active tab in the new pane.
    pub fn split_pane(&mut self, pane_id: u64, dir: SplitDir, vault: &Vault, settings: &Settings) -> Option<u64> {
        let new_id = self.alloc_id();
        let mut new_pane = Pane::new(new_id);
        // Copy active tab.
        let copy_tab = {
            let pane = self.pane(pane_id)?;
            pane.active_tab().and_then(|tab| {
                let kind = match &tab.kind {
                    TabKind::Note(n) => {
                        let content = vault.read_text(&n.rel).unwrap_or_else(|_| n.content.clone());
                        Some(TabKind::Note(NoteTabState::new(n.rel.clone(), content)))
                    }
                    TabKind::Canvas(c) => Some(TabKind::Canvas(CanvasTabState::new(
                        c.rel.clone(),
                        c.doc.clone(),
                    ))),
                    TabKind::Graph(g) => Some(TabKind::Graph(GraphTabState::new(g.local, settings))),
                    TabKind::Asset(a) => Some(TabKind::Asset(AssetTabState::new(a.rel.clone()))),
                };
                kind
            })
        };
        if let Some(kind) = copy_tab {
            let tab_id = self.alloc_id();
            new_pane.push_tab(Tab::new(tab_id, kind), true);
        }
        let root = std::mem::replace(&mut self.root, Node::Pane(Pane::new(0)));
        let (node, _found) = split_tree(root, pane_id, new_pane, dir);
        self.root = match node {
            Node::Pane(p) if p.id == 0 => Node::Pane(Pane::new(self.alloc_id())),
            other => other,
        };
        self.active_pane = new_id;
        self.dirty = true;
        Some(new_id)
    }

    /// Split `pane_id` and move its active tab into the new pane.
    pub fn split_move_tab(&mut self, pane_id: u64, dir: SplitDir) -> Option<u64> {
        let new_id = self.alloc_id();
        let moved_tab = {
            let pane = self.pane_mut(pane_id)?;
            if pane.tabs.len() <= 1 {
                None
            } else {
                let idx = pane.active.min(pane.tabs.len() - 1);
                let tab = pane.tabs.remove(idx);
                pane.active = pane.active.min(pane.tabs.len().saturating_sub(1));
                Some(tab)
            }
        };
        let mut new_pane = Pane::new(new_id);
        if let Some(tab) = moved_tab {
            new_pane.push_tab(tab, true);
        }
        let root = std::mem::replace(&mut self.root, Node::Pane(Pane::new(0)));
        let (node, _) = split_tree(root, pane_id, new_pane, dir);
        self.root = match node {
            Node::Pane(p) if p.id == 0 => Node::Pane(Pane::new(self.alloc_id())),
            other => other,
        };
        self.active_pane = new_id;
        self.dirty = true;
        Some(new_id)
    }

    pub fn move_tab(&mut self, from_pane: u64, from_idx: usize, to_pane: u64, insert_idx: usize) {
        if from_pane == to_pane {
            if let Some(pane) = self.pane_mut(from_pane) {
                if from_idx < pane.tabs.len() {
                    let tab = pane.tabs.remove(from_idx);
                    let target = insert_idx.min(pane.tabs.len());
                    pane.tabs.insert(target, tab);
                    pane.active = target;
                }
            }
            self.dirty = true;
            return;
        }
        let moved = if let Some(pane) = self.pane_mut(from_pane) {
            if from_idx < pane.tabs.len() {
                let tab = pane.tabs.remove(from_idx);
                pane.active = pane.active.min(pane.tabs.len().saturating_sub(1));
                Some(tab)
            } else {
                None
            }
        } else {
            None
        };
        if let Some(tab) = moved {
            if let Some(dest) = self.pane_mut(to_pane) {
                let idx = insert_idx.min(dest.tabs.len());
                dest.tabs.insert(idx, tab);
                dest.active = idx;
            }
            let empty = self.pane(from_pane).map(|p| p.tabs.is_empty()).unwrap_or(false);
            if empty && self.pane_ids().len() > 1 {
                self.remove_pane(from_pane);
            }
            self.active_pane = to_pane;
            self.dirty = true;
        }
    }

    pub fn toggle_pin(&mut self, pane_id: u64, idx: usize) {
        if let Some(tab) = self
            .pane_mut(pane_id)
            .and_then(|p| p.tabs.get_mut(idx))
        {
            tab.pinned = !tab.pinned;
            self.dirty = true;
        }
    }

    pub fn to_saved(&self, ui: &UiPrefs) -> SavedWorkspace {
        SavedWorkspace {
            layout: Some(saved_node(&self.root)),
            active_pane: self.active_pane,
            next_id: self.next_id,
            ui: ui.clone(),
        }
    }

    pub fn from_saved(saved: &SavedWorkspace, vault: &Vault, settings: &Settings) -> (Self, UiPrefs) {
        let ui = saved.ui.clone();
        let mut ws = Workspace::new();
        ws.next_id = saved.next_id.max(2);
        if let Some(layout) = &saved.layout {
            if let Some(node) = load_node(layout, vault, settings, &mut ws.next_id) {
                ws.root = node;
            }
        }
        // Make sure IDs stay unique and sane.
        let ids = ws.pane_ids();
        if ids.is_empty() {
            let id = ws.alloc_id();
            ws.root = Node::Pane(Pane::new(id));
        }
        ws.active_pane = saved.active_pane;
        ws.ensure_active_valid();
        // Bump next_id past every id in the tree.
        let max_tab = ws
            .iter_panes()
            .into_iter()
            .flat_map(|p| p.tabs.iter().map(|t| t.id))
            .chain(ws.pane_ids().into_iter())
            .max()
            .unwrap_or(0);
        ws.next_id = ws.next_id.max(max_tab + 1);
        ws.dirty = false;
        (ws, ui)
    }

    pub fn load_from_disk(vault: &Vault, settings: &Settings) -> (Self, UiPrefs) {
        let path = vault.config_file(WORKSPACE_FILE);
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Ok(saved) = serde_json::from_str::<SavedWorkspace>(&text) {
                return Workspace::from_saved(&saved, vault, settings);
            }
        }
        (Workspace::new(), UiPrefs::default())
    }

    pub fn save_to_disk(&self, vault: &Vault, ui: &UiPrefs) -> Result<(), String> {
        let path = vault.config_file(WORKSPACE_FILE);
        let json = serde_json::to_string_pretty(&self.to_saved(ui)).map_err(|e| e.to_string())?;
        std::fs::write(path, json).map_err(|e| e.to_string())
    }

    pub fn unsaved_path(&self) -> Option<&Path> {
        self.iter_panes().into_iter()
            .flat_map(|p| &p.tabs)
            .find(|t| t.kind.is_dirty())
            .and_then(|t| t.kind.path())
    }

    /// Save every dirty note to disk; returns the number saved.
    pub fn save_all_dirty(&mut self, vault: &mut Vault) -> usize {
        let mut saved = 0usize;
        for pane in self.iter_panes_mut() {
            for tab in pane.tabs.iter_mut() {
                if let TabKind::Note(note) = &mut tab.kind {
                    if note.dirty {
                        if vault.write_note(&note.rel, &note.content).is_ok() {
                            note.saved = note.content.clone();
                            note.dirty = false;
                            saved += 1;
                        }
                    }
                } else if let TabKind::Canvas(canvas) = &mut tab.kind {
                    if canvas.dirty {
                        if canvas::save_canvas(vault, &canvas.rel, &canvas.doc).is_ok() {
                            canvas.saved_json = serde_json::to_string(&canvas.doc).unwrap_or_default();
                            canvas.dirty = false;
                            saved += 1;
                        }
                    }
                }
            }
        }
        saved
    }
}

fn collect_panes<'a>(node: &'a Node, out: &mut Vec<&'a Pane>) {
    match node {
        Node::Pane(p) => out.push(p),
        Node::Split { children, .. } => {
            for c in children {
                collect_panes(c, out);
            }
        }
    }
}

fn collect_panes_mut<'a>(node: &'a mut Node, out: &mut Vec<&'a mut Pane>) {
    match node {
        Node::Pane(p) => out.push(p),
        Node::Split { children, .. } => {
            for c in children {
                collect_panes_mut(c, out);
            }
        }
    }
}

fn load_node(node: &SavedNode, vault: &Vault, settings: &Settings, next_id: &mut u64) -> Option<Node> {
    match node {
        SavedNode::Pane { id, tabs, active } => {
            let mut pane = Pane::new((*id).max(1));
            *next_id = (*next_id).max(id + 1);
            for (i, saved) in tabs.iter().enumerate() {
                let tab_id = *next_id;
                *next_id += 1;
                if let Some(tab) = load_saved_tab(saved, vault, settings, tab_id) {
                    pane.push_tab(tab, false);
                } else {
                    let _ = i;
                }
            }
            if pane.tabs.is_empty() && tabs.is_empty() {
                // Keep an empty pane so the layout shape survives.
            }
            pane.active = (*active).min(pane.tabs.len().saturating_sub(1));
            Some(Node::Pane(pane))
        }
        SavedNode::Split {
            dir,
            children,
            fractions,
        } => {
            let mut loaded = Vec::new();
            for child in children {
                if let Some(node) = load_node(child, vault, settings, next_id) {
                    loaded.push(node);
                }
            }
            if loaded.is_empty() {
                return None;
            }
            let mut fracs = fractions.clone();
            if fracs.len() != loaded.len() {
                let n = loaded.len();
                fracs = vec![1.0 / n as f32; n];
            }
            normalize(&mut fracs);
            Some(Node::Split {
                dir: *dir,
                children: loaded,
                fractions: fracs,
            })
        }
    }
}

fn load_saved_tab(saved: &SavedTab, vault: &Vault, settings: &Settings, tab_id: u64) -> Option<Tab> {
    let kind = match saved.kind.as_str() {
        "note" => {
            let rel = PathBuf::from(saved.path.clone()?);
            let content = vault.read_text(&rel).ok()?;
            TabKind::Note(NoteTabState::new(rel, content))
        }
        "canvas" => {
            let rel = PathBuf::from(saved.path.clone()?);
            let doc = canvas::load_canvas(vault, &rel).ok()?;
            TabKind::Canvas(CanvasTabState::new(rel, doc))
        }
        "graph" => TabKind::Graph(GraphTabState::new(false, settings)),
        "graph-local" => TabKind::Graph(GraphTabState::new(true, settings)),
        "asset" => {
            let rel = PathBuf::from(saved.path.clone()?);
            TabKind::Asset(AssetTabState::new(rel))
        }
        _ => return None,
    };
    let mut tab = Tab::new(tab_id, kind);
    tab.pinned = saved.pinned;
    Some(tab)
}

// ---------------------------------------------------------------------------
// Bookmarks and named workspaces
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BookmarkKind {
    Note { path: PathBuf },
    Heading { path: PathBuf, heading: String },
    Canvas { path: PathBuf },
    Search { query: String },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Bookmark {
    pub kind: BookmarkKind,
    pub title: String,
    #[serde(default)]
    pub added: u64,
}

impl Bookmark {
    pub fn key(&self) -> String {
        match &self.kind {
            BookmarkKind::Note { path } => format!("note:{}", util::rel_key(path)),
            BookmarkKind::Heading { path, heading } => {
                format!("heading:{}#{}", util::rel_key(path), heading.to_lowercase())
            }
            BookmarkKind::Canvas { path } => format!("canvas:{}", util::rel_key(path)),
            BookmarkKind::Search { query } => format!("search:{}", query.to_lowercase()),
        }
    }
}

pub fn load_bookmarks(vault: &Vault) -> Vec<Bookmark> {
    std::fs::read_to_string(vault.config_file(BOOKMARKS_FILE))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn save_bookmarks(vault: &Vault, bookmarks: &[Bookmark]) {
    if let Ok(json) = serde_json::to_string_pretty(bookmarks) {
        let _ = std::fs::write(vault.config_file(BOOKMARKS_FILE), json);
    }
}

pub fn load_named_workspaces(vault: &Vault) -> BTreeMap<String, SavedWorkspace> {
    std::fs::read_to_string(vault.config_file(NAMED_WORKSPACES_FILE))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn save_named_workspaces(vault: &Vault, workspaces: &BTreeMap<String, SavedWorkspace>) -> Result<(), String> {
    let json = serde_json::to_string_pretty(workspaces).map_err(|e| e.to_string())?;
    std::fs::write(vault.config_file(NAMED_WORKSPACES_FILE), json).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vault_with_notes() -> (tempfile::TempDir, Vault, Settings) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("A.md"), "# A").unwrap();
        std::fs::write(dir.path().join("B.md"), "# B").unwrap();
        std::fs::write(dir.path().join("Board.canvas"), "{\"nodes\":[],\"edges\":[]}").unwrap();
        let vault = Vault::open(dir.path()).unwrap();
        let settings = Settings::default();
        (dir, vault, settings)
    }

    #[test]
    fn open_focus_split_close_and_move() {
        let (_d, vault, settings) = vault_with_notes();
        let mut ws = Workspace::new();
        let (pane, _) = ws.open_note(&vault, Path::new("A.md"), true).unwrap();
        ws.open_note(&vault, Path::new("B.md"), true).unwrap();
        ws.open_canvas(&vault, Path::new("Board.canvas")).unwrap();
        ws.open_graph(&settings, false);
        assert_eq!(ws.pane(pane).unwrap().tabs.len(), 4);
        // Split right copies the active (graph) tab.
        let new_pane = ws.split_pane(pane, SplitDir::Horizontal, &vault, &settings).unwrap();
        assert_eq!(ws.pane(new_pane).unwrap().tabs.len(), 1);
        assert_eq!(ws.pane_ids().len(), 2);
        // Moving a tab between panes.
        ws.move_tab(pane, 0, new_pane, 0);
        assert_eq!(ws.pane(pane).unwrap().tabs.len(), 3);
        assert_eq!(ws.pane(new_pane).unwrap().tabs.len(), 2);
        // Closing every tab in the second pane removes the pane.
        ws.close_tab(new_pane, 0);
        ws.close_tab(new_pane, 0);
        assert_eq!(ws.pane_ids().len(), 1);
        assert_eq!(ws.closed.len(), 2);
    }

    #[test]
    fn workspace_roundtrips_through_disk() {
        let (_d, vault, settings) = vault_with_notes();
        let mut ws = Workspace::new();
        ws.open_note(&vault, Path::new("A.md"), true).unwrap();
        ws.open_note(&vault, Path::new("B.md"), true).unwrap();
        ws.open_canvas(&vault, Path::new("Board.canvas")).unwrap();
        ws.split_pane(ws.active_pane, SplitDir::Vertical, &vault, &settings);
        let ui = UiPrefs {
            left_visible: false,
            right_sections: [("outline".to_owned(), false)].into_iter().collect(),
            ..Default::default()
        };
        ws.save_to_disk(&vault, &ui).unwrap();
        let (loaded, loaded_ui) = Workspace::load_from_disk(&vault, &settings);
        assert!(!loaded_ui.left_visible);
        assert_eq!(loaded_ui.right_sections["outline"], false);
        assert_eq!(loaded.pane_ids().len(), 2);
        let total_tabs: usize = loaded.iter_panes().iter().map(|p| p.tabs.len()).sum();
        assert_eq!(total_tabs, 4); // 3 tabs + copied split tab
    }

    #[test]
    fn bookmark_keys_are_stable() {
        let b = Bookmark {
            kind: BookmarkKind::Heading {
                path: PathBuf::from("Notes/A.md"),
                heading: "Part One".into(),
            },
            title: "A > Part One".into(),
            added: 0,
        };
        assert_eq!(b.key(), "heading:notes/a.md#part one");
        let json = serde_json::to_string(&b).unwrap();
        let back: Bookmark = serde_json::from_str(&json).unwrap();
        assert_eq!(back.key(), b.key());
    }
}

#[cfg(test)]
mod save_tests {
    use super::*;

    #[test]
    fn failed_save_keeps_edit_until_retry_succeeds() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = Vault::open(dir.path()).unwrap();
        let rel = Path::new("Idea.md");
        vault.write_note(rel, "first").unwrap();
        let mut ws = Workspace::new();
        ws.open_note(&vault, rel, true).unwrap();
        let note = ws.active_note_mut().unwrap();
        note.content = "second".into();
        note.dirty = true;
        let dest = dir.path().join(rel);
        std::fs::remove_file(&dest).unwrap();
        std::fs::create_dir(&dest).unwrap();
        assert_eq!(ws.save_all_dirty(&mut vault), 0);
        assert_eq!(ws.unsaved_path(), Some(rel));
        std::fs::remove_dir(&dest).unwrap();
        assert_eq!(ws.save_all_dirty(&mut vault), 1);
        assert_eq!(ws.unsaved_path(), None);
        assert_eq!(vault.read_text(rel).unwrap(), "second");
    }
}
