//! Modal de Configuración: apariencia (tema, tipografía, tamaño de letra y
//! barras de herramientas) y la unidad con que arranca cada caja vacía. Los cambios se ven al momento; no hay «Aplicar».

use eframe::egui;
use egui::RichText;

use crate::fonts::{self, Weight};
use crate::icons::{self, icon_button};
use crate::settings::{Settings, TextSize, ToolbarStyle, Typeface};
use crate::theme;
use crate::unit_field::Magnitude;

const WIDTH: f32 = 640.0;

/// Las filas de «Unidades»: nombre y magnitud.
const UNIT_ROWS: [(&str, Magnitude); 9] = [
    ("Caudal", Magnitude::Flow),
    ("Altura de elevación", Magnitude::Head),
    ("Velocidad de giro", Magnitude::Speed),
    ("Longitud", Magnitude::Length),
    ("Rugosidad", Magnitude::FineLength),
    ("Presión", Magnitude::Pressure),
    ("Columna de líquido", Magnitude::Column),
    ("Área", Magnitude::Area),
    ("Ángulo", Magnitude::Angle),
];

/// Lo que pasó en este fotograma.
pub(crate) struct ModalOutcome {
    pub changed: bool,
    pub close: bool,
}

/// Una fila: el nombre a la izquierda y las opciones como botones contiguos.
fn row<T: PartialEq + Copy>(ui: &mut egui::Ui, name: &str, value: &mut T, options: &[(T, &str)]) {
    ui.label(name);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for (option, label) in options {
            ui.selectable_value(value, *option, *label);
        }
    });
    ui.end_row();
}

pub(crate) fn settings_modal(
    ctx: &egui::Context,
    settings: &mut Settings,
    error: Option<&str>,
) -> ModalOutcome {
    let before = settings.clone();
    let mut close = false;
    let response = egui::Modal::new(egui::Id::unique("settings_modal")).show(ctx, |ui| {
        ui.set_width(WIDTH);
        ui.horizontal(|ui| {
            ui.heading("Configuración");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let button = icon_button(ui, icons::CLOSE, "Cerrar", ToolbarStyle::IconsOnly);
                if ui.add(button).on_hover_text("Cerrar (Esc)").clicked() {
                    close = true;
                }
            });
        });
        ui.add_space(8.0);
        ui.label(
            RichText::new("Apariencia")
                .family(fonts::family(Weight::Semibold))
                .color(theme::palette(ui.ctx()).text_weak),
        );
        ui.add_space(4.0);
        egui::Grid::new("settings_appearance")
            .num_columns(2)
            .spacing([24.0, 10.0])
            .show(ui, |ui| {
                row(
                    ui,
                    "Tema",
                    &mut settings.theme,
                    &[
                        (egui::ThemePreference::System, "Sistema"),
                        (egui::ThemePreference::Light, "Claro"),
                        (egui::ThemePreference::Dark, "Oscuro"),
                    ],
                );
                let faces = Typeface::ALL.map(|t| (t, t.label()));
                row(ui, "Tipografía", &mut settings.typeface, &faces);
                let sizes = TextSize::ALL.map(|s| (s, s.label()));
                row(ui, "Tamaño de letra", &mut settings.text_size, &sizes);
                row(
                    ui,
                    "Barras de herramientas",
                    &mut settings.toolbar,
                    &[
                        (
                            ToolbarStyle::IconsAndText,
                            ToolbarStyle::IconsAndText.label(),
                        ),
                        (ToolbarStyle::IconsOnly, ToolbarStyle::IconsOnly.label()),
                    ],
                );
            });
        ui.add_space(12.0);
        ui.label(
            RichText::new("Unidades")
                .family(fonts::family(Weight::Semibold))
                .color(theme::palette(ui.ctx()).text_weak),
        );
        ui.label(
            RichText::new("La que usa una caja vacía. Lo ya escrito conserva su unidad.")
                .small()
                .weak(),
        );
        ui.add_space(4.0);
        egui::Grid::new("settings_units")
            .num_columns(2)
            .spacing([24.0, 10.0])
            .show(ui, |ui| {
                for (name, magnitude) in UNIT_ROWS {
                    let Some(mut unit) = settings.units.get(magnitude) else {
                        continue;
                    };
                    let options = magnitude.units().iter().map(|u| (u.symbol, u.label));
                    let options: Vec<(&str, &str)> = options.collect();
                    row(ui, name, &mut unit, &options);
                    settings.units.set(magnitude, unit);
                }
            });
        ui.add_space(12.0);
        if let Some(error) = error {
            ui.label(
                RichText::new(format!("No se pudo guardar la configuración: {error}"))
                    .color(ui.visuals().error_fg_color),
            );
            ui.add_space(6.0);
        }
        ui.horizontal(|ui| {
            if ui.button("Valores de fábrica").clicked() {
                *settings = Settings::default();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(theme::primary_button(ui.ctx(), "Cerrar")).clicked() {
                    close = true;
                }
            });
        });
    });
    close |= response.should_close();
    ModalOutcome {
        changed: *settings != before,
        close,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context(theme: egui::Theme, size: TextSize) -> egui::Context {
        let ctx = egui::Context::default();
        fonts::install(&ctx, Typeface::Plex);
        theme::install(&ctx, size);
        ctx.set_theme(theme);
        ctx
    }

    fn frame(ctx: &egui::Context, input: egui::RawInput, settings: &mut Settings) -> ModalOutcome {
        let mut outcome = ModalOutcome {
            changed: false,
            close: false,
        };
        let mut output = ctx.run_ui(input, |ui| {
            outcome = settings_modal(ui.ctx(), settings, Some("sin permiso"));
        });
        output.textures_delta.clear();
        outcome
    }

    #[test]
    fn the_modal_lays_out_in_both_themes_and_sizes() {
        for theme in [egui::Theme::Light, egui::Theme::Dark] {
            for size in TextSize::ALL {
                let ctx = context(theme, size);
                let mut settings = Settings::default();
                for _ in 0..3 {
                    let outcome = frame(&ctx, egui::RawInput::default(), &mut settings);
                    assert!(!outcome.changed && !outcome.close, "{theme:?} {size:?}");
                }
                assert_eq!(settings, Settings::default());
            }
        }
    }

    #[test]
    fn escape_closes_it() {
        let ctx = context(egui::Theme::Light, TextSize::Normal);
        let mut settings = Settings::default();
        frame(&ctx, egui::RawInput::default(), &mut settings);
        let escape = egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let outcome = frame(&ctx, escape, &mut settings);
        assert!(outcome.close);
        assert!(!outcome.changed);
    }
}
