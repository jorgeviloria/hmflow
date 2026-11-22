//! Pantalla de inicio sobre el visor: nuevo, abrir y ejemplos.

use std::sync::Arc;

use eframe::egui;
use egui::{Color32, FontFamily, FontId, RichText, Sense, Stroke, pos2, vec2};

use crate::app::App;
use crate::kit::{tokens, widgets};

pub(crate) fn show(app: &mut App, ui: &mut egui::Ui, view: egui::Rect) {
    let t = tokens::of(ui.ctx());
    let left = if app.state.browser_open { 292.0 } else { 16.0 };
    let safe = egui::Rect::from_min_max(
        pos2(view.left() + left, view.top() + 8.0),
        pos2(view.right() - 16.0, view.bottom() - 8.0),
    );
    let width = (safe.width() - 40.0).clamp(620.0, 880.0);
    let height = (safe.height() - 20.0).clamp(300.0, 472.0);
    let rect = egui::Rect::from_center_size(safe.center(), vec2(width, height));
    widgets::card(ui, rect, |ui| {
        egui::ScrollArea::vertical()
            .id_salt("hmflow_start_scroll")
            .show(ui, |ui| {
                ui.add_space(8.0);
                ui.label(
                    RichText::new("Empezar")
                        .size(25.0)
                        .family(FontFamily::Name(Arc::from("InterSemiBold")))
                        .color(t.text),
                );
                ui.label(
                    RichText::new(
                        "Abre un proyecto, un diseño de bomba o un ejemplo para empezar.",
                    )
                    .size(11.5)
                    .color(t.text_weak),
                );
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Nuevo proyecto")
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(t.accent)
                            .corner_radius(6.0)
                            .min_size(vec2(168.0, 34.0)),
                        )
                        .clicked()
                    {
                        app.state.open_new_project();
                    }
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Abrir…").size(11.0).color(t.text))
                                .fill(t.panel_alt)
                                .stroke(Stroke::new(1.0, t.border))
                                .corner_radius(6.0)
                                .min_size(vec2(130.0, 34.0)),
                        )
                        .clicked()
                    {
                        app.command("Abrir…");
                    }
                });
                ui.add_space(16.0);
                ui.separator();
                ui.add_space(12.0);
                ui.label(
                    RichText::new("Ejemplos")
                        .size(12.0)
                        .family(FontFamily::Name(Arc::from("InterSemiBold"))),
                );
                ui.label(
                    RichText::new("Un clic carga el punto de diseño y prepara la bomba.")
                        .size(9.5)
                        .color(t.text_weak),
                );
                ui.add_space(8.0);
                let colors = [t.accent, t.copper, t.axis_z, t.ok];
                let samples = crate::design::SAMPLES;
                let available = ui.available_width();
                let columns = if available >= 760.0 { 4 } else { 2 };
                let gap = 8.0;
                let card_width = (available - gap * (columns - 1) as f32) / columns as f32;
                for (chunk_index, chunk) in samples.chunks(columns).enumerate() {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for (index, (title, detail, point)) in chunk.iter().enumerate() {
                            let color = colors[(chunk_index * columns + index) % colors.len()];
                            sample_card(app, ui, card_width, title, detail, color, *point);
                        }
                    });
                    ui.add_space(gap);
                }
                ui.add_space(4.0);
                if app.state.recents.is_empty() {
                    ui.label(
                        RichText::new(
                            "Los proyectos recientes aparecen aquí al abrir o guardar uno.",
                        )
                        .size(9.0)
                        .color(t.text_weak),
                    );
                } else {
                    ui.label(
                        RichText::new("Recientes")
                            .size(12.0)
                            .family(FontFamily::Name(Arc::from("InterSemiBold"))),
                    );
                    ui.add_space(4.0);
                    let recents = app.state.recents.clone();
                    for path in recents.iter().take(6) {
                        let exists = path.exists();
                        let name = path
                            .file_name()
                            .and_then(|name| name.to_str())
                            .unwrap_or("proyecto.hmf");
                        let label = if exists {
                            name.to_string()
                        } else {
                            format!("{name} · no encontrado")
                        };
                        let response = ui.add(
                            egui::Button::new(RichText::new(label).size(10.0).color(if exists {
                                t.text
                            } else {
                                t.text_weak
                            }))
                            .frame(false),
                        );
                        if response.on_hover_text(path.display().to_string()).clicked() {
                            app.state.request_open_path(path.clone());
                        }
                    }
                }
            });
    });
}

fn sample_card(
    app: &mut App,
    ui: &mut egui::Ui,
    width: f32,
    title: &str,
    detail: &str,
    color: Color32,
    point: crate::design::DesignPoint,
) {
    let t = tokens::of(ui.ctx());
    let height = 202.0;
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let hovered = response.hovered();
    ui.painter().rect(
        rect,
        9.0,
        if hovered { t.panel_alt } else { t.card },
        Stroke::new(1.0, if hovered { color } else { t.border }),
        egui::StrokeKind::Inside,
    );
    let thumb = egui::Rect::from_min_size(rect.min + vec2(8.0, 8.0), vec2(width - 16.0, 92.0));
    thumbnail(ui, thumb, color);
    ui.painter().text(
        pos2(rect.left() + 10.0, rect.top() + 108.0),
        egui::Align2::LEFT_TOP,
        title,
        FontId::new(11.0, FontFamily::Name(Arc::from("InterSemiBold"))),
        t.text,
    );
    for (index, line) in detail.split(" · ").take(4).enumerate() {
        ui.painter().text(
            pos2(rect.left() + 10.0, rect.top() + 126.0 + index as f32 * 11.5),
            egui::Align2::LEFT_TOP,
            line,
            FontId::new(8.5, FontFamily::Proportional),
            t.text_weak,
        );
    }
    ui.painter().text(
        pos2(rect.left() + 10.0, rect.bottom() - 18.0),
        egui::Align2::LEFT_CENTER,
        "Cargar →",
        FontId::new(9.5, FontFamily::Name(Arc::from("InterMedium"))),
        if hovered { color } else { t.text_weak },
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
    if response.clicked() {
        app.load_sample(point);
    }
}

fn thumbnail(ui: &egui::Ui, rect: egui::Rect, color: Color32) {
    let painter = ui.painter();
    let top = Color32::from_rgb(24, 30, 37);
    let bottom = Color32::from_rgb(18, 23, 29);
    let bands = 12;
    for index in 0..bands {
        let t = index as f32 / bands as f32;
        let band = egui::Rect::from_min_max(
            pos2(rect.left(), rect.top() + rect.height() * t),
            pos2(
                rect.right(),
                rect.top() + rect.height() * (t + 1.0 / bands as f32),
            ),
        );
        let mix = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t) as u8;
        painter.rect_filled(
            band,
            0.0,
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
        Stroke::new(1.0, Color32::from_rgb(48, 58, 69)),
        egui::StrokeKind::Inside,
    );
    let center = rect.center() + vec2(0.0, 2.0);
    let radius = rect.height() * 0.33;
    let thin = Stroke::new(1.0, Color32::from_rgb(70, 82, 95));
    painter.circle_stroke(center, radius * 1.35, thin);
    painter.circle_stroke(center, radius, Stroke::new(1.4, color));
    painter.circle_filled(center, radius * 0.2, color.gamma_multiply(0.55));
    for index in 0..6 {
        let phase = index as f32 * std::f32::consts::TAU / 6.0;
        let points: Vec<egui::Pos2> = (0..14)
            .map(|step| {
                let f = step as f32 / 13.0;
                let r = radius * (0.28 + 0.62 * f);
                let angle = phase + 1.1 * f;
                center + vec2(angle.cos(), angle.sin()) * r
            })
            .collect();
        painter.add(egui::Shape::line(
            points,
            Stroke::new(1.0, color.gamma_multiply(0.75)),
        ));
    }
    let spiral: Vec<egui::Pos2> = (0..48)
        .map(|step| {
            let f = step as f32 / 47.0;
            let angle = f * std::f32::consts::TAU * 1.15;
            let r = radius * (1.05 + 0.34 * f);
            center + vec2(angle.cos(), angle.sin()) * r
        })
        .collect();
    painter.add(egui::Shape::line(
        spiral,
        Stroke::new(1.0, color.gamma_multiply(0.45)),
    ));
}
