//! Medir sobre el visor 3D: el punto de la superficie bajo un píxel (rayo
//! contra los triángulos de la escena, en CPU) y la medición de dos puntos.
//! Matemática pura, sin egui salvo para distinguir un clic de un arrastre.

use eframe::egui;
use glam::Vec3;
use hm_design::scene::{PieceId, Scene};

/// Un clic mueve el puntero menos que esto, en puntos de egui; más es un
/// arrastre (órbita, desplazamiento) y no marca nada.
pub(crate) const CLICK_SLOP_PX: f32 = 4.0;

/// ¿De `press` a `release` hay un clic y no un arrastre?
pub(crate) fn is_click(press: egui::Pos2, release: egui::Pos2) -> bool {
    press.distance(release) < CLICK_SLOP_PX
}

/// El punto más cercano al ojo donde el rayo corta un triángulo de una pieza
/// visible. `clip` es un plano `[a, b, c, d]`: los puntos con
/// `a·x + b·y + c·z + d > 0` quedan recortados y no se pueden marcar (lo
/// llena la Tarea 7; hasta entonces `None`).
pub(crate) fn pick(
    scene: &Scene,
    shows: &dyn Fn(PieceId) -> bool,
    origin: Vec3,
    direction: Vec3,
    clip: Option<[f32; 4]>,
) -> Option<Vec3> {
    if !(origin.is_finite() && direction.is_finite()) {
        return None;
    }
    let mut nearest: Option<(f32, Vec3)> = None;
    for piece in &scene.pieces {
        if !shows(piece.id) {
            continue;
        }
        let mesh = &piece.surface;
        if let Some((low, high)) = mesh.bounds()
            && !ray_meets_box(
                origin,
                direction,
                low.map(|v| v as f32),
                high.map(|v| v as f32),
            )
        {
            continue;
        }
        let vertex = |index: u32| {
            mesh.vertices
                .get(index as usize)
                .map(|v| Vec3::new(v[0] as f32, v[1] as f32, v[2] as f32))
        };
        for triangle in &mesh.triangles {
            let (Some(a), Some(b), Some(c)) = (
                vertex(triangle[0]),
                vertex(triangle[1]),
                vertex(triangle[2]),
            ) else {
                continue;
            };
            let Some(t) = ray_triangle(origin, direction, a, b, c) else {
                continue;
            };
            let point = origin + direction * t;
            if let Some([x, y, z, d]) = clip
                && x * point.x + y * point.y + z * point.z + d > 0.0
            {
                continue;
            }
            if nearest.is_none_or(|(best, _)| t < best) {
                nearest = Some((t, point));
            }
        }
    }
    nearest.map(|(_, point)| point)
}

/// Möller–Trumbore, de dos caras: la distancia `t` del origen al punto de
/// corte, si el rayo corta el triángulo por delante. Un rayo paralelo al
/// triángulo no corta.
fn ray_triangle(origin: Vec3, direction: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Option<f32> {
    const EPSILON: f32 = 1e-9;
    let edge1 = b - a;
    let edge2 = c - a;
    let p = direction.cross(edge2);
    let det = edge1.dot(p);
    if det.abs() < EPSILON {
        return None;
    }
    let inverse = 1.0 / det;
    let to_origin = origin - a;
    let u = to_origin.dot(p) * inverse;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = to_origin.cross(edge1);
    let v = direction.dot(q) * inverse;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = edge2.dot(q) * inverse;
    (t.is_finite() && t > 0.0).then_some(t)
}

/// ¿El rayo cruza la caja (método de las losas)? Con la caja algo hinchada:
/// un triángulo plano sobre una cara de la caja tiene grosor cero.
fn ray_meets_box(origin: Vec3, direction: Vec3, low: [f32; 3], high: [f32; 3]) -> bool {
    let mut t_min = f32::NEG_INFINITY;
    let mut t_max = f32::INFINITY;
    for axis in 0..3 {
        let (lo, hi) = (low[axis] - 1e-3, high[axis] + 1e-3);
        if direction[axis].abs() < 1e-12 {
            if origin[axis] < lo || origin[axis] > hi {
                return false;
            }
        } else {
            let a = (lo - origin[axis]) / direction[axis];
            let b = (hi - origin[axis]) / direction[axis];
            t_min = t_min.max(a.min(b));
            t_max = t_max.min(a.max(b));
        }
    }
    t_max >= t_min.max(0.0)
}

/// La distancia entre los dos puntos marcados.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Readout {
    pub distance_mm: f32,
    pub delta: [f32; 3],
}

impl Readout {
    /// «d = 12,34 mm (Δx 1,00 · Δy 2,00 · Δz 3,00)», con coma decimal.
    pub(crate) fn text(&self) -> String {
        let number = |value: f32| format!("{value:.2}").replace('.', ",");
        format!(
            "d = {} mm (Δx {} · Δy {} · Δz {})",
            number(self.distance_mm),
            number(self.delta[0]),
            number(self.delta[1]),
            number(self.delta[2])
        )
    }
}

/// Los puntos marcados (como máximo dos).
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Measure {
    points: Vec<Vec3>,
}

impl Measure {
    /// Marca un punto; con dos ya marcados, el tercero empieza otra medición.
    pub(crate) fn mark(&mut self, point: Vec3) {
        if !point.is_finite() {
            return;
        }
        if self.points.len() >= 2 {
            self.points.clear();
        }
        self.points.push(point);
    }

    pub(crate) fn clear(&mut self) {
        self.points.clear();
    }

    pub(crate) fn points(&self) -> &[Vec3] {
        &self.points
    }

    /// La distancia, solo con los dos puntos marcados.
    pub(crate) fn readout(&self) -> Option<Readout> {
        let [first, second] = self.points[..] else {
            return None;
        };
        let delta = second - first;
        Some(Readout {
            distance_mm: delta.length(),
            delta: delta.to_array(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hm_design::scene::Piece;
    use hm_geometry::mesh::TriangleMesh;

    /// Un triángulo en el plano z = `z`, con esquinas en (0,0), (10,0), (0,10).
    fn flat_piece(id: PieceId, z: f64) -> Piece {
        Piece {
            id,
            surface: TriangleMesh {
                vertices: vec![[0.0, 0.0, z], [10.0, 0.0, z], [0.0, 10.0, z]],
                normals: vec![[0.0, 0.0, 1.0]; 3],
                triangles: vec![[0, 1, 2]],
            },
            curves: Vec::new(),
            faces: Vec::new(),
        }
    }

    fn scene_of(pieces: Vec<Piece>) -> Scene {
        Scene {
            pieces,
            notices: Vec::new(),
            tolerance: 0.1,
        }
    }

    fn all(_: PieceId) -> bool {
        true
    }

    const DOWN: Vec3 = Vec3::NEG_Z;

    #[test]
    fn a_ray_hits_the_nearest_face() {
        let scene = scene_of(vec![
            flat_piece(PieceId::Hub, 0.0),
            flat_piece(PieceId::Shroud, 5.0),
        ]);
        let hit = pick(&scene, &all, Vec3::new(2.0, 2.0, 20.0), DOWN, None).expect("toca");
        assert!((hit - Vec3::new(2.0, 2.0, 5.0)).length() < 1e-4, "{hit}");
    }

    #[test]
    fn a_ray_that_misses_returns_none() {
        let scene = scene_of(vec![flat_piece(PieceId::Hub, 0.0)]);
        assert_eq!(
            pick(&scene, &all, Vec3::new(8.0, 8.0, 20.0), DOWN, None),
            None
        );
        // Un rayo que sale por detrás tampoco toca.
        assert_eq!(
            pick(&scene, &all, Vec3::new(2.0, 2.0, -20.0), DOWN, None),
            None
        );
        assert_eq!(pick(&scene, &all, Vec3::NAN, DOWN, None), None);
    }

    #[test]
    fn a_hidden_piece_is_not_picked() {
        let scene = scene_of(vec![
            flat_piece(PieceId::Hub, 0.0),
            flat_piece(PieceId::Shroud, 5.0),
        ]);
        let only_hub = |id: PieceId| id == PieceId::Hub;
        let hit = pick(&scene, &only_hub, Vec3::new(2.0, 2.0, 20.0), DOWN, None).expect("toca");
        assert!(
            (hit.z - 0.0).abs() < 1e-4,
            "toca la visible de detrás: {hit}"
        );
        let nothing = |_: PieceId| false;
        assert_eq!(
            pick(&scene, &nothing, Vec3::new(2.0, 2.0, 20.0), DOWN, None),
            None
        );
    }

    #[test]
    fn clipped_points_are_skipped() {
        let scene = scene_of(vec![
            flat_piece(PieceId::Hub, 0.0),
            flat_piece(PieceId::Shroud, 5.0),
        ]);
        // El plano z = 3 recorta lo de arriba: no se puede marcar la de z = 5.
        let clip = Some([0.0, 0.0, 1.0, -3.0]);
        let hit = pick(&scene, &all, Vec3::new(2.0, 2.0, 20.0), DOWN, clip).expect("toca");
        assert!((hit.z - 0.0).abs() < 1e-4, "{hit}");
        let all_clipped = Some([0.0, 0.0, -1.0, 100.0]);
        assert_eq!(
            pick(&scene, &all, Vec3::new(2.0, 2.0, 20.0), DOWN, all_clipped),
            None
        );
    }

    #[test]
    fn a_parallel_ray_does_not_divide_by_zero() {
        let scene = scene_of(vec![flat_piece(PieceId::Hub, 0.0)]);
        // Rayo dentro del plano del triángulo y rayo paralelo por encima.
        assert_eq!(
            pick(&scene, &all, Vec3::new(-5.0, 2.0, 0.0), Vec3::X, None),
            None
        );
        assert_eq!(
            pick(&scene, &all, Vec3::new(-5.0, 2.0, 1.0), Vec3::X, None),
            None
        );
    }

    #[test]
    fn two_points_give_the_distance_in_mm() {
        let mut measure = Measure::default();
        assert_eq!(measure.readout(), None);
        measure.mark(Vec3::ZERO);
        assert_eq!(measure.readout(), None);
        measure.mark(Vec3::new(3.0, 4.0, 0.0));
        let readout = measure.readout().expect("dos puntos");
        assert!((readout.distance_mm - 5.0).abs() < 1e-6);
        assert_eq!(readout.delta, [3.0, 4.0, 0.0]);
        assert_eq!(readout.text(), "d = 5,00 mm (Δx 3,00 · Δy 4,00 · Δz 0,00)");
    }

    #[test]
    fn a_third_mark_starts_over() {
        let mut measure = Measure::default();
        measure.mark(Vec3::ZERO);
        measure.mark(Vec3::X);
        measure.mark(Vec3::Y);
        assert_eq!(measure.points(), [Vec3::Y]);
        assert_eq!(measure.readout(), None);
        measure.mark(Vec3::NAN);
        assert_eq!(
            measure.points().len(),
            1,
            "un punto que no es finito no se marca"
        );
    }

    #[test]
    fn clear_empties() {
        let mut measure = Measure::default();
        measure.mark(Vec3::ZERO);
        measure.mark(Vec3::X);
        measure.clear();
        assert!(measure.points().is_empty());
        assert_eq!(measure.readout(), None);
    }

    #[test]
    fn a_drag_is_not_a_click() {
        let press = egui::pos2(100.0, 100.0);
        assert!(is_click(press, egui::pos2(101.0, 102.0)));
        assert!(!is_click(press, egui::pos2(120.0, 100.0)));
        assert!(!is_click(press, egui::pos2(100.0, 104.0)));
    }
}
