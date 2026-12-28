use super::*;
use crate::{
    TopoCircle3D, TopoConicalSurface3D, TopoCylindricalSurface3D, TopoEllipse3D,
    TopoInfiniteLine3D, TopoPlane3D, TopoSphericalSurface3D, TopoTorusSurface3D,
};
use geo_contracts::{
    Angle, Circle3DConstructor, Circle3DEvaluation, ConicalSurface3DConstructor,
    CylindricalSurface3DConstructor, Ellipse3DConstructor, InfiniteLine3DConstructor,
    NurbsCurve3DConstructor, NurbsSurface3DConstructor, Plane3DConstructor,
    SphericalSurface3DConstructor, TorusSurface3DConstructor, TorusSurface3DEvaluation,
};
use geo_core::{Direction3D, ToleranceSettings};
use std::f64::consts::{FRAC_PI_4, PI, TAU};

/// 試験の頂点・稜線の許容誤差
const TOLERANCE: f64 = 1.0e-9;

fn tolerances() -> TopologyToleranceSettings<f64> {
    TopologyToleranceSettings::new(TOLERANCE)
}

/// 2 つの頂点の間の直線の稜線を足す
fn line_edge(brep: &mut Brep<f64>, start: VertexIndex, end: VertexIndex) -> EdgeIndex {
    let (from, to) = (brep.vertex(start).point(), brep.vertex(end).point());
    let line = TopoInfiniteLine3D::from_two_points(from, to).unwrap();
    brep.add_edge(
        start,
        end,
        CurveRef::Line(line),
        (0.0, from.distance_to(to)),
        TOLERANCE,
    )
    .unwrap()
}

/// 円 `circle` の 1 周の稜線（始点と終点が同じ頂点）を足す
fn circle_edge(brep: &mut Brep<f64>, circle: TopoCircle3D<f64>) -> EdgeIndex {
    let vertex = brep
        .add_vertex(circle.point_at_parameter(0.0), TOLERANCE)
        .unwrap();
    brep.add_edge(
        vertex,
        vertex,
        CurveRef::Circle(circle),
        (0.0, TAU),
        TOLERANCE,
    )
    .unwrap()
}

/// 中心が (0, 0, `height`)、軸が Z の、半径 `radius` の円
fn horizontal_circle(height: f64, radius: f64) -> TopoCircle3D<f64> {
    TopoCircle3D::new_xy_plane(Point3D::new(0.0, 0.0, height), radius).unwrap()
}

/// 3 点を通る平面
fn plane(a: Point3D<f64>, b: Point3D<f64>, c: Point3D<f64>) -> SurfaceRef<f64> {
    SurfaceRef::Plane(TopoPlane3D::from_three_points(a, b, c).unwrap())
}

fn forward(edge: EdgeIndex) -> EdgeUse {
    EdgeUse {
        edge,
        forward: true,
    }
}

fn backward(edge: EdgeIndex) -> EdgeUse {
    EdgeUse {
        edge,
        forward: false,
    }
}

/// 外向きの面からなる四面体（頂点 0 が原点、1・2・3 が各軸の上）
fn tetrahedron() -> (Brep<f64>, Vec<FaceIndex>) {
    let mut brep = Brep::new(tolerances()).unwrap();
    let p = [
        Point3D::new(0.0, 0.0, 0.0),
        Point3D::new(1.0, 0.0, 0.0),
        Point3D::new(0.0, 1.0, 0.0),
        Point3D::new(0.0, 0.0, 1.0),
    ];
    let v: Vec<VertexIndex> = p
        .iter()
        .map(|&point| brep.add_vertex(point, TOLERANCE).unwrap())
        .collect();
    let e01 = line_edge(&mut brep, v[0], v[1]);
    let e02 = line_edge(&mut brep, v[0], v[2]);
    let e03 = line_edge(&mut brep, v[0], v[3]);
    let e12 = line_edge(&mut brep, v[1], v[2]);
    let e13 = line_edge(&mut brep, v[1], v[3]);
    let e23 = line_edge(&mut brep, v[2], v[3]);
    let faces = vec![
        // 底面（-z）: 0 → 2 → 1
        brep.add_face(
            plane(p[0], p[2], p[1]),
            true,
            vec![vec![forward(e02), backward(e12), backward(e01)]],
        )
        .unwrap(),
        // 側面（-y）: 0 → 1 → 3
        brep.add_face(
            plane(p[0], p[1], p[3]),
            true,
            vec![vec![forward(e01), forward(e13), backward(e03)]],
        )
        .unwrap(),
        // 側面（-x）: 0 → 3 → 2
        brep.add_face(
            plane(p[0], p[3], p[2]),
            true,
            vec![vec![forward(e03), backward(e23), backward(e02)]],
        )
        .unwrap(),
        // 斜めの面: 1 → 2 → 3
        brep.add_face(
            plane(p[1], p[2], p[3]),
            true,
            vec![vec![forward(e12), forward(e23), backward(e13)]],
        )
        .unwrap(),
    ];
    (brep, faces)
}

#[test]
fn two_faces_share_one_edge() {
    let mut brep = Brep::new(tolerances()).unwrap();
    let a = brep
        .add_vertex(Point3D::new(0.0, 0.0, 0.0), TOLERANCE)
        .unwrap();
    let b = brep
        .add_vertex(Point3D::new(1.0, 0.0, 0.0), TOLERANCE)
        .unwrap();
    let c = brep
        .add_vertex(Point3D::new(1.0, 1.0, 0.0), TOLERANCE)
        .unwrap();
    let d = brep
        .add_vertex(Point3D::new(0.0, 1.0, 1.0), TOLERANCE)
        .unwrap();
    let ab = line_edge(&mut brep, a, b);
    let bc = line_edge(&mut brep, b, c);
    let ca = line_edge(&mut brep, c, a);
    let cd = line_edge(&mut brep, c, d);
    let da = line_edge(&mut brep, d, a);
    let points = |index: VertexIndex| brep.vertex(index).point();
    let first_plane = plane(points(a), points(b), points(c));
    let second_plane = plane(points(a), points(c), points(d));
    let first = brep
        .add_face(
            first_plane,
            true,
            vec![vec![forward(ab), forward(bc), forward(ca)]],
        )
        .unwrap();
    let second = brep
        .add_face(
            second_plane,
            true,
            vec![vec![backward(ca), forward(cd), forward(da)]],
        )
        .unwrap();

    let shared = brep.edge(ca);
    assert_eq!(shared.uses().len(), 2);
    assert_eq!(shared.uses()[0].face, first);
    assert_eq!(shared.uses()[1].face, second);
    assert_eq!(shared.uses()[1].position, 0);
    assert!(brep.validate().is_valid());
}

#[test]
fn a_closed_shape_uses_every_edge_twice_in_opposite_directions() {
    let (brep, _) = tetrahedron();

    for edge in 0..brep.edge_count() {
        let uses = brep.edge(EdgeIndex(edge)).uses();
        assert_eq!(uses.len(), 2);
        let forward = |position: usize| {
            let location = uses[position];
            brep.face_loop(location.loop_index).uses()[location.position].forward
        };
        assert_ne!(forward(0), forward(1));
    }
    assert!(brep.validate().is_valid());
}

#[test]
fn a_seam_edge_is_used_twice_by_one_face() {
    // 正方形の面の角から内側へ切れ目の稜線を入れ、行きと帰りで 2 回使う
    let mut brep = Brep::new(tolerances()).unwrap();
    let a = brep
        .add_vertex(Point3D::new(0.0, 0.0, 0.0), TOLERANCE)
        .unwrap();
    let b = brep
        .add_vertex(Point3D::new(1.0, 0.0, 0.0), TOLERANCE)
        .unwrap();
    let c = brep
        .add_vertex(Point3D::new(1.0, 1.0, 0.0), TOLERANCE)
        .unwrap();
    let d = brep
        .add_vertex(Point3D::new(0.0, 1.0, 0.0), TOLERANCE)
        .unwrap();
    let inner = brep
        .add_vertex(Point3D::new(0.5, 0.5, 0.0), TOLERANCE)
        .unwrap();
    let ab = line_edge(&mut brep, a, b);
    let bc = line_edge(&mut brep, b, c);
    let cd = line_edge(&mut brep, c, d);
    let da = line_edge(&mut brep, d, a);
    let slit = line_edge(&mut brep, a, inner);
    let surface = plane(
        Point3D::new(0.0, 0.0, 0.0),
        Point3D::new(1.0, 0.0, 0.0),
        Point3D::new(0.0, 1.0, 0.0),
    );
    let face = brep
        .add_face(
            surface,
            true,
            vec![vec![
                forward(ab),
                forward(bc),
                forward(cd),
                forward(da),
                forward(slit),
                backward(slit),
            ]],
        )
        .unwrap();

    let uses = brep.edge(slit).uses();
    assert_eq!(uses.len(), 2);
    assert!(uses.iter().all(|location| location.face == face));
    assert_eq!((uses[0].position, uses[1].position), (4, 5));
    assert!(brep.validate().is_valid());

    // ループを逆にしても、2 回の使用の位置は、それぞれの使用を指す（使用の並びは、位置の順のまま）
    let face_loop = brep.face(face).loops()[0];
    brep.reverse_loop(face_loop).unwrap();
    let uses = brep.edge(slit).uses();
    assert_eq!((uses[0].position, uses[1].position), (0, 1));
    assert!(brep.validate().disconnected_loops.is_empty());

    // 戻した表も、同じ使用の並びになる
    let restored = Brep::from_records(brep.records(), &ToleranceSettings::standard()).unwrap();
    assert_same_table(&brep, &restored);
}

#[test]
fn a_face_without_loops_needs_a_closed_surface() {
    let mut brep = Brep::new(tolerances()).unwrap();
    let face = brep
        .add_face(
            plane(
                Point3D::new(0.0, 0.0, 0.0),
                Point3D::new(1.0, 0.0, 0.0),
                Point3D::new(0.0, 1.0, 0.0),
            ),
            true,
            Vec::new(),
        )
        .unwrap();

    assert!(brep.face(face).loops().is_empty());
    // 平面は閉じていないため、境界のない面にはならない
    let report = brep.validate();
    assert_eq!(report.faces_without_boundary, vec![face]);
    assert!(!report.is_valid());
}

#[test]
fn a_loop_that_does_not_close_is_reported() {
    let mut brep = Brep::new(tolerances()).unwrap();
    let a = brep
        .add_vertex(Point3D::new(0.0, 0.0, 0.0), TOLERANCE)
        .unwrap();
    let b = brep
        .add_vertex(Point3D::new(1.0, 0.0, 0.0), TOLERANCE)
        .unwrap();
    let c = brep
        .add_vertex(Point3D::new(1.0, 1.0, 0.0), TOLERANCE)
        .unwrap();
    let ab = line_edge(&mut brep, a, b);
    let bc = line_edge(&mut brep, b, c);
    let surface = plane(
        Point3D::new(0.0, 0.0, 0.0),
        Point3D::new(1.0, 0.0, 0.0),
        Point3D::new(0.0, 1.0, 0.0),
    );
    brep.add_face(surface, true, vec![vec![forward(ab), forward(bc)]])
        .unwrap();

    let report = brep.validate();
    assert_eq!(report.disconnected_loops, vec![LoopIndex(0)]);
}

#[test]
fn an_edge_used_three_times_is_not_manifold() {
    let mut brep = Brep::new(tolerances()).unwrap();
    let a = brep
        .add_vertex(Point3D::new(0.0, 0.0, 0.0), TOLERANCE)
        .unwrap();
    let b = brep
        .add_vertex(Point3D::new(1.0, 0.0, 0.0), TOLERANCE)
        .unwrap();
    let ab = line_edge(&mut brep, a, b);
    // 1 本の稜線のまわりに、3 つの三角形の面を付ける
    for apex in [
        Point3D::new(0.5, 1.0, 0.0),
        Point3D::new(0.5, -1.0, 0.0),
        Point3D::new(0.5, 0.0, 1.0),
    ] {
        let c = brep.add_vertex(apex, TOLERANCE).unwrap();
        let bc = line_edge(&mut brep, b, c);
        let ca = line_edge(&mut brep, c, a);
        let surface = plane(
            Point3D::new(0.0, 0.0, 0.0),
            Point3D::new(1.0, 0.0, 0.0),
            apex,
        );
        brep.add_face(
            surface,
            true,
            vec![vec![forward(ab), forward(bc), forward(ca)]],
        )
        .unwrap();
    }

    let report = brep.validate();
    assert_eq!(report.non_manifold_edges, vec![ab]);
}

#[test]
fn elements_must_refer_to_elements_in_the_table() {
    let mut brep = Brep::<f64>::new(tolerances()).unwrap();
    let a = brep
        .add_vertex(Point3D::new(0.0, 0.0, 0.0), TOLERANCE)
        .unwrap();
    let line = TopoInfiniteLine3D::from_two_points(
        Point3D::new(0.0, 0.0, 0.0),
        Point3D::new(1.0, 0.0, 0.0),
    )
    .unwrap();

    assert_eq!(
        brep.add_edge(
            a,
            VertexIndex(1),
            CurveRef::Line(line),
            (0.0, 1.0),
            TOLERANCE
        ),
        Err(BrepError::UnknownVertex)
    );
    let surface = plane(
        Point3D::new(0.0, 0.0, 0.0),
        Point3D::new(1.0, 0.0, 0.0),
        Point3D::new(0.0, 1.0, 0.0),
    );
    assert_eq!(
        brep.add_face(surface.clone(), true, vec![vec![forward(EdgeIndex(0))]]),
        Err(BrepError::UnknownEdge)
    );
    assert_eq!(
        brep.add_face(surface, true, vec![Vec::new()]),
        Err(BrepError::EmptyLoop)
    );
}

#[test]
fn an_edge_needs_a_non_empty_parameter_range() {
    let mut brep = Brep::new(tolerances()).unwrap();
    let a = brep
        .add_vertex(Point3D::new(0.0, 0.0, 0.0), TOLERANCE)
        .unwrap();
    let b = brep
        .add_vertex(Point3D::new(1.0, 0.0, 0.0), TOLERANCE)
        .unwrap();
    let line = TopoInfiniteLine3D::from_two_points(
        Point3D::new(0.0, 0.0, 0.0),
        Point3D::new(1.0, 0.0, 0.0),
    )
    .unwrap();

    assert_eq!(
        brep.add_edge(a, b, CurveRef::Line(line), (1.0, 0.0), TOLERANCE),
        Err(BrepError::InvalidParameterRange)
    );
}

#[test]
fn a_nurbs_edge_range_is_checked_against_the_curve_domain() {
    let curve = <TopoNurbsCurve3D<f64> as NurbsCurve3DConstructor<f64>>::new(
        1,
        vec![2.0, 2.0, 3.0, 3.0],
        &[Point3D::new(0.0, 0.0, 0.0), Point3D::new(2.0, 0.0, 0.0)],
        None,
    )
    .unwrap();
    let mut brep = Brep::new(tolerances()).unwrap();
    let a = brep
        .add_vertex(Point3D::new(0.0, 0.0, 0.0), TOLERANCE)
        .unwrap();
    let b = brep
        .add_vertex(Point3D::new(2.0, 0.0, 0.0), TOLERANCE)
        .unwrap();

    assert_eq!(
        brep.add_edge(a, b, CurveRef::Nurbs(curve.clone()), (1.0, 2.5), TOLERANCE),
        Err(BrepError::InvalidParameterRange)
    );
    let edge = brep
        .add_edge(a, b, CurveRef::Nurbs(curve), (2.0, 3.0), TOLERANCE)
        .unwrap();
    assert_eq!(brep.edge(edge).parameter_range(), (2.0, 3.0));
    assert!(brep.validate().is_valid());
}

#[test]
fn a_nurbs_edge_range_slightly_outside_the_domain_is_clamped() {
    let u_min = 1_000_000.0;
    let u_max = 1_000_001.0;
    let curve = <TopoNurbsCurve3D<f64> as NurbsCurve3DConstructor<f64>>::new(
        1,
        vec![u_min, u_min, u_max, u_max],
        &[Point3D::new(0.0, 0.0, 0.0), Point3D::new(2.0, 0.0, 0.0)],
        None,
    )
    .unwrap();
    let tolerance = CurveRef::<f64>::nurbs_parameter_tolerance_for_domain(u_min, u_max);
    let mut brep = Brep::new(tolerances()).unwrap();
    let a = brep
        .add_vertex(Point3D::new(0.0, 0.0, 0.0), TOLERANCE)
        .unwrap();
    let b = brep
        .add_vertex(Point3D::new(2.0, 0.0, 0.0), TOLERANCE)
        .unwrap();

    let edge = brep
        .add_edge(
            a,
            b,
            CurveRef::Nurbs(curve),
            (u_min - tolerance * 0.5, u_max + tolerance * 0.5),
            TOLERANCE,
        )
        .unwrap();

    assert_eq!(brep.edge(edge).parameter_range(), (u_min, u_max));
}

#[test]
fn a_vertex_off_the_curve_is_reported() {
    // 直線（z = 0）の区間の端から 0.1 離れた頂点
    let line = TopoInfiniteLine3D::from_two_points(
        Point3D::new(0.0, 0.0, 0.0),
        Point3D::new(2.0, 0.0, 0.0),
    )
    .unwrap();
    let mut brep = Brep::new(tolerances()).unwrap();
    let a = brep
        .add_vertex(Point3D::new(0.0, 0.0, 0.1), TOLERANCE)
        .unwrap();
    let b = brep
        .add_vertex(Point3D::new(2.0, 0.0, 0.0), TOLERANCE)
        .unwrap();
    let edge = brep
        .add_edge(a, b, CurveRef::Line(line), (0.0, 2.0), TOLERANCE)
        .unwrap();

    assert_eq!(brep.validate().edges_off_vertices, vec![edge]);

    // 頂点の許容誤差が離れより大きければ、同じ頂点とみなす
    let mut brep = Brep::new(tolerances()).unwrap();
    let a = brep.add_vertex(Point3D::new(0.0, 0.0, 0.1), 0.11).unwrap();
    let b = brep
        .add_vertex(Point3D::new(2.0, 0.0, 0.0), TOLERANCE)
        .unwrap();
    brep.add_edge(a, b, CurveRef::Line(line), (0.0, 2.0), TOLERANCE)
        .unwrap();
    assert!(brep.validate().is_valid());
}

#[test]
fn element_tolerances_are_at_least_the_table_tolerance() {
    let mut brep = Brep::new(TopologyToleranceSettings::new(1.0e-6)).unwrap();
    let a = brep
        .add_vertex(Point3D::new(0.0, 0.0, 0.0), 1.0e-9)
        .unwrap();
    let b = brep
        .add_vertex(Point3D::new(1.0, 0.0, 0.0), 1.0e-3)
        .unwrap();
    let line = TopoInfiniteLine3D::from_two_points(
        Point3D::new(0.0, 0.0, 0.0),
        Point3D::new(1.0, 0.0, 0.0),
    )
    .unwrap();
    brep.add_edge(a, b, CurveRef::Line(line), (0.0, 1.0), 1.0e-9)
        .unwrap();

    // 全体の許容誤差より小さい値は、全体の許容誤差にする（稜線も同じで、頂点はそれ以上のまま）
    assert_eq!(brep.vertex(a).tolerance(), 1.0e-6);
    // 大きい値は、そのまま
    assert_eq!(brep.vertex(b).tolerance(), 1.0e-3);
}

#[test]
fn vertices_are_widened_to_the_tolerance_of_their_edges() {
    let mut brep = Brep::new(tolerances()).unwrap();
    let a = brep
        .add_vertex(Point3D::new(0.0, 0.0, 0.0), TOLERANCE)
        .unwrap();
    let b = brep.add_vertex(Point3D::new(1.0, 0.0, 0.0), 0.5).unwrap();
    let c = brep
        .add_vertex(Point3D::new(1.0, 1.0, 0.0), TOLERANCE)
        .unwrap();
    let line = |from: Point3D<f64>, to: Point3D<f64>| {
        CurveRef::Line(TopoInfiniteLine3D::from_two_points(from, to).unwrap())
    };
    brep.add_edge(
        a,
        b,
        line(Point3D::new(0.0, 0.0, 0.0), Point3D::new(1.0, 0.0, 0.0)),
        (0.0, 1.0),
        0.01,
    )
    .unwrap();
    brep.add_edge(
        b,
        c,
        line(Point3D::new(1.0, 0.0, 0.0), Point3D::new(1.0, 1.0, 0.0)),
        (0.0, 1.0),
        0.02,
    )
    .unwrap();

    // 頂点の許容誤差は、その頂点を使う稜線の許容誤差のうち大きいほう以上
    assert_eq!(brep.vertex(a).tolerance(), 0.01);
    assert_eq!(brep.vertex(c).tolerance(), 0.02);
    // 稜線より大きい頂点の許容誤差は、そのまま
    assert_eq!(brep.vertex(b).tolerance(), 0.5);
}

#[test]
fn a_parameter_curve_is_checked_with_the_edge_tolerance() {
    // 平面から 1e-4 浮いた直線は、許容誤差 1e-9 の稜線ではパラメータ曲線にならず、1e-3 の稜線ならなる
    let surface = plane(
        Point3D::new(0.0, 0.0, 0.0),
        Point3D::new(1.0, 0.0, 0.0),
        Point3D::new(0.0, 1.0, 0.0),
    );
    for (tolerance, accepted) in [(TOLERANCE, false), (1.0e-3, true)] {
        let mut brep = Brep::new(tolerances()).unwrap();
        let corners = [
            Point3D::new(0.0, 0.0, 1.0e-4),
            Point3D::new(1.0, 0.0, 1.0e-4),
            Point3D::new(0.0, 1.0, 1.0e-4),
        ];
        let vertices = corners.map(|point| brep.add_vertex(point, TOLERANCE).unwrap());
        let uses = (0..3)
            .map(|side| {
                let (from, to) = (corners[side], corners[(side + 1) % 3]);
                let edge = brep
                    .add_edge(
                        vertices[side],
                        vertices[(side + 1) % 3],
                        CurveRef::Line(TopoInfiniteLine3D::from_two_points(from, to).unwrap()),
                        (0.0, from.distance_to(to)),
                        tolerance,
                    )
                    .unwrap();
                forward(edge)
            })
            .collect();
        let result = brep.add_face(surface.clone(), true, vec![uses]);
        assert_eq!(result.is_ok(), accepted, "tolerance = {tolerance}");
    }
}

#[test]
fn a_nurbs_edge_may_use_part_of_the_curve() {
    let curve = <TopoNurbsCurve3D<f64> as NurbsCurve3DConstructor<f64>>::new(
        1,
        vec![2.0, 2.0, 3.0, 3.0],
        &[Point3D::new(0.0, 0.0, 0.0), Point3D::new(2.0, 0.0, 0.0)],
        None,
    )
    .unwrap();
    let mut brep = Brep::new(tolerances()).unwrap();
    let a = brep
        .add_vertex(Point3D::new(0.0, 0.0, 0.0), TOLERANCE)
        .unwrap();
    let b = brep
        .add_vertex(Point3D::new(1.0, 0.0, 0.0), TOLERANCE)
        .unwrap();
    brep.add_edge(a, b, CurveRef::Nurbs(curve), (2.0, 2.5), TOLERANCE)
        .unwrap();

    assert!(brep.validate().is_valid());
}

#[test]
fn two_uses_in_the_same_direction_are_reported() {
    // 2 つの三角形が、共有する稜線を同じ向きに使う（面の向きがそろっていない）
    let mut brep = Brep::new(tolerances()).unwrap();
    let a = brep
        .add_vertex(Point3D::new(0.0, 0.0, 0.0), TOLERANCE)
        .unwrap();
    let b = brep
        .add_vertex(Point3D::new(1.0, 0.0, 0.0), TOLERANCE)
        .unwrap();
    let c = brep
        .add_vertex(Point3D::new(1.0, 1.0, 0.0), TOLERANCE)
        .unwrap();
    let d = brep
        .add_vertex(Point3D::new(0.0, 1.0, 1.0), TOLERANCE)
        .unwrap();
    let ab = line_edge(&mut brep, a, b);
    let bc = line_edge(&mut brep, b, c);
    let ca = line_edge(&mut brep, c, a);
    let ad = line_edge(&mut brep, a, d);
    let dc = line_edge(&mut brep, d, c);
    let points = |index: VertexIndex| brep.vertex(index).point();
    let first_plane = plane(points(a), points(b), points(c));
    let second_plane = plane(points(c), points(a), points(d));
    brep.add_face(
        first_plane,
        true,
        vec![vec![forward(ab), forward(bc), forward(ca)]],
    )
    .unwrap();
    brep.add_face(
        second_plane,
        true,
        vec![vec![forward(ca), forward(ad), forward(dc)]],
    )
    .unwrap();

    let report = brep.validate();
    assert_eq!(report.inconsistently_oriented_edges, vec![ca]);
    assert!(!report.is_valid());
}

/// XY 平面（法線 +Z）の上の三角形の面を、頂点 `order` の順に回るループで足す
fn triangle_face(order: [usize; 3], same_sense: bool) -> (Brep<f64>, FaceIndex) {
    let points = [
        Point3D::new(0.0, 0.0, 0.0),
        Point3D::new(1.0, 0.0, 0.0),
        Point3D::new(0.0, 1.0, 0.0),
    ];
    let mut brep = Brep::new(tolerances()).unwrap();
    let vertices = points.map(|point| brep.add_vertex(point, TOLERANCE).unwrap());
    let uses = (0..3)
        .map(|side| {
            forward(line_edge(
                &mut brep,
                vertices[order[side]],
                vertices[order[(side + 1) % 3]],
            ))
        })
        .collect();
    let face = brep
        .add_face(
            plane(points[0], points[1], points[2]),
            same_sense,
            vec![uses],
        )
        .unwrap();
    (brep, face)
}

#[test]
fn a_clockwise_outer_loop_seen_from_the_normal_is_reported() {
    // 法線 +Z の側から見て反時計回り（面がループの左）なら、向きの規則に合う
    let (brep, _) = triangle_face([0, 1, 2], true);
    assert!(brep.validate().is_valid());

    // 時計回り（面がループの右）は、規則に合わない
    let (brep, face) = triangle_face([0, 2, 1], true);
    let report = brep.validate();
    assert_eq!(report.misoriented_faces, vec![face]);
    assert!(!report.is_valid());

    // 面の外向きの法線が曲面の法線と逆（-Z）なら、時計回りが規則に合う
    let (brep, _) = triangle_face([0, 2, 1], false);
    assert!(brep.validate().is_valid());
}

#[test]
fn an_inner_loop_must_turn_the_other_way() {
    let square = |brep: &mut Brep<f64>, size: f64, offset: f64, counterclockwise: bool| {
        let mut corners = [
            Point3D::new(offset, offset, 0.0),
            Point3D::new(offset + size, offset, 0.0),
            Point3D::new(offset + size, offset + size, 0.0),
            Point3D::new(offset, offset + size, 0.0),
        ];
        if !counterclockwise {
            corners.reverse();
        }
        let vertices: Vec<VertexIndex> = corners
            .iter()
            .map(|&point| brep.add_vertex(point, TOLERANCE).unwrap())
            .collect();
        (0..4)
            .map(|side| forward(line_edge(brep, vertices[side], vertices[(side + 1) % 4])))
            .collect::<Vec<_>>()
    };
    let surface = || {
        plane(
            Point3D::new(0.0, 0.0, 0.0),
            Point3D::new(1.0, 0.0, 0.0),
            Point3D::new(0.0, 1.0, 0.0),
        )
    };
    for (hole_counterclockwise, valid) in [(false, true), (true, false)] {
        let mut brep = Brep::new(tolerances()).unwrap();
        let outer = square(&mut brep, 4.0, 0.0, true);
        let hole = square(&mut brep, 1.0, 1.0, hole_counterclockwise);
        let face = brep.add_face(surface(), true, vec![outer, hole]).unwrap();
        assert_eq!(brep.validate().is_valid(), valid);
        assert_eq!(brep.is_face_oriented(face), valid);

        // 内側のループを逆にすると、規則に合うかが入れ替わる
        let hole_loop = brep.face(face).loops()[1];
        let first = brep.face_loop(hole_loop).uses()[0];
        brep.reverse_loop(hole_loop).unwrap();
        assert_eq!(brep.is_face_oriented(face), !valid);
        let reversed = brep.face_loop(hole_loop).uses();
        assert_eq!(reversed[3].edge, first.edge);
        assert_eq!(reversed[3].forward, !first.forward);
        let location = brep.edge(first.edge).uses()[0];
        assert_eq!(location.position, 3);
        assert!(brep.validate().disconnected_loops.is_empty());
    }
}

#[test]
fn a_cylinder_band_has_the_upward_loop_below() {
    // 円柱の帯（z = 0 と z = 1 の円の間）: 下の円は u の正の向き、上の円は負の向きに回る
    let surface = SurfaceRef::Cylinder(
        TopoCylindricalSurface3D::new_standard(Point3D::new(0.0, 0.0, 0.0), 1.0).unwrap(),
    );
    for (bottom_forward, valid) in [(true, true), (false, false)] {
        let mut brep = Brep::new(tolerances()).unwrap();
        let bottom = circle_edge(&mut brep, horizontal_circle(0.0, 1.0));
        let top = circle_edge(&mut brep, horizontal_circle(1.0, 1.0));
        let loops = vec![
            vec![EdgeUse {
                edge: bottom,
                forward: bottom_forward,
            }],
            vec![EdgeUse {
                edge: top,
                forward: !bottom_forward,
            }],
        ];
        let face = brep.add_face(surface.clone(), true, loops).unwrap();
        // 1 周の円のパラメータ曲線は、周期で折り返さずに u が 2π 進む
        let bottom_curve = &brep
            .face_loop(brep.face(face).loops()[0])
            .parameter_curves()[0];
        let (start, end) = (
            bottom_curve.point_at(0.0).unwrap(),
            bottom_curve.point_at(TAU).unwrap(),
        );
        assert!(((end.x() - start.x()).abs() - TAU).abs() < 1.0e-9);
        assert_eq!(brep.validate().is_valid(), valid);
    }
}

#[test]
fn a_cone_face_with_one_loop_lies_on_the_apex_side() {
    // 半頂角 45° の円錐（z = 0 で半径 1、頂点は z = -1）の、z = 0 の円から頂点までの面
    let surface = SurfaceRef::Cone(
        TopoConicalSurface3D::new_standard(
            Point3D::new(0.0, 0.0, 0.0),
            1.0,
            Angle::from_radians(FRAC_PI_4),
        )
        .unwrap(),
    );
    // 面は円より下（v の小さい側）なので、ループは u の負の向き（円を逆向き）に回る
    for (forward, valid) in [(false, true), (true, false)] {
        let mut brep = Brep::new(tolerances()).unwrap();
        let rim = circle_edge(&mut brep, horizontal_circle(0.0, 1.0));
        brep.add_face(
            surface.clone(),
            true,
            vec![vec![EdgeUse { edge: rim, forward }]],
        )
        .unwrap();
        assert_eq!(brep.validate().is_valid(), valid);
    }
}

#[test]
fn a_sphere_cap_may_lie_on_either_side_of_its_loop() {
    // 球の緯線の円 1 つで囲む面は、北の側も南の側も閉じた面になる
    let surface = SurfaceRef::Sphere(
        TopoSphericalSurface3D::new_standard(Point3D::new(0.0, 0.0, 0.0), 2.0).unwrap(),
    );
    let height: f64 = 1.0;
    let radius = (4.0 - height * height).sqrt();
    for forward in [true, false] {
        let mut brep = Brep::new(tolerances()).unwrap();
        let latitude = circle_edge(&mut brep, horizontal_circle(height, radius));
        brep.add_face(
            surface.clone(),
            true,
            vec![vec![EdgeUse {
                edge: latitude,
                forward,
            }]],
        )
        .unwrap();
        assert!(brep.validate().is_valid());
    }
}

#[test]
fn an_edge_without_an_exact_parameter_curve_is_refused() {
    // 円柱の軸に傾いた円は、円柱の上の正確なパラメータ曲線にならない（当てはめは別に行う）
    let surface = SurfaceRef::Cylinder(
        TopoCylindricalSurface3D::new_standard(Point3D::new(0.0, 0.0, 0.0), 1.0).unwrap(),
    );
    let tilted = TopoCircle3D::new(
        Point3D::new(0.0, 0.0, 0.0),
        Direction3D::from_vector(crate::Vector3D::new(0.0, 1.0, 1.0)).unwrap(),
        1.0,
    )
    .unwrap();
    let mut brep = Brep::new(tolerances()).unwrap();
    let edge = circle_edge(&mut brep, tilted);

    assert_eq!(
        brep.add_face(surface, true, vec![vec![forward(edge)]]),
        Err(BrepError::NoParameterCurve)
    );
}

/// 中心が原点・軸が Z の半径 2 の円柱と、それを斜めに切る楕円の 1 周の稜線（正確な形にならず、パラメータ
/// 曲線を当てはめる。稜線の許容誤差は 1e-6）
fn cylinder_with_an_ellipse() -> (SurfaceRef<f64>, Brep<f64>, EdgeIndex) {
    let surface = SurfaceRef::Cylinder(
        TopoCylindricalSurface3D::new_standard(Point3D::new(0.0, 0.0, 0.0), 2.0).unwrap(),
    );
    let direction = |x, y, z| Direction3D::from_vector(crate::Vector3D::new(x, y, z)).unwrap();
    let ellipse = CurveRef::Ellipse(
        TopoEllipse3D::new(
            Point3D::new(0.0, 0.0, 1.0),
            2.0 * 2.0_f64.sqrt(),
            2.0,
            direction(1.0, 0.0, -1.0),
            direction(1.0, 0.0, 1.0),
        )
        .unwrap(),
    );
    // 当てはめが目安（稜線の許容誤差の半分）に収まる、稜線と頂点の許容誤差
    const EDGE_TOLERANCE: f64 = 1.0e-6;
    let mut brep = Brep::new(tolerances()).unwrap();
    let vertex = brep
        .add_vertex(ellipse.point_at_parameter(0.0), EDGE_TOLERANCE)
        .unwrap();
    let edge = brep
        .add_edge(vertex, vertex, ellipse, (0.0, TAU), EDGE_TOLERANCE)
        .unwrap();
    (surface, brep, edge)
}

#[test]
fn a_known_parameter_curve_gives_the_same_face_as_making_it() {
    let (surface, mut made, edge) = cylinder_with_an_ellipse();
    let mut reused = made.clone();
    let face = made
        .add_face(surface.clone(), true, vec![vec![forward(edge)]])
        .unwrap();
    let known = |_: EdgeIndex, built: &BrepEdge<f64>| {
        ParameterCurve::with_deviation(
            &surface,
            built.curve(),
            built.parameter_range(),
            built.tolerance() * 0.5,
        )
    };
    let reused_face = reused
        .add_face_with(surface.clone(), true, vec![vec![forward(edge)]], known)
        .unwrap();

    let curve = |brep: &Brep<f64>, face: FaceIndex| {
        brep.face_loop(brep.face(face).loops()[0])
            .parameter_curves()[0]
            .clone()
    };
    let (made_curve, reused_curve) = (curve(&made, face), curve(&reused, reused_face));
    assert!(matches!(made_curve, ParameterCurve::Nurbs(_)));
    for t in [0.0, 1.0, TAU] {
        assert_eq!(made_curve.point_at(t), reused_curve.point_at(t));
    }
}

#[test]
fn a_known_parameter_curve_outside_half_the_edge_tolerance_is_refused() {
    let (surface, mut brep, edge) = cylinder_with_an_ellipse();
    // 作れる組でも、渡したずれが目安を超えれば、パラメータ曲線を作れないとする
    let known = |_: EdgeIndex, built: &BrepEdge<f64>| {
        ParameterCurve::with_deviation(
            &surface,
            built.curve(),
            built.parameter_range(),
            built.tolerance() * 0.5,
        )
        .map(|(curve, _)| (curve, built.tolerance()))
    };

    assert_eq!(
        brep.add_face_with(surface.clone(), true, vec![vec![forward(edge)]], known),
        Err(BrepError::NoParameterCurve)
    );
}

/// 円の上の点 `point` の、円のパラメータ（角度）
fn angle_on(circle: &TopoCircle3D<f64>, point: Point3D<f64>) -> f64 {
    use geo_contracts::Circle3DProperties;
    let offset = point - circle.center();
    let x = circle.ref_direction().as_vector();
    let y = circle.axis().as_vector().cross(x);
    offset.dot(y).atan2(offset.dot(x))
}

/// 円 `circle` の上の、頂点 `from` から `to` までの短い方の円弧の稜線を足し、`from` から `to` へ進む使用を返す
fn arc_use(
    brep: &mut Brep<f64>,
    circle: TopoCircle3D<f64>,
    from: VertexIndex,
    to: VertexIndex,
) -> EdgeUse {
    let start = angle_on(&circle, brep.vertex(from).point());
    let end = angle_on(&circle, brep.vertex(to).point());
    let mut delta = end - start;
    if delta > PI {
        delta -= TAU;
    } else if delta <= -PI {
        delta += TAU;
    }
    if delta > 0.0 {
        let edge = brep
            .add_edge(
                from,
                to,
                CurveRef::Circle(circle),
                (start, start + delta),
                TOLERANCE,
            )
            .unwrap();
        forward(edge)
    } else {
        let edge = brep
            .add_edge(
                to,
                from,
                CurveRef::Circle(circle),
                (end, end - delta),
                TOLERANCE,
            )
            .unwrap();
        backward(edge)
    }
}

#[test]
fn a_circle_edge_may_not_go_around_more_than_once() {
    let mut brep = Brep::new(tolerances()).unwrap();
    let circle = horizontal_circle(0.0, 1.0);
    let vertex = brep
        .add_vertex(circle.point_at_parameter(0.0), TOLERANCE)
        .unwrap();

    assert_eq!(
        brep.add_edge(
            vertex,
            vertex,
            CurveRef::Circle(circle),
            (0.0, 2.0 * TAU),
            TOLERANCE
        ),
        Err(BrepError::InvalidParameterRange)
    );
}

#[test]
fn a_sphere_lune_wider_than_half_a_turn_turns_the_right_way_at_the_poles() {
    // 南極から北極への経線（u = 3.5）と、北極から南極への経線（u = 0.1）で囲む、幅 3.4（> π）の月形の面。
    // ループを逆にした、残りの幅 2.88 の月形の面も正しい
    let surface = SurfaceRef::Sphere(
        TopoSphericalSurface3D::new_standard(Point3D::new(0.0, 0.0, 0.0), 1.0).unwrap(),
    );
    let meridian = |u: f64| {
        TopoCircle3D::new(
            Point3D::new(0.0, 0.0, 0.0),
            Direction3D::from_vector(crate::Vector3D::new(-u.sin(), u.cos(), 0.0)).unwrap(),
            1.0,
        )
        .unwrap()
    };
    for reversed in [false, true] {
        let mut brep = Brep::new(tolerances()).unwrap();
        let south = brep
            .add_vertex(Point3D::new(0.0, 0.0, -1.0), TOLERANCE)
            .unwrap();
        let north = brep
            .add_vertex(Point3D::new(0.0, 0.0, 1.0), TOLERANCE)
            .unwrap();
        let mut half = |u: f64, from: VertexIndex, to: VertexIndex| {
            // 赤道の点を通る、極から極までの半周
            let circle = meridian(u);
            let equator = angle_on(&circle, Point3D::new(u.cos(), u.sin(), 0.0));
            let range = (equator - PI / 2.0, equator + PI / 2.0);
            let starts_at_north = circle.point_at_parameter(range.0).z() > 0.0;
            let (start, end) = if starts_at_north {
                (north, south)
            } else {
                (south, north)
            };
            let edge = brep
                .add_edge(start, end, CurveRef::Circle(circle), range, TOLERANCE)
                .unwrap();
            EdgeUse {
                edge,
                forward: start == from && end == to,
            }
        };
        let loop_uses = if reversed {
            vec![half(0.1, south, north), half(3.5, north, south)]
        } else {
            vec![half(3.5, south, north), half(0.1, north, south)]
        };
        brep.add_face(surface.clone(), true, vec![loop_uses])
            .unwrap();
        assert!(brep.validate().is_valid(), "reversed = {reversed}");
    }
}

#[test]
fn a_hole_in_a_torus_may_be_the_only_loop() {
    // トーラスの (u, v) の四角（u = 0〜1、v = -0.3〜0.3）を囲むループ。反時計回りなら四角の面、
    // 時計回りなら、四角を除いたトーラスの残りの面で、どちらも正しい
    let torus = TopoTorusSurface3D::new_standard(Point3D::new(0.0, 0.0, 0.0), 3.0, 1.0).unwrap();
    let surface = SurfaceRef::Torus(torus.clone());
    let parallel = |v: f64| {
        TopoCircle3D::new_xy_plane(Point3D::new(0.0, 0.0, v.sin()), 3.0 + v.cos()).unwrap()
    };
    let tube = |u: f64| {
        TopoCircle3D::new(
            Point3D::new(3.0 * u.cos(), 3.0 * u.sin(), 0.0),
            Direction3D::from_vector(crate::Vector3D::new(-u.sin(), u.cos(), 0.0)).unwrap(),
            1.0,
        )
        .unwrap()
    };
    for counterclockwise in [true, false] {
        let mut brep = Brep::new(tolerances()).unwrap();
        let corner = |brep: &mut Brep<f64>, u: f64, v: f64| {
            brep.add_vertex(torus.point_at_uv(u, v), TOLERANCE).unwrap()
        };
        let a = corner(&mut brep, 0.0, -0.3);
        let b = corner(&mut brep, 1.0, -0.3);
        let c = corner(&mut brep, 1.0, 0.3);
        let d = corner(&mut brep, 0.0, 0.3);
        let mut uses = vec![
            arc_use(&mut brep, parallel(-0.3), a, b),
            arc_use(&mut brep, tube(1.0), b, c),
            arc_use(&mut brep, parallel(0.3), c, d),
            arc_use(&mut brep, tube(0.0), d, a),
        ];
        if !counterclockwise {
            uses.reverse();
            for edge_use in &mut uses {
                edge_use.forward = !edge_use.forward;
            }
        }
        brep.add_face(surface.clone(), true, vec![uses]).unwrap();
        assert!(
            brep.validate().is_valid(),
            "counterclockwise = {counterclockwise}"
        );
    }
}

#[test]
fn a_loop_through_the_cone_apex_is_checked_from_any_starting_use() {
    // 半頂角 45° の円錐（z = 0 で半径 1、頂点は z = -1）の、頂点までの母線 2 本と底の円弧で囲む、幅 `width` の扇形
    let surface = SurfaceRef::Cone(
        TopoConicalSurface3D::new_standard(
            Point3D::new(0.0, 0.0, 0.0),
            1.0,
            Angle::from_radians(FRAC_PI_4),
        )
        .unwrap(),
    );
    let rim = horizontal_circle(0.0, 1.0);
    // 幅が π を超える扇形も確かめる
    for width in [1.0, 5.0] {
        for reversed in [false, true] {
            // ループの初めの使用を、頂点から始まらない 2 通りと、頂点から始まる 1 通りにずらす
            for rotation in 0..3 {
                let mut brep = Brep::new(tolerances()).unwrap();
                let rim0 = brep
                    .add_vertex(rim.point_at_parameter(0.0), TOLERANCE)
                    .unwrap();
                let rim1 = brep
                    .add_vertex(rim.point_at_parameter(width), TOLERANCE)
                    .unwrap();
                let apex = brep
                    .add_vertex(Point3D::new(0.0, 0.0, -1.0), TOLERANCE)
                    .unwrap();
                let down = line_edge(&mut brep, rim0, apex);
                let up = line_edge(&mut brep, apex, rim1);
                let arc = brep
                    .add_edge(rim0, rim1, CurveRef::Circle(rim), (0.0, width), TOLERANCE)
                    .unwrap();
                // (u, v) で反時計回り: 母線を下り、母線を上り、底の円弧を戻る。逆にしたものは規則に合わない
                let mut uses = if reversed {
                    vec![forward(arc), backward(up), backward(down)]
                } else {
                    vec![forward(down), forward(up), backward(arc)]
                };
                uses.rotate_left(rotation);
                let face = brep.add_face(surface.clone(), true, vec![uses]).unwrap();
                let report = brep.validate();
                let case = format!("width = {width}, reversed = {reversed}, rotation = {rotation}");
                assert_eq!(report.is_valid(), !reversed, "{case}");
                if reversed {
                    assert_eq!(report.misoriented_faces, vec![face], "{case}");
                }
            }
        }
    }
}

#[test]
fn the_table_tolerance_must_be_positive_and_finite() {
    for tolerance in [0.0, -1.0e-6, f64::NAN, f64::INFINITY] {
        assert_eq!(
            Brep::new(TopologyToleranceSettings::new(tolerance)).err(),
            Some(BrepError::InvalidTolerance),
            "tolerance = {tolerance}"
        );
    }
}

#[test]
fn element_tolerances_must_be_finite() {
    // z = 5 にある X 軸まわりの円は、z = 0 の平面の上にない。無限大の許容誤差で面を作れないようにする
    let mut brep = Brep::new(tolerances()).unwrap();
    let tilted = TopoCircle3D::new(
        Point3D::new(0.0, 0.0, 5.0),
        Direction3D::from_vector(crate::Vector3D::new(1.0, 0.0, 0.0)).unwrap(),
        1.0,
    )
    .unwrap();
    for tolerance in [f64::INFINITY, f64::NAN] {
        assert_eq!(
            brep.add_vertex(tilted.point_at_parameter(0.0), tolerance),
            Err(BrepError::InvalidTolerance),
            "tolerance = {tolerance}"
        );
    }
    let vertex = brep
        .add_vertex(tilted.point_at_parameter(0.0), TOLERANCE)
        .unwrap();
    for tolerance in [f64::INFINITY, f64::NAN] {
        assert_eq!(
            brep.add_edge(
                vertex,
                vertex,
                CurveRef::Circle(tilted),
                (0.0, TAU),
                tolerance
            ),
            Err(BrepError::InvalidTolerance),
            "tolerance = {tolerance}"
        );
    }
}

#[test]
fn a_shell_of_all_faces_of_a_closed_shape_is_closed() {
    let (mut brep, faces) = tetrahedron();
    let shell = brep.add_shell(faces.clone()).unwrap();
    assert_eq!(brep.shell(shell).faces(), faces.as_slice());
    assert!(brep.is_shell_closed(shell));

    // 面が欠けると、1 回しか使われない稜線が残る
    let open = brep.add_shell(faces[..3].to_vec()).unwrap();
    assert!(!brep.is_shell_closed(open));

    let solid = brep.add_solid(vec![shell]).unwrap();
    assert_eq!(brep.solid(solid).shells(), &[shell]);
}

#[test]
fn shells_and_solids_must_refer_to_elements_in_the_table_once() {
    let (mut brep, faces) = tetrahedron();
    assert_eq!(brep.add_shell(Vec::new()), Err(BrepError::EmptyShell));
    assert_eq!(
        brep.add_shell(vec![FaceIndex(faces.len())]),
        Err(BrepError::UnknownFace)
    );
    assert_eq!(
        brep.add_shell(vec![faces[0], faces[0]]),
        Err(BrepError::DuplicateFace)
    );
    let shell = brep.add_shell(faces).unwrap();
    assert_eq!(brep.add_solid(Vec::new()), Err(BrepError::EmptySolid));
    assert_eq!(
        brep.add_solid(vec![ShellIndex(1)]),
        Err(BrepError::UnknownShell)
    );
    assert_eq!(
        brep.add_solid(vec![shell, shell]),
        Err(BrepError::DuplicateShell)
    );
}

#[test]
fn reversing_a_face_flips_its_normal_and_its_orientation_check() {
    let (mut brep, face) = triangle_face([0, 2, 1], true);
    assert_eq!(brep.validate().misoriented_faces, vec![face]);
    brep.reverse_face(face).unwrap();
    assert!(!brep.face(face).same_sense());
    assert!(brep.validate().is_valid());
}

#[test]
fn canonical_order_follows_the_shells() {
    let (mut brep, faces) = tetrahedron();
    // シェルの面を逆の順に並べる
    let reversed: Vec<FaceIndex> = faces.iter().rev().copied().collect();
    let shell = brep.add_shell(reversed.clone()).unwrap();
    let mut kept = reversed.clone();
    let ordered = brep.into_canonical_order(&mut kept);

    // 面はシェルの順に並び、外で持っている番号は並べた後の番号になる
    assert_eq!(kept, (0..faces.len()).map(FaceIndex).collect::<Vec<_>>());
    assert_eq!(
        ordered.shell(shell).faces(),
        &(0..faces.len()).map(FaceIndex).collect::<Vec<_>>()[..]
    );
    // 並べた後も、要素どうしの参照が保たれる
    for face in 0..ordered.face_count() {
        for &loop_index in ordered.face(FaceIndex(face)).loops() {
            assert_eq!(ordered.face_loop(loop_index).face(), FaceIndex(face));
        }
    }
    // 稜線の初めての使用は、並べた後の初めの面の初めのループ
    assert_eq!(ordered.edge(EdgeIndex(0)).uses()[0].face, FaceIndex(0));
    assert!(ordered.is_shell_closed(shell));
    assert!(ordered.validate().is_valid());

    // 同じ表からは同じ並びになる
    let again = ordered.clone().into_canonical_order(&mut []);
    for edge in 0..ordered.edge_count() {
        let (a, b) = (ordered.edge(EdgeIndex(edge)), again.edge(EdgeIndex(edge)));
        assert_eq!((a.start(), a.end()), (b.start(), b.end()));
    }
}

#[test]
fn a_face_with_three_loops_around_the_axis_is_not_readable() {
    // 円柱の帯（2 つの円が逆向きに 1 回ずつまわる）は扱える。3 つ目の円を足すと扱えない
    let surface = SurfaceRef::Cylinder(
        TopoCylindricalSurface3D::new_standard(Point3D::new(0.0, 0.0, 0.0), 1.0).unwrap(),
    );
    let mut brep = Brep::new(tolerances()).unwrap();
    let bottom = circle_edge(&mut brep, horizontal_circle(0.0, 1.0));
    let middle = circle_edge(&mut brep, horizontal_circle(1.0, 1.0));
    let top = circle_edge(&mut brep, horizontal_circle(2.0, 1.0));
    let band = brep
        .add_face(
            surface.clone(),
            true,
            vec![vec![forward(bottom)], vec![backward(top)]],
        )
        .unwrap();
    assert!(brep.has_readable_winding(band));
    let three = brep
        .add_face(
            surface,
            true,
            vec![
                vec![forward(bottom)],
                vec![backward(middle)],
                vec![backward(top)],
            ],
        )
        .unwrap();
    assert!(!brep.has_readable_winding(three));

    // 周期のない平面の三角形は扱える
    let (triangle, face) = triangle_face([0, 1, 2], true);
    assert!(triangle.has_readable_winding(face));
}

/// 表 `a` と `b` が、同じ中身（番号・向き）と同じパラメータ曲線を持つことを確かめる
fn assert_same_table(a: &Brep<f64>, b: &Brep<f64>) {
    let (ra, rb) = (a.records(), b.records());
    assert_eq!(ra.tolerance, rb.tolerance);
    assert_eq!(ra.vertices, rb.vertices);
    assert_eq!(ra.edges.len(), rb.edges.len());
    for edge in 0..a.edge_count() {
        assert_eq!(
            a.edge(EdgeIndex(edge)).uses(),
            b.edge(EdgeIndex(edge)).uses()
        );
    }
    for (ea, eb) in ra.edges.iter().zip(&rb.edges) {
        assert_eq!(
            (ea.start, ea.end, ea.parameter_range, ea.tolerance),
            (eb.start, eb.end, eb.parameter_range, eb.tolerance)
        );
        let (t0, t1) = ea.parameter_range;
        for t in [t0, (t0 + t1) / 2.0, t1] {
            assert_eq!(
                ea.curve.point_at_parameter(t),
                eb.curve.point_at_parameter(t)
            );
        }
    }
    assert_eq!(ra.faces.len(), rb.faces.len());
    for (fa, fb) in ra.faces.iter().zip(&rb.faces) {
        assert_eq!((fa.same_sense, &fa.loops), (fb.same_sense, &fb.loops));
    }
    assert_eq!((&ra.shells, &ra.solids), (&rb.shells, &rb.solids));
    // パラメータ曲線は、戻すときに作り直しても同じになる
    for face in 0..a.face_count() {
        let (face_a, face_b) = (a.face(FaceIndex(face)), b.face(FaceIndex(face)));
        for (&loop_a, &loop_b) in face_a.loops().iter().zip(face_b.loops()) {
            let (loop_a, loop_b) = (a.face_loop(loop_a), b.face_loop(loop_b));
            for ((curve_a, curve_b), edge_use) in loop_a
                .parameter_curves()
                .iter()
                .zip(loop_b.parameter_curves())
                .zip(loop_a.uses())
            {
                let (t0, t1) = a.edge(edge_use.edge).parameter_range();
                for t in [t0, (t0 + t1) / 2.0, t1] {
                    assert_eq!(curve_a.point_at(t), curve_b.point_at(t));
                }
            }
        }
    }
}

#[test]
fn a_table_is_restored_from_its_records() {
    // 四面体の閉じたシェルの立体（面を 1 つ裏返して戻し、ループを逆にした向きも含む）
    let (mut brep, faces) = tetrahedron();
    brep.reverse_face(faces[1]).unwrap();
    brep.reverse_face(faces[1]).unwrap();
    let shell = brep.add_shell(faces.clone()).unwrap();
    brep.add_solid(vec![shell]).unwrap();
    let mut indices = faces;
    let brep = brep.into_canonical_order(&mut indices);

    let restored = Brep::from_records(brep.records(), &ToleranceSettings::standard()).unwrap();
    assert_same_table(&brep, &restored);
    assert!(restored.validate().is_valid());
    assert!(restored.is_shell_closed(ShellIndex(0)));

    // 継ぎ目のある円柱の帯（周期で動かしたパラメータ曲線を含む）
    let surface = SurfaceRef::Cylinder(
        TopoCylindricalSurface3D::new_standard(Point3D::new(0.0, 0.0, 0.0), 1.0).unwrap(),
    );
    let mut band = Brep::new(tolerances()).unwrap();
    let bottom = circle_edge(&mut band, horizontal_circle(0.0, 1.0));
    let top = circle_edge(&mut band, horizontal_circle(1.0, 1.0));
    band.add_face(
        surface,
        false,
        vec![vec![backward(bottom)], vec![forward(top)]],
    )
    .unwrap();
    let restored = Brep::from_records(band.records(), &ToleranceSettings::standard()).unwrap();
    assert_same_table(&band, &restored);
}

#[test]
fn broken_records_are_refused() {
    let (brep, _) = tetrahedron();
    let records = brep.records();

    let mut broken = records.clone();
    broken.vertices[0].point = Point3D::new(f64::NAN, 0.0, 0.0);
    assert_eq!(
        Brep::from_records(broken, &ToleranceSettings::standard()).err(),
        Some(BrepError::InvalidPoint)
    );

    let mut broken = records.clone();
    broken.edges[0].start = 99;
    assert_eq!(
        Brep::from_records(broken, &ToleranceSettings::standard()).err(),
        Some(BrepError::UnknownVertex)
    );

    let mut broken = records.clone();
    broken.edges[0].parameter_range = (0.0, f64::NAN);
    assert_eq!(
        Brep::from_records(broken, &ToleranceSettings::standard()).err(),
        Some(BrepError::InvalidParameterRange)
    );

    let mut broken = records.clone();
    broken.faces[0].loops[0][0].0 = 99;
    assert_eq!(
        Brep::from_records(broken, &ToleranceSettings::standard()).err(),
        Some(BrepError::UnknownEdge)
    );

    let mut broken = records.clone();
    broken.shells.push(Vec::new());
    assert_eq!(
        Brep::from_records(broken, &ToleranceSettings::standard()).err(),
        Some(BrepError::EmptyShell)
    );

    let mut broken = records;
    broken.tolerance = -1.0;
    assert_eq!(
        Brep::from_records(broken, &ToleranceSettings::standard()).err(),
        Some(BrepError::InvalidTolerance)
    );
}

/// xy の 3 次の B-spline `profile`（ノット `knots`）を、z の方向に 0〜1 押し出した NURBS 曲面と、z = 0・1 の
/// 断面の曲線
fn extruded(
    profile: &[Point3D<f64>],
    knots: &[f64],
) -> (
    SurfaceRef<f64>,
    TopoNurbsCurve3D<f64>,
    TopoNurbsCurve3D<f64>,
) {
    let lifted = |z: f64| -> Vec<Point3D<f64>> {
        profile
            .iter()
            .map(|point| Point3D::new(point.x(), point.y(), z))
            .collect()
    };
    let control_points: Vec<Vec<Point3D<f64>>> = profile
        .iter()
        .map(|point| vec![*point, Point3D::new(point.x(), point.y(), 1.0)])
        .collect();
    let surface = <crate::TopoNurbsSurface3D<f64> as NurbsSurface3DConstructor<f64>>::new(
        3,
        1,
        knots.to_vec(),
        vec![0.0, 0.0, 1.0, 1.0],
        &control_points,
        None,
    )
    .unwrap();
    let section = |z: f64| {
        <TopoNurbsCurve3D<f64> as NurbsCurve3DConstructor<f64>>::new(
            3,
            knots.to_vec(),
            &lifted(z),
            None,
        )
        .unwrap()
    };
    (SurfaceRef::Nurbs(surface), section(0.0), section(1.0))
}

#[test]
fn a_face_on_a_nurbs_surface_has_fitted_parameter_curves() {
    let profile = [
        Point3D::new(0.0, 0.0, 0.0),
        Point3D::new(1.0, 2.0, 0.0),
        Point3D::new(3.0, -1.0, 0.0),
        Point3D::new(4.0, 1.0, 0.0),
    ];
    let (surface, bottom, top) = extruded(&profile, &[0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0]);
    let mut brep = Brep::new(tolerances()).unwrap();
    let corners: Vec<VertexIndex> = [
        Point3D::new(0.0, 0.0, 0.0),
        Point3D::new(4.0, 1.0, 0.0),
        Point3D::new(4.0, 1.0, 1.0),
        Point3D::new(0.0, 0.0, 1.0),
    ]
    .into_iter()
    .map(|point| brep.add_vertex(point, TOLERANCE).unwrap())
    .collect();
    let bottom = brep
        .add_edge(
            corners[0],
            corners[1],
            CurveRef::Nurbs(bottom),
            (0.0, 1.0),
            TOLERANCE,
        )
        .unwrap();
    let right = line_edge(&mut brep, corners[1], corners[2]);
    let top = brep
        .add_edge(
            corners[3],
            corners[2],
            CurveRef::Nurbs(top),
            (0.0, 1.0),
            TOLERANCE,
        )
        .unwrap();
    let left = line_edge(&mut brep, corners[3], corners[0]);

    // (u, v) で (0, 0) → (1, 0) → (1, 1) → (0, 1) と回る、反時計回りのループ
    let face = brep
        .add_face(
            surface,
            true,
            vec![vec![
                forward(bottom),
                forward(right),
                backward(top),
                forward(left),
            ]],
        )
        .unwrap();
    assert!(brep.is_face_oriented(face));
    let face_loop = brep.face_loop(brep.face(face).loops()[0]);
    for (&edge_use, curve) in face_loop.uses().iter().zip(face_loop.parameter_curves()) {
        let edge = brep.edge(edge_use.edge);
        let (t0, t1) = edge.parameter_range();
        for fraction in [0.0, 0.31, 0.5, 0.77, 1.0] {
            let t = t0 + (t1 - t0) * fraction;
            let uv = curve.point_at(t).unwrap();
            let on_surface = brep
                .face(face)
                .surface()
                .point_at_uv(uv.x(), uv.y())
                .unwrap();
            assert!(on_surface.distance_to(edge.curve().point_at_parameter(t)) <= TOLERANCE);
        }
    }
}

#[test]
fn a_loop_across_the_seam_of_a_closed_nurbs_surface_is_refused() {
    // 両端の制御点が重なる、閉じた断面
    let profile = [
        Point3D::new(1.0, 0.0, 0.0),
        Point3D::new(1.0, 1.0, 0.0),
        Point3D::new(-1.0, 1.0, 0.0),
        Point3D::new(-1.0, -1.0, 0.0),
        Point3D::new(1.0, -1.0, 0.0),
        Point3D::new(1.0, 0.0, 0.0),
    ];
    let knots = [0.0, 0.0, 0.0, 0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0, 1.0, 1.0, 1.0];
    let (surface, bottom, top) = extruded(&profile, &knots);
    let mut brep = Brep::new(tolerances()).unwrap();
    let lower = brep
        .add_vertex(Point3D::new(1.0, 0.0, 0.0), TOLERANCE)
        .unwrap();
    let upper = brep
        .add_vertex(Point3D::new(1.0, 0.0, 1.0), TOLERANCE)
        .unwrap();
    let bottom = brep
        .add_edge(lower, lower, CurveRef::Nurbs(bottom), (0.0, 1.0), TOLERANCE)
        .unwrap();
    let top = brep
        .add_edge(upper, upper, CurveRef::Nurbs(top), (0.0, 1.0), TOLERANCE)
        .unwrap();
    let seam = line_edge(&mut brep, lower, upper);

    // 継ぎ目の稜線は、(u, v) の片側の端にしか写らないので、ループが (u, v) でつながらない
    assert_eq!(
        brep.add_face(
            surface,
            true,
            vec![vec![
                forward(bottom),
                forward(seam),
                backward(top),
                backward(seam)
            ]],
        )
        .err(),
        Some(BrepError::ParameterCurveGap)
    );
}

#[test]
fn periodic_extrusion_band_closes_at_the_seam_and_requires_opposite_windings() {
    let mut brep = Brep::new(tolerances()).unwrap();
    let base = horizontal_circle(0.0, 2.0);
    let top_circle = TopoCircle3D::new_xy_plane(Point3D::new(1.0, 0.0, 3.0), 2.0).unwrap();
    let bottom = circle_edge(&mut brep, base);
    let top = circle_edge(&mut brep, top_circle);
    let surface = SurfaceRef::Extrusion(
        geo_shapes::ExtrusionSurface3D::new(
            CurveRef::Circle(base),
            geo_core::Vector3D::new(1.0, 0.0, 3.0),
        )
        .unwrap(),
    );

    let band = brep
        .add_face(
            surface.clone(),
            true,
            vec![vec![forward(bottom)], vec![backward(top)]],
        )
        .unwrap();
    assert!(brep.has_readable_winding(band));
    assert!(brep.is_face_oriented(band));
    let lower_loop = brep.face_loop(brep.face(band).loops()[0]);
    let uv = &lower_loop.parameter_curves()[0];
    let (start, end) = (uv.point_at(0.0).unwrap(), uv.point_at(TAU).unwrap());
    assert!((end.x() - start.x() - TAU).abs() < TOLERANCE);
    assert!((end.y() - start.y()).abs() < TOLERANCE);

    for loops in [
        vec![vec![forward(bottom)], vec![forward(top)]],
        vec![vec![backward(bottom)], vec![forward(top)]],
        vec![vec![forward(bottom)]],
    ] {
        let face = brep.add_face(surface.clone(), true, loops).unwrap();
        assert!(!brep.is_face_oriented(face));
    }
}

/// 両端の制御点が重なり、両端の接線が同じ向き（+y）の、折れずに閉じた断面（xy）と、そのノット
fn closed_profile() -> ([Point3D<f64>; 6], [f64; 10]) {
    (
        [
            Point3D::new(1.0, 0.0, 0.0),
            Point3D::new(1.0, 1.0, 0.0),
            Point3D::new(-1.0, 1.0, 0.0),
            Point3D::new(-1.0, -1.0, 0.0),
            Point3D::new(1.0, -1.0, 0.0),
            Point3D::new(1.0, 0.0, 0.0),
        ],
        [0.0, 0.0, 0.0, 0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0, 1.0, 1.0, 1.0],
    )
}

/// NURBS 曲面 `surface` の u に周期を持たせたもの
fn with_u_period(surface: SurfaceRef<f64>) -> SurfaceRef<f64> {
    let SurfaceRef::Nurbs(surface) = surface else {
        panic!("not a NURBS surface");
    };
    SurfaceRef::Nurbs(surface.with_periods(true, false))
}

/// 閉じた断面の上下の曲線を、継ぎ目の点 (1, 0, z) の頂点で閉じた稜線にし、継ぎ目の直線の稜線と足す
fn closed_sections(
    brep: &mut Brep<f64>,
    bottom: TopoNurbsCurve3D<f64>,
    top: TopoNurbsCurve3D<f64>,
) -> (EdgeIndex, EdgeIndex, EdgeIndex) {
    let lower = brep
        .add_vertex(Point3D::new(1.0, 0.0, 0.0), TOLERANCE)
        .unwrap();
    let upper = brep
        .add_vertex(Point3D::new(1.0, 0.0, 1.0), TOLERANCE)
        .unwrap();
    let bottom = brep
        .add_edge(lower, lower, CurveRef::Nurbs(bottom), (0.0, 1.0), TOLERANCE)
        .unwrap();
    let top = brep
        .add_edge(upper, upper, CurveRef::Nurbs(top), (0.0, 1.0), TOLERANCE)
        .unwrap();
    let seam = line_edge(brep, lower, upper);
    (bottom, top, seam)
}

#[test]
fn a_seam_edge_loop_is_read_on_a_periodic_nurbs_surface() {
    let (profile, knots) = closed_profile();
    let (surface, bottom, top) = extruded(&profile, &knots);
    let mut brep = Brep::new(tolerances()).unwrap();
    let (bottom, top, seam) = closed_sections(&mut brep, bottom, top);

    // 継ぎ目の稜線は、行きと帰りで、周期の分だけ離れた u の端の線に写る
    let face = brep
        .add_face(
            with_u_period(surface),
            true,
            vec![vec![
                forward(bottom),
                forward(seam),
                backward(top),
                backward(seam),
            ]],
        )
        .unwrap();
    assert!(brep.is_face_oriented(face));
    assert!(brep.has_readable_winding(face));
    let face_loop = brep.face_loop(brep.face(face).loops()[0]);
    let curves = face_loop.parameter_curves();
    let (start, end) = (
        curves[0].point_at(0.0).unwrap(),
        curves[0].point_at(1.0).unwrap(),
    );
    assert!((end.x() - start.x() - 1.0).abs() < TOLERANCE);
    let (up, down) = (
        curves[1].point_at(0.5).unwrap(),
        curves[3].point_at(0.5).unwrap(),
    );
    assert!(((up.x() - down.x()).abs() - 1.0).abs() < TOLERANCE);
}

#[test]
fn a_band_on_a_periodic_nurbs_surface_needs_opposite_windings() {
    let (profile, knots) = closed_profile();
    let (surface, bottom, top) = extruded(&profile, &knots);
    let surface = with_u_period(surface);
    let mut brep = Brep::new(tolerances()).unwrap();
    let (bottom, top, _) = closed_sections(&mut brep, bottom, top);

    // 継ぎ目の稜線のない帯: 下の曲線は u の正の向き、上の曲線は負の向きに 1 周する
    let band = brep
        .add_face(
            surface.clone(),
            true,
            vec![vec![forward(bottom)], vec![backward(top)]],
        )
        .unwrap();
    assert!(brep.has_readable_winding(band));
    assert!(brep.is_face_oriented(band));
    for loops in [
        vec![vec![forward(bottom)], vec![forward(top)]],
        vec![vec![backward(bottom)], vec![forward(top)]],
        vec![vec![forward(bottom)]],
    ] {
        let face = brep.add_face(surface.clone(), true, loops).unwrap();
        assert!(!brep.is_face_oriented(face));
    }
}

#[test]
fn a_band_on_a_nurbs_surface_with_a_period_in_v_has_the_upward_loop_on_the_right() {
    // 断面を v、高さを u にした曲面（法線は、u・v を入れ替えない曲面と逆の内向き）
    let (profile, knots) = closed_profile();
    let (_, bottom, top) = extruded(&profile, &knots);
    let surface = periodic_extrusion(&profile, &knots, false);
    let mut brep = Brep::new(tolerances()).unwrap();
    let (bottom, top, _) = closed_sections(&mut brep, bottom, top);

    // 外向きの帯は、曲面の法線と逆の向き。下の曲線（u の小さい側）は v の正の向きに回る
    for (same_sense, oriented) in [(false, true), (true, false)] {
        let band = brep
            .add_face(
                surface.clone(),
                same_sense,
                vec![vec![forward(bottom)], vec![backward(top)]],
            )
            .unwrap();
        assert!(brep.has_readable_winding(band));
        assert_eq!(brep.is_face_oriented(band), oriented);
    }
}

#[test]
fn an_edge_across_the_seam_is_read_on_a_periodic_nurbs_surface() {
    // 継ぎ目 (1, 0) の前後の 3 つの制御点が x = 1 の線に並ぶ断面（継ぎ目の両側の Bezier の区間は、x = 1 の線分）
    let third = 1.0 / 3.0;
    let profile = [
        Point3D::new(1.0, 0.0, 0.0),
        Point3D::new(1.0, third, 0.0),
        Point3D::new(1.0, 2.0 * third, 0.0),
        Point3D::new(1.0, 1.0, 0.0),
        Point3D::new(-1.0, 1.0, 0.0),
        Point3D::new(-1.0, -1.0, 0.0),
        Point3D::new(1.0, -1.0, 0.0),
        Point3D::new(1.0, -2.0 * third, 0.0),
        Point3D::new(1.0, -third, 0.0),
        Point3D::new(1.0, 0.0, 0.0),
    ];
    let mut knots = vec![0.0; 4];
    knots.extend((1..7).map(|index| index as f64 / 7.0));
    knots.extend([1.0; 4]);
    let (surface, _, _) = extruded(&profile, &knots);

    // x = 1 の平らな所の、継ぎ目をまたぐ四角形（下と上の直線の稜線が、継ぎ目をまたぐ）
    let mut brep = Brep::new(tolerances()).unwrap();
    let corners: Vec<VertexIndex> = [(-0.25, 0.0), (0.25, 0.0), (0.25, 1.0), (-0.25, 1.0)]
        .into_iter()
        .map(|(y, z)| brep.add_vertex(Point3D::new(1.0, y, z), TOLERANCE).unwrap())
        .collect();
    let loop_uses: Vec<EdgeUse> = (0..4)
        .map(|index| {
            forward(line_edge(
                &mut brep,
                corners[index],
                corners[(index + 1) % 4],
            ))
        })
        .collect();

    // 周期のない曲面では、継ぎ目をまたぐ稜線の点が定義域の端に止まり、パラメータ曲線を作れない
    assert!(
        brep.add_face(surface.clone(), true, vec![loop_uses.clone()])
            .is_err()
    );
    let face = brep
        .add_face(with_u_period(surface), true, vec![loop_uses])
        .unwrap();
    assert!(brep.is_face_oriented(face));
    let face_loop = brep.face_loop(brep.face(face).loops()[0]);
    let bottom = &face_loop.parameter_curves()[0];
    let (start, end) = (bottom.point_at(0.0).unwrap(), bottom.point_at(0.5).unwrap());
    // 継ぎ目をまたいでも、u は折り返さずに進む
    assert!(end.x() > start.x());
}

#[test]
fn a_period_on_a_nurbs_surface_that_is_not_closed_is_refused_when_restored() {
    let (profile, knots) = closed_profile();
    let (surface, bottom, top) = extruded(&profile, &knots);
    let mut brep = Brep::new(tolerances()).unwrap();
    let (bottom, top, _) = closed_sections(&mut brep, bottom, top);
    brep.add_face(
        with_u_period(surface),
        true,
        vec![vec![forward(bottom)], vec![backward(top)]],
    )
    .unwrap();
    let restored = Brep::from_records(brep.records(), &ToleranceSettings::standard()).unwrap();
    assert_same_table(&brep, &restored);

    // 両端の接線の向きが違う（折れて閉じる）断面の曲面と、閉じていない断面の曲面には、周期を持たせられない
    let mut creased = profile;
    creased[4] = Point3D::new(0.0, -1.0, 0.0);
    let mut open = profile;
    open[5] = Point3D::new(1.0, -0.5, 0.0);
    for profile in [creased, open] {
        let mut records = brep.records();
        records.faces[0].surface = with_u_period(extruded(&profile, &knots).0);
        assert_eq!(
            Brep::from_records(records, &ToleranceSettings::standard()).err(),
            Some(BrepError::InvalidPeriod)
        );
    }
    // 両方の向きに周期を持たせた曲面も、戻さない
    let mut records = brep.records();
    let SurfaceRef::Nurbs(surface) = extruded(&profile, &knots).0 else {
        unreachable!();
    };
    records.faces[0].surface = SurfaceRef::Nurbs(surface.with_periods(true, true));
    assert_eq!(
        Brep::from_records(records, &ToleranceSettings::standard()).err(),
        Some(BrepError::InvalidPeriod)
    );
}

/// 曲線 `curve` を、パラメータ `cuts`（増える順）の点で分けた稜線のループ（最後の稜線は `cuts[0] + span` まで）。
/// `forward` が偽なら、ループを逆に回す
fn split_loop(
    brep: &mut Brep<f64>,
    curve: CurveRef<f64>,
    cuts: &[f64],
    span: f64,
    tolerance: f64,
    forward: bool,
) -> Vec<EdgeUse> {
    let vertices: Vec<VertexIndex> = cuts
        .iter()
        .map(|&t| {
            brep.add_vertex(curve.point_at_parameter(t), tolerance)
                .unwrap()
        })
        .collect();
    let mut uses: Vec<EdgeUse> = (0..cuts.len())
        .map(|position| {
            let next = (position + 1) % cuts.len();
            let end = if next == 0 {
                cuts[0] + span
            } else {
                cuts[next]
            };
            let edge = brep
                .add_edge(
                    vertices[position],
                    vertices[next],
                    curve.clone(),
                    (cuts[position], end),
                    tolerance,
                )
                .unwrap();
            EdgeUse {
                edge,
                forward: true,
            }
        })
        .collect();
    if !forward {
        uses.reverse();
        for edge_use in &mut uses {
            edge_use.forward = false;
        }
    }
    uses
}

#[test]
fn a_wavy_cylinder_band_is_checked_the_same_however_its_loops_are_split() {
    // 半径 1 の円柱を、平行な平面 z = x と z = 0.5 + x で切った 2 つの楕円の間の帯。縁は z の向きに ±1 波打ち、
    // 2 つのループの z の範囲（-1〜1 と -0.5〜1.5）が重なる
    let surface = SurfaceRef::Cylinder(
        TopoCylindricalSurface3D::new_standard(Point3D::new(0.0, 0.0, 0.0), 1.0).unwrap(),
    );
    let direction = |x, y, z| Direction3D::from_vector(crate::Vector3D::new(x, y, z)).unwrap();
    // 法線を (-1, 0, 1) にすると、楕円のパラメータは円柱の u と同じ向きに進む
    let ellipse = |height: f64| {
        CurveRef::Ellipse(
            TopoEllipse3D::new(
                Point3D::new(0.0, 0.0, height),
                2.0_f64.sqrt(),
                1.0,
                direction(-1.0, 0.0, 1.0),
                direction(1.0, 0.0, 1.0),
            )
            .unwrap(),
        )
    };
    // 楕円のパラメータ曲線の当てはめが目安（稜線の許容誤差の半分）に収まる、稜線と頂点の許容誤差
    const EDGE_TOLERANCE: f64 = 1.0e-6;
    /// 稜線の分け方を偏らせるときに、波の山・谷の両側に置く点の、山・谷からの角度
    const NEAR: f64 = 0.1;
    const FAR: f64 = 0.3;
    // 1 本の稜線で閉じる分け方と、下の縁は山（z の大きい所）、上の縁は谷に点の集まる分け方
    let splits: [(Vec<f64>, Vec<f64>); 2] = [
        (vec![0.0], vec![0.0]),
        (
            vec![-FAR, -NEAR, NEAR, FAR],
            vec![PI - FAR, PI - NEAR, PI + NEAR, PI + FAR],
        ),
    ];
    for (lower_cuts, upper_cuts) in &splits {
        // 下の縁が u の正の向きに回れば規則に合い、2 つのループを逆に回せば合わない
        for (lower_forward, oriented) in [(true, true), (false, false)] {
            let mut brep = Brep::new(tolerances()).unwrap();
            let lower = split_loop(
                &mut brep,
                ellipse(0.0),
                lower_cuts,
                TAU,
                EDGE_TOLERANCE,
                lower_forward,
            );
            let upper = split_loop(
                &mut brep,
                ellipse(0.5),
                upper_cuts,
                TAU,
                EDGE_TOLERANCE,
                !lower_forward,
            );
            let band = brep
                .add_face(surface.clone(), true, vec![lower, upper])
                .unwrap();
            assert!(brep.has_readable_winding(band));
            assert_eq!(brep.is_face_oriented(band), oriented);
        }
    }
}

/// 断面 `profile` の制御点を、u（`profile_in_u` が偽なら v）を断面の向き、もう一方を高さの向きにして、
/// z の向きに 0〜1 押し出した NURBS 曲面（断面の向きに周期を持つ）
fn periodic_extrusion(
    profile: &[Point3D<f64>],
    knots: &[f64],
    profile_in_u: bool,
) -> SurfaceRef<f64> {
    if profile_in_u {
        return with_u_period(extruded(profile, knots).0);
    }
    let rows: Vec<Vec<Point3D<f64>>> = [0.0, 1.0]
        .iter()
        .map(|&z| {
            profile
                .iter()
                .map(|point| Point3D::new(point.x(), point.y(), z))
                .collect()
        })
        .collect();
    let surface = <crate::TopoNurbsSurface3D<f64> as NurbsSurface3DConstructor<f64>>::new(
        1,
        3,
        vec![0.0, 0.0, 1.0, 1.0],
        knots.to_vec(),
        &rows,
        None,
    )
    .unwrap()
    .with_periods(false, true);
    SurfaceRef::Nurbs(surface)
}

#[test]
fn a_wavy_band_on_a_periodic_nurbs_surface_is_checked_the_same_however_its_loops_are_split() {
    // 断面の制御点に高さを付けた曲線は、押し出した曲面の上にある。下の縁の高さはおよそ 0.06〜0.84 で波打ち、
    // 上の縁はそれを 0.1 上げたもの（2 つのループの高さの範囲が重なる）
    const LOWER_HEIGHTS: [f64; 6] = [0.45, 0.9, 0.9, 0.0, 0.0, 0.45];
    const RAISE: f64 = 0.1;
    let (profile, knots) = closed_profile();
    let section = |raise: f64| {
        let points: Vec<Point3D<f64>> = profile
            .iter()
            .zip(LOWER_HEIGHTS)
            .map(|(point, height)| Point3D::new(point.x(), point.y(), height + raise))
            .collect();
        CurveRef::Nurbs(
            <TopoNurbsCurve3D<f64> as NurbsCurve3DConstructor<f64>>::new(
                3,
                knots.to_vec(),
                &points,
                None,
            )
            .unwrap(),
        )
    };
    // 1 本の稜線で閉じる分け方と、下の縁は高い所、上の縁は低い所に点の集まる分け方
    let splits: [(Vec<f64>, Vec<f64>); 2] = [
        (vec![0.0], vec![0.0]),
        (vec![0.0, 0.2, 0.3, 0.4], vec![0.0, 0.6, 0.7, 0.8]),
    ];
    // 断面を v にした曲面の法線は、断面を u にした曲面と逆の内向き。外向きの帯は、曲面の法線と逆の向き
    for (profile_in_u, same_sense) in [(true, true), (false, false)] {
        let surface = periodic_extrusion(&profile, &knots, profile_in_u);
        for (lower_cuts, upper_cuts) in &splits {
            // 下の縁が断面の正の向きに回れば規則に合い、2 つのループを逆に回せば合わない
            for (lower_forward, oriented) in [(true, true), (false, false)] {
                let mut brep = Brep::new(tolerances()).unwrap();
                let lower = split_loop(
                    &mut brep,
                    section(0.0),
                    lower_cuts,
                    1.0,
                    TOLERANCE,
                    lower_forward,
                );
                let upper = split_loop(
                    &mut brep,
                    section(RAISE),
                    upper_cuts,
                    1.0,
                    TOLERANCE,
                    !lower_forward,
                );
                let band = brep
                    .add_face(surface.clone(), same_sense, vec![lower, upper])
                    .unwrap();
                assert!(brep.has_readable_winding(band));
                assert_eq!(brep.is_face_oriented(band), oriented);
            }
        }
    }
}

/// 閉じた断面 `profile`（ノット `knots`）の曲線を z の向きに 1 押し出した面（`periodic` なら u に周期を持たせる）と、
/// 断面の下と上の曲線
fn extrusion_of(
    profile: &[Point3D<f64>],
    knots: &[f64],
    periodic: bool,
) -> (
    SurfaceRef<f64>,
    TopoNurbsCurve3D<f64>,
    TopoNurbsCurve3D<f64>,
) {
    let (_, bottom, top) = extruded(profile, knots);
    let surface = geo_shapes::ExtrusionSurface3D::new(
        CurveRef::Nurbs(bottom.clone()),
        geo_core::Vector3D::new(0.0, 0.0, 1.0),
    )
    .unwrap();
    let surface = if periodic {
        surface.with_u_period().unwrap()
    } else {
        surface
    };
    (SurfaceRef::Extrusion(surface), bottom, top)
}

#[test]
fn a_band_on_an_extrusion_with_a_u_period_is_read_without_a_seam_edge() {
    let (profile, knots) = closed_profile();
    let mut brep = Brep::new(tolerances()).unwrap();
    let (surface, bottom, top) = extrusion_of(&profile, &knots, false);
    let (bottom, top, _) = closed_sections(&mut brep, bottom, top);
    let band = vec![vec![forward(bottom)], vec![backward(top)]];
    // 周期のない面では、1 周する稜線の (u, v) が定義域の端で切れ、パラメータ曲線がつながらない
    assert!(brep.add_face(surface, true, band.clone()).is_err());
    let (surface, _, _) = extrusion_of(&profile, &knots, true);
    let face = brep.add_face(surface, true, band).unwrap();
    assert!(brep.is_face_oriented(face));
    let restored = Brep::from_records(brep.records(), &ToleranceSettings::standard()).unwrap();
    assert_same_table(&brep, &restored);

    // 両端で折れて閉じる断面の曲線の面に持たせた周期は、戻さない
    let mut creased = profile;
    creased[4] = Point3D::new(0.0, -1.0, 0.0);
    let mut records = brep.records();
    records.faces[0].surface = extrusion_of(&creased, &knots, true).0;
    assert_eq!(
        Brep::from_records(records, &ToleranceSettings::standard()).err(),
        Some(BrepError::InvalidPeriod)
    );
}
