//! Tokens y widgets de la interfaz «Craft» de HMFlow.
//!
//! Nada de aquí conoce el motor: son colores, tarjetas, botones y marcas.
//! La identidad es Meridian (acero, cobre y azul petróleo); la estructura
//! sigue la familia Craft, pero los activos visuales son propios.

use eframe::egui;
use egui::{Color32, Response, RichText, Stroke, StrokeKind};

use crate::steps::Health;
use crate::theme;

/// Fondo de la barra de aplicación: oscuro también en tema claro, como el
/// chrome de las aplicaciones de escritorio.
pub(crate) fn app_bar_bg(ctx: &egui::Context) -> Color32 {
    match ctx.theme() {
        egui::Theme::Dark => Color32::from_rgb(13, 17, 21),
        egui::Theme::Light => Color32::from_rgb(28, 34, 40),
    }
}

/// Fondo del visor: un papel técnico, no el fondo de la ventana.
pub(crate) fn viewport_bg(ctx: &egui::Context) -> Color32 {
    let p = theme::palette(ctx);
    match ctx.theme() {
        egui::Theme::Dark => p.paper,
        egui::Theme::Light => Color32::from_rgb(249, 250, 251),
    }
}

/// Una tarjeta flotante con borde y esquinas redondeadas.
pub(crate) fn card(ui: &mut egui::Ui, rect: egui::Rect, add: impl FnOnce(&mut egui::Ui)) {
    let p = theme::palette(ui.ctx());
    ui.painter().rect(
        rect,
        10.0,
        p.paper,
        Stroke::new(1.0, p.grid),
        StrokeKind::Inside,
    );
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink(10.0))
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    child.set_clip_rect(rect);
    add(&mut child);
}

/// Una barra flotante pequeña (selección, navegación).
pub(crate) fn floating(ui: &mut egui::Ui, rect: egui::Rect, add: impl FnOnce(&mut egui::Ui)) {
    let p = theme::palette(ui.ctx());
    ui.painter().rect(
        rect,
        8.0,
        p.paper,
        Stroke::new(1.0, p.grid),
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

/// Botón de icono para la barra de aplicación oscura.
pub(crate) fn bar_icon(ui: &mut egui::Ui, icon: &str, tip: &str) -> Response {
    ui.add(
        egui::Button::new(
            RichText::new(icon)
                .size(15.0)
                .color(Color32::from_gray(215)),
        )
        .frame(false),
    )
    .on_hover_text(tip)
}

/// Botón de icono normal, para tarjetas y barras claras.
pub(crate) fn icon_button(ui: &mut egui::Ui, icon: &str, tip: &str) -> Response {
    let response = ui
        .add(egui::Button::new(RichText::new(icon).size(14.0)).frame(false))
        .on_hover_text(tip);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
    response
}

/// Botón de ribbon: icono encima, etiqueta debajo.
pub(crate) fn ribbon_button(ui: &mut egui::Ui, icon: &str, label: &str, enabled: bool) -> Response {
    let text = RichText::new(format!("{icon}\n{label}")).size(10.0);
    let button = egui::Button::new(text)
        .min_size(egui::vec2(58.0, 42.0))
        .corner_radius(6.0);
    let response = ui.add_enabled(enabled, button);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    response
}

/// Icono y color de una marca de progreso.
pub(crate) fn mark(ctx: &egui::Context, health: Health) -> (&'static str, Color32) {
    let p = theme::palette(ctx);
    match health {
        Health::NoData => ("•", p.text_weak),
        Health::Ok => (crate::icons::OK, p.ok),
        Health::Warning => (crate::icons::WARNING, p.warn),
        Health::Error => (crate::icons::ERROR, p.error),
    }
}

/// Una píldora de estado.
pub(crate) fn pill(ui: &mut egui::Ui, text: &str, color: Color32) {
    egui::Frame::new()
        .fill(color.gamma_multiply(0.14))
        .corner_radius(8.0)
        .inner_margin(egui::Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(9.5).color(color));
        });
}

/// Claro → oscuro → sistema.
pub(crate) fn toggle_theme(ctx: &egui::Context) {
    let next = match ctx.theme() {
        egui::Theme::Dark => egui::ThemePreference::Light,
        egui::Theme::Light => egui::ThemePreference::Dark,
    };
    ctx.set_theme(next);
}

/// Dibuja una rejilla técnica suave en el visor.
pub(crate) fn grid(ui: &egui::Ui, rect: egui::Rect) {
    let p = theme::palette(ui.ctx());
    let stroke = Stroke::new(1.0, p.grid.gamma_multiply(0.55));
    let step = 40.0;
    let mut x = rect.left();
    while x < rect.right() {
        ui.painter().line_segment(
            [egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
            stroke,
        );
        x += step;
    }
    let mut y = rect.top();
    while y < rect.bottom() {
        ui.painter().line_segment(
            [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
            stroke,
        );
        y += step;
    }
}
