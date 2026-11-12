//! Lo que elige el usuario. En E1 solo la tipografía; el resto (tema, tamaño,
//! iconos) y el archivo `config.json` llegan en las tareas siguientes.

use eframe::egui;

/// Familia tipográfica de la interfaz.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Typeface {
    #[default]
    Plex,
    Inter,
    SourceSans,
}

impl Typeface {
    pub(crate) const ALL: [Typeface; 3] = [Typeface::Plex, Typeface::Inter, Typeface::SourceSans];

    pub(crate) fn key(self) -> &'static str {
        match self {
            Typeface::Plex => "plex",
            Typeface::Inter => "inter",
            Typeface::SourceSans => "source",
        }
    }

    pub(crate) fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.key() == key)
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Typeface::Plex => "IBM Plex Sans",
            Typeface::Inter => "Inter",
            Typeface::SourceSans => "Source Sans 3",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Settings {
    pub typeface: Typeface,
}

impl Settings {
    /// Aplica las variables de entorno (hoy solo `HMF_FONT`, para capturas).
    /// Un valor desconocido avisa por `stderr` y deja el que había.
    pub(crate) fn with_env(mut self, env: &dyn Fn(&str) -> Option<String>) -> Self {
        if let Some(value) = env("HMF_FONT") {
            match Typeface::from_key(&value) {
                Some(typeface) => self.typeface = typeface,
                None => eprintln!(
                    "HMF_FONT: no entiendo `{value}`; uso {}",
                    self.typeface.label()
                ),
            }
        }
        self
    }

    pub(crate) fn apply(&self, ctx: &egui::Context) {
        crate::fonts::install(ctx, self.typeface);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typeface_keys_round_trip() {
        for t in Typeface::ALL {
            assert_eq!(Typeface::from_key(t.key()), Some(t));
        }
        assert_eq!(Typeface::from_key("comic"), None);
    }

    #[test]
    fn env_picks_the_typeface() {
        let inter = Settings::default().with_env(&|k| (k == "HMF_FONT").then(|| "inter".into()));
        assert_eq!(inter.typeface, Typeface::Inter);
        let unknown = Settings::default().with_env(&|k| (k == "HMF_FONT").then(|| "comic".into()));
        assert_eq!(unknown.typeface, Typeface::Plex);
        let none = Settings::default().with_env(&|_| None);
        assert_eq!(none, Settings::default());
    }
}
