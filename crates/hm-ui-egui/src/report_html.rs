//! El HTML autocontenido de la ficha técnica (E9): un solo archivo con su
//! CSS y las gráficas en SVG en línea, sin scripts ni recursos externos. Se
//! imprime a PDF desde el navegador. Sale del mismo `Doc` que la vista previa.
// Las tareas 7 y 8 de E9 lo van usando; hasta entonces hay piezas sin usar.
#![allow(dead_code)]

use std::fmt::Write as _;

use eframe::egui::Color32;

use crate::chart_export;
use crate::chart_geom::{self, Frame};
use crate::formulas;
use crate::report_doc::{Block, ChartSpec, Doc, NoteRow, Row, pair_rows};
use crate::theme::{self, Palette};

/// Ancho, en unidades del `viewBox`, con que se dibuja cada gráfica.
const CHART_WIDTH: f32 = 360.0;

/// Las hojas de estilo, con los colores de `theme::LIGHT` ya en hexadecimal.
fn css(p: &Palette) -> String {
    const TEMPLATE: &str = "
@page { size: A4; margin: 14mm }
* { box-sizing: border-box }
body { margin: 0; background: @BACKGROUND@; color: @TEXT@; font: 13px/1.45 \"IBM Plex Sans\", system-ui, -apple-system, \"Segoe UI\", sans-serif }
.sheet { max-width: 190mm; margin: 12mm auto; padding: 14mm; background: @PAPER@; border: 1px solid @AXIS@ }
h1 { margin: 0; font-size: 22px; color: @ACCENT@ }
h2 { margin: 22px 0 10px; padding-bottom: 3px; font-size: 12px; letter-spacing: .06em; text-transform: uppercase; color: @ACCENT@; border-bottom: 1.5px solid @ACCENT@; break-after: avoid }
h3 { margin: 0 0 2px; font-size: 13px }
.meta { margin: 4px 0 0; color: @WEAK@ }
.banner { margin: 8px 0 0; font-weight: 600; color: @ERROR@ }
header { padding-bottom: 8px; border-bottom: 1px solid @AXIS@ }
.pair { display: grid; grid-template-columns: 1fr 1fr; gap: 22px; align-items: start; margin-bottom: 12px }
table.facts { width: 100%; border-collapse: collapse; margin-bottom: 12px; break-inside: avoid }
table.facts caption { text-align: left; font-weight: 600; padding-bottom: 3px; border-bottom: 1px solid @AXIS@ }
table.facts th { text-align: left; font-weight: 400; color: @WEAK@ }
table.facts th, table.facts td { padding: 2px 0; border-bottom: 1px solid @GRID@ }
table.facts td { text-align: right; font-variant-numeric: tabular-nums }
figure { margin: 0 0 12px; break-inside: avoid }
svg { width: 100%; height: auto; display: block }
svg text { font: 10px \"IBM Plex Sans\", system-ui, sans-serif; fill: @WEAK@ }
svg text.title { font-weight: 600; fill: @TEXT@ }
.notes { list-style: none; margin: 0; padding: 0 }
.notes li { margin-bottom: 9px; break-inside: avoid }
.notes strong, .notes span, .notes em { display: block }
.notes em { font-style: normal; color: @WEAK@ }
.sev-error strong { color: @ERROR@ }
.sev-warn strong { color: @WARN@ }
.sev-info strong { color: @WEAK@ }
.muted { color: @WEAK@ }
article.formula { margin-bottom: 12px; break-inside: avoid }
article.formula p { margin: 1px 0; color: @WEAK@ }
article.formula p.expr { color: @TEXT@ }
article.formula p.val { color: @ACCENT@ }
section.bibliography { break-inside: avoid }
section.bibliography ul { margin: 4px 0 0; padding-left: 16px; color: @WEAK@ }
@media print { body { background: @PAPER@ } .sheet { margin: 0; padding: 0; border: 0; max-width: none } }
";
    [
        ("@BACKGROUND@", p.background),
        ("@PAPER@", p.paper),
        ("@TEXT@", p.text),
        ("@WEAK@", p.text_weak),
        ("@ACCENT@", p.accent),
        ("@AXIS@", p.chart_axis),
        ("@GRID@", p.grid),
        ("@ERROR@", p.error),
        ("@WARN@", p.warn),
    ]
    .into_iter()
    .fold(TEMPLATE.to_string(), |css, (name, color)| {
        css.replace(name, &hex(color))
    })
}

/// El documento HTML5 de la hoja.
pub(crate) fn render(doc: &Doc) -> String {
    let p = &theme::LIGHT;
    let mut out = String::new();
    let _ = write!(
        out,
        "<!doctype html>\n<html lang=\"es\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <title>{}</title>\n<style>{}</style>\n</head>\n<body>\n<main class=\"sheet\">\n",
        escape(&format!("{} · {}", doc.project, doc.title)),
        css(p),
    );
    let _ = writeln!(
        out,
        "<header>\n<h1>HidroMac Flow · {}</h1>\n<p class=\"meta\">{} · método {} · {}</p>",
        escape(&doc.title),
        escape(&doc.project),
        escape(&doc.method),
        escape(&doc.date),
    );
    if let Some(status) = &doc.status {
        let _ = writeln!(out, "<p class=\"banner\">{}</p>", escape(status));
    }
    out.push_str("</header>\n");
    for row in pair_rows(&doc.blocks) {
        match row {
            Row::One(block) => write_block(&mut out, p, block),
            Row::Pair(left, right) => {
                out.push_str("<div class=\"pair\">\n");
                write_block(&mut out, p, left);
                write_block(&mut out, p, right);
                out.push_str("</div>\n");
            }
        }
    }
    out.push_str("</main>\n</body>\n</html>\n");
    out
}

fn write_block(out: &mut String, p: &Palette, block: &Block) {
    match block {
        Block::Heading(text) => {
            let _ = writeln!(out, "<h2>{}</h2>", escape(text));
        }
        Block::Facts { title, rows } => {
            let _ = writeln!(
                out,
                "<table class=\"facts\">\n<caption>{}</caption>\n<tbody>",
                escape(title)
            );
            for (label, value) in rows {
                let _ = writeln!(
                    out,
                    "<tr><th scope=\"row\">{}</th><td>{}</td></tr>",
                    escape(label),
                    escape(value)
                );
            }
            out.push_str("</tbody>\n</table>\n");
        }
        Block::Chart(spec) => {
            let _ = writeln!(
                out,
                "<figure>\n{}\n</figure>",
                chart_svg_with(spec, CHART_WIDTH, p)
            );
        }
        Block::Notes(notes) => write_notes(out, notes),
        Block::Formula(sheet) => write_formula(out, sheet),
        Block::Bibliography => {
            out.push_str("<section class=\"bibliography\">\n<h3>Bibliografía</h3>\n<ul>\n");
            for book in formulas::BIBLIOGRAPHY {
                let _ = writeln!(
                    out,
                    "<li>{} — {}</li>",
                    escape(book.short),
                    escape(book.full)
                );
            }
            out.push_str("</ul>\n</section>\n");
        }
    }
}

fn write_notes(out: &mut String, notes: &[NoteRow]) {
    if notes.is_empty() {
        out.push_str("<p class=\"muted\">Sin avisos</p>\n");
        return;
    }
    out.push_str("<ul class=\"notes\">\n");
    for note in notes {
        let class = match note.severity {
            "Error" => "sev-error",
            "Aviso" => "sev-warn",
            _ => "sev-info",
        };
        let _ = write!(
            out,
            "<li class=\"{class}\"><strong>{} · {} · {}</strong><span>{}</span>",
            escape(note.severity),
            escape(&note.step),
            escape(&note.code),
            escape(&note.message)
        );
        if let Some(hint) = &note.hint {
            let _ = write!(out, "<em>→ {}</em>", escape(hint));
        }
        out.push_str("</li>\n");
    }
    out.push_str("</ul>\n");
}

fn write_formula(out: &mut String, sheet: &formulas::Sheet) {
    let _ = writeln!(
        out,
        "<article class=\"formula\">\n<h3>{}</h3>\n<p>{}</p>",
        escape(&sheet.title),
        escape(&sheet.id)
    );
    if let Some(expression) = &sheet.expression {
        let _ = writeln!(out, "<p class=\"expr\">{}</p>", escape(expression));
    }
    if let Some((symbol, value)) = &sheet.value {
        let _ = writeln!(
            out,
            "<p class=\"val\">En este diseño: {} = {}</p>",
            escape(symbol),
            escape(value)
        );
    }
    if !sheet.depends_on.is_empty() {
        let inputs: Vec<String> = sheet
            .depends_on
            .iter()
            .map(|(symbol, unit)| format!("{symbol} [{unit}]"))
            .collect();
        let _ = writeln!(out, "<p>Depende de: {}</p>", escape(&inputs.join(", ")));
    }
    let _ = writeln!(out, "<p>Validez: {}</p>", escape(&sheet.validity));
    let _ = writeln!(out, "<p>Fuente: {}</p>", escape(&sheet.source));
    if let Some(assumptions) = &sheet.assumptions {
        let _ = writeln!(out, "<p>Supuestos: {}</p>", escape(assumptions));
    }
    out.push_str("</article>\n");
}

/// Un número para un atributo SVG: un decimal, sin «.0» de sobra y nunca
/// `NaN` ni infinito.
fn num(value: f32) -> String {
    if !value.is_finite() {
        return "0".to_string();
    }
    let text = format!("{value:.1}");
    text.strip_suffix(".0").unwrap_or(&text).to_string()
}

/// Una gráfica como `<svg>` en línea, de `width` unidades de ancho.
pub(crate) fn chart_svg(spec: &ChartSpec, width: f32) -> String {
    chart_svg_with(spec, width, &theme::LIGHT)
}

fn chart_svg_with(spec: &ChartSpec, width: f32, p: &Palette) -> String {
    let frame = Frame::sheet(width);
    let geometry = chart_geom::layout(spec, &frame);
    let [x0, y0, x1, y1] = frame.plot();
    let mut svg = String::new();
    let _ = writeln!(
        svg,
        "<svg viewBox=\"0 0 {} {}\" role=\"img\" aria-label=\"{}\">",
        num(frame.width),
        num(frame.height),
        escape(&spec.title)
    );
    let _ = writeln!(
        svg,
        "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{}\" stroke=\"{}\"/>",
        num(x0),
        num(y0),
        num(x1 - x0),
        num(y1 - y0),
        hex(p.chart_bg),
        hex(p.chart_axis)
    );
    for tick in &geometry.x_ticks {
        let _ = writeln!(
            svg,
            "<line x1=\"{x}\" y1=\"{}\" x2=\"{x}\" y2=\"{}\" stroke=\"{}\"/>\n\
             <text x=\"{x}\" y=\"{}\" text-anchor=\"middle\">{}</text>",
            num(y0),
            num(y1),
            hex(p.chart_grid),
            num(y1 + 12.0),
            escape(&tick.label),
            x = num(tick.pos)
        );
    }
    for tick in &geometry.y_ticks {
        let _ = writeln!(
            svg,
            "<line x1=\"{}\" y1=\"{y}\" x2=\"{}\" y2=\"{y}\" stroke=\"{}\"/>\n\
             <text x=\"{}\" y=\"{}\" text-anchor=\"end\">{}</text>",
            num(x0),
            num(x1),
            hex(p.chart_grid),
            num(x0 - 4.0),
            num(tick.pos + 3.5),
            escape(&tick.label),
            y = num(tick.pos)
        );
    }
    let _ = writeln!(
        svg,
        "<text class=\"title\" x=\"2\" y=\"{}\">{}</text>\n\
         <text x=\"{}\" y=\"{}\" text-anchor=\"middle\">{}</text>",
        num(frame.top * 0.6),
        escape(&spec.y.text()),
        num((x0 + x1) / 2.0),
        num(frame.height - 6.0),
        escape(&spec.x.text())
    );
    for line in &geometry.lines {
        let points: Vec<String> = line
            .points
            .iter()
            .map(|point| format!("{},{}", num(point[0]), num(point[1])))
            .collect();
        if points.len() >= 2 {
            let dash = if line.dashed {
                " stroke-dasharray=\"5 4\""
            } else {
                ""
            };
            let _ = writeln!(
                svg,
                "<polyline fill=\"none\" stroke=\"{}\" stroke-width=\"{}\" stroke-linejoin=\"round\"{dash} points=\"{}\"/>",
                hex(line.color),
                num(line.width.max(1.5)),
                points.join(" ")
            );
        }
        if let Some(last) = line.points.last() {
            let _ = writeln!(
                svg,
                "<text x=\"{}\" y=\"{}\" text-anchor=\"end\" fill=\"{}\">{}</text>",
                num((last[0] - 2.0).min(x1 - 2.0)),
                num(last[1] - 4.0),
                hex(line.color),
                escape(&line.name)
            );
        }
    }
    if let Some(point) = geometry.design_point {
        let _ = writeln!(
            svg,
            "<circle cx=\"{}\" cy=\"{}\" r=\"3.5\" fill=\"{}\"/>",
            num(point[0]),
            num(point[1]),
            hex(p.marker)
        );
    }
    svg.push_str("</svg>");
    svg
}

/// Escapa `& < > " '` para ponerlo en un texto o en un atributo.
pub(crate) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for letter in text.chars() {
        match letter {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

/// `#rrggbb`. Los colores de la paleta son opacos.
pub(crate) fn hex(color: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", color.r(), color.g(), color.b())
}

/// El nombre de archivo que se sugiere al guardar: «ficha-tecnica-…».
pub(crate) fn suggested_name(project: &str, extension: &str) -> String {
    chart_export::suggested_file_name(&format!("ficha técnica {project}"), extension)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::{AxisTitle, Series};
    use crate::model::{Basis, Inputs, compute};
    use crate::report_doc::{Block, NoteRow, Section, Selection};
    use crate::report_preview::build_doc;
    use crate::settings::UnitPrefs;
    use hm_formula::Registry;

    fn outcome() -> crate::model::Outcome {
        compute(&Inputs::default(), &Basis::default()).unwrap()
    }

    fn doc_with(selection: &Selection, project: &str) -> Doc {
        build_doc(
            Some(&outcome()),
            selection,
            project,
            &Registry::all(),
            &UnitPrefs::default(),
        )
        .unwrap()
    }

    fn full(project: &str) -> String {
        render(&doc_with(&Selection::default(), project))
    }

    fn spec(series: Vec<Series>) -> ChartSpec {
        ChartSpec {
            title: "H".into(),
            x: AxisTitle {
                symbol: "Q",
                unit: "m³/h",
            },
            y: AxisTitle {
                symbol: "H",
                unit: "m",
            },
            series,
            design_point: None,
        }
    }

    fn curve(points: Vec<[f64; 2]>) -> Series {
        Series::new("H", points, crate::theme::LIGHT.head)
    }

    #[test]
    fn the_document_is_self_contained() {
        let html = full("end-suction");
        assert!(html.starts_with("<!doctype html>"));
        assert!(html.contains("<meta charset=\"utf-8\">"));
        for forbidden in [
            "<script", "http://", "https://", "src=", "<link", "@import", "url(",
        ] {
            assert!(!html.contains(forbidden), "lleva {forbidden}");
        }
    }

    #[test]
    fn escape_handles_the_five_characters() {
        assert_eq!(
            escape("a&b <c> \"d\" 'e'"),
            "a&amp;b &lt;c&gt; &quot;d&quot; &#39;e&#39;"
        );
        assert_eq!(escape("sin nada raro, ñ y η"), "sin nada raro, ñ y η");
    }

    #[test]
    fn a_project_named_with_markup_is_escaped() {
        let html = full("A&B <1> \"bomba\"");
        assert!(html.contains("A&amp;B &lt;1&gt; &quot;bomba&quot;"));
        assert!(!html.contains("<1>"));
        assert!(!html.contains("A&B"));
    }

    #[test]
    fn notes_and_formulas_are_escaped_too() {
        let mut doc = doc_with(&Selection::default(), "p");
        doc.blocks.push(Block::Notes(vec![NoteRow {
            step: "1 · <Paso>".into(),
            code: "HM-XXX-999".into(),
            message: "a < b & c".into(),
            hint: Some("usa \"x\"".into()),
            severity: "Aviso",
        }]));
        let html = render(&doc);
        assert!(html.contains("1 · &lt;Paso&gt;"));
        assert!(html.contains("a &lt; b &amp; c"));
        assert!(html.contains("usa &quot;x&quot;"));
    }

    #[test]
    fn a_chart_svg_has_one_polyline_per_series_with_points() {
        let svg = chart_svg(
            &spec(vec![
                curve(vec![[0.0, 1.0], [1.0, 2.0]]),
                curve(vec![[0.0, 2.0], [1.0, 3.0]]),
            ]),
            360.0,
        );
        assert!(svg.starts_with("<svg"));
        assert!(svg.contains("viewBox=\"0 0 360 270\""));
        assert_eq!(svg.matches("<polyline").count(), 2);
        assert!(svg.contains("H, m"));
        assert!(svg.contains("Q, m³/h"));
    }

    #[test]
    fn a_series_without_points_has_no_polyline() {
        let svg = chart_svg(&spec(vec![curve(vec![])]), 360.0);
        assert_eq!(svg.matches("<polyline").count(), 0);
        assert!(svg.contains("</svg>"));
    }

    #[test]
    fn no_nan_or_inf_in_the_svg() {
        let svg = chart_svg(
            &spec(vec![curve(vec![
                [0.0, 1.0],
                [f64::NAN, 2.0],
                [2.0, f64::INFINITY],
                [3.0, 4.0],
            ])]),
            360.0,
        );
        let lower = svg.to_lowercase();
        assert!(!lower.contains("nan") && !lower.contains("inf"), "{svg}");
    }

    #[test]
    fn dashed_series_use_a_dash_array() {
        let svg = chart_svg(
            &spec(vec![curve(vec![[0.0, 1.0], [1.0, 2.0]]).dashed()]),
            360.0,
        );
        assert!(svg.contains("stroke-dasharray"));
        let solid = chart_svg(&spec(vec![curve(vec![[0.0, 1.0], [1.0, 2.0]])]), 360.0);
        assert!(!solid.contains("stroke-dasharray"));
    }

    #[test]
    fn the_html_follows_the_doc_order_and_only_the_chosen_sections() {
        let html = full("p");
        let labels = [
            "Datos del proyecto",
            "Resultados",
            "Curvas",
            "Avisos",
            "Apéndice",
        ];
        let at: Vec<usize> = labels
            .iter()
            .map(|label| html.to_uppercase().find(&label.to_uppercase()).unwrap())
            .collect();
        assert!(at.windows(2).all(|pair| pair[0] < pair[1]), "{at:?}");
        let mut only = Selection::default();
        for section in Section::ALL {
            only.set(section, section == Section::Curves);
        }
        let curves = render(&doc_with(&only, "p"));
        assert!(curves.contains("<svg"));
        assert!(!curves.to_uppercase().contains("DATOS DEL PROYECTO"));
        assert!(!curves.to_uppercase().contains("APÉNDICE"));
    }

    #[test]
    fn hex_colours_are_six_digits() {
        let c = crate::theme::LIGHT.accent;
        assert_eq!(hex(c), format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b()));
        assert_eq!(hex(crate::theme::LIGHT.paper), "#ffffff");
        let html = full("p");
        assert!(!html.contains("rgba("));
        assert!(!html.contains("rgb("));
    }

    #[test]
    fn the_status_banner_appears_for_a_design_with_errors() {
        let mut doc = doc_with(&Selection::default(), "p");
        assert!(!render(&doc).contains("Diseño con errores"));
        doc.status = Some("Diseño con errores".into());
        assert!(render(&doc).contains("Diseño con errores"));
    }

    #[test]
    fn the_suggested_name_is_plain_ascii() {
        assert_eq!(
            suggested_name("end-suction", "html"),
            "ficha-tecnica-end-suction.html"
        );
        assert_eq!(
            suggested_name("Bomba Ñandú 1", "json"),
            "ficha-tecnica-bomba-nandu-1.json"
        );
    }

    #[test]
    fn the_html_is_balanced_enough_to_print() {
        let html = full("p");
        for tag in ["table", "figure", "article", "svg", "section", "main"] {
            let open = html.matches(&format!("<{tag}")).count();
            let close = html.matches(&format!("</{tag}>")).count();
            assert_eq!(open, close, "<{tag}> sin cerrar");
        }
        assert!(html.contains("@page"));
        assert!(html.contains("break-inside: avoid"));
        // Las dos columnas de una pareja empiezan arriba: la corta no se estira.
        assert!(html.contains("align-items: start"));
    }

    /// Escribe una muestra para mirarla en el navegador:
    /// `HMF_HTML_OUT=/ruta/muestra.html cargo test --release sample -- --ignored`.
    #[test]
    #[ignore = "solo escribe una muestra para mirarla a ojo"]
    fn sample_html_for_the_eye() {
        let Ok(path) = std::env::var("HMF_HTML_OUT") else {
            return;
        };
        std::fs::write(path, full("end-suction")).unwrap();
    }
}
