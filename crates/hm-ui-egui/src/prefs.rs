//! Preferencias persistentes de la ventana.
//!
//! Se guardan fuera del proyecto, en la carpeta de configuración del
//! usuario. El `.hmf` no cambia.

use std::path::PathBuf;

use eframe::egui;
use serde::{Deserialize, Serialize};

/// Lo que la ventana recuerda entre sesiones.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Prefs {
    /// `system`, `light` o `dark`.
    pub theme: String,
    /// `SI` o `US`; las cajas aceptan cualquier unidad, esto solo cambia
    /// la referencia que muestra la interfaz.
    pub units: String,
    pub show_browser: bool,
    pub show_inspector: bool,
    /// Pestaña activa (`punto`, `meridiano`…).
    pub tab: String,
    /// Tamaño de la ventana en puntos.
    pub window: Option<[f32; 2]>,
    /// Si cada paso muestra sus detalles en el árbol.
    pub details: [bool; 6],
    /// Últimos proyectos abiertos o guardados, el más reciente primero.
    #[serde(default)]
    pub recent: Vec<String>,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: "system".to_string(),
            units: "SI".to_string(),
            show_browser: true,
            show_inspector: true,
            tab: "punto".to_string(),
            window: None,
            details: [true; 6],
            recent: Vec::new(),
        }
    }
}

impl Prefs {
    /// Carga las preferencias; si no hay archivo o está roto, usa las de
    /// defecto. Nunca impide abrir la ventana.
    pub(crate) fn load() -> Self {
        let Some(path) = Self::path() else {
            return Self::default();
        };
        let Ok(text) = std::fs::read_to_string(&path) else {
            return Self::default();
        };
        serde_json::from_str(&text).unwrap_or_default()
    }

    /// Guarda las preferencias. Un fallo no interrumpe la aplicación.
    pub(crate) fn save(&self) {
        let Some(path) = Self::path() else {
            return;
        };
        if let Some(parent) = path.parent()
            && let Err(error) = std::fs::create_dir_all(parent)
        {
            eprintln!("prefs: no se pudo crear {}: {error}", parent.display());
            return;
        }
        let Ok(text) = serde_json::to_string_pretty(self) else {
            return;
        };
        if let Err(error) = std::fs::write(&path, text) {
            eprintln!("prefs: no se pudo escribir {}: {error}", path.display());
        }
    }

    pub(crate) fn apply_theme(&self, ctx: &egui::Context) {
        ctx.set_theme(theme_from_name(&self.theme));
    }

    fn path() -> Option<PathBuf> {
        if let Some(path) = std::env::var_os("HMF_PREFS") {
            return Some(PathBuf::from(path));
        }
        config_dir().map(|dir| dir.join("prefs.json"))
    }

    /// Recuerda un proyecto, sin duplicados y con un máximo de ocho.
    pub(crate) fn remember_recent(&mut self, path: &std::path::Path) {
        let text = path.to_string_lossy().to_string();
        self.recent.retain(|item| item != &text);
        self.recent.insert(0, text);
        self.recent.truncate(8);
    }
}

/// Dónde se guarda el autoguardado de recuperación.
pub(crate) fn recovery_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("HMF_RECOVERY") {
        return Some(PathBuf::from(path));
    }
    config_dir().map(|dir| dir.join("recovery.hmf"))
}

/// El tema activo, para guardarlo sin depender de que el usuario lo cambie
/// desde Ajustes.
pub(crate) fn theme_name(ctx: &egui::Context) -> &'static str {
    match ctx.options(|options| options.theme_preference) {
        egui::ThemePreference::System => "system",
        egui::ThemePreference::Light => "light",
        egui::ThemePreference::Dark => "dark",
    }
}

pub(crate) fn theme_from_name(name: &str) -> egui::ThemePreference {
    match name {
        "light" => egui::ThemePreference::Light,
        "dark" => egui::ThemePreference::Dark,
        _ => egui::ThemePreference::System,
    }
}

fn config_dir() -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|home| {
            PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("HidroMac Flow")
        })
    } else if cfg!(target_os = "windows") {
        std::env::var_os("APPDATA").map(|appdata| PathBuf::from(appdata).join("HidroMac Flow"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
            .map(|dir| dir.join("hidromac-flow"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_preferences_are_stable() {
        let prefs = Prefs::default();
        assert_eq!(prefs.theme, "system");
        assert_eq!(prefs.units, "SI");
        assert!(prefs.show_browser);
        assert!(prefs.details.iter().all(|visible| *visible));
        assert!(prefs.recent.is_empty());
    }

    #[test]
    fn themes_round_trip() {
        for name in ["system", "light", "dark"] {
            let preference = theme_from_name(name);
            let saved = match preference {
                egui::ThemePreference::System => "system",
                egui::ThemePreference::Light => "light",
                egui::ThemePreference::Dark => "dark",
            };
            assert_eq!(saved, name);
        }
    }

    #[test]
    fn a_broken_file_falls_back_to_default() {
        let prefs: Prefs = serde_json::from_str("{ no es json }").unwrap_or_default();
        assert_eq!(prefs, Prefs::default());
    }

    #[test]
    fn preferences_round_trip_through_json() {
        let prefs = Prefs {
            theme: "dark".into(),
            units: "US".into(),
            show_browser: false,
            show_inspector: false,
            tab: "meridiano".into(),
            window: Some([1200.0, 800.0]),
            details: [false, true, false, true, false, true],
            recent: vec!["/tmp/a.hmf".into(), "/tmp/b.hmf".into()],
        };
        let text = serde_json::to_string(&prefs).unwrap();
        let back: Prefs = serde_json::from_str(&text).unwrap();
        assert_eq!(prefs, back);
    }
}
