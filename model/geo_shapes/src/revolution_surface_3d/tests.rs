use super::*;
use crate::{Circle3D, InfiniteLine3D, NurbsCurve3D};
use geo_contracts::{Circle3DConstructor, InfiniteLine3DConstructor, NurbsCurve3DConstructor};
use std::f64::consts::{FRAC_PI_2, TAU};

/// 点・法線・(u, v) を比べる許容誤差
const POINT_TOLERANCE: f64 = 1.0e-12;
/// 点の (u, v) を詰める止め方の幅
const PARAMETER_SEARCH_TOLERANCE: f64 = 1.0e-12;
/// 偏導関数を差で近似する幅と、その近似と比べる許容誤差
const DIFFERENCE_STEP: f64 = 1.0e-6;
const DIFFERENCE_TOLERANCE: f64 = 1.0e-6;
/// 初めの点の格子の分け方
const INITIAL_SEGMENTS: usize = 16;

fn z_axis() -> Direction3D<f64> {
    Direction3D::from_vector(Vector3D::new(0.0, 0.0, 1.0)).unwrap()
}

/// xz 平面の上の、軸（z 軸）から離れた 3 次の有理の NURBS 曲線（定義域 [1, 3]）
fn profile() -> CurveRef<f64> {
    CurveRef::Nurbs(
        <NurbsCurve3D<f64> as NurbsCurve3DConstructor<f64>>::new(
            3,
            vec![1.0, 1.0, 1.0, 1.0, 2.0, 3.0, 3.0, 3.0, 3.0],
            &[
                Point3D::new(2.0, 0.0, 0.0),
                Point3D::new(3.0, 0.0, 1.0),
                Point3D::new(2.5, 0.0, 2.5),
                Point3D::new(4.0, 0.0, 3.0),
                Point3D::new(3.0, 0.0, 4.0),
            ],
            Some(vec![1.0, 0.8, 1.3, 0.9, 1.0]),
        )
        .unwrap(),
    )
}

/// 軸を含まない平面の上の、軸から離れた円
fn circle() -> CurveRef<f64> {
    CurveRef::Circle(Circle3D::new_xy_plane(Point3D::new(5.0, 1.0, 2.0), 1.0).unwrap())
}

/// xz 平面の上の、軸から離れた、折れずに閉じる 3 次の NURBS 曲線（定義域 [0, 1]）
fn closed_profile() -> CurveRef<f64> {
    let points = [
        (4.0, 0.0),
        (4.0, 1.0),
        (2.0, 1.0),
        (2.0, -1.0),
        (4.0, -1.0),
        (4.0, 0.0),
    ]
    .map(|(x, z)| Point3D::new(x, 0.0, z));
    CurveRef::Nurbs(
        <NurbsCurve3D<f64> as NurbsCurve3DConstructor<f64>>::new(
            3,
            vec![0.0, 0.0, 0.0, 0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0, 1.0, 1.0, 1.0],
            &points,
            None,
        )
        .unwrap(),
    )
}

/// 回す曲線と、z 軸から少しずらして傾けた軸の組
fn surfaces() -> Vec<RevolutionSurface3D<f64>> {
    let tilted = Direction3D::from_vector(Vector3D::new(0.1, -0.05, 1.0)).unwrap();
    [profile(), circle()]
        .into_iter()
        .flat_map(|curve| {
            [
                RevolutionSurface3D::new(curve.clone(), Point3D::new(0.0, 0.0, 0.0), z_axis()),
                RevolutionSurface3D::new(curve, Point3D::new(0.2, -0.1, 0.5), tilted),
            ]
        })
        .map(Option::unwrap)
        .collect()
}

#[test]
fn a_point_is_the_curve_point_turned_around_the_axis() {
    let surface =
        RevolutionSurface3D::new(profile(), Point3D::new(0.0, 0.0, 0.0), z_axis()).unwrap();
    for v in [1.0, 1.7, 3.0] {
        let p = surface.curve().point_at_parameter(v);
        assert!(surface.point_at_uv(0.0, v).unwrap().distance_to(p) < POINT_TOLERANCE);
        // z 軸のまわりに 90°: (x, 0, z) → (0, x, z)
        let turned = Point3D::new(0.0, p.x(), p.z());
        assert!(
            surface
                .point_at_uv(FRAC_PI_2, v)
                .unwrap()
                .distance_to(turned)
                < POINT_TOLERANCE
        );
    }
    // 回しても、軸からの距離と軸の向きの高さは変わらない
    for surface in surfaces() {
        let k = surface.axis().as_vector();
        let measure = |p: Point3D<f64>| {
            let offset = p - surface.axis_point();
            let height = offset.dot(k);
            ((offset - k * height).length(), height)
        };
        let v = 2.0;
        let (radius, height) = measure(surface.point_at_uv(0.0, v).unwrap());
        for u in [0.3, 2.5, -4.0] {
            let (r, h) = measure(surface.point_at_uv(u, v).unwrap());
            assert!((r - radius).abs() < POINT_TOLERANCE && (h - height).abs() < POINT_TOLERANCE);
        }
    }
}

#[test]
fn the_normal_has_the_direction_of_the_partial_derivatives_cross_product() {
    for surface in surfaces() {
        for (u, v) in [(0.0, 1.5), (1.2, 2.4), (-2.0, 2.9)] {
            let at = |u: f64, v: f64| surface.point_at_uv(u, v).unwrap();
            let partial_u =
                (at(u + DIFFERENCE_STEP, v) - at(u - DIFFERENCE_STEP, v)) / (2.0 * DIFFERENCE_STEP);
            let partial_v =
                (at(u, v + DIFFERENCE_STEP) - at(u, v - DIFFERENCE_STEP)) / (2.0 * DIFFERENCE_STEP);
            let expected = Direction3D::from_vector(partial_u.cross(partial_v))
                .unwrap()
                .as_vector();
            let normal = surface.normal_at_uv(u, v).unwrap();
            assert!((normal.as_vector() - expected).length() < DIFFERENCE_TOLERANCE);
        }
    }
}

#[test]
fn a_point_is_found_back_from_a_nearby_start_and_from_the_initial_point() {
    for surface in surfaces() {
        for (u, v) in [(0.5, 1.4), (2.0, 2.6), (-1.0, 2.1)] {
            let point = surface.point_at_uv(u, v).unwrap();
            let found = |(fu, fv): (f64, f64)| {
                let shift = ((fu - u) / TAU).round() * TAU;
                ((fu - shift - u).abs(), (fv - v).abs())
            };
            let near = surface
                .parameter_for_point_from(point, (u + 0.05, v - 0.05), PARAMETER_SEARCH_TOLERANCE)
                .unwrap();
            let (du, dv) = found(near);
            assert!(du < POINT_TOLERANCE && dv < POINT_TOLERANCE, "{near:?}");
            let start = surface
                .initial_parameter_for_point(point, INITIAL_SEGMENTS)
                .unwrap();
            let from_initial = surface
                .parameter_for_point_from(point, start, PARAMETER_SEARCH_TOLERANCE)
                .unwrap();
            assert!(
                surface
                    .point_at_uv(from_initial.0, from_initial.1)
                    .unwrap()
                    .distance_to(point)
                    < POINT_TOLERANCE
            );
        }
    }
}

#[test]
fn the_periods_follow_the_curve() {
    let origin = Point3D::new(0.0, 0.0, 0.0);
    let nurbs = RevolutionSurface3D::new(profile(), origin, z_axis()).unwrap();
    assert_eq!(nurbs.periods(), (Some(TAU), None));
    let around_circle = RevolutionSurface3D::new(circle(), origin, z_axis()).unwrap();
    assert_eq!(around_circle.periods(), (Some(TAU), Some(TAU)));
    assert!(around_circle.with_v_period().is_none());
    // 直線を回した面（円柱・円錐・回転の双曲面）は作らない
    let line = CurveRef::Line(
        InfiniteLine3D::new(Point3D::new(1.0, 0.0, 0.0), Vector3D::new(0.0, 1.0, 1.0)).unwrap(),
    );
    assert!(RevolutionSurface3D::new(line, origin, z_axis()).is_none());
}

#[test]
fn a_surface_with_a_v_period_wraps_v_into_the_curve_domain() {
    let surface = RevolutionSurface3D::new(closed_profile(), Point3D::new(0.0, 0.0, 0.0), z_axis())
        .unwrap()
        .with_v_period()
        .unwrap();
    assert_eq!(surface.periods(), (Some(TAU), Some(1.0)));
    for (u, v) in [(0.4, 0.3), (2.0, 0.9)] {
        let point = surface.point_at_uv(u, v).unwrap();
        let normal = surface.normal_at_uv(u, v).unwrap();
        for shifted in [v + 1.0, v - 1.0, v + 3.0] {
            assert!(surface.point_at_uv(u, shifted).unwrap().distance_to(point) < POINT_TOLERANCE);
            let shifted_normal = surface.normal_at_uv(u, shifted).unwrap();
            assert!((shifted_normal.as_vector() - normal.as_vector()).length() < POINT_TOLERANCE);
        }
    }
    // 定義域の外の v から詰めても、v を定義域に収めず、前の点とつながった値にする
    let point = surface.point_at_uv(0.5, 0.1).unwrap();
    let (u, v) = surface
        .parameter_for_point_from(point, (0.5, 1.05), PARAMETER_SEARCH_TOLERANCE)
        .unwrap();
    assert!(
        (u - 0.5).abs() < POINT_TOLERANCE && (v - 1.1).abs() < POINT_TOLERANCE,
        "{u} {v}"
    );
}
