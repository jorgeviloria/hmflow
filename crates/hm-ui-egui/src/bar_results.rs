//! Fichas de resultados de la barra superior: d₂, nq, η, NPSHr y P, siempre
//! a la vista y con la unidad pequeña.

use eframe::egui;

use crate::fonts::{self, Weight};
use crate::model::Outcome;
use crate::steps::Step;

/// Una ficha: símbolo, valor ya formateado y unidad (vacía si no tiene).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Ficha {
    pub(crate) symbol: &'static str,
    pub(crate) value: String,
    pub(crate) unit: &'static str,
    /// Nombre completo, para el tooltip.
    pub(crate) name: &'static str,
    /// Paso donde se edita o se lee, al hacer clic.
    pub(crate) step: Step,
}

const DASH: &str = "—";
/// Relleno a cada lado del contenido de una ficha.
const PAD: f32 = 10.0;

/// Las cinco fichas. Sin diseño, con entradas inválidas (`stale`) o sin el
/// dato (la mecánica falló), el valor es «—»: nunca un número viejo.
pub(crate) fn fichas(outcome: Option<&Outcome>, stale: bool) -> [Ficha; 5] {
    let outcome = outcome.filter(|_| !stale);
    let value = |f: &dyn Fn(&Outcome) -> Option<String>| {
        outcome.and_then(f).unwrap_or_else(|| DASH.to_string())
    };
    [
        Ficha {
            symbol: "d₂",
            value: value(&|o| Some(format!("{:.0}", o.result.d2.si * 1000.0))),
            unit: "mm",
            name: "Diámetro exterior del rodete",
            step: Step::Main,
        },
        Ficha {
            symbol: "nq",
            value: value(&|o| Some(format!("{:.0}", o.result.nq))),
            unit: "",
            name: "Velocidad específica",
            step: Step::Main,
        },
        Ficha {
            symbol: "η",
            value: value(&|o| Some(format!("{:.1}", o.result.eta * 100.0))),
            unit: "%",
            name: "Rendimiento en el punto de diseño",
            step: Step::Performance,
        },
        Ficha {
            symbol: "NPSHr",
            value: value(&|o| Some(format!("{:.1}", o.result.npshr_design.si))),
            unit: "m",
            name: "NPSH requerido",
            step: Step::Performance,
        },
        Ficha {
            symbol: "P",
            value: value(&|o| {
                o.mechanics
                    .as_ref()
                    .ok()
                    .map(|mech| format!("{:.1}", mech.rated_power / 1000.0))
            }),
            unit: "kW",
            name: "Potencia nominal del eje",
            step: Step::Performance,
        },
    ]
}

/// Cuántas fichas de la izquierda caben en `max` si miden `widths`. Las que
/// sobran son las últimas (P primero): nunca se corta una a medias.
pub(crate) fn visible_count(widths: &[f32], max: f32) -> usize {
    let mut total = 0.0;
    for (count, width) in widths.iter().enumerate() {
        total += width;
        if total > max {
            return count;
        }
    }
    widths.len()
}

fn job(ui: &egui::Ui, ficha: &Ficha) -> egui::text::LayoutJob {
    let p = crate::theme::palette(ui.ctx());
    let body = egui::TextStyle::Body.resolve(ui.style());
    let small = egui::FontId::new(body.size * 0.8, body.family.clone());
    let strong = egui::FontId::new(body.size * 1.05, fonts::family(Weight::Semibold));
    let mut job = egui::text::LayoutJob::default();
    let valign = egui::Align::Center;
    let format = |font: egui::FontId, color| egui::TextFormat {
        valign,
        ..egui::TextFormat::simple(font, color)
    };
    job.append(ficha.symbol, 0.0, format(body, p.bar_text_weak));
    job.append(&ficha.value, 5.0, format(strong, p.bar_text));
    if !ficha.unit.is_empty() {
        job.append(ficha.unit, 3.0, format(small, p.bar_text_weak));
    }
    job
}

/// Pinta el recuadro de fichas en el espacio `max_width`; devuelve el paso al
/// que lleva la ficha pulsada.
pub(crate) fn show(ui: &mut egui::Ui, fichas: &[Ficha], max_width: f32) -> Option<Step> {
    let p = crate::theme::palette(ui.ctx());
    let jobs: Vec<_> = fichas.iter().map(|ficha| job(ui, ficha)).collect();
    // Ancho de cada una: relleno, texto y el separador que la precede.
    let widths: Vec<f32> = jobs
        .iter()
        .map(|job| ui.painter().layout_job(job.clone()).size().x + 2.0 * PAD + 1.0)
        .collect();
    let count = visible_count(&widths, max_width - 4.0);
    let mut picked = None;
    if count == 0 {
        return None;
    }
    egui::Frame::new()
        .stroke(egui::Stroke::new(1.0, p.bar_hover))
        .corner_radius(egui::CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(0, 3))
        .show(ui, |ui| {
            ui.set_width(widths[..count].iter().sum::<f32>());
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                for (index, ficha) in fichas[..count].iter().enumerate() {
                    if index > 0 {
                        ui.separator();
                    }
                    ui.add_space(PAD);
                    let response = ui
                        .add(egui::Label::new(jobs[index].clone()).sense(egui::Sense::click()))
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(format!("{} (clic: ver el paso)", ficha.name));
                    ui.add_space(PAD);
                    if response.clicked() {
                        picked = Some(ficha.step);
                    }
                }
            });
        });
    picked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Basis, Inputs, compute};

    fn default_outcome() -> Outcome {
        compute(&Inputs::default(), &Basis::default()).expect("el diseño por defecto calcula")
    }

    #[test]
    fn fichas_format_the_default_design() {
        let outcome = default_outcome();
        let fichas = fichas(Some(&outcome), false);
        assert_eq!(fichas[0].symbol, "d₂");
        assert_eq!(fichas[0].value, "426");
        assert_eq!(fichas[1].value, "16");
        assert_eq!(fichas[2].value, "76.3");
        assert_eq!(fichas[3].value, "3.2");
        assert_eq!(fichas[4].unit, "kW");
        assert!(fichas[4].value.parse::<f64>().is_ok_and(|kw| kw > 0.0));
    }

    #[test]
    fn fichas_are_dashes_without_outcome() {
        assert!(fichas(None, false).iter().all(|ficha| ficha.value == "—"));
    }

    #[test]
    fn fichas_are_dashes_when_stale() {
        let outcome = default_outcome();
        assert!(
            fichas(Some(&outcome), true)
                .iter()
                .all(|ficha| ficha.value == "—")
        );
    }

    #[test]
    fn power_is_dash_when_mechanics_failed() {
        let mut outcome = default_outcome();
        outcome.mechanics = Err(hm_design::DesignError::Input("prueba".into()));
        let fichas = fichas(Some(&outcome), false);
        assert_eq!(fichas[4].value, "—");
        assert_eq!(fichas[0].value, "426");
    }

    #[test]
    fn fichas_drop_from_the_right_when_narrow() {
        let widths = [60.0, 50.0, 70.0, 90.0, 70.0];
        assert_eq!(visible_count(&widths, 400.0), 5);
        assert_eq!(visible_count(&widths, 300.0), 4);
        assert_eq!(visible_count(&widths, 100.0), 1);
        assert_eq!(visible_count(&widths, 40.0), 0);
    }
}
