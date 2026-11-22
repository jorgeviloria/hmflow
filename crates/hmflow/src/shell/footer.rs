//! Línea de comandos y estado.

use eframe::egui;
use egui::{FontId, RichText};

use crate::app::App;
use crate::kit::tokens;

pub(crate) fn show(app: &mut App, ui: &mut egui::Ui) {
    let t = tokens::of(ui.ctx());
    egui::Panel::bottom("hmflow_footer")
        .exact_size(32.0)
        .show_separator_line(false)
        .frame(
            egui::Frame::new()
                .fill(t.panel_alt)
                .stroke(egui::Stroke::new(1.0, t.border))
                .inner_margin(egui::Margin::symmetric(10, 3)),
        )
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.label(RichText::new(">").monospace().size(11.0).color(t.text_weak));
                let response = ui.add(
                    egui::TextEdit::singleline(&mut app.state.command)
                        .hint_text("Escribe un comando… (⌘K para buscar)")
                        .desired_width(420.0)
                        .font(FontId::proportional(10.0)),
                );
                if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                    let command = app.state.command.trim().to_string();
                    app.state.command.clear();
                    match command.to_lowercase().as_str() {
                        "" => {}
                        "nuevo" => app.command("Nuevo"),
                        "punto" | "fluido" => app.command("Punto"),
                        "rodete" | "alabes" | "álabes" => app.command("Álabes"),
                        "meridiano" | "editar meridiano" => app.command("Editar meridiano"),
                        "alabe" | "álabe" => app.command("Álabe β(r)"),
                        "resultados" | "voluta" => app.command("Resultados"),
                        "curvas" => app.command("Curvas"),
                        "diagnosticos" | "diagnósticos" => app.command("Diagnósticos"),
                        "informe" => app.command("Informe"),
                        "geometria" | "geometría" => app.command("Geometría 2D"),
                        "resumen" => app.command("Resumen"),
                        "generar" => app.command("Generar"),
                        "recalcular" => app.command("Recalcular"),
                        "reseleccionar" => app.command("Reseleccionar"),
                        "inicio" => app.command("Inicio"),
                        "buscar" => app.command("Buscar"),
                        "abrir" => app.command("Abrir"),
                        "guardar" => app.command("Guardar"),
                        _ => app
                            .state
                            .say("No conozco ese comando. ⌘K abre la lista de los que sí existen."),
                    }
                }
                ui.separator();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(
                            app.state
                                .status
                                .clone()
                                .unwrap_or_else(|| app.state.status_line()),
                        )
                        .size(9.0)
                        .color(t.text_weak),
                    );
                });
            });
        });
}
