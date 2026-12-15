//! `ruby-notes-mcp`: an MCP (Model Context Protocol) stdio server over the
//! shared vault engine — the same architectural slot `zword-mcp` fills in
//! zword. JSON-RPC 2.0, one JSON message per line, logs on stderr only.

use std::io::{BufRead, Write};
use std::path::{Component, Path, PathBuf};

use serde_json::{Value, json};

use crate::canvas::{self, CanvasDoc};
use crate::graph::{GraphFilter, build_graph};
use crate::markdown;
use crate::search::{SearchOptions, search_vault};
use crate::settings::{GlobalConfig, Settings};
use crate::templates;
use crate::util;
use crate::vault::{FileKind, LinkResolution, Vault};

pub const SERVER_NAME: &str = "ruby-notes-mcp";
pub const PROTOCOL_VERSION: &str = "2025-06-18";
const RESOURCE_PREFIX: &str = "ruby-notes://vault/";

pub struct McpServer {
    pub vault: Vault,
    pub settings: Settings,
}

impl McpServer {
    pub fn new(vault: Vault) -> Self {
        let settings = Settings::load(&vault);
        Self { vault, settings }
    }

    pub fn handle(&mut self, message: &Value) -> Option<Value> {
        let id = message.get("id").cloned();
        let method = message.get("method").and_then(Value::as_str).unwrap_or("");
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        if method.starts_with("notifications/") {
            return None;
        }
        let result: Result<Value, (i64, String)> = match method {
            "" => Err((-32600, "Invalid Request: missing method".to_owned())),
            "initialize" => Ok(initialize_result(&params)),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": tool_definitions() })),
            "tools/call" => {
                let name = params
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let arguments = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                self.vault.rescan();
                match self.call_tool(&name, &arguments) {
                    Ok(value) => Ok(tool_result(value)),
                    Err(error) => Ok(json!({
                        "content": [{ "type": "text", "text": error }],
                        "isError": true
                    })),
                }
            }
            "resources/list" => {
                self.vault.rescan();
                Ok(self.resources_list(&params))
            }
            "resources/read" => match self.resources_read(&params) {
                Ok(value) => Ok(value),
                Err(error) => Err((-32602, error)),
            },
            "resources/templates/list" => Ok(json!({ "resourceTemplates": [] })),
            "prompts/list" => Ok(json!({ "prompts": [] })),
            "logging/setLevel" => Ok(json!({})),
            other => Err((-32601, format!("Method not found: {other}"))),
        };
        let id = id?;
        Some(match result {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err((code, message)) => json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": code, "message": message }
            }),
        })
    }

    fn call_tool(&mut self, name: &str, args: &Value) -> Result<Value, String> {
        match name {
            "list_notes" => self.tool_list_notes(args),
            "read_note" => self.tool_read_note(args),
            "write_note" => self.tool_write_note(args),
            "create_note" => self.tool_create_note(args),
            "append_note" => self.tool_append_note(args),
            "delete_note" => self.tool_delete_note(args),
            "move_note" => self.tool_move_note(args),
            "search_notes" => self.tool_search_notes(args),
            "backlinks" => self.tool_backlinks(args),
            "outgoing_links" => self.tool_outgoing_links(args),
            "unresolved_links" => self.tool_unresolved_links(),
            "list_tags" => self.tool_list_tags(),
            "outline" => self.tool_outline(args),
            "vault_info" => Ok(self.tool_vault_info()),
            "daily_note" => self.tool_daily_note(args),
            "list_templates" => self.tool_list_templates(),
            "render_template" => self.tool_render_template(args),
            "graph" => self.tool_graph(args),
            "snapshots_list" => self.tool_snapshots_list(args),
            "snapshot_restore" => self.tool_snapshot_restore(args),
            "read_canvas" => self.tool_read_canvas(args),
            "canvas_add_text" => self.tool_canvas_add_text(args),
            "canvas_add_file" => self.tool_canvas_add_file(args),
            "canvas_add_link" => self.tool_canvas_add_link(args),
            other => Err(format!("unknown tool: {other}")),
        }
    }

    // -----------------------------------------------------------------------
    // Tools
    // -----------------------------------------------------------------------

    fn tool_list_notes(&self, args: &Value) -> Result<Value, String> {
        let folder = str_arg(args, "folder").unwrap_or_default();
        let folder = folder.trim().trim_matches('/');
        let limit = usize_arg(args, "limit").unwrap_or(200).clamp(1, 5000);
        let offset = usize_arg(args, "offset").unwrap_or(0);
        let mut notes: Vec<&crate::vault::NoteMeta> = self
            .vault
            .notes
            .values()
            .filter(|n| {
                folder.is_empty()
                    || util::rel_key(&n.rel).starts_with(&format!("{}/", folder.to_lowercase()))
                    || util::rel_key(&n.rel) == folder.to_lowercase()
            })
            .collect();
        notes.sort_by(|a, b| util::rel_key(&a.rel).cmp(&util::rel_key(&b.rel)));
        let total = notes.len();
        let page: Vec<Value> = notes
            .into_iter()
            .skip(offset)
            .take(limit)
            .map(|n| {
                json!({
                    "path": util::rel_display(&n.rel),
                    "title": n.stem,
                    "aliases": n.aliases,
                    "tags": n.tags,
                    "words": n.words,
                    "modified": util::system_time_to_local(n.modified).format("%Y-%m-%d %H:%M:%S").to_string(),
                })
            })
            .collect();
        Ok(json!({ "total": total, "offset": offset, "count": page.len(), "notes": page }))
    }

    fn tool_read_note(&self, args: &Value) -> Result<Value, String> {
        let raw = req_str(args, "path")?;
        let rel = self.resolve_existing(&raw)?;
        let entry = self.vault.entries.get(&rel);
        if entry.map(|e| e.kind) != Some(FileKind::Markdown) {
            return Err(format!("{raw} is not a Markdown note"));
        }
        let content = self.vault.read_text(&rel)?;
        let note = self.vault.notes.get(&rel);
        Ok(json!({
            "path": util::rel_display(&rel),
            "content": content,
            "words": note.map(|n| n.words).unwrap_or(0),
            "aliases": note.map(|n| n.aliases.clone()).unwrap_or_default(),
            "tags": note.map(|n| n.tags.clone()).unwrap_or_default(),
            "headings": note.map(|n| n.headings.iter().map(|h| json!({"level": h.level, "text": h.text, "line": h.line})).collect::<Vec<_>>()).unwrap_or_default(),
            "backlink_count": self.vault.backlinks_for(&rel).len(),
        }))
    }

    fn tool_write_note(&mut self, args: &Value) -> Result<Value, String> {
        let raw = req_str(args, "path")?;
        let content = req_str(args, "content")?;
        let rel = self.clean_write_path(&raw)?;
        let existed = self.vault.abs(&rel).exists();
        self.vault.write_note(&rel, &content)?;
        Ok(json!({
            "path": util::rel_display(&rel),
            "bytes": content.len(),
            "created": !existed,
        }))
    }

    fn tool_create_note(&mut self, args: &Value) -> Result<Value, String> {
        let name = req_str(args, "name")?;
        let folder = str_arg(args, "folder").unwrap_or_default();
        let content = str_arg(args, "content").unwrap_or_default();
        let folder_rel = util::clean_rel(Path::new(folder.trim().trim_matches('/')));
        self.ensure_writable(&folder_rel)?;
        let file_name = util::ensure_md(&util::sanitize_file_name(&name));
        let rel = folder_rel.join(file_name);
        if self.vault.abs(&rel).exists() {
            return Err(format!("{} already exists; use write_note to update it", rel.display()));
        }
        self.vault.write_note(&rel, &content)?;
        Ok(json!({ "path": util::rel_display(&rel), "bytes": content.len() }))
    }

    fn tool_append_note(&mut self, args: &Value) -> Result<Value, String> {
        let raw = req_str(args, "path")?;
        let content = req_str(args, "content")?;
        let rel = self.clean_write_path(&raw)?;
        let mut existing = self.vault.read_text(&rel).unwrap_or_default();
        if !existing.is_empty() && !existing.ends_with('\n') {
            existing.push('\n');
        }
        existing.push_str(&content);
        self.vault.write_note(&rel, &existing)?;
        Ok(json!({ "path": util::rel_display(&rel), "bytes": existing.len() }))
    }

    fn tool_delete_note(&mut self, args: &Value) -> Result<Value, String> {
        let raw = req_str(args, "path")?;
        let rel = self.resolve_existing(&raw)?;
        let trash = bool_arg(args, "trash").unwrap_or(true);
        self.vault.delete_path(&rel, trash)?;
        Ok(json!({ "path": util::rel_display(&rel), "trashed": trash }))
    }

    fn tool_move_note(&mut self, args: &Value) -> Result<Value, String> {
        let from_raw = req_str(args, "from")?;
        let to_raw = req_str(args, "to")?;
        let from = self.resolve_existing(&from_raw)?;
        let mut to = self.clean_write_path(&to_raw)?;
        if util::is_markdown(&from) && to.extension().is_none() {
            to.set_extension("md");
        }
        let update_links = bool_arg(args, "update_links").unwrap_or(self.settings.files.always_update_links);
        self.vault.rename_path(&from, &to, update_links)?;
        Ok(json!({
            "from": util::rel_display(&from),
            "to": util::rel_display(&to),
            "links_updated": update_links,
        }))
    }

    fn tool_search_notes(&self, args: &Value) -> Result<Value, String> {
        let query = req_str(args, "query")?;
        let opts = SearchOptions {
            case_sensitive: bool_arg(args, "case_sensitive").unwrap_or(false),
            regex: bool_arg(args, "regex").unwrap_or(false),
            whole_word: bool_arg(args, "whole_word").unwrap_or(false),
        };
        let limit = usize_arg(args, "limit").unwrap_or(60).clamp(1, 500);
        let outcome = search_vault(&self.vault, &query, &opts, limit);
        let hits: Vec<Value> = outcome
            .hits
            .iter()
            .map(|h| {
                json!({
                    "path": util::rel_display(&h.rel),
                    "line": h.line,
                    "col": h.col,
                    "matched": h.matched,
                    "before": h.before,
                    "after": h.after,
                })
            })
            .collect();
        let mut out = json!({
            "query": query,
            "files_matched": outcome.files_matched,
            "total_hits": outcome.total_hits,
            "truncated": outcome.truncated,
            "hits": hits,
        });
        if let Some(err) = outcome.error {
            out["error"] = json!(err);
        }
        Ok(out)
    }

    fn tool_backlinks(&self, args: &Value) -> Result<Value, String> {
        let raw = req_str(args, "path")?;
        let rel = self.resolve_existing(&raw)?;
        let list: Vec<Value> = self
            .vault
            .backlinks_for(&rel)
            .iter()
            .map(|b| {
                json!({
                    "from": util::rel_display(&b.from),
                    "line": b.line,
                    "label": b.link_label,
                    "embed": b.embed,
                })
            })
            .collect();
        Ok(json!({ "path": util::rel_display(&rel), "backlinks": list, "count": list.len() }))
    }

    fn tool_outgoing_links(&self, args: &Value) -> Result<Value, String> {
        let raw = req_str(args, "path")?;
        let rel = self.resolve_existing(&raw)?;
        let links: Vec<Value> = self
            .vault
            .outgoing(&rel)
            .iter()
            .map(|l| {
                let (resolved, kind) = match self.vault.resolve_link(&rel, &l.target) {
                    LinkResolution::Note(p) => (Some(util::rel_display(&p)), "note"),
                    LinkResolution::Asset(p) => (Some(util::rel_display(&p)), "asset"),
                    LinkResolution::Unresolved => (None, "unresolved"),
                };
                json!({
                    "target": l.target,
                    "heading": l.heading,
                    "label": l.label,
                    "line": l.line,
                    "wiki": l.wiki,
                    "embed": l.embed,
                    "resolved": resolved,
                    "kind": kind,
                })
            })
            .collect();
        Ok(json!({ "path": util::rel_display(&rel), "links": links, "count": links.len() }))
    }

    fn tool_unresolved_links(&self) -> Result<Value, String> {
        let list: Vec<Value> = self
            .vault
            .unresolved
            .iter()
            .map(|(target, refs)| {
                json!({
                    "target": target,
                    "references": refs.iter().map(|(from, line)| json!({
                        "from": util::rel_display(from),
                        "line": line,
                    })).collect::<Vec<_>>()
                })
            })
            .collect();
        Ok(json!({ "unresolved": list, "count": list.len() }))
    }

    fn tool_list_tags(&self) -> Result<Value, String> {
        let mut tags: Vec<Value> = self
            .vault
            .tags
            .values()
            .map(|t| {
                json!({
                    "tag": t.name,
                    "count": t.count,
                    "notes": t.notes.iter().map(|p| util::rel_display(p)).collect::<Vec<_>>(),
                })
            })
            .collect();
        tags.sort_by(|a, b| {
            b["count"]
                .as_u64()
                .cmp(&a["count"].as_u64())
                .then(a["tag"].as_str().cmp(&b["tag"].as_str()))
        });
        Ok(json!({ "tags": tags, "count": tags.len() }))
    }

    fn tool_outline(&self, args: &Value) -> Result<Value, String> {
        let raw = req_str(args, "path")?;
        let rel = self.resolve_existing(&raw)?;
        let note = self
            .vault
            .notes
            .get(&rel)
            .ok_or_else(|| format!("{raw} is not a note"))?;
        let headings: Vec<Value> = note
            .headings
            .iter()
            .map(|h| json!({ "level": h.level, "text": h.text, "line": h.line }))
            .collect();
        Ok(json!({ "path": util::rel_display(&rel), "headings": headings }))
    }

    fn tool_vault_info(&self) -> Value {
        let stats = self.vault.stats();
        json!({
            "root": self.vault.root.display().to_string(),
            "notes": stats.notes,
            "files": stats.files,
            "words": stats.words,
            "links": stats.links,
            "tags": stats.tags,
            "unresolved_links": stats.unresolved,
            "orphans": stats.orphans,
            "total_bytes": stats.total_bytes,
            "settings": {
                "daily_folder": self.settings.daily.folder,
                "daily_format": self.settings.daily.format,
                "template_folder": self.settings.templates.folder,
                "new_file_location": format!("{:?}", self.settings.files.new_file_location),
            },
            "server": SERVER_NAME,
            "version": env!("CARGO_PKG_VERSION"),
        })
    }

    fn tool_daily_note(&mut self, args: &Value) -> Result<Value, String> {
        let dt = match str_arg(args, "date") {
            Some(raw) if !raw.trim().is_empty() => templates::parse_daily_date(&raw, &self.settings)
                .ok_or_else(|| format!("cannot parse date '{raw}'; use YYYY-MM-DD"))?,
            _ => util::now_local(),
        };
        let (rel, created) = templates::open_daily(&mut self.vault, &self.settings, dt)?;
        let content = self.vault.read_text(&rel).unwrap_or_default();
        Ok(json!({
            "path": util::rel_display(&rel),
            "created": created,
            "content": content,
        }))
    }

    fn tool_list_templates(&self) -> Result<Value, String> {
        let list: Vec<Value> = templates::list_templates(&self.vault, &self.settings)
            .iter()
            .map(|rel| {
                json!({
                    "path": util::rel_display(rel),
                    "name": rel.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(),
                })
            })
            .collect();
        Ok(json!({ "folder": self.settings.templates.folder, "templates": list }))
    }

    fn tool_render_template(&self, args: &Value) -> Result<Value, String> {
        let template = req_str(args, "template")?;
        let title = str_arg(args, "title").unwrap_or_default();
        let dt = match str_arg(args, "date") {
            Some(raw) if !raw.trim().is_empty() => templates::parse_daily_date(&raw, &self.settings)
                .ok_or_else(|| format!("cannot parse date '{raw}'"))?,
            _ => util::now_local(),
        };
        let content = templates::render_template_named(&self.vault, &self.settings, &template, &title, dt)?;
        Ok(json!({ "template": template, "title": title, "content": content }))
    }

    fn tool_graph(&self, args: &Value) -> Result<Value, String> {
        let local = match str_arg(args, "local_path") {
            Some(raw) if !raw.trim().is_empty() => {
                let rel = self.resolve_existing(&raw)?;
                let depth = usize_arg(args, "local_depth").unwrap_or(self.settings.graph.local_depth as usize) as u32;
                Some((rel, depth.clamp(1, 6)))
            }
            _ => None,
        };
        let filter = GraphFilter {
            query: str_arg(args, "query").unwrap_or_default(),
            show_orphans: bool_arg(args, "show_orphans").unwrap_or(true),
            show_attachments: bool_arg(args, "show_attachments").unwrap_or(false),
            local,
            show_tags: false,
        };
        let data = build_graph(&self.vault, &filter, None);
        let nodes: Vec<Value> = data
            .nodes
            .iter()
            .map(|n| {
                json!({
                    "path": util::rel_display(&n.rel),
                    "title": n.title,
                    "degree": n.degree,
                    "kind": format!("{:?}", n.kind).to_lowercase(),
                })
            })
            .collect();
        let edges: Vec<Value> = data
            .edges
            .iter()
            .map(|(a, b)| {
                json!({
                    "from": util::rel_display(&data.nodes[*a].rel),
                    "to": util::rel_display(&data.nodes[*b].rel),
                })
            })
            .collect();
        Ok(json!({ "nodes": nodes, "edges": edges }))
    }

    fn tool_snapshots_list(&self, args: &Value) -> Result<Value, String> {
        let raw = req_str(args, "path")?;
        let rel = self.resolve_existing(&raw)?;
        let snaps: Vec<Value> = self
            .vault
            .snapshots(&rel)
            .iter()
            .map(|s| {
                json!({
                    "id": s.id,
                    "modified": util::system_time_to_local(s.modified).format("%Y-%m-%d %H:%M:%S").to_string(),
                    "size": s.size,
                    "preview": s.preview,
                })
            })
            .collect();
        Ok(json!({ "path": util::rel_display(&rel), "snapshots": snaps }))
    }

    fn tool_snapshot_restore(&mut self, args: &Value) -> Result<Value, String> {
        let raw = req_str(args, "path")?;
        let id = req_str(args, "snapshot_id")?;
        let rel = self.resolve_existing(&raw)?;
        self.vault.restore_snapshot(&rel, &id)?;
        Ok(json!({ "path": util::rel_display(&rel), "snapshot_id": id, "restored": true }))
    }

    fn canvas_rel(&self, raw: &str) -> PathBuf {
        let mut rel = util::clean_rel(Path::new(raw.trim()));
        if rel.extension().is_none() {
            rel.set_extension("canvas");
        }
        rel
    }

    fn tool_read_canvas(&self, args: &Value) -> Result<Value, String> {
        let raw = req_str(args, "path")?;
        let rel = self.canvas_rel(&raw);
        if !self.vault.abs(&rel).exists() {
            return Err(format!("canvas not found: {}", rel.display()));
        }
        let doc = canvas::load_canvas(&self.vault, &rel)?;
        let mut value = serde_json::to_value(&doc).map_err(|e| e.to_string())?;
        value["path"] = json!(util::rel_display(&rel));
        Ok(value)
    }

    fn tool_canvas_add_text(&mut self, args: &Value) -> Result<Value, String> {
        let raw = req_str(args, "path")?;
        let text = req_str(args, "text")?;
        let rel = self.canvas_rel(&raw);
        let mut doc = canvas::load_canvas(&self.vault, &rel)?;
        let (x, y) = self.free_canvas_spot(&doc, f32_arg(args, "x"), f32_arg(args, "y"));
        let id = doc.add_text(x, y, &text);
        canvas::save_canvas(&self.vault, &rel, &doc)?;
        self.vault.rescan();
        Ok(json!({ "path": util::rel_display(&rel), "id": id, "x": x, "y": y }))
    }

    fn tool_canvas_add_file(&mut self, args: &Value) -> Result<Value, String> {
        let raw = req_str(args, "path")?;
        let file = req_str(args, "file")?;
        let rel = self.canvas_rel(&raw);
        let mut doc = canvas::load_canvas(&self.vault, &rel)?;
        let (x, y) = self.free_canvas_spot(&doc, f32_arg(args, "x"), f32_arg(args, "y"));
        let id = doc.add_file(x, y, &file, str_arg(args, "subpath").as_deref());
        canvas::save_canvas(&self.vault, &rel, &doc)?;
        self.vault.rescan();
        Ok(json!({ "path": util::rel_display(&rel), "id": id, "x": x, "y": y }))
    }

    fn tool_canvas_add_link(&mut self, args: &Value) -> Result<Value, String> {
        let raw = req_str(args, "path")?;
        let url = req_str(args, "url")?;
        let rel = self.canvas_rel(&raw);
        let mut doc = canvas::load_canvas(&self.vault, &rel)?;
        let (x, y) = self.free_canvas_spot(&doc, f32_arg(args, "x"), f32_arg(args, "y"));
        let id = doc.add_link(x, y, &url);
        canvas::save_canvas(&self.vault, &rel, &doc)?;
        self.vault.rescan();
        Ok(json!({ "path": util::rel_display(&rel), "id": id, "x": x, "y": y }))
    }

    fn free_canvas_spot(&self, doc: &CanvasDoc, x: Option<f32>, y: Option<f32>) -> (f32, f32) {
        if let (Some(x), Some(y)) = (x, y) {
            return (x, y);
        }
        let (_, max) = doc.bounds();
        let base_x = if doc.nodes.is_empty() { 0.0 } else { max.x + 60.0 };
        let base_y = if doc.nodes.is_empty() { 0.0 } else { 0.0 };
        (x.unwrap_or(base_x), y.unwrap_or(base_y))
    }

    // -----------------------------------------------------------------------
    // Resources
    // -----------------------------------------------------------------------

    fn resources_list(&self, params: &Value) -> Value {
        let offset = params
            .get("cursor")
            .and_then(Value::as_str)
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0);
        let page_size = 200usize;
        let notes: Vec<&PathBuf> = self.vault.notes.keys().collect();
        let slice: Vec<Value> = notes
            .iter()
            .skip(offset)
            .take(page_size)
            .map(|rel| {
                json!({
                    "uri": format!("{RESOURCE_PREFIX}{}", encode_component(&util::rel_display(rel))),
                    "name": rel.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(),
                    "description": format!("Markdown note at {}", util::rel_display(rel)),
                    "mimeType": "text/markdown",
                })
            })
            .collect();
        let mut out = json!({ "resources": slice });
        if offset + page_size < notes.len() {
            out["nextCursor"] = json!((offset + page_size).to_string());
        }
        out
    }

    fn resources_read(&self, params: &Value) -> Result<Value, String> {
        let uri = params
            .get("uri")
            .and_then(Value::as_str)
            .ok_or_else(|| "uri is required".to_owned())?;
        let encoded = uri
            .strip_prefix(RESOURCE_PREFIX)
            .ok_or_else(|| format!("unsupported resource uri: {uri}"))?;
        let decoded = decode_component(encoded);
        let rel = self.resolve_existing(&decoded)?;
        let text = self.vault.read_text(&rel)?;
        Ok(json!({
            "contents": [{
                "uri": uri,
                "mimeType": "text/markdown",
                "text": text,
            }]
        }))
    }

    // -----------------------------------------------------------------------
    // Path helpers
    // -----------------------------------------------------------------------

    fn clean_write_path(&self, raw: &str) -> Result<PathBuf, String> {
        let raw = raw.trim();
        if raw.is_empty() {
            return Err("path is required".to_owned());
        }
        let p = Path::new(raw);
        if p.components().any(|c| matches!(c, Component::ParentDir)) {
            return Err("path must not contain '..'".to_owned());
        }
        let rel = if p.is_absolute() {
            p.strip_prefix(&self.vault.root)
                .map_err(|_| format!("path is outside the vault: {raw}"))?
                .to_path_buf()
        } else {
            util::clean_rel(p)
        };
        if rel.as_os_str().is_empty() {
            return Err("path is empty".to_owned());
        }
        self.ensure_writable(&rel)?;
        let rel = if util::is_markdown(&rel) || rel.extension().is_some() {
            rel
        } else {
            rel.with_extension("md")
        };
        Ok(rel)
    }

    fn ensure_writable(&self, rel: &Path) -> Result<(), String> {
        if let Some(first) = rel.components().next() {
            let name = first.as_os_str().to_string_lossy();
            if name.starts_with('.') || name == "node_modules" {
                return Err(format!("refusing to write inside hidden folder '{name}'"));
            }
        }
        Ok(())
    }

    fn resolve_existing(&self, raw: &str) -> Result<PathBuf, String> {
        let raw = raw.trim();
        if raw.is_empty() {
            return Err("path is required".to_owned());
        }
        let p = Path::new(raw);
        let rel = if p.is_absolute() {
            p.strip_prefix(&self.vault.root)
                .map_err(|_| format!("path is outside the vault: {raw}"))?
                .to_path_buf()
        } else {
            util::clean_rel(p)
        };
        if self.vault.entries.contains_key(&rel) || self.vault.abs(&rel).exists() {
            return Ok(rel);
        }
        let key = util::rel_key(&rel);
        if let Some(found) = self.vault.by_rel_lower.get(&key) {
            return Ok(found.clone());
        }
        if let Some(found) = self.vault.by_rel_noext_lower.get(&key) {
            return Ok(found.clone());
        }
        if rel.extension().is_none() {
            let md_key = format!("{key}.md");
            if let Some(found) = self.vault.by_rel_lower.get(&md_key) {
                return Ok(found.clone());
            }
        }
        match self.vault.resolve_link(Path::new(""), raw) {
            LinkResolution::Note(found) | LinkResolution::Asset(found) => Ok(found),
            LinkResolution::Unresolved => Err(format!("not found: {raw}")),
        }
    }
}

// ---------------------------------------------------------------------------
// Protocol plumbing
// ---------------------------------------------------------------------------

pub fn initialize_result(params: &Value) -> Value {
    let client_version = params
        .get("protocolVersion")
        .and_then(Value::as_str)
        .unwrap_or(PROTOCOL_VERSION);
    json!({
        "protocolVersion": client_version,
        "capabilities": {
            "tools": { "listChanged": false },
            "resources": { "subscribe": false, "listChanged": false },
            "prompts": { "listChanged": false }
        },
        "serverInfo": { "name": SERVER_NAME, "version": env!("CARGO_PKG_VERSION") },
        "instructions": "Ruby Notes vault server. Use search_notes to find content, read_note for full Markdown, write_note/create_note/append_note to edit, backlinks/outgoing_links/unresolved_links to walk the link graph, outline/list_tags for structure, graph for the link graph, read_canvas/canvas_add_text for Obsidian canvases, and daily_note/render_template for capture workflows. Every tool returns JSON; paths are vault-relative."
    })
}

fn tool_result(value: Value) -> Value {
    let text = serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".to_owned());
    let mut out = json!({
        "content": [{ "type": "text", "text": text }],
        "isError": false
    });
    if value.is_object() || value.is_array() {
        out["structuredContent"] = value;
    }
    out
}

fn req_str(args: &Value, key: &str) -> Result<String, String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("missing required string argument '{key}'"))
}

fn str_arg(args: &Value, key: &str) -> Option<String> {
    args.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn bool_arg(args: &Value, key: &str) -> Option<bool> {
    args.get(key).and_then(Value::as_bool)
}

fn usize_arg(args: &Value, key: &str) -> Option<usize> {
    args.get(key).and_then(Value::as_u64).map(|v| v as usize)
}

fn f32_arg(args: &Value, key: &str) -> Option<f32> {
    args.get(key).and_then(Value::as_f64).map(|v| v as f32)
}

fn schema(properties: Value, required: &[&str]) -> Value {
    let mut s = json!({
        "type": "object",
        "properties": properties,
    });
    if !required.is_empty() {
        s["required"] = json!(required);
    }
    s
}

fn p_str(desc: &str) -> Value {
    json!({ "type": "string", "description": desc })
}

fn p_bool(desc: &str) -> Value {
    json!({ "type": "boolean", "description": desc })
}

fn p_num(desc: &str) -> Value {
    json!({ "type": "number", "description": desc })
}

pub fn tool_definitions() -> Value {
    json!([
        {
            "name": "vault_info",
            "description": "Vault overview: note/file/word/link/tag counts, orphans, unresolved links and active settings.",
            "inputSchema": schema(json!({}), &[]),
        },
        {
            "name": "list_notes",
            "description": "List Markdown notes (paged), optionally inside a folder.",
            "inputSchema": schema(json!({
                "folder": p_str("Vault-relative folder prefix to filter by."),
                "limit": p_num("Maximum notes to return (default 200, max 5000)."),
                "offset": p_num("Skip this many notes (default 0)."),
            }), &[]),
        },
        {
            "name": "read_note",
            "description": "Read one Markdown note: full content plus tags, aliases, headings and backlink count.",
            "inputSchema": schema(json!({
                "path": p_str("Vault-relative note path (with or without .md)."),
            }), &["path"]),
        },
        {
            "name": "write_note",
            "description": "Create or overwrite a Markdown note. Keeps a recoverable snapshot of the previous version.",
            "inputSchema": schema(json!({
                "path": p_str("Vault-relative path; '.md' is appended when there is no extension."),
                "content": p_str("Full Markdown content."),
            }), &["path", "content"]),
        },
        {
            "name": "create_note",
            "description": "Create a new note that must not already exist (fails if it does).",
            "inputSchema": schema(json!({
                "name": p_str("Note name, with or without .md."),
                "folder": p_str("Optional vault-relative folder."),
                "content": p_str("Optional initial Markdown content."),
            }), &["name"]),
        },
        {
            "name": "append_note",
            "description": "Append Markdown to a note, creating it if needed.",
            "inputSchema": schema(json!({
                "path": p_str("Vault-relative note path."),
                "content": p_str("Markdown to append."),
            }), &["path", "content"]),
        },
        {
            "name": "delete_note",
            "description": "Delete a note or attachment (moved to vault trash by default).",
            "inputSchema": schema(json!({
                "path": p_str("Vault-relative path."),
                "trash": p_bool("Move to .ruby-notes/trash instead of permanent delete (default true)."),
            }), &["path"]),
        },
        {
            "name": "move_note",
            "description": "Rename or move a note/folder, optionally rewriting wiki links across the vault.",
            "inputSchema": schema(json!({
                "from": p_str("Existing vault-relative path."),
                "to": p_str("New vault-relative path."),
                "update_links": p_bool("Rewrite links pointing at the old name (default from settings)."),
            }), &["from", "to"]),
        },
        {
            "name": "search_notes",
            "description": "Full-text search with Obsidian operators: path:, file:, tag:, -negation, quoted phrases, OR and /regex/.",
            "inputSchema": schema(json!({
                "query": p_str("Search query."),
                "case_sensitive": p_bool("Case-sensitive matching (default false)."),
                "regex": p_bool("Treat the plain query as a regular expression (default false)."),
                "whole_word": p_bool("Match whole words only (default false)."),
                "limit": p_num("Maximum hits (default 60, max 500)."),
            }), &["query"]),
        },
        {
            "name": "backlinks",
            "description": "Linked mentions of a note, with source paths and line numbers.",
            "inputSchema": schema(json!({ "path": p_str("Target note path.") }), &["path"]),
        },
        {
            "name": "outgoing_links",
            "description": "Links leaving a note with their resolution (note, asset or unresolved).",
            "inputSchema": schema(json!({ "path": p_str("Note path.") }), &["path"]),
        },
        {
            "name": "unresolved_links",
            "description": "All wiki-link targets that do not resolve to an existing file, grouped by target.",
            "inputSchema": schema(json!({}), &[]),
        },
        {
            "name": "list_tags",
            "description": "All tags in the vault with note counts and paths, busiest first.",
            "inputSchema": schema(json!({}), &[]),
        },
        {
            "name": "outline",
            "description": "Headings of a note with levels and line numbers.",
            "inputSchema": schema(json!({ "path": p_str("Note path.") }), &["path"]),
        },
        {
            "name": "daily_note",
            "description": "Open today's (or a given date's) daily note, creating it from the configured template.",
            "inputSchema": schema(json!({ "date": p_str("Optional date, YYYY-MM-DD.") }), &[]),
        },
        {
            "name": "list_templates",
            "description": "List the notes inside the configured templates folder.",
            "inputSchema": schema(json!({}), &[]),
        },
        {
            "name": "render_template",
            "description": "Render a template note with {{title}}, {{date}}, {{time}} and offsets such as {{date+1d:YYYY-MM-DD}}.",
            "inputSchema": schema(json!({
                "template": p_str("Template name or vault-relative path."),
                "title": p_str("Value for {{title}}."),
                "date": p_str("Optional date, YYYY-MM-DD."),
            }), &["template"]),
        },
        {
            "name": "graph",
            "description": "Link graph as nodes and edges; filter by query, include orphans/attachments, or scope to a local graph.",
            "inputSchema": schema(json!({
                "query": p_str("Optional title/path substring filter."),
                "show_orphans": p_bool("Include notes with no links (default true)."),
                "show_attachments": p_bool("Include embedded attachments (default false)."),
                "local_path": p_str("Center a local graph on this note."),
                "local_depth": p_num("Depth of the local graph (1-6)."),
            }), &[]),
        },
        {
            "name": "snapshots_list",
            "description": "List saved snapshots of a note (file recovery history).",
            "inputSchema": schema(json!({ "path": p_str("Note path.") }), &["path"]),
        },
        {
            "name": "snapshot_restore",
            "description": "Restore a note to a saved snapshot id.",
            "inputSchema": schema(json!({
                "path": p_str("Note path."),
                "snapshot_id": p_str("Snapshot id from snapshots_list."),
            }), &["path", "snapshot_id"]),
        },
        {
            "name": "read_canvas",
            "description": "Read an Obsidian .canvas document (nodes, edges, cards, groups).",
            "inputSchema": schema(json!({ "path": p_str("Canvas path; '.canvas' is appended if missing.") }), &["path"]),
        },
        {
            "name": "canvas_add_text",
            "description": "Add a text card to a canvas (creating the canvas if missing).",
            "inputSchema": schema(json!({
                "path": p_str("Canvas path."),
                "text": p_str("Markdown text for the card."),
                "x": p_num("Optional x world coordinate."),
                "y": p_num("Optional y world coordinate."),
            }), &["path", "text"]),
        },
        {
            "name": "canvas_add_file",
            "description": "Add a file/note card to a canvas.",
            "inputSchema": schema(json!({
                "path": p_str("Canvas path."),
                "file": p_str("Vault-relative file path for the card."),
                "subpath": p_str("Optional heading subpath such as #Steps."),
                "x": p_num("Optional x coordinate."),
                "y": p_num("Optional y coordinate."),
            }), &["path", "file"]),
        },
        {
            "name": "canvas_add_link",
            "description": "Add a URL link card to a canvas.",
            "inputSchema": schema(json!({
                "path": p_str("Canvas path."),
                "url": p_str("URL for the card."),
                "x": p_num("Optional x coordinate."),
                "y": p_num("Optional y coordinate."),
            }), &["path", "url"]),
        },
    ])
}

fn encode_component(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b'/') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn decode_component(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Resolve the vault for the MCP server binary: explicit --vault, env,
/// current directory (when it looks like a vault), or the last opened vault.
pub fn default_vault_root(explicit: Option<PathBuf>) -> Result<PathBuf, String> {
    if let Some(path) = explicit {
        return Ok(path);
    }
    if let Ok(path) = std::env::var("RUBY_NOTES_VAULT") {
        if !path.trim().is_empty() {
            return Ok(PathBuf::from(path));
        }
    }
    let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
    let looks_like_vault = cwd.join(".ruby-notes").is_dir()
        || cwd.join(".obsidian").is_dir()
        || std::fs::read_dir(&cwd)
            .map(|mut it| {
                it.any(|e| {
                    e.ok()
                        .map(|e| util::is_markdown(&e.path()))
                        .unwrap_or(false)
                })
            })
            .unwrap_or(false);
    if looks_like_vault {
        return Ok(cwd);
    }
    let global = crate::settings::load_global();
    if let Some(last) = global.last_vault {
        if last.is_dir() {
            return Ok(last);
        }
    }
    Err("no vault found: pass --vault PATH, set RUBY_NOTES_VAULT, or open a vault in the app first".to_owned())
}

/// Run the MCP server on stdin/stdout until EOF. Returns the process exit code.
pub fn serve_stdio(vault_root: PathBuf) -> i32 {
    let vault = match Vault::open(&vault_root) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("{SERVER_NAME}: {e}");
            return 1;
        }
    };
    let mut server = McpServer::new(vault);
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut out = std::io::BufWriter::new(stdout.lock());
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let message: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(e) => {
                let error = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": { "code": -32700, "message": format!("Parse error: {e}") }
                });
                let _ = writeln!(out, "{error}");
                let _ = out.flush();
                continue;
            }
        };
        if let Some(response) = server.handle(&message) {
            if serde_json::to_writer(&mut out, &response).is_err() {
                break;
            }
            let _ = out.write_all(b"\n");
            let _ = out.flush();
        }
    }
    0
}

/// Unused import guard: GlobalConfig is referenced by the binary through
/// `default_vault_root`; keep the type available for callers embedding us.
#[allow(dead_code)]
pub fn last_global_config() -> GlobalConfig {
    crate::settings::load_global()
}

/// Re-exported so embedders can silence unused warnings on markdown.
#[allow(dead_code)]
fn _markdown_used() {
    let _ = markdown::parse("x");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server() -> (tempfile::TempDir, McpServer) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("Alpha.md"), "# Alpha\n\nSee [[Beta]] and #topic.\n").unwrap();
        std::fs::write(dir.path().join("Beta.md"), "# Beta\n\nBody about rust. Back to [[Alpha]].\n").unwrap();
        let vault = Vault::open(dir.path()).unwrap();
        (dir, McpServer::new(vault))
    }

    fn call(server: &mut McpServer, tool: &str, args: Value) -> Value {
        let msg = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":tool,"arguments":args}});
        let resp = server.handle(&msg).unwrap();
        assert!(resp.get("error").is_none(), "{resp}");
        resp["result"].clone()
    }

    fn call_value(server: &mut McpServer, tool: &str, args: Value) -> Value {
        let result = call(server, tool, args);
        assert_eq!(result["isError"], false, "{result}");
        result["structuredContent"].clone()
    }

    #[test]
    fn handshake_and_tool_list() {
        let (_d, mut s) = server();
        let init = s
            .handle(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","clientInfo":{"name":"test","version":"1"}}}))
            .unwrap();
        assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(init["result"]["serverInfo"]["name"], SERVER_NAME);
        assert!(init["result"]["capabilities"]["tools"].is_object());
        // Notifications get no reply.
        assert!(s.handle(&json!({"jsonrpc":"2.0","method":"notifications/initialized"})).is_none());
        let list = s.handle(&json!({"jsonrpc":"2.0","id":2,"method":"tools/list"})).unwrap();
        let tools = list["result"]["tools"].as_array().unwrap();
        assert!(tools.len() >= 20);
        for expected in ["read_note", "search_notes", "backlinks", "graph", "daily_note", "read_canvas"] {
            assert!(tools.iter().any(|t| t["name"] == expected), "missing {expected}");
        }
        let ping = s.handle(&json!({"jsonrpc":"2.0","id":3,"method":"ping"})).unwrap();
        assert_eq!(ping["result"], json!({}));
        let bad = s.handle(&json!({"jsonrpc":"2.0","id":4,"method":"nope"})).unwrap();
        assert_eq!(bad["error"]["code"], -32601);
    }

    #[test]
    fn note_tools_roundtrip() {
        let (_d, mut s) = server();
        let info = call_value(&mut s, "vault_info", json!({}));
        assert_eq!(info["notes"], 2);

        let listed = call_value(&mut s, "list_notes", json!({}));
        assert_eq!(listed["total"], 2);

        let read = call_value(&mut s, "read_note", json!({"path": "Alpha"}));
        assert!(read["content"].as_str().unwrap().contains("[[Beta]]"));
        assert_eq!(read["backlink_count"], 1);

        let created = call_value(&mut s, "create_note", json!({"name": "Gamma", "folder": "notes", "content": "# Gamma\nLink [[Alpha]]\n"}));
        assert_eq!(created["path"], "notes/Gamma.md");
        let dup = call(&mut s, "create_note", json!({"name": "Gamma", "folder": "notes"}));
        assert_eq!(dup["isError"], true);

        let written = call_value(&mut s, "write_note", json!({"path": "Beta", "content": "# Beta 2\n\nRust and Cargo.\n"}));
        assert_eq!(written["created"], false);
        assert_eq!(written["path"], "Beta.md");

        let appended = call_value(&mut s, "append_note", json!({"path": "Beta", "content": "More."}));
        assert_eq!(appended["bytes"], 31);
        assert!(s.vault.read_text(Path::new("Beta.md")).unwrap().ends_with("More."));

        let search = call_value(&mut s, "search_notes", json!({"query": "rust", "limit": 10}));
        assert_eq!(search["files_matched"], 1);
        assert_eq!(search["hits"][0]["path"], "Beta.md");

        let search_path = call_value(&mut s, "search_notes", json!({"query": "path:notes"}));
        assert_eq!(search_path["files_matched"], 1);

        let back = call_value(&mut s, "backlinks", json!({"path": "Alpha"}));
        assert_eq!(back["count"], 1);
        let outgoing = call_value(&mut s, "outgoing_links", json!({"path": "Alpha"}));
        assert_eq!(outgoing["links"][0]["kind"], "note");
        let outline = call_value(&mut s, "outline", json!({"path": "Alpha"}));
        assert_eq!(outline["headings"][0]["text"], "Alpha");

        let moved = call_value(&mut s, "move_note", json!({"from": "Beta", "to": "Delta"}));
        assert_eq!(moved["to"], "Delta.md");
        assert!(s.vault.read_text(Path::new("Alpha.md")).unwrap().contains("[[Delta]]"));

        let tags = call_value(&mut s, "list_tags", json!({}));
        assert_eq!(tags["tags"][0]["tag"], "topic");

        let snaps = call_value(&mut s, "snapshots_list", json!({"path": "Delta"}));
        assert_eq!(snaps["snapshots"].as_array().unwrap().len(), 2);

        let deleted = call_value(&mut s, "delete_note", json!({"path": "Delta"}));
        assert_eq!(deleted["trashed"], true);
        assert!(!s.vault.abs(Path::new("Delta.md")).exists());
    }

    #[test]
    fn canvas_graph_daily_and_resources() {
        let (_d, mut s) = server();
        let added = call_value(&mut s, "canvas_add_text", json!({"path": "board", "text": "Hello canvas"}));
        assert_eq!(added["path"], "board.canvas");
        let added2 = call_value(&mut s, "canvas_add_file", json!({"path": "board.canvas", "file": "Alpha.md", "x": 400.0, "y": 0.0}));
        assert!(added2["id"].as_str().unwrap().len() == 16);
        let read = call_value(&mut s, "read_canvas", json!({"path": "board"}));
        assert_eq!(read["nodes"].as_array().unwrap().len(), 2);
        assert_eq!(read["nodes"][0]["text"], "Hello canvas");

        let graph = call_value(&mut s, "graph", json!({}));
        assert_eq!(graph["nodes"].as_array().unwrap().len(), 2);
        assert_eq!(graph["edges"].as_array().unwrap().len(), 1);
        let local = call_value(&mut s, "graph", json!({"local_path": "Alpha", "local_depth": 1}));
        assert_eq!(local["nodes"].as_array().unwrap().len(), 2);

        let daily = call_value(&mut s, "daily_note", json!({"date": "2026-12-15"}));
        assert_eq!(daily["path"], "2026-12-15.md");
        assert_eq!(daily["created"], true);
        let daily_again = call_value(&mut s, "daily_note", json!({"date": "2026-12-15"}));
        assert_eq!(daily_again["created"], false);

        let resources = s.handle(&json!({"jsonrpc":"2.0","id":9,"method":"resources/list"})).unwrap();
        let list = resources["result"]["resources"].as_array().unwrap();
        assert!(list.len() >= 2);
        let uri = list[0]["uri"].as_str().unwrap().to_owned();
        let read_res = s.handle(&json!({"jsonrpc":"2.0","id":10,"method":"resources/read","params":{"uri":uri}})).unwrap();
        assert!(read_res["result"]["contents"][0]["text"].is_string());
    }

    #[test]
    fn rejects_traversal_and_unknown_tools() {
        let (_d, mut s) = server();
        let bad = call(&mut s, "read_note", json!({"path": "../../etc/passwd"}));
        assert_eq!(bad["isError"], true);
        let bad = call(&mut s, "write_note", json!({"path": ".obsidian/app.json", "content": "x"}));
        assert_eq!(bad["isError"], true);
        let unknown = call(&mut s, "nope", json!({}));
        assert_eq!(unknown["isError"], true);
    }
}
