#include "hm-cad-occt/src/bridge.rs.h"

#include <BRepAdaptor_Surface.hxx>
#include <BRepAlgoAPI_Common.hxx>
#include <BRepAlgoAPI_Cut.hxx>
#include <BRepAlgoAPI_Fuse.hxx>
#include <BRepAlgoAPI_Section.hxx>
#include <BRepBndLib.hxx>
#include <BRepBuilderAPI_MakeEdge.hxx>
#include <BRepBuilderAPI_MakeFace.hxx>
#include <BRepBuilderAPI_MakeSolid.hxx>
#include <BRepBuilderAPI_MakeWire.hxx>
#include <BRepBuilderAPI_Sewing.hxx>
#include <BRepBuilderAPI_Transform.hxx>
#include <BRepCheck_Analyzer.hxx>
#include <BRepClass3d_SolidClassifier.hxx>
#include <BRepFill.hxx>
#include <BRepExtrema_DistShapeShape.hxx>
#include <BRepGProp.hxx>
#include <BRepLib.hxx>
#include <BRepPrimAPI_MakeCylinder.hxx>
#include <BRepPrimAPI_MakeRevol.hxx>
#include <Bnd_Box.hxx>
#include <GProp_GProps.hxx>
#include <GeomAPI_Interpolate.hxx>
#include <TColStd_Array1OfInteger.hxx>
#include <TColStd_HArray1OfReal.hxx>
#include <GeomAdaptor_Curve.hxx>
#include <Geom_BSplineSurface.hxx>
#include <Geom_Circle.hxx>
#include <IntCurvesFace_ShapeIntersector.hxx>
#include <STEPControl_Reader.hxx>
#include <STEPControl_Writer.hxx>
#include <Standard_Failure.hxx>
#include <TColgp_Array2OfPnt.hxx>
#include <TColgp_HArray1OfPnt.hxx>
#include <TopExp_Explorer.hxx>
#include <TopoDS.hxx>
#include <gp_Ax1.hxx>
#include <gp_Ax2.hxx>
#include <gp_Cylinder.hxx>
#include <gp_Lin.hxx>
#include <gp_Pln.hxx>
#include <gp_Trsf.hxx>

#include <algorithm>
#include <GC_MakeArcOfCircle.hxx>
#include <cmath>
#include <iomanip>
#include <limits>
#include <sstream>
#include <stdexcept>
#include <string>
#include <vector>

namespace {
constexpr double sew_tolerance = 1e-5; // mm
const gp_Ax1 axis(gp_Pnt(0, 0, 0), gp_Dir(0, 0, 1));

gp_Pnt point(const Point2& p) { return gp_Pnt(p.r, 0, p.z); }
gp_Pnt point(const Point3& p) { return gp_Pnt(p.x, p.y, p.z); }

TopoDS_Edge curve(rust::Slice<const Point2> points)
{
    if (points.size() == 2) {
        return BRepBuilderAPI_MakeEdge(point(points[0]), point(points[1]));
    }
    Handle(TColgp_HArray1OfPnt) samples = new TColgp_HArray1OfPnt(1, points.size());
    for (size_t i = 0; i < points.size(); ++i) {
        samples->SetValue(i + 1, point(points[i]));
    }
    GeomAPI_Interpolate interpolate(samples, false, 1e-8);
    interpolate.Perform();
    if (!interpolate.IsDone()) {
        throw std::runtime_error("No se pudo interpolar el perfil meridional.");
    }
    return BRepBuilderAPI_MakeEdge(interpolate.Curve());
}

std::vector<TopoDS_Edge> profile_edges(
    rust::Slice<const Point2> points, rust::Slice<const CurveSpan> spans)
{
    if (spans.empty()) {
        return {curve(points)};
    }
    std::vector<TopoDS_Edge> edges;
    size_t start = 0;
    for (const auto& span : spans) {
        if (span.arc) {
            GC_MakeArcOfCircle arc(point(points[start]), point(span.midpoint), point(points[span.end]));
            if (!arc.IsDone()) {
                throw std::runtime_error("El arco del contorno meridional no es válido.");
            }
            edges.push_back(BRepBuilderAPI_MakeEdge(arc.Value()).Edge());
        } else {
            edges.push_back(curve({points.data() + start, span.end - start + 1}));
        }
        start = span.end;
    }
    return edges;
}

TopoDS_Shape revolved(const Section& section, const char* label, double r2, double stock_mm,
    bool extend_oblique = false)
{
    BRepBuilderAPI_MakeWire wire;
    for (const auto& edge : profile_edges(section.wall, section.wall_spans)) {
        wire.Add(edge);
    }
    auto finish = [&](rust::Slice<const Point2> points) {
        const auto& a = points[points.size() - 2];
        const auto& b = points[points.size() - 1];
        const double dr = b.r - a.r;
        const double slope = std::abs(dr) < 1e-8 ? 0.0 : std::clamp((b.z - a.z) / dr, -2.0, 2.0);
        return point(Point2{b.z + stock_mm * slope, b.r + stock_mm});
    };
    const auto inner_end = point(section.wall[section.wall.size() - 1]);
    const auto outer_end = point(section.outer[section.outer.size() - 1]);
    if (extend_oblique || (std::abs(inner_end.X() - r2) < 1e-6 && std::abs(outer_end.X() - r2) < 1e-6)) {
        auto a = finish(section.wall), b = finish(section.outer);
        wire.Add(BRepBuilderAPI_MakeEdge(inner_end, a));
        wire.Add(BRepBuilderAPI_MakeEdge(a, b));
        wire.Add(BRepBuilderAPI_MakeEdge(b, outer_end));
    } else {
        wire.Add(BRepBuilderAPI_MakeEdge(inner_end, outer_end));
    }
    auto outer = profile_edges(section.outer, section.outer_spans);
    for (auto edge = outer.rbegin(); edge != outer.rend(); ++edge) {
        edge->Reverse();
        wire.Add(*edge);
    }
    auto last = point(section.outer[0]);
    size_t start = 0;
    if (!section.inlet_spans.empty()) {
        std::vector<Point2> points{section.outer[0]};
        points.insert(points.end(), section.inlet.begin(), section.inlet.end());
        for (const auto& edge : profile_edges({points.data(), points.size()}, section.inlet_spans)) {
            wire.Add(edge);
        }
        for (const auto& span : section.inlet_spans) {
            start = span.end;
        }
        last = point(section.inlet[start - 1]);
    }
    for (size_t i = start; i < section.inlet.size(); ++i) {
        wire.Add(BRepBuilderAPI_MakeEdge(last, point(section.inlet[i])));
        last = point(section.inlet[i]);
    }
    wire.Add(BRepBuilderAPI_MakeEdge(last, point(section.wall[0])));
    if (!wire.IsDone()) {
        throw std::runtime_error(std::string("El contorno no cierra en ") + label + ".");
    }
    BRepBuilderAPI_MakeFace face(wire.Wire(), true);
    if (!face.IsDone() || !BRepCheck_Analyzer(face.Face()).IsValid()) {
        throw std::runtime_error(std::string("La sección se cruza en ") + label + ".");
    }
    BRepPrimAPI_MakeRevol revolve(face.Face(), axis);
    if (!revolve.IsDone() || !BRepCheck_Analyzer(revolve.Shape()).IsValid()) {
        throw std::runtime_error(std::string("No se pudo girar la sección de ") + label + ".");
    }
    auto solid = TopoDS::Solid(revolve.Shape());
    if (!BRepLib::OrientClosedSolid(solid)) {
        throw std::runtime_error(std::string("No se pudo orientar el sólido de ") + label + ".");
    }
    return solid;
}

// Las tapas regladas se hacen con las curvas de borde de las propias
// superficies, para que el cierre use exactamente las mismas aristas.
void cap_if_open(
    BRepBuilderAPI_Sewing& sewing, const Handle(Geom_Curve)& pressure,
    const Handle(Geom_Curve)& suction)
{
    double width = 0;
    for (int i = 0; i <= 16; ++i) {
        const double s = i / 16.0;
        auto p = pressure->Value(pressure->FirstParameter() * (1 - s) + pressure->LastParameter() * s);
        auto q = suction->Value(suction->FirstParameter() * (1 - s) + suction->LastParameter() * s);
        width = std::max(width, p.Distance(q));
    }
    if (width > sew_tolerance) {
        sewing.Add(BRepFill::Face(BRepBuilderAPI_MakeEdge(pressure), BRepBuilderAPI_MakeEdge(suction)));
    }
}

Handle(Geom_BSplineCurve) interpolate_curve(
    const std::vector<gp_Pnt>& samples, const std::vector<double>& params)
{
    const int count = static_cast<int>(samples.size());
    Handle(TColgp_HArray1OfPnt) points = new TColgp_HArray1OfPnt(1, count);
    Handle(TColStd_HArray1OfReal) parameters = new TColStd_HArray1OfReal(1, count);
    for (int i = 0; i < count; ++i) {
        points->SetValue(i + 1, samples[i]);
        parameters->SetValue(i + 1, params[i]);
    }
    GeomAPI_Interpolate interpolate(points, parameters, false, 1e-7);
    interpolate.Perform();
    if (!interpolate.IsDone()) {
        throw std::runtime_error("No se pudo interpolar el álabe.");
    }
    return interpolate.Curve();
}

std::vector<double> normalized_steps(const std::vector<double>& steps)
{
    std::vector<double> positions{0.0};
    for (const double step : steps) {
        if (!(step > 1e-10)) {
            throw std::runtime_error("Hay estaciones consecutivas coincidentes en el álabe.");
        }
        positions.push_back(positions.back() + step);
    }
    const double total = positions.back();
    for (double& position : positions) {
        position /= total;
    }
    return positions;
}

// La raíz original cruza el eje y la punta vuelve sobre sí misma. Esas dos
// filas solo sirven para atravesar la pared: se rehacen sin plegar el álabe.
std::vector<gp_Pnt> extended_face(rust::Slice<const Point3> face, int span)
{
    std::vector<gp_Pnt> points;
    points.reserve(face.size());
    for (size_t index = 0; index < face.size(); ++index) {
        points.push_back(point(face[index]));
    }
    const int stations = static_cast<int>(points.size()) / span;
    for (int station = 0; station < stations; ++station) {
        auto& root = points[station * span];
        const auto& hub = points[station * span + 1];
        const double hub_radius = std::hypot(hub.X(), hub.Y());
        const double root_radius = std::hypot(root.X(), root.Y());
        if (hub_radius > 1.0
            && (root.X() * hub.X() + root.Y() * hub.Y() <= 0.0 || root_radius < 1.0)) {
            const double scale = 1.0 / hub_radius;
            root = gp_Pnt(hub.X() * scale, hub.Y() * scale, root.Z());
        }
        const auto& shroud = points[station * span + span - 2];
        const double shroud_radius = std::hypot(shroud.X(), shroud.Y());
        if (shroud_radius > 1.0) {
            const double scale = (shroud_radius + 2.0) / shroud_radius;
            points[station * span + span - 1] =
                gp_Pnt(shroud.X() * scale, shroud.Y() * scale, shroud.Z());
        }
    }
    return points;
}

// Mismos parámetros de cuerda y de vano en las dos caras, como el prototipo
// de SolidCore. Así las tapas unen estaciones homólogas y la spline no se pliega.
Handle(Geom_BSplineSurface) shared_blade_surface(
    const std::vector<gp_Pnt>& face, int span, const std::vector<double>& chord,
    const std::vector<double>& span_params)
{
    const int stations = static_cast<int>(face.size()) / span;
    auto at = [&](int station, int row) { return face[station * span + row]; };
    std::vector<Handle(Geom_BSplineCurve)> columns;
    columns.reserve(span);
    for (int row = 0; row < span; ++row) {
        std::vector<gp_Pnt> column;
        column.reserve(stations);
        for (int station = 0; station < stations; ++station) {
            column.push_back(at(station, row));
        }
        columns.push_back(interpolate_curve(column, chord));
    }
    const int chord_poles = columns[0]->NbPoles();
    std::vector<Handle(Geom_BSplineCurve)> rows;
    rows.reserve(chord_poles);
    for (int pole = 1; pole <= chord_poles; ++pole) {
        std::vector<gp_Pnt> across;
        across.reserve(span);
        for (int row = 0; row < span; ++row) {
            across.push_back(columns[row]->Pole(pole));
        }
        rows.push_back(interpolate_curve(across, span_params));
    }
    const int span_poles = rows[0]->NbPoles();
    TColgp_Array2OfPnt poles(1, chord_poles, 1, span_poles);
    for (int u = 1; u <= chord_poles; ++u) {
        for (int v = 1; v <= span_poles; ++v) {
            poles.SetValue(u, v, rows[u - 1]->Pole(v));
        }
    }
    auto copy_knots = [](const Handle(Geom_BSplineCurve)& curve, TColStd_Array1OfReal& knots,
                         TColStd_Array1OfInteger& multiplicities) {
        curve->Knots(knots);
        curve->Multiplicities(multiplicities);
    };
    TColStd_Array1OfReal u_knots(1, columns[0]->NbKnots());
    TColStd_Array1OfInteger u_mults(1, columns[0]->NbKnots());
    TColStd_Array1OfReal v_knots(1, rows[0]->NbKnots());
    TColStd_Array1OfInteger v_mults(1, rows[0]->NbKnots());
    copy_knots(columns[0], u_knots, u_mults);
    copy_knots(rows[0], v_knots, v_mults);
    return new Geom_BSplineSurface(
        poles, u_knots, v_knots, u_mults, v_mults, columns[0]->Degree(), rows[0]->Degree());
}

std::vector<double> shared_parameters(
    const std::vector<gp_Pnt>& pressure, const std::vector<gp_Pnt>& suction, int span,
    bool along_span)
{
    const int stations = static_cast<int>(pressure.size()) / span;
    const std::vector<gp_Pnt>* faces[] = {&pressure, &suction};
    std::vector<double> steps;
    if (along_span) {
        steps.resize(span - 1);
        for (int row = 1; row < span; ++row) {
            for (int station = 0; station < stations; ++station) {
                for (const auto* face : faces) {
                    steps[row - 1] += (*face)[station * span + row - 1].Distance(
                        (*face)[station * span + row]);
                }
            }
        }
    } else {
        steps.resize(stations - 1);
        for (int station = 1; station < stations; ++station) {
            for (int row = 0; row < span; ++row) {
                for (const auto* face : faces) {
                    steps[station - 1] += (*face)[(station - 1) * span + row].Distance(
                        (*face)[station * span + row]);
                }
            }
        }
    }
    return normalized_steps(steps);
}

TopoDS_Shape blade_solid(const Blade& blade)
{
    const int span = static_cast<int>(blade.span);
    const auto pressure_points = extended_face(blade.pressure, span);
    const auto suction_points = extended_face(blade.suction, span);
    const auto chord = shared_parameters(pressure_points, suction_points, span, false);
    const auto span_params = shared_parameters(pressure_points, suction_points, span, true);
    auto pressure = shared_blade_surface(pressure_points, span, chord, span_params);
    auto suction = shared_blade_surface(suction_points, span, chord, span_params);
    double pu0, pu1, pv0, pv1, su0, su1, sv0, sv1;
    pressure->Bounds(pu0, pu1, pv0, pv1);
    suction->Bounds(su0, su1, sv0, sv1);
    BRepBuilderAPI_Sewing sewing(sew_tolerance);
    sewing.Add(BRepBuilderAPI_MakeFace(pressure, sew_tolerance));
    sewing.Add(BRepBuilderAPI_MakeFace(suction, sew_tolerance));
    cap_if_open(sewing, pressure->UIso(pu0), suction->UIso(su0));
    cap_if_open(sewing, pressure->UIso(pu1), suction->UIso(su1));
    cap_if_open(sewing, pressure->VIso(pv0), suction->VIso(sv0));
    cap_if_open(sewing, pressure->VIso(pv1), suction->VIso(sv1));
    sewing.Perform();
    if (sewing.NbFreeEdges() != 0 || sewing.SewedShape().ShapeType() != TopAbs_SHELL) {
        throw std::runtime_error("Las superficies del álabe no cierran.");
    }
    auto solid = BRepBuilderAPI_MakeSolid(TopoDS::Shell(sewing.SewedShape())).Solid();
    if (!BRepLib::OrientClosedSolid(solid) || !BRepCheck_Analyzer(solid).IsValid()) {
        throw std::runtime_error("El sólido del álabe no es válido.");
    }
    return solid;
}

// El booleano a veces deja un álabe tocando el cubo sin coserlo al resto.
TopoDS_Shape unite_touching(const TopoDS_Shape& shape)
{
    TopTools_ListOfShape pieces;
    for (TopExp_Explorer explorer(shape, TopAbs_SOLID); explorer.More(); explorer.Next()) {
        pieces.Append(explorer.Current());
    }
    if (pieces.Extent() <= 1) {
        return shape;
    }
    TopTools_ListOfShape arguments;
    TopTools_ListOfShape tools;
    bool first = true;
    for (TopTools_ListIteratorOfListOfShape it(pieces); it.More(); it.Next()) {
        (first ? arguments : tools).Append(it.Value());
        first = false;
    }
    BRepAlgoAPI_Fuse fuse;
    fuse.SetArguments(arguments);
    fuse.SetTools(tools);
    fuse.SetNonDestructive(true);
    fuse.SetFuzzyValue(1e-4);
    fuse.Build();
    if (fuse.HasErrors() || fuse.Shape().IsNull()) {
        return shape;
    }
    return fuse.Shape();
}

TopoDS_Shape unique_solid(const TopoDS_Shape& shape, const char* operation)
{
    TopExp_Explorer solids(shape, TopAbs_SOLID);
    if (!solids.More()) {
        throw std::runtime_error(std::string(operation) + " no produjo un sólido.");
    }
    const auto solid = solids.Current();
    int count = 0;
    for (; solids.More(); solids.Next()) {
        ++count;
    }
    if (count != 1) {
        std::ostringstream text;
        text << std::setprecision(8) << operation << " dejó " << count << " sólidos.";
        for (TopExp_Explorer again(shape, TopAbs_SOLID); again.More(); again.Next()) {
            GProp_GProps properties;
            BRepGProp::VolumeProperties(again.Current(), properties);
            text << " V=" << properties.Mass();
        }
        text << " El impulsor debe quedar como una sola pieza.";
        throw std::runtime_error(text.str());
    }
    if (!BRepCheck_Analyzer(solid).IsValid()) {
        throw std::runtime_error(std::string(operation) + " produjo una geometría inválida.");
    }
    return solid;
}

Inspection measure(const TopoDS_Shape& solid, double relative_volume_tolerance = 0.0)
{
    GProp_GProps properties;
    if (relative_volume_tolerance > 0.0) {
        BRepGProp::VolumeProperties(solid, properties, relative_volume_tolerance);
    } else {
        BRepGProp::VolumeProperties(solid, properties);
    }
    if (!(properties.Mass() > 0)) {
        throw std::runtime_error("El impulsor no tiene volumen positivo.");
    }
    Bnd_Box bounds;
    BRepBndLib::AddOptimal(solid, bounds, false, false);
    double x0, y0, z0, x1, y1, z1;
    bounds.Get(x0, y0, z0, x1, y1, z1);
    double bore = std::numeric_limits<double>::infinity();
    for (TopExp_Explorer faces(solid, TopAbs_FACE); faces.More(); faces.Next()) {
        BRepAdaptor_Surface surface(TopoDS::Face(faces.Current()));
        if (surface.GetType() == GeomAbs_Cylinder) {
            auto cylinder = surface.Cylinder();
            auto a = cylinder.Axis();
            if (a.Direction().IsParallel(axis.Direction(), 1e-6)
                && std::hypot(a.Location().X(), a.Location().Y()) < 1e-5) {
                bore = std::min(bore, cylinder.Radius() * 2.0);
            }
        }
    }
    if (!std::isfinite(bore)) {
        throw std::runtime_error("No se encontró el agujero cilíndrico para el eje.");
    }
    return { std::max(x1 - x0, y1 - y0), bore, properties.Mass() };
}

TopoDS_Shape read_impeller(rust::Str path)
{
    STEPControl_Reader reader;
    if (reader.ReadFile(std::string(path).c_str()) != IFSelect_RetDone || reader.TransferRoots() == 0) {
        throw std::runtime_error("No se pudo leer el sólido STEP.");
    }
    return unique_solid(reader.OneShape(), "La lectura del STEP");
}

FaceOffsets compare_faces(IntCurvesFace_ShapeIntersector& section, const FacePair& pair)
{
    const auto pressure = point(pair.pressure);
    const auto suction = point(pair.suction);
    const double thickness = pressure.Distance(suction);
    constexpr double margin_mm = 1.0;
    section.Perform(gp_Lin(pressure, gp_Dir(gp_Vec(pressure, suction))),
        -margin_mm, thickness + margin_mm);
    double dp = std::numeric_limits<double>::infinity();
    double ds = dp;
    for (int i = 1; i <= section.NbPnt(); ++i) {
        if (BRepAdaptor_Surface(section.Face(i)).GetType() != GeomAbs_BSplineSurface) {
            continue;
        }
        const double distance = section.WParameter(i);
        if (std::abs(distance) < std::abs(dp)) {
            dp = distance;
        }
        if (std::abs(distance - thickness) < std::abs(ds)) {
            ds = distance - thickness;
        }
    }
    if (!std::isfinite(dp) || !std::isfinite(ds) || thickness + ds - dp <= 1e-7) {
        throw std::runtime_error("La sonda de espesor no cruzó las dos caras del álabe STEP.");
    }
    return {dp, ds};
}

PassageSection compare_passages(
    const TopoDS_Shape& solid, IntCurvesFace_ShapeIntersector& section,
    const FacePair& rim, double radius, uint32_t count)
{
    const double tau = 2.0 * std::acos(-1.0);
    const double pitch = tau / count;
    const double z = rim.pressure.z;
    const gp_Ax2 center(gp_Pnt(0, 0, z), axis.Direction());
    Handle(GeomAdaptor_Curve) circle = new GeomAdaptor_Curve(new Geom_Circle(center, radius));
    section.Perform(circle, 0, tau);
    if (!section.IsDone() || section.NbPnt() < 2) {
        throw std::runtime_error("El círculo de comprobación no cruzó el metal STEP.");
    }
    auto nearest = [&](const Point3& reference) {
        int best = 1;
        for (int i = 2; i <= section.NbPnt(); ++i) {
            if (section.Pnt(i).SquareDistance(point(reference))
                < section.Pnt(best).SquareDistance(point(reference))) {
                best = i;
            }
        }
        return best;
    };
    int p = nearest(rim.pressure), s = nearest(rim.suction);
    if (p == s) {
        throw std::runtime_error("Las sondas de garganta coinciden en una sola cara STEP.");
    }
    const double a = section.WParameter(p);
    const double b = a + std::remainder(section.WParameter(s) - a, tau);
    const auto exit = BRepBuilderAPI_MakeEdge(circle->Circle(), std::min(a, b), std::max(a, b)).Edge();
    BRepAlgoAPI_Section slice(section.Face(p), gp_Pln(center.Location(), center.Direction()));
    if (!slice.IsDone() || slice.Shape().IsNull()) {
        throw std::runtime_error("No se pudo seccionar la cara de presión STEP.");
    }
    gp_Trsf turn;
    turn.SetRotation(axis, pitch);
    const auto neighbour = BRepBuilderAPI_Transform(slice.Shape(), turn, false).Shape();
    BRepExtrema_DistShapeShape distance(exit, neighbour);
    if (!distance.IsDone() || distance.NbSolution() == 0) {
        throw std::runtime_error("No se pudo medir la garganta STEP.");
    }

    std::vector<double> angles;
    for (int i = 1; i <= section.NbPnt(); ++i) {
        double angle = section.WParameter(i);
        angles.push_back(angle >= tau - 1e-7 ? 0.0 : angle);
    }
    std::sort(angles.begin(), angles.end());
    angles.erase(std::unique(angles.begin(), angles.end(), [](double a, double b) {
        return std::abs(a - b) < 1e-7;
    }), angles.end());
    if (angles.size() != 2 * count) {
        throw std::runtime_error("El corte STEP presenta " + std::to_string(angles.size())
            + " cruces de metal, se esperaban " + std::to_string(2 * count) + ".");
    }
    BRepClass3d_SolidClassifier classifier(solid);
    uint32_t free = 0;
    double pitch_error = 0;
    for (size_t i = 0; i < angles.size(); ++i) {
        const double next = angles[(i + 1) % angles.size()] + (i + 1 >= angles.size() ? tau : 0);
        const double repeat = angles[(i + 2) % angles.size()] + (i + 2 >= angles.size() ? tau : 0);
        classifier.Perform(circle->Value(0.5 * (angles[i] + next)), 1e-6);
        if (classifier.State() == TopAbs_OUT) {
            ++free;
        } else if (classifier.State() != TopAbs_IN) {
            throw std::runtime_error("El punto de control de un paso coincide con el borde STEP.");
        }
        pitch_error = std::max(pitch_error, radius * std::abs(repeat - angles[i] - pitch));
    }
    return {distance.Value(), free, pitch_error};
}

} // namespace

Inspection write_impeller_step(
    const Section& hub, const Section& shroud, const Blade& blade,
    double r2_mm, rust::Str path)
try {
    std::vector<Point2> inlet(hub.inlet.begin(), hub.inlet.end());
    inlet.push_back(hub.wall[0]);
    inlet.push_back(shroud.wall[0]);
    const Section blank_profile{
        shroud.outer, hub.outer, {inlet.data(), inlet.size()},
        shroud.outer_spans, hub.outer_spans, hub.inlet_spans};
    auto blank = revolved(blank_profile, "la envolvente", r2_mm, 0.6);

    const double eye = std::min(shroud.outer[0].z, shroud.wall[0].z) - 0.6;
    const Point2 opening[] = {{eye, hub.wall[0].r}, {eye, shroud.wall[0].r}};
    const Section channel_profile{shroud.wall, hub.wall, {opening, 2}, {}, {}, {}};
    const bool oblique =
        std::abs(hub.wall[hub.wall.size() - 1].r - shroud.wall[shroud.wall.size() - 1].r) > 1e-6;
    // El útil del canal termina fuera de la envolvente que define el labio oblicuo.
    // Partir las caras periódicas, o acotarlas con OBB, hace que el booleano
    // descarte el álabe semiaxial. La tolerancia absorbe el roce de la raíz.
    auto channel = revolved(channel_profile, "el canal", r2_mm, 0.9, oblique);

    TopTools_ListOfShape tools;
    auto first_blade = blade_solid(blade);
    tools.Append(first_blade);
    for (uint32_t i = 1; i < blade.count; ++i) {
        gp_Trsf turn;
        turn.SetRotation(axis, 2.0 * std::acos(-1.0) * i / blade.count);
        tools.Append(BRepBuilderAPI_Transform(first_blade, turn, false).Shape());
    }
    // El canal abierto es el volumen hidráulico del que se retiran los
    // álabes. Restarlo de la envolvente deja las raíces dentro del material.
    const auto carve = [&](const TopoDS_Shape& input, const TopTools_ListOfShape& blades) {
        TopTools_ListOfShape arguments;
        arguments.Append(input);
        BRepAlgoAPI_Cut cut;
        cut.SetArguments(arguments);
        cut.SetTools(blades);
        cut.SetNonDestructive(true);
        cut.SetFuzzyValue(1e-4);
        cut.Build();
        if (cut.HasErrors() || cut.Shape().IsNull()) {
            throw std::runtime_error("No se pudieron separar los pasos entre álabes.");
        }
        return cut.Shape();
    };
    auto open_channel = channel;
    if (oblique) {
        // Los útiles semiaxiales pueden cruzarse fuera del canal, en el sobremetal del cubo.
        for (const auto& tool : tools) {
            TopTools_ListOfShape one;
            one.Append(tool);
            open_channel = carve(open_channel, one);
        }
    } else {
        open_channel = carve(channel, tools);
    }
    BRepAlgoAPI_Cut join(blank, open_channel);
    if (join.HasErrors()) {
        throw std::runtime_error("No se pudo obtener material a partir del canal abierto.");
    }
    auto joined = unique_solid(unite_touching(join.Shape()), "La operación de material");
    Bnd_Box bounds;
    BRepBndLib::Add(joined, bounds);
    const double low = bounds.CornerMin().Z() - 1.0;
    const double height = bounds.CornerMax().Z() - low + 1.0;
    auto cylinder = BRepPrimAPI_MakeCylinder(gp_Ax2(gp_Pnt(0, 0, low), axis.Direction()), r2_mm, height);
    BRepAlgoAPI_Common cut(joined, cylinder.Shape());
    if (cut.HasErrors()) {
        throw std::runtime_error("OpenCASCADE no pudo mecanizar el diámetro exterior.");
    }
    auto solid = unique_solid(cut.Shape(), "El corte a D₂");
    auto dimensions = measure(solid);
    if (std::abs(dimensions.diameter_mm - 2.0 * r2_mm) > 0.01) {
        throw std::runtime_error("El diámetro exterior del sólido no coincide con D₂.");
    }
    if (hub.inlet.empty()
        || std::abs(dimensions.bore_diameter_mm - 2.0 * hub.inlet[hub.inlet.size() - 1].r) > 0.01) {
        throw std::runtime_error("El diámetro del agujero no coincide con el montaje del eje.");
    }
    STEPControl_Writer writer;
    if (writer.Transfer(solid, STEPControl_ManifoldSolidBrep) != IFSelect_RetDone
        || writer.Write(std::string(path).c_str()) != IFSelect_RetDone) {
        throw std::runtime_error("No se pudo escribir el archivo STEP.");
    }
    return dimensions;
} catch (const Standard_Failure& e) {
    throw std::runtime_error(e.GetMessageString() ? e.GetMessageString() : "Fallo del kernel CAD.");
}

Inspection inspect_impeller_step(rust::Str path)
try {
    return measure(read_impeller(path));
} catch (const Standard_Failure& e) {
    throw std::runtime_error(e.GetMessageString() ? e.GetMessageString() : "Fallo del kernel CAD.");
}

Inspection inspect_impeller_step_adaptive(rust::Str path, double relative_tolerance)
try {
    return measure(read_impeller(path), relative_tolerance);
} catch (const Standard_Failure& e) {
    throw std::runtime_error(e.GetMessageString() ? e.GetMessageString() : "Fallo del kernel CAD.");
}

BladeComparison compare_impeller_step(
    rust::Str path, rust::Slice<const FacePair> probes, rust::Slice<const FacePair> rims,
    uint32_t blade_count)
try {
    const auto solid = read_impeller(path);
    IntCurvesFace_ShapeIntersector intersector;
    intersector.Load(solid, 1e-7);
    BladeComparison result;
    for (size_t i = 0; i < probes.size(); ++i) {
        try {
            result.offsets.push_back(compare_faces(intersector, probes[i]));
        } catch (const std::exception& e) {
            throw std::runtime_error("Sonda " + std::to_string(i) + ": " + e.what());
        }
    }
    for (const auto& rim : rims) {
        const double radius = std::hypot(rim.pressure.x, rim.pressure.y);
        result.sections.push_back(compare_passages(solid, intersector, rim, radius, blade_count));
    }
    return result;
} catch (const Standard_Failure& e) {
    throw std::runtime_error(e.GetMessageString() ? e.GetMessageString() : "Fallo del kernel CAD.");
}
