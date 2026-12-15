---
tags: [home, ember]
aliases: [Start Here, Dashboard]
cssclasses: [ember]
---
# Welcome to Ruby Notes

A **100% Rust** Obsidian-class vault with a *dithered ember pixel-art* soul.
This vault demonstrates the full workflow — edit in Live Preview (`Ctrl+E` toggles Reading view).

> [!tip] Quick tips
> - `Ctrl+O` opens the quick switcher; type a new name to create a note
> - `Ctrl+P` opens the command palette
> - Hover a [[Guides/Getting Started|wiki link]] to preview it
> - Right-click files, tabs and tags for context menus

## Explore

- [[Guides/Getting Started]] — the tour
- [[Guides/Markdown Syntax]] — everything the reader renders
- [[Guides/Linking Notes]] — links, backlinks and embeds
- [[Projects/Rust Engine]] — how the engine is put together
- [[Projects/Ember Theme]] — the dithering pixel-art design system
- [[Board.canvas|Open the Canvas board]] — cards, groups and connections

## Today

![[Journal/2026-12-15]]

## Tasks

- [x] Bootstrap the Rust engine
- [x] Add dithering ember theme
- [ ] Connect agents over MCP
- [ ] Write more notes #todo

## Numbers at a glance

| Module | Language | Lines | Status |
| --- | --- | ---: | :---: |
| Markdown parser | Rust | 2,500+ | **done** |
| Graph simulation | Rust | 500+ | **done** |
| MCP server | Rust | 1,600+ | **done** |
| Canvas | Rust | 1,400+ | **done** |

## Code

```rust
fn main() {
    let vault = ruby_notes::vault::Vault::open("example-vault").unwrap();
    let stats = vault.stats();
    println!("{} notes, {} links", stats.notes, stats.links);
}
```

Inline `code`, ==highlighted text==, ~~strikethrough~~ and a #home tag.
An unresolved link [[Missing Note]] shows how broken links are tracked.

![[assets/ruby-banner.png]]
