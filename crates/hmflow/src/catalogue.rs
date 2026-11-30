//! Catálogo mínimo de la Fase 0: workspaces, pestañas y botones.
//!
//! Los comandos reales y sus formularios llegan en la Fase 2.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Workspace {
    Diseno,
    Hidraulica,
    Mecanica,
    Malla,
    Cfd,
    Resultados,
}

impl Workspace {
    pub(crate) const ALL: [Workspace; 6] = [
        Workspace::Diseno,
        Workspace::Hidraulica,
        Workspace::Mecanica,
        Workspace::Malla,
        Workspace::Cfd,
        Workspace::Resultados,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Workspace::Diseno => "Diseño",
            Workspace::Hidraulica => "Hidráulica",
            Workspace::Mecanica => "Mecánica",
            Workspace::Malla => "Malla",
            Workspace::Cfd => "CFD",
            Workspace::Resultados => "Resultados",
        }
    }

    pub(crate) fn tabs(self) -> &'static [Tab] {
        match self {
            Workspace::Diseno => &[Tab::Punto, Tab::Rodete, Tab::Voluta, Tab::Mecanica],
            Workspace::Hidraulica => &[Tab::Punto, Tab::Perdidas, Tab::Curvas],
            Workspace::Mecanica => &[Tab::Eje, Tab::Cojinetes, Tab::Sellos],
            Workspace::Malla => &[Tab::Dominio, Tab::Malla, Tab::Caso],
            Workspace::Cfd => &[Tab::Fronteras, Tab::Ejecucion, Tab::Resultados],
            Workspace::Resultados => &[Tab::Curvas, Tab::Campos, Tab::Informe],
        }
    }

    pub(crate) fn first_tab(self) -> Tab {
        self.tabs()[0]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tab {
    Punto,
    Rodete,
    Meridiano,
    Voluta,
    Mecanica,
    Perdidas,
    Curvas,
    Eje,
    Cojinetes,
    Sellos,
    Dominio,
    Malla,
    Caso,
    Fronteras,
    Ejecucion,
    Resultados,
    Campos,
    Informe,
}

impl Tab {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Tab::Punto => "Punto",
            Tab::Rodete => "Rodete",
            Tab::Meridiano => "Meridiano",
            Tab::Voluta => "Voluta",
            Tab::Mecanica => "Mecánica",
            Tab::Perdidas => "Pérdidas",
            Tab::Curvas => "Curvas",
            Tab::Eje => "Eje",
            Tab::Cojinetes => "Cojinetes",
            Tab::Sellos => "Sellos",
            Tab::Dominio => "Dominio",
            Tab::Malla => "Malla",
            Tab::Caso => "Caso",
            Tab::Fronteras => "Fronteras",
            Tab::Ejecucion => "Ejecución",
            Tab::Resultados => "Resultados",
            Tab::Campos => "Campos",
            Tab::Informe => "Informe",
        }
    }
}

pub(crate) struct RibbonButton {
    pub(crate) icon: &'static str,
    pub(crate) label: &'static str,
}

pub(crate) struct Panel {
    pub(crate) title: &'static str,
    pub(crate) buttons: &'static [RibbonButton],
}

use egui_phosphor::regular as i;

pub(crate) const MERIDIAN_VIEWS: Panel = Panel {
    title: "Ver",
    buttons: &[
        RibbonButton {
            icon: i::WAVE_SINE,
            label: "Canal hidráulico",
        },
        RibbonButton {
            icon: i::PENCIL,
            label: "Material 2D",
        },
        RibbonButton {
            icon: i::CUBE,
            label: "Material 3D",
        },
    ],
};

pub(crate) fn material_panels(view_3d: bool) -> &'static [Panel] {
    const EDITION: Panel = Panel {
        title: "Material",
        buttons: &[
            RibbonButton {
                icon: i::CHECK,
                label: "Aplicar material",
            },
            RibbonButton {
                icon: i::X,
                label: "Cancelar material",
            },
        ],
    };
    if view_3d {
        &[
            Panel {
                title: "Vista 3D",
                buttons: &[RibbonButton {
                    icon: i::CUBE,
                    label: "En corte",
                }],
            },
            EDITION,
        ]
    } else {
        &[
            Panel {
                title: "Vista 2D",
                buttons: &[
                    RibbonButton {
                        icon: i::CORNERS_OUT,
                        label: "Ajustar",
                    },
                    RibbonButton {
                        icon: i::GRID_FOUR,
                        label: "Ajuste · 1 mm",
                    },
                ],
            },
            EDITION,
        ]
    }
}

pub(crate) fn panels(tab: Tab) -> &'static [Panel] {
    match tab {
        Tab::Punto => &[
            Panel {
                title: "Operación",
                buttons: &[
                    RibbonButton {
                        icon: i::GAUGE,
                        label: "Punto",
                    },
                    RibbonButton {
                        icon: i::DROP,
                        label: "Fluido",
                    },
                    RibbonButton {
                        icon: i::ARROW_CLOCKWISE,
                        label: "Recalcular",
                    },
                    RibbonButton {
                        icon: i::ARROW_COUNTER_CLOCKWISE,
                        label: "Reseleccionar",
                    },
                ],
            },
            Panel {
                title: "Análisis",
                buttons: &[
                    RibbonButton {
                        icon: i::CHART_LINE,
                        label: "Curvas",
                    },
                    RibbonButton {
                        icon: i::WARNING,
                        label: "Diagnósticos",
                    },
                    RibbonButton {
                        icon: i::LIST_BULLETS,
                        label: "Resumen",
                    },
                    RibbonButton {
                        icon: i::FILE_TEXT,
                        label: "Informe",
                    },
                ],
            },
        ],
        Tab::Meridiano => &[
            Panel {
                title: "Vista del croquis",
                buttons: &[
                    RibbonButton {
                        icon: i::CORNERS_OUT,
                        label: "Ajustar",
                    },
                    RibbonButton {
                        icon: i::GRID_FOUR,
                        label: "Rejilla",
                    },
                ],
            },
            Panel {
                title: "Meridiano",
                buttons: &[
                    RibbonButton {
                        icon: i::CUBE,
                        label: "Aplicar y ver 3D",
                    },
                    RibbonButton {
                        icon: i::ARROW_RIGHT,
                        label: "Aplicar e ir a álabes",
                    },
                    RibbonButton {
                        icon: i::X,
                        label: "Cancelar croquis",
                    },
                ],
            },
        ],
        Tab::Rodete => &[
            Panel {
                title: "Meridiano y Cotas",
                buttons: &[
                    RibbonButton {
                        icon: i::PENCIL,
                        label: "Editar meridiano",
                    },
                    RibbonButton {
                        icon: i::CIRCLE,
                        label: "Diámetros",
                    },
                    RibbonButton {
                        icon: i::DROP,
                        label: "Aspiración",
                    },
                    RibbonButton {
                        icon: i::WAVE_SINE,
                        label: "Álabes",
                    },
                ],
            },
            Panel {
                title: "Álabe",
                buttons: &[
                    RibbonButton {
                        icon: i::SLIDERS_HORIZONTAL,
                        label: "Propiedades",
                    },
                    RibbonButton {
                        icon: i::COMPASS,
                        label: "Líneas medias",
                    },
                    RibbonButton {
                        icon: i::BEZIER_CURVE,
                        label: "Perfiles",
                    },
                    RibbonButton {
                        icon: i::GAUGE,
                        label: "Flujo 2D",
                    },
                ],
            },
            Panel {
                title: "Sólido y CAD",
                buttons: &[
                    RibbonButton {
                        icon: i::CUBE,
                        label: "Material",
                    },
                    RibbonButton {
                        icon: i::EXPORT,
                        label: "Exportar STEP…",
                    },
                ],
            },
        ],
        Tab::Voluta => &[Panel {
            title: "Voluta",
            buttons: &[
                RibbonButton {
                    icon: i::CIRCLE,
                    label: "Sección",
                },
                RibbonButton {
                    icon: i::ARROW_BEND_UP_RIGHT,
                    label: "Lengua",
                },
                RibbonButton {
                    icon: i::ARROW_RIGHT,
                    label: "Salida",
                },
            ],
        }],
        Tab::Mecanica | Tab::Eje => &[Panel {
            title: "Mecánica",
            buttons: &[
                RibbonButton {
                    icon: i::RULER,
                    label: "Eje",
                },
                RibbonButton {
                    icon: i::CIRCLE,
                    label: "Cojinetes",
                },
                RibbonButton {
                    icon: i::DROP,
                    label: "Sellos",
                },
            ],
        }],
        Tab::Cojinetes => &[Panel {
            title: "Cojinetes",
            buttons: &[
                RibbonButton {
                    icon: i::CIRCLE,
                    label: "Radial",
                },
                RibbonButton {
                    icon: i::ARROW_RIGHT,
                    label: "Axial",
                },
            ],
        }],
        Tab::Sellos => &[Panel {
            title: "Sellos",
            buttons: &[
                RibbonButton {
                    icon: i::DROP,
                    label: "Anillo",
                },
                RibbonButton {
                    icon: i::CIRCLE,
                    label: "Tapa",
                },
            ],
        }],
        Tab::Perdidas => &[Panel {
            title: "Pérdidas",
            buttons: &[
                RibbonButton {
                    icon: i::WAVE_SINE,
                    label: "Fricción",
                },
                RibbonButton {
                    icon: i::ARROW_RIGHT,
                    label: "Choque",
                },
            ],
        }],
        Tab::Curvas => &[Panel {
            title: "Curvas",
            buttons: &[
                RibbonButton {
                    icon: i::CHART_LINE,
                    label: "H(Q)",
                },
                RibbonButton {
                    icon: i::CHART_LINE,
                    label: "η(Q)",
                },
                RibbonButton {
                    icon: i::CHART_LINE,
                    label: "NPSHr(Q)",
                },
            ],
        }],
        Tab::Dominio => &[Panel {
            title: "Dominio",
            buttons: &[
                RibbonButton {
                    icon: i::ARROW_RIGHT,
                    label: "Entrada",
                },
                RibbonButton {
                    icon: i::ARROW_LEFT,
                    label: "Salida",
                },
                RibbonButton {
                    icon: i::SQUARE,
                    label: "Paredes",
                },
            ],
        }],
        Tab::Malla => &[Panel {
            title: "Malla",
            buttons: &[
                RibbonButton {
                    icon: i::GRID_FOUR,
                    label: "Semilla",
                },
                RibbonButton {
                    icon: i::CUBE,
                    label: "Generar",
                },
                RibbonButton {
                    icon: i::WARNING,
                    label: "Calidad",
                },
            ],
        }],
        Tab::Caso => &[Panel {
            title: "Caso OpenFOAM",
            buttons: &[
                RibbonButton {
                    icon: i::FILE_TEXT,
                    label: "blockMesh",
                },
                RibbonButton {
                    icon: i::FILE_TEXT,
                    label: "snappy",
                },
                RibbonButton {
                    icon: i::FLOPPY_DISK,
                    label: "Exportar",
                },
            ],
        }],
        Tab::Fronteras => &[Panel {
            title: "Fronteras",
            buttons: &[
                RibbonButton {
                    icon: i::ARROW_RIGHT,
                    label: "Caudal",
                },
                RibbonButton {
                    icon: i::GAUGE,
                    label: "Presión",
                },
                RibbonButton {
                    icon: i::SQUARE,
                    label: "Pared",
                },
            ],
        }],
        Tab::Ejecucion => &[Panel {
            title: "Solver",
            buttons: &[
                RibbonButton {
                    icon: i::PLAY,
                    label: "Lanzar",
                },
                RibbonButton {
                    icon: i::STOP,
                    label: "Parar",
                },
            ],
        }],
        Tab::Resultados => &[Panel {
            title: "Resultados",
            buttons: &[
                RibbonButton {
                    icon: i::CHART_LINE,
                    label: "Curvas",
                },
                RibbonButton {
                    icon: i::CHART_LINE,
                    label: "Campos",
                },
                RibbonButton {
                    icon: i::BEZIER_CURVE,
                    label: "Geometría 2D",
                },
                RibbonButton {
                    icon: i::FILE_TEXT,
                    label: "Informe",
                },
                RibbonButton {
                    icon: i::WARNING,
                    label: "Diagnósticos",
                },
                RibbonButton {
                    icon: i::LIST_CHECKS,
                    label: "Resumen",
                },
            ],
        }],
        Tab::Campos => &[Panel {
            title: "Campos",
            buttons: &[
                RibbonButton {
                    icon: i::GAUGE,
                    label: "Presión",
                },
                RibbonButton {
                    icon: i::ARROW_RIGHT,
                    label: "Velocidad",
                },
            ],
        }],
        Tab::Informe => &[Panel {
            title: "Informe",
            buttons: &[
                RibbonButton {
                    icon: i::FILE_TEXT,
                    label: "Vista previa",
                },
                RibbonButton {
                    icon: i::EXPORT,
                    label: "Exportar JSON…",
                },
            ],
        }],
    }
}
