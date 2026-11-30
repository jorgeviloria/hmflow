#pragma once

#include "rust/cxx.h"

struct Section;
struct Blade;
struct Inspection;
struct FacePair;
struct BladeComparison;

Inspection write_impeller_step(
    const Section& hub, const Section& shroud, const Blade& blade,
    double r2_mm, rust::Str path);
Inspection inspect_impeller_step(rust::Str path);
Inspection inspect_impeller_step_adaptive(rust::Str path, double relative_tolerance);
BladeComparison compare_impeller_step(
    rust::Str path, rust::Slice<const FacePair> probes, rust::Slice<const FacePair> rims,
    uint32_t blade_count);
