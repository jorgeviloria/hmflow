//! Punto de diseño y formulario. El cálculo vive en `project.rs`.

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

#[cfg(test)]
mod tests {
    use super::*;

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
    fn the_form_round_trips_the_default_point() {
        let point = PointForm::default().parse().expect("punto válido");
        assert_eq!(point, DesignPoint::default());
    }
}
