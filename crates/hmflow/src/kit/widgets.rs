//! Widgets base de HMFlow.

use eframe::egui;
use egui::epaint::Shadow;
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontFamily, FontId, Response, RichText, Stroke, StrokeKind};

use super::tokens;

pub(crate) fn shadow(ui: &egui::Ui, rect: egui::Rect, radius: f32) {
    let shadow = Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(95),
    };
    ui.painter().add(shadow.as_shape(rect, radius));
}

pub(crate) fn card(ui: &mut egui::Ui, rect: egui::Rect, add: impl FnOnce(&mut egui::Ui)) {
    let t = tokens::of(ui.ctx());
    shadow(ui, rect, tokens::RADIUS);
    ui.painter().rect(
        rect,
        tokens::RADIUS,
        t.card,
        Stroke::new(1.0, t.border),
        StrokeKind::Inside,
    );
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink(tokens::GAP))
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    child.set_clip_rect(rect);
    add(&mut child);
}

pub(crate) fn floating(ui: &mut egui::Ui, rect: egui::Rect, add: impl FnOnce(&mut egui::Ui)) {
    let t = tokens::of(ui.ctx());
    shadow(ui, rect, 8.0);
    ui.painter().rect(
        rect,
        8.0,
        t.panel,
        Stroke::new(1.0, t.border),
        StrokeKind::Inside,
    );
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink(4.0))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    child.set_clip_rect(rect);
    add(&mut child);
}

pub(crate) fn bar_icon(ui: &mut egui::Ui, icon: &str, tip: &str) -> Response {
    let t = tokens::of(ui.ctx());
    let response = ui
        .add(
            egui::Button::new(
                RichText::new(icon)
                    .size(15.0)
                    .family(FontFamily::Name(std::sync::Arc::from("phosphor")))
                    .color(t.text_on_dark),
            )
            .frame(false),
        )
        .on_hover_text(tip);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
    response
}

pub(crate) fn phosphor_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(std::sync::Arc::from("phosphor")))
}

pub(crate) fn icon_text(icon: &str, text: &str, size: f32, color: Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.append(
        icon,
        0.0,
        TextFormat {
            font_id: phosphor_font(size + 2.0),
            color,
            ..Default::default()
        },
    );
    job.append(
        "   ",
        0.0,
        TextFormat {
            font_id: FontId::new(size, FontFamily::Proportional),
            color,
            ..Default::default()
        },
    );
    job.append(
        text,
        0.0,
        TextFormat {
            font_id: FontId::new(size, FontFamily::Proportional),
            color,
            ..Default::default()
        },
    );
    job
}

pub(crate) fn icon_button(ui: &mut egui::Ui, icon: &str, tip: &str) -> Response {
    let response = ui
        .add(
            egui::Button::new(
                RichText::new(icon)
                    .size(14.0)
                    .family(FontFamily::Name(std::sync::Arc::from("phosphor"))),
            )
            .frame(false),
        )
        .on_hover_text(tip);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
    response
}

pub(crate) fn ribbon_button(ui: &mut egui::Ui, icon: &str, label: &str, enabled: bool) -> Response {
    let mut job = LayoutJob {
        halign: egui::Align::Center,
        ..Default::default()
    };
    job.append(
        icon,
        0.0,
        TextFormat {
            font_id: phosphor_font(16.0),
            color: ui.visuals().text_color(),
            ..Default::default()
        },
    );
    job.append(
        "\n",
        0.0,
        TextFormat {
            font_id: FontId::new(6.0, FontFamily::Proportional),
            ..Default::default()
        },
    );
    job.append(
        label,
        0.0,
        TextFormat {
            font_id: FontId::new(9.5, FontFamily::Proportional),
            color: ui.visuals().text_color(),
            ..Default::default()
        },
    );
    let button = egui::Button::new(job)
        .min_size(egui::vec2(64.0, 48.0))
        .corner_radius(6.0);
    let response = ui.add_enabled(enabled, button);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    response
}
