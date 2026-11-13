//! Vista previa de la ficha técnica en el paso 8 (E9): una hoja clara y
//! centrada que se pinta a partir del `Doc`. La hoja siempre es de papel, con
//! los colores de `theme::LIGHT`, también con el tema oscuro, como lo que se
//! imprime.
// Las tareas 5 a 7 de E9 lo van usando; hasta entonces hay piezas sin usar.
#![allow(dead_code)]

use eframe::egui::{self, Color32, FontId, Pos2, Shape, Stroke, StrokeKind, Vec2, pos2, vec2};
use hm_formula::Registry;

use crate::chart_geom::{self, Frame};
use crate::fonts::{self, Weight};
use crate::formulas;
use crate::icons;
use crate::model::Outcome;
use crate::report_doc::{self, Block, ChartSpec, Doc, NoteRow, Row, Selection, pair_rows};
use crate::report_modals::{Design, Modal};
use crate::settings::{ToolbarStyle, UnitPrefs};
use crate::theme::{self, Palette};

/// Ancho máximo y mínimo de la hoja, en puntos.
const SHEET_MAX: f32 = 820.0;
const SHEET_MIN: f32 = 480.0;
/// Aire a los lados de la hoja dentro de la vista.
const MARGIN: f32 = 16.0;
/// Márgenes de la hoja y separación entre columnas.
const PAD: f32 = 28.0;
const COLUMN_GAP: f32 = 22.0;

/// Lo que recuerda la vista entre fotogramas. No se guarda en el proyecto.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct State {
    pub selection: Selection,
    /// Página abierta, desde 0.
    pub page: usize,
    /// Hay un modal encima: las teclas de página no cambian la hoja de fondo.
    /// Lo pone `main.rs` antes de cada fotograma.
    pub modal_open: bool,
}

impl State {
    /// Solo para las capturas: `HMF_PAGE=2` abre la segunda página (base 1).
    pub(crate) fn from_env(text: Option<&str>) -> Self {
        let page = text
            .and_then(|text| text.trim().parse::<usize>().ok())
            .map_or(0, |n| n.saturating_sub(1));
        Self {
            page,
            ..Self::default()
        }
    }
}

/// El ancho de la hoja para un ancho disponible: el que cabe, entre 480 y 820.
pub(crate) fn sheet_scale(available_width: f32) -> f32 {
    available_width.clamp(SHEET_MIN, SHEET_MAX)
}

/// Qué decir cuando no hay hoja que enseñar.
pub(crate) fn empty_text(design: Design, selection_is_empty: bool) -> &'static str {
    if let Some(reason) = design.reason() {
        reason
    } else if selection_is_empty {
        "Marca al menos una sección"
    } else {
        ""
    }
}

/// Arma la hoja del diseño actual con la fecha de hoy.
pub(crate) fn build_doc(
    outcome: Option<&Outcome>,
    selection: &Selection,
    project: &str,
    registry: &Registry,
    prefs: &UnitPrefs,
) -> Option<Doc> {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64)
        + report_doc::local_offset_seconds();
    report_doc::build(
        outcome,
        selection,
        project,
        hm_engine::METHOD,
        &report_doc::civil_date(seconds),
        registry,
        &theme::LIGHT,
        prefs,
    )
}

/// La hoja compuesta: formas relativas a su esquina y su alto.
pub(crate) struct Sheet {
    pub shapes: Vec<Shape>,
    pub height: f32,
}

struct Composer<'a> {
    painter: &'a egui::Painter,
    shapes: Vec<Shape>,
    palette: &'static Palette,
}

fn font(size: f32) -> FontId {
    FontId::new(size, fonts::family(Weight::Regular))
}

fn strong(size: f32) -> FontId {
    FontId::new(size, fonts::family(Weight::Semibold))
}

impl Composer<'_> {
    /// Texto con ajuste de línea; devuelve su alto.
    fn text(&mut self, at: Pos2, wrap: f32, text: &str, font: FontId, color: Color32) -> f32 {
        let galley = self
            .painter
            .layout(text.to_string(), font, color, wrap.max(1.0));
        let height = galley.size().y;
        self.shapes.push(Shape::galley(at, galley, color));
        height
    }

    /// Texto sin ajuste, pegado a `right` por su derecha; devuelve su alto.
    fn text_right(&mut self, right: f32, y: f32, text: &str, font: FontId, color: Color32) -> f32 {
        let galley = self.painter.layout_no_wrap(text.to_string(), font, color);
        let (width, height) = (galley.size().x, galley.size().y);
        self.shapes
            .push(Shape::galley(pos2(right - width, y), galley, color));
        height
    }

    /// Texto sin ajuste centrado en `center_x`.
    fn text_centered(&mut self, center_x: f32, y: f32, text: &str, font: FontId, color: Color32) {
        let galley = self.painter.layout_no_wrap(text.to_string(), font, color);
        let width = galley.size().x;
        self.shapes.push(Shape::galley(
            pos2(center_x - width / 2.0, y),
            galley,
            color,
        ));
    }

    fn rule(&mut self, x0: f32, x1: f32, y: f32, color: Color32) {
        self.shapes.push(Shape::line_segment(
            [pos2(x0, y), pos2(x1, y)],
            Stroke::new(1.0, color),
        ));
    }

    fn facts(&mut self, x: f32, y: f32, width: f32, title: &str, rows: &[(String, String)]) -> f32 {
        let p = self.palette;
        let mut height = self.text(pos2(x, y), width, title, strong(12.0), p.text) + 3.0;
        self.rule(x, x + width, y + height, p.chart_axis);
        height += 4.0;
        for (label, value) in rows {
            let label_height = self.text(
                pos2(x, y + height),
                width * 0.58,
                label,
                font(11.5),
                p.text_weak,
            );
            let value_height = self.text_right(x + width, y + height, value, font(11.5), p.text);
            height += label_height.max(value_height) + 3.0;
            self.rule(x, x + width, y + height - 1.5, p.grid);
        }
        height
    }

    fn chart(&mut self, x: f32, y: f32, width: f32, spec: &ChartSpec) -> f32 {
        let p = self.palette;
        let frame = Frame::sheet(width);
        let geometry = chart_geom::layout(spec, &frame);
        let at = |point: [f32; 2]| pos2(x + point[0], y + point[1]);
        let [px0, py0, px1, py1] = frame.plot();
        let plot = egui::Rect::from_min_max(at([px0, py0]), at([px1, py1]));
        self.shapes.push(Shape::rect_filled(plot, 0.0, p.chart_bg));
        for tick in &geometry.x_ticks {
            let (gx, label) = (x + tick.pos, &tick.label);
            self.shapes.push(Shape::line_segment(
                [pos2(gx, plot.min.y), pos2(gx, plot.max.y)],
                Stroke::new(1.0, p.chart_grid),
            ));
            self.text_centered(gx, plot.max.y + 3.0, label, font(10.0), p.text_weak);
        }
        for tick in &geometry.y_ticks {
            let gy = y + tick.pos;
            self.shapes.push(Shape::line_segment(
                [pos2(plot.min.x, gy), pos2(plot.max.x, gy)],
                Stroke::new(1.0, p.chart_grid),
            ));
            self.text_right(
                plot.min.x - 4.0,
                gy - 6.0,
                &tick.label,
                font(10.0),
                p.text_weak,
            );
        }
        self.shapes.push(Shape::rect_stroke(
            plot,
            0.0,
            Stroke::new(1.0, p.chart_axis),
            StrokeKind::Inside,
        ));
        self.text(
            pos2(x + 2.0, y + 1.0),
            width,
            &spec.y.text(),
            strong(10.5),
            p.text,
        );
        self.text_centered(
            plot.center().x,
            y + frame.height - 14.0,
            &spec.x.text(),
            font(10.5),
            p.text_weak,
        );
        for line in &geometry.lines {
            let points: Vec<Pos2> = line.points.iter().map(|point| at(*point)).collect();
            let stroke = Stroke::new(line.width.max(1.5), line.color);
            match points.as_slice() {
                [] => {}
                [only] => self
                    .shapes
                    .push(Shape::circle_filled(*only, 2.5, line.color)),
                _ if line.dashed => self
                    .shapes
                    .extend(Shape::dashed_line(&points, stroke, 5.0, 4.0)),
                _ => self.shapes.push(Shape::line(points.clone(), stroke)),
            }
            if let Some(last) = points.last() {
                self.text_right(
                    (last.x - 2.0).min(plot.max.x - 2.0),
                    last.y - 14.0,
                    &line.name,
                    font(10.0),
                    line.color,
                );
            }
        }
        if let Some(point) = geometry.design_point {
            self.shapes
                .push(Shape::circle_filled(at(point), 3.5, p.marker));
        }
        frame.height
    }

    fn notes(&mut self, x: f32, y: f32, width: f32, notes: &[NoteRow]) -> f32 {
        let p = self.palette;
        if notes.is_empty() {
            return self.text(pos2(x, y), width, "Sin avisos", font(11.5), p.text_weak);
        }
        let mut height = 0.0;
        for note in notes {
            let color = match note.severity {
                "Error" => p.error,
                "Aviso" => p.warn,
                _ => p.text_weak,
            };
            let head = format!("{} · {} · {}", note.severity, note.step, note.code);
            height += self.text(pos2(x, y + height), width, &head, strong(11.5), color) + 1.0;
            height += self.text(
                pos2(x, y + height),
                width,
                &note.message,
                font(11.5),
                p.text,
            );
            if let Some(hint) = &note.hint {
                height += 1.0;
                height += self.text(
                    pos2(x, y + height),
                    width,
                    &format!("→ {hint}"),
                    font(11.5),
                    p.text_weak,
                );
            }
            height += 9.0;
        }
        height
    }

    fn formula(&mut self, x: f32, y: f32, width: f32, sheet: &formulas::Sheet) -> f32 {
        let p = self.palette;
        let mut height = self.text(pos2(x, y), width, &sheet.title, strong(12.0), p.text);
        let mut line = |c: &mut Self, text: String, color: Color32| {
            height += 1.0 + c.text(pos2(x, y + height + 1.0), width, &text, font(11.5), color);
        };
        line(self, sheet.id.clone(), p.text_weak);
        if let Some(expression) = &sheet.expression {
            line(self, expression.clone(), p.text);
        }
        if let Some((symbol, value)) = &sheet.value {
            line(
                self,
                format!("En este diseño: {symbol} = {value}"),
                p.accent,
            );
        }
        if !sheet.depends_on.is_empty() {
            let inputs: Vec<String> = sheet
                .depends_on
                .iter()
                .map(|(symbol, unit)| format!("{symbol} [{unit}]"))
                .collect();
            line(
                self,
                format!("Depende de: {}", inputs.join(", ")),
                p.text_weak,
            );
        }
        line(self, format!("Validez: {}", sheet.validity), p.text_weak);
        line(self, source_line(sheet), p.text_weak);
        if let Some(assumptions) = &sheet.assumptions {
            line(self, format!("Supuestos: {assumptions}"), p.text_weak);
        }
        height + 10.0
    }

    fn bibliography(&mut self, x: f32, y: f32, width: f32) -> f32 {
        let p = self.palette;
        let mut height = self.text(pos2(x, y), width, "Bibliografía", strong(12.0), p.text) + 4.0;
        for book in formulas::BIBLIOGRAPHY {
            let text = format!("{} — {}", book.short, book.full);
            height += self.text(pos2(x, y + height), width, &text, font(11.5), p.text_weak) + 3.0;
        }
        height
    }

    /// Dibuja un bloque en un hueco de ancho `width`; devuelve su alto.
    fn block(&mut self, x: f32, y: f32, width: f32, block: &Block) -> f32 {
        let p = self.palette;
        match block {
            Block::Heading(text) => {
                let height = self.text(
                    pos2(x, y + 8.0),
                    width,
                    &text.to_uppercase(),
                    strong(11.0),
                    p.accent,
                );
                self.rule(x, x + width, y + 8.0 + height + 2.0, p.accent);
                height + 20.0
            }
            Block::Facts { title, rows } => self.facts(x, y, width, title, rows),
            Block::Chart(spec) => self.chart(x, y, width, spec),
            Block::Notes(notes) => self.notes(x, y, width, notes),
            Block::Formula(sheet) => self.formula(x, y, width, sheet),
            Block::Bibliography => self.bibliography(x, y, width),
        }
    }
}

/// La línea de la fuente de una ficha. `Sheet::source` ya trae el libro
/// completo: no se vuelve a expandir.
fn source_line(sheet: &formulas::Sheet) -> String {
    format!("Fuente: {}", sheet.source)
}

/// Separación vertical entre filas de la hoja.
const ROW_GAP: f32 = 12.0;
/// Ancho de la columna de miniaturas y de cada miniatura.
const THUMB_COLUMN: f32 = 88.0;
const THUMB_WIDTH: f32 = 56.0;

/// Una página A4 vertical al ancho dado.
pub(crate) fn page_height(width: f32) -> f32 {
    width * 297.0 / 210.0
}

/// Qué es un bloque, para dibujar su barra en la miniatura.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Heading,
    Table,
    Chart,
    Text,
}

fn kind_of(block: &Block) -> Kind {
    match block {
        Block::Heading(_) => Kind::Heading,
        Block::Facts { .. } => Kind::Table,
        Block::Chart(_) => Kind::Chart,
        Block::Notes(_) | Block::Formula(_) | Block::Bibliography => Kind::Text,
    }
}

/// La hoja repartida en páginas, medida con el ancho con que se va a pintar.
pub(crate) struct Paged {
    pub width: f32,
    /// Rangos de bloques de cada página.
    pub ranges: Vec<std::ops::Range<usize>>,
    /// Para las miniaturas: clase y alto de cada fila de cada página.
    pub thumbs: Vec<Vec<(Kind, f32)>>,
}

fn scratch<'a>(painter: &'a egui::Painter) -> Composer<'a> {
    Composer {
        painter,
        shapes: Vec::new(),
        palette: &theme::LIGHT,
    }
}

/// Dibuja una fila con su esquina superior izquierda en `(PAD, y)`; devuelve
/// su alto.
fn draw_row(c: &mut Composer<'_>, y: f32, row: &Row<'_>, inner: f32) -> f32 {
    let half = (inner - COLUMN_GAP) / 2.0;
    match row {
        Row::One(block) => c.block(PAD, y, inner, block),
        Row::Pair(left, right) => {
            let a = c.block(PAD, y, half, left);
            let b = c.block(PAD + half + COLUMN_GAP, y, half, right);
            a.max(b)
        }
    }
}

/// El alto de una fila sin dejar nada pintado.
fn row_height(painter: &egui::Painter, row: &Row<'_>, inner: f32) -> f32 {
    draw_row(&mut scratch(painter), 0.0, row, inner)
}

/// La cabecera: completa en la primera página, una línea en las demás.
/// Devuelve dónde empieza el contenido.
fn header(c: &mut Composer<'_>, doc: &Doc, width: f32, first: bool) -> f32 {
    let p = c.palette;
    let inner = (width - 2.0 * PAD).max(1.0);
    let mut y = PAD;
    if !first {
        c.text(
            pos2(PAD, y),
            inner,
            &format!("HidroMac Flow · {} · {}", doc.title, doc.project),
            font(10.0),
            p.text_weak,
        );
        c.text_right(width - PAD, y, &doc.date, font(10.0), p.text_weak);
        c.rule(PAD, width - PAD, y + 16.0, p.chart_axis);
        return y + 30.0;
    }
    c.text(
        pos2(PAD, y),
        inner,
        &format!("HidroMac Flow · {}", doc.title),
        strong(20.0),
        p.accent,
    );
    let head = c.text_right(width - PAD, y + 6.0, &doc.date, font(11.5), p.text_weak);
    y += head.max(24.0) + 12.0;
    y += c.text(
        pos2(PAD, y),
        inner,
        &format!("{} · método {}", doc.project, doc.method),
        font(12.0),
        p.text_weak,
    ) + 4.0;
    if let Some(status) = &doc.status {
        y += c.text(pos2(PAD, y), inner, status, strong(12.0), p.error) + 4.0;
    }
    c.rule(PAD, width - PAD, y + 4.0, p.chart_axis);
    y + 14.0
}

/// Mide y reparte la hoja en páginas A4 al ancho `width`.
pub(crate) fn paginate_doc(painter: &egui::Painter, doc: &Doc, width: f32) -> Paged {
    let inner = (width - 2.0 * PAD).max(1.0);
    let page = page_height(width);
    let first_top = header(&mut scratch(painter), doc, width, true);
    let other_top = header(&mut scratch(painter), doc, width, false);
    let ranges = report_doc::paginate(
        &doc.blocks,
        page - first_top - PAD,
        page - other_top - PAD,
        ROW_GAP,
        &|row| row_height(painter, row, inner),
    );
    let thumbs = ranges
        .iter()
        .map(|range| {
            pair_rows(&doc.blocks[range.clone()])
                .iter()
                .map(|row| {
                    let first = match row {
                        Row::One(block) | Row::Pair(block, _) => block,
                    };
                    (kind_of(first), row_height(painter, row, inner))
                })
                .collect()
        })
        .collect();
    Paged {
        width,
        ranges,
        thumbs,
    }
}

/// Compone una página: papel A4 (más alto si una fila no cabe en una), la
/// cabecera, sus filas y el «Página n/N» al pie. No pinta: devuelve las
/// formas para pintarlas donde convenga.
pub(crate) fn compose_page(
    painter: &egui::Painter,
    doc: &Doc,
    paged: &Paged,
    page: usize,
) -> Sheet {
    let p = &theme::LIGHT;
    let width = paged.width;
    let inner = (width - 2.0 * PAD).max(1.0);
    let mut c = scratch(painter);
    // El papel va primero; su alto se conoce al final.
    c.shapes.push(Shape::Noop);
    let mut y = header(&mut c, doc, width, page == 0);
    let range = paged.ranges.get(page).cloned().unwrap_or(0..0);
    for row in pair_rows(&doc.blocks[range]) {
        y += draw_row(&mut c, y, &row, inner) + ROW_GAP;
    }
    let height = page_height(width).max(y + PAD - ROW_GAP);
    c.text_centered(
        width / 2.0,
        height - 22.0,
        &format!("Página {}/{}", page + 1, paged.ranges.len()),
        font(10.0),
        p.text_weak,
    );
    c.shapes[0] = Shape::Rect(egui::epaint::RectShape::new(
        egui::Rect::from_min_size(Pos2::ZERO, vec2(width, height)),
        0.0,
        p.paper,
        Stroke::new(1.0, p.chart_axis),
        StrokeKind::Inside,
    ));
    Sheet {
        shapes: c.shapes,
        height,
    }
}

/// Pinta la hoja con su esquina en `origin`.
fn paint(painter: &egui::Painter, origin: Pos2, sheet: Sheet) {
    let shift: Vec2 = origin.to_vec2();
    painter.extend(sheet.shapes.into_iter().map(|mut shape| {
        shape.translate(shift);
        shape
    }));
}

/// La página tras pulsar una tecla (`delta` -1 o +1), sin salirse.
pub(crate) fn step_page(page: usize, pages: usize, delta: i32) -> usize {
    let last = pages.saturating_sub(1);
    (page as i64 + i64::from(delta)).clamp(0, last as i64) as usize
}

/// La columna de miniaturas; devuelve la página pulsada.
fn thumbnails(ui: &mut egui::Ui, paged: &Paged, open: usize) -> Option<usize> {
    let p = &theme::LIGHT;
    let scale = THUMB_WIDTH / paged.width;
    let mut picked = None;
    egui::ScrollArea::vertical()
        .id_salt("report_thumbs")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(MARGIN);
            for (index, rows) in paged.thumbs.iter().enumerate() {
                let size = vec2(THUMB_WIDTH, page_height(THUMB_WIDTH));
                let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
                let painter = ui.painter();
                painter.rect_filled(rect, 0.0, p.paper);
                let selected = index == open;
                let border = if selected {
                    Stroke::new(2.0, p.accent)
                } else {
                    Stroke::new(1.0, p.chart_axis)
                };
                painter.rect_stroke(rect, 0.0, border, StrokeKind::Inside);
                let mut y = rect.min.y + PAD * scale;
                let (x0, x1) = (rect.min.x + PAD * scale, rect.max.x - PAD * scale);
                for (kind, height) in rows {
                    let bar = (height * scale).max(2.0);
                    let (color, bar) = match kind {
                        Kind::Heading => (p.accent_soft, bar.min(3.0)),
                        Kind::Table => (p.grid, bar),
                        Kind::Chart => (p.chart_grid, bar),
                        Kind::Text => (p.grid, bar),
                    };
                    let bar_rect = egui::Rect::from_min_max(pos2(x0, y), pos2(x1, y + bar));
                    painter.rect_filled(bar_rect.intersect(rect), 0.0, color);
                    y += bar + ROW_GAP * scale;
                }
                ui.add_space(2.0);
                ui.label(egui::RichText::new((index + 1).to_string()).small().weak());
                ui.add_space(6.0);
                if response.clicked() {
                    picked = Some(index);
                }
            }
        });
    picked
}

impl State {
    /// Deja la página abierta dentro de `pages` (al quitar secciones puede
    /// haber menos que antes).
    pub(crate) fn clamp(&mut self, pages: usize) {
        self.page = self.page.min(pages.saturating_sub(1));
    }
}

/// Alto de la barra de botones sobre la hoja.
const TOOLBAR_HEIGHT: f32 = 34.0;

/// El ancho de la hoja para el ancho de la zona del paso (miniaturas y
/// márgenes aparte).
pub(crate) fn sheet_width_for(body_width: f32) -> f32 {
    sheet_scale(body_width - THUMB_COLUMN - 2.0 * MARGIN)
}

/// Los botones pasan solos a solo icono en ventanas estrechas, como los de la
/// barra superior.
pub(crate) fn toolbar_style(wanted: ToolbarStyle, window_width: f32) -> ToolbarStyle {
    icons::effective_style(wanted, window_width)
}

/// Los botones «Secciones…» y «Exportar…»; devuelve el modal pedido.
fn toolbar(ui: &mut egui::Ui, style: ToolbarStyle) -> Option<Modal> {
    let mut asked = None;
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.add_space(MARGIN);
        let export = icons::icon_button(ui, icons::EXPORT, "Exportar…", style);
        if ui.add(export).on_hover_text("Exportar…").clicked() {
            asked = Some(Modal::Export);
        }
        let sections = icons::icon_button(ui, icons::SECTIONS, "Secciones…", style);
        if ui
            .add(sections)
            .on_hover_text("Secciones del reporte")
            .clicked()
        {
            asked = Some(Modal::Sections);
        }
    });
    asked
}

/// La vista del paso 8: la barra de botones, las miniaturas a la izquierda y
/// la página abierta a la derecha, o el motivo por el que no hay hoja.
/// Devuelve el modal que pidió el usuario.
pub(crate) fn show(
    ui: &mut egui::Ui,
    doc: Option<&Doc>,
    empty_reason: &str,
    state: &mut State,
    style: ToolbarStyle,
) -> Option<Modal> {
    let full = ui.available_rect_before_wrap();
    let bar_rect = egui::Rect::from_min_size(full.min, vec2(full.width(), TOOLBAR_HEIGHT));
    let body = egui::Rect::from_min_max(pos2(full.min.x, full.min.y + TOOLBAR_HEIGHT), full.max);
    let mut asked = None;
    let style = toolbar_style(style, ui.ctx().content_rect().width());
    ui.scope_builder(egui::UiBuilder::new().max_rect(bar_rect), |ui| {
        asked = toolbar(ui, style);
    });
    let Some(doc) = doc else {
        ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
            ui.add_space(MARGIN);
            ui.horizontal(|ui| {
                ui.add_space(MARGIN);
                ui.label(empty_reason);
            });
        });
        return asked;
    };
    let thumbs_rect = egui::Rect::from_min_size(body.min, vec2(THUMB_COLUMN, body.height()));
    let sheet_rect =
        egui::Rect::from_min_max(pos2(body.min.x + THUMB_COLUMN, body.min.y), body.max);
    let width = sheet_width_for(body.width());
    let paged = paginate_doc(ui.painter(), doc, width);
    state.clamp(paged.ranges.len());
    if !state.modal_open && ui.rect_contains_pointer(sheet_rect) {
        let delta = ui.input(|input| {
            i32::from(
                input.key_pressed(egui::Key::PageDown) || input.key_pressed(egui::Key::ArrowDown),
            ) - i32::from(
                input.key_pressed(egui::Key::PageUp) || input.key_pressed(egui::Key::ArrowUp),
            )
        });
        state.page = step_page(state.page, paged.ranges.len(), delta);
    }
    let open = state.page;
    let mut picked = None;
    ui.scope_builder(egui::UiBuilder::new().max_rect(thumbs_rect), |ui| {
        picked = thumbnails(ui, &paged, open);
    });
    if let Some(page) = picked {
        state.page = page;
    }
    let page = state.page;
    ui.scope_builder(egui::UiBuilder::new().max_rect(sheet_rect), |ui| {
        let sheet = compose_page(ui.painter(), doc, &paged, page);
        egui::ScrollArea::vertical()
            .id_salt(("report_page", page))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(MARGIN);
                let (rect, _) = ui.allocate_exact_size(
                    vec2(sheet_rect.width().max(width), sheet.height),
                    egui::Sense::hover(),
                );
                let left = ((rect.width() - width) / 2.0).max(0.0);
                paint(ui.painter(), pos2(rect.min.x + left, rect.min.y), sheet);
                ui.add_space(MARGIN);
            });
    });
    asked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Basis, Inputs, compute};
    use crate::report_doc::Section;
    use crate::settings::{TextSize, Typeface};

    fn context() -> egui::Context {
        let ctx = egui::Context::default();
        fonts::install(&ctx, Typeface::Plex);
        theme::install(&ctx, TextSize::Normal);
        ctx
    }

    fn doc() -> Doc {
        let outcome = compute(&Inputs::default(), &Basis::default()).unwrap();
        build_doc(
            Some(&outcome),
            &Selection::default(),
            "end-suction",
            &Registry::all(),
            &UnitPrefs::default(),
        )
        .unwrap()
    }

    fn run(ctx: &egui::Context, size: Vec2, body: impl FnMut(&mut egui::Ui)) {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, size)),
            ..Default::default()
        };
        let _ = ctx.run_ui(raw, body);
    }

    #[test]
    fn the_sheet_scales_to_the_width_without_going_over_820() {
        assert_eq!(sheet_scale(2000.0), 820.0);
        assert_eq!(sheet_scale(700.0), 700.0);
        assert_eq!(sheet_scale(300.0), 480.0);
    }

    #[test]
    fn empty_text_says_why() {
        assert_eq!(
            empty_text(Design::Missing, false),
            "Sin diseño todavía: corrige las entradas"
        );
        assert!(empty_text(Design::Outdated, false).contains("errores o cambiaron"));
        assert_eq!(
            empty_text(Design::Current, true),
            "Marca al menos una sección"
        );
        assert_eq!(empty_text(Design::Current, false), "");
    }

    #[test]
    fn show_without_a_doc_says_why_and_does_not_panic() {
        let ctx = context();
        run(&ctx, vec2(1000.0, 800.0), |ui| {
            let _ = show(
                ui,
                None,
                empty_text(Design::Missing, false),
                &mut State::default(),
                ToolbarStyle::IconsAndText,
            );
        });
    }

    #[test]
    fn show_paints_every_block_of_a_full_doc_without_panic() {
        let ctx = context();
        let doc = doc();
        for size in [vec2(1000.0, 800.0), vec2(900.0, 600.0)] {
            run(&ctx, size, |ui| {
                let _ = show(
                    ui,
                    Some(&doc),
                    "",
                    &mut State::default(),
                    ToolbarStyle::IconsAndText,
                );
            });
        }
    }

    #[test]
    fn the_composed_sheet_has_content_and_a_positive_height() {
        let ctx = context();
        let doc = doc();
        run(&ctx, vec2(1000.0, 800.0), |ui| {
            let paged = paginate_doc(ui.painter(), &doc, 700.0);
            let sheet = compose_page(ui.painter(), &doc, &paged, 0);
            assert!(
                sheet.height >= page_height(700.0) - 0.01,
                "{}",
                sheet.height
            );
            assert!(sheet.shapes.len() > 20, "{}", sheet.shapes.len());
        });
    }

    #[test]
    fn the_sheet_ignores_the_dark_theme() {
        let ctx = context();
        ctx.set_theme(egui::Theme::Dark);
        let doc = doc();
        run(&ctx, vec2(1000.0, 800.0), |ui| {
            let paged = paginate_doc(ui.painter(), &doc, 700.0);
            let sheet = compose_page(ui.painter(), &doc, &paged, 0);
            let Shape::Rect(paper) = &sheet.shapes[0] else {
                panic!("el papel va primero");
            };
            assert_eq!(paper.fill, theme::LIGHT.paper);
            assert_eq!(paper.rect.width(), 700.0);
        });
    }

    #[test]
    fn the_full_sheet_has_several_pages_and_the_warnings_alone_have_one() {
        let ctx = context();
        let outcome = compute(&Inputs::default(), &Basis::default()).unwrap();
        let mut only_warnings = Selection::default();
        for section in Section::ALL {
            only_warnings.set(section, section == Section::Warnings);
        }
        let short = build_doc(
            Some(&outcome),
            &only_warnings,
            "p",
            &Registry::all(),
            &UnitPrefs::default(),
        )
        .unwrap();
        let full = doc();
        run(&ctx, vec2(1000.0, 800.0), |ui| {
            let a = paginate_doc(ui.painter(), &short, 700.0);
            let b = paginate_doc(ui.painter(), &full, 700.0);
            assert_eq!(a.ranges.len(), 1);
            assert!(b.ranges.len() >= 3, "{}", b.ranges.len());
            // Las páginas cubren todos los bloques, sin huecos.
            assert_eq!(b.ranges[0].start, 0);
            assert_eq!(b.ranges.last().unwrap().end, full.blocks.len());
        });
    }

    #[test]
    fn every_page_is_a4_unless_a_row_does_not_fit() {
        let ctx = context();
        let doc = doc();
        run(&ctx, vec2(1000.0, 800.0), |ui| {
            let paged = paginate_doc(ui.painter(), &doc, 700.0);
            for page in 0..paged.ranges.len() {
                let sheet = compose_page(ui.painter(), &doc, &paged, page);
                assert!(sheet.height >= page_height(700.0) - 0.01);
                assert!(
                    sheet.height < page_height(700.0) * 1.3,
                    "la página {page} se sale: {}",
                    sheet.height
                );
            }
        });
    }

    #[test]
    fn thumbnails_describe_every_row_of_every_page() {
        let ctx = context();
        let doc = doc();
        run(&ctx, vec2(1000.0, 800.0), |ui| {
            let paged = paginate_doc(ui.painter(), &doc, 700.0);
            assert_eq!(paged.thumbs.len(), paged.ranges.len());
            assert!(paged.thumbs.iter().all(|rows| !rows.is_empty()));
            assert!(paged.thumbs.iter().flatten().all(|(_, h)| *h > 0.0));
            assert!(
                paged
                    .thumbs
                    .iter()
                    .flatten()
                    .any(|(kind, _)| *kind == Kind::Chart)
            );
        });
    }

    #[test]
    fn the_open_page_is_clamped_when_the_selection_shrinks() {
        let mut state = State {
            page: 2,
            ..State::default()
        };
        state.clamp(1);
        assert_eq!(state.page, 0);
        state.page = 5;
        state.clamp(3);
        assert_eq!(state.page, 2);
        state.clamp(0);
        assert_eq!(state.page, 0);
    }

    #[test]
    fn step_page_stays_inside_the_pages() {
        assert_eq!(step_page(0, 3, -1), 0);
        assert_eq!(step_page(2, 3, 1), 2);
        assert_eq!(step_page(1, 3, 1), 2);
        assert_eq!(step_page(1, 3, -1), 0);
        assert_eq!(step_page(0, 0, 1), 0);
    }

    #[test]
    fn show_a_later_page_and_a_page_past_the_end_do_not_panic() {
        let ctx = context();
        let doc = doc();
        for page in [1, 99] {
            let mut state = State {
                page,
                ..State::default()
            };
            run(&ctx, vec2(900.0, 600.0), |ui| {
                let _ = show(ui, Some(&doc), "", &mut state, ToolbarStyle::IconsAndText);
            });
        }
    }

    /// Un contexto con la letra Grande y una ventana de `size`.
    fn large_context() -> egui::Context {
        let ctx = egui::Context::default();
        fonts::install(&ctx, Typeface::Plex);
        theme::install(&ctx, TextSize::Large);
        ctx
    }

    #[test]
    fn the_preview_fits_a_900x600_window_with_large_text() {
        // La zona del paso en una ventana de 900×600: sin el carril (218) ni
        // la barra superior (~110).
        let size = vec2(900.0 - 218.0, 600.0 - 110.0);
        let ctx = large_context();
        let doc = doc();
        for page in 0..3 {
            let mut state = State {
                page,
                ..State::default()
            };
            run(&ctx, size, |ui| {
                let _ = show(ui, Some(&doc), "", &mut state, ToolbarStyle::IconsAndText);
            });
            let used = ctx.globally_used_rect();
            assert!(used.width() > 400.0, "página {page} sin pintar: {used:?}");
            assert!(used.max.x <= size.x + 0.5, "página {page}: {used:?}");
        }
    }

    #[test]
    fn the_sheet_width_fits_every_window_width() {
        let mut width = 600.0;
        while width <= 2400.0 {
            let sheet = sheet_width_for(width);
            assert!(
                THUMB_COLUMN + 2.0 * MARGIN + sheet <= width + 0.01,
                "{width}: hoja de {sheet}"
            );
            assert!((SHEET_MIN..=SHEET_MAX).contains(&sheet));
            width += 50.0;
        }
    }

    #[test]
    fn the_toolbar_buttons_collapse_to_icons_in_a_small_window() {
        assert_eq!(
            toolbar_style(ToolbarStyle::IconsAndText, 900.0),
            ToolbarStyle::IconsOnly
        );
        assert_eq!(
            toolbar_style(ToolbarStyle::IconsAndText, 1360.0),
            ToolbarStyle::IconsAndText
        );
        // Y se pintan sin pánico en las dos formas.
        let ctx = large_context();
        let doc = doc();
        for style in [ToolbarStyle::IconsOnly, ToolbarStyle::IconsAndText] {
            run(&ctx, vec2(682.0, 490.0), |ui| {
                let _ = show(ui, Some(&doc), "", &mut State::default(), style);
            });
        }
    }

    /// Pulsa `↓` con el puntero sobre la hoja y devuelve la página resultante.
    fn page_after_arrow_down(modal_open: bool) -> usize {
        let ctx = large_context();
        let doc = doc();
        let mut state = State {
            modal_open,
            ..State::default()
        };
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(900.0, 600.0))),
            events: vec![
                egui::Event::PointerMoved(pos2(500.0, 300.0)),
                egui::Event::Key {
                    key: egui::Key::ArrowDown,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        };
        let _ = ctx.run_ui(raw, |ui| {
            let _ = show(ui, Some(&doc), "", &mut state, ToolbarStyle::IconsOnly);
        });
        state.page
    }

    #[test]
    fn the_page_keys_do_nothing_with_a_modal_open() {
        // Con la hoja libre, ↓ pasa de página (así la prueba no es vacía).
        assert_eq!(page_after_arrow_down(false), 1);
        assert_eq!(page_after_arrow_down(true), 0);
    }

    #[test]
    fn the_source_line_does_not_repeat_the_full_book_name() {
        let doc = doc();
        let sheets: Vec<&formulas::Sheet> = doc
            .blocks
            .iter()
            .filter_map(|block| match block {
                Block::Formula(sheet) => Some(sheet),
                _ => None,
            })
            .collect();
        assert!(!sheets.is_empty());
        for book in formulas::BIBLIOGRAPHY {
            for sheet in &sheets {
                let line = source_line(sheet);
                assert!(
                    line.matches(book.full).count() <= 1,
                    "{} repetido en {line}",
                    book.full
                );
            }
        }
    }

    #[test]
    fn the_page_comes_from_the_env_in_base_one() {
        assert_eq!(State::from_env(Some("2")).page, 1);
        assert_eq!(State::from_env(Some("0")).page, 0);
        assert_eq!(State::from_env(Some("x")).page, 0);
        assert_eq!(State::from_env(None).page, 0);
    }
}
