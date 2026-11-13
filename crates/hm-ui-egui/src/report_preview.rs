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
use crate::model::Outcome;
use crate::report_doc::{self, Block, ChartSpec, Doc, NoteRow, Selection};
use crate::settings::UnitPrefs;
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
    /// Página abierta, desde 0 (la usa la tarea 5).
    pub page: usize,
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
pub(crate) fn empty_text(has_outcome: bool, selection_is_empty: bool) -> &'static str {
    if !has_outcome {
        "Sin diseño todavía: corrige las entradas"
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
        .map_or(0, |elapsed| elapsed.as_secs() as i64);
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

/// Una fila de la hoja: un bloque solo o dos que comparten el ancho.
#[derive(Debug, PartialEq)]
pub(crate) enum Row<'a> {
    One(&'a Block),
    Pair(&'a Block, &'a Block),
}

/// Las tablas seguidas y las gráficas seguidas se juntan de dos en dos; lo
/// demás ocupa el ancho entero.
pub(crate) fn pair_rows(blocks: &[Block]) -> Vec<Row<'_>> {
    let same_kind = |a: &Block, b: &Block| {
        matches!(
            (a, b),
            (Block::Facts { .. }, Block::Facts { .. }) | (Block::Chart(_), Block::Chart(_))
        )
    };
    let mut rows = Vec::new();
    let mut index = 0;
    while index < blocks.len() {
        match blocks.get(index + 1) {
            Some(next) if same_kind(&blocks[index], next) => {
                rows.push(Row::Pair(&blocks[index], next));
                index += 2;
            }
            _ => {
                rows.push(Row::One(&blocks[index]));
                index += 1;
            }
        }
    }
    rows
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

/// Compone la hoja entera a `width` puntos de ancho. No pinta: devuelve las
/// formas para pintarlas donde convenga.
pub(crate) fn compose(painter: &egui::Painter, doc: &Doc, width: f32) -> Sheet {
    let p = &theme::LIGHT;
    let mut c = Composer {
        painter,
        shapes: Vec::new(),
        palette: p,
    };
    // El papel va primero; su alto se conoce al final.
    c.shapes.push(Shape::Noop);
    let inner = (width - 2.0 * PAD).max(1.0);
    let mut y = PAD;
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
    y += 14.0;
    let half = (inner - COLUMN_GAP) / 2.0;
    for row in pair_rows(&doc.blocks) {
        let height = match row {
            Row::One(block) => c.block(PAD, y, inner, block),
            Row::Pair(left, right) => {
                let a = c.block(PAD, y, half, left);
                let b = c.block(PAD + half + COLUMN_GAP, y, half, right);
                a.max(b)
            }
        };
        y += height + 12.0;
    }
    let height = y + PAD - 12.0;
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

/// La vista del paso 8: la hoja centrada, o el motivo por el que no hay.
pub(crate) fn show(ui: &mut egui::Ui, doc: Option<&Doc>, empty_reason: &str, _state: &mut State) {
    let Some(doc) = doc else {
        ui.label(empty_reason);
        return;
    };
    let available = ui.available_width();
    let width = sheet_scale(available - 2.0 * MARGIN);
    let sheet = compose(ui.painter(), doc, width);
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(MARGIN);
            let (rect, _) = ui.allocate_exact_size(
                vec2(available.max(width), sheet.height),
                egui::Sense::hover(),
            );
            let left = ((rect.width() - width) / 2.0).max(0.0);
            paint(ui.painter(), pos2(rect.min.x + left, rect.min.y), sheet);
            ui.add_space(MARGIN);
        });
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
            empty_text(false, false),
            "Sin diseño todavía: corrige las entradas"
        );
        assert_eq!(empty_text(true, true), "Marca al menos una sección");
        assert_eq!(empty_text(true, false), "");
    }

    #[test]
    fn show_without_a_doc_says_why_and_does_not_panic() {
        let ctx = context();
        run(&ctx, vec2(1000.0, 800.0), |ui| {
            show(ui, None, empty_text(false, false), &mut State::default());
        });
    }

    #[test]
    fn show_paints_every_block_of_a_full_doc_without_panic() {
        let ctx = context();
        let doc = doc();
        for size in [vec2(1000.0, 800.0), vec2(900.0, 600.0)] {
            run(&ctx, size, |ui| {
                show(ui, Some(&doc), "", &mut State::default());
            });
        }
    }

    #[test]
    fn the_composed_sheet_has_content_and_a_positive_height() {
        let ctx = context();
        let doc = doc();
        run(&ctx, vec2(1000.0, 800.0), |ui| {
            let sheet = compose(ui.painter(), &doc, 700.0);
            assert!(sheet.height > 400.0, "{}", sheet.height);
            assert!(sheet.shapes.len() > 100, "{}", sheet.shapes.len());
        });
    }

    #[test]
    fn the_sheet_ignores_the_dark_theme() {
        let ctx = context();
        ctx.set_theme(egui::Theme::Dark);
        let doc = doc();
        run(&ctx, vec2(1000.0, 800.0), |ui| {
            let sheet = compose(ui.painter(), &doc, 700.0);
            let Shape::Rect(paper) = &sheet.shapes[0] else {
                panic!("el papel va primero");
            };
            assert_eq!(paper.fill, theme::LIGHT.paper);
            assert_eq!(paper.rect.width(), 700.0);
        });
    }

    #[test]
    fn a_sheet_with_only_the_warnings_section_is_shorter() {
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
            let a = compose(ui.painter(), &short, 700.0).height;
            let b = compose(ui.painter(), &full, 700.0).height;
            assert!(a < b / 2.0, "{a} vs {b}");
        });
    }

    #[test]
    fn consecutive_tables_and_charts_are_paired() {
        let facts = |n: usize| Block::Facts {
            title: format!("t{n}"),
            rows: vec![],
        };
        let chart = || {
            Block::Chart(ChartSpec {
                title: "H".into(),
                x: crate::chart::AxisTitle {
                    symbol: "Q",
                    unit: "",
                },
                y: crate::chart::AxisTitle {
                    symbol: "H",
                    unit: "",
                },
                series: vec![],
                design_point: None,
            })
        };
        let blocks = vec![
            Block::Heading("R".into()),
            facts(1),
            facts(2),
            facts(3),
            Block::Heading("C".into()),
            chart(),
            chart(),
            chart(),
            chart(),
        ];
        let rows = pair_rows(&blocks);
        assert_eq!(rows.len(), 6);
        assert!(matches!(rows[0], Row::One(_)));
        assert!(matches!(rows[1], Row::Pair(..)));
        assert!(matches!(rows[2], Row::One(Block::Facts { .. })));
        assert!(matches!(rows[3], Row::One(Block::Heading(_))));
        assert!(matches!(rows[4], Row::Pair(..)));
        assert!(matches!(rows[5], Row::Pair(..)));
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
