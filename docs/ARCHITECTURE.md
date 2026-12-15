# Architecture

Ruby Notes translates the architecture of **zword** — a shared engine driven by a
CLI, an MCP stdio server and an egui desktop client — onto a local Markdown
knowledge vault. This document maps every zword layer to its counterpart here.

## 1. zword → Ruby Notes layer map

| zword layer | Purpose in zword | Ruby Notes counterpart |
| --- | --- | --- |
| Engine (`src/*.rs` library) | Binary analysis, decompilation, cross-references, store, patches | `vault.rs`, `markdown.rs`, `search.rs`, `graph.rs`, `canvas.rs`, `templates.rs`, `export.rs`, `settings.rs`, `binary.rs` — vault indexing, Obsidian Markdown, search, link graph, Canvas, snapshots |
| CLI `zword` | Scriptable terminal interface with subcommands and JSON | `cli.rs` → `ruby-notes` (open GUI by default; `info/list/read/write/create/append/delete/move/search/backlinks/links/unresolved/tags/outline/graph/daily/templates/render-template/snapshots/restore/export/mcp`) |
| MCP server `zword-mcp` | Many agents share one analysis session over JSON-RPC stdio | `mcp.rs` + `src/bin/ruby-notes-mcp.rs` (handshake, tools, resources, prompts list, ping) |
| Desktop client `zword-gui` | eframe/egui front end; dense square theme; splits, tabs, quick open, palette, bookmarks, QA screenshots | `app.rs` + `app_ui.rs` + `app_modals.rs` + `theme.rs` + `dither.rs` + `widgets.rs` + `editor.rs` + `reader.rs` + `graph_view.rs` + `canvas_view.rs` |
| Worker/session model | GUI talks to the engine over MCP stdio | The GUI drives the engine in-process and watches the vault (`notify`), so the CLI/MCP and GUI share one store live |
| Screenshot QA (`--screenshot`) | Save a window capture and exit | `LaunchOptions::screenshot` + `frames` / `delay_ms` in `app.rs` |
| Design tokens (`theme/`) | Single source of colours/spacing/widgets | `theme.rs` (`Palette`, `ThemeKind`, fonts, egui style) + `widgets.rs` + `dither.rs` |

### What is deliberately different

* **In-process GUI**: zword's GUI speaks MCP to a separate server process. Ruby
  Notes embeds the engine directly (lower latency, one binary) and recovers the
  same multi-client behaviour with a filesystem watcher: edits made by
  `ruby-notes-mcp`/CLI are picked up by the GUI in < 1 s and open tabs reload.
* **Obsidian compatibility**: `.obsidian/*.json` settings are imported read-only;
  Ruby Notes state lives under `.ruby-notes/`. Notes remain plain Markdown.

## 2. Data flow

```
filesystem (Markdown, .canvas, assets)
        │
        ▼
Vault::rescan() ──► FileEntry map ──► FolderNode tree
        │                    │
        │                    ├─► NoteMeta (headings/tags/links/aliases/excerpt/words)
        │                    ├─► by_stem/by_rel/by_alias maps
        │                    ├─► backlinks / unresolved / tags
        │                    └─► stats
        ▼
front ends:
  • CLI commands          (cli.rs)      → print / JSON / files
  • MCP tools/resources   (mcp.rs)      → JSON-RPC over stdio
  • GUI tabs              (workspace.rs) → NoteTabState / CanvasTabState / GraphTabState / AssetTabState
```

* **Watcher**: `vault::watch_vault` sends relative paths; `app.rs::poll_watcher`
  debounces 300 ms, rescans, reloads clean tabs, warns when a dirty buffer
  changed on disk, refreshes Canvas/asset caches, and invalidates caches.
* **Writes**: `Vault::write_note` snapshots the old text, writes via a temp file
  + rename, re-parses the note and rebuilds derived maps. Canvas writes go
  through `canvas::save_canvas`.

## 3. GUI architecture

### State (`RubyNotesApp`, `app.rs`)

* `palette`, `textures`, `settings`, `global`, `vault`, `watcher`, `workspace`,
  `ui` (`UiPrefs`), `left_mode`, `image_cache`, `modal`, `search`, `quick`,
  `palette_state`, `bookmarks`, `named_workspaces`, `toasts`, `hover_preview`,
  `fs_pending`, caches, screenshot/QA counters.
* `eframe::App::ui` calls `frame(&mut Ui)`; panels are shown on the root `Ui`
  in order: top bar → status bar → ribbon (left strip) → left sidebar → right
  sidebar → central panel → modals → toasts → hover preview → tab drag.

### Actions (`Action` enum)

Every interaction is expressed as an `Action` (≈120 variants):

* UI code in `app_ui.rs` / `app_modals.rs` pushes actions into a frame-local
  `Vec<Action>`; shortcuts in `take_shortcuts` produce actions before the UI.
* `process_actions` dispatches them (`open path`, `save`, `split`, `new note`,
  `daily`, `export`, `restore snapshot`, `load workspace`, theme, plugin, …).
* The command palette is built from `commands()` — each `CommandEntry` wraps an
  `Action`, so palette, menus, ribbon and shortcuts are guaranteed consistent.

### Workspace model (`workspace.rs`)

* `Workspace { root: Node, active_pane, next_id, closed, dirty }`
* `Node::Pane(Pane)` or `Node::Split { dir, children, fractions }`; each pane has
  tabs and per-pane note history.
* `TabKind::Note(NoteTabState)` (content, saved copy, dirty, mode override,
  cursor/selection, pending jump, find state, autocomplete, editor galley cache),
  `Canvas(CanvasTabState)`, `Graph(GraphTabState)`, `Asset(AssetTabState)`.
* Persistence: `SavedWorkspace { layout: SavedNode, active_pane, next_id, ui }`
  written to `.ruby-notes/workspace.json`; named layouts to `workspaces.json`;
  bookmarks to `bookmarks.json`.
* Split dividers are draggable; tabs can be dragged between panes/tabs
  (`finish_tab_drag` maps pointer release to `MoveTab`).

### Editor (`editor.rs`)

* `show_note` renders inline title, optional find bar, then Reading view
  (`reader.rs`) or the editor (`show_editor`).
* **Layouter**: `build_live_job` walks the buffer split on `\n`, preserving every
  byte (asserted by unit test), styling headings, quotes, lists/tasks, fences
  (via `markdown::highlight_code`), inline emphasis/code/wiki-links/tags/math,
  and overlaying find matches. `build_source_job` is monospace + find overlays.
  Results are shaped once into `Arc<Galley>` and cached (`EditorCache` keyed by
  content hash, cursor line, palette signature, font family and size, mode, wrap width,
  pixels-per-point, find state).
* Line numbers, active row highlight and dithered gutter rule are painted from
  the output galley rows.
* Key handling: `Tab`/`Shift+Tab` indentation (preserves/adjusts selection),
  `Ctrl+B/I/K` wraps, autocomplete navigation/accept, auto-continuing lists and
  task items on Enter.
* Find/replace: plain or regex (`regex` crate), case toggle, replace one/all,
  match highlights, jumps switch Reading → Live Preview.
* Formatting commands (`LineOp`: heading, bullet/numbered/task list, quote,
  code block, rule, table, callout) are shared by shortcuts, menu and palette.

### Reading view (`reader.rs`)

* `markdown::parse` → `Block`/`Inline` tree (frontmatter, headings, paragraphs,
  fences, math, blockquotes, callouts, nested lists/tasks, tables, rules, HTML).
* Paragraphs are rendered as `LayoutJob` galleys via `markdown::build_job`;
  link hit-testing maps pointer → galley cursor → byte range → `LinkTarget`.
* Images use `ImageCache` (decoded once per vault path); note embeds render
  recursively (depth-limited); tables use `egui::Grid` inside horizontal scroll;
  code blocks have a language header, Copy button and highlighted body; task
  checkboxes toggle the source `[ ]`/`[x]` on the item's line.
* Hovering a link publishes the target for `show_hover_preview`.

### Graph (`graph.rs`, `graph_view.rs`)

* `build_graph(vault, filter)` resolves links, applies the search/orphans/
  attachments/local-depth filters, and dedupes undirected pairs.
* `GraphSim` stores positions/velocities keyed by path, seeds new nodes near
  placed neighbours (golden spiral fallback), runs a spatial-grid repulsion +
  spring + centre-gravity step (`alpha` cooling) and warms up 150 steps on
  rebuild so the first frame is already laid out.
* The view handles pan/zoom around the pointer, node dragging with pinning,
  click-to-open, double-click to focus a local graph, and a floating control
  panel (search, toggles, depth, zoom, fit, reheat).

### Canvas (`canvas.rs`, `canvas_view.rs`)

* `CanvasDoc` mirrors Obsidian's JSON (`nodes`, `edges`, `fromNode`…, flattened
  `extra` maps preserve unknown fields).
* The view converts world ↔ screen, draws the dot grid, cards (Markdown galley
  preview, note title+excerpt, image fit, link card, groups), bezier edges with
  arrows/labels, selection handles and resize grips.
* Dragging moves/resizes/connects; double-click opens an editing panel bound to
  the node kind; keyboard Delete removes selection; dirty canvases auto-save.

### Asset viewer (`app_ui.rs`, `binary.rs`)

* Images: decoded texture, fit/zoom controls, metadata.
* Other files: “Binary Peek” — magic detection and header parsing for ELF
  (class, endianness, machine, entry, program/section headers with names),
  PE (machine, image base, entry RVA→VA, subsystem, section table with R/W/X),
  Mach-O, PNG/JPEG/GIF/BMP, PDF, ZIP/GZIP/BZIP2/XZ/RAR, WASM, SQLite, UTF-8 text;
  first 256 bytes as hex; printable strings from the first 512 KiB.

## 4. Theming and pixel art

* `theme.rs`: seven dark and two light palettes with semantic tokens
  (`bg`, `panel`, `panel_hi`, `ember`, `flame`, `gold`, `crimson`, `blood`,
  `text*`, `border*`, `selection`, `code_bg`), fonts (Silkscreen pixel families,
  Monocraft for note text by default, Inter for the interface, JetBrains Mono for code), and a complete egui style
  (square corners, zero shadows, tight spacing, dark and light visuals).
* `dither.rs`: 4×4 Bayer thresholds; procedural textures rebuilt when theme /
  dither % / animations change — pixel grain tile, dithered heat band, 10-frame
  animated flame, 8×8 ruby logo (nearest-neighbour); `paint_heat_bar`,
  `paint_dither_rule`, `paint_dither_vline`; `Icon` enum with 60+ 8×8 ASCII-art
  pixel icons and `paint_icon`.
* Applied everywhere: panel grain overlay, dithered dividers and heat bars,
  section headers, gradient flame band on welcome, pixel tabs/ribbon, status bar.

## 5. Testing & QA

* **45 unit tests** across markdown, vault, search, settings, templates, export,
  canvas, binary, graph simulation, util, workspace persistence, MCP protocol and
  editor (live-job byte preservation, find/replace, formatting, indentation,
  autocomplete).
* **Screenshot QA**: `ruby-notes --vault V --open REL --view VIEW --screenshot
  out.png --frames N [--delay-ms M]` renders the requested state and exits.
  `docs/screenshots/` was generated this way from clean copies of
  `example-vault/`. The live-sync path was verified by opening a note in the GUI,
  rewriting it through `ruby-notes-mcp` while the window was open, and capturing
  the app showing the new content plus the “Synced 1 changed file(s)” toast.

## 6. Module dependency sketch

```
util ──► theme ──► dither ──► widgets ──┐
  │         │                           │
  ├──► markdown ◄── vault               │
  │        │          │                 │
  │        ├──► reader ◄── editor       │
  │        │       │        │           │
  │        │       └──► graph_view      │
  │        │       └──► canvas_view     │
  │        ├──► export                  │
  │        ├──► search ──► mcp ──► cli  │
  │        ├──► templates               │
  │        └──► binary                  │
  └──► settings ──► workspace ──► app* ◄┘
```
