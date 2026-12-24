//! Colours, fonts and small widgets, following the Polyview design.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Response,
    RichText, Stroke, Ui,
};

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

pub const ORANGE: Color32 = rgb(0xE87A24);
pub const ON_ORANGE: Color32 = rgb(0x512300);
pub const PRIMARY: Color32 = rgb(0xFFB689);
pub const SURFACE: Color32 = rgb(0x131315);
pub const CARD: Color32 = rgb(0x1B1B1D);
pub const CHIP: Color32 = rgb(0x1F1F21);
pub const CHIP_HIGH: Color32 = rgb(0x2A2A2C);
pub const TRACK: Color32 = rgb(0x353437);
pub const TEXT: Color32 = rgb(0xE5E1E4);
pub const MUTED: Color32 = rgb(0xDDC1B1);
pub const OUTLINE: Color32 = rgb(0x564337);
pub const SUCCESS: Color32 = rgb(0x4ADE80);
pub const TERTIARY: Color32 = rgb(0x85CFFF);

pub fn body(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}
pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}
pub fn icon(glyph: char, size: f32) -> RichText {
    RichText::new(glyph).font(FontId::new(size, FontFamily::Name("icons".into())))
}

pub const ICON_BRAND: char = '\u{e9fe}';
pub const ICON_OPEN: char = '\u{e2c8}';
pub const ICON_FIT: char = '\u{ea10}';
pub const ICON_PANEL: char = '\u{f114}';
pub const ICON_SUN: char = '\u{e430}';
pub const ICON_CLOUD: char = '\u{e2bd}';
pub const ICON_FLARE: char = '\u{e3e4}';
pub const ICON_DOWNLOAD: char = '\u{e2c4}';
pub const ICON_CAMERA: char = '\u{e3b0}';
pub const ICON_LOGS: char = '\u{e873}';
pub const ICON_WEB: char = '\u{e80b}';
pub const ICON_PLAY: char = '\u{e037}';
pub const ICON_PAUSE: char = '\u{e034}';

pub fn apply(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    let mut add = |name: &str, data: &'static [u8], family: FontFamily| {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(data)));
        let list = fonts
            .families
            .entry(family)
            .or_insert_with(|| fallback.clone());
        list.insert(0, name.to_owned());
    };
    add("jakarta", include_bytes!("../assets/jakarta-regular.ttf"), FontFamily::Proportional);
    add("jakarta-bold", include_bytes!("../assets/jakarta-semibold.ttf"), FontFamily::Name("bold".into()));
    add("spline", include_bytes!("../assets/spline-mono.ttf"), FontFamily::Monospace);
    add("icons", include_bytes!("../assets/icons.ttf"), FontFamily::Name("icons".into()));
    ctx.set_fonts(fonts);

    ctx.set_theme(egui::Theme::Dark);
    let mut v = egui::Visuals::dark();
    v.panel_fill = CARD;
    v.window_fill = CARD;
    v.extreme_bg_color = TRACK;
    v.override_text_color = None;
    v.selection.bg_fill = ORANGE;
    v.selection.stroke = Stroke::new(1.0, TEXT);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, OUTLINE);
    for (w, fill, line) in [
        (&mut v.widgets.inactive, CHIP_HIGH, OUTLINE),
        (&mut v.widgets.hovered, TRACK, PRIMARY),
        (&mut v.widgets.active, ORANGE, PRIMARY),
    ] {
        w.weak_bg_fill = fill;
        w.bg_fill = fill;
        w.bg_stroke = Stroke::new(1.0, line);
        w.fg_stroke = Stroke::new(1.0, TEXT);
        w.corner_radius = CornerRadius::same(6);
    }
    ctx.set_visuals(v);
    ctx.all_styles_mut(|s| {
        s.spacing.button_padding = egui::vec2(10.0, 5.0);
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.interaction.selectable_labels = false;
    });
}

/// The floating cards over the viewport.
pub fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, OUTLINE))
        .corner_radius(12)
        .inner_margin(8)
}

/// A small upper-case button, filled orange when selected.
pub fn chip(ui: &mut Ui, label: &str, selected: bool) -> Response {
    let (fill, text, line) = if selected {
        (ORANGE, ON_ORANGE, PRIMARY)
    } else {
        (CHIP_HIGH, TEXT, OUTLINE)
    };
    ui.add(
        egui::Button::new(RichText::new(label.to_uppercase()).font(mono(12.0)).color(text))
            .fill(fill)
            .stroke(Stroke::new(1.0, line)),
    )
}

/// A label with an on/off switch on the right.
pub fn switch(ui: &mut Ui, label: &str, on: &mut bool) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).font(body(13.0)));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let (rect, mut response) =
                ui.allocate_exact_size(egui::vec2(36.0, 20.0), egui::Sense::click());
            if response.clicked() {
                *on = !*on;
                response.mark_changed();
            }
            let (track, knob, x) = if *on {
                (ORANGE, ON_ORANGE, rect.right() - 10.0)
            } else {
                (TRACK, MUTED, rect.left() + 10.0)
            };
            ui.painter().rect_filled(rect, 10.0, track);
            ui.painter()
                .circle_filled(egui::pos2(x, rect.center().y), 7.0, knob);
        });
    });
}

/// Orange upper-case heading for an inspector section.
pub fn heading(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text.to_uppercase()).font(mono(12.0)).color(PRIMARY));
}
