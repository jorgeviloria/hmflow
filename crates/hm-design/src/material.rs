//! Secciones de material a partir de las paredes hidráulicas del rodete.

use crate::meridian::{MeridionalModel, Wall};
pub use hm_geometry::material_profile::HubBackProfile;
use hm_geometry::material_profile::{
    CurveSpan, MaterialContour, MaterialProfiles, Profile, Segment,
};

type Point = [f64; 2];

/// Dimensiones de montaje y espesores, en metros.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MaterialDimensions {
    pub hub_thickness: f64,
    pub shroud_thickness: f64,
    pub bore_diameter: f64,
    pub boss_diameter: f64,
    pub boss_length: f64,
    pub hub_back: HubBackProfile,
}

/// Pared, cara exterior y cierre de montaje en coordenadas `[z, r]` (mm).
#[derive(Clone, Debug)]
pub struct MaterialSection {
    pub wall: Vec<Point>,
    pub outer: Vec<Point>,
    /// Puntos entre la cara exterior y la cara hidráulica, en el extremo de entrada.
    pub inlet: Vec<Point>,
    pub face_spans: Vec<CurveSpan>,
    pub inlet_spans: Vec<CurveSpan>,
}

impl MaterialSection {
    pub fn editable_contour(&self) -> MaterialContour {
        let mount = if self.inlet.is_empty() {
            None
        } else {
            let points = std::iter::once(self.outer[0]).chain(self.inlet.iter().copied());
            Some(Profile::polyline(points.collect()))
        };
        MaterialContour {
            face: Profile::from_samples(&self.outer),
            mount,
        }
    }

    pub fn boundary(&self) -> impl Iterator<Item = Point> + '_ {
        self.wall
            .iter()
            .chain(self.outer.iter().rev())
            .chain(&self.inlet)
            .copied()
    }
}

#[derive(Clone, Debug)]
pub struct ImpellerMaterial {
    pub hub: MaterialSection,
    pub shroud: MaterialSection,
    pub outlet_radius_mm: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaterialField {
    HubThickness,
    ShroudThickness,
    BoreDiameter,
    BossDiameter,
    BossLength,
    HubContour,
    ShroudContour,
}

#[derive(Debug)]
pub struct MaterialError {
    pub field: MaterialField,
    pub message: &'static str,
}

impl ImpellerMaterial {
    pub fn build(
        model: &MeridionalModel,
        dims: MaterialDimensions,
        outlet_radius_mm: f64,
    ) -> Result<Self, MaterialError> {
        use MaterialField::{
            BoreDiameter, BossDiameter, BossLength, HubThickness, ShroudThickness,
        };
        let error = |field, message| MaterialError { field, message };
        for (field, dimension) in [
            (HubThickness, dims.hub_thickness),
            (ShroudThickness, dims.shroud_thickness),
            (BoreDiameter, dims.bore_diameter),
            (BossDiameter, dims.boss_diameter),
            (BossLength, dims.boss_length),
        ] {
            if !dimension.is_finite() || dimension <= 0.0 {
                return Err(error(field, "Introduce una cota positiva."));
            }
        }
        if dims.bore_diameter >= dims.boss_diameter {
            return Err(error(
                BossDiameter,
                "El resalte debe ser más ancho que el agujero.",
            ));
        }
        let wall = |side: Wall, field| {
            model
                .curve(side.name())
                .filter(|curve| curve.points.len() >= 3)
                .map(|curve| curve.points.clone())
                .ok_or_else(|| error(field, "Falta una pared hidráulica válida."))
        };
        let hub = wall(Wall::Hub, HubThickness)?;
        let shroud = wall(Wall::Shroud, ShroudThickness)?;
        let bore_r = dims.bore_diameter * 500.0;
        let boss_r = dims.boss_diameter * 500.0;
        if hub.iter().any(|p| p[1] <= bore_r + 1e-6) {
            return Err(error(
                BoreDiameter,
                "El agujero alcanzaría la pared hidráulica del cubo.",
            ));
        }
        if boss_r >= hub[hub.len() - 1][1].min(outlet_radius_mm) {
            return Err(error(
                BossDiameter,
                "El resalte debe terminar antes de la salida del cubo.",
            ));
        }

        let mut hub_outer = offset(&hub, dims.hub_thickness * 1000.0);
        let first = hub_outer.iter().rposition(|p| p[1] <= boss_r);
        match first {
            Some(i) if i + 1 < hub_outer.len() => {
                let [za, ra] = hub_outer[i];
                let [zb, rb] = hub_outer[i + 1];
                hub_outer[i] = [za + (zb - za) * (boss_r - ra) / (rb - ra), boss_r];
                hub_outer.drain(..i);
            }
            None => hub_outer.insert(0, [hub_outer[0][0], boss_r]),
            _ => {
                return Err(error(
                    BossDiameter,
                    "El resalte consumiría la cara exterior del cubo.",
                ));
            }
        }
        let outlet = hub.len() - 1;
        if hub[outlet][1] >= outlet_radius_mm - 1e-6 {
            hub_outer.last_mut().unwrap()[1] = outlet_radius_mm;
        }
        match dims.hub_back {
            HubBackProfile::Parallel => {}
            HubBackProfile::Flat => {
                let z_max = hub_outer
                    .iter()
                    .map(|p| p[0])
                    .fold(f64::NEG_INFINITY, f64::max);
                let r_end = hub_outer.last().unwrap()[1];
                hub_outer = vec![[z_max, boss_r], [z_max, r_end]];
            }
            HubBackProfile::Conical => {
                let z_max = hub_outer
                    .iter()
                    .map(|p| p[0])
                    .fold(f64::NEG_INFINITY, f64::max);
                let r_end = hub_outer.last().unwrap()[1];
                let z_boss = z_max + 0.5 * dims.hub_thickness * 1000.0;
                hub_outer = vec![[z_boss, boss_r], [z_max, r_end]];
            }
        }
        let inlet_z = hub[0][0];
        let boss_end = hub_outer[0][0] + dims.boss_length * 1000.0;
        let inlet = vec![[boss_end, boss_r], [boss_end, bore_r], [inlet_z, bore_r]];
        let hub = MaterialSection {
            wall: hub,
            outer: hub_outer,
            inlet,
            face_spans: Vec::new(),
            inlet_spans: Vec::new(),
        };
        let mut outer = offset(&shroud, -dims.shroud_thickness * 1000.0);
        if shroud[shroud.len() - 1][1] >= outlet_radius_mm - 1e-6 {
            outer.last_mut().unwrap()[1] = outlet_radius_mm;
        }
        let shroud = MaterialSection {
            wall: shroud,
            outer,
            inlet: Vec::new(),
            face_spans: Vec::new(),
            inlet_spans: Vec::new(),
        };

        for (field, section, opposite) in [
            (HubThickness, &hub, &shroud),
            (ShroudThickness, &shroud, &hub),
        ] {
            let polygon: Vec<_> = section.boundary().collect();
            if polygon
                .iter()
                .any(|&[z, r]| !z.is_finite() || !r.is_finite() || r < 0.0)
                || self_crosses(&polygon)
                || edges(&polygon)
                    .any(|(a, b)| opposite.wall.windows(2).any(|p| crosses(a, b, p[0], p[1])))
            {
                return Err(error(
                    field,
                    "El perfil de material se cruza. Reduce el espesor o ajusta el resalte.",
                ));
            }
        }
        Ok(Self {
            hub,
            shroud,
            outlet_radius_mm,
        })
    }

    pub fn with_profiles(mut self, profiles: &MaterialProfiles) -> Result<Self, MaterialError> {
        use MaterialField::{HubContour, ShroudContour};
        for (field, body, profile) in [
            (HubContour, &mut self.hub, &profiles.hub),
            (ShroudContour, &mut self.shroud, &profiles.shroud),
        ] {
            let Some(profile) = profile else { continue };
            let fail = |message| MaterialError { field, message };
            let reference = body.editable_contour();
            let original: Vec<_> = body.boundary().collect();
            let original_area: f64 = edges(&original)
                .map(|(a, b)| a[0] * b[1] - a[1] * b[0])
                .sum();
            if !profile.face.valid_structure()
                || profile.mount.is_some() != reference.mount.is_some()
                || profile
                    .mount
                    .as_ref()
                    .is_some_and(|mount| !mount.valid_structure())
            {
                return Err(fail("El contorno tiene tramos o coordenadas inválidas."));
            }
            let anchored = profile.anchored(&reference);
            (body.outer, body.face_spans) = anchored.face.sample();
            if let Some(mount) = &anchored.mount {
                let bore = mount.nodes.last().unwrap()[1];
                if !mount
                    .nodes
                    .windows(2)
                    .zip(&mount.segments)
                    .any(|(p, segment)| {
                        matches!(segment, Segment::Line)
                            && (p[0][0] - p[1][0]).abs() > 1e-6
                            && (p[0][1] - bore).abs() < 1e-7
                            && (p[1][1] - bore).abs() < 1e-7
                    })
                {
                    return Err(fail(
                        "El montaje necesita un tramo cilíndrico al diámetro del eje.",
                    ));
                }
                let (points, spans) = mount.sample();
                body.inlet = points.into_iter().skip(1).collect();
                body.inlet_spans = spans;
            }
            let min_radius = reference
                .mount
                .as_ref()
                .map_or(0.0, |m| m.nodes.last().unwrap()[1]);
            let poly: Vec<_> = body.boundary().collect();
            if poly.iter().any(|&[z, r]| {
                !z.is_finite()
                    || !r.is_finite()
                    || r < min_radius - 1e-6
                    || r > self.outlet_radius_mm + 1e-6
            }) {
                return Err(fail(
                    "El material debe quedar entre el diámetro interior y D₂.",
                ));
            }
            if !simple_polygon(&poly) {
                return Err(fail(
                    "El contorno debe cerrar sin cruces ni tramos de longitud cero.",
                ));
            }
            let area: f64 = edges(&poly).map(|(a, b)| a[0] * b[1] - a[1] * b[0]).sum();
            let exhaust = body.wall.last().unwrap();
            let back = body.outer.last().unwrap();
            let original_back = reference.face.nodes.last().unwrap();
            if area * original_area.signum() < 1e-6
                || (back[0] - exhaust[0]) * (original_back[0] - exhaust[0]) < -1e-7
            {
                return Err(fail("El borde exterior debe quedar del lado del material."));
            }
        }
        if let Some(z) = profiles.shroud_inlet_z {
            self.shroud.set_shroud_inlet(z)?;
        }
        if profiles.hub.is_some() || profiles.shroud.is_some() || profiles.shroud_inlet_z.is_some()
        {
            let hub: Vec<_> = self.hub.boundary().collect();
            let shroud: Vec<_> = self.shroud.boundary().collect();
            if edges(&hub).any(|(a, b)| edges(&shroud).any(|(c, d)| intersects(a, b, c, d)))
                || contains(&hub, shroud[0])
                || contains(&shroud, hub[0])
            {
                return Err(MaterialError {
                    field: if profiles.hub.is_some() {
                        HubContour
                    } else {
                        ShroudContour
                    },
                    message: "El material del cubo y el de la tapa se cruzan.",
                });
            }
            // Cierra el canal con las líneas de entrada y salida. Verifica
            // también esas aperturas, que no pertenecen a ninguna pared.
            for (field, body, profile) in [
                (HubContour, &self.hub, &profiles.hub),
                (ShroudContour, &self.shroud, &profiles.shroud),
            ] {
                if profile.is_none() {
                    continue;
                }
                let exterior = body
                    .outer
                    .iter()
                    .rev()
                    .chain(&body.inlet)
                    .copied()
                    .collect::<Vec<_>>();
                for (a, b) in [
                    (self.hub.wall[0], self.shroud.wall[0]),
                    (
                        *self.hub.wall.last().unwrap(),
                        *self.shroud.wall.last().unwrap(),
                    ),
                ] {
                    if exterior.windows(2).any(|p| intersects(a, b, p[0], p[1])) {
                        return Err(MaterialError {
                            field,
                            message: "El perfil invade una abertura del canal.",
                        });
                    }
                }
            }
        }
        if let Some(z) = profiles.hub_inlet_z {
            self.hub.trim_inlet(z)?;
        }
        Ok(self)
    }
}

impl MaterialSection {
    fn set_shroud_inlet(&mut self, z: f64) -> Result<(), MaterialError> {
        let fail = |message| MaterialError {
            field: MaterialField::ShroudContour,
            message,
        };
        if !z.is_finite() || z > 0.0 {
            return Err(fail(
                "La entrada de la tapa debe tener una cota axial negativa.",
            ));
        }
        if z == 0.0 {
            return Ok(());
        }

        let [eye_z, eye_r] = self.wall[0];
        // La tapa manual puede incluir el extremo interior de una pestaña
        // axial en la cara exterior. La pestaña se construye en el nuevo plano.
        let first = self
            .outer
            .iter()
            .take_while(|p| p[0] <= eye_z && (p[1] - eye_r).abs() <= 1e-7)
            .count();
        let keep = first + self.outer[first..].iter().take_while(|p| p[0] < z).count();
        let Some(&[next_z, next_r]) = self.outer.get(keep) else {
            return Err(fail(
                "El plano axial debe dejar parte de la cara exterior de la tapa.",
            ));
        };
        let radius = if keep > first {
            let [prev_z, prev_r] = self.outer[keep - 1];
            prev_r + (next_r - prev_r) * (z - prev_z) / (next_z - prev_z)
        } else {
            next_r
        };
        if radius <= eye_r + 1e-7 || self.outer[keep..].iter().any(|p| p[0] < z) {
            return Err(fail(
                "El plano axial debe dejar una sola sección de material en la entrada de la tapa.",
            ));
        }

        let mut outer = vec![[z, eye_r]];
        if next_z > z {
            outer.push([z, radius]);
        }
        let added = outer.len();
        outer.extend_from_slice(&self.outer[keep..]);
        let mut spans: Vec<_> = (1..=added)
            .map(|end| CurveSpan {
                end,
                arc_midpoint: None,
            })
            .collect();
        if self.face_spans.is_empty() && keep + 1 < self.outer.len() {
            spans.push(CurveSpan {
                end: outer.len() - 1,
                arc_midpoint: None,
            });
        }
        let mut start = 0;
        for span in &self.face_spans {
            if span.end > keep {
                spans.push(CurveSpan {
                    end: span.end - keep + added,
                    arc_midpoint: if start >= keep {
                        span.arc_midpoint
                    } else {
                        None
                    },
                });
            }
            start = span.end;
        }
        self.outer = outer;
        self.face_spans = spans;
        if !simple_polygon(&self.boundary().collect::<Vec<_>>()) {
            return Err(fail("El plano axial no deja un perfil cerrado de la tapa."));
        }
        Ok(())
    }

    fn trim_inlet(&mut self, z: f64) -> Result<(), MaterialError> {
        let fail = |message| MaterialError {
            field: MaterialField::HubContour,
            message,
        };
        if !z.is_finite() || z < self.wall[0][0] || z >= self.wall.last().unwrap()[0] {
            return Err(fail(
                "La cota de entrada debe quedar entre la entrada original y la salida del cubo.",
            ));
        }
        if z == self.wall[0][0] {
            return Ok(());
        }

        let wall_index = self.wall.iter().position(|p| p[0] >= z).unwrap();
        let bore_radius = self.inlet.last().unwrap()[1];
        let last = self.inlet.iter().position(|p| p[0] <= z);
        let Some(index) = last.filter(|&i| i > 0) else {
            return Err(fail(
                "El recorte debe conservar un tramo cilíndrico del agujero del eje.",
            ));
        };
        let [_, before] = self.inlet[index - 1];
        let [_, after] = self.inlet[index];
        if (before - bore_radius).abs() > 1e-7
            || (after - bore_radius).abs() > 1e-7
            || self.inlet[index..].iter().any(|p| p[0] > z)
            || self.outer.iter().any(|p| p[0] < z)
            || self.wall[wall_index..].iter().any(|p| p[0] < z)
        {
            return Err(fail(
                "El plano debe cortar la pared del cubo y el agujero del eje sin dividir el perfil.",
            ));
        }

        let [za, ra] = self.wall[wall_index - 1];
        let [zb, rb] = self.wall[wall_index];
        let start = [z, ra + (rb - ra) * (z - za) / (zb - za)];
        if zb == z {
            self.wall.drain(..wall_index);
        } else {
            self.wall.drain(..wall_index - 1);
        }
        self.wall[0] = start;
        self.inlet.truncate(index + 1);
        self.inlet[index] = [z, bore_radius];
        // Los índices del montaje incluyen el primer punto de la cara exterior.
        if let Some(span) = self
            .inlet_spans
            .iter_mut()
            .find(|span| span.end > index + 1)
        {
            *span = CurveSpan {
                end: index + 1,
                arc_midpoint: None,
            };
        }
        let length = self
            .inlet_spans
            .partition_point(|span| span.end < index + 1);
        self.inlet_spans.truncate(length + 1);
        if !simple_polygon(&self.boundary().collect::<Vec<_>>()) {
            return Err(fail("El recorte no deja un perfil cerrado del cubo."));
        }
        Ok(())
    }
}

fn offset(points: &[Point], thickness: f64) -> Vec<Point> {
    points
        .iter()
        .enumerate()
        .map(|(i, &[z, r])| {
            let a = points[i.saturating_sub(1)];
            let b = points[(i + 1).min(points.len() - 1)];
            let (dz, dr) = (b[0] - a[0], b[1] - a[1]);
            let factor = thickness / dz.hypot(dr);
            [z + dr * factor, r - dz * factor]
        })
        .collect()
}

fn edges(points: &[Point]) -> impl Iterator<Item = (Point, Point)> + '_ {
    points
        .iter()
        .copied()
        .zip(points.iter().copied().cycle().skip(1))
}

fn self_crosses(polygon: &[Point]) -> bool {
    edges(polygon)
        .enumerate()
        .any(|(i, (a, b))| edges(polygon).skip(i + 2).any(|(c, d)| crosses(a, b, c, d)))
}

fn crosses(a: Point, b: Point, c: Point, d: Point) -> bool {
    let side = |[x, y]: Point, [u, v]: Point, [s, t]: Point| (u - x) * (t - y) - (v - y) * (s - x);
    let opposite = |x: f64, y: f64| (x > 1e-8 && y < -1e-8) || (y > 1e-8 && x < -1e-8);
    opposite(side(a, b, c), side(a, b, d)) && opposite(side(c, d, a), side(c, d, b))
}

fn intersects(a: Point, b: Point, c: Point, d: Point) -> bool {
    let on = |[x, y]: Point, [u, v]: Point, [s, t]: Point| {
        let eps = 1e-7;
        ((u - x) * (t - y) - (v - y) * (s - x)).abs() <= eps
            && s >= x.min(u) - eps
            && s <= x.max(u) + eps
            && t >= y.min(v) - eps
            && t <= y.max(v) + eps
    };
    crosses(a, b, c, d) || on(a, b, c) || on(a, b, d) || on(c, d, a) || on(c, d, b)
}

fn simple_polygon(polygon: &[Point]) -> bool {
    edges(polygon).enumerate().all(|(i, (a, b))| {
        (a[0] - b[0]).hypot(a[1] - b[1]) > 1e-7
            && edges(polygon)
                .enumerate()
                .skip(i + 2)
                .all(|(j, (c, d))| (i == 0 && j + 1 == polygon.len()) || !intersects(a, b, c, d))
    })
}

fn contains(polygon: &[Point], [z, r]: Point) -> bool {
    edges(polygon).fold(false, |inside, ([a, ra], [b, rb])| {
        inside ^ ((ra > r) != (rb > r) && z < a + (r - ra) * (b - a) / (rb - ra))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meridian::meridional_model;
    use crate::{DesignInput, design};
    use hm_units::parse_quantity;

    fn sample_model() -> (MeridionalModel, f64) {
        let q = |text: &str| parse_quantity(text).unwrap();
        let input = DesignInput {
            q: q("100 m3/h"),
            h: q("40 m"),
            n: q("1450 rpm"),
            rho: q("998.2 kg/m3"),
            eta_m: 0.95,
            npsha: None,
            nu: None,
        };
        let result = design(&input).expect("diseño radial");
        let model = meridional_model(&result).expect("modelo meridional");
        (model, result.d2.si * 500.0)
    }

    #[test]
    fn hub_back_profiles_flat_and_conical_build_valid_machinable_sections() {
        let (model, r2_mm) = sample_model();
        let base = MaterialDimensions {
            hub_thickness: 0.006,
            shroud_thickness: 0.006,
            bore_diameter: 0.032,
            boss_diameter: 0.056,
            boss_length: 0.015,
            hub_back: HubBackProfile::Parallel,
        };
        let parallel = ImpellerMaterial::build(&model, base, r2_mm).expect("paralelo");
        let flat = ImpellerMaterial::build(
            &model,
            MaterialDimensions {
                hub_back: HubBackProfile::Flat,
                ..base
            },
            r2_mm,
        )
        .expect("plano");
        let conical = ImpellerMaterial::build(
            &model,
            MaterialDimensions {
                hub_back: HubBackProfile::Conical,
                ..base
            },
            r2_mm,
        )
        .expect("cónico");

        // Flat y Conical producen una recta exacta de 2 nodos en la cara trasera.
        assert_eq!(flat.hub.outer.len(), 2);
        assert!((flat.hub.outer[0][0] - flat.hub.outer[1][0]).abs() < 1e-12);
        assert_eq!(
            flat.hub.editable_contour().face.segments,
            vec![Segment::Line]
        );

        assert_eq!(conical.hub.outer.len(), 2);
        assert!(conical.hub.outer[0][0] > conical.hub.outer[1][0] + 2.5);
        assert_eq!(
            conical.hub.editable_contour().face.segments,
            vec![Segment::Line]
        );

        // Ambos mantienen al menos el z máximo del perfil paralelo (espesor >= hub_thickness).
        let parallel_max_z = parallel
            .hub
            .outer
            .iter()
            .map(|p| p[0])
            .fold(f64::NEG_INFINITY, f64::max);
        assert!((flat.hub.outer[0][0] - parallel_max_z).abs() < 1e-12);
        assert!((conical.hub.outer[1][0] - parallel_max_z).abs() < 1e-12);
    }
}
