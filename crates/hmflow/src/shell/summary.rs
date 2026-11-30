//! Resumen del diseño por grupos, con copia al portapapeles.

use eframe::egui;
use egui::{Color32, Margin, RichText, Stroke, vec2};

use crate::app::App;
use crate::kit::{tokens, widgets};

type Group = (&'static str, Vec<(&'static str, String)>);

pub(crate) fn show(app: &mut App, ctx: &egui::Context) {
    if !app.state.summary_open {
        return;
    }
    let t = tokens::of(ctx);
    let Some(workspace) = &app.state.project else {
        app.state.summary_open = false;
        return;
    };
    let groups = groups(workspace);
    let mut close = false;
    let mut copy = false;
    let mut report = false;

    let frame = egui::Frame::new()
        .fill(t.panel)
        .stroke(Stroke::new(1.0, t.border))
        .corner_radius(12.0)
        .inner_margin(Margin::same(18))
        .shadow(egui::epaint::Shadow {
            offset: [0, 18],
            blur: 42,
            spread: 0,
            color: Color32::from_black_alpha(150),
        });
    egui::Modal::new(egui::Id::unique("hmflow_summary_modal"))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(820.0);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Resumen")
                            .size(20.0)
                            .family(egui::FontFamily::Name(std::sync::Arc::from(
                                "InterSemiBold",
                            )))
                            .color(t.text),
                    );
                    ui.label(
                        RichText::new("Valores del diseño en el punto de operación")
                            .size(10.0)
                            .color(t.text_weak),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::icon_button(ui, egui_phosphor::regular::X, "Cerrar").clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("Abrir informe")
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(t.accent)
                        .corner_radius(6.0)
                        .min_size(vec2(128.0, 28.0)),
                    )
                    .clicked()
                {
                    report = true;
                }
                if ui
                    .add(
                        egui::Button::new(RichText::new("Copiar resumen").size(10.0).color(t.text))
                            .fill(t.panel_alt)
                            .stroke(Stroke::new(1.0, t.border))
                            .corner_radius(6.0)
                            .min_size(vec2(128.0, 28.0)),
                    )
                    .clicked()
                {
                    copy = true;
                }
            });
            ui.add_space(8.0);
            egui::ScrollArea::vertical()
                .id_salt("hmflow_summary_scroll")
                .auto_shrink([false, false])
                .min_scrolled_height(430.0)
                .max_height(430.0)
                .show(ui, |ui| {
                    for (title, rows) in &groups {
                        ui.label(
                            RichText::new(*title)
                                .size(11.5)
                                .family(egui::FontFamily::Name(std::sync::Arc::from(
                                    "InterSemiBold",
                                )))
                                .color(t.accent),
                        );
                        ui.add_space(3.0);
                        egui::Grid::new(format!("hmflow_summary_{title}"))
                            .num_columns(2)
                            .spacing([16.0, 3.0])
                            .show(ui, |ui| {
                                for (label, value) in rows {
                                    ui.label(RichText::new(*label).size(9.5).color(t.text_weak));
                                    ui.label(RichText::new(value).size(10.0).color(t.text));
                                    ui.end_row();
                                }
                            });
                        ui.add_space(10.0);
                    }
                });
        });

    if close {
        app.state.summary_open = false;
    } else if report {
        app.state.open_report();
    } else if copy {
        let mut text = String::new();
        for (title, rows) in &groups {
            text.push_str(title);
            text.push('\n');
            for (label, value) in rows {
                text.push_str(&format!("  {label}: {value}\n"));
            }
            text.push('\n');
        }
        ctx.copy_text(text);
        app.state.say("Resumen copiado al portapapeles.");
    }
}

fn groups(workspace: &crate::project::Workspace) -> Vec<Group> {
    let analysis = &workspace.analysis;
    let result = &analysis.result;
    let mechanics = analysis.mechanics.as_ref().ok();
    let geometry = analysis.geometry.as_ref().ok();
    let mut groups: Vec<Group> = Vec::new();

    groups.push((
        "Hidráulica",
        vec![
            (
                "Caudal Q",
                format!("{:.1} m³/h", analysis.input.q.si * 3600.0),
            ),
            ("Altura H", format!("{:.2} m", analysis.input.h.si)),
            (
                "Velocidad n",
                format!("{:.0} rpm", analysis.input.n.si * 60.0),
            ),
            ("nq", format!("{:.1}", result.nq)),
            ("η", format!("{:.1} %", result.eta * 100.0)),
            ("ηh", format!("{:.1} %", result.eta_h * 100.0)),
            ("ηv", format!("{:.1} %", result.eta_v * 100.0)),
            ("NPSHr", format!("{:.2} m", result.npshr_design.si)),
            ("P eje", format!("{:.1} kW", result.p_shaft.si / 1000.0)),
            ("P máx", format!("{:.1} kW", result.p_max.si / 1000.0)),
            (
                "H a válvula cerrada",
                format!("{:.2} m", result.shutoff_head.si),
            ),
        ],
    ));

    groups.push((
        "Rodete",
        vec![
            ("D2", format!("{:.0} mm", result.d2.si * 1000.0)),
            ("D1", format!("{:.0} mm", result.d1.si * 1000.0)),
            ("b2", format!("{:.1} mm", result.b2.si * 1000.0)),
            ("b1", format!("{:.1} mm", result.b1.si * 1000.0)),
            ("Z", result.selection.blade_count.to_string()),
            ("β1", format!("{:.1}°", result.beta1b.to_degrees())),
            ("β2", format!("{:.1}°", result.selection.beta2_deg)),
            (
                "φ",
                geometry
                    .map(|geometry| format!("{:.0}°", geometry.impeller.wrap_angle.to_degrees()))
                    .unwrap_or_else(|| "—".to_string()),
            ),
            ("u2", format!("{:.1} m/s", result.u2.si)),
            ("cm2", format!("{:.2} m/s", result.cm2.si)),
        ],
    ));

    let mut mechanical = vec![
        ("Par", format!("{:.0} N·m", result.torque.si)),
        (
            "Eje mínimo",
            mechanics
                .map(|mechanics| format!("{:.1} mm", mechanics.shaft_min_diameter * 1000.0))
                .unwrap_or_else(|| "—".to_string()),
        ),
        (
            "Cubo",
            mechanics
                .map(|mechanics| format!("{:.0} mm", mechanics.hub_diameter * 1000.0))
                .unwrap_or_else(|| "—".to_string()),
        ),
        (
            "Álabe",
            mechanics
                .map(|mechanics| format!("{:.1} mm", mechanics.blade_thickness * 1000.0))
                .unwrap_or_else(|| "—".to_string()),
        ),
        (
            "Tapa",
            mechanics
                .map(|mechanics| format!("{:.1} mm", mechanics.shroud_thickness * 1000.0))
                .unwrap_or_else(|| "—".to_string()),
        ),
    ];
    if let Some(mechanics) = mechanics {
        mechanical.push((
            "Empuje axial",
            format!(
                "{:.0}…{:.0} N",
                mechanics.axial_thrust.0, mechanics.axial_thrust.1
            ),
        ));
        mechanical.push((
            "Empuje radial",
            format!("{:.0} N", mechanics.radial_thrust_design),
        ));
        mechanical.push((
            "Motor",
            mechanics
                .motor_rating
                .map(|rating| format!("{:.1} kW", rating / 1000.0))
                .unwrap_or_else(|| format!("{:.1} kW mínimo", mechanics.driver_power / 1000.0)),
        ));
    }
    groups.push(("Mecánica", mechanical));

    let mut volute = vec![
        (
            "Ancho",
            format!("{:.1} mm", result.volute.width.si * 1000.0),
        ),
        (
            "Radio base",
            format!("{:.1} mm", result.volute.base_radius.si * 1000.0),
        ),
        (
            "Velocidad de entrada",
            format!("{:.2} m/s", result.volute.inlet_velocity.si),
        ),
        (
            "Tipo",
            match result.volute.wrap_deg {
                Some(wrap) => format!("doble · {wrap:.0}°"),
                None => "simple".to_string(),
            },
        ),
    ];
    if let Some(model) = &result.model_volute {
        volute.push((
            "Garganta",
            format!("{:.1} mm", model.throat_diameter.si * 1000.0),
        ));
        volute.push((
            "Radio exterior",
            format!("{:.1} mm", model.outer_radius.si * 1000.0),
        ));
    }
    groups.push(("Voluta", volute));
    groups
}
