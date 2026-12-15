---
tags: [project, rust]
aliases: [Engine Architecture]
---
# Rust Engine

The engine is a single Rust library shared by three front ends:

- the **desktop app** (`ruby-notes`), built with eframe/egui
- the **CLI** (`ruby-notes info|list|search|write|…`)
- the **MCP server** (`ruby-notes-mcp`) used by AI agents

```
src/
  vault.rs      scan, index, backlinks, snapshots, trash
  markdown.rs   Obsidian-flavoured parser + HTML export
  editor.rs     Live Preview layouter, find/replace, formatting
  reader.rs     reading view renderer
  graph.rs      force-directed simulation
  canvas.rs     .canvas documents
  canvas_view.rs
  workspace.rs  tabs, split panes, persisted sessions
  mcp.rs        JSON-RPC MCP server
  cli.rs        agent-friendly CLI
  app*.rs       desktop UI, modals, commands
```

## Why it is fast

1. Notes are parsed once and cached by content hash.
2. The editor caches its shaped text galley per (content, cursor line, theme).
3. Search and indexing are plain Rust with no runtime.

See [[Projects/Ember Theme]] for the visual layer. Back to [[Home]].
