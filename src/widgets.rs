//! Small building blocks for the ember interface: pixel buttons, icon
//! buttons, toggles, section headers, cards and key hints.

use egui::{
    Align2, Color32, CornerRadius, FontId, Frame, Key, KeyboardShortcut, Margin, Modifiers, Rect,
    Response, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};

use crate::dither::{self, Icon, Textures};
use crate::theme::{self, Palette};

pub fn px(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text.into())
        .font(theme::pixel(size))
        .color(color)
}

pub fn pxb(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text.into())
        .font(theme::pixel_bold(size))
        .color(color)
}

pub fn body(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text.into())
        .font(theme::body(size))
        .color(color)
}

pub fn mono(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text.into())
        .font(theme::mono(size))
        .color(color)
}

pub fn card_frame(p: &Palette) -> Frame {
    Frame::NONE
        .fill(p.panel)
        .stroke(Stroke::new(1.0, p.border))
        .inner_margin(Margin::same(10))
        .corner_radius(CornerRadius::ZERO)
}

pub fn modal_frame(p: &Palette) -> Frame {
    Frame::NONE
        .fill(p.panel)
        .stroke(Stroke::new(1.0, p.border_hot))
        .inner_margin(Margin::same(14))
        .corner_radius(CornerRadius::ZERO)
}

pub fn inner_card(p: &Palette) -> Frame {
    Frame::NONE
        .fill(p.panel_hi)
        .stroke(Stroke::new(1.0, p.border))
        .inner_margin(Margin::same(8))
        .corner_radius(CornerRadius::ZERO)
}

/// Fill `rect` with the panel colour and the dithered grain.
pub fn panel_background(ui: &Ui, rect: Rect, p: &Palette, textures: Option<&Textures>) {
    ui.painter().rect_filled(rect, CornerRadius::ZERO, p.panel);
    if let Some(tex) = textures {
        tex.paint_grain(ui.painter(), rect, p, 2.0);
    }
}

pub fn icon_button(
    ui: &mut Ui,
    p: &Palette,
    icon: Icon,
    size: f32,
    active: bool,
    tooltip: &str,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size + 8.0), Sense::click());
    let hovered = resp.hovered();
    if active || hovered {
        let fill = if active { p.selection } else { p.panel_hi };
        ui.painter().rect_filled(rect, CornerRadius::ZERO, fill);
        ui.painter().rect_stroke(
            rect,
            CornerRadius::ZERO,
            Stroke::new(1.0, if active { p.ember } else { p.border }),
            StrokeKind::Inside,
        );
    }
    let color = if active || hovered { p.gold } else { p.text_dim };
    dither::paint_icon(ui.painter(), rect.shrink(4.0), icon, color);
    if tooltip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tooltip)
    }
}

pub fn ribbon_button(
    ui: &mut Ui,
    p: &Palette,
    icon: Icon,
    active: bool,
    tooltip: &str,
) -> Response {
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 34.0), Sense::click());
    let hovered = resp.hovered();
    if active {
        ui.painter().rect_filled(rect, CornerRadius::ZERO, p.selection);
        ui.painter().rect_filled(
            Rect::from_min_size(rect.left_top(), vec2(3.0, rect.height())),
            CornerRadius::ZERO,
            p.ember,
        );
    } else if hovered {
        ui.painter().rect_filled(rect, CornerRadius::ZERO, p.panel_hi);
    }
    let color = if active || hovered { p.gold } else { p.text_dim };
    let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(20.0));
    dither::paint_icon(ui.painter(), icon_rect, icon, color);
    if active {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::ZERO,
            Stroke::new(1.0, p.ember),
            StrokeKind::Inside,
        );
    }
    if tooltip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tooltip)
    }
}

/// A button whose colours follow the palette passed in (for use outside the
/// globally styled style, e.g. inside dialogs).
pub fn button(ui: &mut Ui, p: &Palette, label: &str, primary: bool) -> Response {
    let text_color = if primary { p.bg } else { p.text };
    let text = RichText::new(label).font(theme::pixel(11.0)).color(text_color);
    let fill = if primary { p.ember } else { p.panel_hi };
    let stroke_color = if primary { p.gold } else { p.border };
    ui.add(
        egui::Button::new(text)
            .fill(fill)
            .stroke(Stroke::new(1.0, stroke_color))
            .corner_radius(CornerRadius::ZERO)
            .min_size(vec2(0.0, 24.0)),
    )
}

pub fn toggle(ui: &mut Ui, p: &Palette, value: &mut bool, label: &str) -> Response {
    let text_width = ui
        .fonts_mut(|f| f.layout_no_wrap(label.to_owned(), theme::body(13.0), p.text).size().x);
    let (rect, mut resp) =
        ui.allocate_exact_size(vec2(22.0 + text_width, 20.0), Sense::click());
    let box_rect = Rect::from_min_size(pos2(rect.left(), rect.center().y - 7.0), vec2(14.0, 14.0));
    let painter = ui.painter();
    painter.rect_filled(
        box_rect,
        CornerRadius::ZERO,
        if *value { p.ember } else { p.panel_lo },
    );
    painter.rect_stroke(
        box_rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, if resp.hovered() { p.border_hot } else { p.border }),
        StrokeKind::Inside,
    );
    if *value {
        dither::paint_icon(painter, box_rect.shrink(1.0), Icon::Check, p.bg);
    }
    painter.text(
        pos2(box_rect.right() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        theme::body(13.0),
        p.text,
    );
    if resp.clicked() {
        *value = !*value;
        resp.mark_changed();
    }
    resp
}

pub fn section_header(
    ui: &mut Ui,
    p: &Palette,
    icon: Icon,
    title: &str,
    right: Option<&str>,
    collapsed: Option<&mut bool>,
) -> Response {
    let width = ui.available_width();
    let (rect, mut resp) = ui.allocate_exact_size(vec2(width, 26.0), Sense::click());
    let hovered = resp.hovered();
    ui.painter().rect_filled(
        rect,
        CornerRadius::ZERO,
        if hovered { p.panel_hi } else { p.header },
    );
    ui.painter().line_segment(
        [rect.left_bottom(), rect.right_bottom()],
        Stroke::new(1.0, p.border),
    );
    dither::paint_icon(
        ui.painter(),
        Rect::from_min_size(pos2(rect.left() + 6.0, rect.top() + 5.0), Vec2::splat(16.0)),
        icon,
        p.ember,
    );
    let mut text_x = rect.left() + 28.0;
    if let Some(collapsed) = collapsed {
        let chev = if *collapsed { Icon::ChevronRight } else { Icon::ChevronDown };
        dither::paint_icon(
            ui.painter(),
            Rect::from_min_size(pos2(rect.left() + 22.0, rect.top() + 6.0), Vec2::splat(14.0)),
            chev,
            p.text_dim,
        );
        text_x = rect.left() + 40.0;
        if resp.clicked() {
            *collapsed = !*collapsed;
            resp.mark_changed();
        }
    }
    ui.painter().text(
        pos2(text_x, rect.center().y),
        Align2::LEFT_CENTER,
        title,
        theme::pixel(11.0),
        if hovered { p.gold } else { p.text },
    );
    if let Some(right) = right {
        ui.painter().text(
            pos2(rect.right() - 8.0, rect.center().y),
            Align2::RIGHT_CENTER,
            right,
            theme::body(11.0),
            p.text_faint,
        );
    }
    resp
}

pub fn badge(ui: &mut Ui, p: &Palette, text: &str, color: Color32) {
    let width = ui
        .fonts_mut(|f| f.layout_no_wrap(text.to_owned(), theme::pixel(9.0), color).size().x);
    let (rect, _) = ui.allocate_exact_size(vec2(width + 10.0, 16.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::ZERO, p.panel_hi);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, p.border),
        StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        theme::pixel(9.0),
        color,
    );
}

pub fn key_hint(sc: &KeyboardShortcut) -> String {
    format_shortcut(sc.modifiers, sc.logical_key)
}

pub fn format_shortcut(mods: Modifiers, key: Key) -> String {
    let mut parts: Vec<String> = Vec::new();
    if mods.command {
        parts.push("Ctrl".to_owned());
    }
    if mods.shift {
        parts.push("Shift".to_owned());
    }
    if mods.alt {
        parts.push("Alt".to_owned());
    }
    let key_name = match key {
        Key::ArrowUp => "↑".to_owned(),
        Key::ArrowDown => "↓".to_owned(),
        Key::ArrowLeft => "←".to_owned(),
        Key::ArrowRight => "→".to_owned(),
        Key::Enter => "Enter".to_owned(),
        Key::Escape => "Esc".to_owned(),
        Key::Tab => "Tab".to_owned(),
        Key::Backspace => "Backspace".to_owned(),
        Key::Delete => "Del".to_owned(),
        Key::Slash => "/".to_owned(),
        Key::Backslash => "\\".to_owned(),
        Key::Comma => ",".to_owned(),
        Key::Period => ".".to_owned(),
        Key::Equals => "=".to_owned(),
        Key::Minus => "-".to_owned(),
        Key::OpenBracket => "[".to_owned(),
        Key::CloseBracket => "]".to_owned(),
        other => format!("{other:?}"),
    };
    parts.push(key_name);
    parts.join("+")
}

pub fn keycap(ui: &mut Ui, p: &Palette, text: &str) {
    let width = ui
        .fonts_mut(|f| f.layout_no_wrap(text.to_owned(), theme::pixel(9.0), p.text_dim).size().x);
    let (rect, _) = ui.allocate_exact_size(vec2(width + 10.0, 17.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::ZERO, p.panel_lo);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, p.border),
        StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        theme::pixel(9.0),
        p.text_dim,
    );
}

/// A dither-decorated input row used in settings and dialogs.
pub fn text_input(ui: &mut Ui, p: &Palette, value: &mut String, hint: &str, width: f32) -> Response {
    ui.add(
        egui::TextEdit::singleline(value)
            .hint_text(RichText::new(hint).color(p.text_faint))
            .desired_width(width)
            .font(theme::body(13.0))
            .text_color(p.text)
            .background_color(p.panel_lo)
            .margin(Margin::symmetric(8, 5)),
    )
}

pub fn vspace(ui: &mut Ui, height: f32) {
    ui.add_space(height);
}

pub fn hairline(ui: &mut Ui, p: &Palette) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::ZERO, p.border);
}

/// Draw the little ruby logo + wordmark in a header row.
pub fn brand(ui: &mut Ui, p: &Palette, textures: &Textures, height: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    textures.paint_logo(
        ui.painter(),
        Rect::from_min_size(pos2(rect.left(), rect.top()), Vec2::splat(height - 6.0)),
    );
    ui.painter().text(
        pos2(rect.left() + height + 2.0, rect.center().y),
        Align2::LEFT_CENTER,
        "RUBY NOTES",
        theme::pixel_bold(14.0),
        p.gold,
    );
    resp
}

#[allow(dead_code)]
pub fn font(family: FontId) -> FontId {
    family
}

/// Alias used in a few places where the label text is owned.
pub fn pixel_if(size: f32, color: Color32, text: &str) -> RichText {
    px(text, size, color)
}
