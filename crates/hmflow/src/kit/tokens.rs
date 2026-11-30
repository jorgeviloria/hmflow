//! Tokens Meridian: acero, azul petróleo y cobre.

use eframe::egui::Color32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Tokens {
    pub app_bar: Color32,
    pub background: Color32,
    pub panel: Color32,
    pub panel_alt: Color32,
    pub card: Color32,
    pub border: Color32,
    pub text: Color32,
    pub text_weak: Color32,
    pub text_on_dark: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub accent_soft: Color32,
    pub copper: Color32,
    pub ok: Color32,
    pub warn: Color32,
    pub error: Color32,
    pub grid: Color32,
    pub axis_x: Color32,
    pub axis_y: Color32,
    pub axis_z: Color32,
    pub viewport: Color32,
}

pub(crate) const DARK: Tokens = Tokens {
    app_bar: Color32::from_rgb(15, 19, 24),
    background: Color32::from_rgb(27, 32, 39),
    panel: Color32::from_rgb(31, 37, 45),
    panel_alt: Color32::from_rgb(36, 43, 52),
    card: Color32::from_rgb(38, 46, 56),
    border: Color32::from_rgb(55, 66, 78),
    text: Color32::from_rgb(230, 235, 241),
    text_weak: Color32::from_rgb(154, 166, 178),
    text_on_dark: Color32::from_rgb(236, 240, 244),
    accent: Color32::from_rgb(55, 194, 177),
    on_accent: Color32::from_rgb(17, 22, 28),
    accent_soft: Color32::from_rgb(30, 83, 82),
    copper: Color32::from_rgb(206, 132, 72),
    ok: Color32::from_rgb(92, 190, 126),
    warn: Color32::from_rgb(230, 180, 84),
    error: Color32::from_rgb(232, 102, 90),
    grid: Color32::from_rgb(48, 58, 69),
    axis_x: Color32::from_rgb(226, 96, 84),
    axis_y: Color32::from_rgb(92, 190, 126),
    axis_z: Color32::from_rgb(88, 150, 228),
    viewport: Color32::from_rgb(18, 23, 29),
};

pub(crate) const LIGHT: Tokens = Tokens {
    app_bar: Color32::from_rgb(248, 250, 252),
    background: Color32::from_rgb(244, 245, 246),
    panel: Color32::from_rgb(255, 255, 255),
    panel_alt: Color32::from_rgb(249, 250, 251),
    card: Color32::from_rgb(255, 255, 255),
    border: Color32::from_rgb(215, 220, 225),
    text: Color32::from_rgb(30, 35, 40),
    text_weak: Color32::from_rgb(92, 100, 108),
    text_on_dark: Color32::from_rgb(30, 35, 40),
    accent: Color32::from_rgb(15, 94, 107),
    on_accent: Color32::WHITE,
    accent_soft: Color32::from_rgb(200, 226, 230),
    copper: Color32::from_rgb(166, 90, 36),
    ok: Color32::from_rgb(30, 120, 70),
    warn: Color32::from_rgb(145, 96, 0),
    error: Color32::from_rgb(176, 42, 32),
    grid: Color32::from_rgb(228, 231, 234),
    axis_x: Color32::from_rgb(176, 42, 32),
    axis_y: Color32::from_rgb(30, 120, 70),
    axis_z: Color32::from_rgb(37, 82, 150),
    viewport: Color32::from_rgb(238, 241, 244),
};

pub(crate) fn of(ctx: &eframe::egui::Context) -> &'static Tokens {
    if ctx.theme() == eframe::egui::Theme::Dark {
        &DARK
    } else {
        &LIGHT
    }
}

pub(crate) const GAP: f32 = 8.0;
pub(crate) const RADIUS: f32 = 10.0;

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(color: Color32) -> f32 {
        let channel = |value: u8| {
            let value = f32::from(value) / 255.0;
            if value <= 0.03928 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(color.r()) + 0.7152 * channel(color.g()) + 0.0722 * channel(color.b())
    }

    fn contrast(a: Color32, b: Color32) -> f32 {
        let (high, low) = {
            let (a, b) = (luminance(a), luminance(b));
            if a >= b { (a, b) } else { (b, a) }
        };
        (high + 0.05) / (low + 0.05)
    }

    #[test]
    fn body_text_reaches_aaa_on_both_themes() {
        assert!(contrast(DARK.text, DARK.background) >= 7.0);
        assert!(contrast(LIGHT.text, LIGHT.background) >= 7.0);
    }

    #[test]
    fn the_primary_button_text_is_readable() {
        assert!(contrast(DARK.on_accent, DARK.accent) >= 4.5);
        assert!(contrast(LIGHT.on_accent, LIGHT.accent) >= 4.5);
    }

    #[test]
    fn the_app_bar_text_is_readable() {
        assert!(contrast(DARK.text_on_dark, DARK.app_bar) >= 4.5);
        assert!(contrast(LIGHT.text_on_dark, LIGHT.app_bar) >= 4.5);
    }
}
