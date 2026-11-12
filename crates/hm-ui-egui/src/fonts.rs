//! Tipografías incrustadas: tres familias, tres pesos cada una.

use eframe::egui;

use crate::settings::Typeface;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Weight {
    Regular,
    Medium,
    Semibold,
}

impl Weight {
    const ALL: [Weight; 3] = [Weight::Regular, Weight::Medium, Weight::Semibold];

    fn suffix(self) -> &'static str {
        match self {
            Weight::Regular => "regular",
            Weight::Medium => "medium",
            Weight::Semibold => "semibold",
        }
    }
}

/// Familia de egui para cada peso: `Proportional` es el 400.
pub(crate) fn family(weight: Weight) -> egui::FontFamily {
    match weight {
        Weight::Regular => egui::FontFamily::Proportional,
        Weight::Medium => egui::FontFamily::Name("hm-medium".into()),
        Weight::Semibold => egui::FontFamily::Name("hm-semibold".into()),
    }
}

pub(crate) fn bytes(typeface: Typeface, weight: Weight) -> &'static [u8] {
    use Typeface::{Inter, Plex, SourceSans};
    use Weight::{Medium, Regular, Semibold};
    match (typeface, weight) {
        (Plex, Regular) => include_bytes!("../assets/fonts/plex/IBMPlexSans-Regular.ttf"),
        (Plex, Medium) => include_bytes!("../assets/fonts/plex/IBMPlexSans-Medium.ttf"),
        (Plex, Semibold) => include_bytes!("../assets/fonts/plex/IBMPlexSans-SemiBold.ttf"),
        (Inter, Regular) => include_bytes!("../assets/fonts/inter/Inter-Regular.ttf"),
        (Inter, Medium) => include_bytes!("../assets/fonts/inter/Inter-Medium.ttf"),
        (Inter, Semibold) => include_bytes!("../assets/fonts/inter/Inter-SemiBold.ttf"),
        (SourceSans, Regular) => {
            include_bytes!("../assets/fonts/source-sans/SourceSans3-Regular.ttf")
        }
        (SourceSans, Medium) => {
            include_bytes!("../assets/fonts/source-sans/SourceSans3-Medium.ttf")
        }
        (SourceSans, Semibold) => {
            include_bytes!("../assets/fonts/source-sans/SourceSans3-Semibold.ttf")
        }
    }
}

/// Las tres familias empiezan por su archivo y siguen con los respaldos que
/// `Proportional` tenía de fábrica (símbolos, emoji). `Monospace` no se toca.
pub(crate) fn definitions(typeface: Typeface) -> egui::FontDefinitions {
    let mut defs = egui::FontDefinitions::default();
    let fallbacks = defs.families[&egui::FontFamily::Proportional].clone();
    for weight in Weight::ALL {
        let key = format!("{}-{}", typeface.key(), weight.suffix());
        defs.font_data.insert(
            key.clone(),
            std::sync::Arc::new(egui::FontData::from_static(bytes(typeface, weight))),
        );
        let mut chain = vec![key];
        chain.extend(fallbacks.iter().cloned());
        defs.families.insert(family(weight), chain);
    }
    // Phosphor entra en segundo lugar de `Proportional` (lo hace la biblioteca)
    // y lo copiamos a los otros dos pesos: los iconos van tras la fuente de texto.
    egui_phosphor::add_to_fonts(&mut defs, egui_phosphor::Variant::Regular);
    for weight in [Weight::Medium, Weight::Semibold] {
        if let Some(chain) = defs.families.get_mut(&family(weight)) {
            chain.insert(1, "phosphor".into());
        }
    }
    defs
}

pub(crate) fn install(ctx: &egui::Context, typeface: Typeface) {
    ctx.set_fonts(definitions(typeface));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `FontDefinitions::empty()` con ese único archivo en `Proportional`.
    fn alone(t: Typeface, w: Weight) -> egui::FontDefinitions {
        let mut d = egui::FontDefinitions::empty();
        d.font_data.insert(
            "solo".into(),
            std::sync::Arc::new(egui::FontData::from_static(bytes(t, w))),
        );
        d.families
            .insert(egui::FontFamily::Proportional, vec!["solo".into()]);
        d
    }

    const WEIGHTS: [Weight; 3] = [Weight::Regular, Weight::Medium, Weight::Semibold];

    #[test]
    fn digits_share_one_advance() {
        for t in Typeface::ALL {
            for w in WEIGHTS {
                let ctx = egui::Context::default();
                ctx.set_fonts(alone(t, w));
                // Un fotograma para que las fuentes queden instaladas.
                let _ = ctx.run_ui(Default::default(), |_| {});
                for size in [14.0, 15.5] {
                    let id = egui::FontId::new(size, egui::FontFamily::Proportional);
                    let zero = ctx.fonts_mut(|f| f.glyph_width(&id, '0'));
                    assert!(zero > 0.0, "{t:?} {w:?}: sin ancho para '0'");
                    for c in '1'..='9' {
                        let width = ctx.fonts_mut(|f| f.glyph_width(&id, c));
                        assert!(
                            (zero - width).abs() < 0.01,
                            "{t:?} {w:?} {size}: '{c}' mide {width}, '0' mide {zero}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn each_family_starts_with_the_chosen_typeface() {
        let d = definitions(Typeface::Inter);
        assert_eq!(
            d.families[&egui::FontFamily::Proportional][0],
            "inter-regular"
        );
        assert_eq!(d.families[&family(Weight::Medium)][0], "inter-medium");
        assert_eq!(d.families[&family(Weight::Semibold)][0], "inter-semibold");
    }

    #[test]
    fn default_fallbacks_stay_behind() {
        let base = egui::FontDefinitions::default();
        let fallbacks = &base.families[&egui::FontFamily::Proportional];
        let d = definitions(Typeface::SourceSans);
        for f in [
            egui::FontFamily::Proportional,
            family(Weight::Medium),
            family(Weight::Semibold),
        ] {
            assert_eq!(&d.families[&f][2..], fallbacks.as_slice(), "{f:?}");
        }
    }

    #[test]
    fn icons_sit_behind_the_text_font_in_every_family() {
        for t in Typeface::ALL {
            let d = definitions(t);
            for f in [
                egui::FontFamily::Proportional,
                family(Weight::Medium),
                family(Weight::Semibold),
            ] {
                assert_eq!(d.families[&f][1], "phosphor", "{t:?} {f:?}");
            }
        }
    }

    #[test]
    fn an_icon_takes_space_in_every_weight() {
        for t in Typeface::ALL {
            let ctx = egui::Context::default();
            install(&ctx, t);
            let _ = ctx.run_ui(Default::default(), |_| {});
            for w in WEIGHTS {
                let id = egui::FontId::new(20.0, family(w));
                let width = ctx
                    .fonts_mut(|f| f.glyph_width(&id, crate::icons::SAVE.chars().next().unwrap()));
                assert!(width > 0.0, "{t:?} {w:?}: el icono no ocupa espacio");
                assert!(
                    ctx.fonts_mut(|f| f.has_glyphs(&id, crate::icons::SAVE)),
                    "{t:?} {w:?}: falta el glifo de Guardar"
                );
            }
        }
    }

    #[test]
    fn monospace_is_untouched() {
        let base = egui::FontDefinitions::default();
        let d = definitions(Typeface::Plex);
        assert_eq!(
            d.families[&egui::FontFamily::Monospace],
            base.families[&egui::FontFamily::Monospace]
        );
    }

    #[test]
    fn the_nine_files_differ() {
        let all: Vec<&[u8]> = Typeface::ALL
            .into_iter()
            .flat_map(|t| WEIGHTS.into_iter().map(move |w| bytes(t, w)))
            .collect();
        for i in 0..all.len() {
            for j in i + 1..all.len() {
                assert_ne!(all[i], all[j], "archivos {i} y {j} iguales");
            }
        }
    }
}
