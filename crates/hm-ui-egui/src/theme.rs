//! Tema propio «plano técnico»: única fuente de colores, tipografía y espaciado.
//! Acero (neutros), azul petróleo (acción y selección) y cobre (acento, valores
//! editados a mano y elemento seleccionado).

use eframe::egui::{self, Color32};

use crate::fonts::{self, Weight};
use crate::settings::TextSize;

/// Colores semánticos de la interfaz y de la máquina; iguales en todas las vistas.
pub(crate) struct Palette {
    pub background: Color32,
    pub paper: Color32,
    pub grid: Color32,
    /// Fondo del trazado de las gráficas: un tono propio, más sereno que el papel.
    pub chart_bg: Color32,
    /// Rejilla mayor de las gráficas: tenue, pero se ve sobre `chart_bg`.
    pub chart_grid: Color32,
    /// Marco y ejes de las gráficas, más firmes que la rejilla.
    pub chart_axis: Color32,
    pub text: Color32,
    pub text_weak: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub copper: Color32,
    pub ok: Color32,
    pub warn: Color32,
    pub error: Color32,
    /// Barra superior: fondo, texto, texto tenue y fondo al pasar el ratón.
    pub bar: Color32,
    pub bar_text: Color32,
    pub bar_text_weak: Color32,
    pub bar_hover: Color32,
    /// Relleno de la etiqueta de estado sobre la barra (los tonos del tema
    /// oscuro en los dos temas) y su texto oscuro.
    pub bar_ok: Color32,
    pub bar_warn: Color32,
    pub bar_error: Color32,
    pub chip_text: Color32,
    /// Texto sobre el relleno de `accent` (botón principal).
    pub on_accent: Color32,
    /// Carril de pasos: fondo, fila elegida y los cuatro estados de un paso.
    pub rail_bg: Color32,
    pub rail_selected_bg: Color32,
    pub status_done: Color32,
    pub status_review: Color32,
    pub status_error: Color32,
    pub status_pending: Color32,
    /// Tapa trasera.
    pub hub: Color32,
    /// Tapa delantera.
    pub shroud: Color32,
    pub leading_edge: Color32,
    pub trailing_edge: Color32,
    pub cut: Color32,
    pub blade: Color32,
    pub volute: Color32,
    pub tongue: Color32,
    pub reference: Color32,
    pub construction: Color32,
    pub dimension: Color32,
    pub dimension_text: Color32,
    pub marker: Color32,
    pub preferred_region: Color32,
    pub head: Color32,
    pub efficiency: Color32,
    pub power: Color32,
    pub npsh_r: Color32,
    pub npsh_a: Color32,
    pub recirculation: Color32,
    pub motor_limit: Color32,
    /// Ejes x, y, z del triedro del visor 3D: rojo, verde y azul.
    pub axis_x: Color32,
    pub axis_y: Color32,
    pub axis_z: Color32,
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

pub(crate) const LIGHT: Palette = Palette {
    background: rgb(244, 245, 246),
    paper: rgb(255, 255, 255),
    grid: rgb(228, 231, 234),
    chart_bg: rgb(251, 252, 253),
    chart_grid: rgb(228, 232, 236),
    chart_axis: rgb(190, 198, 206),
    text: rgb(30, 35, 40),
    text_weak: rgb(92, 100, 108),
    accent: rgb(15, 94, 107),
    accent_soft: rgb(200, 226, 230),
    copper: rgb(166, 90, 36),
    ok: rgb(30, 120, 70),
    warn: rgb(145, 96, 0),
    error: rgb(176, 42, 32),
    bar: rgb(14, 58, 64),
    bar_text: rgb(237, 245, 245),
    bar_text_weak: rgb(156, 198, 201),
    bar_hover: rgb(45, 84, 89),
    bar_ok: rgb(95, 195, 130),
    bar_warn: rgb(230, 180, 70),
    bar_error: rgb(235, 110, 95),
    chip_text: rgb(20, 26, 28),
    on_accent: rgb(252, 252, 251),
    rail_bg: rgb(236, 239, 241),
    rail_selected_bg: rgb(200, 226, 230),
    status_done: rgb(30, 120, 70),
    status_review: rgb(145, 96, 0),
    status_error: rgb(176, 42, 32),
    status_pending: rgb(92, 100, 108),
    hub: rgb(37, 82, 150),
    shroud: rgb(46, 120, 50),
    leading_edge: rgb(30, 35, 40),
    trailing_edge: rgb(92, 100, 108),
    cut: rgb(190, 85, 10),
    blade: rgb(15, 120, 135),
    volute: rgb(150, 95, 20),
    tongue: rgb(92, 100, 108),
    reference: rgb(140, 147, 153),
    construction: rgb(170, 176, 181),
    dimension: rgb(105, 112, 118),
    dimension_text: rgb(45, 50, 55),
    marker: rgb(176, 42, 32),
    preferred_region: Color32::from_rgba_premultiplied(3, 13, 8, 28),
    head: rgb(37, 82, 150),
    efficiency: rgb(46, 120, 50),
    power: rgb(150, 95, 20),
    npsh_r: rgb(190, 85, 10),
    npsh_a: rgb(30, 120, 70),
    recirculation: rgb(120, 70, 160),
    motor_limit: rgb(176, 42, 32),
    axis_x: rgb(200, 40, 40),
    axis_y: rgb(30, 140, 50),
    axis_z: rgb(40, 80, 200),
};

pub(crate) const DARK: Palette = Palette {
    background: rgb(27, 31, 35),
    paper: rgb(21, 25, 29),
    grid: rgb(40, 46, 52),
    chart_bg: rgb(17, 21, 25),
    chart_grid: rgb(37, 44, 51),
    chart_axis: rgb(70, 80, 90),
    text: rgb(230, 233, 236),
    text_weak: rgb(160, 168, 175),
    accent: rgb(70, 175, 190),
    accent_soft: rgb(14, 56, 64),
    copper: rgb(222, 145, 90),
    ok: rgb(95, 195, 130),
    warn: rgb(230, 180, 70),
    error: rgb(235, 110, 95),
    bar: rgb(10, 36, 40),
    bar_text: rgb(237, 245, 245),
    bar_text_weak: rgb(156, 198, 201),
    bar_hover: rgb(42, 64, 68),
    bar_ok: rgb(95, 195, 130),
    bar_warn: rgb(230, 180, 70),
    bar_error: rgb(235, 110, 95),
    chip_text: rgb(20, 26, 28),
    on_accent: rgb(20, 26, 28),
    rail_bg: rgb(22, 27, 31),
    rail_selected_bg: rgb(14, 56, 64),
    status_done: rgb(95, 195, 130),
    status_review: rgb(230, 180, 70),
    status_error: rgb(235, 110, 95),
    status_pending: rgb(160, 168, 175),
    hub: rgb(110, 160, 220),
    shroud: rgb(120, 195, 120),
    leading_edge: rgb(230, 233, 236),
    trailing_edge: rgb(160, 168, 175),
    cut: rgb(235, 140, 60),
    blade: rgb(80, 190, 205),
    volute: rgb(220, 175, 90),
    tongue: rgb(160, 168, 175),
    reference: rgb(120, 128, 135),
    construction: rgb(95, 102, 110),
    dimension: rgb(150, 158, 165),
    dimension_text: rgb(215, 220, 224),
    marker: rgb(235, 110, 95),
    preferred_region: Color32::from_rgba_premultiplied(10, 21, 14, 28),
    head: rgb(110, 160, 220),
    efficiency: rgb(120, 195, 120),
    power: rgb(220, 175, 90),
    npsh_r: rgb(235, 140, 60),
    npsh_a: rgb(95, 195, 130),
    recirculation: rgb(185, 140, 225),
    motor_limit: rgb(235, 110, 95),
    axis_x: rgb(240, 95, 85),
    axis_y: rgb(110, 205, 120),
    axis_z: rgb(110, 150, 240),
};

/// Paleta del tema activo de egui.
pub(crate) fn palette(ctx: &egui::Context) -> &'static Palette {
    if ctx.theme() == egui::Theme::Dark {
        &DARK
    } else {
        &LIGHT
    }
}

/// `Visuals` de un tema construidos con su paleta.
pub(crate) fn visuals(theme: egui::Theme) -> egui::Visuals {
    let (mut v, p) = match theme {
        egui::Theme::Dark => (egui::Visuals::dark(), &DARK),
        egui::Theme::Light => (egui::Visuals::light(), &LIGHT),
    };
    v.panel_fill = p.background;
    v.window_fill = p.paper;
    v.extreme_bg_color = p.paper;
    v.faint_bg_color = p.grid;
    v.widgets.noninteractive.fg_stroke.color = p.text;
    v.weak_text_color = Some(p.text_weak);
    v.hyperlink_color = p.accent;
    v.selection.bg_fill = p.accent_soft;
    v.selection.stroke = egui::Stroke::new(1.0, p.accent);
    v.warn_fg_color = p.warn;
    v.error_fg_color = p.error;
    let corner = egui::CornerRadius::same(3);
    v.widgets.noninteractive.corner_radius = corner;
    v.widgets.inactive.corner_radius = corner;
    v.widgets.hovered.corner_radius = corner;
    v.widgets.active.corner_radius = corner;
    v.widgets.open.corner_radius = corner;
    v
}

/// `Visuals` de la barra superior: los del tema con el texto claro de la barra,
/// botones sin fondo ni borde y `bar_hover` al pasar el ratón o al abrir.
pub(crate) fn bar_visuals(theme: egui::Theme) -> egui::Visuals {
    let p = match theme {
        egui::Theme::Dark => &DARK,
        egui::Theme::Light => &LIGHT,
    };
    let mut v = visuals(theme);
    v.override_text_color = Some(p.bar_text);
    v.weak_text_color = Some(p.bar_text_weak);
    v.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    v.widgets.inactive.bg_stroke = egui::Stroke::NONE;
    for state in [
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        state.weak_bg_fill = p.bar_hover;
        state.bg_fill = p.bar_hover;
        state.bg_stroke = egui::Stroke::NONE;
    }
    v
}

/// Alto de la barra superior de una fila, en puntos.
pub(crate) const BAR_HEIGHT: f32 = 40.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BarState {
    Ok,
    Warn,
    Error,
}

/// Etiqueta rellena con el estado de la barra: texto oscuro en semibold.
pub(crate) fn bar_chip(ui: &mut egui::Ui, text: &str, state: BarState) -> egui::Response {
    let p = palette(ui.ctx());
    let fill = match state {
        BarState::Ok => p.bar_ok,
        BarState::Warn => p.bar_warn,
        BarState::Error => p.bar_error,
    };
    egui::Frame::new()
        .fill(fill)
        .corner_radius(egui::CornerRadius::same(3))
        .inner_margin(egui::Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(text)
                    .color(p.chip_text)
                    .family(fonts::family(Weight::Semibold)),
            );
        })
        .response
}

/// Botón principal relleno con `accent`. En E1 solo lo usa «Cerrar» del modal.
pub(crate) fn primary_button<'a>(ctx: &egui::Context, text: &'a str) -> egui::Button<'a> {
    let p = palette(ctx);
    egui::Button::new(
        egui::RichText::new(text)
            .color(p.on_accent)
            .family(fonts::family(Weight::Semibold)),
    )
    .fill(p.accent)
}

fn style(theme: egui::Theme, size: TextSize) -> egui::Style {
    use egui::{FontFamily, FontId, TextStyle};
    let large = size == TextSize::Large;
    // Tamaños derivados del cuerpo: (Normal, Grande).
    let pick = |normal: f32, big: f32| if large { big } else { normal };
    let mut style = egui::Style {
        visuals: visuals(theme),
        ..egui::Style::default()
    };
    style.text_styles = [
        (
            TextStyle::Heading,
            FontId::new(pick(20.0, 22.0), fonts::family(Weight::Semibold)),
        ),
        (
            TextStyle::Body,
            FontId::new(size.body(), FontFamily::Proportional),
        ),
        (
            TextStyle::Button,
            FontId::new(size.body(), fonts::family(Weight::Medium)),
        ),
        (
            TextStyle::Monospace,
            FontId::new(pick(13.0, 14.5), FontFamily::Monospace),
        ),
        (
            TextStyle::Small,
            FontId::new(pick(11.5, 12.5), FontFamily::Proportional),
        ),
    ]
    .into();
    style.spacing.item_spacing = egui::vec2(10.0, 6.0);
    style.spacing.button_padding = egui::vec2(8.0, 5.0);
    style.spacing.interact_size.y = pick(26.0, 28.0);
    style
}

/// Registra los dos temas con el tamaño de letra elegido. La preferencia de
/// tema (Sistema, Claro, Oscuro) la fija quien llama.
pub(crate) fn install(ctx: &egui::Context, size: TextSize) {
    ctx.set_style_of(egui::Theme::Light, style(egui::Theme::Light, size));
    ctx.set_style_of(egui::Theme::Dark, style(egui::Theme::Dark, size));
}

/// Tema pedido por `HMF_THEME` (solo para capturas). Un valor desconocido
/// avisa por `stderr` y cae en claro.
pub(crate) fn theme_from_env(value: Option<&str>) -> Option<egui::ThemePreference> {
    match value? {
        "light" => Some(egui::ThemePreference::Light),
        "dark" => Some(egui::ThemePreference::Dark),
        other => {
            eprintln!("HMF_THEME: no entiendo `{other}`; uso claro");
            Some(egui::ThemePreference::Light)
        }
    }
}

fn luminance(c: Color32) -> f32 {
    let channel = |v: u8| {
        let v = f32::from(v) / 255.0;
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b())
}

/// Razón de contraste WCAG 2.1 entre dos colores opacos.
pub(crate) fn contrast_ratio(a: Color32, b: Color32) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOTH: [&Palette; 2] = [&LIGHT, &DARK];

    #[test]
    fn contrast_ratio_matches_wcag() {
        let black_on_white = contrast_ratio(Color32::BLACK, Color32::WHITE);
        assert!((black_on_white - 21.0).abs() < 0.01, "{black_on_white}");
        let c = Color32::from_rgb(15, 94, 107);
        assert_eq!(contrast_ratio(c, c), 1.0);
        let d = Color32::from_rgb(244, 245, 246);
        assert_eq!(contrast_ratio(c, d), contrast_ratio(d, c));
    }

    #[test]
    fn text_and_states_reach_aa() {
        for p in BOTH {
            for (name, c) in [
                ("text", p.text),
                ("text_weak", p.text_weak),
                ("accent", p.accent),
                ("copper", p.copper),
                ("ok", p.ok),
                ("warn", p.warn),
                ("error", p.error),
                ("dimension_text", p.dimension_text),
            ] {
                for bg in [p.paper, p.background] {
                    let r = contrast_ratio(c, bg);
                    assert!(r >= 4.5, "{name} sobre {bg:?}: {r}");
                }
            }
        }
    }

    #[test]
    fn strokes_reach_three_to_one() {
        for p in BOTH {
            for (name, c) in [
                ("hub", p.hub),
                ("shroud", p.shroud),
                ("leading_edge", p.leading_edge),
                ("trailing_edge", p.trailing_edge),
                ("cut", p.cut),
                ("blade", p.blade),
                ("volute", p.volute),
                ("tongue", p.tongue),
                ("dimension", p.dimension),
                ("marker", p.marker),
                ("head", p.head),
                ("efficiency", p.efficiency),
                ("power", p.power),
                ("npsh_r", p.npsh_r),
                ("npsh_a", p.npsh_a),
                ("recirculation", p.recirculation),
                ("motor_limit", p.motor_limit),
            ] {
                let r = contrast_ratio(c, p.paper);
                assert!(r >= 3.0, "{name}: {r}");
            }
        }
    }

    #[test]
    fn chart_grid_is_faint_but_visible() {
        for p in BOTH {
            let grid = contrast_ratio(p.chart_grid, p.chart_bg);
            assert!(
                (1.05..=1.5).contains(&grid),
                "rejilla de las gráficas: {grid}"
            );
            // El marco y los ejes se ven más que la rejilla, sin llegar a un trazo.
            let axis = contrast_ratio(p.chart_axis, p.chart_bg);
            assert!(axis > grid && axis < 3.0, "ejes de las gráficas: {axis}");
        }
    }

    #[test]
    fn soft_strokes_stay_visible() {
        for p in BOTH {
            for (name, c) in [("reference", p.reference), ("construction", p.construction)] {
                let r = contrast_ratio(c, p.paper);
                assert!(r >= 1.8, "{name}: {r}");
            }
        }
    }

    #[test]
    fn hub_and_shroud_differ() {
        for p in BOTH {
            assert_ne!(p.hub, p.shroud);
            assert_ne!(p.blade, p.volute);
            assert_ne!(p.copper, p.accent);
        }
    }

    #[test]
    fn visuals_use_palette() {
        for (theme, p, dark) in [
            (egui::Theme::Light, &LIGHT, false),
            (egui::Theme::Dark, &DARK, true),
        ] {
            let v = visuals(theme);
            assert_eq!(v.dark_mode, dark);
            assert_eq!(v.panel_fill, p.background);
            assert_eq!(v.extreme_bg_color, p.paper);
            assert_eq!(v.selection.bg_fill, p.accent_soft);
        }
    }

    #[test]
    fn palette_follows_context_theme() {
        let ctx = egui::Context::default();
        install(&ctx, TextSize::Normal);
        ctx.set_theme(egui::Theme::Dark);
        assert_eq!(palette(&ctx).paper, DARK.paper);
        ctx.set_theme(egui::Theme::Light);
        assert_eq!(palette(&ctx).paper, LIGHT.paper);
    }

    #[test]
    fn env_theme_parses() {
        assert_eq!(
            theme_from_env(Some("dark")),
            Some(egui::ThemePreference::Dark)
        );
        assert_eq!(
            theme_from_env(Some("light")),
            Some(egui::ThemePreference::Light)
        );
        assert_eq!(theme_from_env(None), None);
    }

    #[test]
    fn unknown_env_theme_falls_back_to_light() {
        assert_eq!(
            theme_from_env(Some("sepia")),
            Some(egui::ThemePreference::Light)
        );
    }

    #[test]
    fn no_loose_colours_outside_theme() {
        const FORBIDDEN: [&str; 10] = [
            "Color32::from_",
            "Color32::RED",
            "Color32::GREEN",
            "Color32::BLUE",
            "Color32::GRAY",
            "Color32::WHITE",
            "Color32::BLACK",
            "Color32::YELLOW",
            "Color32::LIGHT_",
            "Color32::DARK_",
        ];
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if !name.ends_with(".rs") || name == "theme.rs" {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            for (index, line) in text.lines().enumerate() {
                if let Some(found) = FORBIDDEN.iter().find(|f| line.contains(**f)) {
                    panic!(
                        "{name}:{}: color suelto `{found}`; usa un token de theme.rs",
                        index + 1
                    );
                }
            }
        }
    }

    #[test]
    fn selected_widget_text_reaches_aa() {
        for theme in [egui::Theme::Light, egui::Theme::Dark] {
            let v = visuals(theme);
            let r = contrast_ratio(v.selection.stroke.color, v.selection.bg_fill);
            assert!(r >= 4.5, "{theme:?}: {r}");
        }
    }

    #[test]
    fn body_size_follows_the_setting() {
        use egui::TextStyle::Body;
        assert_eq!(
            style(egui::Theme::Light, TextSize::Normal).text_styles[&Body].size,
            14.0
        );
        assert_eq!(
            style(egui::Theme::Dark, TextSize::Large).text_styles[&Body].size,
            15.5
        );
    }

    #[test]
    fn headings_and_buttons_use_heavier_weights() {
        let s = style(egui::Theme::Light, TextSize::Normal);
        assert_eq!(
            s.text_styles[&egui::TextStyle::Heading].family,
            fonts::family(Weight::Semibold)
        );
        assert_eq!(
            s.text_styles[&egui::TextStyle::Button].family,
            fonts::family(Weight::Medium)
        );
    }

    #[test]
    fn small_text_stays_readable() {
        for size in [TextSize::Normal, TextSize::Large] {
            let s = style(egui::Theme::Light, size);
            assert!(
                s.text_styles[&egui::TextStyle::Small].size >= 11.0,
                "{size:?}"
            );
        }
    }

    #[test]
    fn bar_text_reaches_aa() {
        for p in BOTH {
            assert!(contrast_ratio(p.bar_text, p.bar) >= 4.5);
            assert!(contrast_ratio(p.bar_text_weak, p.bar) >= 4.5);
            assert!(contrast_ratio(p.bar_text, p.bar_hover) >= 4.5);
        }
    }

    #[test]
    fn rail_text_reaches_aa_and_status_colours_3_to_1() {
        for p in BOTH {
            assert!(contrast_ratio(p.text, p.rail_bg) >= 4.5);
            assert!(contrast_ratio(p.text_weak, p.rail_bg) >= 4.5);
            assert!(contrast_ratio(p.text, p.rail_selected_bg) >= 4.5);
            for fill in [p.rail_bg, p.rail_selected_bg] {
                for status in [
                    p.status_done,
                    p.status_review,
                    p.status_error,
                    p.status_pending,
                ] {
                    assert!(contrast_ratio(status, fill) >= 3.0);
                }
            }
        }
    }

    #[test]
    fn bar_chips_reach_aa() {
        for p in BOTH {
            for fill in [p.bar_ok, p.bar_warn, p.bar_error] {
                assert!(contrast_ratio(p.chip_text, fill) >= 4.5);
                // La etiqueta se distingue de la barra.
                assert!(contrast_ratio(fill, p.bar) >= 3.0);
            }
        }
    }

    /// Lo que pintan las fichas, el estado y la barra inferior sobre la barra.
    #[test]
    fn bar_texts_and_status_icons_reach_aa() {
        for p in BOTH {
            for text in [p.bar_text, p.bar_text_weak] {
                assert!(contrast_ratio(text, p.bar) >= 4.5);
            }
            for status in [p.bar_ok, p.bar_warn, p.bar_error] {
                assert!(contrast_ratio(status, p.bar) >= 3.0);
            }
        }
    }

    #[test]
    fn primary_button_text_reaches_aa() {
        for p in BOTH {
            assert!(contrast_ratio(p.on_accent, p.accent) >= 4.5);
        }
    }

    #[test]
    fn bar_visuals_use_the_bar_tokens() {
        assert_eq!(
            bar_visuals(egui::Theme::Light).override_text_color,
            Some(LIGHT.bar_text)
        );
        assert_eq!(
            bar_visuals(egui::Theme::Dark).override_text_color,
            Some(DARK.bar_text)
        );
    }
}
