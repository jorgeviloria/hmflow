//! Cámara orbital del visor 3D.

use eframe::egui;
use glam::{Mat4, Vec3};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Camera {
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub target: Vec3,
    pub fov: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            yaw: 45.0_f32.to_radians(),
            pitch: 28.0_f32.to_radians(),
            distance: 1100.0,
            target: Vec3::ZERO,
            fov: 45.0_f32.to_radians(),
        }
    }
}

impl Camera {
    pub(crate) fn eye(&self) -> Vec3 {
        let cos_pitch = self.pitch.cos();
        self.target
            + Vec3::new(
                self.distance * cos_pitch * self.yaw.cos(),
                self.distance * cos_pitch * self.yaw.sin(),
                self.distance * self.pitch.sin(),
            )
    }

    pub(crate) fn view_proj(&self, aspect: f32) -> Mat4 {
        let aspect = aspect.max(0.01);
        let view = Mat4::look_at_rh(self.eye(), self.target, Vec3::Z);
        let proj = Mat4::perspective_rh(self.fov, aspect, 1.0, 20_000.0);
        proj * view
    }

    pub(crate) fn orbit(&mut self, delta: egui::Vec2) {
        self.yaw -= delta.x * 0.008;
        self.pitch =
            (self.pitch + delta.y * 0.008).clamp(-89.0_f32.to_radians(), 89.0_f32.to_radians());
    }

    pub(crate) fn pan(&mut self, delta: egui::Vec2, aspect: f32) {
        let forward = (self.target - self.eye()).normalize();
        let right = forward.cross(Vec3::Z).normalize();
        let up = right.cross(forward).normalize();
        let scale = self.distance * 0.0015 * aspect.max(0.5);
        self.target += right * (-delta.x * scale) + up * (delta.y * scale);
    }

    pub(crate) fn zoom(&mut self, scroll: f32) {
        self.distance = (self.distance * (1.0 - scroll * 0.0015)).clamp(40.0, 8_000.0);
    }

    pub(crate) fn fit(&mut self) {
        *self = Camera::default();
    }

    pub(crate) fn frame(&mut self, center: Vec3, radius: f32) {
        self.yaw = 45.0_f32.to_radians();
        self.pitch = 22.0_f32.to_radians();
        self.target = center;
        let half_fov = (self.fov * 0.5).tan().max(0.05);
        self.distance = (radius / half_fov * 1.18).clamp(150.0, 8_000.0);
    }

    pub(crate) fn home(&mut self) {
        self.target = Vec3::ZERO;
    }

    /// Base de la vista: adelante, derecha y arriba. La derecha cae en Y si
    /// la cámara mira en el eje Z.
    pub(crate) fn view_basis(&self) -> (Vec3, Vec3, Vec3) {
        let forward = (self.target - self.eye()).normalize_or_zero();
        let mut right = forward.cross(Vec3::Z);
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
}
