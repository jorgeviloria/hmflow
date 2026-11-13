//! Gizmo de vistas del visor 3D (sustituye al triedro): seis bolas sobre los
//! ejes ±x, ±y, ±z que giran con la cámara. Pulsar una bola pone la vista
//! que mira por ese eje; la casa pone la isométrica. Matemática pura (la
//! orientación del gizmo es la de la cámara, sea cual sea su proyección) y
//! el pintado. El archivo conserva el nombre del plan («cubo de vistas»).

use eframe::egui;
use glam::Vec3;

use super::camera::{Camera, StandardView};
use crate::theme;

/// Lado del recuadro del gizmo, en puntos de egui.
pub(crate) const CUBE_SIZE_PX: f32 = 120.0;
/// Largo de cada semieje, del centro al centro de la bola, en puntos.
const AXIS_LENGTH_PX: f32 = 36.0;
/// Radios de las bolas de los ejes positivos y negativos.
const POSITIVE_RADIUS_PX: f32 = 9.0;
const NEGATIVE_RADIUS_PX: f32 = 6.5;
/// Radio del disco de fondo y del botón de la casa.
const DISC_RADIUS_PX: f32 = 52.0;
const HOME_RADIUS_PX: f32 = 9.0;

/// Lo que se ha pulsado del gizmo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CubeHit {
    /// Una bola: la vista que mira por ese eje.
    Face(StandardView),
    /// La casa: la vista isométrica.
    Home,
}

/// Una bola de eje: su vista, su posición respecto al centro (y hacia
/// abajo), cuánto mira al ojo (−1 detrás, 1 delante), el eje y su signo.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Ball {
    pub view: StandardView,
    pub pos: [f32; 2],
    pub depth: f32,
    pub axis: usize,
    pub positive: bool,
}

impl Ball {
    fn radius(&self) -> f32 {
        if self.positive {
            POSITIVE_RADIUS_PX
        } else {
            NEGATIVE_RADIUS_PX
        }
    }
}

/// Vista y nombre de la bola de cada eje: la vista de un eje +x es la del
/// ojo en +x, es decir, la que mira a −x.
const BALLS: [(StandardView, Vec3, &str); 6] = [
    (StandardView::LateralBack, Vec3::X, "Lateral opuesta"),
    (StandardView::Lateral, Vec3::NEG_X, "Lateral"),
    (StandardView::Top, Vec3::Y, "Arriba"),
    (StandardView::Bottom, Vec3::NEG_Y, "Abajo"),
    (StandardView::FromHub, Vec3::Z, "Cubo"),
    (StandardView::FromSuction, Vec3::NEG_Z, "Aspiración"),
];

/// Nombre de una vista.
pub(crate) fn label_of(view: StandardView) -> &'static str {
    BALLS
        .iter()
        .find(|(candidate, _, _)| *candidate == view)
        .map_or("Isométrica", |(_, _, label)| label)
}

/// Las seis bolas, de atrás a delante.
pub(crate) fn balls(camera: &Camera) -> Vec<Ball> {
    let mut out: Vec<Ball> = BALLS
        .iter()
        .map(|&(view, direction, _)| Ball {
            view,
            pos: [
                direction.dot(camera.right()) * AXIS_LENGTH_PX,
                -direction.dot(camera.up()) * AXIS_LENGTH_PX,
            ],
            depth: direction.dot(-camera.forward()),
            axis: if direction.x != 0.0 {
                0
            } else if direction.y != 0.0 {
                1
            } else {
                2
            },
            positive: direction.x + direction.y + direction.z > 0.0,
        })
        .collect();
    out.sort_by(|a, b| a.depth.total_cmp(&b.depth));
    out
}

/// Dónde cae el botón de la casa, respecto al centro del gizmo.
fn home_offset() -> egui::Vec2 {
    let reach = 0.5 * CUBE_SIZE_PX - HOME_RADIUS_PX;
    egui::vec2(reach, -reach)
}

/// Qué hay bajo `pointer` si el gizmo está centrado en `center`: la casa, la
/// bola de más adelante bajo el puntero o nada.
pub(crate) fn hit(camera: &Camera, center: egui::Pos2, pointer: egui::Pos2) -> Option<CubeHit> {
    let local = pointer - center;
    if !(local.x.is_finite() && local.y.is_finite()) {
        return None;
    }
    if (local - home_offset()).length() <= HOME_RADIUS_PX + 2.0 {
        return Some(CubeHit::Home);
    }
    balls(camera)
        .iter()
        .rev()
        .find(|ball| (local - egui::vec2(ball.pos[0], ball.pos[1])).length() <= ball.radius() + 2.0)
        .map(|ball| CubeHit::Face(ball.view))
}

/// La vista a la que lleva un golpe en el gizmo.
pub(crate) fn view_of(hit: CubeHit) -> StandardView {
    match hit {
        CubeHit::Face(view) => view,
        CubeHit::Home => StandardView::Isometric,
    }
}

/// ¿Un clic cuenta como pulsación del gizmo? Tiene que empezar y acabar
/// dentro: un arrastre que acaba debajo no pulsa nada.
pub(crate) fn activated(cube: egui::Rect, press: Option<egui::Pos2>, release: egui::Pos2) -> bool {
    press.is_some_and(|at| cube.contains(at)) && cube.contains(release)
}

/// La vista a la que lleva el clic de este fotograma sobre el lienzo, si
/// cae en el gizmo. egui borra el origen del clic al soltar, así que se usa
/// la posición del propio clic; que sea un clic (no un arrastre) lo decide
/// `response.clicked()`.
pub(crate) fn clicked_view(
    response: &egui::Response,
    cube: egui::Rect,
    camera: &Camera,
) -> Option<StandardView> {
    if !response.clicked() {
        return None;
    }
    let at = response.interact_pointer_pos()?;
    if !activated(cube, Some(at), at) {
        return None;
    }
    hit(camera, cube.center(), at).map(view_of)
}

/// Dónde guarda egui, por fotograma, el rectángulo del gizmo.
pub(crate) fn cube_id() -> egui::Id {
    egui::Id::unique("view3d_cube")
}

/// Pinta el gizmo centrado en `center`: disco translúcido, ejes con sus
/// bolas (llenas con la letra en los positivos, huecas en los negativos), la
/// de debajo del puntero resaltada, y la casa arriba a la derecha.
pub(crate) fn paint_cube(
    painter: &egui::Painter,
    center: egui::Pos2,
    camera: &Camera,
    palette: &theme::Palette,
    hovered: Option<CubeHit>,
) {
    painter.circle_filled(center, DISC_RADIUS_PX, palette.paper.gamma_multiply(0.55));
    let colours = [palette.axis_x, palette.axis_y, palette.axis_z];
    let letters = ["X", "Y", "Z"];
    for ball in balls(camera) {
        let colour = colours[ball.axis];
        let at = center + egui::vec2(ball.pos[0], ball.pos[1]);
        let lit = hovered == Some(CubeHit::Face(ball.view));
        // Lo que queda detrás se apaga un poco: da profundidad.
        let fade = if ball.depth < -0.05 { 0.55 } else { 1.0 };
        let colour = colour.gamma_multiply(fade);
        // El eje acaba en el borde de la bola: no cruza los anillos huecos.
        let reach = (at - center).length();
        let end = if reach > ball.radius() {
            center + (at - center) * ((reach - ball.radius()) / reach)
        } else {
            center
        };
        painter.line_segment(
            [center, end],
            egui::Stroke::new(if ball.positive { 2.5 } else { 1.5 }, colour),
        );
        if ball.positive {
            painter.circle_filled(at, ball.radius(), colour);
            painter.text(
                at,
                egui::Align2::CENTER_CENTER,
                letters[ball.axis],
                egui::FontId::proportional(10.0),
                egui::Color32::WHITE,
            );
        } else {
            let fill = if lit {
                colour
            } else {
                palette.paper.gamma_multiply(0.9)
            };
            painter.circle(at, ball.radius(), fill, egui::Stroke::new(2.0, colour));
        }
        if lit {
            painter.circle_stroke(
                at,
                ball.radius() + 2.5,
                egui::Stroke::new(1.5, palette.text),
            );
        }
    }
    // La casa: tejado y cuerpo.
    let home = center + home_offset();
    let lit = hovered == Some(CubeHit::Home);
    let ink = if lit {
        palette.accent
    } else {
        palette.text_weak
    };
    let stroke = egui::Stroke::new(1.6, ink);
    let r = HOME_RADIUS_PX * 0.8;
    painter.line_segment(
        [home + egui::vec2(-r, -r * 0.05), home + egui::vec2(0.0, -r)],
        stroke,
    );
    painter.line_segment(
        [home + egui::vec2(0.0, -r), home + egui::vec2(r, -r * 0.05)],
        stroke,
    );
    painter.rect_stroke(
        egui::Rect::from_min_max(
            home + egui::vec2(-r * 0.7, -r * 0.05),
            home + egui::vec2(r * 0.7, r * 0.85),
        ),
        0.0,
        stroke,
        egui::StrokeKind::Middle,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view3d::camera::Projection;

    const ALL: [StandardView; 6] = [
        StandardView::FromSuction,
        StandardView::FromHub,
        StandardView::Lateral,
        StandardView::LateralBack,
        StandardView::Top,
        StandardView::Bottom,
    ];

    fn centre() -> egui::Pos2 {
        egui::pos2(500.0, 120.0)
    }

    fn at(local: [f32; 2]) -> egui::Pos2 {
        centre() + egui::vec2(local[0], local[1])
    }

    #[test]
    fn looking_along_an_axis_puts_that_ball_in_front_and_in_the_middle() {
        let camera = Camera::looking(StandardView::FromSuction);
        let front = balls(&camera).pop().expect("hay bolas");
        assert_eq!(front.view, StandardView::FromSuction);
        assert!(front.pos.iter().all(|c| c.abs() < 1e-4));
        assert!((front.depth - 1.0).abs() < 1e-6);
    }

    #[test]
    fn hit_on_the_ball_in_front_returns_that_view() {
        for view in ALL {
            let camera = Camera::looking(view);
            assert_eq!(
                hit(&camera, centre(), centre()),
                Some(CubeHit::Face(view)),
                "{view:?}"
            );
        }
    }

    #[test]
    fn hit_outside_the_gizmo_is_none() {
        let camera = Camera::looking(StandardView::Isometric);
        for offset in [[70.0, 40.0], [-60.0, -55.0], [0.0, 80.0]] {
            assert_eq!(hit(&camera, centre(), at(offset)), None, "{offset:?}");
        }
        assert_eq!(hit(&camera, centre(), egui::pos2(f32::NAN, 0.0)), None);
    }

    #[test]
    fn the_house_gives_the_isometric_view() {
        let camera = Camera::looking(StandardView::Top);
        let home = centre() + home_offset();
        assert_eq!(hit(&camera, centre(), home), Some(CubeHit::Home));
        assert_eq!(view_of(CubeHit::Home), StandardView::Isometric);
    }

    #[test]
    fn hit_works_in_perspective_too() {
        for projection in [Projection::Orthographic, Projection::Perspective] {
            for view in ALL {
                let mut camera = Camera::looking(view);
                camera.projection = projection;
                assert_eq!(
                    hit(&camera, centre(), centre()),
                    Some(CubeHit::Face(view)),
                    "{view:?} {projection:?}"
                );
            }
        }
    }

    /// Lo que se ve: en isométrica cada bola, pulsada donde se pinta, es la
    /// que sale; y las que miran al ojo ganan a las de detrás.
    #[test]
    fn the_pressed_ball_is_the_one_drawn_there() {
        let mut camera = Camera::looking(StandardView::Isometric);
        camera.projection = Projection::Perspective;
        let all = balls(&camera);
        for ball in all.iter().filter(|ball| ball.depth > 0.0) {
            assert_eq!(
                hit(&camera, centre(), at(ball.pos)),
                Some(CubeHit::Face(ball.view)),
                "{:?}",
                ball.view
            );
        }
    }

    #[test]
    fn a_click_on_the_gizmo_does_not_start_an_orbit() {
        let cube = egui::Rect::from_center_size(centre(), egui::vec2(CUBE_SIZE_PX, CUBE_SIZE_PX));
        assert!(crate::icons::blocked_by_column(centre(), Some(cube)));
        assert!(!crate::icons::blocked_by_column(
            centre() + egui::vec2(200.0, 0.0),
            Some(cube)
        ));
    }

    #[test]
    fn a_drag_that_ends_under_the_gizmo_does_not_press_anything() {
        let cube = egui::Rect::from_center_size(centre(), egui::vec2(CUBE_SIZE_PX, CUBE_SIZE_PX));
        let outside = centre() + egui::vec2(-200.0, 0.0);
        assert!(!activated(cube, Some(outside), centre()));
        assert!(!activated(cube, None, centre()));
        assert!(!activated(cube, Some(centre()), outside));
        assert!(activated(cube, Some(centre()), centre()));
    }

    /// Un clic real de egui (mover, pulsar, soltar en fotogramas distintos)
    /// sobre una bola y sobre la casa, con el mismo orden de widgets que usa
    /// el visor: lienzo que siente clic y arrastre, y encima un widget de
    /// solo hover cuando el puntero está sobre el gizmo.
    fn click_at(
        camera: &Camera,
        at: egui::Pos2,
        drag_to: Option<egui::Pos2>,
    ) -> Option<StandardView> {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(900.0, 600.0));
        let cube = egui::Rect::from_center_size(
            egui::pos2(780.0, 80.0),
            egui::vec2(CUBE_SIZE_PX, CUBE_SIZE_PX),
        );
        let mut found = None;
        let end = drag_to.unwrap_or(at);
        let frames = [
            (at, None),
            (at, Some(true)),
            (end, None),
            (end, Some(false)),
            (end, None),
        ];
        for (pos, button) in frames {
            let mut input = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            input.events.push(egui::Event::PointerMoved(pos));
            if let Some(pressed) = button {
                input.events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                });
            }
            let _ = ctx.run_ui(input, |ui| {
                let (_, response) =
                    ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
                let pointer = ui.input(|input| input.pointer.hover_pos());
                if pointer
                    .and_then(|p| hit(camera, cube.center(), p))
                    .is_some()
                {
                    ui.interact(cube, egui::Id::unique("hover"), egui::Sense::hover());
                }
                if let Some(view) = clicked_view(&response, cube, camera) {
                    found = Some(view);
                }
            });
        }
        found
    }

    #[test]
    fn a_real_click_on_a_ball_changes_the_view() {
        let camera = Camera::looking(StandardView::Isometric);
        let centre = egui::pos2(780.0, 80.0);
        let top = balls(&camera)
            .into_iter()
            .find(|ball| ball.view == StandardView::Top)
            .expect("hay bola de arriba");
        let at = centre + egui::vec2(top.pos[0], top.pos[1]);
        assert_eq!(click_at(&camera, at, None), Some(StandardView::Top));
        let home = centre + home_offset();
        assert_eq!(click_at(&camera, home, None), Some(StandardView::Isometric));
    }

    #[test]
    fn a_drag_ending_on_a_ball_does_not_change_the_view() {
        let camera = Camera::looking(StandardView::Isometric);
        let centre = egui::pos2(780.0, 80.0);
        let top = balls(&camera)
            .into_iter()
            .find(|ball| ball.view == StandardView::Top)
            .expect("hay bola de arriba");
        let on_ball = centre + egui::vec2(top.pos[0], top.pos[1]);
        assert_eq!(
            click_at(&camera, egui::pos2(300.0, 300.0), Some(on_ball)),
            None
        );
    }

    #[test]
    fn every_ball_has_its_name() {
        let names: Vec<_> = ALL.iter().map(|&view| label_of(view)).collect();
        assert_eq!(
            names,
            [
                "Aspiración",
                "Cubo",
                "Lateral",
                "Lateral opuesta",
                "Arriba",
                "Abajo"
            ]
        );
    }
}
