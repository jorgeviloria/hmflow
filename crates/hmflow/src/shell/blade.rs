//! Editor de líneas medias y flujo entre álabes.

use eframe::egui;
use egui::{Color32, FontId, Margin, RichText, Sense, Stroke, pos2, vec2};
use hm_design::geometry::Fiber;
use hm_engine::DesignEdits;

use super::{blade_edges, blade_flow};
use crate::app::App;
use crate::kit::{tokens, widgets};
use crate::project::{BladeCurve, BladePreview};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum BladeTab {
    Properties,
    #[default]
    MeanLines,
    Edges,
    FlowAndDiagnostics,
}

impl BladeTab {
    fn title(self) -> &'static str {
        match self {
            Self::Properties => "Propiedades",
            Self::MeanLines => "Líneas medias",
            Self::Edges => "Perfiles y bordes",
            Self::FlowAndDiagnostics => "Flujo y diagnósticos",
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
enum CurveView {
    #[default]
    ConformalTM,
    Beta,
    BladeLoading,
    PeripheralZT,
    CurvatureAndLean,
}

#[derive(Clone, Copy, Default)]
struct ModalView {
    curve: CurveView,
    selected_span: usize,
    dragging_handle: Option<u8>,
    edges: blade_edges::View,
}

enum Action {
    Close,
    Preview,
    Apply,
    Reset,
}

pub(crate) fn show(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let view_id = egui::Id::unique("hmflow_blade_view");
    if !app.state.blade_open {
        ctx.data_mut(|data| data.remove::<ModalView>(view_id));
        return;
    }
    let t = tokens::of(&ctx);
    let Some(workspace) = &app.state.project else {
        app.state.close_blade_editor();
        return;
    };
    let result = &workspace.analysis.result;
    let mut summary = format!(
        "{} álabes  ·  D₂ {:.0} mm  ·  β₂ {:.1}°",
        result.selection.blade_count,
        result.d2.si * 1000.0,
        result.selection.beta2_deg,
    );

    let mut view = ctx
        .data(|data| data.get_temp::<ModalView>(view_id))
        .unwrap_or_default();
    let mut edits = app.state.blade_edits.clone();
    let special = edits.blade_setup.special;
    if let Some(rotor) = special {
        let family = rotor.law.family();
        summary = format!(
            "{} · {} · Ø {:.1} mm · {} álabes",
            family.label(),
            family.shape_label(),
            rotor.diameter_mm,
            rotor.blade_count
        );
    }
    let mut active_tab = app.state.blade_tab;
    if special.is_some() && !matches!(active_tab, BladeTab::Properties | BladeTab::MeanLines) {
        active_tab = BladeTab::Properties;
    }
    let mixed_flow = hm_design::resolve_blade_shape(
        edits.blade_setup.shape,
        result.nq,
        edits.blade_setup.slip_model,
    )
    .is_3d();
    let preview = app.state.blade_preview.as_ref();
    let errors = &app.state.blade_errors;
    let mut selection = Selection {
        fiber: app.state.blade_fiber,
        station: app.state.blade_station,
    };
    let mut action = None;

    // Panel lateral acoplado al visor 3D principal (Fase 6: reemplaza al modal bloqueante).
    let panel_frame = egui::Frame::new()
        .fill(t.panel)
        .stroke(Stroke::new(1.0, t.border))
        .inner_margin(Margin::symmetric(14, 12));
    let default_w = if active_tab == BladeTab::MeanLines {
        680.0
    } else {
        480.0
    };
    egui::Panel::right(("hmflow_blade_panel", active_tab as u8))
        .resizable(true)
        .default_size(default_w)
        .size_range(440.0..=960.0)
        .frame(panel_frame)
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("Álabe · {}", active_tab.title()))
                                .size(17.5)
                                .strong()
                                .color(t.text),
                        );
                        ui.add_space(4.0);
                        let badge_text = if special.is_some() {
                            "Rotor manual"
                        } else {
                            "ConformalTM"
                        };
                        let badge = egui::Button::new(
                            RichText::new(badge_text).size(9.5).color(t.accent),
                        )
                        .fill(t.accent.gamma_multiply(0.12))
                        .stroke(Stroke::new(1.0, t.accent.gamma_multiply(0.35)))
                        .corner_radius(5.0)
                        .sense(egui::Sense::hover());
                        ui.add(badge);
                    });
                    ui.add_space(4.0);
                    if special.is_some() {
                        ui.label(RichText::new(summary).size(10.5).color(t.text_weak));
                    } else {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                            for (k, v) in [
                                ("Z", format!("{}", result.selection.blade_count)),
                                ("D₂", format!("{:.0} mm", result.d2.si * 1000.0)),
                                ("β₂", format!("{:.1}°", result.selection.beta2_deg)),
                                ("nq", format!("{:.1}", result.nq)),
                            ] {
                                let chip = egui::Frame::new()
                                    .fill(t.panel_alt)
                                    .stroke(Stroke::new(1.0, t.border))
                                    .corner_radius(5.0)
                                    .inner_margin(Margin::symmetric(7, 3));
                                chip.show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 4.0;
                                        ui.label(RichText::new(k).size(9.5).color(t.text_weak));
                                        ui.label(RichText::new(v).size(10.0).strong().color(t.text));
                                    });
                                });
                            }
                        });
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    if widgets::icon_button(ui, egui_phosphor::regular::X, "Cerrar").clicked() {
                        action = Some(Action::Close);
                    }
                });
            });
            ui.add_space(6.0);
            ui.separator();
            ui.add_space(8.0);

            let height = (ui.available_height() - 48.0).max(160.0);
            for error in errors {
                ui.label(RichText::new(error).size(11.0).color(t.error));
            }
            if active_tab == BladeTab::MeanLines {
                let two_cols = ui.available_width() >= 620.0;
                if two_cols {
                    let card_h = (height - 16.0).max(200.0);
                    let plot_h = (card_h - 122.0).clamp(200.0, 360.0);
                    ui.allocate_ui_with_layout(
                        vec2(ui.available_width(), height),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.columns(2, |cols| {
                                let card_frame = egui::Frame::new()
                                    .fill(t.panel_alt)
                                    .stroke(Stroke::new(1.0, t.border))
                                    .corner_radius(8.0)
                                    .inner_margin(Margin::same(10));

                                card_frame.show(&mut cols[0], |ui| {
                                    ui.set_min_height(card_h);
                                    ui.set_max_height(card_h);
                                    ui.set_min_width(ui.available_width());
                                    if let Some(preview) = preview {
                                        if !preview.curves.is_empty()
                                            && view.selected_span >= preview.curves.len()
                                        {
                                            view.selected_span = preview.curves.len() / 2;
                                        }
                                        if let Some(c) = preview.curves.get(view.selected_span) {
                                            selection.fiber = c.fiber;
                                        }
                                        interactive_curves(
                                            ui,
                                            preview,
                                            &mut edits,
                                            mixed_flow,
                                            result.selection.blade_count,
                                            &mut selection,
                                            &mut view,
                                            &mut action,
                                            plot_h,
                                            t,
                                        );
                                    }
                                });

                                card_frame.show(&mut cols[1], |ui| {
                                    ui.set_min_height(card_h);
                                    ui.set_max_height(card_h);
                                    ui.set_min_width(ui.available_width());
                                    egui::ScrollArea::vertical()
                                        .id_salt(("hmflow_blade_content", active_tab as u8))
                                        .auto_shrink([false, false])
                                        .max_height(card_h)
                                        .show(ui, |ui| {
                                            if special.is_none() {
                                                let n_curves =
                                                    preview.map_or(5, |p| p.curves.len().max(1));
                                                mean_line_controls(
                                                    ui,
                                                    &mut edits,
                                                    mixed_flow,
                                                    view.selected_span,
                                                    n_curves,
                                                    preview,
                                                    &mut view.curve,
                                                    &mut action,
                                                    t,
                                                );
                                            }
                                        });
                                });
                            });
                        },
                    );
                } else {
                    // En ventanas estrechas, apila gráfica y controles.
                    let plot_h = (height * 0.43).clamp(210.0, 290.0);
                    if let Some(preview) = preview {
                        if !preview.curves.is_empty() && view.selected_span >= preview.curves.len()
                        {
                            view.selected_span = preview.curves.len() / 2;
                        }
                        if let Some(c) = preview.curves.get(view.selected_span) {
                            selection.fiber = c.fiber;
                        }
                        interactive_curves(
                            ui,
                            preview,
                            &mut edits,
                            mixed_flow,
                            result.selection.blade_count,
                            &mut selection,
                            &mut view,
                            &mut action,
                            plot_h,
                            t,
                        );
                        ui.add_space(6.0);
                        ui.separator();
                        ui.add_space(6.0);
                    }
                    let controls_h = (ui.available_height() - 48.0).max(120.0);
                    egui::ScrollArea::vertical()
                        .id_salt(("hmflow_blade_content", active_tab as u8))
                        .auto_shrink([false, false])
                        .max_height(controls_h)
                        .show(ui, |ui| {
                            if special.is_none() {
                                let n_curves = preview.map_or(5, |p| p.curves.len().max(1));
                                mean_line_controls(
                                    ui,
                                    &mut edits,
                                    mixed_flow,
                                    view.selected_span,
                                    n_curves,
                                    preview,
                                    &mut view.curve,
                                    &mut action,
                                    t,
                                );
                            }
                        });
                }
            } else {
                egui::ScrollArea::vertical()
                    .id_salt(("hmflow_blade_content", active_tab as u8))
                    .auto_shrink([false, false])
                    .max_height(height)
                    .show(ui, |ui| match active_tab {
                        BladeTab::Properties => {
                            let outlet = preview.and_then(|p| p.outlet).or_else(|| {
                                workspace
                                    .analysis
                                    .meridian
                                    .as_ref()
                                    .ok()
                                    .map(|model| model.outlet())
                            });
                            setup(ui, &mut edits, workspace, outlet, &mut action, t);
                        }
                        BladeTab::MeanLines => {}
                        BladeTab::Edges => {
                            let before = edits.blade_edges.clone();
                            blade_edges::show(
                                ui,
                                &mut view.edges,
                                &mut edits.blade_edges,
                                preview,
                                height,
                                t,
                            );
                            if edits.blade_edges != before {
                                action = Some(Action::Preview);
                            }
                        }
                        BladeTab::FlowAndDiagnostics => {
                            if let Some(preview) = preview {
                                flow(
                                    ui,
                                    preview,
                                    &mut selection,
                                    (height * 0.65).clamp(210.0, 380.0),
                                    t,
                                );
                                ui.add_space(10.0);
                            }
                            blade_diagnostics_summary(ui, workspace, t);
                        }
                    });
            }

            ui.add_space(6.0);
            ui.separator();
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if special.is_none()
                    && ui
                        .add(
                            egui::Button::new(RichText::new("Restablecer").size(11.0).color(t.text_weak))
                                .frame(false)
                                .min_size(vec2(78.0, 30.0)),
                        )
                        .on_hover_text(
                            "Restablece el álabe a los valores automáticos del motor moderno.",
                        )
                        .clicked()
                {
                    action = Some(Action::Reset);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let apply = egui::Button::new(
                        RichText::new("Aplicar").strong().color(Color32::WHITE),
                    )
                    .fill(t.accent)
                    .stroke(Stroke::NONE)
                    .corner_radius(6.0)
                    .min_size(vec2(88.0, 30.0));
                    if ui.add(apply).clicked() {
                        action = Some(Action::Apply);
                    }
                    let preview_button = egui::Button::new(
                        RichText::new("Vista previa").size(11.0).color(t.text),
                    )
                    .fill(t.panel_alt)
                    .stroke(Stroke::new(1.0, t.border))
                    .min_size(vec2(92.0, 30.0))
                    .corner_radius(6.0);
                    if ui
                        .add(preview_button)
                        .on_hover_text("Actualiza la geometría con los parámetros editados.")
                        .clicked()
                    {
                        action = Some(Action::Preview);
                    }
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Cerrar").size(11.0).color(t.text_weak))
                                .frame(false)
                                .min_size(vec2(58.0, 30.0)),
                        )
                        .clicked()
                    {
                        action = Some(Action::Close);
                    }
                });
            });
        });

    ctx.data_mut(|data| data.insert_temp(view_id, view));
    app.state.blade_edits = edits;
    app.state.blade_fiber = selection.fiber;
    app.state.blade_station = selection.station;
    match action {
        Some(Action::Close) => app.state.close_blade_editor(),
        Some(Action::Preview) => {
            app.state.preview_blade();
        }
        Some(Action::Apply) => {
            let manual = workspace.special_rotor().is_some()
                || app.state.blade_edits.blade_setup.special.is_some();
            if app.state.apply_blade() && manual {
                app.frame_project();
            }
        }
        Some(Action::Reset) => app.state.reset_blade(),
        None => {}
    }
}

struct Selection {
    fiber: Option<Fiber>,
    station: Option<usize>,
}

fn choose_section(
    ui: &mut egui::Ui,
    curves: &[&BladeCurve],
    selected: Option<Fiber>,
    selection: &mut Selection,
    t: &tokens::Tokens,
) {
    if let [curve] = curves {
        if let Some(fiber) = curve.fiber {
            ui.label(
                RichText::new(format!("Sección · {}", fiber_name(Some(fiber))))
                    .size(11.0)
                    .color(t.text_weak),
            );
            ui.add_space(7.0);
        }
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Sección").size(11.0).color(t.text_weak));
        for curve in curves {
            let label = RichText::new(fiber_name(curve.fiber)).color(curve_color(curve.fiber, t));
            if ui
                .selectable_label(selected == curve.fiber, label)
                .clicked()
            {
                selection.fiber = curve.fiber;
                selection.station = None;
            }
        }
    });
    ui.add_space(7.0);
}

/// Vista interactiva de curvas de línea media (Bloque B.1/B.4/B.5):
/// - Sin mini-visor 3D duplicado (el visor 3D principal muestra la vista previa en vivo).
/// - 5 vistas ingenieriles: `(t, m)`, `β_B / β_F`, `B'(M)`, `(z, T)` y `κ_tm / Lean λ`.
/// - Arrastre directo de puntos de control (`P1`, `P2`, 5.º punto, `P3/Δφ`, nodos `β(x)` y `B'(M)`).
#[allow(clippy::too_many_arguments)]
fn interactive_curves(
    ui: &mut egui::Ui,
    preview: &BladePreview,
    edits: &mut DesignEdits,
    is_3d: bool,
    blade_count: u32,
    selection: &mut Selection,
    view: &mut ModalView,
    action: &mut Option<Action>,
    plot_height: f32,
    t: &tokens::Tokens,
) {
    let curves = &preview.curves;
    if curves.is_empty() {
        return;
    }
    let n_curves = curves.len();
    if view.selected_span >= n_curves {
        view.selected_span = n_curves / 2;
    }

    // Selector de span (soporta cualquier cantidad 2..=9).
    if n_curves > 1 {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(5.0, 4.0);
            ui.label(RichText::new("Fibra:").size(10.5).color(t.text_weak));
            for (idx, curve) in curves.iter().enumerate() {
                let col = span_color(curve.span_fraction, t);
                let active = view.selected_span == idx;
                let btn = egui::Button::new(
                    RichText::new(&curve.label)
                        .size(10.5)
                        .color(if active { t.text } else { col }),
                )
                .fill(if active { col.gamma_multiply(0.18) } else { t.panel_alt })
                .stroke(Stroke::new(1.0, if active { col } else { t.border }))
                .corner_radius(5.0)
                .min_size(vec2(46.0, 22.0));
                if ui.add(btn).clicked() {
                    view.selected_span = idx;
                    selection.fiber = curve.fiber;
                    selection.station = None;
                }
            }
        });
        ui.add_space(5.0);
    }

    // Selector de vista de gráfica (5 vistas CFturbo).
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for (mode, label) in [
            (CurveView::ConformalTM, "Conforme (t, m)"),
            (CurveView::Beta, "β_B / β_F"),
            (CurveView::BladeLoading, "Carga B'(M)"),
            (CurveView::PeripheralZT, "Periférico (z, T)"),
            (CurveView::CurvatureAndLean, "κ_tm / Lean λ"),
        ] {
            let active = view.curve == mode;
            let btn = egui::Button::new(
                RichText::new(label)
                    .size(10.2)
                    .color(if active { t.accent } else { t.text_weak }),
            )
            .fill(if active { t.accent.gamma_multiply(0.14) } else { t.panel_alt })
            .stroke(Stroke::new(
                1.0,
                if active { t.accent.gamma_multiply(0.55) } else { t.border },
            ))
            .corner_radius(5.0)
            .min_size(vec2(64.0, 22.0));
            if ui.add(btn).clicked() {
                view.curve = mode;
            }
        }
    });
    ui.add_space(6.0);

    match view.curve {
        CurveView::ConformalTM => {
            draw_conformal_tm_chart(
                ui,
                curves,
                edits,
                is_3d,
                selection,
                view,
                action,
                plot_height,
                t,
            );
        }
        CurveView::Beta => {
            draw_beta_chart(
                ui,
                curves,
                edits,
                is_3d,
                selection,
                view,
                action,
                plot_height,
                t,
            );
        }
        CurveView::BladeLoading => {
            draw_loading_chart(
                ui,
                curves,
                edits,
                is_3d,
                view,
                action,
                plot_height,
                t,
            );
        }
        CurveView::PeripheralZT => {
            draw_peripheral_zt_chart(ui, curves, view.selected_span, plot_height, t);
        }
        CurveView::CurvatureAndLean => {
            draw_curvature_lean_chart(
                ui,
                curves,
                &preview.lean_deg,
                view.selected_span,
                plot_height,
                t,
            );
        }
    }

    if let Some(curve) = curves.get(view.selected_span)
        && let (Some(first), Some(last)) = (curve.points.first(), curve.points.last())
    {
        let wrap_deg = last.theta_deg - first.theta_deg;
        let overlap = f64::from(blade_count) * wrap_deg / 360.0;
        let has_inflection = {
            let mut sign = 0_i8;
            let mut inf = false;
            for pt in &curve.points {
                if pt.curvature_tm.abs() <= 1.0e-4 {
                    continue;
                }
                let s = if pt.curvature_tm > 0.0 { 1 } else { -1 };
                if sign != 0 && s != sign {
                    inf = true;
                    break;
                }
                sign = s;
            }
            inf
        };
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!(
                    "{}: β₁ {:.1}° → β₂ {:.1}°  ·  Δφ {:.1}°  ·  Solape {:.2}",
                    curve.label, first.beta_deg, last.beta_deg, wrap_deg, overlap,
                ))
                .size(10.5)
                .color(t.text),
            );
            if has_inflection {
                ui.label(
                    RichText::new("⚠ Inflexión en S")
                        .size(10.5)
                        .color(t.warn),
                );
            } else {
                ui.label(
                    RichText::new("✓ Sin inflexión")
                        .size(10.5)
                        .color(t.ok),
                );
            }
        });
        let hint = match view.curve {
            CurveView::ConformalTM => {
                "Arrastra P1, P2, el punto central o P3 (Δφ) directamente en la gráfica."
            }
            CurveView::Beta => {
                "En modo Ángulo (x, β), arrastra los nodos interiores de β(x) o ajusta tramos G1."
            }
            CurveView::BladeLoading => {
                "En modo Carga inversa (x, B'), arrastra los puntos x₁, x₂ o la pendiente."
            }
            CurveView::PeripheralZT => {
                "Proyección periférica (z, T) en milímetros para evaluar el desarrollo real."
            }
            CurveView::CurvatureAndLean => {
                "Curvatura conforme κ_tm (línea sólida) y ángulo de inclinación lean λ (punteada)."
            }
        };
        ui.label(RichText::new(hint).size(10.0).color(t.text_weak));
    }

    if let Some(index) = selection.station
        && let Some(point) = curves
            .get(view.selected_span)
            .and_then(|curve| curve.points.get(index))
    {
        ui.add_space(4.0);
        let bf = point
            .beta_flow_deg
            .map_or_else(String::new, |v| format!(" · β_F {v:.2}°"));
        let bp = point
            .loading_b_prime
            .map_or_else(String::new, |v| format!(" · B' {v:.2}"));
        ui.label(
            RichText::new(format!(
                "Estación {}  ·  m {:.3}  ·  θ {:.2}°  ·  β_B {:.2}°{bf}{bp}  ·  κ {:.2}",
                index + 1,
                point.m,
                point.theta_deg,
                point.beta_deg,
                point.curvature_tm,
            ))
            .size(10.5)
            .color(t.text_weak),
        );
    }
}

/// Resuelve qué índice dentro de `conformal_spans`/`angle_spans`/`loading_spans`
/// corresponde al span seleccionado en la UI según `SpanCoupling`.
fn active_span_param_slot(
    coupling: hm_design::SpanCoupling,
    is_3d: bool,
    selected_span: usize,
    n_curves: usize,
) -> (usize, usize, &'static str) {
    if !is_3d || n_curves <= 1 {
        return (0, 1, "2D");
    }
    match coupling {
        hm_design::SpanCoupling::Linear => {
            if selected_span * 2 >= n_curves {
                (1, 2, "Tapa (acoplado lineal)")
            } else {
                (0, 2, "Cubo (acoplado lineal)")
            }
        }
        hm_design::SpanCoupling::Independent => {
            let tag = if selected_span == 0 {
                "Cubo"
            } else if selected_span + 1 == n_curves {
                "Tapa"
            } else {
                "Span interior"
            };
            (selected_span, n_curves, tag)
        }
    }
}

fn ensure_len<T: Clone + Default>(vec: &mut Vec<T>, target: usize) {
    if vec.is_empty() {
        vec.push(T::default());
    }
    while vec.len() < target {
        let fill = vec.last().cloned().unwrap_or_default();
        vec.push(fill);
    }
}

/// Gráfica `(t, m)` con polígono de control y arrastre directo de `P1`, `P2`, `P_central` y `P3 (Δφ)`.
#[allow(clippy::too_many_arguments)]
fn draw_conformal_tm_chart(
    ui: &mut egui::Ui,
    curves: &[BladeCurve],
    edits: &mut DesignEdits,
    is_3d: bool,
    selection: &mut Selection,
    view: &mut ModalView,
    action: &mut Option<Action>,
    height: f32,
    t: &tokens::Tokens,
) {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 8.0, t.panel_alt);
    let plot = egui::Rect::from_min_max(
        pos2(rect.left() + 42.0, rect.top() + 22.0),
        pos2(rect.right() - 16.0, rect.bottom() - 20.0),
    );

    let (mut m_max, mut y_min, mut y_max) = (0.0_f64, f64::INFINITY, f64::NEG_INFINITY);
    for point in curves.iter().flat_map(|c| &c.points) {
        m_max = m_max.max(point.m);
        y_min = y_min.min(point.theta_deg);
        y_max = y_max.max(point.theta_deg);
    }
    if m_max <= 0.0 || !y_min.is_finite() || !y_max.is_finite() {
        return;
    }
    let pad = ((y_max - y_min) * 0.14).max(4.0);
    y_min -= pad;
    y_max += pad;
    let map = |m: f64, theta_deg: f64| {
        pos2(
            plot.left() + (m / m_max) as f32 * plot.width(),
            plot.bottom() - ((theta_deg - y_min) / (y_max - y_min)) as f32 * plot.height(),
        )
    };
    let unmap = |p: egui::Pos2| -> (f64, f64) {
        let m = (((p.x - plot.left()) / plot.width().max(1.0)) as f64) * m_max;
        let th = y_min + (((plot.bottom() - p.y) / plot.height().max(1.0)) as f64) * (y_max - y_min);
        (m, th)
    };

    draw_grid(&painter, rect, plot, "θ [°]", "m conforme", 0.0, m_max, y_min, y_max, t);

    // Dibujar todas las curvas de span.
    for (idx, curve) in curves.iter().enumerate() {
        let col = span_color(curve.span_fraction, t);
        let stroke = if idx == view.selected_span {
            Stroke::new(2.2, col)
        } else {
            Stroke::new(1.1, col.gamma_multiply(0.55))
        };
        let pts: Vec<_> = curve
            .points
            .iter()
            .map(|p| map(p.m, p.theta_deg))
            .collect();
        painter.add(egui::Shape::line(pts, stroke));
    }

    // Polígono de control interactivo cuando el modo activo es `ConformalTM`.
    let active_curve = &curves[view.selected_span];
    let can_drag = edits
        .blade_setup
        .mean_line
        .as_ref()
        .is_some_and(|ml| ml.mode == hm_design::MeanLineMode::ConformalTM)
        && active_curve.points.len() >= 2;

    if can_drag {
        let p0_pt = &active_curve.points[0];
        let p3_pt = active_curve.points.last().unwrap();
        let m_span = (p3_pt.m - p0_pt.m).max(1.0e-6);
        let t0 = p0_pt.theta_deg.to_radians();
        let t3 = p3_pt.theta_deg.to_radians();
        let b1 = p0_pt.beta_deg.to_radians().clamp(0.08, 1.50);
        let b2 = p3_pt.beta_deg.to_radians().clamp(0.08, 1.50);

        // Intersección de los rayos de β1B y β2B en (t, m) (o punto medio si paralelos).
        let (k1, k2) = (1.0 / b1.tan(), 1.0 / b2.tan());
        let denom = k1 - k2;
        let m_int = if denom.abs() > 1.0e-5 {
            ((t3 - t0 - k2 * m_span) / denom).clamp(0.15 * m_span, 0.85 * m_span)
        } else {
            0.5 * m_span
        };
        let dm1 = m_int;
        let dm2 = m_span - m_int;

        let ml = edits.blade_setup.mean_line.as_mut().unwrap();
        let (slot, target_len, _) =
            active_span_param_slot(ml.coupling, is_3d, view.selected_span, curves.len());
        ensure_len(&mut ml.conformal_spans, target_len);
        let cp = &mut ml.conformal_spans[slot];

        let p0_pos = map(p0_pt.m, p0_pt.theta_deg);
        let p3_pos = map(p3_pt.m, p3_pt.theta_deg);
        let p1_m = p0_pt.m + cp.p1_fraction * dm1;
        let p1_th = (t0 + k1 * (cp.p1_fraction * dm1)).to_degrees();
        let p1_pos = map(p1_m, p1_th);

        let p2_m = p3_pt.m - cp.p2_fraction * dm2;
        let p2_th = (t3 - k2 * (cp.p2_fraction * dm2)).to_degrees();
        let p2_pos = map(p2_m, p2_th);

        let pc_pos = cp.central_point.map(|[tn, mn]| {
            let th = (t0 + tn * (t3 - t0)).to_degrees();
            let m = p0_pt.m + mn * m_span;
            map(m, th)
        });

        // Polígono de control en línea fina punteada.
        let mut poly = vec![p0_pos, p1_pos];
        if let Some(pc) = pc_pos {
            poly.push(pc);
        }
        poly.push(p2_pos);
        poly.push(p3_pos);
        painter.add(egui::Shape::line(
            poly,
            Stroke::new(1.0, t.text_weak.gamma_multiply(0.75)),
        ));

        // Arrastre interactivo de manijas: 1=P1, 2=P2, 3=P3(Δφ), 4=P_central.
        let handles: Vec<(u8, egui::Pos2, &str, Color32)> = {
            let mut h = vec![
                (1, p1_pos, "P1", t.accent),
                (2, p2_pos, "P2", t.accent),
                (3, p3_pos, "Δφ", t.warn),
            ];
            if let Some(pc) = pc_pos {
                h.push((4, pc, "Pc", t.ok));
            }
            h
        };
        if response.drag_started()
            && let Some(ptr) = response.interact_pointer_pos()
        {
            view.dragging_handle = handles
                .iter()
                .filter(|(_, pos, _, _)| pos.distance(ptr) <= 12.0)
                .min_by(|a, b| a.1.distance_sq(ptr).total_cmp(&b.1.distance_sq(ptr)))
                .map(|(id, _, _, _)| *id);
        }
        if response.dragged()
            && let (Some(hid), Some(ptr)) = (view.dragging_handle, response.interact_pointer_pos())
        {
            let (m_cur, th_cur) = unmap(ptr);
            match hid {
                1 => {
                    cp.p1_fraction = ((m_cur - p0_pt.m) / dm1.max(1.0e-5)).clamp(0.05, 0.95);
                    *action = Some(Action::Preview);
                }
                2 => {
                    cp.p2_fraction = ((p3_pt.m - m_cur) / dm2.max(1.0e-5)).clamp(0.05, 0.95);
                    *action = Some(Action::Preview);
                }
                3 => {
                    let new_wrap_rad = ((th_cur - p0_pt.theta_deg).to_radians()).clamp(0.25, 4.5);
                    cp.wrap_angle_rad = Some(new_wrap_rad);
                    *action = Some(Action::Preview);
                }
                4 => {
                    let mn = ((m_cur - p0_pt.m) / m_span).clamp(0.05, 0.95);
                    let tn = ((th_cur.to_radians() - t0) / (t3 - t0).max(1.0e-4)).clamp(0.05, 0.95);
                    cp.central_point = Some([tn, mn]);
                    *action = Some(Action::Preview);
                }
                _ => {}
            }
        }
        if response.drag_stopped() {
            view.dragging_handle = None;
        }

        for (id, pos, tag, col) in handles {
            let active_drag = view.dragging_handle == Some(id);
            let r = if active_drag { 6.0 } else { 4.8 };
            painter.circle_filled(pos, r, col);
            painter.circle_stroke(pos, r, Stroke::new(1.2, t.background));
            painter.text(
                pos + vec2(6.0, -6.0),
                egui::Align2::LEFT_BOTTOM,
                tag,
                FontId::proportional(9.0),
                col,
            );
        }
    } else if response.clicked()
        && let Some(ptr) = response.interact_pointer_pos()
        && plot.expand(6.0).contains(ptr)
    {
        let lines: Vec<_> = curves
            .iter()
            .map(|c| (c.fiber, c.points.iter().map(|p| map(p.m, p.theta_deg)).collect()))
            .collect();
        if let Some((fiber, st)) = closest_station(&lines, ptr, selection.fiber) {
            selection.fiber = fiber;
            selection.station = Some(st);
        }
    }
}

/// Gráfica `β_B(ξ)` (continua) vs `β_F(ξ)` (discontinua), con arrastre directo en modo `BladeAngle`.
#[allow(clippy::too_many_arguments)]
fn draw_beta_chart(
    ui: &mut egui::Ui,
    curves: &[BladeCurve],
    edits: &mut DesignEdits,
    is_3d: bool,
    selection: &mut Selection,
    view: &mut ModalView,
    action: &mut Option<Action>,
    height: f32,
    t: &tokens::Tokens,
) {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 8.0, t.panel_alt);
    let plot = egui::Rect::from_min_max(
        pos2(rect.left() + 42.0, rect.top() + 22.0),
        pos2(rect.right() - 16.0, rect.bottom() - 20.0),
    );

    let (mut y_min, mut y_max) = (f64::INFINITY, f64::NEG_INFINITY);
    for p in curves.iter().flat_map(|c| &c.points) {
        y_min = y_min.min(p.beta_deg);
        y_max = y_max.max(p.beta_deg);
        if let Some(bf) = p.beta_flow_deg {
            y_min = y_min.min(bf);
            y_max = y_max.max(bf);
        }
    }
    if !y_min.is_finite() || !y_max.is_finite() {
        return;
    }
    let pad = ((y_max - y_min) * 0.14).max(2.0);
    y_min = (y_min - pad).max(0.0);
    y_max = (y_max + pad).min(90.0);
    let map = |xi: f64, deg: f64| {
        pos2(
            plot.left() + xi.clamp(0.0, 1.0) as f32 * plot.width(),
            plot.bottom() - ((deg - y_min) / (y_max - y_min).max(1.0e-3)) as f32 * plot.height(),
        )
    };
    let unmap = |p: egui::Pos2| -> (f64, f64) {
        let xi = ((p.x - plot.left()) / plot.width().max(1.0)) as f64;
        let deg = y_min + (((plot.bottom() - p.y) / plot.height().max(1.0)) as f64) * (y_max - y_min);
        (xi, deg)
    };

    draw_grid(
        &painter,
        rect,
        plot,
        "β_B (sólida) · β_F (trazos) [°]",
        "ξ = M/M_máx",
        0.0,
        1.0,
        y_min,
        y_max,
        t,
    );

    for (idx, curve) in curves.iter().enumerate() {
        let col = span_color(curve.span_fraction, t);
        let active = idx == view.selected_span;
        let pts: Vec<_> = curve.points.iter().map(|p| map(p.xi, p.beta_deg)).collect();
        painter.add(egui::Shape::line(
            pts,
            Stroke::new(
                if active { 2.2 } else { 1.1 },
                if active { col } else { col.gamma_multiply(0.55) },
            ),
        ));
        // β_F(M) del span activo en línea discontinua (segmentos alternos).
        if active {
            let flow_pts: Vec<_> = curve
                .points
                .iter()
                .filter_map(|p| p.beta_flow_deg.map(|bf| map(p.xi, bf)))
                .collect();
            for pair in flow_pts.windows(2).step_by(2) {
                painter.line_segment(
                    [pair[0], pair[1]],
                    Stroke::new(1.5, t.text.gamma_multiply(0.75)),
                );
            }
        }
    }

    // Arrastre directo de puntos de control [x_i, β_i] en modo `BladeAngle`.
    let can_drag = edits
        .blade_setup
        .mean_line
        .as_ref()
        .is_some_and(|ml| ml.mode == hm_design::MeanLineMode::BladeAngle);
    if can_drag {
        let ml = edits.blade_setup.mean_line.as_mut().unwrap();
        let (slot, target_len, _) =
            active_span_param_slot(ml.coupling, is_3d, view.selected_span, curves.len());
        ensure_len(&mut ml.angle_spans, target_len);
        let ap = &mut ml.angle_spans[slot];
        let handles: Vec<(u8, egui::Pos2)> = ap
            .control_points
            .iter()
            .enumerate()
            .map(|(i, &[x, b])| (i as u8 + 10, map(x, b.to_degrees())))
            .collect();

        if response.drag_started()
            && let Some(ptr) = response.interact_pointer_pos()
        {
            view.dragging_handle = handles
                .iter()
                .filter(|(_, pos)| pos.distance(ptr) <= 12.0)
                .min_by(|a, b| a.1.distance_sq(ptr).total_cmp(&b.1.distance_sq(ptr)))
                .map(|(id, _)| *id);
        }
        if response.dragged()
            && let (Some(hid), Some(ptr)) = (view.dragging_handle, response.interact_pointer_pos())
            && hid >= 10
        {
            let i = (hid - 10) as usize;
            if i < ap.control_points.len() {
                let (xi, deg) = unmap(ptr);
                let lo_x = if i == 0 {
                    0.05
                } else {
                    ap.control_points[i - 1][0] + 0.04
                };
                let hi_x = if i + 1 == ap.control_points.len() {
                    0.95
                } else {
                    ap.control_points[i + 1][0] - 0.04
                };
                ap.control_points[i] = [
                    xi.clamp(lo_x, hi_x.max(lo_x)),
                    deg.clamp(6.0, 86.0).to_radians(),
                ];
                *action = Some(Action::Preview);
            }
        }
        if response.drag_stopped() {
            view.dragging_handle = None;
        }
        for (id, pos) in handles {
            let r = if view.dragging_handle == Some(id) {
                6.0
            } else {
                4.8
            };
            painter.circle_filled(pos, r, t.accent);
            painter.circle_stroke(pos, r, Stroke::new(1.2, t.background));
        }
    } else if response.clicked()
        && let Some(ptr) = response.interact_pointer_pos()
        && plot.expand(6.0).contains(ptr)
    {
        let lines: Vec<_> = curves
            .iter()
            .map(|c| (c.fiber, c.points.iter().map(|p| map(p.xi, p.beta_deg)).collect()))
            .collect();
        if let Some((fiber, st)) = closest_station(&lines, ptr, selection.fiber) {
            selection.fiber = fiber;
            selection.station = Some(st);
        }
    }
}

/// Gráfica de carga 1D `B'(M)` con línea cero, marca de Kutta `B'(1)=0` y arrastre *see-saw*.
#[allow(clippy::too_many_arguments)]
fn draw_loading_chart(
    ui: &mut egui::Ui,
    curves: &[BladeCurve],
    edits: &mut DesignEdits,
    is_3d: bool,
    view: &mut ModalView,
    action: &mut Option<Action>,
    height: f32,
    t: &tokens::Tokens,
) {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 8.0, t.panel_alt);
    let plot = egui::Rect::from_min_max(
        pos2(rect.left() + 44.0, rect.top() + 22.0),
        pos2(rect.right() - 16.0, rect.bottom() - 20.0),
    );

    let (mut y_min, mut y_max) = (0.0_f64, 0.1_f64);
    for p in curves.iter().flat_map(|c| &c.points) {
        if let Some(b) = p.loading_b_prime
            && b.is_finite()
        {
            y_min = y_min.min(b);
            y_max = y_max.max(b);
        }
    }
    let pad = ((y_max - y_min) * 0.15).max(0.2);
    y_min -= pad * 0.5;
    y_max += pad;
    let map = |xi: f64, val: f64| {
        pos2(
            plot.left() + xi.clamp(0.0, 1.0) as f32 * plot.width(),
            plot.bottom() - ((val - y_min) / (y_max - y_min).max(1.0e-3)) as f32 * plot.height(),
        )
    };
    let unmap = |p: egui::Pos2| -> (f64, f64) {
        let xi = ((p.x - plot.left()) / plot.width().max(1.0)) as f64;
        let val = y_min + (((plot.bottom() - p.y) / plot.height().max(1.0)) as f64) * (y_max - y_min);
        (xi, val)
    };

    draw_grid(
        &painter,
        rect,
        plot,
        "Carga B'(M) [m²/s]",
        "ξ = M/M_máx (Kutta en 1)",
        0.0,
        1.0,
        y_min,
        y_max,
        t,
    );

    // Línea de carga cero (referencia para detectar carga negativa y Kutta B'(1) = 0).
    let zero_y = map(0.0, 0.0).y;
    painter.line_segment(
        [pos2(plot.left(), zero_y), pos2(plot.right(), zero_y)],
        Stroke::new(1.0, t.error.gamma_multiply(0.55)),
    );

    for (idx, curve) in curves.iter().enumerate() {
        let col = span_color(curve.span_fraction, t);
        let active = idx == view.selected_span;
        let pts: Vec<_> = curve
            .points
            .iter()
            .filter_map(|p| p.loading_b_prime.map(|b| map(p.xi, b)))
            .collect();
        if pts.len() >= 2 {
            painter.add(egui::Shape::line(
                pts,
                Stroke::new(
                    if active { 2.2 } else { 1.1 },
                    if active { col } else { col.gamma_multiply(0.55) },
                ),
            ));
        }
    }

    // Arrastre directo en modo `BladeLoading`: manijas LE (21), x1 (22), x2 (23).
    let can_drag = edits
        .blade_setup
        .mean_line
        .as_ref()
        .is_some_and(|ml| ml.mode == hm_design::MeanLineMode::BladeLoading);
    if can_drag {
        let ml = edits.blade_setup.mean_line.as_mut().unwrap();
        let (slot, target_len, _) =
            active_span_param_slot(ml.coupling, is_3d, view.selected_span, curves.len());
        ensure_len(&mut ml.loading_spans, target_len);
        let lp = &mut ml.loading_spans[slot];

        // Estimar altura de meseta desde el máximo actual en la curva activa.
        let ref_scale = curves[view.selected_span]
            .points
            .iter()
            .filter_map(|p| p.loading_b_prime)
            .fold(1.0_f64, f64::max)
            .max(0.5);
        let xm = 0.5 * (lp.x1 + lp.x2);
        let h_le = map(0.0, (lp.le_loading * ref_scale * 0.75).min(y_max));
        let h_x1 = map(lp.x1, (ref_scale * 0.75 * (1.0 + lp.slope * (lp.x1 - xm))).clamp(y_min, y_max));
        let h_x2 = map(lp.x2, (ref_scale * 0.75 * (1.0 + lp.slope * (lp.x2 - xm))).clamp(y_min, y_max));
        let handles = [(21u8, h_le, "LE"), (22u8, h_x1, "x1"), (23u8, h_x2, "x2")];

        if response.drag_started()
            && let Some(ptr) = response.interact_pointer_pos()
        {
            view.dragging_handle = handles
                .iter()
                .filter(|(_, pos, _)| pos.distance(ptr) <= 13.0)
                .min_by(|a, b| a.1.distance_sq(ptr).total_cmp(&b.1.distance_sq(ptr)))
                .map(|(id, _, _)| *id);
        }
        if response.dragged()
            && let (Some(hid), Some(ptr)) = (view.dragging_handle, response.interact_pointer_pos())
        {
            let (xi, val) = unmap(ptr);
            let norm = (val / (ref_scale * 0.75).max(0.2)).clamp(0.0, 2.0);
            match hid {
                21 => {
                    lp.le_loading = norm.clamp(0.0, 1.5);
                    *action = Some(Action::Preview);
                }
                22 => {
                    lp.x1 = xi.clamp(0.10, (lp.x2 - 0.06).max(0.10));
                    let half = 0.5 * (lp.x2 - lp.x1).max(0.05);
                    lp.slope = ((1.0 - norm) / half).clamp(-2.5, 2.5);
                    *action = Some(Action::Preview);
                }
                23 => {
                    lp.x2 = xi.clamp((lp.x1 + 0.06).min(0.90), 0.90);
                    let half = 0.5 * (lp.x2 - lp.x1).max(0.05);
                    lp.slope = ((norm - 1.0) / half).clamp(-2.5, 2.5);
                    *action = Some(Action::Preview);
                }
                _ => {}
            }
        }
        if response.drag_stopped() {
            view.dragging_handle = None;
        }
        painter.line_segment([h_x1, h_x2], Stroke::new(1.2, t.accent.gamma_multiply(0.8)));
        for (id, pos, tag) in handles {
            let r = if view.dragging_handle == Some(id) { 6.0 } else { 4.8 };
            painter.circle_filled(pos, r, t.accent);
            painter.circle_stroke(pos, r, Stroke::new(1.2, t.background));
            painter.text(
                pos + vec2(6.0, -5.0),
                egui::Align2::LEFT_BOTTOM,
                tag,
                FontId::proportional(9.0),
                t.accent,
            );
        }
    }
}

/// Proyección periférica `(z, T)` con puntos de LE visibles de cubo a tapa (sweep).
fn draw_peripheral_zt_chart(
    ui: &mut egui::Ui,
    curves: &[BladeCurve],
    selected_span: usize,
    height: f32,
    t: &tokens::Tokens,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 8.0, t.panel_alt);
    let plot = egui::Rect::from_min_max(
        pos2(rect.left() + 46.0, rect.top() + 22.0),
        pos2(rect.right() - 16.0, rect.bottom() - 20.0),
    );
    let (mut x_min, mut x_max, mut y_min, mut y_max) =
        (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
    for p in curves.iter().flat_map(|c| &c.points) {
        x_min = x_min.min(p.z_mm);
        x_max = x_max.max(p.z_mm);
        y_min = y_min.min(p.t_arc_mm);
        y_max = y_max.max(p.t_arc_mm);
    }
    if !x_min.is_finite() || !y_min.is_finite() {
        return;
    }
    let dx = (x_max - x_min).max(1.0);
    let dy = (y_max - y_min).max(1.0);
    x_min -= dx * 0.08;
    x_max += dx * 0.08;
    y_min -= dy * 0.10;
    y_max += dy * 0.10;
    let map = |z: f64, t_arc: f64| {
        pos2(
            plot.left() + ((z - x_min) / (x_max - x_min)) as f32 * plot.width(),
            plot.bottom() - ((t_arc - y_min) / (y_max - y_min)) as f32 * plot.height(),
        )
    };
    draw_grid(
        &painter,
        rect,
        plot,
        "T = r·θ [mm]",
        "z axial [mm] (● = ataque LE)",
        x_min,
        x_max,
        y_min,
        y_max,
        t,
    );

    let mut le_pts = Vec::with_capacity(curves.len());
    for (idx, curve) in curves.iter().enumerate() {
        let col = span_color(curve.span_fraction, t);
        let active = idx == selected_span;
        let pts: Vec<_> = curve.points.iter().map(|p| map(p.z_mm, p.t_arc_mm)).collect();
        if let Some(&first) = pts.first() {
            le_pts.push((first, col));
        }
        painter.add(egui::Shape::line(
            pts,
            Stroke::new(
                if active { 2.2 } else { 1.1 },
                if active { col } else { col.gamma_multiply(0.55) },
            ),
        ));
    }
    if le_pts.len() >= 2 {
        let line: Vec<_> = le_pts.iter().map(|(p, _)| *p).collect();
        painter.add(egui::Shape::line(line, Stroke::new(1.3, t.warn)));
    }
    for (pt, col) in le_pts {
        painter.circle_filled(pt, 4.0, col);
        painter.circle_stroke(pt, 4.0, Stroke::new(1.0, t.background));
    }
}

/// Curvatura conforme `κ_tm` y ángulo de inclinación *blade lean angle* `λ(M)`.
fn draw_curvature_lean_chart(
    ui: &mut egui::Ui,
    curves: &[BladeCurve],
    lean_deg: &[f64],
    selected_span: usize,
    height: f32,
    t: &tokens::Tokens,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 8.0, t.panel_alt);
    let plot = egui::Rect::from_min_max(
        pos2(rect.left() + 44.0, rect.top() + 22.0),
        pos2(rect.right() - 16.0, rect.bottom() - 20.0),
    );
    let (mut y_min, mut y_max) = (-10.0_f64, 10.0_f64);
    for &l in lean_deg {
        if l.is_finite() {
            y_min = y_min.min(l);
            y_max = y_max.max(l);
        }
    }
    if let Some(c) = curves.get(selected_span) {
        for p in &c.points {
            if p.curvature_tm.is_finite() {
                y_min = y_min.min(p.curvature_tm * 5.0);
                y_max = y_max.max(p.curvature_tm * 5.0);
            }
        }
    }
    let lim = y_min.abs().max(y_max.abs()).clamp(15.0, 90.0);
    let (y_lo, y_hi) = (-lim, lim);
    let map = |xi: f64, val: f64| {
        pos2(
            plot.left() + xi.clamp(0.0, 1.0) as f32 * plot.width(),
            plot.bottom() - ((val - y_lo) / (y_hi - y_lo)) as f32 * plot.height(),
        )
    };
    draw_grid(
        &painter,
        rect,
        plot,
        "Lean λ [°] (ámbar) · 5·κ_tm (azul)",
        "ξ = M/M_máx",
        0.0,
        1.0,
        y_lo,
        y_hi,
        t,
    );
    let z_y = map(0.0, 0.0).y;
    painter.line_segment(
        [pos2(plot.left(), z_y), pos2(plot.right(), z_y)],
        Stroke::new(1.0, t.text_weak.gamma_multiply(0.5)),
    );
    for limit in [-45.0, 45.0] {
        if limit > y_lo && limit < y_hi {
            let y = map(0.0, limit).y;
            painter.line_segment(
                [pos2(plot.left(), y), pos2(plot.right(), y)],
                Stroke::new(1.0, t.error.gamma_multiply(0.45)),
            );
        }
    }
    if let Some(c) = curves.get(selected_span) {
        let k_pts: Vec<_> = c
            .points
            .iter()
            .map(|p| map(p.xi, (p.curvature_tm * 5.0).clamp(y_lo, y_hi)))
            .collect();
        painter.add(egui::Shape::line(k_pts, Stroke::new(1.8, t.accent)));
    }
    if lean_deg.len() >= 2 {
        let n = lean_deg.len() - 1;
        let l_pts: Vec<_> = lean_deg
            .iter()
            .enumerate()
            .map(|(i, &l)| map(i as f64 / n as f64, l.clamp(y_lo, y_hi)))
            .collect();
        painter.add(egui::Shape::line(l_pts, Stroke::new(2.0, t.warn)));
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_grid(
    painter: &egui::Painter,
    rect: egui::Rect,
    plot: egui::Rect,
    y_label: &str,
    x_label: &str,
    x_min: f64,
    x_max: f64,
    y_min: f64,
    y_max: f64,
    t: &tokens::Tokens,
) {
    for index in 0..=3 {
        let f = f64::from(index) / 3.0;
        let x = plot.left() + f as f32 * plot.width();
        let y = plot.bottom() - f as f32 * plot.height();
        painter.line_segment(
            [pos2(x, plot.top()), pos2(x, plot.bottom())],
            Stroke::new(1.0, t.grid),
        );
        painter.line_segment(
            [pos2(plot.left(), y), pos2(plot.right(), y)],
            Stroke::new(1.0, t.grid),
        );
        painter.text(
            pos2(plot.left() - 5.0, y),
            egui::Align2::RIGHT_CENTER,
            format!("{:.1}", y_min + (y_max - y_min) * f),
            FontId::proportional(8.5),
            t.text_weak,
        );
        painter.text(
            pos2(x, plot.bottom() + 4.0),
            egui::Align2::CENTER_TOP,
            format!("{:.2}", x_min + (x_max - x_min) * f),
            FontId::proportional(8.5),
            t.text_weak,
        );
    }
    painter.text(
        rect.left_top() + vec2(10.0, 4.0),
        egui::Align2::LEFT_TOP,
        y_label,
        FontId::proportional(10.0),
        t.text,
    );
    painter.text(
        rect.right_top() + vec2(-10.0, 4.0),
        egui::Align2::RIGHT_TOP,
        x_label,
        FontId::proportional(9.0),
        t.text_weak,
    );
}

fn span_color(fraction: f64, t: &tokens::Tokens) -> Color32 {
    if fraction <= 0.05 {
        t.axis_z
    } else if fraction >= 0.95 {
        t.warn
    } else if (fraction - 0.5).abs() < 0.08 {
        t.accent
    } else if fraction < 0.5 {
        t.axis_x
    } else {
        t.ok
    }
}

fn flow(
    ui: &mut egui::Ui,
    preview: &BladePreview,
    selection: &mut Selection,
    height: f32,
    t: &tokens::Tokens,
) {
    let sections: Vec<_> = preview
        .curves
        .iter()
        .filter(|curve| !matches!(curve.fiber, Some(Fiber::Hub | Fiber::Shroud)))
        .collect();
    let Some(initial) = flow_section(&sections, selection.fiber) else {
        return;
    };
    choose_section(ui, &sections, initial.fiber, selection, t);
    if let Some(curve) = flow_section(&sections, selection.fiber) {
        blade_flow::show(ui, &curve.flow, (height - 73.0).clamp(155.0, 398.0), t);
    }
}

fn flow_section<'a>(
    sections: &[&'a BladeCurve],
    selected: Option<Fiber>,
) -> Option<&'a BladeCurve> {
    let index = selected.unwrap_or(Fiber::Mean).section_index();
    sections.iter().copied().min_by_key(|curve| {
        curve
            .fiber
            .unwrap_or(Fiber::Mean)
            .section_index()
            .abs_diff(index)
    })
}

fn setup(
    ui: &mut egui::Ui,
    edits: &mut DesignEdits,
    workspace: &crate::project::Workspace,
    outlet: Option<hm_design::meridian::MeridianOutlet>,
    action: &mut Option<Action>,
    t: &tokens::Tokens,
) {
    use hm_design::{BladeShape, BlockageMode, DraftAnchor, RotorFamily, SlipModel};
    let result = &workspace.analysis.result;
    parameter_group(ui, "Forma del álabe", true, t, |ui| {
        let mut application = match edits.blade_setup.special.map(|rotor| rotor.law.family()) {
            Some(RotorFamily::Barske) => "barske",
            Some(RotorFamily::Axial) => "axial",
            Some(RotorFamily::Inducer) => "inducer",
            None if edits.blade_setup.slip_model == SlipModel::Wastewater => "wastewater",
            None if edits.impeller == "semi_axial" => "semi_axial",
            None => "radial",
        };
        // Referencia hidráulica de Gülich §7.5, independiente de la forma del álabe.
        let suggested = if (40.0..=hm_design::SEMI_AXIAL_NQ_RANGE.1).contains(&result.nq) {
            "Flujo mixto"
        } else if (hm_design::RADIAL_NQ_RANGE.0..=hm_design::RADIAL_NQ_RANGE.1).contains(&result.nq)
        {
            "Centrífuga"
        } else {
            "Fuera del rango radial y semiaxial"
        };
        ui.label(format!(
            "nq {:.2} · Familia sugerida {suggested}",
            result.nq
        ));
        let before = application;
        choice(
            ui,
            "Aplicación",
            &mut application,
            &[
                ("radial", "Centrífuga"),
                ("semi_axial", "Flujo mixto"),
                ("wastewater", "Aguas residuales"),
                ("barske", "Barske · nq bajo"),
                ("axial", "Axial"),
                ("inducer", "Inductor"),
            ],
        );
        if before != application {
            let family = match application {
                "barske" => Some(RotorFamily::Barske),
                "axial" => Some(RotorFamily::Axial),
                "inducer" => Some(RotorFamily::Inducer),
                _ => None,
            };
            edits.blade_setup.special = family.map(|family| workspace.suggest_special(family));
            if family.is_none() {
                edits.impeller = if application == "semi_axial" {
                    "semi_axial"
                } else {
                    "radial"
                }
                .into();
                if application == "wastewater" {
                    edits.blade_setup.slip_model = SlipModel::Wastewater;
                } else if edits.blade_setup.slip_model == SlipModel::Wastewater {
                    edits.blade_setup.slip_model = SlipModel::GulichWiesner;
                }
                if edits.blade_setup.shape == BladeShape::LegacyByNq {
                    edits.blade_setup.shape = BladeShape::Automatic;
                }
            }
            *action = Some(Action::Preview);
        }
        if let Some(rotor) = edits.blade_setup.special {
            ui.horizontal(|ui| {
                ui.label("Forma automática");
                ui.strong(rotor.law.family().shape_label());
            });
            return;
        }
        let wastewater = application == "wastewater";
        let auto_shape = hm_design::resolve_blade_shape(
            BladeShape::Automatic,
            result.nq,
            edits.blade_setup.slip_model,
        );
        let auto = match auto_shape {
            BladeShape::Free2d => "Automática (cilíndrica 2D)",
            BladeShape::Ruled3d => "Automática (reglada 3D)",
            _ => "Automática (libre 3D)",
        };
        let modes = [
            (BladeShape::Automatic, auto),
            (BladeShape::Free2d, "Cilíndrica 2D"),
            (BladeShape::CircularArc2d, "Arco circular 2D"),
            (BladeShape::LogSpiral2d, "Espiral logarítmica 2D"),
            (BladeShape::Free3d, "Libre 3D"),
            (BladeShape::Ruled3d, "Reglada 3D"),
        ];
        // Convertir silenciosamente cualquier `LegacyByNq` sin exponerlo en la UI.
        if edits.blade_setup.shape == BladeShape::LegacyByNq {
            edits.blade_setup.shape = BladeShape::Automatic;
        }
        choice(ui, "Forma", &mut edits.blade_setup.shape, &modes);
        let resolved = hm_design::resolve_blade_shape(
            edits.blade_setup.shape,
            result.nq,
            edits.blade_setup.slip_model,
        );
        let hint = if resolved == BladeShape::Ruled3d {
            Some("Fabricabilidad · Reglada 3D (grado 1 Cubo → Tapa): generatrices rectas sin concavidad ni contrasalida; apta para fundición en arena y fresado por flanco 5 ejes.")
        } else if resolved.is_2d() {
            Some("Fabricabilidad · Cilíndrica 2D (extrusión axial): caras verticales paralelas al eje Z y borde de ataque lineal al cubo; salida limpia en fundición y fresado 3 ejes.")
        } else {
            None
        };
        if let Some(hint) = hint {
            ui.add_space(4.0);
            ui.label(RichText::new(hint).size(11.0).color(t.text_weak));
        }
        if wastewater {
            let z_ref = format!("{}", result.selection.blade_count);
            field(
                ui,
                "Número de álabes Z",
                "1–3 · ref. calculada",
                &z_ref,
                &mut edits.blade_count,
            );
        }
    });
    if let Some(rotor) = &mut edits.blade_setup.special {
        special_dimensions(ui, rotor, action, workspace, t);
        return;
    }

    parameter_group(ui, "Espesor y desmoldeo", false, t, |ui| {
        section(ui, "Ataque", t);
        let hub_le_ref = format!("{:.2}", result.inlet_hub.thickness * 1000.0);
        let shroud_le_ref = format!("{:.2}", result.inlet_shroud.thickness * 1000.0);
        field_pair(
            ui,
            (
                "Espesor en el cubo",
                "mm · ref. calculada",
                &hub_le_ref,
                &mut edits.thickness_hub,
            ),
            (
                "Espesor en la tapa",
                "mm · ref. calculada",
                &shroud_le_ref,
                &mut edits.thickness_shroud,
            ),
        );
        section(ui, "Salida", t);
        ui.columns(2, |columns| {
            optional_value(
                &mut columns[0],
                "Cubo",
                &mut edits.blade_setup.trailing_hub,
                result.outlet_hub.thickness,
                1000.0,
                0.001..=500.0,
                " mm",
            );
            optional_value(
                &mut columns[1],
                "Tapa",
                &mut edits.blade_setup.trailing_shroud,
                result.outlet_shroud.thickness,
                1000.0,
                0.001..=500.0,
                " mm",
            );
        });
        section(ui, "Ley y dirección de espesor", t);
        {
            use hm_design::{ThicknessDirection, ThicknessLaw};
            let mut law_kind: u8 = match edits.blade_setup.thickness_law {
                None | Some(ThicknessLaw::Linear) => 1,
                Some(ThicknessLaw::Constant) => 0,
                Some(ThicknessLaw::Bezier { .. }) => 2,
            };
            let prev_law = law_kind;
            choice(
                ui,
                "Ley de espesor",
                &mut law_kind,
                &[
                    (0, "Constante"),
                    (1, "Lineal (LE → TE)"),
                    (2, "Bézier suave"),
                ],
            );
            if law_kind != prev_law {
                edits.blade_setup.thickness_law = Some(match law_kind {
                    0 => ThicknessLaw::Constant,
                    1 => ThicknessLaw::Linear,
                    _ => ThicknessLaw::Bezier {
                        p1: [0.35, 0.0],
                        p2: [0.75, 0.35],
                    },
                });
                *action = Some(Action::Preview);
            }
            let prev_dir = edits.blade_setup.thickness_direction;
            choice(
                ui,
                "Dirección del espesor",
                &mut edits.blade_setup.thickness_direction,
                &[
                    (
                        ThicknessDirection::PerpendicularToMeanLine,
                        "Perpendicular a la línea media",
                    ),
                    (
                        ThicknessDirection::PerpendicularToSurface,
                        "Perpendicular a la superficie 3D",
                    ),
                    (ThicknessDirection::Tangential, "Tangencial (θ)"),
                ],
            );
            if prev_dir != edits.blade_setup.thickness_direction {
                *action = Some(Action::Preview);
            }
        }
        section(ui, "Desmoldeo en ataque", t);
        field(
            ui,
            "Ángulo",
            "° · vacío = espesores independientes",
            "0.0",
            &mut edits.draft_angle,
        );
        if !edits.draft_angle.trim().is_empty() {
            choice(
                ui,
                "Espesor de referencia",
                &mut edits.blade_setup.draft_anchor,
                &[
                    (DraftAnchor::Hub, "Cubo · calcula la tapa"),
                    (DraftAnchor::Shroud, "Tapa · calcula el cubo"),
                ],
            );
        }
    });

    parameter_group(ui, "Bloqueo, incidencia y deslizamiento", false, t, |ui| {
        choice(
            ui,
            "Bloqueo",
            &mut edits.blade_setup.blockage,
            &[
                (BlockageMode::Tangential, "Tangencial · s / sen β"),
                (BlockageMode::Orthogonal, "Ortogonal · s"),
                (BlockageMode::None, "Sin bloqueo"),
            ],
        );
        section(ui, "Incidencia en ataque", t);
        optional_value(
            ui,
            "Q sin choque / Q de diseño",
            &mut edits.blade_setup.shockless_ratio,
            1.0,
            1.0,
            0.05..=5.0,
            "",
        );
        if edits.blade_setup.shockless_ratio.is_none() {
            let inc_ref = format!("{:.2}", result.inlet_shroud.incidence.to_degrees());
            field(
                ui,
                "Ángulo de incidencia",
                "° · ref. calculada",
                &inc_ref,
                &mut edits.incidence,
            );
        }
        ui.weak(format!(
            "Incidencia aplicada {:.2}°",
            result.inlet_shroud.incidence.to_degrees()
        ));
        let model = &mut edits.blade_setup.slip_model;
        if *model == SlipModel::Wastewater {
            ui.label("Deslizamiento · Gülich para aguas residuales");
        } else {
            choice(
                ui,
                "Modelo de deslizamiento",
                model,
                &[
                    (SlipModel::GulichWiesner, "Gülich / Wiesner"),
                    (SlipModel::AungierWiesner, "Aungier / Wiesner"),
                    (SlipModel::Backstrom, "von Backström"),
                    (SlipModel::Pfleiderer, "Pfleiderer"),
                    (SlipModel::User, "Factor γ manual"),
                ],
            );
        }
        match model {
            SlipModel::User => {
                let gamma = edits.blade_setup.slip_user.get_or_insert(result.slip);
                ui.horizontal(|ui| {
                    ui.label("Factor γ");
                    ui.add(egui::DragValue::new(gamma).range(0.001..=1.0).speed(0.001));
                });
            }
            SlipModel::Pfleiderer => {
                let (min, max) = hm_design::PFLEIDERER_A_RANGE;
                optional_value(
                    ui,
                    "Coeficiente a",
                    &mut edits.blade_setup.pfleiderer_a,
                    hm_design::PFLEIDERER_VOLUTE_A,
                    1.0,
                    min..=max,
                    "",
                );
            }
            _ => {}
        }
    });
    parameter_group(ui, "Geometría de salida", false, t, |ui| {
        let out_hub_ref = outlet
            .map(|o| format!("{:.2}", o.hub[1]))
            .unwrap_or_default();
        let out_w_ref = outlet
            .map(|o| format!("{:.2}", o.width()))
            .unwrap_or_default();
        field_pair(
            ui,
            (
                "Radio del cubo",
                "mm · forma libre 3D",
                &out_hub_ref,
                &mut edits.outlet_hub_radius,
            ),
            (
                "Ancho sobre el borde",
                "mm · ref. calculada",
                &out_w_ref,
                &mut edits.outlet_width,
            ),
        );
        if let Some(outlet) = outlet {
            let edge_type = if (outlet.hub[1] - outlet.shroud[1]).abs() < 1e-6 {
                "Cilíndrica"
            } else {
                "Oblicua"
            };
            ui.label(format!(
                "{edge_type} · Radio cubo {:.2} mm · Radio tapa {:.2} mm · Ancho {:.2} mm",
                outlet.hub[1],
                outlet.shroud[1],
                outlet.width()
            ));
            ui.label(format!(
                "Inclinación del borde {:.1}° · Tangentes Cubo {:.1}° / Tapa {:.1}°",
                outlet.edge_angle_deg(),
                outlet.hub_angle_deg,
                outlet.shroud_angle_deg
            ));
            ui.weak("Edita las tangentes en el croquis meridional.");
        }
    });
}

fn special_dimensions(
    ui: &mut egui::Ui,
    rotor: &mut hm_design::SpecialRotor,
    action: &mut Option<Action>,
    workspace: &crate::project::Workspace,
    t: &tokens::Tokens,
) {
    use hm_design::{RotorFamily, RotorLaw};
    let family = rotor.law.family();
    parameter_group(ui, "Dimensionamiento manual", true, t, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.weak("Cotas del rodete y de las líneas medias");
            if ui.button("Restablecer cotas sugeridas").clicked() {
                *rotor = workspace.suggest_special(family);
                *action = Some(Action::Preview);
            }
        });
        let barske = family == RotorFamily::Barske;
        ui.columns(2, |columns| {
            numeric(
                &mut columns[0],
                "Diámetro exterior",
                &mut rotor.diameter_mm,
                " mm",
            );
            numeric(
                &mut columns[1],
                if barske {
                    "Diámetro de ataque"
                } else {
                    "Diámetro del cubo"
                },
                &mut rotor.inner_diameter_mm,
                " mm",
            );
        });
        ui.columns(2, |columns| {
            numeric(
                &mut columns[0],
                if barske {
                    "Altura del álabe"
                } else {
                    "Cuerda axial"
                },
                &mut rotor.length_mm,
                " mm",
            );
            numeric(
                &mut columns[1],
                "Espesor nominal",
                &mut rotor.thickness_mm,
                " mm",
            );
        });
        ui.horizontal(|ui| {
            let caption = ui.label("Número de álabes");
            ui.add(egui::DragValue::new(&mut rotor.blade_count).range(1..=64))
                .labelled_by(caption.id);
        });
        let flow_m3s = workspace.analysis.input.q.si;
        let head_m = workspace.analysis.input.h.si;
        let speed_rpm = workspace.analysis.input.n.si * 60.0;
        let npsha_m = workspace.analysis.input.npsha.as_ref().map(|q| q.si);
        match &mut rotor.law {
            RotorLaw::Barske => {
                ui.weak("Línea media radial fija · β de salida 90°");
                let hyd = hm_design::special_rotor::barske_hydraulics(
                    *rotor, flow_m3s, head_m, speed_rpm,
                );
                ui.label(
                    RichText::new(format!(
                        "u₂ {:.1} m/s · ψ {:.2} · FQ {:.2} (objetivo 1,3..1,7)",
                        hyd.u2_m_s, hyd.head_coeff_psi, hyd.flow_factor_fq
                    ))
                    .size(10.5)
                    .color(t.text_weak),
                );
                for warn in &hyd.warnings {
                    ui.label(RichText::new(warn).size(10.5).color(t.error));
                }
            }
            RotorLaw::Axial {
                inlet_deg,
                outlet_deg,
                bow_deg,
                sweep_deg,
            } => {
                section(ui, "Ángulos al radio medio de área (perfil NACA 4 dígitos)", t);
                ui.columns(2, |columns| {
                    numeric(&mut columns[0], "β de ataque", inlet_deg, "°");
                    numeric(&mut columns[1], "β de salida", outlet_deg, "°");
                });
                ui.columns(2, |columns| {
                    numeric(&mut columns[0], "Desviación de β", bow_deg, "°");
                    numeric(&mut columns[1], "Barrido de cubo a punta", sweep_deg, "°");
                });
                let hyd = hm_design::special_rotor::axial_hydraulics(
                    *rotor, flow_m3s, head_m, speed_rpm,
                );
                ui.label(
                    RichText::new(format!(
                        "u₂ {:.1} m/s · σ cubo/punta {:.2}/{:.2} · DF Lieblein {:.2}/{:.2} · δ Carter {:.1}°",
                        hyd.u_tip_m_s,
                        hyd.solidity_hub,
                        hyd.solidity_tip,
                        hyd.lieblein_df_hub,
                        hyd.lieblein_df_tip,
                        hyd.carter_deviation_mean_deg,
                    ))
                    .size(10.5)
                    .color(t.text_weak),
                );
                for warn in &hyd.warnings {
                    ui.label(RichText::new(warn).size(10.5).color(t.error));
                }
            }
            RotorLaw::Inducer {
                pitch_mm,
                outlet_pitch_mm,
                tip_sweep_deg,
            } => {
                section(ui, "Paso helicoidal (constante o variable) y sweep", t);
                numeric(ui, "Paso de entrada", pitch_mm, " mm");
                let mut out_p = outlet_pitch_mm.unwrap_or(*pitch_mm);
                let mut var_pitch = outlet_pitch_mm.is_some();
                ui.horizontal(|ui| {
                    if ui.checkbox(&mut var_pitch, "Paso variable en salida").changed() {
                        *outlet_pitch_mm = var_pitch.then_some((*pitch_mm * 1.25).max(1.0));
                    }
                    if var_pitch {
                        if ui
                            .add(
                                egui::DragValue::new(&mut out_p)
                                    .range(1.0..=5000.0)
                                    .speed(0.5)
                                    .suffix(" mm"),
                            )
                            .changed()
                        {
                            *outlet_pitch_mm = Some(out_p);
                        }
                    }
                });
                let mut sweep = tip_sweep_deg.unwrap_or(0.0);
                ui.horizontal(|ui| {
                    ui.label("Barrido en punta (sweep)");
                    if ui
                        .add(
                            egui::DragValue::new(&mut sweep)
                                .range(-45.0..=60.0)
                                .speed(0.5)
                                .suffix("°"),
                        )
                        .changed()
                    {
                        *tip_sweep_deg = if sweep.abs() < 1.0e-3 {
                            None
                        } else {
                            Some(sweep)
                        };
                    }
                });
                let hyd = hm_design::special_rotor::inducer_hydraulics(
                    *rotor, flow_m3s, speed_rpm, npsha_m,
                );
                ui.label(
                    RichText::new(format!(
                        "Solidez punta L/t {:.2} (1,5..3,0) · β punta {:.1}° → {:.1}° · nss {:.0}",
                        hyd.solidity_tip,
                        hyd.inlet_beta_tip_deg,
                        hyd.outlet_beta_tip_deg,
                        hyd.nss,
                    ))
                    .size(10.5)
                    .color(t.text_weak),
                );
                for warn in &hyd.warnings {
                    ui.label(RichText::new(warn).size(10.5).color(t.error));
                }
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn mean_line_controls(
    ui: &mut egui::Ui,
    edits: &mut DesignEdits,
    is_3d: bool,
    selected_span: usize,
    n_curves: usize,
    preview: Option<&BladePreview>,
    view_curve: &mut CurveView,
    action: &mut Option<Action>,
    t: &tokens::Tokens,
) {
    use hm_design::{
        BladeAngleSpanParams, BladeLoadingSpanParams, ConformalSpanParams, MeanLineMode,
        MeanLineSetup, SpanCoupling, StackingMode,
    };

    section(ui, "Diseño de líneas medias", t);
    let setup = edits
        .blade_setup
        .mean_line
        .get_or_insert_with(MeanLineSetup::default);

        let before_mode = setup.mode;
        choice(
            ui,
            "Modo",
            &mut setup.mode,
            &[
                (MeanLineMode::ConformalTM, "Conforme (t, m)"),
                (MeanLineMode::BladeAngle, "Ángulo (x, β)"),
                (MeanLineMode::BladeLoading, "Carga inversa (x, B')"),
                (MeanLineMode::PeripheralZT, "Periférico (z, T)"),
                (MeanLineMode::Fixed, "Forma fija"),
            ],
        );
        if before_mode != setup.mode {
            *view_curve = match setup.mode {
                MeanLineMode::ConformalTM | MeanLineMode::Fixed => CurveView::ConformalTM,
                MeanLineMode::BladeAngle => CurveView::Beta,
                MeanLineMode::BladeLoading => CurveView::BladeLoading,
                MeanLineMode::PeripheralZT => CurveView::PeripheralZT,
                MeanLineMode::Polyline => *view_curve,
            };
            *action = Some(Action::Preview);
        }

        if is_3d {
            let mut spans = setup.span_count.unwrap_or(5);
            ui.horizontal(|ui| {
                ui.label("Spans activos (2..9)")
                    .on_hover_text("Cantidad de líneas medias de cubo a tapa que definen la superficie 3D.");
                if ui.add(egui::DragValue::new(&mut spans).range(2..=9)).changed() {
                    setup.span_count = Some(spans);
                    *action = Some(Action::Preview);
                }
            });
            let prev_coupling = setup.coupling;
            choice(
                ui,
                "Acoplamiento",
                &mut setup.coupling,
                &[
                    (SpanCoupling::Linear, "Lineal (Cubo ↔ Tapa)"),
                    (SpanCoupling::Independent, "Independiente"),
                ],
            );
            if prev_coupling != setup.coupling {
                *action = Some(Action::Preview);
            }
            if setup.coupling == SpanCoupling::Linear
                && selected_span > 0
                && selected_span + 1 < n_curves
            {
                ui.horizontal_wrapped(|ui| {
                    ui.weak("Los spans interiores siguen la interpolación Cubo ↔ Tapa.");
                    if ui.small_button("Editar independiente").clicked() {
                        setup.coupling = SpanCoupling::Independent;
                        *action = Some(Action::Preview);
                    }
                });
            }
            let mut stack_kind: u8 = match setup.stacking {
                StackingMode::LeadingEdge { .. } => 0,
                StackingMode::TrailingEdge { .. } => 1,
                StackingMode::Fraction { .. } => 2,
            };
            let prev_kind = stack_kind;
            choice(
                ui,
                "Apilamiento",
                &mut stack_kind,
                &[
                    (0, "Borde de ataque (LE)"),
                    (1, "Borde de salida (TE)"),
                    (2, "Fracción de cuerda"),
                ],
            );
            if stack_kind != prev_kind {
                setup.stacking = match stack_kind {
                    0 => StackingMode::LeadingEdge { rake_deg: 0.0 },
                    1 => StackingMode::TrailingEdge { rake_deg: 0.0 },
                    _ => StackingMode::Fraction {
                        pos: 0.5,
                        theta_hub_deg: 0.0,
                        theta_shroud_deg: 0.0,
                    },
                };
                *action = Some(Action::Preview);
            }
            match &mut setup.stacking {
                StackingMode::LeadingEdge { rake_deg }
                | StackingMode::TrailingEdge { rake_deg } => {
                    ui.horizontal(|ui| {
                        ui.label("Inclinación (rake)");
                        if ui
                            .add(
                                egui::DragValue::new(rake_deg)
                                    .range(-60.0..=60.0)
                                    .speed(0.5)
                                    .suffix("°"),
                            )
                            .changed()
                        {
                            *action = Some(Action::Preview);
                        }
                    });
                }
                StackingMode::Fraction {
                    pos,
                    theta_hub_deg,
                    theta_shroud_deg,
                } => {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Fracción");
                        if ui.add(egui::DragValue::new(pos).range(0.0..=1.0).speed(0.02)).changed() {
                            *action = Some(Action::Preview);
                        }
                        ui.label("θ cubo");
                        if ui
                            .add(
                                egui::DragValue::new(theta_hub_deg)
                                    .range(-90.0..=90.0)
                                    .suffix("°"),
                            )
                            .changed()
                        {
                            *action = Some(Action::Preview);
                        }
                        ui.label("θ tapa");
                        if ui
                            .add(
                                egui::DragValue::new(theta_shroud_deg)
                                    .range(-90.0..=90.0)
                                    .suffix("°"),
                            )
                            .changed()
                        {
                            *action = Some(Action::Preview);
                        }
                    });
                }
            }
        }

        let (slot, target_len, slot_label) =
            active_span_param_slot(setup.coupling, is_3d, selected_span, n_curves);
        section(ui, &format!("Editando: {slot_label}"), t);

        match setup.mode {
            MeanLineMode::ConformalTM | MeanLineMode::PeripheralZT => {
                ensure_len::<ConformalSpanParams>(&mut setup.conformal_spans, target_len);
                let p = &mut setup.conformal_spans[slot];
                let mut manual_wrap = p.wrap_angle_rad.is_some();
                let mut wrap_deg = p.wrap_angle_rad.unwrap_or(110.0_f64.to_radians()).to_degrees();
                ui.horizontal(|ui| {
                    if ui.checkbox(&mut manual_wrap, "Envolvimiento Δφ manual").changed() {
                        p.wrap_angle_rad = manual_wrap.then_some(wrap_deg.to_radians());
                        *action = Some(Action::Preview);
                    }
                    if manual_wrap {
                        if ui
                            .add(
                                egui::DragValue::new(&mut wrap_deg)
                                    .range(15.0..=260.0)
                                    .speed(0.5)
                                    .suffix("°"),
                            )
                            .changed()
                        {
                            p.wrap_angle_rad = Some(wrap_deg.to_radians());
                            *action = Some(Action::Preview);
                        }
                    }
                });
                ui.columns(2, |cols| {
                    cols[0].horizontal(|ui| {
                        ui.label("Manija P1");
                        if ui
                            .add(
                                egui::DragValue::new(&mut p.p1_fraction)
                                    .range(0.05..=0.95)
                                    .speed(0.01),
                            )
                            .changed()
                        {
                            *action = Some(Action::Preview);
                        }
                    });
                    cols[1].horizontal(|ui| {
                        ui.label("Manija P2");
                        if ui
                            .add(
                                egui::DragValue::new(&mut p.p2_fraction)
                                    .range(0.05..=0.95)
                                    .speed(0.01),
                            )
                            .changed()
                        {
                            *action = Some(Action::Preview);
                        }
                    });
                });
                ui.columns(2, |cols| {
                    cols[0].horizontal(|ui| {
                        ui.label("Tramo β1 cte (G1)");
                        if ui
                            .add(
                                egui::DragValue::new(&mut p.const_beta_le)
                                    .range(0.0..=0.4)
                                    .speed(0.01),
                            )
                            .changed()
                        {
                            *action = Some(Action::Preview);
                        }
                    });
                    cols[1].horizontal(|ui| {
                        ui.label("Tramo β2 cte (G1)");
                        if ui
                            .add(
                                egui::DragValue::new(&mut p.const_beta_te)
                                    .range(0.0..=0.4)
                                    .speed(0.01),
                            )
                            .changed()
                        {
                            *action = Some(Action::Preview);
                        }
                    });
                });
                let mut has_central = p.central_point.is_some();
                ui.horizontal(|ui| {
                    if ui.checkbox(&mut has_central, "5.º punto libre central").changed() {
                        p.central_point = has_central.then_some([0.5, 0.5]);
                        *action = Some(Action::Preview);
                    }
                    if let Some([t_n, m_n]) = &mut p.central_point {
                        ui.label("t");
                        if ui.add(egui::DragValue::new(t_n).range(0.05..=0.95).speed(0.01)).changed() {
                            *action = Some(Action::Preview);
                        }
                        ui.label("m");
                        if ui.add(egui::DragValue::new(m_n).range(0.05..=0.95).speed(0.01)).changed() {
                            *action = Some(Action::Preview);
                        }
                    }
                });
            }
            MeanLineMode::BladeAngle => {
                ensure_len::<BladeAngleSpanParams>(&mut setup.angle_spans, target_len);
                let ap = &mut setup.angle_spans[slot];
                ui.columns(2, |cols| {
                    cols[0].horizontal(|ui| {
                        ui.label("Tramo β1 cte (G1)");
                        if ui
                            .add(
                                egui::DragValue::new(&mut ap.const_beta_le)
                                    .range(0.0..=0.4)
                                    .speed(0.01),
                            )
                            .changed()
                        {
                            *action = Some(Action::Preview);
                        }
                    });
                    cols[1].horizontal(|ui| {
                        ui.label("Tramo β2 cte (G1)");
                        if ui
                            .add(
                                egui::DragValue::new(&mut ap.const_beta_te)
                                    .range(0.0..=0.4)
                                    .speed(0.01),
                            )
                            .changed()
                        {
                            *action = Some(Action::Preview);
                        }
                    });
                });
                ui.horizontal(|ui| {
                    if ui.small_button("+ Añadir punto β(x)").clicked() && ap.control_points.len() < 4 {
                        let next_x = if let Some(last) = ap.control_points.last() {
                            (0.5 * (last[0] + 1.0)).clamp(0.1, 0.9)
                        } else {
                            0.5
                        };
                        let initial_beta_deg = preview
                            .and_then(|p| p.curves.get(selected_span).or_else(|| p.curves.first()))
                            .and_then(|curve| {
                                curve
                                    .points
                                    .iter()
                                    .min_by(|a, b| {
                                        (a.xi - next_x)
                                            .abs()
                                            .total_cmp(&(b.xi - next_x).abs())
                                    })
                                    .map(|pt| pt.beta_deg.clamp(8.0, 84.0))
                            })
                            .unwrap_or(22.0);
                        ap.control_points.push([next_x, initial_beta_deg.to_radians()]);
                        *action = Some(Action::Preview);
                    }
                    if ui.small_button("− Quitar último").clicked() && !ap.control_points.is_empty() {
                        ap.control_points.pop();
                        *action = Some(Action::Preview);
                    }
                });
                let len = ap.control_points.len();
                for i in 0..len {
                    let lo_x = if i == 0 { 0.05 } else { ap.control_points[i - 1][0] + 0.04 };
                    let hi_x = if i + 1 == len { 0.95 } else { ap.control_points[i + 1][0] - 0.04 };
                    let mut x = ap.control_points[i][0];
                    let mut b_deg = ap.control_points[i][1].to_degrees();
                    ui.horizontal(|ui| {
                        ui.label(format!("P{}", i + 1));
                        if ui.add(egui::DragValue::new(&mut x).range(lo_x..=hi_x.max(lo_x)).speed(0.01)).changed() {
                            ap.control_points[i][0] = x;
                            *action = Some(Action::Preview);
                        }
                        if ui.add(egui::DragValue::new(&mut b_deg).range(6.0..=86.0).speed(0.2).suffix("°")).changed() {
                            ap.control_points[i][1] = b_deg.to_radians();
                            *action = Some(Action::Preview);
                        }
                    });
                }
            }
            MeanLineMode::BladeLoading => {
                ensure_len::<BladeLoadingSpanParams>(&mut setup.loading_spans, target_len);
                let lp = &mut setup.loading_spans[slot];
                ui.columns(2, |cols| {
                    cols[0].horizontal(|ui| {
                        ui.label("Carga LE");
                        if ui
                            .add(
                                egui::DragValue::new(&mut lp.le_loading)
                                    .range(0.0..=1.5)
                                    .speed(0.02),
                            )
                            .changed()
                        {
                            *action = Some(Action::Preview);
                        }
                    });
                    cols[1].horizontal(|ui| {
                        ui.label("Pendiente see-saw");
                        if ui
                            .add(
                                egui::DragValue::new(&mut lp.slope)
                                    .range(-2.5..=2.5)
                                    .speed(0.05),
                            )
                            .changed()
                        {
                            *action = Some(Action::Preview);
                        }
                    });
                });
                ui.columns(2, |cols| {
                    cols[0].horizontal(|ui| {
                        ui.label("x₁ (parábola LE)");
                        if ui
                            .add(
                                egui::DragValue::new(&mut lp.x1)
                                    .range(0.10..=(lp.x2 - 0.06).max(0.10))
                                    .speed(0.01),
                            )
                            .changed()
                        {
                            *action = Some(Action::Preview);
                        }
                    });
                    cols[1].horizontal(|ui| {
                        ui.label("x₂ (parábola TE)");
                        if ui
                            .add(
                                egui::DragValue::new(&mut lp.x2)
                                    .range((lp.x1 + 0.06).min(0.90)..=0.90)
                                    .speed(0.01),
                            )
                            .changed()
                        {
                            *action = Some(Action::Preview);
                        }
                    });
                });
            }
            _ => {}
        }
}

fn blade_diagnostics_summary(
    ui: &mut egui::Ui,
    workspace: &crate::project::Workspace,
    t: &tokens::Tokens,
) {
    parameter_group(ui, "Diagnósticos del álabe (3D / B'(M) / A1q)", true, t, |ui| {
        if let Ok(geom) = &workspace.analysis.geometry {
            let meridian = workspace.analysis.meridian.as_ref().ok();
            let lean = hm_design::blade_diagnostics::blade_lean_analysis(&geom.impeller);
            let throat = hm_design::blade_diagnostics::inlet_throat_3d(
                &workspace.analysis.result,
                &geom.impeller,
                meridian,
            );
            let load3d = hm_design::blade_diagnostics::effective_blade_loading_3d(
                &workspace.analysis.result,
                &geom.impeller,
            );
            let demold = hm_design::blade_diagnostics::analyze_span_demolding(
                &workspace.analysis.result,
                &geom.impeller,
            );
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                ui.label(
                    RichText::new(format!(
                        "Δφ efectivo {:.1}°",
                        geom.impeller.effective_wrap_angle().to_degrees()
                    ))
                    .size(10.5)
                    .color(t.text),
                );
                if let Some(l) = load3d {
                    ui.label(
                        RichText::new(format!(
                            "ξeff 3D {:.2} (peor {:.2} · adm {:.2})",
                            l.mean_xi, l.worst_xi, l.allowable_xi
                        ))
                        .size(10.5)
                        .color(t.text),
                    );
                }
                if let Some(ln) = lean {
                    ui.label(
                        RichText::new(format!(
                            "Lean λ_máx {:.1}° (e·cos λ {:.2} mm)",
                            ln.max_abs_lean_deg, ln.min_effective_thickness_mm
                        ))
                        .size(10.5)
                        .color(t.text),
                    );
                }
                if let Some(th) = throat {
                    ui.label(
                        RichText::new(format!(
                            "A1q {:.1} cm² · w1q/w1m {:.2}",
                            th.area_m2 * 1.0e4,
                            th.w1q_over_w1m
                        ))
                        .size(10.5)
                        .color(t.text),
                    );
                }
                let (demold_label, demold_color) = if demold.guaranteed_ruled {
                    ("Desmoldeo: Reglado OK (0,0 mm)".to_string(), t.text)
                } else if demold.has_undercut_risk {
                    (
                        format!(
                            "Desmoldeo: Contrasalida ({:.1} mm · {:.1}°)",
                            demold.max_sagitta_mm, demold.max_undercut_angle_deg
                        ),
                        t.error,
                    )
                } else {
                    (
                        format!(
                            "Desmoldeo: OK (flecha {:.2} mm · {:.1}°)",
                            demold.max_sagitta_mm, demold.max_undercut_angle_deg
                        ),
                        t.text,
                    )
                };
                ui.label(RichText::new(demold_label).size(10.5).color(demold_color));
            });
            ui.add_space(4.0);
        }

        let relevant: Vec<_> = workspace
            .analysis
            .diagnostics
            .iter()
            .filter(|d| {
                matches!(
                    d.code.as_str(),
                    "HM-DES-036"
                        | "HM-DES-050"
                        | "HM-DES-055"
                        | "HM-DES-056"
                        | "HM-DES-057"
                        | "HM-DES-058"
                        | "HM-DES-059"
                        | "HM-DES-060"
                        | "HM-DES-061"
                )
            })
            .collect();
        if relevant.is_empty() {
            ui.label(
                RichText::new("Sin alertas hidráulicas ni geométricas en el álabe.")
                    .size(10.5)
                    .color(t.text_weak),
            );
        } else {
            for diag in relevant {
                let color = match diag.severity {
                    hm_core::Severity::Blocking
                    | hm_core::Severity::Error
                    | hm_core::Severity::Warning => t.error,
                    hm_core::Severity::Info => t.text_weak,
                };
                ui.label(
                    RichText::new(format!("{} · {}", diag.code, diag.message))
                        .size(10.5)
                        .color(color),
                );
            }
        }
    });
}

fn numeric(ui: &mut egui::Ui, label: &str, value: &mut f64, suffix: &str) {
    ui.push_id(label, |ui| {
        let caption = ui.label(label);
        ui.add(
            egui::DragValue::new(value)
                .speed(0.1)
                .max_decimals(3)
                .suffix(suffix),
        )
        .labelled_by(caption.id);
    });
}

fn choice<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut T,
    options: &[(T, &str)],
) {
    let current = options
        .iter()
        .find(|(option, _)| option == value)
        .map_or("Específico", |(_, name)| *name);
    ui.horizontal(|ui| {
        let caption = ui.label(label);
        let combo_w = (ui.available_width() * 0.62).clamp(130.0, 196.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            egui::ComboBox::from_id_salt(label)
                .width(combo_w)
                .selected_text(current)
                .show_ui(ui, |ui| {
                    for &(option, name) in options {
                        ui.selectable_value(value, option, name);
                    }
                })
                .response
                .labelled_by(caption.id);
        });
    });
}

fn optional_value(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut Option<f64>,
    automatic: f64,
    scale: f64,
    range: std::ops::RangeInclusive<f64>,
    suffix: &str,
) {
    ui.push_id(label, |ui| {
        ui.label(label);
        let mut manual = value.is_some();
        ui.horizontal_wrapped(|ui| {
            if ui.checkbox(&mut manual, "Fijar").changed() {
                *value = manual.then_some(automatic);
            }
            if let Some(value) = value {
                let mut displayed = *value * scale;
                if ui
                    .add(
                        egui::DragValue::new(&mut displayed)
                            .range(range)
                            .suffix(suffix)
                            .speed(0.01),
                    )
                    .changed()
                {
                    *value = displayed / scale;
                }
            } else if ui
                .add(
                    egui::Button::new(
                        RichText::new(format!("{:.2}{suffix}", automatic * scale))
                            .size(11.0)
                            .weak(),
                    )
                    .frame(false),
                )
                .on_hover_text("Valor calculado de referencia. Haz clic para editarlo.")
                .clicked()
            {
                *value = Some(automatic);
            }
        });
    });
}

fn parameter_group(
    ui: &mut egui::Ui,
    label: &str,
    open: bool,
    t: &tokens::Tokens,
    body: impl FnOnce(&mut egui::Ui),
) {
    egui::Frame::new()
        .fill(t.panel_alt)
        .stroke(Stroke::new(1.0, t.border))
        .corner_radius(8.0)
        .inner_margin(Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            egui::CollapsingHeader::new(RichText::new(label).size(12.0).strong().color(t.text))
                .default_open(open)
                .show(ui, |ui| {
                    ui.add_space(6.0);
                    body(ui);
                });
        });
    ui.add_space(5.0);
}

fn closest_station(
    lines: &[(Option<Fiber>, Vec<egui::Pos2>)],
    pointer: egui::Pos2,
    selected: Option<Fiber>,
) -> Option<(Option<Fiber>, usize)> {
    let mut closest = None;
    let mut best = 9.0_f32.powi(2);
    for (fiber, line) in lines {
        for (index, segment) in line.windows(2).enumerate() {
            let edge = segment[1] - segment[0];
            let along = ((pointer - segment[0]).dot(edge) / edge.length_sq().max(f32::EPSILON))
                .clamp(0.0, 1.0);
            let distance = pointer.distance_sq(segment[0] + edge * along);
            if distance < best || (distance == best && *fiber == selected && closest.is_some()) {
                best = distance;
                closest = Some((*fiber, index + usize::from(along > 0.5)));
            }
        }
    }
    closest
}

pub(super) fn fiber_name(fiber: Option<Fiber>) -> &'static str {
    match fiber {
        Some(Fiber::Hub) => "Cubo",
        Some(Fiber::Quarter) => "25 %",
        Some(Fiber::Mean) => "Media",
        Some(Fiber::ThreeQuarter) => "75 %",
        Some(Fiber::Shroud) => "Tapa",
        None => "Álabe",
    }
}

fn curve_color(fiber: Option<Fiber>, t: &tokens::Tokens) -> Color32 {
    match fiber {
        Some(Fiber::Hub) => t.axis_z,
        Some(Fiber::Quarter) => t.axis_x,
        Some(Fiber::ThreeQuarter) => t.ok,
        Some(Fiber::Shroud) => t.warn,
        _ => t.accent,
    }
}

fn section(ui: &mut egui::Ui, title: &str, t: &tokens::Tokens) {
    ui.add_space(4.0);
    ui.label(
        RichText::new(title)
            .size(10.5)
            .family(egui::FontFamily::Name(std::sync::Arc::from(
                "InterSemiBold",
            )))
            .color(t.accent),
    );
    ui.add_space(2.0);
}

fn field_pair(
    ui: &mut egui::Ui,
    left: (&str, &str, &str, &mut String),
    right: (&str, &str, &str, &mut String),
) {
    ui.columns(2, |columns| {
        field(&mut columns[0], left.0, left.1, left.2, left.3);
        field(&mut columns[1], right.0, right.1, right.2, right.3);
    });
    ui.add_space(2.0);
}

fn field(ui: &mut egui::Ui, label: &str, hint: &str, placeholder: &str, value: &mut String) {
    let t = tokens::of(ui.ctx());
    ui.label(RichText::new(label).size(11.0).color(t.text));
    egui::Frame::new()
        .fill(t.panel)
        .stroke(Stroke::new(1.0, t.border))
        .corner_radius(4.0)
        .inner_margin(Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.add(
                egui::TextEdit::singleline(value)
                    .frame(egui::Frame::NONE)
                    .desired_width(f32::INFINITY)
                    .hint_text(placeholder)
                    .font(egui::FontId::proportional(12.0)),
            );
        });
    ui.label(RichText::new(hint).size(10.0).color(t.text_weak));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picking_a_curve_keeps_the_selected_fiber_when_lines_overlap() {
        let profile = vec![pos2(0.0, 10.0), pos2(20.0, 10.0), pos2(40.0, 5.0)];
        let lines = [
            (Some(Fiber::Hub), profile.clone()),
            (Some(Fiber::Shroud), profile),
        ];
        assert_eq!(
            closest_station(&lines, pos2(18.0, 11.0), Some(Fiber::Shroud)),
            Some((Some(Fiber::Shroud), 1))
        );
        assert_eq!(closest_station(&lines, pos2(20.0, 30.0), None), None);
    }

    #[test]
    fn bloque_b_span_slot_mapping_and_live_preview_engineering_curves() {
        use hm_design::{
            BladeAngleSpanParams, BladeShape, ConformalSpanParams, MeanLineMode, MeanLineSetup,
            SpanCoupling,
        };

        // 1. Verificar mapeo de span activo en modos acoplado lineal e independiente (2..=9 spans).
        assert_eq!(
            active_span_param_slot(SpanCoupling::Linear, false, 0, 1),
            (0, 1, "2D")
        );
        assert_eq!(
            active_span_param_slot(SpanCoupling::Linear, true, 0, 5).0,
            0
        );
        assert_eq!(
            active_span_param_slot(SpanCoupling::Linear, true, 4, 5).0,
            1
        );
        assert_eq!(
            active_span_param_slot(SpanCoupling::Linear, true, 2, 5).1,
            2
        );
        for n in 2..=9 {
            let (slot, needed, _) =
                active_span_param_slot(SpanCoupling::Independent, true, n - 1, n);
            assert_eq!(slot, n - 1);
            assert_eq!(needed, n);
        }

        // 2. Verificar que BladePreview construye live_scene + las 5 vistas ingenieriles en 3D
        //    para todos los modos (ConformalTM con 5.º punto, BladeAngle, BladeLoading, PeripheralZT)
        //    e incluso con número par de spans (span_count = 4).
        let ws = crate::project::Workspace::generate(
            &crate::design::SAMPLES[0].2,
            crate::design::SAMPLES[0].0,
        )
        .unwrap();
        let modes = [
            MeanLineMode::ConformalTM,
            MeanLineMode::BladeAngle,
            MeanLineMode::BladeLoading,
            MeanLineMode::PeripheralZT,
        ];
        for mode in modes {
            let mut edits = hm_engine::design_edits(&ws.project);
            edits.blade_setup.shape = BladeShape::Free3d;
            let mut ml = MeanLineSetup::default();
            ml.mode = mode;
            ml.span_count = Some(4); // número par para validar que no depende de Fiber::Mean
            ml.coupling = SpanCoupling::Linear;
            let mut hub = ConformalSpanParams::default();
            if mode == MeanLineMode::ConformalTM {
                hub.central_point = Some([0.45, 0.50]);
            }
            ml.conformal_spans = vec![hub, ConformalSpanParams::default()];
            if mode == MeanLineMode::BladeAngle {
                let mut hub_ang = BladeAngleSpanParams::default();
                hub_ang.control_points = vec![[0.5, 22.0_f64.to_radians()]];
                let mut shr_ang = BladeAngleSpanParams::default();
                shr_ang.control_points = vec![[0.5, 21.0_f64.to_radians()]];
                ml.angle_spans = vec![hub_ang, shr_ang];
            }
            edits.blade_setup.mean_line = Some(ml);

            let preview = ws
                .blade_preview(&edits)
                .unwrap_or_else(|e| panic!("preview falló para {mode:?}: {e:?}"));

            // B.1: live_scene debe poblar malla y contornos analíticos de los 4 spans × Z álabes.
            assert!(
                !preview.live_scene.span_profiles.is_empty(),
                "live_scene debe incluir perfiles analíticos por span ({mode:?})"
            );
            assert_eq!(preview.curves.len(), 4, "4 curvas para span_count = 4");
            // B.4: verificar datos de las 5 vistas ingenieriles: (t,m), β_B/β_F, B'(M), (z,T), κ_tm/λ(M)
            assert!(
                !preview.lean_deg.is_empty() && preview.lean_deg.iter().all(|v| v.is_finite()),
                "lean_deg debe estar poblado ({mode:?})"
            );
            for curve in &preview.curves {
                assert!(curve.points.len() >= 10);
                assert!(
                    curve.points.iter().all(|p| p
                        .beta_flow_deg
                        .is_none_or(|v| v.is_finite())
                        && p.loading_b_prime.is_none_or(|v| v.is_finite())
                        && p.z_mm.is_finite()
                        && p.t_arc_mm.is_finite()
                        && p.curvature_tm.is_finite()),
                    "todos los canales ingenieriles deben ser finitos ({mode:?})"
                );
                assert!(
                    curve.points.iter().any(|p| p.beta_flow_deg.is_some()),
                    "β_F debe estar poblado ({mode:?})"
                );
                assert!(
                    curve
                        .points
                        .iter()
                        .any(|p| p.loading_b_prime.is_some_and(|v| v.abs() > 1e-6)),
                    "B'(M) debe tener carga no nula ({mode:?})"
                );
            }
            // Verificar que edge_sections (Cubo/Media/Tapa) también funciona con 4 spans pares.
            assert!(
                !preview.edge_sections.is_empty(),
                "edge_sections debe poblarse incluso con span_count par ({mode:?})"
            );
        }
        // Asegurar que el workspace original sigue con motor moderno por defecto.
        assert!(ws.project.design.blade_setup.mean_line.is_some());
    }
}
