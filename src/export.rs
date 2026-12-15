//! Standalone HTML export for one note or the whole vault (Publish-style).
//! Every exported page is a self-contained ember-themed document.

use std::cell::RefCell;
use std::path::{Component, Path, PathBuf};

use crate::markdown::{self, HtmlCtx, LinkTarget};
use crate::theme::Palette;
use crate::util;
use crate::vault::{FileKind, LinkResolution, Vault};

#[derive(Clone, Debug, Default)]
pub struct ExportReport {
    pub notes: usize,
    pub assets: usize,
    pub output_dir: PathBuf,
    pub files: Vec<PathBuf>,
}

fn encode_href(path: &str) -> String {
    // Minimal percent-encoding of characters that break common browsers.
    path.replace('%', "%25")
        .replace(' ', "%20")
        .replace('#', "%23")
        .replace('?', "%3F")
}

/// Relative href from one vault-relative html file to another file.
pub fn relative_href(from_file: &Path, to: &Path) -> String {
    let from_dir: Vec<Component> = from_file
        .parent()
        .map(|p| p.components().collect())
        .unwrap_or_default();
    let to_comps: Vec<Component> = to.components().collect();
    let mut common = 0usize;
    while common < from_dir.len()
        && common < to_comps.len()
        && from_dir[common] == to_comps[common]
    {
        common += 1;
    }
    let mut parts: Vec<String> = Vec::new();
    for _ in common..from_dir.len() {
        parts.push("..".to_owned());
    }
    for comp in &to_comps[common..] {
        parts.push(comp.as_os_str().to_string_lossy().to_string());
    }
    let joined = parts.join("/");
    if joined.is_empty() {
        "./".to_owned()
    } else {
        encode_href(&joined)
    }
}

fn html_rel(rel: &Path) -> PathBuf {
    if util::is_markdown(rel) {
        rel.with_extension("html")
    } else {
        let mut name = rel.as_os_str().to_os_string();
        name.push(".html");
        PathBuf::from(name)
    }
}

fn copy_asset(vault: &Vault, out_dir: &Path, rel: &Path, copied: &RefCell<Vec<PathBuf>>) -> bool {
    let dest = out_dir.join(rel);
    if dest.exists() {
        return true;
    }
    if let Some(parent) = dest.parent() {
        if std::fs::create_dir_all(parent).is_err() {
            return false;
        }
    }
    if std::fs::copy(vault.abs(rel), &dest).is_ok() {
        copied.borrow_mut().push(rel.to_path_buf());
        true
    } else {
        false
    }
}

fn export_one(
    vault: &Vault,
    rel: &Path,
    out_dir: &Path,
    palette: &Palette,
    copied_assets: &RefCell<Vec<PathBuf>>,
) -> Result<PathBuf, String> {
    let source = vault.read_text(rel)?;
    let doc = markdown::parse(&source);
    let out_rel = html_rel(rel);
    let title = rel
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "Note".to_owned());
    let resolve_link = |target: &LinkTarget| -> Option<String> {
        match target {
            LinkTarget::Url(url) => Some(url.clone()),
            LinkTarget::Tag(_) => None,
            LinkTarget::Wiki { target, heading, .. } => match vault.resolve_link(rel, target) {
                LinkResolution::Note(p) => {
                    let mut href = relative_href(&out_rel, &html_rel(&p));
                    if let Some(h) = heading {
                        if !h.is_empty() {
                            href.push('#');
                            href.push_str(&markdown::heading_id(h));
                        }
                    }
                    Some(href)
                }
                LinkResolution::Asset(p) => {
                    copy_asset(vault, out_dir, &p, copied_assets);
                    Some(relative_href(&out_rel, &p))
                }
                LinkResolution::Unresolved => None,
            },
        }
    };
    let resolve_asset = |src: &str| -> Option<String> {
        match vault.resolve_link(rel, src) {
            LinkResolution::Note(p) | LinkResolution::Asset(p) => {
                copy_asset(vault, out_dir, &p, copied_assets);
                Some(relative_href(&out_rel, &p))
            }
            LinkResolution::Unresolved => None,
        }
    };
    let ctx = HtmlCtx {
        resolve_link: &resolve_link,
        resolve_asset: &resolve_asset,
    };
    let body = markdown::render_html(&doc, &ctx);
    let html = markdown::html_page(&title, &body, palette);
    let dest = out_dir.join(&out_rel);
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(&dest, html).map_err(|e| format!("cannot write {}: {e}", dest.display()))?;
    Ok(out_rel)
}

/// Export a single note: the HTML page plus every asset it references.
pub fn export_note(vault: &Vault, rel: &Path, out_dir: &Path, palette: &Palette) -> Result<PathBuf, String> {
    let rel = util::clean_rel(rel);
    if !vault.notes.contains_key(&rel) {
        return Err(format!("{} is not a note", rel.display()));
    }
    std::fs::create_dir_all(out_dir).map_err(|e| format!("cannot create output dir: {e}"))?;
    let copied = RefCell::new(Vec::new());
    let out_rel = export_one(vault, &rel, out_dir, palette, &copied)?;
    Ok(out_dir.join(out_rel))
}

/// Export every note in the vault, all attachments, and an index page.
pub fn export_vault(vault: &Vault, out_dir: &Path, palette: &Palette) -> Result<ExportReport, String> {
    std::fs::create_dir_all(out_dir).map_err(|e| format!("cannot create output dir: {e}"))?;
    let copied_assets: RefCell<Vec<PathBuf>> = RefCell::new(Vec::new());
    let mut files = Vec::new();
    let mut notes = 0usize;
    for rel in vault.notes.keys() {
        let out_rel = export_one(vault, rel, out_dir, palette, &copied_assets)?;
        files.push(out_rel);
        notes += 1;
    }
    // Copy all non-note attachments so embeds and plain links resolve.
    for (rel, entry) in &vault.entries {
        if entry.kind == FileKind::Markdown {
            continue;
        }
        if copy_asset(vault, out_dir, rel, &copied_assets) {
            files.push(rel.clone());
        }
    }
    // Index page.
    let mut body = String::from("<h1>Vault index</h1><p>Every note in this vault, exported by Ruby Notes.</p>");
    body.push_str(&format!(
        "<p class=\"props-title\">{} NOTES · {} ATTACHMENTS</p><ul>",
        vault.notes.len(),
        copied_assets.borrow().len()
    ));
    for rel in vault.notes.keys() {
        let href = relative_href(Path::new("index.html"), &html_rel(rel));
        let title = rel
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let folder = util::rel_display(rel.parent().unwrap_or(Path::new("")));
        body.push_str(&format!(
            "<li><a href=\"{}\">{}</a> <span style=\"color:#7d5a4a;font-family:monospace\">{}</span></li>",
            html_escape_attr(&href),
            util::html_escape(&title),
            util::html_escape(&folder)
        ));
    }
    body.push_str("</ul>");
    let index_html = markdown::html_page("Vault index", &body, palette);
    std::fs::write(out_dir.join("index.html"), index_html).map_err(|e| e.to_string())?;
    files.push(PathBuf::from("index.html"));
    Ok(ExportReport {
        notes,
        assets: copied_assets.borrow().len(),
        output_dir: out_dir.to_path_buf(),
        files,
    })
}

fn html_escape_attr(s: &str) -> String {
    util::html_escape(s)
}

/// Render one note to an HTML string without touching disk (used by tests
/// and external publishing).
pub fn note_html_string(vault: &Vault, rel: &Path, palette: &Palette) -> Result<String, String> {
    let source = vault.read_text(rel)?;
    let doc = markdown::parse(&source);
    let title = rel
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "Note".to_owned());
    let resolve_link = |target: &LinkTarget| -> Option<String> {
        match target {
            LinkTarget::Url(url) => Some(url.clone()),
            LinkTarget::Tag(_) => None,
            LinkTarget::Wiki { target, heading, .. } => match vault.resolve_link(rel, target) {
                LinkResolution::Note(p) => Some(format!(
                    "{}{}",
                    util::rel_display(&p.with_extension("html")),
                    heading
                        .as_deref()
                        .filter(|h| !h.is_empty())
                        .map(|h| format!("#{}", markdown::heading_id(h)))
                        .unwrap_or_default()
                )),
                LinkResolution::Asset(p) => Some(util::rel_display(&p)),
                LinkResolution::Unresolved => None,
            },
        }
    };
    let resolve_asset = |src: &str| -> Option<String> {
        match vault.resolve_link(rel, src) {
            LinkResolution::Note(p) | LinkResolution::Asset(p) => Some(util::rel_display(&p)),
            LinkResolution::Unresolved => None,
        }
    };
    let ctx = HtmlCtx {
        resolve_link: &resolve_link,
        resolve_asset: &resolve_asset,
    };
    let body = markdown::render_html(&doc, &ctx);
    Ok(markdown::html_page(&title, &body, palette))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_hrefs() {
        assert_eq!(relative_href(Path::new("a/b.html"), Path::new("a/c.html")), "c.html");
        assert_eq!(relative_href(Path::new("a/b.html"), Path::new("img/x y.png")), "../img/x%20y.png");
        assert_eq!(relative_href(Path::new("index.html"), Path::new("a/b.html")), "a/b.html");
    }

    #[test]
    fn exports_note_assets_and_vault() {
        let dir = tempfile::tempdir().unwrap();
        let vault_dir = dir.path().join("vault");
        let out_dir = dir.path().join("site");
        std::fs::create_dir_all(vault_dir.join("assets")).unwrap();
        // 1x1 PNG.
        let png: Vec<u8> = vec![
            0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, b'I', b'H', b'D', b'R', 0, 0,
            0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1f, 0x15, 0xc4, 0x89, 0, 0, 0, 13, b'I', b'D', b'A',
            b'T', 0x78, 0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0xf0, 0x1f, 0x00, 0x05, 0x00, 0x01, 0xff,
            0x89, 0x99, 0x3d, 0x1d, 0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xae, 0x42, 0x60, 0x82,
        ];
        std::fs::write(vault_dir.join("assets/pic.png"), png).unwrap();
        std::fs::write(vault_dir.join("Home.md"), "# Home\n\n[[Notes/Sub|Sub note]] ![[assets/pic.png]]\n").unwrap();
        std::fs::create_dir_all(vault_dir.join("Notes")).unwrap();
        std::fs::write(vault_dir.join("Notes/Sub.md"), "# Sub\n\nBack to [[Home]].\n").unwrap();
        let vault = Vault::open(&vault_dir).unwrap();
        let palette = &crate::theme::EMBER;
        let out = export_note(&vault, Path::new("Home.md"), &out_dir, palette).unwrap();
        assert!(out.ends_with("Home.html"));
        let html = std::fs::read_to_string(&out).unwrap();
        assert!(html.contains("href=\"Notes/Sub.html\""), "{html}");
        assert!(html.contains("src=\"assets/pic.png\""), "{html}");
        assert!(out_dir.join("assets/pic.png").exists());

        let out2 = dir.path().join("site2");
        let report = export_vault(&vault, &out2, palette).unwrap();
        assert_eq!(report.notes, 2);
        assert!(report.assets >= 1);
        assert!(out2.join("index.html").exists());
        let sub = std::fs::read_to_string(out2.join("Notes/Sub.html")).unwrap();
        assert!(sub.contains("../Home.html"), "{sub}");
    }
}
