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

/// The three ember variants. All keep the black / red / orange family.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemeKind {
    #[default]
    Ember,
    Molten,
    Crimson,
}

impl ThemeKind {
    pub const ALL: [ThemeKind; 3] = [ThemeKind::Ember, ThemeKind::Molten, ThemeKind::Crimson];

    pub fn label(self) -> &'static str {
        match self {
            ThemeKind::Ember => "Ember",
            ThemeKind::Molten => "Molten",
            ThemeKind::Crimson => "Crimson",
        }
    }

    pub fn palette(self) -> &'static Palette {
        match self {
            ThemeKind::Ember => &EMBER,
            ThemeKind::Molten => &MOLTEN,
            ThemeKind::Crimson => &CRIMSON,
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
    let mut v = Visuals::dark();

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
    ctx.set_theme(egui::ThemePreference::Dark);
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
