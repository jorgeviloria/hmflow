//! Marcas geométricas de la cinta. Trazo propio, sin el kit de iconos de Phosphor.

use eframe::egui;
use egui::epaint::{PathShape, PathStroke};
use egui::{Color32, Pos2, Stroke, vec2};

use crate::catalogue::Tab;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mark {
    PagePlus,
    Folder,
    Save,
    Crosshair,
    Drop,
    Play,
    Diameters,
    Blades,
    Meridian,
    Beta,
    Section,
    Tongue,
    Nozzle,
    Shaft,
    Bearing,
    Seal,
    Radial,
    Axial,
    Ring,
    Cover,
    Friction,
    Shock,
    HeadCurve,
    EtaCurve,
    NpshCurve,
    Inlet,
    Outlet,
    Walls,
    Seed,
    Mesh,
    Quality,
    Block,
    Snappy,
    Export,
    Flow,
    Gauge,
    Wall,
    Stop,
    Contours,
    Report,
    Warning,
    Speed,
    Preview,
    Refresh,
    Reselect,
    Diamond,
}

impl Mark {
    pub(crate) fn resolve(label: &str, tab: Tab) -> Self {
        match (label, tab) {
            ("Generar", Tab::Malla) => Self::Mesh,
            ("Generar", _) => Self::Play,
            ("Salida", Tab::Dominio) => Self::Outlet,
            ("Salida", _) => Self::Nozzle,
            ("Nuevo", _) => Self::PagePlus,
            ("Abrir", _) => Self::Folder,
            ("Guardar", _) => Self::Save,
            ("Punto", _) => Self::Crosshair,
            ("Fluido", _) => Self::Drop,
            ("Diámetros", _) => Self::Diameters,
            ("Aspiración", _) => Self::Inlet,
            ("Álabes", _) => Self::Blades,
            ("Material", _) => Self::Block,
            ("Canal hidráulico", Tab::Meridiano) => Self::Meridian,
            ("Material 2D", Tab::Meridiano) => Self::Section,
            ("Material 3D", Tab::Meridiano) => Self::Mesh,
            ("En corte", Tab::Meridiano) => Self::Section,
            ("Ajuste · 1 mm", Tab::Meridiano) => Self::Seed,
            ("Aplicar material", Tab::Meridiano) => Self::Quality,
            ("Cancelar material", Tab::Meridiano) => Self::Stop,
            ("Ajustar", Tab::Meridiano) => Self::Crosshair,
            ("Rejilla", Tab::Meridiano) => Self::Block,
            ("Aplicar y ver 3D", Tab::Meridiano) => Self::Mesh,
            ("Aplicar e ir a álabes", Tab::Meridiano) => Self::Blades,
            ("Cancelar croquis", Tab::Meridiano) => Self::Stop,
            ("Meridiano", _) | ("Editar meridiano", _) => Self::Meridian,
            ("Álabe" | "Álabe β(r)" | "Editar álabe" | "Líneas medias", _) => Self::Beta,
            ("Propiedades", _) => Self::Blades,
            ("Perfiles" | "Perfiles y bordes", _) => Self::Section,
            ("Flujo 2D" | "Flujo y diagnósticos", _) => Self::Flow,
            ("Sección", _) => Self::Section,
            ("Lengua", _) => Self::Tongue,
            ("Eje", _) => Self::Shaft,
            ("Cojinetes", _) => Self::Bearing,
            ("Sellos", _) => Self::Seal,
            ("Radial", _) => Self::Radial,
            ("Axial", _) => Self::Axial,
            ("Anillo", _) => Self::Ring,
            ("Tapa", _) => Self::Cover,
            ("Fricción", _) => Self::Friction,
            ("Choque", _) => Self::Shock,
            ("Curvas", _) => Self::Contours,
            ("Geometría 2D", _) => Self::Meridian,
            ("Resumen", _) => Self::Report,
            ("H(Q)", _) => Self::HeadCurve,
            ("η(Q)", _) => Self::EtaCurve,
            ("NPSHr(Q)", _) => Self::NpshCurve,
            ("P(Q)", _) => Self::HeadCurve,
            ("Entrada", _) => Self::Inlet,
            ("Paredes", _) => Self::Walls,
            ("Semilla", _) => Self::Seed,
            ("Calidad", _) => Self::Quality,
            ("blockMesh", _) => Self::Block,
            ("snappy", _) => Self::Snappy,
            ("Exportar" | "Exportar JSON…" | "Exportar STEP…", _) => Self::Export,
            ("Caudal", _) => Self::Flow,
            ("Presión", _) => Self::Gauge,
            ("Pared", _) => Self::Wall,
            ("Lanzar", _) => Self::Play,
            ("Parar", _) => Self::Stop,
            ("Campos", _) => Self::Contours,
            ("Informe", _) => Self::Report,
            ("Diagnósticos", _) => Self::Warning,
            ("Velocidad", _) => Self::Speed,
            ("Vista previa", _) => Self::Preview,
            ("Recalcular", _) => Self::Refresh,
            ("Reseleccionar", _) => Self::Reselect,
            _ => Self::Diamond,
        }
    }

    pub(crate) fn copper(self, label: &str) -> bool {
        matches!(self, Self::Play) && label == "Generar"
    }
}

pub(crate) fn paint(painter: &egui::Painter, rect: egui::Rect, mark: Mark, color: Color32) {
    let ink = Ink::new(painter, rect, color);
    match mark {
        Mark::PagePlus => ink.page_plus(),
        Mark::Folder => ink.folder(),
        Mark::Save => ink.save(),
        Mark::Crosshair => ink.crosshair(),
        Mark::Drop => ink.drop(),
        Mark::Play => ink.play(),
        Mark::Diameters => ink.diameters(),
        Mark::Blades => ink.blades(),
        Mark::Meridian => ink.meridian(),
        Mark::Beta => ink.beta(),
        Mark::Section => ink.section(),
        Mark::Tongue => ink.tongue(),
        Mark::Nozzle => ink.nozzle(),
        Mark::Shaft => ink.shaft(),
        Mark::Bearing => ink.bearing(),
        Mark::Seal => ink.seal(),
        Mark::Radial => ink.radial(),
        Mark::Axial => ink.axial(),
        Mark::Ring => ink.ring(),
        Mark::Cover => ink.cover(),
        Mark::Friction => ink.friction(),
        Mark::Shock => ink.shock(),
        Mark::HeadCurve => ink.head_curve(),
        Mark::EtaCurve => ink.eta_curve(),
        Mark::NpshCurve => ink.npsh_curve(),
        Mark::Inlet => ink.inlet(),
        Mark::Outlet => ink.outlet(),
        Mark::Walls => ink.walls(),
        Mark::Seed => ink.seed(),
        Mark::Mesh => ink.mesh(),
        Mark::Quality => ink.quality(),
        Mark::Block => ink.block(),
        Mark::Snappy => ink.snappy(),
        Mark::Export => ink.export(),
        Mark::Flow => ink.flow(),
        Mark::Gauge => ink.gauge(),
        Mark::Wall => ink.wall(),
        Mark::Stop => ink.stop(),
        Mark::Contours => ink.contours(),
        Mark::Report => ink.report(),
        Mark::Warning => ink.warning(),
        Mark::Speed => ink.speed(),
        Mark::Preview => ink.preview(),
        Mark::Refresh => ink.refresh(),
        Mark::Reselect => ink.reselect(),
        Mark::Diamond => ink.diamond(),
    }
}

struct Ink<'a> {
    painter: &'a egui::Painter,
    origin: Pos2,
    scale: f32,
    color: Color32,
}

impl<'a> Ink<'a> {
    fn new(painter: &'a egui::Painter, rect: egui::Rect, color: Color32) -> Self {
        let scale = rect.width().min(rect.height()) / 24.0;
        let origin = rect.center() - vec2(12.0, 12.0) * scale;
        Self {
            painter,
            origin,
            scale,
            color,
        }
    }

    fn at(&self, x: f32, y: f32) -> Pos2 {
        self.origin + vec2(x, y) * self.scale
    }

    fn stroke(&self) -> Stroke {
        Stroke::new(1.6 * self.scale, self.color)
    }

    fn thin(&self) -> Stroke {
        Stroke::new(1.15 * self.scale, self.color)
    }

    fn path_stroke(&self) -> PathStroke {
        PathStroke::new(1.6 * self.scale, self.color)
    }

    fn tint(&self) -> Color32 {
        Color32::from_rgba_unmultiplied(self.color.r(), self.color.g(), self.color.b(), 46)
    }

    fn line(&self, a: [f32; 2], b: [f32; 2]) {
        self.painter
            .line_segment([self.at(a[0], a[1]), self.at(b[0], b[1])], self.stroke());
    }

    fn line_thin(&self, a: [f32; 2], b: [f32; 2]) {
        self.painter
            .line_segment([self.at(a[0], a[1]), self.at(b[0], b[1])], self.thin());
    }

    fn curve(&self, pts: &[[f32; 2]]) {
        let points = pts.iter().map(|p| self.at(p[0], p[1])).collect();
        self.painter
            .add(PathShape::line(points, self.path_stroke()));
    }

    fn fill(&self, pts: &[[f32; 2]]) {
        let points = pts.iter().map(|p| self.at(p[0], p[1])).collect();
        self.painter.add(PathShape::convex_polygon(
            points,
            self.tint(),
            self.path_stroke(),
        ));
    }

    fn outline(&self, pts: &[[f32; 2]]) {
        let points = pts.iter().map(|p| self.at(p[0], p[1])).collect();
        self.painter
            .add(PathShape::closed_line(points, self.path_stroke()));
    }

    fn circle(&self, x: f32, y: f32, r: f32) {
        let center = self.at(x, y);
        self.painter
            .circle_filled(center, r * self.scale, self.tint());
        self.painter
            .circle_stroke(center, r * self.scale, self.stroke());
    }

    fn dot(&self, x: f32, y: f32, r: f32) {
        self.painter
            .circle_filled(self.at(x, y), r * self.scale, self.color);
    }

    fn arc(&self, cx: f32, cy: f32, r: f32, a0: f32, a1: f32) {
        let steps = 12;
        let mut points = Vec::with_capacity(steps + 1);
        for step in 0..=steps {
            let t = step as f32 / steps as f32;
            let angle = (a0 + (a1 - a0) * t).to_radians();
            points.push(self.at(cx + r * angle.cos(), cy + r * angle.sin()));
        }
        self.painter
            .add(PathShape::line(points, self.path_stroke()));
    }

    fn spiral(&self, turns: f32, r0: f32, r1: f32) {
        let steps = 18;
        let mut points = Vec::with_capacity(steps + 1);
        for step in 0..=steps {
            let t = step as f32 / steps as f32;
            let angle = (-40.0 + turns * 300.0 * t).to_radians();
            let radius = r0 + (r1 - r0) * t;
            points.push(self.at(12.0 + radius * angle.cos(), 12.0 + radius * angle.sin()));
        }
        self.painter
            .add(PathShape::line(points, self.path_stroke()));
    }

    fn axes(&self) {
        self.line_thin([3.5, 20.0], [3.5, 5.0]);
        self.line_thin([3.5, 20.0], [20.5, 20.0]);
    }

    fn page_plus(&self) {
        self.fill(&[
            [6.0, 3.0],
            [14.0, 3.0],
            [18.0, 7.0],
            [18.0, 21.0],
            [6.0, 21.0],
        ]);
        self.line([14.0, 3.0], [14.0, 7.0]);
        self.line([14.0, 7.0], [18.0, 7.0]);
        self.line([10.2, 13.5], [15.2, 13.5]);
        self.line([12.7, 11.0], [12.7, 16.0]);
    }

    fn folder(&self) {
        self.fill(&[[4.5, 9.0], [19.5, 9.0], [19.5, 20.0], [4.5, 20.0]]);
        self.curve(&[[4.5, 9.0], [4.5, 6.2], [11.2, 6.2], [13.4, 9.0]]);
    }

    fn save(&self) {
        self.fill(&[[4.0, 3.5], [20.0, 3.5], [20.0, 20.5], [4.0, 20.5]]);
        self.fill(&[[7.5, 3.5], [16.5, 3.5], [16.5, 8.2], [7.5, 8.2]]);
        self.line([7.0, 14.5], [17.0, 14.5]);
        self.line([7.0, 17.2], [17.0, 17.2]);
    }

    fn crosshair(&self) {
        self.circle(12.0, 12.0, 6.4);
        self.line([12.0, 3.2], [12.0, 8.2]);
        self.line([12.0, 15.8], [12.0, 20.8]);
        self.line([3.2, 12.0], [8.2, 12.0]);
        self.line([15.8, 12.0], [20.8, 12.0]);
        self.dot(12.0, 12.0, 1.35);
    }

    fn drop(&self) {
        self.fill(&[
            [12.0, 3.0],
            [16.2, 8.4],
            [18.6, 13.6],
            [16.8, 18.2],
            [12.0, 21.0],
            [7.2, 18.2],
            [5.4, 13.6],
            [7.8, 8.4],
        ]);
    }

    fn play(&self) {
        self.circle(12.0, 12.0, 8.2);
        self.fill(&[[10.2, 8.2], [16.4, 12.0], [10.2, 15.8]]);
    }

    fn diameters(&self) {
        self.circle(12.0, 12.0, 8.2);
        self.circle(12.0, 12.0, 3.6);
        self.line([3.8, 12.0], [20.2, 12.0]);
    }

    fn blades(&self) {
        self.painter.circle_stroke(
            self.at(12.0, 12.0),
            9.4 * self.scale,
            Stroke::new(
                1.15 * self.scale,
                Color32::from_rgba_unmultiplied(
                    self.color.r(),
                    self.color.g(),
                    self.color.b(),
                    120,
                ),
            ),
        );
        for index in 0..3 {
            let start = -96.0 + index as f32 * 120.0;
            let mut points = Vec::with_capacity(9);
            for step in 0..=8 {
                let t = step as f32 / 8.0;
                let angle = (start + t * 78.0).to_radians();
                let radius = 3.5 + t * 6.6;
                points.push(self.at(12.0 + radius * angle.cos(), 12.0 + radius * angle.sin()));
            }
            self.painter.add(PathShape::line(
                points,
                PathStroke::new(2.15 * self.scale, self.color),
            ));
        }
        self.dot(12.0, 12.0, 2.05);
    }

    fn meridian(&self) {
        self.curve(&[[4.5, 7.2], [10.0, 6.2], [15.5, 8.4], [20.0, 5.6]]);
        self.curve(&[[4.5, 17.2], [10.0, 16.4], [15.5, 14.6], [20.0, 15.8]]);
        self.line([4.5, 7.2], [4.5, 17.2]);
        self.line([20.0, 5.6], [20.0, 15.8]);
    }

    fn beta(&self) {
        self.line([3.5, 17.5], [20.5, 17.5]);
        self.line([5.0, 17.5], [17.5, 7.0]);
        self.arc(5.0, 17.5, 5.4, -52.0, 0.0);
    }

    fn section(&self) {
        self.circle(11.2, 12.2, 7.6);
        self.circle(13.4, 12.2, 3.1);
    }

    fn tongue(&self) {
        self.spiral(0.92, 2.4, 8.6);
        self.fill(&[[12.6, 9.2], [16.4, 11.6], [12.2, 13.4]]);
    }

    fn nozzle(&self) {
        self.outline(&[
            [4.5, 9.0],
            [4.5, 15.0],
            [13.0, 17.4],
            [20.0, 16.2],
            [20.0, 7.8],
            [13.0, 6.6],
        ]);
        self.line([13.0, 6.6], [13.0, 17.4]);
    }

    fn shaft(&self) {
        self.outline(&[
            [3.0, 10.0],
            [8.2, 10.0],
            [8.2, 8.0],
            [15.8, 8.0],
            [15.8, 10.0],
            [21.0, 10.0],
            [21.0, 14.0],
            [15.8, 14.0],
            [15.8, 16.0],
            [8.2, 16.0],
            [8.2, 14.0],
            [3.0, 14.0],
        ]);
    }

    fn bearing(&self) {
        self.circle(12.0, 12.0, 8.0);
        self.circle(12.0, 12.0, 2.5);
        for index in 0..3 {
            let angle = (index as f32 * 120.0 - 90.0).to_radians();
            self.dot(12.0 + 5.2 * angle.cos(), 12.0 + 5.2 * angle.sin(), 1.45);
        }
    }

    fn seal(&self) {
        self.outline(&[[4.2, 6.5], [10.2, 6.5], [10.2, 17.5], [4.2, 17.5]]);
        self.outline(&[[13.8, 6.5], [19.8, 6.5], [19.8, 17.5], [13.8, 17.5]]);
        self.curve(&[
            [10.2, 9.5],
            [12.0, 11.0],
            [10.2, 12.5],
            [12.0, 14.2],
            [10.2, 15.5],
        ]);
    }

    fn radial(&self) {
        self.circle(12.0, 12.0, 7.6);
        self.circle(12.0, 12.0, 2.2);
        for index in 0..4 {
            let angle = (index as f32 * 90.0 + 45.0).to_radians();
            let (s, c) = (angle.sin(), angle.cos());
            self.line(
                [12.0 + 3.2 * c, 12.0 + 3.2 * s],
                [12.0 + 6.6 * c, 12.0 + 6.6 * s],
            );
        }
    }

    fn axial(&self) {
        self.curve(&[[5.5, 9.5], [12.0, 7.4], [18.5, 9.5]]);
        self.curve(&[[5.5, 14.5], [12.0, 16.6], [18.5, 14.5]]);
        self.line([5.5, 9.5], [5.5, 14.5]);
        self.line([18.5, 9.5], [18.5, 14.5]);
        self.line([12.0, 3.4], [12.0, 20.2]);
        self.line([12.0, 3.4], [9.6, 6.2]);
        self.line([12.0, 3.4], [14.4, 6.2]);
    }

    fn ring(&self) {
        self.circle(12.0, 12.0, 7.8);
        self.circle(12.0, 12.0, 3.6);
    }

    fn cover(&self) {
        self.fill(&[[4.0, 5.5], [20.0, 5.5], [20.0, 18.5], [4.0, 18.5]]);
        for (x, y) in [(7.2, 8.6), (16.8, 8.6), (7.2, 15.4), (16.8, 15.4)] {
            self.dot(x, y, 1.15);
        }
    }

    fn friction(&self) {
        self.curve(&[
            [3.5, 9.0],
            [7.0, 6.2],
            [11.0, 11.8],
            [15.0, 6.2],
            [20.5, 10.4],
        ]);
        self.line_thin([6.0, 15.0], [6.0, 18.5]);
        self.line_thin([12.0, 15.0], [12.0, 18.5]);
        self.line_thin([18.0, 15.0], [18.0, 18.5]);
    }

    fn shock(&self) {
        self.line([4.0, 12.0], [14.5, 12.0]);
        self.line([14.5, 12.0], [11.2, 9.2]);
        self.line([14.5, 12.0], [11.2, 14.8]);
        self.line([18.2, 6.0], [18.2, 18.0]);
        self.line_thin([16.2, 8.5], [19.6, 6.4]);
        self.line_thin([16.2, 15.5], [19.6, 17.6]);
    }

    fn head_curve(&self) {
        self.axes();
        self.curve(&[[5.0, 6.5], [10.0, 8.0], [15.0, 12.5], [19.5, 18.2]]);
    }

    fn eta_curve(&self) {
        self.axes();
        self.curve(&[[5.0, 17.5], [9.0, 8.0], [13.5, 6.4], [19.5, 15.5]]);
    }

    fn npsh_curve(&self) {
        self.axes();
        self.curve(&[[5.0, 8.5], [9.5, 14.5], [13.0, 16.2], [19.5, 7.2]]);
    }

    fn inlet(&self) {
        self.outline(&[[9.5, 6.5], [19.5, 6.5], [19.5, 17.5], [9.5, 17.5]]);
        self.line([3.2, 12.0], [12.2, 12.0]);
        self.line([12.2, 12.0], [9.4, 9.4]);
        self.line([12.2, 12.0], [9.4, 14.6]);
    }

    fn outlet(&self) {
        self.outline(&[[4.5, 6.5], [14.5, 6.5], [14.5, 17.5], [4.5, 17.5]]);
        self.line([11.8, 12.0], [20.6, 12.0]);
        self.line([20.6, 12.0], [17.6, 9.4]);
        self.line([20.6, 12.0], [17.6, 14.6]);
    }

    fn walls(&self) {
        self.outline(&[[5.0, 5.0], [19.0, 5.0], [19.0, 19.0], [5.0, 19.0]]);
        self.line_thin([8.0, 5.0], [5.0, 8.0]);
        self.line_thin([12.0, 5.0], [5.0, 12.0]);
        self.line_thin([16.0, 5.0], [5.0, 16.0]);
        self.line_thin([19.0, 8.0], [8.0, 19.0]);
        self.line_thin([19.0, 12.0], [12.0, 19.0]);
        self.line_thin([19.0, 16.0], [16.0, 19.0]);
    }

    fn seed(&self) {
        self.outline(&[[4.5, 4.5], [19.5, 4.5], [19.5, 19.5], [4.5, 19.5]]);
        self.line([12.0, 4.5], [12.0, 19.5]);
        self.line([4.5, 12.0], [19.5, 12.0]);
        self.fill(&[[12.0, 12.0], [19.5, 12.0], [19.5, 19.5], [12.0, 19.5]]);
        self.dot(15.7, 15.7, 1.3);
    }

    fn mesh(&self) {
        self.outline(&[[7.0, 10.0], [15.0, 10.0], [15.0, 18.0], [7.0, 18.0]]);
        self.outline(&[[7.0, 10.0], [11.5, 6.2], [19.5, 6.2], [15.0, 10.0]]);
        self.outline(&[[15.0, 10.0], [19.5, 6.2], [19.5, 14.2], [15.0, 18.0]]);
    }

    fn quality(&self) {
        self.circle(12.0, 12.0, 8.0);
        self.line([8.2, 12.3], [11.0, 15.2]);
        self.line([11.0, 15.2], [16.2, 9.0]);
    }

    fn block(&self) {
        self.outline(&[[4.0, 6.0], [20.0, 6.0], [20.0, 18.0], [4.0, 18.0]]);
        self.line([12.0, 6.0], [12.0, 18.0]);
        self.line([4.0, 12.0], [20.0, 12.0]);
    }

    fn snappy(&self) {
        self.outline(&[
            [5.0, 8.0],
            [14.0, 8.0],
            [16.5, 11.2],
            [19.0, 11.2],
            [19.0, 19.0],
            [5.0, 19.0],
        ]);
        self.curve(&[[14.0, 8.0], [15.2, 8.6], [16.6, 10.0], [19.0, 11.2]]);
    }

    fn export(&self) {
        self.outline(&[[4.5, 9.0], [19.5, 9.0], [19.5, 20.0], [4.5, 20.0]]);
        self.line([12.0, 3.2], [12.0, 13.5]);
        self.line([12.0, 3.2], [8.8, 6.4]);
        self.line([12.0, 3.2], [15.2, 6.4]);
    }

    fn flow(&self) {
        self.line([3.5, 7.5], [16.5, 7.5]);
        self.line([3.5, 12.0], [16.5, 12.0]);
        self.line([3.5, 16.5], [16.5, 16.5]);
        self.line([16.5, 12.0], [20.4, 12.0]);
        self.line([20.4, 12.0], [17.4, 9.6]);
        self.line([20.4, 12.0], [17.4, 14.4]);
    }

    fn gauge(&self) {
        self.arc(12.0, 13.5, 7.4, 200.0, -20.0);
        self.line([12.0, 13.5], [16.4, 8.6]);
        self.dot(12.0, 13.5, 1.35);
    }

    fn wall(&self) {
        self.line([15.5, 4.0], [15.5, 20.0]);
        self.line_thin([15.5, 7.0], [19.4, 4.6]);
        self.line_thin([15.5, 12.0], [19.4, 9.6]);
        self.line_thin([15.5, 17.0], [19.4, 14.6]);
    }

    fn stop(&self) {
        self.fill(&[[7.0, 7.0], [17.0, 7.0], [17.0, 17.0], [7.0, 17.0]]);
    }

    fn contours(&self) {
        self.arc(12.0, 14.5, 4.2, 200.0, -20.0);
        self.arc(12.0, 14.5, 7.0, 206.0, -26.0);
        self.arc(12.0, 14.5, 9.6, 212.0, -32.0);
    }

    fn report(&self) {
        self.fill(&[[6.0, 3.0], [18.0, 3.0], [18.0, 21.0], [6.0, 21.0]]);
        self.line_thin([8.5, 8.0], [15.5, 8.0]);
        self.line_thin([8.5, 12.0], [15.5, 12.0]);
        self.line_thin([8.5, 16.0], [13.2, 16.0]);
    }

    fn warning(&self) {
        self.outline(&[[12.0, 3.4], [20.4, 19.2], [3.6, 19.2]]);
        self.line([12.0, 9.0], [12.0, 14.0]);
        self.dot(12.0, 16.6, 1.05);
    }

    fn speed(&self) {
        self.line([5.0, 7.5], [11.5, 12.0]);
        self.line([11.5, 12.0], [5.0, 16.5]);
        self.line([11.5, 7.5], [18.0, 12.0]);
        self.line([18.0, 12.0], [11.5, 16.5]);
    }

    fn preview(&self) {
        self.outline(&[[3.5, 6.5], [15.5, 6.5], [15.5, 17.5], [3.5, 17.5]]);
        self.circle(16.2, 15.6, 3.3);
        self.line([18.6, 18.0], [21.2, 20.6]);
    }

    fn refresh(&self) {
        self.arc(12.0, 12.0, 7.0, 40.0, 320.0);
        self.line([17.2, 4.6], [17.6, 10.0]);
        self.line([17.6, 10.0], [12.6, 8.2]);
    }

    fn reselect(&self) {
        self.line([5.0, 8.0], [19.0, 8.0]);
        self.line([19.0, 8.0], [15.8, 4.8]);
        self.line([19.0, 8.0], [15.8, 11.2]);
        self.line([19.0, 16.0], [5.0, 16.0]);
        self.line([5.0, 16.0], [8.2, 12.8]);
        self.line([5.0, 16.0], [8.2, 19.2]);
    }

    fn diamond(&self) {
        self.fill(&[[12.0, 3.5], [20.0, 12.0], [12.0, 20.5], [4.0, 12.0]]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalogue::{self, Workspace};

    #[test]
    fn every_ribbon_command_has_a_drawn_mark() {
        for workspace in Workspace::ALL {
            for tab in workspace.tabs() {
                for panel in catalogue::panels(*tab) {
                    for button in panel.buttons {
                        assert_ne!(
                            Mark::resolve(button.label, *tab),
                            Mark::Diamond,
                            "{} / {}",
                            tab.label(),
                            button.label
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn shared_labels_keep_their_meaning() {
        assert_ne!(
            Mark::resolve("Generar", Tab::Punto),
            Mark::resolve("Generar", Tab::Malla)
        );
        assert_ne!(
            Mark::resolve("Salida", Tab::Voluta),
            Mark::resolve("Salida", Tab::Dominio)
        );
        assert!(Mark::Play.copper("Generar"));
        assert!(!Mark::Play.copper("Lanzar"));
    }
}
