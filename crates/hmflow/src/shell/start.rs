//! Pantalla de inicio: guía de flujo de diseño, plantillas hidráulicas y proyectos recientes.

use std::sync::{Arc, OnceLock};

use eframe::egui;
use egui::{Color32, FontFamily, FontId, RichText, Sense, Stroke, pos2, vec2};

use crate::app::App;
use crate::design::DesignPoint;
use crate::kit::{tokens, widgets};

struct SamplePreview {
    meridian_walls: [Vec<[f64; 2]>; 2],
    meridian_edges: Vec<Vec<[f64; 2]>>,
    plan_d1: Vec<[f64; 2]>,
    plan_d2: Vec<[f64; 2]>,
    plan_blades: Vec<Vec<[f64; 2]>>,
    nq: f64,
}

fn sample_previews() -> &'static [Option<SamplePreview>] {
    static PREVIEWS: OnceLock<Vec<Option<SamplePreview>>> = OnceLock::new();
    PREVIEWS.get_or_init(|| {
        crate::design::SAMPLES
            .iter()
            .map(|(_, _, point)| build_sample_preview(*point))
            .collect()
    })
}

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
    let safe = egui::Rect::from_min_max(
        pos2(view.left() + 16.0, view.top() + 8.0),
        pos2(view.right() - 16.0, view.bottom() - 8.0),
    );
    let width = (safe.width() - 32.0).clamp(680.0, 980.0);
    let height = (safe.height() - 24.0).clamp(380.0, 560.0);
    let rect = egui::Rect::from_center_size(safe.center(), vec2(width, height));

    widgets::card(ui, rect, |ui| {
        egui::ScrollArea::vertical()
            .id_salt("hmflow_start_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(4.0);
                header_bar(app, ui, &t);
                ui.add_space(12.0);
                workflow_strip(ui, &t);
                ui.add_space(14.0);

                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Plantillas hidráulicas")
                            .size(12.5)
                            .family(FontFamily::Name(Arc::from("InterSemiBold")))
                            .color(t.text),
                    );
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(
                            "Un clic genera el rodete completo para inspeccionar el meridiano, editar álabes o exportar STEP.",
                        )
                        .size(10.5)
                        .color(t.text_weak),
                    );
                });
                ui.add_space(8.0);

                let colors = [t.accent, t.copper, t.axis_z, t.ok, t.accent];
                let samples = crate::design::SAMPLES;
                let previews = sample_previews();
                let available = ui.available_width();
                let columns = if available >= 800.0 {
                    5
                } else if available >= 540.0 {
                    3
                } else {
                    2
                };
                let gap = 10.0;
                let card_width = (available - gap * (columns - 1) as f32) / columns as f32;
                for (chunk_index, chunk) in samples.chunks(columns).enumerate() {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for (index, (title, _detail, point)) in chunk.iter().enumerate() {
                            let sample_idx = chunk_index * columns + index;
                            let color = colors[sample_idx % colors.len()];
                            let preview = previews.get(sample_idx).and_then(|p| p.as_ref());
                            sample_card(app, ui, card_width, title, color, *point, preview);
                        }
                    });
                    ui.add_space(gap);
                }

                ui.add_space(2.0);
                ui.separator();
                ui.add_space(8.0);
                recents_bar(app, ui, &t);
            });
    });
}

fn header_bar(app: &mut App, ui: &mut egui::Ui, t: &tokens::Tokens) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(
                RichText::new("ESPACIO DE DISEÑO · BOMBAS CENTRÍFUGAS Y MIXTAS")
                    .size(9.5)
                    .family(FontFamily::Name(Arc::from("InterSemiBold")))
                    .color(t.accent),
            );
            ui.add_space(2.0);
            ui.label(
                RichText::new("Nuevo estudio hidráulico")
                    .size(21.0)
                    .family(FontFamily::Name(Arc::from("InterSemiBold")))
                    .color(t.text),
            );
            ui.label(
                RichText::new("Del punto de operación al sólido CAD listo para fabricación.")
                    .size(11.0)
                    .color(t.text_weak),
            );
        });

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if ui
                .add(
                    egui::Button::new(
                        RichText::new("+  Nuevo proyecto")
                            .size(12.0)
                            .strong()
                            .color(Color32::WHITE),
                    )
                    .fill(t.accent)
                    .corner_radius(6.0)
                    .min_size(vec2(146.0, 34.0)),
                )
                .on_hover_text("Define caudal Q, altura H, velocidad n y fluido (IAPWS)")
                .clicked()
            {
                app.state.open_new_project();
            }
            if ui
                .add(
                    egui::Button::new(RichText::new("Abrir .hmf…").size(11.5).color(t.text))
                        .fill(t.panel_alt)
                        .stroke(Stroke::new(1.0, t.border))
                        .corner_radius(6.0)
                        .min_size(vec2(108.0, 34.0)),
                )
                .on_hover_text("Abrir un proyecto guardado (.hmf)")
                .clicked()
            {
                app.command("Abrir…");
            }
            if let Some(first) = crate::design::SAMPLES.first().copied() {
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("Ejemplo rápido")
                                .size(11.5)
                                .color(t.accent),
                        )
                        .fill(t.accent.gamma_multiply(0.10))
                        .stroke(Stroke::new(1.0, t.accent.gamma_multiply(0.35)))
                        .corner_radius(6.0)
                        .min_size(vec2(118.0, 34.0)),
                    )
                    .on_hover_text("Carga Bomba 120/45 inmediatamente")
                    .clicked()
                {
                    app.load_sample(first.2);
                }
            }
        });
    });
}

fn workflow_strip(ui: &mut egui::Ui, t: &tokens::Tokens) {
    let steps = [
        ("1", "Punto y fluido", "Q, H, n, NPSHa · IAPWS"),
        ("2", "Meridiano", "D1, D2, b2 · fibras"),
        ("3", "Álabe moderno", "β(x), espesor · 2D/3D"),
        ("4", "Voluta y CAD", "Discos, empalmes · STEP"),
    ];
    let avail = ui.available_width();
    let bar_h = 46.0;
    let (rect, _) = ui.allocate_exact_size(vec2(avail, bar_h), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 8.0, t.panel_alt);
    painter.rect_stroke(rect, 8.0, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);

    let col_w = rect.width() / steps.len() as f32;
    for (idx, (num, title, sub)) in steps.iter().enumerate() {
        let cell = egui::Rect::from_min_size(
            pos2(rect.left() + idx as f32 * col_w, rect.top()),
            vec2(col_w, bar_h),
        );
        let badge = egui::Rect::from_center_size(
            pos2(cell.left() + 20.0, cell.center().y),
            vec2(20.0, 20.0),
        );
        painter.rect_filled(badge, 5.0, t.accent.gamma_multiply(0.14));
        painter.rect_stroke(
            badge,
            5.0,
            Stroke::new(1.0, t.accent.gamma_multiply(0.4)),
            egui::StrokeKind::Inside,
        );
        painter.text(
            badge.center(),
            egui::Align2::CENTER_CENTER,
            num,
            FontId::new(10.0, FontFamily::Name(Arc::from("InterSemiBold"))),
            t.accent,
        );
        painter.text(
            pos2(badge.right() + 8.0, cell.center().y - 6.5),
            egui::Align2::LEFT_CENTER,
            title,
            FontId::new(11.0, FontFamily::Name(Arc::from("InterSemiBold"))),
            t.text,
        );
        painter.text(
            pos2(badge.right() + 8.0, cell.center().y + 7.5),
            egui::Align2::LEFT_CENTER,
            sub,
            FontId::new(9.2, FontFamily::Proportional),
            t.text_weak,
        );

        if idx + 1 < steps.len() {
            let x = cell.right();
            painter.line_segment(
                [pos2(x, rect.top() + 10.0), pos2(x, rect.bottom() - 10.0)],
                Stroke::new(1.0, t.border),
            );
            painter.text(
                pos2(x, rect.center().y),
                egui::Align2::CENTER_CENTER,
                "›",
                FontId::new(13.0, FontFamily::Proportional),
                t.text_weak,
            );
        }
    }
}

fn recents_bar(app: &mut App, ui: &mut egui::Ui, t: &tokens::Tokens) {
    let visible_recents: Vec<_> = app
        .state
        .recents
        .iter()
        .filter(|path| {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default();
            path.exists() || (!name.starts_with("hmflow-state-") && !name.starts_with("hmflow-dirty-"))
        })
        .take(5)
        .cloned()
        .collect();

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
        ui.label(
            RichText::new("Recientes:")
                .size(10.5)
                .family(FontFamily::Name(Arc::from("InterSemiBold")))
                .color(t.text_weak),
        );
        if visible_recents.is_empty() {
            ui.label(
                RichText::new("Los proyectos que abras o guardes aparecerán aquí.")
                    .size(10.5)
                    .color(t.text_weak),
            );
            return;
        }
        for path in visible_recents {
            let exists = path.exists();
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("proyecto.hmf");
            let label = if exists {
                name.to_string()
            } else {
                format!("{name} (no encontrado)")
            };
            let btn = egui::Button::new(RichText::new(label).size(10.0).color(if exists {
                t.text
            } else {
                t.text_weak
            }))
            .fill(t.panel_alt)
            .stroke(Stroke::new(1.0, t.border))
            .corner_radius(5.0);
            if ui
                .add(btn)
                .on_hover_text(path.display().to_string())
                .clicked()
            {
                app.state.request_open_path(path);
            }
        }
    });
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
    app: &mut App,
    ui: &mut egui::Ui,
    width: f32,
    title: &str,
    color: Color32,
    point: DesignPoint,
    preview: Option<&SamplePreview>,
) {
    let t = tokens::of(ui.ctx());
    let height = 228.0;
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let hovered = response.hovered();
    ui.painter().rect(
        rect,
        9.0,
        if hovered { t.panel_alt } else { t.card },
        Stroke::new(if hovered { 1.4 } else { 1.0 }, if hovered { color } else { t.border }),
        egui::StrokeKind::Inside,
    );

    let nq = preview.map(|p| p.nq).unwrap_or_else(|| specific_speed_nq(point));
    let thumb = egui::Rect::from_min_size(rect.min + vec2(8.0, 8.0), vec2(width - 16.0, 94.0));
    thumbnail(ui, thumb, color, preview);

    let left = rect.left() + 11.0;
    ui.painter().text(
        pos2(left, rect.top() + 112.0),
        egui::Align2::LEFT_TOP,
        title,
        FontId::new(11.5, FontFamily::Name(Arc::from("InterSemiBold"))),
        t.text,
    );
    ui.painter().text(
        pos2(left, rect.top() + 128.0),
        egui::Align2::LEFT_TOP,
        format!("nq {:.0} · {}", nq, regime_label(nq)),
        FontId::new(9.5, FontFamily::Name(Arc::from("InterMedium"))),
        color,
    );

    let col2 = left + (width - 22.0) * 0.52;
    let row1 = rect.top() + 150.0;
    let row2 = rect.top() + 172.0;
    let specs = [
        (left, row1, "Q", format!("{:.0} m³/h", point.q_m3h)),
        (col2, row1, "H", format!("{:.0} m", point.h_m)),
        (left, row2, "n", format!("{:.0} rpm", point.n_rpm)),
        (col2, row2, "T", format!("{:.0} °C", point.temperature_c)),
    ];
    for (x, y, key, val) in specs {
        ui.painter().text(
            pos2(x, y),
            egui::Align2::LEFT_TOP,
            key,
            FontId::new(8.5, FontFamily::Proportional),
            t.text_weak,
        );
        ui.painter().text(
            pos2(x + 13.0, y - 0.5),
            egui::Align2::LEFT_TOP,
            val,
            FontId::new(9.5, FontFamily::Name(Arc::from("InterMedium"))),
            t.text,
        );
    }

    ui.painter().line_segment(
        [pos2(left, rect.bottom() - 28.0), pos2(rect.right() - 11.0, rect.bottom() - 28.0)],
        Stroke::new(1.0, t.border),
    );
    ui.painter().text(
        pos2(left, rect.bottom() - 15.0),
        egui::Align2::LEFT_CENTER,
        "Cargar plantilla →",
        FontId::new(9.5, FontFamily::Name(Arc::from("InterSemiBold"))),
        if hovered { color } else { t.text_weak },
    );

    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
    if response.clicked() {
        app.load_sample(point);
    }
}

fn thumbnail(
    ui: &egui::Ui,
    rect: egui::Rect,
    color: Color32,
    preview: Option<&SamplePreview>,
) {
    let t = tokens::of(ui.ctx());
    let painter = ui.painter();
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
        [pos2(split_x, rect.top() + 8.0), pos2(split_x, rect.bottom() - 8.0)],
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
    draw_meridian_preview(painter, mer_box, preview, color, ring_color);

    // Panel derecho: vista en planta real (D1, D2 y álabes)
    let plan_box = egui::Rect::from_min_max(
        pos2(split_x + 7.0, rect.top() + 8.0),
        pos2(rect.right() - 8.0, rect.bottom() - 8.0),
    );
    draw_plan_preview(painter, plan_box, preview, color, ring_color);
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
    for [x, y] in &preview.plan_d2 {
        max_abs = max_abs.max(x.abs()).max(y.abs());
    }
    let half = (box_rect.width().min(box_rect.height()) * 0.46) as f32;
    let scale = half / max_abs as f32;
    let c = box_rect.center();
    let map = |[x, y]: [f64; 2]| -> egui::Pos2 { pos2(c.x + x as f32 * scale, c.y - y as f32 * scale) };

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
