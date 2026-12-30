//! 試験で使う形状

use geo_topology::Brep;

/// 試験の B-rep: 原点と各軸の上の点を頂点にした四面体の、閉じたシェルの立体
pub(crate) fn tetrahedron_brep() -> Brep<f64> {
    use geo_contracts::{InfiniteLine3DConstructor, Plane3DConstructor};
    use geo_shapes::{CurveRef, SurfaceRef};
    use geo_topology::{EdgeUse, TopoInfiniteLine3D, TopoPlane3D, TopologyToleranceSettings};
    let mut brep = Brep::new(TopologyToleranceSettings::new(1.0e-9)).unwrap();
    let points = [
        geo_topology::Point3D::new(0.0, 0.0, 0.0),
        geo_topology::Point3D::new(1.0, 0.0, 0.0),
        geo_topology::Point3D::new(0.0, 1.0, 0.0),
        geo_topology::Point3D::new(0.0, 0.0, 1.0),
    ];
    let vertices: Vec<_> = points
        .iter()
        .map(|&point| brep.add_vertex(point, 0.0).unwrap())
        .collect();
    let mut edge = |a: usize, b: usize| {
        let line = TopoInfiniteLine3D::from_two_points(points[a], points[b]).unwrap();
        brep.add_edge(
            vertices[a],
            vertices[b],
            CurveRef::Line(line),
            (0.0, points[a].distance_to(points[b])),
            0.0,
        )
        .unwrap()
    };
    let (e01, e02, e03, e12, e13, e23) = (
        edge(0, 1),
        edge(0, 2),
        edge(0, 3),
        edge(1, 2),
        edge(1, 3),
        edge(2, 3),
    );
    let uses = |list: &[(geo_topology::EdgeIndex, bool)]| {
        list.iter()
            .map(|&(edge, forward)| EdgeUse { edge, forward })
            .collect::<Vec<_>>()
    };
    let plane = |a: usize, b: usize, c: usize| {
        SurfaceRef::Plane(TopoPlane3D::from_three_points(points[a], points[b], points[c]).unwrap())
    };
    let faces = vec![
        brep.add_face(
            plane(0, 2, 1),
            true,
            vec![uses(&[(e02, true), (e12, false), (e01, false)])],
        )
        .unwrap(),
        brep.add_face(
            plane(0, 1, 3),
            true,
            vec![uses(&[(e01, true), (e13, true), (e03, false)])],
        )
        .unwrap(),
        brep.add_face(
            plane(0, 3, 2),
            true,
            vec![uses(&[(e03, true), (e23, false), (e02, false)])],
        )
        .unwrap(),
        brep.add_face(
            plane(1, 2, 3),
            true,
            vec![uses(&[(e12, true), (e23, true), (e13, false)])],
        )
        .unwrap(),
    ];
    let shell = brep.add_shell(faces).unwrap();
    brep.add_solid(vec![shell]).unwrap();
    brep
}

/// 試験の形状: 平面の面の多面体の頂点 `points`（面は、外から見て反時計回りの頂点の並び）
struct Solid {
    brep: Brep<f64>,
    vertices: Vec<geo_topology::VertexIndex>,
    lines: std::collections::HashMap<(usize, usize), geo_topology::EdgeIndex>,
    points: Vec<geo_topology::Point3D<f64>>,
    faces: Vec<geo_topology::FaceIndex>,
}

impl Solid {
    fn new(points: &[[f64; 3]]) -> Self {
        let mut brep = Brep::new(geo_topology::TopologyToleranceSettings::new(1.0e-9)).unwrap();
        let points: Vec<_> = points
            .iter()
            .map(|&[x, y, z]| geo_topology::Point3D::new(x, y, z))
            .collect();
        let vertices = points
            .iter()
            .map(|&point| brep.add_vertex(point, 0.0).unwrap())
            .collect();
        Self {
            brep,
            vertices,
            lines: std::collections::HashMap::new(),
            points,
            faces: Vec::new(),
        }
    }

    /// 頂点 `a` から `b` への直線の稜線の使用（稜線は、番号の小さい頂点から大きい頂点の向き）
    fn line(&mut self, a: usize, b: usize) -> geo_topology::EdgeUse {
        use geo_contracts::InfiniteLine3DConstructor;
        let key = (a.min(b), a.max(b));
        let edge = match self.lines.get(&key) {
            Some(&edge) => edge,
            None => {
                let (start, end) = (self.points[key.0], self.points[key.1]);
                let line = geo_topology::TopoInfiniteLine3D::from_two_points(start, end).unwrap();
                let edge = self
                    .brep
                    .add_edge(
                        self.vertices[key.0],
                        self.vertices[key.1],
                        geo_shapes::CurveRef::Line(line),
                        (0.0, start.distance_to(end)),
                        0.0,
                    )
                    .unwrap();
                self.lines.insert(key, edge);
                edge
            }
        };
        geo_topology::EdgeUse {
            edge,
            forward: a < b,
        }
    }

    /// 頂点 `corners` の平面の面（外から見て反時計回り）と、内側のループ `holes`
    fn plane_face(&mut self, corners: &[usize], holes: Vec<Vec<geo_topology::EdgeUse>>) {
        use geo_contracts::Plane3DConstructor;
        let outer: Vec<_> = (0..corners.len())
            .map(|index| self.line(corners[index], corners[(index + 1) % corners.len()]))
            .collect();
        let [a, b, c] = [0, 1, 2].map(|index| self.points[corners[index]]);
        let plane = geo_topology::TopoPlane3D::from_three_points(a, b, c).unwrap();
        let mut loops = vec![outer];
        loops.extend(holes);
        let face = self
            .brep
            .add_face(geo_shapes::SurfaceRef::Plane(plane), true, loops)
            .unwrap();
        self.faces.push(face);
    }

    fn finish(mut self) -> Brep<f64> {
        let shell = self.brep.add_shell(self.faces).unwrap();
        self.brep.add_solid(vec![shell]).unwrap();
        assert!(self.brep.is_shell_closed(shell));
        self.brep
    }
}

/// 軸が z の方向の、中心 `center`・半径 `radius` の円の稜線（頂点は角度 0 の点）
fn circle_edge(brep: &mut Brep<f64>, center: [f64; 3], radius: f64) -> geo_topology::EdgeIndex {
    use geo_contracts::{Circle3DConstructor, Circle3DEvaluation};
    let [x, y, z] = center;
    let circle =
        geo_topology::TopoCircle3D::new_xy_plane(geo_topology::Point3D::new(x, y, z), radius)
            .unwrap();
    let vertex = brep
        .add_vertex(circle.point_at_parameter(0.0), 0.0)
        .unwrap();
    brep.add_edge(
        vertex,
        vertex,
        geo_shapes::CurveRef::Circle(circle),
        (0.0, std::f64::consts::TAU),
        0.0,
    )
    .unwrap()
}

fn edge_use(edge: geo_topology::EdgeIndex, forward: bool) -> geo_topology::EdgeUse {
    geo_topology::EdgeUse { edge, forward }
}

/// 試験の B-rep: 一辺 10 の立方体（体積 1000）
pub(crate) fn cube_brep() -> Brep<f64> {
    let mut solid = Solid::new(&[
        [0.0, 0.0, 0.0],
        [10.0, 0.0, 0.0],
        [10.0, 10.0, 0.0],
        [0.0, 10.0, 0.0],
        [0.0, 0.0, 10.0],
        [10.0, 0.0, 10.0],
        [10.0, 10.0, 10.0],
        [0.0, 10.0, 10.0],
    ]);
    for face in [
        [0, 3, 2, 1],
        [4, 5, 6, 7],
        [0, 1, 5, 4],
        [1, 2, 6, 5],
        [2, 3, 7, 6],
        [3, 0, 4, 7],
    ] {
        solid.plane_face(&face, Vec::new());
    }
    solid.finish()
}

/// 試験の B-rep: 半径 10・高さ 20 の円柱（底の中心が原点、軸が z）
pub(crate) fn cylinder_brep() -> Brep<f64> {
    use geo_contracts::{CylindricalSurface3DConstructor, Plane3DConstructor};
    let mut brep = Brep::new(geo_topology::TopologyToleranceSettings::new(1.0e-9)).unwrap();
    let bottom = circle_edge(&mut brep, [0.0, 0.0, 0.0], 10.0);
    let top = circle_edge(&mut brep, [0.0, 0.0, 20.0], 10.0);
    let origin = geo_topology::Point3D::new(0.0, 0.0, 0.0);
    let side = geo_shapes::SurfaceRef::Cylinder(
        geo_topology::TopoCylindricalSurface3D::new_standard(origin, 10.0).unwrap(),
    );
    let plane = |z: f64, up: bool| {
        let normal = geo_primitives::Direction3D::from_vector(geo_topology::Vector3D::new(
            0.0,
            0.0,
            if up { 1.0 } else { -1.0 },
        ))
        .unwrap();
        geo_shapes::SurfaceRef::Plane(
            geo_topology::TopoPlane3D::from_point_and_normal(
                geo_topology::Point3D::new(0.0, 0.0, z),
                normal,
            )
            .unwrap(),
        )
    };
    let faces = vec![
        brep.add_face(
            side,
            true,
            vec![vec![edge_use(bottom, true)], vec![edge_use(top, false)]],
        )
        .unwrap(),
        brep.add_face(plane(0.0, false), true, vec![vec![edge_use(bottom, false)]])
            .unwrap(),
        brep.add_face(plane(20.0, true), true, vec![vec![edge_use(top, true)]])
            .unwrap(),
    ];
    let shell = brep.add_shell(faces).unwrap();
    brep.add_solid(vec![shell]).unwrap();
    assert!(brep.is_shell_closed(shell));
    brep
}

/// 試験の B-rep: [`cylinder_brep`] と同じ円柱で、上下の円を 2 つの円弧に分け、面を横切って行って戻る稜線を足したもの
///
/// 円柱の面は、継ぎ目の稜線のほかに、軸の向きの直線の稜線を、上の面は、円弧の両端を結ぶ直径の稜線を、それぞれ
/// 同じループの中で続けて 2 回（行きと帰り）使う
pub(crate) fn cylinder_with_retraced_edges_brep() -> Brep<f64> {
    use geo_contracts::{
        Circle3DConstructor, Circle3DEvaluation, CylindricalSurface3DConstructor,
        InfiniteLine3DConstructor, Plane3DConstructor,
    };
    use geo_shapes::{CurveRef, SurfaceRef};
    use geo_topology::{
        Point3D, TopoCircle3D, TopoCylindricalSurface3D, TopoInfiniteLine3D, TopoPlane3D,
        TopologyToleranceSettings, Vector3D,
    };
    use std::f64::consts::{PI, TAU};
    let mut brep = Brep::new(TopologyToleranceSettings::new(BREP_TOLERANCE)).unwrap();
    let circles =
        [0.0, 20.0].map(|z| TopoCircle3D::new_xy_plane(Point3D::new(0.0, 0.0, z), 10.0).unwrap());
    // 上下の円の、向かい合う 2 点
    let points =
        [0, 1].map(|level: usize| [0.0, PI].map(|angle| circles[level].point_at_parameter(angle)));
    let vertices = points.map(|ends| ends.map(|point| brep.add_vertex(point, 0.0).unwrap()));
    let [bottom, top] = [0, 1].map(|level: usize| {
        let [start, end] = vertices[level];
        [(start, end, (0.0, PI)), (end, start, (PI, TAU))].map(|(from, to, range)| {
            brep.add_edge(from, to, CurveRef::Circle(circles[level]), range, 0.0)
                .unwrap()
        })
    });
    let mut segment = |(a, b): ((usize, usize), (usize, usize))| {
        let (from, to) = (points[a.0][a.1], points[b.0][b.1]);
        let line = TopoInfiniteLine3D::from_two_points(from, to).unwrap();
        brep.add_edge(
            vertices[a.0][a.1],
            vertices[b.0][b.1],
            CurveRef::Line(line),
            (0.0, from.distance_to(to)),
            0.0,
        )
        .unwrap()
    };
    let seam = segment(((0, 0), (1, 0)));
    let slit = segment(((0, 1), (1, 1)));
    let diameter = segment(((1, 1), (1, 0)));
    let side = SurfaceRef::Cylinder(
        TopoCylindricalSurface3D::new_standard(Point3D::new(0.0, 0.0, 0.0), 10.0).unwrap(),
    );
    let plane = |z: f64, up: f64| {
        let normal = geo_primitives::Direction3D::from_vector(Vector3D::new(0.0, 0.0, up)).unwrap();
        SurfaceRef::Plane(
            TopoPlane3D::from_point_and_normal(Point3D::new(0.0, 0.0, z), normal).unwrap(),
        )
    };
    let faces = vec![
        brep.add_face(
            side,
            true,
            vec![vec![
                edge_use(bottom[0], true),
                edge_use(slit, true),
                edge_use(slit, false),
                edge_use(bottom[1], true),
                edge_use(seam, true),
                edge_use(top[1], false),
                edge_use(top[0], false),
                edge_use(seam, false),
            ]],
        )
        .unwrap(),
        brep.add_face(
            plane(0.0, -1.0),
            true,
            vec![vec![edge_use(bottom[1], false), edge_use(bottom[0], false)]],
        )
        .unwrap(),
        brep.add_face(
            plane(20.0, 1.0),
            true,
            vec![vec![
                edge_use(top[0], true),
                edge_use(diameter, true),
                edge_use(diameter, false),
                edge_use(top[1], true),
            ]],
        )
        .unwrap(),
    ];
    let shell = brep.add_shell(faces).unwrap();
    brep.add_solid(vec![shell]).unwrap();
    assert!(brep.is_shell_closed(shell));
    brep
}

/// 試験の B-rep: 半径 10 の球（ループのない 1 つの面）
pub(crate) fn sphere_brep() -> Brep<f64> {
    use geo_contracts::SphericalSurface3DConstructor;
    let mut brep = Brep::new(geo_topology::TopologyToleranceSettings::new(1.0e-9)).unwrap();
    let sphere = geo_topology::TopoSphericalSurface3D::new_standard(
        geo_topology::Point3D::new(0.0, 0.0, 0.0),
        10.0,
    )
    .unwrap();
    let face = brep
        .add_face(geo_shapes::SurfaceRef::Sphere(sphere), true, Vec::new())
        .unwrap();
    let shell = brep.add_shell(vec![face]).unwrap();
    brep.add_solid(vec![shell]).unwrap();
    brep
}

/// 試験の B-rep: 中心の円の半径 20・管の半径 5 のトーラス（ループのない 1 つの面）
pub(crate) fn torus_brep() -> Brep<f64> {
    use geo_contracts::TorusSurface3DConstructor;
    let mut brep = Brep::new(geo_topology::TopologyToleranceSettings::new(1.0e-9)).unwrap();
    let torus = geo_topology::TopoTorusSurface3D::new_standard(
        geo_topology::Point3D::new(0.0, 0.0, 0.0),
        20.0,
        5.0,
    )
    .unwrap();
    let face = brep
        .add_face(geo_shapes::SurfaceRef::Torus(torus), true, Vec::new())
        .unwrap();
    let shell = brep.add_shell(vec![face]).unwrap();
    brep.add_solid(vec![shell]).unwrap();
    brep
}

/// 試験の B-rep: 中心の円の半径 20・管の半径 5 のトーラスを、管のいちばん上と下の円（z = ±5・半径 20）で、外側の
/// 半分と内側の半分（鞍の形の所だけの面）の 2 つの面に分けたもの
pub(crate) fn split_torus_brep() -> Brep<f64> {
    use geo_contracts::TorusSurface3DConstructor;
    let mut brep = Brep::new(geo_topology::TopologyToleranceSettings::new(BREP_TOLERANCE)).unwrap();
    let bottom = circle_edge(&mut brep, [0.0, 0.0, -5.0], 20.0);
    let top = circle_edge(&mut brep, [0.0, 0.0, 5.0], 20.0);
    let torus = || {
        geo_shapes::SurfaceRef::Torus(
            geo_topology::TopoTorusSurface3D::new_standard(
                geo_topology::Point3D::new(0.0, 0.0, 0.0),
                20.0,
                5.0,
            )
            .unwrap(),
        )
    };
    // 外から見て面が左に来る向き（外側の半分は、下の円が z のまわりの反時計回り）
    let outer = brep
        .add_face(
            torus(),
            true,
            vec![vec![edge_use(bottom, true)], vec![edge_use(top, false)]],
        )
        .unwrap();
    let inner = brep
        .add_face(
            torus(),
            true,
            vec![vec![edge_use(top, true)], vec![edge_use(bottom, false)]],
        )
        .unwrap();
    let shell = brep.add_shell(vec![outer, inner]).unwrap();
    brep.add_solid(vec![shell]).unwrap();
    assert!(brep.is_shell_closed(shell));
    brep
}

/// 試験の B-rep: 40 × 30 × 10 の板に、中心 (20, 15)・半径 5 の穴を z の方向に開けたもの
pub(crate) fn plate_with_hole_brep() -> Brep<f64> {
    use geo_contracts::CylindricalSurface3DConstructor;
    let mut solid = Solid::new(&[
        [0.0, 0.0, 0.0],
        [40.0, 0.0, 0.0],
        [40.0, 30.0, 0.0],
        [0.0, 30.0, 0.0],
        [0.0, 0.0, 10.0],
        [40.0, 0.0, 10.0],
        [40.0, 30.0, 10.0],
        [0.0, 30.0, 10.0],
    ]);
    let bottom = circle_edge(&mut solid.brep, [20.0, 15.0, 0.0], 5.0);
    let top = circle_edge(&mut solid.brep, [20.0, 15.0, 10.0], 5.0);
    // 外から見て、穴のループは時計回り（下の面は下から見るので、z のまわりの反時計回りの円をそのまま使う）
    solid.plane_face(&[0, 3, 2, 1], vec![vec![edge_use(bottom, true)]]);
    solid.plane_face(&[4, 5, 6, 7], vec![vec![edge_use(top, false)]]);
    for face in [[0, 1, 5, 4], [1, 2, 6, 5], [2, 3, 7, 6], [3, 0, 4, 7]] {
        solid.plane_face(&face, Vec::new());
    }
    // 穴の面の外向きの法線は軸の向き（円柱の法線と逆）
    let hole = geo_shapes::SurfaceRef::Cylinder(
        geo_topology::TopoCylindricalSurface3D::new_standard(
            geo_topology::Point3D::new(20.0, 15.0, 0.0),
            5.0,
        )
        .unwrap(),
    );
    let face = solid
        .brep
        .add_face(
            hole,
            false,
            vec![vec![edge_use(bottom, false)], vec![edge_use(top, true)]],
        )
        .unwrap();
    solid.faces.push(face);
    solid.finish()
}

/// 試験の B-rep: 半径 10 の球で、南極から北極への半円の継ぎ目の稜線を持つ 1 つの面（ループは継ぎ目の行きと帰り）
pub(crate) fn seamed_sphere_brep() -> Brep<f64> {
    use geo_contracts::{Circle3DConstructor, SphericalSurface3DConstructor};
    let mut brep = Brep::new(geo_topology::TopologyToleranceSettings::new(1.0e-9)).unwrap();
    let origin = geo_topology::Point3D::new(0.0, 0.0, 0.0);
    let south = brep
        .add_vertex(geo_topology::Point3D::new(0.0, 0.0, -10.0), 0.0)
        .unwrap();
    let north = brep
        .add_vertex(geo_topology::Point3D::new(0.0, 0.0, 10.0), 0.0)
        .unwrap();
    let direction = |x: f64, y: f64, z: f64| {
        geo_primitives::Direction3D::from_vector(geo_topology::Vector3D::new(x, y, z)).unwrap()
    };
    // x と z の平面の円（角度 -π/2 が南極、π/2 が北極、0 が (10, 0, 0)）
    let meridian = geo_topology::TopoCircle3D::from_frame(
        origin,
        direction(0.0, -1.0, 0.0),
        direction(1.0, 0.0, 0.0),
        10.0,
    )
    .unwrap();
    let seam = brep
        .add_edge(
            south,
            north,
            geo_shapes::CurveRef::Circle(meridian),
            (-std::f64::consts::FRAC_PI_2, std::f64::consts::FRAC_PI_2),
            0.0,
        )
        .unwrap();
    let sphere = geo_topology::TopoSphericalSurface3D::new_standard(origin, 10.0).unwrap();
    let face = brep
        .add_face(
            geo_shapes::SurfaceRef::Sphere(sphere),
            true,
            vec![vec![edge_use(seam, true), edge_use(seam, false)]],
        )
        .unwrap();
    let shell = brep.add_shell(vec![face]).unwrap();
    brep.add_solid(vec![shell]).unwrap();
    assert!(brep.is_shell_closed(shell));
    brep
}

/// 試験の B-rep: 頂点 (0, 0, -10)・底の円の半径 10（z = 0）の円錐で、底の円の頂点から円錐の頂点への継ぎ目の
/// 直線の稜線を持つもの（体積 1000π / 3）
pub(crate) fn cone_brep() -> Brep<f64> {
    use geo_contracts::{
        ConicalSurface3DConstructor, InfiniteLine3DConstructor, Plane3DConstructor,
    };
    let mut brep = Brep::new(geo_topology::TopologyToleranceSettings::new(1.0e-9)).unwrap();
    let base = circle_edge(&mut brep, [0.0, 0.0, 0.0], 10.0);
    // 継ぎ目は、底の円の頂点から円錐の頂点へ
    let rim_vertex = brep.edge(base).start();
    let rim = brep.vertex(rim_vertex).point();
    let apex_point = geo_topology::Point3D::new(0.0, 0.0, -10.0);
    let apex = brep.add_vertex(apex_point, 0.0).unwrap();
    let line = geo_topology::TopoInfiniteLine3D::from_two_points(rim, apex_point).unwrap();
    let seam = brep
        .add_edge(
            rim_vertex,
            apex,
            geo_shapes::CurveRef::Line(line),
            (0.0, rim.distance_to(apex_point)),
            0.0,
        )
        .unwrap();
    let cone = geo_topology::TopoConicalSurface3D::new_standard(
        geo_topology::Point3D::new(0.0, 0.0, 0.0),
        10.0,
        geo_primitives::Angle::from_degrees(45.0),
    )
    .unwrap();
    let up = geo_primitives::Direction3D::from_vector(geo_topology::Vector3D::new(0.0, 0.0, 1.0))
        .unwrap();
    let top = geo_topology::TopoPlane3D::from_point_and_normal(
        geo_topology::Point3D::new(0.0, 0.0, 0.0),
        up,
    )
    .unwrap();
    // 側面: 底の円を u の減る向きに、継ぎ目を頂点へ下り、同じ継ぎ目を上る
    let faces = vec![
        brep.add_face(
            geo_shapes::SurfaceRef::Cone(cone),
            true,
            vec![vec![
                edge_use(base, false),
                edge_use(seam, true),
                edge_use(seam, false),
            ]],
        )
        .unwrap(),
        brep.add_face(
            geo_shapes::SurfaceRef::Plane(top),
            true,
            vec![vec![edge_use(base, true)]],
        )
        .unwrap(),
    ];
    let shell = brep.add_shell(faces).unwrap();
    brep.add_solid(vec![shell]).unwrap();
    assert!(brep.is_shell_closed(shell));
    brep
}

/// 試験の B-rep の、NURBS 曲面の山の高さを決める内側の制御点の z
pub(crate) const BUMP_HEIGHT: f64 = 3.0;

/// 試験の B-rep: 一辺 10 の正方形（z = 0）を底にし、上を 3 次の NURBS 曲面の山で閉じた立体。曲面は
/// (10 u, 10 v, 9 h u (1 − u) v (1 − v))（h は `BUMP_HEIGHT`。外側の制御点の z が 0、内側の 4 点の z が h）で、
/// 縁は z = 0 の直線になる（体積 25 h）
pub(crate) fn bump_brep() -> Brep<f64> {
    use geo_contracts::NurbsSurface3DConstructor;
    let mut solid = Solid::new(&[
        [0.0, 0.0, 0.0],
        [10.0, 0.0, 0.0],
        [10.0, 10.0, 0.0],
        [0.0, 10.0, 0.0],
    ]);
    solid.plane_face(&[0, 3, 2, 1], Vec::new());
    let control_points: Vec<Vec<_>> = (0..4)
        .map(|i| {
            (0..4)
                .map(|j| {
                    let inner = (1..3).contains(&i) && (1..3).contains(&j);
                    geo_topology::Point3D::new(
                        10.0 * i as f64 / 3.0,
                        10.0 * j as f64 / 3.0,
                        if inner { BUMP_HEIGHT } else { 0.0 },
                    )
                })
                .collect()
        })
        .collect();
    let knots = vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];
    let surface =
        geo_topology::TopoNurbsSurface3D::new(3, 3, knots.clone(), knots, &control_points, None)
            .unwrap();
    let outer = vec![
        solid.line(0, 1),
        solid.line(1, 2),
        solid.line(2, 3),
        solid.line(3, 0),
    ];
    let face = solid
        .brep
        .add_face(geo_shapes::SurfaceRef::Nurbs(surface), true, vec![outer])
        .unwrap();
    solid.faces.push(face);
    solid.finish()
}

/// 縮退パッチの試験の B-rep の、3 次の NURBS 曲面（u・v のノットは 0 と 1 を 4 つずつ）。制御点 (i, j) の x は
/// 10 i / 3、y は `y(i, j)`、z は内側の 4 点（i・j が 1 か 2）が `BUMP_HEIGHT`、ほかは 0（z は
/// 9 h u (1 − u) v (1 − v)）。`transposed` なら、u と v を入れ替える（制御点 (i, j) を u の向きの j 番目・v の向きの
/// i 番目に置く。曲面の法線は逆の向き）
fn degenerate_bump_surface(
    y: impl Fn(usize, usize) -> f64,
    transposed: bool,
) -> geo_shapes::SurfaceRef<f64> {
    use geo_contracts::NurbsSurface3DConstructor;
    let control_points: Vec<Vec<_>> = (0..4)
        .map(|row| {
            (0..4)
                .map(|column| {
                    let (i, j) = if transposed {
                        (column, row)
                    } else {
                        (row, column)
                    };
                    let inner = (1..3).contains(&i) && (1..3).contains(&j);
                    geo_topology::Point3D::new(
                        10.0 * i as f64 / 3.0,
                        y(i, j),
                        if inner { BUMP_HEIGHT } else { 0.0 },
                    )
                })
                .collect()
        })
        .collect();
    let knots = vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];
    geo_shapes::SurfaceRef::Nurbs(
        geo_topology::TopoNurbsSurface3D::new(3, 3, knots.clone(), knots, &control_points, None)
            .unwrap(),
    )
}

/// 試験の B-rep: 頂点 (0, 0, 0)・(10, 0, 0)・(10, 10, 0) の三角形（z = 0）を底にし、上を、u = 0 の辺が (0, 0, 0)
/// の 1 点に縮退する（V 方向の縮退点）3 次の NURBS 曲面の山で閉じた立体。曲面は
/// (10 u, 10 u v, 9 h u (1 − u) v (1 − v))（h は `BUMP_HEIGHT`）で、縁は z = 0 の直線になる（体積 12.5 h）。曲面の
/// 面のループは、縮退点で v = 1 の辺から v = 0 の辺へ移る。`transposed` なら、曲面の u と v を入れ替える（v = 0 の辺が
/// U 方向の縮退点になる）
pub(crate) fn degenerate_fan_brep(transposed: bool) -> Brep<f64> {
    let mut solid = Solid::new(&[[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 10.0, 0.0]]);
    solid.plane_face(&[0, 2, 1], Vec::new());
    // y = 10 u v は、u と v の 1 次の式の積なので、制御点の y は、u・v の向きの 1 次の式の制御点の積
    let surface = degenerate_bump_surface(
        |i, j| 10.0 * (i as f64 / 3.0) * (j as f64 / 3.0),
        transposed,
    );
    let outer = vec![solid.line(0, 1), solid.line(1, 2), solid.line(2, 0)];
    let face = solid
        .brep
        .add_face(surface, !transposed, vec![outer])
        .unwrap();
    solid.faces.push(face);
    solid.finish()
}

/// 試験の B-rep: 上を、u = 0 と u = 1 の向かい合う 2 辺が (0, 0, 0) と (10, 0, 0) の 1 点に縮退する（V 方向の縮退点）
/// 3 次の NURBS 曲面の山、下を z = 0 の平面で閉じた、レンズ形の立体。曲面は
/// (10 u, 20 u (1 − u) (2 v − 1), 9 h u (1 − u) v (1 − v))（h は `BUMP_HEIGHT`）で、縁は z = 0 の 3 次の曲線の 2 本の
/// 稜線（v = 0 と v = 1 の辺）になる（体積 20 h）。曲面の面のループは、2 つの縮退点で辺を移る。`transposed` なら、
/// 曲面の u と v を入れ替える（v = 0 と v = 1 の辺が U 方向の縮退点になる）
pub(crate) fn degenerate_lens_brep(transposed: bool) -> Brep<f64> {
    use geo_contracts::NurbsCurve3DConstructor;
    let mut brep = Brep::new(geo_topology::TopologyToleranceSettings::new(BREP_TOLERANCE)).unwrap();
    let ends = [0.0, 10.0].map(|x| {
        brep.add_vertex(geo_topology::Point3D::new(x, 0.0, 0.0), 0.0)
            .unwrap()
    });
    // 20 u (1 − u) の 3 次の Bernstein の係数と、2 v − 1 の係数（制御点の y は、その積）
    let width = [0.0, 20.0 / 3.0, 20.0 / 3.0, 0.0];
    let side = [-1.0, -1.0 / 3.0, 1.0 / 3.0, 1.0];
    let surface = degenerate_bump_surface(|i, j| width[i] * side[j], transposed);
    // v = 0（y が負の側）と v = 1（y が正の側）の辺の曲線。どちらも (0, 0, 0) から (10, 0, 0) へ
    let [lower, upper] = [side[0], side[3]].map(|sign| {
        let points: Vec<_> = (0..4)
            .map(|i| geo_topology::Point3D::new(10.0 * i as f64 / 3.0, width[i] * sign, 0.0))
            .collect();
        let curve = geo_topology::TopoNurbsCurve3D::new(
            3,
            vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
            &points,
            None,
        )
        .unwrap();
        brep.add_edge(
            ends[0],
            ends[1],
            geo_shapes::CurveRef::Nurbs(curve),
            (0.0, 1.0),
            0.0,
        )
        .unwrap()
    });
    let faces = vec![
        brep.add_face(
            surface,
            !transposed,
            vec![vec![edge_use(lower, true), edge_use(upper, false)]],
        )
        .unwrap(),
        brep.add_face(
            horizontal_plane(0.0, false),
            true,
            vec![vec![edge_use(upper, true), edge_use(lower, false)]],
        )
        .unwrap(),
    ];
    let shell = brep.add_shell(faces).unwrap();
    brep.add_solid(vec![shell]).unwrap();
    assert!(brep.is_shell_closed(shell));
    brep
}

/// 試験の B-rep の押し出しの面の、押し出しのベクトル（斜めに押し出し、長さを 1 にしない）
pub(crate) const EXTRUSION: [f64; 3] = [1.0, 0.0, 5.0];

/// 試験の B-rep: 2 次の NURBS 曲線（(0, 0) から (10, 0) へ、制御点 (5, 8) でふくらむ）と弦で囲んだ z = 0 の形を、
/// `EXTRUSION` で押し出した立体（体積は、放物線の弓形の面積 2/3 × 10 × 4 に高さ 5 を掛けた値）。ふくらんだ側の
/// 面は、曲線を押し出した押し出しの面（曲面の法線は内向きなので、面は曲面の法線と逆の向き）
pub(crate) fn extruded_arch_brep() -> Brep<f64> {
    use geo_contracts::NurbsCurve3DConstructor;
    let [dx, dy, dz] = EXTRUSION;
    let mut solid = Solid::new(&[
        [0.0, 0.0, 0.0],
        [10.0, 0.0, 0.0],
        [dx, dy, dz],
        [10.0 + dx, dy, dz],
    ]);
    let arch = |offset: [f64; 3]| {
        let points = [[0.0, 0.0], [5.0, 8.0], [10.0, 0.0]]
            .map(|[x, y]| geo_topology::Point3D::new(x + offset[0], y + offset[1], offset[2]));
        geo_topology::TopoNurbsCurve3D::new(2, vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0], &points, None)
            .unwrap()
    };
    let mut arch_edge = |start: usize, end: usize, offset: [f64; 3]| {
        let (start, end) = (solid.vertices[start], solid.vertices[end]);
        solid
            .brep
            .add_edge(
                start,
                end,
                geo_shapes::CurveRef::Nurbs(arch(offset)),
                (0.0, 1.0),
                0.0,
            )
            .unwrap()
    };
    let bottom = arch_edge(0, 1, [0.0, 0.0, 0.0]);
    let top = arch_edge(2, 3, EXTRUSION);
    let surface = geo_shapes::SurfaceRef::Extrusion(
        geo_shapes::ExtrusionSurface3D::new(
            geo_shapes::CurveRef::Nurbs(arch([0.0, 0.0, 0.0])),
            geo_topology::Vector3D::new(dx, dy, dz),
        )
        .unwrap(),
    );
    let side = vec![
        edge_use(bottom, false),
        solid.line(0, 2),
        edge_use(top, true),
        solid.line(3, 1),
    ];
    let face = solid.brep.add_face(surface, false, vec![side]).unwrap();
    solid.faces.push(face);
    solid.plane_face(&[0, 1, 3, 2], Vec::new());
    for (z, up, cap) in [
        (0.0, false, vec![solid.line(1, 0), edge_use(bottom, true)]),
        (dz, true, vec![solid.line(2, 3), edge_use(top, false)]),
    ] {
        let face = solid
            .brep
            .add_face(horizontal_plane(z, up), true, vec![cap])
            .unwrap();
        solid.faces.push(face);
    }
    solid.finish()
}

/// 試験の B-rep: 長半径 6・短半径 3 の楕円（中心が原点、z = 0）を `EXTRUSION` で押し出した、楕円の柱の立体（体積は
/// π × 6 × 3 × 5）。側面は、周期のある押し出しの面
pub(crate) fn extruded_ellipse_brep() -> Brep<f64> {
    use geo_contracts::{Ellipse3DConstructor, Ellipse3DEvaluation};
    let [dx, dy, dz] = EXTRUSION;
    let mut brep = Brep::new(geo_topology::TopologyToleranceSettings::new(1.0e-9)).unwrap();
    let z = geo_primitives::Direction3D::from_vector(geo_topology::Vector3D::new(0.0, 0.0, 1.0))
        .unwrap();
    let x = geo_primitives::Direction3D::from_vector(geo_topology::Vector3D::new(1.0, 0.0, 0.0))
        .unwrap();
    let ellipse = |center: geo_topology::Point3D<f64>| {
        geo_topology::TopoEllipse3D::new(center, 6.0, 3.0, z, x).unwrap()
    };
    let mut ellipse_edge = |center| {
        let ellipse = ellipse(center);
        let vertex = brep
            .add_vertex(ellipse.point_at_parameter(0.0), 0.0)
            .unwrap();
        brep.add_edge(
            vertex,
            vertex,
            geo_shapes::CurveRef::Ellipse(ellipse),
            (0.0, std::f64::consts::TAU),
            0.0,
        )
        .unwrap()
    };
    let bottom = ellipse_edge(geo_topology::Point3D::new(0.0, 0.0, 0.0));
    let top = ellipse_edge(geo_topology::Point3D::new(dx, dy, dz));
    let side = geo_shapes::SurfaceRef::Extrusion(
        geo_shapes::ExtrusionSurface3D::new(
            geo_shapes::CurveRef::Ellipse(ellipse(geo_topology::Point3D::new(0.0, 0.0, 0.0))),
            geo_topology::Vector3D::new(dx, dy, dz),
        )
        .unwrap(),
    );
    let faces = vec![
        brep.add_face(
            side,
            true,
            vec![vec![edge_use(bottom, true)], vec![edge_use(top, false)]],
        )
        .unwrap(),
        brep.add_face(
            horizontal_plane(0.0, false),
            true,
            vec![vec![edge_use(bottom, false)]],
        )
        .unwrap(),
        brep.add_face(
            horizontal_plane(dz, true),
            true,
            vec![vec![edge_use(top, true)]],
        )
        .unwrap(),
    ];
    let shell = brep.add_shell(faces).unwrap();
    brep.add_solid(vec![shell]).unwrap();
    assert!(brep.is_shell_closed(shell));
    brep
}

/// 高さ `z` の水平な平面（法線は、`up` なら +z、ほかは −z）
fn horizontal_plane(z: f64, up: bool) -> geo_shapes::SurfaceRef<f64> {
    use geo_contracts::Plane3DConstructor;
    let normal = geo_primitives::Direction3D::from_vector(geo_topology::Vector3D::new(
        0.0,
        0.0,
        if up { 1.0 } else { -1.0 },
    ))
    .unwrap();
    geo_shapes::SurfaceRef::Plane(
        geo_topology::TopoPlane3D::from_point_and_normal(
            geo_topology::Point3D::new(0.0, 0.0, z),
            normal,
        )
        .unwrap(),
    )
}

/// [`periodic_nurbs_tube_brep`] の断面の、3 次の B-spline の制御点（xy。最初と最後が重なり、両端の接線が同じ向きの
/// +y なので、断面は折れずに閉じる）とノット
pub(crate) const TUBE_PROFILE: [[f64; 2]; 6] = [
    [10.0, 0.0],
    [10.0, 10.0],
    [-10.0, 10.0],
    [-10.0, -10.0],
    [10.0, -10.0],
    [10.0, 0.0],
];
pub(crate) const TUBE_KNOTS: [f64; 10] =
    [0.0, 0.0, 0.0, 0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0, 1.0, 1.0, 1.0];
/// [`periodic_nurbs_tube_brep`] の高さ
pub(crate) const TUBE_HEIGHT: f64 = 10.0;

/// `TUBE_PROFILE` の断面の、高さ `z` の 3 次の B-spline
fn tube_section(z: f64) -> geo_topology::TopoNurbsCurve3D<f64> {
    use geo_contracts::NurbsCurve3DConstructor;
    let points: Vec<_> = TUBE_PROFILE
        .iter()
        .map(|&[x, y]| geo_topology::Point3D::new(x, y, z))
        .collect();
    geo_topology::TopoNurbsCurve3D::new(3, TUBE_KNOTS.to_vec(), &points, None).unwrap()
}

/// 試験の B-rep: `TUBE_PROFILE` の断面を z = 0 から `TUBE_HEIGHT` まで押し出した NURBS 曲面（u: 断面、v: 高さ）の
/// 筒と、上下の平面のふたで閉じた立体
///
/// 筒の曲面は u に周期を持ち、面は、継ぎ目の稜線のない帯（上下の断面の曲線の、1 周する 2 つのループ）にする。
pub(crate) fn periodic_nurbs_tube_brep() -> Brep<f64> {
    use geo_contracts::{NurbsCurve3DProperties, NurbsSurface3DConstructor};
    let (bottom, top) = (tube_section(0.0), tube_section(TUBE_HEIGHT));
    let control_points: Vec<Vec<_>> = (0..bottom.control_point_count())
        .map(|index| {
            vec![
                bottom.control_point(index).unwrap(),
                top.control_point(index).unwrap(),
            ]
        })
        .collect();
    let surface = geo_topology::TopoNurbsSurface3D::new(
        3,
        1,
        TUBE_KNOTS.to_vec(),
        vec![0.0, 0.0, 1.0, 1.0],
        &control_points,
        None,
    )
    .unwrap()
    .with_periods(true, false);
    tube_brep(geo_shapes::SurfaceRef::Nurbs(surface))
}

/// 試験の B-rep: [`periodic_nurbs_tube_brep`] の筒を、`TUBE_PROFILE` の断面の曲線を z の向きに `TUBE_HEIGHT` だけ
/// 押し出した、u に周期を持たせた押し出しの面（u: 断面、v: 高さ）にしたもの
pub(crate) fn periodic_extrusion_tube_brep() -> Brep<f64> {
    let surface = geo_shapes::ExtrusionSurface3D::new(
        geo_shapes::CurveRef::Nurbs(tube_section(0.0)),
        geo_topology::Vector3D::new(0.0, 0.0, TUBE_HEIGHT),
    )
    .unwrap()
    .with_u_period()
    .unwrap();
    tube_brep(geo_shapes::SurfaceRef::Extrusion(surface))
}

/// [`revolved_ring_brep`] の、軸（z 軸）から `TUBE_PROFILE` の断面の原点までの距離
pub(crate) const RING_OFFSET: f64 = 30.0;

/// 試験の B-rep: `TUBE_PROFILE` の断面を xz 平面に置き（x を `RING_OFFSET` だけずらす）、z 軸のまわりに回した、
/// v に周期を持たせた回転の面の輪（ループのない 1 つの面）
pub(crate) fn revolved_ring_brep() -> Brep<f64> {
    use geo_contracts::NurbsCurve3DConstructor;
    let points: Vec<_> = TUBE_PROFILE
        .iter()
        .map(|&[x, y]| geo_topology::Point3D::new(x + RING_OFFSET, 0.0, y))
        .collect();
    let profile =
        geo_topology::TopoNurbsCurve3D::new(3, TUBE_KNOTS.to_vec(), &points, None).unwrap();
    let surface = geo_shapes::RevolutionSurface3D::new(
        geo_shapes::CurveRef::Nurbs(profile),
        geo_topology::Point3D::new(0.0, 0.0, 0.0),
        up(),
    )
    .unwrap()
    .with_v_period()
    .unwrap();
    let mut brep = Brep::new(geo_topology::TopologyToleranceSettings::new(BREP_TOLERANCE)).unwrap();
    let face = brep
        .add_face(
            geo_shapes::SurfaceRef::Revolution(surface),
            true,
            Vec::new(),
        )
        .unwrap();
    let shell = brep.add_shell(vec![face]).unwrap();
    brep.add_solid(vec![shell]).unwrap();
    brep
}

/// [`revolved_vase_brep`] の断面の、xz 平面の 3 次の B-spline の制御点（x, z。両端の x は `VASE_RADIUS`）
pub(crate) const VASE_PROFILE: [[f64; 2]; 4] = [[5.0, 0.0], [9.0, 3.0], [3.0, 7.0], [5.0, 10.0]];
/// [`revolved_vase_brep`] の上下の口の半径と、高さ
pub(crate) const VASE_RADIUS: f64 = 5.0;
pub(crate) const VASE_HEIGHT: f64 = 10.0;

/// `VASE_PROFILE` の断面の曲線（定義域 [0, 1]）
pub(crate) fn vase_profile() -> geo_shapes::CurveRef<f64> {
    use geo_contracts::NurbsCurve3DConstructor;
    let points: Vec<_> = VASE_PROFILE
        .iter()
        .map(|&[x, z]| geo_topology::Point3D::new(x, 0.0, z))
        .collect();
    geo_shapes::CurveRef::Nurbs(
        geo_topology::TopoNurbsCurve3D::new(
            3,
            vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
            &points,
            None,
        )
        .unwrap(),
    )
}

/// 試験の B-rep: `VASE_PROFILE` の断面を z 軸のまわりに回した回転の面（u: 軸のまわりの角度、v: 断面）の帯と、
/// 上下の平面のふたで閉じた立体
pub(crate) fn revolved_vase_brep() -> Brep<f64> {
    let surface = geo_shapes::RevolutionSurface3D::new(
        vase_profile(),
        geo_topology::Point3D::new(0.0, 0.0, 0.0),
        up(),
    )
    .unwrap();
    let mut brep = Brep::new(geo_topology::TopologyToleranceSettings::new(BREP_TOLERANCE)).unwrap();
    let bottom = circle_edge(&mut brep, [0.0, 0.0, 0.0], VASE_RADIUS);
    let top = circle_edge(&mut brep, [0.0, 0.0, VASE_HEIGHT], VASE_RADIUS);
    let faces = vec![
        brep.add_face(
            geo_shapes::SurfaceRef::Revolution(surface),
            true,
            vec![vec![edge_use(bottom, true)], vec![edge_use(top, false)]],
        )
        .unwrap(),
        brep.add_face(
            horizontal_plane(0.0, false),
            true,
            vec![vec![edge_use(bottom, false)]],
        )
        .unwrap(),
        brep.add_face(
            horizontal_plane(VASE_HEIGHT, true),
            true,
            vec![vec![edge_use(top, true)]],
        )
        .unwrap(),
    ];
    let shell = brep.add_shell(faces).unwrap();
    brep.add_solid(vec![shell]).unwrap();
    assert!(brep.is_shell_closed(shell));
    brep
}

/// z の正の向き
fn up() -> geo_primitives::Direction3D<f64> {
    geo_primitives::Direction3D::from_vector(geo_topology::Vector3D::new(0.0, 0.0, 1.0)).unwrap()
}

/// 筒の曲面 `side`（下の断面の曲線が v = 0、上が v の大きい側）の帯と、上下の平面のふたで閉じた立体
fn tube_brep(side: geo_shapes::SurfaceRef<f64>) -> Brep<f64> {
    let mut brep = Brep::new(geo_topology::TopologyToleranceSettings::new(BREP_TOLERANCE)).unwrap();
    let mut closed_edge = |z: f64| {
        let curve = tube_section(z);
        let vertex = brep
            .add_vertex(
                geo_topology::Point3D::new(TUBE_PROFILE[0][0], TUBE_PROFILE[0][1], z),
                BREP_TOLERANCE,
            )
            .unwrap();
        brep.add_edge(
            vertex,
            vertex,
            geo_shapes::CurveRef::Nurbs(curve),
            (0.0, 1.0),
            BREP_TOLERANCE,
        )
        .unwrap()
    };
    let (bottom, top) = (closed_edge(0.0), closed_edge(TUBE_HEIGHT));
    let faces = vec![
        brep.add_face(
            side,
            true,
            vec![vec![edge_use(bottom, true)], vec![edge_use(top, false)]],
        )
        .unwrap(),
        brep.add_face(
            horizontal_plane(0.0, false),
            true,
            vec![vec![edge_use(bottom, false)]],
        )
        .unwrap(),
        brep.add_face(
            horizontal_plane(TUBE_HEIGHT, true),
            true,
            vec![vec![edge_use(top, true)]],
        )
        .unwrap(),
    ];
    let shell = brep.add_shell(faces).unwrap();
    brep.add_solid(vec![shell]).unwrap();
    assert!(brep.is_shell_closed(shell));
    brep
}

/// 試験の B-rep: z = 0 の平面の上の、1 辺 10 の正方形の面 1 つ。境界の稜線と頂点は、平面から `height` だけ上にあり、
/// 稜線と頂点の許容誤差は `tolerance`（稜線と面の離れ `height` が、稜線の許容誤差の半分に収まる値を渡す）
pub(crate) fn lifted_square_brep(height: f64, tolerance: f64) -> Brep<f64> {
    use geo_contracts::{InfiniteLine3DConstructor, Plane3DConstructor};
    use geo_shapes::{CurveRef, SurfaceRef};
    use geo_topology::{EdgeUse, TopoInfiniteLine3D, TopoPlane3D, TopologyToleranceSettings};
    let mut brep = Brep::new(TopologyToleranceSettings::new(1.0e-9)).unwrap();
    let points = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]
        .map(|(x, y)| geo_topology::Point3D::new(x, y, height));
    let vertices = points.map(|point| brep.add_vertex(point, tolerance).unwrap());
    let uses: Vec<EdgeUse> = (0..4)
        .map(|index| {
            let (a, b) = (index, (index + 1) % 4);
            let line = TopoInfiniteLine3D::from_two_points(points[a], points[b]).unwrap();
            let edge = brep
                .add_edge(
                    vertices[a],
                    vertices[b],
                    CurveRef::Line(line),
                    (0.0, points[a].distance_to(points[b])),
                    tolerance,
                )
                .unwrap();
            EdgeUse {
                edge,
                forward: true,
            }
        })
        .collect();
    let plane = SurfaceRef::Plane(
        TopoPlane3D::from_three_points(
            geo_topology::Point3D::new(0.0, 0.0, 0.0),
            geo_topology::Point3D::new(1.0, 0.0, 0.0),
            geo_topology::Point3D::new(0.0, 1.0, 0.0),
        )
        .unwrap(),
    );
    brep.add_face(plane, true, vec![uses]).unwrap();
    brep
}

/// 細い面・極を越える球の面・周期のある NURBS 曲面の筒・2 つの面に分けたトーラスの試験の B-rep の、B-rep の全体の
/// 許容誤差（稜線と頂点の許容誤差の下限。稜線ごとの許容誤差は、形ごとに別に決める）
const BREP_TOLERANCE: f64 = 1.0e-9;

/// 試験の B-rep: z = 0 の平面の上の、直線の稜線で (0, −1)・(5, −0.25)・(9, 0.003)・(10, 0)・(9, −0.003)・
/// (5, 0.25)・(0, 1) を結ぶ面 1 つ。(5, ∓0.25) から (9, ±0.003) への 2 本の稜線が、先の (10, 0) の手前で 0.006 だけ
/// 交わる（交わった先の細い部分の平均の幅は約 0.003）。その 2 本と、先の 2 本の稜線の許容誤差は `tip_tolerance`、
/// ほかの稜線の許容誤差は `side_tolerance`
pub(crate) fn thin_tip_brep(tip_tolerance: f64, side_tolerance: f64) -> Brep<f64> {
    use geo_contracts::{InfiniteLine3DConstructor, Plane3DConstructor};
    use geo_shapes::{CurveRef, SurfaceRef};
    use geo_topology::{
        EdgeUse, Point3D, TopoInfiniteLine3D, TopoPlane3D, TopologyToleranceSettings,
    };
    let mut brep = Brep::new(TopologyToleranceSettings::new(BREP_TOLERANCE)).unwrap();
    let points = [
        (0.0, -1.0),
        (5.0, -0.25),
        (9.0, 0.003),
        (10.0, 0.0),
        (9.0, -0.003),
        (5.0, 0.25),
        (0.0, 1.0),
    ]
    .map(|(x, y)| Point3D::new(x, y, 0.0));
    let tolerance = |edge: usize| {
        if (1..=4).contains(&edge) {
            tip_tolerance
        } else {
            side_tolerance
        }
    };
    let vertices: Vec<_> = (0..points.len())
        .map(|index| {
            let (before, after) = ((index + points.len() - 1) % points.len(), index);
            brep.add_vertex(points[index], tolerance(before).max(tolerance(after)))
                .unwrap()
        })
        .collect();
    let uses: Vec<EdgeUse> = (0..points.len())
        .map(|index| {
            let (a, b) = (index, (index + 1) % points.len());
            let line = TopoInfiniteLine3D::from_two_points(points[a], points[b]).unwrap();
            let edge = brep
                .add_edge(
                    vertices[a],
                    vertices[b],
                    CurveRef::Line(line),
                    (0.0, points[a].distance_to(points[b])),
                    tolerance(index),
                )
                .unwrap();
            EdgeUse {
                edge,
                forward: true,
            }
        })
        .collect();
    let plane = SurfaceRef::Plane(
        TopoPlane3D::from_three_points(
            Point3D::new(0.0, 0.0, 0.0),
            Point3D::new(1.0, 0.0, 0.0),
            Point3D::new(0.0, 1.0, 0.0),
        )
        .unwrap(),
    );
    brep.add_face(plane, true, vec![uses]).unwrap();
    brep
}

/// 試験の B-rep: z = 0 の平面の上の、中心 (0, 0)・半径 10 の円の稜線を外側のループ、半径 5 の円の稜線を穴のループ
/// とする面 1 つ。穴の中心は、角度 `angle` の向きに、外側の円との隙間が `gap` になる所に置く。外側の円の稜線の許容
/// 誤差は `outer_tolerance`（穴の円の稜線と頂点の許容誤差は、B-rep の全体の許容誤差）
pub(crate) fn disk_with_near_hole_brep(angle: f64, gap: f64, outer_tolerance: f64) -> Brep<f64> {
    use geo_contracts::{Circle3DConstructor, Circle3DEvaluation, Plane3DConstructor};
    use geo_shapes::{CurveRef, SurfaceRef};
    use geo_topology::{EdgeUse, Point3D, TopoCircle3D, TopoPlane3D, TopologyToleranceSettings};
    let mut brep = Brep::new(TopologyToleranceSettings::new(BREP_TOLERANCE)).unwrap();
    let distance = 10.0 - 5.0 - gap;
    let mut circle = |center: Point3D<f64>, radius: f64, tolerance: f64| {
        let circle = TopoCircle3D::new_xy_plane(center, radius).unwrap();
        let vertex = brep
            .add_vertex(circle.point_at_parameter(0.0), tolerance)
            .unwrap();
        brep.add_edge(
            vertex,
            vertex,
            CurveRef::Circle(circle),
            (0.0, std::f64::consts::TAU),
            tolerance,
        )
        .unwrap()
    };
    let outer = circle(Point3D::new(0.0, 0.0, 0.0), 10.0, outer_tolerance);
    let hole = circle(
        Point3D::new(distance * angle.cos(), distance * angle.sin(), 0.0),
        5.0,
        BREP_TOLERANCE,
    );
    let plane = SurfaceRef::Plane(
        TopoPlane3D::from_three_points(
            Point3D::new(0.0, 0.0, 0.0),
            Point3D::new(1.0, 0.0, 0.0),
            Point3D::new(0.0, 1.0, 0.0),
        )
        .unwrap(),
    );
    // 外側のループは z のまわりの反時計回り、穴のループは時計回り
    brep.add_face(
        plane,
        true,
        vec![
            vec![EdgeUse {
                edge: outer,
                forward: true,
            }],
            vec![EdgeUse {
                edge: hole,
                forward: false,
            }],
        ],
    )
    .unwrap();
    brep
}

/// 試験の B-rep: z = 0 の平面の上の、中心 (0, 0)・半径 20 の円の稜線を外側のループとし、穴のループを 2 つ持つ面
/// 1 つ。1 つ目の穴は、中心 (0, 0)・半径 10 の円の、パラメータ 0 から π/2 までの円弧と、円弧の両端から半径 15 まで
/// 外へ延ばした直線と、その先を結ぶ直線の稜線で囲む（円弧の外の側）。2 つ目の穴は、半径 2 の円で、中心を円弧の
/// パラメータ `angle` の向きに、円弧との隙間が `gap` になる所（円弧の内の側）に置く。円弧の稜線と、その両端の頂点の許容誤差は `arc_tolerance`（ほかは、B-rep
/// の全体の許容誤差）
pub(crate) fn holes_near_each_other_brep(angle: f64, gap: f64, arc_tolerance: f64) -> Brep<f64> {
    use geo_contracts::{
        Circle3DConstructor, Circle3DEvaluation, InfiniteLine3DConstructor, Plane3DConstructor,
    };
    use geo_shapes::{CurveRef, SurfaceRef};
    use geo_topology::{
        EdgeUse, Point3D, TopoCircle3D, TopoInfiniteLine3D, TopoPlane3D, TopologyToleranceSettings,
    };
    use std::f64::consts::{FRAC_PI_2, TAU};
    let mut brep = Brep::new(TopologyToleranceSettings::new(BREP_TOLERANCE)).unwrap();
    let forward = |edge| EdgeUse {
        edge,
        forward: true,
    };
    let mut circle = |center: Point3D<f64>, radius: f64| {
        let circle = TopoCircle3D::new_xy_plane(center, radius).unwrap();
        let vertex = brep
            .add_vertex(circle.point_at_parameter(0.0), BREP_TOLERANCE)
            .unwrap();
        brep.add_edge(
            vertex,
            vertex,
            CurveRef::Circle(circle),
            (0.0, TAU),
            BREP_TOLERANCE,
        )
        .unwrap()
    };
    let origin = Point3D::new(0.0, 0.0, 0.0);
    let outer = circle(origin, 20.0);
    let arc_circle = TopoCircle3D::new_xy_plane(origin, 10.0).unwrap();
    // 円弧のパラメータ `parameter` の向きの、中心からの距離 `distance` の点
    let at = |parameter: f64, distance: f64| {
        let point = arc_circle.point_at_parameter(parameter);
        Point3D::new(
            point.x() * distance / 10.0,
            point.y() * distance / 10.0,
            0.0,
        )
    };
    let small = circle(at(angle, 10.0 - 2.0 - gap), 2.0);
    let corners = [
        at(0.0, 10.0),
        at(FRAC_PI_2, 10.0),
        at(FRAC_PI_2, 15.0),
        at(0.0, 15.0),
    ];
    let vertices: Vec<_> = corners
        .iter()
        .enumerate()
        .map(|(index, &point)| {
            let tolerance = if index < 2 {
                arc_tolerance
            } else {
                BREP_TOLERANCE
            };
            brep.add_vertex(point, tolerance).unwrap()
        })
        .collect();
    let arc = brep
        .add_edge(
            vertices[0],
            vertices[1],
            CurveRef::Circle(arc_circle),
            (0.0, FRAC_PI_2),
            arc_tolerance,
        )
        .unwrap();
    let mut hole = vec![forward(arc)];
    for from in 1..4 {
        let to = (from + 1) % 4;
        let line = TopoInfiniteLine3D::from_two_points(corners[from], corners[to]).unwrap();
        let length = corners[from].distance_to(corners[to]);
        let edge = brep
            .add_edge(
                vertices[from],
                vertices[to],
                CurveRef::Line(line),
                (0.0, length),
                BREP_TOLERANCE,
            )
            .unwrap();
        hole.push(forward(edge));
    }
    let plane = SurfaceRef::Plane(
        TopoPlane3D::from_three_points(
            Point3D::new(0.0, 0.0, 0.0),
            Point3D::new(1.0, 0.0, 0.0),
            Point3D::new(0.0, 1.0, 0.0),
        )
        .unwrap(),
    );
    // 外側のループは z のまわりの反時計回り、穴のループは時計回り
    brep.add_face(
        plane,
        true,
        vec![
            vec![forward(outer)],
            hole,
            vec![EdgeUse {
                edge: small,
                forward: false,
            }],
        ],
    )
    .unwrap();
    brep
}

/// 試験の B-rep: z = 0 の平面の上の、長さ 10 の 2 本の直線の稜線だけで囲む面 1 つ。2 本目の稜線は、1 本目から
/// 0.0001 だけ離れて戻る（幅が 0.0001 の細長い面。稜線と頂点の許容誤差は 0.001）
pub(crate) fn sliver_face_brep() -> Brep<f64> {
    use geo_contracts::{InfiniteLine3DConstructor, Plane3DConstructor};
    use geo_shapes::{CurveRef, SurfaceRef};
    use geo_topology::{
        EdgeUse, Point3D, TopoInfiniteLine3D, TopoPlane3D, TopologyToleranceSettings,
    };
    let tolerance = 0.001;
    let mut brep = Brep::new(TopologyToleranceSettings::new(BREP_TOLERANCE)).unwrap();
    let start = Point3D::new(0.0, 0.0, 0.0);
    let end = Point3D::new(10.0, 0.0, 0.0);
    let vertices = [start, end].map(|point| brep.add_vertex(point, tolerance).unwrap());
    let there = TopoInfiniteLine3D::from_two_points(start, end).unwrap();
    let back = TopoInfiniteLine3D::from_two_points(
        Point3D::new(10.0, 0.0001, 0.0),
        Point3D::new(0.0, 0.0001, 0.0),
    )
    .unwrap();
    let mut add = |from: usize, to: usize, line| {
        let edge = brep
            .add_edge(
                vertices[from],
                vertices[to],
                CurveRef::Line(line),
                (0.0, 10.0),
                tolerance,
            )
            .unwrap();
        EdgeUse {
            edge,
            forward: true,
        }
    };
    let uses = vec![add(0, 1, there), add(1, 0, back)];
    let plane = SurfaceRef::Plane(
        TopoPlane3D::from_three_points(
            Point3D::new(0.0, 0.0, 0.0),
            Point3D::new(1.0, 0.0, 0.0),
            Point3D::new(0.0, 1.0, 0.0),
        )
        .unwrap(),
    );
    brep.add_face(plane, true, vec![uses]).unwrap();
    brep
}

/// 試験の B-rep: 中心が原点・半径 10 の球の上の、3 本の大円の弧で囲む面 1 つ。頂点は (10, 0, 0)・(0, 10, 0)・
/// 北極を `beyond` ラジアンだけ越えた (0, −10 sin `beyond`, 10 cos `beyond`) で、(0, 10, 0) からの経線の稜線が
/// 北極を通る（面積は 100 (π/2 + `beyond`)）。稜線の許容誤差は 0.0001
pub(crate) fn sphere_patch_over_pole_brep(beyond: f64) -> Brep<f64> {
    use geo_contracts::{Circle3DConstructor, SphericalSurface3DConstructor};
    use geo_topology::{Point3D, TopoCircle3D, TopoSphericalSurface3D, Vector3D};
    use std::f64::consts::FRAC_PI_2;
    let mut brep = Brep::new(geo_topology::TopologyToleranceSettings::new(BREP_TOLERANCE)).unwrap();
    let origin = Point3D::new(0.0, 0.0, 0.0);
    let (sin, cos) = beyond.sin_cos();
    let [a, b, c] = [
        Point3D::new(10.0, 0.0, 0.0),
        Point3D::new(0.0, 10.0, 0.0),
        Point3D::new(0.0, -10.0 * sin, 10.0 * cos),
    ]
    .map(|point| brep.add_vertex(point, 0.0).unwrap());
    let direction = |x: f64, y: f64, z: f64| {
        geo_primitives::Direction3D::from_vector(Vector3D::new(x, y, z)).unwrap()
    };
    // 円の角度 t の点は、中心 + 半径 (cos t 基準の向き + sin t (法線 × 基準の向き))
    let mut arc = |from, to, normal, reference, end: f64| {
        let circle = TopoCircle3D::from_frame(origin, normal, reference, 10.0).unwrap();
        brep.add_edge(
            from,
            to,
            geo_shapes::CurveRef::Circle(circle),
            (0.0, end),
            1.0e-4,
        )
        .unwrap()
    };
    let equator = arc(
        a,
        b,
        direction(0.0, 0.0, 1.0),
        direction(1.0, 0.0, 0.0),
        FRAC_PI_2,
    );
    let meridian = arc(
        b,
        c,
        direction(1.0, 0.0, 0.0),
        direction(0.0, 1.0, 0.0),
        FRAC_PI_2 + beyond,
    );
    let back = arc(
        a,
        c,
        direction(0.0, -cos, -sin),
        direction(1.0, 0.0, 0.0),
        FRAC_PI_2,
    );
    let sphere = TopoSphericalSurface3D::new_standard(origin, 10.0).unwrap();
    brep.add_face(
        geo_shapes::SurfaceRef::Sphere(sphere),
        true,
        vec![vec![
            edge_use(equator, true),
            edge_use(meridian, true),
            edge_use(back, false),
        ]],
    )
    .unwrap();
    brep
}
