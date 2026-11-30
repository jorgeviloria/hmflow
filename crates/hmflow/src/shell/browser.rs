//! Browser flotante: árbol del modelo y selección bidireccional con el visor CAD.

use eframe::egui;
use egui::{RichText, Sense, pos2, vec2};
use egui_phosphor::regular;
use hm_cad_solidcore::impeller::RootFilletSpec;
use hm_cad_solidcore::{BladePart, FaceGroup};

use crate::app::App;
use crate::kit::{tokens, widgets};
use crate::viewport3d::scene::{CadViewMode, SceneEntity};
use crate::viewport3d::visibility::{BranchId, CheckState, MeridianItem};

pub(crate) fn show(app: &mut App, ui: &mut egui::Ui, view: egui::Rect) {
    let t = tokens::of(ui.ctx());
    let height = (view.height() - 16.0).min(640.0);
    let rect = egui::Rect::from_min_size(
        pos2(view.left() + 8.0, view.top() + 8.0),
        vec2(286.0, height),
    );
    widgets::card(ui, rect, |ui| {
        let badge = if app.state.cad_building() {
            "construyendo CAD…"
        } else if app
            .state
            .cad_scene
            .as_ref()
            .is_some_and(|s| s.cad_metrics().is_some())
        {
            "CAD · eje Z"
        } else if app.state.project.is_some() {
            "superficies"
        } else {
            "vacío"
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new("Modelo").size(11.0).strong().color(t.text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::icon_button(ui, regular::X, "Cerrar árbol").clicked() {
                    app.state.browser_open = false;
                }
                ui.label(RichText::new(badge).size(8.5).color(t.text_weak));
            });
        });
        ui.add_space(6.0);
        let root_label = app.state.project_name().to_string();
        let has_project = app.state.project.is_some();
        let (root_clicked, _) = tree_row(
            ui,
            Row {
                depth: 0,
                icon: regular::FAN,
                label: &root_label,
                count: "",
                ready: has_project,
                eye: None,
            },
        );
        if root_clicked {
            app.command("Punto");
        }
        egui::ScrollArea::vertical()
            .id_salt("hmflow_browser_scroll")
            .max_height((rect.height() - 104.0).max(80.0))
            .show(ui, |ui| {
                let impeller_eye = if app.state.show_impeller {
                    regular::EYE
                } else {
                    regular::EYE_SLASH
                };
                let warnings = app
                    .state
                    .project
                    .as_ref()
                    .map_or(0, |project| project.warning_count());
                let warning_count = warnings.to_string();
                let rows = [
                    (regular::GAUGE, "Punto de diseño", "Punto", "", None),
                    (
                        regular::FAN,
                        "Rodete",
                        "Álabes",
                        if has_project { "1" } else { "0" },
                        Some(impeller_eye),
                    ),
                    (regular::CUBE, "Material", "Material", "", None),
                    (
                        regular::COMPASS,
                        "Álabe",
                        "Álabe",
                        if has_project { "edit" } else { "0" },
                        None,
                    ),
                    (
                        regular::SPIRAL,
                        "Voluta",
                        "Resultados",
                        if has_project { "calc" } else { "0" },
                        None,
                    ),
                    (
                        regular::CHART_LINE,
                        "Curvas",
                        "Curvas",
                        if has_project { "4" } else { "0" },
                        None,
                    ),
                    (
                        regular::BEZIER_CURVE,
                        "Geometría 2D",
                        "Geometría 2D",
                        if has_project { "2" } else { "0" },
                        None,
                    ),
                    (
                        regular::WARNING,
                        "Diagnósticos",
                        "Diagnósticos",
                        if has_project {
                            warning_count.as_str()
                        } else {
                            "0"
                        },
                        None,
                    ),
                    (
                        regular::FILE_TEXT,
                        "Resultados",
                        "Resultados",
                        if has_project { "1" } else { "0" },
                        None,
                    ),
                ];
                for (icon, label, command, count, eye) in rows {
                    let (row_clicked, eye_clicked) = tree_row(
                        ui,
                        Row {
                            depth: if label == "Material" { 2 } else { 1 },
                            icon,
                            label,
                            count,
                            ready: has_project,
                            eye,
                        },
                    );
                    if eye_clicked {
                        app.state.show_impeller = !app.state.show_impeller;
                    } else if row_clicked {
                        app.command(command);
                    }
                }

                if let Some(scene) = app.state.cad_scene.clone()
                    && scene.cad_metrics().is_some()
                {
                    ui.add_space(6.0);
                    ui.separator();
                    ui.add_space(4.0);
                    cad_impeller_tree(app, ui, &scene);
                } else if let Some(error) = &app.state.cad_error {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!("CAD pendiente: {error}"))
                            .size(8.5)
                            .color(t.text_weak),
                    );
                }

                ui.add_space(4.0);
                if ghost_row(ui, "+ Editar punto…") {
                    app.command("Punto");
                }
                if ghost_row(ui, "+ Fijar álabes…") {
                    app.command("Álabes");
                }
                if ghost_row(ui, "+ Cargar Semiaxial 360/15")
                    && app.state.generate_semiaxial_sample()
                {
                    app.frame_project();
                }
            });
        ui.add_space(4.0);
        ui.separator();
        if ui
            .add(
                egui::Button::new(widgets::icon_text(
                    regular::FILE_PLUS,
                    "Nuevo proyecto…",
                    9.5,
                    t.text,
                ))
                .frame(false),
            )
            .clicked()
        {
            app.state.open_new_project();
        }
    });
}

fn cad_impeller_tree(app: &mut App, ui: &mut egui::Ui, scene: &crate::viewport3d::scene::CadScene) {
    let t = tokens::of(ui.ctx());
    let mut tree_hover: Option<SceneEntity> = None;

    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!(
                "Impulsor CAD · rev {} · {}",
                scene.revision,
                scene.quality.label()
            ))
            .size(9.0)
            .strong()
            .color(t.text),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if app.state.visibility.pre_isolate.is_some()
                && ui
                    .small_button(RichText::new("Restaurar").size(8.0).color(t.accent))
                    .on_hover_text("Restaurar visibilidad anterior al aislamiento")
                    .clicked()
            {
                let mut show_fibers = app.state.show_fibers;
                let mut show_meridian = app.state.show_meridian;
                if let Some(prev_mode) = app
                    .state
                    .visibility
                    .restore_pre_isolate(&mut show_fibers, &mut show_meridian)
                {
                    app.state.show_fibers = show_fibers;
                    app.state.show_meridian = show_meridian;
                    app.state.set_cad_view_mode(prev_mode);
                }
            } else if app.state.cad_view_mode != CadViewMode::FullImpeller
                && ui
                    .small_button(RichText::new("Ver todo").size(8.0))
                    .clicked()
            {
                app.state.set_cad_view_mode(CadViewMode::FullImpeller);
                app.camera.frame_keeping_angles(scene.center, scene.radius);
            }
        });
    });

    // Filtros globales por tipo de entidad (respetan las ramas ocultas).
    ui.add_space(3.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        let f = &mut app.state.visibility.type_filters;
        for (label, flag, tip) in [
            ("Pts", &mut f.points, "Puntos de construcción"),
            ("Curv", &mut f.curves, "Fibras y curvas meridionales"),
            ("Sup", &mut f.surfaces, "Superficies de referencia"),
            ("Caras", &mut f.solid_faces, "Caras individuales del sólido"),
            ("Sól", &mut f.solids, "Sólidos B-Rep"),
        ] {
            if ui
                .selectable_label(*flag, RichText::new(label).size(8.0))
                .on_hover_text(tip)
                .clicked()
            {
                app.state.perf.mark_tree_action();
                *flag = !*flag;
            }
        }
    });

    // Estados de vista personalizados persistidos en `.hmf`.
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.add_sized(
            [142.0, 18.0],
            egui::TextEdit::singleline(&mut app.state.view_state_draft)
                .hint_text("Nuevo estado de vista…")
                .font(egui::FontId::proportional(8.5)),
        );
        if ui
            .small_button(RichText::new("Guardar").size(8.0))
            .on_hover_text("Guardar visibilidad, modo, corte y apariencia en el proyecto .hmf")
            .clicked()
        {
            let name = if app.state.view_state_draft.trim().is_empty() {
                format!("Vista {}", app.state.view_states.len() + 1)
            } else {
                app.state.view_state_draft.trim().to_string()
            };
            app.state.save_view_state(name, app.camera.projection);
            app.state.view_state_draft.clear();
        }
    });
    if !app.state.view_states.is_empty() {
        let names: Vec<String> = app
            .state
            .view_states
            .iter()
            .map(|s| s.name.clone())
            .collect();
        for name in names {
            let active = app.state.active_view_state == name;
            let renaming = app.state.rename_state_from.as_deref() == Some(name.as_str());
            ui.horizontal(|ui| {
                if renaming {
                    ui.add_sized(
                        [136.0, 18.0],
                        egui::TextEdit::singleline(&mut app.state.view_state_draft)
                            .font(egui::FontId::proportional(8.5)),
                    );
                    if ui.small_button(RichText::new("OK").size(8.0)).clicked() {
                        let new_name = app.state.view_state_draft.clone();
                        app.state.rename_view_state(&name, new_name);
                        app.state.rename_state_from = None;
                        app.state.view_state_draft.clear();
                    }
                } else {
                    if ui
                        .selectable_label(active, RichText::new(&name).size(8.5))
                        .clicked()
                        && let Some(proj) = app.state.load_view_state(&name)
                    {
                        app.camera.projection = proj;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .small_button(RichText::new("×").size(8.0))
                            .on_hover_text("Eliminar estado de vista")
                            .clicked()
                        {
                            app.state.delete_view_state(&name);
                        }
                        if ui
                            .small_button(RichText::new("Ren.").size(7.5))
                            .on_hover_text("Renombrar estado de vista")
                            .clicked()
                        {
                            app.state.rename_state_from = Some(name.clone());
                            app.state.view_state_draft = name.clone();
                        }
                    });
                }
            });
        }
    }
    ui.add_space(3.0);

    // 1) Rama Meridiano (contornos de cubo/corona, ataque/salida y puntos de control).
    let mer_state = app.state.visibility.branch_state(
        scene,
        BranchId::Meridian,
        app.state.show_fibers,
        app.state.show_meridian,
    );
    let mer_arrow = if app.state.meridian_branch_open {
        "▾"
    } else {
        "▸"
    };
    ui.horizontal(|ui| {
        if ui
            .add(
                egui::Button::new(
                    RichText::new(format!("{mer_arrow} Meridiano"))
                        .size(10.0)
                        .strong()
                        .color(t.text),
                )
                .frame(false),
            )
            .clicked()
        {
            app.state.meridian_branch_open = !app.state.meridian_branch_open;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if tri_eye_button(ui, mer_state, "Mostrar u ocultar la rama Meridiano") {
                app.state.perf.mark_tree_action();
                if !app.state.show_meridian {
                    app.state.show_meridian = true;
                    app.state
                        .visibility
                        .hidden_branches
                        .remove(&BranchId::Meridian);
                } else {
                    app.state.visibility.toggle_branch(BranchId::Meridian);
                }
            }
        });
    });
    if app.state.meridian_branch_open {
        for item in MeridianItem::ALL {
            let visible = app
                .state
                .visibility
                .shows_meridian(item, app.state.show_meridian);
            let c = item.color();
            let swatch = egui::Color32::from_rgb(
                (c[0] * 255.0) as u8,
                (c[1] * 255.0) as u8,
                (c[2] * 255.0) as u8,
            );
            let leaf = cad_leaf_row(ui, 1, item.label(), Some(swatch), false, visible);
            if leaf.eye_clicked || leaf.clicked {
                app.state.perf.mark_tree_action();
                if !app.state.show_meridian {
                    app.state.show_meridian = true;
                    app.state
                        .visibility
                        .hidden_branches
                        .remove(&BranchId::Meridian);
                    app.state.visibility.hidden_meridian.remove(&item);
                } else {
                    app.state.visibility.toggle_meridian_item(item);
                }
            }
        }
    }

    // 2) Rama Material (cubo, corona con opacidad OIT y salida D2).
    let mat_state = app.state.visibility.branch_state(
        scene,
        BranchId::Material,
        app.state.show_fibers,
        app.state.show_meridian,
    );
    let mat_arrow = if app.state.material_branch_open {
        "▾"
    } else {
        "▸"
    };
    ui.horizontal(|ui| {
        if ui
            .add(
                egui::Button::new(
                    RichText::new(format!("{mat_arrow} Material"))
                        .size(10.0)
                        .strong()
                        .color(t.text),
                )
                .frame(false),
            )
            .clicked()
        {
            app.state.material_branch_open = !app.state.material_branch_open;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if tri_eye_button(
                ui,
                mat_state,
                "Ocultar o restaurar Material (conservando los hijos ocultos)",
            ) {
                app.state.perf.mark_tree_action();
                app.state.visibility.toggle_branch(BranchId::Material);
            }
            let transparent = app.state.shroud_opacity < 0.99;
            let label = if transparent {
                format!(
                    "Corona {}%",
                    (app.state.shroud_opacity * 100.0).round() as u32
                )
            } else {
                "Corona 100%".to_string()
            };
            if ui
                .small_button(RichText::new(label).size(8.0).color(if transparent {
                    t.accent
                } else {
                    t.text_weak
                }))
                .on_hover_text(
                    "Alternar corona transparente (OIT real) para ver el paso y las fibras",
                )
                .clicked()
            {
                app.state.toggle_shroud_transparent();
            }
        });
    });
    if app.state.material_branch_open {
        ui.horizontal(|ui| {
            ui.add_space(18.0);
            ui.label(
                RichText::new("Opacidad corona")
                    .size(8.5)
                    .color(t.text_weak),
            );
            let mut alpha = app.state.shroud_opacity;
            let slider = egui::Slider::new(&mut alpha, 0.12..=1.0)
                .show_value(false)
                .step_by(0.02);
            if ui.add_sized([96.0, 14.0], slider).changed() {
                app.state.perf.mark_tree_action();
                app.state.shroud_opacity = alpha;
            }
            ui.label(
                RichText::new(format!(
                    "{}%",
                    (app.state.shroud_opacity * 100.0).round() as u32
                ))
                .size(8.0)
                .color(t.text_weak),
            );
        });
        // Control de empalme de raíz CAD (primero en 1 paso con validación y luego en todo el rodete).
        if let Some(error) = &app.state.cad_error {
            ui.horizontal(|ui| {
                ui.add_space(18.0);
                ui.label(RichText::new(error).size(7.5).color(t.warn));
            });
        }
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.add_space(18.0);
            ui.label(RichText::new("Empalme R").size(8.5).color(t.text_weak));
            ui.add_sized(
                [42.0, 16.0],
                egui::TextEdit::singleline(&mut app.state.root_fillet_radius_draft)
                    .font(egui::FontId::proportional(8.5)),
            );
            ui.label(RichText::new("mm").size(8.0).color(t.text_weak));
            ui.checkbox(
                &mut app.state.root_fillet.hub,
                RichText::new("Cubo").size(8.0),
            );
            ui.checkbox(
                &mut app.state.root_fillet.shroud,
                RichText::new("Corona").size(8.0),
            );
        });
        ui.horizontal(|ui| {
            ui.add_space(18.0);
            let parsed_r = app
                .state
                .root_fillet_radius_draft
                .trim()
                .replace(',', ".")
                .parse::<f64>()
                .ok()
                .filter(|r| r.is_finite() && *r > 0.1 && *r <= 25.0);
            let can_apply = parsed_r.is_some()
                && (app.state.root_fillet.hub || app.state.root_fillet.shroud)
                && !app.state.cad_building();
            ui.add_enabled_ui(can_apply, |ui| {
                if ui
                    .small_button(RichText::new("1 paso").size(8.0))
                    .on_hover_text(
                        "Construye y valida radio, tangencia, holgura y garganta en el primer paso",
                    )
                    .clicked()
                    && let Some(r) = parsed_r
                {
                    let spec = RootFilletSpec {
                        radius_mm: r,
                        hub: app.state.root_fillet.hub,
                        shroud: app.state.root_fillet.shroud,
                    };
                    app.state.apply_root_fillet(spec, false);
                }
                if ui
                    .small_button(RichText::new("Todo").size(8.0))
                    .on_hover_text("Valida en 1 paso y repite el empalme en todos los álabes")
                    .clicked()
                    && let Some(r) = parsed_r
                {
                    let spec = RootFilletSpec {
                        radius_mm: r,
                        hub: app.state.root_fillet.hub,
                        shroud: app.state.root_fillet.shroud,
                    };
                    app.state.apply_root_fillet(spec, true);
                }
            });
            if app.state.root_fillet.is_active()
                && ui.small_button(RichText::new("Quitar").size(8.0)).clicked()
            {
                app.state.clear_root_fillet();
            }
        });
        if let Some(report) = scene.root_fillet {
            ui.horizontal(|ui| {
                ui.add_space(18.0);
                ui.label(
                    RichText::new(format!(
                        "R={:.2} mm · tang {:.1}° · holg {:.1} mm · garg {:.1}→{:.1} mm ({}/{} álabes)",
                        report.measured_radius_mm,
                        report.max_tangency_deg,
                        report.min_neighbor_clearance_mm,
                        report.throat_before_mm,
                        report.throat_after_mm,
                        report.blades_filleted,
                        scene.blade_count,
                    ))
                    .size(7.5)
                    .color(t.ok),
                );
            });
        }
        if let Some(error) = &app.state.cad_error {
            ui.horizontal(|ui| {
                ui.add_space(18.0);
                ui.label(RichText::new(error).size(7.5).color(t.warn));
            });
        }
        ui.add_space(2.0);
        let material_groups = [
            FaceGroup::HubWall,
            FaceGroup::HubOuter,
            FaceGroup::HubInlet,
            FaceGroup::ShroudWall,
            FaceGroup::ShroudOuter,
            FaceGroup::ShroudInlet,
            FaceGroup::OutletRim,
            FaceGroup::Unidentified,
        ];
        for group in material_groups {
            if !scene.has_group(group) {
                continue;
            }
            let entity = SceneEntity::Face(group);
            let visible =
                app.state
                    .visibility
                    .shows_face(group, app.state.cad_view_mode, scene.blade_count);
            let leaf = cad_leaf_row(
                ui,
                1,
                &group.label(),
                None,
                app.state.selected_entity == Some(entity),
                visible,
            );
            if leaf.hovered {
                tree_hover = Some(entity);
            }
            if leaf.eye_clicked {
                app.state.perf.mark_tree_action();
                app.state.visibility.toggle_face(group);
            } else if leaf.clicked {
                app.state.perf.mark_tree_action();
                app.state.select_entity(Some(entity));
            }
            entity_context_menu(app, scene, &leaf.response, entity);
        }
    }

    // 3) Rama Superficie media (fibras de construcción en eje Z).
    if !scene.fibers.is_empty() {
        let active_blade = match app.state.cad_view_mode {
            CadViewMode::IsolatedBlade(b) | CadViewMode::SinglePassage(b) => b,
            CadViewMode::FullImpeller => app
                .state
                .selected_entity
                .and_then(SceneEntity::blade_index)
                .unwrap_or(1),
        };
        let shown_blades: Vec<u32> = match app.state.cad_view_mode {
            CadViewMode::SinglePassage(b) => {
                let nb = CadViewMode::neighbor_blade(b, scene.blade_count);
                if nb == b { vec![b] } else { vec![b, nb] }
            }
            _ => vec![active_blade],
        };
        let ms_state = app.state.visibility.branch_state(
            scene,
            BranchId::MeanSurface,
            app.state.show_fibers,
            app.state.show_meridian,
        );
        let ms_arrow = if app.state.mean_surface_branch_open {
            "▾"
        } else {
            "▸"
        };
        ui.horizontal(|ui| {
            if ui
                .add(
                    egui::Button::new(
                        RichText::new(format!("{ms_arrow} Superficie media"))
                            .size(10.0)
                            .strong()
                            .color(t.text),
                    )
                    .frame(false),
                )
                .clicked()
            {
                app.state.mean_surface_branch_open = !app.state.mean_surface_branch_open;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if tri_eye_button(
                    ui,
                    ms_state,
                    "Mostrar u ocultar fibras de construcción (conserva fibras individuales)",
                ) {
                    app.state.perf.mark_tree_action();
                    if !app.state.show_fibers {
                        app.state.show_fibers = true;
                        app.state
                            .visibility
                            .hidden_branches
                            .remove(&BranchId::MeanSurface);
                    } else {
                        app.state.visibility.toggle_branch(BranchId::MeanSurface);
                    }
                }
            });
        });
        if app.state.mean_surface_branch_open {
            let multi = shown_blades.len() > 1;
            for blade in shown_blades {
                for fiber in scene.fibers.iter().filter(|f| f.blade == blade) {
                    let entity = SceneEntity::Fiber {
                        blade: fiber.blade,
                        kind: fiber.kind,
                    };
                    let label = if multi {
                        format!("Á{} · {}", fiber.blade, fiber.kind.label())
                    } else {
                        format!("{} (Á{})", fiber.kind.label(), fiber.blade)
                    };
                    let c = fiber.kind.color();
                    let swatch = egui::Color32::from_rgb(
                        (c[0] * 255.0) as u8,
                        (c[1] * 255.0) as u8,
                        (c[2] * 255.0) as u8,
                    );
                    let visible = app.state.visibility.shows_fiber(
                        fiber.blade,
                        fiber.kind,
                        app.state.show_fibers,
                        app.state.cad_view_mode,
                        scene.blade_count,
                    );
                    let leaf = cad_leaf_row(
                        ui,
                        1,
                        &label,
                        Some(swatch),
                        app.state.selected_entity == Some(entity),
                        visible,
                    );
                    if leaf.hovered {
                        tree_hover = Some(entity);
                    }
                    if leaf.eye_clicked {
                        app.state.perf.mark_tree_action();
                        if !app.state.show_fibers {
                            app.state.show_fibers = true;
                            app.state
                                .visibility
                                .hidden_branches
                                .remove(&BranchId::MeanSurface);
                            app.state
                                .visibility
                                .hidden_fibers
                                .remove(&(fiber.blade, fiber.kind));
                        } else {
                            app.state.visibility.toggle_fiber(fiber.blade, fiber.kind);
                        }
                    } else if leaf.clicked {
                        app.state.perf.mark_tree_action();
                        app.state.show_fibers = true;
                        app.state.select_entity(Some(entity));
                    }
                    entity_context_menu(app, scene, &leaf.response, entity);
                }
            }
        }
    }

    // 4) Rama Álabes (1..=Z) con visibilidad tri-estado, modo «Un paso» y aislamiento.
    let blades_state = app.state.visibility.branch_state(
        scene,
        BranchId::Blades,
        app.state.show_fibers,
        app.state.show_meridian,
    );
    let blades_arrow = if app.state.blades_branch_open {
        "▾"
    } else {
        "▸"
    };
    ui.horizontal(|ui| {
        if ui
            .add(
                egui::Button::new(
                    RichText::new(format!("{blades_arrow} Álabes ({})", scene.blade_count))
                        .size(10.0)
                        .strong()
                        .color(t.text),
                )
                .frame(false),
            )
            .clicked()
        {
            app.state.blades_branch_open = !app.state.blades_branch_open;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if tri_eye_button(
                ui,
                blades_state,
                "Ocultar o restaurar todos los álabes (conservando caras ocultas)",
            ) {
                app.state.perf.mark_tree_action();
                app.state.visibility.toggle_branch(BranchId::Blades);
            }
        });
    });
    if app.state.blades_branch_open {
        for blade_index in 1..=scene.blade_count {
            let expanded = app.state.expanded_blades.contains(&blade_index);
            let isolated = app.state.cad_view_mode == CadViewMode::IsolatedBlade(blade_index);
            let in_passage = app.state.cad_view_mode == CadViewMode::SinglePassage(blade_index);
            let has_selected_child =
                app.state.selected_entity.and_then(SceneEntity::blade_index) == Some(blade_index);
            let b_state = app.state.visibility.blade_state(scene, blade_index);
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                let arrow = if expanded { "▾" } else { "▸" };
                let label_color = if has_selected_child || isolated || in_passage {
                    t.accent
                } else if b_state == CheckState::Hidden {
                    t.text_weak
                } else {
                    t.text
                };
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new(format!("{arrow} Álabe {blade_index}"))
                                .size(9.5)
                                .color(label_color),
                        )
                        .frame(false),
                    )
                    .clicked()
                {
                    if expanded {
                        app.state.expanded_blades.remove(&blade_index);
                    } else {
                        app.state.expanded_blades.insert(blade_index);
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if tri_eye_button(ui, b_state, "Ocultar o restaurar este álabe") {
                        app.state.perf.mark_tree_action();
                        app.state.visibility.toggle_blade(blade_index);
                    }
                    let iso_label = if isolated { "Todo" } else { "Aislar" };
                    if ui
                        .small_button(RichText::new(iso_label).size(7.8))
                        .on_hover_text(if isolated {
                            "Recuperar rodete completo sin reconstruir CAD"
                        } else {
                            "Aislar este álabe sobre la misma revisión CAD"
                        })
                        .clicked()
                    {
                        if isolated {
                            app.state.set_cad_view_mode(CadViewMode::FullImpeller);
                            app.camera.frame_keeping_angles(scene.center, scene.radius);
                        } else {
                            app.state
                                .set_cad_view_mode(CadViewMode::IsolatedBlade(blade_index));
                            if let Some((center, radius)) = scene.blade_bounds(blade_index) {
                                app.camera.frame_keeping_angles(center, radius);
                            }
                        }
                    }
                    let pass_label = if in_passage { "Paso ✓" } else { "Paso" };
                    if ui
                        .small_button(RichText::new(pass_label).size(7.8).color(if in_passage {
                            t.accent
                        } else {
                            t.text
                        }))
                        .on_hover_text(
                            "Ver un paso entre este álabe y su vecino con cubo y corona recortados",
                        )
                        .clicked()
                    {
                        if in_passage {
                            app.state.set_cad_view_mode(CadViewMode::FullImpeller);
                            app.camera.frame_keeping_angles(scene.center, scene.radius);
                        } else {
                            app.state
                                .set_cad_view_mode(CadViewMode::SinglePassage(blade_index));
                            if let Some((center, radius)) = scene.passage_bounds(blade_index) {
                                app.camera.frame_keeping_angles(center, radius);
                            }
                        }
                    }
                });
            });
            if expanded {
                for part in [
                    BladePart::Pressure,
                    BladePart::Suction,
                    BladePart::LeadingCap,
                    BladePart::TrailingCap,
                    BladePart::RootFillet,
                ] {
                    let group = FaceGroup::Blade {
                        index: blade_index,
                        part,
                    };
                    if !scene.has_group(group) {
                        continue;
                    }
                    let entity = SceneEntity::Face(group);
                    let visible = app.state.visibility.shows_face(
                        group,
                        app.state.cad_view_mode,
                        scene.blade_count,
                    );
                    let leaf = cad_leaf_row(
                        ui,
                        2,
                        part.label(),
                        None,
                        app.state.selected_entity == Some(entity),
                        visible,
                    );
                    if leaf.hovered {
                        tree_hover = Some(entity);
                    }
                    if leaf.eye_clicked {
                        app.state.perf.mark_tree_action();
                        app.state.visibility.toggle_face(group);
                    } else if leaf.clicked {
                        app.state.perf.mark_tree_action();
                        app.state.select_entity(Some(entity));
                    }
                    entity_context_menu(app, scene, &leaf.response, entity);
                }
            }
        }
    }

    if tree_hover.is_some() {
        app.state.hovered_entity = tree_hover;
    }
}

fn entity_context_menu(
    app: &mut App,
    scene: &crate::viewport3d::scene::CadScene,
    response: &egui::Response,
    entity: SceneEntity,
) {
    response.context_menu(|ui| {
        if ui.button("Aislar entidad").clicked() {
            app.state.perf.mark_tree_action();
            let mut show_fibers = app.state.show_fibers;
            let mut show_meridian = app.state.show_meridian;
            app.state.visibility.isolate_entity(
                scene,
                entity,
                app.state.cad_view_mode,
                &mut show_fibers,
                &mut show_meridian,
            );
            app.state.show_fibers = show_fibers;
            app.state.show_meridian = show_meridian;
            app.state.set_cad_view_mode(CadViewMode::FullImpeller);
            if let Some((center, radius)) = scene.entity_bounds(entity) {
                app.camera.frame_keeping_angles(center, radius);
            }
            ui.close();
        }
        if ui.button("Mostrar / ocultar").clicked() {
            app.state.perf.mark_tree_action();
            match entity {
                SceneEntity::Face(g) => app.state.visibility.toggle_face(g),
                SceneEntity::Fiber { blade, kind } => {
                    app.state.visibility.toggle_fiber(blade, kind);
                }
            }
            ui.close();
        }
        if ui.button("Encuadrar cámara").clicked() {
            if let Some((center, radius)) = scene.entity_bounds(entity) {
                app.camera.frame_keeping_angles(center, radius);
            }
            ui.close();
        }
        if app.state.visibility.pre_isolate.is_some()
            && ui.button("Restaurar vista previa").clicked()
        {
            let mut show_fibers = app.state.show_fibers;
            let mut show_meridian = app.state.show_meridian;
            if let Some(prev) = app
                .state
                .visibility
                .restore_pre_isolate(&mut show_fibers, &mut show_meridian)
            {
                app.state.show_fibers = show_fibers;
                app.state.show_meridian = show_meridian;
                app.state.set_cad_view_mode(prev);
            }
            ui.close();
        }
    });
}

fn tri_eye_button(ui: &mut egui::Ui, state: CheckState, tip: &str) -> bool {
    let t = tokens::of(ui.ctx());
    let (icon, color, suffix) = match state {
        CheckState::Visible => (regular::EYE, t.text, " (visible)"),
        CheckState::Partial => (regular::MINUS_CIRCLE, t.accent, " (parcial)"),
        CheckState::Hidden => (regular::EYE_SLASH, t.text_weak, " (oculto)"),
    };
    ui.add(
        egui::Button::new(
            RichText::new(icon)
                .size(10.0)
                .family(egui::FontFamily::Name(std::sync::Arc::from("phosphor")))
                .color(color),
        )
        .frame(false),
    )
    .on_hover_text(format!("{tip}{suffix}"))
    .clicked()
}

struct LeafResult {
    clicked: bool,
    hovered: bool,
    eye_clicked: bool,
    response: egui::Response,
}

fn cad_leaf_row(
    ui: &mut egui::Ui,
    depth: usize,
    label: &str,
    swatch: Option<egui::Color32>,
    selected: bool,
    visible: bool,
) -> LeafResult {
    let t = tokens::of(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
    if selected {
        ui.painter()
            .rect_filled(rect, 4.0, t.accent.gamma_multiply(0.24));
    } else if response.hovered() {
        ui.painter()
            .rect_filled(rect, 4.0, t.panel_alt.gamma_multiply(0.75));
    }
    let mut x = rect.left() + 10.0 + depth as f32 * 14.0;
    if let Some(dot_color) = swatch {
        let dot_color = if visible {
            dot_color
        } else {
            dot_color.gamma_multiply(0.35)
        };
        ui.painter()
            .circle_filled(pos2(x + 4.0, rect.center().y), 3.5, dot_color);
        x += 12.0;
    }
    let color = if selected {
        t.accent
    } else if visible {
        t.text
    } else {
        t.text_weak
    };
    ui.painter().text(
        pos2(x, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(9.5),
        color,
    );
    let eye_rect =
        egui::Rect::from_center_size(pos2(rect.right() - 12.0, rect.center().y), vec2(16.0, 16.0));
    let eye = ui.interact(
        eye_rect,
        ui.scope_id().with(("cad_leaf_eye", depth, label)),
        Sense::click(),
    );
    ui.painter().text(
        eye_rect.center(),
        egui::Align2::CENTER_CENTER,
        if visible {
            regular::EYE
        } else {
            regular::EYE_SLASH
        },
        egui::FontId::new(
            9.5,
            egui::FontFamily::Name(std::sync::Arc::from("phosphor")),
        ),
        if visible {
            t.text_weak
        } else {
            t.text_weak.gamma_multiply(0.55)
        },
    );
    let eye_clicked = eye.clicked();
    let clicked = !eye_clicked && response.clicked();
    let hovered = response.hovered();
    LeafResult {
        clicked,
        hovered,
        eye_clicked,
        response,
    }
}

struct Row<'a> {
    depth: usize,
    icon: &'a str,
    label: &'a str,
    count: &'a str,
    ready: bool,
    eye: Option<&'a str>,
}

fn tree_row(ui: &mut egui::Ui, row: Row<'_>) -> (bool, bool) {
    let Row {
        depth,
        icon,
        label,
        count,
        ready,
        eye,
    } = row;
    let t = tokens::of(ui.ctx());
    let root = depth == 0;
    let (rect, response) = ui.allocate_exact_size(
        vec2(ui.available_width(), if root { 30.0 } else { 27.0 }),
        Sense::click(),
    );
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, 5.0, t.panel_alt.gamma_multiply(0.7));
    }
    let x = rect.left() + 2.0 + depth as f32 * 14.0;
    ui.painter().text(
        pos2(x, rect.center().y),
        egui::Align2::LEFT_CENTER,
        if ready {
            regular::CHECK_CIRCLE
        } else {
            regular::CIRCLE
        },
        egui::FontId::new(
            11.0,
            egui::FontFamily::Name(std::sync::Arc::from("phosphor")),
        ),
        if ready { t.ok } else { t.text_weak },
    );
    ui.painter().text(
        pos2(x + 17.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        icon,
        egui::FontId::new(
            if root { 14.0 } else { 11.5 },
            egui::FontFamily::Name(std::sync::Arc::from("phosphor")),
        ),
        if root { t.accent } else { t.text_weak },
    );
    ui.painter().text(
        pos2(x + 34.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::new(
            if root { 12.0 } else { 11.0 },
            egui::FontFamily::Proportional,
        ),
        t.text,
    );
    if !count.is_empty() {
        ui.painter().text(
            pos2(
                rect.right() - if eye.is_some() { 34.0 } else { 10.0 },
                rect.center().y,
            ),
            egui::Align2::RIGHT_CENTER,
            count,
            egui::FontId::proportional(8.5),
            t.text_weak,
        );
    }
    let mut eye_clicked = false;
    if let Some(icon) = eye {
        let eye_rect = egui::Rect::from_center_size(
            pos2(rect.right() - 13.0, rect.center().y),
            vec2(16.0, 16.0),
        );
        let eye = ui.interact(
            eye_rect,
            ui.scope_id().with(("hmflow_eye", label)),
            Sense::click(),
        );
        ui.painter().text(
            eye_rect.center(),
            egui::Align2::CENTER_CENTER,
            icon,
            egui::FontId::new(
                10.0,
                egui::FontFamily::Name(std::sync::Arc::from("phosphor")),
            ),
            t.text_weak,
        );
        eye_clicked = eye.clicked();
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if eye_clicked {
        (false, true)
    } else {
        (response.clicked(), false)
    }
}

fn ghost_row(ui: &mut egui::Ui, label: &str) -> bool {
    let t = tokens::of(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, 5.0, t.accent.gamma_multiply(0.12));
    }
    ui.painter().text(
        pos2(rect.left() + 36.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(10.0),
        t.accent,
    );
    response.clicked()
}
