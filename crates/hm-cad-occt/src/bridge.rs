//! Puente cxx con el cilindro de prueba. Las excepciones de OCCT salen como `Err`.

#![allow(unsafe_code)]

#[cxx::bridge]
pub(crate) mod ffi {
    struct Point2 {
        z: f64,
        r: f64,
    }

    struct Point3 {
        x: f64,
        y: f64,
        z: f64,
    }

    struct CurveSpan {
        end: usize,
        arc: bool,
        midpoint: Point2,
    }

    struct Section<'a> {
        wall: &'a [Point2],
        outer: &'a [Point2],
        inlet: &'a [Point2],
        wall_spans: &'a [CurveSpan],
        outer_spans: &'a [CurveSpan],
        inlet_spans: &'a [CurveSpan],
    }

    struct Blade<'a> {
        pressure: &'a [Point3],
        suction: &'a [Point3],
        span: usize,
        count: u32,
    }

    struct Inspection {
        diameter_mm: f64,
        bore_diameter_mm: f64,
        volume_mm3: f64,
    }

    struct FacePair {
        pressure: Point3,
        suction: Point3,
    }

    struct FaceOffsets {
        pressure_mm: f64,
        suction_mm: f64,
    }

    struct PassageSection {
        gap_mm: f64,
        free_passages: u32,
        pitch_error_mm: f64,
    }

    struct BladeComparison {
        offsets: Vec<FaceOffsets>,
        sections: Vec<PassageSection>,
    }

    unsafe extern "C++" {
        include!("hm-cad-occt/cpp/cylinder.hxx");
        include!("hm-cad-occt/cpp/impeller.hxx");

        fn cylinder_volume_m3(radius_m: f64, height_m: f64) -> Result<f64>;

        fn write_cylinder_stl(
            radius_m: f64,
            height_m: f64,
            deflection_m: f64,
            path: &str,
        ) -> Result<u64>;
        fn write_impeller_step(
            hub: &Section,
            shroud: &Section,
            blade: &Blade,
            r2_mm: f64,
            path: &str,
        ) -> Result<Inspection>;
        fn inspect_impeller_step(path: &str) -> Result<Inspection>;
        fn inspect_impeller_step_adaptive(
            path: &str,
            relative_tolerance: f64,
        ) -> Result<Inspection>;
        fn compare_impeller_step(
            path: &str,
            probes: &[FacePair],
            rims: &[FacePair],
            blade_count: u32,
        ) -> Result<BladeComparison>;
    }
}
