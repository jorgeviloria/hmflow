//! Lo que elige el usuario (tema, tipografía, tamaño de letra, iconos) y el
//! `config.json` donde cada usuario lo guarda entre sesiones.

use std::path::{Path, PathBuf};

use eframe::egui;
use serde_json::{Map, Value};

use crate::unit_field::Magnitude;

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

/// La unidad con la que arranca cada caja vacía, por magnitud. Es el símbolo de
/// la lista de `Magnitude::units` (`"m3/h"`). Nunca reescribe un campo que ya
/// tiene valor: ese conserva la suya.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UnitPrefs {
    pub flow: &'static str,
    pub head: &'static str,
    pub speed: &'static str,
    pub length: &'static str,
    pub fine_length: &'static str,
    pub pressure: &'static str,
    pub column: &'static str,
    pub area: &'static str,
    pub angle: &'static str,
}

/// Las magnitudes con unidad preferida, con su clave en `config.json`.
pub(crate) const UNIT_KEYS: [(&str, Magnitude); 9] = [
    ("flow", Magnitude::Flow),
    ("head", Magnitude::Head),
    ("speed", Magnitude::Speed),
    ("length", Magnitude::Length),
    ("fine_length", Magnitude::FineLength),
    ("pressure", Magnitude::Pressure),
    ("column", Magnitude::Column),
    ("area", Magnitude::Area),
    ("angle", Magnitude::Angle),
];

impl Default for UnitPrefs {
    /// La de fábrica: la primera unidad de cada lista.
    fn default() -> Self {
        let first = |magnitude: Magnitude| magnitude.units()[0].symbol;
        Self {
            flow: first(Magnitude::Flow),
            head: first(Magnitude::Head),
            speed: first(Magnitude::Speed),
            length: first(Magnitude::Length),
            fine_length: first(Magnitude::FineLength),
            pressure: first(Magnitude::Pressure),
            column: first(Magnitude::Column),
            area: first(Magnitude::Area),
            angle: first(Magnitude::Angle),
        }
    }
}

impl UnitPrefs {
    pub(crate) fn get(&self, magnitude: Magnitude) -> Option<&'static str> {
        Some(match magnitude {
            Magnitude::Flow => self.flow,
            Magnitude::Head => self.head,
            Magnitude::Speed => self.speed,
            Magnitude::Length => self.length,
            Magnitude::FineLength => self.fine_length,
            Magnitude::Pressure => self.pressure,
            Magnitude::Column => self.column,
            Magnitude::Area => self.area,
            Magnitude::Angle => self.angle,
            Magnitude::AngleBare
            | Magnitude::Temperature
            | Magnitude::Fraction
            | Magnitude::Count => return None,
        })
    }

    pub(crate) fn set(&mut self, magnitude: Magnitude, symbol: &'static str) {
        match magnitude {
            Magnitude::Flow => self.flow = symbol,
            Magnitude::Head => self.head = symbol,
            Magnitude::Speed => self.speed = symbol,
            Magnitude::Length => self.length = symbol,
            Magnitude::FineLength => self.fine_length = symbol,
            Magnitude::Pressure => self.pressure = symbol,
            Magnitude::Column => self.column = symbol,
            Magnitude::Area => self.area = symbol,
            Magnitude::Angle => self.angle = symbol,
            Magnitude::AngleBare
            | Magnitude::Temperature
            | Magnitude::Fraction
            | Magnitude::Count => {}
        }
    }

    fn id() -> egui::Id {
        egui::Id::NULL.with("unit_prefs")
    }

    /// Las deja en el contexto para que los campos las lean sin cablearlas por
    /// cada pantalla.
    pub(crate) fn publish(&self, ctx: &egui::Context) {
        ctx.data_mut(|data| data.insert_temp(Self::id(), self.clone()));
    }

    /// Las publicadas, o las de fábrica si nadie las publicó.
    pub(crate) fn current(ctx: &egui::Context) -> Self {
        ctx.data(|data| data.get_temp(Self::id()))
            .unwrap_or_default()
    }
}

/// La unidad preferida de una magnitud; `None` si no tiene selector.
pub(crate) fn preferred(magnitude: Magnitude, prefs: &UnitPrefs) -> Option<&'static str> {
    prefs.get(magnitude)
}

#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Settings {
    pub theme: egui::ThemePreference,
    pub typeface: Typeface,
    pub text_size: TextSize,
    pub toolbar: ToolbarStyle,
    pub units: UnitPrefs,
}

fn theme_key(theme: egui::ThemePreference) -> &'static str {
    match theme {
        egui::ThemePreference::System => "system",
        egui::ThemePreference::Light => "light",
        egui::ThemePreference::Dark => "dark",
    }
}

fn theme_from_key(key: &str) -> Option<egui::ThemePreference> {
    [
        egui::ThemePreference::System,
        egui::ThemePreference::Light,
        egui::ThemePreference::Dark,
    ]
    .into_iter()
    .find(|theme| theme_key(*theme) == key)
}

/// Lee un campo de texto del objeto: `None` si falta; si está pero no se
/// entiende, deja un aviso con el nombre del campo y también `None`.
fn field<T>(
    object: &Map<String, Value>,
    name: &str,
    parse: impl Fn(&str) -> Option<T>,
    warnings: &mut Vec<String>,
) -> Option<T> {
    let value = object.get(name)?;
    let parsed = value.as_str().and_then(parse);
    if parsed.is_none() {
        warnings.push(format!(
            "config.json: no entiendo `{name}` ({value}); uso el de fábrica"
        ));
    }
    parsed
}

impl Settings {
    /// Lee el JSON campo a campo: lo que no se entiende queda de fábrica y
    /// deja un aviso. `version` no se mira y las claves desconocidas se ignoran.
    pub(crate) fn from_json(text: &str) -> (Settings, Vec<String>) {
        let mut warnings = Vec::new();
        let object = match serde_json::from_str::<Value>(text) {
            Ok(Value::Object(object)) => object,
            Ok(_) => {
                warnings.push("config.json: no es un objeto JSON; uso la de fábrica".into());
                return (Settings::default(), warnings);
            }
            Err(error) => {
                warnings.push(format!(
                    "config.json: no se puede leer ({error}); uso la de fábrica"
                ));
                return (Settings::default(), warnings);
            }
        };
        let mut settings = Settings::default();
        if let Some(theme) = field(&object, "theme", theme_from_key, &mut warnings) {
            settings.theme = theme;
        }
        if let Some(typeface) = field(&object, "typeface", Typeface::from_key, &mut warnings) {
            settings.typeface = typeface;
        }
        if let Some(size) = field(&object, "text_size", TextSize::from_key, &mut warnings) {
            settings.text_size = size;
        }
        if let Some(style) = field(&object, "toolbar", ToolbarStyle::from_key, &mut warnings) {
            settings.toolbar = style;
        }
        match object.get("units") {
            None => {}
            Some(Value::Object(units)) => {
                for (key, magnitude) in UNIT_KEYS {
                    let known = |text: &str| {
                        magnitude
                            .units()
                            .iter()
                            .find(|unit| unit.symbol == text)
                            .map(|unit| unit.symbol)
                    };
                    if let Some(symbol) = field(units, key, known, &mut warnings) {
                        settings.units.set(magnitude, symbol);
                    }
                }
            }
            Some(other) => warnings.push(format!(
                "config.json: no entiendo `units` ({other}); uso las de fábrica"
            )),
        }
        (settings, warnings)
    }

    pub(crate) fn to_json(&self) -> String {
        let value = serde_json::json!({
            "version": 1,
            "theme": theme_key(self.theme),
            "typeface": self.typeface.key(),
            "text_size": self.text_size.key(),
            "toolbar": self.toolbar.key(),
            "units": UNIT_KEYS.map(|(key, magnitude)| (key, self.units.get(magnitude)))
                .into_iter()
                .map(|(key, symbol)| (key.to_string(), Value::from(symbol)))
                .collect::<Map<String, Value>>(),
        });
        serde_json::to_string_pretty(&value).unwrap_or_default() + "\n"
    }

    /// Aplica las variables de entorno (`HMF_THEME`, `HMF_FONT`, `HMF_TEXT`,
    /// `HMF_ICONS`, para capturas). Un valor desconocido avisa por `stderr` y
    /// deja el que había.
    pub(crate) fn with_env(mut self, env: &dyn Fn(&str) -> Option<String>) -> Self {
        if let Some(value) = env("HMF_THEME") {
            match crate::theme::theme_from_env(Some(&value)) {
                Some(theme) => self.theme = theme,
                None => eprintln!(
                    "HMF_THEME: no entiendo `{value}`; uso {}",
                    theme_key(self.theme)
                ),
            }
        }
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
        ctx.set_theme(self.theme);
        self.units.publish(ctx);
    }
}

/// Dónde vive `config.json`: `HMF_CONFIG` si está; si no, la carpeta de
/// configuración del usuario según el sistema.
pub(crate) fn config_path(
    os: egui::os::OperatingSystem,
    env: &dyn Fn(&str) -> Option<String>,
) -> Option<PathBuf> {
    use egui::os::OperatingSystem as Os;
    let set = |name: &str| env(name).filter(|value| !value.is_empty());
    if let Some(path) = set("HMF_CONFIG") {
        return Some(PathBuf::from(path));
    }
    let folder = match os {
        Os::Mac => PathBuf::from(set("HOME")?)
            .join("Library")
            .join("Application Support"),
        Os::Windows => PathBuf::from(set("APPDATA")?),
        _ => match set("XDG_CONFIG_HOME").map(PathBuf::from) {
            Some(xdg) if xdg.is_absolute() => xdg,
            _ => PathBuf::from(set("HOME")?).join(".config"),
        },
    };
    Some(folder.join("hmflow").join("config.json"))
}

/// Sin archivo, la de fábrica y en silencio; ilegible o con campos que no se
/// entienden, lo que se pueda leer y los avisos a `stderr`. Nunca escribe.
pub(crate) fn load(path: &Path) -> Settings {
    match std::fs::read_to_string(path) {
        Ok(text) => {
            let (settings, warnings) = Settings::from_json(&text);
            for warning in warnings {
                eprintln!("{}: {warning}", path.display());
            }
            settings
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Settings::default(),
        Err(error) => {
            eprintln!(
                "{}: no se puede leer ({error}); uso la de fábrica",
                path.display()
            );
            Settings::default()
        }
    }
}

/// Crea la carpeta, escribe en un temporal al lado y renombra.
pub(crate) fn save(path: &Path, settings: &Settings) -> Result<(), String> {
    let fail = |what: &str, error: std::io::Error| format!("{what} {}: {error}", path.display());
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|e| fail("no se pudo crear la carpeta de", e))?;
    }
    let mut temp = path.as_os_str().to_owned();
    temp.push(".tmp");
    let temp = PathBuf::from(temp);
    std::fs::write(&temp, settings.to_json()).map_err(|e| fail("no se pudo escribir", e))?;
    std::fs::rename(&temp, path).map_err(|e| {
        let _ = std::fs::remove_file(&temp);
        fail("no se pudo guardar", e)
    })
}

/// Configuración de arranque y dónde guardarla. Con `HMF_SCREENSHOT` y sin
/// `HMF_CONFIG`: la de fábrica más el entorno, sin ruta (ni lee ni escribe).
pub(crate) fn startup(
    os: egui::os::OperatingSystem,
    env: &dyn Fn(&str) -> Option<String>,
) -> (Settings, Option<PathBuf>) {
    if env("HMF_SCREENSHOT").is_some() && env("HMF_CONFIG").is_none() {
        return (Settings::default().with_env(env), None);
    }
    let path = config_path(os, env);
    let stored = path.as_deref().map(load).unwrap_or_default();
    (stored.with_env(env), path)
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

    use egui::ThemePreference as Theme;
    use egui::os::OperatingSystem as Os;

    fn env_of(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> + use<> {
        let pairs: Vec<(String, String)> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect();
        move |key| pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
    }

    /// Carpeta nueva y vacía para una prueba.
    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("hmflow-settings-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn factory_settings() {
        let s = Settings::default();
        assert_eq!(
            (s.theme, s.typeface, s.text_size, s.toolbar),
            (
                Theme::System,
                Typeface::Plex,
                TextSize::Normal,
                ToolbarStyle::IconsAndText
            )
        );
    }

    #[test]
    fn json_round_trips_every_combination() {
        for theme in [Theme::System, Theme::Light, Theme::Dark] {
            for typeface in Typeface::ALL {
                for text_size in TextSize::ALL {
                    for toolbar in [ToolbarStyle::IconsAndText, ToolbarStyle::IconsOnly] {
                        let s = Settings {
                            theme,
                            typeface,
                            text_size,
                            toolbar,
                            units: UnitPrefs::default(),
                        };
                        assert_eq!(Settings::from_json(&s.to_json()), (s, vec![]));
                    }
                }
            }
        }
    }

    #[test]
    fn unknown_values_fall_back_field_by_field() {
        let (s, warnings) = Settings::from_json(
            r#"{"version":1,"typeface":"comic","text_size":"large","extra":true}"#,
        );
        assert_eq!(s.typeface, Typeface::Plex);
        assert_eq!(s.text_size, TextSize::Large);
        assert_eq!(s.theme, Theme::System);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("typeface"));
    }

    #[test]
    fn broken_json_gives_factory_and_one_warning() {
        for text in ["", "{", "[1,2]", "null"] {
            let (s, warnings) = Settings::from_json(text);
            assert_eq!(s, Settings::default(), "{text:?}");
            assert_eq!(warnings.len(), 1, "{text:?}");
        }
    }

    #[test]
    fn a_later_version_is_read_field_by_field() {
        let (s, warnings) = Settings::from_json(r#"{"version":99,"theme":"dark"}"#);
        assert_eq!(s.theme, Theme::Dark);
        assert!(warnings.is_empty());
    }

    #[test]
    fn config_path_per_system() {
        let p = |os, pairs: &[(&str, &str)]| config_path(os, &env_of(pairs));
        assert_eq!(
            p(Os::Mac, &[("HOME", "/Users/ana")]),
            Some(PathBuf::from(
                "/Users/ana/Library/Application Support/hmflow/config.json"
            ))
        );
        assert_eq!(
            p(
                Os::Windows,
                &[("APPDATA", "C:\\Users\\ana\\AppData\\Roaming")]
            ),
            Some(
                PathBuf::from("C:\\Users\\ana\\AppData\\Roaming")
                    .join("hmflow")
                    .join("config.json")
            )
        );
        assert_eq!(
            p(Os::Nix, &[("XDG_CONFIG_HOME", "/x")]),
            Some(PathBuf::from("/x/hmflow/config.json"))
        );
        assert_eq!(
            p(Os::Nix, &[("HOME", "/home/ana")]),
            Some(PathBuf::from("/home/ana/.config/hmflow/config.json"))
        );
        assert_eq!(
            p(
                Os::Nix,
                &[("XDG_CONFIG_HOME", "rel"), ("HOME", "/home/ana")]
            ),
            Some(PathBuf::from("/home/ana/.config/hmflow/config.json"))
        );
        assert_eq!(p(Os::Nix, &[]), None);
        assert_eq!(p(Os::Mac, &[]), None);
        for os in [Os::Mac, Os::Windows, Os::Nix] {
            assert_eq!(
                p(os, &[("HMF_CONFIG", "/tmp/a.json"), ("HOME", "/h")]),
                Some(PathBuf::from("/tmp/a.json"))
            );
        }
    }

    #[test]
    fn save_then_load() {
        let dir = scratch("save-load");
        let path = dir.join("a").join("b").join("config.json");
        let s = Settings {
            theme: Theme::Dark,
            typeface: Typeface::Inter,
            text_size: TextSize::Large,
            toolbar: ToolbarStyle::IconsOnly,
            units: non_factory_units(),
        };
        save(&path, &s).unwrap();
        assert_eq!(load(&path), s);
        assert!(!path.with_extension("json.tmp").exists());
    }

    #[test]
    fn load_without_file_is_factory() {
        let dir = scratch("no-file");
        assert_eq!(load(&dir.join("config.json")), Settings::default());
    }

    #[test]
    fn load_of_a_broken_file_does_not_touch_it() {
        let dir = scratch("broken");
        let path = dir.join("config.json");
        std::fs::write(&path, "{").unwrap();
        assert_eq!(load(&path), Settings::default());
        assert_eq!(std::fs::read(&path).unwrap(), b"{");
    }

    #[test]
    fn save_reports_why_it_failed() {
        let dir = scratch("save-fails");
        let file = dir.join("file");
        std::fs::write(&file, "x").unwrap();
        let error = save(&file.join("config.json"), &Settings::default()).unwrap_err();
        assert!(!error.is_empty());
    }

    #[test]
    fn capture_ignores_and_never_writes_the_user_file() {
        let dir = scratch("capture");
        let path = dir.join("Library/Application Support/hmflow/config.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, r#"{"theme":"dark"}"#).unwrap();
        let home = dir.to_string_lossy().into_owned();
        let env = env_of(&[("HOME", &home), ("HMF_SCREENSHOT", "x.ppm")]);
        let (s, config) = startup(Os::Mac, &env);
        assert_eq!(s.theme, Theme::System);
        assert_eq!(config, None);
    }

    #[test]
    fn capture_with_hmf_config_reads_that_file() {
        let dir = scratch("capture-config");
        let path = dir.join("c.json");
        std::fs::write(&path, r#"{"theme":"dark"}"#).unwrap();
        let file = path.to_string_lossy().into_owned();
        let env = env_of(&[("HMF_CONFIG", &file), ("HMF_SCREENSHOT", "x.ppm")]);
        let (s, config) = startup(Os::Mac, &env);
        assert_eq!(s.theme, Theme::Dark);
        assert_eq!(config, Some(path));
    }

    #[test]
    fn env_overrides_the_stored_values() {
        let dir = scratch("env");
        let path = dir.join("c.json");
        std::fs::write(&path, r#"{"theme":"dark","typeface":"inter"}"#).unwrap();
        let file = path.to_string_lossy().into_owned();
        let env = env_of(&[
            ("HMF_CONFIG", &file),
            ("HMF_THEME", "light"),
            ("HMF_FONT", "source"),
            ("HMF_TEXT", "large"),
            ("HMF_ICONS", "icons_only"),
        ]);
        let (s, _) = startup(Os::Nix, &env);
        assert_eq!(
            s,
            Settings {
                theme: Theme::Light,
                typeface: Typeface::SourceSans,
                text_size: TextSize::Large,
                toolbar: ToolbarStyle::IconsOnly,
                ..Settings::default()
            }
        );
    }

    fn non_factory_units() -> UnitPrefs {
        UnitPrefs {
            flow: "gpm",
            head: "ft",
            speed: "1/s",
            length: "in",
            fine_length: "in",
            pressure: "psi",
            column: "ft",
            area: "cm2",
            angle: "rad",
        }
    }

    #[test]
    fn units_save_then_load() {
        let settings = Settings {
            units: non_factory_units(),
            ..Settings::default()
        };
        let (back, warnings) = Settings::from_json(&settings.to_json());
        assert_eq!(back, settings);
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    #[test]
    fn unknown_unit_in_the_file_falls_back_to_factory() {
        let (s, warnings) = Settings::from_json(
            r#"{"theme":"dark","units":{"flow":"furlong","head":"ft","angle":"deg"}}"#,
        );
        assert_eq!(s.theme, Theme::Dark);
        assert_eq!(s.units.flow, "m3/h");
        assert_eq!(s.units.head, "ft");
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("flow"), "{warnings:?}");
        // Un símbolo válido pero de otra magnitud tampoco vale.
        let (s, warnings) = Settings::from_json(r#"{"units":{"flow":"mm"}}"#);
        assert_eq!(s.units.flow, "m3/h");
        assert_eq!(warnings.len(), 1);
    }

    #[test]
    fn file_without_units_is_factory() {
        let (s, warnings) = Settings::from_json(r#"{"theme":"dark"}"#);
        assert_eq!(s.units, UnitPrefs::default());
        assert!(warnings.is_empty());
    }

    #[test]
    fn with_screenshot_the_units_are_factory() {
        let dir = scratch("capture-units");
        let path = dir.join("Library/Application Support/hmflow/config.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, r#"{"units":{"flow":"gpm"}}"#).unwrap();
        let home = dir.to_string_lossy().into_owned();
        let env = env_of(&[("HOME", &home), ("HMF_SCREENSHOT", "x.ppm")]);
        let (s, _) = startup(Os::Mac, &env);
        assert_eq!(s.units, UnitPrefs::default());
    }

    #[test]
    fn the_factory_unit_is_the_first_of_each_list() {
        use crate::unit_field::Magnitude;
        let factory = UnitPrefs::default();
        for magnitude in [
            Magnitude::Flow,
            Magnitude::Head,
            Magnitude::Speed,
            Magnitude::Length,
            Magnitude::FineLength,
            Magnitude::Pressure,
            Magnitude::Column,
            Magnitude::Area,
            Magnitude::Angle,
        ] {
            assert_eq!(
                preferred(magnitude, &factory),
                Some(magnitude.units()[0].symbol),
                "{magnitude:?}"
            );
        }
        assert_eq!(preferred(Magnitude::Fraction, &factory), None);
    }
}
