//! Contornos meridionales de fabricación en coordenadas [z, r], en mm.

use serde::{Deserialize, Serialize};

pub type Point = [f64; 2];

/// Perfil de la cara trasera del disco del cubo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HubBackProfile {
    /// Desfase paralelo a la pared hidráulica del cubo.
    #[default]
    Parallel,
    /// Disco trasero plano (`z` constante, mecanizable en torno).
    Flat,
    /// Disco trasero cónico recto desde el resalte hasta el diámetro exterior `D₂`.
    Conical,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MaterialProfiles {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hub: Option<MaterialContour>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shroud: Option<MaterialContour>,
    /// Plano axial del recorte de entrada del cubo, en mm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hub_inlet_z: Option<f64>,
    /// Plano axial de la entrada de la tapa, en mm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shroud_inlet_z: Option<f64>,
}

impl MaterialProfiles {
    pub fn is_empty(&self) -> bool {
        self.hub.is_none()
            && self.shroud.is_none()
            && self.hub_inlet_z.is_none()
            && self.shroud_inlet_z.is_none()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MaterialContour {
    pub face: Profile,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mount: Option<Profile>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub nodes: Vec<Point>,
    pub segments: Vec<Segment>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Segment {
    Line,
    Arc { bulge: f64 },
    Spline { interior: Vec<Point> },
}

/// Tramo sobre una secuencia muestreada. Ambos límites son inclusivos.
#[derive(Clone, Copy, Debug)]
pub struct CurveSpan {
    pub end: usize,
    pub arc_midpoint: Option<Point>,
}

impl Profile {
    pub fn from_samples(points: &[Point]) -> Self {
        let (a, b) = (points[0], points[points.len() - 1]);
        Self {
            nodes: vec![a, b],
            segments: vec![if points.len() == 2 {
                Segment::Line
            } else {
                Segment::Spline {
                    interior: points[1..points.len() - 1].to_vec(),
                }
            }],
        }
    }

    pub fn polyline(nodes: Vec<Point>) -> Self {
        let segments = vec![Segment::Line; nodes.len().saturating_sub(1)];
        Self { nodes, segments }
    }

    pub fn valid_structure(&self) -> bool {
        let finite = |p: &Point| p.iter().all(|value| value.is_finite());
        self.nodes.len() >= 2
            && self.segments.len() == self.nodes.len() - 1
            && self.nodes.iter().all(finite)
            && self.segments.iter().all(|segment| match segment {
                Segment::Line => true,
                Segment::Arc { bulge } => {
                    bulge.is_finite() && bulge.abs() >= 0.001 && bulge.abs() <= 1.0
                }
                Segment::Spline { interior } => !interior.is_empty() && interior.iter().all(finite),
            })
    }

    pub fn move_node(&mut self, index: usize, point: Point) {
        let old = self.nodes[index];
        let delta = [point[0] - old[0], point[1] - old[1]];
        self.nodes[index] = point;
        for (segment, start) in [(index.checked_sub(1), false), (Some(index), true)] {
            if let Some(Segment::Spline { interior }) =
                segment.and_then(|i| self.segments.get_mut(i))
            {
                let n = (interior.len() + 1) as f64;
                for (i, p) in interior.iter_mut().enumerate() {
                    let t = (i + 1) as f64 / n;
                    let w = if start { 1.0 - t } else { t };
                    p[0] += w * delta[0];
                    p[1] += w * delta[1];
                }
            }
        }
    }

    /// Parte el tramo en el punto más cercano a `point`. El nodo nuevo queda sobre la geometría.
    pub fn split_near(&mut self, index: usize, point: Point) -> Option<usize> {
        if index >= self.segments.len() {
            return None;
        }
        match &self.segments[index] {
            Segment::Line => {
                let (a, b) = (self.nodes[index], self.nodes[index + 1]);
                let t = project_t(a, b, point)?.clamp(0.04, 0.96);
                self.nodes.insert(index + 1, lerp(a, b, t));
                self.segments.insert(index + 1, Segment::Line);
                Some(index + 1)
            }
            Segment::Arc { bulge } => {
                let bulge = *bulge;
                let (a, b) = (self.nodes[index], self.nodes[index + 1]);
                let t = arc_parameter(a, b, bulge, point)?.clamp(0.08, 0.92);
                let left = (bulge.atan() * t).tan();
                let right = (bulge.atan() * (1.0 - t)).tan();
                if [left, right]
                    .into_iter()
                    .any(|value| !value.is_finite() || !(0.001..1.0).contains(&value.abs()))
                {
                    return None;
                }
                self.nodes.insert(index + 1, arc_point(a, b, bulge, t)?);
                self.segments[index] = Segment::Arc { bulge: left };
                self.segments
                    .insert(index + 1, Segment::Arc { bulge: right });
                Some(index + 1)
            }
            Segment::Spline { .. } => self.split_spline_near(index, point),
        }
    }

    /// Nueva posición del segundo extremo para que el tramo mida `span` en su eje dominante.
    pub fn span_end(a: Point, b: Point, span: f64) -> Option<Point> {
        if !span.is_finite() || span.abs() < 1e-6 {
            return None;
        }
        let (dz, dr) = (b[0] - a[0], b[1] - a[1]);
        let size = span.abs();
        if dz.abs() >= dr.abs() {
            (dz.abs() >= 1e-9).then_some([a[0] + dz.signum() * size, b[1]])
        } else {
            (dr.abs() >= 1e-9).then_some([b[0], a[1] + dr.signum() * size])
        }
    }

    /// Flecha del arco que pasa por `point`. Negativa si el arco queda al otro lado de la cuerda.
    pub fn bulge_through(a: Point, b: Point, point: Point) -> Option<f64> {
        let (dz, dr) = (b[0] - a[0], b[1] - a[1]);
        let chord2 = dz * dz + dr * dr;
        if chord2 < 1e-8 {
            return None;
        }
        let mid = midpoint(a, b);
        let bulge = 2.0 * ((point[0] - mid[0]) * -dr + (point[1] - mid[1]) * dz) / chord2;
        bulge.is_finite().then_some(bulge)
    }

    pub fn split(&mut self, index: usize) -> Option<usize> {
        let a = self.nodes[index];
        let b = self.nodes[index + 1];
        let (point, left, right) = match &self.segments[index] {
            Segment::Line => (midpoint(a, b), Segment::Line, Segment::Line),
            Segment::Arc { bulge } => {
                let half = Segment::Arc {
                    bulge: (bulge.atan() / 2.0).tan(),
                };
                if bulge.abs() < 0.0021 {
                    return None;
                }
                (arc_midpoint(a, b, *bulge), half.clone(), half)
            }
            Segment::Spline { interior } => {
                let mid = interior.len() / 2;
                let kind = |points: &[Point]| {
                    if points.is_empty() {
                        Segment::Line
                    } else {
                        Segment::Spline {
                            interior: points.to_vec(),
                        }
                    }
                };
                (
                    interior[mid],
                    kind(&interior[..mid]),
                    kind(&interior[mid + 1..]),
                )
            }
        };
        self.nodes.insert(index + 1, point);
        self.segments[index] = left;
        self.segments.insert(index + 1, right);
        Some(index + 1)
    }

    fn split_spline_near(&mut self, index: usize, point: Point) -> Option<usize> {
        let stroke = self.stroke(index);
        let (seg, t) = closest_polyline(&stroke, point)?;
        let at = lerp(stroke[seg], stroke[seg + 1], t.clamp(0.0, 1.0));
        let far = |p: &Point| (p[0] - at[0]).hypot(p[1] - at[1]) > 1e-3;
        let left: Vec<_> = if seg == 0 {
            Vec::new()
        } else {
            stroke[1..=seg].iter().copied().filter(far).collect()
        };
        let right: Vec<_> = stroke[seg + 1..stroke.len() - 1]
            .iter()
            .copied()
            .filter(far)
            .collect();
        let kind = |points: Vec<Point>| {
            if points.is_empty() {
                Segment::Line
            } else {
                Segment::Spline { interior: points }
            }
        };
        self.nodes.insert(index + 1, at);
        self.segments[index] = kind(left);
        self.segments.insert(index + 1, kind(right));
        Some(index + 1)
    }

    pub fn remove_node(&mut self, index: usize) {
        self.nodes.remove(index);
        self.segments.remove(index);
        self.segments[index - 1] = Segment::Line;
    }

    pub fn fillet_radius_limit(&self, index: usize) -> Option<f64> {
        self.corner(index)
            .map(|(a, b, tangent, _)| a.min(b) * tangent * 0.999)
    }

    pub fn fillet(&mut self, index: usize, radius: f64) -> bool {
        let Some((a, b, tangent, bulge)) = self.corner(index) else {
            return false;
        };
        if !radius.is_finite() || radius <= 1e-5 || radius > a.min(b) * tangent * 0.999 {
            return false;
        }
        let joint = self.nodes[index];
        let along = |other: Point, length| {
            let factor = radius / (length * tangent);
            [
                joint[0] + factor * (other[0] - joint[0]),
                joint[1] + factor * (other[1] - joint[1]),
            ]
        };
        self.nodes[index] = along(self.nodes[index - 1], a);
        self.nodes
            .insert(index + 1, along(self.nodes[index + 1], b));
        self.segments.insert(index, Segment::Arc { bulge });
        true
    }

    fn corner(&self, index: usize) -> Option<(f64, f64, f64, f64)> {
        if index == 0
            || !matches!(self.segments.get(index - 1), Some(Segment::Line))
            || !matches!(self.segments.get(index), Some(Segment::Line))
        {
            return None;
        }
        let [z, r] = self.nodes[index];
        let [az, ar] = self.nodes[index - 1];
        let [bz, br] = self.nodes[index + 1];
        let (az, ar, bz, br) = (az - z, ar - r, bz - z, br - r);
        let (a, b) = (az.hypot(ar), bz.hypot(br));
        if a.min(b) < 1e-6 {
            return None;
        }
        let angle = ((az * bz + ar * br) / (a * b)).clamp(-1.0, 1.0).acos();
        let sweep = std::f64::consts::PI - angle;
        let bulge = (sweep / 4.0).tan().copysign(az * br - ar * bz);
        (angle > 1e-5 && bulge.abs() >= 0.001).then(|| (a, b, (angle / 2.0).tan(), bulge))
    }

    pub fn stroke(&self, index: usize) -> Vec<Point> {
        let a = self.nodes[index];
        let b = self.nodes[index + 1];
        let mut points = vec![a];
        match &self.segments[index] {
            Segment::Line => {}
            Segment::Spline { interior } => points.extend(interior),
            Segment::Arc { bulge } => {
                let dz = b[0] - a[0];
                let dr = b[1] - a[1];
                let k = (bulge * bulge - 1.0) / (4.0 * bulge);
                let mid = midpoint(a, b);
                let center = [mid[0] - k * dr, mid[1] + k * dz];
                let angle = (a[1] - center[1]).atan2(a[0] - center[0]);
                let sweep = -4.0 * bulge.atan();
                let radius = (a[0] - center[0]).hypot(a[1] - center[1]);
                let mut parameters: Vec<_> = (1..48).map(|i| f64::from(i) / 48.0).collect();
                // Incluye extremos cardinales para comprobar cotas radiales y axiales.
                for i in -4..=4 {
                    let t = (f64::from(i) * std::f64::consts::FRAC_PI_2 - angle) / sweep;
                    if t > 1e-9 && t < 1.0 - 1e-9 {
                        parameters.push(t);
                    }
                }
                parameters.sort_by(f64::total_cmp);
                parameters.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
                points.extend(parameters.into_iter().map(|t| {
                    let (sin, cos) = (angle + t * sweep).sin_cos();
                    [center[0] + radius * cos, center[1] + radius * sin]
                }));
            }
        }
        points.push(b);
        points
    }

    pub fn sample(&self) -> (Vec<Point>, Vec<CurveSpan>) {
        let mut points = vec![self.nodes[0]];
        let mut spans = Vec::with_capacity(self.segments.len());
        for (index, segment) in self.segments.iter().enumerate() {
            points.extend(self.stroke(index).into_iter().skip(1));
            spans.push(CurveSpan {
                end: points.len() - 1,
                arc_midpoint: match segment {
                    Segment::Arc { bulge } => Some(arc_midpoint(
                        self.nodes[index],
                        self.nodes[index + 1],
                        *bulge,
                    )),
                    _ => None,
                },
            });
        }
        (points, spans)
    }
}

impl MaterialContour {
    pub fn anchored(&self, reference: &Self) -> Self {
        let mut contour = self.clone();
        let last = contour.face.nodes.len() - 1;
        contour.face.move_node(
            last,
            [
                contour.face.nodes[last][0],
                reference.face.nodes.last().unwrap()[1],
            ],
        );
        if let (Some(mount), Some(reference)) = (&mut contour.mount, &reference.mount) {
            mount.move_node(0, contour.face.nodes[0]);
            let last = mount.nodes.len() - 1;
            let end = *reference.nodes.last().unwrap();
            let old_bore = mount.nodes[last][1];
            if old_bore != end[1] {
                for i in 1..last {
                    let [z, r] = mount.nodes[i];
                    if (r - old_bore).abs() < 1e-7 {
                        mount.move_node(i, [z, end[1]]);
                    }
                }
            }
            mount.move_node(last, end);
        }
        contour
    }
}

fn midpoint(a: Point, b: Point) -> Point {
    [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]
}

fn arc_midpoint(a: Point, b: Point, bulge: f64) -> Point {
    let mid = midpoint(a, b);
    [
        mid[0] - (b[1] - a[1]) * bulge / 2.0,
        mid[1] + (b[0] - a[0]) * bulge / 2.0,
    ]
}

fn lerp(a: Point, b: Point, t: f64) -> Point {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

fn project_t(a: Point, b: Point, point: Point) -> Option<f64> {
    let (dz, dr) = (b[0] - a[0], b[1] - a[1]);
    let chord2 = dz * dz + dr * dr;
    (chord2 > 1e-8).then_some(((point[0] - a[0]) * dz + (point[1] - a[1]) * dr) / chord2)
}

fn closest_polyline(stroke: &[Point], point: Point) -> Option<(usize, f64)> {
    stroke
        .windows(2)
        .enumerate()
        .filter_map(|(index, pair)| {
            let t = project_t(pair[0], pair[1], point)?.clamp(0.0, 1.0);
            let at = lerp(pair[0], pair[1], t);
            let distance = (at[0] - point[0]).hypot(at[1] - point[1]);
            Some((distance, index, t))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, index, t)| (index, t))
}

fn arc_frame(a: Point, b: Point, bulge: f64) -> Option<(Point, f64, f64, f64)> {
    if !bulge.is_finite() || bulge.abs() < 1e-8 {
        return None;
    }
    let (dz, dr) = (b[0] - a[0], b[1] - a[1]);
    let k = (bulge * bulge - 1.0) / (4.0 * bulge);
    let mid = midpoint(a, b);
    let center = [mid[0] - k * dr, mid[1] + k * dz];
    let start = (a[1] - center[1]).atan2(a[0] - center[0]);
    let sweep = -4.0 * bulge.atan();
    let radius = (a[0] - center[0]).hypot(a[1] - center[1]);
    (radius > 1e-8 && sweep.abs() > 1e-8).then_some((center, start, sweep, radius))
}

fn arc_point(a: Point, b: Point, bulge: f64, t: f64) -> Option<Point> {
    let (center, start, sweep, radius) = arc_frame(a, b, bulge)?;
    let (sin, cos) = (start + t * sweep).sin_cos();
    Some([center[0] + radius * cos, center[1] + radius * sin])
}

fn arc_parameter(a: Point, b: Point, bulge: f64, point: Point) -> Option<f64> {
    let (center, start, sweep, _) = arc_frame(a, b, bulge)?;
    let angle = (point[1] - center[1]).atan2(point[0] - center[0]);
    let mut delta = angle - start;
    let tau = std::f64::consts::TAU;
    if sweep >= 0.0 {
        while delta < 0.0 {
            delta += tau;
        }
        while delta >= tau {
            delta -= tau;
        }
    } else {
        while delta > 0.0 {
            delta -= tau;
        }
        while delta <= -tau {
            delta += tau;
        }
    }
    Some(delta / sweep)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_near_lands_on_the_line_at_the_click() {
        let mut profile = Profile::polyline(vec![[0.0, 0.0], [10.0, 0.0]]);
        let index = profile.split_near(0, [2.5, 4.0]).unwrap();
        assert_eq!(index, 1);
        assert!((profile.nodes[1][0] - 2.5).abs() < 1e-9);
        assert_eq!(profile.nodes[1][1], 0.0);
        assert!(profile.valid_structure());
    }

    #[test]
    fn span_end_keeps_the_direction_of_the_segment() {
        assert_eq!(
            Profile::span_end([0.0, 5.0], [8.0, 5.0], 12.0),
            Some([12.0, 5.0])
        );
        assert_eq!(
            Profile::span_end([3.0, 1.0], [3.0, 9.0], 4.0),
            Some([3.0, 5.0])
        );
    }

    #[test]
    fn bulge_through_reproduces_the_arc_midpoint() {
        let (a, b) = ([0.0, 0.0], [10.0, 0.0]);
        let through = arc_midpoint(a, b, 0.25);
        let bulge = Profile::bulge_through(a, b, through).unwrap();
        assert!((bulge - 0.25).abs() < 1e-9);
    }
}
