//! Buscador de comandos. Cada entrada abre un modal o una acción del visor.

use eframe::egui;
use egui::{Align, Align2, Color32, FontFamily, FontId, Key, Modifiers, RichText, Stroke, vec2};
use egui_phosphor::regular;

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
        hint: "Crea un estudio desde el punto de operación",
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
        hint: "Calcula el diseño inicial con los valores del formulario",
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
        hint: "Vuelve a los proyectos recientes y las plantillas",
        command: "Inicio",
    },
];

const ROW_HEIGHT: f32 = 45.0;
const MAX_ROWS: f32 = 5.0;
const ROW_GAP: f32 = 3.0;

pub(crate) fn show(app: &mut App, ctx: &egui::Context) {
    if !app.state.palette_open {
        return;
    }
    let t = tokens::of(ctx);
    let id = egui::Id::unique("hmflow_palette");
    let frame = egui::Frame::new()
        .fill(t.panel)
        .stroke(Stroke::new(1.0, t.border))
        .corner_radius(12.0)
        .inner_margin(egui::Margin::same(15))
        .shadow(egui::epaint::Shadow {
            offset: [0, 12],
            blur: 30,
            color: Color32::from_black_alpha(100),
            ..Default::default()
        });
    let modal = egui::Modal::new(id)
        .area(
            egui::Modal::default_area(id)
                .anchor(Align2::CENTER_TOP, vec2(0.0, 72.0))
                .fade_in(false),
        )
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 58.0).clamp(220.0, 542.0));
            let search_id = id.with("query");
            let (up, down, enter) = ui.input_mut(|input| {
                (
                    input.consume_key(Modifiers::NONE, Key::ArrowUp),
                    input.consume_key(Modifiers::NONE, Key::ArrowDown),
                    input.consume_key(Modifiers::NONE, Key::Enter),
                )
            });
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(regular::MAGNIFYING_GLASS)
                        .family(FontFamily::Name("phosphor".into()))
                        .size(17.0)
                        .color(t.text_weak),
                );
                ui.label(RichText::new("Buscar comandos").size(17.0).strong());
            });
            ui.add_space(8.0);
            let search = ui.add(
                egui::TextEdit::singleline(&mut app.state.palette_query)
                    .id(search_id)
                    .event_filter(egui::EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        ..Default::default()
                    })
                    .hint_text("Escribe un comando, por ejemplo «abrir»")
                    .font(FontId::proportional(15.0))
                    .desired_width(f32::INFINITY)
                    .margin(egui::Margin::symmetric(9, 7)),
            );
            if app.state.palette_focus || up || down {
                search.request_focus();
                app.state.palette_focus = false;
            }
            if search.changed() {
                app.state.palette_selected = 0;
            }

            let entries = matching_entries(
                &app.state.palette_query,
                app.state.project.is_some() && !app.state.form_for_new,
                app.state.form_for_new,
            );
            let selected = &mut app.state.palette_selected;
            *selected = (*selected + usize::from(down))
                .saturating_sub(usize::from(up))
                .min(entries.len().saturating_sub(1));

            ui.add_space(10.0);
            if entries.is_empty() {
                ui.label(
                    RichText::new("No hay comandos que coincidan.")
                        .size(13.0)
                        .color(t.text_weak),
                );
            } else {
                let caption = if app.state.palette_query.trim().is_empty() {
                    "Sugerencias"
                } else {
                    "Resultados"
                };
                ui.label(RichText::new(caption).size(12.0).color(t.text_weak));
                ui.add_space(3.0);
            }

            let mut command = if enter {
                entries.get(*selected).map(|entry| entry.command)
            } else {
                None
            };
            let max_height = MAX_ROWS * ROW_HEIGHT + (MAX_ROWS - 1.0) * ROW_GAP;
            egui::ScrollArea::vertical()
                .id_salt("hmflow_command_results")
                .max_height(max_height)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = ROW_GAP;
                    for (row, entry) in entries.iter().enumerate() {
                        let hit = command_row(ui, t, entry, row == *selected);
                        if row == *selected && (up || down || search.changed()) {
                            hit.scroll_to_me(if search.changed() {
                                Some(Align::Min)
                            } else {
                                None
                            });
                        }
                        if command.is_none() && hit.clicked() {
                            command = Some(entry.command);
                        }
                    }
                });

            ui.add_space(8.0);
            ui.separator();
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("↑ ↓  Navegar     ↵  Ejecutar")
                        .size(12.0)
                        .color(t.text_weak),
                );
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    let close = ui.add(egui::Button::new("Esc  Cerrar").sense(palette_click()));
                    if close.clicked_by(egui::PointerButton::Primary) || (!enter && close.clicked())
                    {
                        command = None;
                        ui.close();
                    }
                });
            });
            command
        });

    if modal.should_close() || modal.inner.is_some() {
        app.state.palette_open = false;
    }
    if let Some(command) = modal.inner {
        app.command(command);
    }
}

fn palette_click() -> egui::Sense {
    egui::Sense::click().difference(egui::Sense::focusable_noninteractive())
}

fn command_row(
    ui: &mut egui::Ui,
    t: &tokens::Tokens,
    entry: &Entry,
    selected: bool,
) -> egui::Response {
    let (rect, hit) =
        ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), palette_click());
    hit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, entry.label));
    let highlighted = selected || hit.hovered();
    let painter = ui.painter().with_clip_rect(rect);
    if highlighted {
        painter.rect_filled(rect, 6.0, t.accent.gamma_multiply(0.14));
    }
    if selected {
        let marker = egui::Rect::from_min_size(
            rect.left_top() + vec2(0.0, 9.0),
            vec2(2.0, ROW_HEIGHT - 18.0),
        );
        painter.rect_filled(marker, 1.0, t.accent);
        painter.text(
            rect.right_center() - vec2(12.0, 0.0),
            Align2::RIGHT_CENTER,
            "↵",
            FontId::proportional(14.0),
            t.accent,
        );
    }
    let text_rect = rect.shrink2(vec2(10.0, 0.0));
    let text = painter.with_clip_rect(text_rect.with_max_x(text_rect.right() - 20.0));
    text.text(
        text_rect.min + vec2(0.0, 6.0),
        Align2::LEFT_TOP,
        entry.label,
        FontId::new(14.0, FontFamily::Name("InterSemiBold".into())),
        t.text,
    );
    text.text(
        text_rect.min + vec2(0.0, 24.0),
        Align2::LEFT_TOP,
        entry.hint,
        FontId::proportional(12.0),
        t.text_weak,
    );
    hit.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn matching_entries(query: &str, has_project: bool, new_form: bool) -> Vec<&'static Entry> {
    let query = normalize(query.trim());
    if query.is_empty() {
        let suggestions: &[&str] = if new_form {
            &["Generar", "Abrir…", "Inicio"]
        } else if has_project {
            &["Punto", "Curvas", "Guardar", "Abrir…"]
        } else {
            &["Nuevo", "Abrir…"]
        };
        return suggestions
            .iter()
            .filter_map(|command| ENTRIES.iter().find(|entry| entry.command == *command))
            .collect();
    }

    let mut matches: Vec<_> = ENTRIES
        .iter()
        .filter(|entry| match entry.command {
            "Nuevo" | "Abrir…" | "Inicio" => true,
            "Generar" => new_form,
            _ => has_project,
        })
        .filter_map(|entry| {
            let label = normalize(entry.label);
            let hint = normalize(entry.hint);
            let terms = || query.split_whitespace();
            let rank = if label.starts_with(&query) {
                0
            } else if terms().all(|term| label.contains(term)) {
                1
            } else if terms().all(|term| label.contains(term) || hint.contains(term)) {
                2
            } else {
                return None;
            };
            Some((rank, entry))
        })
        .collect();
    matches.sort_by_key(|(rank, _)| *rank);
    matches.into_iter().map(|(_, entry)| entry).collect()
}

fn normalize(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|ch| match ch {
            'á' => 'a',
            'é' => 'e',
            'í' => 'i',
            'ó' => 'o',
            'ú' | 'ü' => 'u',
            'ñ' => 'n',
            _ => ch,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_ranks_names_and_limits_suggestions_by_context() {
        assert_eq!(matching_entries("", false, false).len(), 2);
        assert_eq!(matching_entries("", false, true)[0].command, "Generar");
        assert!(matching_entries("guardar", false, false).is_empty());
        assert_eq!(
            matching_entries("editar alabe", true, false)[0].command,
            "Editar álabe"
        );
        assert_eq!(
            matching_entries("abrir proyecto", true, false)[0].command,
            "Abrir…"
        );
        assert!(matching_entries("o", true, false).len() > MAX_ROWS as usize);
    }

    #[test]
    fn command_search_executes_the_keyboard_selection_and_keeps_the_form() {
        let ctx = egui::Context::default();
        let mut app = App::new();
        app.state.open_new_project();
        app.state.form.as_mut().unwrap().q = "135".into();
        app.state.open_palette();
        assert_eq!(app.state.form.as_ref().unwrap().q, "135");

        let mut draw = |key: Option<Key>| {
            let events = key
                .into_iter()
                .flat_map(|key| {
                    [true, false].map(|pressed| egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    })
                })
                .collect();
            ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |_| show(&mut app, &ctx),
            )
            .textures_delta
            .clear();
            app.state.palette_selected
        };
        assert_eq!(draw(None), 0);
        assert_eq!(draw(Some(Key::ArrowDown)), 1);
        assert_eq!(draw(Some(Key::ArrowDown)), 2);
        draw(Some(Key::Enter));

        assert!(!app.state.palette_open);
        assert!(app.state.start);
    }
}
