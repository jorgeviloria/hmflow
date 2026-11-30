//! Edición del metal en los bordes de ataque y salida del álabe.

use eframe::egui::{self, Align2, FontId, Pos2, Rect, RichText, Sense, Stroke, pos2, vec2};
use glam::Vec3;
use hm_design::blade_edges::{BladeEdges, EdgeProfile, EdgeShape};
use hm_design::geometry::Fiber;

use super::blade::fiber_name;
use crate::kit::tokens::Tokens;
use crate::mesh::BladeEnd;
use crate::project::BladePreview;
use crate::viewport3d::{self, FiberOverlay, camera::Camera};

#[derive(Clone, Copy, Default, PartialEq)]
enum Display {
    #[default]
    Profile,
    Model,
    Area,
    Velocity,
    Throat,
}

impl Display {
    fn label(self) -> &'static str {
        match self {
            Self::Profile => "Perfil",
            Self::Model => "Detalle 3D",
            Self::Area => "Paso nominal",
            Self::Velocity => "Velocidad en las caras",
            Self::Throat => "Garganta mecanizada",
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct View {
    trailing: bool,
    display: Display,
    fiber: Fiber,
    camera: Option<Camera>,
    guides: bool,
    covers: bool,
}

impl Default for View {
    fn default() -> Self {
        Self {
            trailing: false,
            display: Display::Profile,
            fiber: Fiber::Mean,
            camera: None,
            guides: true,
            covers: false,
        }
    }
}

pub(super) fn show(
    ui: &mut egui::Ui,
    view: &mut View,
    saved: &mut Option<BladeEdges>,
    preview: Option<&BladePreview>,
    height: f32,
    t: &Tokens,
) {
    let previous = view.trailing;
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut view.trailing, false, "Ataque");
        ui.selectable_value(&mut view.trailing, true, "Salida");
        if !view.trailing && view.display == Display::Throat {
            view.display = Display::Profile;
        }
        ui.separator();
        egui::ComboBox::from_id_salt("blade_edge_view")
            .selected_text(view.display.label())
            .show_ui(ui, |ui| {
                for item in [
                    Display::Profile,
                    Display::Model,
                    Display::Area,
                    Display::Velocity,
                    Display::Throat,
                ] {
                    if item == Display::Throat && !view.trailing {
                        continue;
                    }
                    ui.selectable_value(&mut view.display, item, item.label());
                }
            });
    });
    if previous != view.trailing {
        view.camera = None;
    }
    ui.add_space(10.0);
    let mut edges = saved.unwrap_or_default();
    if view.display != Display::Profile && preview.is_some_and(|p| p.edges != edges) {
        ui.label(
            RichText::new("Pulsa Vista previa para actualizar esta vista.").color(t.text_weak),
        );
    }
    match view.display {
        Display::Profile => {
            let edge = if view.trailing {
                &mut edges.trailing
            } else {
                &mut edges.leading
            };
            profile_editor(ui, view, edge, preview, height, t);
            if edges != saved.unwrap_or_default() {
                *saved = (edges != BladeEdges::default()).then_some(edges);
            }
        }
        _ => {
            let Some(preview) = preview else { return };
            match view.display {
                Display::Model => model(ui, view, preview, height, t),
                Display::Area => area(ui, preview, height, t),
                Display::Velocity => velocity(ui, view, preview, height, t),
                Display::Throat => throat(ui, view, preview, t),
                Display::Profile => unreachable!(),
            }
        }
    }
}

fn profile_editor(
    ui: &mut egui::Ui,
    view: &mut View,
    edge: &mut EdgeProfile,
    preview: Option<&BladePreview>,
    height: f32,
    t: &Tokens,
) {
    let wide = ui.available_width() >= 630.0;
    let mut profile = |ui: &mut egui::Ui, edge: &mut EdgeProfile| {
        let Some(preview) = preview else { return };
        if !preview
            .edge_sections
            .iter()
            .any(|(fiber, _)| *fiber == view.fiber)
        {
            view.fiber = Fiber::Mean;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Sección").color(t.text_weak));
            for (fiber, _) in &preview.edge_sections {
                ui.selectable_value(&mut view.fiber, *fiber, fiber_name(Some(*fiber)));
            }
        });
        ui.add_space(8.0);
        if let Some((fiber, samples)) = preview
            .edge_sections
            .iter()
            .find(|(f, _)| *f == view.fiber)
            .or_else(|| preview.edge_sections.first())
        {
            let size = if wide {
                (height - 95.0).clamp(180.0, 375.0)
            } else {
                245.0
            };
            profile_plot(ui, samples, view.trailing, *fiber, edge, size, t);
            if view.trailing {
                ui.label(
                    RichText::new(format!(
                        "Corte final en Detalle 3D · Ø D₂ {:.2} mm",
                        preview.outlet_diameter_mm
                    ))
                    .size(11.0)
                    .color(t.text_weak),
                );
            }
        }
    };
    if wide {
        let width = ui.available_width() - 244.0;
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                vec2(width, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| profile(ui, edge),
            );
            ui.add_space(8.0);
            ui.vertical(|ui| controls(ui, edge, view.trailing, t));
        });
    } else {
        controls(ui, edge, view.trailing, t);
        ui.add_space(10.0);
        profile(ui, edge);
    }
}

fn controls(ui: &mut egui::Ui, edge: &mut EdgeProfile, trailing: bool, t: &Tokens) {
    egui::Frame::new()
        .fill(t.panel_alt)
        .stroke(Stroke::new(1.0, t.border))
        .corner_radius(8.0)
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new("Forma del borde").strong().color(t.text));
            ui.add_space(5.0);
            let label = |shape| match shape {
                EdgeShape::Blunt => "Simple (recto)",
                EdgeShape::Ellipse => "Elipse",
                EdgeShape::Bezier => "Bézier",
                EdgeShape::Linear => "Lineal redondeado",
                EdgeShape::FiledSuction => "Limado por succión",
                EdgeShape::FiledPressure => "Limado por presión",
            };
            egui::ComboBox::from_id_salt("blade_edge_shape")
                .selected_text(label(edge.shape))
                .show_ui(ui, |ui| {
                    for shape in [
                        EdgeShape::Blunt,
                        EdgeShape::Ellipse,
                        EdgeShape::Bezier,
                        EdgeShape::Linear,
                        EdgeShape::FiledSuction,
                        EdgeShape::FiledPressure,
                    ] {
                        if shape.filed() && !trailing {
                            continue;
                        }
                        ui.selectable_value(&mut edge.shape, shape, label(shape));
                    }
                });
            if edge.shape == EdgeShape::Blunt {
                if trailing {
                    ui.add_space(7.0);
                    ui.checkbox(&mut edge.meridional_cutoff, "Recorte al meridiano")
                        .on_hover_text("Aplica el recorte de perfil antes del mecanizado al diámetro exterior D₂.");
                }
                return;
            }
            ui.add_space(10.0);
            if !edge.shape.filed() {
                ui.checkbox(&mut edge.symmetric, "Simétrico");
            }
            ui.add_space(8.0);
            ui.label(RichText::new("Del cubo a la tapa").color(t.text_weak));
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut edge.uniform, true, "Uniforme");
                ui.selectable_value(&mut edge.uniform, false, "Lineal");
            });
            ui.add_space(5.0);
            let length = if edge.uniform {
                "Longitud"
            } else {
                "Longitud · cubo"
            };
            if percent(ui, length, &mut edge.hub_length, 2.0..=20.0)
                .on_hover_text("Longitud de transición como porcentaje del desarrollo del álabe.")
                .changed()
            {
                edge.thickness_ratio = None;
            }
            if !edge.uniform
                && percent(ui, "Longitud · tapa", &mut edge.shroud_length, 2.0..=20.0).changed()
            {
                edge.thickness_ratio = None;
            }
            if !edge.symmetric && !edge.shape.filed() {
                let label = if edge.uniform {
                    "Desplazamiento"
                } else {
                    "Despl. · cubo"
                };
                percent(ui, label, &mut edge.bias, -80.0..=80.0).on_hover_text(
                    "Desplaza la punta hacia presión (+) o succión (−), en % del semiespesor.",
                );
                if !edge.uniform {
                    percent(ui, "Despl. · tapa", &mut edge.shroud_bias, -80.0..=80.0);
                }
            }
            match edge.shape {
                EdgeShape::FiledPressure | EdgeShape::FiledSuction => {
                    let label = if edge.uniform {
                        "Espesor final"
                    } else {
                        "Espesor final · cubo"
                    };
                    percent(ui, label, &mut edge.hub_end_fraction, 10.0..=100.0).on_hover_text(
                        "Espesor que queda, en porcentaje del espesor nominal en D₂.",
                    );
                    if !edge.uniform {
                        percent(
                            ui,
                            "Espesor final · tapa",
                            &mut edge.shroud_end_fraction,
                            10.0..=100.0,
                        );
                    }
                }
                EdgeShape::Bezier => {
                    let label = if edge.uniform {
                        "Curvatura"
                    } else {
                        "Curvatura · cubo"
                    };
                    percent(ui, label, &mut edge.roundness, 10.0..=85.0);
                    if !edge.uniform {
                        percent(
                            ui,
                            "Curvatura · tapa",
                            &mut edge.shroud_roundness,
                            10.0..=85.0,
                        );
                    }
                }
                EdgeShape::Linear => {
                    let label = if edge.uniform {
                        "Redondeo"
                    } else {
                        "Redondeo · cubo"
                    };
                    percent(ui, label, &mut edge.roundness, 10.0..=85.0);
                    if !edge.uniform {
                        percent(
                            ui,
                            "Redondeo · tapa",
                            &mut edge.shroud_roundness,
                            10.0..=85.0,
                        );
                    }
                }
                _ => {}
            }
        });
}

fn percent(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut f64,
    range: std::ops::RangeInclusive<f64>,
) -> egui::Response {
    let mut entered = *value * 100.0;
    let response = ui
        .horizontal(|ui| {
            ui.label(label);
            ui.add(
                egui::DragValue::new(&mut entered)
                    .range(range)
                    .speed(0.25)
                    .suffix(" %"),
            )
        })
        .inner;
    if response.changed() {
        *value = entered * 0.01;
    }
    response
}

fn profile_plot(
    ui: &mut egui::Ui,
    samples: &[[f64; 2]],
    trailing: bool,
    fiber: Fiber,
    edge: &mut EdgeProfile,
    height: f32,
    t: &Tokens,
) {
    let Some(&[chord, _]) = samples.last() else {
        return;
    };
    if chord <= 0.0 {
        return;
    }
    let span = fiber.section_index() as f64 * 0.25;
    let thickness = |distance: f64| {
        let x = if trailing { chord - distance } else { distance };
        let i = samples
            .partition_point(|p| p[0] < x)
            .clamp(1, samples.len() - 1);
        let [a, b] = [samples[i - 1], samples[i]];
        a[1] + (b[1] - a[1]) * ((x - a[0]) / (b[0] - a[0])).clamp(0.0, 1.0)
    };
    let limit = chord * 0.22;
    let end_thickness = thickness(0.0);
    let mut offsets: Vec<_> = (0..=96)
        .map(|i| {
            let x = f64::from(i) / 96.0 * limit;
            (
                x,
                edge.offsets_with_tip(x, chord, span, [thickness(x), end_thickness]),
            )
        })
        .collect();
    let join = edge.effective_length(chord, span, end_thickness);
    offsets.push((
        join,
        edge.offsets_with_tip(join, chord, span, [thickness(join), end_thickness]),
    ));
    offsets.sort_by(|a, b| a.0.total_cmp(&b.0));
    let y = offsets
        .iter()
        .map(|(_, [a, b])| a.abs().max(b.abs()))
        .fold(0.0, f64::max)
        * 1.22;
    if y <= 0.0 {
        return;
    }
    let bounds = if trailing {
        [chord - limit, chord, -y, y]
    } else {
        [0.0, limit, -y, y]
    };
    let (plot, painter, _) = grid(
        ui,
        height,
        bounds,
        "Semiespesor (mm)",
        "Longitud desarrollada (mm)",
        t,
    );
    let map = |x, y_value| point_on(plot, bounds, if trailing { chord - x } else { x }, y_value);
    let mut metal = egui::Mesh::default();
    for (index, &(x, [ps, ss])) in offsets.iter().enumerate() {
        metal.colored_vertex(map(x, ps), t.accent.gamma_multiply(0.27));
        metal.colored_vertex(map(x, ss), t.accent.gamma_multiply(0.27));
        let a = 2 * index as u32;
        if index > 0 {
            metal.add_triangle(a - 2, a, a - 1);
            metal.add_triangle(a - 1, a, a + 1);
        }
    }
    painter.add(egui::Shape::mesh(metal));
    for side in 0..2 {
        let line = offsets
            .iter()
            .map(|(x, values)| map(*x, values[side]))
            .collect();
        painter.add(egui::Shape::line(line, Stroke::new(1.8, t.accent)));
    }
    let tip = edge.offsets_with_tip(0.0, chord, span, [end_thickness; 2]);
    painter.line_segment(
        [map(0.0, tip[0]), map(0.0, tip[1])],
        Stroke::new(1.8, t.accent),
    );
    if edge.shape != EdgeShape::Blunt {
        let [ps, ss] = edge.offsets_with_tip(join, chord, span, [thickness(join), end_thickness]);
        painter.line_segment(
            [map(join, ps), map(join, ss)],
            Stroke::new(1.0, t.text_weak),
        );
        let handle = map(join, ps);
        let editable = edge.uniform || fiber != Fiber::Mean;
        painter.circle_filled(handle, 4.0, if editable { t.accent } else { t.text_weak });
        if editable {
            let hit = ui
                .interact(
                    Rect::from_center_size(handle, vec2(19.0, 19.0)),
                    ui.scope_id().with("blade_edge_transition"),
                    Sense::drag(),
                )
                .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
                .on_hover_text("Arrastra para ajustar la longitud de transición.");
            if hit.dragged()
                && let Some(pointer) = hit.interact_pointer_pos()
            {
                let fraction = f64::from((pointer.x - plot.left()) / plot.width());
                let distance = if trailing { 1.0 - fraction } else { fraction };
                let length = (distance * limit / chord).clamp(0.02, 0.20);
                if edge.uniform || fiber == Fiber::Hub {
                    edge.hub_length = length;
                } else {
                    edge.shroud_length = length;
                }
                edge.thickness_ratio = None;
            }
        }
    }
}

fn model(ui: &mut egui::Ui, view: &mut View, preview: &BladePreview, height: f32, t: &Tokens) {
    let mesh = &preview.mesh;
    let line = mesh
        .blade_line(Some(Fiber::Mean))
        .or_else(|| mesh.blade_line(None));
    let section = line
        .and_then(|points| {
            if view.trailing {
                points.last()
            } else {
                points.first()
            }
        })
        .copied();
    let fit = |camera: &mut Camera| {
        let inward = line.and_then(|points| {
            let inset = points.len() / 16;
            let index = if view.trailing {
                points.len().saturating_sub(inset + 1)
            } else {
                inset
            };
            points.get(index).copied()
        });
        camera.frame(inward.or(section).unwrap_or(mesh.center), mesh.radius);
        if let Some(point) = section {
            camera.distance = (mesh.radius * 0.60).max(40.0);
            let radial = Vec3::new(0.0, point.y, point.z - mesh.center.z).normalize_or_zero();
            let tangent = Vec3::new(0.0, -radial.z, radial.y);
            let direction = if view.trailing {
                0.60 * Vec3::X + radial + 0.28 * tangent
            } else {
                Vec3::X + 0.24 * radial - 0.58 * tangent
            };
            camera.yaw = direction.y.atan2(direction.x);
            camera.pitch = direction.z.atan2(direction.x.hypot(direction.y));
        }
    };
    let camera = view.camera.get_or_insert_with(|| {
        let mut c = Camera::default();
        fit(&mut c);
        c
    });
    let end = if view.trailing {
        BladeEnd::Trailing
    } else {
        BladeEnd::Leading
    };
    let guides = &mesh.edge_guides[end as usize];
    let outlet = (view.trailing && view.guides)
        .then(|| {
            mesh.outlet_sections
                .iter()
                .find(|section| section.fiber == view.fiber)
                .or_else(|| {
                    mesh.outlet_sections
                        .iter()
                        .find(|section| section.fiber == Fiber::Mean)
                })
        })
        .flatten();
    ui.horizontal_wrapped(|ui| {
        if ui.small_button("Centrar en el borde").clicked() {
            fit(camera);
        }
        ui.checkbox(&mut view.guides, "Perfiles");
        ui.checkbox(&mut view.covers, "Tapas");
        if view.guides && !guides.sections.is_empty() {
            let mut legend = |name, color| {
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(11.0, 9.0), Sense::hover());
                    ui.painter()
                        .hline(rect.x_range(), rect.center().y, Stroke::new(2.0, color));
                    ui.label(RichText::new(name).size(11.0).color(t.text_weak));
                });
            };
            legend("Secciones", viewport3d::SECTION_COLOR);
            if !guides.rounding.is_empty() {
                legend("Redondeo", viewport3d::ROUNDING_COLOR);
            }
        }
        if let Some(section) = outlet {
            ui.label(
                RichText::new(format!("a₂ mecanizada {:.1} mm", section.gap_mm())).color(t.accent),
            )
            .on_hover_text(fiber_name(Some(section.fiber)));
        }
        if view.trailing {
            ui.label(
                RichText::new(format!("Ø D₂ {:.2} mm", preview.outlet_diameter_mm))
                    .color(t.text_weak),
            );
        }
    });
    let (rect, response) = ui.allocate_exact_size(
        vec2(ui.available_width(), (height - 92.0).clamp(175.0, 370.0)),
        Sense::hover(),
    );
    viewport3d::show(
        ui,
        rect,
        camera,
        viewport3d::View {
            mesh: Some(mesh),
            fiber: outlet.map(|section| FiberOverlay {
                points: &section.segment,
                station: None,
                color: t.accent,
            }),
            edge_guides: view.guides.then_some(end),
            blade_only: !view.covers,
            ..Default::default()
        },
    );
    if response.contains_pointer() {
        ui.input_mut(|input| input.smooth_scroll_delta.y = 0.0);
    }
}

fn throat(ui: &mut egui::Ui, view: &mut View, preview: &BladePreview, t: &Tokens) {
    let sections = &preview.mesh.outlet_sections;
    if sections.is_empty() {
        ui.label(
            RichText::new("La garganta requiere una salida con meridiano válido.")
                .color(t.text_weak),
        );
        return;
    }
    egui::ScrollArea::horizontal().show(ui, |ui| {
        egui::Grid::new("blade_outlet_throat")
            .striped(true)
            .spacing(vec2(19.0, 9.0))
            .show(ui, |ui| {
                for heading in [
                    "Sección",
                    "Recto a D₂ (mm)",
                    "a₂ (mm)",
                    "Variación",
                    "Ancho del canto (mm)",
                    "βₐ₂ (°)",
                ] {
                    ui.label(RichText::new(heading).strong());
                }
                ui.end_row();
                for section in sections {
                    ui.selectable_value(
                        &mut view.fiber,
                        section.fiber,
                        fiber_name(Some(section.fiber)),
                    )
                    .on_hover_text("Esta sección se marca en el detalle 3D.");
                    ui.label(format!("{:.2}", section.baseline_mm));
                    let gap = section.gap_mm();
                    ui.label(format!("{gap:.2}"));
                    if section.baseline_mm > 0.0 {
                        ui.label(format!(
                            "{:+.1} %",
                            100.0 * (gap / section.baseline_mm - 1.0)
                        ));
                    } else {
                        ui.label("—");
                    }
                    ui.label(format!("{:.2}", section.thickness_mm));
                    let ratio = gap / section.pitch_mm;
                    if (0.0..=1.0).contains(&ratio) {
                        ui.label(format!("{:.1}", ratio.asin().to_degrees()));
                    } else {
                        ui.label("—");
                    }
                    ui.end_row();
                }
            });
    });
    ui.add_space(9.0);
    ui.label(
        RichText::new(
            "a₂ es la garganta geométrica del metal ya cortado: la distancia mínima del canto a la cara de presión del álabe vecino. No es el área del paso nominal.",
        )
        .size(11.0)
        .color(t.text_weak),
    );
}

fn area(ui: &mut egui::Ui, preview: &BladePreview, height: f32, t: &Tokens) {
    let mut areas = Vec::new();
    for curve in &preview.curves {
        if matches!(curve.fiber, Some(Fiber::Hub | Fiber::Shroud)) {
            continue;
        }
        let Ok(passage) = &curve.flow else {
            unavailable(ui, t);
            return;
        };
        if areas.is_empty() {
            areas.resize(passage.areas.len(), 0.0);
        }
        for (sum, value) in areas.iter_mut().zip(&passage.areas) {
            *sum += value * 1e6;
        }
    }
    let Some(minimum) = areas.iter().copied().reduce(f64::min) else {
        unavailable(ui, t);
        return;
    };
    ui.label(RichText::new(format!("Paso nominal · área mínima {minimum:.0} mm²")).color(t.text));
    if let Some(gap) = preview
        .mesh
        .outlet_sections
        .iter()
        .map(|section| section.gap_mm())
        .reduce(f32::min)
    {
        ui.label(
            RichText::new(format!("Garganta mecanizada · a₂ mínima {gap:.2} mm")).color(t.accent),
        );
    }
    ui.label(
        RichText::new(
            "El área es la aproximación hidráulica del paso sin el recorte de salida. a₂ es la distancia geométrica en el metal ya cortado.",
        )
        .size(11.0)
        .color(t.text_weak),
    );
    ui.add_space(7.0);
    plot_series(
        ui,
        &[(&areas, t.accent)],
        height,
        "Área del paso nominal (mm²)",
        t,
    );
}

fn velocity(ui: &mut egui::Ui, view: &mut View, preview: &BladePreview, height: f32, t: &Tokens) {
    let curves: Vec<_> = preview
        .curves
        .iter()
        .filter(|curve| !matches!(curve.fiber, Some(Fiber::Hub | Fiber::Shroud)))
        .collect();
    if curves.len() > 1 {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Sección").color(t.text_weak));
            for curve in &curves {
                if let Some(fiber) = curve.fiber {
                    ui.selectable_value(&mut view.fiber, fiber, fiber_name(Some(fiber)));
                }
            }
        });
    }
    let curve = curves
        .iter()
        .find(|curve| curve.fiber == Some(view.fiber))
        .or_else(|| curves.iter().find(|curve| curve.fiber == Some(Fiber::Mean)))
        .or_else(|| curves.first());
    let Some(passage) = curve.and_then(|curve| curve.flow.as_ref().ok()) else {
        unavailable(ui, t);
        return;
    };
    ui.label(
        RichText::new("Paso nominal, sin el recorte de salida.")
            .size(11.0)
            .color(t.text_weak),
    );
    // t crece hacia atrás: la pared de mayor t es la cara de presión del álabe siguiente.
    let suction: Vec<_> = passage
        .rows
        .iter()
        .map(|row| row[0].absolute_circumferential)
        .collect();
    let pressure: Vec<_> = passage
        .rows
        .iter()
        .map(|row| row[row.len() - 1].absolute_circumferential)
        .collect();
    ui.horizontal(|ui| {
        ui.label(RichText::new("Presión").color(t.accent));
        ui.label(RichText::new("Succión").color(t.copper));
    });
    plot_series(
        ui,
        &[(&pressure, t.accent), (&suction, t.copper)],
        height - 20.0,
        "Velocidad absoluta tangencial (m/s)",
        t,
    );
}

fn unavailable(ui: &mut egui::Ui, t: &Tokens) {
    ui.label(
        RichText::new("El cálculo de flujo no está disponible para esta geometría.")
            .color(t.text_weak),
    );
}

fn plot_series(
    ui: &mut egui::Ui,
    series: &[(&[f64], egui::Color32)],
    height: f32,
    label: &str,
    t: &Tokens,
) {
    let values = series.iter().flat_map(|(v, _)| v.iter().copied());
    let low = values.clone().fold(f64::INFINITY, f64::min);
    let high = values.fold(f64::NEG_INFINITY, f64::max);
    let pad = ((high - low) * 0.12).max(0.1);
    let bounds = [0.0, 100.0, low - pad, high + pad];
    let (plot, painter, hit) = grid(
        ui,
        (height - 94.0).clamp(155.0, 365.0),
        bounds,
        label,
        "Desarrollo meridional conforme (%)",
        t,
    );
    for &(values, color) in series {
        let points = values
            .iter()
            .enumerate()
            .map(|(i, &value)| {
                point_on(
                    plot,
                    bounds,
                    100.0 * i as f64 / (values.len() - 1) as f64,
                    value,
                )
            })
            .collect();
        painter.add(egui::Shape::line(points, Stroke::new(2.0, color)));
    }
    if let Some(pos) = hit.hover_pos().filter(|p| plot.contains(*p)) {
        let fraction = f64::from((pos.x - plot.left()) / plot.width());
        let text = series
            .iter()
            .map(|(v, _)| {
                format!(
                    "{:.2}",
                    v[(fraction * (v.len() - 1) as f64).round() as usize]
                )
            })
            .collect::<Vec<_>>()
            .join("  /  ");
        painter.line_segment(
            [pos2(pos.x, plot.top()), pos2(pos.x, plot.bottom())],
            Stroke::new(1.0, t.text_weak),
        );
        hit.on_hover_text_at_pointer(text);
    }
}

fn point_on(plot: Rect, [xmin, xmax, ymin, ymax]: [f64; 4], x: f64, y: f64) -> Pos2 {
    pos2(
        plot.left() + ((x - xmin) / (xmax - xmin)) as f32 * plot.width(),
        plot.bottom() - ((y - ymin) / (ymax - ymin)) as f32 * plot.height(),
    )
}

fn grid(
    ui: &mut egui::Ui,
    height: f32,
    [xmin, xmax, ymin, ymax]: [f64; 4],
    ylabel: &str,
    xlabel: &str,
    t: &Tokens,
) -> (Rect, egui::Painter, egui::Response) {
    let (rect, hit) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 8.0, t.panel_alt);
    let plot = Rect::from_min_max(
        rect.left_top() + vec2(56.0, 32.0),
        rect.right_bottom() - vec2(22.0, 43.0),
    );
    let font = FontId::proportional(10.5);
    painter.text(
        rect.left_top() + vec2(12.0, 8.0),
        Align2::LEFT_TOP,
        ylabel,
        FontId::proportional(12.0),
        t.text,
    );
    painter.text(
        rect.right_bottom() - vec2(12.0, 7.0),
        Align2::RIGHT_BOTTOM,
        xlabel,
        font.clone(),
        t.text_weak,
    );
    for i in 0..=4 {
        let f = i as f32 / 4.0;
        let x = plot.left() + f * plot.width();
        let y = plot.bottom() - f * plot.height();
        painter.line_segment(
            [pos2(x, plot.top()), pos2(x, plot.bottom())],
            Stroke::new(1.0, t.grid),
        );
        painter.line_segment(
            [pos2(plot.left(), y), pos2(plot.right(), y)],
            Stroke::new(1.0, t.grid),
        );
        painter.text(
            pos2(x, plot.bottom() + 5.0),
            Align2::CENTER_TOP,
            format!("{:.1}", xmin + f64::from(f) * (xmax - xmin)),
            font.clone(),
            t.text_weak,
        );
        painter.text(
            pos2(plot.left() - 6.0, y),
            Align2::RIGHT_CENTER,
            format!("{:.1}", ymin + f64::from(f) * (ymax - ymin)),
            font.clone(),
            t.text_weak,
        );
    }
    (plot, painter, hit)
}
