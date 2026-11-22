//! Punto de diseño, cálculo auditado y journal de la Fase 1.

use std::sync::Arc;

use hm_core::Severity;
use hm_design::geometry::{self, Geometry};
use hm_design::{DesignInput, DesignOptions, DesignResult, design_with_options, water_density};
use hm_units::{Quantity, parse_unit};

use crate::mesh::{self, ImpellerMesh};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct DesignPoint {
    pub q_m3h: f64,
    pub h_m: f64,
    pub n_rpm: f64,
    pub npsha_m: Option<f64>,
    pub temperature_c: f64,
    /// Vacío: lo elige el motor. Si está, se fija Z.
    pub blade_count: Option<u32>,
    /// Vacío: lo elige el motor. Grados, si se fija β2.
    pub beta2_deg: Option<f64>,
}

impl Default for DesignPoint {
    fn default() -> Self {
        Self {
            q_m3h: 120.0,
            h_m: 45.0,
            n_rpm: 2900.0,
            npsha_m: None,
            temperature_c: 20.0,
            blade_count: None,
            beta2_deg: None,
        }
    }
}

pub(crate) const SAMPLES: [(&str, &str, DesignPoint); 5] = [
    (
        "Bomba 120/45",
        "Agua · 120 m³/h · 45 m · 2900 rpm",
        DesignPoint {
            q_m3h: 120.0,
            h_m: 45.0,
            n_rpm: 2900.0,
            npsha_m: None,
            temperature_c: 20.0,
            blade_count: None,
            beta2_deg: None,
        },
    ),
    (
        "Agua caliente",
        "80 °C · 80 m³/h · 40 m · 2900 rpm",
        DesignPoint {
            q_m3h: 80.0,
            h_m: 40.0,
            n_rpm: 2900.0,
            npsha_m: Some(6.0),
            temperature_c: 80.0,
            blade_count: None,
            beta2_deg: None,
        },
    ),
    (
        "Alta carga",
        "60 m³/h · 80 m · 2900 rpm",
        DesignPoint {
            q_m3h: 60.0,
            h_m: 80.0,
            n_rpm: 2900.0,
            npsha_m: None,
            temperature_c: 20.0,
            blade_count: None,
            beta2_deg: None,
        },
    ),
    (
        "Gran caudal",
        "240 m³/h · 30 m · 1450 rpm",
        DesignPoint {
            q_m3h: 240.0,
            h_m: 30.0,
            n_rpm: 1450.0,
            npsha_m: Some(5.0),
            temperature_c: 20.0,
            blade_count: None,
            beta2_deg: None,
        },
    ),
    (
        // Curva pública 4HH-1800: BEP 1170 gpm, 210 ft, 6 álabes, 1780 rpm.
        "4HH 1800",
        "6 álabes · 265,7 m³/h · 64 m · 1780 rpm",
        DesignPoint {
            q_m3h: 265.7,
            h_m: 64.0,
            n_rpm: 1780.0,
            npsha_m: None,
            temperature_c: 20.0,
            blade_count: Some(6),
            beta2_deg: None,
        },
    ),
];

#[derive(Clone, Debug)]
pub(crate) struct PointForm {
    pub q: String,
    pub h: String,
    pub n: String,
    pub npsha: String,
    pub temperature: String,
}

impl Default for PointForm {
    fn default() -> Self {
        Self::from_point(&DesignPoint::default())
    }
}

impl PointForm {
    pub(crate) fn from_point(point: &DesignPoint) -> Self {
        Self {
            q: trim_number(point.q_m3h),
            h: trim_number(point.h_m),
            n: trim_number(point.n_rpm),
            npsha: point.npsha_m.map(trim_number).unwrap_or_default(),
            temperature: trim_number(point.temperature_c),
        }
    }

    pub(crate) fn parse(&self) -> Result<DesignPoint, Vec<String>> {
        let mut errors = Vec::new();
        let q = number(&self.q, "caudal Q", &mut errors);
        let h = number(&self.h, "altura H", &mut errors);
        let n = number(&self.n, "velocidad n", &mut errors);
        let temperature = number(&self.temperature, "temperatura", &mut errors);
        let npsha = if self.npsha.trim().is_empty() {
            None
        } else {
            number(&self.npsha, "NPSHa", &mut errors)
        };

        if q.is_some_and(|value| value <= 0.0) {
            errors.push("El caudal Q debe ser mayor que cero.".to_string());
        }
        if h.is_some_and(|value| value <= 0.0) {
            errors.push("La altura H debe ser mayor que cero.".to_string());
        }
        if n.is_some_and(|value| value <= 0.0) {
            errors.push("La velocidad n debe ser mayor que cero.".to_string());
        }
        if npsha.is_some_and(|value| value < 0.0) {
            errors.push("El NPSHa no puede ser negativo.".to_string());
        }
        if temperature.is_some_and(|value| !(0.0..=150.0).contains(&value)) {
            errors.push("La temperatura debe estar entre 0 y 150 °C.".to_string());
        }

        if !errors.is_empty() {
            return Err(errors);
        }
        Ok(DesignPoint {
            q_m3h: q.unwrap_or_default(),
            h_m: h.unwrap_or_default(),
            n_rpm: n.unwrap_or_default(),
            npsha_m: npsha,
            temperature_c: temperature.unwrap_or(20.0),
            blade_count: None,
            beta2_deg: None,
        })
    }
}

fn trim_number(value: f64) -> String {
    if (value - value.round()).abs() < 1.0e-9 {
        format!("{value:.0}")
    } else {
        format!("{value:.2}")
    }
}

fn number(text: &str, label: &str, errors: &mut Vec<String>) -> Option<f64> {
    let cleaned = text.trim().replace(',', ".");
    if cleaned.is_empty() {
        errors.push(format!("Falta {label}."));
        return None;
    }
    match cleaned.parse::<f64>() {
        Ok(value) if value.is_finite() => Some(value),
        _ => {
            errors.push(format!("{label} no es un número válido."));
            None
        }
    }
}

pub(crate) struct DesignOutcome {
    pub point: DesignPoint,
    pub name: String,
    pub result: DesignResult,
    pub geometry: Geometry,
    pub mesh: Arc<ImpellerMesh>,
    pub hub_diameter_mm: f64,
    pub blade_thickness_mm: f64,
    pub shroud_thickness_mm: f64,
    pub triangles: usize,
    pub warnings: Vec<String>,
}

impl DesignOutcome {
    pub(crate) fn metrics(&self) -> [(String, String); 6] {
        [
            (
                "D2".to_string(),
                format!("{:.0} mm", self.result.d2.si * 1000.0),
            ),
            ("nq".to_string(), format!("{:.1}", self.result.nq)),
            (
                "Eficiencia".to_string(),
                format!("{:.1} %", self.result.eta * 100.0),
            ),
            (
                "NPSHr".to_string(),
                format!("{:.2} m", self.result.npshr_design.si),
            ),
            (
                "P eje".to_string(),
                format!("{:.1} kW", self.result.p_shaft.si / 1000.0),
            ),
            (
                "Álabes".to_string(),
                format!("{}", self.result.selection.blade_count),
            ),
        ]
    }
}

pub(crate) fn generate(point: &DesignPoint) -> Result<DesignOutcome, Vec<String>> {
    let unit = |text: &str| parse_unit(text).map_err(|error| vec![error.to_string()]);

    let q = Quantity::from_si(point.q_m3h / 3600.0, unit("m3/s")?);
    let h = Quantity::from_si(point.h_m, unit("m")?);
    let n = Quantity::from_si(point.n_rpm / 60.0, unit("1/s")?);
    let temperature_k = point.temperature_c + 273.15;
    let rho = water_density(temperature_k)
        .ok_or_else(|| vec!["El agua no tiene densidad tabulada a esa temperatura.".to_string()])?;
    let nu = hm_design::fluid::water_kinematic_viscosity(temperature_k);
    let input = DesignInput {
        q,
        h,
        n,
        rho: Quantity::from_si(rho, unit("kg/m3")?),
        eta_m: 0.95,
        npsha: point
            .npsha_m
            .map(|value| Quantity::from_si(value, unit("m").expect("unidad válida"))),
        nu,
    };

    let options = DesignOptions {
        blade_count: point.blade_count,
        beta2_rad: point.beta2_deg.map(|degrees| degrees.to_radians()),
        ..DesignOptions::default()
    };
    let result = design_with_options(&input, &options).map_err(|error| vec![error.to_string()])?;
    let geometry = geometry::geometry(&input, &result).map_err(|error| vec![error.to_string()])?;
    let mechanics = hm_design::mechanics::mechanics(
        &input,
        &result,
        hm_design::mechanics::DEFAULT_SHAFT_SHEAR_STRESS,
    )
    .ok();
    let meridional = {
        let edits = hm_design::meridian::MeridianEdits {
            hub_diameter: mechanics
                .as_ref()
                .map(|mechanics| mechanics.hub_diameter * 1000.0),
            ..Default::default()
        };
        hm_design::meridian::meridional_model_with(&result, &edits)
            .ok()
            .or_else(|| hm_design::meridian::meridional_model(&result).ok())
    };
    let hub_diameter_mm = meridional
        .as_ref()
        .map(|model| model.params.d1i)
        .or_else(|| {
            mechanics
                .as_ref()
                .map(|mechanics| mechanics.hub_diameter * 1000.0)
        })
        .unwrap_or(0.0);
    let blade_thickness_mm = mechanics
        .as_ref()
        .map(|mechanics| mechanics.blade_thickness * 1000.0)
        .unwrap_or(0.0);
    let shroud_thickness_mm = mechanics
        .as_ref()
        .map(|mechanics| mechanics.shroud_thickness * 1000.0)
        .unwrap_or(0.0);
    let mesh = Arc::new(mesh::impeller(
        &result,
        &geometry,
        meridional.as_ref(),
        mechanics.as_ref(),
    ));
    let triangles = mesh.indices.len() / 3;
    let mut warnings: Vec<String> = result
        .diagnostics
        .iter()
        .filter(|diagnostic| {
            matches!(
                diagnostic.severity,
                Severity::Warning | Severity::Error | Severity::Blocking
            )
        })
        .map(|diagnostic| format!("{} · {}", diagnostic.code, diagnostic.message))
        .collect();
    if meridional.is_none() {
        warnings.push(
            "HM-GEO-001 · no se pudo construir el corte meridional; se usa la vista simplificada."
                .to_string(),
        );
    }

    let name = SAMPLES
        .iter()
        .find(|(_, _, sample)| sample == point)
        .map(|(title, _, _)| (*title).to_string())
        .unwrap_or_else(|| format!("Bomba {:.0}/{:.0}", point.q_m3h, point.h_m));
    Ok(DesignOutcome {
        point: *point,
        name,
        result,
        geometry,
        mesh,
        hub_diameter_mm,
        blade_thickness_mm,
        shroud_thickness_mm,
        triangles,
        warnings,
    })
}

#[derive(Default)]
pub(crate) struct Journal {
    entries: Vec<DesignPoint>,
    cursor: usize,
}

impl Journal {
    pub(crate) fn push(&mut self, point: DesignPoint) {
        if let Some(current) = self.entries.get(self.cursor)
            && *current == point
        {
            return;
        }
        self.entries.truncate(self.cursor + 1);
        self.entries.push(point);
        self.cursor = self.entries.len() - 1;
    }

    pub(crate) fn undo(&mut self) -> Option<DesignPoint> {
        if self.cursor == 0 {
            return None;
        }
        self.cursor -= 1;
        self.entries.get(self.cursor).copied()
    }

    pub(crate) fn redo(&mut self) -> Option<DesignPoint> {
        let next = self.cursor + 1;
        self.cursor = next.min(self.entries.len().saturating_sub(1));
        self.entries.get(self.cursor).copied()
    }

    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    pub(crate) fn position(&self) -> usize {
        self.cursor
    }

    pub(crate) fn can_undo(&self) -> bool {
        self.cursor > 0
    }

    pub(crate) fn can_redo(&self) -> bool {
        self.cursor + 1 < self.entries.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_point_generates_a_pump() {
        let outcome = generate(&DesignPoint::default()).expect("diseño válido");
        assert!(outcome.result.d2.si > 0.0);
        assert!(outcome.result.eta > 0.0 && outcome.result.eta < 1.0);
        assert!(!outcome.mesh.indices.is_empty());
        assert!(outcome.name.starts_with("Bomba"));
    }

    #[test]
    fn every_sample_generates() {
        for (name, _, point) in SAMPLES {
            let outcome = generate(&point)
                .unwrap_or_else(|errors| panic!("{name} no genera: {}", errors.join(", ")));
            assert!(outcome.result.d2.si > 0.0, "{name}");
        }
    }

    #[test]
    fn the_form_accepts_commas_and_reports_missing_fields() {
        let form = PointForm {
            q: "120".into(),
            h: "45,5".into(),
            n: "2900".into(),
            npsha: "".into(),
            temperature: "20".into(),
        };
        let point = form.parse().expect("formulario válido");
        assert_eq!(point.h_m, 45.5);
        assert_eq!(point.npsha_m, None);

        let empty = PointForm::default();
        let form = PointForm {
            q: empty.q,
            h: String::new(),
            n: String::new(),
            npsha: String::new(),
            temperature: String::new(),
        };
        assert!(!form.parse().unwrap_err().is_empty());
    }

    #[test]
    fn a_locked_blade_count_reaches_the_impeller() {
        let outcome = generate(&DesignPoint {
            blade_count: Some(7),
            ..DesignPoint::default()
        })
        .expect("diseño válido");
        assert_eq!(outcome.result.selection.blade_count, 7);
    }

    #[test]
    fn a_locked_outlet_angle_is_kept() {
        let outcome = generate(&DesignPoint {
            beta2_deg: Some(22.0),
            ..DesignPoint::default()
        })
        .expect("diseño válido");
        assert!((outcome.result.selection.beta2_deg - 22.0).abs() < 0.05);
    }

    #[test]
    fn the_journal_undoes_and_redoes() {
        let mut journal = Journal::default();
        journal.push(DesignPoint::default());
        journal.push(DesignPoint {
            h_m: 50.0,
            ..DesignPoint::default()
        });
        assert!(journal.can_undo());
        assert_eq!(journal.undo().unwrap().h_m, 45.0);
        assert!(!journal.can_undo());
        assert_eq!(journal.redo().unwrap().h_m, 50.0);
        assert!(!journal.can_redo());
    }
}
