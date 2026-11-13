//! El visor 3D en una ventana aparte: la misma `View3d` (misma cámara, misma
//! escena, mismo corte y medida) pintada en otro `ViewportId` con
//! `show_viewport_immediate`. Mientras está fuera, la pestaña 3D y «3D al
//! lado» muestran un aviso con «Traer de vuelta».

use eframe::egui;

use super::View3d;

/// Dónde se ve el visor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Placement {
    /// En su pestaña (o en el panel lateral).
    #[default]
    Tab,
    /// En una ventana aparte.
    Window,
}

/// Dónde queda el visor tras un fotograma de su ventana: si el usuario la
/// cerró con su X, vuelve a la pestaña.
pub(crate) fn after_frame(placement: Placement, close_requested: bool) -> Placement {
    if close_requested {
        Placement::Tab
    } else {
        placement
    }
}

impl View3d {
    pub(crate) fn placement(&self) -> Placement {
        self.placement
    }

    /// ¿Se puede sacar a una ventana? Hace falta el motor gráfico.
    pub(crate) fn window_available(&self) -> bool {
        self.renderer.is_some()
    }

    /// Saca el visor a su ventana.
    pub(crate) fn pop_out(&mut self) {
        self.placement = Placement::Window;
    }

    /// Lo devuelve a su pestaña.
    pub(crate) fn bring_back(&mut self) {
        self.placement = Placement::Tab;
    }
}

/// Identificador de la ventana del visor.
fn viewport_id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("visor 3D")
}

/// Pinta el visor en su ventana. Devuelve `true` si el usuario la cerró con
/// su X; quien llama entonces lo trae de vuelta con [`View3d::bring_back`].
pub(crate) fn show_window(ctx: &egui::Context, view: &mut View3d) -> bool {
    let builder = egui::ViewportBuilder::default()
        .with_title("Visor 3D")
        .with_inner_size([900.0, 600.0]);
    let closed = ctx.show_viewport_immediate(viewport_id(), builder, |ui, _class| {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| view.show(ui));
        ui.ctx().input(|input| input.viewport().close_requested())
    });
    view.placement = after_frame(view.placement, closed);
    closed
}

/// Lo que ve la pestaña mientras el visor está en su ventana.
/// `under_pill` deja libre la franja de la píldora de pestañas (en el panel
/// lateral no hace falta).
pub(crate) fn placeholder(ui: &mut egui::Ui, view: &mut View3d, under_pill: bool) {
    if under_pill {
        ui.add_space(super::super::step_rail::PILL_RESERVED);
    }
    ui.vertical_centered(|ui| {
        ui.add_space(40.0);
        ui.label(egui::RichText::new("Visor en ventana aparte").heading());
        ui.add_space(8.0);
        ui.label("La vista 3D está en su propia ventana.");
        ui.add_space(12.0);
        if ui.button("Traer de vuelta").clicked() {
            view.bring_back();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view3d::tools::{ToolState, tools};

    #[test]
    fn pop_out_then_bring_back_restores_the_tab() {
        let mut view = View3d::new(None);
        assert_eq!(view.placement(), Placement::Tab);
        view.pop_out();
        assert_eq!(view.placement(), Placement::Window);
        view.bring_back();
        assert_eq!(view.placement(), Placement::Tab);
    }

    #[test]
    fn closing_the_window_brings_the_viewer_back() {
        assert_eq!(after_frame(Placement::Window, true), Placement::Tab);
        assert_eq!(after_frame(Placement::Window, false), Placement::Window);
        assert_eq!(after_frame(Placement::Tab, false), Placement::Tab);
    }

    #[test]
    fn without_wgpu_the_window_is_unavailable() {
        let view = View3d::new(None);
        assert!(!view.window_available());
        let state = ToolState {
            has_scene: true,
            perspective: false,
            cut_on: false,
            measuring: false,
            windowed: false,
            window_available: view.window_available(),
        };
        let window = tools(&state)
            .into_iter()
            .find(|entry| entry.0 == crate::view3d::tools::Tool::Window)
            .expect("el icono de la ventana");
        assert!(!window.1, "deshabilitado sin motor gráfico");
    }

    #[test]
    fn the_window_icon_is_selected_while_the_viewer_is_out() {
        let state = ToolState {
            has_scene: true,
            perspective: false,
            cut_on: false,
            measuring: false,
            windowed: true,
            window_available: true,
        };
        let window = tools(&state)
            .into_iter()
            .find(|entry| entry.0 == crate::view3d::tools::Tool::Window)
            .expect("el icono de la ventana");
        assert!(window.1 && window.2);
    }
}
