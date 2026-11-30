//! Widgets base de HMFlow.

use eframe::egui;
use egui::epaint::Shadow;
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontFamily, FontId, Response, RichText, Stroke, StrokeKind};

use super::{glyphs, tokens};

pub(crate) fn shadow(ui: &egui::Ui, rect: egui::Rect, radius: f32) {
    let shadow = Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(95),
    };
    ui.painter().add(shadow.as_shape(rect, radius));
}

#[derive(Clone, Default)]
struct Occluders(Vec<egui::Rect>);

fn occluders_id() -> egui::Id {
    egui::Id::unique("hmflow_viewport_occluders")
}

pub(crate) fn begin_viewport_frame(ctx: &egui::Context) -> Vec<egui::Rect> {
    let prev = ctx
        .data(|d| d.get_temp::<Occluders>(occluders_id()))
        .map(|o| o.0)
        .unwrap_or_default();
    ctx.data_mut(|d| d.insert_temp(occluders_id(), Occluders::default()));
    prev
}

pub(crate) fn register_occluder(ctx: &egui::Context, rect: egui::Rect) {
    ctx.data_mut(|d| {
        let mut list = d.get_temp::<Occluders>(occluders_id()).unwrap_or_default();
        list.0.push(rect);
        d.insert_temp(occluders_id(), list);
    });
}

pub(crate) fn card(ui: &mut egui::Ui, rect: egui::Rect, add: impl FnOnce(&mut egui::Ui)) {
    register_occluder(ui.ctx(), rect);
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
    register_occluder(ui.ctx(), rect);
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

pub(crate) fn ribbon_button(
    ui: &mut egui::Ui,
    label: &str,
    mark: glyphs::Mark,
    enabled: bool,
    selected: bool,
) -> Response {
    let t = tokens::of(ui.ctx());
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let label_color = if enabled { t.text } else { t.text_weak };
    let title =
        ui.painter()
            .layout_no_wrap(label.to_owned(), FontId::proportional(9.0), label_color);
    let width = (title.size().x + 12.0).max(66.0);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 48.0), sense);
    if selected || (enabled && (response.hovered() || response.has_focus())) {
        ui.painter()
            .rect_filled(rect, 7.0, t.accent.gamma_multiply(0.16));
    }
    let icon = egui::Rect::from_center_size(
        egui::pos2(rect.center().x, rect.top() + 16.0),
        egui::vec2(24.0, 24.0),
    );
    let glyph = if !enabled {
        t.text_weak
    } else if mark.copper(label) {
        t.copper
    } else {
        t.text
    };
    glyphs::paint(ui.painter(), icon, mark, glyph);
    let center = egui::pos2(rect.center().x, rect.bottom() - 7.0);
    ui.painter()
        .galley(center - title.size() * 0.5, title, label_color);
    response.widget_info(|| {
        if matches!(label, "Rejilla" | "Ajuste · 1 mm" | "En corte") {
            egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, selected, label)
        } else {
            egui::WidgetInfo::labeled(egui::Role::Button, enabled, label)
        }
    });
    response
}
