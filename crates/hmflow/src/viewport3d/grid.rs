//! Rejilla y ejes del visor vacío.

use bytemuck::{Pod, Zeroable};

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct Vertex {
    pub position: [f32; 3],
    pub color: [f32; 3],
}

pub(crate) fn vertices() -> Vec<Vertex> {
    let grid = [0.19, 0.22, 0.25];
    let grid_strong = [0.27, 0.31, 0.35];
    let mut out = Vec::new();
    let half = 600.0;
    let step = 50.0;
    let mut value: f32 = -half;
    while value <= half {
        let strong = value.abs() < 0.1;
        let color = if strong { grid_strong } else { grid };
        out.push(Vertex {
            position: [-half, value, 0.0],
            color,
        });
        out.push(Vertex {
            position: [half, value, 0.0],
            color,
        });
        out.push(Vertex {
            position: [value, -half, 0.0],
            color,
        });
        out.push(Vertex {
            position: [value, half, 0.0],
            color,
        });
        value += step;
    }
    // Ejes positivos.
    out.push(Vertex {
        position: [0.0, 0.0, 0.0],
        color: [0.89, 0.38, 0.33],
    });
    out.push(Vertex {
        position: [360.0, 0.0, 0.0],
        color: [0.89, 0.38, 0.33],
    });
    out.push(Vertex {
        position: [0.0, 0.0, 0.0],
        color: [0.36, 0.73, 0.48],
    });
    out.push(Vertex {
        position: [0.0, 360.0, 0.0],
        color: [0.36, 0.73, 0.48],
    });
    out.push(Vertex {
        position: [0.0, 0.0, 0.0],
        color: [0.34, 0.57, 0.89],
    });
    out.push(Vertex {
        position: [0.0, 0.0, 360.0],
        color: [0.34, 0.57, 0.89],
    });
    out
}
