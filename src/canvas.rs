//! Obsidian `.canvas` JSON documents: text cards, file cards, link cards,
//! groups and the edges between them. The GUI draws and edits them; this
//! module owns the schema, constructors and disk I/O.

use std::path::Path;

use egui::Vec2;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::theme::Palette;
use crate::vault::Vault;

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CanvasDoc {
    pub nodes: Vec<CanvasNode>,
    pub edges: Vec<CanvasEdge>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct CanvasNode {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subpath: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, Value>,
}

impl Default for CanvasNode {
    fn default() -> Self {
        Self {
            id: next_id("n"),
            kind: "text".to_owned(),
            x: 0.0,
            y: 0.0,
            width: 260.0,
            height: 140.0,
            color: None,
            text: None,
            file: None,
            subpath: None,
            url: None,
            label: None,
            extra: Default::default(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct CanvasEdge {
    pub id: String,
    #[serde(rename = "fromNode")]
    pub from_node: String,
    #[serde(rename = "fromSide")]
    pub from_side: String,
    #[serde(rename = "toNode")]
    pub to_node: String,
    #[serde(rename = "toSide")]
    pub to_side: String,
    #[serde(rename = "fromEnd", skip_serializing_if = "Option::is_none")]
    pub from_end: Option<String>,
    #[serde(rename = "toEnd", skip_serializing_if = "Option::is_none")]
    pub to_end: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, Value>,
}

impl Default for CanvasEdge {
    fn default() -> Self {
        Self {
            id: next_id("e"),
            from_node: String::new(),
            from_side: "right".to_owned(),
            to_node: String::new(),
            to_side: "left".to_owned(),
            from_end: None,
            to_end: Some("arrow".to_owned()),
            color: None,
            label: None,
            extra: Default::default(),
        }
    }
}

pub const SIDES: [&str; 4] = ["top", "right", "bottom", "left"];

pub fn side_vector(side: &str) -> Vec2 {
    match side {
        "top" => Vec2::new(0.0, -1.0),
        "bottom" => Vec2::new(0.0, 1.0),
        "left" => Vec2::new(-1.0, 0.0),
        _ => Vec2::new(1.0, 0.0),
    }
}

pub fn opposite_side(side: &str) -> &'static str {
    match side {
        "top" => "bottom",
        "bottom" => "top",
        "left" => "right",
        _ => "left",
    }
}

static ID_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// 16-hex-character id like Obsidian Canvas uses.
pub fn next_id(prefix: &str) -> String {
    let n = ID_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let t = crate::util::unix_millis() as u64;
    let mut h = t ^ (n.wrapping_mul(0x9e37_79b9_7f4a_7c15));
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h ^= h >> 33;
    let _ = prefix;
    format!("{:016x}", h)
}

impl CanvasDoc {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn node(&self, id: &str) -> Option<&CanvasNode> {
        self.nodes.iter().find(|n| n.id == id)
    }

    pub fn node_mut(&mut self, id: &str) -> Option<&mut CanvasNode> {
        self.nodes.iter_mut().find(|n| n.id == id)
    }

    pub fn edge(&self, id: &str) -> Option<&CanvasEdge> {
        self.edges.iter().find(|e| e.id == id)
    }

    pub fn edge_mut(&mut self, id: &str) -> Option<&mut CanvasEdge> {
        self.edges.iter_mut().find(|e| e.id == id)
    }

    pub fn add_text(&mut self, x: f32, y: f32, text: &str) -> String {
        let node = CanvasNode {
            id: next_id("text"),
            kind: "text".to_owned(),
            x,
            y,
            width: 280.0,
            height: 150.0,
            text: Some(text.to_owned()),
            ..Default::default()
        };
        let id = node.id.clone();
        self.nodes.push(node);
        id
    }

    pub fn add_file(&mut self, x: f32, y: f32, file: &str, subpath: Option<&str>) -> String {
        let node = CanvasNode {
            id: next_id("file"),
            kind: "file".to_owned(),
            x,
            y,
            width: 320.0,
            height: 220.0,
            file: Some(file.to_owned()),
            subpath: subpath.map(str::to_owned),
            ..Default::default()
        };
        let id = node.id.clone();
        self.nodes.push(node);
        id
    }

    pub fn add_link(&mut self, x: f32, y: f32, url: &str) -> String {
        let node = CanvasNode {
            id: next_id("link"),
            kind: "link".to_owned(),
            x,
            y,
            width: 320.0,
            height: 120.0,
            url: Some(url.to_owned()),
            ..Default::default()
        };
        let id = node.id.clone();
        self.nodes.push(node);
        id
    }

    pub fn add_group(&mut self, x: f32, y: f32, width: f32, height: f32, label: &str) -> String {
        let node = CanvasNode {
            id: next_id("group"),
            kind: "group".to_owned(),
            x,
            y,
            width,
            height,
            label: Some(label.to_owned()),
            ..Default::default()
        };
        let id = node.id.clone();
        self.nodes.push(node);
        id
    }

    pub fn remove_node(&mut self, id: &str) {
        self.nodes.retain(|n| n.id != id);
        self.edges.retain(|e| e.from_node != id && e.to_node != id);
    }

    pub fn remove_edge(&mut self, id: &str) {
        self.edges.retain(|e| e.id != id);
    }

    pub fn add_edge(&mut self, from: &str, from_side: &str, to: &str, to_side: &str) -> String {
        if from == to || from.is_empty() || to.is_empty() {
            return String::new();
        }
        let edge = CanvasEdge {
            id: next_id("edge"),
            from_node: from.to_owned(),
            from_side: from_side.to_owned(),
            to_node: to.to_owned(),
            to_side: to_side.to_owned(),
            ..Default::default()
        };
        let id = edge.id.clone();
        self.edges.push(edge);
        id
    }

    /// Minimum and maximum extents of every node.
    pub fn bounds(&self) -> (Vec2, Vec2) {
        let mut min = Vec2::new(f32::INFINITY, f32::INFINITY);
        let mut max = Vec2::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
        for n in &self.nodes {
            min.x = min.x.min(n.x);
            min.y = min.y.min(n.y);
            max.x = max.x.max(n.x + n.width);
            max.y = max.y.max(n.y + n.height);
        }
        if !min.x.is_finite() {
            (Vec2::ZERO, Vec2::ZERO)
        } else {
            (min, max)
        }
    }

    pub fn node_title<'a>(&'a self, node: &'a CanvasNode, fallback: &'a str) -> &'a str {
        if let Some(label) = &node.label {
            if !label.is_empty() {
                return label;
            }
        }
        if let Some(text) = &node.text {
            if !text.is_empty() {
                return text;
            }
        }
        if let Some(file) = &node.file {
            return file.rsplit('/').next().unwrap_or(file);
        }
        if let Some(url) = &node.url {
            return url;
        }
        fallback
    }
}

pub fn load_canvas(vault: &Vault, rel: &Path) -> Result<CanvasDoc, String> {
    let abs = vault.abs(rel);
    if !abs.exists() {
        return Ok(CanvasDoc::new());
    }
    let text = std::fs::read_to_string(&abs).map_err(|e| format!("cannot read canvas: {e}"))?;
    if text.trim().is_empty() {
        return Ok(CanvasDoc::new());
    }
    serde_json::from_str(&text).map_err(|e| format!("invalid canvas JSON: {e}"))
}

pub fn save_canvas(vault: &Vault, rel: &Path, doc: &CanvasDoc) -> Result<(), String> {
    let json = serde_json::to_string_pretty(doc).map_err(|e| e.to_string())?;
    crate::vault::atomic_write(&vault.abs(rel), json.as_bytes())
}

/// Obsidian canvas colour presets, mapped to the ember palette.
pub fn preset_color(code: &str, p: &Palette) -> egui::Color32 {
    match code.trim() {
        "1" => p.crimson,
        "2" => p.ember,
        "3" => p.gold,
        "4" => p.blood,
        "5" => p.flame,
        "6" => p.text_dim,
        other => parse_hex_color(other).unwrap_or(p.ember),
    }
}

pub fn parse_hex_color(s: &str) -> Option<egui::Color32> {
    let t = s.trim().strip_prefix('#')?;
    if t.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&t[0..2], 16).ok()?;
    let g = u8::from_str_radix(&t[2..4], 16).ok()?;
    let b = u8::from_str_radix(&t[4..6], 16).ok()?;
    Some(egui::Color32::from_rgb(r, g, b))
}

pub fn paint_color(code: Option<&str>, p: &Palette) -> egui::Color32 {
    match code {
        Some(c) if !c.trim().is_empty() => preset_color(c, p),
        _ => p.border,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn obsidian_canvas_json_roundtrips_and_preserves_extras() {
        let json = r##"{
          "nodes": [
            {"id":"a1","type":"text","x":10,"y":20,"width":300,"height":120,"text":"Hello","color":"2","unknownProp":42},
            {"id":"b2","type":"file","x":400,"y":0,"width":250,"height":200,"file":"Notes/Plan.md","subpath":"#Steps"},
            {"id":"g1","type":"group","x":-50,"y":-50,"width":800,"height":400,"label":"Group"}
          ],
          "edges": [
            {"id":"e1","fromNode":"a1","fromSide":"right","toNode":"b2","toSide":"left","label":"leads to","toEnd":"arrow"}
          ]
        }"##;
        let doc: CanvasDoc = serde_json::from_str(json).unwrap();
        assert_eq!(doc.nodes.len(), 3);
        assert_eq!(doc.edges.len(), 1);
        assert_eq!(doc.nodes[0].extra.get("unknownProp").and_then(|v| v.as_i64()), Some(42));
        assert_eq!(doc.nodes[1].subpath.as_deref(), Some("#Steps"));
        let dumped = serde_json::to_string(&doc).unwrap();
        assert!(dumped.contains("unknownProp"));
        assert!(dumped.contains("fromNode"));
        let doc2: CanvasDoc = serde_json::from_str(&dumped).unwrap();
        assert_eq!(doc2.nodes.len(), 3);
        assert_eq!(doc2.edges[0].label.as_deref(), Some("leads to"));
    }

    #[test]
    fn constructors_and_removal_keep_edges_consistent() {
        let mut doc = CanvasDoc::new();
        let a = doc.add_text(0.0, 0.0, "A");
        let b = doc.add_text(100.0, 0.0, "B");
        let e = doc.add_edge(&a, "right", &b, "left");
        assert_eq!(doc.edges.len(), 1);
        assert_eq!(doc.edge(&e).unwrap().from_node, a);
        doc.remove_node(&a);
        assert!(doc.edges.is_empty());
        assert_eq!(doc.nodes.len(), 1);
        let (min, max) = doc.bounds();
        assert_eq!(min, Vec2::new(100.0, 0.0));
        assert!(max.x > 100.0);
    }

    #[test]
    fn color_presets_and_hex() {
        let p = &crate::theme::EMBER;
        assert_eq!(preset_color("1", p), p.crimson);
        assert_eq!(preset_color("#ff0000", p), egui::Color32::from_rgb(255, 0, 0));
    }
}
