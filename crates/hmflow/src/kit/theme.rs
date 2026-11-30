//! Tema egui construido desde los tokens Meridian.

use eframe::egui;

use super::tokens::{self, Tokens};

pub(crate) fn install(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    let inter = |name: &str, bytes: &'static [u8]| {
        (name.to_string(), egui::FontData::from_static(bytes).into())
    };
    fonts.font_data.insert(
        "inter".into(),
        inter(
            "inter",
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../docs/superpowers/specs/2026-11-12-rediseno-interfaz/fuentes-e1/inter/Inter-Regular.ttf"
            )),
        )
        .1,
    );
    fonts.font_data.insert(
        "inter_medium".into(),
        inter(
            "inter_medium",
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../docs/superpowers/specs/2026-11-12-rediseno-interfaz/fuentes-e1/inter/Inter-Medium.ttf"
            )),
        )
        .1,
    );
    fonts.font_data.insert(
        "inter_semibold".into(),
        inter(
            "inter_semibold",
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../docs/superpowers/specs/2026-11-12-rediseno-interfaz/fuentes-e1/inter/Inter-SemiBold.ttf"
            )),
        )
        .1,
    );
    fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default()
        .insert(0, "inter".into());
    fonts.families.insert(
        egui::FontFamily::Name(std::sync::Arc::from("InterMedium")),
        vec!["inter_medium".into()],
    );
    fonts.families.insert(
        egui::FontFamily::Name(std::sync::Arc::from("InterSemiBold")),
        vec!["inter_semibold".into()],
    );
    ctx.set_fonts(fonts);
    ctx.set_style_of(egui::Theme::Dark, style(&tokens::DARK));
    ctx.set_style_of(egui::Theme::Light, style(&tokens::LIGHT));
    ctx.set_theme(egui::ThemePreference::Dark);
}

fn style(t: &Tokens) -> egui::Style {
    use egui::{FontFamily, FontId, TextStyle};
    let mut v = if t.background.r() < 100 {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    v.panel_fill = t.background;
    v.window_fill = t.panel;
    v.extreme_bg_color = t.panel;
    v.faint_bg_color = t.panel_alt;
    v.widgets.noninteractive.bg_fill = t.panel;
    v.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, t.text);
    v.widgets.inactive.bg_fill = t.card;
    v.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, t.text);
    v.widgets.hovered.bg_fill = t.panel_alt;
    v.widgets.hovered.fg_stroke = egui::Stroke::new(1.0, t.text);
    v.widgets.active.bg_fill = t.accent_soft;
    v.widgets.active.fg_stroke = egui::Stroke::new(1.0, t.text);
    v.selection.bg_fill = t.accent_soft;
    v.selection.stroke = egui::Stroke::new(1.0, t.accent);
    v.hyperlink_color = t.accent;
    v.warn_fg_color = t.warn;
    v.error_fg_color = t.error;
    v.weak_text_color = Some(t.text_weak);
    let corner = egui::CornerRadius::same(4);
    v.widgets.noninteractive.corner_radius = corner;
    v.widgets.inactive.corner_radius = corner;
    v.widgets.hovered.corner_radius = corner;
    v.widgets.active.corner_radius = corner;
    let mut style = egui::Style {
        visuals: v,
        ..egui::Style::default()
    };
    style.spacing.scroll = egui::style::ScrollStyle {
        floating: false,
        bar_width: 6.0,
        ..egui::style::ScrollStyle::solid()
    };
    let semibold = FontFamily::Name(std::sync::Arc::from("InterSemiBold"));
    let medium = FontFamily::Name(std::sync::Arc::from("InterMedium"));
    style.text_styles = [
        (TextStyle::Heading, FontId::new(19.0, semibold.clone())),
        (TextStyle::Body, FontId::new(12.5, FontFamily::Proportional)),
        (TextStyle::Button, FontId::new(12.0, medium)),
        (
            TextStyle::Monospace,
            FontId::new(11.0, FontFamily::Monospace),
        ),
        (
            TextStyle::Small,
            FontId::new(10.0, FontFamily::Proportional),
        ),
    ]
    .into();
    style.spacing.item_spacing = egui::vec2(7.0, 4.0);
    style.spacing.button_padding = egui::vec2(6.0, 3.0);
    style
}
