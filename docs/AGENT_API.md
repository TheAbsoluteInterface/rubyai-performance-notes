# Agent API — CLI & MCP reference

Ruby Notes exposes one engine through two agent-facing interfaces. Both work on
the vault directly; the desktop app syncs external changes within a second.

## MCP server

```sh
ruby-notes-mcp --vault /path/to/vault
ruby-notes mcp --vault /path/to/vault
```

* Transport: stdio, one JSON-RPC 2.0 message per line. Logs go to stderr only.
* Methods: `initialize`, `notifications/initialized` (no reply), `ping`,
  `tools/list`, `tools/call`, `resources/list` (cursor-paged, 200 per page),
  `resources/read`, `resources/templates/list`, `prompts/list`,
  `logging/setLevel`.
* Tool results: `{ content: [{type:"text", text: pretty-json}], isError: bool,
  structuredContent?: <json> }`; tool failures return `isError: true` with a
  message. Protocol errors use JSON-RPC codes (-32601 unknown method, -32602 bad
  params, -32600 invalid request, -32700 parse error).
* Vault resolution: `--vault`, `RUBY_NOTES_VAULT`, current directory if it looks
  like a vault, else the last vault opened in the desktop app.

### Tools

| Tool | Arguments | Returns |
| --- | --- | --- |
| `vault_info` | — | root, notes, files, words, links, tags, unresolved, orphans, bytes, settings, server info |
| `list_notes` | `folder?`, `limit?` (≤5000), `offset?` | total, notes[{path,title,aliases,tags,words,modified}] |
| `read_note` | `path` | path, content, words, aliases, tags, headings[{level,text,line}], backlink_count |
| `write_note` | `path`, `content` | path, bytes, created (snapshots the old version) |
| `create_note` | `name`, `folder?`, `content?` | path (fails if it exists) |
| `append_note` | `path`, `content` | path, bytes |
| `delete_note` | `path`, `trash?` (default true) | path, trashed |
| `move_note` | `from`, `to`, `update_links?` | from, to, links_updated |
| `search_notes` | `query`, `case_sensitive?`, `regex?`, `whole_word?`, `limit?` | hits[{path,line,col,matched,before,after}], files_matched, total_hits, truncated |
| `backlinks` | `path` | backlinks[{from,line,label,embed}] |
| `outgoing_links` | `path` | links[{target,heading,label,line,wiki,embed,resolved,kind}] |
| `unresolved_links` | — | unresolved[{target,references[{from,line}]}] |
| `list_tags` | — | tags[{tag,count,notes}] busiest first |
| `outline` | `path` | headings[{level,text,line}] |
| `daily_note` | `date?` (YYYY-MM-DD) | path, created, content |
| `list_templates` | — | folder, templates[{path,name}] |
| `render_template` | `template`, `title?`, `date?` | template, title, content |
| `graph` | `query?`, `show_orphans?`, `show_attachments?`, `local_path?`, `local_depth?` | nodes[{path,title,degree,kind}], edges[{from,to}] |
| `snapshots_list` | `path` | snapshots[{id,modified,size,preview}] |
| `snapshot_restore` | `path`, `snapshot_id` | restored |
| `read_canvas` | `path` | Canvas JSON (path + nodes + edges) |
| `canvas_add_text` | `path`, `text`, `x?`, `y?` | path, id, x, y |
| `canvas_add_file` | `path`, `file`, `subpath?`, `x?`, `y?` | path, id, x, y |
| `canvas_add_link` | `path`, `url`, `x?`, `y?` | path, id, x, y |

### Search query syntax

| Syntax | Meaning |
| --- | --- |
| `term` | line must contain term (case-insensitive by default) |
| `"exact phrase"` | phrase, spaces preserved |
| `-term` | exclude lines containing term |
| `path:Folder/` | restrict to paths containing substring (`-path:` negates) |
| `file:name` | restrict by file name substring (`-file:` negates) |
| `tag:#topic` | restrict to notes having that tag (prefix/nested match) |
| `a OR b`, `a \| b` | any alternative group matches |
| `/regex/` | whole-query regular expression (or a `/.../` term) |

When the query contains only filters, the result is one hit per matching note
(matched = note title, after = excerpt).

### Resources

Notes are exposed as resources with URI
`ruby-notes://vault/<percent-encoded relative path>` and MIME `text/markdown`.
`resources/list` pages with `nextCursor`; `resources/read` returns
`{ contents: [{ uri, mimeType, text }] }`.

## CLI reference

```
ruby-notes [VAULT] [--open REL] [--view VIEW]        launch desktop app
ruby-notes gui [VAULT] [--screenshot PATH --frames N --delay-ms N --width W --height H]
ruby-notes <command> [options] [--vault PATH] [--json]
```

| Command | Notes |
| --- | --- |
| `info` | vault counts |
| `list [FOLDER] [--limit N] [--offset N]` | notes sorted by path |
| `read PATH` | raw Markdown |
| `write PATH (--content TEXT \| --stdin)` | create/overwrite; `.md` appended if no extension |
| `create NAME [--folder F] [--content …]` | fail if exists |
| `append PATH (--content … \| --stdin)` | newline-separated append |
| `delete PATH [--permanent]` | default moves to `.ruby-notes/trash` |
| `move FROM TO [--no-update-links]` | rewrites wiki/Markdown links |
| `search QUERY... [--case] [--regex] [--word] [--limit N]` | line hits |
| `backlinks PATH`, `links PATH`, `unresolved`, `tags`, `outline PATH` | link/tag/heading views |
| `graph [--query Q] [--no-orphans] [--attachments] [--local PATH] [--depth N]` | nodes/edges |
| `daily [--date YYYY-MM-DD]` | open/create daily note from template |
| `templates`, `render-template NAME [--title T] [--date D]` | templates |
| `snapshots PATH`, `restore PATH ID` | file recovery |
| `export PATH OUT_DIR`, `export --all OUT_DIR` | HTML export |
| `canvas PATH` | print Canvas JSON |
| `mcp [--vault PATH]` | run the MCP server |

All commands accept `--json` for pretty-printed JSON. Errors print to stderr and
exit with code 1; usage/option errors exit with code 2.

## Live collaboration recipe

```sh
# Terminal 1 — human view
ruby-notes --vault ~/Vault

# Terminal 2 — agent over MCP
printf '%s\n' \
 '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","clientInfo":{"name":"agent","version":"1"}}}' \
 '{"jsonrpc":"2.0","method":"notifications/initialized"}' \
 '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"search_notes","arguments":{"query":"tag:#todo -path:archive"}}}' \
 | ruby-notes-mcp --vault ~/Vault
```

Edits made through `write_note`/`create_note` appear in the open desktop app
within a second (toast: “Synced N changed file(s) from disk”), and edits made in
the GUI are immediately visible to subsequent agent calls.
