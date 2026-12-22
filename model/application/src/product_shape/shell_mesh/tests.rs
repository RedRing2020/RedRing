use std::collections::HashMap;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

use super::*;
use crate::product_shape::test_fixtures::{
    BUMP_HEIGHT, EXTRUSION, TUBE_HEIGHT, TUBE_KNOTS, TUBE_PROFILE, bump_brep, cone_brep, cube_brep,
    cylinder_brep, cylinder_with_retraced_edges_brep, degenerate_fan_brep, degenerate_lens_brep,
    disk_with_near_hole_brep, extruded_arch_brep, extruded_ellipse_brep,
    holes_near_each_other_brep, periodic_nurbs_tube_brep, plate_with_hole_brep, seamed_sphere_brep,
    sliver_face_brep, sphere_brep, sphere_patch_over_pole_brep, thin_tip_brep, torus_brep,
};

/// B-rep の三角形が、どの面も内側に点を足し終えていて、閉じていて外を向き（[`closed_volume`]）、体積が `volume` に
/// 近いことを確かめる
fn assert_closed(mesh: &ShellMesh, volume: f64) {
    assert_closed_apart_from(mesh, volume, &[]);
}

/// [`assert_closed`] と同じことを確かめる。ただし、点 `apexes` の頂点では、頂点の法線と三角形の法線を比べない
/// （[`closed_volume_apart_from`]）
fn assert_closed_apart_from(mesh: &ShellMesh, volume: f64, apexes: &[Point3D<f64>]) {
    for position in 0..mesh.faces.len() {
        mesh.face_within_tolerance(position).unwrap();
    }
    let total = closed_volume_apart_from(mesh, apexes);
    assert!(
        (total - volume).abs() < volume * 0.02,
        "volume {total}, expected {volume}"
    );
}

/// B-rep の三角形が閉じていて（どの辺も、2 つの三角形が逆向きに使う）、外を向く（頂点の法線と三角形の法線が同じ
/// 側）ことを確かめ、体積を返す
fn closed_volume(mesh: &ShellMesh) -> f64 {
    closed_volume_apart_from(mesh, &[])
}

/// [`closed_volume`] と同じことを確かめ、体積を返す。ただし、点 `apexes` の頂点では、頂点の法線と三角形の法線を
/// 比べない
fn closed_volume_apart_from(mesh: &ShellMesh, apexes: &[Point3D<f64>]) -> f64 {
    let mut directed: HashMap<(usize, usize), usize> = HashMap::new();
    let mut total = 0.0;
    let center = mesh
        .points
        .iter()
        .fold(Vector3D::new(0.0, 0.0, 0.0), |sum, point| {
            sum + Vector3D::new(point.x(), point.y(), point.z())
        })
        * (1.0 / mesh.points.len() as f64);
    for face in &mesh.faces {
        let face = face.as_ref().unwrap();
        for &triangle in &face.triangles {
            let [a, b, c] = triangle.map(|corner| face.vertices[corner as usize] as usize);
            for (from, to) in [(a, b), (b, c), (c, a)] {
                *directed.entry((from, to)).or_default() += 1;
            }
            let [p, q, r] = [a, b, c].map(|index| mesh.points[index]);
            let normal = Vector3D::from_points(p, q).cross(Vector3D::from_points(p, r));
            for corner in triangle {
                if apexes.contains(&mesh.points[face.vertices[corner as usize] as usize]) {
                    continue;
                }
                assert!(
                    normal.dot(Vector3D::new(
                        f64::from(face.normals[corner as usize].x()),
                        f64::from(face.normals[corner as usize].y()),
                        f64::from(face.normals[corner as usize].z()),
                    )) > 0.0,
                    "{triangle:?} faces against its vertex normals"
                );
            }
            let offset =
                |point: Point3D<f64>| Vector3D::new(point.x(), point.y(), point.z()) - center;
            total += offset(p).dot(offset(q).cross(offset(r))) / 6.0;
        }
    }
    for (&(from, to), &count) in &directed {
        assert_eq!(
            count, 1,
            "the edge {from}-{to} is used twice in one direction"
        );
        assert!(
            directed.contains_key(&(to, from)),
            "the edge {from}-{to} is used by one triangle only"
        );
    }
    total
}

#[test]
fn faces_stopped_at_a_limit_keep_their_triangles_but_are_refused_within_tolerance() {
    let cases = [
        // NURBS 曲面の山の面は、初めの格子だけでは許容弦誤差を守れず、内側に点を足す
        (
            bump_brep(),
            25.0 * BUMP_HEIGHT,
            0.05,
            MAX_FACE_POINTS,
            0,
            FaceTriangulationError::NotConverged,
        ),
        // トーラスの面の格子は、許容弦誤差 0.001 で 12 万点ほどになる
        (
            torus_brep(),
            2.0 * PI * PI * 20.0 * 25.0,
            0.001,
            5_000,
            MAX_REFINEMENT_PASSES,
            FaceTriangulationError::TooManyPoints,
        ),
    ];
    for (brep, volume, chord_tolerance, max_points, max_passes, reason) in cases {
        let mesh = triangulate_brep_within(&brep, chord_tolerance, max_points, max_passes);
        // 上限で終えた面も三角形を持ち、B-rep の全体で閉じていて、頂点の法線と三角形の向きが合う
        let total = closed_volume(&mesh);
        assert!(
            (total - volume).abs() < volume * 0.05,
            "volume {total}, expected {volume}"
        );
        let stopped: Vec<usize> = (0..mesh.faces.len())
            .filter(|&position| mesh.faces[position].as_ref().unwrap().stopped_by.is_some())
            .collect();
        assert!(!stopped.is_empty(), "{reason}");
        // 許容弦誤差を守る三角形としては、上限で終えた面だけを断る
        for position in 0..mesh.faces.len() {
            let face = mesh.face_within_tolerance(position);
            if stopped.contains(&position) {
                assert_eq!(face.unwrap_err(), ShellFaceError::Triangulation(reason));
            } else {
                face.unwrap();
            }
        }
        // 上限を置かなければ、どの面も足し終える
        assert_closed(&triangulate_brep(&brep, chord_tolerance), volume);
    }
}

#[test]
fn closed_shells_are_triangulated_without_gaps() {
    for (brep, volume) in [
        (cube_brep(), 1000.0),
        (cylinder_brep(), PI * 100.0 * 20.0),
        (sphere_brep(), 4.0 / 3.0 * PI * 1000.0),
        (torus_brep(), 2.0 * PI * PI * 20.0 * 25.0),
        (
            plate_with_hole_brep(),
            40.0 * 30.0 * 10.0 - PI * 25.0 * 10.0,
        ),
        // 継ぎ目の稜線が極を通る面（行きと帰りの使用が、極の線の 1 周だけ離れる）
        (seamed_sphere_brep(), 4.0 / 3.0 * PI * 1000.0),
        (cone_brep(), PI * 1000.0 / 3.0),
        // 押し出しの面（NURBS 曲線を押し出した面と、周期のある楕円を押し出した面）
        (extruded_arch_brep(), 2.0 / 3.0 * 10.0 * 4.0 * EXTRUSION[2]),
        (extruded_ellipse_brep(), PI * 6.0 * 3.0 * EXTRUSION[2]),
    ] {
        let mesh = triangulate_brep(&brep, 0.05);
        assert_closed(&mesh, volume);
    }
}

/// 三角形ごとに頂点・辺・内側の 28 点（重心座標が (i, j, k) / 6 の点）をとり、曲面への最短距離 `distance` が
/// 許容弦誤差以下であることを確かめる
fn assert_within_tolerance(
    mesh: &ShellMesh,
    distance: impl Fn(Point3D<f64>) -> f64,
    chord_tolerance: f64,
) {
    for position in 0..mesh.faces.len() {
        let face = mesh.face_within_tolerance(position).unwrap();
        for triangle in &face.triangles {
            let [a, b, c] =
                triangle.map(|corner| mesh.points[face.vertices[corner as usize] as usize]);
            for i in 0..=6 {
                for j in 0..=6 - i {
                    let (s, t) = (i as f64 / 6.0, j as f64 / 6.0);
                    let sample = Point3D::new(
                        a.x() * (1.0 - s - t) + b.x() * s + c.x() * t,
                        a.y() * (1.0 - s - t) + b.y() * s + c.y() * t,
                        a.z() * (1.0 - s - t) + b.z() * s + c.z() * t,
                    );
                    let deviation = distance(sample);
                    assert!(
                        deviation <= chord_tolerance * (1.0 + 1.0e-9),
                        "{deviation} in {triangle:?}"
                    );
                }
            }
        }
    }
}

/// 試験の B-rep の球（半径 10）とトーラス（中心の円の半径 20・管の半径 5）を、許容弦誤差 `chord_tolerance` で
/// 三角形に分け、閉じていて、三角形の内側でも許容弦誤差を守ることを確かめる
fn assert_sphere_and_torus(chord_tolerance: f64) {
    let origin = Point3D::new(0.0, 0.0, 0.0);
    let sphere = triangulate_brep(&sphere_brep(), chord_tolerance);
    assert_closed(&sphere, 4.0 / 3.0 * PI * 1000.0);
    assert_within_tolerance(
        &sphere,
        |point| (point.distance_to(origin) - 10.0).abs(),
        chord_tolerance,
    );
    let torus = triangulate_brep(&torus_brep(), chord_tolerance);
    assert_closed(&torus, 2.0 * PI * PI * 20.0 * 25.0);
    assert_within_tolerance(
        &torus,
        |point| ((point.x().hypot(point.y()) - 20.0).hypot(point.z()) - 5.0).abs(),
        chord_tolerance,
    );
}

#[test]
fn sphere_and_torus_shells_meet_the_machining_tolerance() {
    assert_sphere_and_torus(0.001);
}

#[test]
#[ignore = "許容弦誤差 0.0001 で、トーラスの面が 122 万点ほどになる（確かめも含めて、リリースのビルドで 15 秒ほど）。cargo test --release -- --ignored で確かめる"]
fn sphere_and_torus_shells_meet_the_finest_machining_tolerance() {
    assert_sphere_and_torus(0.0001);
}

/// 試験の B-rep の NURBS 曲面の山 (10 u, 10 v, 9 h u (1 − u) v (1 − v)) への、点 `point` からの最短距離（底の平面
/// z = 0 の点は 0）
fn bump_distance(point: Point3D<f64>) -> f64 {
    if point.z() == 0.0 {
        return 0.0;
    }
    let scale = 9.0 * BUMP_HEIGHT;
    let height = |u: f64, v: f64| scale * u * (1.0 - u) * v * (1.0 - v);
    // 曲面の上の点と点 `point` の差が、u・v の向きの接線に垂直になる (u, v) を、ガウス・ニュートン法で求める
    let (mut u, mut v) = (point.x() / 10.0, point.y() / 10.0);
    for _ in 0..32 {
        let difference = [
            10.0 * u - point.x(),
            10.0 * v - point.y(),
            height(u, v) - point.z(),
        ];
        let tangent_u = [10.0, 0.0, scale * (1.0 - 2.0 * u) * v * (1.0 - v)];
        let tangent_v = [0.0, 10.0, scale * u * (1.0 - u) * (1.0 - 2.0 * v)];
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let (a, b, c) = (
            dot(tangent_u, tangent_u),
            dot(tangent_u, tangent_v),
            dot(tangent_v, tangent_v),
        );
        let (p, q) = (-dot(difference, tangent_u), -dot(difference, tangent_v));
        let determinant = a * c - b * b;
        // 曲面の範囲の外（式を延ばした曲面）に出ないよう、範囲に収める
        u = (u + (c * p - b * q) / determinant).clamp(0.0, 1.0);
        v = (v + (a * q - b * p) / determinant).clamp(0.0, 1.0);
    }
    point.distance_to(Point3D::new(10.0 * u, 10.0 * v, height(u, v)))
}

/// `TUBE_PROFILE` の断面の曲線で囲む面積（曲線の上の細かい点を結んだ多角形の面積）
fn tube_profile_area() -> f64 {
    use geo_contracts::NurbsCurve3DConstructor;
    let points: Vec<_> = TUBE_PROFILE
        .iter()
        .map(|&[x, y]| Point3D::new(x, y, 0.0))
        .collect();
    let curve = geo_shapes::CurveRef::Nurbs(
        geo_topology::TopoNurbsCurve3D::new(3, TUBE_KNOTS.to_vec(), &points, None).unwrap(),
    );
    let count = 100_000;
    let on_curve = |index: usize| curve.point_at_parameter((index % count) as f64 / count as f64);
    (0..count)
        .map(|index| {
            let (a, b) = (on_curve(index), on_curve(index + 1));
            a.x() * b.y() - b.x() * a.y()
        })
        .sum::<f64>()
        / 2.0
}

/// 粗い許容弦誤差（表示の既定）と、細かい許容弦誤差（モデルの許容誤差の既定）
const COARSE_CHORD_TOLERANCE: f64 = 0.05;
const FINE_CHORD_TOLERANCE: f64 = 0.001;

#[test]
fn a_band_on_a_periodic_nurbs_surface_is_triangulated() {
    let volume = tube_profile_area() * TUBE_HEIGHT;
    for chord_tolerance in [COARSE_CHORD_TOLERANCE, FINE_CHORD_TOLERANCE] {
        let mesh = triangulate_brep(&periodic_nurbs_tube_brep(), chord_tolerance);
        assert_closed(&mesh, volume);
    }
}

#[test]
fn nurbs_surface_face_meets_the_chord_tolerance() {
    for chord_tolerance in [0.05, 0.001] {
        let mesh = triangulate_brep(&bump_brep(), chord_tolerance);
        assert_closed(&mesh, 25.0 * BUMP_HEIGHT);
        assert_within_tolerance(&mesh, bump_distance, chord_tolerance);
    }
}

/// 曲面への最短距離を詰める繰り返しの回数の上限
const DISTANCE_ITERATIONS: usize = 32;
/// 曲面への最短距離を詰め終える、(u, v) の動きの幅
const DISTANCE_CONVERGED_STEP: f64 = 1.0e-12;

/// 定義域が u・v とも 0〜1 の曲面への、点 `point` からの最短距離（底の平面 z = 0 の点は 0）。曲面の点と偏導関数は
/// `at`（(u, v) の点、u・v の向きの偏導関数）
///
/// `initial` が返す点の (u, v) の目安から、ガウス・ニュートン法で詰める。縮退点で偏導関数が決まらなければ、そこで
/// 終える（求めた距離は、最短距離より小さくならない）。
fn surface_distance(
    point: Point3D<f64>,
    initial: impl Fn(Point3D<f64>) -> (f64, f64),
    at: impl Fn(f64, f64) -> (Point3D<f64>, Vector3D<f64>, Vector3D<f64>),
) -> f64 {
    if point.z() == 0.0 {
        return 0.0;
    }
    let (u, v) = initial(point);
    let (mut u, mut v) = (u.clamp(0.0, 1.0), v.clamp(0.0, 1.0));
    for _ in 0..DISTANCE_ITERATIONS {
        let (here, tangent_u, tangent_v) = at(u, v);
        let difference = Vector3D::from_points(point, here);
        let (a, b, c) = (
            tangent_u.dot(tangent_u),
            tangent_u.dot(tangent_v),
            tangent_v.dot(tangent_v),
        );
        let (p, q) = (-difference.dot(tangent_u), -difference.dot(tangent_v));
        let determinant = a * c - b * b;
        if !(determinant.is_finite() && determinant > 0.0) {
            break;
        }
        // 曲面の範囲の外（式を延ばした曲面）に出ないよう、範囲に収める
        let (next_u, next_v) = (
            (u + (c * p - b * q) / determinant).clamp(0.0, 1.0),
            (v + (a * q - b * p) / determinant).clamp(0.0, 1.0),
        );
        let moved = (next_u - u).abs().max((next_v - v).abs());
        (u, v) = (next_u, next_v);
        if moved <= DISTANCE_CONVERGED_STEP {
            break;
        }
    }
    point.distance_to(at(u, v).0)
}

/// 縮退パッチの試験の B-rep の曲面の、横の座標 `y`（(u, v) の y、u・v の向きの偏導関数）の曲面
/// (10 u, y, 9 h u (1 − u) v (1 − v))（h は `BUMP_HEIGHT`）の、(u, v) の点と偏導関数
fn degenerate_bump_at(
    u: f64,
    v: f64,
    (y, y_u, y_v): (f64, f64, f64),
) -> (Point3D<f64>, Vector3D<f64>, Vector3D<f64>) {
    let scale = 9.0 * BUMP_HEIGHT;
    (
        Point3D::new(10.0 * u, y, scale * u * (1.0 - u) * v * (1.0 - v)),
        Vector3D::new(10.0, y_u, scale * (1.0 - 2.0 * u) * v * (1.0 - v)),
        Vector3D::new(0.0, y_v, scale * u * (1.0 - u) * (1.0 - 2.0 * v)),
    )
}

#[test]
fn faces_on_nurbs_surfaces_with_sides_degenerating_to_points_meet_the_chord_tolerance() {
    // 扇形の曲面 (10 u, 10 u v, …) と、レンズ形の曲面 (10 u, 20 u (1 − u) (2 v − 1), …) の、x・y から解いた (u, v)
    // と、(u, v) の点と偏導関数（u と v を入れ替えた曲面も、形は同じ）
    let fan_uv = |point: Point3D<f64>| (point.x() / 10.0, point.y() / point.x());
    let fan_at = |u: f64, v: f64| degenerate_bump_at(u, v, (10.0 * u * v, 10.0 * v, 10.0 * u));
    let lens_uv = |point: Point3D<f64>| {
        let u = point.x() / 10.0;
        (u, 0.5 + point.y() / (40.0 * u * (1.0 - u)))
    };
    let lens_at = |u: f64, v: f64| {
        let width = 20.0 * u * (1.0 - u);
        let side = 2.0 * v - 1.0;
        degenerate_bump_at(
            u,
            v,
            (width * side, 20.0 * (1.0 - 2.0 * u) * side, 2.0 * width),
        )
    };
    type Uv<'a> = &'a dyn Fn(Point3D<f64>) -> (f64, f64);
    type At<'a> = &'a dyn Fn(f64, f64) -> (Point3D<f64>, Vector3D<f64>, Vector3D<f64>);
    // 試験の B-rep（u と v を入れ替えるか）、体積、(u, v) の目安、(u, v) の点と偏導関数、縮退点
    type Case<'a> = (
        fn(bool) -> Brep<f64>,
        f64,
        Uv<'a>,
        At<'a>,
        &'a [Point3D<f64>],
    );
    let (origin, end) = (Point3D::new(0.0, 0.0, 0.0), Point3D::new(10.0, 0.0, 0.0));
    let cases: [Case; 2] = [
        (
            degenerate_fan_brep,
            12.5 * BUMP_HEIGHT,
            &fan_uv,
            &fan_at,
            &[origin],
        ),
        (
            degenerate_lens_brep,
            20.0 * BUMP_HEIGHT,
            &lens_uv,
            &lens_at,
            &[origin, end],
        ),
    ];
    for (brep, volume, initial, at, apexes) in cases {
        for transposed in [false, true] {
            let brep = brep(transposed);
            for chord_tolerance in [COARSE_CHORD_TOLERANCE, FINE_CHORD_TOLERANCE] {
                let mesh = triangulate_brep(&brep, chord_tolerance);
                // 縮退点では、曲面の法線が近づく向きで変わり、頂点の法線（まわりの三角形の法線の平均）が、縮退点と
                // 1 本の線（縮退点を通る (u, v) の線）の上の 2 点を結ぶ細い三角形の法線と、ほぼ直角になるため、
                // 縮退点の頂点の法線は比べない
                assert_closed_apart_from(&mesh, volume, apexes);
                assert_within_tolerance(
                    &mesh,
                    |point| surface_distance(point, initial, at),
                    chord_tolerance,
                );
            }
        }
    }
}

/// 円錐の一部を表す 3 次の NURBS 曲面（u = 0 で半径 20 の 4 分の 1 の円に近い線、u の終わり `u_end` で頂点の
/// 1 点に縮退する。u の向きの線はまっすぐ）を、原点から離れた所（座標の丸め誤差の大きい所）に置いたもの
fn collapsed_side_surface(u_end: f64) -> SurfaceRef<f64> {
    use geo_contracts::NurbsSurface3DConstructor;
    // 4 分の 1 の円を 3 次のベジエ曲線で近似する制御点の、中の 2 点の位置
    let handle = 20.0 * 0.552_284_749_8;
    let arc = [(20.0, 0.0), (20.0, handle), (handle, 20.0), (0.0, 20.0)];
    let control_points: Vec<Vec<_>> = (0..4)
        .map(|i| {
            let ratio = 1.0 - i as f64 / 3.0;
            arc.iter()
                .map(|&(x, y)| {
                    geo_topology::Point3D::new(
                        200.0 + ratio * x,
                        100.0 + ratio * y,
                        -5000.0 + (1.0 - ratio) * 10.0,
                    )
                })
                .collect()
        })
        .collect();
    let u_knots = vec![0.0, 0.0, 0.0, 0.0, u_end, u_end, u_end, u_end];
    let v_knots = vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];
    SurfaceRef::Nurbs(
        geo_topology::TopoNurbsSurface3D::new(3, 3, u_knots, v_knots, &control_points, None)
            .unwrap(),
    )
}

#[test]
fn a_nurbs_side_collapsed_to_a_point_does_not_make_the_grid_fine() {
    let max_angle = Angle::from_degrees(MAX_CHORD_ANGLE_DEGREES);
    let u_end = 0.005_154_953_853_047_42;
    let surface = collapsed_side_surface(u_end);
    // 面の (u, v) の範囲（u は 0〜`u_high`、v は 0〜1）を囲むループ
    let loops = |u_high: f64| {
        vec![
            [(0.0, 0.0), (u_high, 0.0), (u_high, 1.0), (0.0, 1.0)]
                .iter()
                .enumerate()
                .map(|(vertex, &(u, v))| LoopPoint {
                    vertex,
                    uv: Point2D::new(u, v),
                    point: surface.point_at_uv(u, v).unwrap(),
                })
                .collect::<Vec<_>>(),
        ]
    };
    for chord_tolerance in [0.05, 0.001] {
        // 範囲が縮退点の辺のちょうどまでなら、その辺の上の点は同じ点になり、曲がりを測らない
        let (_, expected) =
            FaceSurface::new(&surface, &loops(u_end)).steps(chord_tolerance, max_angle);
        let expected = expected.unwrap();
        // 範囲が縮退点の辺のわずかに手前まで（ループの点の丸め）でも、その辺の上の点の、丸め誤差で決まる曲がりを
        // 刻みに使わない
        // 範囲が縮退点の辺の丸めほど手前までなら、その辺の上の点の曲がりの半径から求めた刻みは、実際の曲がりの刻み
        // よりずっと小さい（試験が、丸め誤差で決まる曲がりを含むことを確かめる）
        let face = FaceSurface::new(&surface, &loops(u_end * (1.0 - 1.0e-15)));
        let noisy = face.measure.as_ref().unwrap().bends.1.iter().any(|bend| {
            bend.length <= 2.0 * chord_tolerance
                && chord_angle_step(bend.radius, chord_tolerance, max_angle) * bend.radius
                    / bend.speed
                    < 0.1 * expected
        });
        assert!(noisy, "a bend on the collapsed side is measured");
        for u_high in [u_end * (1.0 - 1.0e-15), u_end * (1.0 - 1.0e-12)] {
            let face = FaceSurface::new(&surface, &loops(u_high));
            let (step_u, step_v) = face.steps(chord_tolerance, max_angle);
            assert_eq!(step_u, Some(u_high), "the lines along u are straight");
            let step_v = step_v.unwrap();
            assert!(
                (step_v - expected).abs() <= expected * 1.0e-9,
                "step {step_v}, expected {expected}"
            );
        }
    }
}

#[test]
fn a_thin_crossing_is_removed_within_the_tolerance_of_its_own_edges() {
    // 交わった細い部分（平均の幅は約 0.003）は、交わる稜線の許容誤差と許容弦誤差の和（0.011）より細いので捨てる
    let mesh = triangulate_brep(&thin_tip_brep(0.01, 0.0001), 0.001);
    assert!(mesh.faces[0].is_ok());
    // 交わる稜線の許容誤差と許容弦誤差の和（0.0011）より太いので、ほかの稜線の許容誤差（0.01）が大きくても捨てない
    let mesh = triangulate_brep(&thin_tip_brep(0.0001, 0.01), 0.001);
    assert!(matches!(mesh.faces[0], Err(ShellFaceError::Crossing)));
}

#[test]
fn an_edge_is_not_divided_again_finer_than_its_own_tolerance() {
    // 外側の円（半径 10）を許容弦誤差 0.05 で分けた弦は、真ん中で円から約 0.048 内に入り、そこへ隙間 0.01 で近づく
    // 穴の円と交わる
    let chord_tolerance: f64 = 0.05;
    let step = TAU / (TAU / (2.0 * (1.0 - chord_tolerance / 10.0).acos())).ceil();
    let disk = |gap: f64, outer_tolerance: f64| {
        triangulate_brep(
            &disk_with_near_hole_brep(step / 2.0, gap, outer_tolerance),
            chord_tolerance,
        )
    };
    // 面の三角形の頂点のうち、外側の円の上の点の数
    let outer_points = |mesh: &ShellMesh| {
        let face = mesh.face_within_tolerance(0).unwrap();
        face.vertices
            .iter()
            .filter(|&&index| {
                (mesh.points[index as usize].distance_to(Point3D::origin()) - 10.0).abs() < 1.0e-9
            })
            .count()
    };
    // 穴が離れていて交わらない面の、外側の円の点の数（初めに分けた点）
    let divided_once = outer_points(&disk(2.0, chord_tolerance));
    // 外側の円の稜線の許容誤差（0.05）が、半分にした許容弦誤差（0.025）より大きいので、分け直さない。穴のうち外側の
    // ループの外に出た細い部分を捨てて、三角形に分ける
    assert_eq!(outer_points(&disk(0.01, chord_tolerance)), divided_once);
    // 稜線の許容誤差が小さければ、分け直して交わりをなくす
    assert!(outer_points(&disk(0.01, 1.0e-6)) > divided_once);
}

#[test]
fn holes_crossing_each_other_are_divided_again_finer_than_the_edge_tolerance() {
    // 穴の円弧（半径 10）を許容弦誤差 0.05 で分けた弦は、真ん中で円弧から約 0.048 内に入り、そこへ隙間 0.01 で近づく
    // 別の穴の円と交わる。穴どうしの交わりは細い部分として捨てられないので、円弧の稜線の許容誤差（0.05）が、半分に
    // した許容弦誤差（0.025）より大きくても、分け直して交わりをなくす
    let chord_tolerance: f64 = 0.05;
    let step = FRAC_PI_2 / (FRAC_PI_2 / (2.0 * (1.0 - chord_tolerance / 10.0).acos())).ceil();
    let mesh = triangulate_brep(
        &holes_near_each_other_brep(3.5 * step, 0.01, chord_tolerance),
        chord_tolerance,
    );
    assert!(!mesh.face_within_tolerance(0).unwrap().triangles.is_empty());
}

#[test]
fn faces_with_edges_retraced_by_the_same_loop_are_triangulated() {
    for chord_tolerance in [0.05, 0.001] {
        let mesh = triangulate_brep(&cylinder_with_retraced_edges_brep(), chord_tolerance);
        assert_closed(&mesh, PI * 100.0 * 20.0);
    }
}

#[test]
fn a_face_whose_loop_has_no_area_has_no_triangles() {
    // 2 本の直線の稜線は、点に分けると両端だけになり、弦が重なる（面積のないループ）
    let mesh = triangulate_brep(&sliver_face_brep(), 0.01);
    let face = mesh.face_within_tolerance(0).unwrap();
    assert!(face.triangles.is_empty());
    assert!(face.vertices.is_empty());
}

#[test]
fn a_sphere_face_whose_edge_passes_over_the_pole_is_triangulated() {
    // 経線の稜線は、北極を 0.2 ラジアン越えた頂点まで続く（パラメータ曲線は、v が極を越えて続く直線）
    let beyond = 0.2;
    let mesh = triangulate_brep(&sphere_patch_over_pole_brep(beyond), 0.01);
    let face = mesh.face_within_tolerance(0).unwrap();
    let point = |vertex: u32| mesh.points[face.vertices[vertex as usize] as usize];
    let area: f64 = face
        .triangles
        .iter()
        .map(|&[a, b, c]| {
            let (a, b, c) = (point(a), point(b), point(c));
            (b - a).cross(c - a).length() / 2.0
        })
        .sum();
    // 面は x と z が 0 以上の側にある
    for &vertex in &face.vertices {
        let point = mesh.points[vertex as usize];
        assert!(point.x() > -1.0e-6 && point.z() > -1.0e-6, "{point:?}");
    }
    let expected = 100.0 * (std::f64::consts::FRAC_PI_2 + beyond);
    assert!(
        (area - expected).abs() < expected * 0.01,
        "area {area}, expected {expected}"
    );
}

#[test]
fn a_sphere_face_with_a_point_exactly_on_the_pole_is_triangulated() {
    // 半径 10 の球の面で、赤道（u が 0 から π/2）、u = π/2 の経線（北極にちょうど重なる点を通り、極を 0.2 ラジアン
    // 越える）、北極を越えた点から (10, 0, 0) へ戻る大円で囲む（面積は 100 (π/2 + 0.2)）
    use geo_contracts::SphericalSurface3DConstructor;
    use std::f64::consts::FRAC_PI_2;
    let beyond = 0.2;
    let sphere =
        geo_topology::TopoSphericalSurface3D::new_standard(Point3D::new(0.0, 0.0, 0.0), 10.0)
            .unwrap();
    let surface = SurfaceRef::Sphere(sphere);
    let mut points: Vec<Point3D<f64>> = Vec::new();
    let mut at = |uv: (f64, f64)| {
        let point = surface.point_at_uv(uv.0, uv.1).unwrap();
        points.push(point);
        LoopPoint {
            vertex: points.len() - 1,
            uv: Point2D::new(uv.0, uv.1),
            point,
        }
    };
    let mut loop_points = Vec::new();
    // 赤道（終わりの点は、次の経線の始めの点）
    for k in 0..40 {
        loop_points.push(at((FRAC_PI_2 * (k as f64 / 40.0), 0.0)));
    }
    // 経線（パラメータ曲線は、v が極を越えて続く直線。k = 40 の点は北極にちょうど重なり、次の点は極を越えた終わりの
    // 点。極を越えた点を反対側に写すとき、重なる点の反対側の表し方がないと、極の線を斜めに渡る辺が範囲の辺と交わる）
    let mut meridian: Vec<LoopPoint> = (0..=40)
        .map(|k| at((FRAC_PI_2, FRAC_PI_2 * (k as f64 / 40.0))))
        .collect();
    meridian.push(at((FRAC_PI_2, FRAC_PI_2 + beyond)));
    let mut meridian = fold_over_poles(&meridian, |_| unreachable!()).unwrap();
    meridian.pop();
    loop_points.extend(meridian);
    // 北極を越えた点から (10, 0, 0) へ戻る大円（始めの点は経線の終わりの点なので、経線の側では除いた）
    let (sin, cos) = beyond.sin_cos();
    for k in (1..=40).rev() {
        let t = FRAC_PI_2 * (k as f64 / 40.0);
        let (x, y, z) = (t.cos(), -sin * t.sin(), cos * t.sin());
        loop_points.push(at((y.atan2(x), z.asin())));
    }
    let loops = vec![loop_points];
    let settings = FaceTriangulationSettings {
        chord_tolerance: 0.01,
        max_angle: Angle::from_degrees(MAX_CHORD_ANGLE_DEGREES),
        max_points: 100_000,
        max_passes: 64,
    };
    let face_surface = FaceSurface::new(&surface, &loops);
    let region = FaceRegion::new(&loops, &face_surface, &settings).unwrap();
    assert!(region.crossing_edges().is_empty());
    let triangulation = region.triangulate(&face_surface, &settings).unwrap();
    assert_eq!(triangulation.stopped_by, None);
    let point = |vertex: FaceVertex| match vertex {
        FaceVertex::Boundary(index) => points[index],
        FaceVertex::Added(index) => triangulation.added[index].point,
    };
    // 同じ頂点を 2 つ含む三角形（極でつぶれる三角形）はなく、極に重なる点を使う
    for triangle in &triangulation.triangles {
        assert!(
            triangle[0] != triangle[1] && triangle[1] != triangle[2] && triangle[2] != triangle[0],
            "{triangle:?}"
        );
    }
    let on_pole = FaceVertex::Boundary(80);
    assert!((point(on_pole) - Point3D::new(0.0, 0.0, 10.0)).length() < 1.0e-9);
    assert!(
        triangulation
            .triangles
            .iter()
            .flatten()
            .any(|&vertex| vertex == on_pole)
    );
    let area: f64 = triangulation
        .triangles
        .iter()
        .map(|&[a, b, c]| {
            let (a, b, c) = (point(a), point(b), point(c));
            (b - a).cross(c - a).length() / 2.0
        })
        .sum();
    let expected = 100.0 * (FRAC_PI_2 + beyond);
    assert!(
        (area - expected).abs() < expected * 0.01,
        "area {area}, expected {expected}"
    );
}

#[test]
fn a_point_exactly_on_the_pole_gets_its_other_side_before_the_points_beyond() {
    // 経線の上で、2 つ目の点が北極にちょうど重なり、3 つ目の点が極を越える
    let pole = std::f64::consts::FRAC_PI_2;
    let at = |vertex: usize, v: f64| LoopPoint {
        vertex,
        uv: Point2D::new(0.5, v),
        point: Point3D::new(0.0, 0.0, 0.0),
    };
    let points = [at(0, pole - 0.2), at(1, pole), at(2, pole + 0.2)];
    let folded = fold_over_poles(&points, |_| Some((9, Point3D::new(0.0, 0.0, 10.0)))).unwrap();
    let uv: Vec<(usize, f64, f64)> = folded
        .iter()
        .map(|point| (point.vertex, point.uv.x(), point.uv.y()))
        .collect();
    // 極に重なる点の後に、その点の極の反対側の表し方（同じ頂点）を置き、極を越えた点は反対側に写す。極の点
    // （番号 9）は使わない（同じ 3 次元の点に 2 つの番号を付けない）
    assert_eq!(
        uv,
        vec![
            (0, 0.5, pole - 0.2),
            (1, 0.5, pole),
            (1, 0.5 + PI, pole),
            (2, 0.5 + PI, PI - (pole + 0.2)),
        ]
    );
}

#[test]
fn a_point_on_the_pole_inside_an_edge_becomes_a_pole_line() {
    // 南極を通る経線の稜線の、途中の点が極にちょうど重なり、パラメータ曲線は、極の点に前の側の u（π）を与え、極の
    // 先の点を u = 2π で返す
    let pole = -std::f64::consts::FRAC_PI_2;
    let at = |vertex: usize, u: f64, v: f64| LoopPoint {
        vertex,
        uv: Point2D::new(u, v),
        point: Point3D::new(0.0, 0.0, 0.0),
    };
    let points = [
        at(0, PI, pole + 0.4),
        at(1, PI, pole + 0.2),
        at(2, PI, pole),
        at(3, TAU, pole + 0.2),
        at(4, TAU, pole + 0.4),
    ];
    let uv: Vec<(usize, f64, f64)> = pole_lines_inside_use(&points, &[pole, -pole], &[])
        .iter()
        .map(|point| (point.vertex, point.uv.x(), point.uv.y()))
        .collect();
    // 極の点は、極の線の上の、前の点の u と次の点の u の 2 点（同じ頂点）になる
    assert_eq!(
        uv,
        vec![
            (0, PI, pole + 0.4),
            (1, PI, pole + 0.2),
            (2, PI, pole),
            (2, TAU, pole),
            (3, TAU, pole + 0.2),
            (4, TAU, pole + 0.4),
        ]
    );
    // 極を通っても u が変わらなければ（極を越えて v が続くパラメータ曲線。前と次の点の u が丸め誤差だけ違っても）、
    // 極の点はそのまま
    let straight = [
        at(0, 0.5, pole + 0.2),
        at(1, 0.5, pole + 1.0e-14),
        at(2, 0.5 + f64::EPSILON, pole - 0.2),
    ];
    assert_eq!(
        pole_lines_inside_use(&straight, &[pole], &[]),
        straight.to_vec()
    );
}
