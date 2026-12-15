//! `ruby-notes` command line: launches the desktop app by default and
//! exposes the same vault engine as headless subcommands with `--json`
//! output, mirroring zword's CLI-for-agents architecture.

use std::path::{Path, PathBuf};

use serde_json::json;

use crate::app::LaunchOptions;
use crate::canvas;
use crate::export;
use crate::graph::{GraphFilter, build_graph};
use crate::mcp;
use crate::search::{SearchOptions, search_vault};
use crate::settings::Settings;
use crate::templates;
use crate::util;
use crate::vault::Vault;

const HELP: &str = r##"Ruby Notes — Obsidian-class knowledge vault, 100% Rust

USAGE
  ruby-notes [VAULT] [--open REL] [--view VIEW] [gui options]     Launch the desktop app
  ruby-notes FILE.md                                             Open a note in its vault
  ruby-notes gui [VAULT] [gui options]                           Launch the desktop app explicitly
  ruby-notes <COMMAND> [OPTIONS] [--vault PATH] [--json]         Headless vault commands
  ruby-notes mcp [--vault PATH]                                  Run the MCP stdio server

GUI OPTIONS
  --vault PATH           Vault folder to open
  --open REL             Open a vault-relative note/canvas on launch
  --view VIEW            graph | local-graph | reading | daily | quick | palette |
                         templates | workspaces | about | settings[:section] |
                         search:<query> | canvas:<path> | welcome
  --screenshot PATH      Save a PNG screenshot after --frames frames, then exit
  --frames N             Frames to render before the screenshot (default 30)
  --delay-ms N           Wait N milliseconds before taking the screenshot
  --width N --height N   Initial window size

COMMANDS
  info                         Vault overview
  list [FOLDER]                List notes (paged with --limit / --offset)
  read PATH                    Print a note's Markdown
  write PATH --content TEXT | --stdin       Create or overwrite a note
  create NAME [--folder F] [--content TEXT | --stdin]
  append PATH --content TEXT | --stdin
  delete PATH [--permanent]    Move to vault trash (or delete permanently)
  move FROM TO [--no-update-links]
  search QUERY... [--case] [--regex] [--word] [--limit N]
  backlinks PATH               List backlinks
  links PATH                   List outgoing links with resolution
  unresolved                   List unresolved wiki-link targets
  tags                         List tags with counts
  outline PATH                 List headings
  graph [--query Q] [--no-orphans] [--attachments] [--local PATH] [--depth N]
  daily [--date YYYY-MM-DD]    Open/create a daily note
  templates                    List templates
  render-template NAME [--title T] [--date D]
  snapshots PATH               List saved versions
  restore PATH SNAPSHOT_ID     Restore a snapshot
  export PATH OUT_DIR          Export one note to HTML
  export --all OUT_DIR         Export the whole vault (notes, assets, index)
  mcp                          Run the MCP stdio server

COMMON OPTIONS
  --vault PATH   Vault folder (or RUBY_NOTES_VAULT, or the current folder, or the last opened vault)
  --json         Machine-readable JSON output

EXAMPLES
  ruby-notes ~/Notes
  ruby-notes --vault ~/Notes search "tag:#project path:work" --json
  ruby-notes --vault ~/Notes write inbox/Idea.md --content "# Idea"
  ruby-notes mcp --vault ~/Notes
"##;

pub fn run(args: Vec<String>) -> i32 {
    if args.is_empty() {
        return run_gui_mode(&[]);
    }
    // A subcommand may appear after global flags (e.g. `ruby-notes --vault X search q`).
    const SUBCOMMANDS: &[&str] = &[
        "info", "list", "read", "write", "create", "append", "delete", "move", "search",
        "backlinks", "links", "unresolved", "tags", "outline", "graph", "daily", "templates",
        "render-template", "snapshots", "restore", "export", "canvas", "mcp",
    ];
    let gui_value_flags = [
        "--vault", "--open", "--view", "--screenshot", "--frames", "--delay-ms", "--width", "--height",
    ];
    let mut i = 0usize;
    while i < args.len() {
        let a = args[i].as_str();
        if gui_value_flags.contains(&a) {
            i += 2;
            continue;
        }
        if a.starts_with("--") {
            i += 1;
            continue;
        }
        if a == "gui" || a == "help" || a == "version" {
            break;
        }
        if SUBCOMMANDS.contains(&a) {
            let mut reordered = vec![a.to_owned()];
            for (j, x) in args.iter().enumerate() {
                if j != i {
                    reordered.push(x.clone());
                }
            }
            return run_command(&reordered);
        }
        break;
    }
    let first = args[0].as_str();
    match first {
        "-h" | "--help" | "help" => {
            println!("{HELP}");
            return 0;
        }
        "-V" | "--version" | "version" => {
            println!("ruby-notes {} (MCP server: {})", env!("CARGO_PKG_VERSION"), mcp::SERVER_NAME);
            return 0;
        }
        "gui" => return run_gui_mode(&args[1..]),
        "mcp" => return mcp_cli(&args[1..]),
        "info" | "list" | "read" | "write" | "create" | "append" | "delete" | "move" | "search"
        | "backlinks" | "links" | "unresolved" | "tags" | "outline" | "graph" | "daily"
        | "templates" | "render-template" | "snapshots" | "restore" | "export" => {
            return run_command(&args);
        }
        _ => {}
    }
    // Anything else that does not start with '-' is a positional vault, or
    // gui flags were passed directly.
    if !first.starts_with('-') && !Path::new(first).exists() {
        // Unknown command: still try GUI if it looks like a vault path.
        eprintln!("ruby-notes: unknown command '{first}'. Try `ruby-notes --help`.");
        return 2;
    }
    run_gui_mode(&args)
}

fn run_gui_mode(args: &[String]) -> i32 {
    let mut options = LaunchOptions::default();
    let mut i = 0usize;
    while i < args.len() {
        let arg = args[i].as_str();
        let mut take = |name: &str| -> Option<String> {
            i += 1;
            args.get(i).cloned().or_else(|| {
                eprintln!("ruby-notes: {name} needs a value");
                None
            })
        };
        match arg {
            "-h" | "--help" => {
                println!("{HELP}");
                return 0;
            }
            "--vault" => {
                if let Some(v) = take("--vault") {
                    options.vault = Some(PathBuf::from(v));
                }
            }
            "--open" => {
                if let Some(v) = take("--open") {
                    options.open_note = Some(v);
                }
            }
            "--view" => {
                if let Some(v) = take("--view") {
                    options.view = Some(v);
                }
            }
            "--screenshot" => {
                if let Some(v) = take("--screenshot") {
                    options.screenshot = Some(PathBuf::from(v));
                }
            }
            "--frames" => {
                if let Some(v) = take("--frames") {
                    options.screenshot_frames = v.parse().unwrap_or(30);
                }
            }
            "--delay-ms" => {
                if let Some(v) = take("--delay-ms") {
                    options.screenshot_delay_ms = v.parse().unwrap_or(0);
                }
            }
            "--width" => {
                if let Some(v) = take("--width") {
                    options.width = v.parse().unwrap_or(1440.0);
                }
            }
            "--height" => {
                if let Some(v) = take("--height") {
                    options.height = v.parse().unwrap_or(900.0);
                }
            }
            other if other.starts_with("--") => {
                eprintln!("ruby-notes: unknown option {other}");
                return 2;
            }
            path => {
                if options.vault.is_none() {
                    options.vault = Some(PathBuf::from(path));
                } else {
                    eprintln!("ruby-notes: unexpected argument {path}");
                    return 2;
                }
            }
        }
        i += 1;
    }
    if let Some(path) = options.vault.as_ref().filter(|p| p.is_file()) {
        match file_target(path) {
            Ok((root, note)) => {
                options.vault = Some(root);
                options.open_note = Some(note);
            }
            Err(e) => {
                eprintln!("ruby-notes: {e}");
                return 2;
            }
        }
    }
    match crate::app::run_gui(options) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("ruby-notes: cannot start the window: {e}");
            1
        }
    }
}

fn mcp_cli(args: &[String]) -> i32 {
    let mut vault: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--vault" | "-v" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    vault = Some(PathBuf::from(v));
                }
            }
            "-h" | "--help" => {
                println!("Usage: ruby-notes mcp [--vault PATH]");
                return 0;
            }
            other if !other.starts_with('-') => vault = Some(PathBuf::from(other)),
            other => {
                eprintln!("ruby-notes mcp: unknown option {other}");
                return 2;
            }
        }
        i += 1;
    }
    match mcp::default_vault_root(vault) {
        Ok(root) => mcp::serve_stdio(root),
        Err(e) => {
            eprintln!("ruby-notes mcp: {e}");
            2
        }
    }
}

struct Parsed {
    flags: Vec<(String, String)>,
    switches: Vec<String>,
    positionals: Vec<String>,
}

impl Parsed {
    fn flag(&self, name: &str) -> Option<&str> {
        self.flags.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
    fn has(&self, name: &str) -> bool {
        self.flags.iter().any(|(k, _)| k == name) || self.switches.iter().any(|k| k == name)
    }
    fn json(&self) -> bool {
        self.switches.iter().any(|s| s == "--json")
    }
}

fn parse_args(args: &[String]) -> Parsed {
    let value_flags = [
        "--vault", "--json", "--content", "--stdin", "--folder", "--title", "--date", "--limit",
        "--offset", "--query", "--local", "--depth",
    ];
    let mut flags = Vec::new();
    let mut switches = Vec::new();
    let mut positionals = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        if arg.starts_with("--") {
            if value_flags.contains(&arg.as_str()) {
                if arg == "--json" || arg == "--stdin" {
                    switches.push(arg.clone());
                    i += 1;
                    continue;
                }
                if let Some(v) = args.get(i + 1) {
                    flags.push((arg.clone(), v.clone()));
                    i += 2;
                    continue;
                } else {
                    switches.push(arg.clone());
                }
            } else {
                switches.push(arg.clone());
            }
        } else {
            positionals.push(arg.clone());
        }
        i += 1;
    }
    Parsed {
        flags,
        switches,
        positionals,
    }
}

fn read_stdin() -> Result<String, String> {
    use std::io::Read;
    let mut s = String::new();
    std::io::stdin()
        .read_to_string(&mut s)
        .map_err(|e| format!("cannot read stdin: {e}"))?;
    Ok(s)
}

fn content_arg(parsed: &Parsed) -> Result<Option<String>, String> {
    if parsed.has("--stdin") {
        return read_stdin().map(Some);
    }
    Ok(parsed.flag("--content").map(str::to_owned))
}

fn open_vault(parsed: &Parsed) -> Result<Vault, String> {
    let root = match parsed.flag("--vault") {
        Some(v) => PathBuf::from(v),
        None => mcp::default_vault_root(None)?,
    };
    Vault::open(&root)
}

fn resolve_note(vault: &Vault, raw: &str) -> Result<PathBuf, String> {
    let rel = util::clean_rel(Path::new(raw));
    if vault.entries.contains_key(&rel) {
        return Ok(rel);
    }
    let key = util::rel_key(&rel);
    if let Some(p) = vault.by_rel_lower.get(&key) {
        return Ok(p.clone());
    }
    if let Some(p) = vault.by_rel_noext_lower.get(&key) {
        return Ok(p.clone());
    }
    if let Some(p) = vault.by_rel_lower.get(&format!("{key}.md")) {
        return Ok(p.clone());
    }
    match vault.resolve_link(Path::new(""), raw) {
        crate::vault::LinkResolution::Note(p) | crate::vault::LinkResolution::Asset(p) => Ok(p),
        crate::vault::LinkResolution::Unresolved => Err(format!("not found: {raw}")),
    }
}

fn print_json(value: &serde_json::Value) {
    println!("{}", serde_json::to_string_pretty(value).unwrap_or_else(|_| "{}".to_owned()));
}

fn run_command(args: &[String]) -> i32 {
    let cmd = args[0].as_str();
    let parsed = parse_args(&args[1..]);
    match run_inner(cmd, &parsed) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("ruby-notes: {e}");
            1
        }
    }
}

fn run_inner(cmd: &str, parsed: &Parsed) -> Result<(), String> {
    match cmd {
        "info" => {
            let vault = open_vault(parsed)?;
            let st = vault.stats();
            if parsed.json() {
                print_json(&json!({
                    "root": vault.root.display().to_string(),
                    "notes": st.notes, "files": st.files, "words": st.words, "links": st.links,
                    "tags": st.tags, "unresolved_links": st.unresolved, "orphans": st.orphans,
                    "total_bytes": st.total_bytes,
                }));
            } else {
                println!("Vault: {}", vault.root.display());
                println!("  notes       {}", st.notes);
                println!("  files       {}", st.files);
                println!("  words       {}", st.words);
                println!("  links       {}", st.links);
                println!("  tags        {}", st.tags);
                println!("  unresolved  {}", st.unresolved);
                println!("  orphans     {}", st.orphans);
                println!("  size        {}", util::fmt_bytes(st.total_bytes));
            }
        }
        "list" => {
            let vault = open_vault(parsed)?;
            let folder = parsed.positionals.first().map(|s| s.trim_matches('/').to_lowercase()).unwrap_or_default();
            let limit = parsed.flag("--limit").and_then(|s| s.parse().ok()).unwrap_or(500usize).max(1);
            let offset = parsed.flag("--offset").and_then(|s| s.parse().ok()).unwrap_or(0usize);
            let mut notes: Vec<&crate::vault::NoteMeta> = vault
                .notes
                .values()
                .filter(|n| folder.is_empty() || util::rel_key(&n.rel).starts_with(&format!("{folder}/")))
                .collect();
            notes.sort_by(|a, b| util::rel_key(&a.rel).cmp(&util::rel_key(&b.rel)));
            let total = notes.len();
            let page: Vec<_> = notes.into_iter().skip(offset).take(limit).collect();
            if parsed.json() {
                let rows: Vec<_> = page
                    .iter()
                    .map(|n| json!({
                        "path": util::rel_display(&n.rel), "title": n.stem, "words": n.words,
                        "aliases": n.aliases, "tags": n.tags,
                    }))
                    .collect();
                print_json(&json!({"total": total, "offset": offset, "count": rows.len(), "notes": rows}));
            } else {
                for n in &page {
                    println!("{:6}  {}", n.words, util::rel_display(&n.rel));
                }
            }
        }
        "read" => {
            let vault = open_vault(parsed)?;
            let raw = parsed.positionals.first().ok_or("usage: ruby-notes read PATH")?;
            let rel = resolve_note(&vault, raw)?;
            let content = vault.read_text(&rel)?;
            if parsed.json() {
                print_json(&json!({"path": util::rel_display(&rel), "content": content}));
            } else {
                print!("{content}");
            }
        }
        "write" => {
            let mut vault = open_vault(parsed)?;
            let raw = parsed.positionals.first().ok_or("usage: ruby-notes write PATH --content TEXT | --stdin")?;
            let mut rel = util::clean_rel(Path::new(raw));
            if rel.extension().is_none() {
                rel.set_extension("md");
            }
            let content = content_arg(parsed)?.unwrap_or_default();
            let existed = vault.abs(&rel).exists();
            vault.write_note(&rel, &content)?;
            if parsed.json() {
                print_json(&json!({"path": util::rel_display(&rel), "bytes": content.len(), "created": !existed}));
            } else {
                println!("{} {}", if existed { "Updated" } else { "Created" }, rel.display());
            }
        }
        "create" => {
            let mut vault = open_vault(parsed)?;
            let name = parsed.positionals.first().ok_or("usage: ruby-notes create NAME [--folder F] [--content TEXT]")?;
            let folder = parsed.flag("--folder").map(|s| util::clean_rel(Path::new(s.trim_matches('/')))).unwrap_or_default();
            let content = content_arg(parsed)?.unwrap_or_default();
            let file_name = util::ensure_md(&util::sanitize_file_name(name));
            let rel = folder.join(file_name);
            if vault.abs(&rel).exists() {
                return Err(format!("{} already exists; use write to overwrite", rel.display()));
            }
            vault.write_note(&rel, &content)?;
            if parsed.json() {
                print_json(&json!({"path": util::rel_display(&rel), "bytes": content.len()}));
            } else {
                println!("Created {}", rel.display());
            }
        }
        "append" => {
            let mut vault = open_vault(parsed)?;
            let raw = parsed.positionals.first().ok_or("usage: ruby-notes append PATH --content TEXT | --stdin")?;
            let rel = match resolve_note(&vault, raw) {
                Ok(r) => r,
                Err(_) => {
                    let mut rel = util::clean_rel(Path::new(raw));
                    if rel.extension().is_none() {
                        rel.set_extension("md");
                    }
                    rel
                }
            };
            let content = content_arg(parsed)?.unwrap_or_default();
            let mut existing = vault.read_text(&rel).unwrap_or_default();
            if !existing.is_empty() && !existing.ends_with('\n') {
                existing.push('\n');
            }
            existing.push_str(&content);
            vault.write_note(&rel, &existing)?;
            if parsed.json() {
                print_json(&json!({"path": util::rel_display(&rel), "bytes": existing.len()}));
            } else {
                println!("Appended to {}", rel.display());
            }
        }
        "delete" => {
            let mut vault = open_vault(parsed)?;
            let raw = parsed.positionals.first().ok_or("usage: ruby-notes delete PATH [--permanent]")?;
            let rel = resolve_note(&vault, raw)?;
            let permanent = parsed.has("--permanent");
            vault.delete_path(&rel, !permanent)?;
            if parsed.json() {
                print_json(&json!({"path": util::rel_display(&rel), "trashed": !permanent}));
            } else {
                println!("{} {}", if permanent { "Deleted" } else { "Moved to trash:" }, rel.display());
            }
        }
        "move" => {
            let mut vault = open_vault(parsed)?;
            if parsed.positionals.len() < 2 {
                return Err("usage: ruby-notes move FROM TO".to_owned());
            }
            let from = resolve_note(&vault, &parsed.positionals[0])?;
            let mut to = util::clean_rel(Path::new(&parsed.positionals[1]));
            if util::is_markdown(&from) && to.extension().is_none() {
                to.set_extension("md");
            }
            let update_links = !parsed.has("--no-update-links");
            vault.rename_path(&from, &to, update_links)?;
            if parsed.json() {
                print_json(&json!({"from": util::rel_display(&from), "to": util::rel_display(&to), "links_updated": update_links}));
            } else {
                println!("Moved {} → {}", from.display(), to.display());
            }
        }
        "search" => {
            let vault = open_vault(parsed)?;
            let query = parsed.positionals.join(" ");
            if query.trim().is_empty() {
                return Err("usage: ruby-notes search QUERY...".to_owned());
            }
            let opts = SearchOptions {
                case_sensitive: parsed.has("--case"),
                regex: parsed.has("--regex"),
                whole_word: parsed.has("--word"),
            };
            let limit = parsed.flag("--limit").and_then(|s| s.parse().ok()).unwrap_or(80);
            let outcome = search_vault(&vault, &query, &opts, limit);
            if let Some(err) = &outcome.error {
                return Err(err.clone());
            }
            if parsed.json() {
                let hits: Vec<_> = outcome
                    .hits
                    .iter()
                    .map(|h| json!({
                        "path": util::rel_display(&h.rel), "line": h.line, "col": h.col,
                        "matched": h.matched, "before": h.before, "after": h.after,
                    }))
                    .collect();
                print_json(&json!({
                    "query": query, "files_matched": outcome.files_matched,
                    "total_hits": outcome.total_hits, "truncated": outcome.truncated, "hits": hits,
                }));
            } else {
                for h in &outcome.hits {
                    println!("{}:{}: {}{}{}", util::rel_display(&h.rel), h.line + 1, h.before, h.matched, h.after);
                }
                eprintln!("{} match(es) in {} file(s)", outcome.total_hits, outcome.files_matched);
            }
        }
        "backlinks" => {
            let vault = open_vault(parsed)?;
            let raw = parsed.positionals.first().ok_or("usage: ruby-notes backlinks PATH")?;
            let rel = resolve_note(&vault, raw)?;
            let list = vault.backlinks_for(&rel);
            if parsed.json() {
                print_json(&json!({
                    "path": util::rel_display(&rel),
                    "backlinks": list.iter().map(|b| json!({
                        "from": util::rel_display(&b.from), "line": b.line, "label": b.link_label, "embed": b.embed
                    })).collect::<Vec<_>>()
                }));
            } else {
                for b in list {
                    println!("{}:{}  [[{}]]", util::rel_display(&b.from), b.line + 1, b.link_label);
                }
            }
        }
        "links" => {
            let vault = open_vault(parsed)?;
            let raw = parsed.positionals.first().ok_or("usage: ruby-notes links PATH")?;
            let rel = resolve_note(&vault, raw)?;
            let links = vault.outgoing(&rel);
            if parsed.json() {
                let rows: Vec<_> = links
                    .iter()
                    .map(|l| {
                        let (resolved, kind) = match vault.resolve_link(&rel, &l.target) {
                            crate::vault::LinkResolution::Note(p) => (Some(util::rel_display(&p)), "note"),
                            crate::vault::LinkResolution::Asset(p) => (Some(util::rel_display(&p)), "asset"),
                            crate::vault::LinkResolution::Unresolved => (None, "unresolved"),
                        };
                        json!({"target": l.target, "heading": l.heading, "label": l.label, "line": l.line, "kind": kind, "resolved": resolved})
                    })
                    .collect();
                print_json(&json!({"path": util::rel_display(&rel), "links": rows}));
            } else {
                for l in links {
                    println!("line {}: [[{}]]", l.line + 1, l.target);
                }
            }
        }
        "unresolved" => {
            let vault = open_vault(parsed)?;
            if parsed.json() {
                let rows: Vec<_> = vault
                    .unresolved
                    .iter()
                    .map(|(target, refs)| json!({
                        "target": target,
                        "references": refs.iter().map(|(from, line)| json!({"from": util::rel_display(from), "line": line})).collect::<Vec<_>>()
                    }))
                    .collect();
                print_json(&json!({"unresolved": rows}));
            } else {
                for (target, refs) in &vault.unresolved {
                    println!("[[{target}]]  ← {} reference(s)", refs.len());
                }
            }
        }
        "tags" => {
            let vault = open_vault(parsed)?;
            let mut tags: Vec<_> = vault.tags.values().collect();
            tags.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));
            if parsed.json() {
                print_json(&json!({
                    "tags": tags.iter().map(|t| json!({"tag": t.name, "count": t.count})).collect::<Vec<_>>()
                }));
            } else {
                for t in tags {
                    println!("{:4}  #{}", t.count, t.name);
                }
            }
        }
        "outline" => {
            let vault = open_vault(parsed)?;
            let raw = parsed.positionals.first().ok_or("usage: ruby-notes outline PATH")?;
            let rel = resolve_note(&vault, raw)?;
            let note = vault.notes.get(&rel).ok_or_else(|| format!("{raw} is not a note"))?;
            if parsed.json() {
                print_json(&json!({
                    "path": util::rel_display(&rel),
                    "headings": note.headings.iter().map(|h| json!({"level": h.level, "text": h.text, "line": h.line})).collect::<Vec<_>>()
                }));
            } else {
                for h in &note.headings {
                    println!("{:width$}{}", "", h.text, width = (h.level.saturating_sub(1)) as usize * 2);
                }
            }
        }
        "graph" => {
            let vault = open_vault(parsed)?;
            let local = match parsed.flag("--local") {
                Some(raw) => Some((resolve_note(&vault, raw)?, parsed.flag("--depth").and_then(|s| s.parse().ok()).unwrap_or(2))),
                None => None,
            };
            let filter = GraphFilter {
                query: parsed.flag("--query").unwrap_or_default().to_owned(),
                show_orphans: !parsed.has("--no-orphans"),
                show_attachments: parsed.has("--attachments"),
                local,
                show_tags: false,
            };
            let data = build_graph(&vault, &filter, None);
            if parsed.json() {
                let nodes: Vec<_> = data.nodes.iter().map(|n| json!({"path": util::rel_display(&n.rel), "title": n.title, "degree": n.degree})).collect();
                let edges: Vec<_> = data.edges.iter().map(|(a, b)| json!({"from": util::rel_display(&data.nodes[*a].rel), "to": util::rel_display(&data.nodes[*b].rel)})).collect();
                print_json(&json!({"nodes": nodes, "edges": edges}));
            } else {
                for n in &data.nodes {
                    let title = &n.title;
                    println!("{:3}  {title}", n.degree);
                }
                eprintln!("{} nodes · {} edges", data.nodes.len(), data.edges.len());
            }
        }
        "daily" => {
            let mut vault = open_vault(parsed)?;
            let settings = Settings::load(&vault);
            let dt = match parsed.flag("--date") {
                Some(raw) => templates::parse_daily_date(raw, &settings).ok_or_else(|| format!("cannot parse date '{raw}'"))?,
                None => util::now_local(),
            };
            let (rel, created) = templates::open_daily(&mut vault, &settings, dt)?;
            if parsed.json() {
                print_json(&json!({"path": util::rel_display(&rel), "created": created, "content": vault.read_text(&rel).unwrap_or_default()}));
            } else {
                println!("{} {}", if created { "Created" } else { "Opened" }, rel.display());
            }
        }
        "templates" => {
            let vault = open_vault(parsed)?;
            let settings = Settings::load(&vault);
            let list = templates::list_templates(&vault, &settings);
            if parsed.json() {
                print_json(&json!({
                    "folder": settings.templates.folder,
                    "templates": list.iter().map(|r| json!({"path": util::rel_display(r), "name": r.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()})).collect::<Vec<_>>()
                }));
            } else {
                for r in list {
                    println!("{}", util::rel_display(&r));
                }
            }
        }
        "render-template" => {
            let vault = open_vault(parsed)?;
            let settings = Settings::load(&vault);
            let name = parsed.positionals.first().ok_or("usage: ruby-notes render-template NAME [--title T] [--date D]")?;
            let title = parsed.flag("--title").unwrap_or_default();
            let dt = match parsed.flag("--date") {
                Some(raw) => templates::parse_daily_date(raw, &settings).ok_or_else(|| format!("cannot parse date '{raw}'"))?,
                None => util::now_local(),
            };
            let content = templates::render_template_named(&vault, &settings, name, title, dt)?;
            if parsed.json() {
                print_json(&json!({"template": name, "title": title, "content": content}));
            } else {
                print!("{content}");
            }
        }
        "snapshots" => {
            let vault = open_vault(parsed)?;
            let raw = parsed.positionals.first().ok_or("usage: ruby-notes snapshots PATH")?;
            let rel = resolve_note(&vault, raw)?;
            let snaps = vault.snapshots(&rel);
            if parsed.json() {
                print_json(&json!({
                    "path": util::rel_display(&rel),
                    "snapshots": snaps.iter().map(|s| json!({"id": s.id, "modified": util::system_time_to_local(s.modified).format("%Y-%m-%d %H:%M:%S").to_string(), "size": s.size, "preview": s.preview})).collect::<Vec<_>>()
                }));
            } else {
                for s in snaps {
                    println!("{}  {:>8}  {}", s.id, util::fmt_bytes(s.size), s.preview);
                }
            }
        }
        "restore" => {
            let mut vault = open_vault(parsed)?;
            if parsed.positionals.len() < 2 {
                return Err("usage: ruby-notes restore PATH SNAPSHOT_ID".to_owned());
            }
            let rel = resolve_note(&vault, &parsed.positionals[0])?;
            let id = &parsed.positionals[1];
            vault.restore_snapshot(&rel, id)?;
            if parsed.json() {
                print_json(&json!({"path": util::rel_display(&rel), "snapshot_id": id, "restored": true}));
            } else {
                println!("Restored {} from {id}", rel.display());
            }
        }
        "export" => {
            let vault = open_vault(parsed)?;
            let palette = crate::theme::EMBER;
            if parsed.has("--all") {
                let out = parsed.positionals.first().ok_or("usage: ruby-notes export --all OUT_DIR")?;
                let report = export::export_vault(&vault, Path::new(out), &palette)?;
                if parsed.json() {
                    print_json(&json!({"output_dir": report.output_dir.display().to_string(), "notes": report.notes, "assets": report.assets, "files": report.files.iter().map(|p| util::rel_display(p)).collect::<Vec<_>>()}));
                } else {
                    println!("Exported {} notes and {} assets to {}", report.notes, report.assets, report.output_dir.display());
                }
            } else {
                if parsed.positionals.len() < 2 {
                    return Err("usage: ruby-notes export PATH OUT_DIR  (or export --all OUT_DIR)".to_owned());
                }
                let rel = resolve_note(&vault, &parsed.positionals[0])?;
                let out = parsed.positionals[1].clone();
                let file = export::export_note(&vault, &rel, Path::new(&out), &palette)?;
                if parsed.json() {
                    print_json(&json!({"path": util::rel_display(&rel), "output": file.display().to_string()}));
                } else {
                    println!("Exported to {}", file.display());
                }
            }
        }
        "canvas" => {
            let vault = open_vault(parsed)?;
            let raw = parsed.positionals.first().ok_or("usage: ruby-notes canvas PATH")?;
            let mut rel = util::clean_rel(Path::new(raw));
            if rel.extension().is_none() {
                rel.set_extension("canvas");
            }
            let doc = canvas::load_canvas(&vault, &rel)?;
            print_json(&serde_json::to_value(&doc).map_err(|e| e.to_string())?);
        }
        other => return Err(format!("unknown command '{other}'")),
    }
    Ok(())
}

// The desktop entry supplies a single absolute filename. Prefer an existing
// vault root over creating a second workspace inside one of its subfolders.
fn file_target(path: &Path) -> Result<(PathBuf, String), String> {
    let file = path.canonicalize().map_err(|e| e.to_string())?;
    let parent = file.parent().ok_or("Missing parent folder")?;
    let root = parent.ancestors().find(|p| {
        p.join(".ruby-notes").is_dir() || p.join(".obsidian").is_dir()
    }).unwrap_or(parent);
    let rel = file.strip_prefix(root).map_err(|e| e.to_string())?;
    Ok((root.to_owned(), rel.to_string_lossy().into_owned()))
}

#[cfg(test)]
mod desktop_tests {
    use super::*;

    #[test]
    fn desktop_file_inside_vault_or_standalone() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let sub = root.join("My Ideas");
        std::fs::create_dir(&sub).unwrap();
        let path = sub.join("First note.md");
        std::fs::write(&path, "# Start").unwrap();
        assert_eq!(file_target(&path).unwrap(), (sub, "First note.md".into()));
        std::fs::create_dir(root.join(".obsidian")).unwrap();
        assert_eq!(file_target(&path).unwrap(), (root, "My Ideas/First note.md".into()));
    }
}
