//! Obsidian-flavoured Markdown: parser, plain-text extractor, rich-text
//! layout jobs, code highlighting and standalone HTML export.
//!
//! Hand-written so every Obsidian extension (wiki links, embeds, tags,
//! callouts, task lists, comments, highlights, frontmatter) is modelled
//! explicitly while staying 100% Rust with no parser runtime.

use std::collections::HashSet;

use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, Stroke};

use crate::theme::{self, Palette};
use crate::util::{html_escape, parse_frontmatter};

pub const IMAGE_EXTS: [&str; 8] = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "avif"];
pub const AUDIO_EXTS: [&str; 5] = ["mp3", "wav", "ogg", "m4a", "flac"];
pub const VIDEO_EXTS: [&str; 4] = ["mp4", "webm", "mov", "mkv"];

#[derive(Clone, Debug, PartialEq)]
pub struct Document {
    pub frontmatter: Option<Vec<(String, String)>>,
    pub frontmatter_raw: Option<String>,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ListItem {
    pub task: Option<bool>,
    pub blocks: Vec<Block>,
    pub line: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Heading {
        level: u8,
        inlines: Vec<Inline>,
        line: usize,
    },
    Paragraph {
        inlines: Vec<Inline>,
        line: usize,
    },
    Code {
        lang: String,
        code: String,
        line: usize,
    },
    Quote {
        blocks: Vec<Block>,
        line: usize,
    },
    Callout {
        kind: String,
        title: String,
        blocks: Vec<Block>,
        line: usize,
    },
    List {
        ordered: bool,
        start: u64,
        items: Vec<ListItem>,
        line: usize,
    },
    Table {
        headers: Vec<Vec<Inline>>,
        aligns: Vec<Align>,
        rows: Vec<Vec<Vec<Inline>>>,
        line: usize,
    },
    Rule {
        line: usize,
    },
    Math {
        code: String,
        line: usize,
    },
    Html {
        raw: String,
        line: usize,
    },
}

impl Block {
    pub fn line(&self) -> usize {
        match self {
            Block::Heading { line, .. }
            | Block::Paragraph { line, .. }
            | Block::Code { line, .. }
            | Block::Quote { line, .. }
            | Block::Callout { line, .. }
            | Block::List { line, .. }
            | Block::Table { line, .. }
            | Block::Rule { line }
            | Block::Math { line, .. }
            | Block::Html { line, .. } => *line,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Inline {
    Text(String),
    Code(String),
    Bold(Vec<Inline>),
    Italic(Vec<Inline>),
    BoldItalic(Vec<Inline>),
    Strike(Vec<Inline>),
    Highlight(Vec<Inline>),
    Link {
        text: Vec<Inline>,
        target: String,
        wiki: bool,
        embed: bool,
        heading: Option<String>,
    },
    Image {
        src: String,
        alt: String,
        wiki: bool,
        width: Option<u32>,
        height: Option<u32>,
    },
    Tag(String),
    Math(String),
    Footnote(String),
    Comment(String),
    LineBreak,
}

pub fn is_image_path(path: &str) -> bool {
    path.rsplit('.')
        .next()
        .map(|e| IMAGE_EXTS.contains(&e.to_lowercase().as_str()))
        .unwrap_or(false)
}

pub fn is_media_path(path: &str) -> bool {
    let ext = path.rsplit('.').next().map(|e| e.to_lowercase()).unwrap_or_default();
    AUDIO_EXTS.contains(&ext.as_str()) || VIDEO_EXTS.contains(&ext.as_str())
}

// ---------------------------------------------------------------------------
// Block parser
// ---------------------------------------------------------------------------

pub fn parse(source: &str) -> Document {
    let src = source.strip_prefix('\u{feff}').unwrap_or(source);
    let raw: Vec<String> = src
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l).to_owned())
        .collect();
    let mut frontmatter = None;
    let mut frontmatter_raw = None;
    let mut first_body = 0usize;
    if raw.first().map(|l| l.trim()) == Some("---") {
        if let Some(close) = raw
            .iter()
            .enumerate()
            .skip(1)
            .find(|(_, l)| matches!(l.trim(), "---" | "..."))
            .map(|(i, _)| i)
        {
            let inner = raw[1..close].join("\n");
            frontmatter = Some(parse_frontmatter(&inner));
            frontmatter_raw = Some(inner);
            first_body = close + 1;
        }
    }
    let lines: Vec<(usize, String)> = raw[first_body..]
        .iter()
        .enumerate()
        .map(|(k, l)| (k + first_body, l.clone()))
        .collect();
    let blocks = parse_lines(&lines);
    Document {
        frontmatter,
        frontmatter_raw,
        blocks,
    }
}

fn indent_of(line: &str) -> usize {
    let mut cols = 0usize;
    for c in line.chars() {
        match c {
            ' ' => cols += 1,
            '\t' => cols += 4,
            _ => break,
        }
    }
    cols
}

fn is_blank(line: &str) -> bool {
    line.trim().is_empty()
}

fn strip_trailing_hashes(text: &str) -> &str {
    let mut t = text.trim_end();
    while t.ends_with('#') {
        let without = &t[..t.len() - 1];
        if without.is_empty() || without.ends_with([' ', '\t']) {
            t = without.trim_end();
        } else {
            break;
        }
    }
    t
}

fn heading_at(line: &str) -> Option<(u8, &str)> {
    let t = line.trim_start();
    let level = t.chars().take_while(|&c| c == '#').count();
    if level == 0 || level > 6 {
        return None;
    }
    let rest = &t[level..];
    if !(rest.is_empty() || rest.starts_with(' ') || rest.starts_with('\t')) {
        return None;
    }
    Some((level as u8, strip_trailing_hashes(rest)))
}

fn fence_at(line: &str) -> Option<(char, usize, String)> {
    let t = line.trim_start();
    let ch = t.chars().next()?;
    if ch != '`' && ch != '~' {
        return None;
    }
    let count = t.chars().take_while(|&c| c == ch).count();
    if count < 3 {
        return None;
    }
    let info = t[count..].trim().to_owned();
    Some((ch, count, info))
}

fn is_rule(line: &str) -> bool {
    let compact: String = line.chars().filter(|c| !c.is_whitespace()).collect();
    if compact.len() < 3 {
        return false;
    }
    let first = compact.chars().next().unwrap();
    matches!(first, '-' | '*' | '_') && compact.chars().all(|c| c == first)
}

/// (indent cols, ordered, number, byte index where content starts)
fn list_marker(line: &str) -> Option<(usize, bool, u64, usize)> {
    let indent = indent_of(line);
    let bytes = line.as_bytes();
    let mut idx = 0usize;
    while idx < bytes.len() && (bytes[idx] == b' ' || bytes[idx] == b'\t') {
        idx += 1;
    }
    let rest = &line[idx..];
    if let Some(first) = rest.chars().next() {
        if matches!(first, '-' | '*' | '+') {
            let after = &rest[1..];
            if after.is_empty() {
                return None;
            }
            if after.starts_with(' ') || after.starts_with('\t') {
                let skip = 1 + after.len() - after.trim_start_matches([' ', '\t']).len();
                return Some((indent, false, 0, idx + skip));
            }
            return None;
        }
    }
    let digits = rest.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 && digits <= 9 {
        let after = &rest[digits..];
        if let Some(first) = after.chars().next() {
            if first == '.' || first == ')' {
                let after2 = &after[1..];
                if after2.starts_with(' ') || after2.starts_with('\t') {
                    let num = rest[..digits].parse::<u64>().unwrap_or(1);
                    let skip = 1 + after2.len() - after2.trim_start_matches([' ', '\t']).len();
                    return Some((indent, true, num, idx + digits + skip));
                }
            }
        }
    }
    None
}

fn split_table_row(line: &str) -> Vec<String> {
    let mut t = line.trim();
    if let Some(stripped) = t.strip_prefix('|') {
        t = stripped;
    }
    if t.ends_with('|') && !t.ends_with("\\|") {
        t = &t[..t.len() - 1];
    }
    let mut cells = Vec::new();
    let mut current = String::new();
    let mut chars = t.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && chars.peek() == Some(&'|') {
            current.push('|');
            chars.next();
        } else if c == '|' {
            cells.push(current.trim().to_owned());
            current.clear();
        } else {
            current.push(c);
        }
    }
    cells.push(current.trim().to_owned());
    cells
}

fn is_table_delimiter(line: &str) -> bool {
    if !line.contains('|') && !line.contains('-') {
        return false;
    }
    if !line.contains('-') {
        return false;
    }
    let cells = split_table_row(line);
    !cells.is_empty()
        && cells.iter().all(|cell| {
            let c = cell.trim();
            !c.is_empty()
                && c.chars().all(|ch| matches!(ch, '-' | ':' | ' '))
                && c.chars().filter(|&ch| ch == '-').count() >= 1
        })
}

fn table_align(cell: &str) -> Align {
    let c = cell.trim();
    let left = c.starts_with(':');
    let right = c.ends_with(':');
    match (left, right) {
        (true, true) => Align::Center,
        (_, true) => Align::Right,
        _ => Align::Left,
    }
}

fn is_math_block(line: &str) -> bool {
    line.trim_start().starts_with("$$")
}

fn is_html_start(line: &str) -> bool {
    let t = line.trim_start();
    if !t.starts_with('<') {
        return false;
    }
    let bytes = t.as_bytes();
    if bytes.len() < 2 {
        return false;
    }
    let second = bytes[1] as char;
    if second.is_ascii_alphabetic() || second == '/' || second == '!' {
        // Avoid treating autolinks/less-than comparisons as HTML blocks.
        if t.starts_with("<http") || t.starts_with("<mail") {
            return false;
        }
        let known = [
            "<div", "<table", "<details", "<summary", "<p>", "<p ", "<pre", "<script",
            "<style", "<section", "<iframe", "<video", "<audio", "<figure", "<img", "<hr",
            "<br", "<center", "<ul", "<ol", "<li", "<blockquote", "<h1", "<h2", "<h3", "<h4",
            "<h5", "<h6", "<!--",
        ];
        let lower = t.to_lowercase();
        return known.iter().any(|k| lower.starts_with(k));
    }
    false
}

fn block_starts_at(lines: &[(usize, String)], j: usize) -> bool {
    let line = &lines[j].1;
    if is_blank(line) {
        return true;
    }
    if heading_at(line).is_some()
        || fence_at(line).is_some()
        || is_rule(line)
        || is_math_block(line)
        || is_html_start(line)
    {
        return true;
    }
    let t = line.trim_start();
    if t.starts_with('>') || list_marker(line).is_some() {
        return true;
    }
    if line.contains('|') && j + 1 < lines.len() && is_table_delimiter(&lines[j + 1].1) {
        return true;
    }
    false
}

fn parse_task(rest: &str) -> (Option<bool>, String) {
    let t = rest.trim_start();
    let bytes = t.as_bytes();
    if bytes.len() >= 3 && bytes[0] == b'[' && bytes[2] == b']' {
        let checked = match bytes[1] {
            b' ' => Some(false),
            b'x' | b'X' => Some(true),
            _ => None,
        };
        if let Some(done) = checked {
            let after = &t[3..];
            let after = after.strip_prefix(' ').unwrap_or(after);
            return (Some(done), after.to_owned());
        }
    }
    (None, rest.to_owned())
}

fn parse_lines(lines: &[(usize, String)]) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut i = 0usize;
    while i < lines.len() {
        let (lineno, line) = (&lines[i].0, lines[i].1.as_str());
        let line_no = *lineno;
        if is_blank(line) {
            i += 1;
            continue;
        }

        // Fenced code.
        if let Some((fence_ch, fence_len, info)) = fence_at(line) {
            let mut code_lines = Vec::new();
            let mut j = i + 1;
            while j < lines.len() {
                let t = lines[j].1.trim_start();
                let count = t.chars().take_while(|&c| c == fence_ch).count();
                if count >= fence_len && t[count..].trim().is_empty() {
                    break;
                }
                code_lines.push(lines[j].1.clone());
                j += 1;
            }
            let lang = info
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_matches(|c| c == '{' || c == '}' || c == '.')
                .to_owned();
            blocks.push(Block::Code {
                lang,
                code: code_lines.join("\n"),
                line: line_no,
            });
            i = (j + 1).min(lines.len());
            continue;
        }

        // Math block.
        if is_math_block(line) {
            let t = line.trim();
            let rest = t.trim_start_matches("$$");
            if rest.ends_with("$$") && rest.len() >= 2 {
                let inner = rest[..rest.len() - 2].to_owned();
                blocks.push(Block::Math {
                    code: inner,
                    line: line_no,
                });
                i += 1;
            } else {
                let mut math_lines = Vec::new();
                if !rest.is_empty() {
                    math_lines.push(rest.to_owned());
                }
                let mut j = i + 1;
                while j < lines.len() {
                    let t = lines[j].1.trim();
                    if let Some(before) = t.strip_suffix("$$") {
                        if !before.is_empty() {
                            math_lines.push(before.to_owned());
                        }
                        break;
                    }
                    math_lines.push(lines[j].1.clone());
                    j += 1;
                }
                blocks.push(Block::Math {
                    code: math_lines.join("\n"),
                    line: line_no,
                });
                i = (j + 1).min(lines.len());
            }
            continue;
        }

        // Heading.
        if let Some((level, text)) = heading_at(line) {
            blocks.push(Block::Heading {
                level,
                inlines: parse_inlines(text.trim()),
                line: line_no,
            });
            i += 1;
            continue;
        }

        // Horizontal rule.
        if is_rule(line) {
            blocks.push(Block::Rule { line: line_no });
            i += 1;
            continue;
        }

        // Table.
        if line.contains('|') && i + 1 < lines.len() && is_table_delimiter(&lines[i + 1].1) {
            let headers = split_table_row(line).iter().map(|c| parse_inlines(c)).collect::<Vec<_>>();
            let delimiter_cells = split_table_row(&lines[i + 1].1);
            let aligns: Vec<Align> = (0..headers.len())
                .map(|k| table_align(delimiter_cells.get(k).map(|s| s.as_str()).unwrap_or("---")))
                .collect();
            let mut rows = Vec::new();
            let mut j = i + 2;
            while j < lines.len() && !is_blank(&lines[j].1) && lines[j].1.contains('|') {
                let mut cells = split_table_row(&lines[j].1);
                cells.resize(headers.len(), String::new());
                cells.truncate(headers.len());
                rows.push(cells.iter().map(|c| parse_inlines(c)).collect());
                j += 1;
            }
            blocks.push(Block::Table {
                headers,
                aligns,
                rows,
                line: line_no,
            });
            i = j;
            continue;
        }

        // Blockquote / callout.
        if line.trim_start().starts_with('>') {
            let mut inner: Vec<(usize, String)> = Vec::new();
            let mut j = i;
            while j < lines.len() {
                let t = lines[j].1.trim_start();
                if let Some(rest) = t.strip_prefix('>') {
                    let rest = rest.strip_prefix(' ').unwrap_or(rest);
                    inner.push((lines[j].0, rest.to_owned()));
                    j += 1;
                } else if !inner.is_empty() && !is_blank(&lines[j].1) && !block_starts_at(lines, j) {
                    inner.push((lines[j].0, lines[j].1.clone()));
                    j += 1;
                } else {
                    break;
                }
            }
            let first = inner.first().map(|(_, l)| l.trim().to_owned()).unwrap_or_default();
            if let Some(callout) = parse_callout_header(&first) {
                let (kind, title) = callout;
                let rest = if inner.len() > 1 { &inner[1..] } else { &[][..] };
                let inner_blocks = parse_lines(rest);
                blocks.push(Block::Callout {
                    kind,
                    title,
                    blocks: inner_blocks,
                    line: line_no,
                });
            } else {
                let inner_blocks = parse_lines(&inner);
                blocks.push(Block::Quote {
                    blocks: inner_blocks,
                    line: line_no,
                });
            }
            i = j;
            continue;
        }

        // List.
        if let Some((base_indent, ordered, start, _)) = list_marker(line) {
            struct ItemBuilder {
                line: usize,
                task: Option<bool>,
                lines: Vec<(usize, String)>,
            }
            let mut items: Vec<ItemBuilder> = Vec::new();
            let mut j = i;
            while j < lines.len() {
                let raw = &lines[j].1;
                if is_blank(raw) {
                    let mut k = j;
                    while k < lines.len() && is_blank(&lines[k].1) {
                        k += 1;
                    }
                    if k >= lines.len() {
                        break;
                    }
                    let next = &lines[k].1;
                    let next_item = list_marker(next)
                        .map(|(ind, ord, _, _)| ind == base_indent && ord == ordered)
                        .unwrap_or(false);
                    let next_cont = indent_of(next) > base_indent;
                    if next_item || next_cont {
                        if let Some(item) = items.last_mut() {
                            for m in j..k {
                                item.lines.push(lines[m].clone());
                            }
                        }
                        j = k;
                        continue;
                    }
                    break;
                }
                let indent = indent_of(raw);
                if let Some((ind, ord, _, content_start)) = list_marker(raw) {
                    if ind < base_indent {
                        break;
                    }
                    if ind == base_indent {
                        if ord != ordered {
                            break;
                        }
                        let rest = &raw[content_start..];
                        let (task, text) = parse_task(rest);
                        items.push(ItemBuilder {
                            line: lines[j].0,
                            task,
                            lines: vec![(lines[j].0, text)],
                        });
                        j += 1;
                        continue;
                    }
                    // Deeper marker: nested list content for the current item.
                } else if indent < base_indent {
                    break;
                }
                if let Some(item) = items.last_mut() {
                    item.lines.push(lines[j].clone());
                } else {
                    break;
                }
                j += 1;
            }
            let parsed_items: Vec<ListItem> = items
                .into_iter()
                .map(|item| ListItem {
                    task: item.task,
                    blocks: parse_lines(&item.lines),
                    line: item.line,
                })
                .collect();
            blocks.push(Block::List {
                ordered,
                start,
                items: parsed_items,
                line: line_no,
            });
            i = j.max(i + 1);
            continue;
        }

        // HTML block.
        if is_html_start(line) {
            let mut html_lines = vec![line.to_owned()];
            let mut j = i + 1;
            while j < lines.len() && !is_blank(&lines[j].1) {
                html_lines.push(lines[j].1.clone());
                j += 1;
            }
            blocks.push(Block::Html {
                raw: html_lines.join("\n"),
                line: line_no,
            });
            i = j;
            continue;
        }

        // Paragraph.
        let mut para = String::new();
        let mut j = i;
        while j < lines.len() {
            if j > i && block_starts_at(lines, j) {
                break;
            }
            let raw = &lines[j].1;
            if is_blank(raw) {
                break;
            }
            let trimmed_end = raw.trim_end();
            let hard_break = trimmed_end.ends_with("  ") || trimmed_end.ends_with('\\');
            let content = if let Some(stripped) = trimmed_end.strip_suffix('\\') {
                stripped.trim_start()
            } else {
                raw.trim()
            };
            if !para.is_empty() {
                if hard_break {
                    para.push('\n');
                } else {
                    para.push(' ');
                }
            }
            para.push_str(content);
            if hard_break && j + 1 < lines.len() && !block_starts_at(lines, j + 1) {
                // The newline marker is added when the next line is appended.
            }
            j += 1;
        }
        let inlines = parse_inlines(&para);
        if !inlines.is_empty() {
            blocks.push(Block::Paragraph {
                inlines,
                line: line_no,
            });
        }
        i = j.max(i + 1);
    }
    blocks
}

fn parse_callout_header(line: &str) -> Option<(String, String)> {
    let t = line.trim();
    let rest = t.strip_prefix("[!")?;
    let close = rest.find(']')?;
    let kind = rest[..close].trim().to_lowercase();
    if kind.is_empty() || !kind.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return None;
    }
    let title = rest[close + 1..].trim().to_owned();
    Some((kind, title))
}

// ---------------------------------------------------------------------------
// Inline parser
// ---------------------------------------------------------------------------

pub fn parse_inlines(text: &str) -> Vec<Inline> {
    let chars: Vec<char> = text.chars().collect();
    merge_text(parse_seq(&chars))
}

fn merge_text(inlines: Vec<Inline>) -> Vec<Inline> {
    let mut out: Vec<Inline> = Vec::with_capacity(inlines.len());
    for item in inlines {
        match item {
            Inline::Text(t) if t.is_empty() => {}
            Inline::Text(t) => {
                if let Some(Inline::Text(prev)) = out.last_mut() {
                    prev.push_str(&t);
                } else {
                    out.push(Inline::Text(t));
                }
            }
            other => out.push(other),
        }
    }
    out
}

fn is_ascii_punct(c: char) -> bool {
    c.is_ascii_punctuation()
}

fn find_seq(chars: &[char], from: usize, seq: &[char]) -> Option<usize> {
    if seq.is_empty() || from >= chars.len() {
        return None;
    }
    let mut i = from;
    while i + seq.len() <= chars.len() {
        if chars[i..i + seq.len()] == *seq {
            // Not escaped by an odd number of backslashes.
            let mut backslashes = 0usize;
            let mut k = i;
            while k > 0 && chars[k - 1] == '\\' {
                backslashes += 1;
                k -= 1;
            }
            if backslashes % 2 == 0 {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

fn chars_to_string(chars: &[char]) -> String {
    chars.iter().collect()
}

fn parse_seq(chars: &[char]) -> Vec<Inline> {
    let mut out = Vec::new();
    let mut text = String::new();
    let len = chars.len();
    let mut i = 0usize;

    macro_rules! flush {
        () => {
            if !text.is_empty() {
                out.push(Inline::Text(std::mem::take(&mut text)));
            }
        };
    }

    while i < len {
        let c = chars[i];
        match c {
            '\\' if i + 1 < len && is_ascii_punct(chars[i + 1]) => {
                text.push(chars[i + 1]);
                i += 2;
            }
            '`' => {
                let run = chars[i..].iter().take_while(|&&ch| ch == '`').count();
                let delim: Vec<char> = std::iter::repeat('`').take(run).collect();
                if let Some(end) = find_seq(chars, i + run, &delim) {
                    flush!();
                    let mut inner = &chars[i + run..end];
                    if inner.len() >= 2
                        && inner.first() == Some(&' ')
                        && inner.last() == Some(&' ')
                        && inner.iter().any(|&ch| ch != ' ')
                    {
                        inner = &inner[1..inner.len() - 1];
                    }
                    out.push(Inline::Code(chars_to_string(inner)));
                    i = end + run;
                } else {
                    for _ in 0..run {
                        text.push('`');
                    }
                    i += run;
                }
            }
            '!' if i + 1 < len && chars[i + 1] == '[' => {
                if i + 2 < len && chars[i + 2] == '[' {
                    if let Some((inline, next)) = parse_wiki(chars, i + 1, true) {
                        flush!();
                        out.push(inline);
                        i = next;
                    } else {
                        text.push('!');
                        i += 1;
                    }
                } else if let Some((inline, next)) = parse_md_link(chars, i, true) {
                    flush!();
                    out.push(inline);
                    i = next;
                } else {
                    text.push('!');
                    i += 1;
                }
            }
            '[' => {
                if i + 1 < len && chars[i + 1] == '[' {
                    if let Some((inline, next)) = parse_wiki(chars, i, false) {
                        flush!();
                        out.push(inline);
                        i = next;
                    } else {
                        text.push('[');
                        i += 1;
                    }
                } else if i + 1 < len && chars[i + 1] == '^' {
                    if let Some(end) = chars[i + 2..].iter().position(|&ch| ch == ']') {
                        let id = chars_to_string(&chars[i + 2..i + 2 + end]);
                        if !id.is_empty() && !id.contains(char::is_whitespace) {
                            flush!();
                            out.push(Inline::Footnote(id));
                            i = i + 2 + end + 1;
                        } else {
                            text.push('[');
                            i += 1;
                        }
                    } else {
                        text.push('[');
                        i += 1;
                    }
                } else if let Some((inline, next)) = parse_md_link(chars, i, false) {
                    flush!();
                    out.push(inline);
                    i = next;
                } else {
                    text.push('[');
                    i += 1;
                }
            }
            '%' if i + 1 < len && chars[i + 1] == '%' => {
                if let Some(end) = find_seq(chars, i + 2, &['%', '%']) {
                    flush!();
                    out.push(Inline::Comment(chars_to_string(&chars[i + 2..end])));
                    i = end + 2;
                } else {
                    text.push('%');
                    i += 1;
                }
            }
            '=' if i + 1 < len && chars[i + 1] == '=' => {
                if let Some(end) = find_seq(chars, i + 2, &['=', '=']) {
                    if end > i + 2 {
                        flush!();
                        out.push(Inline::Highlight(parse_seq(&chars[i + 2..end])));
                        i = end + 2;
                        continue;
                    }
                }
                text.push('=');
                i += 1;
            }
            '~' if i + 1 < len && chars[i + 1] == '~' => {
                if let Some(end) = find_seq(chars, i + 2, &['~', '~']) {
                    if end > i + 2 {
                        flush!();
                        out.push(Inline::Strike(parse_seq(&chars[i + 2..end])));
                        i = end + 2;
                        continue;
                    }
                }
                text.push('~');
                i += 1;
            }
            '*' | '_' => {
                let ch = c;
                let boundary_ok = if ch == '_' {
                    i == 0 || !chars[i - 1].is_alphanumeric()
                } else {
                    true
                };
                let run = chars[i..].iter().take_while(|&&x| x == ch).count();
                let mut matched = false;
                if boundary_ok && run >= 3 {
                    let delim = [ch, ch, ch];
                    if let Some(end) = find_seq(chars, i + 3, &delim) {
                        if end > i + 3 {
                            flush!();
                            out.push(Inline::BoldItalic(parse_seq(&chars[i + 3..end])));
                            i = end + 3;
                            matched = true;
                        }
                    }
                }
                if !matched && boundary_ok && run >= 2 {
                    let delim = [ch, ch];
                    if let Some(end) = find_seq(chars, i + 2, &delim) {
                        if end > i + 2 {
                            flush!();
                            out.push(Inline::Bold(parse_seq(&chars[i + 2..end])));
                            i = end + 2;
                            matched = true;
                        }
                    }
                }
                if !matched && boundary_ok && run == 1 {
                    // Single emphasis cannot close on whitespace.
                    let mut search = i + 1;
                    while let Some(end) = find_seq(chars, search, &[ch]) {
                        let closing_ok = end > i + 1
                            && !chars[end - 1].is_whitespace()
                            && (ch != '_' || end + 1 >= len || !chars[end + 1].is_alphanumeric())
                            && !(end + 1 < len && chars[end + 1] == ch)
                            && !(end > 0 && chars[end - 1] == ch);
                        if closing_ok {
                            flush!();
                            out.push(Inline::Italic(parse_seq(&chars[i + 1..end])));
                            i = end + 1;
                            matched = true;
                            break;
                        }
                        search = end + 1;
                    }
                }
                if !matched {
                    for _ in 0..run.min(3) {
                        text.push(ch);
                    }
                    i += run.min(3);
                }
            }
            '$' => {
                if i + 1 < len && chars[i + 1] != '$' && !chars[i + 1].is_whitespace() {
                    if let Some(rel) = chars[i + 1..].iter().position(|&ch| ch == '$') {
                        let end = i + 1 + rel;
                        if end > i + 1 && !chars[end - 1].is_whitespace() {
                            // Do not treat currency like "$5 and $10" as math.
                            let inner = chars_to_string(&chars[i + 1..end]);
                            if !inner.chars().all(|ch| ch.is_ascii_digit() || ch == ',' || ch == '.') {
                                flush!();
                                out.push(Inline::Math(inner));
                                i = end + 1;
                                continue;
                            }
                        }
                    }
                }
                text.push('$');
                i += 1;
            }
            '#' => {
                let prev_ok = i == 0
                    || chars[i - 1].is_whitespace()
                    || matches!(chars[i - 1], '(' | '[' | '{' | '>' | '*');
                let mut end = i + 1;
                while end < len && is_tag_char(chars[end]) {
                    end += 1;
                }
                let tag = chars_to_string(&chars[i + 1..end]);
                let valid = prev_ok
                    && !tag.is_empty()
                    && tag.chars().any(|ch| ch.is_alphabetic())
                    && !tag.ends_with('/');
                if valid {
                    flush!();
                    out.push(Inline::Tag(tag));
                    i = end;
                } else {
                    text.push('#');
                    i += 1;
                }
            }
            '<' => {
                if let Some(rel) = chars[i + 1..].iter().position(|&ch| ch == '>') {
                    let inner = chars_to_string(&chars[i + 1..i + 1 + rel]);
                    let lower = inner.to_lowercase();
                    if (lower.starts_with("http://")
                        || lower.starts_with("https://")
                        || lower.starts_with("mailto:"))
                        && !inner.contains(char::is_whitespace)
                    {
                        flush!();
                        out.push(Inline::Link {
                            text: vec![Inline::Text(inner.clone())],
                            target: inner,
                            wiki: false,
                            embed: false,
                            heading: None,
                        });
                        i = i + 1 + rel + 1;
                        continue;
                    }
                }
                text.push('<');
                i += 1;
            }
            '\n' => {
                flush!();
                out.push(Inline::LineBreak);
                i += 1;
            }
            _ => {
                text.push(c);
                i += 1;
            }
        }
    }
    flush!();
    out
}

fn is_tag_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '/')
}

fn find_closing_double(chars: &[char], from: usize, a: char, b: char) -> Option<usize> {
    let mut i = from;
    while i + 1 < chars.len() {
        if chars[i] == a && chars[i + 1] == b {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn parse_wiki(chars: &[char], open: usize, embed: bool) -> Option<(Inline, usize)> {
    if open + 1 >= chars.len() || chars[open] != '[' || chars[open + 1] != '[' {
        return None;
    }
    let end = find_closing_double(chars, open + 2, ']', ']')?;
    let inner = chars_to_string(&chars[open + 2..end]);
    if inner.trim().is_empty() {
        return None;
    }
    let (target_part, alias) = match inner.split_once('|') {
        Some((left, right)) => (left.trim(), Some(right.trim().to_owned())),
        None => (inner.trim(), None),
    };
    let (target, heading) = match target_part.split_once('#') {
        Some((t, h)) => (t.trim().to_owned(), Some(h.trim().to_owned())),
        None => (target_part.to_owned(), None),
    };
    let next = end + 2;

    if embed {
        if is_image_path(&target) {
            let (width, height) = parse_dimensions(alias.as_deref());
            return Some((
                Inline::Image {
                    src: target,
                    alt: alias.unwrap_or_default(),
                    wiki: true,
                    width,
                    height,
                },
                next,
            ));
        }
        let label = alias
            .clone()
            .or_else(|| {
                if target.is_empty() {
                    heading.clone()
                } else {
                    Some(target.clone())
                }
            })
            .unwrap_or_default();
        return Some((
            Inline::Link {
                text: vec![Inline::Text(label)],
                target,
                wiki: true,
                embed: true,
                heading,
            },
            next,
        ));
    }

    let label = alias.unwrap_or_else(|| {
        let mut s = if target.is_empty() {
            String::new()
        } else {
            target.clone()
        };
        if let Some(h) = &heading {
            if !s.is_empty() {
                s.push_str(" > ");
            }
            s.push_str(h);
        }
        s
    });
    Some((
        Inline::Link {
            text: vec![Inline::Text(label)],
            target,
            wiki: true,
            embed: false,
            heading,
        },
        next,
    ))
}

fn parse_dimensions(alias: Option<&str>) -> (Option<u32>, Option<u32>) {
    let Some(a) = alias else {
        return (None, None);
    };
    let a = a.trim();
    if let Some((w, h)) = a.split_once('x') {
        (w.trim().parse().ok(), h.trim().parse().ok())
    } else if let Ok(w) = a.parse::<u32>() {
        (Some(w), None)
    } else {
        (None, None)
    }
}

fn parse_md_link(chars: &[char], open: usize, image: bool) -> Option<(Inline, usize)> {
    let bracket = if image { open + 1 } else { open };
    if bracket >= chars.len() || chars[bracket] != '[' {
        return None;
    }
    // Find the matching ']', allowing nested brackets in the label.
    let mut depth = 0usize;
    let mut close = None;
    let mut idx = bracket;
    while idx < chars.len() {
        match chars[idx] {
            '\\' => {
                idx += 2;
                continue;
            }
            '[' => depth += 1,
            ']' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    close = Some(idx);
                    break;
                }
            }
            _ => {}
        }
        idx += 1;
    }
    let close = close?;
    if close + 1 >= chars.len() || chars[close + 1] != '(' {
        return None;
    }
    // Balanced closing paren.
    let mut paren_depth = 0usize;
    let mut end = None;
    let mut k = close + 1;
    while k < chars.len() {
        match chars[k] {
            '\\' => {
                k += 2;
                continue;
            }
            '(' => paren_depth += 1,
            ')' => {
                paren_depth = paren_depth.saturating_sub(1);
                if paren_depth == 0 {
                    end = Some(k);
                    break;
                }
            }
            _ => {}
        }
        k += 1;
    }
    let end = end?;
    let label_chars = &chars[bracket + 1..close];
    let dest_raw = chars_to_string(&chars[close + 2..end]);
    let dest_raw = dest_raw.trim();
    let dest = if let Some(rest) = dest_raw.strip_prefix('<') {
        rest.split('>').next().unwrap_or(rest).to_owned()
    } else {
        dest_raw.split_whitespace().next().unwrap_or("").to_owned()
    };
    if dest.is_empty() {
        return None;
    }
    let next = end + 1;
    if image {
        return Some((
            Inline::Image {
                src: dest,
                alt: chars_to_string(label_chars),
                wiki: false,
                width: None,
                height: None,
            },
            next,
        ));
    }
    let label_str = chars_to_string(label_chars);
    let text = parse_seq(label_chars);
    // Relative .md links and pure anchors act like wiki links.
    let lower = dest.to_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:")
        || lower.starts_with("obsidian://") || lower.starts_with("file://")
    {
        Some((
            Inline::Link {
                text: if text.is_empty() { vec![Inline::Text(dest.clone())] } else { text },
                target: dest,
                wiki: false,
                embed: false,
                heading: None,
            },
            next,
        ))
    } else if lower.ends_with(".md") || lower.contains(".md#") || dest.starts_with('#') {
        let (target, heading) = match dest.split_once('#') {
            Some((t, h)) => (t.trim().to_owned(), Some(h.trim().to_owned())),
            None => (dest.clone(), None),
        };
        let _ = label_str;
        Some((
            Inline::Link {
                text: if text.is_empty() { vec![Inline::Text(dest.clone())] } else { text },
                target,
                wiki: true,
                embed: false,
                heading,
            },
            next,
        ))
    } else {
        Some((
            Inline::Link {
                text: if text.is_empty() { vec![Inline::Text(dest.clone())] } else { text },
                target: dest,
                wiki: false,
                embed: false,
                heading: None,
            },
            next,
        ))
    }
}

// ---------------------------------------------------------------------------
// Plain text extraction
// ---------------------------------------------------------------------------

pub fn inlines_plain(inlines: &[Inline]) -> String {
    let mut out = String::new();
    for inline in inlines {
        match inline {
            Inline::Text(t) => out.push_str(t),
            Inline::Code(c) => out.push_str(c),
            Inline::Bold(v) | Inline::Italic(v) | Inline::BoldItalic(v)
            | Inline::Strike(v) | Inline::Highlight(v) => out.push_str(&inlines_plain(v)),
            Inline::Link { text, .. } => out.push_str(&inlines_plain(text)),
            Inline::Image { alt, src, .. } => {
                if !alt.is_empty() {
                    out.push_str(alt);
                } else {
                    out.push_str(src);
                }
            }
            Inline::Tag(t) => {
                out.push('#');
                out.push_str(t);
            }
            Inline::Math(m) => out.push_str(m),
            Inline::Footnote(f) => {
                out.push_str("[^");
                out.push_str(f);
                out.push(']');
            }
            Inline::Comment(_) => {}
            Inline::LineBreak => out.push(' '),
        }
    }
    out
}

pub fn blocks_plain(blocks: &[Block]) -> String {
    let mut out = String::new();
    for block in blocks {
        match block {
            Block::Heading { inlines, .. } | Block::Paragraph { inlines, .. } => {
                out.push_str(&inlines_plain(inlines));
                out.push('\n');
            }
            Block::Code { code, .. } => {
                out.push_str(code);
                out.push('\n');
            }
            Block::Quote { blocks, .. } => out.push_str(&blocks_plain(blocks)),
            Block::Callout { title, blocks, .. } => {
                out.push_str(title);
                out.push('\n');
                out.push_str(&blocks_plain(blocks));
            }
            Block::List { items, .. } => {
                for item in items {
                    out.push_str(&blocks_plain(&item.blocks));
                }
            }
            Block::Table { headers, rows, .. } => {
                for h in headers {
                    out.push_str(&inlines_plain(h));
                    out.push(' ');
                }
                out.push('\n');
                for row in rows {
                    for cell in row {
                        out.push_str(&inlines_plain(cell));
                        out.push(' ');
                    }
                    out.push('\n');
                }
            }
            Block::Rule { .. } => out.push('\n'),
            Block::Math { code, .. } => {
                out.push_str(code);
                out.push('\n');
            }
            Block::Html { raw, .. } => {
                out.push_str(raw);
                out.push('\n');
            }
        }
    }
    out
}

pub fn plain_text(source: &str) -> String {
    let doc = parse(source);
    blocks_plain(&doc.blocks)
}

// ---------------------------------------------------------------------------
// Metadata scan
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct HeadingInfo {
    pub level: u8,
    pub text: String,
    pub line: usize,
}

#[derive(Clone, Debug, Default)]
pub struct LinkUse {
    pub target: String,
    pub heading: Option<String>,
    pub embed: bool,
    pub wiki: bool,
    pub line: usize,
    pub label: String,
}

#[derive(Clone, Debug, Default)]
pub struct DocScan {
    pub headings: Vec<HeadingInfo>,
    pub links: Vec<LinkUse>,
    pub tags: Vec<String>,
    pub words: usize,
    pub excerpt: String,
}

pub fn scan(doc: &Document) -> DocScan {
    let mut scan = DocScan::default();
    let mut tag_seen: HashSet<String> = HashSet::new();
    collect_blocks(&doc.blocks, &mut scan, &mut tag_seen);
    if let Some(fm) = &doc.frontmatter {
        for (key, value) in fm {
            let k = key.to_lowercase();
            if k == "tags" || k == "tag" {
                for t in value.split(',') {
                    let t = t.trim().trim_start_matches('#');
                    if !t.is_empty() && tag_seen.insert(t.to_lowercase()) {
                        scan.tags.push(t.to_owned());
                    }
                }
            }
        }
    }
    let plain = blocks_plain(&doc.blocks);
    scan.words = crate::util::word_count(&plain);
    let excerpt: String = plain
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(220)
        .collect();
    scan.excerpt = excerpt;
    scan
}

fn collect_inline_links(inlines: &[Inline], line: usize, scan: &mut DocScan, tags: &mut HashSet<String>) {
    for inline in inlines {
        match inline {
            Inline::Link { target, heading, embed, wiki, text, .. } => {
                scan.links.push(LinkUse {
                    target: target.clone(),
                    heading: heading.clone(),
                    embed: *embed,
                    wiki: *wiki,
                    line,
                    label: inlines_plain(text),
                });
                collect_inline_links(text, line, scan, tags);
            }
            Inline::Tag(t) => {
                if tags.insert(t.to_lowercase()) {
                    scan.tags.push(t.clone());
                }
            }
            Inline::Bold(v) | Inline::Italic(v) | Inline::BoldItalic(v)
            | Inline::Strike(v) | Inline::Highlight(v) => {
                collect_inline_links(v, line, scan, tags)
            }
            Inline::Image { src, .. } => {
                scan.links.push(LinkUse {
                    target: src.clone(),
                    heading: None,
                    embed: true,
                    wiki: true,
                    line,
                    label: src.clone(),
                });
            }
            _ => {}
        }
    }
}

fn collect_blocks(blocks: &[Block], scan: &mut DocScan, tags: &mut HashSet<String>) {
    for block in blocks {
        match block {
            Block::Heading { level, inlines, line } => {
                scan.headings.push(HeadingInfo {
                    level: *level,
                    text: inlines_plain(inlines),
                    line: *line,
                });
                collect_inline_links(inlines, *line, scan, tags);
            }
            Block::Paragraph { inlines, line } => {
                collect_inline_links(inlines, *line, scan, tags);
            }
            Block::Quote { blocks, .. } | Block::Callout { blocks, .. } => {
                collect_blocks(blocks, scan, tags);
            }
            Block::List { items, .. } => {
                for item in items {
                    collect_blocks(&item.blocks, scan, tags);
                }
            }
            Block::Table { headers, rows, line, .. } => {
                for cell in headers {
                    collect_inline_links(cell, *line, scan, tags);
                }
                for row in rows {
                    for cell in row {
                        collect_inline_links(cell, *line, scan, tags);
                    }
                }
            }
            _ => {}
        }
    }
}

/// Cheaply extract only headings (for snippets and exports).
pub fn extract_headings(source: &str) -> Vec<HeadingInfo> {
    scan(&parse(source)).headings
}

// ---------------------------------------------------------------------------
// Rich-text layout jobs (reading view, canvas, previews)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkTarget {
    Wiki {
        target: String,
        heading: Option<String>,
        embed: bool,
    },
    Url(String),
    Tag(String),
}

#[derive(Clone, Debug)]
pub struct LinkRange {
    pub start: usize,
    pub end: usize,
    pub target: LinkTarget,
}

#[derive(Clone, Debug)]
pub struct BuiltJob {
    pub job: LayoutJob,
    pub links: Vec<LinkRange>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontChoice {
    Text,
    Heading(u8),
    Mono,
}

#[derive(Clone)]
pub struct BuildOpts<'a> {
    pub palette: &'a Palette,
    pub size: f32,
    pub color: Color32,
    pub font: FontChoice,
    pub max_width: f32,
    pub link_underlines: bool,
}

impl<'a> BuildOpts<'a> {
    pub fn body(palette: &'a Palette, size: f32, max_width: f32) -> Self {
        Self {
            palette,
            size,
            color: palette.text,
            font: FontChoice::Text,
            max_width,
            link_underlines: true,
        }
    }

    pub fn heading(palette: &'a Palette, level: u8, max_width: f32) -> Self {
        let (size, color) = heading_font(palette, level);
        Self {
            palette,
            size,
            color,
            font: FontChoice::Heading(level),
            max_width,
            link_underlines: true,
        }
    }
}

pub fn heading_font(p: &Palette, level: u8) -> (f32, Color32) {
    match level {
        1 => (30.0, p.gold),
        2 => (23.0, p.gold),
        3 => (17.0, p.flame),
        4 => (17.0, p.text),
        5 => (15.0, p.text),
        _ => (13.0, p.text_dim),
    }
}

#[derive(Clone, Copy, Default)]
struct State {
    bold: bool,
    italic: bool,
    strike: bool,
    highlight: bool,
    in_link: bool,
    code: bool,
}

fn make_format(state: State, opts: &BuildOpts, color: Color32, background: Color32) -> TextFormat {
    let p = opts.palette;
    let font_id = if state.code {
        theme::mono((opts.size * 0.9).max(10.0))
    } else {
        match opts.font {
            FontChoice::Heading(_level) => theme::pixel_bold(opts.size.max(10.0)),
            FontChoice::Mono => {
                if state.bold {
                    theme::mono_bold(opts.size)
                } else {
                    theme::mono(opts.size)
                }
            }
            FontChoice::Text => {
                if state.bold {
                    theme::bold(opts.size)
                } else {
                    theme::body(opts.size)
                }
            }
        }
    };
    let mut fmt = TextFormat::simple(font_id, color);
    fmt.background = background;
    fmt.italics = state.italic;
    if state.strike {
        fmt.strikethrough = Stroke::new(1.0, p.text_dim);
    }
    if state.in_link && opts.link_underlines {
        fmt.underline = Stroke::new(1.0, p.ember);
    }
    fmt
}

pub fn build_job(inlines: &[Inline], opts: &BuildOpts) -> BuiltJob {
    let mut out = BuiltJob {
        job: LayoutJob::default(),
        links: Vec::new(),
    };
    out.job.wrap.max_width = opts.max_width;
    out.job.break_on_newline = true;
    append_inlines(&mut out, inlines, State::default(), opts, 0);
    if out.job.text.is_empty() {
        let fmt = make_format(State::default(), opts, opts.color, Color32::TRANSPARENT);
        out.job.append(" ", 0.0, fmt);
    }
    out
}

fn append_inlines(
    out: &mut BuiltJob,
    inlines: &[Inline],
    state: State,
    opts: &BuildOpts,
    depth: usize,
) {
    let p = opts.palette;
    for inline in inlines {
        match inline {
            Inline::Text(t) => {
                let color = if state.in_link {
                    p.flame
                } else if state.highlight {
                    p.text
                } else {
                    opts.color
                };
                let bg = if state.highlight { p.blood } else { Color32::TRANSPARENT };
                let fmt = make_format(state, opts, color, bg);
                out.job.append(t, 0.0, fmt);
            }
            Inline::Code(c) => {
                let mut s = state;
                s.code = true;
                let fmt = make_format(s, opts, p.gold, p.code_bg);
                out.job.append(c, 0.0, fmt);
            }
            Inline::Bold(inner) => {
                let mut s = state;
                s.bold = true;
                append_inlines(out, inner, s, opts, depth + 1);
            }
            Inline::Italic(inner) => {
                let mut s = state;
                s.italic = true;
                append_inlines(out, inner, s, opts, depth + 1);
            }
            Inline::BoldItalic(inner) => {
                let mut s = state;
                s.bold = true;
                s.italic = true;
                append_inlines(out, inner, s, opts, depth + 1);
            }
            Inline::Strike(inner) => {
                let mut s = state;
                s.strike = true;
                append_inlines(out, inner, s, opts, depth + 1);
            }
            Inline::Highlight(inner) => {
                let mut s = state;
                s.highlight = true;
                append_inlines(out, inner, s, opts, depth + 1);
            }
            Inline::Link { text, target, wiki, embed, heading } => {
                let link_target = if *wiki {
                    LinkTarget::Wiki {
                        target: target.clone(),
                        heading: heading.clone(),
                        embed: *embed,
                    }
                } else if target.starts_with('#') {
                    LinkTarget::Wiki {
                        target: String::new(),
                        heading: Some(target.trim_start_matches('#').to_owned()),
                        embed: false,
                    }
                } else {
                    LinkTarget::Url(target.clone())
                };
                let start = out.job.text.len();
                let mut s = state;
                s.in_link = true;
                s.bold = true;
                append_inlines(out, text, s, opts, depth + 1);
                let end = out.job.text.len();
                if end > start {
                    out.links.push(LinkRange {
                        start,
                        end,
                        target: link_target,
                    });
                }
            }
            Inline::Image { src, alt, .. } => {
                let mut s = state;
                s.italic = true;
                let label = if alt.is_empty() {
                    format!("[{src}]")
                } else {
                    format!("[{alt}]")
                };
                let fmt = make_format(s, opts, p.text_dim, Color32::TRANSPARENT);
                out.job.append(&label, 0.0, fmt);
            }
            Inline::Tag(tag) => {
                let start = out.job.text.len();
                let mut s = state;
                s.in_link = true;
                s.bold = true;
                let fmt = make_format(s, opts, p.gold, Color32::TRANSPARENT);
                out.job.append(&format!("#{tag}"), 0.0, fmt);
                let end = out.job.text.len();
                out.links.push(LinkRange {
                    start,
                    end,
                    target: LinkTarget::Tag(tag.clone()),
                });
            }
            Inline::Math(m) => {
                let mut s = state;
                s.code = true;
                let fmt = make_format(s, opts, p.gold, p.code_bg);
                out.job.append(m, 0.0, fmt);
            }
            Inline::Footnote(f) => {
                let fmt = make_format(state, opts, p.text_faint, Color32::TRANSPARENT);
                out.job.append(&format!("[^{f}]"), 0.0, fmt);
            }
            Inline::Comment(_) => {}
            Inline::LineBreak => {
                let fmt = make_format(state, opts, opts.color, Color32::TRANSPARENT);
                out.job.append("\n", 0.0, fmt);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Code highlighting
// ---------------------------------------------------------------------------

pub fn lang_label(lang: &str) -> String {
    if lang.is_empty() {
        return "TEXT".to_owned();
    }
    let l = lang.to_lowercase();
    let display = match l.as_str() {
        "rs" => "rust",
        "py" => "python",
        "js" => "javascript",
        "ts" => "typescript",
        "sh" | "zsh" => "bash",
        "md" => "markdown",
        "yml" => "yaml",
        "c++" => "cpp",
        "cs" => "csharp",
        _ => return l.to_uppercase(),
    };
    display.to_uppercase()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LangFamily {
    Rust,
    Python,
    Js,
    CLike,
    Shell,
    Data,
    Markup,
    Css,
    Sql,
    Generic,
}

fn family_of(lang: &str) -> LangFamily {
    match lang.to_lowercase().as_str() {
        "rust" | "rs" => LangFamily::Rust,
        "python" | "py" | "python3" => LangFamily::Python,
        "js" | "javascript" | "jsx" | "ts" | "typescript" | "tsx" | "go" | "golang"
        | "swift" | "kotlin" | "kt" | "java" | "zig" | "dart" => LangFamily::Js,
        "c" | "h" | "cpp" | "c++" | "cc" | "hpp" | "cs" | "csharp" | "php" | "lua" => {
            LangFamily::CLike
        }
        "sh" | "bash" | "zsh" | "shell" | "fish" | "console" => LangFamily::Shell,
        "json" | "yaml" | "yml" | "toml" | "ini" | "xml" | "csv" => LangFamily::Data,
        "html" | "htm" | "markdown" | "md" | "svg" => LangFamily::Markup,
        "css" | "scss" | "less" => LangFamily::Css,
        "sql" => LangFamily::Sql,
        _ => LangFamily::Generic,
    }
}

fn keywords_for(family: LangFamily) -> &'static [&'static str] {
    match family {
        LangFamily::Rust => &[
            "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum",
            "extern", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move",
            "mut", "pub", "ref", "return", "self", "Self", "static", "struct", "super", "trait",
            "type", "unsafe", "use", "where", "while", "true", "false",
        ],
        LangFamily::Python => &[
            "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del",
            "elif", "else", "except", "finally", "for", "from", "global", "if", "import", "in",
            "is", "lambda", "nonlocal", "not", "or", "pass", "raise", "return", "try", "while",
            "with", "yield", "True", "False", "None", "self",
        ],
        LangFamily::Js => &[
            "async", "await", "break", "case", "catch", "class", "const", "continue", "default",
            "delete", "do", "else", "enum", "export", "extends", "finally", "for", "from",
            "function", "if", "implements", "import", "in", "instanceof", "interface", "let",
            "new", "of", "package", "private", "public", "return", "static", "super", "switch",
            "this", "throw", "try", "type", "typeof", "var", "void", "while", "yield", "true",
            "false", "null", "undefined", "func", "defer", "go", "range", "chan", "select",
            "struct", "map", "nil", "package", "fn", "pub", "use", "mod",
        ],
        LangFamily::CLike => &[
            "auto", "break", "case", "class", "const", "continue", "default", "do", "else",
            "enum", "extern", "for", "goto", "if", "inline", "namespace", "new", "operator",
            "private", "protected", "public", "return", "sizeof", "static", "struct", "switch",
            "template", "this", "throw", "try", "typedef", "typename", "union", "using",
            "virtual", "void", "volatile", "while", "int", "char", "float", "double", "bool",
            "long", "short", "unsigned", "signed", "TRUE", "FALSE", "NULL", "nullptr", "true",
            "false", "fn", "let", "mut", "pub", "impl", "trait",
        ],
        LangFamily::Shell => &[
            "if", "then", "else", "elif", "fi", "for", "while", "do", "done", "case", "esac",
            "function", "in", "return", "exit", "export", "local", "readonly", "echo", "cd",
            "set", "unset", "source",
        ],
        LangFamily::Data => &["true", "false", "null"],
        LangFamily::Markup => &["true", "false"],
        LangFamily::Css => &["important", "media", "keyframes", "import", "supports"],
        LangFamily::Sql => &[
            "SELECT", "FROM", "WHERE", "INSERT", "INTO", "VALUES", "UPDATE", "SET", "DELETE",
            "CREATE", "TABLE", "DROP", "ALTER", "JOIN", "LEFT", "RIGHT", "INNER", "OUTER", "ON",
            "AND", "OR", "NOT", "NULL", "ORDER", "BY", "GROUP", "HAVING", "LIMIT", "AS",
            "select", "from", "where", "insert", "into", "values", "update", "set", "delete",
            "create", "table", "join", "and", "or", "not", "null", "order", "by", "limit", "as",
        ],
        LangFamily::Generic => &["true", "false", "null", "if", "else", "for", "while", "return"],
    }
}

pub fn highlight_code(lang: &str, code: &str, p: &Palette, size: f32, max_width: f32) -> LayoutJob {
    let family = family_of(lang);
    let keywords = keywords_for(family);
    let mut job = LayoutJob::default();
    job.wrap.max_width = max_width;
    job.break_on_newline = true;

    let chars: Vec<char> = code.chars().collect();
    let len = chars.len();
    let mut i = 0usize;

    let fmt = |font_id: egui::FontId, color: Color32| TextFormat::simple(font_id, color);
    let base = |color: Color32| fmt(theme::mono(size), color);
    let italic = |color: Color32| {
        let mut f = fmt(theme::mono(size), color);
        f.italics = true;
        f
    };
    let bold = |color: Color32| fmt(theme::mono_bold(size), color);

    let line_comment: &[&str] = match family {
        LangFamily::Rust | LangFamily::Js | LangFamily::CLike | LangFamily::Sql => &["//"],
        LangFamily::Python | LangFamily::Shell | LangFamily::Data | LangFamily::Css => &["#"],
        LangFamily::Markup => &["<!--"],
        LangFamily::Generic => &["//", "#"],
    };
    let block_comment: Option<(&str, &str)> = match family {
        LangFamily::Rust | LangFamily::Js | LangFamily::CLike | LangFamily::Css => {
            Some(("/*", "*/"))
        }
        _ => None,
    };

    while i < len {
        let c = chars[i];
        let rest: String = chars[i..].iter().take(4).collect();
        // Line comments.
        let mut matched_comment = false;
        for marker in line_comment {
            if rest.starts_with(marker) || (family == LangFamily::Data && c == '#') {
                let marker_chars: Vec<char> = marker.chars().collect();
                let mut j = i;
                while j < len && chars[j] != '\n' {
                    j += 1;
                }
                let text: String = chars[i..j].iter().collect();
                job.append(&text, 0.0, italic(p.text_faint));
                i = j;
                matched_comment = true;
                let _ = marker_chars;
                break;
            }
        }
        if matched_comment {
            continue;
        }
        if let Some((start, end)) = block_comment {
            if rest.starts_with(start) {
                let end_chars: Vec<char> = end.chars().collect();
                let mut j = i + start.chars().count();
                let mut close = len;
                while j + end_chars.len() <= len {
                    if chars[j..j + end_chars.len()] == end_chars[..] {
                        close = j + end_chars.len();
                        break;
                    }
                    j += 1;
                }
                let text: String = chars[i..close].iter().collect();
                job.append(&text, 0.0, italic(p.text_faint));
                i = close;
                continue;
            }
        }
        // Strings.
        if c == '"' || c == '\'' || c == '`' {
            let quote = c;
            let mut j = i + 1;
            while j < len {
                if chars[j] == '\\' {
                    j += 2;
                    continue;
                }
                if chars[j] == quote {
                    j += 1;
                    break;
                }
                if chars[j] == '\n' && quote != '`' {
                    break;
                }
                j += 1;
            }
            let j = j.min(len);
            let text: String = chars[i..j].iter().collect();
            job.append(&text, 0.0, base(p.gold));
            i = j;
            continue;
        }
        // Numbers.
        if c.is_ascii_digit() {
            let mut j = i + 1;
            while j < len
                && (chars[j].is_ascii_alphanumeric()
                    || chars[j] == '_'
                    || chars[j] == '.'
                    || ((chars[j] == '+' || chars[j] == '-')
                        && j > 0
                        && matches!(chars[j - 1], 'e' | 'E')
                        && family != LangFamily::Data))
            {
                j += 1;
            }
            let text: String = chars[i..j].iter().collect();
            job.append(&text, 0.0, base(p.flame));
            i = j;
            continue;
        }
        // Identifiers / keywords.
        if c.is_alphabetic() || c == '_' {
            let mut j = i + 1;
            while j < len && (chars[j].is_alphanumeric() || chars[j] == '_') {
                j += 1;
            }
            let word: String = chars[i..j].iter().collect();
            let mut next = j;
            while next < len && chars[next] == ' ' {
                next += 1;
            }
            let is_call = next < len && chars[next] == '(';
            let color = if keywords.contains(&word.as_str()) {
                bold(p.ember)
            } else if matches!(word.as_str(), "true" | "false" | "None" | "null" | "nil" | "self" | "this")
            {
                base(p.flame)
            } else if is_call {
                bold(p.gold)
            } else if word.chars().next().map(|x| x.is_uppercase()).unwrap_or(false) {
                base(p.flame)
            } else {
                base(p.text)
            };
            job.append(&word, 0.0, color);
            i = j;
            continue;
        }
        // Markdown/HTML tags and CSS at-rules: colour tag delimiters.
        if family == LangFamily::Markup && (c == '<' || c == '>') {
            job.append(&c.to_string(), 0.0, bold(p.crimson));
            i += 1;
            continue;
        }
        if c == '\n' {
            job.append("\n", 0.0, base(p.text));
            i += 1;
            continue;
        }
        if c.is_whitespace() {
            let mut j = i + 1;
            while j < len && chars[j].is_whitespace() && chars[j] != '\n' {
                j += 1;
            }
            let text: String = chars[i..j].iter().collect();
            job.append(&text, 0.0, base(p.text));
            i = j;
            continue;
        }
        // Punctuation.
        job.append(&c.to_string(), 0.0, base(p.text_dim));
        i += 1;
    }
    if job.text.is_empty() {
        job.append(" ", 0.0, base(p.text));
    }
    job
}

// ---------------------------------------------------------------------------
// HTML export
// ---------------------------------------------------------------------------

pub struct HtmlCtx<'a> {
    /// Maps a link target to an href (relative path or URL), or None.
    pub resolve_link: &'a dyn Fn(&LinkTarget) -> Option<String>,
    /// Maps an embedded asset src to an href, or None (falls back to src).
    pub resolve_asset: &'a dyn Fn(&str) -> Option<String>,
}

pub fn render_html(doc: &Document, ctx: &HtmlCtx) -> String {
    let mut out = String::new();
    if let (Some(pairs), _) = (&doc.frontmatter, &doc.frontmatter_raw) {
        if !pairs.is_empty() {
            out.push_str("<div class=\"properties\"><div class=\"props-title\">PROPERTIES</div><dl>");
            for (k, v) in pairs {
                out.push_str("<dt>");
                out.push_str(&html_escape(k));
                out.push_str("</dt><dd>");
                out.push_str(&html_escape(v));
                out.push_str("</dd>");
            }
            out.push_str("</dl></div>");
        }
    }
    render_html_blocks(&doc.blocks, ctx, &mut out);
    out
}

fn render_html_blocks(blocks: &[Block], ctx: &HtmlCtx, out: &mut String) {
    for block in blocks {
        match block {
            Block::Heading { level, inlines, .. } => {
                let text = inlines_plain(inlines);
                let id = heading_id(&text);
                out.push_str(&format!("<h{level} id=\"{}\">", html_escape(&id)));
                render_html_inlines(inlines, ctx, out);
                out.push_str(&format!("</h{level}>\n"));
            }
            Block::Paragraph { inlines, .. } => {
                out.push_str("<p>");
                render_html_inlines(inlines, ctx, out);
                out.push_str("</p>\n");
            }
            Block::Code { lang, code, .. } => {
                out.push_str(&format!(
                    "<pre><code class=\"language-{}\">{}</code></pre>\n",
                    html_escape(lang),
                    html_escape(code)
                ));
            }
            Block::Quote { blocks, .. } => {
                out.push_str("<blockquote>");
                render_html_blocks(blocks, ctx, out);
                out.push_str("</blockquote>\n");
            }
            Block::Callout { kind, title, blocks, .. } => {
                let t = if title.is_empty() { kind.clone() } else { title.clone() };
                out.push_str(&format!(
                    "<div class=\"callout callout-{}\"><div class=\"callout-title\">{}</div>",
                    html_escape(kind),
                    html_escape(&t)
                ));
                render_html_blocks(blocks, ctx, out);
                out.push_str("</div>\n");
            }
            Block::List { ordered, start, items, .. } => {
                if *ordered {
                    if *start > 1 {
                        out.push_str(&format!("<ol start=\"{start}\">"));
                    } else {
                        out.push_str("<ol>");
                    }
                } else {
                    out.push_str("<ul>");
                }
                for item in items {
                    match item.task {
                        Some(done) => {
                            let checked = if done { " checked" } else { "" };
                            out.push_str(&format!(
                                "<li class=\"task\"><input type=\"checkbox\" disabled{checked}> "
                            ));
                        }
                        None => out.push_str("<li>"),
                    }
                    for (k, b) in item.blocks.iter().enumerate() {
                        if k > 0 {
                            out.push(' ');
                        }
                        if let Block::Paragraph { inlines, .. } = b {
                            render_html_inlines(inlines, ctx, out);
                        } else {
                            render_html_blocks(std::slice::from_ref(b), ctx, out);
                        }
                    }
                    out.push_str("</li>\n");
                }
                out.push_str(if *ordered { "</ol>\n" } else { "</ul>\n" });
            }
            Block::Table { headers, aligns, rows, .. } => {
                out.push_str("<table><thead><tr>");
                for (k, cell) in headers.iter().enumerate() {
                    let align = aligns.get(k).copied().unwrap_or(Align::Left);
                    out.push_str(&format!("<th style=\"text-align:{}\">", align_str(align)));
                    render_html_inlines(cell, ctx, out);
                    out.push_str("</th>");
                }
                out.push_str("</tr></thead><tbody>");
                for row in rows {
                    out.push_str("<tr>");
                    for (k, cell) in row.iter().enumerate() {
                        let align = aligns.get(k).copied().unwrap_or(Align::Left);
                        out.push_str(&format!("<td style=\"text-align:{}\">", align_str(align)));
                        render_html_inlines(cell, ctx, out);
                        out.push_str("</td>");
                    }
                    out.push_str("</tr>");
                }
                out.push_str("</tbody></table>\n");
            }
            Block::Rule { .. } => out.push_str("<hr>\n"),
            Block::Math { code, .. } => {
                out.push_str(&format!("<div class=\"math-block\">$${}$$</div>\n", html_escape(code)));
            }
            Block::Html { raw, .. } => {
                out.push_str(raw);
                out.push('\n');
            }
        }
    }
}

fn align_str(a: Align) -> &'static str {
    match a {
        Align::Left => "left",
        Align::Center => "center",
        Align::Right => "right",
    }
}

pub fn heading_id(text: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for c in text.to_lowercase().chars() {
        if c.is_alphanumeric() {
            out.push(c);
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
    }
    out.trim_matches('-').to_owned()
}

fn render_html_inlines(inlines: &[Inline], ctx: &HtmlCtx, out: &mut String) {
    for inline in inlines {
        match inline {
            Inline::Text(t) => out.push_str(&html_escape(t)),
            Inline::Code(c) => {
                out.push_str("<code>");
                out.push_str(&html_escape(c));
                out.push_str("</code>");
            }
            Inline::Bold(v) => {
                out.push_str("<strong>");
                render_html_inlines(v, ctx, out);
                out.push_str("</strong>");
            }
            Inline::Italic(v) => {
                out.push_str("<em>");
                render_html_inlines(v, ctx, out);
                out.push_str("</em>");
            }
            Inline::BoldItalic(v) => {
                out.push_str("<strong><em>");
                render_html_inlines(v, ctx, out);
                out.push_str("</em></strong>");
            }
            Inline::Strike(v) => {
                out.push_str("<del>");
                render_html_inlines(v, ctx, out);
                out.push_str("</del>");
            }
            Inline::Highlight(v) => {
                out.push_str("<mark>");
                render_html_inlines(v, ctx, out);
                out.push_str("</mark>");
            }
            Inline::Link { text, target, wiki, heading, .. } => {
                let link_target = if *wiki {
                    LinkTarget::Wiki {
                        target: target.clone(),
                        heading: heading.clone(),
                        embed: false,
                    }
                } else {
                    LinkTarget::Url(target.clone())
                };
                match (ctx.resolve_link)(&link_target) {
                    Some(href) => {
                        out.push_str(&format!("<a href=\"{}\">", html_escape(&href)));
                        render_html_inlines(text, ctx, out);
                        out.push_str("</a>");
                    }
                    None => {
                        out.push_str("<span class=\"unresolved\">");
                        render_html_inlines(text, ctx, out);
                        out.push_str("</span>");
                    }
                }
            }
            Inline::Image { src, alt, width, height, .. } => {
                let href = (ctx.resolve_asset)(src).unwrap_or_else(|| src.clone());
                let mut attrs = String::new();
                if let Some(w) = width {
                    attrs.push_str(&format!(" width=\"{w}\""));
                }
                if let Some(h) = height {
                    attrs.push_str(&format!(" height=\"{h}\""));
                }
                out.push_str(&format!(
                    "<img src=\"{}\" alt=\"{}\"{}>",
                    html_escape(&href),
                    html_escape(alt),
                    attrs
                ));
            }
            Inline::Tag(tag) => {
                let target = LinkTarget::Tag(tag.clone());
                match (ctx.resolve_link)(&target) {
                    Some(href) => out.push_str(&format!(
                        "<a class=\"tag\" href=\"{}\">#{}</a>",
                        html_escape(&href),
                        html_escape(tag)
                    )),
                    None => out.push_str(&format!("<span class=\"tag\">#{}</span>", html_escape(tag))),
                }
            }
            Inline::Math(m) => {
                out.push_str(&format!("<span class=\"math\">{}</span>", html_escape(m)));
            }
            Inline::Footnote(f) => {
                out.push_str(&format!("<sup class=\"footnote\">[{}]</sup>", html_escape(f)));
            }
            Inline::Comment(_) => {}
            Inline::LineBreak => out.push_str("<br>\n"),
        }
    }
}

fn hex(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

pub fn html_page(title: &str, body: &str, p: &Palette) -> String {
    format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title}</title>
<style>
:root {{
  --bg: {bg}; --panel: {panel}; --panel-hi: {panel_hi};
  --ember: {ember}; --flame: {flame}; --gold: {gold}; --crimson: {crimson};
  --text: {text}; --dim: {dim}; --faint: {faint}; --border: {border}; --code: {code};
}}
* {{ box-sizing: border-box; }}
html {{ background: var(--bg); }}
body {{
  margin: 0; color: var(--text);
  background-color: var(--bg);
  background-image:
    linear-gradient(45deg, {grain} 25%, transparent 25%, transparent 75%, {grain} 75%),
    linear-gradient(45deg, {grain} 25%, transparent 25%, transparent 75%, {grain} 75%);
  background-size: 8px 8px; background-position: 0 0, 4px 4px;
  font: 16px/1.68 Inter, "Segoe UI", system-ui, sans-serif;
}}
main {{ max-width: 820px; margin: 0 auto; padding: 40px 28px 96px; }}
.banner {{
  height: 10px; margin-bottom: 32px; border: 1px solid var(--border);
  background: repeating-linear-gradient(90deg, var(--ember) 0 4px, var(--crimson) 4px 8px, var(--gold) 8px 10px, #000 10px 14px);
}}
h1, h2, h3, h4, h5, h6 {{
  font-family: "Silkscreen", "Courier New", monospace; line-height: 1.25;
  color: var(--gold); letter-spacing: 0.01em;
}}
h1 {{ font-size: 30px; border-bottom: 2px dotted var(--crimson); padding-bottom: 10px; }}
h2 {{ font-size: 23px; color: var(--gold); }}
h3 {{ font-size: 18px; color: var(--flame); }}
h4, h5 {{ font-size: 16px; color: var(--text); }}
h6 {{ font-size: 13px; color: var(--dim); text-transform: uppercase; }}
a {{ color: var(--flame); text-decoration-color: var(--ember); text-underline-offset: 3px; }}
a:hover {{ color: var(--gold); }}
a.tag {{ color: var(--gold); text-decoration: none; border: 1px solid var(--border); padding: 0 4px; }}
.unresolved {{ color: var(--faint); border-bottom: 1px dashed var(--faint); }}
code {{ background: var(--code); color: var(--gold); padding: 1px 5px; border: 1px solid var(--border); font: 0.9em "JetBrains Mono", ui-monospace, monospace; }}
pre {{ background: var(--code); border: 1px solid var(--border); border-left: 4px solid var(--ember); padding: 14px 16px; overflow-x: auto; }}
pre code {{ background: none; border: 0; padding: 0; color: var(--text); }}
blockquote {{ border-left: 4px solid var(--crimson); margin: 1em 0; padding: 2px 18px; color: var(--dim); background: rgba(255, 74, 18, 0.05); }}
.callout {{ border: 1px solid var(--border); border-left: 4px solid var(--ember); background: var(--panel); padding: 10px 16px; margin: 1em 0; }}
.callout-title {{ font-family: "Silkscreen", monospace; color: var(--flame); margin-bottom: 6px; text-transform: uppercase; font-size: 13px; }}
.callout-warning, .callout-danger {{ border-left-color: var(--crimson); }}
.callout-tip, .callout-success {{ border-left-color: var(--gold); }}
mark {{ background: var(--crimson); color: var(--text); padding: 0 2px; }}
img {{ max-width: 100%; height: auto; border: 1px solid var(--border); image-rendering: auto; }}
table {{ border-collapse: collapse; width: 100%; margin: 1em 0; }}
th {{ background: var(--panel-hi); color: var(--gold); font-family: "Silkscreen", monospace; font-size: 12px; }}
th, td {{ border: 1px solid var(--border); padding: 6px 10px; }}
tr:nth-child(even) td {{ background: var(--panel); }}
hr {{ border: 0; height: 4px; margin: 2em 0; background: repeating-linear-gradient(90deg, var(--ember) 0 4px, transparent 4px 8px); }}
li.task {{ list-style: none; margin-left: -1.4em; }}
input[type=checkbox] {{ accent-color: var(--ember); }}
.properties {{ border: 1px solid var(--border); background: var(--panel); padding: 12px 16px; margin: 0 0 24px; }}
.props-title {{ font-family: "Silkscreen", monospace; color: var(--ember); font-size: 11px; margin-bottom: 6px; }}
.properties dl {{ display: grid; grid-template-columns: minmax(90px, 160px) 1fr; gap: 4px 14px; margin: 0; }}
.properties dt {{ color: var(--dim); font-family: "JetBrains Mono", monospace; font-size: 13px; }}
.properties dd {{ margin: 0; }}
.math, .math-block {{ font-family: "JetBrains Mono", ui-monospace, monospace; color: var(--gold); }}
.math-block {{ background: var(--code); border: 1px solid var(--border); padding: 12px; overflow-x: auto; }}
footer {{ max-width: 820px; margin: 0 auto; padding: 0 28px 40px; color: var(--faint); font-family: "JetBrains Mono", monospace; font-size: 11px; }}
</style>
</head>
<body>
<main>
<div class="banner"></div>
{body}
</main>
<footer>Exported from Ruby Notes · 100% Rust Obsidian-class vault · ember dithering theme</footer>
</body>
</html>
"#,
        title = html_escape(title),
        body = body,
        bg = hex(p.bg),
        panel = hex(p.panel),
        panel_hi = hex(p.panel_hi),
        ember = hex(p.ember),
        flame = hex(p.flame),
        gold = hex(p.gold),
        crimson = hex(p.crimson),
        text = hex(p.text),
        dim = hex(p.text_dim),
        faint = hex(p.text_faint),
        border = hex(p.border),
        code = hex(p.code_bg),
        grain = hex(p.bg_grain),
    )
}

/// Convenience: parse and render a note to a full HTML page.
pub fn note_to_html(title: &str, source: &str, palette: &Palette, ctx: &HtmlCtx) -> String {
    let doc = parse(source);
    let body = render_html(&doc, ctx);
    html_page(title, &body, palette)
}

/// Convert a plain string into inline markdown-lite (used for canvas previews).
pub fn strip_markup_inline(text: &str) -> String {
    inlines_plain(&parse_inlines(text))
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_wiki_links_aliases_headings() {
        let inlines = parse_inlines("See [[Note]] and [[Other#Part|the part]] and ![[pic.png|300]]");
        assert!(inlines.iter().any(|i| matches!(i, Inline::Link { target, wiki: true, .. } if target == "Note")));
        assert!(inlines.iter().any(|i| matches!(
            i,
            Inline::Link { target, heading: Some(h), .. } if target == "Other" && h == "Part"
        )));
        assert!(inlines.iter().any(|i| matches!(
            i,
            Inline::Image { src, width: Some(300), .. } if src == "pic.png"
        )));
    }

    #[test]
    fn parse_blocks() {
        let src = "---\ntags: [rust, notes]\n---\n# Title\n\nSome **bold** text with #tag.\n\n- [ ] task one\n- [x] task two\n\n> [!tip] Hint\n> body\n\n```rust\nfn main() {}\n```\n\n| a | b |\n|---|:-:|\n| 1 | 2 |";
        let doc = parse(src);
        assert_eq!(doc.frontmatter.as_ref().unwrap()[0].1, "rust, notes");
        assert!(matches!(&doc.blocks[0], Block::Heading { level: 1, .. }));
        assert!(matches!(&doc.blocks[1], Block::Paragraph { .. }));
        match &doc.blocks[2] {
            Block::List { items, .. } => {
                assert_eq!(items[0].task, Some(false));
                assert_eq!(items[1].task, Some(true));
            }
            other => panic!("expected list, got {other:?}"),
        }
        assert!(matches!(&doc.blocks[3], Block::Callout { kind, .. } if kind == "tip"));
        assert!(matches!(&doc.blocks[4], Block::Code { lang, .. } if lang == "rust"));
        assert!(matches!(&doc.blocks[5], Block::Table { .. }));
        let scan = scan(&doc);
        assert_eq!(scan.headings.len(), 1);
        assert!(scan.tags.contains(&"tag".to_owned()));
        assert!(scan.tags.contains(&"rust".to_owned()));
    }

    #[test]
    fn emphasis_and_code() {
        let inlines = parse_inlines("This is **bold**, *italic*, `code`, ==mark==, ~~gone~~ and [[A|b]].");
        assert!(format!("{inlines:?}").contains("Bold"));
        assert!(inlines.iter().any(|i| matches!(i, Inline::Code(c) if c == "code")));
        assert!(inlines.iter().any(|i| matches!(i, Inline::Highlight(_))));
        assert!(inlines.iter().any(|i| matches!(i, Inline::Strike(_))));
    }

    #[test]
    fn html_export_escapes_and_links() {
        let doc = parse("# Hi\n\n<script>alert(1)</script>\n\n[[Other]] & <b>x</b>\n");
        let ctx = HtmlCtx {
            resolve_link: &|t| match t {
                LinkTarget::Wiki { target, .. } => Some(format!("{target}.html")),
                _ => None,
            },
            resolve_asset: &|_| None,
        };
        let html = render_html(&doc, &ctx);
        assert!(html.contains("<h1 id=\"hi\">Hi</h1>"));
        assert!(html.contains("&lt;b&gt;x&lt;/b&gt;"));
        assert!(html.contains("href=\"Other.html\""));
    }

    #[test]
    fn frontmatterless_doc() {
        let doc = parse("just text");
        assert!(doc.frontmatter.is_none());
        assert_eq!(doc.blocks.len(), 1);
    }
}
