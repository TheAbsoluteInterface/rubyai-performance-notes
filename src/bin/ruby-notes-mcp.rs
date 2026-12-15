//! `ruby-notes-mcp` — MCP stdio server over a Ruby Notes vault.
//!
//! Usage: ruby-notes-mcp [--vault PATH]
//! The vault can also come from RUBY_NOTES_VAULT or the last vault opened in
//! the desktop app. Logs go to stderr; stdout carries JSON-RPC lines only.

use std::path::PathBuf;

fn main() {
    let mut vault: Option<PathBuf> = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--vault" | "-v" => match args.next() {
                Some(v) => vault = Some(PathBuf::from(v)),
                None => {
                    eprintln!("ruby-notes-mcp: --vault needs a path");
                    std::process::exit(2);
                }
            },
            "--help" | "-h" => {
                println!("Usage: ruby-notes-mcp [--vault PATH]\n\nMCP stdio server for a Ruby Notes / Obsidian vault.");
                return;
            }
            "--version" | "-V" => {
                println!("ruby-notes-mcp {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            other => {
                if !other.starts_with('-') && vault.is_none() {
                    vault = Some(PathBuf::from(other));
                } else {
                    eprintln!("ruby-notes-mcp: unknown option {other}");
                    std::process::exit(2);
                }
            }
        }
    }
    match ruby_notes::mcp::default_vault_root(vault) {
        Ok(root) => {
            let code = ruby_notes::mcp::serve_stdio(root);
            std::process::exit(code);
        }
        Err(e) => {
            eprintln!("ruby-notes-mcp: {e}");
            std::process::exit(2);
        }
    }
}
