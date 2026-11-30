//! Croquis del meridiano: el espacio de trabajo para editar el perfil.

use eframe::egui;
use egui::{Color32, FontId, Margin, RichText, Sense, Stroke, Vec2, pos2, vec2};
use hm_design::meridian::{CENTERLINE_CONTROL, ControlPoint, MeridionalModel, Moved, Wall};

use crate::app::App;
use crate::kit::tokens;
use crate::project::MeridianForm;
use crate::state::State;

const GRID_PX: f32 = 64.0;

pub(crate) fn show(app: &mut App, ui: &mut egui::Ui) {
    let t = tokens::of(ui.ctx());
    let mut form = app.state.meridian_form.clone();
    let original = form.clone();
    let model = app
        .state
        .meridian_preview
        .clone()
        .or_else(|| app.state.meridian.clone());
    let mut apply = false;
    let mut apply_to_blades = false;
    let mut cancel = false;
    let mut open_material = false;

    egui::Panel::top("hmflow_sketch_toolbar")
        .exact_size(50.0)
        .show_separator_line(false)
        .frame(
            egui::Frame::new()
                .fill(t.panel)
                .stroke(Stroke::new(1.0, t.border))
                .inner_margin(Margin::symmetric(12, 4)),
        )
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Meridiano · croquis")
                            .size(14.0)
                            .family(egui::FontFamily::Name(std::sync::Arc::from(
                                "InterSemiBold",
                            )))
                            .color(t.text),
                    );
                    ui.label(
                        RichText::new(app.state.project_name())
                            .size(9.0)
                            .color(t.text_weak),
                    );
                });
                ui.add_space(10.0);
                if ui
                    .add(
                        egui::Button::new(RichText::new("Ajustar").size(10.0).color(t.text))
                            .fill(t.panel_alt)
                            .stroke(Stroke::new(1.0, t.border))
                            .corner_radius(6.0)
                            .min_size(vec2(88.0, 28.0)),
                    )
                    .clicked()
                {
                    app.state.sketch_need_fit = true;
                }
                ui.checkbox(
                    &mut app.state.sketch_grid,
                    RichText::new("Rejilla").size(10.0).color(t.text),
                );
                ui.separator();
                if let Some(cursor) = app.state.sketch_cursor {
                    ui.label(
                        RichText::new(format!("z {:.1} · r {:.1} mm", cursor[0], cursor[1]))
                            .size(9.0)
                            .color(t.text_weak),
                    );
                }
                ui.label(
                    RichText::new(format!("1 mm = {:.1} px", app.state.sketch_zoom))
                        .size(9.0)
                        .color(t.text_weak),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Aplicar e ir a Álabes →")
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(t.accent)
                            .corner_radius(6.0)
                            .min_size(vec2(168.0, 30.0)),
                        )
                        .on_hover_text("Aplica el meridiano y continúa al Paso 3: Editor de álabes")
                        .clicked()
                    {
                        apply_to_blades = true;
                    }
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Aplicar y ver 3D").size(10.5).color(t.text),
                            )
                            .fill(t.panel_alt)
                            .stroke(Stroke::new(1.0, t.border))
                            .corner_radius(6.0)
                            .min_size(vec2(120.0, 30.0)),
                        )
                        .clicked()
                    {
                        apply = true;
                    }
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Cancelar").size(10.5).color(t.text_weak))
                                .fill(t.panel_alt)
                                .stroke(Stroke::new(1.0, t.border))
                                .corner_radius(6.0)
                                .min_size(vec2(84.0, 30.0)),
                        )
                        .clicked()
                    {
                        cancel = true;
                    }
                });
            });
        });

    egui::Panel::right("hmflow_sketch_inspector")
        .exact_size(322.0)
        .resizable(false)
        .show_separator_line(false)
        .frame(
            egui::Frame::new()
                .fill(t.panel)
                .stroke(Stroke::new(1.0, t.border))
                .inner_margin(Margin::symmetric(12, 8)),
        )
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("hmflow_sketch_inspector_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    inspector(ui, &form, model.as_ref(), app.state.sketch_selected, t);
                    let can_switch = app.state.project.as_ref().is_some_and(|w| {
                        w.special_rotor().is_none()
                            && form == MeridianForm::from_project(&w.project)
                    });
                    open_material = ui
                        .add_enabled(can_switch, egui::Button::new("Material del rodete"))
                        .on_disabled_hover_text("Aplica o cancela el borrador del canal.")
                        .clicked();
                    ui.add_space(6.0);
                    super::meridian_edit::form_fields(ui, &mut form, model.as_ref());
                    if !app.state.meridian_errors.is_empty() {
                        ui.add_space(6.0);
                        for error in &app.state.meridian_errors {
                            ui.label(RichText::new(error).size(9.0).color(t.error));
                        }
                    }
                });
        });

    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(t.viewport))
        .show(ui, |ui| {
            let size = ui.available_size();
            let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
            painter_canvas(
                &mut app.state,
                ui,
                rect,
                &response,
                model.as_ref(),
                &mut form,
                t,
            );
        });

    let changed = form != original;
    app.state.meridian_form = form;
    if cancel {
        app.state.close_sketch();
    } else if open_material && !changed {
        app.state.open_material();
    } else if apply_to_blades {
        if app.state.apply_meridian() {
            app.state.open_blade_editor();
        }
    } else if apply {
        app.state.apply_meridian();
    } else if changed {
        app.state.preview_meridian();
    }
}

fn inspector(
    ui: &mut egui::Ui,
    form: &MeridianForm,
    model: Option<&MeridionalModel>,
    selected: Option<ControlPoint>,
    t: &tokens::Tokens,
) {
    ui.label(
        RichText::new("Perfil")
            .size(11.5)
            .family(egui::FontFamily::Name(std::sync::Arc::from(
                "InterSemiBold",
            )))
            .color(t.accent),
    );
    if let Some(model) = model {
        let params = &model.params;
        for (label, value) in [
            ("d1i", format!("{:.1} mm", params.d1i)),
            ("Ancho de entrada", format!("{:.1} mm", params.inlet_width)),
            ("Borde de ataque", format!("{:.1} mm", params.edge_length)),
            ("Área de entrada", format!("{:.0} mm²", params.edge_area)),
            (
                "Inclinación del borde",
                format!("{:.1}°", params.edge_angle),
            ),
            (
                "dH escrito",
                if form.hub_diameter.trim().is_empty() {
                    format!("{:.1} mm (calc.)", params.d1i)
                } else {
                    form.hub_diameter.clone()
                },
            ),
            (
                "Longitud axial zE",
                if form.axial_length.trim().is_empty() {
                    format!("{:.1} mm (calc.)", params.z_e)
                } else {
                    format!("{:.1} mm · editado", params.z_e)
                },
            ),
            (
                "Radio mín. tapa",
                format!(
                    "{:.1} mm ({:.2}·b1)",
                    params.shroud.min_radius,
                    params.shroud.min_radius / params.inlet_width
                ),
            ),
        ] {
            ui.horizontal(|ui| {
                ui.label(RichText::new(label).size(9.0).color(t.text_weak));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(value).size(9.5).color(t.text));
                });
            });
        }
        if let Some(control) = selected
            && let Some(at) = model.control_position(control)
        {
            ui.add_space(2.0);
            ui.label(
                RichText::new(format!(
                    "{} · z {:.2} · r {:.2} mm",
                    control_label(control),
                    at[0],
                    at[1]
                ))
                .size(9.0)
                .color(t.accent),
            );
        }
    } else {
        ui.label(
            RichText::new("Sin geometría. Corrige las cajas.")
                .size(9.5)
                .color(t.warn),
        );
    }
    ui.add_space(4.0);
    ui.separator();
    ui.add_space(4.0);
}

fn painter_canvas(
    state: &mut State,
    ui: &mut egui::Ui,
    rect: egui::Rect,
    response: &egui::Response,
    model: Option<&MeridionalModel>,
    form: &mut MeridianForm,
    t: &tokens::Tokens,
) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, t.viewport);
    let Some(model) = model else {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "Sin vista previa",
            FontId::proportional(12.0),
            t.text_weak,
        );
        return;
    };
    if state.sketch_need_fit {
        fit(model, rect, state);
    }
    let zoom = state.sketch_zoom.max(0.05);
    let origin = rect.min + Vec2::new(state.sketch_origin[0], state.sketch_origin[1]);
    let to_screen = |point: [f64; 2]| {
        pos2(
            origin.x + point[0] as f32 * zoom,
            origin.y - point[1] as f32 * zoom,
        )
    };
    let to_model = |point: egui::Pos2| {
        [
            ((point.x - origin.x) / zoom) as f64,
            (-(point.y - origin.y) / zoom) as f64,
        ]
    };

    if state.sketch_grid {
        grid(&painter, rect, origin, zoom, t);
    }

    for curve in &model.curves {
        if curve.points.len() < 2 {
            continue;
        }
        let (color, width) = super::geometry::style(&curve.name, t);
        let points: Vec<egui::Pos2> = curve.points.iter().map(|point| to_screen(*point)).collect();
        painter.add(egui::Shape::line(points, Stroke::new(width, color)));
    }

    if model.params.centerline.is_some() {
        let stations = model.channel_from(0.0, 0.0);
        let stroke = Stroke::new(1.0, t.text_weak);
        painter.add(egui::Shape::line(
            stations
                .iter()
                .map(|station| to_screen([station.z, station.r]))
                .collect(),
            stroke,
        ));
        for i in 1..=3 {
            let station = &stations[(stations.len() - 1) * i / 4];
            painter.line_segment(
                [
                    to_screen(station.hub_point),
                    to_screen(station.shroud_point),
                ],
                Stroke::new(1.0, t.text_weak.gamma_multiply(0.4)),
            );
            if i != 2 {
                painter.circle_filled(to_screen([station.z, station.r]), 2.5, t.text);
            }
        }
    }

    let mut handles = model.edge_handles();
    if form.centerline.enabled {
        handles.extend(model.centerline_handle());
    } else {
        handles.extend(model.handles());
    }
    for handle in &handles {
        if let Some((a, b)) = handle.line {
            painter.line_segment(
                [to_screen(a), to_screen(b)],
                Stroke::new(1.0, t.text_weak.gamma_multiply(0.55)),
            );
        }
    }

    let pointer = response.hover_pos();
    let hovered = pointer.and_then(|pointer| {
        handles
            .iter()
            .map(|handle| (handle.control, to_screen(handle.at).distance(pointer)))
            .filter(|(_, distance)| *distance <= 12.0)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(control, _)| control)
    });

    for handle in &handles {
        let at = to_screen(handle.at);
        let selected = state.sketch_selected == Some(handle.control);
        let hot = hovered == Some(handle.control) || state.sketch_drag == Some(handle.control);
        let color = if selected || hot { t.accent } else { t.text };
        let radius = if selected || hot { 5.5 } else { 4.0 };
        painter.circle_filled(at, radius + 1.5, t.viewport);
        painter.circle_stroke(at, radius, Stroke::new(1.5, color));
        if handle.control.index == 2 || selected {
            painter.circle_filled(at, 1.5, color);
        }
    }

    if let Some(pointer) = pointer {
        if let Some(control) = hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if let Some(at) = model.control_position(control) {
                painter.text(
                    to_screen(at) + vec2(9.0, -9.0),
                    egui::Align2::LEFT_BOTTOM,
                    format!("{} · {:.1}, {:.1}", control_label(control), at[0], at[1]),
                    FontId::proportional(9.0),
                    t.text,
                );
            }
        } else if state.sketch_drag.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        state.sketch_cursor = Some(to_model(pointer));
    } else {
        state.sketch_cursor = None;
    }

    if response.clicked() {
        state.sketch_selected = hovered;
    }
    if response.drag_started() {
        state.sketch_drag = hovered;
        if let Some(control) = hovered {
            state.sketch_selected = Some(control);
        }
    }
    if response.dragged() {
        if let (Some(control), Some(pointer)) = (state.sketch_drag, response.interact_pointer_pos())
        {
            if handles.iter().any(|handle| handle.control == control) {
                let moved = model.moved(control, to_model(pointer));
                write_moved(form, control, moved);
            }
        } else {
            let delta = response.drag_delta();
            state.sketch_origin[0] += delta.x;
            state.sketch_origin[1] += delta.y;
        }
    }
    if response.drag_stopped() {
        state.sketch_drag = None;
    }

    if response.double_clicked() {
        state.sketch_need_fit = true;
    }
    if response.hovered() {
        let scroll = ui.input(|input| input.smooth_scroll_delta.y);
        if scroll.abs() > 0.01
            && let Some(pointer) = response.hover_pos()
        {
            let before = to_model(pointer);
            let next = (state.sketch_zoom * (1.0 + scroll * 0.0015)).clamp(0.15, 60.0);
            state.sketch_zoom = next;
            state.sketch_origin = [
                pointer.x - rect.min.x - before[0] as f32 * next,
                pointer.y - rect.min.y + before[1] as f32 * next,
            ];
        }
    }
}

fn grid(
    painter: &egui::Painter,
    rect: egui::Rect,
    origin: egui::Pos2,
    zoom: f32,
    t: &tokens::Tokens,
) {
    let z0 = ((rect.left() - origin.x) / zoom) as f64;
    let z1 = ((rect.right() - origin.x) / zoom) as f64;
    let r0 = (-(rect.bottom() - origin.y) / zoom) as f64;
    let r1 = (-(rect.top() - origin.y) / zoom) as f64;
    let step = nice_step(GRID_PX / zoom);
    let first_z = (z0 / step).floor() * step;
    let first_r = (r0 / step).floor() * step;
    let mut z = first_z;
    while z <= z1 {
        let x = origin.x + z as f32 * zoom;
        let strong = z.abs() < step * 0.01;
        painter.line_segment(
            [pos2(x, rect.top()), pos2(x, rect.bottom())],
            Stroke::new(
                if strong { 1.2 } else { 1.0 },
                if strong {
                    t.grid
                } else {
                    t.grid.gamma_multiply(0.55)
                },
            ),
        );
        if (z / step).round() as i32 % 2 == 0 {
            painter.text(
                pos2(x, rect.bottom() - 4.0),
                egui::Align2::CENTER_BOTTOM,
                grid_label(z, step),
                FontId::proportional(8.0),
                t.text_weak,
            );
        }
        z += step;
    }
    let mut r = first_r;
    while r <= r1 {
        let y = origin.y - r as f32 * zoom;
        let strong = r.abs() < step * 0.01;
        painter.line_segment(
            [pos2(rect.left(), y), pos2(rect.right(), y)],
            Stroke::new(
                if strong { 1.2 } else { 1.0 },
                if strong {
                    t.grid
                } else {
                    t.grid.gamma_multiply(0.55)
                },
            ),
        );
        if (r / step).round() as i32 % 2 == 0 {
            painter.text(
                pos2(rect.left() + 4.0, y),
                egui::Align2::LEFT_CENTER,
                grid_label(r, step),
                FontId::proportional(8.0),
                t.text_weak,
            );
        }
        r += step;
    }
    painter.text(
        pos2(rect.left() + 8.0, rect.top() + 8.0),
        egui::Align2::LEFT_TOP,
        format!("z (mm) · rejilla {} mm", grid_label(step, step)),
        FontId::proportional(9.0),
        t.text_weak,
    );
    painter.text(
        pos2(rect.left() + 8.0, rect.top() + 24.0),
        egui::Align2::LEFT_TOP,
        "r (mm)",
        FontId::proportional(9.0),
        t.text_weak,
    );
}

fn grid_label(value: f64, step: f64) -> String {
    if step >= 1.0 {
        format!("{value:.0}")
    } else if step >= 0.1 {
        format!("{value:.1}")
    } else {
        format!("{value:.2}")
    }
}

fn nice_step(raw: f32) -> f64 {
    let raw = raw.max(0.01);
    let power = 10f64.powf((raw as f64).log10().floor());
    for factor in [1.0, 2.0, 5.0, 10.0] {
        let step = factor * power;
        if step >= raw as f64 {
            return step;
        }
    }
    10.0 * power
}

fn fit(model: &MeridionalModel, rect: egui::Rect, state: &mut State) {
    let mut min = [f64::INFINITY; 2];
    let mut max = [f64::NEG_INFINITY; 2];
    for curve in &model.curves {
        for point in &curve.points {
            for axis in 0..2 {
                min[axis] = min[axis].min(point[axis]);
                max[axis] = max[axis].max(point[axis]);
            }
        }
    }
    if !min[0].is_finite() {
        return;
    }
    let span = [(max[0] - min[0]).max(1.0), (max[1] - min[1]).max(1.0)];
    let available = [
        (rect.width() - 100.0).max(80.0),
        (rect.height() - 100.0).max(80.0),
    ];
    let zoom = (available[0] as f64 / span[0])
        .min(available[1] as f64 / span[1])
        .clamp(0.15, 60.0) as f32;
    let content = [span[0] as f32 * zoom, span[1] as f32 * zoom];
    let origin_x = rect.left() + 50.0 + (available[0] - content[0]) / 2.0 - min[0] as f32 * zoom;
    let origin_y = rect.bottom() - 50.0 - (available[1] - content[1]) / 2.0 + min[1] as f32 * zoom;
    state.sketch_zoom = zoom;
    state.sketch_origin = [origin_x - rect.min.x, origin_y - rect.min.y];
    state.sketch_need_fit = false;
}

fn write_moved(form: &mut MeridianForm, control: ControlPoint, moved: Moved) -> bool {
    if control == CENTERLINE_CONTROL {
        let Moved::Point([z, r]) = moved else {
            return false;
        };
        let (z, r) = (length_text(z), length_text(r));
        let changed = form.centerline.offset_z != z || form.centerline.offset_r != r;
        form.centerline.offset_z = z;
        form.centerline.offset_r = r;
        return changed;
    }
    if let Moved::Fraction(fraction) = moved {
        let target = match control.wall {
            Wall::Shroud => &mut form.edge_shroud,
            Wall::Hub => &mut form.edge_hub,
        };
        let text = format!("{fraction:.3}");
        let changed = *target != text;
        *target = text;
        return changed;
    }
    if let Moved::EdgeExtent {
        shroud_fraction,
        delta,
        ..
    } = moved
    {
        let shroud = format!("{shroud_fraction:.3}");
        let delta = length_text(delta);
        let changed = form.edge_shroud != shroud
            || !form.edge_hub.is_empty()
            || form.edge_extent_delta != delta;
        form.edge_shroud = shroud;
        form.edge_hub.clear();
        form.edge_extent_delta = delta;
        return changed;
    }
    if control.index >= 5 {
        let edge = &mut form.edge;
        let updates: Vec<(&mut String, String)> = match (moved, control.index) {
            (Moved::EdgePoint { along, offset }, 6) => {
                let offset = if offset.abs() < 0.005 { 0.0 } else { offset };
                vec![
                    (&mut edge.p2_along, format!("{along:.3}")),
                    (&mut edge.p2_offset, length_text(offset)),
                ]
            }
            (Moved::Arm { angle, length }, 5) => vec![
                (&mut edge.start_angle_deg, angle_text(angle)),
                (&mut edge.start_length, length_text(length)),
            ],
            (Moved::Arm { angle, length }, 7) => vec![
                (&mut edge.end_angle_deg, angle_text(angle)),
                (&mut edge.end_length, length_text(length)),
            ],
            _ => return false,
        };
        let mut changed = false;
        for (target, text) in updates {
            if *target != text {
                *target = text;
                changed = true;
            }
        }
        return changed;
    }
    let wall = match control.wall {
        Wall::Shroud => &mut form.shroud,
        Wall::Hub => &mut form.hub,
    };
    let updates: Vec<(&mut String, String)> = match (moved, control.index) {
        (Moved::Point([z, r]), _) => vec![
            (&mut wall.p2_z, length_text(z)),
            (&mut wall.p2_r, length_text(r)),
        ],
        (Moved::Arm { angle, length }, 1) => vec![
            (&mut wall.start_angle_deg, angle_text(angle)),
            (&mut wall.start_length, length_text(length)),
        ],
        (Moved::Arm { angle, length }, _) => vec![
            (&mut wall.end_angle_deg, angle_text(angle)),
            (&mut wall.end_length, length_text(length)),
        ],
        _ => return false,
    };
    let mut changed = false;
    for (target, text) in updates {
        if *target != text {
            *target = text;
            changed = true;
        }
    }
    changed
}

fn length_text(value: f64) -> String {
    format!("{value:.2} mm")
}

fn angle_text(value: f64) -> String {
    format!("{value:.1}")
}

fn control_label(control: ControlPoint) -> &'static str {
    match control.index {
        0 => match control.wall {
            Wall::Shroud => "Borde · tapa",
            Wall::Hub => "Borde · cubo",
        },
        1 => match control.wall {
            Wall::Shroud => "Brazo de inicio · tapa",
            Wall::Hub => "Brazo de inicio · cubo",
        },
        2 => match control.wall {
            Wall::Shroud => "P2 · tapa",
            Wall::Hub => "P2 · cubo",
        },
        3 => match control.wall {
            Wall::Shroud => "Brazo final · tapa",
            Wall::Hub => "Brazo final · cubo",
        },
        5 => "Borde · P1",
        6 => "Borde · P2",
        7 => "Borde · P3",
        9 => "Línea central",
        _ => "Punto",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn control(wall: Wall, index: usize) -> ControlPoint {
        ControlPoint { wall, index }
    }

    #[test]
    fn dragging_p2_writes_the_wall_point() {
        let mut form = MeridianForm::default();
        assert!(write_moved(
            &mut form,
            control(Wall::Shroud, 2),
            Moved::Point([30.0, 25.5])
        ));
        assert_eq!(form.shroud.p2_z, "30.00 mm");
        assert_eq!(form.shroud.p2_r, "25.50 mm");
    }

    #[test]
    fn dragging_an_arm_writes_angle_and_length() {
        let mut form = MeridianForm::default();
        assert!(write_moved(
            &mut form,
            control(Wall::Hub, 1),
            Moved::Arm {
                angle: 45.0,
                length: 12.5
            }
        ));
        assert_eq!(form.hub.start_angle_deg, "45.0");
        assert_eq!(form.hub.start_length, "12.50 mm");
    }

    #[test]
    fn dragging_the_edge_writes_its_fraction() {
        let mut form = MeridianForm::default();
        assert!(write_moved(
            &mut form,
            control(Wall::Shroud, 0),
            Moved::Fraction(0.25)
        ));
        assert_eq!(form.edge_shroud, "0.250");
    }

    #[test]
    fn dragging_the_edge_point_writes_along_and_offset() {
        let mut form = MeridianForm::default();
        assert!(write_moved(
            &mut form,
            control(Wall::Shroud, 6),
            Moved::EdgePoint {
                along: 0.4,
                offset: -1.25
            }
        ));
        assert_eq!(form.edge.p2_along, "0.400");
        assert_eq!(form.edge.p2_offset, "-1.25 mm");
    }

    #[test]
    fn a_coupled_edge_moves_both_extremes() {
        let mut form = MeridianForm {
            edge_hub: "0.3".to_string(),
            ..MeridianForm::default()
        };
        assert!(write_moved(
            &mut form,
            control(Wall::Shroud, 0),
            Moved::EdgeExtent {
                shroud_fraction: 0.2,
                hub_fraction: 0.3,
                delta: 2.0
            }
        ));
        assert_eq!(form.edge_shroud, "0.200");
        assert!(form.edge_hub.is_empty());
        assert_eq!(form.edge_extent_delta, "2.00 mm");
    }
}
