//! Pantalla de inicio: guía de flujo de diseño, plantillas hidráulicas y proyectos recientes.

use std::sync::{Arc, OnceLock};

use eframe::egui;
use egui::{Color32, FontFamily, FontId, RichText, Sense, Stroke, pos2, vec2};

use crate::app::App;
use crate::design::DesignPoint;
use crate::kit::{tokens, widgets};

type Curve = Vec<[f64; 2]>;

struct SamplePreview {
    meridian_walls: [Vec<[f64; 2]>; 2],
    meridian_edges: Vec<Vec<[f64; 2]>>,
    plan_d1: Vec<[f64; 2]>,
    plan_d2: Vec<[f64; 2]>,
    plan_blades: Vec<Vec<[f64; 2]>>,
    nq: f64,
}

fn sample_previews() -> &'static [Option<SamplePreview>] {
    type StoredPreview = ([Curve; 2], Vec<Curve>, Curve, Curve, Vec<Curve>, f64);
    static PREVIEWS: OnceLock<Vec<Option<SamplePreview>>> = OnceLock::new();
    PREVIEWS.get_or_init(|| {
        let stored = serde_json::from_str::<Vec<Option<StoredPreview>>>(include_str!(
            "../../assets/start-previews.json"
        ))
        .expect("las miniaturas empaquetadas son JSON válido");
        stored
            .into_iter()
            .map(|preview| {
                preview.map(
                    |(meridian_walls, meridian_edges, plan_d1, plan_d2, plan_blades, nq)| {
                        SamplePreview {
                            meridian_walls,
                            meridian_edges,
                            plan_d1,
                            plan_d2,
                            plan_blades,
                            nq,
                        }
                    },
                )
            })
            .collect()
    })
}

#[cfg(test)]
fn build_sample_preview(point: DesignPoint) -> Option<SamplePreview> {
    let mut case = crate::project::case_from_point(&point).ok()?;
    if case.design.mean_line.is_none() {
        case.design.mean_line = Some(hm_design::MeanLineSetup::default());
    }
    let analysis = hm_engine::analyze(&case, hm_engine::CurvePoints::clamped(16)).ok()?;
    let meridian = analysis.meridian.ok()?;
    let geometry = analysis.geometry.ok()?;
    let plan = hm_design::plan::plan_model(&analysis.result, &geometry).ok()?;

    let mut walls = [Vec::new(), Vec::new()];
    let mut edges = Vec::new();
    for (idx, curve) in meridian.curves.iter().enumerate() {
        if idx == 0 {
            walls[0] = curve.points.clone();
        } else if idx == 1 {
            walls[1] = curve.points.clone();
        } else if curve.name == "Borde de ataque" || curve.name == "Borde de salida" {
            edges.push(curve.points.clone());
        }
    }

    let mut plan_d1 = Vec::new();
    let mut plan_d2 = Vec::new();
    let mut plan_blades = Vec::new();
    for curve in plan.curves {
        match curve.name.as_str() {
            "D1" => plan_d1 = curve.points,
            "D2" => plan_d2 = curve.points,
            "Lengua" => {}
            _ => plan_blades.push(curve.points),
        }
    }

    Some(SamplePreview {
        meridian_walls: walls,
        meridian_edges: edges,
        plan_d1,
        plan_d2,
        plan_blades,
        nq: analysis.result.nq,
    })
}

pub(crate) fn show(app: &mut App, ui: &mut egui::Ui, view: egui::Rect) {
    let t = tokens::of(ui.ctx());
    let width = (view.width() - 48.0).min(1100.0).max(1.0);
    let preferred_height = if app.state.recents.is_empty() && width >= 1030.0 {
        522.0
    } else {
        680.0
    };
    let compact = view.height() < 630.0;
    let margin_y = if compact { 24.0 } else { 48.0 };
    let height = (view.height() - margin_y).min(preferred_height).max(1.0);
    let rect = egui::Rect::from_center_size(view.center(), vec2(width, height));

    widgets::card(ui, rect, |ui| {
        egui::Frame::new().inner_margin(egui::Margin::same(10)).show(ui, |ui| {
        egui::ScrollArea::vertical()
            .id_salt("hmflow_start_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                header_bar(app, ui, t);
                ui.add_space(if compact { 12.0 } else { 18.0 });
                recents(app, ui, t, compact);
                ui.heading("Plantillas hidráulicas");
                ui.label(RichText::new("Abre un ejemplo editable con el punto de operación y el rodete calculados.").size(12.0).color(t.text_weak));
                ui.add_space(8.0);
                templates(app, ui, t, compact);
                ui.add_space(8.0);
                if ui
                    .add(egui::Link::new(RichText::new("Guía del primer estudio").size(12.0).underline()))
                    .clicked()
                {
                    app.start_guide_open = true;
                }
            });
        });
    });
}

fn header_bar(app: &mut App, ui: &mut egui::Ui, t: &tokens::Tokens) {
    let (new_shortcut, open_shortcut) = if cfg!(target_os = "macos") {
        ("⌘N", "⌘O")
    } else {
        ("Ctrl+N", "Ctrl+O")
    };
    ui.label(RichText::new("Proyectos").size(27.0).strong().color(t.text));
    ui.label(
        RichText::new("Diseña rodetes y exporta geometría STEP.")
            .size(13.0)
            .color(t.text_weak),
    );
    ui.add_space(9.0);
    ui.horizontal_wrapped(|ui| {
        if ui
            .add(
                egui::Button::new(
                    RichText::new("Nuevo proyecto")
                        .size(14.0)
                        .strong()
                        .color(t.on_accent),
                )
                .shortcut_text(RichText::new(new_shortcut).color(t.on_accent))
                .fill(t.accent)
                .corner_radius(6.0)
                .min_size(vec2(176.0, 36.0)),
            )
            .clicked()
        {
            app.state.open_new_project();
        }
        if open_project_button(ui, t, open_shortcut).clicked() {
            app.command("Abrir…");
        }
    });
}

fn open_project_button(ui: &mut egui::Ui, t: &tokens::Tokens, shortcut: &str) -> egui::Response {
    ui.scope(|ui| {
        let visuals = &mut ui.visuals_mut().widgets;
        // Keep the frame layout identical across pointer and keyboard states.
        visuals.inactive.bg_stroke = Stroke::new(1.0, t.border);
        visuals.hovered.bg_stroke = Stroke::new(1.0, t.accent);
        visuals.active.bg_stroke = visuals.hovered.bg_stroke;
        ui.add(
            egui::Button::new(RichText::new("Abrir proyecto…").size(14.0).color(t.text))
                .shortcut_text(shortcut)
                .fill(t.panel_alt)
                .corner_radius(6.0)
                .min_size(vec2(176.0, 36.0)),
        )
    })
    .inner
}

fn recents(app: &mut App, ui: &mut egui::Ui, t: &tokens::Tokens, compact: bool) {
    let visible: Vec<_> = app
        .state
        .recents
        .iter()
        .filter(|path| {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default();
            app.state.recent_available(path) != Some(false)
                || !(name.starts_with("hmflow-state-") || name.starts_with("hmflow-dirty-"))
        })
        .take(5)
        .cloned()
        .collect();
    if visible.is_empty() {
        return;
    }

    ui.heading("Proyectos recientes");
    ui.add_space(4.0);
    for path in visible {
        ui.push_id(&path, |ui| {
            let missing = app.state.recent_available(&path) == Some(false);
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy())
                .unwrap_or_default();
            let folder = path.parent().map_or_else(String::new, |parent| {
                if let Some(folder) = parent.file_name()
                    && let Some(container) = parent.parent().and_then(std::path::Path::file_name)
                {
                    format!(
                        "…/{}",
                        std::path::Path::new(container).join(folder).display()
                    )
                } else {
                    parent.display().to_string()
                }
            });
            egui::Frame::new()
                .fill(t.panel)
                .stroke(Stroke::new(1.0, t.border))
                .corner_radius(6.0)
                .inner_margin(egui::Margin::symmetric(9, 3))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let label = if missing {
                            format!("{name} · No encontrado")
                        } else {
                            name.to_string()
                        };
                        let title_width = (ui.available_width() * 0.35).clamp(145.0, 280.0);
                        let button = egui::Button::new(RichText::new(label).size(13.0).strong())
                            .truncate()
                            .frame(false)
                            .right_text("")
                            .min_size(vec2(title_width, 25.0));
                        if ui
                            .add_enabled(!missing, button)
                            .on_hover_text(path.display().to_string())
                            .on_disabled_hover_text("Usa Localizar… para encontrar el archivo")
                            .clicked()
                        {
                            app.state.request_open_path(path.clone());
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.menu_button("⋯", |ui| {
                                if ui.button("Quitar de recientes").clicked() {
                                    app.state.remove_recent(&path);
                                    ui.close();
                                }
                            })
                            .response
                            .on_hover_text("Opciones del proyecto reciente");
                            if missing && ui.button("Localizar…").clicked() {
                                app.state.request_locate(path.clone());
                            }
                            ui.add_sized(
                                [ui.available_width(), 24.0],
                                egui::Label::new(
                                    RichText::new(folder).size(12.0).color(t.text_weak),
                                )
                                .truncate()
                                .halign(egui::Align::Min),
                            )
                            .on_hover_text(path.display().to_string());
                        });
                    });
                });
        });
    }
    ui.add_space(if compact { 12.0 } else { 18.0 });
}

fn templates(app: &mut App, ui: &mut egui::Ui, t: &tokens::Tokens, compact: bool) {
    let colors = [t.accent, t.copper, t.axis_z, t.ok, t.accent];
    let samples = crate::design::SAMPLES;
    let previews = sample_previews();
    let available = ui.available_width();
    let columns = if available >= 980.0 {
        5
    } else if available >= 600.0 {
        3
    } else if available >= 400.0 {
        2
    } else {
        1
    };
    let gap = 10.0;
    let thumb_height = if compact { 64.0 } else { 94.0 };
    let card_width = (available - gap * (columns - 1) as f32) / columns as f32;
    for (row, chunk) in samples.chunks(columns).enumerate() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (column, sample) in chunk.iter().enumerate() {
                let index = row * columns + column;
                let preview = previews.get(index).and_then(Option::as_ref);
                if sample_card(
                    ui,
                    card_width,
                    *sample,
                    colors[index % colors.len()],
                    preview,
                    index == 0,
                    thumb_height,
                ) {
                    app.state.request_sample(index);
                }
            }
        });
        ui.add_space(gap);
    }
}

fn specific_speed_nq(point: DesignPoint) -> f64 {
    let q_m3s = (point.q_m3h / 3600.0).max(1e-6);
    let h = point.h_m.max(0.1);
    point.n_rpm * q_m3s.sqrt() / h.powf(0.75)
}

fn regime_label(nq: f64) -> &'static str {
    if nq < 22.0 {
        "Alta carga"
    } else if nq < 38.0 {
        "Radial"
    } else if nq < 60.0 {
        "Radial rápido"
    } else {
        "Mixto / Semiaxial"
    }
}

fn sample_card(
    ui: &mut egui::Ui,
    width: f32,
    sample: (&str, &str, DesignPoint),
    color: Color32,
    preview: Option<&SamplePreview>,
    recommended: bool,
    thumb_height: f32,
) -> bool {
    let t = tokens::of(ui.ctx());
    let (title, detail, point) = sample;
    let height = thumb_height + 137.0;
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let highlighted = response.hovered() || response.has_focus();
    ui.painter().rect(
        rect,
        9.0,
        if highlighted { t.panel_alt } else { t.card },
        Stroke::new(
            if highlighted { 1.4 } else { 1.0 },
            if highlighted { color } else { t.border },
        ),
        egui::StrokeKind::Inside,
    );

    let nq = preview
        .map(|p| p.nq)
        .unwrap_or_else(|| specific_speed_nq(point));
    let thumb =
        egui::Rect::from_min_size(rect.min + vec2(8.0, 8.0), vec2(width - 16.0, thumb_height));
    thumbnail(ui, thumb, color, preview);

    let left = rect.left() + 11.0;
    ui.painter().text(
        pos2(left, thumb.bottom() + 10.0),
        egui::Align2::LEFT_TOP,
        title,
        FontId::new(14.0, FontFamily::Name(Arc::from("InterSemiBold"))),
        t.text,
    );
    ui.painter().text(
        pos2(left, thumb.bottom() + 31.0),
        egui::Align2::LEFT_TOP,
        format!("nq {:.0} · {}", nq, regime_label(nq)),
        FontId::new(12.0, FontFamily::Name(Arc::from("InterMedium"))),
        color,
    );

    let col2 = left + (width - 22.0) * 0.52;
    let row1 = thumb.bottom() + 52.0;
    let row2 = thumb.bottom() + 73.0;
    let flow = point.q_m3h.to_string().replace('.', ",");
    let specs = [
        (left, row1, "Q", format!("{flow} m³/h")),
        (col2, row1, "H", format!("{:.0} m", point.h_m)),
        (left, row2, "n", format!("{:.0} rpm", point.n_rpm)),
        (
            col2,
            row2,
            if point.blade_count.is_some() {
                "Z"
            } else {
                "T"
            },
            point.blade_count.map_or_else(
                || format!("{:.0} °C", point.temperature_c),
                |n| format!("{n} álabes"),
            ),
        ),
    ];
    for (x, y, key, val) in specs {
        ui.painter().text(
            pos2(x, y),
            egui::Align2::LEFT_TOP,
            key,
            FontId::new(11.0, FontFamily::Proportional),
            t.text_weak,
        );
        ui.painter().text(
            pos2(x + 15.0, y - 0.5),
            egui::Align2::LEFT_TOP,
            val,
            FontId::new(9.5, FontFamily::Name(Arc::from("InterMedium"))),
            t.text,
        );
    }

    ui.painter().line_segment(
        [
            pos2(left, rect.bottom() - 28.0),
            pos2(rect.right() - 11.0, rect.bottom() - 28.0),
        ],
        Stroke::new(1.0, t.border),
    );
    ui.painter().text(
        pos2(left, rect.bottom() - 15.0),
        egui::Align2::LEFT_CENTER,
        if recommended {
            "Ejemplo recomendado →"
        } else {
            "Cargar plantilla →"
        },
        FontId::new(12.0, FontFamily::Name(Arc::from("InterSemiBold"))),
        if highlighted { color } else { t.text_weak },
    );

    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
    response
        .on_hover_text(format!(
            "{detail}\nQ: caudal · H: altura · n: velocidad · T: temperatura · Z: álabes"
        ))
        .clicked()
}

fn thumbnail(ui: &egui::Ui, rect: egui::Rect, color: Color32, preview: Option<&SamplePreview>) {
    let t = tokens::of(ui.ctx());
    let painter = ui.painter().with_clip_rect(rect);
    let dark = ui.visuals().dark_mode;
    let top = if dark {
        Color32::from_rgb(24, 30, 37)
    } else {
        t.viewport
    };
    let bottom = if dark {
        Color32::from_rgb(18, 23, 29)
    } else {
        t.panel_alt
    };

    let steps = 8;
    for i in 0..steps {
        let f0 = i as f32 / steps as f32;
        let f1 = (i + 1) as f32 / steps as f32;
        let mix = |a: u8, b: u8| -> u8 { ((a as f32) * (1.0 - f0) + (b as f32) * f0) as u8 };
        let band = egui::Rect::from_min_max(
            pos2(rect.left(), rect.top() + rect.height() * f0),
            pos2(rect.right(), rect.top() + rect.height() * f1 + 0.5),
        );
        painter.rect_filled(
            band,
            if i == 0 || i + 1 == steps { 6.0 } else { 0.0 },
            Color32::from_rgb(
                mix(top.r(), bottom.r()),
                mix(top.g(), bottom.g()),
                mix(top.b(), bottom.b()),
            ),
        );
    }
    painter.rect_stroke(
        rect,
        6.0,
        Stroke::new(1.0, t.border),
        egui::StrokeKind::Inside,
    );

    let split_x = rect.left() + rect.width() * 0.44;
    let ring_color = if dark {
        Color32::from_rgb(66, 78, 92)
    } else {
        t.text_weak.gamma_multiply(0.45)
    };
    painter.line_segment(
        [
            pos2(split_x, rect.top() + 8.0),
            pos2(split_x, rect.bottom() - 8.0),
        ],
        Stroke::new(1.0, ring_color.gamma_multiply(0.55)),
    );

    let Some(preview) = preview else {
        return;
    };

    // Panel izquierdo: corte meridional real calculado por hm-design
    let mer_box = egui::Rect::from_min_max(
        pos2(rect.left() + 8.0, rect.top() + 8.0),
        pos2(split_x - 7.0, rect.bottom() - 8.0),
    );
    draw_meridian_preview(&painter, mer_box, preview, color, ring_color);

    // Panel derecho: vista en planta real (D1, D2 y álabes)
    let plan_box = egui::Rect::from_min_max(
        pos2(split_x + 7.0, rect.top() + 8.0),
        pos2(rect.right() - 8.0, rect.bottom() - 8.0),
    );
    draw_plan_preview(&painter, plan_box, preview, color, ring_color);
}

fn draw_meridian_preview(
    painter: &egui::Painter,
    box_rect: egui::Rect,
    preview: &SamplePreview,
    color: Color32,
    axis_color: Color32,
) {
    let mut min_z = f64::INFINITY;
    let mut max_z = f64::NEG_INFINITY;
    let mut max_r = 1e-6_f64;
    for wall in &preview.meridian_walls {
        for [z, r] in wall {
            min_z = min_z.min(*z);
            max_z = max_z.max(*z);
            max_r = max_r.max(*r);
        }
    }
    if !min_z.is_finite() || !max_z.is_finite() {
        return;
    }
    let span_z = (max_z - min_z).max(1e-6) as f32;
    let span_r = max_r.max(1e-6) as f32;
    let scale = (box_rect.width() / span_z).min(box_rect.height() / span_r) * 0.92;
    let draw_w = span_z * scale;
    let draw_h = span_r * scale;
    let ox = box_rect.center().x - draw_w * 0.5;
    let oy = box_rect.center().y + draw_h * 0.5;
    let map = |[z, r]: [f64; 2]| -> egui::Pos2 {
        pos2(ox + (z - min_z) as f32 * scale, oy - r as f32 * scale)
    };

    // Línea de eje (r = 0)
    painter.line_segment(
        [pos2(box_rect.left(), oy), pos2(box_rect.right(), oy)],
        Stroke::new(1.0, axis_color.gamma_multiply(0.75)),
    );

    // Relleno suave del canal entre corona y cubo mediante tira de triángulos
    let n_fill = preview.meridian_walls[0]
        .len()
        .min(preview.meridian_walls[1].len());
    if n_fill >= 2 {
        let fill_color = color.gamma_multiply(0.14);
        let mut mesh = egui::Mesh::default();
        for i in 0..n_fill {
            mesh.colored_vertex(map(preview.meridian_walls[0][i]), fill_color);
            mesh.colored_vertex(map(preview.meridian_walls[1][i]), fill_color);
        }
        for i in 0..(n_fill - 1) as u32 {
            let a = i * 2;
            mesh.add_triangle(a, a + 1, a + 2);
            mesh.add_triangle(a + 1, a + 3, a + 2);
        }
        painter.add(egui::Shape::mesh(mesh));
    }

    // Bordes de ataque y salida
    for edge in &preview.meridian_edges {
        if edge.len() >= 2 {
            let pts: Vec<egui::Pos2> = edge.iter().copied().map(map).collect();
            painter.add(egui::Shape::line(
                pts,
                Stroke::new(1.1, color.gamma_multiply(0.7)),
            ));
        }
    }

    // Paredes corona y cubo
    for wall in &preview.meridian_walls {
        if wall.len() >= 2 {
            let pts: Vec<egui::Pos2> = wall.iter().copied().map(map).collect();
            painter.add(egui::Shape::line(pts, Stroke::new(1.6, color)));
        }
    }
}

fn draw_plan_preview(
    painter: &egui::Painter,
    box_rect: egui::Rect,
    preview: &SamplePreview,
    color: Color32,
    ring_color: Color32,
) {
    let mut max_abs = 1e-6_f64;
    for [x, y] in preview
        .plan_d1
        .iter()
        .chain(&preview.plan_d2)
        .chain(preview.plan_blades.iter().flatten())
    {
        max_abs = max_abs.max(x.abs()).max(y.abs());
    }
    let half = (box_rect.width().min(box_rect.height()) * 0.46) as f32;
    let scale = half / max_abs as f32;
    let c = box_rect.center();
    let map =
        |[x, y]: [f64; 2]| -> egui::Pos2 { pos2(c.x + x as f32 * scale, c.y - y as f32 * scale) };

    if preview.plan_d2.len() >= 3 {
        let pts: Vec<egui::Pos2> = preview.plan_d2.iter().copied().map(map).collect();
        painter.add(egui::Shape::closed_line(pts, Stroke::new(1.2, ring_color)));
    }
    if preview.plan_d1.len() >= 3 {
        let pts: Vec<egui::Pos2> = preview.plan_d1.iter().copied().map(map).collect();
        painter.add(egui::Shape::closed_line(
            pts,
            Stroke::new(1.0, ring_color.gamma_multiply(0.75)),
        ));
    }
    for blade in &preview.plan_blades {
        if blade.len() >= 2 {
            let pts: Vec<egui::Pos2> = blade.iter().copied().map(map).collect();
            painter.add(egui::Shape::line(pts, Stroke::new(1.5, color)));
        }
    }
    painter.circle_filled(c, half * 0.16, color.gamma_multiply(0.35));
}

#[cfg(test)]
#[test]
fn open_project_button_keeps_its_painted_bounds_on_hover() {
    use egui::{Event, RawInput, Shape};

    let ctx = egui::Context::default();
    let draw = |events| {
        let mut button = None;
        let mut output = ctx.run_ui(
            RawInput {
                events,
                ..Default::default()
            },
            |ui| {
                let t = tokens::of(ui.ctx());
                button = Some(open_project_button(ui, t, "⌘O"));
            },
        );
        output.textures_delta.clear();
        let fill = tokens::of(&ctx).panel_alt;
        let painted = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                Shape::Rect(rect) if rect.fill == fill => Some((rect.rect, rect.stroke.color)),
                _ => None,
            })
            .expect("el botón debe pintar su fondo");
        let label_position = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                Shape::Text(text) if text.galley.text() == "Abrir proyecto…" => Some(text.pos),
                _ => None,
            })
            .expect("el botón debe pintar su etiqueta");
        (button.unwrap(), painted, label_position)
    };

    let (idle, (idle_paint, _), idle_label) = draw(Vec::new());
    draw(vec![Event::PointerMoved(idle.rect.center())]);
    let (hover, (hover_paint, hover_border), hover_label) = draw(Vec::new());
    assert!(hover.hovered(), "el cursor debe estar sobre el botón");
    assert_eq!(hover.rect, idle.rect);
    assert_eq!(hover_paint, idle_paint);
    assert_eq!(hover_label, idle_label);
    assert_eq!(hover_border, tokens::of(&ctx).accent);
}

#[cfg(test)]
mod preview_assets {
    use super::*;

    fn generated() -> Vec<serde_json::Value> {
        fn compact(curve: &[[f64; 2]]) -> Curve {
            const LIMIT: usize = 48;
            let steps = curve.len().min(LIMIT).saturating_sub(1);
            (0..curve.len().min(LIMIT))
                .map(|i| {
                    let point = curve[i * (curve.len() - 1) / steps.max(1)];
                    point.map(|v| (v * 1e4).round() / 1e4)
                })
                .collect()
        }
        crate::design::SAMPLES
            .iter()
            .map(|(_, _, point)| {
                let p = build_sample_preview(*point).expect("la plantilla debe calcular");
                serde_json::json!([
                    p.meridian_walls.map(|c| compact(&c)),
                    p.meridian_edges
                        .iter()
                        .map(|c| compact(c))
                        .collect::<Vec<_>>(),
                    compact(&p.plan_d1),
                    compact(&p.plan_d2),
                    p.plan_blades.iter().map(|c| compact(c)).collect::<Vec<_>>(),
                    (p.nq * 1e4).round() / 1e4
                ])
            })
            .collect()
    }

    #[test]
    fn packaged_previews_match_the_engine() {
        let stored: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../../assets/start-previews.json")).unwrap();
        assert_eq!(
            stored,
            generated(),
            "regenera las miniaturas con regenerate_start_previews"
        );
    }

    // cargo test --manifest-path crates/hmflow/Cargo.toml regenerate_start_previews -- --ignored
    #[test]
    #[ignore = "regenera el recurso empaquetado"]
    fn regenerate_start_previews() {
        let rows: Vec<_> = generated().iter().map(ToString::to_string).collect();
        std::fs::write(
            concat!(env!("CARGO_MANIFEST_DIR"), "/assets/start-previews.json"),
            format!("[\n{}\n]\n", rows.join(",\n")),
        )
        .unwrap();
    }
}
