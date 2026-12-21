use super::super::{Brep, EdgeUse, FaceIndex};
use crate::{Point3D, TopoNurbsCurve3D, TopoNurbsSurface3D, TopologyToleranceSettings};
use geo_contracts::{NurbsCurve3DConstructor, NurbsSurface3DConstructor};
use geo_shapes::{CurveRef, SurfaceRef};

/// 試験の表の許容誤差
const TABLE_TOLERANCE: f64 = 1.0e-9;
/// 稜線と頂点の許容誤差（目安はこの半分。つぶれた点の近くの、辺の両側の縁の離れより大きい）
const EDGE_TOLERANCE: f64 = 1.0e-3;
/// つぶれた点の近くの頂点の u（辺の両側の縁は 2 (1 - u)^2 しか離れず、目安の中に収まる）
const NEAR_TIP: f64 = 0.99;
/// (u, v) が、辺の側（v が 0 か 1）にあるとみなす離れ
const SIDE_TOLERANCE: f64 = 1.0e-2;

/// u = 1 の辺が点 (2, 0, 0) につぶれ、つぶれた点の近くで v = 0 と v = 1 の縁がほとんど重なる 2 次の曲面
///
/// v = 0 と v = 1 の縁は (2u, ∓(1 - u)^2, 0) で、つぶれた点の近くでは (1 - u) の 2 乗で近づく。間の線は
/// (1 - u)(1 + u) の高さまでふくらむので、縁の両側は、曲面の上では離れた点になる。
fn thin_tip_surface() -> TopoNurbsSurface3D<f64> {
    let tip = Point3D::new(2.0, 0.0, 0.0);
    let control_points = vec![
        vec![
            Point3D::new(0.0, -1.0, 0.0),
            Point3D::new(0.0, 0.0, 1.0),
            Point3D::new(0.0, 1.0, 0.0),
        ],
        vec![
            Point3D::new(1.0, 0.0, 0.0),
            Point3D::new(1.0, 0.0, 1.0),
            Point3D::new(1.0, 0.0, 0.0),
        ],
        vec![tip; 3],
    ];
    <TopoNurbsSurface3D<f64> as NurbsSurface3DConstructor<f64>>::new(
        2,
        2,
        vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
        vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
        &control_points,
        None,
    )
    .unwrap()
}

/// 3 つの制御点の 2 次の Bezier 曲線（パラメータは 0〜1）
fn quadratic(points: [Point3D<f64>; 3]) -> CurveRef<f64> {
    CurveRef::Nurbs(
        <TopoNurbsCurve3D<f64> as NurbsCurve3DConstructor<f64>>::new(
            2,
            vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
            &points,
            None,
        )
        .unwrap(),
    )
}

/// 面 `face` の初めのループの使用 `position` の、初めか終わりの点の v
fn side_of(brep: &Brep<f64>, face: FaceIndex, position: usize, at_start: bool) -> f64 {
    let face_loop = brep.face_loop(brep.face(face).loops()[0]);
    let edge_use = face_loop.uses()[position];
    let (t0, t1) = brep.edge(edge_use.edge).parameter_range();
    let (start, end) = if edge_use.forward { (t0, t1) } else { (t1, t0) };
    face_loop.parameter_curves()[position]
        .point_at(if at_start { start } else { end })
        .unwrap()
        .y()
}

/// v = 0 の縁を下ってつぶれた点で折り返し、v = 1 の縁を上るループ（つぶれた点の近くの頂点が 2 回出てくる）の面
fn thin_tip_face() -> (Brep<f64>, FaceIndex) {
    let surface = thin_tip_surface();
    let tip = Point3D::new(2.0, 0.0, 0.0);
    let start_side = quadratic([
        Point3D::new(0.0, -1.0, 0.0),
        Point3D::new(1.0, 0.0, 0.0),
        tip,
    ]);
    let end_side = quadratic([
        Point3D::new(0.0, 1.0, 0.0),
        Point3D::new(1.0, 0.0, 0.0),
        tip,
    ]);
    let far_side = quadratic([
        Point3D::new(0.0, -1.0, 0.0),
        Point3D::new(0.0, 0.0, 1.0),
        Point3D::new(0.0, 1.0, 0.0),
    ]);
    let mut brep = Brep::new(TopologyToleranceSettings::new(TABLE_TOLERANCE)).unwrap();
    let mut vertex = |point: Point3D<f64>| brep.add_vertex(point, EDGE_TOLERANCE).unwrap();
    let start_corner = vertex(Point3D::new(0.0, -1.0, 0.0));
    let end_corner = vertex(Point3D::new(0.0, 1.0, 0.0));
    // つぶれた点の近くの頂点は、v = 1 の縁の上の点（v = 0 の縁からも、目安の中）
    let near = vertex(Point3D::new(2.0 * NEAR_TIP, (1.0 - NEAR_TIP).powi(2), 0.0));
    let tip_vertex = vertex(tip);
    let mut edge = |start, end, curve: &CurveRef<f64>, range| {
        brep.add_edge(start, end, curve.clone(), range, EDGE_TOLERANCE)
            .unwrap()
    };
    // v = 0 の縁を、角からつぶれた点の近くの頂点まで、そこからつぶれた点まで
    let along_start = edge(start_corner, near, &start_side, (0.0, NEAR_TIP));
    let start_to_tip = edge(near, tip_vertex, &start_side, (NEAR_TIP, 1.0));
    // v = 1 の縁を、同じように
    let along_end = edge(end_corner, near, &end_side, (0.0, NEAR_TIP));
    let end_to_tip = edge(near, tip_vertex, &end_side, (NEAR_TIP, 1.0));
    let across = edge(start_corner, end_corner, &far_side, (0.0, 1.0));
    let uses = vec![
        EdgeUse {
            edge: along_start,
            forward: true,
        },
        EdgeUse {
            edge: start_to_tip,
            forward: true,
        },
        EdgeUse {
            edge: end_to_tip,
            forward: false,
        },
        EdgeUse {
            edge: along_end,
            forward: false,
        },
        EdgeUse {
            edge: across,
            forward: false,
        },
    ];
    let face = brep
        .add_face(SurfaceRef::Nurbs(surface), true, vec![uses])
        .unwrap();
    (brep, face)
}

/// 近くの頂点の 1 回目（使用 0 の終わりと使用 1 の初め）が v = 0 の側、2 回目（使用 2 の終わりと使用 3 の初め）が
/// v = 1 の側にあることを確かめる
fn assert_sides(brep: &Brep<f64>, face: FaceIndex) {
    // v = 0 の縁から来て、つぶれた点へ向かう 1 回目は v = 0 の側
    assert!(side_of(brep, face, 0, false).abs() < SIDE_TOLERANCE);
    assert!(side_of(brep, face, 1, true).abs() < SIDE_TOLERANCE);
    // つぶれた点から戻り、v = 1 の縁を上る 2 回目は v = 1 の側
    assert!((side_of(brep, face, 2, false) - 1.0).abs() < SIDE_TOLERANCE);
    assert!((side_of(brep, face, 3, true) - 1.0).abs() < SIDE_TOLERANCE);
}

#[test]
fn a_vertex_near_the_tip_is_placed_on_the_side_its_loop_comes_from() {
    let (brep, face) = thin_tip_face();
    assert_sides(&brep, face);
}

#[test]
fn reversing_the_face_keeps_each_use_of_the_vertex_near_the_tip_on_its_side() {
    let (mut brep, face) = thin_tip_face();
    brep.reverse_face(face).unwrap();
    assert_sides(&brep, face);
    brep.reverse_face(face).unwrap();
    assert_sides(&brep, face);
}

#[test]
fn reversing_the_loop_keeps_each_use_of_the_vertex_near_the_tip_on_its_side() {
    let (mut brep, face) = thin_tip_face();
    let face_loop = brep.face(face).loops()[0];
    brep.reverse_loop(face_loop).unwrap();
    // 逆にしたループでは、使用 4 の初めと使用 3 の終わりが 1 回目、使用 2 の初めと使用 1 の終わりが 2 回目
    assert!(side_of(&brep, face, 4, true).abs() < SIDE_TOLERANCE);
    assert!(side_of(&brep, face, 3, false).abs() < SIDE_TOLERANCE);
    assert!((side_of(&brep, face, 2, true) - 1.0).abs() < SIDE_TOLERANCE);
    assert!((side_of(&brep, face, 1, false) - 1.0).abs() < SIDE_TOLERANCE);
    brep.reverse_loop(face_loop).unwrap();
    assert_sides(&brep, face);
}
