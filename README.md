# Ruby Notes · RubyAI Performance

**A native Markdown notebook for Linux, written in Rust.**

[Website & interactive demo](https://theabsoluteinterface.github.io/rubyai-performance-notes/) · [Download for Linux](https://github.com/TheAbsoluteInterface/rubyai-performance-notes/releases/latest) · [Agent API](docs/AGENT_API.md)

Ruby Notes is a complete, local-first Markdown note-taking application: Markdown Live Preview, Reading view, wiki links, backlinks, graph, Canvas, daily notes, templates, search, file recovery, workspaces — plus an MCP server and CLI so AI agents share the same vault live with the desktop app.

The architecture is translated from [zword](https://github.com/sai2fast/zword) (`engine ↔ CLI ↔ MCP server ↔ egui desktop client`) and rebuilt for a Markdown vault. Everything is plain Rust on top of `eframe`/`egui` — no Electron, no JavaScript runtime, no JVM, no Python.

<p align="center">
  <img src="docs/screenshots/01-welcome.png" alt="Ruby Notes welcome screen" width="860">
</p>

<p align="center">
  <img src="docs/screenshots/02-home-live.png" alt="Live Preview editor" width="420">
  <img src="docs/screenshots/03-home-reading.png" alt="Reading view" width="420">
</p>
<p align="center">
  <img src="docs/screenshots/04-graph.png" alt="Graph view" width="420">
  <img src="docs/screenshots/05-canvas.png" alt="Canvas board" width="420">
</p>

## Install on Linux

**[Download Ruby Notes for Linux x86-64](https://github.com/TheAbsoluteInterface/rubyai-performance-notes/releases/latest/download/Ruby-Notes-Linux-x86_64.run)** · [Releases and SHA-256 checksums](https://github.com/TheAbsoluteInterface/rubyai-performance-notes/releases/latest)

On a recent Linux desktop (Wayland or X11, OpenGL, glibc 2.35+), download the `.run` file, then run this in the download folder:

```sh
bash Ruby-Notes-Linux-x86_64.run
```

No Rust toolchain, network connection or `sudo` is needed for the downloaded installer. It installs for the current user under `~/.local/bin` and the user data directory, and adds a **Ruby Notes** menu entry and a desktop shortcut if you have a Desktop folder. Add `--no-desktop` to skip the shortcut. Rerun the installer to update. Ruby Notes is separate from RubyAI Synchrony (`ruby-vault`).

### First minute

1. Launch **Ruby Notes** from your desktop or applications menu. Choose **Start Taking Notes** for a personal `Ruby Notes` folder under Documents, or **Open Folder as Vault** to work with existing Markdown notes.
2. Type in the welcome note or press **Ctrl+N** for a new one. **Ctrl+O** finds notes; **Ctrl+P** lists commands.
3. Click **Quit** in the top bar, press **Ctrl+Q** or close the window. The app saves changes and normally resumes your last folder and tabs. If a note or canvas cannot be saved, the app stays open so you can fix the problem and retry.

Use **File → Switch vault** to change folders or **File → Close vault** to return to the welcome screen. For a fresh folder choice at launch, right-click the menu entry and choose **Choose a notes folder**, or run `~/.local/bin/ruby-notes --view welcome`.

Use **Open With → Ruby Notes** on a Markdown file. The nearest `.ruby-notes` or `.obsidian` folder identifies the vault; otherwise the file's parent becomes the vault. Ruby Notes indexes that folder recursively and writes `.ruby-notes/` there. For a private collection, use a dedicated folder.

To remove the app and launchers, run `~/.local/bin/ruby-notes-uninstall`. It keeps notes, vault state and settings.

### Fonts and themes

Click **Aa** in the top bar or choose **Settings → Appearance**. Preview fonts, adjust the size from 11 to 26 px, or pick a color swatch. No restart or separate font installation is needed.

- **[Monocraft](https://github.com/IdreesInc/Monocraft)** is the default note font, including in older vaults without a font preference. Choose Inter, Source Serif 4, JetBrains Mono or Silkscreen instead. **Reset Font** returns to Monocraft at 15 px.
- **Dark:** Ember, Molten, Crimson, Tide, Orchid, Jade, Sakura. **Light:** Paper, Frost. You can also press **Ctrl+P** and type `Theme:`.
- Choices are saved per vault. Changing appearance on the welcome screen sets defaults for new vaults. The font applies to note text in Live Preview, Source, Reading and Markdown canvas cards. Code styling and pixel headings keep their distinct faces.

[Try the palettes](https://theabsoluteinterface.github.io/rubyai-performance-notes/#themes) · [Try the fonts](https://theabsoluteinterface.github.io/rubyai-performance-notes/#type)

### From source

Use a current stable Rust toolchain, Linux build tools and `pkg-config`:

```sh
git clone https://github.com/TheAbsoluteInterface/rubyai-performance-notes.git
cd rubyai-performance-notes
./scripts/install.sh
```

For development, `cargo run --locked -- example-vault --open Home.md` launches the sample vault. Run `cargo test --locked` for tests and `./scripts/package.sh` to create an offline installer for the build host in `target/dist/`. On older systems, build from source if the prebuilt release needs a newer glibc.

## What it does

| Area | Highlights |
| --- | --- |
| **Vaults** | Open any folder of Markdown. Existing `.obsidian` settings (`app.json`, `appearance.json`, `daily-notes.json`, `templates.json`) are imported **read-only**. Ruby Notes keeps its own state in `.ruby-notes/` (config, workspace, snapshots, trash, bookmarks, named workspaces). |
| **Editor** | Live Preview (syntax-styled Markdown in the buffer: headings, bold/italic, inline code, highlights, strikes, wiki links, tags, lists, tasks, fences with code highlighting, frontmatter), Source mode, Reading view. Line numbers, active-line highlight, formatting shortcuts, auto-continuing lists/tasks, Tab/Shift+Tab indentation, wiki-link / heading / tag autocomplete. |
| **Reading view** | Rich renderer for all Obsidian Markdown: headings in pixel type, bold/italic/highlight/strike, inline code, fenced code with language highlighting + Copy, blockquotes, callouts (note/tip/warning/success/…), nested lists, interactive task checkboxes, tables, rules, math blocks, HTML source cards, properties card, clickable wiki/Markdown links with hover preview, images with sizing, and recursive note embeds (`![[Note]]`). |
| **Links** | Obsidian-compatible resolution (vault-relative → relative to the note → basename anywhere, preferring same folder). Aliases, `[[Note#Heading]]`, `![[Note#Heading|alias]]`, Markdown `.md` links. Backlinks, outgoing links with resolution, unlinked mentions, unresolved-link tracking, link rewriting on rename. |
| **Search** | Full-text line search with operators: `path:`, `file:`, `tag:`, `-negation`, `"quoted phrases"`, `OR`, `/regex/`. Case/regex/whole-word toggles, highlighted snippets, open-at-line. Debounced background execution. |
| **Navigation** | Quick switcher (`Ctrl+O`) with fuzzy ranking over titles, aliases and paths; create a new note (even in subfolders with `folder/name`) by typing a missing name. Command palette (`Ctrl+P`) with every command, categories and hotkeys. |
| **Graph** | Force-directed global graph and local graph (depth 1–5), pan/zoom, draggable nodes, search filter, orphans/attachments/arrows/labels toggles, settings for forces & node size, double-click to focus a local graph. |
| **Canvas** | Opens and saves Obsidian `.canvas` JSON (nodes/edges, unknown properties preserved). Text cards (Markdown preview), note cards with excerpt, image cards, link cards, groups; drag, resize, connect via side handles (bezier edges with arrows/labels), colour presets, snap-to-grid, zoom/pan, inline editing panel, add text/note/link/group from the toolbar. |
| **Tabs & panes** | Browser-style tabs (pin, dirty dot, middle-click close, context menu), draggable tabs to reorder/move between panes, recursive horizontal/vertical splits with draggable dividers, Back/Forward history, reopen closed tab (`Ctrl+Shift+T`). Session persistence. |
| **Outputs** | Standalone ember-themed HTML export for the current note (+ assets) or the whole vault (+ index page). |
| **Core plugins** | Toggleable built-ins mirroring Obsidian's core set: Files, Search, Quick switcher, Command palette, Graph, Backlinks, Outline, Tags, Bookmarks, Canvas, Daily notes, Templates, Properties, File recovery (snapshots), Workspaces, Random note, Word count, Hover preview (page preview), Outgoing links. |
| **File recovery** | Every save snapshots the previous version to `.ruby-notes/snapshots/<hash>/`. Restore/delete from the File recovery modal. Deleting files moves them to `.ruby-notes/trash/`. |
| **Agents** | `ruby-notes` CLI + `ruby-notes-mcp` MCP stdio server (`initialize`, `tools/list`, `tools/call`, `resources/list`, `resources/read`, `ping`). 24 tools: read/write/create/append/delete/move notes, search, backlinks, outgoing/unresolved links, tags, outline, vault_info, daily_note, templates, graph, snapshots, canvas tools. External edits appear in the open app in under a second via the filesystem watcher. |
| **Look** | Nine palettes and five note fonts, with Monocraft as the default, ordered Bayer dithering (2px pixel grain, heat bands, animated dithered flames), 60+ hand-drawn 8×8 pixel icons, 8×8 ruby icon as logo/app icon, Silkscreen pixel display font. |

### Screenshots

| | |
| --- | --- |
| ![Command palette](docs/screenshots/07-command-palette.png) | ![Quick switcher](docs/screenshots/08-quick-switcher.png) |
| ![Search](docs/screenshots/09-search.png) | ![Settings](docs/screenshots/06-settings-appearance.png) |

## Using it from an agent

The same Rust engine is exposed three ways: the library (`ruby_notes`), the CLI and the MCP server. All three operate directly on the vault on disk — the desktop app watches the vault and syncs open tabs automatically, so a human and one or more agents can work together live.

### MCP server (stdio)

```sh
ruby-notes-mcp --vault "/path/to/vault"
# or
ruby-notes mcp --vault "/path/to/vault"
```

Example client configuration:

```json
{
  "mcpServers": {
    "ruby-notes": {
      "command": "/path/to/ruby-notes-mcp",
      "args": ["--vault", "/path/to/vault"]
    }
  }
}
```

The vault can also come from `RUBY_NOTES_VAULT` or the last vault opened in the app.

Tools: `vault_info`, `list_notes`, `read_note`, `write_note`, `create_note`, `append_note`, `delete_note`, `move_note`, `search_notes`, `backlinks`, `outgoing_links`, `unresolved_links`, `list_tags`, `outline`, `daily_note`, `list_templates`, `render_template`, `graph`, `snapshots_list`, `snapshot_restore`, `read_canvas`, `canvas_add_text`, `canvas_add_file`, `canvas_add_link`. Notes are also exposed as MCP resources (`ruby-notes://vault/<path>`). Results carry human-readable text plus `structuredContent` JSON.

### CLI

```sh
ruby-notes --vault ~/Notes info
ruby-notes --vault ~/Notes list Projects --json
ruby-notes --vault ~/Notes search "tag:#project path:work" --json
ruby-notes --vault ~/Notes read Home.md
ruby-notes --vault ~/Notes write inbox/Idea.md --content "# Idea"
ruby-notes --vault ~/Notes create "Meeting notes" --folder inbox
echo "more text" | ruby-notes --vault ~/Notes append inbox/Idea.md --stdin
ruby-notes --vault ~/Notes move inbox/Idea.md Projects/Idea.md
ruby-notes --vault ~/Notes delete inbox/Idea.md            # to .ruby-notes/trash
ruby-notes --vault ~/Notes backlinks Home.md
ruby-notes --vault ~/Notes links Home.md --json
ruby-notes --vault ~/Notes graph --json
ruby-notes --vault ~/Notes daily --date 2026-12-15
ruby-notes --vault ~/Notes render-template meeting --title Sync
ruby-notes --vault ~/Notes snapshots Home.md
ruby-notes --vault ~/Notes export --all /tmp/site
ruby-notes --vault ~/Notes export Home.md /tmp/site
```

`ruby-notes --help` lists every command and option. Every headless command accepts `--json`.

### GUI launch options (QA / scripting)

```
ruby-notes [VAULT] [--open REL] [--view VIEW] [--screenshot PATH --frames N --delay-ms N] [--width W --height H]
VIEW: graph | local-graph | reading | daily | quick | palette | templates | workspaces |
      snapshots | export | export-vault | vaults | about | settings[:section] |
      search:<query> | canvas:<path> | welcome
```

## Keyboard shortcuts

| Keys | Action |
| --- | --- |
| `Ctrl+O` | Quick switcher (open or create a note) |
| `Ctrl+P` / `Ctrl+Shift+P` | Command palette |
| `Ctrl+N` / `Ctrl+Shift+N` | New note / new canvas |
| `Ctrl+S` / `Ctrl+Shift+S` | Save note / save all |
| `Ctrl+E` | Toggle Reading view |
| `Ctrl+F` / `Ctrl+H` | Find / find & replace in note |
| `Ctrl+Shift+F` | Search in vault |
| `Ctrl+G` / `Ctrl+Shift+G` | Graph view / local graph |
| `Ctrl+Q` | Save all and quit Ruby Notes |
| `Ctrl+W`, `Ctrl+Shift+T` | Close tab / reopen closed tab |
| `Ctrl+Tab`, `Ctrl+Shift+Tab` | Next / previous tab |
| `Ctrl+\`, `Ctrl+Shift+\` | Split right / split down |
| `Ctrl+,` | Settings |
| `Ctrl+Shift+D` | Today's daily note |
| `F2` | Rename current file |
| `Alt+Left` / `Alt+Right` | Navigate back / forward |
| `Ctrl+B` / `Ctrl+I` / `Ctrl+K` | Bold / italic / inline code (editor) |
| `Tab` / `Shift+Tab` | Indent / outdent lines (editor) |
| `[[`, `#`, `[[Note#` | Autocomplete notes, tags, headings |
| `Enter` | Continue lists and task items |
| `Ctrl+Click` | Open link in a new tab |
| `Delete` (canvas) | Delete selected card or edge |
| `Esc` | Close modal / popup / autocomplete |

## Architecture in one minute

```
                 ┌─────────────────────────────┐
                 │  Ruby Notes engine (lib)    │
                 │  vault · markdown · search  │
                 │  graph · canvas · templates │
                 │  snapshots · settings       │
                 └───────┬─────────┬───────────┘
                         │         │
        ┌────────────────┤         ├──────────────────┐
        │                │         │                  │
  ruby-notes CLI   ruby-notes  ruby-notes-mcp     ruby-notes GUI (eframe/egui)
  (headless)       (binary)    (MCP stdio)        editor · reader · graph_view
                                                  canvas_view · modals · theme
```

* **One store, three front ends.** The GUI drives the engine in-process; the CLI and MCP server open the same vault from disk. The GUI watches the vault with `notify`, reshapes the index and reloads open tabs on external changes (verified live with `ruby-notes-mcp`).
* **Action-driven UI.** Every UI interaction emits an `Action`; one dispatcher in `app.rs` executes it. The same actions power menus, ribbon, shortcuts, modals and the command palette (70+ commands).
* **Editor caching.** The Live Preview / Source layout job is shaped into an `egui::Galley` and cached by content hash, cursor line, theme signature, font family and size, wrap width and find matches, so typing and scrolling stay smooth.
* **Pure-Rust parsers and generators.** Markdown, dithering textures (Bayer matrix), pixel icons, force simulation, graph/Canvas, HTML export and the MCP protocol are all hand-written in this crate.

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for the zword→Ruby Notes mapping and module-by-module breakdown, and [docs/AGENT_API.md](docs/AGENT_API.md) for the MCP/CLI reference.

## Source map

```
src/
  main.rs, lib.rs        binary entry + crate root
  app.rs                 state, vault lifecycle, actions, shortcuts, watcher, screenshots
  app_ui.rs              menu bar, ribbon, sidebars, split panes, tabs, assets, welcome, status, toasts
  app_modals.rs          modals (quick switcher, palette, settings, snapshots, export, …) + commands
  theme.rs               dark/light palettes, fonts, egui style
  dither.rs              Bayer dithering, procedural textures, 60+ 8×8 pixel icons
  widgets.rs             pixel buttons, toggles, section headers, cards, key hints
  vault.rs               vault scan/index, link resolution, backlinks, snapshots, trash, watcher
  markdown.rs            Obsidian-flavoured parser, plain text, layout jobs, code highlighting, HTML
  editor.rs              Live Preview / Source editor, find/replace, formatting, autocomplete
  reader.rs              Reading view renderer + image cache
  graph.rs, graph_view.rs      force simulation + interactive graph view
  canvas.rs, canvas_view.rs    .canvas documents + interactive canvas view
  workspace.rs           tabs, panes, split tree, persistence, bookmarks, named workspaces
  search.rs              query parsing/execution, quick-switcher ranking
  settings.rs            settings, global config, core-plugins list
  templates.rs           daily notes + template variables
  export.rs              HTML export (note/vault/index)
  binary.rs              “Binary Peek” attachment inspector (ELF/PE/Mach-O/images/hex/strings)
  mcp.rs, bin/ruby-notes-mcp.rs   MCP stdio server
  cli.rs                 headless CLI
  util.rs                paths, fuzzy match, line/char helpers, date tokens
tests are inline in each module
example-vault/           demo vault used by the screenshots
docs/                    architecture, agent API, screenshots
assets/                  ruby icon, OFL fonts + licences, generated icons
```

## Known limits (honest notes)

* **Community plugins**: Obsidian's JS plugins are not executed. All *core* plugins are built in Rust and listed in Settings → Core plugins.
* **PDF / audio / video**: files are listed and open externally; images are previewed natively, and other attachments (ELF, PE, Mach-O, PNG/JPEG headers, archives, text, …) get a zword-inspired **Binary Peek** (header, sections, hex, strings).
* **Math**: rendered as styled gold monospace blocks (no LaTeX typesetting engine).
* **HTML blocks**: displayed as source cards in Reading view; raw HTML is preserved on HTML export.
* **SVG**: listed and openable externally; not rasterised in-app.
* **Canvas**: text cards preview Markdown (read-only inside the canvas); double-click a card to edit it in the bottom panel.
* **Autocomplete / rename**: Markdown links to `.md` files are rewritten on rename when “Always update internal links” is on; embeds pointing at non-Markdown assets are renamed only when their target name matches exactly.

## Credits & licences

* **Architecture**: translated from [zword](https://github.com/sai2fast/zword) (engine + CLI + MCP server + egui desktop client); the dense theme-token design idea and the “Binary Peek” attachment inspector are inspired by zword-gui.
* **Fonts** (SIL Open Font License 1.1, licence texts in `assets/`): [Monocraft by Idrees Hassan](https://github.com/IdreesInc/Monocraft), Silkscreen, Source Serif 4, Inter, JetBrains Mono NL.
* **Icon**: `Epic Ruby Symbol 8x8.png` from the app folder (and its nearest-neighbour scaled variants).
* **Code**: MIT (see [LICENSE](LICENSE)).
