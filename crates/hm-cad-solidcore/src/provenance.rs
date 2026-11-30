//! Propagación de identidad semántica de caras a través de operaciones de SolidCore.

use solidcore::geom::attribute::{
    ApplicationValue, Attribute, AttributeHandlers, AttributeValue, AttributeView, Behavior,
    ObjectKey, Placement, ids,
};
use solidcore::{Brep, EntityRef};

use crate::FaceGroup;

/// Identificador de atributo de aplicación de HMFlow dentro de SolidCore.
const HMFLOW_FACE_GROUP_ATTR_ID: u64 = ids::USER_1 + 42;

/// Remapea la identidad de cada cara de `brep` usando `f`, útil para instanciar
/// una plantilla de álabe con el índice `1..=blade_count` sin depender del orden
/// de caras en el registro.
pub(crate) fn remap_face_groups(
    brep: &mut Brep,
    mut map: impl FnMut(FaceGroup) -> FaceGroup,
) -> Result<(), String> {
    let faces: Vec<_> = brep.face_list().to_vec();
    for face_id in faces {
        let current = read_face_group(brep, face_id);
        let mapped = map(current);
        tag_face(brep, face_id, mapped)?;
    }
    Ok(())
}

/// Conjunto ordenado de grupos de diseño heredados por una cara B-Rep.
#[derive(Clone, Debug, PartialEq, Eq)]
struct CarriedOrigins {
    groups: Vec<FaceGroup>,
}

impl CarriedOrigins {
    fn single(group: FaceGroup) -> Self {
        Self {
            groups: vec![group],
        }
    }

    fn union(&self, other: &Self) -> Self {
        let mut groups = self.groups.clone();
        for &g in &other.groups {
            if !groups.contains(&g) {
                groups.push(g);
            }
        }
        groups.sort();
        Self { groups }
    }

    fn resolve(&self) -> FaceGroup {
        match self.groups.as_slice() {
            [only] => *only,
            [] => FaceGroup::Unidentified,
            many => {
                // Si una cara de álabe coincide o se funde con una cara auxiliar,
                // preferimos reportar ambigüedad cuando haya dos grupos distintos
                // de diseño salvo que todos colapsen al mismo grupo.
                let first = many[0];
                if many.iter().all(|&g| g == first) {
                    first
                } else {
                    FaceGroup::Unidentified
                }
            }
        }
    }
}

fn read_view(
    view: &AttributeView<'_>,
    key: ObjectKey,
) -> Option<(solidcore::geom::attribute::AttributeHandle, CarriedOrigins)> {
    let (handle, attr) = view.find_attribute(key, HMFLOW_FACE_GROUP_ATTR_ID)?;
    attr.application_value::<CarriedOrigins>()
        .map(|carried| (handle, carried.clone()))
}

fn place(view: &AttributeView<'_>, key: ObjectKey, value: CarriedOrigins) -> Vec<Placement> {
    if let Some((handle, _)) = view.find_attribute(key, HMFLOW_FACE_GROUP_ATTR_ID) {
        return vec![Placement::Edit {
            handle,
            value: AttributeValue::Application(ApplicationValue::new(value)),
        }];
    }
    vec![Placement::Add {
        on: key,
        attribute: Attribute::application(HMFLOW_FACE_GROUP_ATTR_ID, Behavior::Copy, value),
    }]
}

impl AttributeHandlers for CarriedOrigins {
    fn split(
        &self,
        view: &AttributeView<'_>,
        split_object: ObjectKey,
        child1: ObjectKey,
        child2: ObjectKey,
    ) -> solidcore::Result<Vec<Placement>> {
        let mut out = Vec::new();
        for key in [child1, child2] {
            if key != split_object {
                let merged = match read_view(view, key) {
                    Some((_, existing)) => self.union(&existing),
                    None => self.clone(),
                };
                out.extend(place(view, key, merged));
            }
        }
        Ok(out)
    }

    fn merge(
        &self,
        view: &AttributeView<'_>,
        orig1: ObjectKey,
        orig2: ObjectKey,
        merged: ObjectKey,
    ) -> solidcore::Result<Vec<Placement>> {
        let mut acc = read_view(view, merged)
            .map(|(_, v)| v)
            .unwrap_or_else(|| self.clone());
        for key in [orig1, orig2] {
            if key == merged {
                continue;
            }
            if let Some((_, from)) = read_view(view, key) {
                acc = acc.union(&from);
            }
        }
        Ok(place(view, merged, acc))
    }

    fn coincident(
        &self,
        view: &AttributeView<'_>,
        _from: ObjectKey,
        to: ObjectKey,
    ) -> solidcore::Result<Vec<Placement>> {
        let merged = match read_view(view, to) {
            Some((_, existing)) => self.union(&existing),
            None => self.clone(),
        };
        Ok(place(view, to, merged))
    }
}

/// Asigna `group` a una cara del núcleo, reemplazando cualquier marca previa.
pub(crate) fn tag_face(
    brep: &mut Brep,
    face: solidcore::topology::FaceId,
    group: FaceGroup,
) -> Result<(), String> {
    let entity = EntityRef::Face(face);
    let existing: Vec<_> = brep
        .entity_attributes(entity)
        .into_iter()
        .filter(|(_, attr)| attr.attribute_id() == HMFLOW_FACE_GROUP_ATTR_ID)
        .map(|(handle, _)| handle)
        .collect();
    for handle in existing {
        brep.remove_attribute(entity, handle)
            .map_err(|e| e.to_string())?;
    }
    brep.add_attribute(
        entity,
        Attribute::application(
            HMFLOW_FACE_GROUP_ATTR_ID,
            Behavior::Copy,
            CarriedOrigins::single(group),
        ),
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// Lee el grupo semántico resuelto de una cara del núcleo.
pub(crate) fn read_face_group(brep: &Brep, face: solidcore::topology::FaceId) -> FaceGroup {
    let entity = EntityRef::Face(face);
    let Some((_, attr)) = brep
        .entity_attributes(entity)
        .into_iter()
        .find(|(_, attr)| attr.attribute_id() == HMFLOW_FACE_GROUP_ATTR_ID)
    else {
        return FaceGroup::Unidentified;
    };
    attr.application_value::<CarriedOrigins>()
        .map_or(FaceGroup::Unidentified, CarriedOrigins::resolve)
}
