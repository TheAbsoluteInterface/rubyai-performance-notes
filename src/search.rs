//! Full-text vault search with Obsidian-style operators and the quick
//! switcher's fuzzy ranking.

use std::collections::HashSet;
use std::path::PathBuf;

use regex::Regex;

use crate::util;
use crate::vault::Vault;

#[derive(Clone, Debug, Default)]
pub struct SearchOptions {
    pub case_sensitive: bool,
    pub regex: bool,
    pub whole_word: bool,
}

#[derive(Clone, Debug)]
pub struct Term {
    pub text: String,
    pub negated: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ParsedQuery {
    pub terms: Vec<Term>,
    /// Alternative term groups (OR). Each inner Vec is an AND list.
    pub or_groups: Vec<Vec<Term>>,
    pub path_filters: Vec<String>,
    pub file_filters: Vec<String>,
    pub tag_filters: Vec<String>,
    pub tag_negations: Vec<String>,
    pub regex: Option<String>,
    pub raw: String,
    pub has_filters_only: bool,
}

#[derive(Clone, Debug)]
pub struct SearchHit {
    pub rel: PathBuf,
    pub line: usize,
    pub before: String,
    pub matched: String,
    pub after: String,
    pub col: usize,
    pub len: usize,
}

#[derive(Clone, Debug, Default)]
pub struct SearchOutcome {
    pub hits: Vec<SearchHit>,
    pub files_matched: usize,
    pub total_hits: usize,
    pub truncated: bool,
    pub error: Option<String>,
}

fn tokenize(raw: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut quote_char = '"';
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if in_quotes {
            if c == quote_char {
                in_quotes = false;
            } else {
                current.push(c);
            }
            i += 1;
            continue;
        }
        if c == '"' || c == '\'' {
            in_quotes = true;
            quote_char = c;
            i += 1;
            continue;
        }
        if c.is_whitespace() {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
            i += 1;
            continue;
        }
        current.push(c);
        i += 1;
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

pub fn parse_query(raw: &str, opts: &SearchOptions) -> ParsedQuery {
    let mut parsed = ParsedQuery {
        raw: raw.trim().to_owned(),
        ..Default::default()
    };
    let raw_trim = raw.trim();
    if raw_trim.is_empty() {
        return parsed;
    }
    // Whole-query regex form: /.../flags
    if raw_trim.starts_with('/') && raw_trim.len() >= 2 {
        if let Some(last) = raw_trim.rfind('/') {
            if last > 0 {
                let flags = &raw_trim[last + 1..];
                if flags.chars().all(|c| matches!(c, 'i' | 'm' | 's' | 'u')) {
                    parsed.regex = Some(raw_trim[1..last].to_owned());
                    parsed.has_filters_only = false;
                    return parsed;
                }
            }
        }
    }
    let tokens = tokenize(raw_trim);
    let mut groups: Vec<Vec<Term>> = vec![Vec::new()];
    let mut i = 0;
    while i < tokens.len() {
        let tok = &tokens[i];
        if tok == "OR" || tok == "|" {
            groups.push(Vec::new());
            i += 1;
            continue;
        }
        let mut t = tok.as_str();
        // regex term /.../
        if t.len() >= 2 && t.starts_with('/') && t.ends_with('/') && !t.ends_with("\\/") {
            parsed.regex = Some(t[1..t.len() - 1].to_owned());
            i += 1;
            continue;
        }
        let mut negated = false;
        if let Some(rest) = t.strip_prefix('-') {
            if !rest.is_empty() {
                negated = true;
                t = rest;
            }
        }
        if let Some(rest) = t.strip_prefix("path:") {
            if negated {
                parsed.path_filters.push(format!("!{rest}"));
            } else {
                parsed.path_filters.push(rest.to_owned());
            }
        } else if let Some(rest) = t.strip_prefix("file:") {
            if negated {
                parsed.file_filters.push(format!("!{rest}"));
            } else {
                parsed.file_filters.push(rest.to_owned());
            }
        } else if let Some(rest) = t.strip_prefix("tag:") {
            let tag = rest.trim_start_matches('#').to_owned();
            if negated {
                parsed.tag_negations.push(tag);
            } else {
                parsed.tag_filters.push(tag);
            }
        } else if let Some(rest) = t.strip_prefix("line:") {
            // `line:` is accepted and treated as a plain term on the line.
            groups.last_mut().unwrap().push(Term { text: rest.to_owned(), negated });
        } else if !t.is_empty() {
            groups.last_mut().unwrap().push(Term { text: t.to_owned(), negated });
        }
        i += 1;
    }
    groups.retain(|g| !g.is_empty());
    if groups.is_empty() {
        parsed.has_filters_only = true;
    }
    if groups.len() == 1 {
        parsed.terms = groups.pop().unwrap_or_default();
        parsed.terms.retain(|t| !t.negated || true);
    } else {
        parsed.or_groups = groups;
    }
    if parsed.terms.is_empty() && parsed.or_groups.is_empty() {
        parsed.has_filters_only = true;
    }
    let _ = opts;
    parsed
}

fn compile_regex(pattern: &str, case_sensitive: bool, whole_word: bool) -> Result<Regex, String> {
    let mut pat = pattern.to_owned();
    if whole_word {
        pat = format!(r"\b(?:{pat})\b");
    }
    if !case_sensitive {
        pat = format!("(?i){pat}");
    }
    Regex::new(&pat).map_err(|e| format!("invalid regex: {e}"))
}

fn contains(haystack: &str, needle: &str, case_sensitive: bool) -> Option<usize> {
    if needle.is_empty() {
        return None;
    }
    if case_sensitive {
        haystack.find(needle)
    } else {
        haystack.to_lowercase().find(&needle.to_lowercase())
    }
}

fn term_matches(line: &str, term: &Term, opts: &SearchOptions) -> bool {
    contains(line, &term.text, opts.case_sensitive).is_some()
}

fn file_passes(parsed: &ParsedQuery, vault: &Vault, rel: &PathBuf) -> bool {
    let rel_lower = util::rel_key(rel);
    let name_lower = rel
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    for f in &parsed.path_filters {
        if let Some(neg) = f.strip_prefix('!') {
            if rel_lower.contains(&neg.to_lowercase()) {
                return false;
            }
        } else if !rel_lower.contains(&f.to_lowercase()) {
            return false;
        }
    }
    for f in &parsed.file_filters {
        if let Some(neg) = f.strip_prefix('!') {
            if name_lower.contains(&neg.to_lowercase()) {
                return false;
            }
        } else if !name_lower.contains(&f.to_lowercase()) {
            return false;
        }
    }
    if !parsed.tag_filters.is_empty() || !parsed.tag_negations.is_empty() {
        let tags: HashSet<String> = vault
            .notes
            .get(rel)
            .map(|n| n.tags.iter().map(|t| t.to_lowercase()).collect())
            .unwrap_or_default();
        for want in &parsed.tag_filters {
            let want = want.to_lowercase();
            if !tags.iter().any(|t| t == &want || t.starts_with(&format!("{want}/")) || t.contains(&want)) {
                return false;
            }
        }
        for bad in &parsed.tag_negations {
            let bad = bad.to_lowercase();
            if tags.iter().any(|t| t == &bad || t.starts_with(&format!("{bad}/"))) {
                return false;
            }
        }
    }
    true
}

pub fn search_vault(vault: &Vault, raw: &str, opts: &SearchOptions, limit: usize) -> SearchOutcome {
    let parsed = parse_query(raw, opts);
    let mut outcome = SearchOutcome::default();
    if parsed.raw.is_empty() {
        return outcome;
    }
    let regex = if let Some(pattern) = &parsed.regex {
        match compile_regex(pattern, opts.case_sensitive, opts.whole_word) {
            Ok(re) => Some(re),
            Err(e) => {
                outcome.error = Some(e);
                return outcome;
            }
        }
    } else if opts.regex && !parsed.raw.is_empty() {
        match compile_regex(&parsed.raw, opts.case_sensitive, opts.whole_word) {
            Ok(re) => Some(re),
            Err(e) => {
                outcome.error = Some(e);
                return outcome;
            }
        }
    } else {
        None
    };

    for rel in vault.notes.keys() {
        if !file_passes(&parsed, vault, rel) {
            continue;
        }
        let Some(note) = vault.notes.get(rel) else { continue };
        let Ok(content) = vault.read_text(rel) else { continue };
        let mut file_had_hit = false;

        if parsed.has_filters_only {
            file_had_hit = true;
            outcome.total_hits += 1;
            if outcome.hits.len() < limit {
                outcome.hits.push(SearchHit {
                    rel: rel.clone(),
                    line: 0,
                    before: String::new(),
                    matched: note.stem.clone(),
                    after: note
                        .excerpt
                        .chars()
                        .take(120)
                        .collect::<String>(),
                    col: 0,
                    len: note.stem.chars().count(),
                });
            } else {
                outcome.truncated = true;
            }
        } else {
            for (line_idx, line) in content.lines().enumerate() {
                let matched = line_matches(line, &parsed, &regex, opts);
                if matched.is_none() {
                    continue;
                }
                file_had_hit = true;
                outcome.total_hits += 1;
                if outcome.hits.len() >= limit {
                    outcome.truncated = true;
                    continue;
                }
                let (start_byte, end_byte) = matched.unwrap();
                let start_char = util::byte_to_char(line, start_byte);
                let end_char = util::byte_to_char(line, end_byte);
                let chars: Vec<char> = line.chars().collect();
                let before_start = start_char.saturating_sub(40);
                let after_end = (end_char + 90).min(chars.len());
                let mut before: String = chars[before_start..start_char].iter().collect();
                if before_start > 0 {
                    before.insert(0, '…');
                }
                let matched_text: String = chars[start_char..end_char.min(chars.len())].iter().collect();
                let mut after: String = chars[end_char.min(chars.len())..after_end].iter().collect();
                if after_end < chars.len() {
                    after.push('…');
                }
                outcome.hits.push(SearchHit {
                    rel: rel.clone(),
                    line: line_idx,
                    before,
                    matched: matched_text,
                    after,
                    col: start_char,
                    len: end_char.saturating_sub(start_char),
                });
            }
        }
        if file_had_hit {
            outcome.files_matched += 1;
        }
    }
    outcome
}

/// Returns byte range of the first match on the line.
fn line_matches(
    line: &str,
    parsed: &ParsedQuery,
    regex: &Option<Regex>,
    opts: &SearchOptions,
) -> Option<(usize, usize)> {
    if let Some(re) = regex {
        // Negated plain terms still filter lines.
        for term in &parsed.terms {
            if term.negated && term_matches(line, term, opts) {
                return None;
            }
        }
        let m = re.find(line)?;
        return Some((m.start(), m.end().max(m.start() + 1)));
    }
    if !parsed.or_groups.is_empty() {
        for group in &parsed.or_groups {
            if let Some(span) = group_matches(line, group, opts) {
                return Some(span);
            }
        }
        return None;
    }
    group_matches(line, &parsed.terms, opts)
}

fn group_matches(line: &str, terms: &[Term], opts: &SearchOptions) -> Option<(usize, usize)> {
    let mut first_span: Option<(usize, usize)> = None;
    for term in terms {
        let found = find_span(line, &term.text, opts);
        if term.negated {
            if found.is_some() {
                return None;
            }
        } else {
            let (start, end) = found?;
            if first_span.is_none() {
                first_span = Some((start, end));
            }
        }
    }
    first_span
}

fn find_span(line: &str, needle: &str, opts: &SearchOptions) -> Option<(usize, usize)> {
    if needle.is_empty() {
        return None;
    }
    if opts.case_sensitive {
        if opts.whole_word {
            find_whole_word(line, needle)
        } else {
            line.find(needle).map(|s| (s, s + needle.len()))
        }
    } else {
        let lower_line = line.to_lowercase();
        let lower_needle = needle.to_lowercase();
        if opts.whole_word {
            find_whole_word(&lower_line, &lower_needle)
        } else {
            lower_line.find(&lower_needle).map(|s| (s, s + lower_needle.len()))
        }
    }
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn find_whole_word(haystack: &str, needle: &str) -> Option<(usize, usize)> {
    let mut from = 0;
    while let Some(rel) = haystack[from..].find(needle) {
        let start = from + rel;
        let end = start + needle.len();
        let before_ok = haystack[..start]
            .chars()
            .next_back()
            .map(|c| !is_word_char(c))
            .unwrap_or(true);
        let after_ok = haystack[end..]
            .chars()
            .next()
            .map(|c| !is_word_char(c))
            .unwrap_or(true);
        if before_ok && after_ok {
            return Some((start, end));
        }
        from = start + needle.chars().next().map(|c| c.len_utf8()).unwrap_or(1);
    }
    None
}

// ---------------------------------------------------------------------------
// Quick switcher
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct QuickMatch {
    pub rel: PathBuf,
    pub score: i64,
    pub title_indices: Vec<usize>,
}

pub fn quick_matches(vault: &Vault, query: &str, limit: usize) -> Vec<QuickMatch> {
    let query = query.trim();
    let mut out: Vec<QuickMatch> = Vec::new();
    if query.is_empty() {
        // Recent-ish order: shortest paths first, then alphabetical.
        for rel in vault.notes.keys() {
            out.push(QuickMatch {
                rel: rel.clone(),
                score: 0,
                title_indices: Vec::new(),
            });
        }
        out.sort_by(|a, b| {
            let ad = a.rel.components().count();
            let bd = b.rel.components().count();
            ad.cmp(&bd).then_with(|| util::rel_key(&a.rel).cmp(&util::rel_key(&b.rel)))
        });
        out.truncate(limit);
        return out;
    }
    for (rel, note) in &vault.notes {
        let title = note.stem.clone();
        let path_str = util::rel_display(rel);
        let mut best: Option<(i64, Vec<usize>)> = None;
        if let Some((score, indices)) = util::fuzzy(query, &title) {
            best = Some((score + 20, indices));
        }
        for alias in &note.aliases {
            if let Some((score, _)) = util::fuzzy(query, alias) {
                if best.as_ref().map(|b| score + 10 > b.0).unwrap_or(true) {
                    best = Some((score + 10, Vec::new()));
                }
            }
        }
        if let Some((score, _)) = util::fuzzy(query, &path_str) {
            if best.as_ref().map(|b| score > b.0).unwrap_or(true) {
                best = Some((score, Vec::new()));
            }
        }
        if let Some((score, indices)) = best {
            out.push(QuickMatch {
                rel: rel.clone(),
                score,
                title_indices: indices,
            });
        }
    }
    out.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| util::rel_key(&a.rel).cmp(&util::rel_key(&b.rel))));
    out.truncate(limit);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::Vault;

    fn vault() -> (tempfile::TempDir, Vault) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("guides")).unwrap();
        std::fs::write(
            dir.path().join("Rust.md"),
            "# Rust\n\nOwnership and borrowing. #lang\nSee [[Guides/Cargo]] for builds.\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("guides/Cargo.md"),
            "# Cargo\n\nCargo builds Rust crates. #lang/build\n",
        )
        .unwrap();
        std::fs::write(dir.path().join("Recipes.md"), "# Recipes\n\nBread and soup.\n").unwrap();
        let vault = Vault::open(dir.path()).unwrap();
        (dir, vault)
    }

    #[test]
    fn searches_terms_and_highlights() {
        let (_d, v) = vault();
        let out = search_vault(&v, "rust", &SearchOptions::default(), 50);
        assert_eq!(out.files_matched, 2);
        assert!(out.hits.iter().any(|h| h.matched.to_lowercase() == "rust"));
        let out = search_vault(&v, "rust -cargo", &SearchOptions::default(), 50);
        assert!(out.hits.iter().all(|h| !h.rel.ends_with("Cargo.md")));
    }

    #[test]
    fn searches_filters_and_regex() {
        let (_d, v) = vault();
        let out = search_vault(&v, "path:guides", &SearchOptions::default(), 50);
        assert_eq!(out.files_matched, 1);
        assert_eq!(out.hits[0].rel, PathBuf::from("guides/Cargo.md"));
        let out = search_vault(&v, "tag:lang", &SearchOptions::default(), 50);
        assert_eq!(out.files_matched, 2);
        let out = search_vault(&v, r"/Carg[o] builds/", &SearchOptions::default(), 50);
        assert_eq!(out.files_matched, 1);
        let out = search_vault(&v, "file:cargo", &SearchOptions::default(), 50);
        assert_eq!(out.files_matched, 1);
    }

    #[test]
    fn quick_switcher_ranks_title_matches() {
        let (_d, v) = vault();
        let matches = quick_matches(&v, "cargo", 10);
        assert_eq!(matches[0].rel, PathBuf::from("guides/Cargo.md"));
        assert!(!matches[0].title_indices.is_empty());
        let matches = quick_matches(&v, "rcp", 10);
        assert!(matches.iter().any(|m| m.rel == PathBuf::from("Recipes.md")));
    }
}
