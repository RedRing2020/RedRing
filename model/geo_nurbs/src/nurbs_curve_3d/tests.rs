//! `NurbsCurve3D` のテスト

use super::*;
use crate::clamped_knot_vector;
use crate::{AdaptiveTessellationSettings, NurbsCurveAdaptiveTessellation};
use analysis::test_constants::{
    FINITE_DIFFERENCE_STEP_F64, FINITE_DIFFERENCE_TOLERANCE_F64, TOLERANCE_F64,
};
use geo_contracts::{Bounded, PrimitiveKind, PrimitiveMetadata, default_distance_tolerance};

/// 制御点 (0, 0, 0), (1, 1, 1), (2, 0, 0) の 2 次 Bézier 曲線
fn bezier() -> NurbsCurve3D<f64> {
    NurbsCurve3D::new(
        2,
        clamped_knot_vector(2, 3),
        &[
            Point3D::new(0.0, 0.0, 0.0),
            Point3D::new(1.0, 1.0, 1.0),
            Point3D::new(2.0, 0.0, 0.0),
        ],
        None,
    )
    .unwrap()
}

/// 内部ノット 0.5 を持つ 2 次の曲線（4 つの制御点）
fn spline_with_interior_knot() -> NurbsCurve3D<f64> {
    NurbsCurve3D::new(
        2,
        vec![0.0, 0.0, 0.0, 0.5, 1.0, 1.0, 1.0],
        &[
            Point3D::new(0.0, 0.0, 0.0),
            Point3D::new(1.0, 2.0, 0.0),
            Point3D::new(3.0, 2.0, 1.0),
            Point3D::new(4.0, 0.0, 0.0),
        ],
        Some(vec![1.0, 2.0, 0.5, 1.0]),
    )
    .unwrap()
}

#[test]
fn test_creation_and_properties() {
    let curve = bezier();
    assert_eq!(curve.primitive_kind(), PrimitiveKind::NurbsCurve3D);
    assert_eq!(curve.degree(), 2);
    assert_eq!(curve.control_point_count(), 3);
    assert_eq!(curve.knot_vector(), &[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]);
    assert_eq!(curve.control_point(2), Some(Point3D::new(2.0, 0.0, 0.0)));
    assert_eq!(curve.control_point(3), None);
    assert_eq!(curve.weight(1), Some(1.0));
    assert_eq!(curve.weight(3), None);
    assert_eq!(curve.weights(), None);
    assert_eq!(
        curve.coordinates(),
        &[0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 2.0, 0.0, 0.0]
    );

    let rational = spline_with_interior_knot();
    assert_eq!(rational.weights(), Some(&[1.0, 2.0, 0.5, 1.0][..]));
    assert_eq!(rational.weight(2), Some(0.5));
}

#[test]
fn test_point_and_derivative() {
    let curve = bezier();

    // C(t) = (2t, 2t(1-t), 2t(1-t))、C'(t) = (2, 2 - 4t, 2 - 4t)
    for t in [0.0, 0.3, 0.5, 1.0] {
        let y = 2.0 * t * (1.0 - t);
        let point = curve.point_at_parameter(t).unwrap();
        assert!(point.distance_to(Point3D::new(2.0 * t, y, y)) < TOLERANCE_F64);
        let derivative = curve.derivative_at(t).unwrap();
        assert!(
            (derivative - Vector3D::new(2.0, 2.0 - 4.0 * t, 2.0 - 4.0 * t)).length()
                < TOLERANCE_F64
        );
    }
}

#[test]
fn test_derivative_matches_difference_of_points() {
    // 内部ノット・重みを持つ有理曲線でも、導関数は点の中央差分と一致する。
    // 内部ノットでは 2 階導関数が不連続なため、中央差分の誤差は h の 1 次になる
    let curve = spline_with_interior_knot();
    let h = FINITE_DIFFERENCE_STEP_F64;
    for t in [0.2, 0.5, 0.7] {
        let difference = Vector3D::from_points(
            curve.point_at_parameter(t - h).unwrap(),
            curve.point_at_parameter(t + h).unwrap(),
        ) / (2.0 * h);
        assert!(
            (curve.derivative_at(t).unwrap() - difference).length()
                < FINITE_DIFFERENCE_TOLERANCE_F64,
            "t = {t}"
        );
    }

    // 端点では C'(0) = p / (u_{p+1} - u_p) · (w1 / w0) · (P1 - P0)（終端も同様）
    let start = curve.derivative_at(0.0).unwrap();
    assert!((start - Vector3D::new(1.0, 2.0, 0.0) * (2.0 / 0.5 * 2.0)).length() < TOLERANCE_F64);
    let end = curve.derivative_at(1.0).unwrap();
    assert!((end - Vector3D::new(1.0, -2.0, -1.0) * (2.0 / 0.5 * 0.5)).length() < TOLERANCE_F64);
}

#[test]
fn test_evaluation_at_and_outside_domain() {
    let curve = bezier();
    assert_eq!(
        curve.point_at_parameter(0.0),
        Some(Point3D::new(0.0, 0.0, 0.0))
    );
    assert!(
        curve
            .point_at_parameter(1.0)
            .unwrap()
            .distance_to(Point3D::new(2.0, 0.0, 0.0))
            < TOLERANCE_F64
    );
    assert!(curve.point_at_parameter(-0.5).is_none());
    assert!(curve.point_at_parameter(1.5).is_none());
    assert!(curve.derivative_at(f64::INFINITY).is_none());
}

#[test]
fn test_length() {
    // 直線上の制御点
    let line = NurbsCurve3D::new(
        2,
        clamped_knot_vector(2, 3),
        &[
            Point3D::new(0.0, 0.0, 0.0),
            Point3D::new(1.0, 1.0, 1.0),
            Point3D::new(3.0, 3.0, 3.0),
        ],
        None,
    )
    .unwrap();
    assert!((line.length() - 3.0 * 3.0_f64.sqrt()).abs() <= default_distance_tolerance());

    // 半径 2 の円の 1/4（有理 2 次）の長さは π
    let arc = NurbsCurve3D::new(
        2,
        clamped_knot_vector(2, 3),
        &[
            Point3D::new(2.0, 0.0, 1.0),
            Point3D::new(2.0, 2.0, 1.0),
            Point3D::new(0.0, 2.0, 1.0),
        ],
        Some(vec![1.0, std::f64::consts::FRAC_1_SQRT_2, 1.0]),
    )
    .unwrap();
    assert!((arc.length() - std::f64::consts::PI).abs() <= default_distance_tolerance());
}

#[test]
fn test_bounds_contain_control_points() {
    let bbox = bezier()
        .aabb()
        .expect("NURBS curve should have bounding box");
    assert_eq!(bbox.min(), Point3D::new(0.0, 0.0, 0.0));
    assert_eq!(bbox.max(), Point3D::new(2.0, 1.0, 1.0));
}

#[test]
fn test_curve_adaptive_params_line() {
    let curve = NurbsCurve3D::new(
        1,
        clamped_knot_vector(1, 2),
        &[Point3D::new(0.0, 0.0, 0.0), Point3D::new(1.0, 0.0, 0.0)],
        None,
    )
    .unwrap();

    let settings = AdaptiveTessellationSettings::default_with_tolerance(0.01);
    let params = curve.adaptive_params_curve(&settings);

    assert!(params.params.len() > settings.min_segments as usize);

    let (t_min, t_max) = curve.parameter_domain();
    assert!((params.params.first().unwrap() - t_min).abs() < TOLERANCE_F64);
    assert!((params.params.last().unwrap() - t_max).abs() < TOLERANCE_F64);
}

#[test]
fn test_distance_to_point() {
    use geo_contracts::NurbsCurve3DDistance;
    let tolerance = default_distance_tolerance::<f64>();
    // bezier() は (2t, 2t(1 - t), 2t(1 - t))
    let curve = bezier();
    assert!(curve.distance_to_point(Point3D::new(1.0, 0.5, 0.5)) <= tolerance);
    assert!(
        (curve.distance_to_point(Point3D::new(1.0, 0.0, 0.0)) - 0.5_f64.sqrt()).abs() <= tolerance
    );
    assert!((curve.distance_to_point(Point3D::new(5.0, 0.0, 0.0)) - 3.0).abs() <= tolerance);

    // 有理の曲線: 細かく評価した点の距離の最小値と一致する
    let curve = spline_with_interior_knot();
    let point = Point3D::new(2.0, 3.0, -1.0);
    let sampled = (0..=10_000)
        .map(|i| {
            curve
                .point_at_parameter(f64::from(i) / 10_000.0)
                .unwrap()
                .distance_to(point)
        })
        .fold(f64::INFINITY, f64::min);
    let distance = curve.distance_to_point(point);
    assert!(distance <= sampled + tolerance);
    assert!(distance >= sampled - tolerance);
}

/// 端の接線の角の許容誤差（読み込みが使う標準の角度。共有の角度の定数より緩い）
const END_ANGLE: f64 = 1.0e-4;

/// cos が f64 で 1 に丸まるほど小さい、端の接線の角の許容誤差（cos の丸めは 1e-8 ほどから）
const TINY_END_ANGLE: f64 = 1.0e-10;

/// 両端の接線が同じ向き（+y）の、折れずに閉じた xy の断面の制御点
const SMOOTH_LOOP: [(f64, f64); 6] = [
    (1.0, 0.0),
    (1.0, 1.0),
    (-1.0, 1.0),
    (-1.0, -1.0),
    (1.0, -1.0),
    (1.0, 0.0),
];

/// 制御点 `points` の、両端を固定した 3 次の曲線
fn cubic_through(points: &[(f64, f64)]) -> NurbsCurve3D<f64> {
    let points: Vec<Point3D<f64>> = points
        .iter()
        .map(|&(x, y)| Point3D::new(x, y, 0.0))
        .collect();
    NurbsCurve3D::new(3, clamped_knot_vector(3, points.len()), &points, None).unwrap()
}

#[test]
fn a_curve_closed_without_a_crease_is_detected() {
    let tolerance = TOLERANCE_F64;
    let angle = geo_contracts::Angle::from_radians(END_ANGLE);
    assert!(cubic_through(&SMOOTH_LOOP).closed_without_crease(tolerance, angle));
    // 角度の許容誤差がごく小さくても（cos が 1 に丸まる大きさ）、滑らかな両端は閉じている
    assert!(cubic_through(&SMOOTH_LOOP).closed_without_crease(
        tolerance,
        geo_contracts::Angle::from_radians(TINY_END_ANGLE)
    ));
    // 終わりの接線が (1, 1) の向きで、始まりの +y と違う（両端で折れる）
    let mut creased = SMOOTH_LOOP;
    creased[4] = (0.0, -1.0);
    assert!(!cubic_through(&creased).closed_without_crease(tolerance, angle));
    // 両端が重ならない
    let mut open = SMOOTH_LOOP;
    open[5] = (1.0, -0.5);
    assert!(!cubic_through(&open).closed_without_crease(tolerance, angle));
    // 端の 2 つの制御点が重なる（端の接線が決まらない）
    let mut stalled = SMOOTH_LOOP;
    stalled[1] = stalled[0];
    assert!(!cubic_through(&stalled).closed_without_crease(tolerance, angle));
}
