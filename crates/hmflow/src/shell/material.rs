//! Croquis meridional de fabricación y vista 3D del material.

use eframe::egui::{self, Align2, FontId, Pos2, Rect, RichText, Stroke, Ui, pos2, vec2};
use hm_design::material::MaterialField;
use hm_geometry::material_profile::{Profile, Segment};

use crate::app::App;
use crate::kit::tokens;

use crate::material::{HUB_FIELDS, MaterialEditor, SegmentDrag, Selection, SketchTool, label};
use crate::viewport3d::{self, View};

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    let t = tokens::of(ui.ctx());
    let (Some(editor), Some(workspace)) = (&mut app.state.material_editor, &app.state.project)
    else {
        return;
    };
    let mut cancel = false;
    let mut apply = false;
    let mut open_channel = false;
    let mut tool_change = false;
    egui::Panel::bottom("material_actions")
        .frame(egui::Frame::new().fill(t.panel).inner_margin(12))
        .show(ui, |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let on_accent = if ui.visuals().dark_mode {
                    t.app_bar
                } else {
                    egui::Color32::WHITE
                };
                let button = if editor.error.is_none() {
                    egui::Button::new(RichText::new("Aplicar").strong().color(on_accent))
                        .fill(t.accent)
                } else {
                    egui::Button::new("Aplicar")
                };
                apply = ui
                    .add_enabled(editor.error.is_none(), button.min_size(vec2(90.0, 30.0)))
                    .clicked();
                cancel = ui.button("Cancelar").clicked();
            });
        });
    egui::Panel::top("material_toolbar")
        .frame(egui::Frame::new().fill(t.panel).inner_margin(12))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Material del rodete").heading().color(t.text));
                ui.separator();
                if ui
                    .selectable_label(!editor.view_3d && editor.hydraulic_only, "Canal hidráulico")
                    .clicked()
                {
                    editor.view_3d = false;
                    editor.hydraulic_only = true;
                }
                if ui
                    .selectable_label(
                        !editor.view_3d && !editor.hydraulic_only,
                        "Croquis de material",
                    )
                    .clicked()
                {
                    editor.view_3d = false;
                    editor.hydraulic_only = false;
                }
                let update =
                    ui.selectable_label(editor.view_3d, "Vista 3D").clicked() && !editor.view_3d;
                editor.view_3d |= update;
                let cut = editor.view_3d && ui.checkbox(&mut editor.cutaway, "En corte").changed();
                if update || cut {
                    editor.update_mesh(workspace);
                    if update {
                        let mesh = editor.mesh.as_ref().unwrap_or(&workspace.mesh);
                        app.camera.frame(mesh.center, mesh.radius);
                    }
                }
                if !editor.view_3d {
                    ui.separator();
                    if ui.button("Encuadrar").clicked() {
                        editor.zoom = 1.0;
                        editor.pan = egui::Vec2::ZERO;
                        editor.fit_z = None;
                    }
                    if !editor.hydraulic_only {
                        ui.checkbox(&mut editor.snap, "Ajuste · 1 mm");
                        ui.separator();
                        tool_change |= sketch_tools(ui, editor);
                    }
                }
                if editor.error.is_some() && editor.section.is_some() {
                    ui.weak("Última vista válida");
                }
            });
        });

    let mut change = tool_change;
    let mut focus = None;
    let narrow = ui.available_width() < 620.0;
    let panel = if narrow {
        egui::Panel::top("material_inspector").exact_size((ui.available_height() * 0.50).min(250.0))
    } else {
        egui::Panel::right("material_inspector").exact_size(244.0)
    };
    panel
        .frame(egui::Frame::new().fill(t.panel).inner_margin(14))
        .show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                if editor.hydraulic_only && !editor.view_3d {
                    ui.label(RichText::new("Canal principal").strong());
                    open_channel = ui
                        .add_enabled(
                            !editor.has_changes(workspace),
                            egui::Button::new("Editar canal"),
                        )
                        .on_disabled_hover_text("Aplica o cancela el borrador de material.")
                        .clicked();
                } else {
                    let old_body = editor.hub;
                    ui.horizontal(|ui| {
                        ui.selectable_value(
                            &mut editor.hub,
                            true,
                            RichText::new("Cubo").color(t.copper),
                        );
                        ui.selectable_value(
                            &mut editor.hub,
                            false,
                            RichText::new("Tapa").color(t.accent),
                        );
                    });
                    if old_body != editor.hub {
                        editor.selection = None;
                        editor.mount_edit = false;
                        editor.place_node = None;
                        editor.dimension = None;
                        editor.segment_drag = None;
                        editor.note = None;
                    }
                    ui.add_space(12.0);
                    let inlet_z = if editor.hub {
                        &mut editor.profiles.hub_inlet_z
                    } else {
                        &mut editor.profiles.shroud_inlet_z
                    };
                    let mut z = inlet_z.unwrap_or(0.0);
                    if coordinate(ui, "Inicio axial z", &mut z, true) {
                        *inlet_z = (z != 0.0).then_some(z);
                        change = true;
                    }
                    if editor.contour().is_some() {
                        change |= contour_inspector(ui, editor, &mut focus);
                    } else {
                        let thickness = if editor.hub {
                            MaterialField::HubThickness
                        } else {
                            MaterialField::ShroudThickness
                        };
                        field(ui, editor, thickness, &mut change, &mut focus);
                        if editor.hub {
                            ui.add_space(8.0);
                            ui.label(RichText::new("Cara trasera").color(t.text_weak));
                            ui.horizontal_wrapped(|ui| {
                                use hm_design::material::HubBackProfile;
                                for (profile, label) in [
                                    (HubBackProfile::Parallel, "Paralela"),
                                    (HubBackProfile::Flat, "Plana"),
                                    (HubBackProfile::Conical, "Cónica"),
                                ] {
                                    if ui
                                        .selectable_value(&mut editor.hub_back, profile, label)
                                        .changed()
                                    {
                                        change = true;
                                    }
                                }
                            });
                            ui.add_space(10.0);
                            ui.toggle_value(&mut editor.mount_open, "Montaje del eje");
                            if editor.mount_open {
                                for field_id in HUB_FIELDS.into_iter().skip(1) {
                                    field(ui, editor, field_id, &mut change, &mut focus);
                                }
                            }
                        }
                        ui.add_space(14.0);
                        if ui
                            .add_enabled(
                                editor.reference.is_some(),
                                egui::Button::new("Editar contorno"),
                            )
                            .clicked()
                        {
                            editor.set_editable(true);
                            editor.hydraulic_only = false;
                            editor.view_3d = false;
                            change = true;
                        }
                    }
                }
                ui.add_space(12.0);
                ui.separator();
                ui.label(
                    RichText::new(format!(
                        "D₂  {:.2} mm",
                        workspace.analysis.result.d2.si * 1000.0
                    ))
                    .color(t.text_weak),
                );
                if let Some(error) = &editor.error {
                    ui.add_space(8.0);
                    ui.label(RichText::new(error.message).color(t.error));
                    let on_hub = HUB_FIELDS.contains(&error.field)
                        || error.field == MaterialField::HubContour;
                    let mount_dimension = matches!(
                        error.field,
                        MaterialField::BoreDiameter
                            | MaterialField::BossDiameter
                            | MaterialField::BossLength
                    );
                    let show_mount = mount_dimension
                        && if editor.contour().is_some() {
                            error.field == MaterialField::BoreDiameter && !editor.mount_edit
                        } else {
                            !editor.mount_open
                        };
                    if (editor.hub != on_hub || show_mount) && ui.button("Ver pieza").clicked() {
                        editor.hub = on_hub;
                        editor.mount_open |= mount_dimension;
                        editor.selection = None;
                        editor.mount_edit = mount_dimension && on_hub;
                    }
                }
            });
        });
    if change {
        editor.refresh(workspace);
    }
    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(t.viewport))
        .show(ui, |ui| {
            let rect = ui.max_rect();
            if editor.view_3d {
                viewport3d::show(
                    ui,
                    rect,
                    &mut app.camera,
                    View {
                        mesh: editor.mesh.as_ref().or(Some(&workspace.mesh)),
                        ..Default::default()
                    },
                );
            } else {
                let focus = focus.or_else(|| editor.error.as_ref().map(|error| error.field));
                if draw_cut(ui, rect, editor, focus) {
                    editor.refresh(workspace);
                    ui.ctx().request_repaint();
                }
            }
        });
    if cancel {
        app.state.material_editor = None;
    } else if open_channel {
        app.state.open_meridian_sketch();
    } else if apply && app.state.apply_material() {
        app.frame_project();
    }
}

fn contour_inspector(
    ui: &mut Ui,
    editor: &mut MaterialEditor,
    focus: &mut Option<MaterialField>,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new("Contorno manual").strong());
        if ui
            .small_button("Automático")
            .on_hover_text("Regenerar esta pieza a partir del espesor")
            .clicked()
        {
            editor.set_editable(false);
            changed = true;
        }
    });
    if changed {
        return true;
    }
    if editor.hub {
        let old = editor.mount_edit;
        ui.horizontal(|ui| {
            ui.selectable_value(&mut editor.mount_edit, false, "Cara exterior");
            ui.selectable_value(&mut editor.mount_edit, true, "Montaje");
        });
        if old != editor.mount_edit {
            editor.selection = None;
        }
        if editor.mount_edit {
            field(ui, editor, MaterialField::BoreDiameter, &mut changed, focus);
        }
    }
    ui.add_space(12.0);
    ui.separator();
    let Some(profile) = editor.profile() else {
        return changed;
    };
    let last = profile.nodes.len() - 1;
    match editor.selection {
        Some(Selection::Node(index)) if index <= last => {
            let mut coordinates = profile.nodes[index];
            let fillet_limit = profile
                .fillet_radius_limit(index)
                .filter(|limit| *limit >= 0.01);
            let locked = editor.mount_edit && (index == 0 || index == last);
            let z = !locked;
            let r = !locked && index < last;
            ui.label(RichText::new("Coordenadas del nodo").strong());
            let z_changed = coordinate(ui, "z", &mut coordinates[0], z);
            let r_changed = coordinate(ui, "r", &mut coordinates[1], r);
            if z_changed || r_changed {
                changed |= editor.move_node(index, coordinates);
            }
            if locked {
                ui.weak("Unión fijada al contorno.");
            } else if !r {
                ui.weak("Radio fijado en la salida.");
            }
            if let Some(limit) = fillet_limit {
                ui.add_space(8.0);
                egui::CollapsingHeader::new("Redondear esquina").show(ui, |ui| {
                    let id = ui
                        .scope_id()
                        .with(("radio", editor.hub, editor.mount_edit, index));
                    let mut radius = ui
                        .data_mut(|data| data.get_temp::<f64>(id))
                        .unwrap_or(1.0_f64.min(limit));
                    ui.add(
                        egui::DragValue::new(&mut radius)
                            .speed(0.05)
                            .max_decimals(3)
                            .range(0.01..=limit)
                            .suffix(" mm"),
                    );
                    ui.data_mut(|data| data.insert_temp(id, radius));
                    if ui.button("Crear arco tangente").clicked()
                        && editor.profile_mut().unwrap().fillet(index, radius)
                    {
                        editor.selection = Some(Selection::Segment(index));
                        changed = true;
                    }
                });
            }
            if index > 0 && index < last && ui.button("Eliminar nodo").clicked() {
                editor.profile_mut().unwrap().remove_node(index);
                editor.selection = Some(Selection::Segment(index - 1));
                changed = true;
            }
        }
        Some(Selection::Segment(index)) if index < last => {
            let a = profile.nodes[index];
            let b = profile.nodes[index + 1];
            let mut bulge = match profile.segments[index] {
                Segment::Arc { bulge } => Some(bulge),
                _ => None,
            };
            let spline = matches!(profile.segments[index], Segment::Spline { .. });
            ui.label(RichText::new("Geometría del tramo").strong());
            ui.horizontal(|ui| {
                if ui
                    .selectable_label(!spline && bulge.is_none(), "Recta")
                    .clicked()
                    && (spline || bulge.is_some())
                {
                    editor.profile_mut().unwrap().segments[index] = Segment::Line;
                    bulge = None;
                    changed = true;
                }
                if ui.selectable_label(bulge.is_some(), "Arco").clicked() && bulge.is_none() {
                    // La primera flecha apunta al lado exterior del cuerpo.
                    let sign = if editor.hub { -1.0 } else { 1.0 };
                    let value = 0.05 * sign;
                    editor.profile_mut().unwrap().segments[index] = Segment::Arc { bulge: value };
                    bulge = Some(value);
                    changed = true;
                }
                if spline && !changed {
                    ui.weak("Curva base");
                }
            });
            if let Some(mut bulge) = bulge {
                let half = (a[0] - b[0]).hypot(a[1] - b[1]) / 2.0;
                if half > 1e-7 {
                    let mut radius = half * (1.0 + bulge * bulge) / (2.0 * bulge.abs());
                    let label = ui.label("Radio del arco");
                    if ui
                        .add(
                            egui::DragValue::new(&mut radius)
                                .speed(0.05)
                                .range(half..=half * 500.0)
                                .max_decimals(3)
                                .suffix(" mm"),
                        )
                        .labelled_by(label.id)
                        .changed()
                    {
                        let ratio = radius / half;
                        bulge = bulge.signum() / (ratio + (ratio * ratio - 1.0).max(0.0).sqrt());
                        editor.profile_mut().unwrap().segments[index] = Segment::Arc { bulge };
                        changed = true;
                    }
                    if ui.small_button("Invertir arco").clicked() {
                        editor.profile_mut().unwrap().segments[index] =
                            Segment::Arc { bulge: -bulge };
                        changed = true;
                    }
                }
            }
            ui.add_space(8.0);
            let can_split = bulge.is_none_or(|value| value.abs() >= 0.0021);
            if ui
                .add_enabled(can_split, egui::Button::new("Dividir tramo"))
                .clicked()
                && let Some(node) = editor.profile_mut().unwrap().split(index)
            {
                editor.selection = Some(Selection::Node(node));
                changed = true;
            }
            if bulge.is_none() && !spline {
                let mount = editor.mount_edit;
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            !mount || index + 1 < last || index > 0,
                            egui::Button::new("Vertical"),
                        )
                        .clicked()
                    {
                        changed |= if !mount || index + 1 < last {
                            editor.move_node(index + 1, [a[0], b[1]])
                        } else {
                            editor.move_node(index, [b[0], a[1]])
                        };
                    }
                    if ui
                        .add_enabled(
                            index + 1 < last || !mount || index > 0,
                            egui::Button::new("Horizontal"),
                        )
                        .clicked()
                    {
                        changed |= if index + 1 < last {
                            editor.move_node(index + 1, [b[0], a[1]])
                        } else {
                            editor.move_node(index, [a[0], b[1]])
                        };
                    }
                });
            }
        }
        _ => {
            ui.weak("Selecciona un nodo o un tramo en el croquis.");
        }
    }
    changed
}

fn coordinate(ui: &mut Ui, axis: &str, value: &mut f64, enabled: bool) -> bool {
    ui.horizontal(|ui| {
        let label = ui.label(axis);
        ui.add_enabled(
            enabled,
            egui::DragValue::new(value)
                .speed(0.05)
                .max_decimals(3)
                .suffix(" mm"),
        )
        .labelled_by(label.id)
        .changed()
    })
    .inner
}

fn field(
    ui: &mut Ui,
    editor: &mut MaterialEditor,
    id: MaterialField,
    changed: &mut bool,
    focus: &mut Option<MaterialField>,
) {
    ui.push_id(id as usize, |ui| {
        let field_label = ui.label(label(id));
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 32.0).clamp(90.0, 158.0);
            let response = ui
                .add(egui::TextEdit::singleline(editor.field(id)).desired_width(width))
                .labelled_by(field_label.id);
            ui.weak("mm");
            *changed |= response.changed();
            if response.has_focus() {
                *focus = Some(id);
            }
        });
    });
}

#[derive(Clone, Copy)]
struct Plot {
    center: Pos2,
    scale: f32,
}

impl Plot {
    fn at(self, [z, r]: [f64; 2]) -> Pos2 {
        self.center + vec2(z as f32, -r as f32) * self.scale
    }

    fn point(self, pos: Pos2) -> [f64; 2] {
        let delta = (pos - self.center) / self.scale;
        [f64::from(delta.x), -f64::from(delta.y)]
    }
}

fn draw_cut(
    ui: &mut Ui,
    rect: Rect,
    editor: &mut MaterialEditor,
    focus: Option<MaterialField>,
) -> bool {
    let t = tokens::of(ui.ctx());
    let Some(section) = &editor.section else {
        return false;
    };
    let reference = editor.reference.as_ref().unwrap_or(section);
    let plot = rect.shrink2(vec2(50.0, 38.0));
    if plot.width() <= 0.0 || plot.height() <= 0.0 {
        return false;
    }
    let response = ui.interact(
        plot,
        ui.scope_id().with("material_plot"),
        egui::Sense::click_and_drag(),
    );
    let [z0, z1] = *editor.fit_z.get_or_insert_with(|| {
        section
            .hub
            .boundary()
            .chain(section.shroud.boundary())
            .fold([0.0_f64, 0.0_f64], |[min, max], [z, _]| {
                [min.min(z), max.max(z)]
            })
    });
    let height = reference.outlet_radius_mm.max(1.0);
    let scale = (plot.width() / ((z1 - z0).max(1.0) as f32 * 1.12))
        .min(plot.height() / (height as f32 * 1.12));
    let middle = vec2(((z1 + z0) / 2.0) as f32, -(height / 2.0) as f32);
    let transform = |zoom, pan| Plot {
        center: plot.center() + pan - middle * scale * zoom,
        scale: scale * zoom,
    };
    if let Some(mouse) = response.hover_pos() {
        let factor =
            ui.input(|input| (input.smooth_scroll_delta.y * 0.005).exp() * input.zoom_delta());
        let zoom = (editor.zoom * factor).clamp(0.35, 28.0);
        if zoom != editor.zoom {
            let before = transform(editor.zoom, editor.pan).point(mouse);
            editor.pan += mouse - transform(zoom, editor.pan).at(before);
            editor.zoom = zoom;
        }
    }
    let panning = response.dragged_by(egui::PointerButton::Middle)
        || response.dragged_by(egui::PointerButton::Secondary)
        || response.dragged_by(egui::PointerButton::Primary)
            && ui.input(|input| input.key_down(egui::Key::Space));
    if panning {
        editor.pan += response.drag_delta();
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    let transform = transform(editor.zoom, editor.pan);
    let at = |point| transform.at(point);
    let cursor = response.hover_pos().map(|mouse| transform.point(mouse));
    let painter = ui.painter_at(rect);
    let canvas = painter.with_clip_rect(plot);

    let [zmin, rmax] = transform.point(plot.left_top());
    let [zmax, rmin] = transform.point(plot.right_bottom());
    let font = FontId::proportional(11.0);
    let step = grid_step(56.0 / f64::from(transform.scale));
    let decimals = (-step.log10().floor()).max(0.0) as usize;
    for r in ticks(rmin, rmax, step) {
        let y = at([0.0, r]).y;
        canvas.hline(plot.x_range(), y, Stroke::new(0.65, t.grid));
        painter.text(
            pos2(plot.left() - 7.0, y),
            Align2::RIGHT_CENTER,
            format!("{r:.decimals$}"),
            font.clone(),
            t.text_weak,
        );
    }
    for z in ticks(zmin, zmax, step) {
        let x = at([z, 0.0]).x;
        canvas.vline(x, plot.y_range(), Stroke::new(0.65, t.grid));
        painter.text(
            pos2(x, plot.bottom() + 8.0),
            Align2::CENTER_TOP,
            format!("{z:.decimals$}"),
            font.clone(),
            t.text_weak,
        );
    }
    canvas.hline(
        plot.x_range(),
        at([0.0, 0.0]).y,
        Stroke::new(1.0, t.text_weak),
    );
    let cut_y = at([0.0, section.outlet_radius_mm]).y;
    for dash in 0..(plot.width() / 12.0).ceil() as usize {
        let x = plot.left() + dash as f32 * 12.0;
        canvas.line_segment(
            [pos2(x, cut_y), pos2(x + 7.0, cut_y)],
            Stroke::new(1.0, t.text_weak),
        );
    }
    canvas.text(
        pos2(plot.right() - 6.0, cut_y - 4.0),
        Align2::RIGHT_BOTTOM,
        "D₂ / 2",
        font.clone(),
        t.text_weak,
    );
    painter.text(
        plot.left_top() - vec2(0.0, 8.0),
        Align2::LEFT_BOTTOM,
        "r [mm]",
        font.clone(),
        t.text_weak,
    );
    painter.text(
        pos2(rect.right() - 8.0, plot.bottom() + 22.0),
        Align2::RIGHT_TOP,
        "z [mm]",
        font.clone(),
        t.text_weak,
    );
    let hint = if editor.hydraulic_only {
        "Rueda para acercar · Arrastra con botón secundario para desplazar".to_owned()
    } else {
        match (editor.note, cursor) {
            (Some(note), Some([z, r])) => format!("{note}   ·   z {z:.2} mm   ·   r {r:.2} mm"),
            (Some(note), None) => note.to_owned(),
            (None, Some([z, r])) => {
                format!(
                    "{}   ·   z {z:.2} mm   ·   r {r:.2} mm",
                    tool_prompt(editor)
                )
            }
            (None, None) => tool_prompt(editor).to_owned(),
        }
    };
    painter.text(
        pos2(plot.left(), rect.bottom() - 5.0),
        Align2::LEFT_BOTTOM,
        hint,
        font,
        t.text_weak,
    );

    for (body, selected, color) in [
        (&section.hub, editor.hub, t.copper),
        (&section.shroud, !editor.hub, t.accent),
    ] {
        if !editor.hydraulic_only {
            let mut polygon: Vec<_> = body.boundary().map(at).collect();
            polygon.push(polygon[0]);
            hatch(
                &canvas,
                &polygon,
                color.gamma_multiply(if selected { 0.55 } else { 0.33 }),
            );
            canvas.add(egui::Shape::line(
                polygon,
                Stroke::new(if selected { 1.8 } else { 1.25 }, color),
            ));
        }
        canvas.add(egui::Shape::line(
            body.wall.iter().copied().map(at).collect(),
            Stroke::new(
                if editor.hydraulic_only { 2.0 } else { 1.15 },
                if editor.hydraulic_only {
                    color
                } else {
                    t.text_weak
                },
            ),
        ));
    }
    let h = &section.hub;
    let s = &section.shroud;
    if editor.hydraulic_only {
        for [a, b] in [
            [h.wall[0], s.wall[0]],
            [*h.wall.last().unwrap(), *s.wall.last().unwrap()],
        ] {
            canvas.line_segment([at(a), at(b)], Stroke::new(1.0, t.text_weak));
        }
        return false;
    }
    if let Some(field) = focus {
        let dimensions = match field {
            MaterialField::HubThickness => {
                Some([*h.wall.last().unwrap(), *h.outer.last().unwrap()])
            }
            MaterialField::ShroudThickness => {
                Some([*s.wall.last().unwrap(), *s.outer.last().unwrap()])
            }
            MaterialField::BoreDiameter => Some([[h.wall[0][0], 0.0], *h.inlet.last().unwrap()]),
            MaterialField::BossDiameter => Some([reference.hub.inlet[0], reference.hub.inlet[1]]),
            MaterialField::BossLength => Some([reference.hub.outer[0], reference.hub.inlet[0]]),
            MaterialField::HubContour | MaterialField::ShroudContour => None,
        };
        if let Some([a, b]) = dimensions {
            canvas.line_segment([at(a), at(b)], Stroke::new(2.0, t.warn));
            canvas.circle_filled(at(a), 3.0, t.warn);
            canvas.circle_filled(at(b), 3.0, t.warn);
        }
    }

    let clicked = response.clicked_by(egui::PointerButton::Primary);
    if clicked
        && editor.contour().is_none()
        && let Some(mouse) = response.interact_pointer_pos()
    {
        let outline: Vec<_> = (if editor.hub {
            &section.hub
        } else {
            &section.shroud
        })
        .boundary()
        .map(at)
        .collect();
        if close_to_polyline(mouse, &outline, 8.0) {
            editor.set_editable(true);
        }
    }
    let chains = sketch_chains(editor, at);
    let hit = |mouse: Pos2| sketch_hit(&chains, mouse);
    let color = if editor.hub { t.copper } else { t.accent };
    let invalid = editor.error.as_ref().is_some_and(|error| {
        error.field
            == if editor.hub {
                MaterialField::HubContour
            } else {
                MaterialField::ShroudContour
            }
    });
    let draft_color = if invalid { t.error } else { color };
    for chain in &chains {
        let active = chain.mount == editor.mount_edit;
        for (i, line) in chain.strokes.iter().enumerate() {
            let selected = active && editor.selection == Some(Selection::Segment(i));
            canvas.add(egui::Shape::line(
                line.clone(),
                Stroke::new(
                    if selected { 3.0 } else { 1.6 },
                    if selected && !invalid {
                        t.text
                    } else {
                        draft_color
                    },
                ),
            ));
        }
        for (i, node) in chain.screen_nodes.iter().enumerate() {
            if chain.mount && i == 0 {
                continue;
            }
            let selected = active && editor.selection == Some(Selection::Node(i));
            if selected {
                canvas.vline(
                    node.x,
                    plot.y_range(),
                    Stroke::new(1.0, color.gamma_multiply(0.35)),
                );
                canvas.hline(
                    plot.x_range(),
                    node.y,
                    Stroke::new(1.0, color.gamma_multiply(0.35)),
                );
            }
            canvas.rect(
                Rect::from_center_size(*node, vec2(9.0, 9.0)),
                1.0,
                if selected { draft_color } else { t.viewport },
                Stroke::new(1.4, draft_color),
                egui::StrokeKind::Inside,
            );
        }
    }
    if response.hovered() && !panning {
        let icon = match editor.tool {
            SketchTool::Select => egui::CursorIcon::Default,
            _ => egui::CursorIcon::Crosshair,
        };
        ui.ctx().set_cursor_icon(icon);
    }
    let mut changed = false;
    if clicked && !panning {
        let alt = ui.input(|input| input.modifiers.alt);
        changed |= sketch_click(
            editor,
            response.interact_pointer_pos().and_then(hit),
            cursor,
            alt,
        );
        ui.ctx().request_repaint();
    }
    if !panning && response.drag_started_by(egui::PointerButton::Primary) {
        let press = ui.input(|input| input.pointer.press_origin()).and_then(hit);
        match press {
            Some(SketchPick::Node { mount, index }) => {
                editor.mount_edit = mount;
                editor.selection = Some(Selection::Node(index));
                editor.segment_drag = None;
                if editor.place_node == Some(index) {
                    editor.place_node = None;
                }
            }
            Some(SketchPick::Segment { mount, index, arc })
                if editor.tool == SketchTool::Select && editor.place_node.is_none() =>
            {
                editor.mount_edit = mount;
                editor.selection = Some(Selection::Segment(index));
                if let Some(chain) = chains.iter().find(|chain| chain.mount == mount)
                    && let (Some(a), Some(b)) = (chain.nodes.get(index), chain.nodes.get(index + 1))
                {
                    let origin = ui
                        .input(|input| input.pointer.press_origin())
                        .map(|pos| transform.point(pos))
                        .unwrap_or([a[0], a[1]]);
                    let bulge = arc.then_some(chain.bulges[index]);
                    editor.segment_drag = Some(SegmentDrag {
                        index,
                        origin,
                        a: *a,
                        b: *b,
                        bulge,
                    });
                }
            }
            _ => {}
        }
    }
    if !panning
        && response.dragged_by(egui::PointerButton::Primary)
        && let Some(mouse) = response.interact_pointer_pos()
    {
        let cursor = transform.point(mouse);
        let alt = ui.input(|input| input.modifiers.alt);
        if let Some(drag) = editor.segment_drag {
            if drag.bulge.is_some() {
                if let Some(bulge) = Profile::bulge_through(drag.a, drag.b, cursor) {
                    changed |= editor.set_bulge(drag.index, bulge);
                }
            } else {
                let mut delta = [cursor[0] - drag.origin[0], cursor[1] - drag.origin[1]];
                if editor.snap && !alt {
                    delta = delta.map(f64::round);
                }
                changed |= editor.place_segment(
                    drag.index,
                    [drag.a[0] + delta[0], drag.a[1] + delta[1]],
                    [drag.b[0] + delta[0], drag.b[1] + delta[1]],
                );
            }
        } else if let Some(Selection::Node(index)) = editor.selection {
            let point = snap_point(editor, cursor, Some(index), alt);
            changed |= editor.move_node(index, point);
        }
    } else if editor.segment_drag.is_some() {
        editor.segment_drag = None;
    }
    changed
}

fn sketch_tools(ui: &mut Ui, editor: &mut MaterialEditor) -> bool {
    let mut changed = false;
    let tools = [
        (
            SketchTool::Select,
            "Elegir",
            "Arrastra esquinas y tramos. Esc",
        ),
        (
            SketchTool::Line,
            "Línea",
            "L — clic en un tramo para partirlo",
        ),
        (
            SketchTool::Arc,
            "Arco",
            "A — clic en una recta para arquearla",
        ),
        (SketchTool::Straight, "Recta", "R — el tramo pasa a recta"),
        (SketchTool::Trim, "Recortar", "X o Supr — quita la esquina"),
        (
            SketchTool::Dimension,
            "Cota",
            "D — clic en un tramo y escribe la medida",
        ),
        (
            SketchTool::Horizontal,
            "Horiz.",
            "H — el tramo queda horizontal",
        ),
        (SketchTool::Vertical, "Vert.", "V — el tramo queda vertical"),
    ];
    for (tool, label, tip) in tools {
        if ui
            .selectable_label(editor.tool == tool, label)
            .on_hover_text(tip)
            .clicked()
        {
            editor.arm(tool);
            changed = true;
        }
    }
    let focus = editor.dimension_focus;
    let mut enter = false;
    let mut escape = false;
    if let Some(draft) = editor.dimension.as_mut() {
        ui.label(if draft.along_z { "Δz" } else { "Δr" });
        let response = ui.add(
            egui::TextEdit::singleline(&mut draft.text)
                .desired_width(68.0)
                .id_salt("hmflow_material_cota"),
        );
        if focus {
            response.request_focus();
        }
        enter = response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        escape = ui.input(|input| input.key_pressed(egui::Key::Escape));
    }
    editor.dimension_focus = false;
    if escape && editor.dimension.is_some() {
        editor.dimension = None;
        editor.tool = SketchTool::Select;
    } else if enter {
        changed |= editor.apply_dimension();
    }
    changed
}

fn tool_prompt(editor: &MaterialEditor) -> &'static str {
    if editor.place_node.is_some() {
        "Clic donde quieres la esquina."
    } else {
        match editor.tool {
            SketchTool::Select => "Arrastra una esquina o un tramo. Esc vuelve a Elegir.",
            SketchTool::Line => "Clic en un tramo: se parte donde haces clic.",
            SketchTool::Arc => "Clic en una recta para arquearla. Luego arrastra el arco.",
            SketchTool::Straight => "Clic en un tramo para dejarlo recto.",
            SketchTool::Trim => "Clic en una esquina interior para quitarla.",
            SketchTool::Dimension => "Clic en un tramo y escribe la cota. Enter la aplica.",
            SketchTool::Horizontal => "Clic en un tramo para dejarlo horizontal.",
            SketchTool::Vertical => "Clic en un tramo para dejarlo vertical.",
        }
    }
}

struct SketchChain {
    mount: bool,
    nodes: Vec<[f64; 2]>,
    arcs: Vec<bool>,
    bulges: Vec<f64>,
    strokes: Vec<Vec<Pos2>>,
    screen_nodes: Vec<Pos2>,
}

enum SketchPick {
    Node {
        mount: bool,
        index: usize,
    },
    Segment {
        mount: bool,
        index: usize,
        arc: bool,
    },
}

fn sketch_chains(editor: &MaterialEditor, at: impl Fn([f64; 2]) -> Pos2) -> Vec<SketchChain> {
    let Some(contour) = editor.contour() else {
        return Vec::new();
    };
    let mut chains = vec![sketch_chain(false, &contour.face, &at)];
    if editor.hub
        && let Some(mount) = &contour.mount
    {
        chains.push(sketch_chain(true, mount, &at));
    }
    chains
}

fn sketch_chain(mount: bool, profile: &Profile, at: &impl Fn([f64; 2]) -> Pos2) -> SketchChain {
    let mut arcs = Vec::new();
    let mut bulges = Vec::new();
    let mut strokes = Vec::new();
    for (index, segment) in profile.segments.iter().enumerate() {
        let (arc, bulge) = match segment {
            Segment::Arc { bulge } => (true, *bulge),
            _ => (false, 0.0),
        };
        arcs.push(arc);
        bulges.push(bulge);
        strokes.push(profile.stroke(index).into_iter().map(at).collect());
    }
    SketchChain {
        mount,
        screen_nodes: profile.nodes.iter().copied().map(at).collect(),
        nodes: profile.nodes.clone(),
        arcs,
        bulges,
        strokes,
    }
}

fn sketch_hit(chains: &[SketchChain], mouse: Pos2) -> Option<SketchPick> {
    let mut best: Option<(f32, SketchPick)> = None;
    let consider =
        |best: &mut Option<(f32, SketchPick)>, distance: f32, pick: SketchPick, tol: f32| {
            if distance <= tol && best.as_ref().is_none_or(|(current, _)| distance < *current) {
                *best = Some((distance, pick));
            }
        };
    for chain in chains {
        for (index, node) in chain.screen_nodes.iter().enumerate() {
            if chain.mount && index == 0 {
                continue;
            }
            consider(
                &mut best,
                node.distance(mouse),
                SketchPick::Node {
                    mount: chain.mount,
                    index,
                },
                8.0,
            );
        }
    }
    if best.is_some() {
        return best.map(|(_, pick)| pick);
    }
    for chain in chains {
        for (index, stroke) in chain.strokes.iter().enumerate() {
            let Some(distance) = stroke
                .windows(2)
                .map(|pair| distance_to_segment(mouse, pair[0], pair[1]))
                .min_by(f32::total_cmp)
            else {
                continue;
            };
            let mid = stroke[stroke.len() / 2];
            let ends = mouse
                .distance(stroke[0])
                .min(mouse.distance(*stroke.last().unwrap()));
            let arc = chain.arcs[index] && mouse.distance(mid) + 2.0 < ends;
            consider(
                &mut best,
                distance,
                SketchPick::Segment {
                    mount: chain.mount,
                    index,
                    arc,
                },
                7.0,
            );
        }
    }
    best.map(|(_, pick)| pick)
}

fn sketch_click(
    editor: &mut MaterialEditor,
    pick: Option<SketchPick>,
    cursor: Option<[f64; 2]>,
    alt: bool,
) -> bool {
    editor.note = None;
    if editor.tool == SketchTool::Line
        && let Some(index) = editor.place_node.take()
        && let Some(point) = cursor
    {
        let point = snap_point(editor, point, Some(index), alt);
        return editor.move_node(index, point);
    }
    let Some(pick) = pick else {
        if editor.tool != SketchTool::Select {
            editor.note = Some("Clic en el contorno.");
        } else {
            editor.selection = None;
        }
        return false;
    };
    let mount = match pick {
        SketchPick::Node { mount, .. } | SketchPick::Segment { mount, .. } => mount,
    };
    editor.mount_edit = mount;
    match (editor.tool, pick) {
        (SketchTool::Select, SketchPick::Node { index, .. }) => {
            editor.selection = Some(Selection::Node(index));
            false
        }
        (SketchTool::Select, SketchPick::Segment { index, .. }) => {
            editor.selection = Some(Selection::Segment(index));
            false
        }
        (SketchTool::Line, SketchPick::Segment { index, .. }) => {
            cursor.is_some_and(|point| editor.split_near(index, point).is_some())
        }
        (SketchTool::Line, SketchPick::Node { index, .. }) => {
            editor.selection = Some(Selection::Node(index));
            false
        }
        (SketchTool::Trim, SketchPick::Node { index, .. }) => editor.delete_node(index),
        (SketchTool::Trim, SketchPick::Segment { .. }) => {
            editor.note = Some("Recortar quita una esquina, no el tramo.");
            false
        }
        (tool, pick) => {
            let index = match pick {
                SketchPick::Segment { index, .. } => index,
                SketchPick::Node { index, .. } => index.saturating_sub(1),
            };
            match tool {
                SketchTool::Arc => editor.make_arc(index),
                SketchTool::Straight => editor.make_line(index),
                SketchTool::Dimension => {
                    editor.open_dimension(index);
                    false
                }
                SketchTool::Horizontal => editor.align_segment(index, false),
                SketchTool::Vertical => editor.align_segment(index, true),
                SketchTool::Select | SketchTool::Line | SketchTool::Trim => false,
            }
        }
    }
}

fn snap_point(
    editor: &MaterialEditor,
    point: [f64; 2],
    moved: Option<usize>,
    alt: bool,
) -> [f64; 2] {
    if alt || !editor.snap {
        return point;
    }
    let mut snapped = point.map(f64::round);
    let Some(profile) = editor.profile() else {
        return snapped;
    };
    let neighbors = moved.map(|index| {
        let mut neighbors = Vec::new();
        if index > 0 {
            neighbors.push(profile.nodes[index - 1]);
        }
        if index + 1 < profile.nodes.len() {
            neighbors.push(profile.nodes[index + 1]);
        }
        neighbors
    });
    for neighbor in neighbors.into_iter().flatten() {
        if (point[0] - neighbor[0]).abs() < 1.2 {
            snapped[0] = neighbor[0];
        }
        if (point[1] - neighbor[1]).abs() < 1.2 {
            snapped[1] = neighbor[1];
        }
    }
    snapped
}

fn close_to_polyline(mouse: Pos2, points: &[Pos2], tolerance: f32) -> bool {
    points
        .windows(2)
        .any(|pair| distance_to_segment(mouse, pair[0], pair[1]) <= tolerance)
}

fn distance_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let delta = b - a;
    let ratio = ((p - a).dot(delta) / delta.length_sq().max(1e-8)).clamp(0.0, 1.0);
    p.distance(a + ratio * delta)
}

fn grid_step(target: f64) -> f64 {
    let magnitude = 10_f64.powf(target.log10().floor());
    [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .map(|n| n * magnitude)
        .find(|&value| value >= target)
        .unwrap_or(10.0 * magnitude)
}

fn ticks(min: f64, max: f64, step: f64) -> impl Iterator<Item = f64> {
    let first = (min / step).ceil() * step;
    (0..)
        .map(move |i| first + f64::from(i) * step)
        .take_while(move |v| *v <= max)
}

fn hatch(painter: &egui::Painter, polygon: &[Pos2], color: egui::Color32) {
    let y_at = |p: Pos2| p.y + p.x;
    let (min, max) = polygon
        .iter()
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(min, max), &p| {
            (min.min(y_at(p)), max.max(y_at(p)))
        });
    let clip = painter.clip_rect();
    let min = min.max(y_at(clip.left_top()));
    let max = max.min(y_at(clip.right_bottom()));
    let gap = 9.0;
    let mut intersections = Vec::new();
    for row in (min / gap).ceil() as i32..=(max / gap).floor() as i32 {
        intersections.clear();
        let y = row as f32 * gap;
        for edge in polygon.windows(2) {
            let (a, b) = (edge[0], edge[1]);
            let (ya, yb) = (y_at(a), y_at(b));
            if (ya <= y && y < yb) || (yb <= y && y < ya) {
                intersections.push(a.x + (y - ya) * (b.x - a.x) / (yb - ya));
            }
        }
        intersections.sort_by(f32::total_cmp);
        for pair in intersections.chunks_exact(2) {
            painter.line_segment(
                [pos2(pair[0], y - pair[0]), pos2(pair[1], y - pair[1])],
                Stroke::new(0.85, color),
            );
        }
    }
}
