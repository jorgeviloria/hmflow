//! Visor 3D: cámara, gestos y dibujo con wgpu. La vista no calcula
//! geometría: todo vértice sale de `hm_design::scene`.

pub(crate) mod camera;
pub(crate) mod clip;
pub(crate) mod cube;
pub(crate) mod export;
pub(crate) mod input;
pub(crate) mod pick;
pub(crate) mod pieces;
pub(crate) mod renderer;
pub(crate) mod tools;
pub(crate) mod window;

use eframe::egui;
use eframe::egui_wgpu;
use hm_design::scene::{
    BladeSurfaceSource, PieceId, SCENE_TOLERANCE_DRAG_MM, SCENE_TOLERANCE_FINE_MM, Scene,
    SceneNotice, scene_from,
};

use crate::model::{Inputs, Outcome};
use crate::theme;
use camera::{Camera, Projection, StandardView};
use input::{Gesture, PointerState, gesture};
use renderer::{PieceStyle, Renderer3d};

/// Zoom por línea de rueda.
const ZOOM_PER_LINE: f32 = 1.1;

/// La escena del diseño en pantalla, con el meridiano que dibuja la pestaña
/// Meridiano. `Err` solo si no hay meridiano.
pub(crate) fn scene_of(outcome: &Outcome, tolerance_mm: f64) -> Result<Scene, String> {
    let edits = hm_engine::meridian_edits_of(&outcome.inputs.meridian);
    let (model, cut_error) = crate::meridian::model_or_uncut(&outcome.result, &edits)
        .map_err(|error| format!("no hay meridiano: {error}"))?;
    // Los textos son los de `hm_engine::scene`: la huella incluye los avisos.
    let camber = crate::blade_inlet::camber_of(outcome);
    // Con línea media 3D, el álabe con espesor (o el motivo de que no salga).
    let solid = match &camber {
        Ok(Some(_)) => Some(crate::blade_inlet::solid_of(outcome).map_err(|e| e.to_string())),
        _ => None,
    };
    let blade = match (&camber, &outcome.geometry) {
        (Ok(Some(camber)), _) => BladeSurfaceSource::Solid {
            camber,
            solid: solid
                .as_ref()
                .expect("con línea media hay sólido o motivo")
                .as_ref()
                .map_err(Clone::clone),
        },
        (Ok(None), Ok(geometry)) => BladeSurfaceSource::Planar(&geometry.impeller.blade),
        (Ok(None), Err(error)) => {
            BladeSurfaceSource::Unavailable(format!("sin geometría no hay álabes: {error}"))
        }
        (Err(error), _) => {
            BladeSurfaceSource::Unavailable(format!("la línea media del álabe no sale: {error}"))
        }
    };
    let mut scene = scene_from(
        &model,
        blade,
        outcome.result.selection.blade_count,
        tolerance_mm,
    );
    if let Some(error) = cut_error {
        scene.notices.insert(
            0,
            SceneNotice {
                piece: PieceId::Hub,
                message: format!(
                    "el recorte del cubo no se pudo aplicar ({error}); se dibuja el cubo sin recorte"
                ),
            },
        );
    }
    Ok(scene)
}

/// Qué piezas se ven: las casillas provisionales de la barra.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Visibility {
    pub hub: bool,
    pub shroud: bool,
    pub blades: bool,
    /// La superficie media junto al álabe con espesor. Oculta por defecto.
    pub mean: bool,
}

impl Default for Visibility {
    fn default() -> Self {
        Self {
            hub: true,
            shroud: true,
            blades: true,
            mean: false,
        }
    }
}

impl Visibility {
    /// `has_solid`: la escena tiene álabes con espesor. Entonces la
    /// superficie media sigue a su casilla; si no (porque el álabe con
    /// espesor no sale), sigue a «Álabes» y se ve como siempre.
    pub(crate) fn shows(&self, id: PieceId, has_solid: bool) -> bool {
        match id {
            PieceId::Hub => self.hub,
            PieceId::Shroud => self.shroud,
            PieceId::Blade { .. } => self.blades,
            PieceId::BladeMean { .. } if has_solid => self.mean,
            PieceId::BladeMean { .. } => self.blades,
        }
    }
}

/// La escena tiene álabes con espesor.
fn has_solid(scene: &Scene) -> bool {
    scene
        .pieces
        .iter()
        .any(|piece| matches!(piece.id, PieceId::Blade { .. }))
}

/// Ancho inicial del panel lateral del visor, en puntos de egui.
pub(crate) const PANEL_DEFAULT_WIDTH: f32 = 420.0;

/// Ancho de las curvas de borde, en puntos de egui.
pub(crate) const CURVE_WIDTH_PX: f32 = 1.5;
/// La caja de las piezas que se ven, en f32 para la cámara.
fn visible_bounds(scene: &Scene, visibility: &Visibility) -> Option<([f32; 3], [f32; 3])> {
    let solid = has_solid(scene);
    scene
        .pieces
        .iter()
        .filter(|piece| visibility.shows(piece.id, solid))
        .filter_map(|piece| piece.surface.bounds())
        .reduce(|(low, high), (piece_low, piece_high)| {
            (
                std::array::from_fn(|axis| low[axis].min(piece_low[axis])),
                std::array::from_fn(|axis| high[axis].max(piece_high[axis])),
            )
        })
        .map(|(low, high)| {
            (
                low.map(|value| value as f32),
                high.map(|value| value as f32),
            )
        })
}

/// Una línea por aviso: «{pieza}: {mensaje}».
/// El error de la última escena que no salió va primero.
fn notice_lines(scene: Option<&Scene>, error: Option<&str>) -> Vec<String> {
    error
        .map(str::to_string)
        .into_iter()
        .chain(scene.into_iter().flat_map(|scene| {
            scene
                .notices
                .iter()
                .map(|notice| format!("{}: {}", notice.piece.label(), notice.message))
        }))
        .collect()
}

/// Franja plegable «Avisos (n)»; no se pinta sin avisos. Devuelve su título.
fn notice_strip(ui: &mut egui::Ui, lines: &[String]) -> Option<String> {
    if lines.is_empty() {
        return None;
    }
    let title = format!("Avisos ({})", lines.len());
    egui::CollapsingHeader::new(&title)
        .id_salt("visor 3D: avisos")
        .default_open(false)
        .show(ui, |ui| {
            for line in lines {
                ui.label(line);
            }
        });
    Some(title)
}

/// El visor: estado de cámara, escena vigente y el dibujo.
pub(crate) struct View3d {
    renderer: Option<Renderer3d>,
    /// Por qué no hay dibujo, si no lo hay.
    pub(crate) gpu_error: Option<String>,
    camera: Camera,
    /// Ya se encuadró la primera escena: un cambio de diseño no mueve la cámara.
    fitted: bool,
    /// La última escena válida.
    scene: Option<Scene>,
    /// Por qué no salió la escena de las entradas vigentes; se sigue viendo
    /// la última válida.
    scene_error: Option<String>,
    /// Entradas y tolerancia de la última construcción, salga o no.
    built_from: Option<(Inputs, f64)>,
    /// Hay que subir la escena a la tarjeta.
    upload: bool,
    /// Cuántas escenas se han construido; lo leen las pruebas.
    pub(crate) builds: u32,
    /// El visor está abierto en el panel lateral de Geometría y Meridiano.
    pub(crate) panel_open: bool,
    /// Los estilos con que se subió la escena; cambian con el tema y el fondo.
    styles: Option<Styles>,
    visibility: Visibility,
    /// Fondo blanco en vez del del tema; el visor usa entonces los colores
    /// del tema claro.
    white_background: bool,
    /// Colores de piezas cambiados en la lista (no se guardan).
    colours: pieces::PieceColors,
    /// La lista de piezas está desplegada.
    pub(crate) pieces_open: bool,
    /// Dónde se ve el visor: pestaña o ventana aparte.
    placement: window::Placement,
    /// Guardar imagen: en qué punto está y el último error al guardar.
    shot: export::Shot,
    shot_error: Option<String>,
    /// Solo para las capturas: guardar la imagen en esta ruta, sin diálogo, al
    /// primer dibujo.
    demo_image: Option<std::path::PathBuf>,
    demo_image_asked: bool,
    /// Corte: la herramienta encendida y su plano.
    cut_on: bool,
    clip: clip::Clip,
    /// Medir: la herramienta encendida y los puntos marcados.
    measuring: bool,
    measure: pick::Measure,
    /// Dónde se pulsó por última vez el botón principal (para distinguir un
    /// clic de un arrastre al soltar).
    press_at: Option<egui::Pos2>,
    /// Solo para las capturas: marcar dos puntos de la escena al primer dibujo.
    pub(crate) demo_measure: bool,
}

impl View3d {
    pub(crate) fn new(state: Option<&egui_wgpu::RenderState>) -> Self {
        let (renderer, gpu_error) = match state {
            Some(state) => (Some(Renderer3d::new(state)), None),
            None => (
                None,
                Some("eframe no arrancó con wgpu y no hay dispositivo gráfico".to_string()),
            ),
        };
        Self {
            renderer,
            gpu_error,
            camera: Camera::looking(StandardView::Isometric),
            fitted: false,
            scene: None,
            scene_error: None,
            built_from: None,
            upload: false,
            builds: 0,
            panel_open: false,
            styles: None,
            visibility: Visibility::default(),
            white_background: false,
            colours: pieces::PieceColors::default(),
            pieces_open: false,
            placement: window::Placement::default(),
            shot: export::Shot::default(),
            shot_error: None,
            demo_image: None,
            demo_image_asked: false,
            cut_on: false,
            clip: clip::Clip::default(),
            measuring: false,
            measure: pick::Measure::default(),
            press_at: None,
            demo_measure: false,
        }
    }

    /// Rehace la escena si cambió `outcome.inputs` o si toca pasar de la
    /// malla de arrastre a la fina. Mientras se arrastra sin cambiar nada se
    /// conserva la que hay.
    pub(crate) fn sync(&mut self, outcome: &Outcome, dragging: bool) {
        let tolerance = if dragging {
            SCENE_TOLERANCE_DRAG_MM
        } else {
            SCENE_TOLERANCE_FINE_MM
        };
        let rebuild = match &self.built_from {
            None => true,
            Some((inputs, built)) => {
                *inputs != outcome.inputs || (!dragging && *built != tolerance)
            }
        };
        if !rebuild {
            return;
        }
        self.builds += 1;
        // Con un diseño nuevo los puntos medirían un rodete que ya no existe.
        self.measure.clear();
        self.built_from = Some((outcome.inputs.clone(), tolerance));
        match scene_of(outcome, tolerance) {
            Ok(scene) => {
                self.scene = Some(scene);
                self.scene_error = None;
                self.upload = true;
            }
            Err(error) => self.scene_error = Some(error),
        }
    }

    /// La escena que se ve es la de arrastre y la fina está por llegar. Si
    /// la última no salió no llega nada: eso lo dice [`View3d::stale_note`].
    pub(crate) fn is_preview(&self) -> bool {
        self.scene_error.is_none()
            && self
                .scene
                .as_ref()
                .is_some_and(|scene| scene.tolerance == SCENE_TOLERANCE_DRAG_MM)
    }

    /// Si la escena de las entradas vigentes no salió y se ve la anterior,
    /// la nota que lo dice sobre el lienzo.
    pub(crate) fn stale_note(&self) -> Option<String> {
        self.scene.as_ref()?;
        self.scene_error
            .as_ref()
            .map(|error| format!("escena anterior: {error}"))
    }

    /// ¿Este fotograma va sin las ayudas de encima porque se está guardando la
    /// imagen? La píldora de pestañas, que pinta `main`, también se aparta.
    pub(crate) fn hides_overlays(&self) -> bool {
        self.shot.hides_overlays()
    }

    /// Solo para las capturas: guarda la imagen del visor en `path`, sin diálogo.
    pub(crate) fn demo_image(&mut self, path: std::path::PathBuf) {
        self.demo_image = Some(path);
    }

    /// Solo para las capturas: deja el visor cortando con ese plano.
    pub(crate) fn demo_cut(&mut self, clip: clip::Clip) {
        self.cut_on = true;
        self.clip = clip;
    }

    /// Solo para las capturas: pone una de las vistas del cubo por su nombre
    /// corto; un nombre desconocido no hace nada.
    pub(crate) fn look(&mut self, name: &str) {
        let view = match name {
            "suction" => StandardView::FromSuction,
            "hub" => StandardView::FromHub,
            "lateral" => StandardView::Lateral,
            "back" => StandardView::LateralBack,
            "top" => StandardView::Top,
            "bottom" => StandardView::Bottom,
            _ => return,
        };
        self.camera.set_view(view);
    }

    /// Dibuja la última escena de [`View3d::sync`].
    pub(crate) fn show(&mut self, ui: &mut egui::Ui) {
        let Some(renderer) = self.renderer.as_mut() else {
            let reason = self.gpu_error.as_deref().unwrap_or("motivo desconocido");
            ui.label(format!(
                "El visor 3D no ha podido iniciar el motor gráfico: {reason}. \
                 El resto de HidroMac Flow funciona igual."
            ));
            return;
        };
        let mut upload = std::mem::take(&mut self.upload);

        notice_strip(
            ui,
            &notice_lines(self.scene.as_ref(), self.scene_error.as_deref()),
        );

        let palette = if self.white_background {
            &theme::LIGHT
        } else {
            theme::palette(ui.ctx())
        };
        let background = if self.white_background {
            theme::LIGHT.paper
        } else {
            palette.background
        };
        let styles = styles_of(palette, &self.colours);
        if self.styles != Some(styles) {
            self.styles = Some(styles);
            upload = true;
        }
        if upload {
            let empty = Scene {
                pieces: Vec::new(),
                notices: Vec::new(),
                tolerance: SCENE_TOLERANCE_FINE_MM,
            };
            let scene = self.scene.as_ref().unwrap_or(&empty);
            let solid = has_solid(scene);
            renderer.set_scene(scene, &|id| style_of(&styles, id, solid), styles.curve);
        }

        let (rect, response) =
            ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
        let viewport = [rect.width(), rect.height()];
        // Con la imagen en marcha este fotograma se pinta sin columna, gizmo ni lista.
        let hiding = self.shot.hides_overlays();
        let bounds = self
            .scene
            .as_ref()
            .and_then(|scene| visible_bounds(scene, &self.visibility));
        if !self.fitted && bounds.is_some() {
            self.camera.fit(bounds, viewport);
            self.fitted = true;
        }
        // La columna de iconos se pinta al final (encima del dibujo); su
        // rectángulo se anota ya para que los gestos no empiecen bajo ella.
        let placed = pieces::layout(rect);
        let column = placed.column;
        ui.data_mut(|data| {
            data.insert_temp(tools::column_id(), column);
            data.insert_temp(cube::cube_id(), placed.cube);
        });
        apply_gesture(ui, &response, rect, &mut self.camera, bounds);

        let pixels_per_point = ui.ctx().pixels_per_point();
        let size_px = [
            (rect.width() * pixels_per_point).round().max(0.0) as u32,
            (rect.height() * pixels_per_point).round().max(0.0) as u32,
        ];
        let visibility = self.visibility;
        let solid = self.scene.as_ref().is_some_and(has_solid);
        let plane = self.cut_on.then(|| self.clip.plane());
        if let Some(texture) = renderer.paint(
            size_px,
            &self.camera,
            &|id| visibility.shows(id, solid),
            egui::Rgba::from(background).to_array(),
            CURVE_WIDTH_PX * pixels_per_point,
            plane,
        ) {
            ui.painter().image(
                texture,
                rect,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        }
        let cube_centre = placed.cube.center();
        let hovered = ui
            .input(|input| input.pointer.hover_pos())
            .and_then(|pointer| cube::hit(&self.camera, cube_centre, pointer));
        if !hiding {
            cube::paint_cube(ui.painter(), cube_centre, &self.camera, palette, hovered);
        }
        if let Some(hit) = hovered {
            ui.interact(
                placed.cube,
                egui::Id::unique("view3d_cube_hover"),
                egui::Sense::hover(),
            )
            .on_hover_text(cube::label_of(cube::view_of(hit)));
        }
        // Medir: un clic (no un arrastre) sobre el lienzo, fuera de la barra, el
        // gizmo, las pestañas y la lista, marca el punto de la superficie visible.
        if ui.input(|input| input.pointer.primary_pressed()) {
            self.press_at = ui.input(|input| input.pointer.interact_pos());
        }
        if self.measuring {
            if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                self.measure.clear();
            }
            if response.hovered()
                && ui
                    .input(|input| input.pointer.hover_pos())
                    .is_some_and(|at| !over_overlay(ui, at))
            {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            }
            if response.clicked()
                && let Some(at) = response.interact_pointer_pos()
                && self.press_at.is_some_and(|press| pick::is_click(press, at))
                && !over_overlay(ui, at)
                && let Some(scene) = &self.scene
            {
                let (origin, direction) = self
                    .camera
                    .ray([at.x - rect.min.x, at.y - rect.min.y], viewport);
                let solid = has_solid(scene);
                let plane = self.cut_on.then(|| self.clip.plane());
                if let Some(point) = pick::pick(
                    scene,
                    &|id| self.visibility.shows(id, solid),
                    origin,
                    direction,
                    plane,
                ) {
                    self.measure.mark(point);
                    ui.ctx().request_repaint();
                }
            }
        }
        if self.demo_image.is_some()
            && !self.demo_image_asked
            && self.scene.is_some()
            && self.shot.is_idle()
        {
            self.demo_image_asked = true;
            self.shot = export::Shot::Requested;
            ui.ctx().request_repaint();
        }
        // Solo para las capturas: dos puntos de la superficie en el primer dibujo.
        if self.demo_measure && self.scene.is_some() {
            self.demo_measure = false;
            self.measuring = true;
            if let Some(scene) = &self.scene {
                let solid = has_solid(scene);
                for (x, y) in [(0.38, 0.60), (0.62, 0.44)] {
                    let (origin, direction) = self
                        .camera
                        .ray([x * rect.width(), y * rect.height()], viewport);
                    if let Some(point) = pick::pick(
                        scene,
                        &|id| self.visibility.shows(id, solid),
                        origin,
                        direction,
                        None,
                    ) {
                        self.measure.mark(point);
                    }
                }
            }
        }
        paint_measure(ui.painter(), rect, &self.camera, &self.measure, palette);
        // Un clic (no un arrastre) que empieza y acaba en el gizmo. egui borra
        // el origen del clic al soltar, así que se usa la posición del clic.
        if let Some(view) = cube::clicked_view(&response, placed.cube, &self.camera) {
            self.camera.set_view(view);
            ui.ctx().request_repaint();
        }
        let state = tools::ToolState {
            has_scene: self.scene.is_some(),
            perspective: self.camera.projection == Projection::Perspective,
            cut_on: self.cut_on,
            measuring: self.measuring,
            windowed: self.placement == window::Placement::Window,
            // Dentro de `show` ya hay motor gráfico: si no, no se llega aquí.
            window_available: true,
        };
        let pressed = if hiding {
            None
        } else {
            tools::icon_column(ui, column, &tools::tools(&state))
        };
        match pressed {
            Some(tools::Tool::Fit) => {
                self.camera.fit(bounds, viewport);
                ui.ctx().request_repaint();
            }
            Some(tools::Tool::Perspective) => {
                self.camera.projection = if state.perspective {
                    Projection::Orthographic
                } else {
                    Projection::Perspective
                };
                ui.ctx().request_repaint();
            }
            Some(tools::Tool::Window) => {
                if self.placement == window::Placement::Window {
                    self.bring_back();
                } else {
                    self.pop_out();
                }
                ui.ctx().request_repaint();
            }
            Some(tools::Tool::Image) => {
                if self.shot.is_idle() {
                    self.shot_error = None;
                    self.shot = export::Shot::Requested;
                    ui.ctx().request_repaint();
                }
            }
            Some(tools::Tool::Cut) => {
                self.cut_on = !self.cut_on;
                ui.ctx().request_repaint();
            }
            Some(tools::Tool::Measure) => {
                self.measuring = !self.measuring;
                if !self.measuring {
                    self.measure.clear();
                }
                ui.ctx().request_repaint();
            }
            _ => {}
        }
        // La lista de piezas, a la derecha; su rectángulo real se anota para
        // que los gestos no empiecen bajo ella.
        let groups = self
            .scene
            .as_ref()
            .map(pieces::groups_in)
            .unwrap_or_else(|| {
                vec![
                    pieces::Group::Hub,
                    pieces::Group::Shroud,
                    pieces::Group::Blades,
                ]
            });
        let before = (self.visibility, self.colours, self.white_background);
        let drawn = if hiding {
            egui::Rect::NOTHING
        } else {
            pieces::piece_list(
                ui,
                placed.slot,
                placed.list,
                &mut self.pieces_open,
                &mut self.visibility,
                &mut self.colours,
                &groups,
                palette,
                &mut self.white_background,
            )
        };
        ui.data_mut(|data| data.insert_temp(pieces::list_id(), drawn));
        // El panel del corte, encima de la barra y a su izquierda, solo con
        // Corte encendido; «Encuadrar» no lo usa (el corte no mueve la cámara).
        let panel_rect = if self.cut_on && !hiding {
            let z_range = bounds.map(|(low, high)| (low[2], high[2]));
            let (rect, changed) = clip::clip_panel(
                ui,
                egui::pos2(column.min.x, column.min.y - 8.0),
                &mut self.clip,
                z_range,
            );
            if changed {
                ui.ctx().request_repaint();
            }
            rect
        } else {
            egui::Rect::NOTHING
        };
        ui.data_mut(|data| data.insert_temp(clip::panel_id(), panel_rect));
        if before != (self.visibility, self.colours, self.white_background) {
            ui.ctx().request_repaint();
        }
        let mark = match self.stale_note() {
            Some(note) => Some((note, palette.warn)),
            None => self
                .is_preview()
                .then(|| ("actualizando".to_string(), palette.text_weak)),
        };
        if let Some((text, colour)) = mark.filter(|_| !hiding) {
            let galley = ui.painter().layout(
                text,
                egui::FontId::proportional(12.0),
                colour,
                (placed.cube.min.x - rect.min.x - 24.0).max(1.0),
            );
            let at = rect.left_top() + egui::vec2(8.0, 8.0);
            ui.painter().galley(at, galley, colour);
        }
        if let (Some(error), false) = (&self.shot_error, hiding) {
            ui.painter().text(
                rect.center_bottom() - egui::vec2(0.0, 76.0),
                egui::Align2::CENTER_BOTTOM,
                format!("No se pudo guardar la imagen: {error}"),
                egui::FontId::proportional(12.0),
                palette.error,
            );
        }
        self.advance_shot(ui, rect);
    }

    /// Lleva la imagen un paso: pedida → fotograma sin ayudas → captura de
    /// pantalla pedida → imagen recibida, recortada al lienzo y guardada.
    fn advance_shot(&mut self, ui: &egui::Ui, rect: egui::Rect) {
        match std::mem::take(&mut self.shot) {
            export::Shot::Idle => {}
            export::Shot::Requested => {
                self.shot = export::Shot::Hiding;
                ui.ctx().request_repaint();
            }
            export::Shot::Hiding => {
                // Este fotograma ya se pintó sin ayudas: ahora se pide la captura.
                let (sender, receiver) = std::sync::mpsc::channel();
                let ctx = ui.ctx().clone();
                let callback = egui::ScreenshotCallback::new(move |image| {
                    let _ = sender.send(image);
                    ctx.request_repaint();
                });
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::Screenshot(callback));
                self.shot = export::Shot::Waiting {
                    rect,
                    pixels_per_point: ui.ctx().pixels_per_point(),
                    receiver,
                };
                ui.ctx().request_repaint();
            }
            export::Shot::Waiting {
                rect: shot_rect,
                pixels_per_point,
                receiver,
            } => match receiver.try_recv() {
                Ok(image) => self.save_shot(&image, shot_rect, pixels_per_point),
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    self.shot = export::Shot::Waiting {
                        rect: shot_rect,
                        pixels_per_point,
                        receiver,
                    };
                    ui.ctx().request_repaint();
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {}
            },
        }
    }

    /// Recorta la captura al lienzo y pregunta dónde guardarla.
    fn save_shot(&mut self, image: &egui::ColorImage, rect: egui::Rect, pixels_per_point: f32) {
        let cropped = export::crop(image, rect, pixels_per_point);
        let chosen = self.demo_image.take().or_else(|| {
            rfd::FileDialog::new()
                .add_filter("PNG", &["png"])
                .set_file_name("visor-3d.png")
                .save_file()
        });
        let Some(path) = chosen else {
            return;
        };
        self.shot_error = export::write_png(&path, &cropped).err();
    }
}

/// Dónde está la píldora de pestañas, solo si se pinta en esta ventana: en la
/// ventana aparte no hay píldora y su rectángulo no debe bloquear nada.
fn pill_rect(ui: &egui::Ui) -> Option<egui::Rect> {
    if ui.ctx().viewport_id() != egui::ViewportId::ROOT {
        return None;
    }
    ui.data(|data| data.get_temp(crate::step_rail::pill_id()))
}

/// ¿`at` cae bajo la barra de iconos, el gizmo, la píldora de pestañas o la
/// lista de piezas? Ahí un clic no es del lienzo.
fn over_overlay(ui: &egui::Ui, at: egui::Pos2) -> bool {
    let rects: [Option<egui::Rect>; 5] = [
        ui.data(|data| data.get_temp(tools::column_id())),
        ui.data(|data| data.get_temp(pieces::list_id())),
        ui.data(|data| data.get_temp(cube::cube_id())),
        pill_rect(ui),
        ui.data(|data| data.get_temp(clip::panel_id())),
    ];
    rects
        .into_iter()
        .any(|rect| crate::icons::blocked_by_column(at, rect))
}

/// Los puntos marcados, la línea entre ellos y, junto a ella, la distancia.
fn paint_measure(
    painter: &egui::Painter,
    rect: egui::Rect,
    camera: &Camera,
    measure: &pick::Measure,
    palette: &theme::Palette,
) {
    let viewport = [rect.width(), rect.height()];
    let screen: Vec<egui::Pos2> = measure
        .points()
        .iter()
        .filter_map(|point| camera.project(*point, viewport))
        .map(|pixel| rect.min + egui::vec2(pixel[0], pixel[1]))
        .collect();
    if let [first, second] = screen[..] {
        painter.line_segment([first, second], egui::Stroke::new(2.0, palette.accent));
    }
    for point in &screen {
        painter.circle(
            *point,
            5.0,
            palette.accent,
            egui::Stroke::new(1.5, palette.paper),
        );
    }
    if let (Some(readout), [first, second]) = (measure.readout(), &screen[..]) {
        let galley = painter.layout_no_wrap(
            readout.text(),
            egui::FontId::proportional(12.0),
            palette.text,
        );
        let middle = first.lerp(*second, 0.5) + egui::vec2(10.0, -10.0 - galley.size().y);
        let frame = egui::Rect::from_min_size(middle, galley.size()).expand(5.0);
        painter.rect(
            frame,
            4.0,
            palette.paper.gamma_multiply(0.92),
            egui::Stroke::new(1.0, palette.text_weak),
            egui::StrokeKind::Inside,
        );
        painter.galley(middle, galley, palette.text);
    }
}

/// Colores lineales de cubo, tapa, álabes, superficie media junto a un sólido
/// y curvas con una paleta.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Styles {
    pieces: [PieceStyle; 4],
    curve: [f32; 4],
}

fn styles_of(palette: &theme::Palette, colours: &pieces::PieceColors) -> Styles {
    let linear = |color: egui::Color32, alpha: f32| {
        let [r, g, b, _] = egui::Rgba::from(color).to_array();
        [r, g, b, alpha]
    };
    let mut pieces = [
        PieceStyle {
            color: linear(palette.text_weak, 1.0),
        },
        PieceStyle {
            color: linear(palette.text_weak, 0.35),
        },
        PieceStyle {
            color: linear(palette.accent, 1.0),
        },
        // La superficie media junto al álabe con espesor: el mismo acento,
        // translúcido.
        PieceStyle {
            color: linear(palette.accent, 0.35),
        },
    ];
    for group in pieces::Group::ALL {
        let style = &mut pieces[group.index()];
        style.color = colours.apply(group, style.color);
    }
    Styles {
        pieces,
        curve: linear(palette.text, 1.0),
    }
}

fn style_of(styles: &Styles, id: PieceId, has_solid: bool) -> PieceStyle {
    // Sin álabe con espesor, la superficie media se ve como los álabes.
    let group = match id {
        PieceId::BladeMean { .. } if !has_solid => pieces::Group::Blades,
        _ => pieces::Group::of(id),
    };
    styles.pieces[group.index()]
}

/// Lee ratón y trackpad sobre el visor y mueve la cámara.
fn apply_gesture(
    ui: &egui::Ui,
    response: &egui::Response,
    rect: egui::Rect,
    camera: &mut Camera,
    bounds: Option<([f32; 3], [f32; 3])>,
) {
    let viewport = [rect.width(), rect.height()];
    // Un gesto que empieza bajo la columna de iconos no es del visor.
    let column: Option<egui::Rect> = ui.data(|data| data.get_temp(tools::column_id()));
    let origin = ui.input(|input| input.pointer.press_origin().or(input.pointer.hover_pos()));
    let list: Option<egui::Rect> = ui.data(|data| data.get_temp(pieces::list_id()));
    let cube: Option<egui::Rect> = ui.data(|data| data.get_temp(cube::cube_id()));
    let pill = pill_rect(ui);
    let panel: Option<egui::Rect> = ui.data(|data| data.get_temp(clip::panel_id()));
    let under_column = origin.is_some_and(|at| {
        [column, list, cube, pill, panel]
            .into_iter()
            .any(|rect| crate::icons::blocked_by_column(at, rect))
    });
    let hovered = response.contains_pointer() && !under_column;
    let mut state = PointerState {
        middle_down: response.dragged_by(egui::PointerButton::Middle) && !under_column,
        middle_double_click: response.double_clicked_by(egui::PointerButton::Middle)
            && !under_column,
        ..PointerState::default()
    };
    let mut trackpad = egui::Vec2::ZERO;
    ui.input(|input| {
        state.ctrl = input.modifiers.ctrl || input.modifiers.command;
        state.shift = input.modifiers.shift;
        if !hovered {
            return;
        }
        for event in &input.events {
            if let egui::Event::MouseWheel { unit, delta, .. } = event {
                match unit {
                    egui::MouseWheelUnit::Point => trackpad += *delta,
                    egui::MouseWheelUnit::Line | egui::MouseWheelUnit::Page => {
                        state.wheel_lines += delta.y;
                    }
                }
            }
        }
        state.pinch = input.zoom_delta();
    });
    state.trackpad_scroll = [trackpad.x, trackpad.y];
    // El arrastre con el botón central, o los dos dedos si no lo hay.
    let motion = if state.middle_down {
        response.drag_delta()
    } else {
        trackpad
    };
    match gesture(&state) {
        Gesture::None => {}
        Gesture::Fit => camera.fit(bounds, viewport),
        Gesture::Orbit => camera.orbit(motion.x, motion.y),
        Gesture::Pan => camera.pan(motion.x, motion.y, viewport),
        Gesture::Zoom => {
            let cursor = response.hover_pos().unwrap_or(rect.center()) - rect.min;
            let factor = state.pinch * ZOOM_PER_LINE.powf(state.wheel_lines);
            camera.zoom_at(factor, [cursor.x, cursor.y], viewport);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Basis, Inputs, compute};
    use hm_design::scene::{PieceId, SCENE_TOLERANCE_FINE_MM};

    fn outcome() -> crate::model::Outcome {
        compute(&Inputs::default(), &Basis::default()).unwrap()
    }

    #[test]
    fn scene_of_the_reference_outcome_has_hub_and_shroud() {
        let scene = scene_of(&outcome(), SCENE_TOLERANCE_FINE_MM).unwrap();
        assert!(scene.piece(PieceId::Hub).is_some());
        assert!(scene.piece(PieceId::Shroud).is_some());
        assert_eq!(scene.tolerance, SCENE_TOLERANCE_FINE_MM);
    }

    /// La vista y el motor (lo que se exportaría) arman la misma escena, con
    /// álabes libres, reglados y 2D.
    #[test]
    fn the_view_and_the_engine_build_the_same_scene() {
        use hm_design::blade_setup::BladeShape;
        for shape in [BladeShape::Free3D, BladeShape::Ruled3D, BladeShape::Free2D] {
            let mut inputs = Inputs::default();
            inputs.blade.shape = shape;
            inputs.blade.streamlines = 5;
            let basis = Basis::default();
            let outcome = compute(&inputs, &basis).unwrap();
            let view = scene_of(&outcome, SCENE_TOLERANCE_FINE_MM).unwrap();
            assert!(
                view.piece(PieceId::BladeMean { index: 0 }).is_some(),
                "{shape:?}: {:?}",
                view.notices
            );
            let built = crate::model::build_project(&inputs, &basis, None, "rodete").unwrap();
            let engine = hm_engine::scene(&built.project, SCENE_TOLERANCE_FINE_MM).unwrap();
            assert_eq!(view.fingerprint(), engine.fingerprint(), "{shape:?}");
        }
    }

    #[test]
    fn visibility_hides_pieces_by_kind() {
        let all = Visibility::default();
        // Sin álabe con espesor, la superficie media sigue a «Álabes», como hoy.
        for id in [
            PieceId::Hub,
            PieceId::Shroud,
            PieceId::BladeMean { index: 4 },
        ] {
            assert!(all.shows(id, false), "{id:?}");
        }
        let no_hub = Visibility {
            hub: false,
            ..Visibility::default()
        };
        assert!(!no_hub.shows(PieceId::Hub, false));
        assert!(no_hub.shows(PieceId::Shroud, false));
        let no_shroud = Visibility {
            shroud: false,
            ..Visibility::default()
        };
        assert!(!no_shroud.shows(PieceId::Shroud, false));
        assert!(no_shroud.shows(PieceId::BladeMean { index: 4 }, false));
        let no_blades = Visibility {
            blades: false,
            ..Visibility::default()
        };
        assert!(!no_blades.shows(PieceId::BladeMean { index: 4 }, false));
        assert!(no_blades.shows(PieceId::Hub, false));
    }

    /// Una pieza con un solo triángulo entre dos esquinas.
    pub(super) fn box_piece(id: PieceId, low: [f64; 3], high: [f64; 3]) -> hm_design::scene::Piece {
        hm_design::scene::Piece {
            id,
            surface: hm_geometry::mesh::TriangleMesh {
                vertices: vec![low, [high[0], low[1], low[2]], high],
                normals: vec![[0.0, 0.0, 1.0]; 3],
                triangles: vec![[0, 1, 2]],
            },
            curves: Vec::new(),
            faces: Vec::new(),
        }
    }

    #[test]
    fn fit_uses_only_the_visible_pieces() {
        let scene = Scene {
            pieces: vec![
                box_piece(PieceId::Hub, [0.0, 0.0, 0.0], [10.0, 10.0, 10.0]),
                box_piece(
                    PieceId::BladeMean { index: 0 },
                    [-50.0, -50.0, -50.0],
                    [100.0, 100.0, 100.0],
                ),
            ],
            notices: Vec::new(),
            tolerance: SCENE_TOLERANCE_FINE_MM,
        };
        let all = visible_bounds(&scene, &Visibility::default()).unwrap();
        assert_eq!(all, ([-50.0; 3], [100.0; 3]));
        let without_blades = Visibility {
            blades: false,
            ..Visibility::default()
        };
        let hub_only = visible_bounds(&scene, &without_blades).unwrap();
        assert_eq!(hub_only, ([0.0; 3], [10.0; 3]));
        let nothing = Visibility {
            hub: false,
            shroud: false,
            blades: false,
            mean: false,
        };
        assert_eq!(visible_bounds(&scene, &nothing), None);
    }

    #[test]
    fn the_notice_strip_lists_every_notice() {
        let scene = Scene {
            pieces: Vec::new(),
            notices: vec![
                SceneNotice {
                    piece: PieceId::Hub,
                    message: "uno".to_string(),
                },
                SceneNotice {
                    piece: PieceId::BladeMean { index: 1 },
                    message: "dos".to_string(),
                },
            ],
            tolerance: SCENE_TOLERANCE_FINE_MM,
        };
        let lines = notice_lines(Some(&scene), None);
        assert_eq!(lines, ["Cubo: uno", "Superficie media 2: dos"]);
        let mut title = None;
        egui::__run_test_ui(|ui| title = notice_strip(ui, &lines));
        assert_eq!(title.as_deref(), Some("Avisos (2)"));
        let mut none = Some(String::new());
        egui::__run_test_ui(|ui| none = notice_strip(ui, &[]));
        assert_eq!(none, None);
    }

    #[test]
    fn sync_rebuilds_only_when_the_inputs_change() {
        let mut view = View3d::new(None);
        let outcome = outcome();
        view.sync(&outcome, false);
        view.sync(&outcome, false);
        assert_eq!(view.builds, 1);
        let mut changed = outcome.clone();
        changed.inputs.meridian.edge_shroud = "0.1".to_string();
        view.sync(&changed, false);
        assert_eq!(view.builds, 2);
    }

    #[test]
    fn a_rebuilt_scene_clears_the_measure() {
        let mut view = View3d::new(None);
        let outcome = outcome();
        view.sync(&outcome, false);
        view.measure.mark(glam::Vec3::ZERO);
        view.measure.mark(glam::Vec3::X);
        assert!(view.measure.readout().is_some());
        // Sin cambiar las entradas la medida se conserva.
        view.sync(&outcome, false);
        assert!(view.measure.readout().is_some());
        let mut changed = outcome.clone();
        changed.inputs.meridian.edge_shroud = "0.1".to_string();
        view.sync(&changed, false);
        assert!(view.measure.points().is_empty());
    }

    #[test]
    fn cutting_does_not_move_the_camera_or_the_fit() {
        let mut view = View3d::new(None);
        let outcome = outcome();
        view.sync(&outcome, false);
        let scene = view.scene.clone().expect("hay escena");
        let camera = view.camera.clone();
        let before = visible_bounds(&scene, &view.visibility);
        view.demo_cut(clip::Clip {
            mode: clip::ClipMode::Axial,
            z_mm: 10.0,
            ..clip::Clip::default()
        });
        // «Encuadrar» sigue usando las piezas visibles enteras, no el trozo cortado.
        assert_eq!(visible_bounds(&scene, &view.visibility), before);
        assert_eq!(view.camera, camera);
        assert!(view.clip.plane().iter().all(|value| value.is_finite()));
    }

    #[test]
    fn an_empty_cut_does_not_panic() {
        let scene = Scene {
            pieces: vec![box_piece(PieceId::Hub, [0.0; 3], [10.0; 3])],
            notices: Vec::new(),
            tolerance: SCENE_TOLERANCE_FINE_MM,
        };
        let nothing = Visibility {
            hub: false,
            shroud: false,
            blades: false,
            mean: false,
        };
        // Todo oculto: sin caja, y sin rango de z el panel pasa a meridional.
        assert_eq!(visible_bounds(&scene, &nothing), None);
        let mut view = View3d::new(None);
        view.demo_cut(clip::Clip {
            mode: clip::ClipMode::Axial,
            z_mm: f32::NAN,
            ..clip::Clip::default()
        });
        assert!(view.clip.plane().iter().all(|value| value.is_finite()));
        let ctx = eframe::egui::Context::default();
        let _ = ctx.run_ui(Default::default(), |ui| {
            let (_, changed) =
                clip::clip_panel(ui, eframe::egui::pos2(300.0, 400.0), &mut view.clip, None);
            assert!(changed, "sin rango axial no es posible");
        });
        assert_eq!(view.clip.mode, clip::ClipMode::Meridional);
    }

    #[test]
    fn dragging_uses_the_coarse_mesh_and_release_the_fine_one() {
        let mut view = View3d::new(None);
        let outcome = outcome();
        view.sync(&outcome, true);
        assert_eq!(
            view.scene.as_ref().unwrap().tolerance,
            SCENE_TOLERANCE_DRAG_MM
        );
        assert!(view.is_preview());
        view.sync(&outcome, false);
        assert_eq!(
            view.scene.as_ref().unwrap().tolerance,
            SCENE_TOLERANCE_FINE_MM
        );
        assert!(!view.is_preview());
    }

    #[test]
    fn a_failed_scene_keeps_the_last_good_one() {
        let mut view = View3d::new(None);
        let good = outcome();
        view.sync(&good, false);
        let before = view.scene.clone().unwrap();
        let mut bad = good.clone();
        bad.inputs.meridian.hub_diameter = "1000 mm".to_string();
        let error = scene_of(&bad, SCENE_TOLERANCE_FINE_MM).unwrap_err();
        view.sync(&bad, false);
        assert_eq!(view.scene.as_ref(), Some(&before));
        let lines = notice_lines(view.scene.as_ref(), view.scene_error.as_deref());
        assert!(lines.contains(&error), "{lines:?}");
    }

    /// Arrastre que pasa por una zona válida y acaba en una que no sale: al
    /// soltar no queda «actualizando» y el lienzo dice que es la anterior.
    #[test]
    fn a_failed_scene_after_a_drag_is_not_a_preview() {
        let mut view = View3d::new(None);
        let good = outcome();
        view.sync(&good, true);
        assert!(view.is_preview());
        assert_eq!(view.stale_note(), None);
        let mut bad = good.clone();
        bad.inputs.meridian.hub_diameter = "1000 mm".to_string();
        let error = scene_of(&bad, SCENE_TOLERANCE_FINE_MM).unwrap_err();
        view.sync(&bad, true);
        view.sync(&bad, false);
        assert!(!view.is_preview());
        assert_eq!(view.stale_note(), Some(format!("escena anterior: {error}")));
    }

    #[test]
    fn a_new_scene_does_not_move_the_camera() {
        let mut view = View3d::new(None);
        let outcome = outcome();
        view.sync(&outcome, false);
        view.camera.orbit(40.0, -25.0);
        let camera = view.camera.clone();
        let mut changed = outcome.clone();
        changed.inputs.meridian.edge_shroud = "0.1".to_string();
        view.sync(&changed, false);
        assert_eq!(view.builds, 2);
        assert_eq!(view.camera, camera);
    }

    /// Una curva de espesor editada en las dos paredes: nodos (x, e en mm).
    fn edited(nodes: &[(f64, f64)]) -> hm_design::blade_thickness::BladeThickness {
        use hm_design::blade_thickness::{BladeThickness, EditedThickness, ThicknessNode};
        let curve: Vec<ThicknessNode> = nodes
            .iter()
            .map(|&(x, e)| ThicknessNode { x, e: e / 1000.0 })
            .collect();
        BladeThickness {
            same: true,
            edited: Some(EditedThickness {
                hub: curve.clone(),
                shroud: curve,
            }),
        }
    }

    fn thick_outcome(
        shape: hm_design::blade_setup::BladeShape,
        thickness: hm_design::blade_thickness::BladeThickness,
    ) -> (Inputs, Outcome) {
        let mut inputs = Inputs::default();
        inputs.blade.shape = shape;
        inputs.blade.streamlines = 5;
        inputs.blade.thickness = thickness;
        let outcome = compute(&inputs, &Basis::default()).unwrap();
        (inputs, outcome)
    }

    /// La vista y el motor arman la misma escena con una curva de espesor
    /// editada, y con ella sale el álabe con espesor.
    #[test]
    fn the_view_and_the_engine_build_the_same_thick_scene() {
        use hm_design::blade_setup::BladeShape;
        let curve = [(0.0, 6.0), (0.5, 7.0), (1.0, 3.0)];
        for shape in [BladeShape::Free3D, BladeShape::Ruled3D] {
            let (inputs, outcome) = thick_outcome(shape, edited(&curve));
            let view = scene_of(&outcome, SCENE_TOLERANCE_FINE_MM).unwrap();
            assert!(has_solid(&view), "{shape:?}: {:?}", view.notices);
            let built =
                crate::model::build_project(&inputs, &Basis::default(), None, "rodete").unwrap();
            let engine = hm_engine::scene(&built.project, SCENE_TOLERANCE_FINE_MM).unwrap();
            assert_eq!(view.fingerprint(), engine.fingerprint(), "{shape:?}");
        }
    }

    #[test]
    fn the_mean_surface_is_hidden_when_the_blade_has_thickness() {
        let mean = PieceId::BladeMean { index: 0 };
        let blade = PieceId::Blade { index: 0 };
        let by_default = Visibility::default();
        assert!(
            !by_default.mean,
            "la superficie media va oculta por defecto"
        );
        assert!(by_default.shows(blade, true));
        assert!(!by_default.shows(mean, true));
        // La casilla «Superficie media» la enseña junto al sólido.
        let with_mean = Visibility {
            mean: true,
            ..Visibility::default()
        };
        assert!(with_mean.shows(mean, true));
        assert!(with_mean.shows(blade, true));
    }

    #[test]
    fn the_mean_surface_shows_when_the_solid_fails() {
        use hm_design::blade_setup::BladeShape;
        // 60 mm en el nodo central: el álabe con espesor no se construye.
        let (_, outcome) = thick_outcome(
            BladeShape::Free3D,
            edited(&[(0.0, 6.0), (0.5, 60.0), (1.0, 3.0)]),
        );
        let scene = scene_of(&outcome, SCENE_TOLERANCE_FINE_MM).unwrap();
        assert!(!has_solid(&scene));
        assert!(
            scene
                .notices
                .iter()
                .any(|notice| notice.piece == PieceId::Blade { index: 0 }),
            "{:?}",
            scene.notices
        );
        // Sin sólido, la superficie media sigue a «Álabes» y se ve como hoy.
        let visibility = Visibility::default();
        let mean = PieceId::BladeMean { index: 0 };
        assert!(scene.piece(mean).is_some());
        assert!(visibility.shows(mean, has_solid(&scene)));
        let no_blades = Visibility {
            blades: false,
            ..visibility
        };
        assert!(!no_blades.shows(mean, has_solid(&scene)));
    }

    #[test]
    fn fit_ignores_the_hidden_mean_surface() {
        let scene = Scene {
            pieces: vec![
                box_piece(PieceId::Hub, [0.0, 0.0, 0.0], [10.0, 10.0, 10.0]),
                box_piece(
                    PieceId::BladeMean { index: 0 },
                    [-50.0, -50.0, -50.0],
                    [100.0, 100.0, 100.0],
                ),
                box_piece(
                    PieceId::Blade { index: 0 },
                    [1.0, 1.0, 1.0],
                    [20.0, 20.0, 20.0],
                ),
            ],
            notices: Vec::new(),
            tolerance: SCENE_TOLERANCE_FINE_MM,
        };
        let fitted = visible_bounds(&scene, &Visibility::default()).unwrap();
        assert_eq!(fitted, ([0.0; 3], [20.0; 3]));
        let with_mean = Visibility {
            mean: true,
            ..Visibility::default()
        };
        assert_eq!(
            visible_bounds(&scene, &with_mean).unwrap(),
            ([-50.0; 3], [100.0; 3])
        );
    }

    #[test]
    fn the_blades_checkbox_hides_the_thick_blades() {
        let blade = PieceId::Blade { index: 3 };
        let no_blades = Visibility {
            blades: false,
            ..Visibility::default()
        };
        assert!(!no_blades.shows(blade, true));
        assert!(no_blades.shows(PieceId::Hub, true));
        // Con «Álabes» apagado la superficie media sigue a su propia casilla.
        let only_mean = Visibility {
            blades: false,
            mean: true,
            ..Visibility::default()
        };
        assert!(!only_mean.shows(blade, true));
        assert!(only_mean.shows(PieceId::BladeMean { index: 3 }, true));
    }

    /// `cargo test --release scene_timing -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn scene_timing() {
        use hm_design::blade_edges::{BladeEdges, LeadingKind, TrailingKind};
        use hm_design::blade_setup::BladeShape;
        let mut inputs = Inputs::default();
        inputs.blade.shape = BladeShape::Free3D;
        let first = compute(&inputs, &Basis::default()).unwrap();
        let r = &first.result;
        let (_, e, _) = hm_design::mechanics::blade_thicknesses(
            r.selection.blade_count,
            r.u2.si,
            r.nq,
            r.d2.si,
        )
        .unwrap();
        let e1 = e / 2.0;
        // Entrada y salida: romo y recortada, la nariz de elipse con la salida
        // limada por succión, y el afilado con la elipse de salida.
        for (kind, tail) in [
            (LeadingKind::Blunt, TrailingKind::Cut),
            (LeadingKind::Ellipse, TrailingKind::Cut),
            (LeadingKind::Wedge, TrailingKind::Cut),
            (LeadingKind::Blunt, TrailingKind::FiledSuction),
            (LeadingKind::Ellipse, TrailingKind::FiledSuction),
            (LeadingKind::Wedge, TrailingKind::Ellipse),
        ] {
            inputs.blade.edges = BladeEdges::default()
                .with_leading_kind(kind, e, e)
                .with_trailing_kind(tail, e1, e1);
            let outcome = compute(&inputs, &Basis::default()).unwrap();
            for (name, tolerance) in [
                ("fina", SCENE_TOLERANCE_FINE_MM),
                ("arrastre", SCENE_TOLERANCE_DRAG_MM),
            ] {
                scene_of(&outcome, tolerance).unwrap();
                let start = std::time::Instant::now();
                for _ in 0..20 {
                    scene_of(&outcome, tolerance).unwrap();
                }
                let ms = start.elapsed().as_secs_f64() * 1000.0 / 20.0;
                println!("scene_of {kind:?}+{tail:?} {name} ({tolerance} mm): {ms:.2} ms");
            }
        }
    }

    #[test]
    fn without_a_render_state_the_view_reports_it() {
        let mut view = View3d::new(None);
        assert!(view.gpu_error.is_some());
        let outcome = outcome();
        view.sync(&outcome, false);
        egui::__run_test_ui(|ui| view.show(ui));
    }
}
