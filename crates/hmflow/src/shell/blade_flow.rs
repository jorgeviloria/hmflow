//! Mapa del paso entre álabes en el editor de líneas medias.

use eframe::egui::{self, Align2, Color32, FontId, RichText, Sense, Stroke, pos2, vec2};
use hm_design::blade_flow::{BladeFlowError, BladePassage, FlowPoint};

use crate::kit::tokens::Tokens;

#[derive(Clone, Copy, Default, PartialEq)]
enum Quantity {
    #[default]
    Relative,
    Absolute,
    Meridional,
    Tangential,
    StaticPressure,
    TotalPressure,
}

impl Quantity {
    const ALL: [Self; 6] = [
        Self::Relative,
        Self::Absolute,
        Self::Meridional,
        Self::Tangential,
        Self::StaticPressure,
        Self::TotalPressure,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Relative => "Velocidad relativa",
            Self::Absolute => "Velocidad absoluta",
            Self::Meridional => "Velocidad meridional",
            Self::Tangential => "Velocidad relativa tangencial",
            Self::StaticPressure => "Presión estática relativa al ataque",
            Self::TotalPressure => "Presión total relativa al ataque",
        }
    }

    fn unit(self) -> &'static str {
        match self {
            Self::StaticPressure | Self::TotalPressure => "kPa",
            _ => "m/s",
        }
    }

    fn get(self, point: &FlowPoint) -> f64 {
        match self {
            Self::Relative => point.meridional.hypot(point.tangential),
            Self::Absolute => point.absolute_speed,
            Self::Meridional => point.meridional,
            Self::Tangential => point.tangential,
            Self::StaticPressure => point.static_pressure_rise * 0.001,
            Self::TotalPressure => point.total_pressure_rise * 0.001,
        }
    }
}

pub(super) fn show(
    ui: &mut egui::Ui,
    passage: &Result<BladePassage, BladeFlowError>,
    height: f32,
    t: &Tokens,
) {
    let passage = match passage {
        Ok(passage) => passage,
        Err(error) => {
            ui.label(
                RichText::new(error.to_string())
                    .size(10.0)
                    .color(t.text_weak),
            );
            return;
        }
    };
    let id = ui.scope_id().with("blade_flow_quantity");
    let mut quantity = ui
        .ctx()
        .data(|data| data.get_temp::<Quantity>(id))
        .unwrap_or_default();
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Magnitud").size(11.0).color(t.text_weak));
        egui::ComboBox::from_id_salt("blade_flow_quantity")
            .selected_text(quantity.label())
            .show_ui(ui, |ui| {
                for option in Quantity::ALL {
                    ui.selectable_value(&mut quantity, option, option.label());
                }
            });
        ui.label(
            RichText::new(passage.metrics.domain_label)
                .size(11.0)
                .color(t.text_weak),
        )
        .on_hover_text("Estimación potencial 2D S1 al caudal de diseño con extensiones periódicas (0,4·paso), flujo de entrada real y condición de Kutta en salida. Las presiones se miden respecto de la media en el ataque; no sustituye a la garganta mecanizada 3D.");
    });
    ui.ctx().data_mut(|data| data.insert_temp(id, quantity));
    ui.add_space(6.0);
    metrics_bar(ui, passage, t);
    ui.add_space(6.0);
    plot(ui, passage, quantity, height, t);
}

fn metrics_bar(ui: &mut egui::Ui, passage: &BladePassage, t: &Tokens) {
    let m = &passage.metrics;
    let decel_color = if m.suction_deceleration_ratio > 1.60 {
        Color32::from_rgb(220, 95, 65)
    } else {
        t.text
    };
    let ps_color = if m.reverse_flow_ps {
        Color32::from_rgb(220, 95, 65)
    } else {
        t.text
    };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        ui.label(
            RichText::new(format!("w_SS,máx/w₂ {:.2}", m.suction_deceleration_ratio))
                .size(10.5)
                .color(decel_color),
        )
        .on_hover_text("Relación de deceleración en la cara de succión (objetivo ≤ 1,50–1,60 para evitar separación).");
        ui.label(
            RichText::new(format!("w₂/w₁ {:.2}", m.de_haller_2d))
                .size(10.5)
                .color(t.text),
        )
        .on_hover_text("Relación media de velocidades relativas entre salida y ataque (de Haller 2D).");
        ui.label(
            RichText::new(format!(
                "Δp_min (0–20 %) {:.1} kPa",
                m.min_inlet_static_pressure_pa * 0.001
            ))
            .size(10.5)
            .color(t.text),
        )
        .on_hover_text("Caída mínima de presión estática en el primer 20 % de la cuerda respecto a la entrada (indicador de cavitación incipiente).");
        ui.label(
            RichText::new(format!("Carga TE {:.3}", m.kutta_te_loading))
                .size(10.5)
                .color(t.text_weak),
        )
        .on_hover_text("Carga residual adimensional |w_SS − w_PS|/w_av en el borde de salida (condición de Kutta → 0).");
        if m.reverse_flow_ps {
            ui.label(
                RichText::new(format!(
                    "⚠ Flujo invertido PS (w_m,min {:.2} m/s)",
                    m.min_ps_meridional_speed
                ))
                .size(10.5)
                .color(ps_color),
            )
            .on_hover_text("Se detecta velocidad meridional negativa o nula en la cara de presión (remolino/estancamiento).");
        }
    });
}

fn plot(ui: &mut egui::Ui, passage: &BladePassage, quantity: Quantity, height: f32, t: &Tokens) {
    let rows = &passage.rows;
    let cols = rows[0].len();
    let m_min = rows[0][0].m;
    let m_max = rows[rows.len() - 1][0].m;
    let mut angle = [f64::INFINITY, f64::NEG_INFINITY];
    let mut range = angle;
    for point in rows.iter().flatten() {
        angle[0] = angle[0].min(point.t);
        angle[1] = angle[1].max(point.t);
        let value = quantity.get(point);
        range[0] = range[0].min(value);
        range[1] = range[1].max(value);
    }
    let [low, high] = range;
    let [t_min, t_max] = angle;
    let (rect, hit) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 8.0, t.panel_alt);
    let area = egui::Rect::from_min_max(
        rect.left_top() + vec2(45.0, 21.0),
        rect.right_bottom() - vec2(22.0, 65.0),
    );
    let map = |point: &FlowPoint| {
        pos2(
            area.left() + area.width() * ((point.m - m_min) / (m_max - m_min)) as f32,
            area.bottom() - area.height() * ((point.t - t_min) / (t_max - t_min)) as f32,
        )
    };
    let font = FontId::proportional(10.5);
    painter.text(
        area.left_top() + vec2(2.0, -2.0),
        Align2::LEFT_BOTTOM,
        "t [−]",
        font.clone(),
        t.text_weak,
    );
    painter.text(
        area.right_bottom() + vec2(0.0, 15.0),
        Align2::RIGHT_TOP,
        "m [−]",
        font.clone(),
        t.text_weak,
    );
    for tick in 0..4 {
        let f = f64::from(tick) / 3.0;
        let x = area.left() + area.width() * f as f32;
        let y = area.bottom() - area.height() * f as f32;
        painter.line_segment(
            [pos2(x, area.top()), pos2(x, area.bottom())],
            Stroke::new(1.0, t.grid),
        );
        painter.line_segment(
            [pos2(area.left(), y), pos2(area.right(), y)],
            Stroke::new(1.0, t.grid),
        );
        painter.text(
            pos2(x, area.bottom() + 3.0),
            Align2::CENTER_TOP,
            format!("{:.2}", m_min + f * (m_max - m_min)),
            font.clone(),
            t.text_weak,
        );
        painter.text(
            pos2(area.left() - 5.0, y),
            Align2::RIGHT_CENTER,
            format!("{:.2}", t_min + f * (t_max - t_min)),
            font.clone(),
            t.text_weak,
        );
    }

    let mut mesh = egui::Mesh::default();
    for point in rows.iter().flatten() {
        let value = quantity.get(point);
        let f = if high > low {
            (value - low) / (high - low)
        } else {
            0.5
        };
        mesh.colored_vertex(map(point), color(f as f32));
    }
    for row in 0..rows.len() - 1 {
        for col in 0..cols - 1 {
            let a = (row * cols + col) as u32;
            let b = a + cols as u32;
            mesh.add_triangle(a, b, a + 1);
            mesh.add_triangle(b, b + 1, a + 1);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
    for col in [0, cols - 1] {
        painter.add(egui::Shape::line(
            rows.iter().map(|row| map(&row[col])).collect(),
            Stroke::new(1.5, t.text),
        ));
    }

    let legend_y = rect.bottom() - 24.0;
    let mut legend = egui::Mesh::default();
    for step in 0..=32 {
        let f = step as f32 / 32.0;
        let x = area.left() + area.width() * f;
        legend.colored_vertex(pos2(x, legend_y - 7.0), color(f));
        legend.colored_vertex(pos2(x, legend_y), color(f));
        if step != 0 {
            let i = step * 2;
            legend.add_triangle(i - 2, i, i - 1);
            legend.add_triangle(i - 1, i, i + 1);
        }
    }
    painter.add(egui::Shape::mesh(legend));
    for (x, align, value) in [
        (area.left(), Align2::LEFT_TOP, low),
        (area.right(), Align2::RIGHT_TOP, high),
    ] {
        painter.text(
            pos2(x, legend_y + 4.0),
            align,
            format!("{value:.2} {}", quantity.unit()),
            font.clone(),
            t.text,
        );
    }

    if let Some(pointer) = hit.hover_pos().filter(|p| area.contains(*p)) {
        let upper = rows
            .partition_point(|row| map(&row[0]).x < pointer.x)
            .clamp(1, rows.len() - 1);
        let [a, b] = [&rows[upper - 1], &rows[upper]];
        let x = (pointer.x - map(&a[0]).x) / (map(&b[0]).x - map(&a[0]).x);
        let edge = |col| egui::lerp(map(&a[col]).y..=map(&b[col]).y, x);
        let across = (pointer.y - edge(0)) / (edge(cols - 1) - edge(0));
        if (0.0..=1.0).contains(&across)
            && let Some(point) = [a, b].into_iter().flatten().min_by(|p, q| {
                map(p)
                    .distance_sq(pointer)
                    .total_cmp(&map(q).distance_sq(pointer))
            })
        {
            let row_idx = upper - usize::from(x < 0.5);
            let w_ss = passage.metrics.w_ss.get(row_idx).copied().unwrap_or(0.0);
            let w_ps = passage.metrics.w_ps.get(row_idx).copied().unwrap_or(0.0);
            let load = passage
                .metrics
                .local_loading
                .get(row_idx)
                .copied()
                .unwrap_or(0.0);
            painter.circle_stroke(map(point), 3.0, Stroke::new(1.0, t.text));
            hit.on_hover_text_at_pointer(format!(
                "m {:.3} · t {:.3}\n{} {:.2} {}\nw_SS {:.2} · w_PS {:.2} m/s · carga {:.2}",
                point.m,
                point.t,
                quantity.label(),
                quantity.get(point),
                quantity.unit(),
                w_ss,
                w_ps,
                load
            ));
        }
    }
}

fn color(fraction: f32) -> Color32 {
    let palette = [
        [49, 38, 125],
        [42, 92, 174],
        [29, 153, 169],
        [98, 190, 124],
        [247, 221, 90],
        [228, 94, 54],
    ];
    let f = fraction.clamp(0.0, 1.0) * (palette.len() - 1) as f32;
    let base = (f as usize).min(palette.len() - 2);
    let [r, g, b] = std::array::from_fn(|i| {
        egui::lerp(
            palette[base][i] as f32..=palette[base + 1][i] as f32,
            f - base as f32,
        )
        .round() as u8
    });
    Color32::from_rgb(r, g, b)
}
