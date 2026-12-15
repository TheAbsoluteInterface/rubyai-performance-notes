//! Ordered dithering, procedural pixel-art textures and the 8×8 pixel icon
//! set that gives Ruby Notes its ember arcade look.
//!
//! Everything is generated in Rust at startup — no bitmap assets besides
//! the 8×8 ruby icon are needed.

#![allow(dead_code)]

use egui::{
    Color32, ColorImage, Context, Painter, Pos2, Rect, TextureFilter, TextureHandle,
    TextureOptions, TextureWrapMode, Vec2, pos2, vec2,
};

use crate::theme::Palette;

const BAYER4: [[u8; 4]; 4] = [
    [0, 8, 2, 10],
    [12, 4, 14, 6],
    [3, 11, 1, 9],
    [15, 7, 13, 5],
];

/// Ordered-dither threshold in [0, 1) for a pixel coordinate.
pub fn bayer(x: usize, y: usize) -> f32 {
    (BAYER4[y & 3][x & 3] as f32 + 0.5) / 16.0
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

/// Dithered sample of an ordered colour ramp at `t` in [0, 1].
pub fn ramp(colors: &[Color32], t: f32, x: usize, y: usize) -> Color32 {
    if colors.is_empty() {
        return Color32::TRANSPARENT;
    }
    let t = t.clamp(0.0, 1.0);
    let scaled = t * (colors.len() - 1) as f32;
    let base = scaled.floor() as usize;
    let frac = scaled - base as f32;
    let next = (base + 1).min(colors.len() - 1);
    if frac > bayer(x, y) {
        colors[next]
    } else {
        colors[base]
    }
}

fn image_from(size: [usize; 2], pixels: &[Color32]) -> ColorImage {
    let rgba: Vec<u8> = pixels.iter().flat_map(|c| c.to_array()).collect();
    ColorImage::from_rgba_unmultiplied(size, &rgba)
}

fn nearest() -> TextureOptions {
    TextureOptions::NEAREST
}

fn repeated() -> TextureOptions {
    TextureOptions {
        magnification: TextureFilter::Nearest,
        minification: TextureFilter::Nearest,
        wrap_mode: TextureWrapMode::Repeat,
        mipmap_mode: None,
    }
}

/// Palette-derived textures, rebuilt whenever the theme or dither setting
/// changes.
pub struct Textures {
    pub logo: TextureHandle,
    pub grain: TextureHandle,
    pub heat_band: TextureHandle,
    pub flames: Vec<TextureHandle>,
    pub fingerprint: u64,
}

impl Textures {
    pub fn new(ctx: &Context, p: &Palette, dither: u8, animations: bool) -> Self {
        let fingerprint = fingerprint(p, dither, animations);

        let logo = {
            let bytes = include_bytes!("../assets/epic_ruby_8x8.png");
            let image = image::load_from_memory(bytes)
                .map(|img| img.to_rgba8())
                .unwrap_or_else(|_| image::RgbaImage::new(8, 8));
            let size = [image.width() as usize, image.height() as usize];
            let color = ColorImage::from_rgba_unmultiplied(size, image.as_raw());
            ctx.load_texture("ruby-logo", color, nearest())
        };

        // Pixel grain: a transparent tile with sparse ember-tinted pixels
        // in a Bayer pattern. Tinted with `bg_grain` at paint time.
        let mut grain_px = Vec::with_capacity(64 * 64);
        let strength = (dither as f32 / 100.0).clamp(0.0, 1.0);
        for y in 0..64usize {
            for x in 0..64usize {
                let b = bayer(x / 2, y / 2);
                let a = if b < 0.30 * strength {
                    255
                } else if b < 0.48 * strength {
                    120
                } else {
                    0
                };
                grain_px.push(Color32::from_rgba_unmultiplied(255, 255, 255, a));
            }
        }
        let grain = ctx.load_texture("ruby-grain", image_from([64, 64], &grain_px), repeated());

        // Dithered heat band: black -> blood -> crimson -> ember -> gold.
        let (bw, bh) = (128usize, 16usize);
        let stops = [p.bg, p.panel_hi, p.blood, p.crimson, p.ember, p.flame, p.gold];
        let mut band = Vec::with_capacity(bw * bh);
        for y in 0..bh {
            for x in 0..bw {
                let nx = x as f32 / (bw - 1) as f32;
                let wave = (nx * std::f32::consts::TAU).sin() * 0.08;
                let t = (nx * 1.12 - 0.02 + wave + (y as f32 / bh as f32 - 0.5) * 0.04)
                    .clamp(0.0, 1.0);
                band.push(ramp(&stops, t, x / 2, y / 2));
            }
        }
        let heat_band = ctx.load_texture("ruby-heat", image_from([bw, bh], &band), nearest());

        // Animated pixel flame strip (8 frames), drawn when animations are on.
        let frames = if animations { 10 } else { 1 };
        let (fw, fh) = (56usize, 24usize);
        let mut flames = Vec::with_capacity(frames as usize);
        let flame_stops = [p.bg, p.blood, p.crimson, p.ember, p.flame, p.gold];
        for f in 0..frames {
            let time = if frames > 1 {
                f as f32 * std::f32::consts::TAU / frames as f32
            } else {
                0.0
            };
            let mut px = Vec::with_capacity(fw * fh);
            for y in 0..fh {
                for x in 0..fw {
                    let nx = x as f32 / (fw - 1) as f32;
                    let fy = 1.0 - y as f32 / (fh - 1) as f32; // 0 bottom, 1 top
                    let tongue = 0.55
                        + 0.20 * (nx * 11.0 + time).sin()
                        + 0.12 * (nx * 23.0 - time * 2.0).sin()
                        + 0.10 * (nx * 5.0 - time * 0.7).sin();
                    let edge = 1.0 - ((nx - 0.5).abs() * 2.0).powf(1.6);
                    let height = (tongue * edge).clamp(0.0, 1.0);
                    let heat = if fy < height {
                        (fy / height).powf(0.8) * 0.85 + 0.15
                    } else {
                        0.0
                    };
                    let px_color = if heat <= 0.0 {
                        Color32::TRANSPARENT
                    } else {
                        let jitter = (bayer(x, y) - 0.5) * 0.18;
                        let mut c = ramp(&flame_stops[1..], (heat + jitter).clamp(0.0, 1.0), x, y);
                        if (fy / height) < 0.18 && bayer(x + 1, y + 1) > 0.55 {
                            c = p.text;
                        }
                        c
                    };
                    px.push(px_color);
                }
            }
            flames.push(ctx.load_texture(
                format!("ruby-flame-{f}"),
                image_from([fw, fh], &px),
                nearest(),
            ));
        }

        Self {
            logo,
            grain,
            heat_band,
            flames,
            fingerprint,
        }
    }

    pub fn flame(&self, t: f32, animations: bool) -> &TextureHandle {
        if !animations || self.flames.len() <= 1 {
            &self.flames[0]
        } else {
            let len = self.flames.len();
            &self.flames[((t * 8.0) as usize) % len]
        }
    }

    /// Tile the dithered grain over `rect`.
    pub fn paint_grain(&self, painter: &Painter, rect: Rect, p: &Palette, cell: f32) {
        if rect.width() <= 0.0 || rect.height() <= 0.0 {
            return;
        }
        let cell = cell.max(1.0);
        let uv = Rect::from_min_size(
            Pos2::ZERO,
            vec2(rect.width() / (64.0 * cell), rect.height() / (64.0 * cell)),
        );
        painter.image(self.grain.id(), rect, uv, p.bg_grain);
    }

    /// Stretch the dithered heat band into `rect`.
    pub fn paint_heat_band(&self, painter: &Painter, rect: Rect, alpha: f32) {
        let tint = Color32::from_white_alpha((alpha.clamp(0.0, 1.0) * 255.0) as u8);
        painter.image(
            self.heat_band.id(),
            rect,
            Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
            tint,
        );
    }

    /// Paint the ruby logo nearest-neighbour into `rect` (keeps it square).
    pub fn paint_logo(&self, painter: &Painter, rect: Rect) {
        let side = rect.width().min(rect.height());
        let rect = Rect::from_center_size(rect.center(), Vec2::splat(side));
        painter.image(
            self.logo.id(),
            rect,
            Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    }
}

fn fingerprint(p: &Palette, dither: u8, animations: bool) -> u64 {
    let mut h: u64 = 1469598103934665603;
    let mut mix = |v: u64| {
        h ^= v;
        h = h.wrapping_mul(1099511628211);
    };
    for c in [
        p.bg, p.bg_grain, p.panel_lo, p.panel, p.panel_hi, p.header, p.ember, p.flame, p.gold,
        p.crimson, p.blood, p.text, p.text_dim, p.text_faint, p.border, p.border_hot,
        p.selection, p.code_bg, p.active_bg,
    ] {
        mix(u32::from_le_bytes(c.to_array()) as u64);
    }
    mix(dither as u64);
    mix(animations as u64);
    h
}

/// A dithered progress/fraction bar: `fraction` in [0, 1] of the bar is
/// filled with ember pixels in 2px cells.
pub fn paint_heat_bar(painter: &Painter, rect: Rect, p: &Palette, fraction: f32) {
    painter.rect_filled(rect, 0.0, p.panel_lo);
    let cell = 2.0;
    let cols = (rect.width() / cell).ceil().max(1.0) as usize;
    let rows = (rect.height() / cell).ceil().max(1.0) as usize;
    let filled = (fraction.clamp(0.0, 1.0) * cols as f32).round() as usize;
    let stops = [p.crimson, p.ember, p.flame, p.gold];
    for cx in 0..filled.min(cols) {
        let t = cx as f32 / cols.max(1) as f32;
        let x0 = rect.left() + cx as f32 * cell;
        let w = (rect.right() - x0).min(cell);
        if w <= 0.0 {
            break;
        }
        for cy in 0..rows {
            let y0 = rect.top() + cy as f32 * cell;
            let h = (rect.bottom() - y0).min(cell);
            if h <= 0.0 {
                break;
            }
            let b = bayer(cx, cy);
            let c = if t + b * 0.22 >= 0.78 {
                p.gold
            } else if b < 0.5 {
                stops[(t * 2.0) as usize % 3]
            } else {
                stops[((t * 2.0) as usize + 1) % 3]
            };
            painter.rect_filled(Rect::from_min_size(pos2(x0, y0), vec2(w, h)), 0.0, c);
        }
    }
    painter.rect_stroke(
        rect,
        0.0,
        egui::Stroke::new(1.0, p.border),
        egui::StrokeKind::Inside,
    );
}

/// A fading dithered divider line.
pub fn paint_dither_rule(painter: &Painter, rect: Rect, p: &Palette) {
    let cell = 2.0;
    let cols = (rect.width() / cell).floor() as usize;
    for i in 0..cols {
        let t = i as f32 / cols.max(1) as f32;
        let fade = 1.0 - ((t - 0.5).abs() * 2.0);
        if fade > bayer(i, 0) * 0.9 {
            let x = rect.left() + i as f32 * cell;
            painter.rect_filled(
                Rect::from_min_size(pos2(x, rect.top()), vec2(cell, rect.height().min(2.0))),
                0.0,
                if t > 0.5 { p.crimson } else { p.ember },
            );
        }
    }
}

/// Vertical dithered border strip (used to frame sidebars).
pub fn paint_dither_vline(painter: &Painter, x: f32, y0: f32, y1: f32, p: &Palette) {
    let cell = 2.0;
    let rows = ((y1 - y0) / cell).max(0.0) as usize;
    for i in 0..rows {
        let c = if i % 2 == 0 { p.border } else { p.blood };
        if i % 2 == 0 || bayer(0, i) > 0.45 {
            painter.rect_filled(
                Rect::from_min_size(pos2(x, y0 + i as f32 * cell), vec2(1.0, cell)),
                0.0,
                c,
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Pixel icons
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Files,
    FolderOpen,
    FolderPlus,
    Note,
    Search,
    Graph,
    Tag,
    Bookmark,
    Calendar,
    Canvas,
    Gear,
    Command,
    Plus,
    Close,
    ChevronRight,
    ChevronDown,
    Eye,
    Pencil,
    Trash,
    History,
    Grid,
    Link,
    External,
    Star,
    Pin,
    SidebarLeft,
    SidebarRight,
    SplitRight,
    SplitDown,
    Back,
    Forward,
    More,
    Refresh,
    Flame,
    Ruby,
    Check,
    X,
    Up,
    Down,
    Home,
    Save,
    Copy,
    Layout,
    Help,
    Terminal,
    ZoomIn,
    ZoomOut,
    Fit,
    Play,
    Hash,
    Filter,
    Sort,
    ArrowUpRight,
    Daily,
    Template,
    Export,
    Workspace,
    Info,
    Warning,
    Bold,
    Italic,
    Code,
    H1,
    H2,
    BulletList,
    Task,
    Quote,
    Vault,
    Folder,
}

impl Icon {
    pub fn rows(self) -> [&'static str; 8] {
        use Icon::*;
        match self {
            Files => [
                "........", ".###....", "#...#...", "#...####", "#......#", "#......#",
                "########", "........",
            ],
            Folder => [
                "........", ".###....", "#...#...", "#...####", "#......#", "#......#",
                "########", "........",
            ],
            FolderOpen => [
                "........", ".###....", "#...####", "#......#", "#.####.#", "#......#",
                "########", "........",
            ],
            FolderPlus => [
                ".###..#.", "#...##..", "#....#..", "#...####", "#......#", "#......#",
                "########", "........",
            ],
            Note => [
                ".######.", "#......#", "#.####.#", "#......#", "#.##...#", "#......#",
                "#.####.#", ".######.",
            ],
            Search => [
                "..###...", ".#...#..", "#.....#.", "#.....#.", "#.....#.", ".#...#..",
                "..###.#.", "......##",
            ],
            Graph => [
                "..#.....", ".###....", "..#..#..", "....###.", "..#..#..", ".###....",
                "..#.....", "........",
            ],
            Tag => [
                "..#####.", ".#.....#", "#....#.#", "#...#..#", "#..#...#", "#.#....#",
                "#......#", ".######.",
            ],
            Bookmark => [
                ".######.", "#......#", "#.####.#", "#......#", "#......#", "#.##.#.#",
                "#.#..#.#", "..#..#..",
            ],
            Calendar => [
                ".#....#.", "########", "#......#", "#......#", "#.#..#.#", "#......#",
                "#.####.#", "########",
            ],
            Canvas => [
                "........", ".##..#..", ".##..#..", "......#.", "..#.....", ".###.##.",
                "..#.....", "........",
            ],
            Gear => [
                "..####..", ".#.##.#.", "#..##..#", "###..###", "###..###", "#..##..#",
                ".#.##.#.", "..####..",
            ],
            Command => [
                ".##.##..", "#..#..#.", "#..#..#.", ".##.##..", "..##.##.", ".#..#..#",
                ".#..#..#", "..##.##.",
            ],
            Plus => [
                "...##...", "...##...", "...##...", "########", "########", "...##...",
                "...##...", "...##...",
            ],
            Close | X => [
                "#......#", ".#....#.", "..#..#..", "...##...", "...##...", "..#..#..",
                ".#....#.", "#......#",
            ],
            ChevronRight => [
                "..#.....", "...#....", "....#...", ".....#..", ".....#..", "....#...",
                "...#....", "..#.....",
            ],
            ChevronDown => [
                "........", "........", "#......#", ".#....#.", "..#..#..", "...#.#..",
                "....#...", "........",
            ],
            Eye => [
                "........", "..####..", ".#....#.", "#..##..#", "#..##..#", ".#....#.",
                "..####..", "........",
            ],
            Pencil => [
                "......##", ".....##.", "....##..", "...##...", "..##....", ".##.....",
                "##......", "#.......",
            ],
            Trash => [
                ".######.", "#......#", "########", ".#....#.", ".#.##.#.", ".#.##.#.",
                ".######.", "........",
            ],
            History => [
                "..####..", ".#....#.", "#..#...#", "#..##..#", "#......#", "#......#",
                ".#....#.", "..####..",
            ],
            Grid => [
                "#.#.#.#.", "........", "#.#.#.#.", "........", "#.#.#.#.", "........",
                "#.#.#.#.", "........",
            ],
            Link => [
                "........", ".###...#", "#...#..#", "#...####", "#..#...#", "###.....",
                "........", "........",
            ],
            External => [
                "#.....##", "#.....#.", "#....#..", "#...#...", "#..#....", "#.#.....",
                "##......", "#.......",
            ],
            Star => [
                "...#....", "...#....", "#######.", ".#####..", "..###...", ".##.##..",
                ".#...#..", "........",
            ],
            Pin => [
                "..####..", ".#....#.", ".#....#.", "..####..", "...##...", "...##...",
                "..####..", "........",
            ],
            SidebarLeft => [
                "########", "#...#..#", "#...#..#", "#...#..#", "#...#..#", "#...#..#",
                "#...#..#", "########",
            ],
            SidebarRight => [
                "########", "#..#...#", "#..#...#", "#..#...#", "#..#...#", "#..#...#",
                "#..#...#", "########",
            ],
            SplitRight => [
                "####.###", "#..#.#.#", "#..#.#.#", "#..#.#.#", "#..#.#.#", "#..#.#.#",
                "#..#.#.#", "####.###",
            ],
            SplitDown => [
                "########", "#......#", "#......#", "########", "#......#", "#......#",
                "########", "........",
            ],
            Back => [
                "...#....", "..##....", ".#####..", "#######.", ".#####..", "..##....",
                "...#....", "........",
            ],
            Forward => [
                "....#...", "....##..", "..#####.", ".#######", "..#####.", "....##..",
                "....#...", "........",
            ],
            More => [
                "........", "........", "........", ".#.#.#..", ".#.#.#..", "........",
                "........", "........",
            ],
            Refresh => [
                "..####.#", ".#....##", "#......#", "#......#", "#......#", "#......#",
                ".#....#.", "..####..",
            ],
            Flame => [
                "...##...", "..####..", "..###.#.", ".####.##", ".######.", "########",
                ".######.", "..####..",
            ],
            Ruby => [
                "..####..", ".######.", "##.##.##", "########", ".######.", "..####..",
                "...##...", "........",
            ],
            Check => [
                "........", ".......#", "......##", "#....##.", "##..##..", ".####...",
                "..##....", "........",
            ],
            Up => [
                "...##...", "..####..", ".######.", "########", "...##...", "...##...",
                "...##...", "........",
            ],
            Down => [
                "...##...", "...##...", "...##...", "########", ".######.", "..####..",
                "...##...", "........",
            ],
            Home => [
                "...#....", "..###...", ".#####..", "#######.", "#..#..#.", "#..#..#.",
                "#..#..#.", "########",
            ],
            Save => [
                "########", "#..##..#", "#..##..#", "#......#", "#.####.#", "#.#..#.#",
                "#.#..#.#", "########",
            ],
            Copy => [
                ".###....", "#...#...", "#...#.##", "#...#.#.", "#...#.#.", "#####.#.",
                "....###.", "........",
            ],
            Layout => [
                "########", "#......#", "#.####.#", "#......#", "#.####.#", "#......#",
                "########", "........",
            ],
            Help => [
                ".#####..", "#.....#.", "......#.", "....##..", "....#...", "........",
                "....#...", "........",
            ],
            Terminal => [
                "########", "#......#", "#.#....#", "#..#...#", "#.#....#", "#......#",
                "########", "........",
            ],
            ZoomIn => [
                "..###...", ".#...#..", "#..#..#.", "#..#..#.", "#..#..#.", ".#...#..",
                "..###.#.", "......##",
            ],
            ZoomOut => [
                "..###...", ".#...#..", "#.....#.", "#.....#.", "#.....#.", ".#...#..",
                "..###.#.", "......##",
            ],
            Fit => [
                "#......#", ".#....#.", "..####..", "........", "........", "..####..",
                ".#....#.", "#......#",
            ],
            Play => [
                "#.......", "###.....", "#####...", "#######.", "#######.", "#####...",
                "###.....", "#.......",
            ],
            Hash => [
                ".#..#...", "########", ".#..#...", ".#..#...", ".#..#...", "########",
                ".#..#...", "........",
            ],
            Filter => [
                "########", ".######.", "..####..", "...##...", "...##...", "...##...",
                "...##...", "........",
            ],
            Sort => [
                "#.......", "#.......", "##......", "###.....", "####....", "#####...",
                "######..", "########",
            ],
            ArrowUpRight => [
                "....####", "......##", ".....###", "....#.##", "...#...#", "..#.....",
                ".#......", "#.......",
            ],
            Daily => [
                ".#....#.", "########", "#......#", "#......#", "#...#..#", "#..#...#",
                "#.#....#", "########",
            ],
            Template => [
                "########", "#......#", "#.####.#", "#......#", "#.###..#", "#......#",
                "#.##...#", "########",
            ],
            Export => [
                "#......#", "#..##..#", "#..#...#", "#.#....#", "#......#", "#......#",
                "########", "........",
            ],
            Workspace => [
                "########", "#..#...#", "#..#...#", "#..#####", "#......#", "#......#",
                "########", "........",
            ],
            Info => [
                "..####..", ".#....#.", "#..#...#", "#......#", "#..#...#", "#..#...#",
                ".#....#.", "..####..",
            ],
            Warning => [
                "...##...", "...##...", "..####..", "..####..", ".##..##.", ".######.",
                "########", "........",
            ],
            Bold => [
                "#####...", "#....#..", "#....#..", "#####...", "#....#..", "#....#..",
                "#####...", "........",
            ],
            Italic => [
                "..####..", "....#...", "....#...", "....#...", "....#...", "....#...",
                "..####..", "........",
            ],
            Code => [
                "..#...#.", ".#....#.", "#......#", "#......#", "#......#", ".#....#.",
                "..#...#.", "........",
            ],
            H1 => [
                "#...#...", "##..#...", "#.#.#...", "#..##...", "#...#...", "#...#...",
                "#...#...", "........",
            ],
            H2 => [
                ".###....", "#...#...", "....#...", "...#....", "..#.....", ".#......",
                "#######.", "........",
            ],
            BulletList => [
                "#.#.....", "........", "#.#.....", "........", "#.#.....", "........",
                "........", "........",
            ],
            Task => [
                "########", "#......#", "#......#", "#......#", "#......#", "#......#",
                "#......#", "########",
            ],
            Quote => [
                "..####..", "..#..#..", "..####..", "........", "..####..", "..#..#..",
                "..####..", "........",
            ],
            Vault => [
                "..####..", ".#....#.", "#......#", "#..##..#", "#......#", "#......#",
                "#......#", ".######.",
            ],
        }
    }
}

/// Paint an 8×8 icon at the largest integer pixel size fitting `rect`,
/// centred. `+` pixels are drawn at 45% strength for shading.
pub fn paint_icon(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    paint_icon_colored(painter, rect, icon, color, color.gamma_multiply(0.42));
}

pub fn paint_icon_colored(
    painter: &Painter,
    rect: Rect,
    icon: Icon,
    primary: Color32,
    secondary: Color32,
) {
    let px = (rect.width().min(rect.height()) / 8.0).floor().max(1.0);
    let total = px * 8.0;
    let origin_x = (rect.center().x - total * 0.5).round();
    let origin_y = (rect.center().y - total * 0.5).round();
    for (ry, row) in icon.rows().iter().enumerate() {
        for (cx, ch) in row.chars().enumerate() {
            let c = match ch {
                '#' => primary,
                '+' => secondary,
                _ => continue,
            };
            let pos = pos2(origin_x + cx as f32 * px, origin_y + ry as f32 * px);
            painter.rect_filled(Rect::from_min_size(pos, Vec2::splat(px)), 0.0, c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_are_8x8() {
        let all = [
            Icon::Files, Icon::FolderOpen, Icon::FolderPlus, Icon::Note, Icon::Search,
            Icon::Graph, Icon::Tag, Icon::Bookmark, Icon::Calendar, Icon::Canvas, Icon::Gear,
            Icon::Command, Icon::Plus, Icon::Close, Icon::ChevronRight, Icon::ChevronDown,
            Icon::Eye, Icon::Pencil, Icon::Trash, Icon::History, Icon::Grid, Icon::Link,
            Icon::External, Icon::Star, Icon::Pin, Icon::SidebarLeft, Icon::SidebarRight,
            Icon::SplitRight, Icon::SplitDown, Icon::Back, Icon::Forward, Icon::More,
            Icon::Refresh, Icon::Flame, Icon::Ruby, Icon::Check, Icon::X, Icon::Up, Icon::Down,
            Icon::Home, Icon::Save, Icon::Copy, Icon::Layout, Icon::Help, Icon::Terminal,
            Icon::ZoomIn, Icon::ZoomOut, Icon::Fit, Icon::Play, Icon::Hash, Icon::Filter,
            Icon::Sort, Icon::ArrowUpRight, Icon::Daily, Icon::Template, Icon::Export,
            Icon::Workspace, Icon::Info, Icon::Warning, Icon::Bold, Icon::Italic, Icon::Code,
            Icon::H1, Icon::H2, Icon::BulletList, Icon::Task, Icon::Quote, Icon::Vault,
            Icon::Folder,
        ];
        for icon in all {
            for row in icon.rows() {
                assert_eq!(row.chars().count(), 8, "{icon:?} row {row:?}");
            }
        }
    }

    #[test]
    fn bayer_is_bounded() {
        for y in 0..8 {
            for x in 0..8 {
                let b = bayer(x, y);
                assert!((0.0..1.0).contains(&b));
            }
        }
    }
}
