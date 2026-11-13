//! Modal «Editar cotas» del meridiano: las mismas cajas que se escriben sobre
//! el dibujo, agrupadas por tramo en pestañas. Edita un borrador: «Aplicar» lo
//! escribe en el diseño y «Cancelar» (o Esc) lo descarta.

use eframe::egui;
use egui::RichText;
use hm_design::meridian::{MeridionalModel, Wall};
use hm_project::Meridian;

use crate::meridian::{
    EdgeChoice, edge_auto_texts, edge_is_automatic, edge_shape_of, entry_autos, meridian_box,
    reset_edge, set_edge_shape, wall_auto_texts,
};
use crate::meridian_cotas::{Group, cotas};
use crate::theme;

const WIDTH: f32 = 700.0;

/// Lo escrito en el modal, aparte del diseño hasta que se aplica.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Draft {
    original: Meridian,
    work: Meridian,
    group: Group,
}

impl Draft {
    pub(crate) fn open(boxes: &Meridian, group: Group) -> Draft {
        Draft {
            original: boxes.clone(),
            work: boxes.clone(),
            group,
        }
    }

    pub(crate) fn work(&self) -> &Meridian {
        &self.work
    }

    #[cfg(test)]
    pub(crate) fn work_mut(&mut self) -> &mut Meridian {
        &mut self.work
    }

    /// Vacía todas las cajas del borrador: lo calcula el motor. No cierra.
    pub(crate) fn reset_to_engine(&mut self) {
        self.work = Meridian::default();
    }

    pub(crate) fn is_dirty(&self) -> bool {
        self.work != self.original
    }

    /// Lo que hay que escribir en el diseño, solo si el borrador cambió.
    pub(crate) fn applied(self) -> Option<Meridian> {
        self.is_dirty().then_some(self.work)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Outcome {
    Open,
    Cancel,
    Apply,
}

/// Pinta el modal. `auto` es el meridiano que calcula el motor sin nada
/// escrito (para los valores «auto») y `current` el de lo escrito en el
/// borrador (para que elegir la Bézier parta de él). Sin cálculo valen `None`.
pub(crate) fn cotas_modal(
    ctx: &egui::Context,
    draft: &mut Draft,
    auto: Option<&MeridionalModel>,
    current: Option<&MeridionalModel>,
) -> Outcome {
    let mut outcome = Outcome::Open;
    let response = egui::Modal::new(egui::Id::unique("meridian_cotas_modal")).show(ctx, |ui| {
        ui.set_width(WIDTH);
        ui.heading("Editar cotas del meridiano");
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            for group in Group::ALL {
                if ui
                    .selectable_label(draft.group == group, group.name())
                    .clicked()
                {
                    draft.group = group;
                }
            }
        });
        ui.separator();
        egui::ScrollArea::vertical()
            .max_height((ctx.content_rect().height() - 260.0).max(160.0))
            .show(ui, |ui| {
                if draft.group == Group::Edge {
                    edge_controls(ui, &mut draft.work, current);
                }
                group_fields(ui, draft, auto);
            });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui
                .button("Volver al cálculo")
                .on_hover_text("Vacía todas las cotas: las calcula el motor. Falta Aplicar.")
                .clicked()
            {
                draft.reset_to_engine();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let apply =
                    ui.add_enabled(draft.is_dirty(), theme::primary_button(ui.ctx(), "Aplicar"));
                if apply.clicked() {
                    outcome = Outcome::Apply;
                }
                if ui.button("Cancelar").clicked() {
                    outcome = Outcome::Cancel;
                }
            });
        });
    });
    if outcome == Outcome::Open && response.should_close() {
        outcome = Outcome::Cancel;
    }
    outcome
}

/// La forma del borde y el botón del criterio S, que solo tocan el borde.
fn edge_controls(ui: &mut egui::Ui, work: &mut Meridian, current: Option<&MeridionalModel>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Forma").small());
        let shape = edge_shape_of(work);
        egui::ComboBox::from_id_salt("modal_edge_shape")
            .selected_text(shape.name())
            .show_ui(ui, |ui| {
                for choice in EdgeChoice::ALL {
                    if ui
                        .selectable_label(shape == choice, choice.name())
                        .on_hover_text(choice.help())
                        .clicked()
                    {
                        set_edge_shape(work, choice, current);
                    }
                }
            })
            .response
            .on_hover_text("La forma del borde de ataque entre sus dos extremos.");
        if ui
            .add_enabled(
                !edge_is_automatic(work),
                egui::Button::new("Borde automático (criterio S)"),
            )
            .on_hover_text(
                "Coloca el borde para igualar el momento estático S = ∫ r ds del cubo y de la \
                 tapa, y le devuelve la forma de canal.",
            )
            .clicked()
        {
            reset_edge(work);
        }
    });
    ui.add_space(6.0);
}

/// Los campos del tramo abierto, en dos columnas.
fn group_fields(ui: &mut egui::Ui, draft: &mut Draft, auto: Option<&MeridionalModel>) {
    let group = draft.group;
    let parsed = hm_engine::meridian_edits_of(&draft.work);
    let bezier = edge_shape_of(&draft.work) == EdgeChoice::Bezier;
    // Los valores automáticos, en el orden de `auto_index` de cada tramo.
    let autos: Vec<Option<String>> = match group {
        Group::Entry => entry_autos(auto).into(),
        Group::Edge => texts_or_none(auto.map(edge_auto_texts)),
        Group::Hub => texts_or_none(auto.map(|m| wall_auto_texts(m.params.wall(Wall::Hub)))),
        Group::Shroud => texts_or_none(auto.map(|m| wall_auto_texts(m.params.wall(Wall::Shroud)))),
    };
    let mut items = cotas(&mut draft.work, &parsed, group);
    let right = items.split_off(items.len().div_ceil(2));
    ui.add_enabled_ui(group != Group::Edge || bezier, |ui| {
        ui.columns(2, |columns| {
            for (column, list) in columns.iter_mut().zip([items, right]) {
                for cota in list {
                    meridian_box(
                        column,
                        cota.id,
                        cota.label,
                        cota.magnitude,
                        cota.text,
                        autos.get(cota.auto_index).cloned().flatten(),
                        (cota.unread, cota.help),
                    );
                }
            }
        });
    });
    if group == Group::Edge && !bezier {
        ui.label(
            RichText::new("Las cajas de la Bézier se escriben con la forma «Bézier (editable)».")
                .small()
                .weak(),
        );
    }
}

fn texts_or_none(texts: Option<[String; 6]>) -> Vec<Option<String>> {
    match texts {
        Some(texts) => texts.into_iter().map(Some).collect(),
        None => vec![None; 6],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::TextSize;

    fn boxes() -> Meridian {
        Meridian {
            hub_diameter: "20 mm".to_string(),
            ..Meridian::default()
        }
    }

    #[test]
    fn cancel_leaves_the_design_as_it_was() {
        let design = boxes();
        let mut draft = Draft::open(&design, Group::Entry);
        draft.work.hub_diameter = "30 mm".to_string();
        draft.work.hub.p2_z = "5 mm".to_string();
        draft.work.shroud.end_angle_deg = "10".to_string();
        // El modal solo recibe el borrador: descartarlo no toca el diseño.
        drop(draft);
        assert_eq!(design, boxes());
    }

    #[test]
    fn apply_without_changes_is_none() {
        let draft = Draft::open(&boxes(), Group::Hub);
        assert!(!draft.is_dirty());
        assert_eq!(draft.applied(), None);
    }

    #[test]
    fn apply_returns_the_whole_draft() {
        let mut draft = Draft::open(&boxes(), Group::Hub);
        draft.work.hub_diameter = "30 mm".to_string();
        draft.work.shroud.start_angle_deg = "12".to_string();
        let applied = draft.applied().unwrap();
        assert_eq!(applied.hub_diameter, "30 mm");
        assert_eq!(applied.shroud.start_angle_deg, "12");
    }

    #[test]
    fn reset_to_engine_empties_every_box_but_keeps_the_group() {
        let mut draft = Draft::open(&boxes(), Group::Shroud);
        draft.work.hub.p2_z = "5 mm".to_string();
        draft.reset_to_engine();
        assert_eq!(draft.work, Meridian::default());
        assert_eq!(draft.group, Group::Shroud);
        // Falta Aplicar: el original sigue siendo lo de antes.
        assert!(draft.is_dirty());
        assert_eq!(draft.original, boxes());
    }

    #[test]
    fn unreadable_text_survives_apply() {
        let mut draft = Draft::open(&Meridian::default(), Group::Entry);
        draft.work.hub_diameter = "abc".to_string();
        draft.work.shroud.start_angle_deg = "2 ft".to_string();
        let applied = draft.applied().unwrap();
        assert_eq!(applied.hub_diameter, "abc");
        assert_eq!(applied.shroud.start_angle_deg, "2 ft");
    }

    fn context() -> egui::Context {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx, crate::settings::Typeface::Plex);
        theme::install(&ctx, TextSize::Normal);
        ctx
    }

    fn frame(
        ctx: &egui::Context,
        events: Vec<egui::Event>,
        draft: &mut Draft,
        auto: Option<&MeridionalModel>,
    ) -> Outcome {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1000.0, 800.0),
            )),
            events,
            ..Default::default()
        };
        let mut outcome = Outcome::Open;
        let _ = ctx.run_ui(raw, |ui| {
            outcome = cotas_modal(ui.ctx(), draft, auto, None);
        });
        outcome
    }

    fn escape() -> egui::Event {
        egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }

    #[test]
    fn the_modal_opens_in_every_group_without_a_calculation() {
        let ctx = context();
        for group in Group::ALL {
            let mut draft = Draft::open(&boxes(), group);
            for _ in 0..3 {
                assert_eq!(frame(&ctx, vec![], &mut draft, None), Outcome::Open);
            }
            // Pintar no cambia nada.
            assert!(!draft.is_dirty());
        }
    }

    #[test]
    fn esc_cancels() {
        let ctx = context();
        let mut draft = Draft::open(&boxes(), Group::Entry);
        frame(&ctx, vec![], &mut draft, None);
        assert_eq!(
            frame(&ctx, vec![escape()], &mut draft, None),
            Outcome::Cancel
        );
    }

    #[test]
    fn the_modal_has_one_tab_per_group() {
        let names: Vec<_> = Group::ALL.iter().map(|group| group.name()).collect();
        assert_eq!(names, ["Entrada", "Borde de ataque", "Cubo", "Tapa"]);
    }
}
