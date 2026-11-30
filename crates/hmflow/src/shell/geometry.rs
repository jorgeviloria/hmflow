//! Vistas 2D exactas: corte meridional y planta, tal como los da el motor.

use eframe::egui;
use egui::{Color32, FontId, Margin, RichText, Sense, Stroke, pos2, vec2};
use hm_design::geometry::Fiber;
use hm_design::meridional_flow::{MeridionalFlow, VelocityTriangle};
use hm_design::plan::PlanCurve;

use crate::app::App;
use crate::kit::{tokens, widgets};
use crate::state::GeometryTab;

const POTENTIAL_LABEL: &str = "Potencial (diseño)";

/// Un dibujo de ingeniería: dos hues (agua y cobre) y grises de referencia.
/// Los álabes comparten color porque son copias del mismo perfil.
pub(crate) fn style(name: &str, t: &tokens::Tokens) -> (Color32, f32) {
    match name {
        "Tapa delantera" => (t.accent, 1.8),
        "Tapa trasera" => (t.copper, 1.8),
        "D1" => (t.text_weak.gamma_multiply(0.75), 1.0),
        "D2" => (t.text_weak, 1.2),
        "Lengua" => (t.text_weak.gamma_multiply(0.65), 1.0),
        "Voluta" => (t.text_weak.gamma_multiply(0.65), 1.4),
        "Borde de ataque" | "Borde de salida" => (t.text_weak, 1.2),
        name if name.starts_with("Área efectiva") => (t.accent.gamma_multiply(0.75), 1.3),
        name if name.starts_with(POTENTIAL_LABEL) => (t.copper, 1.3),
        name if name.starts_with("Álabe") => (t.copper, 1.35),
        _ => (t.text_weak, 1.2),
    }
}

pub(crate) fn show(app: &mut App, ctx: &egui::Context) {
    if !app.state.geometry_open {
        return;
    }
    let t = tokens::of(ctx);
    if app.state.project.is_none() {
        app.state.geometry_open = false;
        return;
    }
    let tab = app.state.geometry_tab;
    let meridian = app.state.meridian.clone();
    let plan = app.state.plan.as_ref().map(crate::project::impeller_plan);
    let impeller = app
        .state
        .project
        .as_ref()
        .and_then(|project| Some(&project.analysis.geometry.as_ref().ok()?.impeller));
    let flow = impeller.and_then(|impeller| impeller.meridional_flow.as_ref());
    let potential = impeller.and_then(|impeller| impeller.potential_meridional_flow.as_ref());
    let potential_flow = potential.and_then(|solution| solution.as_ref().ok());
    let meridian_curves = meridian.as_ref().map(|model| {
        let mut curves = model.curves.clone();
        if tab == GeometryTab::Meridian && flow.is_some() {
            let channel = model.blade_meridian();
            for (name, solution) in [("Área efectiva", flow), (POTENTIAL_LABEL, potential_flow)] {
                let Some(solution) = solution else { continue };
                if channel.stations.len() != solution.stations.len() {
                    continue;
                }
                curves.extend([0.25, 0.5, 0.75].map(|fraction| {
                    PlanCurve {
                        name: format!("{name} · {:.0} % Qth", fraction * 100.0),
                        points: (0..solution.stations.len())
                            .map(|i| solution.point(&channel, i, fraction))
                            .collect(),
                    }
                }));
            }
        }
        curves
    });
    let mut close = false;
    let mut edit = false;
    let mut export = false;
    let mut export_both = false;
    let mut chosen = tab;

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
    egui::Modal::new(egui::Id::unique("hmflow_geometry_modal"))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(920.0);
            let curves: Option<&[hm_design::plan::PlanCurve]> = match tab {
                GeometryTab::Meridian => meridian_curves.as_deref(),
                GeometryTab::Plan => plan.as_ref().map(|model| model.curves.as_slice()),
            };
            let fingerprint = match tab {
                GeometryTab::Meridian => meridian.as_ref().map(|model| model.fingerprint_text()),
                GeometryTab::Plan => plan.as_ref().map(|model| model.fingerprint_text()),
            };
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Geometría 2D")
                            .size(20.0)
                            .family(egui::FontFamily::Name(std::sync::Arc::from(
                                "InterSemiBold",
                            )))
                            .color(t.text),
                    );
                    ui.label(
                        RichText::new(match (curves, &fingerprint) {
                            (Some(curves), Some(fingerprint)) => {
                                format!("{} curvas · huella {fingerprint}", curves.len())
                            }
                            _ => "Sin geometría".to_string(),
                        })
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
                for (candidate, label) in [
                    (GeometryTab::Meridian, "Meridiano"),
                    (GeometryTab::Plan, "Planta"),
                ] {
                    let selected = chosen == candidate;
                    if ui
                        .add(
                            egui::Button::new(RichText::new(label).size(10.5).color(if selected {
                                Color32::WHITE
                            } else {
                                t.text
                            }))
                            .fill(if selected { t.accent } else { t.panel_alt })
                            .stroke(Stroke::new(1.0, t.border))
                            .corner_radius(6.0)
                            .min_size(vec2(112.0, 28.0)),
                        )
                        .clicked()
                    {
                        chosen = candidate;
                    }
                }
                if chosen == GeometryTab::Meridian
                    && ui
                        .add(
                            egui::Button::new(
                                RichText::new("Editar meridiano").size(10.0).color(t.text),
                            )
                            .fill(t.panel_alt)
                            .stroke(Stroke::new(1.0, t.border))
                            .corner_radius(6.0)
                            .min_size(vec2(132.0, 28.0)),
                        )
                        .clicked()
                {
                    edit = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Exportar CSV…")
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(t.accent)
                            .corner_radius(6.0)
                            .min_size(vec2(128.0, 28.0)),
                        )
                        .clicked()
                    {
                        export = true;
                    }
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Exportar ambos…").size(10.0).color(t.text),
                            )
                            .fill(t.panel_alt)
                            .stroke(Stroke::new(1.0, t.border))
                            .corner_radius(6.0)
                            .min_size(vec2(128.0, 28.0)),
                        )
                        .clicked()
                    {
                        export_both = true;
                    }
                });
            });
            ui.add_space(8.0);
            let width = ui.available_width();
            let height = if tab == GeometryTab::Meridian && flow.is_some() {
                330.0
            } else {
                470.0
            };
            let size = vec2(width, height);
            match (tab, curves) {
                (GeometryTab::Meridian, Some(curves)) => {
                    canvas(ui, size, curves, "z (mm)", "r (mm)", t)
                }
                (GeometryTab::Plan, Some(curves)) => {
                    canvas(ui, size, curves, "x (mm)", "y (mm)", t)
                }
                _ => {
                    ui.label(
                        RichText::new("El motor no devolvió la geometría de esta vista.")
                            .size(11.0)
                            .color(t.text_weak),
                    );
                }
            }
            if let Some(curves) = curves {
                ui.add_space(6.0);
                legend(ui, curves, t);
            }
            if tab == GeometryTab::Meridian
                && let Some(flow) = flow
            {
                section_triangles(ui, flow, potential_flow, t);
                if let Some(Err(error)) = potential {
                    ui.label(
                        RichText::new(format!("Diseño por área efectiva. {error}"))
                            .color(t.text_weak),
                    );
                }
            }
            ui.add_space(4.0);
            ui.label(
                RichText::new(match tab {
                    GeometryTab::Meridian => {
                        "Puntos exactos de hm-engine, en milímetros. Esta vista es la fuente \
                         de cotas; el 3D es ilustrativo."
                    }
                    GeometryTab::Plan => {
                        "Solo el impulsor: D1, D2 y álabes. La voluta calculada y su lengua \
                         se mostrarán cuando la voluta tenga sólido."
                    }
                })
                .size(9.0)
                .color(t.text_weak),
            );
        });

    if close {
        app.state.geometry_open = false;
    } else if chosen != tab {
        app.state.select_geometry(chosen);
    } else if edit {
        app.state.open_meridian_sketch();
    } else if export {
        app.state.export_geometry(chosen);
    } else if export_both {
        app.state.export_both_geometry();
    }
}

fn section_triangles(
    ui: &mut egui::Ui,
    flow: &MeridionalFlow,
    potential: Option<&MeridionalFlow>,
    t: &tokens::Tokens,
) {
    ui.collapsing("Triángulos por sección", |ui| {
        let id = ui.scope_id().with("triangle_fiber");
        let mut fiber = ui
            .data(|data| data.get_temp::<Fiber>(id))
            .unwrap_or(Fiber::Mean);
        if flow.triangles(fiber).is_none() {
            fiber = Fiber::Mean;
        }
        let label = |fiber| match fiber {
            Fiber::Hub => "Cubo",
            Fiber::Quarter => "25 % del caudal",
            Fiber::Mean => "50 % del caudal",
            Fiber::ThreeQuarter => "75 % del caudal",
            Fiber::Shroud => "Tapa",
        };
        egui::ComboBox::from_id_salt(id)
            .selected_text(label(fiber))
            .show_ui(ui, |ui| {
                for section in Fiber::SECTIONS {
                    if flow.triangles(section).is_some() {
                        ui.selectable_value(&mut fiber, section, label(section));
                    }
                }
            });
        ui.data_mut(|data| data.insert_temp(id, fiber));
        let Some(reference) = flow.triangles(fiber) else {
            return;
        };
        let comparison = potential.and_then(|solution| solution.triangles(fiber));
        let model_id = ui.scope_id().with("triangle_model_potential");
        let mut show_potential = ui.data(|data| data.get_temp::<bool>(model_id)).unwrap_or(true);
        let pair = if let Some(comparison) = comparison {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut show_potential, false, "Área efectiva");
                ui.selectable_value(&mut show_potential, true, POTENTIAL_LABEL);
            });
            ui.data_mut(|data| data.insert_temp(model_id, show_potential));
            if show_potential { comparison } else { reference }
        } else {
            ui.strong("Área efectiva");
            reference
        };
        ui.columns(2, |columns| {
            let proposed = comparison.is_some() && !show_potential;
            velocity_triangle(&mut columns[0], "Ataque", pair.inlet, proposed, t);
            velocity_triangle(&mut columns[1], "Descarga", pair.outlet, false, t);
            if let Some(comparison) = comparison {
                for (column, base, solved) in [
                    (0, reference.inlet, comparison.inlet),
                    (1, reference.outlet, comparison.outlet),
                ] {
                    columns[column].label(format!(
                        "Potencial − área efectiva  Δr {:+.2} mm · ΔCm {:+.2} m/s · Δβ flujo {:+.2}°",
                        (solved.radius_m - base.radius_m) * 1000.0,
                        solved.cm - base.cm,
                        (solved.beta_flow - base.beta_flow).to_degrees(),
                    ));
                }
            }
        });
    });
}

fn velocity_triangle(
    ui: &mut egui::Ui,
    label: &str,
    v: VelocityTriangle,
    proposed: bool,
    t: &tokens::Tokens,
) {
    ui.strong(label);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 82.0), Sense::hover());
    let left = v.cu.min(0.0);
    let right = v.u.max(v.cu);
    let scale = ((f64::from(rect.width()) - 28.0) / (right - left)).min(50.0 / v.cm) as f32;
    let origin = pos2(
        rect.left() + 14.0 - left as f32 * scale,
        rect.bottom() - 19.0,
    );
    let absolute = vec2(v.cu as f32 * scale, -v.cm as f32 * scale);
    let peripheral = vec2(v.u as f32 * scale, 0.0);
    let painter = ui.painter();
    for (start, vector, color, name) in [
        (origin, absolute, t.accent, "c"),
        (origin + peripheral, absolute - peripheral, t.copper, "w"),
        (origin, peripheral, t.text_weak, "u"),
    ] {
        painter.arrow(start, vector, Stroke::new(1.4, color));
        painter.text(
            start + vector * 0.5,
            egui::Align2::CENTER_TOP,
            name,
            FontId::proportional(10.0),
            color,
        );
    }
    ui.label(format!(
        "r {:.1} mm · Cm {:.2} · Cu {:.2} · U {:.2} m/s",
        v.radius_m * 1000.0,
        v.cm,
        v.cu,
        v.u
    ));
    let slip = v
        .slip
        .map_or(String::new(), |gamma| format!(" · γ {gamma:.3}"));
    let metal = if proposed {
        "β metal propuesto"
    } else {
        "β metal"
    };
    ui.label(format!(
        "β flujo {:.1}° · {metal} {:.1}° · τ {:.3}{slip}",
        v.beta_flow.to_degrees(),
        v.beta_blade.to_degrees(),
        v.tau,
    ));
}

pub(crate) fn canvas(
    ui: &mut egui::Ui,
    size: egui::Vec2,
    curves: &[hm_design::plan::PlanCurve],
    x_label: &str,
    y_label: &str,
    t: &tokens::Tokens,
) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 8.0, t.viewport);
    let plot = egui::Rect::from_min_max(
        pos2(rect.left() + 48.0, rect.top() + 12.0),
        pos2(rect.right() - 12.0, rect.bottom() - 30.0),
    );
    let mut min = [f64::INFINITY; 2];
    let mut max = [f64::NEG_INFINITY; 2];
    for curve in curves {
        for point in &curve.points {
            for axis in 0..2 {
                min[axis] = min[axis].min(point[axis]);
                max[axis] = max[axis].max(point[axis]);
            }
        }
    }
    if !min[0].is_finite() || !max[0].is_finite() {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "Sin puntos",
            FontId::proportional(11.0),
            t.text_weak,
        );
        return;
    }
    let span = [(max[0] - min[0]).max(1.0e-6), (max[1] - min[1]).max(1.0e-6)];
    let margin = [span[0] * 0.06, span[1] * 0.06];
    min[0] -= margin[0];
    max[0] += margin[0];
    min[1] -= margin[1];
    max[1] += margin[1];
    let span = [max[0] - min[0], max[1] - min[1]];
    let scale = (plot.width() as f64 / span[0]).min(plot.height() as f64 / span[1]);
    let center_x = (plot.left() + plot.right()) as f64 / 2.0;
    let center_y = (plot.top() + plot.bottom()) as f64 / 2.0;
    let mid = [(min[0] + max[0]) / 2.0, (min[1] + max[1]) / 2.0];
    let map = |point: [f64; 2]| {
        pos2(
            (center_x + (point[0] - mid[0]) * scale) as f32,
            (center_y - (point[1] - mid[1]) * scale) as f32,
        )
    };

    for index in 0..=4 {
        let fraction = index as f64 / 4.0;
        let x = plot.left() + plot.width() * fraction as f32;
        let y = plot.top() + plot.height() * fraction as f32;
        painter.line_segment(
            [pos2(x, plot.top()), pos2(x, plot.bottom())],
            Stroke::new(1.0, t.grid),
        );
        painter.line_segment(
            [pos2(plot.left(), y), pos2(plot.right(), y)],
            Stroke::new(1.0, t.grid),
        );
        let x_value = min[0] + span[0] * fraction;
        let y_value = max[1] - span[1] * fraction;
        painter.text(
            pos2(x, plot.bottom() + 5.0),
            egui::Align2::CENTER_TOP,
            format!("{x_value:.0}"),
            FontId::proportional(8.0),
            t.text_weak,
        );
        painter.text(
            pos2(plot.left() - 6.0, y),
            egui::Align2::RIGHT_CENTER,
            format!("{y_value:.0}"),
            FontId::proportional(8.0),
            t.text_weak,
        );
    }

    if min[0] <= 0.0 && max[0] >= 0.0 {
        let x = map([0.0, min[1]]).x;
        painter.line_segment(
            [pos2(x, plot.top()), pos2(x, plot.bottom())],
            Stroke::new(1.0, t.text_weak.gamma_multiply(0.45)),
        );
    }
    if min[1] <= 0.0 && max[1] >= 0.0 {
        let y = map([min[0], 0.0]).y;
        painter.line_segment(
            [pos2(plot.left(), y), pos2(plot.right(), y)],
            Stroke::new(1.0, t.text_weak.gamma_multiply(0.45)),
        );
    }

    for curve in curves {
        if curve.points.len() < 2 {
            continue;
        }
        let (color, width) = style(&curve.name, t);
        let points: Vec<egui::Pos2> = curve.points.iter().map(|point| map(*point)).collect();
        let stroke = Stroke::new(width, color);
        if curve.name.starts_with(POTENTIAL_LABEL) {
            painter.extend(egui::Shape::dashed_line(&points, stroke, 6.0, 3.5));
        } else {
            painter.add(egui::Shape::line(points, stroke));
        }
    }

    painter.text(
        pos2(plot.left() + 6.0, plot.top() + 6.0),
        egui::Align2::LEFT_TOP,
        y_label,
        FontId::proportional(9.0),
        t.text_weak,
    );
    painter.text(
        pos2(plot.right() - 6.0, plot.bottom() - 6.0),
        egui::Align2::RIGHT_BOTTOM,
        x_label,
        FontId::proportional(9.0),
        t.text_weak,
    );
}

fn legend(ui: &mut egui::Ui, curves: &[hm_design::plan::PlanCurve], t: &tokens::Tokens) {
    let blades = curves
        .iter()
        .filter(|curve| curve.name.starts_with("Álabe"))
        .count();
    let mut entries: Vec<(String, Color32)> = Vec::new();
    for curve in curves {
        let (label, color) = if curve.name.starts_with("Álabe") {
            (
                if blades == 1 {
                    "Álabe".to_string()
                } else {
                    format!("Álabes · {blades}")
                },
                style(&curve.name, t).0,
            )
        } else if matches!(curve.name.as_str(), "D1" | "D2") {
            ("D1 · D2".to_string(), style("D2", t).0)
        } else if matches!(curve.name.as_str(), "Borde de ataque" | "Borde de salida") {
            (
                "Bordes de ataque y salida".to_string(),
                style("Borde de ataque", t).0,
            )
        } else {
            (curve.name.clone(), style(&curve.name, t).0)
        };
        if !entries.iter().any(|(existing, _)| existing == &label) {
            entries.push((label, color));
        }
    }
    ui.horizontal_wrapped(|ui| {
        for (label, color) in entries {
            ui.label(RichText::new("■").size(8.0).color(color));
            ui.label(RichText::new(label).size(8.5).color(t.text_weak));
            ui.add_space(6.0);
        }
    });
}
