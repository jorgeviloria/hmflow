//! Los modales de los pasos del álabe: lo que sobra en pantalla junto a la
//! gráfica. Editan en vivo (cada cambio es un paso del deshacer, como los
//! controles de hoy) y se cierran con «Cerrar» o Esc; no se deshace al cerrar.

use eframe::egui;

use crate::blade_beta::{BetaHistory, BetaSnapshot, bow_fields};
use crate::blade_inlet::blade_setup_controls;
use crate::model::Inputs;
use hm_design::blade_setup::{BladeFamily, BladeSetup};

/// El modal abierto en los pasos del álabe, si hay uno.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BladeModal {
    /// «Forma y líneas de corriente» (paso 4).
    Shape,
}

impl BladeModal {
    /// Solo para las capturas: `HMF_MODAL=shape` lo abre al arrancar.
    pub(crate) fn from_env(text: Option<&str>) -> Option<Self> {
        match text {
            Some("shape") => Some(BladeModal::Shape),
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
}
