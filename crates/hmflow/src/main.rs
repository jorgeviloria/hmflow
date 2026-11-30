//! HidroMac Flow: la ventana 3D-first del rediseño.
//!
//! Fase 0: shell definitivo y visor 3D vacío. Sin cálculo ni proyecto.

mod app;
mod aspiration;
mod catalogue;
mod design;
mod kit;
mod material;
mod mesh;
mod project;
mod shell;
mod state;
mod viewport3d;

use eframe::egui;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        depth_buffer: 24,
        viewport: egui::ViewportBuilder::default()
            .with_title("HidroMac Flow")
            .with_inner_size([1360.0, 860.0])
            .with_min_inner_size([960.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native(
        "HidroMac Flow",
        options,
        Box::new(|cc| {
            kit::theme::install(&cc.egui_ctx);
            Ok(Box::new(app::App::new(cc)))
        }),
    )
}
