//! Colours from the handoff's tokens.json, fonts and text sizes.

use std::cell::Cell;
use std::ops::Deref;
use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::epaint::text::VariationCoords;
use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, RichText, Stroke,
    TextStyle,
};

use crate::settings::{Font, Settings};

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
    pub threshold: Color32,
    pub threshold_text: Color32,
    pub bus: Color32,
    pub train: Color32,
    pub on_mode: Color32,
    /// Daily spending, from none to the highest quarter.
    pub heat: [Color32; 5],
}

const fn hex(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

const LIGHT: Palette = Palette {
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
    threshold: hex(0xd88916),
    threshold_text: hex(0x8f5908),
    bus: hex(0x117a8c),
    train: hex(0x6b55d8),
    on_mode: hex(0xffffff),
    heat: [
        hex(0xedf1f5),
        hex(0xcfe3fc),
        hex(0x91bdf4),
        hex(0x4f8fe7),
        hex(0x2167bf),
    ],
};

const DARK: Palette = Palette {
    page: hex(0x11161d),
    panel: hex(0x1a212b),
    inset: hex(0x202a37),
    border: hex(0x2d3846),
    control: hex(0x6b7889),
    ink: hex(0xe8edf3),
    muted: hex(0x9aa8b8),
    track: hex(0x283341),
    primary: hex(0x6c9bff),
    on_primary: hex(0x0e1a2f),
    tint: hex(0x1d2b47),
    met: hex(0x3fc28a),
    met_text: hex(0x5fd3a0),
    under: hex(0xf07070),
    under_text: hex(0xff9494),
    threshold: hex(0xf0a93c),
    threshold_text: hex(0xf5bd66),
    bus: hex(0x4cc3d4),
    train: hex(0xa593ff),
    on_mode: hex(0x0f141c),
    heat: [
        hex(0x242e3b),
        hex(0x1f3a5f),
        hex(0x2c5a94),
        hex(0x4a85d6),
        hex(0x8abcff),
    ],
};

thread_local! {
    static IS_DARK: Cell<bool> = const { Cell::new(false) };
}

/// The palette in use. Write `P.ink` and it follows the light or dark choice.
pub struct Current;
pub static P: Current = Current;

impl Deref for Current {
    type Target = Palette;

    fn deref(&self) -> &Palette {
        if IS_DARK.get() { &DARK } else { &LIGHT }
    }
}

pub fn bold_family() -> FontFamily {
    FontFamily::Name("bold".into())
}

pub fn bold(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).family(bold_family()).size(size)
}

pub fn muted(text: impl Into<String>) -> RichText {
    RichText::new(text).color(P.muted)
}

/// Call again whenever the settings change.
pub fn apply(ctx: &egui::Context, settings: &Settings) {
    IS_DARK.set(settings.dark);
    ctx.set_fonts(fonts(settings.font));
    let theme = if settings.dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    };
    ctx.set_theme(theme);
    // Both of egui's styles, so a system theme change cannot bring back its own.
    ctx.all_styles_mut(|style| {
        style.visuals = if settings.dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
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

macro_rules! bundled {
    ($file:literal) => {
        include_bytes!(concat!("../../assets/fonts/", $file)).as_slice()
    };
}

/// (file, weight) pairs for normal and bold. The licences are in assets/fonts.
fn faces(font: Font) -> [(&'static [u8], Option<f32>); 2] {
    let one_file = |bytes| [(bytes, Some(400.0)), (bytes, Some(700.0))];
    match font {
        // Stands in for Comic Sans, which may not be shipped with the app.
        Font::Comic => [
            (bundled!("ComicNeue-Regular.ttf"), None),
            (bundled!("ComicNeue-Bold.ttf"), None),
        ],
        Font::Apple => one_file(bundled!("Inter.ttf")),
        Font::Google => one_file(bundled!("GoogleSans.ttf")),
        Font::Roboto => one_file(bundled!("Roboto.ttf")),
        Font::Meta => one_file(bundled!("Figtree.ttf")),
        Font::OpenAi => one_file(bundled!("InstrumentSans.ttf")),
        Font::Claude => one_file(bundled!("SourceSerif4.ttf")),
    }
}

/// Windows' own copy of Comic Sans, or on a Mac, Apple's system font.
fn from_system(font: Font) -> Option<[FontData; 2]> {
    let read = |path: PathBuf| std::fs::read(path).ok().map(FontData::from_owned);
    if font == Font::Comic && cfg!(windows) {
        let windows = std::env::var_os("WINDIR").map_or("C:/Windows".into(), PathBuf::from);
        let folder = windows.join("Fonts");
        return Some([
            read(folder.join("comic.ttf"))?,
            read(folder.join("comicbd.ttf"))?,
        ]);
    }
    if font == Font::Apple && cfg!(target_os = "macos") {
        let load = || read("/System/Library/Fonts/SFNS.ttf".into());
        return Some([weighted(load()?, 400.0), weighted(load()?, 700.0)]);
    }
    None
}

fn weighted(mut data: FontData, weight: f32) -> FontData {
    data.tweak.coords = VariationCoords::new([(b"wght", weight)]);
    data
}

fn fonts(font: Font) -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    let faces = from_system(font).unwrap_or_else(|| {
        faces(font).map(|(bytes, weight)| {
            let data = FontData::from_static(bytes);
            match weight {
                Some(weight) => weighted(data, weight),
                None => data,
            }
        })
    });
    let families = [
        ("normal", FontFamily::Proportional),
        ("bold", bold_family()),
    ];
    for ((name, family), data) in families.into_iter().zip(faces) {
        fonts.font_data.insert(name.into(), Arc::new(data));
        let mut list = vec![name.to_string()];
        list.extend(fallback.iter().cloned());
        fonts.families.insert(family, list);
    }
    fonts
}
