//! Corte del visor 3D: un plano de recorte, sin tapa (el visor no calcula
//! geometría, solo descarta lo que queda de un lado). Dos modos: meridional
//! (el plano contiene el eje z, con un ángulo) y axial (perpendicular al eje,
//! a una cota z). Matemática pura y el panel con sus controles.

use eframe::egui;

use crate::icons;

/// Cómo se corta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ClipMode {
    /// Plano que contiene el eje z, girado `angle_deg`.
    Meridional,
    /// Plano perpendicular al eje z a la cota `z_mm`.
    Axial,
}

/// El estado del corte: de la sesión del visor, no se guarda en el proyecto.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Clip {
    pub mode: ClipMode,
    pub angle_deg: f32,
    pub z_mm: f32,
    /// Descarta el otro lado.
    pub flipped: bool,
}

impl Default for Clip {
    fn default() -> Self {
        Self {
            mode: ClipMode::Meridional,
            angle_deg: 0.0,
            z_mm: 0.0,
            flipped: false,
        }
    }
}

/// `value` si es finito; si no, 0.
fn finite_or_zero(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}

impl Clip {
    /// El plano `(nx, ny, nz, d)`: se descarta lo que cumple `n·p + d > 0`.
    /// Meridional: contiene el eje z y su normal es `(−sin a, cos a, 0)`;
    /// axial: normal `(0, 0, 1)` y `d = −z`. `flipped` niega los cuatro.
    /// Un valor que no es finito cuenta como 0: el plano siempre es finito.
    pub(crate) fn plane(&self) -> [f32; 4] {
        let plane = match self.mode {
            ClipMode::Meridional => {
                let angle = finite_or_zero(self.angle_deg).to_radians();
                [-angle.sin(), angle.cos(), 0.0, 0.0]
            }
            ClipMode::Axial => [0.0, 0.0, 1.0, -finite_or_zero(self.z_mm)],
        };
        if self.flipped {
            plane.map(|value| if value == 0.0 { 0.0 } else { -value })
        } else {
            plane
        }
    }
}

/// Dónde queda la esquina inferior izquierda del panel del corte: encima de la
/// barra o, si el panel de piezas está abierto, encima de él (los dos caen del
/// mismo lado y no deben pisarse).
pub(crate) fn panel_anchor(bar: egui::Rect, pieces_panel: egui::Rect, area_top: f32) -> egui::Pos2 {
    const GAP: f32 = 8.0;
    let bottom = if pieces_panel.is_positive() {
        pieces_panel.min.y - GAP
    } else {
        bar.min.y - GAP
    };
    // Sin sitio por arriba, el panel se queda donde cabe.
    egui::pos2(bar.min.x, bottom.max(area_top + PANEL_HEIGHT))
}

/// Dónde guarda egui, por fotograma, el rectángulo del panel del corte.
pub(crate) fn panel_id() -> egui::Id {
    egui::Id::unique("view3d_clip_panel")
}

/// Ancho y alto del panel del corte.
pub(crate) const PANEL_WIDTH: f32 = 230.0;
const PANEL_HEIGHT: f32 = 220.0;

/// El panel del corte, con su esquina inferior izquierda en `bottom_left`:
/// modo (dos botones), grados o cota z y «Invertir lado». `z_range` es el
/// rango de la caja de lo visible; sin él el modo axial queda deshabilitado.
/// Devuelve el rectángulo que ocupa y si algo cambió.
pub(crate) fn clip_panel(
    ui: &mut egui::Ui,
    bottom_left: egui::Pos2,
    clip: &mut Clip,
    z_range: Option<(f32, f32)>,
) -> (egui::Rect, bool) {
    let before = *clip;
    if z_range.is_none() && clip.mode == ClipMode::Axial {
        clip.mode = ClipMode::Meridional;
    }
    if let Some((low, high)) = z_range {
        clip.z_mm = clip.z_mm.clamp(low, high);
    }
    let area = egui::Rect::from_min_size(
        bottom_left - egui::vec2(0.0, PANEL_HEIGHT),
        egui::vec2(PANEL_WIDTH, PANEL_HEIGHT),
    );
    let mut drawn = area;
    ui.scope_builder(
        egui::UiBuilder::new()
            .layer_id(egui::LayerId::new(
                egui::Order::Middle,
                egui::Id::unique("view3d_clip_layer"),
            ))
            .max_rect(area),
        |ui| {
            let response = egui::Frame::NONE
                .fill(ui.visuals().window_fill)
                .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
                .corner_radius(6.0)
                .inner_margin(icons::COLUMN_PAD + 4.0)
                .show(ui, |ui| {
                    ui.set_width(PANEL_WIDTH - 2.0 * (icons::COLUMN_PAD + 4.0));
                    ui.label(egui::RichText::new("Corte").strong());
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut clip.mode, ClipMode::Meridional, "Meridional");
                        ui.add_enabled_ui(z_range.is_some(), |ui| {
                            ui.selectable_value(&mut clip.mode, ClipMode::Axial, "Axial");
                        });
                    });
                    match clip.mode {
                        ClipMode::Meridional => {
                            ui.add(
                                egui::Slider::new(&mut clip.angle_deg, 0.0..=360.0)
                                    .suffix("°")
                                    .text("ángulo"),
                            );
                        }
                        ClipMode::Axial => {
                            let (low, high) = z_range.unwrap_or((0.0, 0.0));
                            ui.add(
                                egui::Slider::new(&mut clip.z_mm, low..=high.max(low))
                                    .suffix(" mm")
                                    .text("z"),
                            );
                        }
                    }
                    ui.checkbox(&mut clip.flipped, "Invertir lado");
                });
            drawn = response.response.rect;
        },
    );
    (drawn, *clip != before)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn discards(plane: [f32; 4], p: [f32; 3]) -> bool {
        plane[0] * p[0] + plane[1] * p[1] + plane[2] * p[2] + plane[3] > 1e-6
    }

    #[test]
    fn meridional_plane_contains_the_z_axis() {
        for angle in [0.0, 37.0, 90.0, 211.0] {
            let clip = Clip {
                angle_deg: angle,
                ..Clip::default()
            };
            let [x, y, z, d] = clip.plane();
            for height in [-30.0, 0.0, 12.5, 400.0] {
                let value = z * height + d;
                assert!(value.abs() < 1e-6, "{angle}° z={height}: {value}");
                let _ = (x, y);
            }
        }
    }

    #[test]
    fn meridional_plane_rotates_with_the_angle() {
        let at_0 = Clip::default().plane();
        assert!(discards(at_0, [0.0, 5.0, 0.0]), "a 0° se descarta +y");
        assert!(!discards(at_0, [0.0, -5.0, 0.0]));
        let at_90 = Clip {
            angle_deg: 90.0,
            ..Clip::default()
        }
        .plane();
        assert!(discards(at_90, [-5.0, 0.0, 0.0]), "a 90° se descarta −x");
        assert!(!discards(at_90, [5.0, 0.0, 0.0]));
    }

    #[test]
    fn axial_plane_discards_above_z() {
        let clip = Clip {
            mode: ClipMode::Axial,
            z_mm: 12.0,
            ..Clip::default()
        };
        let plane = clip.plane();
        assert!(discards(plane, [3.0, 4.0, 20.0]));
        assert!(!discards(plane, [3.0, 4.0, 5.0]));
        assert!(
            !discards(plane, [3.0, 4.0, 12.0]),
            "justo en el plano no se descarta"
        );
    }

    #[test]
    fn flip_swaps_the_discarded_side() {
        for mode in [ClipMode::Meridional, ClipMode::Axial] {
            let normal = Clip {
                mode,
                z_mm: 12.0,
                angle_deg: 30.0,
                flipped: false,
            };
            let flipped = Clip {
                flipped: true,
                ..normal
            };
            for point in [[5.0, 5.0, 20.0], [-5.0, -5.0, 2.0], [3.0, -7.0, 40.0]] {
                assert_ne!(
                    discards(normal.plane(), point),
                    discards(flipped.plane(), point),
                    "{mode:?} {point:?}"
                );
            }
        }
    }

    #[test]
    fn the_clip_panel_stacks_above_the_pieces_panel() {
        let bar = egui::Rect::from_min_size(egui::pos2(74.0, 548.0), egui::vec2(272.0, 44.0));
        let alone = panel_anchor(bar, egui::Rect::NOTHING, 0.0);
        assert_eq!(alone, egui::pos2(74.0, 540.0), "encima de la barra");
        let list = egui::Rect::from_min_size(egui::pos2(136.0, 300.0), egui::vec2(210.0, 240.0));
        let stacked = panel_anchor(bar, list, 0.0);
        assert_eq!(stacked, egui::pos2(74.0, 292.0), "encima de la lista");
        // Sin sitio por arriba no sale del área.
        let cramped = panel_anchor(bar, list, 200.0);
        assert!(cramped.y - PANEL_HEIGHT >= 200.0);
    }

    #[test]
    fn plane_is_finite_for_any_input() {
        for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            for mode in [ClipMode::Meridional, ClipMode::Axial] {
                for flipped in [false, true] {
                    let plane = Clip {
                        mode,
                        angle_deg: value,
                        z_mm: value,
                        flipped,
                    }
                    .plane();
                    assert!(plane.iter().all(|v| v.is_finite()), "{mode:?} {value}");
                }
            }
        }
    }
}
