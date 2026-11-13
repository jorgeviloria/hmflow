//! Los campos de cotas del meridiano agrupados por tramo: entrada, borde de
//! ataque, cubo y tapa. Lógica sin pintar: quién los dibuja (las filas de
//! hoy, el modal «Editar cotas» después) los pide aquí.

use hm_design::meridian::{MeridianEdits, Wall};
use hm_project::Meridian;

use crate::unit_field::Magnitude;

/// Un tramo del meridiano, una pestaña del modal «Editar cotas».
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Group {
    Entry,
    Edge,
    Hub,
    Shroud,
}

// El modal «Editar cotas» (Tarea 3 de E4) usa `ALL`, `name` y `key`; esta línea se borra allí.
#[allow(dead_code)]
impl Group {
    pub(crate) const ALL: [Group; 4] = [Group::Entry, Group::Edge, Group::Hub, Group::Shroud];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Group::Entry => "Entrada",
            Group::Edge => "Borde de ataque",
            Group::Hub => "Cubo",
            Group::Shroud => "Tapa",
        }
    }

    /// El nombre que se escribe en `HMF_COTAS`.
    pub(crate) fn key(self) -> &'static str {
        match self {
            Group::Entry => "entrada",
            Group::Edge => "borde",
            Group::Hub => "cubo",
            Group::Shroud => "tapa",
        }
    }
}

/// Un campo: su caja de texto y lo que hace falta para pintarlo.
pub(crate) struct Cota<'a> {
    pub(crate) id: (&'static str, &'static str),
    pub(crate) label: &'static str,
    pub(crate) text: &'a mut String,
    /// Hay texto y el motor no lo lee.
    pub(crate) unread: bool,
    pub(crate) magnitude: Magnitude,
    pub(crate) help: &'static str,
    /// Posición de su valor automático: en `edge_auto_texts` y
    /// `wall_auto_texts` (0 a 5), o en la entrada (dH, borde en tapa, borde en
    /// cubo: 0 a 2).
    pub(crate) auto_index: usize,
}

const ENTRY_DH: &str = "Diámetro del cubo en el plano de entrada, con unidad: de 0 (el cubo arranca en el \
                 eje) a menos que d1. Vacío: el que da el área del 1D con el borde radial.";
const ENTRY_SHROUD: &str = "Dónde se apoya el borde de ataque sobre la tapa delantera: fracción de su longitud \
                 desde el plano de entrada, de 0 a 0,9. Vacío: 0, el ojo. La curva sigue aguas \
                 arriba del borde.";
const ENTRY_HUB: &str = "Dónde se apoya el borde de ataque sobre el cubo: fracción de su longitud desde el \
                 plano de entrada, de 0 a 0,9. Vacío: la que iguala el momento estático S = ∫ r ds \
                 del cubo y de la tapa (criterio S).";
const EDGE_HELP: &str = "El borde de ataque es una Bézier de 5 puntos de la tapa al cubo, medida respecto \
                     a su cuerda. P2 a lo largo: fracción de 0 a 1 de la cuerda. P2 desvío: con \
                     unidad y signo, positivo hacia aguas arriba. Ángulo: grados de -90 a 90 con la \
                     cuerda, positivo hacia aguas arriba. Longitud del brazo: con unidad, mayor que \
                     0. Vacía: el borde automático, que sigue el canal.";
const WALL_HELP: &str = "P2: longitud con unidad, como 24 mm, dentro del rectángulo de los extremos. \
                     Ángulo: grados de -90 a 90 desde +z hacia +r (0 axial, 90 radial). \
                     Longitud del brazo: con unidad, mayor que 0. Vacía: el motor.";

fn unread(text: &str, read: bool) -> bool {
    !read && !text.trim().is_empty()
}

/// Los campos de un tramo, en el orden en que se pintan. `parsed` es lo que
/// el motor lee de `boxes` (`meridian_edits_of`).
pub(crate) fn cotas<'a>(
    boxes: &'a mut Meridian,
    parsed: &MeridianEdits,
    group: Group,
) -> Vec<Cota<'a>> {
    let make = |id, label, text: &'a mut String, read, magnitude, help, auto_index| Cota {
        id,
        label,
        unread: unread(text, read),
        text,
        magnitude,
        help,
        auto_index,
    };
    match group {
        Group::Entry => vec![
            make(
                ("entry", "dH"),
                "dH",
                &mut boxes.hub_diameter,
                parsed.hub_diameter.is_some(),
                Magnitude::Length,
                ENTRY_DH,
                0,
            ),
            make(
                ("entry", "Borde en tapa"),
                "Borde en tapa",
                &mut boxes.edge_shroud,
                parsed.edge_shroud.is_some(),
                Magnitude::Fraction,
                ENTRY_SHROUD,
                1,
            ),
            make(
                ("entry", "Borde en cubo"),
                "Borde en cubo",
                &mut boxes.edge_hub,
                parsed.edge_hub.is_some(),
                Magnitude::Fraction,
                ENTRY_HUB,
                2,
            ),
        ],
        Group::Edge => {
            let (edit, texts) = (&parsed.edge, &mut boxes.edge);
            vec![
                make(
                    ("edge", "P2 a lo largo"),
                    "P2 a lo largo",
                    &mut texts.p2_along,
                    edit.p2_along.is_some(),
                    Magnitude::Fraction,
                    EDGE_HELP,
                    0,
                ),
                make(
                    ("edge", "P2 desvío"),
                    "P2 desvío",
                    &mut texts.p2_offset,
                    edit.p2_offset.is_some(),
                    Magnitude::Length,
                    EDGE_HELP,
                    1,
                ),
                make(
                    ("edge", "Inicio °"),
                    "Inicio °",
                    &mut texts.start_angle_deg,
                    edit.start_angle.is_some(),
                    Magnitude::AngleBare,
                    EDGE_HELP,
                    2,
                ),
                make(
                    ("edge", "Inicio L"),
                    "Inicio L",
                    &mut texts.start_length,
                    edit.start_length.is_some(),
                    Magnitude::Length,
                    EDGE_HELP,
                    3,
                ),
                make(
                    ("edge", "Final °"),
                    "Final °",
                    &mut texts.end_angle_deg,
                    edit.end_angle.is_some(),
                    Magnitude::AngleBare,
                    EDGE_HELP,
                    4,
                ),
                make(
                    ("edge", "Final L"),
                    "Final L",
                    &mut texts.end_length,
                    edit.end_length.is_some(),
                    Magnitude::Length,
                    EDGE_HELP,
                    5,
                ),
            ]
        }
        Group::Hub | Group::Shroud => {
            let wall = if group == Group::Hub {
                Wall::Hub
            } else {
                Wall::Shroud
            };
            let key = wall.file_name();
            let edit = *parsed.wall(wall);
            let texts = match wall {
                Wall::Shroud => &mut boxes.shroud,
                Wall::Hub => &mut boxes.hub,
            };
            vec![
                make(
                    (key, "P2 z"),
                    "P2 z",
                    &mut texts.p2_z,
                    edit.p2.is_some(),
                    Magnitude::Length,
                    WALL_HELP,
                    0,
                ),
                make(
                    (key, "P2 r"),
                    "P2 r",
                    &mut texts.p2_r,
                    edit.p2.is_some(),
                    Magnitude::Length,
                    WALL_HELP,
                    1,
                ),
                make(
                    (key, "Inicio °"),
                    "Inicio °",
                    &mut texts.start_angle_deg,
                    edit.start_angle.is_some(),
                    Magnitude::AngleBare,
                    WALL_HELP,
                    2,
                ),
                make(
                    (key, "Inicio L"),
                    "Inicio L",
                    &mut texts.start_length,
                    edit.start_length.is_some(),
                    Magnitude::Length,
                    WALL_HELP,
                    3,
                ),
                make(
                    (key, "Final °"),
                    "Final °",
                    &mut texts.end_angle_deg,
                    edit.end_angle.is_some(),
                    Magnitude::AngleBare,
                    WALL_HELP,
                    4,
                ),
                make(
                    (key, "Final L"),
                    "Final L",
                    &mut texts.end_length,
                    edit.end_length.is_some(),
                    Magnitude::Length,
                    WALL_HELP,
                    5,
                ),
            ]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(boxes: &mut Meridian, group: Group) -> Vec<(&'static str, Magnitude)> {
        let parsed = hm_engine::meridian_edits_of(boxes);
        cotas(boxes, &parsed, group)
            .into_iter()
            .map(|cota| (cota.label, cota.magnitude))
            .collect()
    }

    #[test]
    fn groups_have_the_expected_fields() {
        use Magnitude::{AngleBare, Fraction, Length};
        let mut boxes = Meridian::default();
        assert_eq!(
            labels(&mut boxes, Group::Entry),
            [
                ("dH", Length),
                ("Borde en tapa", Fraction),
                ("Borde en cubo", Fraction)
            ]
        );
        assert_eq!(
            labels(&mut boxes, Group::Edge),
            [
                ("P2 a lo largo", Fraction),
                ("P2 desvío", Length),
                ("Inicio °", AngleBare),
                ("Inicio L", Length),
                ("Final °", AngleBare),
                ("Final L", Length),
            ]
        );
        let wall = [
            ("P2 z", Length),
            ("P2 r", Length),
            ("Inicio °", AngleBare),
            ("Inicio L", Length),
            ("Final °", AngleBare),
            ("Final L", Length),
        ];
        assert_eq!(labels(&mut boxes, Group::Hub), wall);
        assert_eq!(labels(&mut boxes, Group::Shroud), wall);
    }

    #[test]
    fn writing_a_cota_reaches_the_boxes() {
        let mut boxes = Meridian::default();
        let parsed = hm_engine::meridian_edits_of(&boxes);
        *cotas(&mut boxes, &parsed, Group::Hub)[0].text = "30 mm".to_string();
        assert_eq!(boxes.hub.p2_z, "30 mm");
        let parsed = hm_engine::meridian_edits_of(&boxes);
        *cotas(&mut boxes, &parsed, Group::Shroud)[4].text = "15".to_string();
        assert_eq!(boxes.shroud.end_angle_deg, "15");
        assert!(boxes.hub.end_angle_deg.is_empty());
    }

    #[test]
    fn unread_means_text_present_but_not_parsed() {
        let mut boxes = Meridian {
            hub_diameter: "abc".to_string(),
            edge_shroud: "0.1".to_string(),
            ..Meridian::default()
        };
        boxes.shroud.start_angle_deg = "2 ft".to_string();
        let parsed = hm_engine::meridian_edits_of(&boxes);
        let entry: Vec<bool> = cotas(&mut boxes, &parsed, Group::Entry)
            .iter()
            .map(|cota| cota.unread)
            .collect();
        // dH ilegible; borde en tapa legible; borde en cubo vacío.
        assert_eq!(entry, [true, false, false]);
        let wall: Vec<bool> = cotas(&mut boxes, &parsed, Group::Shroud)
            .iter()
            .map(|cota| cota.unread)
            .collect();
        assert_eq!(wall, [false, false, true, false, false, false]);
    }

    #[test]
    fn ids_are_unique() {
        let mut boxes = Meridian::default();
        let parsed = hm_engine::meridian_edits_of(&boxes);
        let mut ids = Vec::new();
        for group in Group::ALL {
            for cota in cotas(&mut boxes, &parsed, group) {
                ids.push(cota.id);
            }
        }
        let count = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), count);
        assert_eq!(count, 21);
    }

    #[test]
    fn auto_index_runs_in_order_inside_each_group() {
        let mut boxes = Meridian::default();
        let parsed = hm_engine::meridian_edits_of(&boxes);
        for group in Group::ALL {
            let indexes: Vec<usize> = cotas(&mut boxes, &parsed, group)
                .iter()
                .map(|cota| cota.auto_index)
                .collect();
            let expected: Vec<usize> = (0..indexes.len()).collect();
            assert_eq!(indexes, expected);
        }
    }
}
