//! Widgets base de HMFlow.

use eframe::egui;
use egui::{Response, RichText, Stroke, StrokeKind};

use super::tokens;

pub(crate) fn card(ui: &mut egui::Ui, rect: egui::Rect, add: impl FnOnce(&mut egui::Ui)) {
    let t = tokens::of(ui.ctx());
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

pub(crate) fn section(ui: &mut egui::Ui, text: &str) {
    let t = tokens::of(ui.ctx());
    ui.label(
        RichText::new(text.to_uppercase())
            .size(8.5)
            .strong()
            .color(t.text_weak),
    );
}

pub(crate) fn bar_icon(ui: &mut egui::Ui, icon: &str, tip: &str) -> Response {
    let t = tokens::of(ui.ctx());
    let response = ui
        .add(egui::Button::new(RichText::new(icon).size(15.0).color(t.text_on_dark)).frame(false))
        .on_hover_text(tip);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
    response
}

pub(crate) fn icon_button(ui: &mut egui::Ui, icon: &str, tip: &str) -> Response {
    let response = ui
        .add(egui::Button::new(RichText::new(icon).size(14.0)).frame(false))
        .on_hover_text(tip);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
    response
}

pub(crate) fn ribbon_button(ui: &mut egui::Ui, icon: &str, label: &str, enabled: bool) -> Response {
    let text = RichText::new(format!("{icon}\n{label}")).size(9.5);
    let button = egui::Button::new(text)
        .min_size(egui::vec2(66.0, 46.0))
        .corner_radius(6.0);
    let response = ui.add_enabled(enabled, button);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    response
}
