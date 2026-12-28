use super::*;
use crate::{Circle3D, Ellipse3D, InfiniteLine3D, NurbsCurve3D};
use geo_contracts::{
    Circle3DConstructor, Ellipse3DConstructor, InfiniteLine3DConstructor, NurbsCurve3DConstructor,
};
use std::f64::consts::TAU;

/// 平面の上にない 3 次の有理の NURBS 曲線
fn nurbs() -> CurveRef<f64> {
    CurveRef::Nurbs(
        <NurbsCurve3D<f64> as NurbsCurve3DConstructor<f64>>::new(
            3,
            vec![0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 2.0, 2.0, 2.0],
            &[
                Point3D::new(0.0, 0.0, 0.0),
                Point3D::new(1.0, 2.0, 0.5),
                Point3D::new(3.0, 2.5, -0.5),
                Point3D::new(4.0, 0.5, 0.0),
                Point3D::new(5.0, -1.0, 0.3),
            ],
            Some(vec![1.0, 0.8, 1.3, 0.9, 1.0]),
        )
        .unwrap(),
    )
}

fn ellipse() -> CurveRef<f64> {
    CurveRef::Ellipse(
        Ellipse3D::new(
            Point3D::new(1.0, 2.0, 3.0),
            3.0,
            1.5,
            Direction3D::from_vector(Vector3D::new(0.0, 0.0, 1.0)).unwrap(),
            Direction3D::from_vector(Vector3D::new(1.0, 1.0, 0.0)).unwrap(),
        )
        .unwrap(),
    )
}

fn circle() -> CurveRef<f64> {
    CurveRef::Circle(Circle3D::new_xy_plane(Point3D::new(-1.0, 0.5, 2.0), 2.0).unwrap())
}

/// 曲線と、平行にならない押し出しのベクトル（曲線の平面に斜めのもの）の組
fn surfaces() -> Vec<ExtrusionSurface3D<f64>> {
    let slanted = Vector3D::new(0.5, -0.3, 4.0);
    [nurbs(), ellipse(), circle()]
        .into_iter()
        .map(|curve| ExtrusionSurface3D::new(curve, slanted).unwrap())
        .collect()
}

#[test]
fn a_point_is_the_curve_point_moved_along_the_extrusion() {
    for surface in surfaces() {
        for (u, v) in [(0.0, 0.0), (0.4, 1.5), (1.7, -2.0)] {
            let expected = surface.curve().point_at_parameter(u) + surface.extrusion() * v;
            assert!(surface.point_at_uv(u, v).unwrap().distance_to(expected) < 1.0e-12);
        }
    }
}

#[test]
fn the_curve_derivative_matches_the_difference_of_points() {
    let line = CurveRef::Line(
        InfiniteLine3D::new(Point3D::new(1.0, 0.0, 0.0), Vector3D::new(1.0, 2.0, 2.0)).unwrap(),
    );
    let step = 1.0e-6;
    for curve in [nurbs(), ellipse(), circle(), line] {
        for t in [0.3, 1.1, 1.9] {
            let difference = (curve.point_at_parameter(t + step)
                - curve.point_at_parameter(t - step))
                * (0.5 / step);
            let derivative = curve.derivative_at_parameter(t);
            assert!(
                (difference - derivative).length() < 1.0e-6 * derivative.length().max(1.0),
                "{curve:?} {t}"
            );
        }
    }
}

#[test]
fn the_normal_is_the_cross_product_of_the_partial_derivatives() {
    let step = 1.0e-6;
    for surface in surfaces() {
        for (u, v) in [(0.3, 0.5), (1.2, -1.0)] {
            let along_u = (surface.point_at_uv(u + step, v).unwrap()
                - surface.point_at_uv(u - step, v).unwrap())
                * (0.5 / step);
            let along_v = (surface.point_at_uv(u, v + step).unwrap()
                - surface.point_at_uv(u, v - step).unwrap())
                * (0.5 / step);
            let expected = along_u.cross(along_v).normalize();
            let normal = surface.normal_at_uv(u, v).unwrap().as_vector();
            assert!((normal - expected).length() < 1.0e-6);
        }
    }
}

#[test]
fn only_a_closed_curve_gives_a_period() {
    let periods: Vec<_> = surfaces().iter().map(ExtrusionSurface3D::periods).collect();
    assert_eq!(
        periods,
        vec![(None, None), (Some(TAU), None), (Some(TAU), None)]
    );
}

#[test]
fn the_parameters_of_a_point_are_recovered_from_the_initial_point() {
    for surface in surfaces() {
        for (u, v) in [(0.2, 0.7), (1.4, -1.3), (1.95, 2.5)] {
            let point = surface.point_at_uv(u, v).unwrap();
            let start = surface.initial_parameter_for_point(point, 16).unwrap();
            let (back_u, back_v) = surface
                .parameter_for_point_from(point, start, 1.0e-12)
                .unwrap();
            assert!(
                surface
                    .point_at_uv(back_u, back_v)
                    .unwrap()
                    .distance_to(point)
                    < 1.0e-9
            );
            assert!((back_u - u).abs() < 1.0e-9 && (back_v - v).abs() < 1.0e-9);
        }
    }
}

#[test]
fn the_parameters_on_a_line_extrusion_come_from_the_line() {
    let line = CurveRef::Line(
        InfiniteLine3D::new(Point3D::new(1.0, 0.0, 0.0), Vector3D::new(1.0, 0.0, 0.0)).unwrap(),
    );
    let surface = ExtrusionSurface3D::new(line, Vector3D::new(1.0, 2.0, 0.0)).unwrap();
    let point = surface.point_at_uv(3.0, 0.5).unwrap();
    let start = surface.initial_parameter_for_point(point, 1).unwrap();
    let (u, v) = surface
        .parameter_for_point_from(point, start, 1.0e-12)
        .unwrap();
    assert!((u - 3.0).abs() < 1.0e-12 && (v - 0.5).abs() < 1.0e-12);
}

#[test]
fn a_parameter_outside_the_nurbs_domain_has_no_point() {
    let surface = &surfaces()[0];
    assert!(surface.point_at_uv(2.5, 0.0).is_none());
    assert!(surface.normal_at_uv(-0.5, 0.0).is_none());
    assert!(surface.point_at_uv(f64::NAN, 0.0).is_none());
}

#[test]
fn the_normal_is_not_decided_where_the_extrusion_is_along_the_tangent() {
    // 円を、円の平面の上の向き（u = 0 の接線の向き）に押し出すと、u = 0・π で縮退する
    let tangent = circle().derivative_at_parameter(0.0);
    let surface = ExtrusionSurface3D::new(circle(), tangent * 1.5).unwrap();
    assert!(surface.normal_at_uv(0.0, 1.0).is_none());
    assert!(surface.normal_at_uv(std::f64::consts::PI, 1.0).is_none());
    assert!(surface.normal_at_uv(1.0, 1.0).is_some());
}

#[test]
fn an_extrusion_needs_a_finite_vector_that_is_not_zero() {
    assert!(ExtrusionSurface3D::new(circle(), Vector3D::new(0.0, 0.0, 0.0)).is_none());
    assert!(ExtrusionSurface3D::new(circle(), Vector3D::new(0.0, f64::INFINITY, 1.0)).is_none());
}

#[test]
fn the_parameters_are_found_where_the_extrusion_is_nearly_along_the_tangent() {
    // ∂u と V の内積の差（|∂u|²|V|² − (∂u·V)²）は桁落ちで 0 になるが、外積は平行とみなす値より大きい
    let line = CurveRef::Line(
        InfiniteLine3D::new(Point3D::new(0.0, 0.0, 0.0), Vector3D::new(1.0, 0.0, 0.0)).unwrap(),
    );
    let surface = ExtrusionSurface3D::new(line, Vector3D::new(1.0, 1.0e-8, 0.0)).unwrap();
    let point = surface.point_at_uv(0.3, 2.0).unwrap();
    let (u, v) = surface
        .parameter_for_point_from(point, (0.0, 0.0), 1.0e-12)
        .unwrap();
    assert!((u - 0.3).abs() < 1.0e-6 && (v - 2.0).abs() < 1.0e-6);
}

#[test]
fn a_parameter_held_at_the_end_of_the_domain_still_moves_v_to_the_nearest_point() {
    // C(u) = (u, 0, 0)、u は 0〜1。点 (−0.1, 0, 0) に最も近い u = 0 の上の点は、v = −0.05
    let segment = CurveRef::Nurbs(
        <NurbsCurve3D<f64> as NurbsCurve3DConstructor<f64>>::new(
            1,
            vec![0.0, 0.0, 1.0, 1.0],
            &[Point3D::new(0.0, 0.0, 0.0), Point3D::new(1.0, 0.0, 0.0)],
            None,
        )
        .unwrap(),
    );
    let surface = ExtrusionSurface3D::new(segment, Vector3D::new(1.0, 1.0, 0.0)).unwrap();
    let point = Point3D::new(-0.1, 0.0, 0.0);
    for start in [(0.0, -0.05), (0.5, 0.0)] {
        let (u, v) = surface
            .parameter_for_point_from(point, start, 1.0e-12)
            .unwrap();
        assert!(u.abs() < 1.0e-12 && (v + 0.05).abs() < 1.0e-12);
    }
}

/// 定義域 [1, 3] の、両端の接線が同じ向き（+y）で折れずに閉じた 3 次の NURBS 曲線（周期 2。0 から始まらない）
fn closed_nurbs() -> CurveRef<f64> {
    closed_nurbs_with_knots(vec![
        1.0,
        1.0,
        1.0,
        1.0,
        5.0 / 3.0,
        7.0 / 3.0,
        3.0,
        3.0,
        3.0,
        3.0,
    ])
}

/// [`closed_nurbs`] と同じ制御点の、ノット `knots` の曲線
fn closed_nurbs_with_knots(knots: Vec<f64>) -> CurveRef<f64> {
    let points = [
        (1.0, 0.0),
        (1.0, 1.0),
        (-1.0, 1.0),
        (-1.0, -1.0),
        (1.0, -1.0),
        (1.0, 0.0),
    ]
    .map(|(x, y)| Point3D::new(x, y, 0.0));
    CurveRef::Nurbs(
        <NurbsCurve3D<f64> as NurbsCurve3DConstructor<f64>>::new(3, knots, &points, None).unwrap(),
    )
}

/// 周期の分だけ離れた (u, v) の点が同じか・詰めた (u, v) が元の点に戻るかを比べる許容誤差
const PERIODIC_POINT_TOLERANCE: f64 = 1.0e-12;

/// 点の (u, v) を詰めるときの許容誤差
const PARAMETER_SEARCH_TOLERANCE: f64 = 1.0e-12;

#[test]
fn a_surface_with_a_u_period_wraps_u_into_the_curve_domain() {
    let extrusion = Vector3D::new(0.5, -0.3, 4.0);
    let surface = ExtrusionSurface3D::new(closed_nurbs(), extrusion)
        .unwrap()
        .with_u_period()
        .unwrap();
    assert_eq!(surface.periods(), (Some(2.0), None));
    for (u, v) in [(1.5, 0.3), (2.9, -1.2), (1.0, 0.7)] {
        let point = surface.point_at_uv(u, v).unwrap();
        let normal = surface.normal_at_uv(u, v).unwrap();
        for shifted in [u + 2.0, u - 2.0, u + 4.0] {
            assert!(
                surface.point_at_uv(shifted, v).unwrap().distance_to(point)
                    < PERIODIC_POINT_TOLERANCE
            );
            let shifted_normal = surface.normal_at_uv(shifted, v).unwrap();
            assert!(
                (shifted_normal.as_vector() - normal.as_vector()).length()
                    < PERIODIC_POINT_TOLERANCE
            );
        }
    }
    // 定義域の外の u から詰めても、u を定義域に収めず、前の点とつながった値にする
    let point = surface.point_at_uv(1.2, 0.5).unwrap();
    let (u, v) = surface
        .parameter_for_point_from(point, (3.1, 0.4), PARAMETER_SEARCH_TOLERANCE)
        .unwrap();
    assert!(
        (u - 3.2).abs() < PERIODIC_POINT_TOLERANCE && (v - 0.5).abs() < PERIODIC_POINT_TOLERANCE,
        "{u} {v}"
    );
}

/// 周期に比べて大きく、折り返しの丸めが定義域の下の端を越える u と、その面の定義域の幅
const FAR_U: f64 = 1.0e6;
const NARROW_DOMAIN: f64 = 1.0e-9;

#[test]
fn a_u_far_from_a_narrow_domain_is_wrapped_inside_the_domain() {
    let knots = [0.0, 0.0, 0.0, 0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0, 1.0, 1.0, 1.0]
        .map(|knot| knot * NARROW_DOMAIN)
        .to_vec();
    let surface =
        ExtrusionSurface3D::new(closed_nurbs_with_knots(knots), Vector3D::new(0.0, 0.0, 1.0))
            .unwrap()
            .with_u_period()
            .unwrap();
    assert!(surface.point_at_uv(FAR_U, 0.0).is_some());
    assert!(surface.normal_at_uv(FAR_U, 0.0).is_some());
}

#[test]
fn a_u_period_is_given_only_to_a_nurbs_curve_extrusion() {
    let extrusion = Vector3D::new(0.0, 0.0, 1.0);
    for curve in [circle(), ellipse()] {
        assert!(
            ExtrusionSurface3D::new(curve, extrusion)
                .unwrap()
                .with_u_period()
                .is_none()
        );
    }
    // 周期を持たせない面は、今までどおり定義域の外の u を評価しない
    let surface = ExtrusionSurface3D::new(closed_nurbs(), extrusion).unwrap();
    assert_eq!(surface.periods(), (None, None));
    assert!(surface.point_at_uv(3.5, 0.0).is_none());
}
