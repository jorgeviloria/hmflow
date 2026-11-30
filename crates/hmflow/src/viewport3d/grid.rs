//! Rejilla del plano de referencia del visor.

use bytemuck::{Pod, Zeroable};

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct Vertex {
    pub position: [f32; 3],
    pub color: [f32; 4],
}

pub(crate) fn vertices() -> Vec<Vertex> {
    let base = [0.34, 0.39, 0.45];
    let mut out = Vec::new();
    let half = 800.0;
    let step = 50.0;
    let alpha = |distance: f32| {
        let normalized = (distance / half).clamp(0.0, 1.0);
        (0.30 * (1.0 - normalized * normalized * 0.82)).max(0.02)
    };
    let mut value: f32 = -half;
    while value <= half {
        let horizontal = alpha(value.abs());
        out.push(Vertex {
            position: [-half, value, 0.0],
            color: [base[0], base[1], base[2], horizontal],
        });
        out.push(Vertex {
            position: [half, value, 0.0],
            color: [base[0], base[1], base[2], horizontal],
        });
        let vertical = alpha(value.abs());
        out.push(Vertex {
            position: [value, -half, 0.0],
            color: [base[0], base[1], base[2], vertical],
        });
        out.push(Vertex {
            position: [value, half, 0.0],
            color: [base[0], base[1], base[2], vertical],
        });
        value += step;
    }
    out
}
