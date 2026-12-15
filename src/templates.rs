//! Core-plugin logic for Daily notes and Templates: moment-style variables,
//! date arithmetic and template rendering.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration, Local, NaiveDate};

use crate::settings::Settings;
use crate::util;
use crate::vault::{LinkResolution, Vault};

pub fn daily_note_rel(settings: &Settings, dt: DateTime<Local>) -> PathBuf {
    let folder = settings.daily.folder.trim().trim_matches('/');
    let date_part = util::format_moment(&settings.daily.format, dt);
    let mut rel = PathBuf::new();
    if !folder.is_empty() {
        rel.push(folder);
    }
    rel.push(format!("{date_part}.md"));
    util::clean_rel(&rel)
}

/// Render `{{title}}`, `{{date}}`, `{{time}}`, `{{date:FORMAT}}`,
/// `{{time:FORMAT}}` and day offsets like `{{date+1d:YYYY-MM-DD}}`.
pub fn render_template(text: &str, title: &str, settings: &Settings, dt: DateTime<Local>) -> String {
    let mut out = String::with_capacity(text.len() + 32);
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            out.push_str("{{");
            rest = after;
            continue;
        };
        let token = after[..end].trim();
        let replacement = eval_token(token, title, settings, dt);
        match replacement {
            Some(value) => out.push_str(&value),
            None => {
                out.push_str("{{");
                out.push_str(&after[..end]);
                out.push_str("}}");
            }
        }
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    out
}

fn eval_token(token: &str, title: &str, settings: &Settings, dt: DateTime<Local>) -> Option<String> {
    if token.eq_ignore_ascii_case("title") {
        return Some(title.to_owned());
    }
    let lower = token.to_lowercase();
    let (kind, _fmt_part) = if let Some(rest) = lower.strip_prefix("date") {
        ("date", rest)
    } else if let Some(rest) = lower.strip_prefix("time") {
        ("time", rest)
    } else {
        return None;
    };
    // Preserve the original case of the format string after the ':'.
    let original_rest = &token[kind.len()..];
    let (offset_days, fmt) = parse_offset_and_format(original_rest);
    #[derive(Clone, Copy)]
    enum Kind {
        Date,
        Time,
    }
    let kind = if kind == "date" { Kind::Date } else { Kind::Time };
    let adjusted = dt + Duration::days(offset_days as i64);
    let format = match fmt {
        Some(f) if !f.is_empty() => f,
        _ => match kind {
            Kind::Date => settings.templates.date_format.clone(),
            Kind::Time => settings.templates.time_format.clone(),
        },
    };
    Some(util::format_moment(&format, adjusted))
}

fn parse_offset_and_format(rest: &str) -> (i32, Option<String>) {
    let mut offset = 0i32;
    let mut remainder = rest;
    if let Some(first) = remainder.chars().next() {
        if first == '+' || first == '-' {
            let sign = if first == '-' { -1 } else { 1 };
            let after_sign = &remainder[1..];
            let digits: String = after_sign.chars().take_while(|c| c.is_ascii_digit()).collect();
            if !digits.is_empty() {
                let mut chars = after_sign.chars().skip(digits.len());
                let unit = chars.next().unwrap_or('d');
                let factor = match unit {
                    'd' => 1,
                    'w' => 7,
                    'h' => 0,
                    _ => 1,
                };
                offset = sign * digits.parse::<i32>().unwrap_or(0) * factor;
                remainder = &after_sign[digits.len() + 1..];
            }
        }
    }
    let fmt = remainder.strip_prefix(':').map(str::to_owned);
    (offset, fmt)
}

/// Parse a date argument for daily notes: `YYYY-MM-DD` or the configured
/// moment format.
pub fn parse_daily_date(input: &str, settings: &Settings) -> Option<DateTime<Local>> {
    let input = input.trim();
    if let Ok(date) = NaiveDate::parse_from_str(input, "%Y-%m-%d") {
        if let Some(dt) = date.and_hms_opt(12, 0, 0) {
            return dt.and_local_timezone(Local).single();
        }
    }
    // Try the configured format (common tokens converted to strftime).
    let strf = moment_to_strftime(&settings.daily.format);
    if let Ok(date) = NaiveDate::parse_from_str(input, &strf) {
        if let Some(dt) = date.and_hms_opt(12, 0, 0) {
            return dt.and_local_timezone(Local).single();
        }
    }
    None
}

fn moment_to_strftime(fmt: &str) -> String {
    let mut out = String::new();
    let tokens = [
        ("YYYY", "%Y"), ("YY", "%y"), ("MM", "%m"), ("DD", "%d"), ("MMMM", "%B"),
        ("MMM", "%b"), ("dddd", "%A"), ("ddd", "%a"),
    ];
    let mut rest = fmt;
    while !rest.is_empty() {
        let mut matched = false;
        for (m, s) in &tokens {
            if rest.starts_with(m) {
                out.push_str(s);
                rest = &rest[m.len()..];
                matched = true;
                break;
            }
        }
        if !matched {
            let ch = rest.chars().next().unwrap();
            out.push(ch);
            rest = &rest[ch.len_utf8()..];
        }
    }
    out
}

pub fn list_templates(vault: &Vault, settings: &Settings) -> Vec<PathBuf> {
    let folder = settings.templates.folder.trim().trim_matches('/').to_lowercase();
    if folder.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<PathBuf> = vault
        .notes
        .keys()
        .filter(|rel| util::rel_key(rel).starts_with(&format!("{folder}/")))
        .cloned()
        .collect();
    out.sort();
    out
}

/// Render a template note. `template` may be a full vault-relative path or
/// just a template name inside the template folder.
pub fn render_template_named(
    vault: &Vault,
    settings: &Settings,
    template: &str,
    title: &str,
    dt: DateTime<Local>,
) -> Result<String, String> {
    let content = load_template_text(vault, settings, template)?;
    Ok(render_template(&content, title, settings, dt))
}

fn load_template_text(vault: &Vault, settings: &Settings, template: &str) -> Result<String, String> {
    let t = template.trim();
    let mut candidates: Vec<PathBuf> = Vec::new();
    let folder = settings.templates.folder.trim().trim_matches('/');
    if !folder.is_empty() {
        candidates.push(PathBuf::from(folder).join(util::ensure_md(t)));
        candidates.push(PathBuf::from(folder).join(t));
    }
    candidates.push(util::clean_rel(Path::new(&util::ensure_md(t))));
    for c in &candidates {
        if vault.entries.contains_key(c) {
            return vault.read_text(c);
        }
    }
    match vault.resolve_link(Path::new(""), &util::ensure_md(t)) {
        LinkResolution::Note(p) | LinkResolution::Asset(p) => vault.read_text(&p),
        LinkResolution::Unresolved => Err(format!("template '{template}' not found")),
    }
}

/// Open today's (or `date`'s) daily note, creating it from the configured
/// template when missing. Returns `(path, created)`.
pub fn open_daily(
    vault: &mut Vault,
    settings: &Settings,
    dt: DateTime<Local>,
) -> Result<(PathBuf, bool), String> {
    let rel = daily_note_rel(settings, dt);
    if vault.entries.contains_key(&rel) || vault.abs(&rel).exists() {
        return Ok((rel, false));
    }
    let title = rel.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let content = if !settings.daily.template.trim().is_empty() {
        match render_template_named(vault, settings, &settings.daily.template, &title, dt) {
            Ok(text) => text,
            Err(_) => format!("# {title}\n"),
        }
    } else {
        format!("# {title}\n")
    };
    vault.write_note(&rel, &content)?;
    Ok((rel, true))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> Settings {
        let mut s = Settings::default();
        s.daily.folder = "journal".into();
        s.daily.format = "YYYY/MM/DD".into();
        s.templates.folder = "templates".into();
        s
    }

    #[test]
    fn renders_variables_and_offsets() {
        let dt = Local.with_ymd_and_hms_test(2026, 12, 15, 9, 5, 0);
        let s = settings();
        let out = render_template(
            "# {{title}}\n{{date}} {{time}}\n{{date:dddd, MMMM D YYYY}} / {{date+1d:YYYY-MM-DD}} / {{time:HH:mm:ss}}\n{{unknown}}",
            "Today",
            &s,
            dt,
        );
        assert!(out.contains("# Today"), "{out}");
        assert!(out.contains("2026-12-15 09:05"), "{out}");
        assert!(out.contains("Tuesday, December 15 2026"), "{out}");
        assert!(out.contains("2026-12-16"), "{out}");
        assert!(out.contains("09:05:00"), "{out}");
        assert!(out.contains("{{unknown}}"), "{out}");
        assert_eq!(daily_note_rel(&s, dt), PathBuf::from("journal/2026/12/15.md"));
    }

    #[test]
    fn daily_note_uses_template() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("templates")).unwrap();
        std::fs::write(dir.path().join("templates/daily.md"), "# {{title}}\n\nWritten {{date:YYYY}}.").unwrap();
        let mut vault = Vault::open(dir.path()).unwrap();
        let mut s = settings();
        s.daily.template = "daily".into();
        let dt = Local.with_ymd_and_hms_test(2026, 12, 15, 9, 5, 0);
        let (rel, created) = open_daily(&mut vault, &s, dt).unwrap();
        assert!(created);
        assert_eq!(rel, PathBuf::from("journal/2026/12/15.md"));
        let content = vault.read_text(&rel).unwrap();
        assert!(content.contains("# 15"), "{content}");
        assert!(content.contains("Written 2026."));
        let (_, created_again) = open_daily(&mut vault, &s, dt).unwrap();
        assert!(!created_again);
    }

    // Tiny helper so tests do not need chrono's LocalResult boilerplate.
    trait LocalTestExt {
        fn with_ymd_and_hms_test(
            &self,
            y: i32,
            m: u32,
            d: u32,
            h: u32,
            min: u32,
            s: u32,
        ) -> DateTime<Local>;
    }
    impl LocalTestExt for Local {
        fn with_ymd_and_hms_test(&self, y: i32, m: u32, d: u32, h: u32, min: u32, s: u32) -> DateTime<Local> {
            use chrono::TimeZone;
            Local.with_ymd_and_hms(y, m, d, h, min, s).single().unwrap()
        }
    }
}
