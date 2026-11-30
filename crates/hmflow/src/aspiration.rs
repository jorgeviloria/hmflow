//! Comparación de aspiración con el mismo punto de diseño y la misma carcasa.

use std::sync::Arc;

use hm_design::{
    CURVE_RANGE, PREFERRED_OPERATING_REGION, design_with_options, npshr_ratio, required_npsha,
};
use hm_engine::{Analysis, DesignEdits, case_from_project, design_edits};

use crate::project::Workspace;

#[derive(Clone, Copy)]
pub(crate) struct Limits {
    pub available: Option<f64>,
    pub target: Option<f64>,
    pub minimum_margin: f64,
    pub range: [f64; 2],
}

pub(crate) struct Candidate {
    pub label: &'static str,
    pub project: Result<Workspace, Vec<String>>,
}

pub(crate) struct AspirationReview {
    pub baseline: Arc<Analysis>,
    pub candidates: Vec<Candidate>,
    pub selected: usize,
    pub available: String,
    pub target: String,
    pub minimum_margin: f64,
    pub from: f64,
    pub to: f64,
    pub eye: f64,
    pub incidence: f64,
    pub show_required: bool,
}

impl AspirationReview {
    pub fn open(workspace: &Workspace) -> Self {
        let baseline = workspace.analysis.clone();
        let result = &baseline.result;
        let eye = result.d1.si * 1000.0;
        let incidence = result.inlet_shroud.incidence.to_degrees();
        let edits = design_edits(&workspace.project);
        let optimum = optimum_eye(workspace).and_then(|diameter| {
            let edits = DesignEdits {
                eye_diameter: format!("{diameter} m"),
                ..edits.clone()
            };
            workspace.with_design(&edits)
        });

        // TurboPump cambiaba f_d1 de normal a aspiración, con una diferencia
        // de 0,10. Se compara el aumento relativo respecto al ojo actual.
        let normal_factor = 1.15 - 0.10 * ((result.nq - 15.0) / 25.0).clamp(0.0, 1.0);
        let wider_eye = eye * (normal_factor + 0.10) / normal_factor;
        let wider = DesignEdits {
            eye_diameter: format!("{wider_eye:.9} mm"),
            ..edits.clone()
        };
        let straight_entry = DesignEdits {
            blade_setup: hm_design::BladeSetup {
                shockless_ratio: None,
                ..edits.blade_setup.clone()
            },
            incidence: "0 deg".to_string(),
            ..edits
        };
        let candidates = vec![
            Candidate {
                label: "Ojo óptimo nominal",
                project: optimum,
            },
            Candidate {
                label: "Ojo ampliado",
                project: workspace.with_design(&wider),
            },
            Candidate {
                label: "Ataque a 0°",
                project: workspace.with_design(&straight_entry),
            },
        ];
        let selected = if candidates[1].project.is_ok() {
            2
        } else {
            candidates
                .iter()
                .position(|c| c.project.is_ok())
                .map_or(0, |index| index + 1)
        };
        Self {
            available: baseline
                .input
                .npsha
                .as_ref()
                .map_or(String::new(), |npsha| npsha.si.to_string()),
            baseline,
            candidates,
            selected,
            target: String::new(),
            minimum_margin: 0.0,
            from: PREFERRED_OPERATING_REGION.0 * 100.0,
            to: PREFERRED_OPERATING_REGION.1 * 100.0,
            eye,
            incidence,
            show_required: true,
        }
    }

    pub fn limits(&self) -> Result<Limits, &'static str> {
        let available =
            metres(&self.available).map_err(|_| "Introduce un NPSHa finito y no negativo.")?;
        let target =
            metres(&self.target).map_err(|_| "Introduce un NPSH₃ máximo finito y positivo.")?;
        if target == Some(0.0) {
            return Err("El NPSH₃ máximo debe ser mayor que cero.");
        }
        if !self.minimum_margin.is_finite() || self.minimum_margin < 0.0 {
            return Err("El margen adicional debe ser finito y no negativo.");
        }
        if available.is_none() && self.minimum_margin > 0.0 {
            return Err("Indica el NPSHa para comprobar el margen adicional.");
        }
        let range = [self.from / 100.0, self.to / 100.0];
        if !range
            .into_iter()
            .all(|q| (CURVE_RANGE.0..=CURVE_RANGE.1).contains(&q))
            || range[0] >= range[1]
        {
            return Err("El caudal inicial debe ser menor que el final, entre 30 y 130 % de Qd.");
        }
        Ok(Limits {
            available,
            target,
            minimum_margin: self.minimum_margin,
            range,
        })
    }

    pub fn evaluate_custom(&mut self, workspace: &Workspace) {
        let current = design_edits(&workspace.project);
        let edits = DesignEdits {
            eye_diameter: format!("{:.9} mm", self.eye),
            incidence: format!("{:.9} deg", self.incidence),
            blade_setup: hm_design::BladeSetup {
                shockless_ratio: None,
                ..current.blade_setup.clone()
            },
            ..current
        };
        let custom = Candidate {
            label: "Personalizada",
            project: workspace.with_design(&edits),
        };
        self.candidates.truncate(3);
        self.candidates.push(custom);
        self.selected = self.candidates.len();
    }

    pub fn selected(&self) -> Option<&Candidate> {
        self.selected
            .checked_sub(1)
            .and_then(|index| self.candidates.get(index))
    }

    pub fn take_selected(&mut self) -> Option<Workspace> {
        let index = self.selected.checked_sub(1)?;
        if self.candidates.get(index)?.project.is_err() {
            return None;
        }
        self.candidates.swap_remove(index).project.ok()
    }
}

fn optimum_eye(workspace: &Workspace) -> Result<f64, Vec<String>> {
    let mut case =
        case_from_project(&workspace.project).map_err(|error| vec![error.to_string()])?;
    case.design.eye_diameter = None;
    case.design.c0 = None;
    case.design.cm0 = None;
    case.design.j = None;
    case.design.suction_specific_speed = None;
    design_with_options(&workspace.analysis.input, &case.design)
        .map(|result| result.d1.si)
        .map_err(|error| vec![error.to_string()])
}

fn metres(text: &str) -> Result<Option<f64>, ()> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let value: f64 = text.replace(',', ".").parse().map_err(|_| ())?;
    (value.is_finite() && value >= 0.0)
        .then_some(Some(value))
        .ok_or(())
}

#[derive(Clone, Copy)]
pub(crate) struct Sample {
    pub ratio: f64,
    pub npsh3: f64,
    pub required: f64,
}

pub(crate) struct Evaluation {
    pub samples: Vec<Sample>,
    pub max_npsh3: f64,
    pub worst: Sample,
}

impl Evaluation {
    pub fn new(analysis: &Analysis, limits: Limits) -> Self {
        let [from, to] = limits.range;
        let result = &analysis.result;
        let shockless = result.shockless_flow.si / analysis.input.q.si;
        let mut ratios: Vec<_> = (0..=100)
            .map(|index| from + (to - from) * f64::from(index) / 100.0)
            .collect();
        // El margen de Gülich cambia de factor a ambos lados de estos puntos.
        for turn in [0.8, 1.1, shockless] {
            ratios.extend(
                [turn - 1e-8, turn, turn + 1e-8]
                    .into_iter()
                    .filter(|ratio| (from..=to).contains(ratio)),
            );
        }
        ratios.sort_by(f64::total_cmp);
        let samples: Vec<_> = ratios
            .into_iter()
            .map(|ratio| {
                let npsh3 = result.npshr_design.si * npshr_ratio(result, ratio);
                let required = required_npsha(npsh3, result.u1.si, ratio, shockless);
                Sample {
                    ratio,
                    npsh3,
                    required,
                }
            })
            .collect();
        let max_npsh3 = samples.iter().map(|point| point.npsh3).fold(0.0, f64::max);
        let worst = *samples
            .iter()
            .max_by(|a, b| a.required.total_cmp(&b.required))
            .expect("el intervalo tiene muestras");
        Self {
            samples,
            max_npsh3,
            worst,
        }
    }

    pub fn margin(&self, limits: Limits) -> Option<f64> {
        limits
            .available
            .map(|available| available - self.worst.required)
    }

    pub fn meets(&self, limits: Limits) -> Option<bool> {
        (limits.available.is_some() || limits.target.is_some()).then(|| {
            self.margin(limits)
                .is_none_or(|margin| margin >= limits.minimum_margin - 1e-8)
                && limits
                    .target
                    .is_none_or(|target| self.max_npsh3 <= target + 1e-8)
        })
    }
}
