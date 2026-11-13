//! Clic derecho sobre una gráfica: guardar su imagen (PNG), guardar sus puntos
//! (CSV) o copiarlos (E6).
//!
//! La imagen es el rectángulo de la gráfica sacado de la captura de pantalla
//! de egui, como la del visor 3D: se pide la captura, se espera la imagen, se
//! recorta y se pregunta dónde guardarla. Mientras tanto las gráficas se
//! pintan sin cursor ni rótulo de lectura (`capturing`).

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex};

use eframe::egui;

use crate::chart::{self, AxisTitle, Series};
use crate::view3d::export::{crop, write_png};

/// Lo que una gráfica ofrece para exportar: sus curvas (no las manijas ni los
/// nodos, que son marcas) y los títulos de sus ejes.
pub(crate) struct Exportable {
    pub title: String,
    pub x: AxisTitle,
    pub ys: Vec<AxisTitle>,
    pub series: Vec<Series>,
    /// ¿Lleva la gráfica el título del eje X pintado? Decide cuánto sitio hay
    /// bajo ella en la imagen.
    pub x_label_drawn: bool,
}

/// Lo que se añade al rectángulo del trazado para que la imagen lleve también
/// los números y el título de los ejes: a la izquierda el eje Y, abajo el X.
const Y_AXIS_INSET: f32 = 70.0;
const X_TICKS_INSET: f32 = 26.0;
const X_LABEL_INSET: f32 = 24.0;

/// El rectángulo de la imagen: el del trazado más sus ejes.
pub(crate) fn image_rect(plot: egui::Rect, x_label_drawn: bool) -> egui::Rect {
    let bottom = X_TICKS_INSET + if x_label_drawn { X_LABEL_INSET } else { 0.0 };
    egui::Rect::from_min_max(
        plot.min - egui::vec2(Y_AXIS_INSET, 0.0),
        plot.max + egui::vec2(0.0, bottom),
    )
}

impl Exportable {
    pub(crate) fn csv(&self) -> String {
        chart::to_csv(&self.series, &self.x, &self.ys)
    }
}

/// Las entradas del menú, en su orden.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    SavePng,
    SaveCsv,
    CopyCsv,
}

impl Action {
    pub(crate) const ALL: [Action; 3] = [Action::SavePng, Action::SaveCsv, Action::CopyCsv];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Action::SavePng => "Guardar imagen (PNG)…",
            Action::SaveCsv => "Guardar puntos (CSV)…",
            Action::CopyCsv => "Copiar puntos",
        }
    }
}

/// Nombre de archivo sugerido: minúsculas, sin acentos ni espacios y con las
/// letras griegas escritas («β(r)» → «beta-r»).
pub(crate) fn suggested_file_name(title: &str, extension: &str) -> String {
    let mut stem = String::new();
    for letter in title.chars().flat_map(char::to_lowercase) {
        let piece = match letter {
            'á' | 'à' | 'ä' => "a",
            'é' | 'è' | 'ë' => "e",
            'í' | 'ì' | 'ï' => "i",
            'ó' | 'ò' | 'ö' => "o",
            'ú' | 'ù' | 'ü' => "u",
            'ñ' => "n",
            'η' => "eta",
            'β' => "beta",
            'κ' => "kappa",
            'θ' => "theta",
            c if c.is_ascii_alphanumeric() => {
                stem.push(c);
                continue;
            }
            _ => "-",
        };
        if piece == "-" && (stem.is_empty() || stem.ends_with('-')) {
            continue;
        }
        stem.push_str(piece);
    }
    let stem = stem.trim_end_matches('-');
    let stem = if stem.is_empty() { "grafica" } else { stem };
    format!("{stem}.{extension}")
}

/// En qué punto está la imagen pedida.
enum Phase {
    Idle,
    /// Pedida: al final de este fotograma se pide la captura de pantalla.
    Requested {
        rect: egui::Rect,
        pixels_per_point: f32,
        name: String,
    },
    /// Captura pedida: se espera la imagen y se recorta a `rect`.
    Waiting {
        rect: egui::Rect,
        pixels_per_point: f32,
        name: String,
        receiver: Receiver<Arc<egui::ColorImage>>,
    },
}

pub(crate) struct Exporter {
    phase: Phase,
}

impl Exporter {
    const fn new() -> Self {
        Self { phase: Phase::Idle }
    }

    /// Pide la imagen de `rect`. Con otra ya en curso no hace nada.
    fn request(&mut self, rect: egui::Rect, pixels_per_point: f32, name: String) {
        if matches!(self.phase, Phase::Idle) {
            self.phase = Phase::Requested {
                rect,
                pixels_per_point,
                name,
            };
        }
    }

    /// ¿Se está sacando una imagen? Las gráficas se pintan sin cursor.
    fn capturing(&self) -> bool {
        !matches!(self.phase, Phase::Idle)
    }

    /// Lleva la imagen un paso. `send` pide la captura de pantalla y devuelve
    /// por dónde llegará. Devuelve la imagen ya recortada y su nombre cuando
    /// llega; en ese momento vuelve a `Idle`, se guarde o no después.
    fn advance(
        &mut self,
        send: impl FnOnce() -> Receiver<Arc<egui::ColorImage>>,
    ) -> Option<(egui::ColorImage, String)> {
        match std::mem::replace(&mut self.phase, Phase::Idle) {
            Phase::Idle => None,
            Phase::Requested {
                rect,
                pixels_per_point,
                name,
            } => {
                self.phase = Phase::Waiting {
                    rect,
                    pixels_per_point,
                    name,
                    receiver: send(),
                };
                None
            }
            Phase::Waiting {
                rect,
                pixels_per_point,
                name,
                receiver,
            } => match receiver.try_recv() {
                Ok(image) => Some((crop(&image, rect, pixels_per_point), name)),
                Err(TryRecvError::Empty) => {
                    self.phase = Phase::Waiting {
                        rect,
                        pixels_per_point,
                        name,
                        receiver,
                    };
                    None
                }
                Err(TryRecvError::Disconnected) => None,
            },
        }
    }
}

/// Guarda `image` donde se eligió. Sin ruta (diálogo cancelado) no escribe nada.
pub(crate) fn save_image(
    image: &egui::ColorImage,
    chosen: Option<&Path>,
) -> Result<Option<PathBuf>, String> {
    let Some(path) = chosen else {
        return Ok(None);
    };
    write_png(path, image)?;
    Ok(Some(path.to_path_buf()))
}

static EXPORTER: Mutex<Exporter> = Mutex::new(Exporter::new());
static LAST_ERROR: Mutex<Option<String>> = Mutex::new(None);
/// `HMF_MENU=<ruta.png>` (solo para comprobar la exportación sin diálogo):
/// guarda la imagen y el CSV de la primera gráfica y cierra la aplicación.
static DEMO: Mutex<Option<PathBuf>> = Mutex::new(None);
static DEMO_READ: std::sync::Once = std::sync::Once::new();

/// ¿Está en curso una imagen? `chart::plot` quita entonces el cursor.
pub(crate) fn capturing() -> bool {
    EXPORTER.lock().is_ok_and(|exporter| exporter.capturing())
}

fn set_error(message: Option<String>) {
    if let Ok(mut last) = LAST_ERROR.lock() {
        *last = message;
    }
}

/// Se llama una vez por fotograma, al final: avanza la imagen pedida.
pub(crate) fn advance(ctx: &egui::Context) {
    DEMO_READ.call_once(|| {
        if let (Ok(text), Ok(mut demo)) = (std::env::var("HMF_MENU"), DEMO.lock()) {
            *demo = Some(PathBuf::from(text));
        }
    });
    let Ok(mut exporter) = EXPORTER.lock() else {
        return;
    };
    let ready = exporter.advance(|| {
        let (sender, receiver) = std::sync::mpsc::channel();
        let repaint = ctx.clone();
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
            egui::ScreenshotCallback::new(move |image| {
                let _ = sender.send(image);
                repaint.request_repaint();
            }),
        ));
        receiver
    });
    let busy = exporter.capturing();
    drop(exporter);
    if busy {
        ctx.request_repaint();
    }
    let Some((image, name)) = ready else {
        return;
    };
    let demo = DEMO.lock().ok().and_then(|demo| demo.clone());
    let chosen = demo.clone().or_else(|| {
        rfd::FileDialog::new()
            .add_filter("PNG", &["png"])
            .set_file_name(name)
            .save_file()
    });
    set_error(save_image(&image, chosen.as_deref()).err());
    if demo.is_some() {
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
}

/// Hace lo que pide una entrada del menú.
fn perform(ctx: &egui::Context, action: Action, rect: egui::Rect, exportable: &Exportable) {
    match action {
        Action::SavePng => {
            let name = suggested_file_name(&exportable.title, "png");
            let rect = image_rect(rect, exportable.x_label_drawn);
            if let Ok(mut exporter) = EXPORTER.lock() {
                exporter.request(rect, ctx.pixels_per_point(), name);
            }
            ctx.request_repaint();
        }
        Action::SaveCsv => {
            let chosen = rfd::FileDialog::new()
                .add_filter("CSV", &["csv"])
                .set_file_name(suggested_file_name(&exportable.title, "csv"))
                .save_file();
            if let Some(path) = chosen {
                set_error(
                    std::fs::write(&path, exportable.csv())
                        .err()
                        .map(|error| format!("no se pudo guardar {}: {error}", path.display())),
                );
            }
        }
        Action::CopyCsv => ctx.copy_text(exportable.csv()),
    }
}

/// Las tres entradas, para ponerlas dentro de un menú que ya existe (el del
/// espesor o el del perfil).
pub(crate) fn menu_entries(ui: &mut egui::Ui, rect: egui::Rect, exportable: &Exportable) {
    for action in Action::ALL {
        if ui.button(action.label()).clicked() {
            perform(ui.ctx(), action, rect, exportable);
            ui.close();
        }
    }
    if let Some(message) = LAST_ERROR.lock().ok().and_then(|last| last.clone()) {
        ui.label(egui::RichText::new(message).small());
    }
}

/// Solo «Guardar imagen»: para el perfil, cuyo dibujo son contornos y no
/// curvas con puntos que valga la pena exportar.
pub(crate) fn image_entry(ui: &mut egui::Ui, rect: egui::Rect, title: &str) {
    let exportable = Exportable {
        title: title.to_string(),
        x: AxisTitle {
            symbol: "",
            unit: "",
        },
        ys: Vec::new(),
        series: Vec::new(),
        x_label_drawn: true,
    };
    if ui.button(Action::SavePng.label()).clicked() {
        perform(ui.ctx(), Action::SavePng, rect, &exportable);
        ui.close();
    }
}

/// El menú de clic derecho de una gráfica. `build` solo se llama si hace falta.
pub(crate) fn context_menu(response: &egui::Response, build: impl Fn() -> Exportable) {
    demo(response.ctx.clone(), response.rect, &build);
    response.context_menu(|ui| menu_entries(ui, response.rect, &build()));
}

/// Con `HMF_MENU`, la primera gráfica que se registra se exporta sola.
fn demo(ctx: egui::Context, rect: egui::Rect, build: &impl Fn() -> Exportable) {
    static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let Some(path) = DEMO.lock().ok().and_then(|demo| demo.clone()) else {
        return;
    };
    // El fotograma 1 aún no ha pintado la gráfica con su tamaño final.
    if ctx.cumulative_pass_nr() < 5 || DONE.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let exportable = build();
    set_error(
        std::fs::write(path.with_extension("csv"), exportable.csv())
            .err()
            .map(|error| error.to_string()),
    );
    perform(&ctx, Action::SavePng, rect, &exportable);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un color distinto por casilla (de los del tema: no hay colores sueltos).
    fn tone(index: usize) -> egui::Color32 {
        let l = &crate::theme::LIGHT;
        [
            l.head, l.power, l.blade, l.hub, l.shroud, l.ok, l.error, l.paper,
        ][index % 8]
    }

    fn numbered() -> egui::ColorImage {
        let pixels = (0..4 * 4).map(tone).collect();
        egui::ColorImage::new([4, 4], pixels)
    }

    fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> egui::Rect {
        egui::Rect::from_min_max(egui::pos2(x0, y0), egui::pos2(x1, y1))
    }

    #[test]
    fn suggested_file_name_has_no_spaces_or_accents() {
        assert_eq!(
            suggested_file_name("Prestaciones · NPSH", "png"),
            "prestaciones-npsh.png"
        );
        assert_eq!(
            suggested_file_name("β(r) del álabe", "csv"),
            "beta-r-del-alabe.csv"
        );
        assert_eq!(suggested_file_name("  ··· ", "png"), "grafica.png");
        assert!(!suggested_file_name("Curvatura de las tapas κ", "csv").contains(' '));
    }

    #[test]
    fn the_image_includes_the_axes() {
        let plot = rect(100.0, 50.0, 400.0, 250.0);
        let with_title = image_rect(plot, true);
        assert!(with_title.contains_rect(plot));
        assert_eq!(with_title.min.y, plot.min.y, "arriba no se añade nada");
        assert_eq!(with_title.max.x, plot.max.x);
        assert!(image_rect(plot, false).max.y < with_title.max.y);
        assert!(with_title.min.x < plot.min.x - 40.0);
    }

    #[test]
    fn the_menu_has_three_entries_in_order() {
        let labels: Vec<&str> = Action::ALL.iter().map(|a| a.label()).collect();
        assert_eq!(
            labels,
            [
                "Guardar imagen (PNG)…",
                "Guardar puntos (CSV)…",
                "Copiar puntos"
            ]
        );
    }

    #[test]
    fn the_csv_excludes_handles_and_nodes() {
        // Solo lo que se pasa como serie sale en el CSV: las manijas y los nodos
        // son marcas del dibujo y nunca llegan a `Exportable`.
        let curve = Series::new(
            "β(r)",
            vec![[0.0, 20.0], [1.0, 16.0]],
            crate::theme::LIGHT.blade,
        );
        let exportable = Exportable {
            title: "β(r)".into(),
            x: AxisTitle {
                symbol: "r",
                unit: "mm",
            },
            ys: vec![AxisTitle {
                symbol: "β",
                unit: "°",
            }],
            series: vec![curve],
            x_label_drawn: true,
        };
        let csv = exportable.csv();
        assert_eq!(csv.lines().count(), 3, "{csv}");
        assert!(csv.starts_with("\"r, mm\",\"β, °\""), "{csv}");
    }

    #[test]
    fn a_cancelled_dialog_leaves_no_pending_shot() {
        let mut exporter = Exporter::new();
        exporter.request(rect(0.0, 0.0, 2.0, 2.0), 1.0, "x.png".into());
        assert!(exporter.capturing());
        // Primer paso: pide la captura; la imagen llega ya enviada.
        let (sender, receiver) = std::sync::mpsc::channel();
        sender.send(Arc::new(numbered())).unwrap();
        assert!(exporter.advance(|| receiver).is_none());
        assert!(exporter.capturing(), "esperando la imagen");
        // Segundo paso: llega la imagen y ya no queda nada pendiente.
        let (image, name) = exporter.advance(|| unreachable!()).unwrap();
        assert_eq!((image.size, name.as_str()), ([2, 2], "x.png"));
        assert!(!exporter.capturing());
        // Diálogo cancelado: no se escribe nada y no hay error.
        assert_eq!(save_image(&image, None), Ok(None));
    }

    #[test]
    fn a_second_request_while_one_is_pending_is_ignored() {
        let mut exporter = Exporter::new();
        exporter.request(rect(0.0, 0.0, 2.0, 2.0), 1.0, "a.png".into());
        exporter.request(rect(0.0, 0.0, 1.0, 1.0), 1.0, "b.png".into());
        let (sender, receiver) = std::sync::mpsc::channel();
        sender.send(Arc::new(numbered())).unwrap();
        exporter.advance(|| receiver);
        let (_, name) = exporter.advance(|| unreachable!()).unwrap();
        assert_eq!(name, "a.png");
    }

    #[test]
    fn the_image_is_cropped_to_the_chart_at_2x() {
        let mut exporter = Exporter::new();
        // Gráfica de 1x1 puntos en (1, 1): a 2 px por punto son los píxeles 2..4.
        exporter.request(rect(1.0, 1.0, 2.0, 2.0), 2.0, "c.png".into());
        let (sender, receiver) = std::sync::mpsc::channel();
        sender.send(Arc::new(numbered())).unwrap();
        exporter.advance(|| receiver);
        let (image, _) = exporter.advance(|| unreachable!()).unwrap();
        assert_eq!(image.size, [2, 2]);
        assert_eq!(image.pixels[0], tone(2 * 4 + 2));
    }

    #[test]
    fn a_lost_screenshot_does_not_leave_the_exporter_busy() {
        let mut exporter = Exporter::new();
        exporter.request(rect(0.0, 0.0, 1.0, 1.0), 1.0, "d.png".into());
        let (sender, receiver) = std::sync::mpsc::channel::<Arc<egui::ColorImage>>();
        drop(sender);
        exporter.advance(|| receiver);
        assert!(exporter.advance(|| unreachable!()).is_none());
        assert!(!exporter.capturing());
    }
}
