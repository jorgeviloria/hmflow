//! Los modales de los pasos del álabe: lo que sobra en pantalla junto a la
//! gráfica. Editan en vivo (cada cambio es un paso del deshacer, como los
//! controles de hoy) y se cierran con «Cerrar» o Esc; no se deshace al cerrar.

use eframe::egui;

use crate::blade_beta::{BetaHistory, BetaSnapshot, bow_fields};
use crate::blade_inlet::blade_setup_controls;
use crate::model::{Inputs, Outcome};
use hm_design::blade_camber::BladeCamber;
use hm_design::blade_setup::{BladeFamily, BladeSetup};

/// El modal abierto en los pasos del álabe, si hay uno.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BladeModal {
    /// «Forma y líneas de corriente» (paso 4).
    Shape,
    /// «Espesor, entrada, salida» (paso 5).
    Edges,
}

impl BladeModal {
    /// Solo para las capturas: `HMF_MODAL=shape` lo abre al arrancar.
    pub(crate) fn from_env(text: Option<&str>) -> Option<Self> {
        match text {
            Some("shape") => Some(BladeModal::Shape),
            Some("edges") => Some(BladeModal::Edges),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ModalOutcome {
    Open,
    Close,
}

const WIDTH: f32 = 560.0;

/// Aplica `edit` a la forma y, si cambió algo, lo anota como **un** paso del
/// deshacer. Devuelve si cambió.
pub(crate) fn edit_setup(
    inputs: &mut Inputs,
    history: &mut BetaHistory,
    time: f64,
    edit: impl FnOnce(&mut BladeSetup) -> bool,
) -> bool {
    let changed = edit(&mut inputs.blade);
    if changed {
        history.record(&BetaSnapshot::of(inputs), time);
    }
    changed
}

/// «Forma y líneas de corriente»: la forma del álabe, cuántas líneas y, con
/// una forma 3D, las cuatro desviaciones en grados (sirven también cuando la
/// línea media falla y no hay gráfica). Devuelve si salió y si escribió
/// `inputs`.
pub(crate) fn shape_modal(
    ctx: &egui::Context,
    inputs: &mut Inputs,
    history: &mut BetaHistory,
) -> (ModalOutcome, bool) {
    let mut outcome = ModalOutcome::Open;
    let mut wrote = false;
    let time = ctx.input(|input| input.time);
    let response = egui::Modal::new(egui::Id::unique("blade_shape_modal")).show(ctx, |ui| {
        ui.set_width(WIDTH);
        ui.heading("Forma y líneas de corriente");
        ui.add_space(8.0);
        wrote |= edit_setup(inputs, history, time, |setup| {
            blade_setup_controls(ui, setup)
        });
        ui.add_space(8.0);
        ui.separator();
        ui.label(egui::RichText::new("Desviaciones de la línea media").strong());
        if inputs.blade.shape.family() == BladeFamily::ThreeD {
            wrote |= bow_fields(ui, inputs, history);
        } else {
            ui.label(
                egui::RichText::new(
                    "En las formas 2D las desviaciones se arrastran en la gráfica.",
                )
                .weak(),
            );
        }
        ui.add_space(8.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("Cerrar").clicked() {
                outcome = ModalOutcome::Close;
            }
        });
    });
    if outcome == ModalOutcome::Open && response.should_close() {
        outcome = ModalOutcome::Close;
    }
    (outcome, wrote)
}

/// Lo que el modal de los bordes dice en vez de sus controles: una forma 2D
/// no tiene espesor todavía y una línea media que falla no deja calcularlo.
pub(crate) fn edges_notice(camber: &Result<Option<BladeCamber>, String>) -> Option<String> {
    match camber {
        Ok(Some(_)) => None,
        Ok(None) => {
            Some("El espesor y los bordes de las formas 2D llegan en la etapa 3.".to_string())
        }
        Err(message) => Some(format!("Sin línea media 3D: {message}.")),
    }
}

/// «Espesor, entrada, salida»: «cubo = tapa» y el estado del espesor, la
/// forma de la entrada y de la salida con sus cotas en mm. Devuelve si salió y
/// si escribió `inputs`.
pub(crate) fn edges_modal(
    ctx: &egui::Context,
    outcome: &Outcome,
    inputs: &mut Inputs,
    history: &mut BetaHistory,
    camber: &Result<Option<BladeCamber>, String>,
) -> (ModalOutcome, bool) {
    let mut outcome_of_modal = ModalOutcome::Open;
    let mut wrote = false;
    let response = egui::Modal::new(egui::Id::unique("blade_edges_modal")).show(ctx, |ui| {
        ui.set_width(WIDTH);
        ui.heading("Espesor, entrada, salida");
        ui.add_space(8.0);
        match (edges_notice(camber), camber) {
            (Some(text), _) => {
                ui.label(egui::RichText::new(text).weak());
            }
            (None, Ok(Some(camber))) => {
                egui::ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() - 200.0).max(160.0))
                    .show(ui, |ui| {
                        if let Ok(graph) =
                            crate::blade_thickness::ThicknessGraph::of(outcome, camber)
                        {
                            wrote |=
                                crate::blade_thickness::same_switch(ui, inputs, history, &graph);
                        }
                        ui.add_space(6.0);
                        wrote |= crate::blade_edges::leading_row(
                            ui,
                            outcome,
                            inputs,
                            history,
                            Some(camber),
                        );
                        ui.add_space(6.0);
                        wrote |= crate::blade_edges::trailing_row(
                            ui,
                            outcome,
                            inputs,
                            history,
                            Some(camber),
                        );
                    });
            }
            (None, _) => {}
        }
        ui.add_space(8.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("Cerrar").clicked() {
                outcome_of_modal = ModalOutcome::Close;
            }
        });
    });
    if outcome_of_modal == ModalOutcome::Open && response.should_close() {
        outcome_of_modal = ModalOutcome::Close;
    }
    (outcome_of_modal, wrote)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::TextSize;
    use hm_design::blade_setup::BladeShape;

    fn context() -> egui::Context {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx, crate::settings::Typeface::Plex);
        crate::theme::install(&ctx, TextSize::Normal);
        ctx
    }

    fn frame(
        ctx: &egui::Context,
        events: Vec<egui::Event>,
        inputs: &mut Inputs,
        history: &mut BetaHistory,
    ) -> (ModalOutcome, bool) {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1000.0, 800.0),
            )),
            events,
            ..Default::default()
        };
        let mut result = (ModalOutcome::Open, false);
        let _ = ctx.run_ui(raw, |ui| {
            result = shape_modal(ui.ctx(), inputs, history);
        });
        result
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
    fn the_shape_modal_opens_without_a_calculation() {
        let ctx = context();
        for shape in [BladeShape::Free3D, BladeShape::Ruled3D, BladeShape::Free2D] {
            let mut inputs = Inputs::default();
            inputs.blade.shape = shape;
            let mut history = BetaHistory::default();
            for _ in 0..3 {
                let (outcome, wrote) = frame(&ctx, vec![], &mut inputs, &mut history);
                assert_eq!(outcome, ModalOutcome::Open, "{shape:?}");
                assert!(!wrote, "{shape:?}: pintar no escribe");
            }
        }
    }

    #[test]
    fn esc_closes_the_shape_modal() {
        let ctx = context();
        let mut inputs = Inputs::default();
        let mut history = BetaHistory::default();
        frame(&ctx, vec![], &mut inputs, &mut history);
        assert_eq!(
            frame(&ctx, vec![escape()], &mut inputs, &mut history).0,
            ModalOutcome::Close
        );
    }

    #[test]
    fn changing_the_shape_in_the_modal_records_one_history_step() {
        let mut inputs = Inputs::default();
        inputs.blade.shape = BladeShape::Free3D;
        let mut history = BetaHistory::default();
        history.follow(&BetaSnapshot::of(&inputs));
        let changed = edit_setup(&mut inputs, &mut history, 1.0, |setup| {
            crate::blade_inlet::choose_shape(setup, BladeShape::Ruled3D)
        });
        assert!(changed);
        assert_eq!(inputs.blade.shape, BladeShape::Ruled3D);
        // Un solo paso: deshacer devuelve la forma anterior.
        let current = BetaSnapshot::of(&inputs);
        let previous = history.undo(&current).expect("un paso que deshacer");
        previous.apply(&mut inputs);
        assert_eq!(inputs.blade.shape, BladeShape::Free3D);
        assert!(history.undo(&BetaSnapshot::of(&inputs)).is_none());
    }

    #[test]
    fn an_edit_that_changes_nothing_records_nothing() {
        let mut inputs = Inputs::default();
        let mut history = BetaHistory::default();
        history.follow(&BetaSnapshot::of(&inputs));
        assert!(!edit_setup(&mut inputs, &mut history, 1.0, |_| false));
        assert!(!history.can_undo());
    }

    #[test]
    fn the_modal_edits_inputs_in_place_and_close_keeps_them() {
        let ctx = context();
        let mut inputs = Inputs::default();
        inputs.blade.shape = BladeShape::Free3D;
        inputs.blade.bows.hub.0 = 2.5;
        let before = inputs.clone();
        let mut history = BetaHistory::default();
        frame(&ctx, vec![], &mut inputs, &mut history);
        let (outcome, _) = frame(&ctx, vec![escape()], &mut inputs, &mut history);
        assert_eq!(outcome, ModalOutcome::Close);
        assert_eq!(inputs, before, "cerrar no deshace ni cambia nada");
    }

    #[test]
    fn the_bow_fields_in_the_modal_draw_with_a_failing_camber() {
        // Sin línea media (entradas que la rompen) el modal no necesita
        // resultado: solo `inputs`.
        let ctx = context();
        let mut inputs = Inputs::default();
        inputs.blade.shape = BladeShape::Free3D;
        inputs.blade.bows.hub.0 = 50.0;
        let mut history = BetaHistory::default();
        assert_eq!(
            frame(&ctx, vec![], &mut inputs, &mut history).0,
            ModalOutcome::Open
        );
    }

    #[test]
    fn hmf_modal_shape_opens_the_blade_modal_and_others_do_not() {
        assert_eq!(BladeModal::from_env(Some("shape")), Some(BladeModal::Shape));
        assert_eq!(BladeModal::from_env(Some("settings")), None);
        assert_eq!(BladeModal::from_env(None), None);
    }

    fn outcome_of(shape: BladeShape) -> Outcome {
        let mut inputs = Inputs::default();
        inputs.blade.shape = shape;
        crate::model::compute(&inputs, &crate::model::Basis::default()).unwrap()
    }

    fn edges_frame(
        ctx: &egui::Context,
        events: Vec<egui::Event>,
        outcome: &Outcome,
        history: &mut BetaHistory,
    ) -> ModalOutcome {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1000.0, 800.0),
            )),
            events,
            ..Default::default()
        };
        let camber = crate::blade_inlet::camber_of(outcome);
        let mut inputs = outcome.inputs.clone();
        let mut result = ModalOutcome::Open;
        let _ = ctx.run_ui(raw, |ui| {
            result = edges_modal(ui.ctx(), outcome, &mut inputs, history, &camber).0;
        });
        result
    }

    #[test]
    fn the_edges_modal_opens_with_a_3d_camber() {
        let ctx = context();
        for shape in [BladeShape::Free3D, BladeShape::Ruled3D] {
            let outcome = outcome_of(shape);
            let mut history = BetaHistory::default();
            for _ in 0..3 {
                assert_eq!(
                    edges_frame(&ctx, vec![], &outcome, &mut history),
                    ModalOutcome::Open,
                    "{shape:?}"
                );
            }
        }
    }

    #[test]
    fn the_edges_modal_with_a_2d_shape_says_it_arrives_in_stage_3() {
        let outcome = outcome_of(BladeShape::Free2D);
        let camber = crate::blade_inlet::camber_of(&outcome);
        let notice = edges_notice(&camber).expect("la forma 2D no tiene espesor");
        assert!(notice.contains("etapa 3"), "{notice}");
        let ctx = context();
        let mut history = BetaHistory::default();
        assert_eq!(
            edges_frame(&ctx, vec![], &outcome, &mut history),
            ModalOutcome::Open
        );
    }

    #[test]
    fn a_failing_camber_gives_its_message_in_the_edges_modal() {
        let notice = edges_notice(&Err("sin geometría".to_string())).unwrap();
        assert!(notice.contains("sin geometría"), "{notice}");
        assert!(
            edges_notice(&crate::blade_inlet::camber_of(&outcome_of(
                BladeShape::Free3D
            )))
            .is_none()
        );
    }

    #[test]
    fn esc_closes_the_edges_modal() {
        let ctx = context();
        let outcome = outcome_of(BladeShape::Free3D);
        let mut history = BetaHistory::default();
        edges_frame(&ctx, vec![], &outcome, &mut history);
        assert_eq!(
            edges_frame(&ctx, vec![escape()], &outcome, &mut history),
            ModalOutcome::Close
        );
    }

    #[test]
    fn hmf_modal_edges_opens_the_edges_modal() {
        assert_eq!(BladeModal::from_env(Some("edges")), Some(BladeModal::Edges));
    }
}
