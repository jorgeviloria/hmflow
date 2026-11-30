//! Geometría de intercambio del rodete, en mm y con eje de giro Z.

use std::path::Path;

use crate::CadError;
use hm_geometry::material_profile::CurveSpan;

#[derive(Clone, Copy)]
pub struct Section<'a> {
    pub wall: &'a [[f64; 2]],
    pub outer: &'a [[f64; 2]],
    pub inlet: &'a [[f64; 2]],
    pub face_spans: &'a [CurveSpan],
    pub inlet_spans: &'a [CurveSpan],
}

/// Rejilla de ataque a salida, con las fibras de cubo a tapa en cada estación.
#[derive(Clone, Copy)]
pub struct Blade<'a> {
    pub pressure: &'a [[f64; 3]],
    pub suction: &'a [[f64; 3]],
    pub span: usize,
    pub count: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct Inspection {
    pub diameter_mm: f64,
    pub bore_diameter_mm: f64,
    pub volume_mm3: f64,
}

pub fn write_step(
    hub: Section<'_>,
    shroud: Section<'_>,
    blade: Blade<'_>,
    outlet_radius_mm: f64,
    path: &Path,
) -> Result<Inspection, CadError> {
    let path = path.to_str().ok_or(CadError::PathNotUtf8)?;
    if !(outlet_radius_mm.is_finite() && outlet_radius_mm > 0.0) {
        return Err(CadError::NotPositive);
    }
    for section in [hub, shroud] {
        let span_bounds = |spans: &[CurveSpan], size| {
            let mut last = 0;
            spans.iter().all(|span| {
                let valid = span.end > last
                    && span.end < size
                    && span
                        .arc_midpoint
                        .is_none_or(|p| p.iter().all(|v| v.is_finite()));
                last = span.end;
                valid
            }) && (spans.is_empty() || last + 1 == size)
        };
        if section.wall.len() < 2
            || section.outer.len() < 2
            || !span_bounds(section.face_spans, section.outer.len())
            || !span_bounds(section.inlet_spans, section.inlet.len() + 1)
            || section
                .wall
                .iter()
                .chain(section.outer)
                .chain(section.inlet)
                .any(|&[z, r]| !z.is_finite() || !r.is_finite() || r < 0.0)
        {
            return Err(CadError::Kernel(
                "El perfil de material no es válido.".into(),
            ));
        }
    }
    if blade.span < 2
        || blade.pressure.len() != blade.suction.len()
        || blade.pressure.len() / blade.span < 2
        || !blade.pressure.len().is_multiple_of(blade.span)
        || blade.count == 0
        || blade
            .pressure
            .iter()
            .chain(blade.suction)
            .flatten()
            .any(|v| !v.is_finite())
    {
        return Err(CadError::Kernel(
            "Faltan perfiles válidos del álabe.".into(),
        ));
    }
    #[cfg(not(hm_occt))]
    {
        let _ = path;
        Err(CadError::Unavailable)
    }
    #[cfg(hm_occt)]
    {
        use crate::{bridge::ffi, kernel};
        let points2 = |ps: &[[f64; 2]]| {
            ps.iter()
                .map(|&[z, r]| ffi::Point2 { z, r })
                .collect::<Vec<_>>()
        };
        let points3 = |ps: &[[f64; 3]]| {
            ps.iter()
                .map(|&[x, y, z]| ffi::Point3 { x, y, z })
                .collect::<Vec<_>>()
        };
        let (hw, ho, hi) = (points2(hub.wall), points2(hub.outer), points2(hub.inlet));
        let (sw, so, si) = (
            points2(shroud.wall),
            points2(shroud.outer),
            points2(shroud.inlet),
        );
        let (ps, ss) = (points3(blade.pressure), points3(blade.suction));
        let spans = |spans: &[CurveSpan]| {
            spans
                .iter()
                .map(|span| {
                    let [z, r] = span.arc_midpoint.unwrap_or_default();
                    ffi::CurveSpan {
                        end: span.end,
                        arc: span.arc_midpoint.is_some(),
                        midpoint: ffi::Point2 { z, r },
                    }
                })
                .collect::<Vec<_>>()
        };
        let (hs, ss_outer) = (spans(hub.face_spans), spans(shroud.face_spans));
        let hi_spans = spans(hub.inlet_spans);
        ffi::write_impeller_step(
            &ffi::Section {
                wall: &hw,
                outer: &ho,
                inlet: &hi,
                wall_spans: &[],
                outer_spans: &hs,
                inlet_spans: &hi_spans,
            },
            &ffi::Section {
                wall: &sw,
                outer: &so,
                inlet: &si,
                wall_spans: &[],
                outer_spans: &ss_outer,
                inlet_spans: &[],
            },
            &ffi::Blade {
                pressure: &ps,
                suction: &ss,
                span: blade.span,
                count: blade.count,
            },
            outlet_radius_mm,
            path,
        )
        .map(Inspection::from)
        .map_err(kernel)
    }
}

pub fn inspect_step(path: &Path) -> Result<Inspection, CadError> {
    let path = path.to_str().ok_or(CadError::PathNotUtf8)?;
    #[cfg(not(hm_occt))]
    {
        let _ = path;
        Err(CadError::Unavailable)
    }
    #[cfg(hm_occt)]
    crate::bridge::ffi::inspect_impeller_step(path)
        .map(Inspection::from)
        .map_err(crate::kernel)
}

/// Inspecciona el STEP usando integración adaptativa del volumen para
/// comparar una misma pieza representada por distintos tipos de superficie.
pub fn inspect_step_adaptive(path: &Path, relative_tolerance: f64) -> Result<Inspection, CadError> {
    let path = path.to_str().ok_or(CadError::PathNotUtf8)?;
    if !(relative_tolerance.is_finite() && relative_tolerance > 0.0 && relative_tolerance <= 0.001)
    {
        return Err(CadError::Kernel(
            "La tolerancia relativa de volumen debe estar entre 0 y 0,001.".into(),
        ));
    }
    #[cfg(not(hm_occt))]
    {
        let _ = path;
        Err(CadError::Unavailable)
    }
    #[cfg(hm_occt)]
    crate::bridge::ffi::inspect_impeller_step_adaptive(path, relative_tolerance)
        .map(Inspection::from)
        .map_err(crate::kernel)
}

#[derive(Debug, Clone, Copy)]
pub struct PassageSection {
    pub gap_mm: f64,
    pub free_passages: u32,
    pub pitch_error_mm: f64,
}

#[derive(Debug)]
pub struct BladeComparison {
    /// Desplazamientos [presión, succión] en el sentido de cada sonda, en mm.
    /// El cambio de espesor es succión menos presión.
    pub offsets_mm: Vec<[f64; 2]>,
    pub sections: Vec<PassageSection>,
}

/// Mide el B-rep reabierto. Cada sonda va de presión a succión. En cada corte
/// de salida, ambos puntos de referencia están en el mismo plano y radio.
pub fn compare_step_blade(
    path: &Path,
    probes: &[[[f64; 3]; 2]],
    rims: &[[[f64; 3]; 2]],
    radius_mm: f64,
    blade_count: u32,
) -> Result<BladeComparison, CadError> {
    if !radius_mm.is_finite()
        || radius_mm <= 0.0
        || rims
            .iter()
            .flatten()
            .any(|&[x, y, _]| (x.hypot(y) - radius_mm).abs() > 1e-6)
    {
        return Err(CadError::Kernel(
            "Los cortes STEP deben estar en el radio indicado.".into(),
        ));
    }
    compare_step_blade_sections(path, probes, rims, blade_count)
}

/// Compara las caras y permite un radio distinto en cada corte de garganta.
pub fn compare_step_blade_sections(
    path: &Path,
    probes: &[[[f64; 3]; 2]],
    rims: &[[[f64; 3]; 2]],
    blade_count: u32,
) -> Result<BladeComparison, CadError> {
    let path = path.to_str().ok_or(CadError::PathNotUtf8)?;
    if blade_count <= 1
        || probes.is_empty()
        || rims.is_empty()
        || probes
            .iter()
            .chain(rims)
            .any(|pair| pair[0] == pair[1] || pair.iter().flatten().any(|value| !value.is_finite()))
        || rims.iter().any(|pair| {
            let [a, b] = pair.map(|[x, y, _]| x.hypot(y));
            a <= 0.0 || (a - b).abs() > 1e-6 || (pair[0][2] - pair[1][2]).abs() > 1e-6
        })
    {
        return Err(CadError::Kernel(
            "Las sondas del álabe STEP no son válidas.".into(),
        ));
    }
    #[cfg(not(hm_occt))]
    {
        let _ = path;
        Err(CadError::Unavailable)
    }
    #[cfg(hm_occt)]
    {
        use crate::{bridge::ffi, kernel};
        let point = |[x, y, z]: [f64; 3]| ffi::Point3 { x, y, z };
        let convert = |pairs: &[[[f64; 3]; 2]]| {
            pairs
                .iter()
                .map(|&[pressure, suction]| ffi::FacePair {
                    pressure: point(pressure),
                    suction: point(suction),
                })
                .collect::<Vec<_>>()
        };
        let comparison =
            ffi::compare_impeller_step(path, &convert(probes), &convert(rims), blade_count)
                .map_err(kernel)?;
        Ok(BladeComparison {
            offsets_mm: comparison
                .offsets
                .iter()
                .map(|pair| [pair.pressure_mm, pair.suction_mm])
                .collect(),
            sections: comparison
                .sections
                .iter()
                .map(|section| PassageSection {
                    gap_mm: section.gap_mm,
                    free_passages: section.free_passages,
                    pitch_error_mm: section.pitch_error_mm,
                })
                .collect(),
        })
    }
}

#[cfg(hm_occt)]
impl From<crate::bridge::ffi::Inspection> for Inspection {
    fn from(value: crate::bridge::ffi::Inspection) -> Self {
        Self {
            diameter_mm: value.diameter_mm,
            bore_diameter_mm: value.bore_diameter_mm,
            volume_mm3: value.volume_mm3,
        }
    }
}
