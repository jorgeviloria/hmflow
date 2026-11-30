//! Visor 3D: cámara, rejilla, escena CAD, transparencia OIT, fibras, selección y barras.

pub(crate) mod camera;
mod grid;
pub(crate) mod perf;
mod renderer;
pub(crate) mod scene;
pub(crate) mod visibility;

pub(crate) fn install(
    rs: &egui_wgpu::RenderState,
    depth_format: egui_wgpu::wgpu::TextureFormat,
) -> bool {
    renderer::install(rs, depth_format)
}

use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::time::Instant;

use eframe::egui;
use eframe::egui_wgpu;
use egui::{Align2, FontId, Rect, RichText, Sense, pos2, vec2};
use egui_phosphor::regular;
use glam::Vec3;

use crate::kit::{self, tokens};
use crate::mesh::{BladeEnd, ImpellerMesh};
use camera::Camera;
pub(crate) use renderer::{ROUNDING_COLOR, SECTION_COLOR};
use scene::{CadScene, CadViewMode, NO_GROUP, PassageEnvelope, SceneEntity};
use visibility::{ClipPlane, MeridianItem, ShadingMode, VisibilityState};

pub(crate) struct View<'a> {
    pub mesh: Option<&'a Arc<ImpellerMesh>>,
    pub cad_scene: Option<&'a Arc<CadScene>>,
    pub cad_view_mode: CadViewMode,
    pub visibility: Option<&'a VisibilityState>,
    pub clip_plane: ClipPlane,
    pub shading: ShadingMode,
    pub passage_envelope: PassageEnvelope,
    pub shroud_opacity: f32,
    pub show_fibers: bool,
    pub show_meridian: bool,
    pub show_isocurves: bool,
    pub show_span_profiles: bool,
    pub show_triangulation: bool,
    pub show_bbox: bool,
    pub show_axes: bool,
    pub show_grid: bool,
    pub spin_z: bool,
    pub occluders: &'a [Rect],
    pub edge_width: f32,
    pub point_size: f32,
    pub orbit_pivot: Option<(Vec3, Instant)>,
    pub selected_entity: Option<SceneEntity>,
    pub hovered_entity: Option<SceneEntity>,
    pub cad_building: bool,
    pub show_perf: bool,
    pub clip_panel_open: bool,
    pub visual_panel_open: bool,
    pub gpu_uploads: Option<Arc<AtomicU64>>,
    pub grid: bool,
    pub overlays: bool,
    pub empty: bool,
    pub fiber: Option<FiberOverlay<'a>>,
    pub edge_guides: Option<BladeEnd>,
    pub blade_only: bool,
}

impl Default for View<'_> {
    fn default() -> Self {
        Self {
            mesh: None,
            cad_scene: None,
            cad_view_mode: CadViewMode::FullImpeller,
            visibility: None,
            clip_plane: ClipPlane::default(),
            shading: ShadingMode::ShadedEdges,
            passage_envelope: PassageEnvelope::default(),
            shroud_opacity: 1.0,
            show_fibers: false,
            show_meridian: false,
            show_isocurves: false,
            show_span_profiles: false,
            show_triangulation: false,
            show_bbox: false,
            show_axes: true,
            show_grid: true,
            spin_z: false,
            occluders: &[],
            edge_width: 1.0,
            point_size: 4.0,
            orbit_pivot: None,
            selected_entity: None,
            hovered_entity: None,
            cad_building: false,
            show_perf: false,
            clip_panel_open: false,
            visual_panel_open: false,
            gpu_uploads: None,
            grid: true,
            overlays: false,
            empty: false,
            fiber: None,
            edge_guides: None,
            blade_only: false,
        }
    }
}

pub(crate) struct FiberOverlay<'a> {
    pub points: &'a [Vec3],
    pub station: Option<usize>,
    pub color: egui::Color32,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct ViewportOutcome {
    pub hovered_entity: Option<SceneEntity>,
    pub clicked_entity: Option<SceneEntity>,
    pub cleared_selection: bool,
    pub set_view_mode: Option<CadViewMode>,
    pub set_orbit_pivot: Option<Vec3>,
    pub toggle_fibers: bool,
    pub toggle_shroud_transparent: bool,
    pub apply_transparent_preset: bool,
    pub toggle_perf: bool,
    pub toggle_clip_panel: bool,
    pub toggle_visual_panel: bool,
    pub orbiting: bool,
}

pub(crate) fn show(
    ui: &mut egui::Ui,
    rect: Rect,
    camera: &mut Camera,
    view: View<'_>,
) -> ViewportOutcome {
    let mut outcome = ViewportOutcome::default();
    let default_vis = VisibilityState::default();
    let visibility = view.visibility.unwrap_or(&default_vis);

    background(ui, rect);
    let response = ui.interact(
        rect,
        ui.scope_id().with("hmflow_viewport3d"),
        Sense::click_and_drag(),
    );

    let fiber_tol = (camera.distance * (camera.fov * 0.5).tan() / rect.height().max(1.0) * 14.0)
        .clamp(1.2, 8.0);

    // Al iniciar el arrastre de órbita sobre el modelo, fijamos el pivote en el punto 3D clicado.
    let mut active_pivot = view.orbit_pivot;
    if response.drag_started_by(egui::PointerButton::Primary)
        && let Some(scene) = view.cad_scene
        && let Some(pointer) = response.interact_pointer_pos()
        && rect.contains(pointer)
    {
        let (origin, dir) = camera.pick_ray(rect, pointer);
        let hits = scene.pick_ray(
            origin,
            dir,
            view.cad_view_mode,
            visibility,
            &view.clip_plane,
            view.show_fibers,
            fiber_tol,
        );
        if let Some(first) = hits.first() {
            outcome.set_orbit_pivot = Some(first.point);
            active_pivot = Some((first.point, Instant::now()));
        }
    }

    if response.dragged_by(egui::PointerButton::Primary) {
        if let Some((pivot, _)) = active_pivot {
            camera.orbit_around_pivot(response.drag_delta(), pivot);
            outcome.set_orbit_pivot = Some(pivot);
        } else {
            camera.orbit(response.drag_delta());
        }
        outcome.orbiting = true;
    }
    if response.dragged_by(egui::PointerButton::Secondary)
        || response.dragged_by(egui::PointerButton::Middle)
    {
        camera.pan(response.drag_delta(), rect.aspect_ratio());
    }
    let pointer_on_viewport = ui
        .input(|input| input.pointer.hover_pos())
        .is_some_and(|pos| {
            rect.contains(pos)
                && ui.ctx().layer_id_at(pos) == Some(ui.layer_id())
                && !view.occluders.iter().any(|r| r.contains(pos))
        });
    if response.hovered() && pointer_on_viewport {
        let scroll = ui.input(|input| input.smooth_scroll_delta.y);
        if scroll.abs() > 0.1 {
            camera.zoom(scroll);
        }
    }
    if response.double_clicked() {
        frame_active(camera, view.cad_scene, view.mesh, view.cad_view_mode);
    }
    if view.spin_z && !outcome.orbiting {
        let dt = ui.input(|i| i.stable_dt).clamp(0.001, 0.05);
        camera.yaw += dt * 0.55;
        ui.ctx().request_repaint();
    }

    // Selección 3D por consulta espacial sobre caras y fibras visibles (respetando cortes).
    if let Some(scene) = view.cad_scene {
        if response.hovered()
            && !response.dragged()
            && let Some(pointer) = ui.input(|input| input.pointer.hover_pos())
            && rect.contains(pointer)
        {
            let (origin, dir) = camera.pick_ray(rect, pointer);
            let hits = scene.pick_ray(
                origin,
                dir,
                view.cad_view_mode,
                visibility,
                &view.clip_plane,
                view.show_fibers,
                fiber_tol,
            );
            outcome.hovered_entity = hits.first().map(|h| h.entity);
        }
        if response.clicked_by(egui::PointerButton::Primary)
            && let Some(pointer) = response.interact_pointer_pos()
            && rect.contains(pointer)
        {
            let alt = ui.input(|input| input.modifiers.alt);
            let (origin, dir) = camera.pick_ray(rect, pointer);
            let hits = scene.pick_ray(
                origin,
                dir,
                view.cad_view_mode,
                visibility,
                &view.clip_plane,
                view.show_fibers,
                fiber_tol,
            );
            if hits.is_empty() {
                outcome.cleared_selection = true;
            } else if alt {
                // Alt / Opción recorre las capas solapadas (corona -> fibra -> cara del álabe).
                let next = view
                    .selected_entity
                    .and_then(|cur| hits.iter().position(|h| h.entity == cur))
                    .map_or(0, |idx| (idx + 1) % hits.len());
                outcome.clicked_entity = Some(hits[next].entity);
                outcome.set_orbit_pivot = Some(hits[next].point);
            } else {
                outcome.clicked_entity = Some(hits[0].entity);
                outcome.set_orbit_pivot = Some(hits[0].point);
            }
        }
    }

    let effective_hover = outcome.hovered_entity.or(view.hovered_entity);
    let (selected_group_id, selected_fiber_id) =
        resolve_highlight(view.cad_scene, view.selected_entity);
    let (hovered_group_id, hovered_fiber_id) = resolve_highlight(view.cad_scene, effective_hover);

    if view.grid {
        let aspect = rect.width().max(1.0) / rect.height().max(1.0);
        let eye = camera.eye();
        let view_proj = camera.view_proj(aspect);
        let ppp = ui.ctx().pixels_per_point();
        let viewport_px = [
            (rect.width() * ppp).round().max(1.0) as u32,
            (rect.height() * ppp).round().max(1.0) as u32,
        ];
        let callback = renderer::SceneCallback {
            view_proj: view_proj.to_cols_array_2d(),
            camera: eye.to_array(),
            mesh: if view.cad_scene.is_some() {
                None
            } else {
                view.mesh.cloned()
            },
            cad_scene: view.cad_scene.cloned(),
            cad_view_mode: view.cad_view_mode,
            visibility: visibility.clone(),
            clip_plane: view.clip_plane,
            shading: view.shading,
            passage_envelope: view.passage_envelope,
            shroud_opacity: view.shroud_opacity,
            show_fibers: view.show_fibers,
            show_meridian: view.show_meridian,
            show_isocurves: view.show_isocurves,
            show_span_profiles: view.show_span_profiles,
            show_triangulation: view.show_triangulation,
            show_grid: view.show_grid,
            edge_width: view.edge_width,
            selected_group_id,
            hovered_group_id,
            selected_fiber_id,
            hovered_fiber_id,
            viewport: [rect.width(), rect.height()],
            viewport_px,
            gpu_uploads: view.gpu_uploads,
            edge_guides: view.edge_guides,
            blade_only: view.blade_only,
        };
        ui.painter()
            .add(egui_wgpu::Callback::new_paint_callback(rect, callback));

        let painter = ui.painter_at(rect);
        let project = |point: Vec3| {
            let clip = view_proj * point.extend(1.0);
            (clip.w > 0.0 && (0.0..=clip.w).contains(&clip.z)).then(|| {
                let ndc = clip.truncate() / clip.w;
                rect.center() + vec2(ndc.x * rect.width(), -ndc.y * rect.height()) * 0.5
            })
        };

        // Puntos de construcción de la rama Meridiano.
        if let Some(scene) = view.cad_scene
            && visibility.shows_meridian(MeridianItem::ControlPoints, view.show_meridian)
        {
            let r = view.point_size.clamp(2.0, 9.0);
            let col = egui::Color32::from_rgb(255, 232, 118);
            for &pt in &scene.meridian_points {
                let v = Vec3::from_array(pt);
                if !view.clip_plane.keeps_point(v, scene.bounds) {
                    continue;
                }
                if let Some(screen) = project(v) {
                    painter.circle_filled(screen, r + 1.0, egui::Color32::from_black_alpha(180));
                    painter.circle_filled(screen, r, col);
                }
            }
        }

        // Plano visual de corte cuando está activado.
        if let Some(scene) = view.cad_scene
            && view.clip_plane.enabled
            && view.clip_plane.show_plane
        {
            let corners = view.clip_plane.visual_quad(scene.bounds);
            let pts: Vec<egui::Pos2> = corners.iter().filter_map(|&p| project(p)).collect();
            if pts.len() == 4 {
                painter.add(egui::Shape::convex_polygon(
                    pts.clone(),
                    egui::Color32::from_rgba_unmultiplied(245, 198, 76, 26),
                    egui::Stroke::new(
                        1.4,
                        egui::Color32::from_rgba_unmultiplied(255, 214, 96, 175),
                    ),
                ));
            }
        }

        // Caja envolvente con cotas (D₂ y altura axial Z).
        if let Some(scene) = view.cad_scene
            && view.show_bbox
        {
            draw_bounding_box(&painter, scene.bounds, &project);
        }

        // Marcador temporal del pivote de órbita sobre el punto clicado.
        if let Some((pivot, stamp)) = active_pivot {
            let age = stamp.elapsed().as_secs_f32();
            if age < 0.95 {
                let fade = (1.0 - age / 0.95).clamp(0.0, 1.0);
                if let Some(pos) = project(pivot) {
                    let a = (fade * 220.0) as u8;
                    let col = egui::Color32::from_rgba_unmultiplied(92, 224, 214, a);
                    painter.circle_stroke(pos, 7.0, egui::Stroke::new(1.5, col));
                    painter.circle_filled(pos, 2.2, col);
                    painter.line_segment(
                        [pos - vec2(10.0, 0.0), pos + vec2(10.0, 0.0)],
                        egui::Stroke::new(1.0, col),
                    );
                    painter.line_segment(
                        [pos - vec2(0.0, 10.0), pos + vec2(0.0, 10.0)],
                        egui::Stroke::new(1.0, col),
                    );
                }
                ui.ctx().request_repaint();
            }
        }

        if let Some(fiber) = view.fiber {
            let to_world = |p: Vec3| view.mesh.map_or(p, |m| m.to_canonical_z(p));
            for pair in fiber.points.windows(2) {
                if let (Some(a), Some(b)) = (project(to_world(pair[0])), project(to_world(pair[1])))
                {
                    painter.line_segment([a, b], egui::Stroke::new(4.5, egui::Color32::BLACK));
                    painter.line_segment([a, b], egui::Stroke::new(2.5, fiber.color));
                }
            }
            if let Some(point) = fiber.station.and_then(|index| fiber.points.get(index))
                && let Some(position) = project(to_world(*point))
            {
                painter.circle_filled(position, 5.5, egui::Color32::BLACK);
                painter.circle_filled(position, 3.5, fiber.color);
            }
        }
        if view.show_axes {
            draw_coordinate_axes(ui, &painter, view.cad_scene, view.mesh, &project);
        }
    }

    if view.overlays {
        selection_bar(
            ui,
            rect,
            view.cad_scene,
            view.cad_view_mode,
            view.shroud_opacity < 0.99,
            view.show_fibers,
            view.selected_entity,
            effective_hover,
            view.cad_building,
            &mut outcome,
        );
        navigation_bar(
            ui,
            rect,
            camera,
            view.cad_scene,
            view.mesh,
            view.cad_view_mode,
            view.clip_plane.enabled || view.clip_panel_open,
            view.visual_panel_open,
            view.show_fibers,
            view.shroud_opacity < 0.99,
            view.show_perf,
            &mut outcome,
        );
        if view.empty {
            empty_state(ui, rect);
        }
    }
    outcome
}

/// Tríada de ejes cartesianos compacta en el origen (0, 0, 0) con flechas y etiquetas X, Y, Z.
fn draw_coordinate_axes(
    ui: &egui::Ui,
    painter: &egui::Painter,
    cad_scene: Option<&Arc<CadScene>>,
    mesh: Option<&Arc<ImpellerMesh>>,
    project: &impl Fn(Vec3) -> Option<egui::Pos2>,
) {
    let len = if let Some(scene) = cad_scene {
        (scene.radius * 0.22).clamp(18.0, 55.0)
    } else if let Some(mesh) = mesh {
        (mesh.radius * 0.22).clamp(18.0, 55.0)
    } else {
        40.0
    };
    let Some(origin) = project(Vec3::ZERO) else {
        return;
    };
    let t = tokens::of(ui.ctx());
    let axes = [
        ("X", Vec3::X * len, t.axis_x),
        ("Y", Vec3::Y * len, t.axis_y),
        ("Z", Vec3::Z * len, t.axis_z),
    ];
    for (label, end_w, color) in axes {
        let Some(end) = project(end_w) else {
            continue;
        };
        let delta = end - origin;
        let dlen = delta.length();
        if dlen < 4.0 {
            continue;
        }
        let dir = delta / dlen;
        let perp = vec2(-dir.y, dir.x);
        let arrow_len = 6.5_f32.min(dlen * 0.35);
        let arrow_half_w = 2.6;
        let base = end - dir * arrow_len;
        painter.line_segment([origin, base], egui::Stroke::new(1.4, color));
        painter.add(egui::Shape::convex_polygon(
            vec![end, base + perp * arrow_half_w, base - perp * arrow_half_w],
            color,
            egui::Stroke::NONE,
        ));
        painter.text(
            end + dir * 8.0,
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(10.0),
            color,
        );
    }
    painter.circle_filled(origin, 2.0, t.text_weak);
}

fn draw_bounding_box(
    painter: &egui::Painter,
    bounds: [Vec3; 2],
    project: &impl Fn(Vec3) -> Option<egui::Pos2>,
) {
    let [lo, hi] = bounds;
    let corners = [
        Vec3::new(lo.x, lo.y, lo.z),
        Vec3::new(hi.x, lo.y, lo.z),
        Vec3::new(hi.x, hi.y, lo.z),
        Vec3::new(lo.x, hi.y, lo.z),
        Vec3::new(lo.x, lo.y, hi.z),
        Vec3::new(hi.x, lo.y, hi.z),
        Vec3::new(hi.x, hi.y, hi.z),
        Vec3::new(lo.x, hi.y, hi.z),
    ];
    let stroke = egui::Stroke::new(
        1.0,
        egui::Color32::from_rgba_unmultiplied(150, 190, 215, 130),
    );
    let edges = [
        (0, 1),
        (1, 2),
        (2, 3),
        (3, 0),
        (4, 5),
        (5, 6),
        (6, 7),
        (7, 4),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
    ];
    for (a, b) in edges {
        if let (Some(pa), Some(pb)) = (project(corners[a]), project(corners[b])) {
            painter.line_segment([pa, pb], stroke);
        }
    }
    let label_col = if painter.ctx().theme() == egui::Theme::Dark {
        egui::Color32::from_rgb(198, 224, 240)
    } else {
        egui::Color32::from_rgb(24, 48, 68)
    };
    let dx = hi.x - lo.x;
    let dz = hi.z - lo.z;
    if let Some(pos) = project(Vec3::new((lo.x + hi.x) * 0.5, hi.y, lo.z)) {
        painter.text(
            pos + vec2(0.0, -8.0),
            Align2::CENTER_BOTTOM,
            format!("Ø {:.2} mm", dx),
            FontId::proportional(9.5),
            label_col,
        );
    }
    if let Some(pos) = project(Vec3::new(hi.x, hi.y, (lo.z + hi.z) * 0.5)) {
        painter.text(
            pos + vec2(8.0, 0.0),
            Align2::LEFT_CENTER,
            format!("ΔZ {:.2} mm", dz),
            FontId::proportional(9.5),
            label_col,
        );
    }
}

fn resolve_highlight(cad_scene: Option<&Arc<CadScene>>, entity: Option<SceneEntity>) -> (u32, u32) {
    let (Some(scene), Some(entity)) = (cad_scene, entity) else {
        return (NO_GROUP, NO_GROUP);
    };
    match entity {
        SceneEntity::Face(group) => (scene.group_id(group), NO_GROUP),
        SceneEntity::Fiber { blade, kind } => (NO_GROUP, scene.fiber_id(blade, kind)),
    }
}

fn frame_active(
    camera: &mut Camera,
    cad_scene: Option<&Arc<CadScene>>,
    mesh: Option<&Arc<ImpellerMesh>>,
    mode: CadViewMode,
) {
    if let Some(scene) = cad_scene {
        match mode {
            CadViewMode::IsolatedBlade(index) => {
                if let Some((center, radius)) = scene.blade_bounds(index) {
                    camera.frame(center, radius);
                    return;
                }
            }
            CadViewMode::SinglePassage(index) => {
                if let Some((center, radius)) = scene.passage_bounds(index) {
                    camera.frame(center, radius);
                    return;
                }
            }
            CadViewMode::FullImpeller => {}
        }
        camera.frame(scene.center, scene.radius);
    } else if let Some(mesh) = mesh {
        camera.frame(mesh.center, mesh.radius);
    } else {
        camera.fit();
    }
}

pub(crate) fn gizmo(
    ui: &mut egui::Ui,
    view: Rect,
    camera: &mut Camera,
    cad_scene: Option<&Arc<CadScene>>,
    mesh: Option<&Arc<ImpellerMesh>>,
) {
    orientation_gizmo(ui, view, camera, cad_scene, mesh);
}

fn background(ui: &egui::Ui, rect: Rect) {
    let (top, bottom) = if ui.ctx().theme() == egui::Theme::Dark {
        (
            egui::Color32::from_rgb(30, 36, 44),
            egui::Color32::from_rgb(14, 18, 23),
        )
    } else {
        (
            egui::Color32::from_rgb(245, 247, 250),
            egui::Color32::from_rgb(225, 231, 238),
        )
    };
    let bands = 40;
    for index in 0..bands {
        let f = index as f32 / bands as f32;
        let mix = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * f) as u8;
        let color = egui::Color32::from_rgb(
            mix(top.r(), bottom.r()),
            mix(top.g(), bottom.g()),
            mix(top.b(), bottom.b()),
        );
        let band = Rect::from_min_max(
            pos2(rect.left(), rect.top() + rect.height() * f),
            pos2(
                rect.right(),
                rect.top() + rect.height() * ((index + 1) as f32 / bands as f32),
            ),
        );
        ui.painter().rect_filled(band, 0.0, color);
    }
}

#[allow(clippy::too_many_arguments)]
fn selection_bar(
    ui: &mut egui::Ui,
    view: Rect,
    cad_scene: Option<&Arc<CadScene>>,
    mode: CadViewMode,
    shroud_transparent: bool,
    show_fibers: bool,
    selected: Option<SceneEntity>,
    hovered: Option<SceneEntity>,
    cad_building: bool,
    outcome: &mut ViewportOutcome,
) {
    let t = tokens::of(ui.ctx());
    let width = 620.0_f32.min((view.width() - 220.0).max(280.0));
    let rect = Rect::from_min_size(
        pos2(view.center().x - width / 2.0, view.top() + 10.0),
        vec2(width, 28.0),
    );
    kit::widgets::floating(ui, rect, |ui| {
        if cad_building {
            ui.label(RichText::new("Actualizando CAD…").size(9.5).color(t.accent));
            ui.separator();
        }
        let target_blade = selected
            .and_then(SceneEntity::blade_index)
            .unwrap_or(match mode {
                CadViewMode::IsolatedBlade(idx) | CadViewMode::SinglePassage(idx) => idx,
                CadViewMode::FullImpeller => 1,
            });
        let has_cad = cad_scene.is_some_and(|s| s.cad_metrics().is_some());

        if ui
            .selectable_label(
                mode == CadViewMode::FullImpeller,
                RichText::new("Completo").size(9.5),
            )
            .clicked()
            && mode != CadViewMode::FullImpeller
        {
            outcome.set_view_mode = Some(CadViewMode::FullImpeller);
        }
        ui.add_enabled_ui(has_cad, |ui| {
            let in_passage = matches!(mode, CadViewMode::SinglePassage(_));
            if ui
                .selectable_label(in_passage, RichText::new("Un paso").size(9.5))
                .on_hover_text("Dos álabes vecinos y su sector de cubo y corona")
                .clicked()
            {
                outcome.set_view_mode = Some(if in_passage {
                    CadViewMode::FullImpeller
                } else {
                    CadViewMode::SinglePassage(target_blade)
                });
            }
            let isolated = matches!(mode, CadViewMode::IsolatedBlade(_));
            if ui
                .selectable_label(
                    isolated,
                    RichText::new(format!("Álabe {target_blade}")).size(9.5),
                )
                .clicked()
            {
                outcome.set_view_mode = Some(if isolated {
                    CadViewMode::FullImpeller
                } else {
                    CadViewMode::IsolatedBlade(target_blade)
                });
            }
            let preset_active = shroud_transparent && show_fibers;
            if ui
                .selectable_label(preset_active, RichText::new("Corona + fibras").size(9.5))
                .on_hover_text("Corona transparente (OIT) con fibras de construcción visibles")
                .clicked()
            {
                outcome.apply_transparent_preset = true;
            }
        });
        ui.separator();
        if let Some(entity) = selected {
            ui.label(
                RichText::new(entity.label())
                    .size(9.5)
                    .strong()
                    .color(t.accent),
            );
        } else if let Some(entity) = hovered {
            ui.label(RichText::new(entity.label()).size(9.5).color(t.text));
        } else {
            ui.label(
                RichText::new("Clic selecciona · Alt cicla tras corona")
                    .size(9.0)
                    .color(t.text_weak),
            );
        }
    });
}

fn orientation_gizmo(
    ui: &mut egui::Ui,
    view: Rect,
    camera: &mut Camera,
    cad_scene: Option<&Arc<CadScene>>,
    mesh: Option<&Arc<ImpellerMesh>>,
) {
    let t = tokens::of(ui.ctx());
    let radius = 50.0;
    let center = pos2(view.right() - 68.0, view.top() + 64.0);
    let disc = Rect::from_center_size(center, vec2(radius * 2.0, radius * 2.0));
    kit::widgets::shadow(ui, disc, radius);
    let painter = ui.painter();
    painter.circle_filled(center, radius, t.panel.gamma_multiply(0.96));
    painter.circle_stroke(center, radius, egui::Stroke::new(1.0, t.border));
    painter.circle_stroke(
        center,
        radius - 7.0,
        egui::Stroke::new(
            1.0,
            egui::Color32::from_rgba_unmultiplied(t.border.r(), t.border.g(), t.border.b(), 160),
        ),
    );

    let (forward, _, _) = camera.view_basis();
    let specs = [
        ("X", t.axis_x, glam::Vec3::X, 0.0, 0.0),
        ("Y", t.axis_y, glam::Vec3::Y, 90.0_f32.to_radians(), 0.0),
        (
            "Z",
            t.axis_z,
            glam::Vec3::Z,
            camera.yaw,
            88.5_f32.to_radians(),
        ),
    ];
    let mut axes: Vec<AxisDraw> = specs
        .into_iter()
        .map(|(label, color, axis, yaw, pitch)| {
            let flat = camera.axis_on_screen(axis);
            AxisDraw {
                label,
                color,
                yaw,
                pitch,
                flat,
                depth: axis.dot(forward),
            }
        })
        .collect();
    axes.sort_by(|a, b| a.depth.total_cmp(&b.depth));

    let reach = 30.0;
    let mut snap = None;
    for axis in &axes {
        let length = axis.flat.length();
        if length < 0.18 {
            let near = axis.depth > 0.0;
            let ring = if near { 7.5 } else { 4.2 };
            painter.circle_stroke(center, ring, egui::Stroke::new(1.7, axis.color));
            if near {
                painter.circle_filled(center, 3.4, axis.color);
            }
            let label_at = center + vec2(0.0, if near { -16.0 } else { 16.0 });
            painter.text(
                label_at,
                Align2::CENTER_CENTER,
                axis.label,
                FontId::proportional(10.0),
                axis.color,
            );
            let hit = Rect::from_center_size(center, vec2(18.0, 18.0));
            if ui
                .interact(
                    hit,
                    ui.scope_id().with(("hmflow_axis", axis.label)),
                    Sense::click(),
                )
                .clicked()
            {
                snap = Some((axis.yaw, axis.pitch));
            }
            continue;
        }
        let dir = axis.flat / length;
        let tip = center + axis.flat * reach;
        let tail = center - axis.flat * (reach * 0.42);
        let shaft = egui::Stroke::new(1.8, axis.color);
        let tail_color = egui::Color32::from_rgba_unmultiplied(
            axis.color.r(),
            axis.color.g(),
            axis.color.b(),
            120,
        );
        let tail_stroke = egui::Stroke::new(1.15, tail_color);
        if axis.depth > 0.0 {
            painter.line_segment([center, tail], tail_stroke);
            painter.line_segment([center, tip], shaft);
        } else {
            painter.line_segment([center, tip], shaft);
            painter.line_segment([center, tail], tail_stroke);
        }
        painter.circle_filled(tip, 5.4, axis.color);
        painter.circle_stroke(
            tip,
            5.4,
            egui::Stroke::new(1.0, egui::Color32::from_black_alpha(70)),
        );
        painter.text(
            tip + dir * 12.0,
            Align2::CENTER_CENTER,
            axis.label,
            FontId::proportional(10.0),
            axis.color,
        );
        let hit = Rect::from_center_size(tip, vec2(18.0, 18.0));
        if ui
            .interact(
                hit,
                ui.scope_id().with(("hmflow_axis", axis.label)),
                Sense::click(),
            )
            .clicked()
        {
            snap = Some((axis.yaw, axis.pitch));
        }
    }
    painter.circle_filled(center, 2.3, t.text_weak);

    let home = center + vec2(0.0, radius - 15.0);
    let home_rect = Rect::from_center_size(home, vec2(18.0, 16.0));
    let home_hit = ui.interact(
        home_rect,
        ui.scope_id().with("hmflow_gizmo_home"),
        Sense::click(),
    );
    let home_color = if home_hit.hovered() { t.accent } else { t.text };
    home_mark(painter, home, home_color);
    if let Some((yaw, pitch)) = snap {
        camera.yaw = yaw;
        camera.pitch = pitch;
    }
    if home_hit.clicked() {
        frame_active(camera, cad_scene, mesh, CadViewMode::FullImpeller);
    }
}

struct AxisDraw {
    label: &'static str,
    color: egui::Color32,
    yaw: f32,
    pitch: f32,
    flat: egui::Vec2,
    depth: f32,
}

fn home_mark(painter: &egui::Painter, center: egui::Pos2, color: egui::Color32) {
    let stroke = egui::Stroke::new(1.35, color);
    let body = Rect::from_center_size(center + vec2(0.0, 1.6), vec2(8.0, 5.6));
    painter.rect_stroke(body, 0.8, stroke, egui::StrokeKind::Middle);
    painter.add(egui::epaint::PathShape::closed_line(
        vec![
            egui::pos2(body.left() - 1.3, body.top() + 0.4),
            egui::pos2(center.x, body.top() - 5.2),
            egui::pos2(body.right() + 1.3, body.top() + 0.4),
        ],
        egui::epaint::PathStroke::new(1.35, color),
    ));
}

#[allow(clippy::too_many_arguments)]
fn navigation_bar(
    ui: &mut egui::Ui,
    view: Rect,
    camera: &mut Camera,
    cad_scene: Option<&Arc<CadScene>>,
    mesh: Option<&Arc<ImpellerMesh>>,
    mode: CadViewMode,
    clip_active: bool,
    visual_open: bool,
    show_fibers: bool,
    shroud_transparent: bool,
    show_perf: bool,
    outcome: &mut ViewportOutcome,
) {
    let width = 660.0_f32.min((view.width() - 40.0).max(320.0));
    let rect = Rect::from_min_size(
        pos2(view.center().x - width / 2.0, view.bottom() - 42.0),
        vec2(width, 30.0),
    );
    kit::widgets::floating(ui, rect, |ui| {
        if kit::widgets::icon_button(ui, regular::CORNERS_OUT, "Encuadrar").clicked() {
            frame_active(camera, cad_scene, mesh, mode);
        }
        if ui
            .button(RichText::new("Iso").size(9.0))
            .on_hover_text("Vista isométrica")
            .clicked()
        {
            camera.view_iso();
        }
        if ui
            .button(RichText::new("Ojo Z").size(9.0))
            .on_hover_text("Vista axial a lo largo del eje Z (boca de succión)")
            .clicked()
        {
            camera.view_axial();
        }
        if ui
            .button(RichText::new("Merid.").size(9.0))
            .on_hover_text("Vista meridional perpendicular al eje Z")
            .clicked()
        {
            camera.view_meridional();
        }
        if ui
            .button(RichText::new("Planta").size(9.0))
            .on_hover_text("Vista en planta del impulsor (plano XY)")
            .clicked()
        {
            camera.view_plan();
        }
        ui.separator();
        if ui
            .selectable_label(
                camera.projection == camera::Projection::Orthographic,
                RichText::new(camera.projection.label()).size(9.0),
            )
            .on_hover_text("Alternar proyección perspectiva / ortográfica")
            .clicked()
        {
            camera.projection = camera.projection.toggle();
        }
        if ui
            .selectable_label(clip_active, RichText::new("Corte").size(9.0))
            .on_hover_text("Plano de corte interactivo (X, Y, Z, Libre) e inversión de lado")
            .clicked()
        {
            outcome.toggle_clip_panel = true;
        }
        if ui
            .selectable_label(visual_open, RichText::new("Vista").size(9.0))
            .on_hover_text("Sombreado, isocurvas, triangulación, calidad de pantalla y ayudas")
            .clicked()
        {
            outcome.toggle_visual_panel = true;
        }
        if ui
            .selectable_label(show_fibers, RichText::new("Fibras").size(9.0))
            .on_hover_text("Mostrar u ocultar fibras de construcción")
            .clicked()
        {
            outcome.toggle_fibers = true;
        }
        if ui
            .selectable_label(shroud_transparent, RichText::new("Corona").size(9.0))
            .on_hover_text("Alternar corona transparente (OIT)")
            .clicked()
        {
            outcome.toggle_shroud_transparent = true;
        }
        if ui
            .selectable_label(show_perf, RichText::new("Perf").size(9.0))
            .on_hover_text("Mostrar tiempos p95 de órbita, árbol y cargas GPU")
            .clicked()
        {
            outcome.toggle_perf = true;
        }
    });
}

fn empty_state(ui: &mut egui::Ui, view: Rect) {
    let t = tokens::of(ui.ctx());
    let center = view.center() + vec2(0.0, 10.0);
    ui.painter().text(
        center - vec2(0.0, 12.0),
        Align2::CENTER_CENTER,
        "Sin geometría",
        FontId::proportional(19.0),
        t.text,
    );
    ui.painter().text(
        center + vec2(0.0, 16.0),
        Align2::CENTER_CENTER,
        "Crea un proyecto o abre uno para empezar.",
        FontId::proportional(10.5),
        t.text_weak,
    );
    ui.painter().text(
        center + vec2(0.0, 42.0),
        Align2::CENTER_CENTER,
        "Usa «Nuevo proyecto» o abre un archivo.",
        FontId::proportional(9.0),
        t.text_weak,
    );
}
