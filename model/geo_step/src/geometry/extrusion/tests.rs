use super::*;
use geo_contracts::{
    Circle3DConstructor, Ellipse3DConstructor, NurbsCurve3DConstructor, NurbsCurve3DEvaluation,
};
use geo_core::{Direction3D, Point3D};
use geo_nurbs::NurbsCurve3D;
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

/// 2 次の NURBS 曲線の 2 つの区間を、中のノットの重なり 3（次数 + 1）でつないだ曲線（P2 = P3 でつながる）
fn curve_with_a_full_interior_knot() -> NurbsCurve3D<f64> {
    <NurbsCurve3D<f64> as NurbsCurve3DConstructor<f64>>::new(
        2,
        vec![0.0, 0.0, 0.0, 0.5, 0.5, 0.5, 1.0, 1.0, 1.0],
        &[
            Point3D::new(0.0, 0.0, 0.0),
            Point3D::new(1.0, 1.0, 0.0),
            Point3D::new(2.0, 0.0, 0.0),
            Point3D::new(2.0, 0.0, 0.0),
            Point3D::new(3.0, -1.0, 0.0),
            Point3D::new(4.0, 0.0, 0.0),
        ],
        None,
    )
    .unwrap()
}

#[test]
fn an_interior_knot_of_full_multiplicity_splits_at_its_own_control_points() {
    let curve = curve_with_a_full_interior_knot();
    let segments = bezier_segments(&curve).unwrap();
    let points: Vec<Vec<Vector3D<f64>>> = segments
        .iter()
        .map(|segment| segment.iter().map(|h| h.point).collect())
        .collect();
    assert_eq!(
        points,
        vec![
            vec![
                Vector3D::new(0.0, 0.0, 0.0),
                Vector3D::new(1.0, 1.0, 0.0),
                Vector3D::new(2.0, 0.0, 0.0),
            ],
            vec![
                Vector3D::new(2.0, 0.0, 0.0),
                Vector3D::new(3.0, -1.0, 0.0),
                Vector3D::new(4.0, 0.0, 0.0),
            ],
        ]
    );
    assert!(!degenerates(
        &CurveRef::Nurbs(curve),
        Vector3D::new(0.0, 0.0, 1.0),
        ANGLE
    ));
}

#[test]
fn a_curve_with_many_control_points_splits_into_one_segment_per_knot_span() {
    // 制御点の数に比例する時間で分ける（ノットの重なりを数え直したり、制御点の全体を作り直したりしない）
    let count = 200_000;
    let points: Vec<Point3D<f64>> = (0..count)
        .map(|index| Point3D::new(index as f64, (index % 2) as f64, 0.0))
        .collect();
    let mut knots = vec![0.0];
    knots.extend((0..count).map(|index| index as f64));
    knots.push((count - 1) as f64);
    let curve =
        <NurbsCurve3D<f64> as NurbsCurve3DConstructor<f64>>::new(1, knots, &points, None).unwrap();
    assert_eq!(bezier_segments(&curve).unwrap().len(), count - 1);
    assert!(!degenerates(
        &CurveRef::Nurbs(curve),
        Vector3D::new(0.0, 0.0, 1.0),
        ANGLE
    ));
}

#[test]
fn an_extrusion_is_rejected_when_only_a_later_knot_span_degenerates() {
    let curve = CurveRef::Nurbs(
        <NurbsCurve3D<f64> as NurbsCurve3DConstructor<f64>>::new(
            1,
            vec![2.0, 2.0, 2.25, 5.0, 5.0],
            &[
                Point3D::new(0.0, 0.0, 0.0),
                Point3D::new(1.0, 0.0, 0.0),
                Point3D::new(1.0, 0.0, 2.0),
            ],
            Some(vec![1.0, 2.0, 0.5]),
        )
        .unwrap(),
    );
    // 最初の区間は X 方向、後の区間だけが押し出しと平行な Z 方向。
    assert!(degenerates(&curve, Vector3D::new(0.0, 0.0, 3.0), ANGLE));
    assert!(!degenerates(&curve, Vector3D::new(0.0, 1.0, 3.0), ANGLE));
}
