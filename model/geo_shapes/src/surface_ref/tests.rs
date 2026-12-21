use super::*;
use geo_contracts::{
    Angle, ConicalSurface3DConstructor, CylindricalSurface3DConstructor, Plane3DConstructor,
    SphericalSurface3DConstructor, TorusSurface3DConstructor,
};
use std::f64::consts::FRAC_PI_2;

fn surfaces() -> Vec<SurfaceRef<f64>> {
    let origin = Point3D::new(1.0, 2.0, 3.0);
    vec![
        SurfaceRef::Plane(
            Plane3D::from_three_points(
                origin,
                Point3D::new(2.0, 2.0, 3.0),
                Point3D::new(1.0, 3.0, 4.0),
            )
            .unwrap(),
        ),
        SurfaceRef::Cylinder(CylindricalSurface3D::new_standard(origin, 2.0).unwrap()),
        SurfaceRef::Cone(
            ConicalSurface3D::new_standard(origin, 2.0, Angle::from_degrees(30.0)).unwrap(),
        ),
        SurfaceRef::Sphere(SphericalSurface3D::new_standard(origin, 2.0).unwrap()),
        SurfaceRef::Torus(TorusSurface3D::new_standard(origin, 5.0, 2.0).unwrap()),
        // 管が軸と交わるトーラスの外側（りんご形）と内側（レモン形。極は v = ±1.159）
        SurfaceRef::Torus(TorusSurface3D::new_standard(origin, 1.0, 2.0).unwrap()),
        SurfaceRef::Torus(TorusSurface3D::new_standard(origin, -1.0, 2.5).unwrap()),
    ]
}

#[test]
fn a_torus_whose_tube_crosses_the_axis_has_poles_and_no_period_in_v() {
    for surface in &surfaces()[5..] {
        assert_eq!(surface.periods(), (Some(std::f64::consts::TAU), None));
        assert_eq!(surface.poles().len(), 2);
        // 点の (u, v) は、極の間の v に戻る
        for (u, v) in [(0.3, 0.4), (2.0, -0.7), (4.5, 1.1)] {
            let point = surface.point_at_uv(u, v).unwrap();
            let (back_u, back_v) = surface.uv_of(point).unwrap();
            assert!((back_u - u).abs() < 1.0e-9 && (back_v - v).abs() < 1.0e-9);
        }
        // 断面の弧の外の角度にある軸の上の点（りんご形は極の間、レモン形は極の先）の v は、
        // 近い極の v になる
        let pole = surface.poles()[1];
        let top = surface.point_at_uv(0.0, pole).unwrap();
        let bottom = surface.point_at_uv(0.0, -pole).unwrap();
        let center = top + (bottom - top) * 0.5;
        let step = (top - center) * if pole > FRAC_PI_2 { -0.5 } else { 0.25 };
        for (point, expected) in [(top + step, pole), (bottom - step, -pole)] {
            let (_, v) = surface.uv_of(point).unwrap();
            assert!((v - expected).abs() < 1.0e-9, "{v} {expected}");
        }
        // 極の点はとがっていて、法線が決まらない
        assert!(surface.normal_at_uv(0.5, pole).is_none());
    }
    assert_eq!(surfaces()[4].poles().len(), 0);
}

#[test]
fn the_normal_points_along_the_cross_product_of_the_parameter_derivatives() {
    let step = 1.0e-6;
    for surface in surfaces() {
        for (u, v) in [(0.3, 0.4), (2.0, -0.7), (4.5, 1.1)] {
            let point = |u: f64, v: f64| surface.point_at_uv(u, v).unwrap();
            let du = (point(u + step, v) - point(u - step, v)) * (0.5 / step);
            let dv = (point(u, v + step) - point(u, v - step)) * (0.5 / step);
            let expected = du.cross(dv).normalize();
            let normal = surface.normal_at_uv(u, v).unwrap();
            assert!((normal.length() - 1.0).abs() < 1.0e-9);
            assert!(
                normal.dot(expected) > 1.0 - 1.0e-6,
                "{surface:?} at ({u}, {v})"
            );
        }
    }
}

#[test]
fn the_poles_are_the_singular_lines() {
    for surface in surfaces() {
        for pole in surface.poles() {
            let a = surface.point_at_uv(0.0, pole).unwrap();
            let b = surface.point_at_uv(2.0, pole).unwrap();
            assert!(a.distance_to(b) < 1.0e-9);
            assert_eq!(surface.singular_v(a, 1.0e-9), Some(pole));
        }
    }
    assert_eq!(surfaces()[3].poles().len(), 2);
    assert_eq!(surfaces()[2].poles().len(), 1);
}

/// 縮退点の試験の、点が縮退点にあるとみなす距離
const DEGENERATE_POINT_TOLERANCE: f64 = 1.0e-9;

/// 2 次の NURBS 曲面 (u, u v, 0)（u・v の定義域は 0〜1。u = 0 の辺が原点の 1 点に縮退する）。`transposed` なら、
/// u と v を入れ替えた曲面 (v, u v, 0)（v = 0 の辺が縮退する）
fn fan_surface(transposed: bool) -> SurfaceRef<f64> {
    use geo_contracts::NurbsSurface3DConstructor;
    let control_points: Vec<Vec<_>> = (0..2)
        .map(|row| {
            (0..2)
                .map(|column| {
                    let (i, j) = if transposed {
                        (column, row)
                    } else {
                        (row, column)
                    };
                    Point3D::new(i as f64, (i * j) as f64, 0.0)
                })
                .collect()
        })
        .collect();
    let knots = vec![0.0, 0.0, 1.0, 1.0];
    SurfaceRef::Nurbs(
        NurbsSurface3D::new(1, 1, knots.clone(), knots, &control_points, None).unwrap(),
    )
}

#[test]
fn nurbs_sides_degenerating_to_points_are_poles_along_the_side() {
    let origin = Point3D::new(0.0, 0.0, 0.0);
    let off = Point3D::new(0.5, 0.25, 0.0);
    // u = 0 の辺が縮退する（V 方向の縮退点）
    let surface = fan_surface(false);
    assert_eq!(surface.u_poles(), vec![0.0]);
    assert!(surface.poles().is_empty());
    assert_eq!(
        surface.singular_u(origin, DEGENERATE_POINT_TOLERANCE),
        Some(0.0)
    );
    assert_eq!(surface.singular_u(off, DEGENERATE_POINT_TOLERANCE), None);
    assert_eq!(surface.singular_v(origin, DEGENERATE_POINT_TOLERANCE), None);
    // v = 0 の辺が縮退する（U 方向の縮退点）
    let surface = fan_surface(true);
    assert_eq!(surface.poles(), vec![0.0]);
    assert!(surface.u_poles().is_empty());
    assert_eq!(
        surface.singular_v(origin, DEGENERATE_POINT_TOLERANCE),
        Some(0.0)
    );
    assert_eq!(surface.singular_v(off, DEGENERATE_POINT_TOLERANCE), None);
    assert_eq!(surface.singular_u(origin, DEGENERATE_POINT_TOLERANCE), None);
}
