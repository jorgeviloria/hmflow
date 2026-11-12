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

/// Tamaño de la letra: «Grande» sube el cuerpo de 14 a 15,5 px.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum TextSize {
    #[default]
    Normal,
    Large,
}

impl TextSize {
    #[allow(dead_code)] // lo recorre el modal de Configuración (Tarea 8)
    pub(crate) const ALL: [TextSize; 2] = [TextSize::Normal, TextSize::Large];

    pub(crate) fn key(self) -> &'static str {
        match self {
            TextSize::Normal => "normal",
            TextSize::Large => "large",
        }
    }

    pub(crate) fn from_key(key: &str) -> Option<Self> {
        [TextSize::Normal, TextSize::Large]
            .into_iter()
            .find(|t| t.key() == key)
    }

    #[allow(dead_code)] // lo muestra el modal de Configuración (Tarea 8)
    pub(crate) fn label(self) -> &'static str {
        match self {
            TextSize::Normal => "Normal",
            TextSize::Large => "Grande",
        }
    }

    /// Tamaño del cuerpo en px.
    pub(crate) fn body(self) -> f32 {
        match self {
            TextSize::Normal => 14.0,
            TextSize::Large => 15.5,
        }
    }
}

/// Botones de la barra superior: con texto o solo el icono.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ToolbarStyle {
    #[default]
    IconsAndText,
    IconsOnly,
}

impl ToolbarStyle {
    pub(crate) fn key(self) -> &'static str {
        match self {
            ToolbarStyle::IconsAndText => "icons_and_text",
            ToolbarStyle::IconsOnly => "icons_only",
        }
    }

    pub(crate) fn from_key(key: &str) -> Option<Self> {
        [ToolbarStyle::IconsAndText, ToolbarStyle::IconsOnly]
            .into_iter()
            .find(|style| style.key() == key)
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            ToolbarStyle::IconsAndText => "Iconos con texto",
            ToolbarStyle::IconsOnly => "Solo iconos",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Settings {
    pub typeface: Typeface,
    pub text_size: TextSize,
    pub toolbar: ToolbarStyle,
}

impl Settings {
    /// Aplica las variables de entorno (`HMF_FONT`, `HMF_TEXT`, `HMF_ICONS`, para capturas).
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
        if let Some(value) = env("HMF_TEXT") {
            match TextSize::from_key(&value) {
                Some(size) => self.text_size = size,
                None => eprintln!(
                    "HMF_TEXT: no entiendo `{value}`; uso {}",
                    self.text_size.label()
                ),
            }
        }
        if let Some(value) = env("HMF_ICONS") {
            match ToolbarStyle::from_key(&value) {
                Some(style) => self.toolbar = style,
                None => eprintln!(
                    "HMF_ICONS: no entiendo `{value}`; uso {}",
                    self.toolbar.label()
                ),
            }
        }
        self
    }

    pub(crate) fn apply(&self, ctx: &egui::Context) {
        crate::fonts::install(ctx, self.typeface);
        crate::theme::install(ctx, self.text_size);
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

    #[test]
    fn env_picks_the_text_size() {
        let large = Settings::default().with_env(&|k| (k == "HMF_TEXT").then(|| "large".into()));
        assert_eq!(large.text_size, TextSize::Large);
        let unknown = Settings::default().with_env(&|k| (k == "HMF_TEXT").then(|| "huge".into()));
        assert_eq!(unknown.text_size, TextSize::Normal);
        assert_eq!(TextSize::Normal.body(), 14.0);
        assert_eq!(TextSize::Large.body(), 15.5);
    }

    #[test]
    fn env_picks_the_toolbar_style() {
        let only =
            Settings::default().with_env(&|k| (k == "HMF_ICONS").then(|| "icons_only".into()));
        assert_eq!(only.toolbar, ToolbarStyle::IconsOnly);
        let unknown = Settings::default().with_env(&|k| (k == "HMF_ICONS").then(|| "big".into()));
        assert_eq!(unknown.toolbar, ToolbarStyle::IconsAndText);
    }
}
