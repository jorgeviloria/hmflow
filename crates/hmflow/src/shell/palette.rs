//! Buscador de comandos. Cada entrada abre un modal o una acción del visor.

use eframe::egui;
use egui::{Color32, FontFamily, RichText, Stroke, vec2};

use crate::app::App;
use crate::kit::tokens;

struct Entry {
    label: &'static str,
    hint: &'static str,
    command: &'static str,
}

const ENTRIES: &[Entry] = &[
    Entry {
        label: "Nuevo proyecto",
        hint: "Formulario del punto sobre el visor vacío",
        command: "Nuevo",
    },
    Entry {
        label: "Punto de diseño",
        hint: "Caudal, altura, velocidad y NPSHa",
        command: "Punto",
    },
    Entry {
        label: "Fluido",
        hint: "Temperatura del agua, en el mismo punto",
        command: "Fluido",
    },
    Entry {
        label: "Rodete",
        hint: "Fijar álabes y β2; las superficies se regeneran",
        command: "Álabes",
    },
    Entry {
        label: "Editar meridiano",
        hint: "Cubo y borde de ataque, con vista previa",
        command: "Editar meridiano",
    },
    Entry {
        label: "Editar álabe",
        hint: "β por fibra, tramo plano, metal y abscisa",
        command: "Editar álabe",
    },
    Entry {
        label: "Material del rodete",
        hint: "Espesor, agujero y resalte",
        command: "Material",
    },
    Entry {
        label: "Exportar rodete a STEP",
        hint: "Sólido mecanizado a D₂",
        command: "Exportar STEP…",
    },
    Entry {
        label: "Curvas",
        hint: "H(Q), η(Q), NPSHr(Q) y P(Q) del proyecto",
        command: "Curvas",
    },
    Entry {
        label: "Resultados",
        hint: "Cifras, voluta calculada y avisos",
        command: "Resultados",
    },
    Entry {
        label: "Diagnósticos",
        hint: "Todos los avisos, con código y severidad",
        command: "Diagnósticos",
    },
    Entry {
        label: "Informe",
        hint: "Vista previa y exportación JSON",
        command: "Informe",
    },
    Entry {
        label: "Geometría 2D",
        hint: "Meridiano y planta exactos, con exportación CSV",
        command: "Geometría 2D",
    },
    Entry {
        label: "Resumen",
        hint: "Hidráulica, rodete, mecánica y voluta",
        command: "Resumen",
    },
    Entry {
        label: "Generar diseño",
        hint: "Recalcula con lo que haya en el formulario",
        command: "Generar",
    },
    Entry {
        label: "Recalcular",
        hint: "Pone al día los parámetros automáticos",
        command: "Recalcular",
    },
    Entry {
        label: "Reseleccionar",
        hint: "Rehace ψ, φ, β2, Z y el ojo",
        command: "Reseleccionar",
    },
    Entry {
        label: "Abrir proyecto",
        hint: "Carga un archivo .hmf",
        command: "Abrir…",
    },
    Entry {
        label: "Guardar",
        hint: "Escribe el proyecto en disco",
        command: "Guardar",
    },
    Entry {
        label: "Inicio",
        hint: "Vuelve a los ejemplos y recientes",
        command: "Inicio",
    },
];

pub(crate) fn show(app: &mut App, ctx: &egui::Context) {
    if !app.state.palette_open {
        return;
    }
    let t = tokens::of(ctx);
    let mut chosen: Option<&'static str> = None;
    let query = app.state.palette_query.to_lowercase();
    let visible: Vec<usize> = ENTRIES
        .iter()
        .enumerate()
        .filter(|(_, entry)| {
            query.is_empty()
                || entry.label.to_lowercase().contains(&query)
                || entry.hint.to_lowercase().contains(&query)
        })
        .map(|(index, _)| index)
        .collect();
    if visible.is_empty() {
        app.state.palette_selected = 0;
    } else if app.state.palette_selected >= visible.len() {
        app.state.palette_selected = visible.len() - 1;
    }

    let frame = egui::Frame::new()
        .fill(t.panel)
        .stroke(Stroke::new(1.0, t.border))
        .corner_radius(12.0)
        .inner_margin(egui::Margin::same(12))
        .shadow(egui::epaint::Shadow {
            offset: [0, 16],
            blur: 36,
            spread: 0,
            color: Color32::from_black_alpha(150),
        });
    egui::Modal::new(egui::Id::unique("hmflow_palette"))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(460.0);
            ui.label(
                RichText::new("Comandos")
                    .size(11.0)
                    .family(FontFamily::Name(std::sync::Arc::from("InterSemiBold")))
                    .color(t.text_weak),
            );
            let edit = egui::TextEdit::singleline(&mut app.state.palette_query)
                .hint_text("Buscar un comando…")
                .desired_width(f32::INFINITY)
                .font(egui::FontId::proportional(14.0));
            let response = ui.add(edit);
            let arm_focus = app.state.palette_focus;
            if arm_focus {
                response.request_focus();
                app.state.palette_focus = false;
            }
            if arm_focus {
                app.state.palette_query.clear();
            }
            if ui.input(|input| input.key_pressed(egui::Key::ArrowDown)) {
                app.state.palette_selected = app.state.palette_selected.saturating_add(1);
            }
            if ui.input(|input| input.key_pressed(egui::Key::ArrowUp)) {
                app.state.palette_selected = app.state.palette_selected.saturating_sub(1);
            }
            if visible.is_empty() {
                app.state.palette_selected = 0;
            } else if app.state.palette_selected >= visible.len() {
                app.state.palette_selected = visible.len() - 1;
            }
            ui.add_space(8.0);
            if visible.is_empty() {
                ui.label(
                    RichText::new("Ningún comando con ese texto.")
                        .size(11.0)
                        .color(t.text_weak),
                );
            }
            for (row, index) in visible.iter().enumerate() {
                let entry = &ENTRIES[*index];
                let selected = row == app.state.palette_selected;
                let (rect, hit) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 40.0), egui::Sense::click());
                let fill = if selected || hit.hovered() {
                    t.accent.gamma_multiply(0.16)
                } else {
                    Color32::TRANSPARENT
                };
                ui.painter().rect_filled(rect, 6.0, fill);
                ui.painter().text(
                    rect.left_top() + vec2(10.0, 6.0),
                    egui::Align2::LEFT_TOP,
                    entry.label,
                    egui::FontId::new(
                        12.0,
                        FontFamily::Name(std::sync::Arc::from("InterSemiBold")),
                    ),
                    t.text,
                );
                ui.painter().text(
                    rect.left_top() + vec2(10.0, 22.0),
                    egui::Align2::LEFT_TOP,
                    entry.hint,
                    egui::FontId::proportional(9.0),
                    t.text_weak,
                );
                if hit.clicked()
                    || (selected && ui.input(|input| input.key_pressed(egui::Key::Enter)))
                {
                    chosen = Some(entry.command);
                }
            }
        });

    if let Some(command) = chosen {
        app.state.palette_open = false;
        app.command(command);
    }
}
