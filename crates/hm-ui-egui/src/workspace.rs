//! Dónde está el usuario: el paso abierto, la pestaña que recuerda cada paso
//! y qué pasos quedaron «por revisar» tras una edición anterior.
//!
//! Lógica pura, sin pintar. Vive solo en la sesión: no se guarda en disco.

use crate::steps::{Health, Pane, Step};

/// Lo que se ve de un paso en el carril: el estado calculado más la marca de
/// «por revisar».
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Status {
    Done,
    Review,
    Error,
    Pending,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Workspace {
    step: Step,
    /// La pestaña recordada de cada paso, indexada por `Step::number() - 1`.
    panes: [Pane; 8],
    /// Pasos que el usuario aún no ha abierto desde que cambió uno anterior.
    review: [bool; 8],
}

fn index(step: Step) -> usize {
    step.number() - 1
}

impl Workspace {
    /// Un paso nunca queda sin pestaña: empieza en la primera de cada uno, y
    /// la de `start` solo vale si pertenece a su paso.
    pub(crate) fn new(start: (Step, Pane)) -> Self {
        let mut panes = Step::ALL.map(|step| step.panes()[0]);
        if start.0.panes().contains(&start.1) {
            panes[index(start.0)] = start.1;
        }
        Workspace {
            step: start.0,
            panes,
            review: [false; 8],
        }
    }

    pub(crate) fn step(&self) -> Step {
        self.step
    }

    /// La pestaña recordada del paso abierto.
    pub(crate) fn pane(&self) -> Pane {
        self.pane_of(self.step)
    }

    pub(crate) fn pane_of(&self, step: Step) -> Pane {
        self.panes[index(step)]
    }

    /// Abre un paso con la pestaña que tenía y limpia su «por revisar».
    pub(crate) fn select_step(&mut self, step: Step) {
        self.step = step;
        self.review[index(step)] = false;
    }

    /// Recuerda la pestaña para el paso abierto. Una que no es de este paso
    /// se ignora y se avisa por `stderr`.
    pub(crate) fn select_pane(&mut self, pane: Pane) {
        if self.step.panes().contains(&pane) {
            self.panes[index(self.step)] = pane;
        } else {
            eprintln!(
                "la pestaña {:?} no es del paso «{}»: se ignora",
                pane.label(),
                self.step.title()
            );
        }
    }

    /// El usuario editó algo en el paso abierto: los pasos posteriores que ya
    /// estaban hechos quedan por revisar. Ni este, ni los anteriores, ni los
    /// que no están hechos.
    pub(crate) fn edited(&mut self, health: &dyn Fn(Step) -> Health) {
        for step in Step::ALL {
            if step.number() > self.step.number() && health(step) == Health::Done {
                self.review[index(step)] = true;
            }
        }
    }

    pub(crate) fn needs_review(&self, step: Step) -> bool {
        self.review[index(step)]
    }

    /// Abrir un archivo, proyecto nuevo o deshacer: las marcas no valen.
    pub(crate) fn reset_review(&mut self) {
        self.review = [false; 8];
    }

    /// Error y pendiente mandan sobre «por revisar».
    pub(crate) fn status(&self, step: Step, health: Health) -> Status {
        match health {
            Health::Error => Status::Error,
            Health::Pending => Status::Pending,
            Health::Done if self.needs_review(step) => Status::Review,
            Health::Done => Status::Done,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_done_but_report(step: Step) -> Health {
        if step == Step::Report {
            Health::Pending
        } else {
            Health::Done
        }
    }

    #[test]
    fn each_step_remembers_its_pane() {
        let mut w = Workspace::new((Step::Main, Pane::Values));
        w.select_pane(Pane::Model3d);
        w.select_step(Step::Meridian);
        w.select_pane(Pane::Model3d);
        w.select_step(Step::Main);
        assert_eq!(w.pane(), Pane::Model3d);
        w.select_pane(Pane::Values);
        w.select_step(Step::Meridian);
        assert_eq!(w.pane(), Pane::Model3d); // el 3D del paso 3 sigue
        w.select_step(Step::Main);
        assert_eq!(w.pane(), Pane::Values);
    }

    #[test]
    fn a_step_never_starts_without_a_pane() {
        let mut w = Workspace::new((Step::Main, Pane::Values));
        for step in Step::ALL {
            w.select_step(step);
            assert_eq!(w.pane(), step.panes()[0], "{step:?}");
        }
        w.select_step(Step::Point);
        assert_eq!(w.pane(), Pane::Data);
    }

    #[test]
    fn a_start_pane_outside_its_step_falls_back() {
        let w = Workspace::new((Step::Meridian, Pane::Curves));
        assert_eq!(w.step(), Step::Meridian);
        assert_eq!(w.pane(), Pane::Meridian);
    }

    #[test]
    fn pane_from_another_step_is_ignored() {
        let mut w = Workspace::new((Step::Meridian, Pane::Meridian));
        w.select_pane(Pane::Curves);
        assert_eq!(w.pane(), Pane::Meridian);
    }

    #[test]
    fn editing_marks_only_later_done_steps() {
        let mut w = Workspace::new((Step::Meridian, Pane::Meridian));
        w.edited(&all_done_but_report);
        for step in [
            Step::BladeAngles,
            Step::BladeEdges,
            Step::Volute,
            Step::Performance,
        ] {
            assert!(w.needs_review(step), "{step:?}");
        }
        for step in [Step::Point, Step::Main, Step::Meridian, Step::Report] {
            assert!(!w.needs_review(step), "{step:?}");
        }
    }

    #[test]
    fn pending_and_error_steps_are_not_marked() {
        for health in [Health::Error, Health::Pending] {
            let mut w = Workspace::new((Step::Meridian, Pane::Meridian));
            w.edited(&|step| {
                if step == Step::BladeEdges {
                    health
                } else {
                    Health::Done
                }
            });
            assert!(!w.needs_review(Step::BladeEdges));
            assert!(w.needs_review(Step::Volute));
        }
    }

    #[test]
    fn opening_a_step_clears_its_review_mark_only() {
        let mut w = Workspace::new((Step::Meridian, Pane::Meridian));
        w.edited(&all_done_but_report);
        w.select_step(Step::Volute);
        assert!(!w.needs_review(Step::Volute));
        assert!(w.needs_review(Step::BladeAngles));
    }

    #[test]
    fn status_priority_is_error_then_pending_then_review_then_done() {
        let mut w = Workspace::new((Step::Point, Pane::Data));
        w.edited(&all_done_but_report);
        let s = Step::Volute; // marcado por revisar
        assert_eq!(w.status(s, Health::Done), Status::Review);
        assert_eq!(w.status(s, Health::Error), Status::Error);
        assert_eq!(w.status(s, Health::Pending), Status::Pending);
        assert_eq!(w.status(Step::Point, Health::Done), Status::Done);
    }

    #[test]
    fn reset_clears_every_mark() {
        let mut w = Workspace::new((Step::Point, Pane::Data));
        w.edited(&all_done_but_report);
        w.reset_review();
        assert!(Step::ALL.iter().all(|&step| !w.needs_review(step)));
    }
}
