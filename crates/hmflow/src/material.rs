//! Borrador del editor de material y vistas derivadas.

use std::sync::Arc;

use hm_design::material::{
    HubBackProfile, ImpellerMaterial, MaterialDimensions, MaterialError, MaterialField,
};
use hm_geometry::material_profile::{MaterialContour, MaterialProfiles, Profile, Segment};

use crate::{mesh::ImpellerMesh, project::Workspace};

pub(crate) const HUB_FIELDS: [MaterialField; 4] = [
    MaterialField::HubThickness,
    MaterialField::BoreDiameter,
    MaterialField::BossDiameter,
    MaterialField::BossLength,
];

pub(crate) fn label(field: MaterialField) -> &'static str {
    match field {
        MaterialField::HubThickness | MaterialField::ShroudThickness => "Espesor",
        MaterialField::BoreDiameter => "Ø Agujero",
        MaterialField::BossDiameter => "Ø Resalte",
        MaterialField::BossLength => "Largo del resalte",
        MaterialField::HubContour => "Contorno del cubo",
        MaterialField::ShroudContour => "Contorno de la tapa",
    }
}

fn index(field: MaterialField) -> Option<usize> {
    match field {
        MaterialField::HubThickness => Some(0),
        MaterialField::ShroudThickness => Some(1),
        MaterialField::BoreDiameter => Some(2),
        MaterialField::BossDiameter => Some(3),
        MaterialField::BossLength => Some(4),
        MaterialField::HubContour | MaterialField::ShroudContour => None,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Selection {
    Node(usize),
    Segment(usize),
}

/// Orden del croquis. Esc vuelve a Elegir; la orden espera el clic en la geometría.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SketchTool {
    Select,
    Line,
    Arc,
    Straight,
    Trim,
    Dimension,
    Horizontal,
    Vertical,
}

#[derive(Clone)]
pub(crate) struct DimensionDraft {
    pub segment: usize,
    pub along_z: bool,
    pub text: String,
}

#[derive(Clone, Copy)]
pub(crate) struct SegmentDrag {
    pub index: usize,
    pub origin: [f64; 2],
    pub a: [f64; 2],
    pub b: [f64; 2],
    /// Arrastre del arco. `None` desplaza el tramo entero.
    pub bulge: Option<f64>,
}

pub(crate) struct MaterialEditor {
    fields: [String; 5],
    pub hub_back: HubBackProfile,
    pub hub: bool,
    pub view_3d: bool,
    pub cutaway: bool,
    pub mount_open: bool,
    pub hydraulic_only: bool,
    pub profiles: MaterialProfiles,
    pub selection: Option<Selection>,
    pub mount_edit: bool,
    pub tool: SketchTool,
    pub dimension: Option<DimensionDraft>,
    pub dimension_focus: bool,
    /// Nodo recién partido: el siguiente clic lo coloca.
    pub place_node: Option<usize>,
    pub segment_drag: Option<SegmentDrag>,
    pub note: Option<&'static str>,
    pub snap: bool,
    pub zoom: f32,
    pub pan: eframe::egui::Vec2,
    pub fit_z: Option<[f64; 2]>,
    pub reference: Option<ImpellerMaterial>,
    pub section: Option<ImpellerMaterial>,
    pub mesh: Option<Arc<ImpellerMesh>>,
    pub error: Option<MaterialError>,
}

impl MaterialEditor {
    pub(crate) fn new(workspace: &Workspace) -> Self {
        let dims = workspace.material_dimensions();
        let fields = [
            dims.hub_thickness,
            dims.shroud_thickness,
            dims.bore_diameter,
            dims.boss_diameter,
            dims.boss_length,
        ]
        .map(|value| {
            format!("{:.6}", value * 1000.0)
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_owned()
        });
        let mut editor = Self {
            fields,
            hub_back: dims.hub_back,
            hub: true,
            view_3d: false,
            cutaway: false,
            mount_open: false,
            hydraulic_only: false,
            profiles: workspace
                .project
                .material_profiles
                .clone()
                .unwrap_or_default(),
            selection: None,
            mount_edit: false,
            tool: SketchTool::Select,
            dimension: None,
            dimension_focus: false,
            place_node: None,
            segment_drag: None,
            note: None,
            snap: true,
            zoom: 1.0,
            pan: eframe::egui::Vec2::ZERO,
            fit_z: None,
            reference: None,
            section: None,
            mesh: None,
            error: None,
        };
        editor.refresh(workspace);
        editor
    }

    pub(crate) fn field(&mut self, field: MaterialField) -> &mut String {
        &mut self.fields[index(field).unwrap()]
    }

    pub(crate) fn has_changes(&self, workspace: &Workspace) -> bool {
        let dimensions = workspace.material_dimensions();
        let same_dimensions = self.dimensions().is_ok_and(|draft| {
            draft.hub_back == dimensions.hub_back
                && [
                    (draft.hub_thickness, dimensions.hub_thickness),
                    (draft.shroud_thickness, dimensions.shroud_thickness),
                    (draft.bore_diameter, dimensions.bore_diameter),
                    (draft.boss_diameter, dimensions.boss_diameter),
                    (draft.boss_length, dimensions.boss_length),
                ]
                .into_iter()
                .all(|(a, b)| (a - b).abs() <= 1e-9)
        });
        !same_dimensions
            || workspace
                .project
                .material_profiles
                .as_ref()
                .map_or(!self.profiles.is_empty(), |saved| saved != &self.profiles)
    }

    pub(crate) fn dimensions(&self) -> Result<MaterialDimensions, MaterialError> {
        let read = |field| {
            self.fields[index(field).unwrap()]
                .trim()
                .replace(',', ".")
                .parse::<f64>()
                .map(|v| v / 1000.0)
                .map_err(|_| MaterialError {
                    field,
                    message: "Introduce una dimensión en milímetros.",
                })
        };
        Ok(MaterialDimensions {
            hub_thickness: read(MaterialField::HubThickness)?,
            shroud_thickness: read(MaterialField::ShroudThickness)?,
            bore_diameter: read(MaterialField::BoreDiameter)?,
            boss_diameter: read(MaterialField::BossDiameter)?,
            boss_length: read(MaterialField::BossLength)?,
            hub_back: self.hub_back,
        })
    }

    pub(crate) fn refresh(&mut self, workspace: &Workspace) {
        let result = self
            .dimensions()
            .and_then(|dims| workspace.material_with_profiles(dims, None))
            .and_then(|reference| {
                for (profile, body) in [
                    (&mut self.profiles.hub, &reference.hub),
                    (&mut self.profiles.shroud, &reference.shroud),
                ] {
                    if let Some(profile) = profile
                        && profile.face.valid_structure()
                        && profile.mount.as_ref().is_none_or(Profile::valid_structure)
                    {
                        *profile = profile.anchored(&body.editable_contour());
                    }
                }
                self.reference = Some(reference.clone());
                reference.with_profiles(&self.profiles)
            });
        match result {
            Ok(section) => {
                self.section = Some(section);
                self.error = None;
                self.update_mesh(workspace);
            }
            Err(error) => {
                self.error = Some(error);
                if self.section.is_none() {
                    self.section = self.reference.clone();
                    self.update_mesh(workspace);
                }
            }
        }
    }

    pub(crate) fn contour(&self) -> Option<&MaterialContour> {
        if self.hub {
            self.profiles.hub.as_ref()
        } else {
            self.profiles.shroud.as_ref()
        }
    }

    pub(crate) fn set_editable(&mut self, enabled: bool) {
        let profile = if self.hub {
            &mut self.profiles.hub
        } else {
            &mut self.profiles.shroud
        };
        *profile = if enabled {
            self.reference.as_ref().map(|material| {
                let body = if self.hub {
                    &material.hub
                } else {
                    &material.shroud
                };
                body.editable_contour()
            })
        } else {
            None
        };
        self.selection = None;
        self.mount_edit = false;
        self.place_node = None;
        self.segment_drag = None;
        self.dimension = None;
    }

    /// Esc. Devuelve true si había una orden o una selección que cancelar.
    pub(crate) fn escape_tool(&mut self) -> bool {
        let busy = self.tool != SketchTool::Select
            || self.selection.is_some()
            || self.dimension.is_some()
            || self.place_node.is_some();
        self.tool = SketchTool::Select;
        self.selection = None;
        self.dimension = None;
        self.dimension_focus = false;
        self.place_node = None;
        self.segment_drag = None;
        self.note = None;
        busy
    }

    pub(crate) fn arm(&mut self, tool: SketchTool) {
        self.tool = tool;
        self.place_node = None;
        self.segment_drag = None;
        self.note = None;
        if tool != SketchTool::Dimension {
            self.dimension = None;
        }
        if let Some(Selection::Segment(index)) = self.selection {
            match tool {
                SketchTool::Arc => {
                    self.make_arc(index);
                }
                SketchTool::Straight => {
                    self.make_line(index);
                }
                SketchTool::Horizontal => {
                    self.align_segment(index, false);
                }
                SketchTool::Vertical => {
                    self.align_segment(index, true);
                }
                SketchTool::Dimension => self.open_dimension(index),
                _ => {}
            }
        } else if tool == SketchTool::Trim
            && let Some(Selection::Node(index)) = self.selection
        {
            self.delete_node(index);
        }
    }

    pub(crate) fn profile(&self) -> Option<&Profile> {
        let contour = self.contour()?;
        let profile = if self.mount_edit {
            contour.mount.as_ref()?
        } else {
            &contour.face
        };
        profile.valid_structure().then_some(profile)
    }

    pub(crate) fn profile_mut(&mut self) -> Option<&mut Profile> {
        let contour = if self.hub {
            self.profiles.hub.as_mut()?
        } else {
            self.profiles.shroud.as_mut()?
        };
        let profile = if self.mount_edit {
            contour.mount.as_mut()?
        } else {
            &mut contour.face
        };
        profile.valid_structure().then_some(profile)
    }

    pub(crate) fn move_node(&mut self, index: usize, mut point: [f64; 2]) -> bool {
        let mount = self.mount_edit;
        let Some(profile) = self.profile_mut() else {
            return false;
        };
        let last = profile.nodes.len() - 1;
        if mount && (index == 0 || index == last) {
            return false;
        }
        if index == last {
            point[1] = profile.nodes[index][1];
        }
        if point == profile.nodes[index] {
            return false;
        }
        profile.move_node(index, point);
        true
    }

    pub(crate) fn split_near(&mut self, index: usize, point: [f64; 2]) -> Option<usize> {
        let node = self.profile_mut()?.split_near(index, point)?;
        self.selection = Some(Selection::Node(node));
        self.place_node = Some(node);
        Some(node)
    }

    pub(crate) fn make_arc(&mut self, index: usize) -> bool {
        let sign = if self.hub { -1.0 } else { 1.0 };
        let kind = self
            .profile()
            .and_then(|profile| profile.segments.get(index))
            .cloned();
        match kind {
            Some(Segment::Spline { .. }) => {
                self.note = Some(
                    "La curva base se arrastra por los extremos. Recta la convierte en un tramo.",
                );
                false
            }
            Some(Segment::Line) => {
                if let Some(profile) = self.profile_mut() {
                    profile.segments[index] = Segment::Arc { bulge: 0.2 * sign };
                }
                self.selection = Some(Selection::Segment(index));
                self.note = Some("Arrastra el arco para cambiar el radio.");
                true
            }
            _ => false,
        }
    }

    pub(crate) fn make_line(&mut self, index: usize) -> bool {
        let already = matches!(
            self.profile()
                .and_then(|profile| profile.segments.get(index)),
            Some(Segment::Line) | None
        );
        if already {
            return false;
        }
        if let Some(profile) = self.profile_mut() {
            profile.segments[index] = Segment::Line;
        }
        self.selection = Some(Selection::Segment(index));
        true
    }

    pub(crate) fn align_segment(&mut self, index: usize, vertical: bool) -> bool {
        let mount = self.mount_edit;
        let ends = self.profile().and_then(|profile| {
            let last = profile.nodes.len() - 1;
            (index < last).then_some((profile.nodes[index], profile.nodes[index + 1], last))
        });
        let Some((a, b, last)) = ends else {
            return false;
        };
        if vertical {
            if !mount || index + 1 < last {
                self.move_node(index + 1, [a[0], b[1]])
            } else {
                self.move_node(index, [b[0], a[1]])
            }
        } else if index + 1 < last {
            self.move_node(index + 1, [b[0], a[1]])
        } else {
            self.move_node(index, [a[0], b[1]])
        }
    }

    pub(crate) fn delete_node(&mut self, index: usize) -> bool {
        let mount = self.mount_edit;
        let last = self.profile().map(|profile| profile.nodes.len() - 1);
        let Some(last) = last else {
            return false;
        };
        if index == 0 || index == last || (mount && index == last) || last < 2 {
            self.note = Some("La entrada y la salida del contorno se quedan.");
            return false;
        }
        if let Some(profile) = self.profile_mut() {
            profile.remove_node(index);
        }
        self.selection = Some(Selection::Segment(index - 1));
        self.place_node = None;
        true
    }

    pub(crate) fn open_dimension(&mut self, index: usize) {
        let ends = self.profile().and_then(|profile| {
            profile
                .nodes
                .get(index)
                .copied()
                .zip(profile.nodes.get(index + 1).copied())
        });
        let Some((a, b)) = ends else {
            return;
        };
        let (dz, dr) = (b[0] - a[0], b[1] - a[1]);
        if dz.abs() < 1e-9 && dr.abs() < 1e-9 {
            return;
        }
        let along_z = dz.abs() >= dr.abs();
        let span = if along_z { dz.abs() } else { dr.abs() };
        self.dimension = Some(DimensionDraft {
            segment: index,
            along_z,
            text: format!("{span:.3}"),
        });
        self.dimension_focus = true;
        self.selection = Some(Selection::Segment(index));
        self.tool = SketchTool::Dimension;
    }

    pub(crate) fn apply_dimension(&mut self) -> bool {
        let Some(draft) = self.dimension.clone() else {
            return false;
        };
        let Ok(span) = draft.text.trim().replace(',', ".").parse::<f64>() else {
            self.note = Some("La cota tiene que ser un número, en milímetros.");
            return false;
        };
        let ends = self.profile().and_then(|profile| {
            profile
                .nodes
                .get(draft.segment)
                .copied()
                .zip(profile.nodes.get(draft.segment + 1).copied())
        });
        let Some((a, b)) = ends else {
            return false;
        };
        let Some(target) = Profile::span_end(a, b, span) else {
            self.note = Some("Ese tramo no tiene longitud en ese eje.");
            return false;
        };
        let index = draft.segment;
        let moved = self.move_node(index + 1, target);
        if moved {
            self.note = None;
        } else {
            let delta = [target[0] - b[0], target[1] - b[1]];
            let moved_anchor = self.move_node(index, [a[0] - delta[0], a[1] - delta[1]]);
            if !moved_anchor {
                self.note = Some("Ese extremo está fijo.");
                return false;
            }
        }
        if let Some(draft) = self.dimension.as_mut() {
            draft.text = format!("{span:.3}");
        }
        true
    }

    /// z libre, r libre.
    fn freedom(&self, index: usize, last: usize) -> [bool; 2] {
        if self.mount_edit && (index == 0 || index == last) {
            [false, false]
        } else if index == last {
            [true, false]
        } else {
            [true, true]
        }
    }

    pub(crate) fn place_segment(&mut self, index: usize, mut a: [f64; 2], mut b: [f64; 2]) -> bool {
        let ends = self.profile().and_then(|profile| {
            let last = profile.nodes.len() - 1;
            (index < last).then_some((profile.nodes[index], profile.nodes[index + 1], last))
        });
        let Some((origin_a, origin_b, last)) = ends else {
            return false;
        };
        let (fa, fb) = (self.freedom(index, last), self.freedom(index + 1, last));
        if !fa[0] || !fb[0] {
            a[0] = origin_a[0];
            b[0] = origin_b[0];
        }
        if !fa[1] || !fb[1] {
            a[1] = origin_a[1];
            b[1] = origin_b[1];
        }
        let moved_a = self.move_node(index, a);
        let moved_b = self.move_node(index + 1, b);
        moved_a || moved_b
    }

    pub(crate) fn set_bulge(&mut self, index: usize, bulge: f64) -> bool {
        let Some(profile) = self.profile_mut() else {
            return false;
        };
        let Some(segment) = profile.segments.get_mut(index) else {
            return false;
        };
        let next = if bulge.abs() < 0.02 {
            Segment::Line
        } else {
            Segment::Arc {
                bulge: bulge.clamp(-0.98, 0.98),
            }
        };
        if *segment == next {
            return false;
        }
        *segment = next;
        true
    }

    pub(crate) fn update_mesh(&mut self, workspace: &Workspace) {
        if self.view_3d {
            self.mesh = self
                .section
                .as_ref()
                .and_then(|section| workspace.mesh.with_material(section, self.cutaway))
                .map(Arc::new);
        }
    }
}
