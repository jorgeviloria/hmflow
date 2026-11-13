//! Pestaña Meridiano: el corte meridional, dibujado desde `MeridionalModel`,
//! con cada tapa como Bézier de 5 puntos que se edita arrastrando P1, P2 y P3
//! (P2 dentro del rectángulo de los extremos y los brazos de inicio y final con
//! su ángulo y su longitud) o escribiendo las cotas en el modal «Editar cotas».
//! El dibujo ocupa toda la pestaña, con una columna de iconos encima.

use eframe::egui;
use egui::{Color32, RichText};
use egui_plot::{Plot, PlotPoint, Points};

use crate::chart::{self, AxisTitle, Series, ShowChart};
use crate::chart_export::{self, Exportable};
use crate::curves::line;
use crate::icons::{self, COLUMN_MARGIN, COLUMN_PAD, TOOL_GAP, TOOL_SIZE, blocked_by_column};
use crate::settings::{ToolbarStyle, UnitPrefs};
use hm_design::meridian::{
    AUTO_END_ANGLE, AUTO_START_ANGLE, CUT_NAME, ChannelStation, ControlPoint, EdgeMode, HubCutEdit,
    MeridianEdits, MeridionalModel, Moved, Wall, meridional_model, meridional_model_with,
};
use hm_design::{DesignError, DesignResult};
use hm_project::{Meridian, MeridianWall};

use crate::meridian_cotas::Group;
use crate::meridian_cotas_modal::{Draft, Outcome as CotasOutcome, cotas_modal};
use crate::meridian_segments::{Dimension, NodeDimensions};
use crate::model::Outcome;
use crate::theme::{self, Palette};
use crate::unit_field::{Empty, FieldView, Magnitude, Spec, unit_field};

/// Color de cada curva del corte, los de CFturbo: tapa delantera en verde,
/// cubo en azul y los bordes en negro y gris oscuro. Una curva sin color
/// asignado se dibuja igual, en gris: no desaparece.
pub(super) fn meridian_color(p: &Palette, name: &str) -> Color32 {
    match name {
        "Tapa delantera" => p.shroud,
        "Tapa trasera" => p.hub,
        "Borde de ataque" => p.leading_edge,
        "Borde de salida" => p.trailing_edge,
        CUT_NAME => p.cut,
        _ => p.construction,
    }
}

/// Color del texto de una cota: las que se pueden escribir, en el color de la
/// selección.
fn dimension_text_colour(p: &Palette, writable: bool) -> Color32 {
    if writable { p.accent } else { p.dimension_text }
}

/// Grosor de cada curva del corte: las tapas más gruesas que los bordes.
fn meridian_width(name: &str) -> f32 {
    match name {
        "Tapa delantera" | "Tapa trasera" | CUT_NAME => 2.6,
        _ => 2.0,
    }
}

/// Distancia en píxeles a la que un clic agarra un punto de control.
const GRAB_PIXELS: f32 = 12.0;
/// A cuántos píxeles de otro punto la z o la r se pegan a él.
const SNAP_PIXELS: f32 = 6.0;

/// Lo que se dibuja de las cotas.
#[derive(Debug, Default, PartialEq)]
struct Dimensioning {
    /// Líneas de referencia nombradas (dS, dH, d2 y el eje): su r y su nombre.
    /// Cruzan todo el lienzo, así que no llevan extremos.
    references: Vec<(f64, String)>,
    /// Líneas de extensión y de cota.
    lines: Vec<Vec<[f64; 2]>>,
    /// Flechas cerradas: la punta y la dirección (vector unitario). Su tamaño
    /// es de pantalla, no del dibujo.
    arrows: Vec<([f64; 2], [f64; 2])>,
    /// De dónde nace cada cota, con un circulito hueco.
    origins: Vec<[f64; 2]>,
    /// Valores: el punto medio de su línea de cota, el texto, si va girado
    /// (las cotas verticales se leen de abajo arriba) y, si se puede escribir
    /// encima, qué cota del punto del contorno cambia.
    texts: Vec<([f64; 2], String, bool, Option<Dimension>)>,
}

/// Cotas al estilo de CFturbo (todas en mm). Las líneas de referencia llevan el
/// nombre del diámetro: dS la de la tapa delantera a la entrada, dH la del cubo
/// y d2 la de la salida, más el eje. Del punto seleccionado `at`, su z desde
/// el borde de ataque, con la línea de cota bajo el eje, y su r desde el eje,
/// con la línea de cota a la derecha de todo el dibujo; cada una con líneas de
/// extensión, un circulito donde nace, una flecha en el punto y el valor.
/// La cota radial es el diámetro, Ø = 2·r, como en el plano de fabricación.
///
/// Si se acota un punto del contorno mecánico (`node`), sus valores se
/// pueden escribir encima.
fn dimensioning(
    model: &MeridionalModel,
    at: [f64; 2],
    node: Option<&NodeDimensions>,
) -> Dimensioning {
    let p = &model.params;
    let (r1, r2) = (p.shroud.points[0][1], p.shroud.points[4][1]);
    let ri = p.d1i / 2.0;
    let z_max = p.hub.points[4][0];
    let gap = 0.08 * r2;
    let mut out = Dimensioning::default();
    // Con dH = 0 el cubo va sobre el eje y las dos referencias coinciden: un solo rótulo.
    let hub_on_axis = ri < 1e-6;
    out.references
        .push((0.0, if hub_on_axis { "eje, dH" } else { "eje" }.to_string()));
    out.references.push((r1, "dS".to_string()));
    out.references.push((r2, "d2".to_string()));
    if !hub_on_axis {
        out.references.push((ri, "dH".to_string()));
    }
    // z: línea de cota bajo el eje.
    let y = -gap;
    let toward = |value: f64| if value >= 0.0 { 1.0 } else { -1.0 };
    out.lines.push(vec![[0.0, 0.0], [0.0, y - 0.3 * gap]]);
    out.lines.push(vec![[at[0], at[1]], [at[0], y - 0.3 * gap]]);
    out.lines.push(vec![[0.0, y], [at[0], y]]);
    out.origins.push([0.0, y]);
    out.arrows.push(([at[0], y], [toward(at[0]), 0.0]));
    let writable = |kind: Dimension| node.is_some().then_some(kind);
    out.texts.push((
        [at[0] / 2.0, y],
        format!("{:.3}", at[0]),
        false,
        writable(Dimension::Z),
    ));
    // r: línea de cota a la derecha de todo el dibujo.
    let x = z_max + 2.0 * gap;
    out.lines.push(vec![[at[0], at[1]], [x + 0.3 * gap, at[1]]]);
    out.lines.push(vec![[x, 0.0], [x, at[1]]]);
    out.origins.push([x, 0.0]);
    out.arrows.push(([x, at[1]], [0.0, toward(at[1])]));
    out.texts.push((
        [x, at[1] / 2.0],
        format!("Ø{:.3}", 2.0 * at[1]),
        true,
        writable(Dimension::Diameter),
    ));
    out
}

/// Valor de una cota que se escribe con un clic encima.
/// Tamaño de pantalla (píxeles) de la flecha: largo y medio ancho.
const ARROW_LENGTH: f32 = 11.0;
const ARROW_HALF_WIDTH: f32 = 3.5;
/// Tamaño de letra de las cotas y de los nombres de las referencias.
const DIMENSION_FONT: f32 = 14.0;

/// Un texto del dibujo: se pinta al final, cuando el lienzo ya terminó, para
/// que no lo tape el fondo.
struct Label {
    /// Dónde, en coordenadas del dibujo, más `offset` píxeles.
    position: [f64; 2],
    offset: egui::Vec2,
    text: String,
    anchor: egui::Align2,
    /// Radianes en el sentido del reloj.
    angle: f32,
    colour: Color32,
}

fn paint_labels(ui: &egui::Ui, transform: &egui_plot::PlotTransform, labels: &[Label]) {
    let painter = ui.painter().with_clip_rect(*transform.frame());
    for label in labels {
        let screen = transform
            .position_from_point(&PlotPoint::new(label.position[0], label.position[1]))
            + label.offset;
        let galley = painter.layout_no_wrap(
            label.text.clone(),
            egui::FontId::proportional(DIMENSION_FONT),
            label.colour,
        );
        let origin = screen - label.anchor.pos_in_rect(&galley.rect).to_vec2();
        painter.add(
            egui::epaint::TextShape::new(origin, galley, label.colour)
                .with_angle_and_anchor(label.angle, label.anchor),
        );
    }
}

/// Una flecha cerrada, estrecha, de tamaño de pantalla, con la punta en `tip`.
fn draw_arrow(plot_ui: &mut egui_plot::PlotUi<'_>, tip: [f64; 2], direction: [f64; 2]) {
    let pal = theme::palette(plot_ui.ctx());
    let transform = *plot_ui.transform();
    let tip_px = transform.position_from_point(&PlotPoint::new(tip[0], tip[1]));
    // Las y de pantalla crecen hacia abajo.
    let forward = egui::vec2(direction[0] as f32, -direction[1] as f32);
    let side = egui::vec2(-forward.y, forward.x);
    let at = |back: f32, across: f32| -> [f64; 2] {
        let value = transform.value_from_position(tip_px - forward * back + side * across);
        [value.x, value.y]
    };
    plot_ui.polygon(
        egui_plot::Polygon::new(
            "Cotas",
            vec![
                at(ARROW_LENGTH, ARROW_HALF_WIDTH),
                at(0.0, 0.0),
                at(ARROW_LENGTH, -ARROW_HALF_WIDTH),
            ],
        )
        .fill_color(pal.dimension)
        .stroke(egui::Stroke::new(0.5, pal.dimension)),
    );
}

/// Cuántos círculos de área se dibujan, repartidos por la línea media.
const AREA_CIRCLES: usize = 24;

/// Rango de RDs de Gülich, en veces b1 (ec. 7.2, p. 416).
const RDS_RANGE: (f64, f64) = (0.6, 0.8);

/// Pasos que se recuerdan para deshacer.
const HISTORY_STEPS: usize = 200;

/// Cambios seguidos a menos de esto (segundos) forman un solo paso: un
/// arrastre o una cifra tras otra se deshacen de una vez.
const HISTORY_GAP: f64 = 0.6;

/// Deshacer y rehacer de lo editado en el meridiano. Guarda copias de
/// `[meridian]`; si el archivo se abre o se cambia desde fuera, empieza de nuevo.
#[derive(Debug, Default)]
pub(super) struct History {
    /// Lo que había al final del fotograma anterior.
    last: Meridian,
    undo: Vec<Meridian>,
    redo: Vec<Meridian>,
    /// Instante, en segundos, del último cambio.
    last_change: f64,
}

impl History {
    /// Lo editado cambió por otra vía que no es esta pestaña: se olvida lo anterior.
    pub(super) fn follow(&mut self, now: &Meridian) {
        if *now != self.last {
            self.last = now.clone();
            self.undo.clear();
            self.redo.clear();
        }
    }

    /// Lo editado pasó de `before` a `after` por una consecuencia de un cambio
    /// ya anotado (las cotas que mandan): si iba al día, sigue al día.
    pub(super) fn amend(&mut self, before: &Meridian, after: &Meridian) {
        if self.last == *before {
            self.last = after.clone();
        }
    }

    /// Anota un cambio hecho en la pestaña, en el instante `time`.
    pub(super) fn record(&mut self, now: &Meridian, time: f64) {
        if time - self.last_change > HISTORY_GAP || self.undo.is_empty() {
            self.undo.push(self.last.clone());
            if self.undo.len() > HISTORY_STEPS {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.last_change = time;
        self.last = now.clone();
    }

    pub(super) fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Vuelve al paso anterior; `false` si no hay.
    pub(super) fn undo(&mut self, boxes: &mut Meridian) -> bool {
        let Some(previous) = self.undo.pop() else {
            return false;
        };
        self.redo.push(std::mem::replace(boxes, previous));
        self.last = boxes.clone();
        self.last_change = f64::NEG_INFINITY;
        true
    }

    /// Rehace el paso deshecho; `false` si no hay.
    fn redo(&mut self, boxes: &mut Meridian) -> bool {
        let Some(next) = self.redo.pop() else {
            return false;
        };
        self.undo.push(std::mem::replace(boxes, next));
        self.last = boxes.clone();
        self.last_change = f64::NEG_INFINITY;
        true
    }
}

/// Lo que devuelve la pestaña del meridiano.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct ViewOutcome {
    /// Se cambió algo escrito en `[meridian]`.
    pub(super) edited: bool,
    /// Se pidió abrir la pestaña «Lecturas» (clic en la franja de avisos).
    pub(super) goto_readings: bool,
}

/// Las herramientas de la columna de iconos, de arriba abajo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tool {
    Undo,
    Redo,
    Fit,
    Streamlines,
    EditCotas,
    Graphs,
    ResetAll,
}

impl Tool {
    fn icon(self) -> &'static str {
        match self {
            Tool::Undo => icons::UNDO,
            Tool::Redo => icons::REDO,
            Tool::Fit => icons::FIT,
            Tool::Streamlines => icons::STREAMLINES,
            Tool::EditCotas => icons::EDIT_COTAS,
            Tool::Graphs => icons::GRAPHS,
            Tool::ResetAll => icons::RESET_ALL,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Tool::Undo => "Deshacer",
            Tool::Redo => "Rehacer",
            Tool::Fit => "Encuadrar",
            Tool::Streamlines => "Líneas de corriente",
            Tool::EditCotas => "Editar cotas",
            Tool::Graphs => "Gráficas del canal",
            Tool::ResetAll => "Todo del motor",
        }
    }

    fn help(self) -> &'static str {
        match self {
            Tool::Undo => "Deshacer (Ctrl+Z)",
            Tool::Redo => "Rehacer (Mayús+Ctrl+Z)",
            Tool::Fit => "Encuadrar el corte en el lienzo",
            Tool::Streamlines => {
                "Líneas de corriente: las líneas de igual caudal entre el cubo y la tapa y su \
                 corte con el borde de ataque. Pasa el ratón por un corte para leer su β1B."
            }
            Tool::EditCotas => "Editar cotas: las cotas del meridiano por tramo, en una ventana",
            Tool::Graphs => {
                "Gráficas del canal: área, velocidad meridional y curvatura de las tapas, en una ventana"
            }
            Tool::ResetAll => "Todo del motor: vacía todas las cotas (se deshace con Ctrl+Z)",
        }
    }
}

/// Cada herramienta con si está habilitada y si está activa (encendida).
fn tools(history: &History, boxes: &Meridian, streamlines_on: bool) -> [(Tool, bool, bool); 7] {
    [
        (Tool::Undo, history.can_undo(), false),
        (Tool::Redo, history.can_redo(), false),
        (Tool::Fit, true, false),
        (Tool::Streamlines, true, streamlines_on),
        (Tool::EditCotas, true, false),
        (Tool::Graphs, true, false),
        (Tool::ResetAll, !boxes.is_empty(), false),
    ]
}

/// Lo que ocupan las etiquetas del eje vertical, a la izquierda del lienzo.
const AXIS_LABELS: f32 = 48.0;

/// Dónde cae la columna de iconos dentro del área del lienzo: arriba a la
/// izquierda, con un margen.
fn column_rect(area: egui::Rect) -> egui::Rect {
    let count = 7.0;
    let size = egui::vec2(
        TOOL_SIZE + 2.0 * COLUMN_PAD,
        count * TOOL_SIZE + (count - 1.0) * TOOL_GAP + 2.0 * COLUMN_PAD,
    );
    egui::Rect::from_min_size(
        area.min + egui::vec2(AXIS_LABELS + COLUMN_MARGIN, COLUMN_MARGIN),
        size,
    )
}

/// Dónde guarda egui, por fotograma, el rectángulo de la columna de iconos,
/// para que arrastrar bajo ella no agarre un nodo.
fn column_id() -> egui::Id {
    egui::Id::unique("meridian_icon_column")
}

/// Pinta la columna de iconos y devuelve la herramienta pulsada, si hay.
fn icon_column(
    ui: &mut egui::Ui,
    column: egui::Rect,
    tools: &[(Tool, bool, bool)],
) -> Option<Tool> {
    let mut pressed = None;
    ui.scope_builder(egui::UiBuilder::new().max_rect(column), |ui| {
        egui::Frame::NONE
            .fill(ui.visuals().window_fill)
            .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
            .corner_radius(6.0)
            .inner_margin(COLUMN_PAD)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = TOOL_GAP;
                for &(tool, enabled, selected) in tools {
                    let button =
                        icons::icon_button(ui, tool.icon(), tool.label(), ToolbarStyle::IconsOnly)
                            .min_size(egui::vec2(TOOL_SIZE, TOOL_SIZE))
                            .selected(selected);
                    let response = ui.add_enabled(enabled, button);
                    if response.on_hover_text(tool.help()).clicked() {
                        pressed = Some(tool);
                    }
                }
            });
    });
    pressed
}

/// El texto de la franja de avisos, o `None` si no hay ninguno.
fn strip_text(count: usize) -> Option<String> {
    match count {
        0 => None,
        1 => Some("1 aviso del meridiano — ver Lecturas".to_string()),
        n => Some(format!("{n} avisos del meridiano — ver Lecturas")),
    }
}

/// Alto de la franja de avisos cuando se pinta.
const STRIP_HEIGHT: f32 = 26.0;

/// Pinta la franja y devuelve si se pulsó.
fn warnings_strip(ui: &mut egui::Ui, text: &str) -> bool {
    let warn = ui.visuals().warn_fg_color;
    ui.add_sized(
        [ui.available_width(), STRIP_HEIGHT],
        egui::Button::new(RichText::new(text).color(warn)).frame(false),
    )
    .on_hover_text("Abrir la pestaña Lecturas")
    .clicked()
}

/// Deja sitio a la columna de iconos por la izquierda de los límites de
/// encuadre: `left_px` píxeles de un lienzo de `plot_width` píxeles.
fn with_left_room(
    (min, max): ([f64; 2], [f64; 2]),
    plot_width: f32,
    left_px: f32,
) -> ([f64; 2], [f64; 2]) {
    let share = f64::from(left_px / plot_width.max(left_px + 1.0));
    let extra = (max[0] - min[0]) * share / (1.0 - share);
    ([min[0] - extra, min[1]], max)
}

/// La pestaña del meridiano: el dibujo a todo el área con la columna de
/// iconos encima. Atajos Cmd/Ctrl+Z, Mayús+Cmd+Z y Cmd+Y (no actúan mientras
/// se escribe en una caja, que tiene el suyo).
pub(super) fn meridian_view(
    ui: &mut egui::Ui,
    outcome: &Outcome,
    boxes: &mut Meridian,
    history: &mut History,
    cotas: &mut Option<Draft>,
) -> ViewOutcome {
    use egui::{Key, KeyboardShortcut, Modifiers};
    history.follow(boxes);
    let typing = ui.memory(|memory| memory.focused().is_some());
    let (redo_keys, undo_key) = ui.input_mut(|input| {
        let redo = !typing
            && (input.consume_shortcut(&KeyboardShortcut::new(
                Modifiers::COMMAND | Modifiers::SHIFT,
                Key::Z,
            )) || input.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::Y)));
        let undo =
            !typing && input.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::Z));
        (redo, undo)
    });
    let mut result = ViewOutcome::default();
    if undo_key && history.undo(boxes) {
        result.edited = true;
    }
    if redo_keys && history.redo(boxes) {
        result.edited = true;
    }
    let column = column_rect(ui.available_rect_before_wrap());
    ui.data_mut(|data| data.insert_temp(column_id(), column));
    let (changed, goto_readings) =
        meridian_edit(ui, outcome, boxes, column.width() + COLUMN_MARGIN);
    if changed {
        history.record(boxes, ui.input(|input| input.time));
        result.edited = true;
    }
    result.goto_readings = goto_readings;
    let streamlines_on = streamlines_layer_on(ui.ctx());
    let state = tools(history, boxes, streamlines_on);
    match icon_column(ui, column, &state) {
        Some(Tool::Undo) => result.edited |= history.undo(boxes),
        Some(Tool::Redo) => result.edited |= history.redo(boxes),
        Some(Tool::Fit) => ui.data_mut(|data| data.remove::<bool>(fit_id())),
        Some(Tool::Streamlines) => {
            ui.data_mut(|data| data.insert_temp(streamlines_layer_id(), !streamlines_on));
        }
        Some(Tool::EditCotas) => *cotas = Some(Draft::open(boxes, Group::Entry)),
        Some(Tool::Graphs) => ui.data_mut(|data| {
            data.insert_temp(open_graph_id(), 0u8);
        }),
        Some(Tool::ResetAll) => {
            *boxes = Meridian::default();
            history.record(boxes, ui.input(|input| input.time));
            result.edited = true;
        }
        None => {}
    }
    if let Some(draft) = cotas.as_mut() {
        let auto = meridional_model(&outcome.result).ok();
        let current = model_or_uncut(&outcome.result, &hm_engine::meridian_edits_of(draft.work()))
            .ok()
            .map(|(model, _)| model);
        match cotas_modal(ui.ctx(), draft, auto.as_ref(), current.as_ref()) {
            CotasOutcome::Open => {}
            CotasOutcome::Cancel => *cotas = None,
            CotasOutcome::Apply => {
                if let Some(draft) = cotas.take() {
                    result.edited |=
                        apply_draft(boxes, history, draft, ui.input(|input| input.time));
                }
            }
        }
    }
    // El modal de las gráficas del canal, si se abrió con su herramienta.
    if let Ok(model) = model_of(outcome, boxes) {
        channel_graph_modal(ui.ctx(), &model, outcome.result.qth.si);
    }
    result
}

/// Dónde guarda egui si el corte ya se encuadró.
fn fit_id() -> egui::Id {
    egui::Id::unique("meridian_fitted")
}

/// Escribe el borrador en el diseño como **un** paso de deshacer. Devuelve si
/// cambió algo.
fn apply_draft(boxes: &mut Meridian, history: &mut History, draft: Draft, time: f64) -> bool {
    let Some(applied) = draft.applied() else {
        return false;
    };
    *boxes = applied;
    history.record(boxes, time);
    true
}

/// Dónde vive, en la memoria temporal de egui, si la capa «Líneas de
/// corriente» está encendida. No va al `.hmf` ni al deshacer.
pub(super) fn streamlines_layer_id() -> egui::Id {
    egui::Id::unique("meridian_streamlines_layer")
}

/// La capa está encendida mientras no se apague.
fn streamlines_layer_on(ctx: &egui::Context) -> bool {
    ctx.data(|data| data.get_temp::<bool>(streamlines_layer_id()))
        .unwrap_or(true)
}

/// Dibuja la capa: las líneas intermedias, finas, y un punto en el corte de
/// cada línea con el borde de ataque. Devuelve el texto del corte que queda
/// bajo el puntero, si hay alguno. No agarra nada ni cambia ningún gesto.
fn draw_streamlines(
    plot_ui: &mut egui_plot::PlotUi<'_>,
    layer: &crate::blade_inlet::StreamlineLayer,
) -> Option<String> {
    let pal = theme::palette(plot_ui.ctx());
    for points in &layer.inner {
        plot_ui.line(line("Línea de corriente", points.clone(), pal.construction).width(1.0));
    }
    let cuts: Vec<[f64; 2]> = layer.cuts.iter().map(|(at, _)| *at).collect();
    plot_ui.points(
        Points::new("Corte con el borde de ataque", cuts.clone())
            .radius(3.0)
            .color(pal.marker),
    );
    let pointer = plot_ui.screen_from_plot(plot_ui.pointer_coordinate()?);
    let on_screen: Vec<[f32; 2]> = cuts
        .iter()
        .map(|at| {
            let at = plot_ui.screen_from_plot(PlotPoint::new(at[0], at[1]));
            [at.x, at.y]
        })
        .collect();
    crate::blade_inlet::nearest_cut(&on_screen, [pointer.x, pointer.y], GRAB_PIXELS)
        .map(|index| layer.cuts[index].1.clone())
}

/// El borde de ataque de la reglada, discontinuo, con su desvío máximo en el
/// punto medio. Solo lectura.
fn draw_ruled_edge(
    plot_ui: &mut egui_plot::PlotUi<'_>,
    layer: &crate::blade_inlet::RuledEdgeLayer,
    labels: &mut Vec<Label>,
) {
    let pal = theme::palette(plot_ui.ctx());
    plot_ui.line(
        line("Borde de la reglada", layer.edge.clone(), pal.construction)
            .width(1.5)
            .style(egui_plot::LineStyle::dashed_loose()),
    );
    if let Some(middle) = layer.edge.get(layer.edge.len() / 2) {
        labels.push(Label {
            position: *middle,
            offset: egui::vec2(6.0, -6.0),
            text: format!(
                "Borde de la reglada · desvío máx. {:.1} mm",
                layer.max_gap_mm
            ),
            anchor: egui::Align2::LEFT_BOTTOM,
            angle: 0.0,
            colour: pal.text_weak,
        });
    }
}

/// La chincheta de CFturbo: blanca con contorno gris, la punta de la aguja en
/// `tip` y la cabeza arriba a la derecha. Se dibuja en píxeles, así que no
/// cambia de tamaño al acercar o alejar el dibujo.
fn draw_pin(plot_ui: &mut egui_plot::PlotUi<'_>, tip: [f64; 2]) {
    let pal = theme::palette(plot_ui.ctx());
    let transform = *plot_ui.transform();
    let origin = transform.position_from_point(&PlotPoint::new(tip[0], tip[1]));
    // `along` va de la punta a la cabeza y `across` es perpendicular.
    let along = egui::vec2(0.7, -0.7);
    let across = egui::vec2(0.7, 0.7);
    let at = |forward: f32, side: f32| -> [f64; 2] {
        let value = transform.value_from_position(origin + along * forward + across * side);
        [value.x, value.y]
    };
    let grey = pal.dimension;
    plot_ui.line(line("Chincheta", vec![at(0.0, 0.0), at(10.0, 0.0)], grey).width(1.2));
    // El collar, el cuerpo que se ensancha y la tapa.
    let parts = [
        vec![at(9.0, -5.0), at(11.0, -5.0), at(11.0, 5.0), at(9.0, 5.0)],
        vec![at(11.0, -2.5), at(18.0, -4.0), at(18.0, 4.0), at(11.0, 2.5)],
        vec![at(18.0, -5.5), at(21.0, -5.5), at(21.0, 5.5), at(18.0, 5.5)],
    ];
    for part in parts {
        plot_ui.polygon(
            egui_plot::Polygon::new("Chincheta", part)
                .fill_color(pal.paper)
                .stroke(egui::Stroke::new(1.0, grey)),
        );
    }
}

/// El modelo con las ediciones. Si falla por el recorte del cubo, el modelo
/// sin recorte (el perfil hidráulico no cambia por él) y el error del recorte;
/// un error que no es del recorte se devuelve tal cual.
pub(super) fn model_or_uncut(
    result: &DesignResult,
    edits: &MeridianEdits,
) -> Result<(MeridionalModel, Option<String>), DesignError> {
    match meridional_model_with(result, edits) {
        Ok(model) => Ok((model, None)),
        Err(error) if edits.hub_cut.is_active() => {
            let plain = MeridianEdits {
                hub_cut: HubCutEdit::default(),
                ..*edits
            };
            let model = meridional_model_with(result, &plain)?;
            Ok((model, Some(error.to_string())))
        }
        Err(error) => Err(error),
    }
}

/// Dibuja el corte a todo el área y deja agarrar y arrastrar los puntos.
/// Devuelve si cambió algo y si se pidió ir a «Lecturas». `left_px` es lo que
/// ocupa la columna de iconos por la izquierda.
fn meridian_edit(
    ui: &mut egui::Ui,
    outcome: &Outcome,
    boxes: &mut Meridian,
    left_px: f32,
) -> (bool, bool) {
    let pal = theme::palette(ui.ctx());
    let auto = meridional_model(&outcome.result);
    let edits = hm_engine::meridian_edits_of(boxes);
    // El visor no calcula: dibuja el mismo modelo que se exporta.
    let model = match model_or_uncut(&outcome.result, &edits) {
        Ok((model, _)) => model,
        Err(error) => {
            ui.centered_and_justified(|ui| {
                ui.label(
                    RichText::new(format!("Sin meridiano: {error}."))
                        .color(ui.visuals().error_fg_color),
                );
            });
            return (false, false);
        }
    };
    let strip = strip_text(model.diagnostics().len());
    // El espesor de pared de las tapas del rodete cerrado (Gülich T14.3.4), en
    // mm, para proponer el contorno del cubo. Sin mecánica no hay propuesta.
    let wall_thickness = outcome
        .mechanics
        .as_ref()
        .ok()
        .map(|mech| mech.shroud_thickness * 1000.0);
    let engine = (edits != MeridianEdits::default())
        .then_some(auto.ok())
        .flatten();
    // La capa va sobre el modelo que se dibuja, para que siga a un arrastre.
    let streamlines = streamlines_layer_on(ui.ctx())
        .then(|| crate::blade_inlet::streamline_layer(outcome, &model))
        .flatten();
    // El borde de la reglada se enseña siempre que la forma sea esa: es parte
    // del resultado, no una capa opcional.
    let ruled_edge = crate::blade_inlet::ruled_edge_layer(outcome, &model);
    let strip_height = if strip.is_some() { STRIP_HEIGHT } else { 0.0 };
    let mut changed = false;
    ui.scope(|ui| {
        ui.visuals_mut().extreme_bg_color = pal.paper;
        let mut labels = Vec::new();
        let mut hovered_cut = None;
        let plot_width = ui.available_width();
        let plot = Plot::new("meridian")
            .data_aspect(1.0)
            .grid_color(pal.grid)
            .allow_drag(false)
            .height(ui.available_height() - strip_height)
            .show(ui, |plot_ui| {
                // Al abrir (o con «Encuadrar») el corte llena el lienzo.
                let fitted = plot_ui.ctx().data(|data| data.get_temp::<bool>(fit_id()));
                if fitted != Some(true)
                    && let Some(bounds) = section_bounds(&model, boxes)
                {
                    let (min, max) = with_left_room(bounds, plot_width, left_px);
                    plot_ui.set_plot_bounds(egui_plot::PlotBounds::from_min_max(min, max));
                    plot_ui
                        .ctx()
                        .data_mut(|data| data.insert_temp(fit_id(), true));
                }
                changed |= draw_section(
                    plot_ui,
                    &model,
                    engine.as_ref(),
                    boxes,
                    &mut labels,
                    wall_thickness,
                );
                if let Some(layer) = &streamlines {
                    hovered_cut = draw_streamlines(plot_ui, layer);
                }
                if let Some(layer) = &ruled_edge {
                    draw_ruled_edge(plot_ui, layer, &mut labels);
                }
            });
        paint_labels(ui, &plot.transform, &labels);
        if let Some(text) = hovered_cut {
            plot.response.on_hover_text_at_pointer(text);
        }
    });
    let goto = strip.is_some_and(|text| warnings_strip(ui, &text));
    (changed, goto)
}

/// El meridiano de lo escrito en `boxes`, o por qué no lo hay.
fn model_of(outcome: &Outcome, boxes: &Meridian) -> Result<MeridionalModel, String> {
    model_or_uncut(&outcome.result, &hm_engine::meridian_edits_of(boxes))
        .map(|(model, _)| model)
        .map_err(|error| format!("Sin meridiano: {error}."))
}

/// Pestaña «Lecturas»: los números del corte, el criterio S, lo editado y los
/// avisos, en filas magnitud | valor.
pub(super) fn readings_view(ui: &mut egui::Ui, outcome: &Outcome, boxes: &Meridian) {
    let model = match model_of(outcome, boxes) {
        Ok(model) => model,
        Err(text) => {
            ui.label(RichText::new(text).color(ui.visuals().error_fg_color));
            return;
        }
    };
    let rows = readings(&model, &hm_engine::meridian_edits_of(boxes));
    egui::ScrollArea::vertical().show(ui, |ui| {
        egui::Grid::new("meridian_readings")
            .num_columns(2)
            .spacing([24.0, 8.0])
            .striped(true)
            .show(ui, |ui| {
                for (name, value) in rows {
                    ui.label(RichText::new(name).strong());
                    ui.add(egui::Label::new(value).wrap());
                    ui.end_row();
                }
            });
    });
}

/// Las filas de la pestaña «Lecturas», en su orden. Los números son los del
/// resumen; no se recalcula nada.
fn readings(model: &MeridionalModel, edits: &MeridianEdits) -> Vec<(String, String)> {
    let p = &model.params;
    let mut rows = vec![
        ("zE".to_string(), format!("{:.1} mm", p.z_e)),
        ("dH".to_string(), format!("{:.1} mm", p.d1i)),
        ("dH del 1D".to_string(), format!("{:.2} mm", p.auto_d1i)),
        (
            "Radio mínimo, tapa".to_string(),
            format!("{:.1} mm", p.shroud.min_radius),
        ),
        (
            "Radio mínimo, cubo".to_string(),
            format!("{:.1} mm", p.hub.min_radius),
        ),
        (
            "Ángulo del borde".to_string(),
            format!("{:.1}°", p.edge_angle),
        ),
        (
            "Superficie del borde".to_string(),
            format!("{:.0} mm²", p.edge_area),
        ),
        (
            "Borde de ataque, criterio S".to_string(),
            edge_reading(model, edits)
                .trim_start_matches("Borde de ataque, criterio S: ")
                .to_string(),
        ),
    ];
    let note = edited_note(edits);
    rows.push((
        "Editado".to_string(),
        if note.is_empty() {
            "nada: lo calcula el motor".to_string()
        } else {
            note.trim().trim_start_matches("Editado: ").to_string()
        },
    ));
    rows.push(("Datos del corte".to_string(), header(model, edits)));
    for diagnostic in model.diagnostics() {
        let hint = diagnostic.hint.as_deref().unwrap_or_default();
        rows.push((
            diagnostic.code.to_string(),
            format!("{} {hint}", diagnostic.message).trim().to_string(),
        ));
    }
    rows
}

/// Rectángulo de las dos tapas con un 10 % de margen, para encuadrar el corte.
fn section_bounds(model: &MeridionalModel, boxes: &Meridian) -> Option<([f64; 2], [f64; 2])> {
    let mut min = [f64::INFINITY; 2];
    let mut max = [f64::NEG_INFINITY; 2];
    for wall in Wall::ALL {
        for point in &model.curve(wall.name())?.points {
            for axis in 0..2 {
                min[axis] = min[axis].min(point[axis]);
                max[axis] = max[axis].max(point[axis]);
            }
        }
    }
    for node in crate::meridian_segments::node_positions(boxes, model) {
        for axis in 0..2 {
            min[axis] = min[axis].min(node[axis]);
            max[axis] = max[axis].max(node[axis]);
        }
    }
    if !(min[0].is_finite() && max[0] > min[0] && max[1] > min[1]) {
        return None;
    }
    let margin = [(max[0] - min[0]) * 0.1, (max[1] - min[1]) * 0.1];
    Some((
        [min[0] - margin[0], min[1] - margin[1]],
        [max[0] + margin[0], max[1] + margin[1]],
    ))
}

/// Puntos por tapa de la gráfica de curvatura.
const CURVATURE_SAMPLES: usize = 200;

/// Dibuja el corte con el aspecto de CFturbo y deja agarrar y arrastrar los
/// puntos. Devuelve si cambió algo.
fn draw_section(
    plot_ui: &mut egui_plot::PlotUi<'_>,
    model: &MeridionalModel,
    engine: Option<&MeridionalModel>,
    boxes: &mut Meridian,
    labels: &mut Vec<Label>,
    wall_thickness: Option<f64>,
) -> bool {
    let pal = theme::palette(plot_ui.ctx());
    // La propuesta del motor, debajo de todo.
    if let Some(engine) = engine {
        for wall in Wall::ALL {
            if let Some(curve) = engine.curve(wall.name()) {
                plot_ui.line(
                    line("Propuesta del motor", curve.points.clone(), pal.marker)
                        .width(1.0)
                        .style(egui_plot::LineStyle::dashed_loose()),
                );
            }
        }
    }
    // Las referencias dS, dH, d2 y el eje, gruesas y claras, y las cotas.
    // Se acota el punto del contorno con la ventana abierta o, si no hay, el
    // punto de control seleccionado.
    let node = crate::meridian_segments::selected_node(plot_ui.ctx(), model, boxes);
    let selected = selected_control(plot_ui.ctx());
    let at = node
        .as_ref()
        .map(|node| node.at)
        .or_else(|| model.control_position(selected))
        .unwrap_or([0.0, 0.0]);
    let dimensioning = dimensioning(model, at, node.as_ref());
    // Las referencias cruzan todo el lienzo, con el nombre bajo la línea, pegado a la izquierda.
    let bounds = plot_ui.plot_bounds();
    let (x_min, x_max) = (bounds.min()[0], bounds.max()[0]);
    for (r, name) in &dimensioning.references {
        plot_ui.line(
            line(
                "Referencias",
                vec![[x_min, *r], [x_max, *r]],
                pal.construction,
            )
            .width(3.5),
        );
        labels.push(Label {
            position: [x_min, *r],
            offset: egui::vec2(8.0, 5.0),
            text: name.clone(),
            anchor: egui::Align2::LEFT_TOP,
            angle: 0.0,
            colour: pal.text_weak,
        });
    }
    // Los círculos de área: la familia entera, de la entrada a la salida, en gris
    // claro; en rojo el de la salida y el del borde de ataque (el perfil del
    // álabe), que es el que mira el diseño; y la línea de sus centros.
    let circles = area_circles(model, AREA_CIRCLES);
    for (index, (centre, radius)) in circles.iter().enumerate() {
        let end = index + 1 == circles.len();
        plot_ui.line(
            line(
                "Círculos de área",
                circle_points(*centre, *radius),
                if end { pal.marker } else { pal.construction },
            )
            .width(if end { 1.4 } else { 0.6 }),
        );
    }
    if let Some((centre, radius)) = edge_circle(model) {
        plot_ui.line(
            line(
                "Círculo del borde",
                circle_points(centre, radius),
                pal.marker,
            )
            .width(1.4),
        );
    }
    plot_ui.line(
        line(
            "Línea de centros",
            circles.iter().map(|(centre, _)| *centre).collect(),
            pal.marker,
        )
        .width(1.0)
        .style(egui_plot::LineStyle::dashed_dense()),
    );
    // La chincheta: el arranque de la línea de centros, en el punto medio de la
    // recta de entrada.
    if let Some((start, _)) = circles.first() {
        draw_pin(plot_ui, *start);
    }
    // El polígono de control de cada tapa, P0 a P4, con el color de su tapa.
    for wall in Wall::ALL {
        plot_ui.line(
            line(
                "Polígono de control",
                model.params.wall(wall).points.to_vec(),
                meridian_color(pal, wall.name()).gamma_multiply(0.55),
            )
            .width(1.0)
            .style(egui_plot::LineStyle::dashed_dense()),
        );
    }
    // El tope de P2: el rectángulo que forman P0 y P4.
    for wall in Wall::ALL {
        let (low, high) = model.params.wall(wall).p2_range;
        plot_ui.line(
            line(
                "Tope de P2",
                vec![
                    [low[0], low[1]],
                    [high[0], low[1]],
                    [high[0], high[1]],
                    [low[0], high[1]],
                    [low[0], low[1]],
                ],
                pal.construction,
            )
            .width(0.8)
            .style(egui_plot::LineStyle::dotted_dense()),
        );
    }
    // La entrada: la recta del arranque del cubo al de la tapa delantera, en el
    // plano de entrada. Va aparte del borde de ataque, que se apoya sobre las
    // dos tapas más adelante. Va de un arranque al otro del contorno mecánico:
    // si el cubo se lleva al eje con rectas, la entrada lo sigue.
    plot_ui.line(
        line(
            "Entrada",
            vec![
                crate::meridian_segments::start_of(boxes, model, Wall::Hub),
                crate::meridian_segments::start_of(boxes, model, Wall::Shroud),
            ],
            meridian_color(pal, "Borde de ataque"),
        )
        .width(1.2),
    );
    // Las curvas del corte, por encima.
    // Una tapa con algún tramo en recta deja su Bézier hidráulica de
    // referencia, fina y gris, y el contorno mecánico se dibuja encima.
    for curve in &model.curves {
        let reference = Wall::ALL.into_iter().any(|wall| {
            wall.name() == curve.name && crate::meridian_segments::reference_only(boxes, wall)
        });
        let (colour, width) = if reference {
            (pal.construction, 1.0)
        } else {
            (
                meridian_color(pal, &curve.name),
                meridian_width(&curve.name),
            )
        };
        plot_ui.line(line(&curve.name, curve.points.clone(), colour).width(width));
    }
    crate::meridian_segments::draw(plot_ui, model, boxes);
    // Las cotas del punto seleccionado.
    for dimension_line in dimensioning.lines {
        plot_ui.line(line("Cotas", dimension_line, pal.dimension).width(1.0));
    }
    for (tip, direction) in dimensioning.arrows {
        draw_arrow(plot_ui, tip, direction);
    }
    plot_ui.points(
        Points::new("Cotas", dimensioning.origins)
            .radius(4.0)
            .filled(false)
            .color(pal.dimension),
    );
    // Los valores que se pueden escribir: dónde quedan en pantalla.
    let mut writable = Vec::new();
    for (position, text, vertical, kind) in dimensioning.texts {
        // Las horizontales se leen sobre su línea; las verticales, de abajo
        // arriba, a su izquierda.
        let (offset, angle) = if vertical {
            (egui::vec2(-4.0, 0.0), -std::f32::consts::FRAC_PI_2)
        } else {
            (egui::vec2(0.0, -4.0), 0.0)
        };
        if let Some(kind) = kind {
            let base = plot_ui.screen_from_plot(PlotPoint::new(position[0], position[1])) + offset;
            let long = 0.62 * DIMENSION_FONT * text.chars().count() as f32 + 12.0;
            let tall = DIMENSION_FONT + 8.0;
            let rect = if vertical {
                egui::Rect::from_center_size(
                    base - egui::vec2(tall / 2.0, 0.0),
                    egui::vec2(tall, long),
                )
            } else {
                egui::Rect::from_center_size(
                    base - egui::vec2(0.0, tall / 2.0),
                    egui::vec2(long, tall),
                )
            };
            writable.push((rect, kind, text.clone()));
        }
        labels.push(Label {
            position,
            offset,
            text,
            anchor: egui::Align2::CENTER_BOTTOM,
            angle,
            // Las que se pueden escribir, en el color de la selección.
            colour: dimension_text_colour(pal, kind.is_some()),
        });
    }
    crate::meridian_segments::dimension_click(plot_ui, &writable);
    // Los puntos de control: extremos P0 y P4 en cuadrados grises con borde,
    // los interiores y los del borde de ataque en círculos con borde.
    for wall in Wall::ALL {
        let colour = meridian_color(pal, wall.name());
        let ends = model.params.wall(wall).points;
        let squares = vec![ends[0], ends[4]];
        plot_ui.points(
            Points::new("Extremos", squares.clone())
                .shape(egui_plot::MarkerShape::Square)
                .radius(5.5)
                .color(pal.text),
        );
        plot_ui.points(
            Points::new("Extremos", squares)
                .shape(egui_plot::MarkerShape::Square)
                .radius(3.8)
                .color(pal.construction),
        );
        let inner: Vec<[f64; 2]> = model
            .handles()
            .iter()
            .filter(|handle| handle.control.wall == wall)
            .map(|handle| handle.at)
            .collect();
        plot_ui.points(
            Points::new("Puntos de control", inner.clone())
                .radius(5.5)
                .color(colour.gamma_multiply(0.4))
                .filled(false),
        );
        plot_ui.points(
            Points::new("Puntos de control", inner)
                .radius(4.2)
                .color(colour.gamma_multiply(0.55)),
        );
    }
    crate::meridian_segments::draw_nodes(plot_ui, model, boxes);
    // Del borde de ataque: su polígono de control P0 a P4, sus extremos en
    // puntos llenos y P1, P2 y P3 en círculos huecos.
    let edge_handles = model.edge_handles();
    if edge_handles.iter().any(|handle| handle.control.index >= 5) {
        plot_ui.line(
            line(
                "Polígono del borde",
                model.params.edge.points.to_vec(),
                pal.accent.gamma_multiply(0.7),
            )
            .width(1.0)
            .style(egui_plot::LineStyle::dashed_dense()),
        );
    }
    let ends: Vec<[f64; 2]> = edge_handles
        .iter()
        .filter(|handle| handle.control.index == 0)
        .map(|handle| handle.at)
        .collect();
    let inner: Vec<[f64; 2]> = edge_handles
        .iter()
        .filter(|handle| handle.control.index >= 5)
        .map(|handle| handle.at)
        .collect();
    plot_ui.points(
        Points::new("Borde de ataque", ends)
            .radius(4.5)
            .color(pal.accent),
    );
    plot_ui.points(
        Points::new("Puntos del borde", inner)
            .radius(4.2)
            .color(pal.accent)
            .filled(false),
    );
    // El punto seleccionado, con un aro.
    plot_ui.points(
        Points::new("Seleccionado", vec![at])
            .radius(8.0)
            .color(pal.text)
            .filled(false),
    );
    // La curvatura máxima de cada tapa: donde está su radio mínimo.
    for wall in Wall::ALL {
        let shape = model.params.wall(wall);
        plot_ui.points(
            Points::new("Curvatura máxima", vec![shape.max_curvature_at])
                .radius(7.0)
                .shape(egui_plot::MarkerShape::Diamond)
                .color(pal.marker)
                .filled(false),
        );
    }
    // Un corte agarrado se lleva el arrastre: los puntos de control no se mueven.
    let (cut, dragging_cut) =
        crate::meridian_segments::interact(plot_ui, model, boxes, wall_thickness);
    // Las cotas que mandan, tras cada edición: un padre arrastrado lleva a
    // sus hijos en directo.
    let cut = crate::meridian_constraints::enforce(model, boxes) || cut;
    if dragging_cut {
        return cut;
    }
    drag_handles(plot_ui, model, boxes) || cut
}

/// Cumple las cotas que mandan con el modelo de `outcome`. Devuelve si cambió
/// algo en `boxes`.
pub(super) fn enforce_constraints(outcome: &Outcome, boxes: &mut Meridian) -> bool {
    let edits = hm_engine::meridian_edits_of(boxes);
    model_or_uncut(&outcome.result, &edits)
        .is_ok_and(|(model, _)| crate::meridian_constraints::enforce(&model, boxes))
}

/// La cabecera: cotas, radios mínimos frente a RDs y lo editado.
fn header(model: &MeridionalModel, edits: &MeridianEdits) -> String {
    let p = &model.params;
    let (low, high) = (RDS_RANGE.0 * p.inlet_width, RDS_RANGE.1 * p.inlet_width);
    let shroud = p.shroud.min_radius;
    let verdict = if shroud < low {
        format!(
            " por debajo de {low:.1}–{high:.1} (0,6–0,8·b1, ec. 7.2): con zE = {:.1} no cabe más",
            p.z_e
        )
    } else {
        format!(" (Gülich: {low:.1}–{high:.1})")
    };
    // El área de entrada del 1D, π·d1·b1 = π·(r1² − (d1i/2)²) con el d1i del 1D.
    let r1 = p.shroud.points[0][1];
    let one_d_area = std::f64::consts::PI * (r1 * r1 - (p.auto_d1i / 2.0).powi(2));
    format!(
        "Corte meridional, mm: z con el flujo (0 en el plano de entrada), r radial. zE = {:.1}, \
         dH = {:.1} (dH del 1D: {:.2} mm), anchura de entrada del 1D = {:.1}. Borde de ataque: {:.1}° con la radial, longitud {:.1}, \
         área {:.0} mm² (1D: {:.0}). Radio mínimo: tapa delantera {shroud:.1}{verdict}; \
         trasera {:.1}. Cada tapa es una Bézier de 5 puntos: P2 se mueve dentro del rectángulo de los \
         extremos y P1 y P3 salen de ellos con su ángulo (° desde +z hacia +r) y su longitud. Gülich §7.2.2.1.{} El álabe sigue siendo 2D hasta F4. Huella {}.",
        p.z_e,
        p.d1i,
        p.auto_d1i,
        p.inlet_width,
        p.edge_angle,
        p.edge_length,
        p.edge_area,
        one_d_area,
        p.hub.min_radius,
        edited_note(edits),
        model.fingerprint_text()
    )
}

/// Agarra el punto de control más cercano al empezar a arrastrar y, mientras
/// dura, escribe en sus cajas lo que da el puntero.
fn drag_handles(
    plot_ui: &mut egui_plot::PlotUi<'_>,
    model: &MeridionalModel,
    boxes: &mut Meridian,
) -> bool {
    let pal = theme::palette(plot_ui.ctx());
    let id = egui::Id::unique("meridian_dragged_point");
    let response = plot_ui.response().clone();
    let Some(pointer) = plot_ui.pointer_coordinate() else {
        return false;
    };
    let column: Option<egui::Rect> = plot_ui.ctx().data(|data| data.get_temp(column_id()));
    let under_column = blocked_by_column(
        {
            let screen = plot_ui.screen_from_plot(pointer);
            egui::pos2(screen.x, screen.y)
        },
        column,
    );
    if (response.drag_started() || response.clicked()) && !under_column {
        let screen = plot_ui.screen_from_plot(pointer);
        let handles: Vec<(ControlPoint, [f32; 2])> = model
            .handles()
            .iter()
            .chain(model.edge_handles().iter())
            .map(|handle| (handle.control, handle.at))
            .map(|(control, at)| {
                let at = plot_ui.screen_from_plot(PlotPoint::new(at[0], at[1]));
                (control, [at.x, at.y])
            })
            .collect();
        let grabbed = nearest(&handles, [screen.x, screen.y], GRAB_PIXELS);
        if let Some(control) = grabbed {
            plot_ui
                .ctx()
                .data_mut(|data| data.insert_temp(selected_id(), control));
        }
        if response.drag_started() {
            plot_ui.ctx().data_mut(|data| data.insert_temp(id, grabbed));
        }
    }
    let grabbed: Option<ControlPoint> = plot_ui.ctx().data(|data| data.get_temp(id)).flatten();
    if response.drag_stopped() {
        plot_ui
            .ctx()
            .data_mut(|data| data.remove::<Option<ControlPoint>>(id));
    }
    let (Some(control), true) = (grabbed, response.dragged()) else {
        return false;
    };
    // Alineación con los demás puntos de control y con el eje: si la z o la r
    // del puntero está a pocos píxeles de las de otro, se pega y sale una guía.
    let others: Vec<[f64; 2]> = model
        .handles()
        .iter()
        .chain(model.edge_handles().iter())
        .filter(|handle| handle.control != control)
        .map(|handle| handle.at)
        .collect();
    let transform = plot_ui.transform();
    let tolerance = [
        f64::from(SNAP_PIXELS) / transform.dpos_dvalue_x().abs().max(f64::EPSILON),
        f64::from(SNAP_PIXELS) / transform.dpos_dvalue_y().abs().max(f64::EPSILON),
    ];
    let (target, guides) = snap_to_alignments([pointer.x, pointer.y], &others, tolerance);
    if let Some(z) = guides[0] {
        plot_ui.line(line("", vec![[z, -1.0e4], [z, 1.0e4]], pal.copper).width(1.0));
    }
    if let Some(r) = guides[1] {
        plot_ui.line(line("", vec![[-1.0e4, r], [1.0e4, r]], pal.copper).width(1.0));
    }
    write_moved(boxes, control, model.moved(control, target))
}

/// Pega `pointer` a la z y a la r de `others` (y a r = 0, el eje) cuando
/// quedan dentro de `tolerance`. Devuelve el punto ajustado y, por eje, el
/// valor al que se pegó.
fn snap_to_alignments(
    pointer: [f64; 2],
    others: &[[f64; 2]],
    tolerance: [f64; 2],
) -> ([f64; 2], [Option<f64>; 2]) {
    let mut target = pointer;
    let mut guides = [None, None];
    for axis in 0..2 {
        let mut best = tolerance[axis];
        let axis_value = (axis == 1).then_some(0.0);
        for value in others.iter().map(|at| at[axis]).chain(axis_value) {
            let distance = (value - pointer[axis]).abs();
            if distance <= best {
                best = distance;
                target[axis] = value;
                guides[axis] = Some(value);
            }
        }
    }
    (target, guides)
}

pub(super) fn selected_id() -> egui::Id {
    egui::Id::unique("meridian_selected_point")
}

/// El punto de control seleccionado: el último que se tocó; al principio, P2
/// de la tapa delantera.
pub(super) fn selected_control(ctx: &egui::Context) -> ControlPoint {
    ctx.data(|data| data.get_temp(selected_id()))
        .unwrap_or(ControlPoint {
            wall: Wall::Shroud,
            index: 2,
        })
}

/// Escribe en las cajas lo que dio el arrastre. Devuelve si cambió algo.
fn write_moved(boxes: &mut Meridian, control: ControlPoint, moved: Moved) -> bool {
    if let Moved::Fraction(fraction) = moved {
        let target = match control.wall {
            Wall::Shroud => &mut boxes.edge_shroud,
            Wall::Hub => &mut boxes.edge_hub,
        };
        let text = format!("{fraction:.3}");
        let changed = *target != text;
        *target = text;
        return changed;
    }
    if control.index >= 5 {
        let texts = &mut boxes.edge;
        let updates: Vec<(&mut String, String)> = match (moved, control.index) {
            (Moved::EdgePoint { along, offset }, 6) => {
                // Sin «-0.00 mm»: lo que se redondea a cero es cero.
                let offset = if offset.abs() < 0.005 { 0.0 } else { offset };
                vec![
                    (&mut texts.p2_along, format!("{along:.3}")),
                    (&mut texts.p2_offset, length_text(offset)),
                ]
            }
            (Moved::Arm { angle, length }, 5) => vec![
                (&mut texts.start_angle_deg, angle_text(angle)),
                (&mut texts.start_length, length_text(length)),
            ],
            (Moved::Arm { angle, length }, 7) => vec![
                (&mut texts.end_angle_deg, angle_text(angle)),
                (&mut texts.end_length, length_text(length)),
            ],
            _ => return false,
        };
        let mut changed = false;
        for (target, text) in updates {
            if *target != text {
                *target = text;
                changed = true;
            }
        }
        return changed;
    }
    let texts = wall_mut(boxes, control.wall);
    let updates: Vec<(&mut String, String)> = match (moved, control.index) {
        (Moved::Fraction(_) | Moved::EdgePoint { .. }, _) => return false,
        (Moved::Point([z, r]), _) => vec![
            (&mut texts.p2_z, length_text(z)),
            (&mut texts.p2_r, length_text(r)),
        ],
        (Moved::Arm { angle, length }, 1) => vec![
            (&mut texts.start_angle_deg, angle_text(angle)),
            (&mut texts.start_length, length_text(length)),
        ],
        (Moved::Arm { angle, length }, _) => vec![
            (&mut texts.end_angle_deg, angle_text(angle)),
            (&mut texts.end_length, length_text(length)),
        ],
    };
    let mut changed = false;
    for (target, text) in updates {
        if *target != text {
            *target = text;
            changed = true;
        }
    }
    changed
}

/// El punto más cercano a `pointer`, si está a menos de `tolerance`.
fn nearest(
    handles: &[(ControlPoint, [f32; 2])],
    pointer: [f32; 2],
    tolerance: f32,
) -> Option<ControlPoint> {
    handles
        .iter()
        .map(|(control, at)| (*control, (at[0] - pointer[0]).hypot(at[1] - pointer[1])))
        .filter(|(_, distance)| *distance <= tolerance)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(control, _)| control)
}

fn length_text(value: f64) -> String {
    format!("{value:.2} mm")
}

/// Un ángulo en grados, sin unidad (así lo guarda `[meridian]`).
pub(super) fn angle_text(value: f64) -> String {
    format!("{value:.1}")
}

fn wall_mut(boxes: &mut Meridian, wall: Wall) -> &mut MeridianWall {
    match wall {
        Wall::Shroud => &mut boxes.shroud,
        Wall::Hub => &mut boxes.hub,
    }
}

/// Si el borde de ataque no tiene nada escrito: fracciones, P2, ángulos ni
/// longitudes. Entonces sale el automático (criterio S, perpendicular).
pub(super) fn edge_is_automatic(boxes: &Meridian) -> bool {
    boxes.edge_shroud.trim().is_empty()
        && boxes.edge_hub.trim().is_empty()
        && boxes.edge_shape.trim().is_empty()
        && boxes.edge.is_empty()
}

/// La forma del borde de ataque que se elige en la interfaz.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EdgeChoice {
    /// Sigue el canal (automático).
    Channel,
    /// La recta entre sus dos extremos.
    Line,
    /// La Bézier de 5 puntos, con sus valores escritos y editables.
    Bezier,
}

impl EdgeChoice {
    pub(super) const ALL: [Self; 3] = [Self::Channel, Self::Line, Self::Bezier];

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Channel => "Canal (automático)",
            Self::Line => "Recta",
            Self::Bezier => "Bézier (editable)",
        }
    }

    pub(super) fn help(self) -> &'static str {
        match self {
            Self::Channel => {
                "El borde sigue el canal: cada línea de corriente lo corta en una fracción de \
                 pared interpolada entre la del cubo y la de la tapa."
            }
            Self::Line => "La recta entre el extremo de la tapa y el del cubo.",
            Self::Bezier => {
                "La Bézier de 5 puntos con sus valores escritos en las cajas (parte de la forma \
                 de ahora): P2, y el ángulo y la longitud de cada brazo."
            }
        }
    }
}

/// La forma del borde que dicen las cajas: lo escrito en las cajas de la
/// Bézier manda, luego la recta, y vacío es el canal.
pub(super) fn edge_shape_of(boxes: &Meridian) -> EdgeChoice {
    if !boxes.edge.is_empty() {
        EdgeChoice::Bezier
    } else if boxes.edge_shape.trim() == "line" {
        EdgeChoice::Line
    } else {
        EdgeChoice::Channel
    }
}

/// Elige la forma del borde. Canal y recta vacían las cajas de la Bézier; la
/// Bézier escribe en ellas los valores de `current` (el modelo de ahora), para
/// que editarla parta de lo que se ve. Devuelve si cambió algo. No toca la
/// posición del borde (las fracciones).
pub(super) fn set_edge_shape(
    boxes: &mut Meridian,
    choice: EdgeChoice,
    current: Option<&MeridionalModel>,
) -> bool {
    if edge_shape_of(boxes) == choice {
        return false;
    }
    match choice {
        EdgeChoice::Channel | EdgeChoice::Line => {
            boxes.edge = hm_project::MeridianEdge::default();
            boxes.edge_shape = if choice == EdgeChoice::Line {
                "line".to_string()
            } else {
                String::new()
            };
            true
        }
        EdgeChoice::Bezier => {
            let Some(model) = current else {
                return false;
            };
            let edge = &model.params.edge;
            boxes.edge = hm_project::MeridianEdge {
                p2_along: format!("{:.3}", edge.p2_along),
                p2_offset: length_text(if edge.p2_offset.abs() < 0.005 {
                    0.0
                } else {
                    edge.p2_offset
                }),
                start_angle_deg: angle_text(edge.start_angle),
                start_length: length_text(edge.start_length),
                end_angle_deg: angle_text(edge.end_angle),
                end_length: length_text(edge.end_length),
            };
            true
        }
    }
}

/// Vacía las cajas del borde de ataque: vuelve al borde automático. Devuelve si
/// cambió algo; quien la llama lo anota para deshacer como cualquier edición.
pub(super) fn reset_edge(boxes: &mut Meridian) -> bool {
    if edge_is_automatic(boxes) {
        return false;
    }
    boxes.edge_shroud.clear();
    boxes.edge_hub.clear();
    boxes.edge_shape.clear();
    boxes.edge = hm_project::MeridianEdge::default();
    true
}

/// El valor automático de las cajas del borde que no son longitudes, sin unidad
/// ni la palabra «auto»: la casilla ya lo dice.
struct EdgeHints {
    /// La fracción automática del cubo.
    hub_fraction: String,
    /// Los ángulos automáticos de inicio y final.
    angles: [String; 2],
}

fn edge_hints(model: &MeridionalModel) -> EdgeHints {
    let p = &model.params;
    EdgeHints {
        hub_fraction: format!("{:.3}", p.edge_hub),
        angles: [
            angle_text(p.edge.auto.start_angle),
            angle_text(p.edge.auto.end_angle),
        ],
    }
}

/// dH automático, con su unidad.
/// Los valores automáticos de las tres cajas de la entrada (dH, borde en tapa,
/// borde en cubo), en el orden de `Group::Entry`.
pub(super) fn entry_autos(auto: Option<&MeridionalModel>) -> [Option<String>; 3] {
    [
        auto.map(hub_diameter_auto),
        Some("0".to_string()),
        auto.map(|model| edge_hints(model).hub_fraction),
    ]
}

fn hub_diameter_auto(model: &MeridionalModel) -> String {
    length_text(model.params.auto_d1i)
}

/// Lo que el motor pondría en las seis cajas de la Bézier del borde, en el orden
/// de la pantalla (P2 a lo largo, P2 desvío, ángulo inicio, L inicio, ángulo
/// final, L final).
pub(super) fn edge_auto_texts(model: &MeridionalModel) -> [String; 6] {
    let auto = &model.params.edge.auto;
    let hints = edge_hints(model);
    let [start_angle, end_angle] = hints.angles;
    [
        format!("{:.3}", auto.p2_along),
        length_text(auto.p2_offset),
        start_angle,
        length_text(auto.start_length),
        end_angle,
        length_text(auto.end_length),
    ]
}

/// Lo mismo para las seis cajas de una tapa (P2 z, P2 r, ángulo inicio, L inicio,
/// ángulo final, L final).
pub(super) fn wall_auto_texts(shape: &hm_design::meridian::WallShape) -> [String; 6] {
    [
        length_text(shape.points[2][0]),
        length_text(shape.points[2][1]),
        angle_text(AUTO_START_ANGLE),
        length_text(shape.auto_start_length),
        angle_text(AUTO_END_ANGLE),
        length_text(shape.auto_end_length),
    ]
}

/// Una caja de las cotas del meridiano con el campo con unidad. `bad`: el motor
/// no lee lo escrito.
pub(super) fn meridian_box(
    ui: &mut egui::Ui,
    id: (&str, &str),
    label: &str,
    magnitude: Magnitude,
    text: &mut String,
    auto_text: Option<String>,
    (bad, help): (bool, &str),
) -> bool {
    let view = FieldView {
        label,
        spec: Spec {
            magnitude,
            empty: Empty::Auto,
        },
        hint: "auto",
        help: Some(help),
        error: bad.then_some("no se lee"),
        auto_text,
        enabled: true,
    };
    unit_field(ui, id, &view, text)
}

/// La lectura del criterio S: los dos momentos estáticos y si el cubo es
/// automático o está fijado.
fn edge_reading(model: &MeridionalModel, edits: &MeridianEdits) -> String {
    let p = &model.params;
    let shape = if !edits.edge.is_default() {
        "Bézier"
    } else if p.edge_mode == EdgeMode::Line {
        "recta"
    } else {
        "canal"
    };
    let mode = if p.edge_auto.hub_auto {
        "automático"
    } else {
        "fijado"
    };
    format!(
        "Borde de ataque, criterio S: S cubo = {:.0} mm² · S tapa = {:.0} mm² · cubo {mode} ({:.3}) · forma {shape}",
        p.edge_auto.s_hub, p.edge_auto.s_shroud, p.edge_hub
    )
}

/// Qué viene editado, para la cabecera.
fn edited_note(edits: &MeridianEdits) -> String {
    let mut names = Vec::new();
    if edits.hub_diameter.is_some() {
        names.push("dH".to_string());
    }
    if edits.edge_shroud.is_some()
        || edits.edge_hub.is_some()
        || !edits.edge.is_default()
        || edits.edge_mode != EdgeMode::Channel
    {
        names.push("borde de ataque".to_string());
    }
    if let Some(z) = edits.hub_cut.z {
        names.push(format!("recorte en z = {z:.1} mm"));
    }
    for wall in Wall::ALL {
        let edit = edits.wall(wall);
        for (present, point) in [
            (edit.p2.is_some(), "P2"),
            (
                edit.start_angle.is_some() || edit.start_length.is_some(),
                "P1",
            ),
            (edit.end_angle.is_some() || edit.end_length.is_some(), "P3"),
        ] {
            if present {
                names.push(format!("{point} {}", wall.name().to_lowercase()));
            }
        }
    }
    if names.is_empty() {
        String::new()
    } else {
        format!(" Editado: {}.", names.join(", "))
    }
}

/// Las gráficas del canal, que se ven en el modal que abre la herramienta
/// «Gráficas» de la columna del meridiano.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChannelGraph {
    Area,
    Velocity,
    Curvature,
}

impl ChannelGraph {
    const ALL: [ChannelGraph; 3] = [Self::Area, Self::Velocity, Self::Curvature];

    fn title(self) -> &'static str {
        match self {
            Self::Area => "Área A frente a M/Mmax",
            Self::Velocity => "Velocidad meridional cm",
            Self::Curvature => "Curvatura de las tapas",
        }
    }

    /// Lo que dice la pestaña del modal.
    fn chip(self) -> &'static str {
        match self {
            Self::Area => "Área",
            Self::Velocity => "Velocidad",
            Self::Curvature => "Curvatura",
        }
    }

    fn caption(self) -> &'static str {
        match self {
            Self::Area => {
                "A = 2π·r·b sobre la línea media frente a M/Mmax (fracción de su longitud), \
                 con la recta de la entrada a la salida como referencia."
            }
            Self::Velocity => {
                "cm = Qth/A con m desde el borde de ataque. Sin bloqueo de álabes: es \
                 geometría del corte, no una predicción de rendimiento."
            }
            Self::Curvature => {
                "La curvatura κ (1/mm) de cada tapa frente a su M/Mmax, con el rombo rojo en \
                 su máximo."
            }
        }
    }

    /// Títulos de los ejes X e Y: «símbolo, unidad», con las unidades que
    /// prefiere Configuración donde hay una (área y longitud).
    fn axes(self, units: &ChannelUnits) -> (AxisTitle, AxisTitle) {
        let title = |symbol, unit| AxisTitle { symbol, unit };
        match self {
            Self::Area => (title("M/Mmax", ""), title("A", units.area.label)),
            Self::Velocity => (title("m", units.length.label), title("cm", "m/s")),
            Self::Curvature => (title("M/Mmax", ""), title("κ", "1/mm")),
        }
    }
}

/// Las unidades de pantalla de las gráficas del canal: el área y la longitud
/// siguen a Configuración; la velocidad (m/s) y la curvatura (1/mm), no.
struct ChannelUnits {
    area: chart::Conv,
    length: chart::Conv,
}

impl ChannelUnits {
    fn of(prefs: &UnitPrefs) -> Self {
        Self {
            area: chart::Conv::of(Magnitude::Area, prefs),
            length: chart::Conv::of(Magnitude::Length, prefs),
        }
    }
}

/// Los datos de las tres gráficas, calculados una vez por fotograma.
struct GraphData<'a> {
    model: &'a MeridionalModel,
    area: Vec<[f64; 2]>,
    reference: Vec<[f64; 2]>,
    velocity: Vec<[f64; 2]>,
}

/// Dónde guarda egui qué gráfica está abierta en su modal.
pub(super) fn open_graph_id() -> egui::Id {
    egui::Id::unique("channel_graph_open")
}

/// Los datos de las tres gráficas del canal para un modelo y un caudal.
fn graph_data(model: &MeridionalModel, qth: f64) -> GraphData<'_> {
    let channel = model.channel();
    let (_, velocity) = profiles(&channel, qth);
    let (area, reference) = area_against_length(&channel);
    GraphData {
        model,
        area,
        reference,
        velocity,
    }
}

/// Las curvas de una gráfica, en las unidades de pantalla. Las marcas (el
/// rombo de la curvatura máxima) no son series: no llevan rótulo ni entran en
/// una exportación.
fn channel_series(
    graph: ChannelGraph,
    data: &GraphData<'_>,
    pal: &Palette,
    units: &ChannelUnits,
) -> Vec<Series> {
    // Los datos vienen en cm² y en mm.
    let area = |points: &[[f64; 2]]| -> Vec<[f64; 2]> {
        points
            .iter()
            .map(|p| [p[0], units.area.show(p[1] * 1e-4)])
            .collect()
    };
    match graph {
        ChannelGraph::Area => vec![
            Series::new("A", area(&data.area), pal.head),
            Series::new("Recta entrada–salida", area(&data.reference), pal.reference).dashed(),
        ],
        ChannelGraph::Velocity => vec![Series::new(
            "cm",
            data.velocity
                .iter()
                .map(|p| [units.length.show(p[0] * 1e-3), p[1]])
                .collect(),
            pal.power,
        )],
        ChannelGraph::Curvature => Wall::ALL
            .into_iter()
            .filter_map(|wall| {
                let profile = data
                    .model
                    .params
                    .wall(wall)
                    .curvature_profile(CURVATURE_SAMPLES)
                    .ok()?;
                Some(Series::new(
                    wall.name(),
                    profile,
                    meridian_color(pal, wall.name()),
                ))
            })
            .collect(),
    }
}

/// Dónde guarda egui la lectura bajo el puntero del modal.
fn reading_id() -> egui::Id {
    egui::Id::NULL.with("channel_graph_reading")
}

/// Dibuja una gráfica con sus ejes y su rejilla. Sin zoom, sin arrastre y sin
/// desplazamiento: se lee tal cual. Sin leyenda: cada curva lleva su rótulo.
/// Devuelve la X bajo el puntero, si lo hay.
fn draw_channel_graph(
    ui: &mut egui::Ui,
    graph: ChannelGraph,
    data: &GraphData<'_>,
    side: f32,
    units: &ChannelUnits,
) -> Option<f64> {
    let pal = theme::palette(ui.ctx());
    let (x, y) = graph.axes(units);
    let style = chart::Style::new(x, y).square(side);
    let series = channel_series(graph, data, pal, units);
    let shown =
        chart::plot(("channel_graph", graph as u8), &style, pal).show_chart(ui, |plot_ui| {
            chart::draw_series(plot_ui, &series);
            if graph == ChannelGraph::Curvature {
                for s in &series {
                    let peak = s
                        .finite()
                        .into_iter()
                        .max_by(|a, b| a[1].abs().total_cmp(&b[1].abs()));
                    if let Some(peak) = peak {
                        plot_ui.points(
                            Points::new("", vec![peak])
                                .shape(egui_plot::MarkerShape::Diamond)
                                .radius(5.0)
                                .color(pal.marker),
                        );
                    }
                }
            }
        });
    let hover_x = shown
        .response
        .hover_pos()
        .map(|pos| shown.transform.value_from_position(pos).x);
    chart_export::context_menu(&shown.response, || Exportable {
        title: format!("Canal · {}", graph.title()),
        x,
        ys: vec![y; series.len()],
        series: series.clone(),
        x_label_drawn: true,
    });
    hover_x
}

/// El modal de las gráficas del canal, si está abierto: una pestaña por
/// gráfica y la gráfica grande, cuadrada, sin pasar de lo que cabe en pantalla.
fn channel_graph_modal(ctx: &egui::Context, model: &MeridionalModel, qth: f64) {
    let open_id = open_graph_id();
    let open: Option<u8> = ctx.data(|d| d.get_temp(open_id));
    let Some(graph) = open.and_then(|index| ChannelGraph::ALL.get(index as usize).copied()) else {
        return;
    };
    let units = ChannelUnits::of(&UnitPrefs::current(ctx));
    let data = graph_data(model, qth);
    let screen = ctx.content_rect();
    let big = (screen.height() - 330.0)
        .clamp(240.0, 640.0)
        .min(screen.width() - 160.0);
    let mut picked = None;
    let modal = egui::Modal::new(egui::Id::unique("channel_graph_modal")).show(ctx, |ui| {
        ui.set_max_width(big + 60.0);
        ui.heading("Gráficas del canal");
        ui.horizontal(|ui| {
            for candidate in ChannelGraph::ALL {
                if ui
                    .selectable_label(candidate == graph, candidate.chip())
                    .clicked()
                {
                    picked = Some(candidate);
                }
            }
        });
        ui.label(RichText::new(graph.caption()).weak());
        ui.add_space(6.0);
        // Una línea fija con el valor bajo el puntero (del fotograma anterior:
        // la gráfica va debajo y no se puede leer antes de pintarla).
        let reading: String = ui.data(|d| d.get_temp(reading_id())).unwrap_or_default();
        ui.label(
            RichText::new(if reading.is_empty() {
                " ".to_string()
            } else {
                reading
            })
            .small(),
        );
        let hover_x = draw_channel_graph(ui, graph, &data, big, &units);
        let (x_title, _) = graph.axes(&units);
        let text = hover_x.map_or(String::new(), |x| {
            let series = channel_series(graph, &data, theme::palette(ui.ctx()), &units);
            let values: Vec<String> = chart::reading_at(&series, x)
                .into_iter()
                .filter_map(|(name, value)| {
                    value.map(|v| format!("{name} = {}", chart::format_value(v, 3)))
                })
                .collect();
            format!(
                "{} = {} · {}",
                x_title.text(),
                chart::format_value(x, 3),
                values.join(" · ")
            )
        });
        ui.data_mut(|d| d.insert_temp(reading_id(), text));
        ui.add_space(6.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.button("Cerrar").clicked()
        })
        .inner
    });
    if let Some(next) = picked {
        ctx.data_mut(|d| d.insert_temp(open_id, next as u8));
    }
    if modal.inner || modal.should_close() {
        ctx.data_mut(|d| d.remove_temp::<u8>(open_id));
    }
}

/// Puntos de A(m) en cm² y de cm(m) en m/s.
fn profiles(channel: &[ChannelStation], qth: f64) -> (Vec<[f64; 2]>, Vec<[f64; 2]>) {
    let area = channel
        .iter()
        .map(|station| [station.m, station.area / 100.0])
        .collect();
    let velocity = channel
        .iter()
        .map(|station| [station.m, station.cm(qth)])
        .collect();
    (area, velocity)
}

/// Punto de la polilínea más cercano a `c` y su distancia.
fn nearest_on(polyline: &[[f64; 2]], c: [f64; 2]) -> ([f64; 2], f64) {
    let mut best = (polyline[0], f64::INFINITY);
    for pair in polyline.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let length_squared = dx * dx + dy * dy;
        let t = if length_squared > 0.0 {
            (((c[0] - a[0]) * dx + (c[1] - a[1]) * dy) / length_squared).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let point = [a[0] + t * dx, a[1] + t * dy];
        let distance = (point[0] - c[0]).hypot(point[1] - c[1]);
        if distance < best.1 {
            best = (point, distance);
        }
    }
    best
}

/// `count` círculos de área, centro y radio, del plano de entrada a la salida,
/// con los dos extremos incluidos (Gülich, p. 417; igual que el editor de
/// CFturbo): el centro está en la cuerda de tapa a tapa de la estación, a igual
/// distancia de las dos, y el radio es esa distancia, así que cada círculo es
/// tangente a la tapa delantera y a la trasera. Van desde donde arrancan las
/// dos tapas: el borde de ataque no los recorta (su círculo es
/// [`edge_circle`]). Los bordes no los limitan.
fn area_circles(model: &MeridionalModel, count: usize) -> Vec<([f64; 2], f64)> {
    let channel = model.channel_from(0.0, 0.0);
    if channel.len() < 2 || count < 2 {
        return Vec::new();
    }
    let last = channel.len() - 1;
    let mut picked: Vec<usize> = (0..count)
        .map(|k| (k * last + (count - 1) / 2) / (count - 1))
        .collect();
    picked.dedup();
    picked
        .into_iter()
        .filter_map(|index| inscribed(model, &channel[index]))
        .collect()
}

/// El círculo del borde de ataque: el inscrito en la estación que une sus dos
/// extremos, tangente a las dos tapas. Es el que CFturbo marca en rojo.
fn edge_circle(model: &MeridionalModel) -> Option<([f64; 2], f64)> {
    inscribed(model, model.channel().first()?)
}

/// El círculo tangente a las dos tapas con el centro en la cuerda de `station`.
fn inscribed(
    model: &MeridionalModel,
    station: &hm_design::meridian::ChannelStation,
) -> Option<([f64; 2], f64)> {
    const ITERATIONS: usize = 50;
    let (shroud, hub) = (
        model.curve(Wall::Shroud.name())?,
        model.curve(Wall::Hub.name())?,
    );
    let (from, to) = (station.shroud_point, station.hub_point);
    let at = |u: f64| {
        [
            from[0] + (to[0] - from[0]) * u,
            from[1] + (to[1] - from[1]) * u,
        ]
    };
    // Sobre la cuerda de tapa a tapa, el punto equidistante de las dos.
    let balance = |u: f64| {
        let centre = at(u);
        nearest_on(&shroud.points, centre).1 - nearest_on(&hub.points, centre).1
    };
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..ITERATIONS {
        let middle = (low + high) / 2.0;
        if balance(middle) < 0.0 {
            low = middle;
        } else {
            high = middle;
        }
    }
    let centre = at((low + high) / 2.0);
    let radius = nearest_on(&shroud.points, centre)
        .1
        .min(nearest_on(&hub.points, centre).1);
    Some((centre, radius))
}

/// La circunferencia como polilínea cerrada.
fn circle_points(centre: [f64; 2], radius: f64) -> Vec<[f64; 2]> {
    const SEGMENTS: usize = 64;
    let mut points: Vec<[f64; 2]> = (0..SEGMENTS)
        .map(|step| {
            let angle = std::f64::consts::TAU * step as f64 / SEGMENTS as f64;
            [
                centre[0] + radius * angle.cos(),
                centre[1] + radius * angle.sin(),
            ]
        })
        .collect();
    points.push(points[0]);
    points
}

/// A(M/Mmax) en cm² y la recta de referencia de la entrada a la salida. Sin
/// estaciones, o con una línea media de longitud nula, no hay gráfica.
fn area_against_length(channel: &[ChannelStation]) -> (Vec<[f64; 2]>, Vec<[f64; 2]>) {
    let (Some(first), Some(last)) = (channel.first(), channel.last()) else {
        return (Vec::new(), Vec::new());
    };
    let total = last.m - first.m;
    if total <= 0.0 {
        return (Vec::new(), Vec::new());
    }
    let area = channel
        .iter()
        .map(|station| [(station.m - first.m) / total, station.area / 100.0])
        .collect();
    let reference = vec![[0.0, first.area / 100.0], [1.0, last.area / 100.0]];
    (area, reference)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{DARK, LIGHT, contrast_ratio};
    use hm_design::meridian::EdgeEdit;

    #[test]
    fn amend_keeps_the_history_in_step() {
        let mut history = History::default();
        let mut boxes = Meridian::default();
        boxes.segments.constraints = vec!["a".into()];
        history.record(&boxes, 0.0);
        let before = boxes.clone();
        boxes.segments.constraints = vec!["b".into()];
        history.amend(&before, &boxes);
        history.follow(&boxes);
        assert!(history.can_undo());
        // Si ya iba descolgado (un archivo recién abierto), no se toca.
        let mut opened = boxes.clone();
        opened.segments.constraints = vec!["c".into()];
        history.amend(&before, &opened);
        history.follow(&opened);
        assert!(!history.can_undo());
    }

    #[test]
    fn each_part_of_the_section_has_its_own_colour() {
        let names = [
            "Tapa delantera",
            "Tapa trasera",
            "Borde de ataque",
            "Borde de salida",
        ];
        for p in [&LIGHT, &DARK] {
            let colours: Vec<Color32> = names.iter().map(|name| meridian_color(p, name)).collect();
            for (index, colour) in colours.iter().enumerate() {
                assert_ne!(*colour, p.construction, "{}", names[index]);
                assert!(!colours[..index].contains(colour), "{}", names[index]);
            }
        }
    }

    /// La cifra del resumen es la superficie que genera el borde, no la
    /// sección de paso con la que se calcula c1m: el rótulo lo dice.
    #[test]
    fn the_readings_name_the_edge_surface() {
        let outcome = crate::model::compute(
            &crate::model::Inputs::default(),
            &crate::model::Basis::default(),
        )
        .unwrap();
        let model = meridional_model(&outcome.result).unwrap();
        let rows = readings(&model, &MeridianEdits::default());
        assert!(rows.iter().any(|(name, _)| name == "Superficie del borde"));
        assert!(!rows.iter().any(|(name, _)| name.contains("rea de entrada")));
    }

    /// La capa de líneas de corriente está encendida mientras no se apague,
    /// y su estado no sale de la memoria temporal de egui.
    #[test]
    fn the_streamlines_layer_is_on_until_it_is_switched_off() {
        let ctx = egui::Context::default();
        assert!(streamlines_layer_on(&ctx));
        ctx.data_mut(|data| data.insert_temp(streamlines_layer_id(), false));
        assert!(!streamlines_layer_on(&ctx));
    }

    #[test]
    fn meridian_colors_per_theme() {
        for p in [&LIGHT, &DARK] {
            assert_eq!(meridian_color(p, "Tapa trasera"), p.hub);
            assert_eq!(meridian_color(p, "Tapa delantera"), p.shroud);
            assert_eq!(meridian_color(p, "Nariz del cubo"), p.construction);
        }
    }

    #[test]
    fn labels_follow_dark_paper() {
        assert!(contrast_ratio(DARK.dimension_text, DARK.paper) >= 4.5);
        for p in [&LIGHT, &DARK] {
            assert_eq!(dimension_text_colour(p, true), p.accent);
            assert_eq!(dimension_text_colour(p, false), p.dimension_text);
        }
    }

    #[test]
    fn the_cut_curve_has_its_own_colour_and_width() {
        let cut = meridian_color(&LIGHT, CUT_NAME);
        assert_ne!(cut, LIGHT.construction);
        for name in [
            "Tapa delantera",
            "Tapa trasera",
            "Borde de ataque",
            "Borde de salida",
        ] {
            assert_ne!(cut, meridian_color(&LIGHT, name), "{name}");
        }
        assert_eq!(meridian_width(CUT_NAME), meridian_width("Tapa trasera"));
    }

    #[test]
    fn an_invalid_cut_still_gives_a_drawable_model_and_its_error() {
        let result = hm_design::design(&hm_design::DesignInput {
            q: hm_units::parse_quantity("120 m3/h").unwrap(),
            h: hm_units::parse_quantity("45 m").unwrap(),
            n: hm_units::parse_quantity("2900 rpm").unwrap(),
            rho: hm_units::parse_quantity("998.2 kg/m3").unwrap(),
            eta_m: 0.95,
            npsha: None,
            nu: None,
        })
        .unwrap();
        let plain = meridional_model(&result).unwrap();
        let edits = MeridianEdits {
            hub_cut: HubCutEdit {
                z: Some(1000.0),
                ..HubCutEdit::default()
            },
            ..MeridianEdits::default()
        };
        assert!(meridional_model_with(&result, &edits).is_err());
        let (model, error) = model_or_uncut(&result, &edits).unwrap();
        assert_eq!(model.curves, plain.curves, "el perfil no cambia");
        assert!(model.cut_handle().is_none());
        assert!(error.unwrap().contains("recorte del cubo"));
        // Un error que no es del recorte sigue siendo error.
        let bad = MeridianEdits {
            edge_hub: Some(f64::NAN),
            ..edits
        };
        assert!(model_or_uncut(&result, &bad).is_err());
        // Sin recorte activo, nada cambia.
        let (_, none) = model_or_uncut(&result, &MeridianEdits::default()).unwrap();
        assert!(none.is_none());
    }

    #[test]
    fn the_note_names_the_cut_when_active() {
        let mut edits = MeridianEdits::default();
        assert_eq!(edited_note(&edits), "");
        edits.hub_cut.z = Some(37.5);
        assert_eq!(edited_note(&edits), " Editado: recorte en z = 37.5 mm.");
    }

    #[test]
    fn a_curve_without_a_colour_is_still_drawn() {
        assert_eq!(meridian_color(&LIGHT, "Nariz del cubo"), LIGHT.construction);
    }

    #[test]
    fn the_graphs_are_the_channel_in_cm2_and_m_per_s() {
        let station = ChannelStation {
            m: 12.0,
            z: 3.0,
            shroud_point: [3.0, 60.0],
            hub_point: [3.0, 40.0],
            r: 50.0,
            width: 20.0,
            area: 2.0 * std::f64::consts::PI * 50.0 * 20.0,
        };
        let (area, velocity) = profiles(std::slice::from_ref(&station), 0.01);
        assert_eq!(area, vec![[12.0, station.area / 100.0]]);
        assert_eq!(velocity, vec![[12.0, 0.01 / (station.area * 1e-6)]]);
    }

    #[test]
    fn the_header_names_what_is_edited() {
        assert_eq!(edited_note(&MeridianEdits::default()), "");
        let mut edits = MeridianEdits::default();
        edits.shroud.p2 = Some([20.0, 60.0]);
        edits.hub.end_length = Some(4.0);
        assert_eq!(
            edited_note(&edits),
            " Editado: P2 tapa delantera, P3 tapa trasera."
        );
    }

    #[test]
    fn a_click_grabs_the_nearest_point_within_reach() {
        let p = |wall, index| ControlPoint { wall, index };
        let handles = [
            (p(Wall::Shroud, 1), [100.0, 100.0]),
            (p(Wall::Shroud, 2), [110.0, 100.0]),
            (p(Wall::Hub, 2), [300.0, 300.0]),
        ];
        assert_eq!(
            nearest(&handles, [108.0, 101.0], 12.0),
            Some(p(Wall::Shroud, 2))
        );
        assert_eq!(nearest(&handles, [200.0, 200.0], 12.0), None);
    }

    #[test]
    fn the_pointer_sticks_to_the_nearest_alignment_within_tolerance() {
        let others = [[10.0, 20.0], [30.0, 40.0]];
        // z cerca de 30, r lejos de todo: solo se pega la z.
        let (target, guides) = snap_to_alignments([30.2, 33.0], &others, [0.5, 0.5]);
        assert_eq!((target, guides), ([30.0, 33.0], [Some(30.0), None]));
        // r cerca del eje.
        let (target, guides) = snap_to_alignments([15.0, 0.3], &others, [0.5, 0.5]);
        assert_eq!((target, guides), ([15.0, 0.0], [None, Some(0.0)]));
        // Fuera de tolerancia no cambia nada.
        let (target, guides) = snap_to_alignments([20.0, 30.0], &others, [0.5, 0.5]);
        assert_eq!((target, guides), ([20.0, 30.0], [None, None]));
    }

    #[test]
    fn a_drag_writes_the_point_or_the_arm_in_its_boxes() {
        let mut boxes = Meridian::default();
        let p2 = ControlPoint {
            wall: Wall::Hub,
            index: 2,
        };
        assert!(write_moved(&mut boxes, p2, Moved::Point([30.0, 25.5])));
        assert_eq!(
            (boxes.hub.p2_z.as_str(), boxes.hub.p2_r.as_str()),
            ("30.00 mm", "25.50 mm")
        );
        // Lo mismo otra vez no cambia nada.
        assert!(!write_moved(&mut boxes, p2, Moved::Point([30.0, 25.5])));

        let arm = Moved::Arm {
            angle: 33.34,
            length: 7.456,
        };
        let p3 = ControlPoint {
            wall: Wall::Shroud,
            index: 3,
        };
        assert!(write_moved(&mut boxes, p3, arm));
        assert_eq!(boxes.shroud.end_angle_deg, "33.3");
        assert_eq!(boxes.shroud.end_length, "7.46 mm");
        assert_eq!(boxes.shroud.start_angle_deg, "");
        let p1 = ControlPoint {
            wall: Wall::Shroud,
            index: 1,
        };
        assert!(write_moved(&mut boxes, p1, arm));
        assert_eq!(
            (
                boxes.shroud.start_angle_deg.as_str(),
                boxes.shroud.start_length.as_str()
            ),
            ("33.3", "7.46 mm")
        );
        let edits = hm_engine::meridian_edits_of(&boxes);
        let [z, r] = edits.hub.p2.unwrap();
        assert!((z - 30.0).abs() < 1e-9 && (r - 25.5).abs() < 1e-9);
        assert_eq!(edits.shroud.end_angle, Some(33.3));
        assert!((edits.shroud.end_length.unwrap() - 7.46).abs() < 1e-9);
    }

    #[test]
    fn the_header_compares_the_radius_with_guelich() {
        let outcome = crate::model::compute(
            &crate::model::Inputs::default(),
            &crate::model::Basis::default(),
        )
        .unwrap();
        let model = meridional_model(&outcome.result).unwrap();
        let text = header(&model, &MeridianEdits::default());
        let p = &model.params;
        let low = 0.6 * p.inlet_width;
        if p.shroud.min_radius < low {
            assert!(text.contains("por debajo"), "{text}");
        } else {
            assert!(text.contains("Gülich:"), "{text}");
        }
        assert!(text.contains(&model.fingerprint_text()));
    }

    #[test]
    fn the_area_graph_runs_from_0_to_1_with_a_straight_reference() {
        let station = |m: f64, area: f64| ChannelStation {
            m,
            z: 0.0,
            shroud_point: [0.0, 60.0],
            hub_point: [0.0, 40.0],
            r: 50.0,
            width: 20.0,
            area: area * 100.0,
        };
        let channel = [station(5.0, 40.0), station(25.0, 30.0), station(45.0, 20.0)];
        let (area, reference) = area_against_length(&channel);
        assert_eq!(area, [[0.0, 40.0], [0.5, 30.0], [1.0, 20.0]]);
        assert_eq!(reference, [[0.0, 40.0], [1.0, 20.0]]);
        assert_eq!(area_against_length(&[]), (Vec::new(), Vec::new()));
        assert_eq!(
            area_against_length(&[station(3.0, 1.0)]),
            (Vec::new(), Vec::new())
        );
    }

    #[test]
    fn the_area_circles_touch_both_walls_and_are_spread_from_inlet_to_outlet() {
        let result = hm_design::design(&hm_design::DesignInput {
            q: hm_units::parse_quantity("120 m3/h").unwrap(),
            h: hm_units::parse_quantity("45 m").unwrap(),
            n: hm_units::parse_quantity("2900 rpm").unwrap(),
            rho: hm_units::parse_quantity("998.2 kg/m3").unwrap(),
            eta_m: 0.95,
            npsha: None,
            nu: None,
        })
        .unwrap();
        let model = meridional_model(&result).unwrap();
        let circles = area_circles(&model, AREA_CIRCLES);
        assert_eq!(circles.len(), AREA_CIRCLES);
        // Repartidos por el corte, no amontonados en un punto.
        for pair in circles.windows(2) {
            let apart = (pair[0].0[0] - pair[1].0[0]).hypot(pair[0].0[1] - pair[1].0[1]);
            assert!(apart > 0.1, "{pair:?}");
        }
        // Ninguno es pequeño por culpa de un borde: el de la entrada abarca todo el ojo.
        let inlet = &circles[0];
        let edge = &model.curve("Borde de ataque").unwrap().points;
        let edge_length = (edge[0][0] - edge[1][0]).hypot(edge[0][1] - edge[1][1]);
        assert!(inlet.1 > edge_length * 0.4, "{} {edge_length}", inlet.1);
        for (centre, radius) in &circles {
            let shroud = nearest_on(&model.curve("Tapa delantera").unwrap().points, *centre).1;
            let hub = nearest_on(&model.curve("Tapa trasera").unwrap().points, *centre).1;
            // Dentro de las dos tapas y tangente a las dos.
            assert!((shroud - hub).abs() < 0.02 * radius, "{shroud} {hub}");
            assert!((radius - shroud.min(hub)).abs() < 1e-9);
        }
        let points = circle_points([1.0, 2.0], 3.0);
        assert_eq!(points.first(), points.last());
        assert!(
            points
                .iter()
                .all(|p| ((p[0] - 1.0).hypot(p[1] - 2.0) - 3.0).abs() < 1e-9)
        );
    }

    fn edits(start_angle: &str) -> Meridian {
        Meridian {
            shroud: MeridianWall {
                start_angle_deg: start_angle.into(),
                ..MeridianWall::default()
            },
            ..Meridian::default()
        }
    }

    #[test]
    fn a_burst_of_changes_is_one_undo_step_and_undo_and_redo_walk_it() {
        let mut history = History::default();
        let mut boxes = Meridian::default();
        history.follow(&boxes);
        // Un arrastre: tres cambios seguidos.
        for (time, value) in [(1.0, "10"), (1.1, "20"), (1.2, "30")] {
            boxes = edits(value);
            history.record(&boxes, time);
        }
        // Otro, más tarde.
        boxes = edits("45");
        history.record(&boxes, 5.0);
        assert_eq!(history.undo.len(), 2);

        assert!(history.undo(&mut boxes));
        assert_eq!(boxes, edits("30"));
        assert!(history.undo(&mut boxes));
        assert_eq!(boxes, Meridian::default());
        assert!(!history.can_undo());
        assert!(!history.undo(&mut boxes));

        assert!(history.redo(&mut boxes));
        assert_eq!(boxes, edits("30"));
        assert!(history.redo(&mut boxes));
        assert_eq!(boxes, edits("45"));
        assert!(!history.can_redo());
    }

    #[test]
    fn a_new_change_clears_redo_and_an_outside_change_starts_over() {
        let mut history = History::default();
        let mut boxes = edits("10");
        history.record(&boxes, 1.0);
        assert!(history.undo(&mut boxes));
        assert!(history.can_redo());
        boxes = edits("50");
        history.record(&boxes, 9.0);
        assert!(!history.can_redo());

        // Se abre otro archivo: lo editado cambia sin pasar por la pestaña.
        let opened = edits("-5");
        history.follow(&opened);
        assert!(!history.can_undo() && !history.can_redo());
    }

    #[test]
    fn the_header_shows_the_1d_hub_diameter_as_a_reference() {
        let result = hm_design::design(&hm_design::DesignInput {
            q: hm_units::parse_quantity("120 m3/h").unwrap(),
            h: hm_units::parse_quantity("45 m").unwrap(),
            n: hm_units::parse_quantity("2900 rpm").unwrap(),
            rho: hm_units::parse_quantity("998.2 kg/m3").unwrap(),
            eta_m: 0.95,
            npsha: None,
            nu: None,
        })
        .unwrap();
        let model = meridional_model(&result).unwrap();
        let text = header(&model, &MeridianEdits::default());
        let reference = format!("dH del 1D: {:.2} mm", model.params.auto_d1i);
        assert!(text.contains(&reference), "{text}");
        // Sin dH escrito, el cubo arranca en el del 1D.
        let used = format!("dH = {:.1}", model.params.auto_d1i);
        assert!(text.contains(&used), "{text}");
        let rows = readings(&model, &MeridianEdits::default());
        let one_d = rows.iter().find(|(name, _)| name == "dH del 1D").unwrap();
        assert_eq!(one_d.1, format!("{:.2} mm", model.params.auto_d1i));
    }

    #[test]
    fn the_dimensioning_measures_the_selected_point_from_the_axes() {
        let result = hm_design::design(&hm_design::DesignInput {
            q: hm_units::parse_quantity("120 m3/h").unwrap(),
            h: hm_units::parse_quantity("45 m").unwrap(),
            n: hm_units::parse_quantity("2900 rpm").unwrap(),
            rho: hm_units::parse_quantity("998.2 kg/m3").unwrap(),
            eta_m: 0.95,
            npsha: None,
            nu: None,
        })
        .unwrap();
        // Con el dH del 1D (el de por defecto, escrito aquí a propósito).
        let auto_hub = meridional_model(&result).unwrap().params.auto_d1i;
        let model = meridional_model_with(
            &result,
            &MeridianEdits {
                hub_diameter: Some(auto_hub),
                ..MeridianEdits::default()
            },
        )
        .unwrap();
        let p = &model.params;
        let at = [p.z_e * 0.8, p.shroud.points[4][1] * 0.5];
        let d = dimensioning(&model, at, None);
        let texts: Vec<String> = d.texts.iter().map(|t| t.1.clone()).collect();
        let has = |text: String| texts.contains(&text);
        // Las tres referencias con su nombre, a su r, y el eje.
        let reference = |name: &str| {
            d.references
                .iter()
                .find(|(_, n)| n == name)
                .map(|(r, _)| *r)
        };
        assert_eq!(reference("d2"), Some(p.shroud.points[4][1]));
        assert_eq!(reference("dS"), Some(p.shroud.points[0][1]));
        assert_eq!(reference("dH"), Some(p.d1i / 2.0));
        assert_eq!(reference("eje"), Some(0.0));
        assert_eq!(d.references.len(), 4);
        // Los dos valores del punto, con tres decimales.
        assert!(has(format!("{:.3}", at[0])));
        assert!(has(format!("Ø{:.3}", 2.0 * at[1])));
        // La cota de z va bajo el eje y la de r a la derecha de todo.
        let z_line = d
            .lines
            .iter()
            .find(|l| l.len() == 2 && l[0][0] == 0.0 && l[1][0] == at[0] && l[0][1] == l[1][1])
            .unwrap();
        assert!(z_line[0][1] < 0.0);
        let r_line = d
            .lines
            .iter()
            .find(|l| l.len() == 2 && l[0][1] == 0.0 && l[1][1] == at[1] && l[0][0] == l[1][0])
            .unwrap();
        assert!(r_line[0][0] > p.hub.points[4][0]);
        // Las flechas tienen la punta en el extremo de la cota.
        let tips: Vec<[f64; 2]> = d.arrows.iter().map(|(tip, _)| *tip).collect();
        assert_eq!(tips.len(), 2);
        assert!(tips.contains(&[at[0], z_line[0][1]]));
        assert!(tips.contains(&[r_line[0][0], at[1]]));
        // Cada cota nace en un circulito, y solo la de r va girada.
        assert!(d.origins.contains(&[0.0, z_line[0][1]]));
        assert!(d.origins.contains(&[r_line[0][0], 0.0]));
        assert_eq!(d.texts.iter().filter(|t| t.2).count(), 1);
    }

    #[test]
    fn a_contour_point_takes_writable_values_and_the_length_of_its_lines() {
        let result = hm_design::design(&hm_design::DesignInput {
            q: hm_units::parse_quantity("120 m3/h").unwrap(),
            h: hm_units::parse_quantity("45 m").unwrap(),
            n: hm_units::parse_quantity("2900 rpm").unwrap(),
            rho: hm_units::parse_quantity("998.2 kg/m3").unwrap(),
            eta_m: 0.95,
            npsha: None,
            nu: None,
        })
        .unwrap();
        let model = meridional_model(&result).unwrap();
        let node = NodeDimensions { at: [30.0, 40.0] };
        let d = dimensioning(&model, node.at, Some(&node));
        let kinds: Vec<_> = d.texts.iter().map(|t| (t.1.clone(), t.3)).collect();
        assert!(kinds.contains(&("30.000".to_string(), Some(Dimension::Z))));
        assert!(kinds.contains(&("Ø80.000".to_string(), Some(Dimension::Diameter))));
        // Sin cota del largo de las rectas vecinas.
        assert_eq!(d.texts.len(), 2);
        // Un punto de control no se escribe desde sus cotas.
        let d = dimensioning(&model, node.at, None);
        assert!(d.texts.iter().all(|t| t.3.is_none()));
        assert_eq!(d.texts.len(), 2);
    }

    #[test]
    fn with_the_hub_on_the_axis_the_axis_and_dh_share_one_label() {
        let result = hm_design::design(&hm_design::DesignInput {
            q: hm_units::parse_quantity("120 m3/h").unwrap(),
            h: hm_units::parse_quantity("45 m").unwrap(),
            n: hm_units::parse_quantity("2900 rpm").unwrap(),
            rho: hm_units::parse_quantity("998.2 kg/m3").unwrap(),
            eta_m: 0.95,
            npsha: None,
            nu: None,
        })
        .unwrap();
        let edits = MeridianEdits {
            hub_diameter: Some(0.0),
            ..MeridianEdits::default()
        };
        let model = meridional_model_with(&result, &edits).unwrap();
        let d = dimensioning(&model, [10.0, 20.0], None);
        let names: Vec<&str> = d.references.iter().map(|(_, n)| n.as_str()).collect();
        assert!(names.contains(&"eje, dH"), "{names:?}");
        assert!(!names.contains(&"dH"), "{names:?}");
        assert_eq!(d.references.len(), 3);
    }

    #[test]
    fn dragging_a_leading_edge_end_writes_its_fraction_in_its_box() {
        let mut boxes = Meridian::default();
        let shroud = ControlPoint {
            wall: Wall::Shroud,
            index: 0,
        };
        let hub = ControlPoint {
            wall: Wall::Hub,
            index: 0,
        };
        assert!(write_moved(&mut boxes, shroud, Moved::Fraction(0.25)));
        assert!(write_moved(&mut boxes, hub, Moved::Fraction(0.5)));
        assert_eq!(
            (boxes.edge_shroud.as_str(), boxes.edge_hub.as_str()),
            ("0.250", "0.500")
        );
        // El mismo valor otra vez no cuenta como cambio.
        assert!(!write_moved(&mut boxes, shroud, Moved::Fraction(0.25)));
        // Lo escrito lo entiende el motor.
        let edits = hm_engine::meridian_edits_of(&boxes);
        assert_eq!((edits.edge_shroud, edits.edge_hub), (Some(0.25), Some(0.5)));
    }

    #[test]
    fn dragging_the_edge_points_writes_their_boxes() {
        let mut boxes = Meridian::default();
        let control = |index| ControlPoint {
            wall: Wall::Shroud,
            index,
        };
        let arm = |angle, length| Moved::Arm { angle, length };
        assert!(write_moved(&mut boxes, control(5), arm(25.0, 6.256)));
        assert!(write_moved(&mut boxes, control(7), arm(-15.0, 5.5)));
        assert!(write_moved(
            &mut boxes,
            control(6),
            Moved::EdgePoint {
                along: 0.4,
                offset: -2.5
            }
        ));
        let edge = &boxes.edge;
        assert_eq!(
            (edge.start_angle_deg.as_str(), edge.start_length.as_str()),
            ("25.0", "6.26 mm")
        );
        assert_eq!(
            (edge.end_angle_deg.as_str(), edge.end_length.as_str()),
            ("-15.0", "5.50 mm")
        );
        assert_eq!(
            (edge.p2_along.as_str(), edge.p2_offset.as_str()),
            ("0.400", "-2.50 mm")
        );
        // El mismo valor otra vez no cuenta como cambio.
        assert!(!write_moved(&mut boxes, control(5), arm(25.0, 6.256)));
        // Lo que redondea a cero es cero, sin signo.
        assert!(write_moved(
            &mut boxes,
            control(6),
            Moved::EdgePoint {
                along: 0.4,
                offset: -0.001
            }
        ));
        assert_eq!(boxes.edge.p2_offset, "0.00 mm");
        // Lo escrito lo entiende el motor.
        let edit = hm_engine::meridian_edits_of(&boxes).edge;
        assert_eq!(
            (edit.start_angle, edit.start_length, edit.end_angle),
            (Some(25.0), Some(6.26), Some(-15.0))
        );
        assert_eq!((edit.p2_along, edit.p2_offset), (Some(0.4), Some(0.0)));
    }

    /// Los círculos de área van del plano de entrada a la salida: mover el
    /// borde de ataque no los recorta.
    #[test]
    fn the_area_circles_run_from_the_inlet_plane_to_the_outlet_whatever_the_edge() {
        use hm_design::meridian::{EdgeEdit, MeridianEdits, meridional_model_with};
        let result = hm_design::design(&hm_design::DesignInput {
            q: hm_units::parse_quantity("120 m3/h").unwrap(),
            h: hm_units::parse_quantity("45 m").unwrap(),
            n: hm_units::parse_quantity("2900 rpm").unwrap(),
            rho: hm_units::parse_quantity("998.2 kg/m3").unwrap(),
            eta_m: 0.95,
            npsha: None,
            nu: None,
        })
        .unwrap();
        let auto = meridional_model(&result).unwrap();
        let moved = meridional_model_with(
            &result,
            &MeridianEdits {
                edge_shroud: Some(0.3),
                edge_hub: Some(0.5),
                edge: EdgeEdit {
                    p2_offset: Some(4.0),
                    ..EdgeEdit::default()
                },
                ..MeridianEdits::default()
            },
        )
        .unwrap();
        // Con el borde recortando el canal, el primer círculo antes estaba en el
        // borde (z > 0); ahora sigue en el plano de entrada, igual que sin mover.
        let (first_auto, first_moved) = (
            area_circles(&auto, AREA_CIRCLES)[0],
            area_circles(&moved, AREA_CIRCLES)[0],
        );
        assert!(moved.params.edge_points[0][0] > 1.0);
        assert!(first_moved.0[0].abs() < 1e-6, "{first_moved:?}");
        assert_eq!(first_moved, first_auto);
        // Y el último es el mismo en los dos, el de la salida.
        let last = |model| *area_circles(model, AREA_CIRCLES).last().unwrap();
        assert_eq!(last(&auto), last(&moved));
    }

    /// El círculo del borde de ataque es el inscrito entre sus dos extremos:
    /// tangente a las dos tapas, con el centro en la cuerda del borde.
    #[test]
    fn the_edge_circle_is_inscribed_at_the_leading_edge() {
        use hm_design::meridian::{MeridianEdits, meridional_model_with};
        let result = hm_design::design(&hm_design::DesignInput {
            q: hm_units::parse_quantity("120 m3/h").unwrap(),
            h: hm_units::parse_quantity("45 m").unwrap(),
            n: hm_units::parse_quantity("2900 rpm").unwrap(),
            rho: hm_units::parse_quantity("998.2 kg/m3").unwrap(),
            eta_m: 0.95,
            npsha: None,
            nu: None,
        })
        .unwrap();
        let model = meridional_model_with(
            &result,
            &MeridianEdits {
                edge_shroud: Some(0.3),
                edge_hub: Some(0.5),
                ..MeridianEdits::default()
            },
        )
        .unwrap();
        let (centre, radius) = edge_circle(&model).unwrap();
        let [shroud_end, hub_end] = model.params.edge_points;
        // El centro está en la cuerda del borde, entre sus extremos.
        let chord = (hub_end[0] - shroud_end[0]).hypot(hub_end[1] - shroud_end[1]);
        let to_centre = (centre[0] - shroud_end[0]).hypot(centre[1] - shroud_end[1]);
        let cross = (hub_end[0] - shroud_end[0]) * (centre[1] - shroud_end[1])
            - (hub_end[1] - shroud_end[1]) * (centre[0] - shroud_end[0]);
        assert!(cross.abs() < 1e-6 * chord * chord, "{cross}");
        assert!(to_centre > 0.0 && to_centre < chord);
        // Tangente a las dos tapas: ninguna pasa a menos de `radius`, y las dos
        // la tocan.
        for name in ["Tapa delantera", "Tapa trasera"] {
            let distance = nearest_on(&model.curve(name).unwrap().points, centre).1;
            assert!(
                (distance - radius).abs() < 1e-3 * radius,
                "{name} {distance} {radius}"
            );
        }
        // No es el del plano de entrada: el borde está más adentro.
        let family = area_circles(&model, AREA_CIRCLES);
        assert_ne!((centre, radius), family[0]);
    }

    fn edge_design() -> hm_design::DesignResult {
        hm_design::design(&hm_design::DesignInput {
            q: hm_units::parse_quantity("120 m3/h").unwrap(),
            h: hm_units::parse_quantity("45 m").unwrap(),
            n: hm_units::parse_quantity("2900 rpm").unwrap(),
            rho: hm_units::parse_quantity("998.2 kg/m3").unwrap(),
            eta_m: 0.95,
            npsha: None,
            nu: None,
        })
        .unwrap()
    }

    #[test]
    fn note_and_edge_reading_keep_their_text() {
        let outcome = crate::model::compute(
            &crate::model::Inputs::default(),
            &crate::model::Basis::default(),
        )
        .unwrap();
        let model = meridional_model(&outcome.result).unwrap();
        let edits = MeridianEdits {
            hub_diameter: Some(20.0),
            ..MeridianEdits::default()
        };
        assert_eq!(edited_note(&edits), " Editado: dH.");
        assert!(edge_reading(&model, &MeridianEdits::default()).contains("forma canal"));
    }

    #[test]
    fn history_gets_one_step_per_apply() {
        let mut history = History::default();
        let mut boxes = Meridian::default();
        history.follow(&boxes);
        let mut draft = Draft::open(&boxes, Group::Entry);
        draft.work_mut().hub_diameter = "20 mm".to_string();
        draft.work_mut().hub.p2_z = "5 mm".to_string();
        draft.work_mut().shroud.end_angle_deg = "10".to_string();
        assert!(apply_draft(&mut boxes, &mut history, draft, 1.0));
        assert_eq!(history.undo.len(), 1);
        assert!(history.undo(&mut boxes));
        assert_eq!(boxes, Meridian::default());
        // Aplicar sin cambios no anota nada.
        let draft = Draft::open(&boxes, Group::Hub);
        assert!(!apply_draft(&mut boxes, &mut history, draft, 9.0));
        assert!(!history.can_undo());
    }

    fn default_model() -> MeridionalModel {
        let outcome = crate::model::compute(
            &crate::model::Inputs::default(),
            &crate::model::Basis::default(),
        )
        .unwrap();
        meridional_model(&outcome.result).unwrap()
    }

    #[test]
    fn readings_rows_in_order() {
        let model = default_model();
        let rows = readings(&model, &MeridianEdits::default());
        let names: Vec<&str> = rows.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(
            &names[..9],
            [
                "zE",
                "dH",
                "dH del 1D",
                "Radio mínimo, tapa",
                "Radio mínimo, cubo",
                "Ángulo del borde",
                "Superficie del borde",
                "Borde de ataque, criterio S",
                "Editado",
            ]
        );
        assert_eq!(names[9], "Datos del corte");
        assert_eq!(rows[8].1, "nada: lo calcula el motor");
    }

    #[test]
    fn readings_give_the_numbers_of_the_model() {
        let model = default_model();
        let rows = readings(&model, &MeridianEdits::default());
        let p = &model.params;
        assert_eq!(rows[0], ("zE".to_string(), format!("{:.1} mm", p.z_e)));
        assert_eq!(rows[1].1, format!("{:.1} mm", p.d1i));
        assert_eq!(rows[5].1, format!("{:.1}°", p.edge_angle));
        assert_eq!(rows[6].1, format!("{:.0} mm²", p.edge_area));
        let edits = MeridianEdits {
            hub_diameter: Some(20.0),
            ..MeridianEdits::default()
        };
        assert_eq!(readings(&model, &edits)[8].1, "dH.");
    }

    #[test]
    fn graphs_and_readings_without_a_model_say_why() {
        let outcome = crate::model::compute(
            &crate::model::Inputs::default(),
            &crate::model::Basis::default(),
        )
        .unwrap();
        // Un dH mayor que d1 no tiene meridiano.
        let bad = Meridian {
            hub_diameter: "9000 mm".to_string(),
            ..Meridian::default()
        };
        let text = model_of(&outcome, &bad).unwrap_err();
        assert!(text.starts_with("Sin meridiano: "), "{text}");
        // Las dos vistas se pintan, con modelo y sin él, sin pánico.
        for boxes in [Meridian::default(), bad] {
            let ctx = egui::Context::default();
            let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
                readings_view(ui, &outcome, &boxes);
            });
        }
    }

    #[test]
    fn tools_enable_follows_the_history_and_the_boxes() {
        let mut history = History::default();
        let mut boxes = Meridian::default();
        history.follow(&boxes);
        let state = tools(&history, &boxes, true);
        let enabled: Vec<(Tool, bool)> = state.iter().map(|&(t, e, _)| (t, e)).collect();
        assert_eq!(
            enabled,
            [
                (Tool::Undo, false),
                (Tool::Redo, false),
                (Tool::Fit, true),
                (Tool::Streamlines, true),
                (Tool::EditCotas, true),
                (Tool::Graphs, true),
                (Tool::ResetAll, false),
            ]
        );
        boxes.hub_diameter = "20 mm".to_string();
        history.record(&boxes, 1.0);
        let state = tools(&history, &boxes, true);
        assert!(state[0].1, "deshacer habilitado");
        assert!(state[6].1, "todo del motor habilitado");
    }

    #[test]
    fn streamlines_tool_is_selected_when_the_layer_is_on() {
        let (history, boxes) = (History::default(), Meridian::default());
        for on in [true, false] {
            let state = tools(&history, &boxes, on);
            let selected: Vec<bool> = state.iter().map(|&(_, _, s)| s).collect();
            assert_eq!(selected, [false, false, false, on, false, false, false]);
        }
    }

    #[test]
    fn the_column_holds_seven_tools_inside_the_area() {
        let area = egui::Rect::from_min_size(egui::pos2(300.0, 100.0), egui::vec2(800.0, 500.0));
        let column = column_rect(area);
        assert!(area.contains_rect(column));
        assert!(column.height() >= 7.0 * TOOL_SIZE);
        assert!(column.min.x > area.min.x && column.min.y > area.min.y);
    }

    #[test]
    fn a_press_under_the_column_does_not_grab_a_node() {
        let column = column_rect(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(800.0, 500.0),
        ));
        assert!(blocked_by_column(column.center(), Some(column)));
        assert!(!blocked_by_column(egui::pos2(700.0, 400.0), Some(column)));
        assert!(!blocked_by_column(column.center(), None));
    }

    #[test]
    fn fit_bounds_leave_room_for_the_column() {
        let bounds = ([0.0, 0.0], [100.0, 50.0]);
        let (min, max) = with_left_room(bounds, 1000.0, 100.0);
        assert!(min[0] < 0.0);
        assert_eq!((min[1], max), (0.0, [100.0, 50.0]));
        // La columna ocupa el 10 % del lienzo: el dibujo ocupa el 90 %.
        assert!(((100.0 - 0.0) / (max[0] - min[0]) - 0.9).abs() < 1e-6);
    }

    #[test]
    fn strip_appears_only_with_diagnostics() {
        assert_eq!(strip_text(0), None);
        assert_eq!(
            strip_text(1).as_deref(),
            Some("1 aviso del meridiano — ver Lecturas")
        );
        assert_eq!(
            strip_text(2).as_deref(),
            Some("2 avisos del meridiano — ver Lecturas")
        );
    }

    fn fixed_edge_boxes() -> Meridian {
        let mut boxes = Meridian {
            edge_shroud: "0.1".to_string(),
            edge_hub: "0.5".to_string(),
            ..Meridian::default()
        };
        boxes.edge.p2_offset = "3 mm".to_string();
        boxes.edge.start_angle_deg = "10".to_string();
        boxes.edge.end_length = "5 mm".to_string();
        boxes
    }

    #[test]
    fn the_automatic_edge_button_clears_the_edge() {
        let mut boxes = fixed_edge_boxes();
        assert!(!edge_is_automatic(&boxes));
        assert!(reset_edge(&mut boxes));
        let edits = hm_engine::meridian_edits_of(&boxes);
        assert!(edits.edge_hub.is_none());
        assert!(edits.edge_shroud.is_none());
        assert!(edits.edge.is_default());
        assert!(boxes.edge_hub.is_empty() && boxes.edge_shroud.is_empty());
        assert!(boxes.edge.is_empty());
        assert!(edge_is_automatic(&boxes));
        // Ya automático: no hay nada que cambiar.
        assert!(!reset_edge(&mut boxes));
    }

    #[test]
    fn the_automatic_edge_button_leaves_the_rest_of_the_edits() {
        let mut boxes = fixed_edge_boxes();
        boxes.hub_diameter = "30 mm".to_string();
        boxes.shroud.p2_z = "20 mm".to_string();
        reset_edge(&mut boxes);
        assert_eq!(boxes.hub_diameter, "30 mm");
        assert_eq!(boxes.shroud.p2_z, "20 mm");
    }

    #[test]
    fn the_automatic_edge_button_can_be_undone() {
        let mut boxes = fixed_edge_boxes();
        let before = boxes.clone();
        let mut history = History::default();
        history.follow(&boxes);
        assert!(reset_edge(&mut boxes));
        history.record(&boxes, 1.0);
        assert!(history.undo(&mut boxes));
        assert_eq!(boxes, before);
        assert_eq!(boxes.edge_hub, "0.5");
    }

    #[test]
    fn the_edited_note_does_not_list_an_automatic_edge() {
        assert!(!edited_note(&MeridianEdits::default()).contains("borde de ataque"));
        let fixed = hm_engine::meridian_edits_of(&fixed_edge_boxes());
        assert!(edited_note(&fixed).contains("borde de ataque"));
    }

    #[test]
    fn the_edge_reading_gives_both_moments_and_whether_the_hub_is_automatic() {
        let result = edge_design();
        let auto = meridional_model(&result).unwrap();
        let text = edge_reading(&auto, &MeridianEdits::default());
        let p = &auto.params.edge_auto;
        assert!(text.contains("S cubo"), "{text}");
        assert!(text.contains(&format!("{:.0}", p.s_hub)), "{text}");
        assert!(text.contains(&format!("{:.0}", p.s_shroud)), "{text}");
        assert!(text.contains("automático"), "{text}");
        let fixed = meridional_model_with(
            &result,
            &MeridianEdits {
                edge_hub: Some(0.5),
                ..MeridianEdits::default()
            },
        )
        .unwrap();
        assert!(edge_reading(&fixed, &MeridianEdits::default()).contains("fijado"));
    }

    #[test]
    fn the_edge_hints_show_the_automatic_values() {
        let auto = meridional_model(&edge_design()).unwrap();
        let hints = edge_hints(&auto);
        assert_eq!(hints.hub_fraction, format!("{:.3}", auto.params.edge_hub));
        assert_eq!(
            hints.angles,
            [
                angle_text(auto.params.edge.auto.start_angle),
                angle_text(auto.params.edge.auto.end_angle),
            ]
        );
    }

    #[test]
    fn no_hint_carries_the_word_auto_inside_a_number_box() {
        let auto = meridional_model(&edge_design()).unwrap();
        let hints = edge_hints(&auto);
        let mut all = vec![
            hints.hub_fraction.clone(),
            hints.angles[0].clone(),
            hints.angles[1].clone(),
            hub_diameter_auto(&auto),
        ];
        all.extend(edge_auto_texts(&auto));
        for wall in Wall::ALL {
            all.extend(wall_auto_texts(auto.params.wall(wall)));
        }
        for text in &all {
            assert!(!text.contains("auto"), "{text:?}");
            assert!(!text.is_empty());
        }
        // Las longitudes llevan su unidad para que el campo la separe.
        assert!(hub_diameter_auto(&auto).ends_with(" mm"));
    }

    #[test]
    fn the_edge_shape_is_read_from_the_boxes() {
        let mut boxes = Meridian::default();
        assert_eq!(edge_shape_of(&boxes), EdgeChoice::Channel);
        boxes.edge_shape = "line".to_string();
        assert_eq!(edge_shape_of(&boxes), EdgeChoice::Line);
        // Lo escrito en las cajas del borde lo hace una Bézier editada.
        boxes.edge.p2_offset = "2 mm".to_string();
        assert_eq!(edge_shape_of(&boxes), EdgeChoice::Bezier);
    }

    #[test]
    fn choosing_the_line_or_the_channel_clears_the_bezier_boxes() {
        let mut boxes = fixed_edge_boxes();
        assert!(set_edge_shape(&mut boxes, EdgeChoice::Line, None));
        assert_eq!(boxes.edge_shape, "line");
        assert!(boxes.edge.is_empty());
        // La posición del borde no se toca: la forma es otra cosa.
        assert_eq!(
            (boxes.edge_shroud.as_str(), boxes.edge_hub.as_str()),
            ("0.1", "0.5")
        );
        assert!(!set_edge_shape(&mut boxes, EdgeChoice::Line, None));
        assert!(set_edge_shape(&mut boxes, EdgeChoice::Channel, None));
        assert!(boxes.edge_shape.is_empty());
        assert_eq!(edge_shape_of(&boxes), EdgeChoice::Channel);
    }

    #[test]
    fn choosing_the_bezier_writes_the_current_shape_into_the_boxes() {
        let result = edge_design();
        for (shape, mode) in [("", EdgeMode::Channel), ("line", EdgeMode::Line)] {
            let mut boxes = Meridian {
                edge_shape: shape.to_string(),
                ..Meridian::default()
            };
            let before = meridional_model_with(
                &result,
                &MeridianEdits {
                    edge_mode: mode,
                    ..MeridianEdits::default()
                },
            )
            .unwrap();
            assert!(set_edge_shape(
                &mut boxes,
                EdgeChoice::Bezier,
                Some(&before)
            ));
            assert_eq!(edge_shape_of(&boxes), EdgeChoice::Bezier);
            // Escrita la forma que había, el borde no se mueve (hasta el
            // redondeo de las cajas).
            let after =
                meridional_model_with(&result, &hm_engine::meridian_edits_of(&boxes)).unwrap();
            for (a, b) in before
                .params
                .edge
                .points
                .iter()
                .zip(&after.params.edge.points)
            {
                assert!(
                    (a[0] - b[0]).abs() < 0.02 && (a[1] - b[1]).abs() < 0.02,
                    "{shape}: {a:?} {b:?}"
                );
            }
            // Ya es Bézier: elegirla otra vez no cambia nada.
            assert!(!set_edge_shape(
                &mut boxes,
                EdgeChoice::Bezier,
                Some(&before)
            ));
        }
    }

    #[test]
    fn the_automatic_edge_button_also_clears_the_shape() {
        let mut boxes = Meridian {
            edge_shape: "line".to_string(),
            ..Meridian::default()
        };
        assert!(!edge_is_automatic(&boxes));
        assert!(reset_edge(&mut boxes));
        assert!(boxes.edge_shape.is_empty());
        assert!(edge_is_automatic(&boxes));
    }

    #[test]
    fn the_edited_note_lists_a_straight_edge() {
        let line = hm_engine::meridian_edits_of(&Meridian {
            edge_shape: "line".to_string(),
            ..Meridian::default()
        });
        assert!(edited_note(&line).contains("borde de ataque"));
    }

    #[test]
    fn the_edge_reading_names_the_shape() {
        let result = edge_design();
        let channel = meridional_model(&result).unwrap();
        let none = MeridianEdits::default();
        assert!(
            edge_reading(&channel, &none).contains("forma canal"),
            "{}",
            edge_reading(&channel, &none)
        );
        let straight = MeridianEdits {
            edge_mode: EdgeMode::Line,
            ..MeridianEdits::default()
        };
        let line = meridional_model_with(&result, &straight).unwrap();
        assert!(edge_reading(&line, &straight).contains("forma recta"));
        let curved = MeridianEdits {
            edge: EdgeEdit {
                p2_offset: Some(2.0),
                ..EdgeEdit::default()
            },
            ..MeridianEdits::default()
        };
        let bezier = meridional_model_with(&result, &curved).unwrap();
        assert!(edge_reading(&bezier, &curved).contains("forma Bézier"));
    }

    #[test]
    fn the_channel_graphs_have_no_legend_and_label_their_curves() {
        let model = default_model();
        let data = graph_data(&model, 0.01);
        let pal = &LIGHT;
        let units = ChannelUnits::of(&UnitPrefs::default());
        let area = channel_series(ChannelGraph::Area, &data, pal, &units);
        let names: Vec<&str> = area.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["A", "Recta entrada–salida"]);
        assert!(area.iter().all(|s| s.label));
        let curvature = channel_series(ChannelGraph::Curvature, &data, pal, &units);
        assert_eq!(curvature.len(), Wall::ALL.len());
        // El rombo de la curvatura máxima es una marca, no una serie.
        assert!(curvature.iter().all(|s| s.name != "Curvatura máxima"));
        let velocity = channel_series(ChannelGraph::Velocity, &data, pal, &units);
        assert_eq!(velocity.len(), 1);
        for graph in ChannelGraph::ALL {
            assert!(!graph.axes(&units).1.symbol.is_empty());
        }
    }

    #[test]
    fn the_channel_graphs_follow_the_preferred_area_and_length() {
        let model = default_model();
        let data = graph_data(&model, 0.01);
        let prefs = UnitPrefs {
            area: "m2",
            length: "in",
            ..UnitPrefs::default()
        };
        let units = ChannelUnits::of(&prefs);
        // Los datos de fábrica están en cm² y en mm.
        let area = channel_series(ChannelGraph::Area, &data, &LIGHT, &units);
        assert!((area[0].points[0][1] - data.area[0][1] * 1e-4).abs() < 1e-9);
        assert_eq!(ChannelGraph::Area.axes(&units).1.text(), "A, m²");
        let velocity = channel_series(ChannelGraph::Velocity, &data, &LIGHT, &units);
        let mm = data.velocity[1][0];
        assert!((velocity[0].points[1][0] - mm / 25.4).abs() < 1e-9);
        assert_eq!(ChannelGraph::Velocity.axes(&units).0.text(), "m, in");
        // La de fábrica del área es mm² (la primera de su lista).
        let defaults = ChannelUnits::of(&UnitPrefs::default());
        assert_eq!(ChannelGraph::Area.axes(&defaults).1.text(), "A, mm²");
    }
}
