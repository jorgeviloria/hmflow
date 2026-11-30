//! Solución axisimétrica por elementos finitos bilineales.

use crate::DesignError;

/// Solución del flujo potencial meridional sobre una malla estructurada:
/// `psi` en cada nodo `(station, span)` y el factor de velocidad meridional
/// bruta `|∇_mm ψ| / (2π · r_mm) · 10⁶` (multiplicar por `Qth` en m³/s da
/// `cm_bruto` en m/s) en el centro de cada celda `(element_station, cell)`.
pub(super) struct PotentialSolution {
    pub psi: Vec<f64>,
    pub cell_cm_factor: Vec<f64>,
}

/// ψ es el caudal acumulado normalizado por Qth. La continuidad queda
/// satisfecha al definir (c_z, c_r) ∝ (∂rψ, -∂zψ)/(r ε), con fracción
/// abierta ε. La irrotacionalidad da ∇·(∇ψ/(r ε)) = 0.
pub(super) fn solve(
    stations: usize,
    cells: usize,
    point: impl Fn(usize, usize) -> [f64; 2],
    open_fraction: impl Fn(usize, usize) -> f64,
) -> Result<PotentialSolution, DesignError> {
    let interior = cells - 1;
    let size = stations * interior;
    let bandwidth = cells;
    let mut matrix = vec![0.0; size * (bandwidth + 1)];
    let mut rhs = vec![0.0; size];
    let row = |station, span| station * interior + span - 1;
    let matrix_index = |i, j| i * (bandwidth + 1) + i - j;
    let mut previous: Vec<_> = (0..=cells).map(|span| point(0, span)).collect();

    // ψ = 0 en el cubo y ψ = 1 en la tapa. La condición natural
    // ∂nψ = 0 en entrada y salida impone allí velocidad normal a la frontera.
    for station in 1..stations {
        let next: Vec<_> = (0..=cells).map(|span| point(station, span)).collect();
        for i in 0..cells {
            let corners = [previous[i], next[i], next[i + 1], previous[i + 1]];
            let nodes = [
                (station - 1, i),
                (station, i),
                (station, i + 1),
                (station - 1, i + 1),
            ];
            let left = open_fraction(station - 1, i);
            let right = open_fraction(station, i);
            let element = stiffness(corners, left, right).ok_or_else(|| {
                input_error(format!(
                    "celda degenerada en la estación {station}, franja {}",
                    i + 1
                ))
            })?;
            for (a, &(s, span)) in nodes.iter().enumerate() {
                if span == 0 || span == cells {
                    continue;
                }
                let j = row(s, span);
                for (b, &(other_s, other_span)) in nodes.iter().enumerate() {
                    if other_span == cells {
                        rhs[j] -= element[a][b];
                    } else if other_span != 0 {
                        let k = row(other_s, other_span);
                        if k <= j {
                            matrix[matrix_index(j, k)] += element[a][b];
                        }
                    }
                }
            }
        }
        previous = next;
    }
    cholesky(&mut matrix, &mut rhs, bandwidth)
        .ok_or_else(|| input_error("no se pudo resolver el sistema elíptico"))?;
    let mut psi = Vec::with_capacity(stations * (cells + 1));
    for (station, row) in rhs.chunks_exact(interior).enumerate() {
        psi.push(0.0);
        psi.extend_from_slice(row);
        psi.push(1.0);
        if psi[station * (cells + 1)..]
            .windows(2)
            .any(|pair| !pair[1].is_finite() || pair[1] <= pair[0])
        {
            return Err(input_error(format!(
                "el caudal acumulado pierde monotonía en la estación {}",
                station + 1
            )));
        }
    }

    // Gradiente superconvergente en el centro (0.5, 0.5) de cada elemento:
    // cm_bruto = Qth · |∇_mm ψ| · 10⁶ / (2π · r_mm).
    let stride = cells + 1;
    let mut cell_cm_factor = Vec::with_capacity((stations - 1) * cells);
    let mut previous: Vec<_> = (0..=cells).map(|span| point(0, span)).collect();
    for station in 1..stations {
        let next: Vec<_> = (0..=cells).map(|span| point(station, span)).collect();
        let prev_psi = &psi[(station - 1) * stride..station * stride];
        let next_psi = &psi[station * stride..(station + 1) * stride];
        for i in 0..cells {
            let corners = [previous[i], next[i], next[i + 1], previous[i + 1]];
            let values = [prev_psi[i], next_psi[i], next_psi[i + 1], prev_psi[i + 1]];
            let factor = cell_center_cm_factor(corners, values).ok_or_else(|| {
                input_error(format!(
                    "velocidad meridional no finita en la estación {station}, franja {}",
                    i + 1
                ))
            })?;
            cell_cm_factor.push(factor);
        }
        previous = next;
    }

    Ok(PotentialSolution {
        psi,
        cell_cm_factor,
    })
}

fn cell_center_cm_factor(corners: [[f64; 2]; 4], values: [f64; 4]) -> Option<f64> {
    let da = [-0.5, 0.5, 0.5, -0.5];
    let db = [-0.5, -0.5, 0.5, 0.5];
    let radius = 0.25 * (corners[0][1] + corners[1][1] + corners[2][1] + corners[3][1]);
    let za: f64 = corners.iter().zip(da).map(|(p, w)| p[0] * w).sum();
    let zb: f64 = corners.iter().zip(db).map(|(p, w)| p[0] * w).sum();
    let ra: f64 = corners.iter().zip(da).map(|(p, w)| p[1] * w).sum();
    let rb: f64 = corners.iter().zip(db).map(|(p, w)| p[1] * w).sum();
    let det = za * rb - zb * ra;
    if !det.is_finite() || det <= 0.0 || !radius.is_finite() || radius <= 0.0 {
        return None;
    }
    let psi_a: f64 = values.iter().zip(da).map(|(v, w)| v * w).sum();
    let psi_b: f64 = values.iter().zip(db).map(|(v, w)| v * w).sum();
    let dpsi_dz = (rb * psi_a - ra * psi_b) / det;
    let dpsi_dr = (za * psi_b - zb * psi_a) / det;
    let grad = dpsi_dz.hypot(dpsi_dr);
    let factor = 1.0e6 * grad / (std::f64::consts::TAU * radius);
    factor.is_finite().then_some(factor)
}

fn input_error(detail: impl std::fmt::Display) -> DesignError {
    DesignError::Input(format!("flujo potencial meridional: {detail}"))
}

fn stiffness(corners: [[f64; 2]; 4], open_in: f64, open_out: f64) -> Option<[[f64; 4]; 4]> {
    // Cuadratura de Gauss 2×2 en el elemento de referencia [0, 1]².
    let gauss = [0.211_324_865_405_187_13, 0.788_675_134_594_812_9];
    let mut element = [[0.0; 4]; 4];
    for a in gauss {
        let open = open_in + a * (open_out - open_in);
        for b in gauss {
            let shape = [(1.0 - a) * (1.0 - b), a * (1.0 - b), a * b, (1.0 - a) * b];
            let da = [b - 1.0, 1.0 - b, b, -b];
            let db = [a - 1.0, -a, a, 1.0 - a];
            let interpolate = |weights: [f64; 4], axis: usize| {
                corners
                    .iter()
                    .zip(weights)
                    .map(|(p, w)| p[axis] * w)
                    .sum::<f64>()
            };
            let radius = interpolate(shape, 1);
            let za = interpolate(da, 0);
            let zb = interpolate(db, 0);
            let ra = interpolate(da, 1);
            let rb = interpolate(db, 1);
            let det = za * rb - zb * ra;
            if !det.is_finite()
                || det <= 0.0
                || !radius.is_finite()
                || radius <= 0.0
                || !open.is_finite()
                || open <= 0.0
            {
                return None;
            }
            let grad_z = std::array::from_fn::<_, 4, _>(|i| rb * da[i] - ra * db[i]);
            let grad_r = std::array::from_fn::<_, 4, _>(|i| za * db[i] - zb * da[i]);
            let weight = 0.25 / (det * radius * open);
            for i in 0..4 {
                for j in 0..4 {
                    element[i][j] += weight * (grad_z[i] * grad_z[j] + grad_r[i] * grad_r[j]);
                }
            }
        }
    }
    Some(element)
}

/// Factoriza la banda inferior in situ y sustituye en ambos sentidos.
fn cholesky(matrix: &mut [f64], rhs: &mut [f64], bandwidth: usize) -> Option<()> {
    let stride = bandwidth + 1;
    let index = |i, j| i * stride + i - j;
    for i in 0..rhs.len() {
        let start = i.saturating_sub(bandwidth);
        for j in start..=i {
            let mut value = matrix[index(i, j)];
            for k in start..j {
                value -= matrix[index(i, k)] * matrix[index(j, k)];
            }
            matrix[index(i, j)] = if j == i {
                if !value.is_finite() || value <= 0.0 {
                    return None;
                }
                value.sqrt()
            } else {
                value / matrix[index(j, j)]
            };
        }
        for j in start..i {
            rhs[i] -= matrix[index(i, j)] * rhs[j];
        }
        rhs[i] /= matrix[index(i, i)];
    }
    for i in (0..rhs.len()).rev() {
        for j in i + 1..=(i + bandwidth).min(rhs.len() - 1) {
            rhs[i] -= matrix[index(j, i)] * rhs[j];
        }
        rhs[i] /= matrix[index(i, i)];
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::solve;

    #[test]
    fn axial_annulus_converges_to_uniform_velocity() {
        let error = |stations, cells| {
            let point = |s, i| {
                [
                    10.0 * s as f64 / (stations - 1) as f64,
                    2.0 + i as f64 / cells as f64,
                ]
            };
            let solved = solve(stations, cells, point, |_, _| 1.0).unwrap();
            let expected_factor =
                1.0e6 / (std::f64::consts::PI * (3.0_f64.powi(2) - 2.0_f64.powi(2)));
            for &factor in &solved.cell_cm_factor {
                assert!(
                    (factor / expected_factor - 1.0).abs() < 1e-4,
                    "{factor} vs {expected_factor}"
                );
            }
            solved
                .psi
                .chunks_exact(cells + 1)
                .flat_map(|section| section.iter().enumerate())
                .map(|(i, value)| {
                    let r = point(0, i)[1];
                    (value - (r * r - 4.0) / 5.0).abs()
                })
                .fold(0.0, f64::max)
        };
        let coarse = error(9, 8);
        let fine = error(17, 16);
        assert!(fine < coarse / 3.0 && fine < 1e-4);
    }
}
