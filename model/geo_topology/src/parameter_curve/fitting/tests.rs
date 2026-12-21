use super::*;
use crate::{Point3D, TopoCylindricalSurface3D, TopoEllipse3D, TopoNurbsCurve3D, Vector3D};
use geo_contracts::{
    Circle3DConstructor, CylindricalSurface3DConstructor, Ellipse3DConstructor,
    NurbsCurve2DProperties, NurbsCurve3DConstructor, NurbsSurface3DConstructor,
};
use geo_core::Direction3D;
use std::f64::consts::{PI, TAU};

/// 当てはめたパラメータ曲線を、区間を細かく分けた点（小区間の中で測った点と別の点を含む）で曲面の上で評価し、
/// 母曲線の点とのずれが `tolerance` の中にあることを確かめる
fn assert_fitted_within(
    surface: &SurfaceRef<f64>,
    curve: &CurveRef<f64>,
    range: (f64, f64),
    tolerance: f64,
) -> ParameterCurve<f64> {
    let (fitted, deviation) =
        fit(surface, curve, range, tolerance).expect("the curve should be fitted");
    assert!(
        deviation <= tolerance,
        "deviation {deviation} > {tolerance}"
    );
    let samples = 997;
    for index in 0..=samples {
        let t = range.0 + (range.1 - range.0) * (index as f64 / samples as f64);
        let uv = fitted.point_at(t).expect("t is in the domain");
        let on_surface = surface
            .point_at_uv(uv.x(), uv.y())
            .expect("uv is on the surface");
        let distance = on_surface.distance_to(curve.point_at_parameter(t));
        assert!(distance <= tolerance, "t = {t}: {distance} > {tolerance}");
    }
    // 当てはめた曲線と、`new` の作る曲線は、同じ区間を持つ
    assert!(ParameterCurve::new(surface, curve, range, tolerance).is_some());
    fitted
}

fn direction(x: f64, y: f64, z: f64) -> Direction3D<f64> {
    Direction3D::from_vector(Vector3D::new(x, y, z)).unwrap()
}

/// 半径 2 の円柱を、軸に 45 度傾いた平面で切った楕円
fn cylinder_and_ellipse() -> (SurfaceRef<f64>, CurveRef<f64>) {
    let cylinder = SurfaceRef::Cylinder(
        TopoCylindricalSurface3D::new_standard(Point3D::new(0.0, 0.0, 0.0), 2.0).unwrap(),
    );
    let ellipse = TopoEllipse3D::new(
        Point3D::new(0.0, 0.0, 1.0),
        2.0 * 2.0_f64.sqrt(),
        2.0,
        direction(1.0, 0.0, -1.0),
        direction(1.0, 0.0, 1.0),
    )
    .unwrap();
    (cylinder, CurveRef::Ellipse(ellipse))
}

#[test]
fn an_ellipse_on_a_cylinder_is_fitted_within_the_tolerance() {
    let (cylinder, ellipse) = cylinder_and_ellipse();
    // 正確な形にならない組
    assert!(ParameterCurve::exact(&cylinder, &ellipse, (0.0, PI), 1.0e-3).is_none());
    for tolerance in [1.0e-3, 1.0e-6] {
        assert_fitted_within(&cylinder, &ellipse, (0.3, 2.5), tolerance);
        // 1 周: u は周期で折り返さず、2π 進む
        let fitted = assert_fitted_within(&cylinder, &ellipse, (0.0, TAU), tolerance);
        let (start, end) = (fitted.point_at(0.0).unwrap(), fitted.point_at(TAU).unwrap());
        assert!(((end.x() - start.x()).abs() - TAU).abs() < 1.0e-9);
    }
}

#[test]
fn a_finer_tolerance_needs_more_control_points() {
    let (cylinder, ellipse) = cylinder_and_ellipse();
    let count = |tolerance: f64| match fit(&cylinder, &ellipse, (0.0, TAU), tolerance) {
        Some((ParameterCurve::Nurbs(curve), _)) => curve.control_point_count(),
        _ => panic!("a fitted NURBS curve"),
    };
    assert!(count(1.0e-6) > count(1.0e-3));
}

#[test]
fn the_deviation_includes_the_fitting() {
    let (cylinder, ellipse) = cylinder_and_ellipse();
    // 正確な形にならない組のずれは、当てはめたずれ（許容誤差の中）
    let (_, deviation) =
        ParameterCurve::with_deviation(&cylinder, &ellipse, (0.0, PI), 1.0e-4).unwrap();
    assert!(deviation <= 1.0e-4, "{deviation}");
    // 正確な形になる組のずれは、正確な形のずれ
    let circle = CurveRef::Circle(
        crate::TopoCircle3D::new_xy_plane(Point3D::new(0.0, 0.0, 1.0), 2.0).unwrap(),
    );
    let (_, deviation) =
        ParameterCurve::with_deviation(&cylinder, &circle, (0.0, PI), 1.0e-4).unwrap();
    assert!(deviation < 1.0e-12, "{deviation}");
}

/// 平面の上の、(u, v) の付け方が一様でない 3 次の NURBS 曲面（xy 平面の [0, 4] × [0, 4]。u・v の
/// どちらも、x・y がパラメータの 3 次式になる）
fn uneven_planar_surface() -> TopoNurbsSurface3D<f64> {
    let positions = [0.0, 0.2, 1.5, 4.0];
    let control_points: Vec<Vec<Point3D<f64>>> = positions
        .iter()
        .map(|&x| positions.iter().map(|&y| Point3D::new(x, y, 0.0)).collect())
        .collect();
    <TopoNurbsSurface3D<f64> as NurbsSurface3DConstructor<f64>>::new(
        3,
        3,
        vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
        vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
        &control_points,
        None,
    )
    .unwrap()
}

#[test]
fn a_circle_on_an_unevenly_parameterized_nurbs_surface_is_fitted() {
    let surface = SurfaceRef::Nurbs(uneven_planar_surface());
    let circle = CurveRef::Circle(
        crate::TopoCircle3D::new_xy_plane(Point3D::new(2.0, 2.0, 0.0), 1.5).unwrap(),
    );
    for tolerance in [1.0e-3, 1.0e-6] {
        assert_fitted_within(&surface, &circle, (0.0, TAU), tolerance);
        assert_fitted_within(&surface, &circle, (1.0, 2.0), tolerance);
    }
}

/// u の方向に曲がった柱の NURBS 曲面（xy の 3 次の Bezier を z の方向に 0〜1 押し出した形）と、その上の
/// 3 次の曲線（(u, v) = (t, t²)）
fn bent_surface_and_curve() -> (SurfaceRef<f64>, CurveRef<f64>) {
    let profile = [
        Point3D::new(0.0, 0.0, 0.0),
        Point3D::new(1.0, 2.0, 0.0),
        Point3D::new(3.0, -1.0, 0.0),
        Point3D::new(4.0, 1.0, 0.0),
    ];
    let control_points: Vec<Vec<Point3D<f64>>> = profile
        .iter()
        .map(|point| vec![*point, Point3D::new(point.x(), point.y(), 1.0)])
        .collect();
    let surface = <TopoNurbsSurface3D<f64> as NurbsSurface3DConstructor<f64>>::new(
        3,
        1,
        vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
        vec![0.0, 0.0, 1.0, 1.0],
        &control_points,
        None,
    )
    .unwrap();
    // t² の 3 次の Bezier の制御点は 0, 0, 1/3, 1
    let heights = [0.0, 0.0, 1.0 / 3.0, 1.0];
    let curve_points: Vec<Point3D<f64>> = profile
        .iter()
        .zip(heights)
        .map(|(point, z)| Point3D::new(point.x(), point.y(), z))
        .collect();
    let curve = <TopoNurbsCurve3D<f64> as NurbsCurve3DConstructor<f64>>::new(
        3,
        vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
        &curve_points,
        None,
    )
    .unwrap();
    (SurfaceRef::Nurbs(surface), CurveRef::Nurbs(curve))
}

#[test]
fn a_curve_on_a_bent_nurbs_surface_is_fitted() {
    let (surface, curve) = bent_surface_and_curve();
    let fitted = assert_fitted_within(&surface, &curve, (0.0, 1.0), 1.0e-6);
    // (u, v) は (t, t²)
    for t in [0.0, 0.25, 0.6, 1.0] {
        let uv = fitted.point_at(t).unwrap();
        assert!((uv.x() - t).abs() < 1.0e-5, "t = {t}: {uv:?}");
        assert!((uv.y() - t * t).abs() < 1.0e-5, "t = {t}: {uv:?}");
    }
}

#[test]
fn a_nurbs_curve_is_broken_at_its_knots() {
    // ノットで折れる 1 次の NURBS 曲線（平面の上の折れ線）
    let surface = SurfaceRef::Nurbs(uneven_planar_surface());
    let polyline = <TopoNurbsCurve3D<f64> as NurbsCurve3DConstructor<f64>>::new(
        1,
        vec![0.0, 0.0, 0.3, 0.7, 1.0, 1.0],
        &[
            Point3D::new(0.5, 0.5, 0.0),
            Point3D::new(3.5, 1.0, 0.0),
            Point3D::new(1.0, 3.5, 0.0),
            Point3D::new(3.0, 3.0, 0.0),
        ],
        None,
    )
    .unwrap();
    let curve = CurveRef::Nurbs(polyline);
    assert_eq!(
        initial_breaks(&curve, (0.0, 1.0)),
        vec![
            0.0, 0.125, 0.25, 0.3, 0.375, 0.5, 0.625, 0.7, 0.75, 0.875, 1.0
        ]
    );
    assert_fitted_within(&surface, &curve, (0.0, 1.0), 1.0e-6);
}

#[test]
fn a_curve_off_the_surface_is_fitted_with_its_deviation() {
    // 平面から 0.01 だけ離れた円は、ずれ 0.01 の当てはめになる（許容誤差を超える）
    let surface = SurfaceRef::Nurbs(uneven_planar_surface());
    let circle = CurveRef::Circle(
        crate::TopoCircle3D::new_xy_plane(Point3D::new(2.0, 2.0, 0.01), 1.5).unwrap(),
    );
    let (_, deviation) = fit(&surface, &circle, (0.0, TAU), 1.0e-6).unwrap();
    assert!((deviation - 0.01).abs() < 1.0e-6, "{deviation}");
    assert!(ParameterCurve::new(&surface, &circle, (0.0, TAU), 1.0e-6).is_none());
    assert!(ParameterCurve::new(&surface, &circle, (0.0, TAU), deviation * 1.5).is_some());
}

#[test]
fn a_curve_slightly_off_the_surface_is_fitted_within_the_tolerance() {
    // 平面から許容誤差より小さい 6e-7 だけ離れた円は、写した点のずれが許容誤差に収まるので、中の点のずれも許容誤差
    // まで分ける（写した点のずれを足した値までは許さない）
    let surface = SurfaceRef::Nurbs(uneven_planar_surface());
    let circle = CurveRef::Circle(
        crate::TopoCircle3D::new_xy_plane(Point3D::new(2.0, 2.0, 6.0e-7), 1.5).unwrap(),
    );
    let tolerance = 1.0e-6;
    let (_, deviation) = fit(&surface, &circle, (0.0, TAU), tolerance).unwrap();
    assert!(deviation <= tolerance, "{deviation}");
    assert!(ParameterCurve::new(&surface, &circle, (0.0, TAU), tolerance).is_some());
}

#[test]
fn a_curve_near_the_border_stays_in_the_domain() {
    // 定義域の端（x = 0）に 1e-4 まで近づいて戻る曲線（2 次の NURBS 曲線）
    let surface = SurfaceRef::Nurbs(uneven_planar_surface());
    let curve = <TopoNurbsCurve3D<f64> as NurbsCurve3DConstructor<f64>>::new(
        2,
        vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
        &[
            Point3D::new(1.0, 0.5, 0.0),
            Point3D::new(-0.9998, 2.0, 0.0),
            Point3D::new(1.0, 3.5, 0.0),
        ],
        None,
    )
    .unwrap();
    let fitted = assert_fitted_within(&surface, &CurveRef::Nurbs(curve), (0.0, 1.0), 1.0e-6);
    let ParameterCurve::Nurbs(fitted) = fitted else {
        panic!("a fitted NURBS curve");
    };
    for index in 0..fitted.control_point_count() {
        let point = fitted.control_point(index).unwrap();
        assert!(point.x() >= 0.0 && point.y() >= 0.0, "{point:?}");
    }
}

#[test]
fn a_nurbs_extrusion_fits_its_boundary_with_unbounded_v() {
    let profile = TopoNurbsCurve3D::new(
        1,
        vec![2.0, 2.0, 5.0, 5.0],
        &[Point3D::new(0.0, 0.0, 0.0), Point3D::new(3.0, 0.0, 0.0)],
        None,
    )
    .unwrap();
    let surface = SurfaceRef::Extrusion(
        geo_shapes::ExtrusionSurface3D::new(CurveRef::Nurbs(profile), Vector3D::new(1.0, 0.0, 2.0))
            .unwrap(),
    );
    // u = 5 の境界に沿い、v は負から正へ進む。Y のずれがあると面上にはない。
    let edge_at_y = |y| {
        CurveRef::Nurbs(
            TopoNurbsCurve3D::new(
                1,
                vec![0.0, 0.0, 1.0, 1.0],
                &[Point3D::new(0.0, y, -6.0), Point3D::new(7.0, y, 8.0)],
                None,
            )
            .unwrap(),
        )
    };
    let range = (0.0, 1.0);
    let tolerance = 1.0e-8;
    let fitted = assert_fitted_within(&surface, &edge_at_y(0.0), range, tolerance);
    for (t, v) in [(0.0, -3.0), (0.5, 0.5), (1.0, 4.0)] {
        let uv = fitted.point_at(t).unwrap();
        assert!((uv.x() - 5.0).abs() < tolerance);
        assert!((uv.y() - v).abs() < tolerance);
    }
    let off_surface = edge_at_y(0.25);
    let (_, deviation) =
        ParameterCurve::with_deviation(&surface, &off_surface, range, tolerance).unwrap();
    assert!((deviation - 0.25).abs() < tolerance);
    assert!(ParameterCurve::new(&surface, &off_surface, range, tolerance).is_none());
}

/// 円錐の一部を表す 3 次の NURBS 曲面（u = 0 の辺が頂点の 1 点に縮退し、u = 1 で半径 20 の 4 分の 1 の円に近い線。
/// u の向きの線はまっすぐ）を、原点から離れた所に置いたもの
fn surface_with_a_collapsed_side() -> TopoNurbsSurface3D<f64> {
    let apex = Point3D::new(1164.0, 1122.0, -460.0);
    // 4 分の 1 の円を 3 次のベジエ曲線で近似する制御点の、中の 2 点の位置
    let handle = 20.0 * 0.552_284_749_8;
    let arc = [(20.0, 0.0), (20.0, handle), (handle, 20.0), (0.0, 20.0)];
    let control_points: Vec<Vec<Point3D<f64>>> = (0..4)
        .map(|i| {
            let ratio = i as f64 / 3.0;
            arc.iter()
                .map(|&(x, y)| apex + Vector3D::new(ratio * x, ratio * y, ratio * 10.0))
                .collect()
        })
        .collect();
    <TopoNurbsSurface3D<f64> as NurbsSurface3DConstructor<f64>>::new(
        3,
        3,
        vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
        vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
        &control_points,
        None,
    )
    .unwrap()
}

#[test]
fn a_curve_from_or_to_a_collapsed_side_follows_the_surface() {
    // 当てはめの許容誤差（稜線の許容誤差の程度と、それより十分細かい値）
    const TOLERANCES: [f64; 2] = [1.0e-3, 1.0e-6];
    let nurbs = surface_with_a_collapsed_side();
    let apex = nurbs.point_at_uv(0.0, 0.0).unwrap();
    let surface = SurfaceRef::Nurbs(nurbs.clone());
    for v in [0.3, 0.7] {
        // u の向きのまっすぐな線（頂点から u = 1 の線まで、と逆向き）
        let end = nurbs.point_at_uv(1.0, v).unwrap();
        for (from, to) in [(apex, end), (end, apex)] {
            let line = CurveRef::Nurbs(
                TopoNurbsCurve3D::new(1, vec![0.0, 0.0, 1.0, 1.0], &[from, to], None).unwrap(),
            );
            for tolerance in TOLERANCES {
                assert_fitted_within(&surface, &line, (0.0, 1.0), tolerance);
            }
        }
    }
}

#[test]
fn an_empty_range_from_a_collapsed_side_is_not_fitted() {
    // 当てはめの許容誤差（稜線の許容誤差の程度）
    const TOLERANCE: f64 = 1.0e-3;
    let nurbs = surface_with_a_collapsed_side();
    let apex = nurbs.point_at_uv(0.0, 0.0).unwrap();
    let end = nurbs.point_at_uv(1.0, 0.5).unwrap();
    let surface = SurfaceRef::Nurbs(nurbs);
    let line = CurveRef::Nurbs(
        TopoNurbsCurve3D::new(1, vec![0.0, 0.0, 1.0, 1.0], &[apex, end], None).unwrap(),
    );
    assert!(fit(&surface, &line, (0.0, 0.0), TOLERANCE).is_none());
}

/// 縮退点のまわりに広く開いた NURBS 曲面（u の向きに 1 次、v の向きに 2 次。u = 0 の辺が `apex` の 1 点に縮退する
/// V 方向の縮退点で、u の向きの線は `apex` から出るまっすぐな線。v = 0 と v = 1 の線の向きは 90° より大きく開く）
fn wide_fan_surface(apex: Point3D<f64>) -> TopoNurbsSurface3D<f64> {
    let rim = [(20.0, 0.0), (0.0, 40.0), (-20.0, 0.0)];
    let control_points: Vec<Vec<Point3D<f64>>> = (0..2)
        .map(|i| {
            let ratio = i as f64;
            rim.iter()
                .map(|&(x, y)| apex + Vector3D::new(ratio * x, ratio * y, ratio * 10.0))
                .collect()
        })
        .collect();
    <TopoNurbsSurface3D<f64> as NurbsSurface3DConstructor<f64>>::new(
        1,
        2,
        vec![0.0, 0.0, 1.0, 1.0],
        vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
        &control_points,
        None,
    )
    .unwrap()
}

#[test]
fn a_curve_from_a_degenerate_point_is_fitted_from_any_value_along_the_side() {
    // 当てはめの許容誤差（稜線の許容誤差の程度）
    const TOLERANCE: f64 = 1.0e-3;
    let apex = Point3D::new(1164.0, 1122.0, -460.0);
    let nurbs = wide_fan_surface(apex);
    let surface = SurfaceRef::Nurbs(nurbs.clone());
    // 縮退点から v = 1 の線の向きへ出るまっすぐな線。初めの点を、縮退点の辺の上の、線から遠い向きの v（v = 0 の線は、
    // v = 1 の線と 90° より大きく開く）にしても、辺の上に張り付かずに線をたどる（初めの小区間は、初めの点の v から
    // 線の v へ移るので、そこだけ線から離れうる）
    let end = nurbs.point_at_uv(1.0, 1.0).unwrap();
    let line = CurveRef::Nurbs(
        TopoNurbsCurve3D::new(1, vec![0.0, 0.0, 1.0, 1.0], &[apex, end], None).unwrap(),
    );
    for first_v in [0.0, 0.5, 1.0] {
        let (fitted, _) = fit_from(
            &surface,
            &line,
            (0.0, 1.0),
            TOLERANCE,
            Point2D::new(0.0, first_v),
        )
        .expect("the line should be fitted");
        for t in [0.25, 0.5, 0.75, 1.0] {
            let uv = fitted.point_at(t).unwrap();
            let on_surface = nurbs.point_at_uv(uv.x(), uv.y()).unwrap();
            let distance = on_surface.distance_to(line.point_at_parameter(t));
            assert!(
                distance <= TOLERANCE,
                "t = {t} from v = {first_v}: {distance}"
            );
        }
    }
}
