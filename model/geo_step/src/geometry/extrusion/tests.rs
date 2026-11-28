use super::*;
use geo_contracts::{
    Circle3DConstructor, Ellipse3DConstructor, NurbsCurve3DConstructor, NurbsCurve3DEvaluation,
};
use geo_core::{Direction3D, Point3D};
use geo_primitives::{Circle3D, Ellipse3D};

const ANGLE: f64 = 1.0e-8;

/// XY 平面の上の 1/4 の円弧（(1, 0) から (0, 1)。接線は +Y から −X へ回る）を、2 つの区間に分けた 2 次の NURBS
/// 曲線（`rational` なら、重みのある曲線）
fn quarter_arc(rational: bool) -> CurveRef<f64> {
    let half = std::f64::consts::FRAC_1_SQRT_2;
    CurveRef::Nurbs(
        <NurbsCurve3D<f64> as NurbsCurve3DConstructor<f64>>::new(
            2,
            vec![0.0, 0.0, 0.0, 0.5, 1.0, 1.0, 1.0],
            &[
                Point3D::new(1.0, 0.0, 0.0),
                Point3D::new(1.0, 0.5, 0.0),
                Point3D::new(0.5, 1.0, 0.0),
                Point3D::new(0.0, 1.0, 0.0),
            ],
            rational.then(|| vec![1.0, half, half, 1.0]),
        )
        .unwrap(),
    )
}

#[test]
fn a_curve_extruded_out_of_its_plane_does_not_degenerate() {
    for rational in [false, true] {
        assert!(!degenerates(
            &quarter_arc(rational),
            Vector3D::new(0.2, 0.1, 3.0),
            ANGLE
        ));
    }
}

#[test]
fn a_curve_extruded_along_one_of_its_tangents_degenerates() {
    // 接線は +Y から −X へ回るので、(−1, 1) の向き（とその逆の向き）は、区間の中のどこかの接線と平行になる
    for rational in [false, true] {
        for extrusion in [Vector3D::new(-1.0, 1.0, 0.0), Vector3D::new(2.0, -2.0, 0.0)] {
            assert!(degenerates(&quarter_arc(rational), extrusion, ANGLE));
        }
    }
}

#[test]
fn an_extrusion_in_the_plane_but_off_every_tangent_does_not_degenerate() {
    // (1, 1) の向きは、+Y から −X へ回る接線のどれとも平行でない（逆の向きの (−1, −1) も）
    for rational in [false, true] {
        assert!(!degenerates(
            &quarter_arc(rational),
            Vector3D::new(1.0, 1.0, 0.0),
            ANGLE
        ));
    }
}

#[test]
fn a_circle_or_an_ellipse_degenerates_only_when_the_extrusion_lies_in_its_plane() {
    let z = Direction3D::from_vector(Vector3D::new(0.0, 0.0, 1.0)).unwrap();
    let x = Direction3D::from_vector(Vector3D::new(1.0, 0.0, 0.0)).unwrap();
    let curves = [
        CurveRef::Circle(Circle3D::new(Point3D::new(0.0, 0.0, 0.0), z, 2.0).unwrap()),
        CurveRef::Ellipse(Ellipse3D::new(Point3D::new(0.0, 0.0, 0.0), 3.0, 1.0, z, x).unwrap()),
    ];
    for curve in &curves {
        assert!(degenerates(curve, Vector3D::new(1.0, 2.0, 0.0), ANGLE));
        assert!(!degenerates(curve, Vector3D::new(1.0, 2.0, 0.5), ANGLE));
    }
}

#[test]
fn the_bezier_segments_pass_through_the_curve_at_the_knots() {
    let curve = quarter_arc(true);
    let CurveRef::Nurbs(nurbs) = &curve else {
        unreachable!()
    };
    let segments = bezier_segments(nurbs).unwrap();
    assert_eq!(segments.len(), 2);
    for (segment, (start, end)) in segments.iter().zip([(0.0, 0.5), (0.5, 1.0)]) {
        for (homogeneous, t) in [(segment[0], start), (segment[segment.len() - 1], end)] {
            let point = homogeneous.point * (1.0 / homogeneous.weight);
            let point = Point3D::new(point.x(), point.y(), point.z());
            let expected = nurbs.point_at_parameter(t).unwrap();
            assert!(point.distance_to(expected) < 1.0e-12);
        }
    }
}
