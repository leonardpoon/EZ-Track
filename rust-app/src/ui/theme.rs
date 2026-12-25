//! Colours from the handoff's tokens.json, fonts and text sizes.

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, RichText, Stroke,
    TextStyle,
};

pub struct Palette {
    pub page: Color32,
    pub panel: Color32,
    pub inset: Color32,
    pub border: Color32,
    pub control: Color32,
    pub ink: Color32,
    pub muted: Color32,
    pub track: Color32,
    pub primary: Color32,
    pub on_primary: Color32,
    pub tint: Color32,
    pub met: Color32,
    pub met_text: Color32,
    pub under: Color32,
    pub under_text: Color32,
    pub threshold_text: Color32,
    pub bus: Color32,
    pub train: Color32,
    pub on_mode: Color32,
}

const fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// The light palette. The dark one and the toggle come with step 5.
pub const P: Palette = Palette {
    page: hex(0xf8fafc),
    panel: hex(0xffffff),
    inset: hex(0xf8fbff),
    border: hex(0xe6ebf0),
    control: hex(0x7f8b99),
    ink: hex(0x1f2937),
    muted: hex(0x617080),
    track: hex(0xedf1f5),
    primary: hex(0x2f6fed),
    on_primary: hex(0xffffff),
    tint: hex(0xf0f5ff),
    met: hex(0x22a06b),
    met_text: hex(0x14754d),
    under: hex(0xd64545),
    under_text: hex(0xb23232),
    threshold_text: hex(0x8f5908),
    bus: hex(0x117a8c),
    train: hex(0x6b55d8),
    on_mode: hex(0xffffff),
};

fn bold_family() -> FontFamily {
    FontFamily::Name("bold".into())
}

pub fn bold(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).family(bold_family()).size(size)
}

pub fn muted(text: impl Into<String>) -> RichText {
    RichText::new(text).color(P.muted)
}

pub fn apply(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    ctx.set_theme(egui::Theme::Light);
    ctx.all_styles_mut(|style| {
        let font = |size| FontId::new(size, FontFamily::Proportional);
        style.text_styles = [
            (TextStyle::Heading, FontId::new(25.0, bold_family())),
            (TextStyle::Body, font(14.0)),
            (TextStyle::Button, font(14.0)),
            (TextStyle::Small, font(12.0)),
            (TextStyle::Monospace, font(14.0)),
        ]
        .into();
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(10.0, 4.0);
        style.interaction.selectable_labels = false;

        let v = &mut style.visuals;
        v.override_text_color = Some(P.ink);
        v.panel_fill = P.page;
        v.window_fill = P.panel;
        v.window_stroke = Stroke::new(1.0, P.border);
        v.window_corner_radius = CornerRadius::same(12);
        v.menu_corner_radius = CornerRadius::same(6);
        v.hyperlink_color = P.primary;
        let shadow = egui::Shadow {
            offset: [0, 6],
            blur: 16,
            spread: 0,
            color: Color32::from_rgba_unmultiplied(23, 32, 42, 40),
        };
        v.popup_shadow = shadow;
        v.window_shadow = shadow;
        v.extreme_bg_color = P.panel;
        v.selection.bg_fill = P.primary.gamma_multiply(0.3);
        v.selection.stroke = Stroke::new(2.0, P.primary);
        let w = &mut v.widgets;
        for state in [
            &mut w.noninteractive,
            &mut w.inactive,
            &mut w.hovered,
            &mut w.active,
            &mut w.open,
        ] {
            state.corner_radius = CornerRadius::same(6);
            state.expansion = 0.0;
            state.bg_stroke = Stroke::new(1.0, P.control);
            state.bg_fill = P.panel;
            state.weak_bg_fill = P.panel;
            state.fg_stroke = Stroke::new(1.0, P.ink);
        }
        w.noninteractive.bg_stroke = Stroke::new(1.0, P.border);
        for state in [&mut w.hovered, &mut w.active, &mut w.open] {
            state.bg_stroke = Stroke::new(1.0, P.primary);
            state.weak_bg_fill = P.tint;
        }
    });
}

/// Comic Sans comes from Windows because it may not be shipped with the app.
fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let folder = std::env::var_os("WINDIR")
        .map_or("C:/Windows".into(), PathBuf::from)
        .join("Fonts");
    let mut bold = fonts.families[&FontFamily::Proportional].clone();
    for (name, file) in [("comic", "comic.ttf"), ("comic-bold", "comicbd.ttf")] {
        if let Ok(bytes) = std::fs::read(folder.join(file)) {
            fonts
                .font_data
                .insert(name.into(), Arc::new(FontData::from_owned(bytes)));
            if name == "comic" {
                let family = fonts.families.get_mut(&FontFamily::Proportional).unwrap();
                family.insert(0, name.into());
            } else {
                bold.insert(0, name.into());
            }
        }
    }
    fonts.families.insert(bold_family(), bold);
    fonts
}
