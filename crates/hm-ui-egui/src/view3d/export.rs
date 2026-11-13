//! Guardar la vista del visor 3D como imagen PNG: recorte de la captura de
//! pantalla al lienzo y escritura del archivo.

use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::Receiver;

use eframe::egui;

/// Dónde está la captura de la imagen.
#[derive(Default)]
pub(crate) enum Shot {
    #[default]
    Idle,
    /// Se pidió la imagen: el próximo fotograma se pinta sin ayudas.
    Requested,
    /// Este fotograma se pinta sin columna, gizmo ni lista, y al acabar se
    /// pide la captura de pantalla.
    Hiding,
    /// La captura está pedida: se espera la imagen y se recorta a `rect`.
    Waiting {
        rect: egui::Rect,
        pixels_per_point: f32,
        receiver: Receiver<Arc<egui::ColorImage>>,
    },
}

impl Shot {
    pub(crate) fn is_idle(&self) -> bool {
        matches!(self, Shot::Idle)
    }

    /// ¿Hay que pintar este fotograma sin las ayudas de encima? Sí hasta que
    /// llega la imagen: egui toma la captura del fotograma siguiente al que
    /// la pide, y también ese debe ir limpio.
    pub(crate) fn hides_overlays(&self) -> bool {
        matches!(self, Shot::Hiding | Shot::Waiting { .. })
    }
}

/// Recorta `image` a `rect` (en puntos de egui) con `pixels_per_point`
/// píxeles por punto, limitado a la imagen. Un rectángulo vacío o fuera de
/// la imagen da una imagen vacía.
pub(crate) fn crop(
    image: &egui::ColorImage,
    rect: egui::Rect,
    pixels_per_point: f32,
) -> egui::ColorImage {
    let [width, height] = image.size;
    let to_pixel = |value: f32, limit: usize| -> usize {
        let scaled = if value.is_finite() {
            (value * pixels_per_point).round()
        } else {
            0.0
        };
        scaled.clamp(0.0, limit as f32) as usize
    };
    let (x0, x1) = (to_pixel(rect.min.x, width), to_pixel(rect.max.x, width));
    let (y0, y1) = (to_pixel(rect.min.y, height), to_pixel(rect.max.y, height));
    if x1 <= x0 || y1 <= y0 {
        return egui::ColorImage::new([0, 0], Vec::new());
    }
    let mut pixels = Vec::with_capacity((x1 - x0) * (y1 - y0));
    for y in y0..y1 {
        pixels.extend_from_slice(&image.pixels[y * width + x0..y * width + x1]);
    }
    egui::ColorImage::new([x1 - x0, y1 - y0], pixels)
}

/// Escribe `image` como PNG RGB de 8 bits en `path`.
pub(crate) fn write_png(path: &Path, image: &egui::ColorImage) -> Result<(), String> {
    let [width, height] = image.size;
    if width == 0 || height == 0 {
        return Err("la imagen está vacía".to_string());
    }
    let file = std::fs::File::create(path)
        .map_err(|error| format!("no se pudo crear {}: {error}", path.display()))?;
    let mut encoder = png::Encoder::new(
        std::io::BufWriter::new(file),
        u32::try_from(width).map_err(|error| error.to_string())?,
        u32::try_from(height).map_err(|error| error.to_string())?,
    );
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .map_err(|error| format!("no se pudo escribir el PNG: {error}"))?;
    let rgb: Vec<u8> = image
        .pixels
        .iter()
        .flat_map(|pixel| [pixel.r(), pixel.g(), pixel.b()])
        .collect();
    writer
        .write_image_data(&rgb)
        .map_err(|error| format!("no se pudo escribir el PNG: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 10 × 10 con el píxel (x, y) = 10·y + x en el canal rojo.
    fn numbered() -> egui::ColorImage {
        let pixels = (0..100)
            .map(|index| egui::Color32::from_rgb(index as u8, 0, 0))
            .collect();
        egui::ColorImage::new([10, 10], pixels)
    }

    fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> egui::Rect {
        egui::Rect::from_min_max(egui::pos2(x0, y0), egui::pos2(x1, y1))
    }

    #[test]
    fn crop_keeps_the_requested_pixels() {
        let cropped = crop(&numbered(), rect(2.0, 3.0, 6.0, 8.0), 1.0);
        assert_eq!(cropped.size, [4, 5]);
        // Esquinas: (2,3) = 32, (5,3) = 35, (2,7) = 72, (5,7) = 75.
        let at = |x: usize, y: usize| cropped.pixels[y * 4 + x].r();
        assert_eq!([at(0, 0), at(3, 0), at(0, 4), at(3, 4)], [32, 35, 72, 75]);
        // A 2 ppp el mismo rectángulo en puntos son el doble de píxeles… hasta
        // donde llega la imagen: (1,1.5)–(3,4) en puntos son (2,3)–(6,8).
        let doubled = crop(&numbered(), rect(1.0, 1.5, 3.0, 4.0), 2.0);
        assert_eq!(doubled.size, [4, 5]);
        assert_eq!(doubled.pixels[0].r(), 32);
    }

    #[test]
    fn crop_clamps_to_the_image() {
        let cropped = crop(&numbered(), rect(-5.0, -5.0, 50.0, 50.0), 1.0);
        assert_eq!(cropped.size, [10, 10]);
        let partial = crop(&numbered(), rect(8.0, 8.0, 50.0, 50.0), 1.0);
        assert_eq!(partial.size, [2, 2]);
        assert_eq!(partial.pixels[0].r(), 88);
    }

    #[test]
    fn crop_of_an_empty_rect_is_empty() {
        for empty in [
            rect(3.0, 3.0, 3.0, 8.0),
            rect(6.0, 3.0, 2.0, 8.0),
            rect(20.0, 20.0, 30.0, 30.0),
            rect(f32::NAN, 0.0, f32::NAN, 5.0),
        ] {
            let cropped = crop(&numbered(), empty, 1.0);
            assert_eq!(cropped.size, [0, 0], "{empty:?}");
            assert!(cropped.pixels.is_empty());
        }
    }

    #[test]
    fn png_round_trip() {
        let directory = std::env::temp_dir().join(format!("hmflow-png-{}", std::process::id()));
        std::fs::create_dir_all(&directory).expect("directorio temporal");
        let path = directory.join("visor-3d.png");
        let image = crop(&numbered(), rect(1.0, 2.0, 9.0, 7.0), 1.0);
        write_png(&path, &image).expect("se escribe");
        let decoder = png::Decoder::new(std::io::BufReader::new(
            std::fs::File::open(&path).expect("se abre"),
        ));
        let mut reader = decoder.read_info().expect("cabecera");
        let mut buffer = vec![0; reader.output_buffer_size().expect("tamaño")];
        let info = reader.next_frame(&mut buffer).expect("datos");
        assert_eq!([info.width as usize, info.height as usize], image.size);
        let expected: Vec<u8> = image
            .pixels
            .iter()
            .flat_map(|pixel| [pixel.r(), pixel.g(), pixel.b()])
            .collect();
        assert_eq!(&buffer[..info.buffer_size()], expected.as_slice());
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir(&directory);
    }

    #[test]
    fn an_empty_image_is_not_written() {
        let path = std::env::temp_dir().join("hmflow-empty.png");
        let empty = egui::ColorImage::new([0, 0], Vec::new());
        assert!(write_png(&path, &empty).is_err());
        assert!(!path.exists());
    }
}
