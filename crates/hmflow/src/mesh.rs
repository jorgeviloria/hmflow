//! Superficies procedurales del rodete a partir del corte meridional del motor.
//!
//! Fase 1: solo el rodete —tapas, cubo y álabes— como superficies abiertas.
//! mecánico llegan en fases posteriores. Las tapas salen de las curvas
//! meridionales que calcula `hm-design`; los álabes, de su línea media: la
//! cilíndrica de la tapa por debajo de nq 40 y las tres fibras —cubo, media
//! y tapa— por encima, enlazadas fibra a fibra en cada estación meridional.
//! El espesor dibujado es `thickness` de cada punto, desplazado en la normal
//! a la línea media; el nominal de mecánica solo queda como recurso cuando
//! el punto no trae metal.

use std::f32::consts::TAU;

use bytemuck::{Pod, Zeroable};
use glam::{DVec2, Vec3};
use hm_design::DesignResult;
use hm_design::blade_edges::BladeEdges;
use hm_design::geometry::{Fiber, FiberCamber, Geometry, developed_chord};
use hm_design::mechanics::Mechanics;
use hm_design::meridian::{ChannelStation, MeridionalModel};
use hm_design::special_rotor::{PolarPoint, RotorGeometry};

mod edge_guides;
mod inlet;
mod outlet;
#[cfg(test)]
pub(crate) mod step_audit;
pub(crate) use edge_guides::{BladeEnd, EdgeGuides};
pub(crate) use outlet::OutletSection;

const SHROUD: [f32; 4] = [0.28, 0.66, 0.64, 1.0];
const HUB: [f32; 4] = [0.72, 0.44, 0.24, 1.0];
const BLADE_PS: [f32; 4] = [0.80, 0.50, 0.27, 1.0];
const BLADE_SS: [f32; 4] = [0.80, 0.50, 0.27, 1.0];
/// Canto del álabe: la cara plana del borde romo, un tono más oscuro.
const BLADE_EDGE: [f32; 4] = [0.64, 0.38, 0.19, 1.0];

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct MeshVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 4],
}

pub(crate) struct ImpellerMesh {
    pub vertices: Vec<MeshVertex>,
    pub indices: Vec<u32>,
    pub center: Vec3,
    pub radius: f32,
    blade_lines: Vec<(Option<Fiber>, Vec<Vec3>)>,
    pub(crate) edge_guides: [EdgeGuides; 2],
    pub(crate) blade_index_start: u32,
    pub(crate) outlet_sections: Vec<OutletSection>,
    blade_pitch: f32,
    frame: Option<Frame>,
    metal: Option<BladeMetal>,
    /// Rejilla de metal del álabe (incluyendo álabes 3D por fibras) para SolidCore.
    cad_metal: Option<BladeMetal>,
}

#[derive(Clone)]
struct BladeMetal {
    frame: Frame,
    pressure: Vec<Vec3>,
    suction: Vec<Vec3>,
    span: usize,
}

impl ImpellerMesh {
    pub(crate) fn has_step_profiles(&self) -> bool {
        self.metal.is_some()
    }

    /// Si la malla dispone de rejillas de metal de presión/succión para SolidCore
    /// (tanto álabes cilíndricos como álabes 3D por fibras / semiaxiales).
    pub(crate) fn has_solidcore_profiles(&self) -> bool {
        self.metal.is_some() || self.cad_metal.is_some()
    }

    /// Transforma un punto del marco histórico de la malla procedural al marco
    /// canónico del visor CAD (eje del rodete en Z, unidades en mm).
    pub(crate) fn to_canonical_z(&self, point: Vec3) -> Vec3 {
        match self.frame {
            Some(frame) => Vec3::new(point.y, point.z - frame.center_z, frame.z_mid - point.x),
            None => Vec3::new(point.y, point.z, -point.x),
        }
    }

    /// Transforma una normal de la malla procedural al marco canónico en eje Z.
    pub(crate) fn normal_to_canonical_z(&self, normal: Vec3) -> Vec3 {
        Vec3::new(normal.y, normal.z, -normal.x).normalize_or_zero()
    }

    /// Construye el sólido B-Rep del impulsor en SolidCore (marco canónico eje Z)
    /// conservando la identidad semántica de cada cara.
    pub(crate) fn build_solidcore_impeller(
        &self,
        material: &hm_design::material::ImpellerMaterial,
        count: u32,
        chord_stride: usize,
    ) -> Result<hm_cad_solidcore::impeller::ImpellerSolid, String> {
        use hm_cad_solidcore::impeller::{Blade, CurveSpan, ImpellerInput, ImpellerSolid, Section};

        let metal = self
            .metal
            .as_ref()
            .or(self.cad_metal.as_ref())
            .ok_or_else(|| {
                "La construcción CAD en SolidCore requiere perfiles de metal del álabe.".to_string()
            })?;
        let stride = chord_stride.max(1);
        let stock = [&metal.pressure, &metal.suction].iter().all(|face| {
            face[face.len() - metal.span..].iter().all(|&p| {
                (outlet::radius(&metal.frame, p) - f64::from(metal.frame.outlet_radius)).abs()
                    < 0.02
            })
        });
        let convert = |face: &[Vec3], other: &[Vec3]| {
            let chunks: Vec<&[Vec3]> = face.chunks_exact(metal.span).collect();
            let other_chunks: Vec<&[Vec3]> = other.chunks_exact(metal.span).collect();
            let last_index = chunks.len() - 1;
            let mid = metal.span / 2;
            let rounded_le = chunks[0][mid].distance(other_chunks[0][mid]) <= 0.05;
            let rounded_te =
                chunks[last_index][mid].distance(other_chunks[last_index][mid]) <= 0.05;
            let mut kept_indices = Vec::with_capacity(chunks.len());
            kept_indices.push(0usize);
            let mut last_kept = 0usize;
            let mut arc_from_le = 0.0_f32;
            let mut arc_from_te = vec![0.0_f32; chunks.len()];
            for i in (0..last_index).rev() {
                let c0 = (chunks[i][mid] + other_chunks[i][mid]) * 0.5;
                let c1 = (chunks[i + 1][mid] + other_chunks[i + 1][mid]) * 0.5;
                arc_from_te[i] = arc_from_te[i + 1] + c0.distance(c1);
            }
            for index in 1..last_index {
                let c_prev = (chunks[index - 1][mid] + other_chunks[index - 1][mid]) * 0.5;
                let c_cur = (chunks[index][mid] + other_chunks[index][mid]) * 0.5;
                arc_from_le += c_cur.distance(c_prev);
                let in_rounded_le = rounded_le && arc_from_le <= 6.0;
                let in_rounded_te = rounded_te && arc_from_te[index] <= 6.0;
                let keep = if in_rounded_le || in_rounded_te {
                    // En la nariz redondeada (primeros 6 mm) mantenemos pasos de ~0,65 mm
                    // para capturar Bézier/Elipse sin sobrecargar el cuerpo del álabe de nudos.
                    let dp = chunks[index][mid].distance(chunks[last_kept][mid]);
                    let ds = other_chunks[index][mid].distance(other_chunks[last_kept][mid]);
                    dp.max(ds) >= 0.65 && arc_from_te[index] >= 0.45
                } else {
                    index % stride == 0 && arc_from_te[index] >= 1.5
                };
                if keep {
                    kept_indices.push(index);
                    last_kept = index;
                }
            }
            kept_indices.push(last_index);
            let mut rows: Vec<Vec<Vec3>> =
                kept_indices.iter().map(|&i| chunks[i].to_vec()).collect();
            let last = rows.last().unwrap();
            let before = &rows[rows.len() - 2];
            if stock {
                let stock_row = last
                    .iter()
                    .zip(before)
                    .map(|(&p, &q)| {
                        let dr = outlet::radius(&metal.frame, p) - outlet::radius(&metal.frame, q);
                        p + (p - q) * (0.6 / dr.max(0.05)).min(2.0) as f32
                    })
                    .collect();
                rows.push(stock_row);
            }
            let mut output = Vec::with_capacity(rows.len() * (metal.span + 2));
            let other_rows: Vec<Vec<Vec3>> = {
                let mut r: Vec<Vec<Vec3>> = kept_indices
                    .iter()
                    .map(|&i| other_chunks[i].to_vec())
                    .collect();
                if stock {
                    let o_last = r.last().unwrap();
                    let o_before = &r[r.len() - 2];
                    let o_stock = o_last
                        .iter()
                        .zip(o_before)
                        .map(|(&p, &q)| {
                            let dr =
                                outlet::radius(&metal.frame, p) - outlet::radius(&metal.frame, q);
                            p + (p - q) * (0.6 / dr.max(0.05)).min(2.0) as f32
                        })
                        .collect();
                    r.push(o_stock);
                }
                r
            };
            for (row, o_row) in rows.into_iter().zip(other_rows) {
                let mut clean_row = row;
                let (root, tip) = if clean_row.len() >= 4 {
                    // Las filas interiores `1..span-1` conservan la superficie hidráulica pura sin
                    // el acodamiento de `wall_contact` en el labio `z = 0` de la boca de succión.
                    // Continuamos suavemente la superficie en ambos extremos con paso uniforme (~2×)
                    // para atravesar `HubWall` y `ShroudWall` limpiamente sin ondas cúbicas ni
                    // aristas tangentes al borde `z = 0`.
                    let d_hub = clean_row[1] - clean_row[2];
                    let d_shroud = clean_row[clean_row.len() - 2] - clean_row[clean_row.len() - 3];
                    let n = clean_row.len();
                    clean_row[0] = clean_row[1] + d_hub;
                    clean_row[n - 1] = clean_row[n - 2] + d_shroud;
                    let scale_hub = (4.0 / d_hub.length().max(0.5)).clamp(1.5, 4.0);
                    let scale_shroud = (4.0 / d_shroud.length().max(0.5)).clamp(1.5, 4.0);
                    let mut root = clean_row[0] + d_hub * scale_hub;
                    // Salvaguarda: la extensión de raíz nunca debe cruzar el eje (r ≥ 1 mm).
                    let r_root = outlet::radius(&metal.frame, root);
                    let r_hub0 = outlet::radius(&metal.frame, clean_row[0]);
                    if r_root < 1.0 && r_hub0 > 1.0 {
                        let frac = ((r_hub0 - 1.0) / (r_hub0 - r_root).max(1.0e-6)).clamp(0.0, 1.0)
                            as f32;
                        root = clean_row[0] + (root - clean_row[0]) * frac;
                    }
                    (root, clean_row[n - 1] + d_shroud * scale_shroud)
                } else {
                    let hub = clean_row[0];
                    let shroud = clean_row[clean_row.len() - 1];
                    let hub_mid = (hub + o_row[0]) * 0.5;
                    let shroud_mid = (shroud + o_row[o_row.len() - 1]) * 0.5;
                    let across = (shroud_mid - hub_mid).normalize_or_zero();
                    let overlap = (0.4 * hub_mid.distance(shroud_mid)).max(2.0);
                    (hub - across * overlap, shroud + across * overlap)
                };
                output.extend(
                    std::iter::once(root)
                        .chain(clean_row.iter().copied())
                        .chain([tip])
                        .map(|p| {
                            [
                                f64::from(p.y),
                                f64::from(p.z - metal.frame.center_z),
                                f64::from(metal.frame.z_mid - p.x),
                            ]
                        }),
                );
            }
            output
        };
        let (pressure, suction) = (
            convert(&metal.pressure, &metal.suction),
            convert(&metal.suction, &metal.pressure),
        );
        let map_spans = |spans: &[hm_geometry::material_profile::CurveSpan]| -> Vec<CurveSpan> {
            spans
                .iter()
                .map(|s| CurveSpan {
                    end: s.end,
                    arc_midpoint: s.arc_midpoint,
                })
                .collect()
        };
        let hub_face_spans = map_spans(&material.hub.face_spans);
        let hub_inlet_spans = map_spans(&material.hub.inlet_spans);
        let shroud_face_spans = map_spans(&material.shroud.face_spans);
        let shroud_inlet_spans = map_spans(&material.shroud.inlet_spans);

        let input = ImpellerInput {
            hub: Section {
                wall: &material.hub.wall,
                outer: &material.hub.outer,
                inlet: &material.hub.inlet,
                face_spans: &hub_face_spans,
                inlet_spans: &hub_inlet_spans,
            },
            shroud: Section {
                wall: &material.shroud.wall,
                outer: &material.shroud.outer,
                inlet: &material.shroud.inlet,
                face_spans: &shroud_face_spans,
                inlet_spans: &shroud_inlet_spans,
            },
            blade: Blade {
                pressure: &pressure,
                suction: &suction,
                span: metal.span + 2,
                count,
            },
            outlet_radius_mm: material.outlet_radius_mm,
            leading_edge_cut: None,
        };
        ImpellerSolid::build(&input).map_err(|e| e.to_string())
    }

    /// Construye el sólido B-Rep del impulsor en SolidCore directamente desde
    /// [`hm_design::blade_loft::BladeLoftSpec`] en `f64` puro (sin pasar por la malla visual `f32`).
    pub(crate) fn build_solidcore_impeller_from_loft(
        loft: &hm_design::blade_loft::BladeLoftSpec,
        material: &hm_design::material::ImpellerMaterial,
    ) -> Result<hm_cad_solidcore::impeller::ImpellerSolid, String> {
        use hm_cad_solidcore::impeller::{Blade, CurveSpan, ImpellerInput, ImpellerSolid, Section};

        let overlap = (material.hub.wall.last().map_or(4.0, |p| p[1]) * 0.04).clamp(3.0, 8.0);
        let grid = loft
            .to_cad_grid(overlap)
            .map_err(|error| error.to_string())?;
        let map_spans = |spans: &[hm_geometry::material_profile::CurveSpan]| -> Vec<CurveSpan> {
            spans
                .iter()
                .map(|s| CurveSpan {
                    end: s.end,
                    arc_midpoint: s.arc_midpoint,
                })
                .collect()
        };
        let hub_face_spans = map_spans(&material.hub.face_spans);
        let hub_inlet_spans = map_spans(&material.hub.inlet_spans);
        let shroud_face_spans = map_spans(&material.shroud.face_spans);
        let shroud_inlet_spans = map_spans(&material.shroud.inlet_spans);
        let input = ImpellerInput {
            hub: Section {
                wall: &material.hub.wall,
                outer: &material.hub.outer,
                inlet: &material.hub.inlet,
                face_spans: &hub_face_spans,
                inlet_spans: &hub_inlet_spans,
            },
            shroud: Section {
                wall: &material.shroud.wall,
                outer: &material.shroud.outer,
                inlet: &material.shroud.inlet,
                face_spans: &shroud_face_spans,
                inlet_spans: &shroud_inlet_spans,
            },
            blade: Blade {
                pressure: &grid.pressure,
                suction: &grid.suction,
                span: grid.span,
                count: loft.blade_count,
            },
            outlet_radius_mm: material.outlet_radius_mm,
            leading_edge_cut: loft.inclined_leading_cut(),
        };
        ImpellerSolid::build(&input).map_err(|e| e.to_string())
    }

    /// Construye el sólido B-Rep de un rodete especial (`Barske`, `Axial` o `Inducer`) en
    /// SolidCore directamente desde [`hm_design::special_rotor::RotorGeometry::to_blade_loft`] (`f64`).
    pub(crate) fn build_solidcore_special_rotor(
        rotor: hm_design::SpecialRotor,
    ) -> Result<
        (
            hm_design::blade_loft::BladeLoftSpec,
            hm_cad_solidcore::impeller::ImpellerSolid,
        ),
        String,
    > {
        use hm_cad_solidcore::impeller::{Blade, ImpellerSolid, OpenRotorInput};
        use hm_design::{RotorLaw, special_rotor};

        let geometry = special_rotor::build(rotor)?;
        let is_barske = rotor.law == RotorLaw::Barske;
        let loft = geometry.to_blade_loft(rotor.blade_count, is_barske);

        let outer = rotor.diameter_mm * 0.5;
        let inner = rotor.inner_diameter_mm * 0.5;
        let n_st = loft.spans[0].pressure.len();

        let sampled_stations = |stride: usize| -> Vec<usize> {
            let mut idx: Vec<usize> = (0..n_st).step_by(stride.max(1)).collect();
            if idx.last().copied() != Some(n_st - 1) {
                idx.push(n_st - 1);
            }
            idx
        };

        let (flat_p, flat_s, cad_span, hub_z_min, hub_z_max, hub_radius) = if is_barske {
            // Barske: álabe radial recto (grado 1 en span).
            // span 0 está en z = length_mm (disco trasero) y span último en z = 0 (frente abierto).
            let stations = sampled_stations(8);
            let back_embed = (rotor.thickness_mm * 0.5).clamp(0.5, 4.0);
            let z_back = rotor.length_mm + back_embed;
            let z_front = 0.0;
            let span_last = loft.spans.len() - 1;
            let r_ext = outer + 2.0;

            let mut pressure = Vec::with_capacity((stations.len() + 1) * 2);
            let mut suction = Vec::with_capacity((stations.len() + 1) * 2);
            for &st in &stations {
                let pb = loft.spans[0].pressure[st];
                let sb = loft.spans[0].suction[st];
                let pf = loft.spans[span_last].pressure[st];
                let sf = loft.spans[span_last].suction[st];
                pressure.push([pb[0], pb[1], z_back]);
                pressure.push([pf[0], pf[1], z_front]);
                suction.push([sb[0], sb[1], z_back]);
                suction.push([sf[0], sf[1], z_front]);
            }
            // Estación exterior prolongada +2 mm más allá de D2/2 para recorte limpio del cilindro.
            let last_idx = *stations.last().expect("estación final");
            let pb = loft.spans[0].pressure[last_idx];
            let sb = loft.spans[0].suction[last_idx];
            let half = rotor.thickness_mm * 0.5;
            let x_ext = r_ext;
            let y_p = pb[1].signum() * half;
            let y_s = sb[1].signum() * half;
            pressure.push([x_ext, y_p, z_back]);
            pressure.push([x_ext, y_p, z_front]);
            suction.push([x_ext, y_s, z_back]);
            suction.push([x_ext, y_s, z_front]);

            (
                pressure,
                suction,
                2usize,
                rotor.length_mm,
                rotor.length_mm + rotor.thickness_mm,
                outer,
            )
        } else {
            // Axial e Inductor: cubo cilíndrico en r = inner, punta libre en r = outer.
            // Muestreamos 5 spans representativos + prolongación de raíz dentro del cubo
            // y prolongación de punta más allá de D2/2 para recorte limpio contra el cilindro exterior.
            let stations = sampled_stations(2);
            let n_spans = loft.spans.len();
            let base_spans: Vec<usize> = if n_spans >= 5 {
                vec![0, n_spans / 4, n_spans / 2, (3 * (n_spans - 1)) / 4, n_spans - 1]
            } else {
                (0..n_spans).collect()
            };
            let overlap_in = (inner * 0.25).clamp(1.2, 6.0).min((inner - 0.5).max(0.5));
            let overlap_out = (outer * 0.04).clamp(2.0, 6.0);
            let cad_span = base_spans.len() + 2;

            let extend_end = |a: [f64; 3], b: [f64; 3], dist: f64| -> [f64; 3] {
                let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                if len > 1e-9 {
                    let s = dist / len;
                    [a[0] - d[0] * s, a[1] - d[1] * s, a[2] - d[2] * s]
                } else {
                    a
                }
            };

            let mut pressure = Vec::with_capacity(stations.len() * cad_span);
            let mut suction = Vec::with_capacity(stations.len() * cad_span);
            let mut root_z_min = f64::INFINITY;
            let mut root_z_max = f64::NEG_INFINITY;
            for &st in &stations {
                let row_p: Vec<[f64; 3]> = base_spans
                    .iter()
                    .map(|&k| loft.spans[k].pressure[st])
                    .collect();
                let row_s: Vec<[f64; 3]> = base_spans
                    .iter()
                    .map(|&k| loft.spans[k].suction[st])
                    .collect();
                let root_p = extend_end(row_p[0], row_p[1], overlap_in);
                let root_s = extend_end(row_s[0], row_s[1], overlap_in);
                let tip_p = extend_end(
                    row_p[row_p.len() - 1],
                    row_p[row_p.len() - 2],
                    overlap_out,
                );
                let tip_s = extend_end(
                    row_s[row_s.len() - 1],
                    row_s[row_s.len() - 2],
                    overlap_out,
                );
                root_z_min = root_z_min.min(root_p[2]).min(root_s[2]);
                root_z_max = root_z_max.max(root_p[2]).max(root_s[2]);

                pressure.push(root_p);
                pressure.extend_from_slice(&row_p);
                pressure.push(tip_p);
                suction.push(root_s);
                suction.extend_from_slice(&row_s);
                suction.push(tip_s);
            }
            let hub_z_min = (-rotor.thickness_mm).min(root_z_min - 1.0);
            let hub_z_max = (rotor.length_mm + rotor.thickness_mm).max(root_z_max + 1.0);
            (pressure, suction, cad_span, hub_z_min, hub_z_max, inner)
        };

        let input = OpenRotorInput {
            hub_z_min_mm: hub_z_min,
            hub_z_max_mm: hub_z_max,
            hub_radius_mm: hub_radius,
            outlet_radius_mm: outer,
            blade: Blade {
                pressure: &flat_p,
                suction: &flat_s,
                span: cad_span,
                count: rotor.blade_count,
            },
        };
        let solid = ImpellerSolid::build_open_rotor(&input).map_err(|e| e.to_string())?;
        Ok((loft, solid))
    }

    /// Devuelve el contorno cerrado `[PS + LE + SS]` de cada span en marco canónico eje `Z`
    /// (mm, `f32`) para mostrar la capa «Perfiles por span» en el visor 3D (estilo CFturbo).
    pub(crate) fn span_profile_loops(&self) -> Vec<(f32, Vec<[f32; 3]>)> {
        let Some(metal) = self.metal.as_ref().or(self.cad_metal.as_ref()) else {
            return Vec::new();
        };
        let span = metal.span;
        if span < 2 || metal.pressure.len() != metal.suction.len() || metal.pressure.len() % span != 0
        {
            return Vec::new();
        }
        let stations = metal.pressure.len() / span;
        if stations < 2 {
            return Vec::new();
        }
        let row_indices: Vec<usize> = if span == 2 {
            vec![0, 1]
        } else {
            let mut rows = Vec::with_capacity(5);
            for k in 0..5 {
                let row = (k * (span - 1) + 2) / 4;
                if rows.last().copied() != Some(row) {
                    rows.push(row);
                }
            }
            rows
        };
        let mut loops = Vec::with_capacity(row_indices.len());
        for row in row_indices {
            let frac = row as f32 / (span - 1) as f32;
            let mut pts = Vec::with_capacity(stations * 2 + 1);
            for st in 0..stations {
                let p = self.to_canonical_z(metal.pressure[st * span + row]);
                pts.push(p.to_array());
            }
            for st in (0..stations).rev() {
                let s = self.to_canonical_z(metal.suction[st * span + row]);
                pts.push(s.to_array());
            }
            if let Some(&first) = pts.first() {
                pts.push(first);
            }
            loops.push((frac, pts));
        }
        loops
    }

    /// Número de estaciones a lo largo de la cuerda del metal del álabe.
    pub(crate) fn chord_station_count(&self) -> usize {
        self.metal
            .as_ref()
            .or(self.cad_metal.as_ref())
            .map_or(0, |metal| metal.pressure.len() / metal.span.max(1))
    }

    /// Apertura mecanizada en la fibra media, en mm, y su radio. `fraction`
    /// recorre la cuerda de ataque a salida sobre el metal ya cortado.
    pub(crate) fn machined_opening_mm(&self, fraction: f32) -> Option<(f32, f32)> {
        let metal = self.metal.as_ref()?;
        let span = metal.span;
        let count = metal.suction.len() / span;
        if span < 2 || count < 2 || self.blade_pitch <= 0.0 || metal.pressure.len() != count * span
        {
            return None;
        }
        let mut length = vec![0.0_f32; count];
        for station in 1..count {
            length[station] = length[station - 1]
                + mean_span_point(&metal.suction, span, station - 1).distance(mean_span_point(
                    &metal.suction,
                    span,
                    station,
                ));
        }
        let total = *length.last()?;
        if total <= 1.0e-4 {
            return None;
        }
        let target = fraction.clamp(0.0, 1.0) * total;
        let upper = length
            .partition_point(|&value| value < target)
            .clamp(1, count - 1);
        let station = if target - length[upper - 1] <= length[upper] - target {
            upper - 1
        } else {
            upper
        };
        let point = mean_span_point(&metal.suction, span, station);
        let row: Vec<_> = (0..count)
            .map(|station| mean_span_point(&metal.pressure, span, station))
            .collect();
        let gap = outlet::distance_to_row(&metal.frame, self.blade_pitch, point, &row)?;
        Some((gap, outlet::radius(&metal.frame, point) as f32))
    }

    /// Canto de salida en la fibra media: presión y succión, ya mecanizado.
    pub(crate) fn outlet_mean_tips(&self) -> Option<[Vec3; 2]> {
        let metal = self.metal.as_ref()?;
        let span = metal.span;
        let count = metal.pressure.len() / span;
        if span < 2 || count == 0 || metal.suction.len() != metal.pressure.len() {
            return None;
        }
        Some([
            mean_span_point(&metal.pressure, span, count - 1),
            mean_span_point(&metal.suction, span, count - 1),
        ])
    }

    pub(crate) fn blade_line(&self, fiber: Option<Fiber>) -> Option<&[Vec3]> {
        self.blade_lines
            .iter()
            .find(|(line, _)| *line == fiber)
            .map(|(_, points)| points.as_slice())
    }

    /// Todas las fibras de construcción del álabe 1 en coordenadas de malla.
    pub(crate) fn blade_lines(&self) -> &[(Option<Fiber>, Vec<Vec3>)] {
        &self.blade_lines
    }

    pub(crate) fn with_material(
        &self,
        material: &hm_design::material::ImpellerMaterial,
        cutaway: bool,
    ) -> Option<Self> {
        let frame = self.frame.as_ref()?;
        let mut builder = Builder {
            frame: Some(*frame),
            blade_pitch: self.blade_pitch,
            ..Default::default()
        };
        for (section, color, start, end) in [
            (&material.hub, HUB, 0.0, TAU),
            (
                &material.shroud,
                SHROUD,
                if cutaway { TAU * 0.25 } else { 0.0 },
                if cutaway { TAU * 0.75 } else { TAU },
            ),
        ] {
            let mut profile: Vec<_> = section
                .boundary()
                .map(|[z, r]| (z as f32, r.min(material.outlet_radius_mm) as f32))
                .collect();
            let area: f32 = profile
                .iter()
                .zip(profile.iter().cycle().skip(1))
                .map(|(a, b)| a.0 * b.1 - a.1 * b.0)
                .sum();
            if area > 0.0 {
                profile.reverse();
            }
            profile.push(profile[0]);
            builder.revolve(
                frame,
                &profile,
                if cutaway && start != 0.0 { 64 } else { 128 },
                color,
                start,
                end,
            );
            if start != 0.0 {
                builder.cap_material_cut(frame, &profile, start, end, color);
            }
        }
        let blade_indices = self.indices.get(self.blade_index_start as usize..)?;
        let first = *blade_indices.iter().min()?;
        let next = builder.vertices.len() as u32;
        builder.blade_index_start = builder.indices.len() as u32;
        for vertex in &self.vertices[first as usize..] {
            let point = Vec3::from_array(vertex.position);
            builder.min = builder.min.min(point);
            builder.max = builder.max.max(point);
            builder.vertices.push(*vertex);
        }
        builder
            .indices
            .extend(blade_indices.iter().map(|i| i - first + next));
        builder.blade_lines.clone_from(&self.blade_lines);
        builder.edge_guides.clone_from(&self.edge_guides);
        builder.outlet_sections.clone_from(&self.outlet_sections);
        builder.metal.clone_from(&self.metal);
        builder.cad_metal.clone_from(&self.cad_metal);
        Some(builder.finish())
    }

    pub(crate) fn write_step(
        &self,
        material: &hm_design::material::ImpellerMaterial,
        count: u32,
        path: &std::path::Path,
    ) -> Result<hm_cad_occt::impeller::Inspection, hm_cad_occt::CadError> {
        self.write_step_with_chord_stride(material, count, path, 1)
    }

    pub(super) fn write_step_with_chord_stride(
        &self,
        material: &hm_design::material::ImpellerMaterial,
        count: u32,
        path: &std::path::Path,
        chord_stride: usize,
    ) -> Result<hm_cad_occt::impeller::Inspection, hm_cad_occt::CadError> {
        use hm_cad_occt::impeller::{self, Blade, Section};
        let metal = self.metal.as_ref().ok_or_else(|| {
            hm_cad_occt::CadError::Kernel(
                "La exportación STEP se admite para el rodete radial con álabes sin perfiles de borde personalizados.".into(),
            )
        })?;
        let stock = [&metal.pressure, &metal.suction].iter().all(|face| {
            face[face.len() - metal.span..].iter().all(|&p| {
                (outlet::radius(&metal.frame, p) - f64::from(metal.frame.outlet_radius)).abs()
                    < 0.02
            })
        });
        let convert = |face: &[Vec3]| {
            let chunks = face.chunks_exact(metal.span);
            let last_index = chunks.len() - 1;
            let mut rows = chunks
                .enumerate()
                .filter(|(index, _)| index % chord_stride == 0 || *index == last_index)
                .map(|(_, row)| row.to_vec())
                .collect::<Vec<_>>();
            let last = rows.last().unwrap();
            let before = &rows[rows.len() - 2];
            // Saliente de mecanizado solo donde el álabe llega al cilindro.
            if stock {
                let stock = last
                    .iter()
                    .zip(before)
                    .map(|(&p, &q)| {
                        let dr = outlet::radius(&metal.frame, p) - outlet::radius(&metal.frame, q);
                        p + (p - q) * (0.6 / dr.max(0.05)).min(2.0) as f32
                    })
                    .collect();
                rows.push(stock);
            }
            let mut output = Vec::with_capacity(rows.len() * (metal.span + 2));
            for row in rows {
                let hub = row[0];
                let shroud = row[row.len() - 1];
                let across = (shroud - hub).normalize_or_zero();
                // Atraviesa ambas paredes para que el corte del canal deje
                // raíces cerradas incluso en el tramo curvo del ojo.
                let overlap = (0.4 * hub.distance(shroud)).max(2.0);
                let root = hub - across * overlap;
                let tip = shroud + across * overlap;
                output.extend(
                    std::iter::once(root)
                        .chain(row.iter().copied())
                        .chain([tip])
                        .map(|p| {
                            [
                                f64::from(p.y),
                                f64::from(p.z - metal.frame.center_z),
                                f64::from(metal.frame.z_mid - p.x),
                            ]
                        }),
                );
            }
            output
        };
        let (pressure, suction) = (convert(&metal.pressure), convert(&metal.suction));
        let [hub, shroud] = [&material.hub, &material.shroud].map(|section| Section {
            wall: &section.wall,
            outer: &section.outer,
            inlet: &section.inlet,
            face_spans: &section.face_spans,
            inlet_spans: &section.inlet_spans,
        });
        let blade = Blade {
            pressure: &pressure,
            suction: &suction,
            span: metal.span + 2,
            count,
        };
        let radius = material.outlet_radius_mm;
        #[cfg(test)]
        step_audit::capture_prototype_input(hub, shroud, blade, radius);
        impeller::write_step(hub, shroud, blade, radius, path)
    }
}

#[derive(Clone, Copy)]
struct Frame {
    z_mid: f32,
    center_z: f32,
    outlet_radius: f32,
}

#[derive(Clone, Copy)]
struct BladeChannel<'a> {
    stations: &'a [ChannelStation],
    hub: &'a [(f32, f32)],
    shroud: &'a [(f32, f32)],
}

/// Lleva el canto de una cara a la pared girada después de aplicar el espesor.
/// En un álabe cilíndrico, conservar el radio mantiene su sección en planta.
fn wall_contact(frame: &Frame, point: Vec3, wall: &[(f32, f32)], keep_radius: bool) -> Vec3 {
    let radial = DVec2::new(
        f64::from(point.y),
        f64::from(point.z) - f64::from(frame.center_z),
    );
    let radius = radial.length();
    let local = DVec2::new(f64::from(frame.z_mid - point.x), radius);
    let mut nearest = (f64::INFINITY, local);
    let mut at_radius = (f64::INFINITY, local);
    for pair in wall.windows(2) {
        let [a, b] = [pair[0], pair[1]].map(|(z, r)| DVec2::new(f64::from(z), f64::from(r)));
        let delta = b - a;
        let length_squared = delta.length_squared();
        if length_squared == 0.0 {
            continue;
        }
        let t = ((local - a).dot(delta) / length_squared).clamp(0.0, 1.0);
        let projection = a + delta * t;
        let distance = projection.distance_squared(local);
        if distance < nearest.0 {
            nearest = (distance, projection);
        }
        if keep_radius && delta.y != 0.0 {
            let t = (radius - a.y) / delta.y;
            if (0.0..=1.0).contains(&t) {
                let z = a.x + t * delta.x;
                let distance = (z - local.x).abs();
                if distance < at_radius.0 {
                    at_radius = (distance, DVec2::new(z, radius));
                }
            }
        }
    }
    let contact = if at_radius.0.is_finite() {
        at_radius.1
    } else {
        nearest.1
    };
    let axial = frame.z_mid - contact.x as f32;
    if contact.y == radius || radius == 0.0 {
        return Vec3::new(axial, point.y, point.z);
    }
    let radial = radial * (contact.y / radius);
    Vec3::new(
        axial,
        radial.x as f32,
        (radial.y + f64::from(frame.center_z)) as f32,
    )
}

/// Después del contacto, cada sección cilíndrica es la recta entre el cubo
/// y la tapa. El interior no conserva el desplazamiento geométrico: si lo
/// hiciera, el salto axial del canto caería en el último tramo del vano.
fn rule_cylindrical_span(face: &mut [Vec3]) {
    for section in face.chunks_exact_mut(SPAN_POINTS) {
        let hub = section[0];
        let shroud = section[SPAN_ROWS];
        for (index, point) in section.iter_mut().enumerate() {
            let t = index as f32 / SPAN_ROWS as f32;
            *point = hub.lerp(shroud, t);
        }
    }
}

impl BladeChannel<'_> {
    fn fit_edges(self, frame: &Frame, face: &mut [Vec3], cylindrical: bool) {
        for row in face.chunks_exact_mut(SPAN_POINTS) {
            for (position, wall) in [(0, self.hub), (SPAN_ROWS, self.shroud)] {
                let point = row[position];
                let keep_radius =
                    cylindrical || outlet::at_diameter(frame, outlet::radius(frame, point));
                row[position] = wall_contact(frame, point, wall, keep_radius);
            }
        }
    }
}

impl Frame {
    fn point(&self, z: f32, r: f32, angle: f32) -> Vec3 {
        Vec3::new(
            self.z_mid - z,
            r * angle.cos(),
            self.center_z + r * angle.sin(),
        )
    }
}

/// Espesor de dibujo, en milímetros, cuando el punto no trae metal.
///
/// El respaldo es el 2 % del radio y tiene que caber entre 1 mm y el 6 %
/// del radio. Por debajo de unos 33 mm de D₂ ese máximo queda bajo el
/// mínimo: no se escoge ninguno de los dos.
fn backup_blade_thickness(radius_mm: f32, diameter_m: f64) -> Result<f32, String> {
    const MINIMUM_MM: f32 = 1.0;
    let maximum_mm = radius_mm * 0.06;
    if !maximum_mm.is_finite() || MINIMUM_MM > maximum_mm {
        return Err(format!(
            "el espesor de respaldo no cabe con D₂ de {diameter:.2} mm: el mínimo es {MINIMUM_MM:.1} mm y el máximo proporcional es {maximum_mm:.2} mm",
            diameter = diameter_m * 1000.0,
        ));
    }
    Ok((radius_mm * 0.02).clamp(MINIMUM_MM, maximum_mm))
}

fn nominal_blade_thickness(
    explicit_m: Option<f64>,
    radius_mm: f32,
    diameter_m: f64,
) -> Result<f32, String> {
    match explicit_m {
        // Ausente o cero: el respaldo. Un negativo o no finito es un dato
        // escrito y se rechaza, no se sustituye.
        None | Some(0.0) => backup_blade_thickness(radius_mm, diameter_m),
        Some(thickness) if thickness.is_finite() && thickness > 0.0 => {
            Ok((thickness * 1000.0) as f32)
        }
        Some(thickness) => Err(format!(
            "el espesor nominal {thickness} m no es válido: hace falta un valor finito y positivo, o ninguno para el respaldo"
        )),
    }
}

pub(crate) fn impeller(
    result: &DesignResult,
    geometry: &Geometry,
    meridional: Option<&MeridionalModel>,
    mechanics: Option<&Mechanics>,
) -> Result<ImpellerMesh, String> {
    impeller_with_chord_refinement(
        result,
        geometry,
        meridional,
        mechanics,
        1,
        #[cfg(test)]
        false,
    )
}

#[cfg(test)]
pub(crate) fn impeller_step_prototype(
    result: &DesignResult,
    geometry: &Geometry,
    meridional: &MeridionalModel,
    mechanics: Option<&Mechanics>,
) -> Result<ImpellerMesh, String> {
    impeller_with_chord_refinement(result, geometry, Some(meridional), mechanics, 1, true)
}

fn impeller_with_chord_refinement(
    result: &DesignResult,
    geometry: &Geometry,
    meridional: Option<&MeridionalModel>,
    mechanics: Option<&Mechanics>,
    refinement: u32,
    #[cfg(test)] capture_fiber_metal: bool,
) -> Result<ImpellerMesh, String> {
    let r2 = (result.d2.si * 500.0).max(8.0) as f32;
    let center_z = r2 * 1.02 + 1.0;
    let edges = result.selection.blade_edges;
    let fallback_mesh = || -> Result<ImpellerMesh, String> {
        if edges.shaped() {
            Err("El perfil de borde requiere un canal meridional válido.".to_string())
        } else {
            fallback(result, geometry, r2, center_z).map_err(str::to_string)
        }
    };

    let Some(model) = meridional else {
        return fallback_mesh();
    };
    let Some(shroud_curve) = model.curve("Tapa delantera") else {
        return fallback_mesh();
    };
    let Some(hub_curve) = model.curve("Tapa trasera") else {
        return fallback_mesh();
    };
    let Some(z_max) = hub_curve.points.last().map(|point| point[0] as f32) else {
        return fallback_mesh();
    };
    let frame = Frame {
        z_mid: z_max * 0.5,
        center_z,
        outlet_radius: (result.d2.si * 500.0) as f32,
    };

    let shroud = to_profile(&shroud_curve.points);
    let hub = to_profile(&hub_curve.points);
    if shroud.len() < 2 || hub.len() < 2 {
        return fallback_mesh();
    }

    let blade_thickness = nominal_blade_thickness(
        mechanics.map(|mechanics| mechanics.blade_thickness),
        r2,
        result.d2.si,
    )?;
    let trailing = mechanics
        .map(|mechanics| (mechanics.trailing_edge_thickness * 1000.0) as f32)
        .unwrap_or(blade_thickness * 0.55);
    // clamp entra en pánico si 0,8 mm supera al espesor. Por debajo se
    // conserva el valor pedido.
    let trailing = if 0.8 <= blade_thickness {
        trailing.clamp(0.8, blade_thickness)
    } else {
        trailing
    };

    let mut builder = Builder {
        frame: Some(frame),
        chord_refinement: refinement,
        #[cfg(test)]
        capture_fiber_metal,
        ..Default::default()
    };

    // Superficie del cubo: la cara hidráulica, sin espesor.
    builder.revolve(&frame, &hub, 128, HUB, 0.0, TAU);

    // Superficie de la tapa delantera, cortada para dejar ver los álabes.
    builder.revolve(
        &frame,
        &shroud,
        64,
        SHROUD,
        90.0_f32.to_radians(),
        270.0_f32.to_radians(),
    );
    builder.blade_index_start = builder.indices.len() as u32;
    builder.blade_pitch = TAU / result.selection.blade_count as f32;

    // La forma 3D se genera por fibras y la 2D por su sección cilíndrica.
    let blade_meridian = model.blade_meridian();
    let stations = &blade_meridian.stations;
    let channel = BladeChannel {
        stations,
        hub: &hub,
        shroud: &shroud,
    };
    let fibers = &geometry.impeller.fibers;
    let spans = &geometry.impeller.spans;
    let flow = geometry.impeller.blade_meridional_flow();
    if flow.is_some_and(|flow| flow.stations.len() != stations.len()) {
        return Err("el flujo meridional no coincide con las estaciones del álabe".to_string());
    }
    let span_point = |index, fraction| match flow {
        Some(flow) => flow.point(&blade_meridian, index, fraction),
        None => blade_meridian.point(index, fraction),
    };
    let ruled_3d = result.selection.blade_shape == hm_design::BladeShape::Ruled3d;
    if !spans.is_empty() {
        if spans.iter().any(|span| {
            if span.points.len() != stations.len() {
                return true;
            }
            if ruled_3d && span.span_fraction > 1.0e-6 && span.span_fraction < 1.0 - 1.0e-6 {
                return false;
            }
            span.points.iter().enumerate().any(|(index, point)| {
                let [z, r] = span_point(index, span.span_fraction);
                (point.z * 1000.0 - z).abs() > 1e-6 || (point.r * 1000.0 - r).abs() > 1e-6
            })
        }) {
            return Err(
                "las fibras del álabe no coinciden con las estaciones del meridiano".to_string(),
            );
        }
    } else if fibers.iter().any(|fiber| {
        if fiber.points.len() != stations.len() {
            return true;
        }
        if ruled_3d && !matches!(fiber.fiber, Fiber::Hub | Fiber::Shroud) {
            return false;
        }
        fiber.points.iter().enumerate().any(|(index, point)| {
            let [z, r] = span_point(index, fiber.fiber.section_index() as f64 / 4.0);
            (point.z * 1000.0 - z).abs() > 1e-6 || (point.r * 1000.0 - r).abs() > 1e-6
        })
    }) {
        return Err(
            "las fibras del álabe no coinciden con las estaciones del meridiano".to_string(),
        );
    }
    if stations.len() < 2 && edges.shaped() {
        return fallback_mesh();
    }
    if stations.len() >= 2 {
        let count = result.selection.blade_count as usize;
        let has_3d = !spans.is_empty() || !fibers.is_empty();
        for blade in 0..count {
            let offset = TAU * blade as f32 / count as f32;
            if !has_3d && edges.shaped() {
                let points = &geometry.impeller.blade;
                let mut sections = Vec::with_capacity(points.len());
                for (index, p) in points.iter().enumerate() {
                    let (shroud, hub) = walls_at(stations, (p.r * 1000.0) as f32)
                        .ok_or("Faltan paredes meridionales para el borde del álabe.")?;
                    let hub = DVec2::from_array(hub.map(f64::from));
                    let shroud = DVec2::from_array(shroud.map(f64::from));
                    let fraction = index as f32 / (points.len() - 1).max(1) as f32;
                    let thickness =
                        nominal_station_mm(p.thickness, blade_thickness, trailing, fraction)?;
                    sections.push(std::array::from_fn(|row| BladeSample {
                        zr: hub.lerp(shroud, row as f64 / SPAN_ROWS as f64),
                        theta: p.theta,
                        beta: p.beta,
                        thickness_mm: f64::from(thickness),
                    }));
                }
                shaped_blade(
                    &mut builder,
                    &frame,
                    &sections,
                    offset,
                    edges,
                    result.selection.thickness_direction,
                    &[None],
                    channel,
                    false,
                )?;
            } else if !has_3d {
                blades(
                    &mut builder,
                    &frame,
                    geometry,
                    channel,
                    offset,
                    blade_thickness,
                    trailing,
                )?;
            } else {
                blades_from_fibers(
                    &mut builder,
                    &frame,
                    fibers,
                    spans,
                    span_point,
                    channel,
                    offset,
                    blade_thickness,
                    trailing,
                    edges,
                    result.selection.thickness_direction,
                    ruled_3d,
                )?;
            }
        }
    }

    Ok(builder.finish())
}

/// Álabe cilíndrico: la línea media de la tapa tendida de cubo a tapa en la
/// estación de su radio. El espesor es el del punto; solo si el punto no lo
/// trae (`0`: una línea media construida sin metal) se interpola el nominal
/// de mecánica entre los dos bordes.
fn blades(
    builder: &mut Builder,
    frame: &Frame,
    geometry: &Geometry,
    channel: BladeChannel<'_>,
    offset: f32,
    lead_thickness: f32,
    trail_thickness: f32,
) -> Result<(), String> {
    let stations = channel.stations;
    let points = &geometry.impeller.blade;
    let count = points.len().max(1);
    let mut rings: Vec<[Vec3; 4]> = Vec::with_capacity(points.len());
    for (index, point) in points.iter().enumerate() {
        let radius = (point.r * 1000.0) as f32;
        let (shroud, hub) = walls_at(stations, radius).ok_or("Faltan las paredes del álabe.")?;
        let angle = point.theta as f32 + offset;
        let fraction = index as f32 / (count - 1).max(1) as f32;
        let thickness =
            nominal_station_mm(point.thickness, lead_thickness, trail_thickness, fraction)?;
        // En la cilíndrica el desarrollo meridional es el radio: dz = 0.
        let shape = CamberStation {
            z: 0.0,
            r: 0.0,
            angle,
            beta: point.beta as f32,
            thickness_mm: thickness,
            dz: 0.0,
            dr: 1.0,
        };
        let (shroud_ps, shroud_ss) = faces_at(
            frame,
            CamberStation {
                z: shroud[0],
                r: shroud[1],
                ..shape
            },
        );
        let (hub_ps, hub_ss) = faces_at(
            frame,
            CamberStation {
                z: hub[0],
                r: hub[1],
                ..shape
            },
        );
        rings.push([shroud_ps, hub_ps, hub_ss, shroud_ss]);
    }
    if offset == 0.0 {
        builder.blade_lines.push((
            None,
            rings.iter().map(|[a, _, c, _]| (*a + *c) * 0.5).collect(),
        ));
    }
    let exit = stations
        .last()
        .ok_or("Falta la estación de salida del álabe.")?;
    machine_rings(frame, &mut rings, [exit.shroud_point[1], exit.hub_point[1]])?;
    for [a, b, c, d] in &mut rings {
        for (point, wall) in [
            (a, channel.shroud),
            (b, channel.hub),
            (c, channel.hub),
            (d, channel.shroud),
        ] {
            *point = wall_contact(frame, *point, wall, true);
        }
    }
    if offset == 0.0 {
        // Cubo en la fila 0, como en la malla de fibras. `quad` sobre el
        // anillo [tapa, cubo, cubo, tapa] usa la otra diagonal: el validador
        // mira esos triángulos, no el orden de `blade_face`.
        let mut pressure = Vec::with_capacity(rings.len() * 2);
        let mut suction = Vec::with_capacity(rings.len() * 2);
        let mut camber = Vec::with_capacity(rings.len() * 2);
        for [shroud_ps, hub_ps, hub_ss, shroud_ss] in &rings {
            pressure.extend([*hub_ps, *shroud_ps]);
            suction.extend([*hub_ss, *shroud_ss]);
            camber.extend([(*hub_ps + *hub_ss) * 0.5, (*shroud_ps + *shroud_ss) * 0.5]);
        }
        validate_built_metal(
            frame,
            builder.blade_pitch,
            &pressure,
            &suction,
            &camber,
            2,
            true,
        )?;
    }
    if offset == 0.0 {
        builder.store_metal(
            frame,
            rings.iter().flat_map(|p| [p[1], p[0]]).collect(),
            rings.iter().flat_map(|p| [p[2], p[3]]).collect(),
            2,
        );
        builder.outlet_sections = [Fiber::Hub, Fiber::Mean, Fiber::Shroud]
            .into_iter()
            .filter_map(|fiber| {
                let span = fiber.section_index() as f32 * 0.25;
                let slice = |ring: &[Vec3; 4]| ring[1].lerp(ring[0], span);
                let exit = rings.last()?;
                let mut pressure = Vec::with_capacity(rings.len() * 2);
                pressure.push(slice(rings.first()?));
                for pair in rings.windows(2) {
                    // El corte intermedio cruza la diagonal de los triángulos.
                    pressure.push(pair[0][0].lerp(pair[1][1], 1.0 - span));
                    pressure.push(slice(&pair[1]));
                }
                outlet::measure(
                    fiber,
                    frame,
                    builder.blade_pitch,
                    &pressure,
                    exit[2].lerp(exit[3], span),
                    None,
                )
            })
            .collect();
    }
    edge_guides::ruled(&mut builder.edge_guides, &rings);
    for pair in rings.windows(2) {
        let [a0, b0, c0, d0] = pair[0];
        let [a1, b1, c1, d1] = pair[1];
        // Cara de presión y cara de succión. Sin los cantos de cubo y tapa:
        // el álabe queda como una superficie abierta, no como un sólido.
        builder.quad(a0, b0, b1, a1, BLADE_PS);
        builder.quad(d0, d1, c1, c0, BLADE_SS);
    }
    // Cierra el borde romo de ataque. La salida se cierra sobre el cilindro.
    if let Some(lead) = rings.first() {
        let [a, b, c, d] = *lead;
        builder.quad(a, b, c, d, BLADE_EDGE);
    }
    if let Some(&[a, b, c, d]) = rings.last() {
        outlet::cap(builder, frame, &[[b, c], [a, d]]);
    }
    Ok(())
}

fn machine_rings(
    frame: &Frame,
    rings: &mut [[Vec3; 4]],
    radii: [f64; 2],
) -> Result<(), &'static str> {
    let mut pressure: Vec<_> = rings.iter().flat_map(|r| [r[0], r[1]]).collect();
    let mut suction: Vec<_> = rings.iter().flat_map(|r| [r[3], r[2]]).collect();
    outlet::machine(
        frame,
        &mut pressure,
        &mut suction,
        radii.map(|r| outlet::at_diameter(frame, r)),
    )?;
    for ((ring, p), s) in rings
        .iter_mut()
        .zip(pressure.chunks_exact(2))
        .zip(suction.chunks_exact(2))
    {
        *ring = [p[0], p[1], s[1], s[0]];
    }
    Ok(())
}

/// Distancia a la línea media bajo la cual el vértice es la punta unida.
/// Un metal de 0,3 mm queda a 0,15 mm de esa línea: el umbral va por debajo,
/// o todo el álabe parecería una punta redondeada.
const TIP_JOIN_MM: f32 = 0.05;
/// Holgura circunferencial bajo la cual el metal ya toca al álabe vecino.
const CLOSED_GAP_MM: f32 = 0.05;
/// Área bajo la cual un triángulo que no es punta se da por colapsado.
const FLAT_AREA_MM2: f32 = 1.0e-3;

/// Caras laterales del primer álabe, después del contacto y del mecanizado.
///
/// Rechaza una cara no finita, colapsada o plegada respecto de la línea media,
/// y una holgura circunferencial que cierra el paso. La punta redondeada une
/// las dos caras a propósito y no cuenta como defecto. El signo de θ de la
/// presión no es el mismo en la malla cilíndrica y en el rotor especial: la
/// holgura es el paso menos el ángulo entre las dos caras.
fn validate_built_metal(
    frame: &Frame,
    pitch: f32,
    pressure: &[Vec3],
    suction: &[Vec3],
    camber: &[Vec3],
    span: usize,
    blunt_ring: bool,
) -> Result<(), String> {
    if span < 2
        || pressure.len() != suction.len()
        || pressure.len() != camber.len()
        || pressure.len() % span != 0
    {
        return Err("la cara del álabe no es finita en la estación 0, cubo".to_string());
    }
    let stations = pressure.len() / span;
    for section in 0..stations.saturating_sub(1) {
        if blunt_ring {
            let (pressure_tris, suction_tris) = blunt_ring_triangles(section, span);
            for tri in pressure_tris {
                check_face_triangle("presión", pressure, camber, tri, section, span)?;
            }
            for tri in suction_tris {
                check_face_triangle("succión", suction, camber, tri, section, span)?;
            }
        } else {
            for row in 0..span - 1 {
                for tri in face_triangles(section, span, row) {
                    let lugar = cell_lugar(span, row);
                    check_face_triangle_at("presión", pressure, camber, tri, section, &lugar)?;
                    check_face_triangle_at("succión", suction, camber, tri, section, &lugar)?;
                }
            }
        }
    }
    if pitch.is_finite() && pitch > 0.0 {
        for (index, (&pressure, &suction)) in pressure.iter().zip(suction).enumerate() {
            let section = index / span;
            let lugar = lugar(span, index % span);
            if !pressure.is_finite() || !suction.is_finite() {
                return Err(format!(
                    "la cara de presión no es finita en la estación {section}, {lugar}"
                ));
            }
            let gap = circumferential_gap_mm(frame, pressure, suction, pitch);
            if !gap.is_finite() || gap < CLOSED_GAP_MM {
                return Err(format!(
                    "el paso se cierra contra el álabe vecino en la estación {section}, {lugar}"
                ));
            }
        }
    }
    Ok(())
}

fn face_triangles(section: usize, span: usize, row: usize) -> [[usize; 3]; 2] {
    let a = section * span + row;
    let b = a + 1;
    let d = a + span;
    let c = d + 1;
    [[a, b, c], [a, c, d]]
}

/// Triángulos que emite `quad` en el anillo romo [tapa, cubo, cubo, tapa],
/// con el almacenamiento cubo-primero.
fn blunt_ring_triangles(section: usize, span: usize) -> ([[usize; 3]; 2], [[usize; 3]; 2]) {
    let hub0 = section * span;
    let shroud0 = hub0 + 1;
    let hub1 = hub0 + span;
    let shroud1 = hub1 + 1;
    (
        [[shroud0, hub0, hub1], [shroud0, hub1, shroud1]],
        [[shroud0, shroud1, hub1], [shroud0, hub1, hub0]],
    )
}

fn check_face_triangle(
    face: &str,
    positions: &[Vec3],
    camber: &[Vec3],
    tri: [usize; 3],
    section: usize,
    span: usize,
) -> Result<(), String> {
    let lugar = lugar(span, repeated_row(span, tri));
    check_face_triangle_at(face, positions, camber, tri, section, &lugar)
}

fn check_face_triangle_at(
    face: &str,
    positions: &[Vec3],
    camber: &[Vec3],
    tri: [usize; 3],
    section: usize,
    lugar: &str,
) -> Result<(), String> {
    let finite = |point: Vec3| point.to_array().iter().all(|value| value.is_finite());
    let face_points = tri.map(|index| positions[index]);
    let camber_points = tri.map(|index| camber[index]);
    if face_points.iter().any(|point| !finite(*point))
        || camber_points.iter().any(|point| !finite(*point))
    {
        return Err(format!(
            "la cara de {face} no es finita en la estación {section}, {lugar}"
        ));
    }
    if face_points
        .iter()
        .zip(camber_points)
        .all(|(face, camber)| face.distance(camber) <= TIP_JOIN_MM)
    {
        return Ok(());
    }
    let cross = |points: [Vec3; 3]| (points[1] - points[0]).cross(points[2] - points[0]);
    let area = cross(face_points).length() * 0.5;
    if !area.is_finite() {
        return Err(format!(
            "la cara de {face} no es finita en la estación {section}, {lugar}"
        ));
    }
    if area < FLAT_AREA_MM2 {
        return Err(format!(
            "la cara de {face} está colapsada en la estación {section}, {lugar}"
        ));
    }
    let reference = cross(camber_points);
    if reference.length() * 0.5 < FLAT_AREA_MM2 {
        return Ok(());
    }
    let alignment = cross(face_points).dot(reference);
    if !alignment.is_finite() {
        return Err(format!(
            "la cara de {face} no es finita en la estación {section}, {lugar}"
        ));
    }
    if alignment <= 0.0 {
        return Err(format!(
            "la cara de {face} está plegada en la estación {section}, {lugar}"
        ));
    }
    Ok(())
}

fn circumferential_gap_mm(frame: &Frame, pressure: Vec3, suction: Vec3, pitch: f32) -> f32 {
    let azimuth = |point: Vec3| (point.z - frame.center_z).atan2(point.y);
    let metal = wrap_pi(azimuth(pressure) - azimuth(suction));
    let radius = pressure
        .y
        .hypot(pressure.z - frame.center_z)
        .max(suction.y.hypot(suction.z - frame.center_z));
    (pitch - metal.abs()) * radius
}

fn wrap_pi(angle: f32) -> f32 {
    let pi = std::f32::consts::PI;
    (angle + pi).rem_euclid(TAU) - pi
}

fn lugar(span: usize, row: usize) -> String {
    if row == 0 {
        "cubo".to_string()
    } else if row + 1 == span {
        "tapa".to_string()
    } else if row == span / 2 {
        "media".to_string()
    } else {
        let pct = (row as f32 * 100.0 / (span - 1) as f32).round() as i32;
        format!("al {pct}% del vano")
    }
}

/// Fila que nombra la celda entre `row` y `row + 1`.
fn cell_lugar(span: usize, row: usize) -> String {
    if row == 0 {
        "cubo".to_string()
    } else if row + 1 == span - 1 {
        "tapa".to_string()
    } else if row == span / 2 {
        "media".to_string()
    } else {
        lugar(span, row)
    }
}

fn repeated_row(span: usize, tri: [usize; 3]) -> usize {
    let rows = tri.map(|index| index % span);
    if rows[0] == rows[1] || rows[0] == rows[2] {
        rows[0]
    } else {
        rows[1]
    }
}

const SPAN_ROWS: usize = 12;
const SPAN_POINTS: usize = SPAN_ROWS + 1;

pub(crate) fn special_impeller(
    rotor: hm_design::SpecialRotor,
    geometry: &RotorGeometry,
) -> Result<ImpellerMesh, String> {
    let r2 = rotor.diameter_mm as f32 * 0.5;
    let frame = Frame {
        z_mid: rotor.length_mm as f32 * 0.5,
        center_z: r2 * 1.02 + 1.0,
        outlet_radius: r2,
    };
    let mut builder = Builder::default();
    builder.revolve(&frame, &to_profile(&geometry.hub), 128, HUB, 0.0, TAU);
    builder.blade_index_start = builder.indices.len() as u32;
    let vertex_count = geometry.stations.len() * SPAN_POINTS;
    for blade in 0..rotor.blade_count {
        let azimuth = TAU * blade as f32 / rotor.blade_count as f32;
        let world = |p: PolarPoint| frame.point(p.z as f32, p.r as f32, p.theta as f32 + azimuth);
        let mut mean = Vec::with_capacity(vertex_count);
        let mut pressure = Vec::with_capacity(vertex_count);
        let mut suction = Vec::with_capacity(vertex_count);
        for row in &geometry.stations {
            mean.extend(row.iter().map(|point| world(point.mean)));
            pressure.extend(row.iter().map(|point| world(point.pressure)));
            suction.extend(row.iter().map(|point| world(point.suction)));
        }
        if blade == 0 {
            validate_built_metal(
                &frame,
                TAU / rotor.blade_count as f32,
                &pressure,
                &suction,
                &mean,
                SPAN_POINTS,
                false,
            )?;
            for (fiber, span) in [
                (Fiber::Hub, 0),
                (Fiber::Mean, SPAN_ROWS / 2),
                (Fiber::Shroud, SPAN_ROWS),
            ] {
                builder.blade_lines.push((
                    Some(fiber),
                    mean.iter()
                        .skip(span)
                        .step_by(SPAN_POINTS)
                        .copied()
                        .collect(),
                ));
            }
        }
        builder.blade_face(&mean, &pressure, BLADE_PS, false)?;
        builder.blade_face(&mean, &suction, BLADE_SS, true)?;
        let last = pressure.len() - SPAN_POINTS;
        for span in 0..SPAN_ROWS {
            builder.quad(
                pressure[span],
                suction[span],
                suction[span + 1],
                pressure[span + 1],
                BLADE_EDGE,
            );
            if rotor.law != hm_design::RotorLaw::Barske {
                let i = last + span;
                builder.quad(
                    pressure[i + 1],
                    suction[i + 1],
                    suction[i],
                    pressure[i],
                    BLADE_EDGE,
                );
            }
        }
        if rotor.law == hm_design::RotorLaw::Barske {
            cap_outlet(&mut builder, &frame, &pressure, &suction);
        }
        for i in (0..last).step_by(SPAN_POINTS) {
            let j = i + SPAN_POINTS;
            let a = i + SPAN_ROWS;
            let b = j + SPAN_ROWS;
            builder.quad(pressure[j], suction[j], suction[i], pressure[i], BLADE_EDGE);
            builder.quad(pressure[a], suction[a], suction[b], pressure[b], BLADE_EDGE);
        }
    }
    Ok(builder.finish())
}

#[derive(Clone, Copy)]
struct BladeSample {
    zr: DVec2,
    theta: f64,
    /// β del metal en la estación, rad. La sección cilíndrica orienta el
    /// espesor con este ángulo. Las fibras no lo usan: su normal sale de la
    /// tangente 3D.
    beta: f64,
    thickness_mm: f64,
}

/// Normal analítica exacta en el marco 3D del visor usando el ángulo `β` local,
/// la tangente meridional local y (en `PerpendicularToSurface`) la tangente de span `∂P/∂s`.
fn analytic_section_normal(
    sections: &[[BladeSample; SPAN_POINTS]],
    index: usize,
    row: usize,
    offset: f32,
    direction: hm_design::ThicknessDirection,
) -> Result<Vec3, String> {
    let sample = sections[index][row];
    let prev = sections[index.saturating_sub(1)][row].zr;
    let next = sections[(index + 1).min(sections.len() - 1)][row].zr;
    let delta = next - prev;
    let len = delta.length();
    if !len.is_finite() || len <= 0.0 {
        return Err("la línea media del álabe tiene un tramo meridional degenerado".to_string());
    }
    let meridian_unit = [delta.x / len, delta.y / len];
    let theta = sample.theta + f64::from(offset);
    let span_tangent_xyz = (direction == hm_design::ThicknessDirection::PerpendicularToSurface)
        .then(|| {
            let r_lo = row.saturating_sub(1);
            let r_hi = (row + 1).min(SPAN_POINTS - 1);
            let a = sections[index][r_lo];
            let b = sections[index][r_hi];
            let ta = a.theta + f64::from(offset);
            let tb = b.theta + f64::from(offset);
            [
                b.zr.y * tb.cos() - a.zr.y * ta.cos(),
                b.zr.y * tb.sin() - a.zr.y * ta.sin(),
                b.zr.x - a.zr.x,
            ]
        });
    let [nx, ny, nz] = hm_design::geometry::analytic_thickness_normal(
        direction,
        theta,
        sample.beta,
        meridian_unit,
        span_tangent_xyz,
    );
    Ok(Vec3::new(-nz as f32, nx as f32, ny as f32))
}

/// Interpolación cúbica por tramos a través de cubo, media y tapa.
/// La derivada común en la media conserva el rango de cada tramo.
fn span_value(values: &[f64], span: f64) -> f64 {
    let last = values.len() - 1;
    let scaled = span * last as f64;
    let index = (scaled as usize).min(last - 1);
    let t = scaled - index as f64;
    let slope = |i: usize| {
        let before = values[i] - values[i.saturating_sub(1)];
        let after = values[(i + 1).min(last)] - values[i];
        if i == 0 {
            after
        } else if i == last {
            before
        } else if before * after > 0.0 {
            2.0 * before * after / (before + after)
        } else {
            0.0
        }
    };
    let a = values[index];
    let b = values[index + 1];
    let control_a = a + slope(index) / 3.0;
    let control_b = b - slope(index + 1) / 3.0;
    let lerp = |a, b| (1.0 - t) * a + t * b;
    let p = lerp(a, control_a);
    let q = lerp(control_a, control_b);
    let r = lerp(control_b, b);
    lerp(lerp(p, q), lerp(q, r))
}

/// Álabe mixto. Los puntos que unen cada sección meridional se tienden
/// de cubo a tapa. En la pared de cubo sin fibra hidráulica se usa el metal
/// y la posición angular de la fibra interior más cercana.
/// Interpolación cúbica de Hermite monótona (PCHIP) sobre `N >= 2` spans arbitrarios
/// (`2..=9`) sin oscilaciones de Runge.
fn interpolate_spans_monotone(fracs: &[f64], vals: &[f64], s: f64) -> f64 {
    let n = fracs.len().min(vals.len());
    if n == 0 {
        return 0.0;
    }
    if n == 1 || s <= fracs[0] {
        return vals[0];
    }
    if s >= fracs[n - 1] {
        return vals[n - 1];
    }
    let hi = fracs.partition_point(|&f| f < s).clamp(1, n - 1);
    let lo = hi - 1;
    let h = (fracs[hi] - fracs[lo]).max(1.0e-12);
    let t = ((s - fracs[lo]) / h).clamp(0.0, 1.0);
    if n == 2 {
        return vals[lo] + t * (vals[hi] - vals[lo]);
    }
    let secant = |i: usize| (vals[i + 1] - vals[i]) / (fracs[i + 1] - fracs[i]).max(1.0e-12);
    let slope_at = |idx: usize| -> f64 {
        if idx == 0 {
            secant(0)
        } else if idx + 1 == n {
            secant(n - 2)
        } else {
            let d0 = secant(idx - 1);
            let d1 = secant(idx);
            if d0 * d1 <= 0.0 {
                0.0
            } else {
                2.0 * d0 * d1 / (d0 + d1)
            }
        }
    };
    let m0 = slope_at(lo);
    let m1 = slope_at(hi);
    let t2 = t * t;
    let t3 = t2 * t;
    let h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
    let h10 = t3 - 2.0 * t2 + t;
    let h01 = -2.0 * t3 + 3.0 * t2;
    let h11 = t3 - t2;
    h00 * vals[lo] + h10 * h * m0 + h01 * vals[hi] + h11 * h * m1
}

fn blades_from_fibers(
    builder: &mut Builder,
    frame: &Frame,
    fibers: &[FiberCamber],
    spans: &[hm_design::meanline::SpanCamber],
    span_point: impl Fn(usize, f64) -> [f64; 2],
    channel: BladeChannel<'_>,
    offset: f32,
    default_thickness: f32,
    trail_thickness: f32,
    edges: BladeEdges,
    direction: hm_design::ThicknessDirection,
    ruled_3d: bool,
) -> Result<(), String> {
    let stations = channel.stations;
    // Bloque A.2: soporta cualquier número arbitrario de spans (2..=9, incluidos pares 2, 4, 6, 8)
    // directamente desde `impeller.spans`, sin exigir la existencia de `Fiber::Mean` en 0,5.
    let mut sections = Vec::with_capacity(stations.len());
    if spans.len() >= 2 {
        let fracs: Vec<f64> = spans.iter().map(|s| s.span_fraction).collect();
        let n_spans = spans.len();
        let mut theta = vec![0.0; n_spans];
        let mut beta = vec![0.0; n_spans];
        let mut thickness = vec![0.0; n_spans];
        for index in 0..stations.len() {
            let fraction = index as f32 / (stations.len() - 1).max(1) as f32;
            for (k, span) in spans.iter().enumerate() {
                let point = &span.points[index];
                theta[k] = point.theta;
                beta[k] = point.beta;
                thickness[k] = f64::from(nominal_station_mm(
                    point.thickness,
                    default_thickness,
                    trail_thickness,
                    fraction,
                )?);
            }
            let section: [BladeSample; SPAN_POINTS] = if ruled_3d {
                let hub_pt = &spans[0].points[index];
                let shroud_pt = &spans[n_spans - 1].points[index];
                let [zh, rh] = [hub_pt.z * 1000.0, hub_pt.r * 1000.0];
                let [zs, rs] = [shroud_pt.z * 1000.0, shroud_pt.r * 1000.0];
                let xh = rh * hub_pt.theta.cos();
                let yh = rh * hub_pt.theta.sin();
                let xs = rs * shroud_pt.theta.cos();
                let ys = rs * shroud_pt.theta.sin();
                let th_h = thickness[0];
                let th_s = thickness[n_spans - 1];
                let b_h = beta[0];
                let b_s = beta[n_spans - 1];
                std::array::from_fn(|row| {
                    let s = row as f64 / SPAN_ROWS as f64;
                    let x = xh + s * (xs - xh);
                    let y = yh + s * (ys - yh);
                    let z = zh + s * (zs - zh);
                    let r = x.hypot(y);
                    let ref_theta = hub_pt.theta + s * (shroud_pt.theta - hub_pt.theta);
                    let mut ang = y.atan2(x);
                    let tau = std::f64::consts::TAU;
                    ang += ((ref_theta - ang) / tau).round() * tau;
                    BladeSample {
                        zr: DVec2::new(z, r),
                        theta: ang,
                        beta: b_h + s * (b_s - b_h),
                        thickness_mm: th_h + s * (th_s - th_h),
                    }
                })
            } else {
                std::array::from_fn(|row| {
                    let s = row as f64 / SPAN_ROWS as f64;
                    BladeSample {
                        zr: DVec2::from_array(span_point(index, s)),
                        theta: interpolate_spans_monotone(&fracs, &theta, s),
                        beta: interpolate_spans_monotone(&fracs, &beta, s),
                        thickness_mm: interpolate_spans_monotone(&fracs, &thickness, s),
                    }
                })
            };
            sections.push(section);
        }
    } else {
        let find = |fiber| fibers.iter().find(|camber| camber.fiber == fiber);
        let base = [Fiber::Hub, Fiber::Mean, Fiber::Shroud];
        let order: &[Fiber] = if find(Fiber::Quarter).is_some() {
            &Fiber::SECTIONS
        } else {
            &base
        };
        let anchors: Vec<_> = order.iter().map(|&fiber| find(fiber)).collect();
        if anchors.iter().skip(1).any(Option::is_none) {
            return Err("falta una sección del álabe".to_string());
        }
        let nearest = anchors[1].expect("sección interior");
        for index in 0..stations.len() {
            let mut theta = [0.0; 5];
            let mut beta = [0.0; 5];
            let mut thickness = [0.0; 5];
            let fraction = index as f32 / (stations.len() - 1).max(1) as f32;
            for (row, fiber) in anchors.iter().enumerate() {
                let point = &fiber.unwrap_or(nearest).points[index];
                theta[row] = point.theta;
                beta[row] = point.beta;
                thickness[row] = f64::from(nominal_station_mm(
                    point.thickness,
                    default_thickness,
                    trail_thickness,
                    fraction,
                )?);
            }
            let section: [BladeSample; SPAN_POINTS] = std::array::from_fn(|row| {
                let s = row as f64 / SPAN_ROWS as f64;
                BladeSample {
                    zr: DVec2::from_array(span_point(index, s)),
                    theta: span_value(&theta[..anchors.len()], s),
                    beta: span_value(&beta[..anchors.len()], s),
                    thickness_mm: span_value(&thickness[..anchors.len()], s),
                }
            });
            sections.push(section);
        }
    }

    if edges.shaped() {
        let traces: Vec<_> = if !fibers.is_empty() {
            fibers.iter().map(|fiber| Some(fiber.fiber)).collect()
        } else {
            vec![Some(Fiber::Hub), Some(Fiber::Mean), Some(Fiber::Shroud)]
        };
        return shaped_blade(
            builder,
            frame,
            &sections,
            offset,
            edges,
            direction,
            &traces,
            channel,
            ruled_3d,
        );
    }

    let points = sections.len() * SPAN_POINTS;
    let mut camber = Vec::with_capacity(points);
    let mut pressure = Vec::with_capacity(points);
    let mut suction = Vec::with_capacity(points);
    let lengths: [Vec<f64>; SPAN_POINTS] = std::array::from_fn(|row| {
        developed_chord(sections.iter().map(|section| {
            let p = section[row];
            [p.zr.x, p.zr.y, p.theta]
        }))
    });
    for (index, section) in sections.iter().enumerate() {
        for (row, sample) in section.iter().enumerate() {
            let angle = sample.theta as f32 + offset;
            let normal = analytic_section_normal(&sections, index, row, offset, direction)?;
            if !sample.thickness_mm.is_finite() || sample.thickness_mm < 0.0 {
                return Err("el espesor del álabe no es válido".to_string());
            }
            let half = normal * (sample.thickness_mm as f32 * 0.5);
            let center = frame.point(sample.zr.x as f32, sample.zr.y as f32, angle);
            camber.push(center);
            pressure.push(center + half);
            suction.push(center - half);
        }
    }

    let exit = sections
        .last()
        .ok_or("Falta la estación de salida del álabe.")?;
    // En una salida oblicua el cilindro corta primero la raíz de la tapa.
    // Ajusta las trazas a las paredes antes de recortar ese extremo.
    if !outlet::at_diameter(frame, exit[0].zr.y) {
        channel.fit_edges(frame, &mut pressure, false);
        channel.fit_edges(frame, &mut suction, false);
    }
    outlet::machine(
        frame,
        &mut pressure,
        &mut suction,
        exit.map(|p| outlet::at_diameter(frame, p.zr.y)),
    )?;
    channel.fit_edges(frame, &mut pressure, false);
    channel.fit_edges(frame, &mut suction, false);
    if ruled_3d {
        rule_cylindrical_span(&mut pressure);
        rule_cylindrical_span(&mut suction);
        rule_cylindrical_span(&mut camber);
    }
    if offset == 0.0 {
        let (sections, _) = camber.as_chunks::<SPAN_POINTS>();
        for fiber in fibers {
            let row = fiber.fiber.section_index() * SPAN_ROWS / 4;
            builder.blade_lines.push((
                Some(fiber.fiber),
                sections.iter().map(|section| section[row]).collect(),
            ));
        }
        record_outlet(builder, frame, &pressure, &suction, None);
        builder.store_cad_metal(frame, pressure.clone(), suction.clone(), SPAN_POINTS);
        #[cfg(test)]
        if builder.capture_fiber_metal {
            builder.store_metal(frame, pressure.clone(), suction.clone(), SPAN_POINTS);
        }
    }
    edge_guides::capture(
        &mut builder.edge_guides,
        &pressure,
        &suction,
        &lengths,
        edges,
        if fibers.len() >= 4 {
            &[0, 3, 6, 9, 12]
        } else {
            &[0, 6, 12]
        },
    );
    if offset == 0.0 {
        validate_built_metal(
            frame,
            builder.blade_pitch,
            &pressure,
            &suction,
            &camber,
            SPAN_POINTS,
            false,
        )?;
    }
    builder.blade_face(&camber, &pressure, BLADE_PS, false)?;
    builder.blade_face(&camber, &suction, BLADE_SS, true)?;
    for a in 0..SPAN_ROWS {
        let b = a + 1;
        builder.quad(pressure[a], suction[a], suction[b], pressure[b], BLADE_EDGE);
    }
    cap_outlet(builder, frame, &pressure, &suction);
    Ok(())
}

/// Espesor nominal de una estación, en milímetros, antes del perfil de borde.
///
/// Lo usan la cara cilíndrica, la perfilada y la de fibras. Un punto en 0
/// (por debajo de 1 nm) no trae metal: la recta entre el ataque y la salida
/// de mecánica. Un valor negativo o no finito es explícito e inválido. Un
/// positivo se conserva aunque baje de 0,4 mm. El afilado de la punta se
/// aplica después, y puede cerrar esa punta a cero.
fn nominal_station_mm(
    point_m: f64,
    lead: f32,
    trail: f32,
    fraction: f32,
) -> Result<f32, &'static str> {
    if !point_m.is_finite() || point_m < 0.0 {
        return Err("el espesor del álabe no es válido");
    }
    if point_m > 1.0e-9 {
        return Ok((point_m * 1000.0) as f32);
    }
    let fraction = fraction.clamp(0.0, 1.0);
    Ok(lead + (trail - lead) * fraction)
}

fn shaped_blade(
    builder: &mut Builder,
    frame: &Frame,
    sections: &[[BladeSample; SPAN_POINTS]],
    offset: f32,
    edges: BladeEdges,
    direction: hm_design::ThicknessDirection,
    traces: &[Option<Fiber>],
    channel: BladeChannel<'_>,
    ruled_3d: bool,
) -> Result<(), String> {
    let last = sections.len() - 1;
    let mut dense = Vec::new();
    for (index, pair) in sections.windows(2).enumerate() {
        let near_edge = index.min(last - index - 1) * 4 < last;
        let steps = if near_edge {
            if last <= 30 { 8 } else { 3 }
        } else {
            1
        } * builder.chord_refinement.max(1);
        for sub in 0..steps {
            let f = f64::from(sub) / f64::from(steps);
            dense.push(std::array::from_fn(|row| {
                let (a, b) = (pair[0][row], pair[1][row]);
                BladeSample {
                    zr: a.zr.lerp(b.zr, f),
                    theta: a.theta + f * (b.theta - a.theta),
                    beta: a.beta + f * (b.beta - a.beta),
                    thickness_mm: a.thickness_mm + f * (b.thickness_mm - a.thickness_mm),
                }
            }));
        }
    }
    dense.push(sections[last]);

    // En la cilíndrica el desarrollo es el de planta: dz = 0. La pendiente
    // de la pared no alarga la cuerda ni mueve el tramo de transición.
    let cylindrical = traces == [None];
    let lengths: [Vec<f64>; SPAN_POINTS] = std::array::from_fn(|row| {
        developed_chord(dense.iter().map(|section| {
            let p = section[row];
            if cylindrical {
                [0.0, p.zr.y, p.theta]
            } else {
                [p.zr.x, p.zr.y, p.theta]
            }
        }))
    });
    let mut center = Vec::with_capacity(dense.len() * SPAN_POINTS);
    let mut pressure = Vec::with_capacity(center.capacity());
    let mut suction = Vec::with_capacity(center.capacity());
    let mut nominal_pressure = Vec::new();
    let mut nominal_suction = Vec::new();
    let outlet = dense.last().ok_or("El álabe no tiene borde de salida.")?;
    let radial_outlet = (outlet[0].zr.y - outlet[SPAN_ROWS].zr.y).abs() < 0.1;
    let eff_direction = if !cylindrical
        && !ruled_3d
        && radial_outlet
        && direction == hm_design::ThicknessDirection::PerpendicularToMeanLine
    {
        hm_design::ThicknessDirection::PerpendicularToSurface
    } else {
        direction
    };
    for (index, section) in dense.iter().enumerate() {
        for (row, sample) in section.iter().enumerate() {
            let angle = sample.theta as f32 + offset;
            let length = &lengths[row];
            let [ps, ss] = edges.offsets_with_tip(
                length[index],
                length[dense.len() - 1],
                row as f64 / SPAN_ROWS as f64,
                [sample.thickness_mm, outlet[row].thickness_mm],
            );
            let normal = if cylindrical {
                // La misma normal que `faces_at` con dz = 0 y dr = 1. El
                // perfil solo escala el desplazamiento; la pendiente de la
                // pared no entra en el espesor.
                thickness_direction(angle, sample.beta as f32, 0.0, 1.0)
            } else {
                let body_normal =
                    analytic_section_normal(&dense, index, row, offset, eff_direction)?;
                // En la transición de un borde redondeado 3D (dh/ds → ∞ en la punta),
                // si el álabe tiene inclinación (lean) y flecha (sweep), desplazar la
                // nariz a lo largo de la superficie S1 desliza lateralmente una cara
                // sobre la arista de entrada. Mezclamos suavemente hacia la normal real
                // de la superficie 3D en el tramo de borde (ratio < 1) y conservamos
                // exactamente `eff_direction` en todo el cuerpo del álabe (ratio == 1).
                let ratio = ((ps - ss).abs() / sample.thickness_mm.max(1e-6)).clamp(0.0, 1.0) as f32;
                if eff_direction != hm_design::ThicknessDirection::PerpendicularToSurface
                    && ratio < 0.999
                {
                    let surf_normal = analytic_section_normal(
                        &dense,
                        index,
                        row,
                        offset,
                        hm_design::ThicknessDirection::PerpendicularToSurface,
                    )?;
                    let w = ratio * ratio;
                    (body_normal * w + surf_normal * (1.0 - w))
                        .try_normalize()
                        .unwrap_or(surf_normal)
                } else {
                    body_normal
                }
            };
            let p = frame.point(sample.zr.x as f32, sample.zr.y as f32, angle);
            if offset == 0.0 {
                let half = (0.5 * sample.thickness_mm) as f32;
                let [np, ns] = if length[index] <= length[dense.len() - 1] * 0.5 {
                    [ps as f32, ss as f32]
                } else {
                    [half, -half]
                };
                nominal_pressure.push(p + normal * np);
                nominal_suction.push(p + normal * ns);
            }
            center.push(p);
            pressure.push(p + normal * ps as f32);
            suction.push(p + normal * ss as f32);
        }
    }
    let stock = outlet.map(|p| outlet::at_diameter(frame, p.zr.y));
    if edges.cutoff() {
        outlet::cutoff(frame, &dense, &mut pressure, &mut suction)?;
    }
    let finish = !edges.cutoff() && !edges.trailing.shape.rounded();
    outlet::machine(
        frame,
        &mut pressure,
        &mut suction,
        stock.map(|s| s && finish),
    )?;
    channel.fit_edges(frame, &mut pressure, cylindrical);
    channel.fit_edges(frame, &mut suction, cylindrical);
    if cylindrical || ruled_3d {
        // El contacto solo mueve cubo y tapa. Para cilíndrica 2D y reglada 3D,
        // cada sección intermedia sigue siendo la generatriz recta Cubo → Tapa.
        rule_cylindrical_span(&mut pressure);
        rule_cylindrical_span(&mut suction);
    }
    if offset == 0.0 {
        if cylindrical {
            // El cilíndrico conformado (el ataque Bézier es el defecto) sigue
            // teniendo metal para el STEP. El álabe de fibras no exporta sólido.
            builder.store_metal(frame, pressure.clone(), suction.clone(), SPAN_POINTS);
        } else {
            builder.store_cad_metal(frame, pressure.clone(), suction.clone(), SPAN_POINTS);
        }
        #[cfg(test)]
        if !cylindrical && builder.capture_fiber_metal {
            builder.store_metal(frame, pressure.clone(), suction.clone(), SPAN_POINTS);
        }
        outlet::machine(frame, &mut nominal_pressure, &mut nominal_suction, stock)?;
        channel.fit_edges(frame, &mut nominal_pressure, cylindrical);
        channel.fit_edges(frame, &mut nominal_suction, cylindrical);
        if cylindrical || ruled_3d {
            rule_cylindrical_span(&mut nominal_pressure);
            rule_cylindrical_span(&mut nominal_suction);
        }
        for &fiber in traces {
            let row = fiber.unwrap_or(Fiber::Mean).section_index() * SPAN_ROWS / 4;
            let line = sections
                .iter()
                .map(|section| {
                    let point = section[row];
                    frame.point(point.zr.x as f32, point.zr.y as f32, point.theta as f32)
                })
                .collect();
            builder.blade_lines.push((fiber, line));
        }
        record_outlet(
            builder,
            frame,
            &pressure,
            &suction,
            Some((&nominal_pressure, &nominal_suction)),
        );
    }
    edge_guides::capture(
        &mut builder.edge_guides,
        &pressure,
        &suction,
        &lengths,
        edges,
        if traces.len() >= 4 {
            &[0, 3, 6, 9, 12]
        } else {
            &[0, 6, 12]
        },
    );
    if cylindrical {
        channel.fit_edges(frame, &mut center, true);
        rule_cylindrical_span(&mut center);
    } else if ruled_3d {
        channel.fit_edges(frame, &mut center, false);
        rule_cylindrical_span(&mut center);
    }
    if offset == 0.0 {
        validate_built_metal(
            frame,
            builder.blade_pitch,
            &pressure,
            &suction,
            &center,
            SPAN_POINTS,
            false,
        )?;
    }
    builder.blade_face(&center, &pressure, BLADE_PS, false)?;
    builder.blade_face(&center, &suction, BLADE_SS, true)?;
    if !edges.leading.shape.rounded() {
        for i in 0..SPAN_ROWS {
            builder.quad(
                pressure[i],
                suction[i],
                suction[i + 1],
                pressure[i + 1],
                BLADE_EDGE,
            );
        }
    }
    cap_outlet(builder, frame, &pressure, &suction);
    Ok(())
}

fn cap_outlet(builder: &mut Builder, frame: &Frame, pressure: &[Vec3], suction: &[Vec3]) {
    let start = pressure.len() - SPAN_POINTS;
    let ends: [_; SPAN_POINTS] = std::array::from_fn(|i| [pressure[start + i], suction[start + i]]);
    outlet::cap(builder, frame, &ends);
}

fn record_outlet(
    builder: &mut Builder,
    frame: &Frame,
    pressure: &[Vec3],
    suction: &[Vec3],
    nominal: Option<(&[Vec3], &[Vec3])>,
) {
    builder.outlet_sections = [Fiber::Hub, Fiber::Mean, Fiber::Shroud]
        .into_iter()
        .filter_map(|fiber| {
            let row = fiber.section_index() * SPAN_ROWS / 4;
            let slice = |points: &[Vec3]| {
                points
                    .iter()
                    .skip(row)
                    .step_by(SPAN_POINTS)
                    .copied()
                    .collect::<Vec<_>>()
            };
            let pressure = slice(pressure);
            let suction = suction
                .get(suction.len().checked_sub(SPAN_POINTS)? + row)
                .copied()?;
            let reference = nominal.map(|(pressure, suction)| {
                (slice(pressure), suction[suction.len() - SPAN_POINTS + row])
            });
            outlet::measure(
                fiber,
                frame,
                builder.blade_pitch,
                &pressure,
                suction,
                reference
                    .as_ref()
                    .map(|(pressure, tip)| (pressure.as_slice(), *tip)),
            )
        })
        .collect();
}

/// Un punto de la línea media ya en milímetros, con su forma local: la
/// posición meridional (z, r), el ángulo de envolvimiento absoluto, el β del
/// metal, el espesor y el desarrollo meridional (dz, dr) del tramo que le
/// toca. `Frame` coloca el eje de rodete; esto describe el álabe.
#[derive(Clone, Copy)]
struct CamberStation {
    z: f32,
    r: f32,
    angle: f32,
    beta: f32,
    thickness_mm: f32,
    dz: f32,
    dr: f32,
}

/// Cara de presión y cara de succión de un punto: la posición del eje de
/// rodete desplazada el semiespesor por la normal a la línea media en el
/// plano desarrollado —`β` desde la tangente hacia el avance meridional
/// (dz, dr)—.
fn faces_at(frame: &Frame, station: CamberStation) -> (Vec3, Vec3) {
    let CamberStation {
        z,
        r,
        angle,
        beta,
        thickness_mm,
        dz,
        dr,
    } = station;
    let normal = thickness_direction(angle, beta, dz, dr);
    // El nominal ya está resuelto. No se eleva a 0,4 mm: un 0,3 escrito
    // y una punta que el perfil cierra a cero tienen que llegar así al CAD.
    let half = normal * (thickness_mm * 0.5);
    let center = frame.point(z, r, angle);
    (center + half, center - half)
}

/// Normal del espesor en el plano desarrollado. β se mide desde la tangente
/// periférica hacia el avance meridional (dz, dr).
fn thickness_direction(angle: f32, beta: f32, dz: f32, dr: f32) -> Vec3 {
    let (sin, cos) = angle.sin_cos();
    let tangent = Vec3::new(0.0, -sin, cos);
    let meridional = Vec3::new(-dz, dr * cos, dr * sin);
    let meridional = if meridional.length_squared() > 1.0e-12 {
        meridional.normalize()
    } else {
        Vec3::new(0.0, cos, sin)
    };
    meridional * beta.cos() - tangent * beta.sin()
}

fn walls_at(stations: &[ChannelStation], radius: f32) -> Option<([f32; 2], [f32; 2])> {
    if stations.is_empty() {
        return None;
    }
    if radius <= stations[0].r as f32 {
        return Some(pair(&stations[0]));
    }
    for window in stations.windows(2) {
        let r0 = window[0].r as f32;
        let r1 = window[1].r as f32;
        if radius <= r1 && r1 > r0 {
            let f = ((radius - r0) / (r1 - r0)).clamp(0.0, 1.0);
            return Some((
                mix(window[0].shroud_point, window[1].shroud_point, f),
                mix(window[0].hub_point, window[1].hub_point, f),
            ));
        }
    }
    Some(pair(stations.last().unwrap()))
}

fn pair(station: &ChannelStation) -> ([f32; 2], [f32; 2]) {
    (
        [
            station.shroud_point[0] as f32,
            station.shroud_point[1] as f32,
        ],
        [station.hub_point[0] as f32, station.hub_point[1] as f32],
    )
}

fn mix(a: [f64; 2], b: [f64; 2], f: f32) -> [f32; 2] {
    let f = f as f64;
    [
        (a[0] + (b[0] - a[0]) * f) as f32,
        (a[1] + (b[1] - a[1]) * f) as f32,
    ]
}

fn to_profile(points: &[[f64; 2]]) -> Vec<(f32, f32)> {
    points
        .iter()
        .map(|point| (point[0] as f32, point[1] as f32))
        .collect()
}

fn fallback(
    result: &DesignResult,
    geometry: &Geometry,
    r2: f32,
    center_z: f32,
) -> Result<ImpellerMesh, &'static str> {
    let mut builder = Builder::default();
    let b2 = (result.b2.si * 1000.0).clamp(5.0, 80.0) as f32;
    let hub_r = (r2 * 0.18).max(5.0);
    let z = Vec3::new(0.0, 0.0, center_z);
    let back = -b2 * 0.5;
    builder.lathe(
        &[
            (back - 2.0, hub_r),
            (b2 * 0.70, hub_r),
            (b2 * 0.95, hub_r * 0.78),
            (b2 * 1.16, hub_r * 0.42),
        ],
        64,
        HUB,
        z,
    );
    builder.blade_index_start = builder.indices.len() as u32;
    let frame = Frame {
        z_mid: 0.0,
        center_z,
        outlet_radius: (result.d2.si * 500.0) as f32,
    };
    let count = result.selection.blade_count as usize;
    let default_thickness = (r2 * 0.018).clamp(1.2, 4.5);
    let points = &geometry.impeller.blade;
    for blade in 0..count {
        let offset = TAU * blade as f32 / count as f32;
        let mut rings = Vec::with_capacity(points.len());
        for (index, point) in points.iter().enumerate() {
            let angle = point.theta as f32 + offset;
            let radial = Vec3::new(0.0, angle.cos(), angle.sin());
            let tangent = Vec3::new(0.0, -angle.sin(), angle.cos());
            let center = Vec3::new(0.0, 0.0, center_z) + radial * point.r as f32 * 1000.0;
            let fraction = index as f32 / (points.len() - 1).max(1) as f32;
            let thickness = nominal_station_mm(
                point.thickness,
                default_thickness,
                default_thickness * 0.55,
                fraction,
            )?;
            let normal = radial * (point.beta as f32).cos() - tangent * (point.beta as f32).sin();
            let half = normal * (thickness * 0.5);
            rings.push([
                center + half + Vec3::X * (b2 * 0.5 - 2.0),
                center + half + Vec3::X * (-b2 * 0.5 + 1.0),
                center - half + Vec3::X * (-b2 * 0.5 + 1.0),
                center - half + Vec3::X * (b2 * 0.5 - 2.0),
            ]);
        }
        if blade == 0 {
            builder.blade_lines.push((
                None,
                rings.iter().map(|[a, _, c, _]| (*a + *c) * 0.5).collect(),
            ));
        }
        if let Some(exit) = points.last() {
            machine_rings(&frame, &mut rings, [exit.r * 1000.0; 2])?;
        }
        edge_guides::ruled(&mut builder.edge_guides, &rings);
        for pair in rings.windows(2) {
            let [a0, b0, c0, d0] = pair[0];
            let [a1, b1, c1, d1] = pair[1];
            builder.quad(a0, b0, b1, a1, BLADE_PS);
            builder.quad(d0, d1, c1, c0, BLADE_SS);
        }
        if let Some(&[a, b, c, d]) = rings.last() {
            outlet::cap(&mut builder, &frame, &[[b, c], [a, d]]);
        }
    }
    Ok(builder.finish())
}

#[derive(Default)]
struct Builder {
    chord_refinement: u32,
    #[cfg(test)]
    capture_fiber_metal: bool,
    vertices: Vec<MeshVertex>,
    indices: Vec<u32>,
    min: Vec3,
    max: Vec3,
    blade_lines: Vec<(Option<Fiber>, Vec<Vec3>)>,
    edge_guides: [EdgeGuides; 2],
    blade_index_start: u32,
    blade_pitch: f32,
    outlet_sections: Vec<OutletSection>,
    frame: Option<Frame>,
    metal: Option<BladeMetal>,
    cad_metal: Option<BladeMetal>,
}

impl Builder {
    fn store_metal(&mut self, frame: &Frame, pressure: Vec<Vec3>, suction: Vec<Vec3>, span: usize) {
        self.metal = Some(BladeMetal {
            frame: *frame,
            pressure,
            suction,
            span,
        });
    }

    fn store_cad_metal(
        &mut self,
        frame: &Frame,
        pressure: Vec<Vec3>,
        suction: Vec<Vec3>,
        span: usize,
    ) {
        self.cad_metal = Some(BladeMetal {
            frame: *frame,
            pressure,
            suction,
            span,
        });
    }

    /// Cada lado conserva vértices propios en sus bordes. Dentro de la
    /// cara, cada vértice comparte la normal ponderada por área.
    fn blade_face(
        &mut self,
        camber: &[Vec3],
        positions: &[Vec3],
        color: [f32; 4],
        reverse: bool,
    ) -> Result<(), &'static str> {
        let base = self.vertices.len() as u32;
        let mut normals = vec![Vec3::ZERO; positions.len()];
        for section in 0..(positions.len() / SPAN_POINTS - 1) {
            for row in 0..SPAN_ROWS {
                let a = section * SPAN_POINTS + row;
                let b = a + 1;
                let d = a + SPAN_POINTS;
                let c = d + 1;
                for [a, b, c] in [[a, b, c], [a, c, d]] {
                    let [a, b, c] = if reverse { [a, c, b] } else { [a, b, c] };
                    // La punta redondeada une presión y succión a propósito.
                    // Ese triángulo no tiene área: no es un pliegue.
                    if [a, b, c]
                        .into_iter()
                        .all(|index| positions[index].distance(camber[index]) <= TIP_JOIN_MM)
                    {
                        continue;
                    }
                    let normal = (positions[b] - positions[a]).cross(positions[c] - positions[a]);
                    let reference = (camber[b] - camber[a]).cross(camber[c] - camber[a]);
                    let alignment = normal.dot(reference);
                    if !alignment.is_finite() || alignment <= 0.0 {
                        return Err("la cara del álabe tiene un triángulo degenerado o invertido");
                    }
                    for index in [a, b, c] {
                        normals[index] += normal;
                        self.indices.push(base + index as u32);
                    }
                }
            }
        }
        for ((&position, &camber_point), normal) in positions.iter().zip(camber).zip(normals) {
            // La punta unida no aporta área. Si ningún triángulo vecino la
            // cubre, igual hace falta una normal finita para el vértice.
            let normal = normal.try_normalize().unwrap_or_else(|| {
                if position.distance(camber_point) <= TIP_JOIN_MM {
                    Vec3::X
                } else {
                    Vec3::ZERO
                }
            });
            if normal == Vec3::ZERO {
                return Err("la cara del álabe tiene una normal inválida");
            }
            self.min = self.min.min(position);
            self.max = self.max.max(position);
            self.vertices.push(MeshVertex {
                position: position.to_array(),
                normal: normal.to_array(),
                color,
            });
        }
        Ok(())
    }

    fn tri(&mut self, a: Vec3, b: Vec3, c: Vec3, color: [f32; 4]) {
        let normal = (b - a).cross(c - a).normalize_or_zero();
        let base = self.vertices.len() as u32;
        for position in [a, b, c] {
            self.min = self.min.min(position);
            self.max = self.max.max(position);
            self.vertices.push(MeshVertex {
                position: position.to_array(),
                normal: normal.to_array(),
                color,
            });
        }
        self.indices.extend_from_slice(&[base, base + 1, base + 2]);
    }

    fn quad(&mut self, a: Vec3, b: Vec3, c: Vec3, d: Vec3, color: [f32; 4]) {
        self.tri(a, b, c, color);
        self.tri(a, c, d, color);
    }

    fn cap_material_cut(
        &mut self,
        frame: &Frame,
        profile: &[(f32, f32)],
        start: f32,
        end: f32,
        color: [f32; 4],
    ) {
        // Cada franja entre radios consecutivos queda limitada por rectas.
        // Emparejar las intersecciones admite escalones y contornos cóncavos.
        let mut radii: Vec<_> = profile.iter().map(|&(_, r)| r).collect();
        radii.sort_by(f32::total_cmp);
        radii.dedup();
        let mut edges = Vec::new();
        for pair in radii.windows(2) {
            let (lo, hi) = (pair[0], pair[1]);
            edges.clear();
            for edge in profile.windows(2) {
                let ((a, ra), (b, rb)) = (edge[0], edge[1]);
                if ra.min(rb) <= lo && ra.max(rb) >= hi {
                    let at = |r| a + (b - a) * ((r - ra) / (rb - ra));
                    edges.push((at(lo), at(hi)));
                }
            }
            edges.sort_by(|a, b| (a.0 + a.1).total_cmp(&(b.0 + b.1)));
            for pair in edges.chunks_exact(2) {
                let (left, right) = (pair[0], pair[1]);
                for angle in [start, end] {
                    let (a, b, c, d) = (
                        frame.point(left.0, lo, angle),
                        frame.point(right.0, lo, angle),
                        frame.point(right.1, hi, angle),
                        frame.point(left.1, hi, angle),
                    );
                    let flip = angle == end;
                    if right.0 > left.0 {
                        if flip {
                            self.tri(a, c, b, color)
                        } else {
                            self.tri(a, b, c, color)
                        }
                    }
                    if right.1 > left.1 {
                        if flip {
                            self.tri(a, d, c, color)
                        } else {
                            self.tri(a, c, d, color)
                        }
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn revolve(
        &mut self,
        frame: &Frame,
        profile: &[(f32, f32)],
        segments: usize,
        color: [f32; 4],
        start: f32,
        end: f32,
    ) {
        if profile.len() < 2 {
            return;
        }
        let step = (end - start) / segments as f32;
        for segment in 0..segments {
            let a0 = start + step * segment as f32;
            let a1 = a0 + step;
            for pair in profile.windows(2) {
                let (z0, r0) = pair[0];
                let (z1, r1) = pair[1];
                let p00 = frame.point(z0, r0, a0);
                let p01 = frame.point(z0, r0, a1);
                let p10 = frame.point(z1, r1, a0);
                let p11 = frame.point(z1, r1, a1);
                if r0 <= 1.0e-4 && r1 <= 1.0e-4 {
                    continue;
                }
                if r0 <= 1.0e-4 {
                    self.tri(p00, p11, p10, color);
                } else if r1 <= 1.0e-4 {
                    self.tri(p00, p01, p11, color);
                } else {
                    self.quad(p00, p01, p11, p10, color);
                }
            }
        }
    }

    fn lathe(&mut self, profile: &[(f32, f32)], segments: usize, color: [f32; 4], center: Vec3) {
        for pair in profile.windows(2) {
            let (x0, r0) = pair[0];
            let (x1, r1) = pair[1];
            for index in 0..segments {
                let a0 = TAU * index as f32 / segments as f32;
                let a1 = TAU * (index + 1) as f32 / segments as f32;
                let point = |x: f32, r: f32, angle: f32| {
                    center + Vec3::new(x, r * angle.cos(), r * angle.sin())
                };
                let p00 = point(x0, r0, a0);
                let p01 = point(x0, r0, a1);
                let p10 = point(x1, r1, a0);
                let p11 = point(x1, r1, a1);
                if r0 <= 1.0e-4 && r1 <= 1.0e-4 {
                    continue;
                }
                if r0 <= 1.0e-4 {
                    self.tri(p00, p11, p10, color);
                } else if r1 <= 1.0e-4 {
                    self.tri(p00, p01, p11, color);
                } else {
                    self.quad(p00, p01, p11, p10, color);
                }
            }
        }
    }

    fn finish(self) -> ImpellerMesh {
        let center = (self.min + self.max) * 0.5;
        let radius = (self.max - self.min).length() * 0.5;
        ImpellerMesh {
            vertices: self.vertices,
            indices: self.indices,
            center,
            radius: radius.max(1.0),
            blade_lines: self.blade_lines,
            edge_guides: self.edge_guides,
            blade_index_start: self.blade_index_start,
            outlet_sections: self.outlet_sections,
            blade_pitch: self.blade_pitch,
            frame: self.frame,
            metal: self.metal,
            cad_metal: self.cad_metal,
        }
    }
}

fn mean_span_point(face: &[Vec3], span: usize, station: usize) -> Vec3 {
    let row = &face[station * span..(station + 1) * span];
    let position = 0.5 * (span - 1) as f32;
    let index = (position as usize).min(span - 2);
    row[index].lerp(row[index + 1], position - index as f32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hm_design::geometry::{ConformalPoint, geometry, geometry_with_meridian};
    use hm_design::mechanics::{self, DEFAULT_SHAFT_SHEAR_STRESS};
    use hm_design::meridian::{MeridianEdits, meridional_model, meridional_model_with};
    use hm_design::{DesignInput, design};
    use hm_units::{Quantity, parse_unit};

    fn sample() -> (DesignInput, DesignResult, Geometry) {
        let input = DesignInput {
            q: Quantity::new(120.0, parse_unit("m3/h").unwrap()),
            h: Quantity::new(45.0, parse_unit("m").unwrap()),
            n: Quantity::new(2900.0, parse_unit("rpm").unwrap()),
            rho: Quantity::new(998.2, parse_unit("kg/m3").unwrap()),
            eta_m: 0.95,
            npsha: None,
            nu: None,
        };
        let result = design(&input).expect("diseño válido");
        let geometry = geometry(&input, &result).expect("geometría válida");
        (input, result, geometry)
    }

    #[test]
    fn measure_edge_sampling_convergence() {
        use hm_design::blade_edges::{EdgeProfile, EdgeShape};
        use hm_design::{BladeShape, DesignOptions, ImpellerKind, design_with_options};

        let (mut input, _, _) = sample();
        input.q = Quantity::new(360.0, parse_unit("m3/h").unwrap());
        input.h = Quantity::new(15.0, parse_unit("m").unwrap());
        let cases = [
            (
                "transicion_02",
                EdgeProfile {
                    shape: EdgeShape::Linear,
                    hub_length: 0.02,
                    shroud_length: 0.02,
                    ..EdgeProfile::default()
                },
            ),
            (
                "limado_asimetrico",
                EdgeProfile {
                    shape: EdgeShape::FiledSuction,
                    uniform: false,
                    hub_length: 0.08,
                    shroud_length: 0.13,
                    hub_end_fraction: 0.6,
                    shroud_end_fraction: 0.4,
                    ..EdgeProfile::default()
                },
            ),
            (
                "salida_inclinada",
                EdgeProfile {
                    meridional_cutoff: true,
                    ..EdgeProfile::default()
                },
            ),
        ];
        for (name, trailing) in cases {
            let result = design_with_options(
                &input,
                &DesignOptions {
                    impeller: Some(ImpellerKind::SemiAxial),
                    blade_shape: BladeShape::Free3d,
                    blade_edges: BladeEdges {
                        trailing,
                        ..BladeEdges::default()
                    },
                    ..DesignOptions::default()
                },
            )
            .unwrap();
            let model = meridional_model(&result).unwrap();
            assert!((model.outlet().hub[1] - model.outlet().shroud[1]).abs() > 1.0);
            let geometry = geometry_with_meridian(&input, &result, &model).unwrap();
            let mut previous: Option<Vec<OutletSection>> = None;
            let mut triangles = 0;
            for refinement in [1, 2, 4] {
                let mesh = impeller_with_chord_refinement(
                    &result,
                    &geometry,
                    Some(&model),
                    None,
                    refinement,
                    false,
                );
                let mesh = match mesh {
                    Ok(mesh) => mesh,
                    Err(error) if refinement > 1 => {
                        println!("malla {name} x{refinement}: rechazada: {error}");
                        previous = None;
                        continue;
                    }
                    Err(error) => panic!("{name} ×{refinement}: {error}"),
                };
                let count = (mesh.indices.len() - mesh.blade_index_start as usize) / 3;
                assert!(count > triangles);
                triangles = count;
                let sections = mesh.outlet_sections;
                assert_eq!(sections.len(), 3);
                let gap = sections
                    .iter()
                    .map(|s| s.gap_mm())
                    .fold(f32::INFINITY, f32::min);
                let mean = sections.iter().find(|s| s.fiber == Fiber::Mean).unwrap();
                let (tip_delta, thickness_delta, gap_delta) =
                    previous
                        .as_ref()
                        .map_or((0.0_f32, 0.0_f32, 0.0_f32), |older| {
                            older.iter().zip(&sections).fold(
                                (0.0_f32, 0.0_f32, 0.0_f32),
                                |acc, (a, b)| {
                                    assert_eq!(a.fiber, b.fiber);
                                    (
                                        acc.0
                                            .max(a.pressure_tip.distance(b.pressure_tip))
                                            .max(a.suction_tip.distance(b.suction_tip)),
                                        acc.1.max((a.thickness_mm - b.thickness_mm).abs()),
                                        acc.2.max((a.gap_mm() - b.gap_mm()).abs()),
                                    )
                                },
                            )
                        });
                assert!(gap.is_finite() && gap > 0.0);
                println!(
                    "malla {name} x{refinement}: tri={count} esp_medio={:.6} garganta_min={gap:.6} Δpunta={tip_delta:.6} Δesp={thickness_delta:.6} Δgarganta={gap_delta:.6}",
                    mean.thickness_mm,
                );
                previous = Some(sections);
            }
        }
    }

    #[test]
    fn the_backup_thickness_rejects_a_diameter_that_inverts_its_limits() {
        let (input, mut result, geometry) = sample();
        let mechanics =
            mechanics::mechanics(&input, &result, DEFAULT_SHAFT_SHEAR_STRESS).expect("mecánica");
        let model = meridional_model(&result).expect("meridiano");
        let explicit = mechanics.blade_thickness;
        assert!(explicit > 0.001, "el caso necesita un espesor explícito");

        // 33 mm queda debajo del umbral (≈ 33,33 mm) y 34 mm encima.
        // 10 mm además cae bajo el radio de referencia de 8 mm.
        for (mm, backup_fits) in [(10.0, false), (30.0, false), (33.0, false), (34.0, true)] {
            let diameter_m = mm / 1000.0;
            let radius_mm = ((diameter_m * 500.0) as f32).max(8.0);
            let maximum = radius_mm * 0.06;
            let drawn = nominal_blade_thickness(Some(explicit), radius_mm, diameter_m)
                .expect("el espesor explícito no usa el respaldo");
            assert!((f64::from(drawn) - explicit * 1000.0).abs() < 1e-3);
            let backup = nominal_blade_thickness(None, radius_mm, diameter_m);
            if backup_fits {
                let thickness = backup.expect("respaldo dentro del dominio");
                assert!(
                    (thickness - 1.0).abs() < 1e-4,
                    "en {mm} mm el 2 % del radio sube al mínimo de 1 mm, no a {thickness}"
                );
            } else {
                let error = backup.expect_err("respaldo con límites invertidos");
                assert!(error.contains(&format!("{mm:.2}")), "{error}");
                assert!(error.contains("1.0 mm"), "{error}");
                assert!(
                    error.contains(&format!("{maximum:.2}")),
                    "{error} frente a máximo {maximum:.2}"
                );
            }

            result.d2 = hm_units::Quantity::new(mm, parse_unit("mm").unwrap());
            let from_mesh = impeller(&result, &geometry, Some(&model), None);
            if backup_fits {
                if let Err(error) = &from_mesh {
                    assert!(
                        !error.contains("espesor de respaldo"),
                        "D₂ {mm} mm no debe rechazar el respaldo: {error}"
                    );
                }
            } else {
                let Err(error) = from_mesh else {
                    panic!("la malla debe devolver el límite con D₂ {mm} mm");
                };
                assert!(error.contains(&format!("{mm:.2}")), "{error}");
                assert!(error.contains("espesor de respaldo"), "{error}");
            }
            if let Err(error) = impeller(&result, &geometry, Some(&model), Some(&mechanics)) {
                assert!(
                    !error.contains("espesor de respaldo"),
                    "D₂ {mm} mm con espesor explícito: {error}"
                );
            }
        }
        let wide = nominal_blade_thickness(None, 100.0, 0.2).expect("D₂ 200 mm");
        assert!((wide - 2.0).abs() < 1e-4);
    }

    #[test]
    fn nominal_thickness_rejects_an_explicit_invalid_value_and_keeps_zero_as_backup() {
        for (mm, expected) in [(0.3_f32, 0.3), (0.4, 0.4), (0.5, 0.5)] {
            let got = nominal_station_mm(f64::from(mm) / 1000.0, 4.0, 2.0, 0.5).unwrap();
            assert!(
                (got - expected).abs() < 1e-4,
                "{got} mm frente a {expected}"
            );
        }
        assert!((nominal_station_mm(0.0, 4.0, 2.0, 0.0).unwrap() - 4.0).abs() < 1e-5);
        assert!((nominal_station_mm(0.0, 4.0, 2.0, 1.0).unwrap() - 2.0).abs() < 1e-5);
        assert!((nominal_station_mm(0.0, 4.0, 2.0, 0.5).unwrap() - 3.0).abs() < 1e-5);
        assert!(nominal_station_mm(-0.001, 4.0, 2.0, 0.5).is_err());
        assert!(nominal_station_mm(f64::NAN, 4.0, 2.0, 0.5).is_err());
        assert!(nominal_station_mm(f64::INFINITY, 4.0, 2.0, 0.5).is_err());

        let backup = nominal_blade_thickness(None, 100.0, 0.2).unwrap();
        let zero = nominal_blade_thickness(Some(0.0), 100.0, 0.2).unwrap();
        assert!((backup - zero).abs() < 1e-5);
        assert!((backup - 2.0).abs() < 1e-4);
        let invalid = nominal_blade_thickness(Some(-0.001), 100.0, 0.2).unwrap_err();
        assert!(invalid.contains("no es válido"), "{invalid}");
        assert!(!invalid.contains("respaldo no cabe"), "{invalid}");
        let missing = nominal_blade_thickness(Some(f64::NAN), 100.0, 0.2).unwrap_err();
        assert!(missing.contains("no es válido"), "{missing}");
    }

    #[test]
    fn the_same_nominal_reaches_the_blunt_face_the_profile_the_passage_and_the_cad() {
        use hm_design::blade_edges::{BladeEdges, EdgeProfile};
        use hm_design::blade_flow::blade_passage;

        let (input, mut result, mut geometry) = sample();
        assert!(geometry.impeller.fibers.is_empty(), "el caso es cilíndrico");
        for point in &mut geometry.impeller.blade {
            point.thickness = 0.0003;
        }
        let model = meridional_model(&result).expect("meridiano");
        let blunt = BladeEdges {
            leading: EdgeProfile::default(),
            trailing: EdgeProfile::default(),
        };
        result.selection.blade_edges = blunt;
        let passage =
            blade_passage(&input, &result, &geometry.impeller, Some(&model), None).expect("paso");
        let pitch = std::f64::consts::TAU / f64::from(result.selection.blade_count);
        // El paso remuestrea entre estaciones. Los extremos coinciden con la
        // línea media: ahí el espesor que recibe el flujo es el nominal.
        for (row, point) in [0, passage.radii.len() - 1].into_iter().zip([
            geometry.impeller.blade.first().unwrap(),
            geometry.impeller.blade.last().unwrap(),
        ]) {
            let thickness =
                (pitch * passage.radii[row] * point.beta.sin() - passage.openings[row]) * 1000.0;
            assert!(
                (thickness - 0.3).abs() < 1e-3,
                "el paso romo en la fila {row} mide {thickness} mm"
            );
        }
        let mesh = impeller(&result, &geometry, Some(&model), None).expect("malla roma");
        let cad = mesh.metal.as_ref().expect("el romo cilíndrico es el CAD");
        let stations = cad.pressure.len() / cad.span;
        let gaps: Vec<_> = (0..stations)
            .map(|station| mean_gap(cad, station))
            .collect();
        let mid = stations / 2;
        assert!(
            (gaps[mid] - 0.3).abs() < 0.05,
            "la cara roma en {mid} mide {} mm; muestras {gaps:?}",
            gaps[mid]
        );

        result.selection.blade_edges = BladeEdges::default();
        let profiled = blade_passage(&input, &result, &geometry.impeller, Some(&model), None)
            .expect("paso perfilado");
        let inlet = (pitch * geometry.impeller.blade[0].r * geometry.impeller.blade[0].beta.sin()
            - profiled.openings[0])
            * 1000.0;
        assert!(inlet < 0.05, "la punta del paso mide {inlet} mm");
        let last = profiled.radii.len() - 1;
        let exit = geometry.impeller.blade.last().unwrap();
        let outlet =
            (pitch * profiled.radii[last] * exit.beta.sin() - profiled.openings[last]) * 1000.0;
        assert!(
            (outlet - 0.3).abs() < 1e-3,
            "la salida del paso perfilado mide {outlet} mm"
        );
        let mesh = impeller(&result, &geometry, Some(&model), None).expect("malla perfilada");
        let cad = mesh
            .metal
            .as_ref()
            .expect("el perfilado cilíndrico es el CAD");
        let stations = cad.pressure.len() / cad.span;
        let tip = wall_gap(cad, 0, 0);
        assert!(tip < 0.05, "la punta del CAD mide {tip} mm, no el nominal");
        let station = stations * 2 / 3;
        let hub = wall_gap(cad, station, 0);
        let shroud = wall_gap(cad, station, cad.span - 1);
        assert!(
            (hub - 0.3).abs() < 0.05 && (shroud - 0.3).abs() < 0.05,
            "la cara perfilada en {station} mide cubo {hub} mm y tapa {shroud} mm"
        );
    }

    #[test]
    fn a_missing_thickness_uses_the_same_backup_on_the_cylinder_and_the_fibers() {
        use hm_design::blade_edges::{BladeEdges, EdgeProfile};

        let blunt = BladeEdges {
            leading: EdgeProfile::default(),
            trailing: EdgeProfile::default(),
        };
        let (input, mut result, mut geometry) = sample();
        let mut mechanics =
            mechanics::mechanics(&input, &result, DEFAULT_SHAFT_SHEAR_STRESS).expect("mecánica");
        mechanics.blade_thickness = 0.004;
        mechanics.trailing_edge_thickness = 0.002;
        for point in &mut geometry.impeller.blade {
            point.thickness = 0.0;
        }
        result.selection.blade_edges = blunt;
        let model = meridional_model(&result).expect("meridiano");
        let mesh = impeller(&result, &geometry, Some(&model), Some(&mechanics)).expect("cilindro");
        let cad = mesh.metal.as_ref().expect("CAD cilíndrico");
        let mid = geometry.impeller.blade.len() / 2;
        let fraction = mid as f32 / (geometry.impeller.blade.len() - 1) as f32;
        let expected = 4.0 + (2.0 - 4.0) * fraction;
        let gap = mean_gap(cad, mid);
        assert!(
            (gap - expected).abs() < 0.05,
            "el respaldo cilíndrico mide {gap} mm y la recta pide {expected}"
        );
        geometry.impeller.blade[0].thickness = f64::NAN;
        let Err(error) = impeller(&result, &geometry, Some(&model), Some(&mechanics)) else {
            panic!("un espesor no finito tiene que rechazarse");
        };
        assert!(error.contains("no es válido"), "{error}");

        let input = DesignInput {
            q: Quantity::new(360.0, parse_unit("m3/h").unwrap()),
            h: Quantity::new(20.0, parse_unit("m").unwrap()),
            n: Quantity::new(1450.0, parse_unit("rpm").unwrap()),
            ..input
        };
        let mut result = design(&input).expect("mixto");
        let mut geometry = geometry_of(&input, &result);
        assert!(
            !geometry.impeller.fibers.is_empty(),
            "el caso mixto tiene fibras"
        );
        let mut mechanics =
            mechanics::mechanics(&input, &result, DEFAULT_SHAFT_SHEAR_STRESS).expect("mecánica");
        mechanics.blade_thickness = 0.004;
        mechanics.trailing_edge_thickness = 0.002;
        for fiber in &mut geometry.impeller.fibers {
            for point in &mut fiber.points {
                point.thickness = 0.0;
            }
        }
        result.selection.blade_edges = blunt;
        let model = meridional_model(&result).expect("meridiano mixto");
        let mesh = impeller(&result, &geometry, Some(&model), Some(&mechanics)).expect("fibras");
        let count = geometry.impeller.fibers[0].points.len();
        let mid = count / 2;
        let fraction = mid as f32 / (count - 1) as f32;
        let expected = 4.0 + (2.0 - 4.0) * fraction;
        let gap = fiber_mean_gap(&mesh, count, mid);
        assert!(
            (gap - expected).abs() < 0.05,
            "el respaldo de las fibras mide {gap} mm y la recta pide {expected}"
        );
        geometry.impeller.fibers[0].points[0].thickness = -0.001;
        let Err(error) = impeller(&result, &geometry, Some(&model), Some(&mechanics)) else {
            panic!("un espesor negativo tiene que rechazarse");
        };
        assert!(error.contains("no es válido"), "{error}");
    }

    fn geometry_of(input: &DesignInput, result: &DesignResult) -> Geometry {
        geometry(input, result).expect("geometría")
    }

    fn mean_gap(cad: &BladeMetal, station: usize) -> f32 {
        let pressure = mean_span_point(&cad.pressure, cad.span, station);
        let suction = mean_span_point(&cad.suction, cad.span, station);
        pressure.distance(suction)
    }

    fn wall_gap(cad: &BladeMetal, station: usize, row: usize) -> f32 {
        let index = station * cad.span + row;
        cad.pressure[index].distance(cad.suction[index])
    }

    fn fiber_mean_gap(mesh: &ImpellerMesh, stations: usize, station: usize) -> f32 {
        let count = stations * SPAN_POINTS;
        let start = mesh.blade_index_start as usize;
        let row = SPAN_POINTS / 2;
        let index = station * SPAN_POINTS + row;
        let pressure = Vec3::from(mesh.vertices[start + index].position);
        let suction = Vec3::from(mesh.vertices[start + count + index].position);
        pressure.distance(suction)
    }

    #[test]
    fn the_4hh_blade_roots_follow_both_hydraulic_walls() {
        let (name, _, point) = crate::design::SAMPLES[4];
        let workspace = crate::project::Workspace::generate(&point, name).unwrap();
        let mut edits = hm_engine::design_edits(&workspace.project);
        edits.blade_setup.shape = hm_design::BladeShape::Free2d;
        let workspace = workspace.with_design(&edits).unwrap();
        let workspace = workspace
            .with_material(workspace.material_dimensions())
            .unwrap();
        let model = workspace.meridian().unwrap();
        let metal = workspace.mesh.metal.as_ref().expect("álabe cilíndrico");
        for (row, name) in [0, metal.span - 1]
            .into_iter()
            .zip(["Tapa trasera", "Tapa delantera"])
        {
            let wall = &model.curve(name).unwrap().points;
            let mut max_error = 0.0_f64;
            for face in [&metal.pressure, &metal.suction] {
                for &position in face.iter().skip(row).step_by(metal.span) {
                    let point = DVec2::new(
                        f64::from(metal.frame.z_mid - position.x),
                        outlet::radius(&metal.frame, position),
                    );
                    let distance = wall
                        .windows(2)
                        .map(|pair| {
                            let a = DVec2::from_array(pair[0]);
                            let b = DVec2::from_array(pair[1]);
                            let d = b - a;
                            let t = ((point - a).dot(d) / d.length_squared()).clamp(0.0, 1.0);
                            point.distance(a + t * d)
                        })
                        .fold(f64::INFINITY, f64::min);
                    max_error = max_error.max(distance);
                }
            }
            assert!(
                max_error < 0.001,
                "{name}: separación de hasta {max_error:.3} mm"
            );
        }
        if hm_cad_occt::occt_linked() {
            let path = std::env::temp_dir().join(format!("hmflow-4hh-{}.step", std::process::id()));
            let written = workspace.write_material_step(&path);
            let reopened = written.and_then(|_| {
                hm_cad_occt::impeller::inspect_step(&path).map_err(|error| error.to_string())
            });
            let _ = std::fs::remove_file(&path);
            let inspection = reopened.expect("4HH como sólido STEP");
            let diameter = workspace.analysis.result.d2.si * 1000.0;
            assert!((inspection.diameter_mm - diameter).abs() < 0.01);
        }
    }

    #[test]
    fn the_impeller_uses_the_meridional_channel() {
        let (input, result, geometry) = sample();
        let mechanics =
            mechanics::mechanics(&input, &result, DEFAULT_SHAFT_SHEAR_STRESS).expect("mecánica");
        let edits = MeridianEdits {
            hub_diameter: Some(mechanics.hub_diameter * 1000.0),
            ..Default::default()
        };
        let model = meridional_model_with(&result, &edits)
            .or_else(|_| meridional_model(&result))
            .expect("meridiano");
        let mesh = impeller(&result, &geometry, Some(&model), Some(&mechanics)).expect("malla");
        assert!(!mesh.vertices.is_empty());
        assert!(!mesh.indices.is_empty());
        assert!(mesh.radius.is_finite() && mesh.radius > 0.0);
        assert!(mesh.center.is_finite());
        assert_eq!(mesh.indices.len() % 3, 0);
        assert!(mesh.vertices.iter().all(|vertex| {
            vertex.position.iter().all(|value| value.is_finite())
                && vertex.normal.iter().all(|value| value.is_finite())
        }));
        // Sin sombra ni tapas: todas las superficies son opacas y están las
        // tres familias (tapa, cubo y álabe).
        assert!(mesh.vertices.iter().all(|vertex| vertex.color[3] == 1.0));
        assert!(mesh.vertices.iter().any(|vertex| vertex.color == SHROUD));
        assert!(mesh.vertices.iter().any(|vertex| vertex.color == HUB));
        assert!(mesh.vertices.iter().any(|vertex| vertex.color == BLADE_PS));
    }

    #[test]
    fn the_blade_draws_the_metal_of_the_camber_line() {
        // nq 30,5: álabe cilíndrico. El espesor sale de la línea media, no
        // del nominal de mecánica: el mesh se construye entero sin mecánica.
        let (_input, result, geometry) = sample();
        assert!(geometry.impeller.fibers.is_empty());
        assert!(
            geometry
                .impeller
                .blade
                .iter()
                .all(|point| point.thickness > 0.0),
            "el motor asigna metal a cada punto de la línea media"
        );
        let model = meridional_model(&result).expect("meridiano");
        let mesh = impeller(&result, &geometry, Some(&model), None).expect("malla");
        assert!(mesh.vertices.iter().any(|vertex| vertex.color == BLADE_PS));
        assert!(
            mesh.vertices
                .iter()
                .any(|vertex| vertex.color == BLADE_EDGE),
            "la tapa roma de salida sigue cerrando el álabe"
        );
        assert!(
            mesh.vertices
                .iter()
                .all(|vertex| { vertex.position.iter().all(|value| value.is_finite()) })
        );
    }

    #[test]
    fn the_cylindrical_section_does_not_change_when_the_edge_is_profiled() {
        use hm_design::blade_edges::{BladeEdges, EdgeProfile, EdgeShape};
        use hm_design::geometry::{BLADE_STEPS, BLADE_STEPS_SHAPED, camber_line_shaped};

        let (input, _, _) = sample();
        let result = hm_design::design_with_options(
            &input,
            &hm_design::DesignOptions {
                blade_shape: hm_design::BladeShape::Free2d,
                ..Default::default()
            },
        )
        .expect("diseño cilíndrico");
        let shape = geometry(&input, &result).expect("geometría");
        let blade = &shape.impeller.blade;
        assert!(shape.impeller.fibers.is_empty());
        assert_eq!(blade.len(), BLADE_STEPS + 1);
        assert_eq!(
            result.selection.blade_edges.leading.shape,
            EdgeShape::Bezier
        );
        assert_eq!(
            result.selection.blade_edges.trailing.shape,
            EdgeShape::Blunt
        );
        assert!((result.selection.blade_edges.leading.hub_length - 0.10).abs() < 1e-12);

        let mut blunt_result = result.clone();
        blunt_result.selection.blade_edges = BladeEdges {
            leading: EdgeProfile::default(),
            trailing: EdgeProfile::default(),
        };
        let blunt_geometry = geometry(&input, &blunt_result).expect("geometría roma");
        assert_eq!(blunt_geometry.impeller.blade, *blade);

        let model = meridional_model(&result).expect("meridiano");
        let blunt_mesh = impeller(&blunt_result, &shape, Some(&model), None).expect("malla roma");
        let shaped_mesh = impeller(&result, &shape, Some(&model), None).expect("malla perfilada");
        let blunt_metal = blunt_mesh.metal.as_ref().expect("metal romo");
        let shaped_metal = shaped_mesh.metal.as_ref().expect("metal perfilado");
        assert_eq!(blunt_metal.span, 2);
        assert_eq!(shaped_metal.span, SPAN_POINTS);
        assert_eq!(blunt_metal.pressure.len(), blade.len() * 2);

        let chord = developed_chord(
            blade
                .iter()
                .map(|point| [0.0, point.r * 1000.0, point.theta]),
        );
        let total = *chord.last().expect("cuerda");
        let stations = model.blade_meridian().stations;
        let wall = |radius_m: f64| {
            walls_at(&stations, (radius_m * 1000.0) as f32).expect("pared en el radio del álabe")
        };
        let slope = |index: usize| {
            let (shroud_a, hub_a) = wall(blade[index].r);
            let (shroud_b, hub_b) = wall(blade[index + 1].r);
            let side = |a: [f32; 2], b: [f32; 2]| {
                let dr = f64::from(b[1] - a[1]);
                if dr.abs() < 1e-3 {
                    f64::INFINITY
                } else {
                    (f64::from(b[0] - a[0]) / dr).abs()
                }
            };
            side(hub_a, hub_b).max(side(shroud_a, shroud_b))
        };
        let nearest = |points: &[Vec3], row: usize, target: Vec3| {
            points
                .iter()
                .skip(row)
                .step_by(shaped_metal.span)
                .map(|point| point.distance(target))
                .fold(f32::INFINITY, f32::min)
        };
        let mut saw_nose = false;
        let mut steep = (0.0_f64, 0_usize);
        let mut flat = (f64::INFINITY, 0_usize);
        for (index, _) in blade.iter().enumerate() {
            let fraction = chord[index] / total;
            let mut gap = 0.0_f32;
            for (blunt_face, shaped_face) in [
                (&blunt_metal.pressure, &shaped_metal.pressure),
                (&blunt_metal.suction, &shaped_metal.suction),
            ] {
                for row in [0, shaped_metal.span - 1] {
                    let target = blunt_face[index * blunt_metal.span + usize::from(row != 0)];
                    gap = gap.max(nearest(shaped_face, row, target));
                }
            }
            if index == 0 {
                assert!(gap > 0.2, "el perfil no adelgaza el ataque ({gap:.3} mm)");
                saw_nose = true;
                let tip = shaped_metal.pressure[0].distance(shaped_metal.suction[0]);
                let full = blunt_metal.pressure[0].distance(blunt_metal.suction[0]);
                assert!(tip < 0.05, "la punta perfilada queda abierta {tip:.3} mm");
                assert!(
                    full > 1.0,
                    "el ataque romo no trae el espesor ({full:.3} mm)"
                );
            }
            if !(0.12..0.70).contains(&fraction) {
                continue;
            }
            assert!(
                gap < 0.01,
                "estación {index} a {fraction:.3} de la cuerda se aparta {gap:.3} mm"
            );
            let mid = SPAN_ROWS / 2;
            for (blunt_face, shaped_face) in [
                (&blunt_metal.pressure, &shaped_metal.pressure),
                (&blunt_metal.suction, &shaped_metal.suction),
            ] {
                let hub = blunt_face[index * blunt_metal.span];
                let shroud = blunt_face[index * blunt_metal.span + 1];
                let target = hub.lerp(shroud, mid as f32 / SPAN_ROWS as f32);
                let mid_gap = nearest(shaped_face, mid, target);
                assert!(
                    mid_gap < 0.02,
                    "estación {index}: la sección no es la recta entre las paredes ({mid_gap:.3} mm)"
                );
            }
            if index + 1 == blade.len() {
                continue;
            }
            let incline = slope(index);
            if incline >= steep.0 {
                steep = (incline, index);
            }
            if incline <= flat.0 {
                flat = (incline, index);
            }
        }
        assert!(saw_nose, "ninguna estación cayó dentro de la transición");
        assert!(
            steep.0 > 0.2,
            "la pared inclinada solo llega a {:.3} en la estación {}",
            steep.0,
            steep.1
        );
        assert!(
            flat.0 < 0.05,
            "la pared más radial del tramo medio sigue en {:.3} en la estación {}",
            flat.0,
            flat.1
        );
        assert_ne!(
            steep.1, flat.1,
            "la pared inclinada y la radial son la misma estación"
        );

        let mut fine = shape.clone();
        fine.impeller.blade = camber_line_shaped(
            (result.d1.si / 2.0, result.d2.si / 2.0),
            (result.beta1b, result.selection.beta2_deg.to_radians()),
            (result.selection.cm0, result.cm2.si),
            result.qth.si,
            result.selection.blade_bow_deg,
            result.selection.blade_hold,
            result.selection.beta_abscissa,
            BLADE_STEPS_SHAPED,
        );
        let thickness_at = |radius: f64| {
            let index = blade
                .partition_point(|point| point.r < radius)
                .clamp(1, blade.len() - 1);
            let (left, right) = (&blade[index - 1], &blade[index]);
            let span = right.r - left.r;
            let f = if span > 0.0 {
                (radius - left.r) / span
            } else {
                0.0
            };
            left.thickness + f * (right.thickness - left.thickness)
        };
        for point in &mut fine.impeller.blade {
            point.thickness = thickness_at(point.r);
        }
        let mid = blade.len() / 2;
        let fine_mid = mid * BLADE_STEPS_SHAPED / BLADE_STEPS;
        assert!((fine.impeller.blade[fine_mid].r - blade[mid].r).abs() < 1e-12);
        assert!((fine.impeller.blade[fine_mid].beta - blade[mid].beta).abs() < 1e-12);
        let theta_gap = (fine.impeller.blade[fine_mid].theta - blade[mid].theta)
            .abs()
            .to_degrees();
        assert!(
            theta_gap < 0.25,
            "a media cuerda, 200 tramos se apartan {theta_gap:.4}° de los 20 de producción"
        );
        let fine_mesh = impeller(&blunt_result, &fine, Some(&model), None).expect("malla de 200");
        let fine_metal = fine_mesh.metal.as_ref().expect("metal de 200");
        let mut face_gap = 0.0_f32;
        for (coarse_face, fine_face) in [
            (&blunt_metal.pressure, &fine_metal.pressure),
            (&blunt_metal.suction, &fine_metal.suction),
        ] {
            for row in 0..2 {
                face_gap = face_gap
                    .max(coarse_face[mid * 2 + row].distance(fine_face[fine_mid * 2 + row]));
            }
        }
        assert!(
            face_gap < 0.5,
            "las caras de media cuerda se apartan {face_gap:.3} mm entre 20 y 200 tramos"
        );
    }

    #[test]
    fn the_mixed_blade_leading_edge_follows_the_edited_curve() {
        for (reported_case, five_sections, axis_hub) in [
            (false, false, false),
            (false, true, false),
            (false, true, true),
            (true, false, false),
        ] {
            let (mut input, _, _) = sample();
            if !reported_case {
                input.q = Quantity::new(360.0, parse_unit("m3/h").unwrap());
                input.h = Quantity::new(15.0, parse_unit("m").unwrap());
            }
            let mut blade_sections = five_sections.then(<[_; 5]>::default);
            if axis_hub {
                for section in &mut blade_sections.as_mut().unwrap()[1..] {
                    *section = hm_design::geometry::BladeSectionAngles {
                        wrap_deg: Some(90.0),
                        ..Default::default()
                    };
                }
            }
            let result = hm_design::design_with_options(
                &input,
                &hm_design::DesignOptions {
                    impeller: Some(hm_design::ImpellerKind::SemiAxial),
                    blade_shape: hm_design::BladeShape::Free3d,
                    blade_sections,
                    ..Default::default()
                },
            )
            .unwrap();
            let edits = MeridianEdits {
                hub_diameter: axis_hub.then_some(0.0),
                edge_shroud: Some(if reported_case { 0.3 } else { 0.15 }),
                edge_hub: Some(if reported_case {
                    0.5
                } else if axis_hub {
                    0.0
                } else {
                    0.15
                }),
                edge_mode: hm_design::meridian::EdgeMode::Line,
                edge: hm_design::meridian::EdgeEdit {
                    p2_offset: Some(if reported_case { -15.0 } else { 8.0 }),
                    ..Default::default()
                },
                ..Default::default()
            };
            let straight_model = meridional_model_with(
                &result,
                &MeridianEdits {
                    edge: Default::default(),
                    ..edits
                },
            )
            .unwrap();
            let straight = straight_model.blade_meridian();
            let [z, r] = straight.point(0, 0.5);
            assert!((z - straight.stations[0].z).hypot(r - straight.stations[0].r) < 1e-8);
            let model = meridional_model_with(&result, &edits).unwrap();
            let geometry = geometry_with_meridian(&input, &result, &model).unwrap();
            let mesh = impeller(&result, &geometry, Some(&model), None).unwrap();
            let meridian = model.blade_meridian();
            let [z, r] = meridian.point(0, 0.5);
            let straight = &meridian.stations[0];
            assert!((z - straight.z).hypot(r - straight.r) > 1.0);
            let expected = if five_sections { 5 } else { 3 } - usize::from(axis_hub);
            assert_eq!(geometry.impeller.fibers.len(), expected);
            if axis_hub {
                assert!(mesh.blade_line(Some(Fiber::Hub)).is_none());
            }
            let frame = mesh.frame.as_ref().unwrap();
            let potential = geometry
                .impeller
                .potential_meridional_flow
                .as_ref()
                .unwrap()
                .as_ref()
                .unwrap();
            let reference = geometry.impeller.meridional_flow.as_ref().unwrap();
            if reported_case {
                let hub = potential.triangles(Fiber::Hub).unwrap().inlet;
                let minimum = hm_design::geometry::BLADE_BETA_MIN_DEG.to_radians();
                // Con el dominio meridional extendido aguas arriba, la esquina
                // del cubo ya no se estanca: tanto el flujo como el metal quedan
                // muy por encima del mínimo geométrico.
                assert!(hub.beta_flow > minimum);
                assert!(hub.beta_blade > minimum);
                let fibers = &geometry.impeller.fibers;
                assert_eq!(fibers[0].points[0].beta, hub.beta_blade);
                let pitch = std::f64::consts::TAU / f64::from(result.selection.blade_count);
                for station in 0..meridian.stations.len() {
                    let (min, max) = fibers
                        .iter()
                        .map(|fiber| fiber.points[station].theta)
                        .fold((f64::INFINITY, f64::NEG_INFINITY), |(min, max), theta| {
                            (min.min(theta), max.max(theta))
                        });
                    assert!(
                        max - min < pitch * 0.25,
                        "torsión de {:.1}° en la estación {station}",
                        (max - min).to_degrees(),
                    );
                }
            }
            let [z, r] = potential.point(&meridian, 0, 0.5);
            let [base_z, base_r] = reference.point(&meridian, 0, 0.5);
            assert!((z - base_z).hypot(r - base_r) > 0.1);
            let assert_position = |point: Vec3, [z, r]: [f64; 2]| {
                assert!((f64::from(frame.z_mid - point.x) - z).abs() < 1e-4);
                assert!((f64::from(point.y.hypot(point.z - frame.center_z)) - r).abs() < 1e-4);
            };
            for fiber in &geometry.impeller.fibers {
                let line = mesh.blade_line(Some(fiber.fiber)).unwrap();
                let fraction = fiber.fiber.section_index() as f64 / 4.0;
                for (index, &point) in line.iter().enumerate() {
                    assert_position(point, potential.point(&meridian, index, fraction));
                }
            }
            // En la punta Bézier las dos caras coinciden con la línea media.
            // La primera hilera de la cara de presión es ese ataque.
            let leading: Vec<_> = mesh
                .vertices
                .iter()
                .filter(|v| v.color == BLADE_PS)
                .take(SPAN_POINTS)
                .map(|v| Vec3::from_array(v.position))
                .collect();
            assert_eq!(leading.len(), SPAN_POINTS);
            for row in 1..SPAN_ROWS {
                let fraction = row as f64 / SPAN_ROWS as f64;
                assert_position(leading[row], potential.point(&meridian, 0, fraction));
            }
            let area: f64 = (0..4)
                .map(|i| potential.stations[0].band_area_m2(i as f64 / 4.0, (i + 1) as f64 / 4.0))
                .sum();
            assert!((area * 1e6 - model.params.edge_area).abs() < 1e-5);
        }
    }

    fn distance_to_polyline(curve: &[[f64; 2]], point: [f64; 2]) -> f64 {
        curve
            .windows(2)
            .map(|pair| {
                let (ax, ay) = (pair[0][0], pair[0][1]);
                let (dx, dy) = (pair[1][0] - ax, pair[1][1] - ay);
                let len2 = dx * dx + dy * dy;
                let t = if len2 == 0.0 {
                    0.0
                } else {
                    (((point[0] - ax) * dx + (point[1] - ay) * dy) / len2).clamp(0.0, 1.0)
                };
                (point[0] - (ax + t * dx)).hypot(point[1] - (ay + t * dy))
            })
            .fold(f64::INFINITY, f64::min)
    }

    #[test]
    fn the_curved_attack_acceptance_matrix() {
        // Recta y pronunciada con los mismos extremos, por tres y cinco
        // fibras, con cubo conforme y con el cubo en el eje.
        let (mut input, _, _) = sample();
        input.q = Quantity::new(360.0, parse_unit("m3/h").unwrap());
        input.h = Quantity::new(15.0, parse_unit("m").unwrap());
        for five in [false, true] {
            for on_axis in [false, true] {
                let sections = five.then(<[hm_design::geometry::BladeSectionAngles; 5]>::default);
                let result = hm_design::design_with_options(
                    &input,
                    &hm_design::DesignOptions {
                        impeller: Some(hm_design::ImpellerKind::SemiAxial),
                        blade_shape: hm_design::BladeShape::Free3d,
                        blade_sections: sections,
                        ..Default::default()
                    },
                )
                .unwrap();
                let straight = MeridianEdits {
                    hub_diameter: on_axis.then_some(0.0),
                    edge_mode: hm_design::meridian::EdgeMode::Line,
                    ..Default::default()
                };
                let base = meridional_model_with(&result, &straight).unwrap();
                let pronounced = MeridianEdits {
                    edge_shroud: Some(base.params.edge_shroud),
                    edge_hub: Some(base.params.edge_hub),
                    edge: hm_design::meridian::EdgeEdit {
                        p2_offset: Some(-15.0),
                        ..Default::default()
                    },
                    ..straight
                };
                for (curve, edits) in [("recta", straight), ("pronunciada", pronounced)] {
                    let case = format!(
                        "{curve}, {} secciones, {}",
                        if five { "cinco" } else { "tres" },
                        if on_axis {
                            "cubo en el eje"
                        } else {
                            "cubo con fibra"
                        }
                    );
                    let model = meridional_model_with(&result, &edits).expect(&case);
                    for (held, moved) in
                        base.params.edge_points.iter().zip(model.params.edge_points)
                    {
                        assert!(
                            (held[0] - moved[0]).hypot(held[1] - moved[1]) < 1e-6,
                            "{case}: el extremo se movió"
                        );
                    }
                    let geometry = geometry_with_meridian(&input, &result, &model).expect(&case);
                    let expected = if five { 5 } else { 3 } - usize::from(on_axis);
                    assert_eq!(geometry.impeller.fibers.len(), expected, "{case}");
                    let meridian = model.blade_meridian();
                    let edge = model.curve("Borde de ataque").unwrap().points.as_slice();
                    let chord_gap = |fraction: f64| {
                        let [z, r] = meridian.point(0, fraction);
                        let station = &meridian.stations[0];
                        let line = |i: usize| {
                            station.hub_point[i]
                                + fraction * (station.shroud_point[i] - station.hub_point[i])
                        };
                        (z - line(0)).hypot(r - line(1))
                    };
                    let bow = chord_gap(0.5);
                    if curve == "recta" {
                        assert!(bow < 0.05, "{case}: la recta se separa {bow:.3} mm");
                    } else {
                        assert!(bow > 2.0, "{case}: la curva solo se separa {bow:.3} mm");
                    }
                    let flow = geometry
                        .impeller
                        .blade_meridional_flow()
                        .expect("flujo del álabe");
                    for fiber in &geometry.impeller.fibers {
                        let fraction = fiber.fiber.section_index() as f64 / 4.0;
                        let [z, r] = flow.point(&meridian, 0, fraction);
                        let birth = [fiber.points[0].z * 1000.0, fiber.points[0].r * 1000.0];
                        assert!((birth[0] - z).hypot(birth[1] - r) < 1e-4, "{case}");
                        let gap = distance_to_polyline(edge, birth);
                        assert!(
                            gap < 0.05,
                            "{case}: el ataque queda a {gap:.3} mm de la curva"
                        );
                    }
                    if on_axis {
                        assert!(
                            geometry
                                .impeller
                                .fibers
                                .iter()
                                .all(|fiber| fiber.fiber != Fiber::Hub)
                        );
                    }
                    let area: f64 = (0..4)
                        .map(|i| {
                            flow.stations[0].band_area_m2(i as f64 / 4.0, (i + 1) as f64 / 4.0)
                        })
                        .sum();
                    assert!(
                        (area * 1e6 - model.params.edge_area).abs() < 1e-4,
                        "{case}: las franjas no recuperan el área del ataque"
                    );
                    let mesh = impeller(&result, &geometry, Some(&model), None).expect(&case);
                    if on_axis {
                        assert!(mesh.blade_line(Some(Fiber::Hub)).is_none(), "{case}");
                    }
                    let frame = mesh.frame.as_ref().unwrap();
                    let zr = |point: Vec3| {
                        [
                            f64::from(frame.z_mid - point.x),
                            f64::from(point.y.hypot(point.z - frame.center_z)),
                        ]
                    };
                    for fiber in &geometry.impeller.fibers {
                        let line = mesh.blade_line(Some(fiber.fiber)).unwrap();
                        let fraction = fiber.fiber.section_index() as f64 / 4.0;
                        for (index, &point) in line.iter().enumerate() {
                            let [z, r] = flow.point(&meridian, index, fraction);
                            let drawn = zr(point);
                            assert!(
                                (drawn[0] - z).hypot(drawn[1] - r) < 1e-3,
                                "{case}: la malla se aparta de la fibra"
                            );
                        }
                        let gap = distance_to_polyline(edge, zr(line[0]));
                        assert!(
                            gap < 0.05,
                            "{case}: la malla no nace en la curva ({gap:.3} mm)"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn the_mixed_blade_follows_its_fibers() {
        // nq 65: el motor da tres fibras y el mesh las enlaza. El dibujo ya
        // no es la cilíndrica estirada: el borde de ataque de la fibra de
        // tapa nace en su propia cota, no en el plano de la media.
        let input = DesignInput {
            q: Quantity::new(300.0, parse_unit("m3/h").unwrap()),
            h: Quantity::new(30.0, parse_unit("m").unwrap()),
            n: Quantity::new(2900.0, parse_unit("rpm").unwrap()),
            rho: Quantity::new(998.2, parse_unit("kg/m3").unwrap()),
            eta_m: 0.95,
            npsha: None,
            nu: None,
        };
        let result = design(&input).expect("diseño válido");
        let mechanics =
            mechanics::mechanics(&input, &result, DEFAULT_SHAFT_SHEAR_STRESS).expect("mecánica");
        let edits = MeridianEdits {
            hub_diameter: Some(mechanics.hub_diameter * 1000.0),
            ..Default::default()
        };
        let model = meridional_model_with(&result, &edits)
            .or_else(|_| meridional_model(&result))
            .expect("meridiano");
        let geometry = geometry_with_meridian(&input, &result, &model).expect("geometría válida");
        assert_eq!(geometry.impeller.fibers.len(), 3, "nq > 40 pide fibras");
        let mesh = impeller(&result, &geometry, Some(&model), Some(&mechanics)).expect("malla");
        let blade_vertices: Vec<_> = mesh
            .vertices
            .iter()
            .filter(|vertex| vertex.color == BLADE_PS)
            .collect();
        let unshaped = geometry.impeller.fibers[0].points.len()
            * SPAN_POINTS
            * 2
            * result.selection.blade_count as usize;
        assert!(
            blade_vertices.len() > unshaped,
            "el borde de ataque Bézier añade puntos: {} frente a la malla de estaciones {unshaped}",
            blade_vertices.len()
        );
        assert!(blade_vertices.iter().all(|vertex| {
            (Vec3::from_array(vertex.normal).length_squared() - 1.0).abs() < 1e-5
        }));
        assert!(
            mesh.vertices
                .iter()
                .any(|vertex| vertex.color == BLADE_EDGE),
            "la tapa roma de salida sigue cerrando las fibras"
        );
        assert!(mesh.vertices.iter().all(|vertex| {
            vertex.position.iter().all(|value| value.is_finite())
                && vertex.normal.iter().all(|value| value.is_finite())
        }));
        // El metal de cada fibra llega al dibujo: ningún punto sale sin
        // espesor salvo el cubo degenerado, que usa el nominal.
        assert!(
            geometry
                .impeller
                .fibers
                .iter()
                .flat_map(|fiber| fiber.points.iter())
                .all(|point| point.thickness >= 0.0 && point.thickness < 0.05)
        );
    }

    #[test]
    fn span_interpolation_is_continuous_and_stays_within_each_pair() {
        for values in [[0.0, 0.3, 0.9], [0.7, 0.7, 1.1], [0.9, 0.3, 0.5]] {
            let [hub, middle, shroud] = values;
            let at = |s: f64| span_value(&values, s);
            for (s, expected) in [(0.0, hub), (0.5, middle), (1.0, shroud)] {
                assert!((at(s) - expected).abs() < 1e-12);
            }
            for index in 0..=100 {
                let s = f64::from(index) / 100.0;
                let bound = if s < 0.5 { hub } else { shroud };
                let allowed = (bound.min(middle) - 1e-12)..=(bound.max(middle) + 1e-12);
                assert!(allowed.contains(&at(s)));
            }
            let h = 1e-6;
            let left_slope = (at(0.5) - at(0.5 - h)) / h;
            let right_slope = (at(0.5 + h) - at(0.5)) / h;
            assert!((left_slope - right_slope).abs() < 1e-5);
        }
    }

    #[test]
    fn a_blade_face_rejects_folded_and_degenerate_triangles() {
        let camber: Vec<_> = (0..2)
            .flat_map(|section| {
                (0..SPAN_POINTS).map(move |row| Vec3::new(section as f32, row as f32, 0.0))
            })
            .collect();
        let mut folded = camber.clone();
        folded.swap(0, 1);
        let mut degenerate = camber.clone();
        degenerate[0] = degenerate[1];
        for face in [&folded, &degenerate] {
            assert_eq!(
                Builder::default().blade_face(&camber, face, BLADE_PS, false),
                Err("la cara del álabe tiene un triángulo degenerado o invertido")
            );
        }
    }

    #[test]
    fn the_blade_descends_to_the_hub_when_the_hub_fiber_is_gone() {
        // nq 30,5: el motor no da fibras. Las montamos a mano como cuando el
        // cubo llega al eje —solo media y tapa— y comprobamos que el dibujo
        // baja hasta la pared de cubo con el θ, el β y el metal de la media.
        fn camber(
            fiber: Fiber,
            stations: &[ChannelStation],
            pick: &dyn Fn(&ChannelStation) -> (f64, f64),
        ) -> FiberCamber {
            let span = (stations.len() - 1).max(1) as f64;
            FiberCamber {
                fiber,
                wrap_angle: 1.2,
                overlap: 0.4,
                length: 0.05,
                points: stations
                    .iter()
                    .enumerate()
                    .map(|(index, station)| {
                        let (z, r) = pick(station);
                        ConformalPoint {
                            r: r / 1000.0,
                            z: z / 1000.0,
                            arc: index as f64 * 0.005,
                            m: index as f64 * 0.02,
                            beta: (55.0 - 30.0 * index as f64 / span).to_radians(),
                            theta: index as f64 * 0.05,
                            thickness: 0.003,
                        }
                    })
                    .collect(),
            }
        }
        let (_input, result, mut geometry) = sample();
        let model = meridional_model(&result).expect("meridiano");
        let meridian = model.blade_meridian();
        let stations = &meridian.stations;
        let mut mean = camber(Fiber::Mean, stations, &|station| (station.z, station.r));
        for (index, point) in mean.points.iter_mut().enumerate() {
            let [z, r] = meridian.point(index, 0.5);
            point.z = z / 1000.0;
            point.r = r / 1000.0;
        }
        geometry.impeller.fibers = vec![
            mean,
            camber(Fiber::Shroud, stations, &|station| {
                (station.shroud_point[0], station.shroud_point[1])
            }),
        ];
        let mesh = impeller(&result, &geometry, Some(&model), None).expect("malla");
        assert!(mesh.vertices.iter().any(|vertex| vertex.color == BLADE_PS));
        assert!(
            mesh.vertices
                .iter()
                .all(|vertex| { vertex.position.iter().all(|value| value.is_finite()) })
        );
        // Distancia al eje de cada vértice del álabe. El eje está en la cota
        // `center_z` del marco, la misma fórmula que usa `impeller`.
        let center_z = (result.d2.si * 500.0).max(8.0) as f32 * 1.02 + 1.0;
        let axis_distance =
            |vertex: &MeshVertex| vertex.position[1].hypot(vertex.position[2] - center_z);
        let closest = mesh
            .vertices
            .iter()
            .filter(|vertex| vertex.color == BLADE_PS)
            .map(axis_distance)
            .fold(f32::MAX, f32::min);
        let hub_r = stations[0].hub_point[1] as f32;
        let mean_r = stations[0].r as f32;
        assert!(
            mean_r - hub_r > 3.0,
            "el caso de prueba necesita canal con holgura entre cubo y media"
        );
        assert!(
            closest <= hub_r + 2.0,
            "la banda de cubo no llega a la pared: {closest} vs {hub_r}"
        );
    }

    fn metal_grid(
        span: usize,
        half_mm: f32,
        radius: f32,
    ) -> (Frame, Vec<Vec3>, Vec<Vec3>, Vec<Vec3>) {
        let frame = Frame {
            z_mid: 0.0,
            center_z: 200.0,
            outlet_radius: radius,
        };
        let mut pressure = Vec::new();
        let mut suction = Vec::new();
        let mut camber = Vec::new();
        for section in 0..2 {
            for row in 0..span {
                let center = frame.point(section as f32 * 5.0, radius + row as f32 * 2.0, 0.0);
                let offset = Vec3::new(0.0, 0.0, half_mm);
                camber.push(center);
                pressure.push(center - offset);
                suction.push(center + offset);
            }
        }
        (frame, pressure, suction, camber)
    }

    #[test]
    fn built_metal_rejects_a_collapsed_ring_a_fold_and_a_closed_pitch() {
        let (frame, mut pressure, suction, camber) = metal_grid(2, 1.0, 50.0);
        let span = 2;
        for row in 0..span {
            pressure[span + row] = pressure[row];
        }
        let error = validate_built_metal(&frame, 0.5, &pressure, &suction, &camber, span, true)
            .expect_err("un anillo colapsado");
        assert!(error.contains("colapsada"), "{error}");
        assert!(
            error.contains("cubo") || error.contains("tapa") || error.contains("media"),
            "{error}"
        );

        let (frame, mut pressure, suction, camber) = metal_grid(2, 1.0, 50.0);
        let station0 = pressure[..span].to_vec();
        let station1 = pressure[span..].to_vec();
        pressure[..span].copy_from_slice(&station1);
        pressure[span..].copy_from_slice(&station0);
        let error = validate_built_metal(&frame, 0.5, &pressure, &suction, &camber, span, true)
            .expect_err("un anillo plegado");
        assert!(error.contains("plegada"), "{error}");

        let (frame, mut pressure, mut suction, camber) = metal_grid(2, 1.0, 50.0);
        for row in 0..span {
            pressure[row] = camber[row];
            suction[row] = camber[row];
        }
        validate_built_metal(&frame, 0.5, &pressure, &suction, &camber, span, true)
            .expect("la punta redondeada sigue abierta");
        validate_built_metal(&frame, 0.5, &camber, &camber, &camber, span, true)
            .expect("las dos estaciones unidas son la punta, no un pliegue");

        let (frame, pressure, suction, camber) = metal_grid(2, 3.0, 50.0);
        let error = validate_built_metal(&frame, 0.04, &pressure, &suction, &camber, span, true)
            .expect_err("el álabe grueso con paso estrecho");
        assert!(error.contains("vecino"), "{error}");

        let (frame, pressure, suction, camber) = metal_grid(SPAN_POINTS, 1.0, 50.0);
        validate_built_metal(
            &frame,
            0.5,
            &pressure,
            &suction,
            &camber,
            SPAN_POINTS,
            false,
        )
        .expect("una cara sana con paso ancho");
    }

    #[test]
    fn a_valid_round_edge_and_a_blunt_blade_keep_their_clearance() {
        use hm_design::blade_edges::{BladeEdges, EdgeProfile};

        let (_, mut result, geometry) = sample();
        let model = meridional_model(&result).expect("meridiano");
        match impeller(&result, &geometry, Some(&model), None) {
            Ok(_) => {}
            Err(error) => panic!("el ataque Bézier de defecto no cierra el paso: {error}"),
        }
        result.selection.blade_edges = BladeEdges {
            leading: EdgeProfile::default(),
            trailing: EdgeProfile::default(),
        };
        match impeller(&result, &geometry, Some(&model), None) {
            Ok(_) => {}
            Err(error) => panic!("el álabe romo no cierra el paso: {error}"),
        }
    }

    #[test]
    fn f3_ruled_3d_visual_mesh_ruling_deviations_below_1e_3_mm() {
        use hm_design::blade_edges::{BladeEdges, EdgeProfile};
        use hm_design::{BladeShape, ImpellerKind, MeanLineSetup, design_with_options};
        use hm_design::meridian::meridional_model;

        let check_straight_rulings = |face: &[Vec3], span: usize, tag: &str| {
            let mut max_err = 0.0_f32;
            for section in face.chunks_exact(span) {
                let hub = section[0];
                let shroud = section[span - 1];
                let ab = shroud - hub;
                let len2 = ab.length_squared();
                if len2 <= 1.0e-12 {
                    continue;
                }
                for &pt in &section[1..span - 1] {
                    let t = (pt - hub).dot(ab) / len2;
                    let proj = hub + ab * t;
                    max_err = max_err.max(pt.distance(proj));
                }
            }
            assert!(
                max_err < 1.0e-3,
                "{tag}: desviación de generatriz en malla = {max_err:.6} mm"
            );
        };

        let (base_input, _, _) = sample();
        let make_input = |q_m3h: f64, h_m: f64, n_rpm: f64| DesignInput {
            q: Quantity::new(q_m3h, parse_unit("m3/h").unwrap()),
            h: Quantity::new(h_m, parse_unit("m").unwrap()),
            n: Quantity::new(n_rpm, parse_unit("rpm").unwrap()),
            ..base_input.clone()
        };

        let configs = [
            ("Radial-Bezier", make_input(120.0, 45.0, 1450.0), None, true),
            ("Radial-Romo", make_input(120.0, 45.0, 1450.0), None, false),
            (
                "SemiAxial-Bezier",
                make_input(400.0, 18.0, 1450.0),
                Some(ImpellerKind::SemiAxial),
                true,
            ),
        ];

        for (tag, input, kind, bezier) in configs {
            let edges = if bezier {
                BladeEdges::default()
            } else {
                BladeEdges {
                    leading: EdgeProfile::default(),
                    trailing: EdgeProfile::default(),
                }
            };
            let result = design_with_options(
                &input,
                &hm_design::DesignOptions {
                    impeller: kind,
                    blade_shape: BladeShape::Ruled3d,
                    mean_line: Some(MeanLineSetup::default()),
                    blade_edges: edges,
                    ..Default::default()
                },
            )
            .unwrap();
            let model = meridional_model(&result).unwrap();
            let geom = hm_design::geometry::geometry_with_meridian(&input, &result, &model).unwrap();
            let mesh = impeller(&result, &geom, Some(&model), None).unwrap_or_else(|e| {
                panic!("{tag}: impeller falló: {e}");
            });
            let metal = mesh.cad_metal.as_ref().expect("cad_metal presente");
            check_straight_rulings(&metal.pressure, metal.span, &format!("{tag} PS"));
            check_straight_rulings(&metal.suction, metal.span, &format!("{tag} SS"));
        }
    }
}
