//! Catálogo único de comandos y su sitio en la interfaz.
//!
//! El ribbon, el buscador, los menús y los tests salen de esta tabla. Un
//! comando que no esté aquí no se puede descubrir desde la ventana.

use serde_json::{Value, json};

use crate::steps::Step;

/// Los espacios de trabajo, de la preparación al informe.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Workspace {
    #[default]
    Preparar,
    Geometria,
    Prestaciones,
    Herramientas,
}

impl Workspace {
    pub(crate) const ALL: [Workspace; 4] = [
        Workspace::Preparar,
        Workspace::Geometria,
        Workspace::Prestaciones,
        Workspace::Herramientas,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Workspace::Preparar => "Preparar",
            Workspace::Geometria => "Geometría",
            Workspace::Prestaciones => "Prestaciones",
            Workspace::Herramientas => "Herramientas",
        }
    }

    pub(crate) fn about(self) -> &'static str {
        match self {
            Workspace::Preparar => "Punto de diseño y dimensiones",
            Workspace::Geometria => "Meridiano, álabe y planta",
            Workspace::Prestaciones => "Curvas y comportamiento",
            Workspace::Herramientas => "Tema, unidades y ayuda",
        }
    }

    pub(crate) fn tabs(self) -> &'static [Tab] {
        match self {
            Workspace::Preparar => &[Tab::Punto, Tab::Dimensiones],
            Workspace::Geometria => &[Tab::Meridiano, Tab::Alabe, Tab::Planta],
            Workspace::Prestaciones => &[Tab::Prestaciones],
            Workspace::Herramientas => &[Tab::Herramientas],
        }
    }

    /// El espacio que contiene la pestaña.
    pub(crate) fn of(tab: Tab) -> Self {
        Self::ALL
            .into_iter()
            .find(|workspace| workspace.tabs().contains(&tab))
            .unwrap_or(Workspace::Preparar)
    }
}

/// Las pestañas del ribbon, en el orden del proceso.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Tab {
    #[default]
    Punto,
    Dimensiones,
    Meridiano,
    Alabe,
    Planta,
    Prestaciones,
    Herramientas,
}

impl Tab {
    pub(crate) const ALL: [Tab; 7] = [
        Tab::Punto,
        Tab::Dimensiones,
        Tab::Meridiano,
        Tab::Alabe,
        Tab::Planta,
        Tab::Prestaciones,
        Tab::Herramientas,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Tab::Punto => "Punto",
            Tab::Dimensiones => "Dimensiones",
            Tab::Meridiano => "Meridiano",
            Tab::Alabe => "Álabe",
            Tab::Planta => "Planta",
            Tab::Prestaciones => "Prestaciones",
            Tab::Herramientas => "Herramientas",
        }
    }

    pub(crate) fn id(self) -> &'static str {
        match self {
            Tab::Punto => "punto",
            Tab::Dimensiones => "dimensiones",
            Tab::Meridiano => "meridiano",
            Tab::Alabe => "alabe",
            Tab::Planta => "planta",
            Tab::Prestaciones => "prestaciones",
            Tab::Herramientas => "herramientas",
        }
    }

    pub(crate) fn from_id(id: &str) -> Option<Self> {
        match id {
            "punto" | "point" => Some(Tab::Punto),
            "dimensiones" | "main" | "resumen" => Some(Tab::Dimensiones),
            "meridiano" | "meridian" => Some(Tab::Meridiano),
            "alabe" | "álabe" | "blade" => Some(Tab::Alabe),
            "planta" | "plan" => Some(Tab::Planta),
            "prestaciones" | "performance" | "curvas" => Some(Tab::Prestaciones),
            "herramientas" | "tools" => Some(Tab::Herramientas),
            _ => None,
        }
    }

    pub(crate) fn step(self) -> Option<Step> {
        match self {
            Tab::Punto => Some(Step::Point),
            Tab::Dimensiones => Some(Step::Main),
            Tab::Meridiano => Some(Step::Meridian),
            Tab::Alabe => Some(Step::Blade),
            Tab::Planta => Some(Step::Plan),
            Tab::Prestaciones => Some(Step::Performance),
            Tab::Herramientas => None,
        }
    }

    pub(crate) fn from_step(step: Step) -> Self {
        match step {
            Step::Point => Tab::Punto,
            Step::Main => Tab::Dimensiones,
            Step::Meridian => Tab::Meridiano,
            Step::Blade => Tab::Alabe,
            Step::Plan => Tab::Planta,
            Step::Performance => Tab::Prestaciones,
        }
    }

    pub(crate) fn workspace(self) -> Workspace {
        Workspace::of(self)
    }
}

/// Un grupo de botones del ribbon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Panel {
    Proyecto,
    Punto,
    Fluido,
    Diseno,
    Avanzado,
    Perfil,
    Editar,
    Alabe,
    Voluta,
    Curvas,
    Informe,
    Interfaz,
}

impl Panel {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Panel::Proyecto => "Proyecto",
            Panel::Punto => "Punto de diseño",
            Panel::Fluido => "Fluido",
            Panel::Diseno => "Diseño",
            Panel::Avanzado => "Avanzado",
            Panel::Perfil => "Perfil",
            Panel::Editar => "Editar",
            Panel::Alabe => "Álabe",
            Panel::Voluta => "Voluta",
            Panel::Curvas => "Curvas",
            Panel::Informe => "Informe",
            Panel::Interfaz => "Interfaz",
        }
    }
}

/// Si la entrada se puede usar hoy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Status {
    Ready,
    Planned { milestone: &'static str },
}

impl Status {
    pub(crate) fn is_ready(self) -> bool {
        matches!(self, Status::Ready)
    }

    pub(crate) fn milestone(self) -> Option<&'static str> {
        match self {
            Status::Ready => None,
            Status::Planned { milestone } => Some(milestone),
        }
    }
}

/// Una entrada del ribbon: qué se ve y qué comando se ejecuta.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Capability {
    pub(crate) id: &'static str,
    pub(crate) label: &'static str,
    pub(crate) tab: Tab,
    pub(crate) panel: Panel,
    pub(crate) tip: &'static str,
    pub(crate) icon: &'static str,
    pub(crate) status: Status,
    pub(crate) command: &'static str,
    /// Si el comando es `view.step`, el paso que abre.
    pub(crate) preset: Option<Step>,
}

impl Capability {
    /// Parámetros con los que se lanza el comando.
    pub(crate) fn params(&self) -> Value {
        match self.preset {
            Some(step) => json!({ "step": step.id() }),
            None => json!({}),
        }
    }

    pub(crate) fn tooltip(&self) -> String {
        match self.status.milestone() {
            Some(milestone) => format!("{} — próximamente ({milestone})\n{}", self.label, self.tip),
            None => format!("{}\n{}", self.label, self.tip),
        }
    }
}

const fn ready(
    id: &'static str,
    label: &'static str,
    tab: Tab,
    panel: Panel,
    icon: &'static str,
    command: &'static str,
    tip: &'static str,
) -> Capability {
    Capability {
        id,
        label,
        tab,
        panel,
        tip,
        icon,
        status: Status::Ready,
        command,
        preset: None,
    }
}

const fn nav(
    id: &'static str,
    label: &'static str,
    tab: Tab,
    panel: Panel,
    icon: &'static str,
    step: Step,
    tip: &'static str,
) -> Capability {
    Capability {
        id,
        label,
        tab,
        panel,
        tip,
        icon,
        status: Status::Ready,
        command: "view.step",
        preset: Some(step),
    }
}

#[allow(clippy::too_many_arguments, reason = "una entrada del catálogo")]
const fn planned(
    id: &'static str,
    label: &'static str,
    tab: Tab,
    panel: Panel,
    icon: &'static str,
    command: &'static str,
    preset: Option<Step>,
    tip: &'static str,
    milestone: &'static str,
) -> Capability {
    Capability {
        id,
        label,
        tab,
        panel,
        tip,
        icon,
        status: Status::Planned { milestone },
        command,
        preset,
    }
}

/// Todas las entradas del ribbon, en orden.
pub(crate) static ALL: &[Capability] = &[
    // Preparar · Punto
    ready(
        "ui.project.new",
        "Nuevo",
        Tab::Punto,
        Panel::Proyecto,
        crate::icons::NEW,
        "file.new",
        "Empezar un diseño desde cero",
    ),
    ready(
        "ui.project.open",
        "Abrir",
        Tab::Punto,
        Panel::Proyecto,
        crate::icons::OPEN,
        "file.open",
        "Abrir un proyecto .hmf",
    ),
    ready(
        "ui.project.example",
        "Ejemplo",
        Tab::Punto,
        Panel::Proyecto,
        egui_phosphor::regular::LIGHTBULB,
        "design.example",
        "Cargar agua, 120 m³/h, 45 m y 2900 rpm",
    ),
    ready(
        "ui.project.wizard",
        "Asistente",
        Tab::Punto,
        Panel::Proyecto,
        egui_phosphor::regular::MAGIC_WAND,
        "app.wizard",
        "Diseñar desde cero en tres pasos",
    ),
    nav(
        "ui.point.q",
        "Q",
        Tab::Punto,
        Panel::Punto,
        egui_phosphor::regular::GAUGE,
        Step::Point,
        "Caudal de diseño",
    ),
    nav(
        "ui.point.h",
        "H",
        Tab::Punto,
        Panel::Punto,
        egui_phosphor::regular::RULER,
        Step::Point,
        "Altura de diseño",
    ),
    nav(
        "ui.point.n",
        "n",
        Tab::Punto,
        Panel::Punto,
        egui_phosphor::regular::ARROW_CLOCKWISE,
        Step::Point,
        "Velocidad de giro",
    ),
    nav(
        "ui.point.npsha",
        "NPSHa",
        Tab::Punto,
        Panel::Punto,
        egui_phosphor::regular::WAVE_SINE,
        Step::Point,
        "NPSH disponible",
    ),
    nav(
        "ui.fluid.water",
        "Agua",
        Tab::Punto,
        Panel::Fluido,
        egui_phosphor::regular::DROP,
        Step::Point,
        "Agua a 20 °C",
    ),
    nav(
        "ui.fluid.hot",
        "80 °C",
        Tab::Punto,
        Panel::Fluido,
        egui_phosphor::regular::THERMOMETER,
        Step::Point,
        "Agua caliente",
    ),
    // Preparar · Dimensiones
    ready(
        "ui.design.generate",
        "Generar",
        Tab::Dimensiones,
        Panel::Diseno,
        egui_phosphor::regular::PLAY,
        "design.generate",
        "Calcular el diseño completo",
    ),
    nav(
        "ui.design.summary",
        "Resumen",
        Tab::Dimensiones,
        Panel::Diseno,
        egui_phosphor::regular::LIST_DASHES,
        Step::Main,
        "Dimensiones y cifras principales",
    ),
    nav(
        "ui.design.phi",
        "φ",
        Tab::Dimensiones,
        Panel::Avanzado,
        egui_phosphor::regular::SLIDERS,
        Step::Point,
        "Coeficiente de caudal",
    ),
    nav(
        "ui.design.beta2",
        "β2",
        Tab::Dimensiones,
        Panel::Avanzado,
        egui_phosphor::regular::COMPASS,
        Step::Point,
        "Ángulo de salida del álabe",
    ),
    nav(
        "ui.design.z",
        "Z",
        Tab::Dimensiones,
        Panel::Avanzado,
        egui_phosphor::regular::CIRCLE,
        Step::Point,
        "Número de álabes",
    ),
    ready(
        "ui.design.reselect",
        "Reelegir",
        Tab::Dimensiones,
        Panel::Avanzado,
        crate::icons::RESELECT,
        "design.reselect",
        "Volver a la selección del motor",
    ),
    // Geometría · Meridiano
    nav(
        "ui.meridian.hub",
        "Hub",
        Tab::Meridiano,
        Panel::Perfil,
        egui_phosphor::regular::CIRCLE,
        Step::Meridian,
        "Tapa trasera",
    ),
    nav(
        "ui.meridian.shroud",
        "Shroud",
        Tab::Meridiano,
        Panel::Perfil,
        egui_phosphor::regular::CIRCLE_HALF,
        Step::Meridian,
        "Tapa delantera",
    ),
    nav(
        "ui.meridian.edges",
        "Bordes",
        Tab::Meridiano,
        Panel::Perfil,
        egui_phosphor::regular::ARROWS_OUT_LINE_VERTICAL,
        Step::Meridian,
        "Bordes de entrada y salida",
    ),
    ready(
        "ui.edit.undo",
        "Deshacer",
        Tab::Meridiano,
        Panel::Editar,
        crate::icons::UNDO,
        "edit.undo",
        "Deshacer el último comando",
    ),
    ready(
        "ui.edit.redo",
        "Rehacer",
        Tab::Meridiano,
        Panel::Editar,
        crate::icons::REDO,
        "edit.redo",
        "Rehacer el comando deshecho",
    ),
    // Geometría · Álabe
    nav(
        "ui.blade.beta",
        "β(r)",
        Tab::Alabe,
        Panel::Alabe,
        egui_phosphor::regular::WAVE_SINE,
        Step::Blade,
        "Ley de β a lo largo del álabe",
    ),
    nav(
        "ui.blade.thickness",
        "Espesor",
        Tab::Alabe,
        Panel::Alabe,
        egui_phosphor::regular::RULER,
        Step::Blade,
        "Espesor del álabe",
    ),
    nav(
        "ui.blade.curve",
        "Curvatura",
        Tab::Alabe,
        Panel::Alabe,
        egui_phosphor::regular::BEZIER_CURVE,
        Step::Blade,
        "Curvatura del álabe",
    ),
    // Geometría · Planta
    nav(
        "ui.plan.section",
        "Sección",
        Tab::Planta,
        Panel::Voluta,
        egui_phosphor::regular::CIRCLE,
        Step::Plan,
        "Sección de la voluta",
    ),
    nav(
        "ui.plan.tongue",
        "Lengua",
        Tab::Planta,
        Panel::Voluta,
        egui_phosphor::regular::ARROW_BEND_UP_RIGHT,
        Step::Plan,
        "Lengua de la voluta",
    ),
    nav(
        "ui.plan.outlet",
        "Salida",
        Tab::Planta,
        Panel::Voluta,
        egui_phosphor::regular::ARROW_RIGHT,
        Step::Plan,
        "Salida de la voluta",
    ),
    // Prestaciones
    nav(
        "ui.curves.h",
        "H(Q)",
        Tab::Prestaciones,
        Panel::Curvas,
        egui_phosphor::regular::CHART_LINE,
        Step::Performance,
        "Curva altura-caudal",
    ),
    nav(
        "ui.curves.eta",
        "η(Q)",
        Tab::Prestaciones,
        Panel::Curvas,
        egui_phosphor::regular::CHART_LINE,
        Step::Performance,
        "Curva de rendimiento",
    ),
    nav(
        "ui.curves.npshr",
        "NPSHr(Q)",
        Tab::Prestaciones,
        Panel::Curvas,
        egui_phosphor::regular::CHART_LINE,
        Step::Performance,
        "Curva de NPSH requerido",
    ),
    nav(
        "ui.curves.power",
        "P(Q)",
        Tab::Prestaciones,
        Panel::Curvas,
        egui_phosphor::regular::CHART_LINE,
        Step::Performance,
        "Curva de potencia",
    ),
    ready(
        "ui.report.export",
        "Exportar",
        Tab::Prestaciones,
        Panel::Informe,
        crate::icons::EXPORT,
        "file.export_report",
        "Exportar el informe",
    ),
    ready(
        "ui.report.preview",
        "Informe",
        Tab::Prestaciones,
        Panel::Informe,
        egui_phosphor::regular::FILE_TEXT,
        "app.report",
        "Vista previa del informe",
    ),
    ready(
        "ui.report.diagnostics",
        "Diagnósticos",
        Tab::Prestaciones,
        Panel::Informe,
        egui_phosphor::regular::WARNING,
        "app.diagnostics",
        "Errores y avisos del diseño",
    ),
    planned(
        "ui.report.pdf",
        "PDF",
        Tab::Prestaciones,
        Panel::Informe,
        egui_phosphor::regular::FILE_PDF,
        "app.report",
        None,
        "Exportar el informe en PDF",
        "Fase 4",
    ),
    // Herramientas
    ready(
        "ui.tools.theme",
        "Tema",
        Tab::Herramientas,
        Panel::Interfaz,
        crate::icons::THEME_LIGHT,
        "view.theme",
        "Cambiar entre claro y oscuro",
    ),
    ready(
        "ui.tools.save_as",
        "Guardar como",
        Tab::Herramientas,
        Panel::Interfaz,
        crate::icons::SAVE_AS,
        "file.save_as",
        "Guardar el proyecto en otro archivo",
    ),
    ready(
        "ui.tools.export_geometry",
        "Geometría CSV",
        Tab::Herramientas,
        Panel::Interfaz,
        egui_phosphor::regular::FILE_CSV,
        "file.export_geometry",
        "Exportar la vista en planta",
    ),
    ready(
        "ui.tools.export_meridian",
        "Meridiano CSV",
        Tab::Herramientas,
        Panel::Interfaz,
        egui_phosphor::regular::FILE_CSV,
        "file.export_meridian",
        "Exportar el corte meridional",
    ),
    ready(
        "ui.tools.units",
        "Unidades",
        Tab::Herramientas,
        Panel::Interfaz,
        egui_phosphor::regular::RULER,
        "app.settings",
        "Unidades, ventana e idioma",
    ),
    ready(
        "ui.tools.help",
        "Ayuda",
        Tab::Herramientas,
        Panel::Interfaz,
        egui_phosphor::regular::QUESTION,
        "app.help",
        "Cómo empezar y qué hace cada cosa",
    ),
];

/// Las entradas de una pestaña, agrupadas por panel y en orden.
pub(crate) fn panels(tab: Tab) -> Vec<(Panel, Vec<&'static Capability>)> {
    let mut groups: Vec<(Panel, Vec<&'static Capability>)> = Vec::new();
    for capability in ALL.iter().filter(|capability| capability.tab == tab) {
        if let Some((_, group)) = groups
            .iter_mut()
            .find(|(panel, _)| *panel == capability.panel)
        {
            group.push(capability);
        } else {
            groups.push((capability.panel, vec![capability]));
        }
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capability_ids_are_unique() {
        for (index, capability) in ALL.iter().enumerate() {
            assert!(
                !ALL[..index].iter().any(|other| other.id == capability.id),
                "id repetido: {}",
                capability.id
            );
        }
    }

    #[test]
    fn every_capability_runs_a_known_command() {
        for capability in ALL {
            assert!(
                crate::commands::find(capability.command).is_some(),
                "{} apunta a un comando desconocido: {}",
                capability.id,
                capability.command
            );
        }
    }

    #[test]
    fn every_tab_has_a_panel_and_every_panel_has_a_button() {
        for tab in Tab::ALL {
            let panels = panels(tab);
            assert!(!panels.is_empty(), "{tab:?} sin paneles");
            for (panel, group) in panels {
                assert!(!group.is_empty(), "{panel:?} sin botones");
            }
        }
    }

    #[test]
    fn every_tab_belongs_to_a_workspace() {
        for tab in Tab::ALL {
            let workspace = tab.workspace();
            assert!(
                workspace.tabs().contains(&tab),
                "{tab:?} no está en {:?}",
                workspace
            );
        }
    }
}
