//! The ember look: pitch black, blood red and burning orange, ordered
//! dithering and pixel fonts.
//!
//! The token-driven, dense design system follows the blueprint of the
//! zword-gui theme layer (Apache-2.0, https://github.com/sai2fast/zword),
//! rebuilt for a Markdown vault with an original ember palette.

use std::sync::Arc;

use egui::{
    Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin,
    Shadow, Stroke, Style, TextStyle, Visuals, vec2,
};
use serde::{Deserialize, Serialize};

pub const PIXEL_FAMILY: &str = "pixel";
pub const PIXEL_BOLD_FAMILY: &str = "pixel-bold";

pub const BOLD_FAMILY: &str = "bold";
pub const MONO_BOLD_FAMILY: &str = "mono-bold";

const SILK_REGULAR: &[u8] = include_bytes!("../assets/Silkscreen-Regular.ttf");
const SILK_BOLD: &[u8] = include_bytes!("../assets/Silkscreen-Bold.ttf");
const INTER_REGULAR: &[u8] = include_bytes!("../assets/Inter-Regular.ttf");
const INTER_SEMIBOLD: &[u8] = include_bytes!("../assets/Inter-SemiBold.ttf");
const JETBRAINS_REGULAR: &[u8] = include_bytes!("../assets/JetBrainsMonoNL-Regular.ttf");
const JETBRAINS_BOLD: &[u8] = include_bytes!("../assets/JetBrainsMonoNL-Bold.ttf");

/// Fonts for note prose. Interface labels and code retain their own faces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NoteFont {
    #[default]
    Monocraft,
    Inter,
    SourceSerif,
    JetBrainsMono,
    Silkscreen,
}

impl NoteFont {
    pub const ALL: [Self; 5] = [Self::Monocraft, Self::Inter, Self::SourceSerif, Self::JetBrainsMono, Self::Silkscreen];

    pub fn label(self) -> &'static str {
        match self {
            Self::Monocraft => "Monocraft",
            Self::Inter => "Inter",
            Self::SourceSerif => "Source Serif 4",
            Self::JetBrainsMono => "JetBrains Mono",
            Self::Silkscreen => "Silkscreen",
        }
    }

    pub fn font(self, size: f32, strong: bool) -> FontId {
        let family = match (self, strong) {
            (Self::Monocraft, false) => "Monocraft",
            (Self::Monocraft, true) => "Monocraft-Bold",
            (Self::SourceSerif, false) => "SourceSerif4-Regular",
            (Self::SourceSerif, true) => "SourceSerif4-Bold",
            (Self::Inter, false) => return body(size),
            (Self::Inter, true) => return bold(size),
            (Self::JetBrainsMono, false) => return mono(size),
            (Self::JetBrainsMono, true) => return mono_bold(size),
            (Self::Silkscreen, false) => return pixel(size),
            (Self::Silkscreen, true) => return pixel_bold(size),
        };
        FontId::new(size, FontFamily::Name(family.into()))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemeKind {
    #[default]
    Ember,
    Molten,
    Crimson,
    Tide,
    Orchid,
    Jade,
    Sakura,
    Paper,
    Frost,
}

impl ThemeKind {
    pub const ALL: [Self; 9] = [
        Self::Ember,
        Self::Molten,
        Self::Crimson,
        Self::Tide,
        Self::Orchid,
        Self::Jade,
        Self::Sakura,
        Self::Paper,
        Self::Frost,
    ];

    pub fn label(self) -> &'static str {
        self.palette().name
    }

    pub fn palette(self) -> &'static Palette {
        match self {
            Self::Ember => &EMBER,
            Self::Molten => &MOLTEN,
            Self::Crimson => &CRIMSON,
            Self::Tide => &TIDE,
            Self::Orchid => &ORCHID,
            Self::Jade => &JADE,
            Self::Sakura => &SAKURA,
            Self::Paper => &PAPER,
            Self::Frost => &FROST,
        }
    }
}

/// Every colour the interface uses. Views take colours from here and nowhere
/// else, so a palette swap recolours the whole window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub name: &'static str,
    /// Window backdrop.
    pub bg: Color32,
    /// The faint pixel grain over panels.
    pub bg_grain: Color32,
    pub panel_lo: Color32,
    pub panel: Color32,
    pub panel_hi: Color32,
    pub header: Color32,
    pub ember: Color32,
    pub flame: Color32,
    pub gold: Color32,
    pub crimson: Color32,
    pub blood: Color32,
    pub text: Color32,
    pub text_dim: Color32,
    pub text_faint: Color32,
    pub border: Color32,
    pub border_hot: Color32,
    pub selection: Color32,
    pub code_bg: Color32,
    pub active_bg: Color32,
}

pub const EMBER: Palette = Palette {
    name: "Ember",
    bg: Color32::from_rgb(0x05, 0x03, 0x02),
    bg_grain: Color32::from_rgb(0x24, 0x0f, 0x08),
    panel_lo: Color32::from_rgb(0x07, 0x04, 0x03),
    panel: Color32::from_rgb(0x0c, 0x08, 0x06),
    panel_hi: Color32::from_rgb(0x17, 0x0d, 0x09),
    header: Color32::from_rgb(0x11, 0x0a, 0x07),
    ember: Color32::from_rgb(0xff, 0x4a, 0x12),
    flame: Color32::from_rgb(0xff, 0x7e, 0x1c),
    gold: Color32::from_rgb(0xff, 0xb8, 0x5c),
    crimson: Color32::from_rgb(0xd9, 0x24, 0x0b),
    blood: Color32::from_rgb(0x70, 0x0d, 0x04),
    text: Color32::from_rgb(0xf4, 0xdc, 0xcb),
    text_dim: Color32::from_rgb(0xba, 0x8f, 0x7a),
    text_faint: Color32::from_rgb(0x7d, 0x5a, 0x4a),
    border: Color32::from_rgb(0x3e, 0x1c, 0x11),
    border_hot: Color32::from_rgb(0xff, 0x5a, 0x1c),
    selection: Color32::from_rgb(0x4d, 0x17, 0x0b),
    code_bg: Color32::from_rgb(0x14, 0x0c, 0x09),
    active_bg: Color32::from_rgb(0x8a, 0x22, 0x0b),
};

pub const MOLTEN: Palette = Palette {
    name: "Molten",
    bg: Color32::from_rgb(0x06, 0x03, 0x01),
    bg_grain: Color32::from_rgb(0x2e, 0x15, 0x06),
    panel_lo: Color32::from_rgb(0x08, 0x04, 0x02),
    panel: Color32::from_rgb(0x10, 0x09, 0x05),
    panel_hi: Color32::from_rgb(0x1d, 0x10, 0x08),
    header: Color32::from_rgb(0x15, 0x0b, 0x05),
    ember: Color32::from_rgb(0xff, 0x62, 0x0a),
    flame: Color32::from_rgb(0xff, 0x92, 0x1f),
    gold: Color32::from_rgb(0xff, 0xc9, 0x6b),
    crimson: Color32::from_rgb(0xe2, 0x3a, 0x08),
    blood: Color32::from_rgb(0x7d, 0x16, 0x04),
    text: Color32::from_rgb(0xfb, 0xe6, 0xd2),
    text_dim: Color32::from_rgb(0xc4, 0x98, 0x78),
    text_faint: Color32::from_rgb(0x86, 0x60, 0x49),
    border: Color32::from_rgb(0x4b, 0x24, 0x10),
    border_hot: Color32::from_rgb(0xff, 0x76, 0x18),
    selection: Color32::from_rgb(0x5a, 0x20, 0x09),
    code_bg: Color32::from_rgb(0x18, 0x0d, 0x07),
    active_bg: Color32::from_rgb(0x9c, 0x2e, 0x08),
};

pub const CRIMSON: Palette = Palette {
    name: "Crimson",
    bg: Color32::from_rgb(0x05, 0x02, 0x02),
    bg_grain: Color32::from_rgb(0x26, 0x0a, 0x09),
    panel_lo: Color32::from_rgb(0x08, 0x03, 0x03),
    panel: Color32::from_rgb(0x0e, 0x06, 0x06),
    panel_hi: Color32::from_rgb(0x19, 0x0a, 0x09),
    header: Color32::from_rgb(0x13, 0x07, 0x06),
    ember: Color32::from_rgb(0xf2, 0x2e, 0x14),
    flame: Color32::from_rgb(0xff, 0x5a, 0x24),
    gold: Color32::from_rgb(0xff, 0xa0, 0x6a),
    crimson: Color32::from_rgb(0xc8, 0x14, 0x14),
    blood: Color32::from_rgb(0x66, 0x08, 0x08),
    text: Color32::from_rgb(0xf6, 0xd8, 0xd2),
    text_dim: Color32::from_rgb(0xbc, 0x8a, 0x84),
    text_faint: Color32::from_rgb(0x7e, 0x55, 0x52),
    border: Color32::from_rgb(0x42, 0x18, 0x16),
    border_hot: Color32::from_rgb(0xff, 0x3c, 0x2a),
    selection: Color32::from_rgb(0x50, 0x12, 0x12),
    code_bg: Color32::from_rgb(0x15, 0x09, 0x09),
    active_bg: Color32::from_rgb(0x86, 0x18, 0x16),
};

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

pub const TIDE: Palette = Palette {
    name: "Tide",
    bg: rgb(0x040d1b),
    bg_grain: rgb(0x112942),
    panel_lo: rgb(0x061324),
    panel: rgb(0x09182d),
    panel_hi: rgb(0x122944),
    header: rgb(0x0a1f39),
    ember: rgb(0x4da9ff),
    flame: rgb(0x65d7ff),
    gold: rgb(0xb0eeff),
    crimson: rgb(0xff7086),
    blood: rgb(0x123f7c),
    text: rgb(0xe5f3ff),
    text_dim: rgb(0xa4c3df),
    text_faint: rgb(0x749abf),
    border: rgb(0x234568),
    border_hot: rgb(0x53cfff),
    selection: rgb(0x153f67),
    code_bg: rgb(0x0b213c),
    active_bg: rgb(0x195181),
};

pub const ORCHID: Palette = Palette {
    name: "Orchid",
    bg: rgb(0x10091c),
    bg_grain: rgb(0x321841),
    panel_lo: rgb(0x150b22),
    panel: rgb(0x190f29),
    panel_hi: rgb(0x29183f),
    header: rgb(0x201231),
    ember: rgb(0xb489ff),
    flame: rgb(0xd49eff),
    gold: rgb(0xfac6ff),
    crimson: rgb(0xff698e),
    blood: rgb(0x512583),
    text: rgb(0xf4eaff),
    text_dim: rgb(0xcbb2e7),
    text_faint: rgb(0x9d7ec0),
    border: rgb(0x432863),
    border_hot: rgb(0xc492ff),
    selection: rgb(0x483169),
    code_bg: rgb(0x231537),
    active_bg: rgb(0x55357c),
};

pub const JADE: Palette = Palette {
    name: "Jade",
    bg: rgb(0x031512),
    bg_grain: rgb(0x103830),
    panel_lo: rgb(0x051b17),
    panel: rgb(0x081f1c),
    panel_hi: rgb(0x0d332d),
    header: rgb(0x092922),
    ember: rgb(0x40e2a3),
    flame: rgb(0x74f5c4),
    gold: rgb(0xd4faa3),
    crimson: rgb(0xff8474),
    blood: rgb(0x096148),
    text: rgb(0xe2fff3),
    text_dim: rgb(0xa1d5c1),
    text_faint: rgb(0x6fa698),
    border: rgb(0x1b5145),
    border_hot: rgb(0x69e9bb),
    selection: rgb(0x164f41),
    code_bg: rgb(0x0d2c27),
    active_bg: rgb(0x115a48),
};

pub const SAKURA: Palette = Palette {
    name: "Sakura",
    bg: rgb(0x1a0a14),
    bg_grain: rgb(0x402034),
    panel_lo: rgb(0x210e19),
    panel: rgb(0x28101e),
    panel_hi: rgb(0x3b1c31),
    header: rgb(0x2c1323),
    ember: rgb(0xff76ae),
    flame: rgb(0xffa3c9),
    gold: rgb(0xffd3a8),
    crimson: rgb(0xff637a),
    blood: rgb(0x762750),
    text: rgb(0xffeaf4),
    text_dim: rgb(0xe8b2cb),
    text_faint: rgb(0xbd829d),
    border: rgb(0x60334b),
    border_hot: rgb(0xff8ab7),
    selection: rgb(0x672542),
    code_bg: rgb(0x36182b),
    active_bg: rgb(0x7a3258),
};

pub const PAPER: Palette = Palette {
    name: "Paper",
    bg: rgb(0xfff9ed),
    bg_grain: rgb(0xeee4cd),
    panel_lo: rgb(0xf9f1dc),
    panel: rgb(0xf8efd9),
    panel_hi: rgb(0xf2e4ca),
    header: rgb(0xf6e9cd),
    ember: rgb(0xa53b13),
    flame: rgb(0x97400b),
    gold: rgb(0x773114),
    crimson: rgb(0xb42d24),
    blood: rgb(0xe4aa83),
    text: rgb(0x32231a),
    text_dim: rgb(0x634937),
    text_faint: rgb(0x805f49),
    border: rgb(0xd3b898),
    border_hot: rgb(0xa64114),
    selection: rgb(0xf5d6ae),
    code_bg: rgb(0xf6ead4),
    active_bg: rgb(0xeec397),
};

pub const FROST: Palette = Palette {
    name: "Frost",
    bg: rgb(0xf6fbff),
    bg_grain: rgb(0xdeeaf6),
    panel_lo: rgb(0xedf5fc),
    panel: rgb(0xeaf3fb),
    panel_hi: rgb(0xdceafa),
    header: rgb(0xe3edfa),
    ember: rgb(0x1756b9),
    flame: rgb(0x005c91),
    gold: rgb(0x193d79),
    crimson: rgb(0xb82851),
    blood: rgb(0xa1bee7),
    text: rgb(0x132545),
    text_dim: rgb(0x354e73),
    text_faint: rgb(0x536b89),
    border: rgb(0xb9cee3),
    border_hot: rgb(0x205cbb),
    selection: rgb(0xc6ddfa),
    code_bg: rgb(0xe1eefb),
    active_bg: rgb(0xb8d3f6),
};

// ---------------------------------------------------------------------------
// Fonts
// ---------------------------------------------------------------------------

/// Silkscreen (OFL 1.1) is the pixel display face; every size is a whole
/// multiple of the 8px design grid in spirit.
pub fn pixel(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(PIXEL_FAMILY.into()))
}

pub fn pixel_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(PIXEL_BOLD_FAMILY.into()))
}

/// Proportional body text: Inter (OFL 1.1), egui's emoji faces as fallback.
pub fn body(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

/// Semi-bold proportional text, for strong inline runs and bold UI.
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD_FAMILY.into()))
}

/// Monospace text: JetBrains Mono NL (OFL 1.1).
pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

pub fn mono_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(MONO_BOLD_FAMILY.into()))
}

fn family_with(front: &[&str], rest: &[String]) -> Vec<String> {
    let mut out: Vec<String> = front.iter().map(|s| (*s).to_owned()).collect();
    out.extend(rest.iter().cloned());
    out
}

pub fn install_fonts(ctx: &Context) {
    let mut defs = FontDefinitions::default();
    for (name, bytes) in [
        ("silkscreen", SILK_REGULAR),
        ("silkscreen-bold", SILK_BOLD),
        ("Inter-Regular", INTER_REGULAR),
        ("Inter-SemiBold", INTER_SEMIBOLD),
        ("JetBrainsMonoNL-Regular", JETBRAINS_REGULAR),
        ("JetBrainsMonoNL-Bold", JETBRAINS_BOLD),
    ] {
        defs.font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    }

    let proportional = defs
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let monospace = defs
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();

    for (name, bytes) in [
        ("Monocraft", &include_bytes!("../assets/Monocraft.ttf")[..]),
        ("Monocraft-Bold", &include_bytes!("../assets/Monocraft-Bold.ttf")[..]),
        ("SourceSerif4-Regular", &include_bytes!("../assets/SourceSerif4-Regular.ttf")[..]),
        ("SourceSerif4-Bold", &include_bytes!("../assets/SourceSerif4-Bold.ttf")[..]),
    ] {
        defs.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
        defs.families.insert(FontFamily::Name(name.into()), family_with(&[name, "Inter-Regular"], &proportional));
    }
    defs.families.insert(
        FontFamily::Proportional,
        family_with(&["Inter-Regular"], &proportional),
    );
    defs.families.insert(
        FontFamily::Monospace,
        family_with(&["JetBrainsMonoNL-Regular"], &monospace),
    );
    defs.families.insert(
        FontFamily::Name(BOLD_FAMILY.into()),
        family_with(&["Inter-SemiBold", "Inter-Regular"], &proportional),
    );
    defs.families.insert(
        FontFamily::Name(MONO_BOLD_FAMILY.into()),
        family_with(
            &["JetBrainsMonoNL-Bold", "JetBrainsMonoNL-Regular"],
            &monospace,
        ),
    );
    defs.families.insert(
        FontFamily::Name(PIXEL_FAMILY.into()),
        family_with(&["silkscreen"], &proportional),
    );
    defs.families.insert(
        FontFamily::Name(PIXEL_BOLD_FAMILY.into()),
        family_with(&["silkscreen-bold"], &proportional),
    );
    ctx.set_fonts(defs);
}

// ---------------------------------------------------------------------------
// Style
// ---------------------------------------------------------------------------

fn widget_visual(
    bg_fill: Color32,
    stroke: Stroke,
    fg: Stroke,
    expansion: f32,
) -> egui::style::WidgetVisuals {
    egui::style::WidgetVisuals {
        bg_fill,
        weak_bg_fill: bg_fill,
        bg_stroke: stroke,
        corner_radius: CornerRadius::ZERO,
        fg_stroke: fg,
        expansion,
    }
}

pub fn visuals(p: &Palette) -> Visuals {
    let mut v = if p.bg.r() > 128 { Visuals::light() } else { Visuals::dark() };

    v.override_text_color = None;
    v.weak_text_color = Some(p.text_dim);
    v.hyperlink_color = p.flame;
    v.faint_bg_color = p.panel_hi;
    v.extreme_bg_color = p.panel_lo;
    v.code.bg_color = p.code_bg;
    v.text_edit_bg_color = Some(p.panel_lo);
    v.warn_fg_color = p.gold;
    v.error_fg_color = p.crimson;

    v.panel_fill = p.bg;
    v.window_fill = p.panel;
    v.window_stroke = Stroke::new(1.0, p.border_hot);
    v.window_corner_radius = CornerRadius::ZERO;
    v.window_shadow = Shadow::NONE;
    v.window_highlight_topmost = false;
    v.menu_corner_radius = CornerRadius::ZERO;
    v.popup_shadow = Shadow::NONE;
    v.resize_corner_size = 10.0;

    v.selection.bg_fill = p.selection;
    v.selection.stroke = Stroke::new(1.0, p.ember);
    v.text_cursor.stroke = Stroke::new(2.0, p.ember);

    v.widgets.noninteractive = widget_visual(
        p.panel,
        Stroke::new(1.0, p.border),
        Stroke::new(1.0, p.text),
        0.0,
    );
    v.widgets.inactive = widget_visual(
        p.panel_hi,
        Stroke::new(1.0, p.border),
        Stroke::new(1.0, p.text_dim),
        0.0,
    );
    v.widgets.hovered = widget_visual(
        p.selection,
        Stroke::new(1.0, p.border_hot),
        Stroke::new(1.0, p.gold),
        0.0,
    );
    v.widgets.active = widget_visual(
        p.active_bg,
        Stroke::new(1.0, p.gold),
        Stroke::new(1.0, p.text),
        0.0,
    );
    v.widgets.open = widget_visual(
        p.selection,
        Stroke::new(1.0, p.border_hot),
        Stroke::new(1.0, p.gold),
        0.0,
    );

    v.indent_has_left_vline = false;
    v.collapsing_header_frame = false;
    v.button_frame = true;
    v
}

pub fn apply_style(ctx: &Context, p: &Palette, animations: bool) {
    ctx.set_theme(if p.bg.r() > 128 { egui::ThemePreference::Light } else { egui::ThemePreference::Dark });
    ctx.all_styles_mut(|style| apply(style, p, animations));
}

pub fn apply(style: &mut Style, p: &Palette, animations: bool) {
    style.text_styles = [
        (TextStyle::Small, body(11.0)),
        (TextStyle::Body, body(14.5)),
        (TextStyle::Button, pixel(12.0)),
        (TextStyle::Heading, pixel_bold(18.0)),
        (TextStyle::Monospace, mono(13.0)),
    ]
    .into();
    style.override_text_style = None;
    style.override_font_id = None;
    style.animation_time = if animations { 0.08 } else { 0.0 };

    let s = &mut style.spacing;
    s.item_spacing = vec2(6.0, 4.0);
    s.button_padding = vec2(8.0, 4.0);
    s.interact_size = vec2(22.0, 22.0);
    s.window_margin = Margin::same(10);
    s.menu_margin = Margin::same(6);
    s.indent = 16.0;
    s.combo_height = 260.0;
    s.text_edit_width = 220.0;
    s.tooltip_width = 420.0;
    s.scroll.floating = false;
    s.scroll.bar_width = 8.0;
    s.scroll.handle_min_length = 24.0;
    s.scroll.bar_inner_margin = 2.0;
    s.scroll.bar_outer_margin = 2.0;
    s.scroll.dormant_background_opacity = 0.25;
    s.scroll.interact_background_opacity = 0.45;
    s.scroll.active_background_opacity = 0.65;

    style.visuals = visuals(p);
}
