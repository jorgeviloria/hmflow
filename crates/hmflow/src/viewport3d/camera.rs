//! Cámara orbital del visor 3D (marco canónico con eje del rodete en Z).

use eframe::egui;
use glam::{Mat4, Vec3, Vec4};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Projection {
    #[default]
    Perspective,
    Orthographic,
}

impl Projection {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Perspective => "Perspectiva",
            Self::Orthographic => "Ortográfica",
        }
    }

    pub(crate) const fn toggle(self) -> Self {
        match self {
            Self::Perspective => Self::Orthographic,
            Self::Orthographic => Self::Perspective,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Camera {
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub target: Vec3,
    pub fov: f32,
    pub projection: Projection,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            yaw: 45.0_f32.to_radians(),
            pitch: 28.0_f32.to_radians(),
            distance: 1100.0,
            target: Vec3::ZERO,
            fov: 45.0_f32.to_radians(),
            projection: Projection::Perspective,
        }
    }
}

/// Arriba en pantalla apunta hacia `-Z` (lado de la boca de succión), manteniendo
/// intacto el marco canónico del sólido CAD (entrada en `z = 0`, flujo hacia `+Z`).
const SCREEN_UP: Vec3 = Vec3::NEG_Z;

impl Camera {
    pub(crate) fn eye(&self) -> Vec3 {
        let cos_pitch = self.pitch.cos();
        self.target
            + Vec3::new(
                self.distance * cos_pitch * self.yaw.cos(),
                self.distance * cos_pitch * self.yaw.sin(),
                -self.distance * self.pitch.sin(),
            )
    }

    fn ortho_half_height(&self) -> f32 {
        (self.distance * (self.fov * 0.5).tan()).max(10.0)
    }

    pub(crate) fn view_proj(&self, aspect: f32) -> Mat4 {
        let aspect = aspect.max(0.01);
        let view = Mat4::look_at_rh(self.eye(), self.target, SCREEN_UP);
        let proj = match self.projection {
            Projection::Perspective => Mat4::perspective_rh(self.fov, aspect, 1.0, 20_000.0),
            Projection::Orthographic => {
                let hh = self.ortho_half_height();
                let hw = hh * aspect;
                Mat4::orthographic_rh(-hw, hw, -hh, hh, -10_000.0, 20_000.0)
            }
        };
        proj * view
    }

    /// Rayo en espacio de mundo `(origen, dirección unitaria)` para un punto en pantalla.
    pub(crate) fn pick_ray(&self, rect: egui::Rect, pos: egui::Pos2) -> (Vec3, Vec3) {
        let aspect = rect.width().max(1.0) / rect.height().max(1.0);
        let ndc_x = ((pos.x - rect.left()) / rect.width().max(1.0)) * 2.0 - 1.0;
        let ndc_y = 1.0 - ((pos.y - rect.top()) / rect.height().max(1.0)) * 2.0;
        match self.projection {
            Projection::Perspective => {
                let inv = self.view_proj(aspect).inverse();
                let near = inv * Vec4::new(ndc_x, ndc_y, 0.0, 1.0);
                let far = inv * Vec4::new(ndc_x, ndc_y, 1.0, 1.0);
                let near = near.truncate() / near.w.max(1e-6);
                let far = far.truncate() / far.w.max(1e-6);
                (near, (far - near).normalize_or_zero())
            }
            Projection::Orthographic => {
                let (forward, right, up) = self.view_basis();
                let hh = self.ortho_half_height();
                let hw = hh * aspect;
                let origin = self.eye() + right * (ndc_x * hw) + up * (ndc_y * hh);
                (origin, forward)
            }
        }
    }

    pub(crate) fn orbit(&mut self, delta: egui::Vec2) {
        self.yaw += delta.x * 0.008;
        self.pitch =
            (self.pitch + delta.y * 0.008).clamp(-89.0_f32.to_radians(), 89.0_f32.to_radians());
    }

    /// Orbita la cámara alrededor de un punto 3D clicado (`pivot`) sin dar saltos en pantalla.
    pub(crate) fn orbit_around_pivot(&mut self, delta: egui::Vec2, pivot: Vec3) {
        let d_yaw = delta.x * 0.008;
        let old_pitch = self.pitch;
        let new_pitch =
            (self.pitch + delta.y * 0.008).clamp(-89.0_f32.to_radians(), 89.0_f32.to_radians());
        let d_pitch = new_pitch - old_pitch;

        // Rotamos el desplazamiento `target - pivot` con la misma rotación orbital que `eye`.
        let (_, right, _) = self.view_basis();
        let rel = self.target - pivot;
        let q_yaw = glam::Quat::from_rotation_z(d_yaw);
        let q_pitch = glam::Quat::from_axis_angle(right, -d_pitch);
        self.target = pivot + (q_yaw * (q_pitch * rel));
        self.yaw += d_yaw;
        self.pitch = new_pitch;
    }

    pub(crate) fn pan(&mut self, delta: egui::Vec2, aspect: f32) {
        let (_, right, up) = self.view_basis();
        let scale = self.distance * 0.0015 * aspect.max(0.5);
        self.target += right * (-delta.x * scale) + up * (delta.y * scale);
    }

    pub(crate) fn zoom(&mut self, scroll: f32) {
        self.distance = (self.distance * (1.0 - scroll * 0.0015)).clamp(40.0, 8_000.0);
    }

    pub(crate) fn fit(&mut self) {
        let proj = self.projection;
        *self = Camera::default();
        self.projection = proj;
    }

    pub(crate) fn frame(&mut self, center: Vec3, radius: f32) {
        self.yaw = 45.0_f32.to_radians();
        self.pitch = 22.0_f32.to_radians();
        self.target = center;
        let half_fov = (self.fov * 0.5).tan().max(0.05);
        self.distance = (radius / half_fov * 1.18).clamp(80.0, 8_000.0);
    }

    pub(crate) fn frame_keeping_angles(&mut self, center: Vec3, radius: f32) {
        self.target = center;
        let half_fov = (self.fov * 0.5).tan().max(0.05);
        self.distance = (radius / half_fov * 1.18).clamp(80.0, 8_000.0);
    }

    /// Vista axial mirando directamente hacia la boca de succión a lo largo del eje Z.
    pub(crate) fn view_axial(&mut self) {
        self.yaw = 0.0;
        self.pitch = 88.5_f32.to_radians();
    }

    /// Vista meridional lateral perpendicular al eje Z.
    pub(crate) fn view_meridional(&mut self) {
        self.yaw = 90.0_f32.to_radians();
        self.pitch = 0.0;
    }

    /// Vista en planta del impulsor (plano XY con el eje X a la derecha).
    pub(crate) fn view_plan(&mut self) {
        self.yaw = -90.0_f32.to_radians();
        self.pitch = 88.5_f32.to_radians();
    }

    /// Vista isométrica estándar mirando hacia la boca de succión.
    pub(crate) fn view_iso(&mut self) {
        self.yaw = 45.0_f32.to_radians();
        self.pitch = 26.0_f32.to_radians();
    }

    /// Base de la vista: adelante, derecha y arriba. La derecha cae en Y si
    /// la cámara mira en el eje Z.
    pub(crate) fn view_basis(&self) -> (Vec3, Vec3, Vec3) {
        let forward = (self.target - self.eye()).normalize_or_zero();
        let mut right = forward.cross(SCREEN_UP);
        if right.length_squared() < 1.0e-4 {
            right = Vec3::Y;
        }
        let right = right.normalize_or_zero();
        let up = right.cross(forward).normalize_or_zero();
        (forward, right, up)
    }

    /// Proyección del eje en la pantalla, sin normalizar. El módulo es el
    /// escorzo: un eje que entra en la cámara queda corto.
    pub(crate) fn axis_on_screen(&self, axis: Vec3) -> egui::Vec2 {
        let (_, right, up) = self.view_basis();
        egui::vec2(axis.dot(right), -axis.dot(up))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orbit_changes_the_eye_and_zoom_keeps_a_sane_range() {
        let mut camera = Camera::default();
        let eye = camera.eye();
        camera.orbit(egui::vec2(120.0, 40.0));
        assert_ne!(camera.eye(), eye);
        camera.zoom(10_000.0);
        assert!(camera.distance >= 40.0);
        camera.zoom(-10_000.0);
        assert!(camera.distance <= 8_000.0);
    }

    #[test]
    fn fit_returns_to_the_iso_view() {
        let mut camera = Camera::default();
        camera.orbit(egui::vec2(300.0, 100.0));
        camera.zoom(500.0);
        camera.fit();
        assert_eq!(camera.distance, 1100.0);
        assert_eq!(camera.target, Vec3::ZERO);
    }

    #[test]
    fn the_iso_view_keeps_each_axis_its_own_length() {
        let camera = Camera::default();
        let x = camera.axis_on_screen(Vec3::X).length();
        let y = camera.axis_on_screen(Vec3::Y).length();
        let z = camera.axis_on_screen(Vec3::Z).length();
        assert!((x - y).abs() < 0.02, "x={x} y={y}");
        assert!((z - x).abs() > 0.05, "z={z} x={x}");
        for length in [x, y, z] {
            assert!(length < 1.05, "{length}");
            assert!(length > 0.5, "{length}");
        }
    }

    #[test]
    fn an_axis_pointing_at_the_camera_collapses() {
        let camera = Camera {
            pitch: 89.0_f32.to_radians(),
            yaw: 0.0,
            ..Camera::default()
        };
        let z = camera.axis_on_screen(Vec3::Z).length();
        assert!(z < 0.08, "{z}");
    }

    #[test]
    fn center_pick_ray_points_at_target_in_both_projections() {
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(800.0, 600.0));
        for projection in [Projection::Perspective, Projection::Orthographic] {
            let mut cam = Camera {
                projection,
                ..Camera::default()
            };
            cam.frame(Vec3::new(0.0, 0.0, 35.0), 120.0);
            let (origin, dir) = cam.pick_ray(rect, rect.center());
            let to_target = (cam.target - origin).normalize();
            assert!((dir.dot(to_target) - 1.0).abs() < 1e-4, "{projection:?}");
        }
    }
}
