use super::*;
use geo_contracts::{Circle3DConstructor, Ellipse3DConstructor, NurbsCurve3DConstructor};
use geo_core::Direction3D;
use geo_nurbs::NurbsCurve3D;
use geo_primitives::{Circle3D, Ellipse3D};

/// 軸に触れるとみなす距離と、平行とみなす角度の許容誤差
const DISTANCE: f64 = 1.0e-6;
const ANGLE: f64 = 1.0e-8;
/// 1/4 周の Bezier の点と楕円の点を比べる許容誤差
const ARC_TOLERANCE: f64 = 1.0e-12;

fn z() -> Vector3D<f64> {
    Vector3D::new(0.0, 0.0, 1.0)
}

fn origin() -> Point3D<f64> {
    Point3D::new(0.0, 0.0, 0.0)
}

/// 制御点 `points` の 3 次の NURBS 曲線（両端を固定。区間 1 つ）
fn cubic(points: [[f64; 3]; 4], weights: Option<Vec<f64>>) -> CurveRef<f64> {
    let points = points.map(|[x, y, z]| Point3D::new(x, y, z));
    CurveRef::Nurbs(
        <NurbsCurve3D<f64> as NurbsCurve3DConstructor<f64>>::new(
            3,
            vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
            &points,
            weights,
        )
        .unwrap(),
    )
}

fn degenerates_around_z(curve: &CurveRef<f64>) -> bool {
    degenerates(curve, origin(), z(), DISTANCE, ANGLE)
}

#[test]
fn a_profile_away_from_the_axis_does_not_degenerate() {
    let profile = [
        [2.0, 0.0, 0.0],
        [3.0, 0.0, 1.0],
        [2.5, 0.0, 2.0],
        [3.0, 0.0, 3.0],
    ];
    assert!(!degenerates_around_z(&cubic(profile, None)));
    // 角度の許容誤差が 0 でも、接線と回す向きが 0 でなければ縮退としない
    assert!(!degenerates(
        &cubic(profile, None),
        origin(),
        z(),
        DISTANCE,
        0.0
    ));
    assert!(!degenerates_around_z(&cubic(
        profile,
        Some(vec![1.0, 0.7, 1.4, 1.0])
    )));
}

#[test]
fn a_profile_that_crosses_or_touches_the_axis_degenerates() {
    let across = [
        [2.0, 0.0, 0.0],
        [1.0, 0.0, 1.0],
        [-1.0, 0.0, 2.0],
        [-2.0, 0.0, 3.0],
    ];
    assert!(degenerates_around_z(&cubic(across, None)));
    // 制御点の x が 2.25・−0.75・−0.75・2.25 の曲線は、x(t) が t = 1/2 で最小の 0 になり、両端が軸から離れたまま
    // 中ほどで軸に接する
    let touching = [
        [2.25, 0.0, 0.0],
        [-0.75, 0.0, 1.0],
        [-0.75, 0.0, 2.0],
        [2.25, 0.0, 3.0],
    ];
    assert!(degenerates_around_z(&cubic(touching, None)));
}

#[test]
fn a_profile_whose_tangent_turns_along_the_axis_degenerates() {
    // z = 0 の平面の上で、軸のまわりの向き（+y）に進む曲線
    let around = [
        [3.0, -1.0, 0.0],
        [3.0, 0.0, 0.0],
        [3.0, 0.5, 0.0],
        [3.0, 1.0, 0.0],
    ];
    assert!(degenerates_around_z(&cubic(around, None)));
    // 同じ曲線を軸の向きに傾けると、どの点でも回す向きと平行にならない
    let slanted = [
        [3.0, -1.0, 0.0],
        [3.0, 0.0, 1.0],
        [3.0, 0.5, 1.5],
        [3.0, 1.0, 2.0],
    ];
    assert!(!degenerates_around_z(&cubic(slanted, None)));
}

#[test]
fn a_circle_or_an_ellipse_degenerates_when_its_tangent_turns_along_the_axis() {
    let x = Direction3D::from_vector(Vector3D::new(1.0, 0.0, 0.0)).unwrap();
    let y = Direction3D::from_vector(Vector3D::new(0.0, 1.0, 0.0)).unwrap();
    // 平面 x = 5 の上の円・楕円（回す向きと平行にならない）
    let upright = CurveRef::Circle(Circle3D::new(Point3D::new(5.0, 2.0, 0.0), x, 1.0).unwrap());
    let upright_ellipse =
        CurveRef::Ellipse(Ellipse3D::new(Point3D::new(5.0, 2.0, 0.0), 1.5, 0.5, x, y).unwrap());
    assert!(!degenerates_around_z(&upright));
    assert!(!degenerates_around_z(&upright_ellipse));
    // 軸に垂直な平面 z = 0 の上の円（軸から引いた接線の点で、接線が回す向きと平行）
    let flat = CurveRef::Circle(Circle3D::new_xy_plane(Point3D::new(5.0, 0.0, 0.0), 1.0).unwrap());
    assert!(degenerates_around_z(&flat));
    // 軸を囲む円は、軸に触れないが、どの点でも接線が回す向き
    let around = CurveRef::Circle(Circle3D::new_xy_plane(origin(), 2.0).unwrap());
    assert!(degenerates_around_z(&around));
}

#[test]
fn the_quarter_arcs_lie_on_the_ellipse() {
    let center = Vector3D::new(1.0, 2.0, 3.0);
    let (x, y) = (Vector3D::new(2.0, 0.0, 0.0), Vector3D::new(0.0, 0.0, 0.5));
    for (quarter, segment) in quarter_arcs(center, x, y).iter().enumerate() {
        // 有理 2 次の Bezier の t = 1/2 の点は、1/4 周の中ほどの角度の点
        let [a, b, c] = [segment[0], segment[1], segment[2]];
        let numerator = (a.point + b.point * 2.0 + c.point) * 0.25;
        let weight = (a.weight + b.weight * 2.0 + c.weight) * 0.25;
        let angle = std::f64::consts::FRAC_PI_2 * (quarter as f64 + 0.5);
        let expected = center + x * angle.cos() + y * angle.sin();
        assert!((numerator * (1.0 / weight) - expected).length() < ARC_TOLERANCE);
    }
}
