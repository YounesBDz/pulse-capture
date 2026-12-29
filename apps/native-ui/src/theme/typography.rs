//! Bundled typography: Inter (UI text) and Sora (headings & display numerals).

use std::sync::Arc;

use egui::{Color32, FontData, FontDefinitions, FontFamily, FontId, RichText};

/// Registers locally bundled **Inter** and **Sora** fonts into `egui`.
pub fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "Inter".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../../../assets/fonts/Inter.ttf"
        ))),
    );
    fonts.font_data.insert(
        "Sora".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../../../assets/fonts/Sora.ttf"
        ))),
    );

    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "Inter".to_owned());

    fonts.families.insert(
        FontFamily::Name("Sora".into()),
        vec!["Sora".to_owned(), "Inter".to_owned()],
    );

    ctx.set_fonts(fonts);
}

#[inline]
pub fn sora(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("Sora".into()))
}

#[inline]
pub fn h1(text: impl Into<String>, color: Color32) -> RichText {
    RichText::new(text).font(sora(22.0)).color(color)
}
