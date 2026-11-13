//! La lista de piezas del visor: cuatro grupos (cubo, tapa, álabes y
//! superficie media), cada uno con su ojo y su color. El color se aplica sin
//! recalcular la escena y no se guarda entre sesiones.

use eframe::egui;
use hm_design::scene::{PieceId, Scene};

use super::{Visibility, has_solid};
use crate::icons;
use crate::settings::ToolbarStyle;
use crate::theme::Palette;

/// Un grupo de piezas de la escena.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Group {
    Hub,
    Shroud,
    Blades,
    Mean,
}

impl Group {
    pub(crate) const ALL: [Group; 4] = [Group::Hub, Group::Shroud, Group::Blades, Group::Mean];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Group::Hub => "Cubo",
            Group::Shroud => "Tapa",
            Group::Blades => "Álabes",
            Group::Mean => "Superficie media",
        }
    }

    pub(crate) fn of(id: PieceId) -> Group {
        match id {
            PieceId::Hub => Group::Hub,
            PieceId::Shroud => Group::Shroud,
            PieceId::Blade { .. } => Group::Blades,
            PieceId::BladeMean { .. } => Group::Mean,
        }
    }

    /// Posición del grupo en las tablas de cuatro (estilos, colores).
    pub(crate) fn index(self) -> usize {
        match self {
            Group::Hub => 0,
            Group::Shroud => 1,
            Group::Blades => 2,
            Group::Mean => 3,
        }
    }

    /// El color de fábrica del grupo con una paleta (el de `styles_of`).
    pub(crate) fn default_colour(self, palette: &Palette) -> egui::Color32 {
        match self {
            Group::Hub | Group::Shroud => palette.text_weak,
            Group::Blades | Group::Mean => palette.accent,
        }
    }
}

/// Los colores cambiados por el usuario; `None` es el de fábrica.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct PieceColors {
    colours: [Option<[u8; 3]>; 4],
}

impl PieceColors {
    pub(crate) fn get(&self, group: Group) -> Option<[u8; 3]> {
        self.colours[group.index()]
    }

    pub(crate) fn set(&mut self, group: Group, colour: Option<[u8; 3]>) {
        self.colours[group.index()] = colour;
    }

    pub(crate) fn any(&self) -> bool {
        self.colours.iter().any(Option::is_some)
    }

    /// El color lineal del grupo: el cambiado, con la opacidad de `base`, o
    /// `base` tal cual.
    pub(crate) fn apply(&self, group: Group, base: [f32; 4]) -> [f32; 4] {
        match self.get(group) {
            Some([r, g, b]) => {
                let [red, green, blue, _] =
                    egui::Rgba::from_srgba_unmultiplied(r, g, b, 255).to_array();
                [red, green, blue, base[3]]
            }
            None => base,
        }
    }
}

/// Los grupos que hay en la escena: la superficie media solo aparece junto a
/// un álabe con espesor.
pub(crate) fn groups_in(scene: &Scene) -> Vec<Group> {
    let mut groups = vec![Group::Hub, Group::Shroud, Group::Blades];
    if has_solid(scene) {
        groups.push(Group::Mean);
    }
    groups
}

impl Visibility {
    pub(crate) fn shown(&self, group: Group) -> bool {
        match group {
            Group::Hub => self.hub,
            Group::Shroud => self.shroud,
            Group::Blades => self.blades,
            Group::Mean => self.mean,
        }
    }

    pub(crate) fn toggle(&mut self, group: Group) {
        let flag = match group {
            Group::Hub => &mut self.hub,
            Group::Shroud => &mut self.shroud,
            Group::Blades => &mut self.blades,
            Group::Mean => &mut self.mean,
        };
        *flag = !*flag;
    }
}

const LIST_WIDTH: f32 = 210.0;
/// Alto máximo de la lista desplegada (cabecera, cuatro grupos y dos filas).
const LIST_MAX_HEIGHT: f32 = 230.0;
const MARGIN: f32 = icons::COLUMN_MARGIN;

/// Dónde caen la barra de iconos, el cubo de vistas y la lista de piezas
/// dentro del visor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Layout {
    pub column: egui::Rect,
    pub cube: egui::Rect,
    pub list: egui::Rect,
}

/// El cubo va arriba a la derecha, con la lista de piezas justo debajo (con
/// su tamaño desplegado); la barra de iconos, abajo y centrada.
pub(crate) fn layout(area: egui::Rect) -> Layout {
    let width = LIST_WIDTH.min((area.width() - 2.0 * MARGIN).max(0.0));
    let cube_size = super::cube::CUBE_SIZE_PX;
    let cube = egui::Rect::from_min_size(
        egui::pos2(area.max.x - MARGIN - cube_size, area.min.y + MARGIN),
        egui::vec2(cube_size, cube_size),
    );
    let list = egui::Rect::from_min_size(
        egui::pos2(area.max.x - MARGIN - width, cube.max.y + MARGIN),
        egui::vec2(width, LIST_MAX_HEIGHT),
    );
    Layout {
        column: super::tools::column_rect(area),
        cube,
        list,
    }
}

/// Dónde guarda egui, por fotograma, el rectángulo que ocupa la lista.
pub(crate) fn list_id() -> egui::Id {
    egui::Id::unique("view3d_piece_list")
}

/// Pinta la lista y devuelve el rectángulo que ocupa de verdad.
#[allow(clippy::too_many_arguments)]
pub(crate) fn piece_list(
    ui: &mut egui::Ui,
    area: egui::Rect,
    open: &mut bool,
    visibility: &mut Visibility,
    colours: &mut PieceColors,
    groups: &[Group],
    palette: &Palette,
    white_background: &mut bool,
) -> egui::Rect {
    let shown = groups
        .iter()
        .filter(|group| visibility.shown(**group))
        .count();
    // Plegada es un botón con icono, como los de la columna; desplegada, el
    // panel entero con el mismo botón de cabecera.
    let side = icons::TOOL_SIZE + 2.0 * icons::COLUMN_PAD;
    let area = if *open {
        area
    } else {
        egui::Rect::from_min_size(
            egui::pos2(area.max.x - side, area.min.y),
            egui::vec2(side, side),
        )
    };
    let mut drawn = area;
    ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
        let response = egui::Frame::NONE
            .fill(ui.visuals().window_fill)
            .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
            .corner_radius(6.0)
            .inner_margin(icons::COLUMN_PAD)
            .show(ui, |ui| {
                ui.set_width(area.width() - 2.0 * icons::COLUMN_PAD);
                let title = format!("Piezas ({shown}/{})", groups.len());
                ui.horizontal(|ui| {
                    let button =
                        icons::icon_button(ui, icons::PIECES, "Piezas", ToolbarStyle::IconsOnly)
                            .min_size(egui::vec2(icons::TOOL_SIZE, icons::TOOL_SIZE))
                            .selected(*open);
                    let tip = format!("Piezas visibles: {shown} de {}", groups.len());
                    if ui.add(button).on_hover_text(tip).clicked() {
                        *open = !*open;
                    }
                    if *open {
                        ui.label(title);
                    }
                });
                if !*open {
                    return;
                }
                ui.separator();
                for &group in groups {
                    ui.horizontal(|ui| {
                        let visible = visibility.shown(group);
                        let icon = if visible {
                            icons::EYE
                        } else {
                            icons::EYE_SLASH
                        };
                        let label = if visible { "Ocultar" } else { "Mostrar" };
                        let button = icons::icon_button(ui, icon, label, ToolbarStyle::IconsOnly)
                            .frame(false);
                        if ui.add(button).on_hover_text(label).clicked() {
                            visibility.toggle(group);
                        }
                        ui.label(group.label());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let shown_colour = colours.get(group).unwrap_or_else(|| {
                                let c = group.default_colour(palette);
                                [c.r(), c.g(), c.b()]
                            });
                            let mut edited = shown_colour;
                            if ui.color_edit_button_srgb(&mut edited).changed() {
                                colours.set(group, Some(edited));
                            }
                        });
                    });
                }
                ui.separator();
                ui.add_enabled_ui(colours.any(), |ui| {
                    if ui.button("Restablecer colores").clicked() {
                        *colours = PieceColors::default();
                    }
                });
                ui.toggle_value(white_background, "Fondo blanco");
            });
        drawn = response.response.rect;
    });
    drawn
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme;

    #[test]
    fn group_of_each_piece_id() {
        assert_eq!(Group::of(PieceId::Hub), Group::Hub);
        assert_eq!(Group::of(PieceId::Shroud), Group::Shroud);
        assert_eq!(Group::of(PieceId::Blade { index: 2 }), Group::Blades);
        assert_eq!(Group::of(PieceId::BladeMean { index: 2 }), Group::Mean);
    }

    fn scene_with(pieces: Vec<hm_design::scene::Piece>) -> Scene {
        Scene {
            pieces,
            notices: Vec::new(),
            tolerance: 0.1,
        }
    }

    #[test]
    fn groups_in_hides_the_mean_without_a_solid() {
        assert_eq!(
            groups_in(&scene_with(Vec::new())),
            [Group::Hub, Group::Shroud, Group::Blades]
        );
    }

    #[test]
    fn groups_in_lists_the_mean_with_a_solid() {
        let piece = super::super::tests::box_piece(
            PieceId::Blade { index: 0 },
            [0.0, 0.0, 0.0],
            [1.0, 1.0, 1.0],
        );
        assert_eq!(
            groups_in(&scene_with(vec![piece])),
            [Group::Hub, Group::Shroud, Group::Blades, Group::Mean]
        );
    }

    #[test]
    fn a_colour_override_reaches_the_style() {
        let palette = &theme::LIGHT;
        let base = super::super::styles_of(palette, &PieceColors::default());
        let mut colours = PieceColors::default();
        let [r, g, b, _] = palette.error.to_array();
        colours.set(Group::Hub, Some([r, g, b]));
        let styled = super::super::styles_of(palette, &colours);
        assert_ne!(styled.pieces[0], base.pieces[0]);
        let expected = egui::Rgba::from(palette.error).to_array();
        assert_eq!(styled.pieces[0].color[..3], expected[..3]);
        // La opacidad de fábrica se conserva y los demás grupos no cambian.
        assert_eq!(styled.pieces[0].color[3], base.pieces[0].color[3]);
        assert_eq!(styled.pieces[1..], base.pieces[1..]);
        assert_eq!(styled.curve, base.curve);
    }

    #[test]
    fn resetting_a_colour_restores_the_palette() {
        let palette = &theme::DARK;
        let base = super::super::styles_of(palette, &PieceColors::default());
        let mut colours = PieceColors::default();
        colours.set(Group::Blades, Some([10, 20, 30]));
        assert!(colours.any());
        colours.set(Group::Blades, None);
        assert!(!colours.any());
        assert_eq!(super::super::styles_of(palette, &colours), base);
    }

    #[test]
    fn toggle_flips_only_its_group() {
        for group in Group::ALL {
            let mut visibility = Visibility::default();
            let before = visibility;
            visibility.toggle(group);
            for other in Group::ALL {
                if other == group {
                    assert_ne!(visibility.shown(other), before.shown(other), "{group:?}");
                } else {
                    assert_eq!(visibility.shown(other), before.shown(other), "{group:?}");
                }
            }
        }
    }

    #[test]
    fn the_list_does_not_overlap_the_tool_column_at_900x600() {
        for (width, height) in [(900.0, 600.0), (420.0, 470.0)] {
            let area = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(width, height));
            let layout = layout(area);
            assert!(!layout.column.intersects(layout.list), "{width}x{height}");
            assert!(!layout.column.intersects(layout.cube), "{width}x{height}");
            assert!(!layout.cube.intersects(layout.list), "{width}x{height}");
            assert!(area.contains_rect(layout.list), "{width}x{height}");
            assert!(area.contains_rect(layout.cube), "{width}x{height}");
        }
    }
}
