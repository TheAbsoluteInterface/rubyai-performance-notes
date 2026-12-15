//! Small, dependency-light helpers shared by the vault, the editor and the
//! interface.

use std::path::{Component, Path, PathBuf};

use chrono::{DateTime, Datelike, Local, Timelike};

pub fn html_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 8);
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Byte offset of the start of every line. Always has at least one entry.
pub fn line_starts(text: &str) -> Vec<usize> {
    let mut starts = vec![0];
    for (i, b) in text.bytes().enumerate() {
        if b == b'\n' {
            starts.push(i + 1);
        }
    }
    starts
}

pub fn line_count(text: &str) -> usize {
    text.bytes().filter(|&b| b == b'\n').count() + 1
}

/// 0-based line index containing `byte`.
pub fn byte_to_line(starts: &[usize], byte: usize) -> usize {
    match starts.binary_search(&byte) {
        Ok(i) => i,
        Err(i) => i.saturating_sub(1),
    }
}

/// Byte offset where the given 0-based line begins (clamped to text length).
pub fn line_start_byte(text: &str, line: usize) -> usize {
    let starts = line_starts(text);
    let idx = line.min(starts.len().saturating_sub(1));
    starts.get(idx).copied().unwrap_or(text.len()).min(text.len())
}

/// Char offset where the given 0-based line begins.
pub fn line_start_char(text: &str, line: usize) -> usize {
    byte_to_char(text, line_start_byte(text, line))
}

/// (start_char, end_char) of the line's content, excluding the newline.
pub fn line_char_range(text: &str, line: usize) -> (usize, usize) {
    let starts = line_starts(text);
    let idx = line.min(starts.len().saturating_sub(1));
    let start_byte = starts.get(idx).copied().unwrap_or(text.len());
    let mut end_byte = starts
        .get(idx + 1)
        .map(|&next| next.saturating_sub(1))
        .unwrap_or(text.len());
    if end_byte < start_byte {
        end_byte = start_byte;
    }
    // strip a trailing CR of CRLF files
    let slice = &text.as_bytes()[start_byte..end_byte.min(text.len())];
    let end_byte = if slice.ends_with(b"\r") { end_byte - 1 } else { end_byte };
    (byte_to_char(text, start_byte), byte_to_char(text, end_byte))
}

pub fn char_to_byte(text: &str, char_idx: usize) -> usize {
    text.char_indices()
        .nth(char_idx)
        .map(|(b, _)| b)
        .unwrap_or(text.len())
}

pub fn byte_to_char(text: &str, byte_idx: usize) -> usize {
    let byte_idx = byte_idx.min(text.len());
    text[..byte_idx].chars().count()
}

pub fn slice_chars(text: &str, start: usize, end: usize) -> &str {
    let a = char_to_byte(text, start);
    let b = char_to_byte(text, end.max(start));
    &text[a..b]
}

/// Words as a reader counts them: runs of non-whitespace, minus pure
/// Markdown noise.
pub fn word_count(text: &str) -> usize {
    strip_frontmatter(text)
        .0
        .split_whitespace()
        .filter(|w| w.chars().any(|c| c.is_alphanumeric()))
        .count()
}

pub fn reading_minutes(words: usize) -> usize {
    ((words as f32 / 225.0).ceil() as usize).max(1)
}

pub fn fmt_bytes(n: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = n as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{n} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// Fuzzy match returning score and the matched char indices in `target`.
/// Higher score is better. Smart-case: an uppercase query letter forces a
/// case-sensitive match.
pub fn fuzzy(query: &str, target: &str) -> Option<(i64, Vec<usize>)> {
    if query.is_empty() {
        return Some((0, Vec::new()));
    }
    let smart_case = query.chars().any(|c| c.is_uppercase());
    let q: Vec<char> = query.chars().collect();
    let t: Vec<char> = target.chars().collect();
    // Quick reject.
    let mut qi = 0;
    for &tc in &t {
        if chars_eq(q[qi], tc, smart_case) {
            qi += 1;
            if qi == q.len() {
                break;
            }
        }
    }
    if qi != q.len() {
        return None;
    }

    // Greedy match with word-start preference; then a small local pass is
    // overkill for vault-scale lists, so score consecutive runs and starts.
    let mut indices = Vec::with_capacity(q.len());
    let mut score: i64 = 0;
    let mut ti = 0;
    let mut last_matched: Option<usize> = None;
    let mut first_match = None;
    for &qc in &q {
        let mut found = None;
        while ti < t.len() {
            if chars_eq(qc, t[ti], smart_case) {
                found = Some(ti);
                break;
            }
            ti += 1;
        }
        let i = found?;
        if first_match.is_none() {
            first_match = Some(i);
        }
        let is_boundary = i == 0
            || matches!(t[i - 1], ' ' | '/' | '\\' | '-' | '_' | '.' | '(' | '[' | '#')
            || (t[i].is_uppercase() && t[i - 1].is_lowercase());
        score += 10;
        if is_boundary {
            score += 14;
        }
        if let Some(last) = last_matched {
            let gap = i.saturating_sub(last + 1);
            if gap == 0 {
                score += 18;
            } else {
                score -= (gap as i64).min(12);
            }
        }
        last_matched = Some(i);
        indices.push(i);
        ti = i + 1;
    }
    if let Some(first) = first_match {
        score -= first as i64 / 2;
        if first == 0 {
            score += 16;
        }
    }
    // Prefer shorter targets when everything else ties.
    score -= (target.chars().count() as i64) / 12;
    Some((score, indices))
}

fn chars_eq(a: char, b: char, case_sensitive: bool) -> bool {
    if case_sensitive {
        a == b
    } else {
        a.to_lowercase().eq(b.to_lowercase())
    }
}

pub fn fuzzy_score(query: &str, target: &str) -> Option<i64> {
    fuzzy(query, target).map(|(score, _)| score)
}

// ---------------------------------------------------------------------------
// Paths
// ---------------------------------------------------------------------------

/// Normalise a relative path into a clean slash-free `PathBuf` (the path
/// separator is the platform's, but we never include `.` components).
pub fn clean_rel(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        if let Component::Normal(part) = comp {
            out.push(part);
        }
    }
    out
}

pub fn rel_key(path: &Path) -> String {
    clean_rel(path)
        .to_string_lossy()
        .replace('\\', "/")
        .to_lowercase()
}

pub fn rel_display(path: &Path) -> String {
    clean_rel(path).to_string_lossy().replace('\\', "/")
}

pub fn sanitize_file_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_end_matches('.').trim();
    if trimmed.is_empty() {
        "Untitled".to_owned()
    } else {
        trimmed.to_owned()
    }
}

pub fn ensure_md(name: &str) -> String {
    let name = name.trim();
    if name.to_lowercase().ends_with(".md") || name.to_lowercase().ends_with(".markdown") {
        name.to_owned()
    } else {
        format!("{name}.md")
    }
}

pub fn is_markdown(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|e| e.to_str()).map(|e| e.to_lowercase()).as_deref(),
        Some("md") | Some("markdown") | Some("mdown") | Some("mkd")
    )
}

/// Split leading YAML frontmatter off `content`.
/// Returns `(body, Some(frontmatter_inner))` when the file starts with `---`
/// and has a closing `---`/`...` fence.
pub fn strip_frontmatter(content: &str) -> (&str, Option<&str>) {
    let stripped = content.strip_prefix('\u{feff}').unwrap_or(content);
    let Some(rest) = stripped.strip_prefix("---") else {
        return (content, None);
    };
    if !rest.starts_with('\n') && !rest.starts_with("\r\n") {
        return (content, None);
    }
    let after_first = &rest[rest.find('\n').map(|i| i + 1).unwrap_or(rest.len())..];
    let mut offset = 0usize;
    for line in after_first.split_inclusive('\n') {
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed == "---" || trimmed == "..." {
            let inner = &after_first[..offset];
            let consumed = stripped.len() - after_first.len() + offset + line.len();
            return (&stripped[consumed..], Some(inner));
        }
        offset += line.len();
    }
    (content, None)
}

/// Parse the simple `key: value` pairs of a YAML frontmatter block (lists in
/// `[a, b]` or `- item` form become comma-joined values).
pub fn parse_frontmatter(inner: &str) -> Vec<(String, String)> {
    let mut pairs: Vec<(String, String)> = Vec::new();
    let mut current_list: Option<usize> = None;
    for raw in inner.lines() {
        let line = raw.trim_end_matches('\r');
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        if let Some(item) = line.trim_start().strip_prefix("- ") {
            if let Some(idx) = current_list {
                let value = item.trim().trim_matches('"').trim_matches('\'').to_owned();
                if !pairs[idx].1.is_empty() {
                    pairs[idx].1.push_str(", ");
                }
                pairs[idx].1.push_str(&value);
            }
            continue;
        }
        if line.starts_with(' ') || line.starts_with('\t') {
            // Nested mapping or continuation: attach to the last key raw.
            if let Some((_, v)) = pairs.last_mut() {
                if !v.is_empty() {
                    v.push(' ');
                }
                v.push_str(line.trim());
            }
            continue;
        }
        if let Some((key, value)) = line.split_once(':') {
            let key = key.trim().trim_matches('"').to_owned();
            let mut value = value.trim().to_owned();
            if value.is_empty() {
                current_list = Some(pairs.len());
            } else {
                current_list = None;
                if value.starts_with('[') && value.ends_with(']') {
                    value = value
                        .trim_start_matches('[')
                        .trim_end_matches(']')
                        .split(',')
                        .map(|part| part.trim().trim_matches('"').trim_matches('\''))
                        .filter(|part| !part.is_empty())
                        .collect::<Vec<_>>()
                        .join(", ");
                } else {
                    value = value.trim_matches('"').trim_matches('\'').to_owned();
                }
            }
            pairs.push((key, value));
        }
    }
    pairs
}

// ---------------------------------------------------------------------------
// Dates
// ---------------------------------------------------------------------------

/// Format `dt` using Moment.js-style tokens (the ones Obsidian's daily note
/// and template settings use): YYYY YY MMMM MMM MM M DD D dddd ddd HH H hh h
/// mm m ss s A a.
pub fn format_moment(fmt: &str, dt: DateTime<Local>) -> String {
    let mut out = String::with_capacity(fmt.len() + 16);
    let chars: Vec<char> = fmt.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        // [literal]
        if chars[i] == '[' {
            if let Some(end) = chars[i + 1..].iter().position(|&c| c == ']') {
                for &c in &chars[i + 1..i + 1 + end] {
                    out.push(c);
                }
                i += end + 2;
                continue;
            }
        }
        let rest: String = chars[i..].iter().collect();
        let tokens: [(&str, String); 26] = [
            ("YYYY", format!("{:04}", dt.year())),
            ("YY", format!("{:02}", dt.year().rem_euclid(100))),
            ("MMMM", dt.format("%B").to_string()),
            ("MMM", dt.format("%b").to_string()),
            ("MM", format!("{:02}", dt.month())),
            ("M", format!("{}", dt.month())),
            ("DD", format!("{:02}", dt.day())),
            ("D", format!("{}", dt.day())),
            ("dddd", dt.format("%A").to_string()),
            ("ddd", dt.format("%a").to_string()),
            ("HH", format!("{:02}", dt.hour())),
            ("H", format!("{}", dt.hour())),
            ("hh", format!("{:02}", hour12(dt.hour()))),
            ("h", format!("{}", hour12(dt.hour()))),
            ("mm", format!("{:02}", dt.minute())),
            ("m", format!("{}", dt.minute())),
            ("ss", format!("{:02}", dt.second())),
            ("s", format!("{}", dt.second())),
            ("A", if dt.hour() < 12 { "AM".to_owned() } else { "PM".to_owned() }),
            ("a", if dt.hour() < 12 { "am".to_owned() } else { "pm".to_owned() }),
            ("ZZ", dt.format("%z").to_string()),
            ("Z", dt.format("%:z").to_string()),
            ("X", format!("{}", dt.timestamp())),
            ("x", format!("{}", dt.timestamp_millis())),
            ("E", format!("{}", dt.weekday().number_from_monday())),
            ("Q", format!("{}", (dt.month() - 1) / 3 + 1)),
        ];
        let mut matched = None;
        for (tok, value) in &tokens {
            if rest.starts_with(tok) {
                matched = Some((tok.len(), value.clone()));
                break;
            }
        }
        if let Some((len, value)) = matched {
            out.push_str(&value);
            i += len;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn hour12(hour: u32) -> u32 {
    match hour % 12 {
        0 => 12,
        h => h,
    }
}

pub fn now_local() -> DateTime<Local> {
    Local::now()
}

pub fn unix_millis() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

pub fn system_time_to_local(t: std::time::SystemTime) -> DateTime<Local> {
    DateTime::<Local>::from(t)
}

/// "3 minutes ago" style label for file lists.
pub fn relative_time(t: std::time::SystemTime) -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(t)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    match secs {
        0..=49 => "just now".to_owned(),
        50..=3599 => format!("{} min ago", (secs + 30) / 60),
        3600..=86399 => format!("{} h ago", secs / 3600),
        86400..=2591999 => format!("{} d ago", secs / 86400),
        _ => system_time_to_local(t).format("%Y-%m-%d").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_finds_subsequence_and_prefix() {
        let (a, idx) = fuzzy("qsw", "Quick Switcher.md").unwrap();
        assert_eq!(idx.len(), 3);
        let (b, _) = fuzzy("Quick Switcher", "Quick Switcher.md").unwrap();
        assert!(b > a);
        assert!(fuzzy("zzz", "Quick Switcher.md").is_none());
    }

    #[test]
    fn frontmatter_roundtrip() {
        let content = "---\ntags: [a, b]\naliases:\n  - First\n  - Second\n---\nBody";
        let (body, fm) = strip_frontmatter(content);
        assert_eq!(body, "Body");
        let pairs = parse_frontmatter(fm.unwrap());
        assert_eq!(pairs[0], ("tags".into(), "a, b".into()));
        assert_eq!(pairs[1].1, "First, Second");
    }

    #[test]
    fn line_helpers() {
        let text = "one\ntwo\nthree";
        let starts = line_starts(text);
        assert_eq!(starts, vec![0, 4, 8]);
        assert_eq!(byte_to_line(&starts, 5), 1);
        assert_eq!(line_start_char(text, 2), 8);
        assert_eq!(line_char_range(text, 1), (4, 7));
    }
}

/// Truncate a long path from the left, keeping the tail visible.
pub fn truncate_path(text: &str, max: usize) -> String {
    let count = text.chars().count();
    if count <= max {
        return text.to_owned();
    }
    let tail: String = text.chars().skip(count.saturating_sub(max.saturating_sub(1))).collect();
    format!("…{tail}")
}
