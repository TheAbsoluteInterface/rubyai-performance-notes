//! "Binary Peek": a compact, zword-inspired inspector for attachments that
//! are not Markdown, images, audio or video. It recognises common formats,
//! summarises ELF / PE / Mach-O / PNG / JPEG / GIF / PDF / ZIP / WASM
//! headers, lists sections, hex-dumps the head and extracts printable
//! strings. Read-only and safe on hostile input (every read is bounds
//! checked).

use std::path::Path;

#[derive(Clone, Debug, Default)]
pub struct HexRow {
    pub offset: usize,
    pub bytes: Vec<u8>,
    pub ascii: String,
}

#[derive(Clone, Debug, Default)]
pub struct BinarySummary {
    pub kind: String,
    pub format_line: String,
    pub size: u64,
    pub lines: Vec<(String, String)>,
    pub sections: Vec<(String, String)>, // title, detail
    pub strings: Vec<String>,
    pub hex: Vec<HexRow>,
    pub text_preview: Option<String>,
}

impl BinarySummary {
    pub fn is_executable(&self) -> bool {
        matches!(self.kind.as_str(), "ELF" | "PE" | "Mach-O" | "WASM")
    }
}

pub fn inspect_file(path: &Path) -> Result<BinarySummary, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("cannot stat file: {e}"))?;
    let total = meta.len();
    // Read at most 512 KiB for inspection; the head is enough for headers,
    // strings and the hex preview.
    let bytes = read_head(path, 512 * 1024)?;
    Ok(inspect_bytes(&bytes, total))
}

fn read_head(path: &Path, max: usize) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).map_err(|e| format!("cannot open: {e}"))?;
    let mut buf = Vec::with_capacity(max.min(64 * 1024));
    let mut chunk = vec![0u8; 32 * 1024];
    loop {
        if buf.len() >= max {
            break;
        }
        let want = (max - buf.len()).min(chunk.len());
        let n = file.read(&mut chunk[..want]).map_err(|e| format!("read: {e}"))?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    Ok(buf)
}

pub fn inspect_bytes(data: &[u8], total_size: u64) -> BinarySummary {
    let mut summary = BinarySummary {
        size: total_size,
        ..Default::default()
    };

    if data.starts_with(b"\x7fELF") {
        summary.kind = "ELF".to_owned();
        parse_elf(data, &mut summary);
    } else if data.len() >= 0x40 && data.starts_with(b"MZ") {
        summary.kind = "PE".to_owned();
        parse_pe(data, &mut summary);
    } else if is_macho(data) {
        summary.kind = "Mach-O".to_owned();
        parse_macho(data, &mut summary);
    } else if data.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        summary.kind = "PNG image".to_owned();
        parse_png(data, &mut summary);
    } else if data.starts_with(&[0xff, 0xd8, 0xff]) {
        summary.kind = "JPEG image".to_owned();
        parse_jpeg(data, &mut summary);
    } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        summary.kind = "GIF image".to_owned();
        if data.len() >= 10 {
            let w = u16::from_le_bytes([data[6], data[7]]);
            let h = u16::from_le_bytes([data[8], data[9]]);
            summary.format_line = format!("GIF {}×{}", w, h);
        }
    } else if data.starts_with(b"BM") && data.len() >= 26 {
        summary.kind = "BMP image".to_owned();
        let w = i32::from_le_bytes([data[18], data[19], data[20], data[21]]);
        let h = i32::from_le_bytes([data[22], data[23], data[24], data[25]]);
        summary.format_line = format!("BMP {}×{}", w, h.abs());
    } else if data.starts_with(b"%PDF-") {
        summary.kind = "PDF".to_owned();
        summary.format_line = format!(
            "PDF {}",
            String::from_utf8_lossy(&data[5..data.len().min(8)]).trim()
        );
    } else if data.starts_with(b"PK\x03\x04") || data.starts_with(b"PK\x05\x06") {
        summary.kind = "ZIP archive".to_owned();
        summary.format_line = "ZIP (OOXML, ODF, EPUB, JAR, APK or plain archive)".to_owned();
    } else if data.starts_with(&[0x1f, 0x8b]) {
        summary.kind = "GZIP".to_owned();
        summary.format_line = "GZIP compressed stream".to_owned();
    } else if data.starts_with(b"BZh") {
        summary.kind = "BZIP2".to_owned();
        summary.format_line = "BZIP2 compressed stream".to_owned();
    } else if data.starts_with(&[0xfd, b'7', b'z', b'X', b'Z', 0x00]) {
        summary.kind = "XZ".to_owned();
        summary.format_line = "XZ compressed stream".to_owned();
    } else if data.starts_with(b"Rar!") {
        summary.kind = "RAR".to_owned();
        summary.format_line = "RAR archive".to_owned();
    } else if data.starts_with(b"\x00asm") {
        summary.kind = "WASM".to_owned();
        if data.len() >= 8 {
            let v = u32::from_le_bytes([data[4], data[5], data[6], data[7]]);
            summary.format_line = format!("WebAssembly module, version {v}");
        }
    } else if data.starts_with(b"SQLite format 3\0") {
        summary.kind = "SQLite".to_owned();
        summary.format_line = "SQLite 3 database".to_owned();
    } else if let Some(text) = utf8_text_preview(data) {
        summary.kind = "Text".to_owned();
        summary.format_line = format!("UTF-8 text, {} lines", text.lines().count());
        summary.text_preview = Some(text);
    } else {
        summary.kind = "Binary".to_owned();
        summary.format_line = "Unrecognised binary format".to_owned();
    }

    summary.lines.push(("Kind".to_owned(), summary.kind.clone()));
    summary
        .lines
        .push(("Size".to_owned(), format!("{} ({total_size} bytes)", crate::util::fmt_bytes(total_size))));
    summary
        .lines
        .push(("Magic".to_owned(), hex_bytes(&data[..data.len().min(16)])));

    // Printable strings.
    summary.strings = extract_strings(data, 4, 160, 200);
    // Hex preview.
    for (row, chunk) in data[..data.len().min(256)].chunks(16).enumerate() {
        summary.hex.push(HexRow {
            offset: row * 16,
            bytes: chunk.to_vec(),
            ascii: chunk
                .iter()
                .map(|&b| if (0x20..=0x7e).contains(&b) { b as char } else { '.' })
                .collect(),
        });
    }
    summary
}

fn utf8_text_preview(data: &[u8]) -> Option<String> {
    let sample = &data[..data.len().min(8192)];
    let text = std::str::from_utf8(sample).ok()?;
    let printable = text
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'))
        .count();
    if text.chars().count().max(1) * 10 < printable * 9 {
        return None;
    }
    Some(text.lines().take(80).collect::<Vec<_>>().join("\n"))
}

fn hex_bytes(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn extract_strings(data: &[u8], min: usize, max_len: usize, limit: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut current = String::new();
    for &b in data {
        if (0x20..=0x7e).contains(&b) || b == b'\t' {
            if current.len() < max_len {
                current.push(b as char);
            }
        } else {
            if current.len() >= min && out.len() < limit {
                let s = current.trim().to_owned();
                if !s.is_empty() && seen.insert(s.clone()) {
                    out.push(s);
                }
            }
            current.clear();
        }
    }
    if current.len() >= min && out.len() < limit {
        let s = current.trim().to_owned();
        if !s.is_empty() && seen.insert(s.clone()) {
            out.push(s);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Bounds-checked little reader
// ---------------------------------------------------------------------------

fn u16_at(data: &[u8], off: usize, le: bool) -> Option<u16> {
    let b = data.get(off..off + 2)?;
    Some(if le {
        u16::from_le_bytes([b[0], b[1]])
    } else {
        u16::from_be_bytes([b[0], b[1]])
    })
}

fn u32_at(data: &[u8], off: usize, le: bool) -> Option<u32> {
    let b = data.get(off..off + 4)?;
    Some(if le {
        u32::from_le_bytes([b[0], b[1], b[2], b[3]])
    } else {
        u32::from_be_bytes([b[0], b[1], b[2], b[3]])
    })
}

fn u64_at(data: &[u8], off: usize, le: bool) -> Option<u64> {
    let b = data.get(off..off + 8)?;
    Some(if le {
        u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])
    } else {
        u64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])
    })
}

fn cstr_at(data: &[u8], off: usize, max: usize) -> String {
    let Some(slice) = data.get(off..) else {
        return String::new();
    };
    let end = slice
        .iter()
        .take(max)
        .position(|&b| b == 0)
        .unwrap_or(slice.len().min(max));
    String::from_utf8_lossy(&slice[..end]).into_owned()
}

fn elf_machine(m: u16) -> &'static str {
    match m {
        2 => "SPARC",
        3 => "x86",
        8 => "MIPS",
        20 => "PowerPC",
        21 => "PowerPC64",
        40 => "ARM",
        42 => "SuperH",
        50 => "IA-64",
        62 => "x86-64",
        183 => "AArch64",
        243 => "RISC-V",
        247 => "BPF",
        258 => "LoongArch",
        _ => "unknown",
    }
}

fn parse_elf(data: &[u8], s: &mut BinarySummary) {
    if data.len() < 52 {
        s.format_line = "ELF (truncated header)".to_owned();
        return;
    }
    let class = data[4];
    let le = data[5] != 2;
    let e_type = u16_at(data, 16, le).unwrap_or(0);
    let machine = u16_at(data, 18, le).unwrap_or(0);
    let type_str = match e_type {
        1 => "relocatable",
        2 => "executable",
        3 => "shared object",
        4 => "core",
        _ => "other",
    };
    let bits = match class {
        1 => 32,
        2 => 64,
        _ => 0,
    };
    let endian = if le { "LSB" } else { "MSB" };
    s.format_line = format!(
        "ELF {bits}-bit {endian} {type_str} · {}",
        elf_machine(machine)
    );
    s.lines.push(("Format".to_owned(), s.format_line.clone()));
    s.lines.push(("Machine".to_owned(), format!("{} (0x{machine:04x})", elf_machine(machine))));
    s.lines.push(("Type".to_owned(), format!("{type_str} (e_type={e_type})")));

    if class == 2 {
        let entry = u64_at(data, 24, le).unwrap_or(0);
        let phoff = u64_at(data, 32, le).unwrap_or(0);
        let shoff = u64_at(data, 40, le).unwrap_or(0);
        let phentsize = u16_at(data, 54, le).unwrap_or(0) as usize;
        let phnum = u16_at(data, 56, le).unwrap_or(0);
        let shentsize = u16_at(data, 58, le).unwrap_or(0) as usize;
        let shnum = u16_at(data, 60, le).unwrap_or(0);
        let shstrndx = u16_at(data, 62, le).unwrap_or(0) as usize;
        s.lines.push(("Entry point".to_owned(), format!("0x{entry:016x}")));
        s.lines.push(("Program headers".to_owned(), format!("{phnum} @ 0x{phoff:x} (entry size {phentsize})")));
        s.lines.push(("Section headers".to_owned(), format!("{shnum} @ 0x{shoff:x} (entry size {shentsize})")));
        // Section names.
        if shnum > 0 && shnum < 4096 && shentsize >= 64 {
            let strtab_hdr = shoff as usize + shstrndx * shentsize;
            if let (Some(str_off), Some(str_size)) = (
                u64_at(data, strtab_hdr + 24, le),
                u64_at(data, strtab_hdr + 32, le),
            ) {
                let strtab = data
                    .get(str_off as usize..(str_off as usize).saturating_add(str_size as usize))
                    .unwrap_or(&[]);
                for i in 0..shnum.min(64) as usize {
                    let hdr = shoff as usize + i * shentsize;
                    let Some(name_off) = u32_at(data, hdr, le) else { break };
                    let name = cstr_at(strtab, name_off as usize, 64);
                    let addr = u64_at(data, hdr + 16, le).unwrap_or(0);
                    let size = u64_at(data, hdr + 32, le).unwrap_or(0);
                    let flags = u64_at(data, hdr + 8, le).unwrap_or(0);
                    let perms = format!(
                        "{}{}{}",
                        if flags & 4 != 0 { 'R' } else { '-' },
                        if flags & 2 != 0 { 'W' } else { '-' },
                        if flags & 0x4 != 0 && flags & 1 != 0 { 'X' } else if flags & 2 != 0 || flags & 0x4 != 0 { '-' } else { '-' }
                    );
                    if !name.is_empty() {
                        s.sections.push((
                            name,
                            format!("addr 0x{addr:016x} · size 0x{size:x} · flags 0x{flags:x}"),
                        ));
                    }
                    let _ = perms;
                }
            }
        }
    } else if class == 1 && data.len() >= 52 {
        let entry = u32_at(data, 24, le).unwrap_or(0);
        let phnum = u16_at(data, 44, le).unwrap_or(0);
        let shnum = u16_at(data, 48, le).unwrap_or(0);
        s.lines.push(("Entry point".to_owned(), format!("0x{entry:08x}")));
        s.lines.push(("Program headers".to_owned(), format!("{phnum}")));
        s.lines.push(("Section headers".to_owned(), format!("{shnum}")));
    }
}

fn pe_machine(machine: u16) -> &'static str {
    match machine {
        0x14c => "x86",
        0x8664 => "x86-64",
        0xaa64 => "ARM64",
        0x1c0 | 0x1c2 => "ARM Thumb",
        0x200 => "IA-64",
        0x5064 => "RISC-V",
        _ => "unknown",
    }
}

fn pe_subsystem(sub: u16) -> &'static str {
    match sub {
        1 => "native",
        2 => "Windows GUI",
        3 => "Windows console",
        7 => "POSIX console",
        9 => "Windows CE GUI",
        10 => "EFI application",
        _ => "other",
    }
}

fn parse_pe(data: &[u8], s: &mut BinarySummary) {
    let Some(lfanew) = u32_at(data, 0x3c, true) else { return };
    let pe_off = lfanew as usize;
    if data.get(pe_off..pe_off + 4) != Some(b"PE\0\0") {
        s.format_line = "MZ/DOS executable (no PE header in head)".to_owned();
        return;
    }
    let coff = pe_off + 4;
    let machine = u16_at(data, coff, true).unwrap_or(0);
    let nsections = u16_at(data, coff + 2, true).unwrap_or(0);
    let timestamp = u32_at(data, coff + 4, true).unwrap_or(0);
    let opt_size = u16_at(data, coff + 16, true).unwrap_or(0) as usize;
    let characteristics = u16_at(data, coff + 18, true).unwrap_or(0);
    let opt = coff + 20;
    let magic = u16_at(data, opt, true).unwrap_or(0);
    let (pe_bits, entry_off, base_off) = match magic {
        0x10b => (32, opt + 16, opt + 28),
        0x20b => (64, opt + 16, opt + 24),
        _ => (0, opt + 16, opt + 28),
    };
    let entry_rva = u32_at(data, entry_off, true).unwrap_or(0);
    let image_base = if pe_bits == 64 {
        u64_at(data, base_off, true).unwrap_or(0)
    } else {
        u32_at(data, base_off, true).unwrap_or(0) as u64
    };
    let subsystem = u16_at(data, opt + 68, true).unwrap_or(0);
    let dll = characteristics & 0x2000 != 0;
    s.format_line = format!(
        "PE{pe_bits} {} · {} · {}",
        if dll { "DLL" } else { "executable" },
        pe_machine(machine),
        pe_subsystem(subsystem)
    );
    s.lines.push(("Format".to_owned(), s.format_line.clone()));
    s.lines.push(("Machine".to_owned(), format!("{} (0x{machine:04x})", pe_machine(machine))));
    s.lines.push(("Image base".to_owned(), format!("0x{image_base:x}")));
    s.lines.push(("Entry point".to_owned(), format!("RVA 0x{entry_rva:x} → VA 0x{:x}", image_base.wrapping_add(entry_rva as u64))));
    s.lines.push(("Sections".to_owned(), format!("{nsections}")));
    s.lines.push(("Subsystem".to_owned(), pe_subsystem(subsystem).to_owned()));
    s.lines.push(("COFF timestamp".to_owned(), format!("{timestamp} (0x{timestamp:08x})")));
    s.lines.push(("Optional header".to_owned(), format!("{opt_size} bytes, magic 0x{magic:03x}")));

    let sec_table = opt + opt_size;
    for i in 0..(nsections as usize).min(64) {
        let off = sec_table + i * 40;
        if off + 40 > data.len() {
            break;
        }
        let name = cstr_at(data, off, 8);
        let vsize = u32_at(data, off + 8, true).unwrap_or(0);
        let vaddr = u32_at(data, off + 12, true).unwrap_or(0);
        let raw_size = u32_at(data, off + 16, true).unwrap_or(0);
        let raw_ptr = u32_at(data, off + 20, true).unwrap_or(0);
        let chars = u32_at(data, off + 36, true).unwrap_or(0);
        let mut flags = String::new();
        if chars & 0x4000_0000 != 0 {
            flags.push('R');
        }
        if chars & 0x8000_0000 != 0 {
            flags.push('W');
        }
        if chars & 0x2000_0000 != 0 {
            flags.push('X');
        }
        if flags.is_empty() {
            flags.push('-');
        }
        s.sections.push((
            name,
            format!(
                "RVA 0x{vaddr:08x} · vsize 0x{vsize:x} · raw 0x{raw_size:x} @ 0x{raw_ptr:x} · {flags}"
            ),
        ));
    }
}

fn is_macho(data: &[u8]) -> bool {
    matches!(
        data.get(..4),
        Some([0xfe, 0xed, 0xfa, 0xce])
            | Some([0xfe, 0xed, 0xfa, 0xcf])
            | Some([0xce, 0xfa, 0xed, 0xfe])
            | Some([0xcf, 0xfa, 0xed, 0xfe])
            | Some([0xca, 0xfe, 0xba, 0xbe])
            | Some([0xbe, 0xba, 0xfe, 0xca])
    )
}

fn parse_macho(data: &[u8], s: &mut BinarySummary) {
    let magic = u32::from_be_bytes([data[0], data[1], data[2], data[3]]);
    let (le, is64) = match magic {
        0xfeed_face => (false, false),
        0xfeed_facf => (false, true),
        0xcefa_edfe => (true, false),
        0xcffa_edfe => (true, true),
        0xcafe_babe => {
            s.format_line = "Mach-O universal (fat) binary".to_owned();
            s.lines.push(("Format".to_owned(), s.format_line.clone()));
            if let Some(n) = u32_at(data, 4, false) {
                s.lines.push(("Architectures".to_owned(), format!("{n}")));
            }
            return;
        }
        _ => {
            s.format_line = "Mach-O".to_owned();
            return;
        }
    };
    let cputype = u32_at(data, 4, le).unwrap_or(0);
    let cpusub = u32_at(data, 8, le).unwrap_or(0);
    let filetype = u32_at(data, 12, le).unwrap_or(0);
    let ncmds = u32_at(data, 16, le).unwrap_or(0);
    let cpu = match cputype {
        0x0100_0007 => "x86",
        0x0100_000c => "ARM",
        0x0100_000d => "ARM64",
        0x0200_000c => "ARM64-32",
        0x0100_0012 => "PowerPC",
        _ => "unknown",
    };
    let ft = match filetype {
        1 => "object",
        2 => "executable",
        6 => "dynamic library",
        8 => "bundle",
        10 => "dSYM companion",
        _ => "other",
    };
    let bits = if is64 { 64 } else { 32 };
    s.format_line = format!("Mach-O {bits}-bit {} · {cpu} (0x{cputype:x}, sub 0x{cpusub:x})", if le { "LSB" } else { "MSB" });
    s.lines.push(("Format".to_owned(), s.format_line.clone()));
    s.lines.push(("File type".to_owned(), format!("{ft} ({filetype})")));
    s.lines.push(("CPU".to_owned(), format!("{cpu} (0x{cputype:x}, sub 0x{cpusub:x})")));
    s.lines.push(("Load commands".to_owned(), format!("{ncmds}")));
}

fn parse_png(data: &[u8], s: &mut BinarySummary) {
    if data.len() >= 29 && &data[12..16] == b"IHDR" {
        let w = u32_at(data, 16, false).unwrap_or(0);
        let h = u32_at(data, 20, false).unwrap_or(0);
        let depth = data[24];
        let color = data[25];
        let color_name = match color {
            0 => "grayscale",
            2 => "RGB",
            3 => "indexed",
            4 => "grayscale+alpha",
            6 => "RGBA",
            _ => "unknown",
        };
        s.format_line = format!("PNG {w}×{h} · {depth}-bit {color_name}");
        s.lines.push(("Format".to_owned(), s.format_line.clone()));
        s.lines.push(("Dimensions".to_owned(), format!("{w} × {h}")));
    } else {
        s.format_line = "PNG image".to_owned();
    }
}

fn parse_jpeg(data: &[u8], s: &mut BinarySummary) {
    let mut i = 2usize;
    while i + 9 < data.len() {
        if data[i] != 0xff {
            i += 1;
            continue;
        }
        let marker = data[i + 1];
        if matches!(marker, 0xc0 | 0xc1 | 0xc2 | 0xc3 | 0xc5 | 0xc6 | 0xc7 | 0xc9 | 0xca | 0xcb | 0xcd | 0xce | 0xcf) {
            let h = u16::from_be_bytes([data[i + 5], data[i + 6]]);
            let w = u16::from_be_bytes([data[i + 7], data[i + 8]]);
            let comps = data[i + 9];
            let kind = if marker == 0xc2 { "progressive" } else { "baseline" };
            s.format_line = format!("JPEG {w}×{h} · {comps} components · {kind}");
            s.lines.push(("Format".to_owned(), s.format_line.clone()));
            s.lines.push(("Dimensions".to_owned(), format!("{w} × {h}")));
            return;
        }
        if marker == 0xd8 || marker == 0x01 || (0xd0..=0xd7).contains(&marker) {
            i += 2;
            continue;
        }
        let seg_len = u16::from_be_bytes([data[i + 2], data[i + 3]]) as usize;
        if seg_len < 2 {
            break;
        }
        i += 2 + seg_len;
    }
    s.format_line = "JPEG image".to_owned();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_png_header_from_the_icon() {
        let bytes = include_bytes!("../assets/epic_ruby_8x8.png");
        let summary = inspect_bytes(bytes, bytes.len() as u64);
        assert_eq!(summary.kind, "PNG image");
        assert!(summary.format_line.contains("8×8"), "{}", summary.format_line);
        assert_eq!(summary.hex.len(), 256usize.div_ceil(16).min(bytes.len().div_ceil(16)));
    }

    #[test]
    fn parses_elf_sections_and_strings() {
        // Build a tiny synthetic ELF64 header with two sections.
        let mut data = vec![0u8; 0x140];
        data[..4].copy_from_slice(b"\x7fELF");
        data[4] = 2; // 64-bit
        data[5] = 1; // LSB
        data[16..18].copy_from_slice(&2u16.to_le_bytes()); // executable
        data[18..20].copy_from_slice(&62u16.to_le_bytes()); // x86-64
        data[24..32].copy_from_slice(&0x401000u64.to_le_bytes());
        data[40..48].copy_from_slice(&64u64.to_le_bytes()); // shoff
        data[58..60].copy_from_slice(&64u16.to_le_bytes()); // shentsize
        data[60..62].copy_from_slice(&2u16.to_le_bytes()); // shnum
        data[62..64].copy_from_slice(&1u16.to_le_bytes()); // shstrndx
        // Section 1 at 64+64: name offset 1, offset 0x100, size 0x20.
        let s1 = 128;
        data[s1..s1 + 4].copy_from_slice(&1u32.to_le_bytes());
        data[s1 + 24..s1 + 32].copy_from_slice(&0x100u64.to_le_bytes());
        data[s1 + 32..s1 + 40].copy_from_slice(&0x20u64.to_le_bytes());
        data[s1 + 8..s1 + 16].copy_from_slice(&6u64.to_le_bytes()); // AX
        // String table at section 0 (64) offset 0x100 size 16.
        data[64 + 24..64 + 32].copy_from_slice(&0x100u64.to_le_bytes());
        data[64 + 32..64 + 40].copy_from_slice(&16u64.to_le_bytes());
        data[0x100..0x100 + 16].copy_from_slice(b"\0.text\0.util\0\0\0\0");
        let summary = inspect_bytes(&data, data.len() as u64);
        assert_eq!(summary.kind, "ELF");
        assert!(summary.format_line.contains("ELF 64-bit LSB executable"), "{}", summary.format_line);
        assert!(summary.format_line.contains("x86-64"));
        assert!(summary.lines.iter().any(|(k, v)| k == "Entry point" && v.contains("401000")));
        assert!(summary.sections.iter().any(|(n, d)| n == ".text" && d.contains("size 0x20")));
    }

    #[test]
    fn parses_pe_header_and_sections() {
        let mut data = vec![0u8; 0x200];
        data[0] = b'M';
        data[1] = b'Z';
        data[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        data[0x80..0x84].copy_from_slice(b"PE\0\0");
        let coff = 0x84;
        data[coff..coff + 2].copy_from_slice(&0x8664u16.to_le_bytes());
        data[coff + 2..coff + 4].copy_from_slice(&1u16.to_le_bytes()); // 1 section
        data[coff + 16..coff + 18].copy_from_slice(&240u16.to_le_bytes()); // optional size
        data[coff + 18..coff + 20].copy_from_slice(&0x0022u16.to_le_bytes());
        let opt = coff + 20;
        data[opt..opt + 2].copy_from_slice(&0x20bu16.to_le_bytes()); // PE32+
        data[opt + 16..opt + 20].copy_from_slice(&0x1000u32.to_le_bytes());
        data[opt + 24..opt + 32].copy_from_slice(&0x140000000u64.to_le_bytes());
        data[opt + 68..opt + 70].copy_from_slice(&3u16.to_le_bytes()); // console
        let sec = opt + 240;
        data[sec..sec + 5].copy_from_slice(b".text");
        data[sec + 8..sec + 12].copy_from_slice(&0x1234u32.to_le_bytes());
        data[sec + 12..sec + 16].copy_from_slice(&0x1000u32.to_le_bytes());
        data[sec + 36..sec + 40].copy_from_slice(&0x6000_0020u32.to_le_bytes());
        let summary = inspect_bytes(&data, data.len() as u64);
        assert_eq!(summary.kind, "PE");
        assert!(summary.format_line.contains("PE64"), "{}", summary.format_line);
        assert!(summary.format_line.contains("x86-64"));
        assert!(summary.format_line.contains("Windows console"));
        assert!(summary.sections.iter().any(|(n, d)| n == ".text" && d.contains("RX")));
        assert!(summary.lines.iter().any(|(k, v)| k == "Entry point" && v.contains("140001000")));
    }

    #[test]
    fn recognises_text_and_extracts_strings() {
        let text = b"hello world\nsecond line\n";
        let summary = inspect_bytes(text, text.len() as u64);
        assert_eq!(summary.kind, "Text");
        assert!(summary.text_preview.as_deref().unwrap().contains("second line"));
        let blob = b"\x00\x01hello_string\xff\xfeanother string\x00";
        let summary = inspect_bytes(blob, blob.len() as u64);
        assert_eq!(summary.kind, "Binary");
        assert!(summary.strings.iter().any(|s| s == "hello_string"));
        assert!(summary.strings.iter().any(|s| s == "another string"));
    }
}
