//! Construcción B-Rep, identidad semántica de caras y teselado con SolidCore.
//!
//! Todas las coordenadas están en el marco canónico del impulsor:
//! - eje del rodete en **Z**,
//! - origen en el eje y plano de entrada,
//! - unidades en **mm**.

pub mod impeller;
mod provenance;

use thiserror::Error;

/// Error al construir, teselar o exportar geometría CAD con SolidCore.
#[derive(Debug, Error)]
pub enum CadError {
    #[error("parámetro de entrada inválido: {0}")]
    InvalidInput(String),

    #[error("etapa «{stage}»: {message}")]
    Stage {
        stage: &'static str,
        message: String,
    },

    #[error("error de E/S: {0}")]
    Io(#[from] std::io::Error),
}

/// Parte geométrica de un álabe en el sólido B-Rep.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BladePart {
    Pressure,
    Suction,
    LeadingCap,
    TrailingCap,
    RootFillet,
}

impl BladePart {
    /// Nombre legible en español para el árbol y las inspecciones.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Pressure => "Presión",
            Self::Suction => "Succión",
            Self::LeadingCap => "Cierre de ataque",
            Self::TrailingCap => "Cierre de salida",
            Self::RootFillet => "Empalme de raíz",
        }
    }
}

/// Identidad semántica estable de una cara del impulsor, independiente del
/// índice topológico de cada revisión CAD.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FaceGroup {
    /// Cara de un álabe individual (índice base 1: `1..=blade_count`).
    Blade { index: u32, part: BladePart },
    /// Pared hidráulica interior del cubo.
    HubWall,
    /// Contorno exterior / trasero del cubo.
    HubOuter,
    /// Agujero del eje, cubo frontal y caras de entrada del cubo.
    HubInlet,
    /// Pared hidráulica interior de la corona (tapa delantera).
    ShroudWall,
    /// Contorno exterior de la corona.
    ShroudOuter,
    /// Labio o entrada de la corona.
    ShroudInlet,
    /// Superficie cilíndrica exterior de mecanizado en D₂.
    OutletRim,
    /// Cara cuya relación de origen resultó ambigua tras booleanas.
    Unidentified,
}

impl FaceGroup {
    /// Etiqueta estable legible para el árbol y la barra de estado.
    #[must_use]
    pub fn label(self) -> String {
        match self {
            Self::Blade { index, part } => format!("Álabe {index} → {}", part.label()),
            Self::HubWall => "Cubo → Pared hidráulica".to_string(),
            Self::HubOuter => "Cubo → Contorno exterior".to_string(),
            Self::HubInlet => "Cubo → Entrada y eje".to_string(),
            Self::ShroudWall => "Corona → Pared hidráulica".to_string(),
            Self::ShroudOuter => "Corona → Contorno exterior".to_string(),
            Self::ShroudInlet => "Corona → Entrada".to_string(),
            Self::OutletRim => "Material → Salida D₂".to_string(),
            Self::Unidentified => "Pendiente de identificar".to_string(),
        }
    }

    /// Si la cara pertenece a la corona (tapa delantera).
    #[must_use]
    pub const fn is_shroud(self) -> bool {
        matches!(
            self,
            Self::ShroudWall | Self::ShroudOuter | Self::ShroudInlet
        )
    }

    /// Si la cara pertenece al cubo (tapa trasera).
    #[must_use]
    pub const fn is_hub(self) -> bool {
        matches!(self, Self::HubWall | Self::HubOuter | Self::HubInlet)
    }

    /// Índice del álabe (base 1) si la cara pertenece a un álabe.
    #[must_use]
    pub const fn blade_index(self) -> Option<u32> {
        match self {
            Self::Blade { index, .. } => Some(index),
            _ => None,
        }
    }
}

/// Calidad visual del teselado de pantalla (no altera la geometría CAD).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DisplayQuality {
    Coarse,
    #[default]
    Normal,
    Fine,
}

impl DisplayQuality {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Coarse => "Baja",
            Self::Normal => "Normal",
            Self::Fine => "Alta",
        }
    }
}
