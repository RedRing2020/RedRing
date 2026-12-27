use std::collections::HashMap;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// 試験で使う、曲線の分け方・三角形分割の角度の上限（度）
const MAX_CHORD_ANGLE_DEGREES: f64 = 20.0;

use super::*;
use crate::Vector3D;

fn settings(chord_tolerance: f64) -> FaceTriangulationSettings {
    FaceTriangulationSettings {
        chord_tolerance,
        max_angle: Angle::from_degrees(MAX_CHORD_ANGLE_DEGREES),
        max_points: 200_000,
        max_passes: 64,
    }
}

/// 3 次元の点を、曲面の上の点にする前の値（`region` が置き換える）
fn unplaced() -> Point3D<f64> {
    Point3D::origin()
}

/// ループの点の 3 次元の点を、曲面の上で評価した点にして、切れ目を入れた範囲を作る
fn region(
    loops: &[Vec<LoopPoint>],
    surface: &impl TriangulationSurface,
    settings: &FaceTriangulationSettings,
) -> Result<FaceRegion, FaceTriangulationError> {
    let placed: Vec<Vec<LoopPoint>> = loops
        .iter()
        .map(|points| {
            points
                .iter()
                .map(|point| LoopPoint {
                    point: surface
                        .point_at(point.uv.x(), point.uv.y())
                        .unwrap_or_else(unplaced),
                    ..*point
                })
                .collect()
        })
        .collect();
    FaceRegion::new(&placed, surface, settings)
}

/// 半径 `radius` の円の、許容弦誤差と角度の上限の角の刻み
fn angle_step(radius: f64, chord_tolerance: f64, max_angle: Angle<f64>) -> f64 {
    2.0 * (1.0 - chord_tolerance / radius)
        .max((max_angle.to_radians() / 2.0).cos())
        .acos()
}

/// 試験の曲面（点と、曲面までの距離）
trait TestSurface: TriangulationSurface {
    fn distance(&self, point: Point3D<f64>) -> f64;
    /// 点 `point` の近くの、∂u × ∂v の向き
    fn normal(&self, point: Point3D<f64>) -> Vector3D<f64>;
}

struct Plane;

impl TriangulationSurface for Plane {
    fn point_at(&self, u: f64, v: f64) -> Option<Point3D<f64>> {
        Some(Point3D::new(u, v, 0.0))
    }
    fn normal_at(&self, _: f64, _: f64) -> Option<Vector3D<f64>> {
        Some(Vector3D::new(0.0, 0.0, 1.0))
    }
    fn periods(&self) -> (Option<f64>, Option<f64>) {
        (None, None)
    }
    fn poles(&self) -> (Option<f64>, Option<f64>) {
        (None, None)
    }
    fn steps(&self, _: f64, _: Angle<f64>) -> (Option<f64>, Option<f64>) {
        (None, None)
    }
}

impl TestSurface for Plane {
    fn distance(&self, point: Point3D<f64>) -> f64 {
        point.z().abs()
    }
    fn normal(&self, _: Point3D<f64>) -> Vector3D<f64> {
        Vector3D::new(0.0, 0.0, 1.0)
    }
}

struct Cylinder {
    radius: f64,
}

impl TriangulationSurface for Cylinder {
    fn point_at(&self, u: f64, v: f64) -> Option<Point3D<f64>> {
        Some(Point3D::new(
            self.radius * u.cos(),
            self.radius * u.sin(),
            v,
        ))
    }
    fn normal_at(&self, u: f64, _: f64) -> Option<Vector3D<f64>> {
        Some(Vector3D::new(u.cos(), u.sin(), 0.0))
    }
    fn periods(&self) -> (Option<f64>, Option<f64>) {
        (Some(TAU), None)
    }
    fn poles(&self) -> (Option<f64>, Option<f64>) {
        (None, None)
    }
    fn steps(&self, chord_tolerance: f64, max_angle: Angle<f64>) -> (Option<f64>, Option<f64>) {
        (
            Some(angle_step(self.radius, chord_tolerance, max_angle)),
            None,
        )
    }
}

impl TestSurface for Cylinder {
    fn distance(&self, point: Point3D<f64>) -> f64 {
        (point.x().hypot(point.y()) - self.radius).abs()
    }
    fn normal(&self, point: Point3D<f64>) -> Vector3D<f64> {
        Vector3D::new(point.x(), point.y(), 0.0)
    }
}

struct Sphere {
    radius: f64,
}

impl TriangulationSurface for Sphere {
    fn point_at(&self, u: f64, v: f64) -> Option<Point3D<f64>> {
        Some(Point3D::new(
            self.radius * v.cos() * u.cos(),
            self.radius * v.cos() * u.sin(),
            self.radius * v.sin(),
        ))
    }
    fn normal_at(&self, u: f64, v: f64) -> Option<Vector3D<f64>> {
        Some(Vector3D::new(v.cos() * u.cos(), v.cos() * u.sin(), v.sin()))
    }
    fn periods(&self) -> (Option<f64>, Option<f64>) {
        (Some(TAU), None)
    }
    fn poles(&self) -> (Option<f64>, Option<f64>) {
        (Some(-FRAC_PI_2), Some(FRAC_PI_2))
    }
    fn steps(&self, chord_tolerance: f64, max_angle: Angle<f64>) -> (Option<f64>, Option<f64>) {
        let step = angle_step(self.radius, chord_tolerance, max_angle);
        (Some(step), Some(step))
    }
}

impl TestSurface for Sphere {
    fn distance(&self, point: Point3D<f64>) -> f64 {
        (point.distance_to(Point3D::new(0.0, 0.0, 0.0)) - self.radius).abs()
    }
    fn normal(&self, point: Point3D<f64>) -> Vector3D<f64> {
        Vector3D::new(point.x(), point.y(), point.z())
    }
}

struct Torus {
    major: f64,
    minor: f64,
}

impl TriangulationSurface for Torus {
    fn point_at(&self, u: f64, v: f64) -> Option<Point3D<f64>> {
        let radial = self.major + self.minor * v.cos();
        Some(Point3D::new(
            radial * u.cos(),
            radial * u.sin(),
            self.minor * v.sin(),
        ))
    }
    fn normal_at(&self, u: f64, v: f64) -> Option<Vector3D<f64>> {
        Some(Vector3D::new(v.cos() * u.cos(), v.cos() * u.sin(), v.sin()))
    }
    fn periods(&self) -> (Option<f64>, Option<f64>) {
        (Some(TAU), Some(TAU))
    }
    fn poles(&self) -> (Option<f64>, Option<f64>) {
        (None, None)
    }
    fn steps(&self, chord_tolerance: f64, max_angle: Angle<f64>) -> (Option<f64>, Option<f64>) {
        (
            Some(angle_step(
                self.major + self.minor,
                chord_tolerance,
                max_angle,
            )),
            Some(angle_step(self.minor, chord_tolerance, max_angle)),
        )
    }
}

impl TestSurface for Torus {
    fn distance(&self, point: Point3D<f64>) -> f64 {
        ((point.x().hypot(point.y()) - self.major).hypot(point.z()) - self.minor).abs()
    }
    fn normal(&self, point: Point3D<f64>) -> Vector3D<f64> {
        let radial = point.x().hypot(point.y());
        let scale = (radial - self.major) / radial;
        Vector3D::new(point.x() * scale, point.y() * scale, point.z())
    }
}

/// ループを作る（頂点の番号は、`first` から通しで付ける）
fn ring(first: usize, uv: impl IntoIterator<Item = (f64, f64)>) -> Vec<LoopPoint> {
    uv.into_iter()
        .enumerate()
        .map(|(index, (u, v))| LoopPoint {
            vertex: first + index,
            uv: Point2D::new(u, v),
            point: unplaced(),
        })
        .collect()
}

/// `from` から `to` への線分を `count` に分けた点（`to` を含まない）
fn line(from: (f64, f64), to: (f64, f64), count: usize) -> impl Iterator<Item = (f64, f64)> {
    (0..count).map(move |index| {
        let t = index as f64 / count as f64;
        (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t)
    })
}

/// 結果を確かめる
///
/// - 内側に点を足すのを、上限で終えていない
/// - 三角形の内側の点（各三角形で 28 点）と曲面の離れが、許容弦誤差以下
/// - (u, v) で反時計回り（3 次元で、∂u × ∂v の側から見て反時計回り）で、三角形の法線と曲面の法線のなす角が上限
///   （`MAX_TRIANGLE_NORMAL_ANGLE_DEGREES`）以下
/// - 範囲の全体を覆う（[`check_cover`]）
fn check(
    loops: &[Vec<LoopPoint>],
    result: &FaceTriangulation,
    surface: &impl TestSurface,
    chord_tolerance: f64,
) {
    assert_eq!(result.stopped_by, None);
    let boundary: HashMap<usize, Point2D<f64>> = loops
        .iter()
        .flatten()
        .map(|point| (point.vertex, point.uv))
        .collect();
    let point = |vertex: FaceVertex| match vertex {
        FaceVertex::Boundary(index) => {
            let uv = boundary[&index];
            surface.point_at(uv.x(), uv.y()).unwrap()
        }
        FaceVertex::Added(index) => result.added[index].point,
    };
    for &triangle in &result.triangles {
        let [a, b, c] = triangle.map(point);
        for i in 0..=6 {
            for j in 0..=6 - i {
                let (s, t) = (i as f64 / 6.0, j as f64 / 6.0);
                let sample = Point3D::new(
                    a.x() * (1.0 - s - t) + b.x() * s + c.x() * t,
                    a.y() * (1.0 - s - t) + b.y() * s + c.y() * t,
                    a.z() * (1.0 - s - t) + b.z() * s + c.z() * t,
                );
                let distance = surface.distance(sample);
                assert!(
                    distance <= chord_tolerance * (1.0 + 1.0e-9),
                    "{distance} in {triangle:?}"
                );
            }
        }
        let normal = Vector3D::from_points(a, b).cross(Vector3D::from_points(a, c));
        let center = Point3D::new(
            (a.x() + b.x() + c.x()) / 3.0,
            (a.y() + b.y() + c.y()) / 3.0,
            (a.z() + b.z() + c.z()) / 3.0,
        );
        // 極で 3 次元の面積が 0 になる三角形（極と、同じ経線の 2 点）は、向きを確かめない
        let size = a.distance_to(b).max(b.distance_to(c)).max(c.distance_to(a));
        if normal.length() > 1.0e-9 * size * size {
            let surface_normal = surface.normal(center);
            let cosine = normal.dot(surface_normal) / (normal.length() * surface_normal.length());
            assert!(
                cosine >= MAX_TRIANGLE_NORMAL_ANGLE_DEGREES.to_radians().cos(),
                "{} degrees in {triangle:?}",
                cosine.acos().to_degrees()
            );
        }
    }
    check_cover(loops, result);
}

/// 三角形が、範囲の全体を隙間なく覆うことを確かめる
///
/// - 回りの向きがそろう（同じ向きの辺を 2 つの三角形が持たない）
/// - 1 つの三角形だけが持つ辺は、ループの辺（境界の点を結ぶ辺。同じループで行きと帰りに使う継ぎ目の稜線の辺は
///   除く）とちょうど同じ
fn check_cover(loops: &[Vec<LoopPoint>], result: &FaceTriangulation) {
    assert!(!result.triangles.is_empty());
    let mut directed: HashMap<(FaceVertex, FaceVertex), usize> = HashMap::new();
    for &triangle in &result.triangles {
        for index in 0..3 {
            *directed
                .entry((triangle[index], triangle[(index + 1) % 3]))
                .or_default() += 1;
        }
    }
    assert!(directed.values().all(|&count| count == 1));
    let mut single: Vec<(FaceVertex, FaceVertex)> = directed
        .keys()
        .filter(|(a, b)| !directed.contains_key(&(*b, *a)))
        .copied()
        .collect();
    single.sort();
    let mut expected: Vec<(FaceVertex, FaceVertex)> = loops
        .iter()
        .flat_map(|points| {
            (0..points.len()).map(|index| {
                (
                    FaceVertex::Boundary(points[index].vertex),
                    FaceVertex::Boundary(points[(index + 1) % points.len()].vertex),
                )
            })
        })
        .filter(|(a, b)| a != b)
        .collect();
    let seam: Vec<(FaceVertex, FaceVertex)> = expected
        .iter()
        .filter(|(a, b)| expected.contains(&(*b, *a)))
        .copied()
        .collect();
    expected.retain(|edge| !seam.contains(edge));
    expected.sort();
    assert_eq!(single, expected);
}

fn triangulate(
    loops: &[Vec<LoopPoint>],
    surface: &impl TestSurface,
    chord_tolerance: f64,
) -> FaceTriangulation {
    let settings = settings(chord_tolerance);
    let region = region(loops, surface, &settings).unwrap();
    assert!(region.crossing_edges().is_empty());
    let result = region.triangulate(surface, &settings).unwrap();
    check(loops, &result, surface, chord_tolerance);
    result
}

/// 長方形のループ（`clockwise` なら時計回り。辺を `count` に分ける）
fn rectangle(
    first: usize,
    low: (f64, f64),
    high: (f64, f64),
    count: usize,
    clockwise: bool,
) -> Vec<LoopPoint> {
    let corners = [low, (high.0, low.1), high, (low.0, high.1)];
    let mut points: Vec<(f64, f64)> = (0..4)
        .flat_map(|index| line(corners[index], corners[(index + 1) % 4], count))
        .collect();
    if clockwise {
        points.reverse();
    }
    ring(first, points)
}

#[test]
fn a_plane_with_many_holes_uses_only_the_boundary_points() {
    let mut loops = vec![rectangle(0, (0.0, 0.0), (10.0, 10.0), 5, false)];
    for row in 0..4 {
        for column in 0..4 {
            let low = (1.0 + 2.3 * column as f64, 1.0 + 2.3 * row as f64);
            loops.push(rectangle(
                1000 * (loops.len()),
                low,
                (low.0 + 1.0, low.1 + 0.5),
                1,
                true,
            ));
        }
    }
    let result = triangulate(&loops, &Plane, 0.01);
    // 平面には内側の点を足さない
    assert!(result.added.is_empty());
    let area: f64 = result
        .triangles
        .iter()
        .map(|triangle| {
            let [p, q, r] = triangle.map(|vertex| match vertex {
                FaceVertex::Boundary(index) => {
                    loops
                        .iter()
                        .flatten()
                        .find(|point| point.vertex == index)
                        .unwrap()
                        .uv
                }
                FaceVertex::Added(_) => unreachable!(),
            });
            ((q.x() - p.x()) * (r.y() - p.y()) - (q.y() - p.y()) * (r.x() - p.x())) / 2.0
        })
        .sum();
    assert!((area - (100.0 - 16.0 * 0.5)).abs() < 1.0e-9);
}

#[test]
fn coordinates_too_close_to_zero_for_the_triangulation_are_taken_as_zero() {
    // 0 のはずの u・v が、丸め誤差で 0 にごく近い値（三角形分割のクレートが扱える最小の値より小さい値）になった
    // 境界の点も、三角形分割が受け取る
    let tiny = 1.0e-50;
    assert!(tiny < spade::MIN_ALLOWED_VALUE);
    let loops = vec![ring(
        0,
        [(tiny, -tiny), (10.0, tiny), (10.0, 10.0), (-tiny, 10.0)],
    )];
    let result = triangulate(&loops, &Plane, 0.01);
    assert_eq!(result.triangles.len(), 2);
}

#[test]
fn a_long_thin_polygon_is_triangulated() {
    let loops = vec![rectangle(0, (0.0, 0.0), (100.0, 0.01), 100, false)];
    let result = triangulate(&loops, &Plane, 0.001);
    assert!(result.added.is_empty());
    assert_eq!(result.triangles.len(), 400 - 2);
}

#[test]
fn a_cylinder_band_with_a_hole_is_cut_between_its_loops() {
    let cylinder = Cylinder { radius: 5.0 };
    let tolerance = 0.01;
    let step = angle_step(5.0, tolerance, Angle::from_degrees(MAX_CHORD_ANGLE_DEGREES));
    let lower_count = (TAU / step).ceil() as usize;
    let upper_count = lower_count + 3;
    // 下のループは u が増える向き、上のループは u が減る向き。上のループは周期の分だけずれた値で始める
    let lower = ring(0, line((0.3, 0.0), (0.3 + TAU, 0.0), lower_count));
    let upper = ring(
        1000,
        line((1.0 + 2.0 * TAU, 3.0), (1.0 + TAU, 3.0), upper_count),
    );
    // 穴の u の向きの辺も、u の刻みで分ける
    let hole = rectangle(2000, (2.0, 1.0), (2.2, 2.0), 4, true);
    let loops = vec![lower, upper, hole];
    // 穴がなければ、内側に点を足さない（切れ目は母線なので、切れ目にも点を足さない）
    let result = triangulate(&loops[..2], &cylinder, tolerance);
    assert!(result.added.is_empty(), "{}", result.added.len());
    // 穴の角から斜めに渡る辺は曲面から離れるので、穴のまわりには点を足す
    triangulate(&loops, &cylinder, tolerance);
}

#[test]
fn a_hemisphere_is_cut_to_its_pole() {
    let sphere = Sphere { radius: 10.0 };
    let tolerance = 0.05;
    let loops = vec![ring(0, line((0.0, 0.0), (TAU, 0.0), 72))];
    triangulate(&loops, &sphere, tolerance);
}

#[test]
fn a_spherical_lune_through_both_poles_splits_the_pole_lines() {
    let sphere = Sphere { radius: 10.0 };
    let tolerance = 0.05;
    let (south, north) = (0, 1);
    // u = width の経線を上り、北極で u = 0 へ移り、u = 0 の経線を下り、南極で u = width へ戻る。経線の境界の 2 点と
    // 極を結ぶ、曲面に垂直に立つ三角形を残さない
    for width in [2.0, 3.0, 4.0, 5.0] {
        for divisions in [40, 60] {
            let meridian = |u: f64, from: f64, to: f64| line((u, from), (u, to), divisions).skip(1);
            let mut loop_points = vec![LoopPoint {
                vertex: south,
                uv: Point2D::new(width, -FRAC_PI_2),
                point: unplaced(),
            }];
            loop_points.extend(ring(10, meridian(width, -FRAC_PI_2, FRAC_PI_2)));
            loop_points.push(LoopPoint {
                vertex: north,
                uv: Point2D::new(width, FRAC_PI_2),
                point: unplaced(),
            });
            loop_points.push(LoopPoint {
                vertex: north,
                uv: Point2D::new(0.0, FRAC_PI_2),
                point: unplaced(),
            });
            loop_points.extend(ring(1000, meridian(0.0, FRAC_PI_2, -FRAC_PI_2)));
            loop_points.push(LoopPoint {
                vertex: south,
                uv: Point2D::new(0.0, -FRAC_PI_2),
                point: unplaced(),
            });
            triangulate(&[loop_points], &sphere, tolerance);
        }
    }
}

/// [`Sphere`] の u と v を入れ替えた曲面（u が緯度、v が経度。極は u が一定の線で、極の線としては渡さない。周期は
/// 持たせない）
struct TransposedSphere {
    sphere: Sphere,
}

impl TriangulationSurface for TransposedSphere {
    fn point_at(&self, u: f64, v: f64) -> Option<Point3D<f64>> {
        self.sphere.point_at(v, u)
    }
    fn normal_at(&self, u: f64, v: f64) -> Option<Vector3D<f64>> {
        self.sphere.normal_at(v, u).map(|normal| -normal)
    }
    fn periods(&self) -> (Option<f64>, Option<f64>) {
        (None, None)
    }
    fn poles(&self) -> (Option<f64>, Option<f64>) {
        (None, None)
    }
    fn steps(&self, chord_tolerance: f64, max_angle: Angle<f64>) -> (Option<f64>, Option<f64>) {
        let (u, v) = self.sphere.steps(chord_tolerance, max_angle);
        (v, u)
    }
}

impl TestSurface for TransposedSphere {
    fn distance(&self, point: Point3D<f64>) -> f64 {
        self.sphere.distance(point)
    }
    fn normal(&self, point: Point3D<f64>) -> Vector3D<f64> {
        -self.sphere.normal(point)
    }
}

#[test]
fn a_spherical_lune_through_poles_where_u_is_constant_is_triangulated_without_swapping() {
    let sphere = TransposedSphere {
        sphere: Sphere { radius: 10.0 },
    };
    let tolerance = 0.05;
    let (south, north) = (0, 1);
    // v = 0 の経線を上り、北極（u = π/2）で v = width へ移り、v = width の経線を下り、南極で v = 0 へ戻る。u が一定
    // の極の線は、u と v を入れ替えず、両端が同じ頂点の境界の辺のまま分ける（その辺に接して 3 次元でつぶれる
    // 三角形は除かれ、経線の境界の 2 点と極を結ぶ、曲面に垂直に立つ三角形も残さない）
    for width in [2.0, 3.0, 4.0, 5.0] {
        for divisions in [40, 60] {
            let meridian = |v: f64, from: f64, to: f64| {
                line((from, v), (to, v), divisions)
                    .skip(1)
                    .collect::<Vec<_>>()
            };
            let pole = |vertex: usize, u: f64, v: f64| LoopPoint {
                vertex,
                uv: Point2D::new(u, v),
                point: unplaced(),
            };
            let mut loop_points = vec![pole(south, -FRAC_PI_2, 0.0)];
            loop_points.extend(ring(10, meridian(0.0, -FRAC_PI_2, FRAC_PI_2)));
            loop_points.push(pole(north, FRAC_PI_2, 0.0));
            loop_points.push(pole(north, FRAC_PI_2, width));
            loop_points.extend(ring(1000, meridian(width, FRAC_PI_2, -FRAC_PI_2)));
            loop_points.push(pole(south, -FRAC_PI_2, width));
            triangulate(&[loop_points], &sphere, tolerance);
        }
    }
}

#[test]
fn a_whole_sphere_and_a_whole_torus_are_closed() {
    let sphere = Sphere { radius: 10.0 };
    triangulate(&[], &sphere, 0.05);
    let torus = Torus {
        major: 10.0,
        minor: 3.0,
    };
    let holes = vec![rectangle(0, (1.0, 1.0), (1.2, 1.5), 2, true)];
    triangulate(&holes, &torus, 0.05);
    triangulate(&[], &torus, 0.05);
}

#[test]
fn a_torus_band_around_the_tube_swaps_u_and_v() {
    let torus = Torus {
        major: 10.0,
        minor: 3.0,
    };
    // u = 0 では v が減る向き、u = 1 では v が増える向き（範囲は 0 < u < 1）
    let first = ring(0, line((0.0, TAU), (0.0, 0.0), 40));
    let second = ring(1000, line((1.0, 0.5), (1.0, 0.5 + TAU), 45));
    triangulate(&[first, second], &torus, 0.05);
}

#[test]
fn crossing_edges_are_reported() {
    let outer = rectangle(0, (0.0, 0.0), (10.0, 10.0), 1, false);
    // 外側のループからはみ出す穴
    let hole = rectangle(100, (8.0, 4.0), (12.0, 6.0), 1, true);
    let settings = settings(0.01);
    let region = region(&[outer, hole], &Plane, &settings).unwrap();
    let crossing = region.crossing_edges();
    assert!(crossing.contains(&[1, 2]));
    assert!(crossing.contains(&[100, 101]) || crossing.contains(&[102, 103]));
    assert_eq!(
        region.triangulate(&Plane, &settings).unwrap_err(),
        FaceTriangulationError::Crossing
    );
}

/// 平面の三角形の (u, v) の面積の和（境界の点は `loops` の (u, v)、足した点は結果の (u, v)）
fn plane_area(loops: &[Vec<LoopPoint>], result: &FaceTriangulation) -> f64 {
    let boundary: HashMap<usize, Point2D<f64>> = loops
        .iter()
        .flatten()
        .map(|point| (point.vertex, point.uv))
        .collect();
    let uv = |vertex: FaceVertex| match vertex {
        FaceVertex::Boundary(index) => boundary[&index],
        FaceVertex::Added(index) => result.added[index].uv,
    };
    result
        .triangles
        .iter()
        .map(|&triangle| {
            let [a, b, c] = triangle.map(uv);
            ((b.x() - a.x()) * (c.y() - a.y()) - (b.y() - a.y()) * (c.x() - a.x())) / 2.0
        })
        .sum()
}

#[test]
fn a_thin_crossing_where_two_edges_meet_at_a_vertex_is_removed() {
    // 2 つの稜線が、(10, 0) の頂点に細い先で集まり、先の手前で 0.006 だけ交わる
    let loops = vec![ring(
        0,
        [
            (0.0, -1.0),
            (5.0, -0.25),
            (9.0, 0.003),
            (10.0, 0.0),
            (9.0, -0.003),
            (5.0, 0.25),
            (0.0, 1.0),
        ],
    )];
    let settings = settings(0.01);
    let mut region = region(&loops, &Plane, &settings).unwrap();
    assert!(!region.crossing_edges().is_empty());
    region.remove_thin_crossings(&Plane, |_| 0.01);
    assert!(region.crossing_edges().is_empty());
    let result = region.triangulate(&Plane, &settings).unwrap();
    // 交わる点より先（頂点と、その手前の 2 点）は、三角形の頂点にならない
    let used: Vec<FaceVertex> = result.triangles.iter().flatten().copied().collect();
    for vertex in [2, 3, 4] {
        assert!(!used.contains(&FaceVertex::Boundary(vertex)));
    }
    assert!(
        used.iter()
            .any(|vertex| matches!(vertex, FaceVertex::Added(_)))
    );
    // 交わる点（x = 5 + 4 × 0.25 / 0.253、v = 0）までの面積
    let crossing = 5.0 + 4.0 * 0.25 / 0.253;
    let expected = (2.0 + 0.5) / 2.0 * 5.0 + 0.5 * (crossing - 5.0) / 2.0;
    let area = plane_area(&loops, &result);
    assert!(
        (area - expected).abs() < 1e-9,
        "area {area}, expected {expected}"
    );
}

#[test]
fn a_face_pinched_by_two_crossing_edges_is_split_in_two() {
    // 2 つの稜線が、x = 10 の所で接し、0.004 だけ交わる（くびれの左右に、面が分かれる）
    let loops = vec![ring(
        0,
        [
            (0.0, -1.0),
            (5.0, -0.5),
            (10.0, 0.002),
            (15.0, -0.5),
            (20.0, -1.0),
            (20.0, 1.0),
            (15.0, 0.5),
            (10.0, -0.002),
            (5.0, 0.5),
            (0.0, 1.0),
        ],
    )];
    let settings = settings(0.01);
    let mut region = region(&loops, &Plane, &settings).unwrap();
    assert!(!region.crossing_edges().is_empty());
    region.remove_thin_crossings(&Plane, |_| 0.01);
    assert!(region.crossing_edges().is_empty());
    let result = region.triangulate(&Plane, &settings).unwrap();
    let used: Vec<FaceVertex> = result.triangles.iter().flatten().copied().collect();
    for vertex in [2, 7] {
        assert!(!used.contains(&FaceVertex::Boundary(vertex)));
    }
    // くびれの左右の 2 つの部分（交わる点は x = 5 + 5 × 0.5 / 0.502 と、その対称の点。v = 0）の面積で、交わった
    // 細い部分を含まない
    let crossing = 5.0 + 5.0 * 0.5 / 0.502;
    let expected = 2.0 * ((2.0 + 1.0) / 2.0 * 5.0 + (crossing - 5.0) / 2.0);
    let area = plane_area(&loops, &result);
    assert!(
        (area - expected).abs() < 1e-9,
        "area {area}, expected {expected}"
    );
}

#[test]
fn a_face_pinched_at_a_point_on_an_edge_is_split_at_that_point() {
    // (10, 0) の点が、(0, 0) から (20, 0) までの辺の上にあり、面がその点でくびれる（左右の 2 つの三角形）
    let loops = vec![ring(
        0,
        [
            (0.0, 0.0),
            (20.0, 0.0),
            (20.0, 1.0),
            (10.0, 0.0),
            (0.0, 1.0),
        ],
    )];
    let settings = settings(0.01);
    let mut region = region(&loops, &Plane, &settings).unwrap();
    assert!(!region.crossing_edges().is_empty());
    region.remove_thin_crossings(&Plane, |_| 0.01);
    assert!(region.crossing_edges().is_empty());
    let result = region.triangulate(&Plane, &settings).unwrap();
    // くびれの点は、足した点でなく、その境界の点にする
    let used: Vec<FaceVertex> = result.triangles.iter().flatten().copied().collect();
    assert!(used.contains(&FaceVertex::Boundary(3)));
    assert!(
        !used
            .iter()
            .any(|vertex| matches!(vertex, FaceVertex::Added(_)))
    );
    let area = plane_area(&loops, &result);
    assert!((area - 10.0).abs() < 1e-9, "area {area}");
}

#[test]
fn a_hole_loop_through_the_same_vertex_twice_is_triangulated() {
    // 穴のループが、四角い穴の角 (6, 6) を 2 回通り、そこに小さな四角の穴が頂点で接する。頂点の (u, v) は、その頂点
    // から始まる 2 つの稜線の使用で別々に求めるので、2 回目は丸め誤差だけ違い、(2, 6) からの辺の上に来る
    let shifted = 6.0 - 4.0 * f64::EPSILON;
    let outer = ring(0, [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]);
    let hole = vec![
        LoopPoint {
            vertex: 4,
            uv: Point2D::new(2.0, 2.0),
            point: unplaced(),
        },
        LoopPoint {
            vertex: 5,
            uv: Point2D::new(2.0, 6.0),
            point: unplaced(),
        },
        LoopPoint {
            vertex: 6,
            uv: Point2D::new(6.0, 6.0),
            point: unplaced(),
        },
        LoopPoint {
            vertex: 7,
            uv: Point2D::new(6.0, 7.0),
            point: unplaced(),
        },
        LoopPoint {
            vertex: 8,
            uv: Point2D::new(7.0, 7.0),
            point: unplaced(),
        },
        LoopPoint {
            vertex: 9,
            uv: Point2D::new(7.0, 6.0),
            point: unplaced(),
        },
        LoopPoint {
            vertex: 6,
            uv: Point2D::new(shifted, 6.0),
            point: unplaced(),
        },
        LoopPoint {
            vertex: 10,
            uv: Point2D::new(6.0, 2.0),
            point: unplaced(),
        },
    ];
    let loops = vec![outer, hole];
    let settings = settings(0.01);
    let region = region(&loops, &Plane, &settings).unwrap();
    assert!(region.crossing_edges().is_empty());
    let result = region.triangulate(&Plane, &settings).unwrap();
    let area = plane_area(&loops, &result);
    assert!((area - (100.0 - 16.0 - 1.0)).abs() < 1e-9, "area {area}");
}

/// 同じ稜線を往復するループの試験で、三角形の (u, v) の面積の和と、範囲の面積の差の上限
const AREA_TOLERANCE: f64 = 1.0e-9;

/// 頂点の番号と (u, v) の組から、ループを作る（同じ頂点を 2 回通るループ）
fn numbered(points: impl IntoIterator<Item = (usize, (f64, f64))>) -> Vec<LoopPoint> {
    points
        .into_iter()
        .map(|(vertex, (u, v))| LoopPoint {
            vertex,
            uv: Point2D::new(u, v),
            point: unplaced(),
        })
        .collect()
}

#[test]
fn an_edge_retraced_across_a_plane_face_is_removed() {
    // 正方形の角 1 と角 3 を結ぶ対角の稜線を、続けて行って戻る。戻った角の (u, v) は、丸め誤差だけ違う
    let shifted = 10.0 - 8.0 * f64::EPSILON;
    assert!(shifted < 10.0);
    let across = [
        (0, (0.0, 0.0)),
        (1, (10.0, 0.0)),
        (3, (0.0, 10.0)),
        (1, (shifted, 0.0)),
        (2, (10.0, 10.0)),
        (3, (0.0, 10.0)),
    ];
    // 角 1 から内側の点 4・5 を通り、点 5 で折り返す（折れ線の稜線の行きと帰り）
    let inside = [
        (0, (0.0, 0.0)),
        (1, (10.0, 0.0)),
        (4, (6.0, 3.0)),
        (5, (4.0, 7.0)),
        (4, (6.0, 3.0)),
        (1, (shifted, 0.0)),
        (2, (10.0, 10.0)),
        (3, (0.0, 10.0)),
    ];
    for points in [across.to_vec(), inside.to_vec()] {
        // ループのどの点から始めても同じ
        for start in 0..points.len() {
            let mut points = points.clone();
            points.rotate_left(start);
            let loops = vec![numbered(points)];
            let result = triangulate(&loops, &Plane, 0.01);
            assert!(result.added.is_empty());
            assert_eq!(result.triangles.len(), 2, "start {start}");
            let area = plane_area(&loops, &result);
            assert!((area - 100.0).abs() < AREA_TOLERANCE, "area {area}");
        }
    }
}

#[test]
fn an_edge_retraced_between_the_outer_loop_and_a_hole_leaves_the_hole() {
    // 外側の正方形の角 0 と、四角い穴の角 4 を結ぶ稜線を、穴のまわりをたどる前と後に 1 回ずつ通る
    let points = [
        (0, (0.0, 0.0)),
        (1, (10.0, 0.0)),
        (2, (10.0, 10.0)),
        (3, (0.0, 10.0)),
        (0, (0.0, 0.0)),
        (4, (4.0, 4.0)),
        (5, (4.0, 6.0)),
        (6, (6.0, 6.0)),
        (7, (6.0, 4.0)),
        (4, (4.0, 4.0)),
    ];
    for start in 0..points.len() {
        let mut points = points.to_vec();
        points.rotate_left(start);
        let loops = vec![numbered(points)];
        let result = triangulate(&loops, &Plane, 0.01);
        let area = plane_area(&loops, &result);
        assert!(
            (area - 96.0).abs() < AREA_TOLERANCE,
            "start {start}: area {area}"
        );
    }
}

#[test]
fn a_loop_of_one_retraced_edge_is_ignored_beside_other_loops() {
    let square = || ring(0, [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]);
    // 面の内側の、どのループともつながらない稜線を行って戻るループ
    let retraced = || {
        numbered([
            (4, (3.0, 3.0)),
            (5, (5.0, 4.0)),
            (6, (7.0, 3.0)),
            (5, (5.0, 4.0)),
        ])
    };
    let loops = vec![square(), retraced()];
    let result = triangulate(&loops, &Plane, 0.01);
    assert!((plane_area(&loops, &result) - 100.0).abs() < AREA_TOLERANCE);
    // 行って戻るループだけでは、範囲が決まらない
    assert_eq!(
        region(&[retraced()], &Plane, &settings(0.01)).unwrap_err(),
        FaceTriangulationError::InvalidLoops
    );
}

#[test]
fn an_edge_retraced_along_a_cylinder_is_removed_and_the_seam_is_kept() {
    let cylinder = Cylinder { radius: 5.0 };
    let count = 40;
    // 下の円（番号 0 から）・上の円（番号 100 から）の、u の刻み `index` の点
    let at = |first: usize, index: usize, v: f64| {
        let u = TAU * index as f64 / count as f64;
        (first + index % count, (u, v))
    };
    let lower: Vec<_> = (0..count).map(|index| at(0, index, 0.0)).collect();
    let upper: Vec<_> = (1..=count).rev().map(|index| at(100, index, 3.0)).collect();
    let middle = count / 2;
    let slit = [at(0, middle, 0.0), at(100, middle, 3.0)];
    // 下の円の途中から、上の円の上の頂点まで行って戻る
    let with_slit = [&lower[..middle], &slit, &lower[middle..]].concat();

    // 継ぎ目の稜線（(u, v) では周期の分だけ離れる）で、上下の円をつないだループ
    let seamed = |lower: &[(usize, (f64, f64))]| {
        let end = [at(0, count, 0.0)];
        let start = [at(100, 0, 3.0)];
        numbered([lower, &end, &upper, &start].concat())
    };
    let loops = vec![seamed(&with_slit)];
    let with = triangulate(&loops, &cylinder, 0.05);
    let without = triangulate(&[seamed(&lower)], &cylinder, 0.05);
    assert_eq!(with.triangles, without.triangles);

    // 継ぎ目がなく、上下の円が 1 つずつのループ（ループが周期をまわる）。どの点から始めても同じ
    for start in 0..with_slit.len() {
        let mut points = with_slit.clone();
        points.rotate_left(start);
        let loops = vec![numbered(points), numbered(upper.clone())];
        let result = triangulate(&loops, &cylinder, 0.05);
        assert_eq!(result.triangles.len(), 2 * count, "start {start}");
    }
}

#[test]
fn a_hole_crossing_the_outer_loop_thinly_is_cut_at_the_outer_loop() {
    // 穴のループが、外側のループの上の辺（v = 10）を 0.004 だけ越える（稜線が許容誤差の中で近づいて交わる）
    let loops = vec![
        ring(0, [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]),
        ring(4, [(4.0, 6.0), (4.0, 10.004), (6.0, 10.004), (6.0, 6.0)]),
    ];
    let settings = settings(0.01);
    let mut region = region(&loops, &Plane, &settings).unwrap();
    assert!(!region.crossing_edges().is_empty());
    region.remove_thin_crossings(&Plane, |_| 0.01);
    assert!(region.crossing_edges().is_empty());
    let result = region.triangulate(&Plane, &settings).unwrap();
    // 外側のループの外に出た穴の点は、三角形の頂点にならない
    let used: Vec<FaceVertex> = result.triangles.iter().flatten().copied().collect();
    for vertex in [5, 6] {
        assert!(!used.contains(&FaceVertex::Boundary(vertex)));
    }
    // 穴が外側のループの上の辺まで届く形（穴の外側のループの中の部分 2 × 4 を除く）
    let area = plane_area(&loops, &result);
    assert!((area - (100.0 - 8.0)).abs() < 1e-9, "area {area}");
}

#[test]
fn a_hole_crossing_the_outer_loop_widely_is_kept() {
    // 穴のループが、外側のループの上の辺を 1 だけ越える（細くないので捨てない）
    let loops = vec![
        ring(0, [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]),
        ring(4, [(4.0, 6.0), (4.0, 11.0), (6.0, 11.0), (6.0, 6.0)]),
    ];
    let settings = settings(0.01);
    let mut region = region(&loops, &Plane, &settings).unwrap();
    region.remove_thin_crossings(&Plane, |_| 0.01);
    assert!(!region.crossing_edges().is_empty());
    assert!(region.has_crossings());
}

#[test]
fn a_hole_through_a_corner_of_the_outer_loop_is_not_joined() {
    // 三角形の穴が、外側のループの角 (0, 0) を通り、下の辺と (5, 0) で交わる。(5, 0) でつなぐと、ほかは同じ位置の
    // 点で接するだけで交わりが残らず、外に出た三角形 (0, 0)・(5, 0)・(5, −1) の幅を確かめずに残す
    let loops = vec![
        ring(0, [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]),
        ring(4, [(0.0, 0.0), (5.0, 5.0), (5.0, -1.0)]),
    ];
    let settings = settings(0.01);
    let mut region = region(&loops, &Plane, &settings).unwrap();
    region.remove_thin_crossings(&Plane, |_| 0.01);
    assert!(region.has_crossings());
    assert!(!region.crossing_edges().is_empty());
}

#[test]
fn a_hole_through_a_corner_and_across_the_outer_loop_is_not_joined() {
    // 穴が外側のループの角 (0, 0) を通り、下の辺と (5, 0) で交わり、右の辺の外にも細く出る。(5, 0) でつなぐと、右に
    // 出た部分（幅 1/3）は交わりとして分けて捨てるが、角は同じ位置の点で接するだけで、外に出た三角形
    // (0, 0)・(5, 0)・(5, −1)（幅約 0.45）を、幅を確かめずに残す
    let loops = vec![
        ring(0, [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]),
        ring(
            4,
            [
                (0.0, 0.0),
                (5.0, 5.0),
                (11.0, 5.0),
                (11.0, 4.5),
                (5.0, 4.5),
                (5.0, -1.0),
            ],
        ),
    ];
    let settings = settings(0.01);
    let mut region = region(&loops, &Plane, &settings).unwrap();
    region.remove_thin_crossings(&Plane, |_| 0.4);
    assert!(region.has_crossings());
}

#[test]
fn a_hole_crossing_the_outer_loop_at_its_own_point_is_not_joined() {
    // 穴の辺 (3, −1)–(1, 1) が、外側のループの下の辺と、穴の点 (2, 0) と同じ位置で交わる。そこでつなぐと、足した点と
    // 穴の点が同じ位置に残り、交わりとみなさないので、交わりが残らない（三角形分割では同じ位置の違う点として断る）
    let loops = vec![
        ring(0, [(-5.0, 0.0), (5.0, 0.0), (5.0, 5.0), (-5.0, 5.0)]),
        ring(
            4,
            [(1.0, 1.0), (3.0, 1.0), (2.0, 0.0), (4.0, -1.0), (3.0, -1.0)],
        ),
    ];
    let settings = settings(0.01);
    let mut region = region(&loops, &Plane, &settings).unwrap();
    region.remove_thin_crossings(&Plane, |_| 0.01);
    assert!(region.has_crossings());
}

#[test]
fn a_hole_larger_than_the_outer_loop_is_not_joined() {
    // 穴のループが外側のループのほとんどを覆い、左の辺（u = 0.004）だけが外側のループの中を通る。つなぐと面積が負に
    // なり、外側のループの中の細い部分を、外に出た部分として捨ててしまう
    let loops = vec![
        ring(0, [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]),
        ring(
            4,
            [(0.004, -1.0), (0.004, 11.0), (11.0, 11.0), (11.0, -1.0)],
        ),
    ];
    let settings = settings(0.01);
    let mut region = region(&loops, &Plane, &settings).unwrap();
    region.remove_thin_crossings(&Plane, |_| 0.01);
    assert!(!region.crossing_edges().is_empty());
}

#[test]
fn a_hole_touching_the_outer_loop_from_outside_at_a_point_is_not_joined() {
    // 外側のループの外にある三角形の穴の先が、外側のループの上の辺に点で接する。その点でつなぐと交わりが残らず、
    // 外に出た三角形の幅を確かめずに残す
    let loops = vec![
        ring(0, [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]),
        ring(4, [(5.0, 10.0), (4.0, 12.0), (6.0, 12.0)]),
    ];
    let settings = settings(0.01);
    let mut region = region(&loops, &Plane, &settings).unwrap();
    assert!(!region.crossing_edges().is_empty());
    region.remove_thin_crossings(&Plane, |_| 0.01);
    assert!(!region.crossing_edges().is_empty());
}

/// u の向きに高く山なりに曲がる曲面（z = 1000 u (1.5 − u)）
struct TallArch;

impl TriangulationSurface for TallArch {
    fn point_at(&self, u: f64, v: f64) -> Option<Point3D<f64>> {
        Some(Point3D::new(u, v, 1000.0 * u * (1.5 - u)))
    }
    fn normal_at(&self, u: f64, _v: f64) -> Option<Vector3D<f64>> {
        Some(Vector3D::new(-1000.0 * (1.5 - 2.0 * u), 0.0, 1.0))
    }
    fn periods(&self) -> (Option<f64>, Option<f64>) {
        (None, None)
    }
    fn poles(&self) -> (Option<f64>, Option<f64>) {
        (None, None)
    }
    fn steps(&self, _: f64, _: Angle<f64>) -> (Option<f64>, Option<f64>) {
        (Some(0.01), None)
    }
}

#[test]
fn a_reversed_part_wide_on_a_curved_surface_is_not_removed() {
    // 2 本の辺が (2, 0) で交わる 8 の字。左の部分（u が 0 から 1.5、v が −10 から 10）は逆の向きで、曲面の上では
    // 山を越えて広い（幅は約 10）が、面積ベクトルの和は、山の両側が打ち消し合い、平らな長方形の面積ほどしかない
    let mut points = vec![(2.5, 0.5), (1.5, -0.5), (1.5, -10.0)];
    points.extend(line((1.5, -10.0), (0.0, -10.0), 30).skip(1));
    points.extend(line((0.0, -10.0), (0.0, 10.0), 1));
    points.extend(line((0.0, 10.0), (1.5, 10.0), 30));
    points.extend([
        (1.5, 10.0),
        (1.5, 0.5),
        (2.5, -0.5),
        (2.5, -10.0),
        (6.0, -10.0),
        (6.0, 10.0),
        (2.5, 10.0),
    ]);
    let loops = vec![ring(0, points)];
    let settings = settings(0.01);
    let mut region = region(&loops, &TallArch, &settings).unwrap();
    assert!(!region.crossing_edges().is_empty());
    region.remove_thin_crossings(&TallArch, |_| 0.5);
    assert!(!region.crossing_edges().is_empty());
}

/// 縁が平らで、内側だけが高く盛り上がる曲面（u が 0 から 1.5、v が −10 から 10 の内側に、高さ約 100 の山）
struct InnerBump;

impl InnerBump {
    /// 高さと、その u・v の向きの傾き（u が 0 から 1.5 の外は平ら）
    fn height(u: f64, v: f64) -> (f64, f64, f64) {
        if !(0.0..=1.5).contains(&u) {
            return (0.0, 0.0, 0.0);
        }
        let s = (v + 10.0) / 20.0;
        let (a, da) = (
            u * u * (1.5 - u).powi(2),
            2.0 * u * (1.5 - u) * (1.5 - 2.0 * u),
        );
        let (b, db) = (
            s * s * (1.0 - s).powi(2),
            2.0 * s * (1.0 - s) * (1.0 - 2.0 * s) / 20.0,
        );
        (5000.0 * a * b, 5000.0 * da * b, 5000.0 * a * db)
    }
}

impl TriangulationSurface for InnerBump {
    fn point_at(&self, u: f64, v: f64) -> Option<Point3D<f64>> {
        Some(Point3D::new(u, v, Self::height(u, v).0))
    }
    fn normal_at(&self, u: f64, v: f64) -> Option<Vector3D<f64>> {
        let (_, du, dv) = Self::height(u, v);
        Some(Vector3D::new(-du, -dv, 1.0))
    }
    fn periods(&self) -> (Option<f64>, Option<f64>) {
        (None, None)
    }
    fn poles(&self) -> (Option<f64>, Option<f64>) {
        (None, None)
    }
    fn steps(&self, _: f64, _: Angle<f64>) -> (Option<f64>, Option<f64>) {
        (Some(0.01), Some(0.1))
    }
}

#[test]
fn a_reversed_part_over_an_inner_bump_is_not_removed() {
    // 2 本の辺が (2, 0) で交わる 8 の字。左の部分（u が 0 から 1.5、v が −10 から 10）は逆の向きで、縁の高さは 0 で
    // 法線もほぼ同じだが、内側に高さ約 100 の山がある。縁の点だけでは、平らな長方形の幅にしか見えない
    let mut points = vec![(2.5, 0.5), (1.5, -0.5), (1.5, -10.0)];
    points.extend(line((1.5, -10.0), (0.0, -10.0), 30).skip(1));
    points.extend(line((0.0, -10.0), (0.0, 10.0), 40));
    points.extend(line((0.0, 10.0), (1.5, 10.0), 30));
    points.extend([
        (1.5, 10.0),
        (1.5, 0.5),
        (2.5, -0.5),
        (2.5, -10.0),
        (6.0, -10.0),
        (6.0, 10.0),
        (2.5, 10.0),
    ]);
    let loops = vec![ring(0, points)];
    let settings = settings(0.01);
    let mut region = region(&loops, &InnerBump, &settings).unwrap();
    assert!(!region.crossing_edges().is_empty());
    region.remove_thin_crossings(&InnerBump, |_| 2.0);
    assert!(!region.crossing_edges().is_empty());
}

/// u の向きにだけ曲がる曲面（u が 0 から 1 の間で z = 100 u² (1 − u)²、その外は平ら）。v の向きには刻みがない
struct ArchAlongU;

impl ArchAlongU {
    /// 高さと、その u の向きの傾き
    fn height(u: f64) -> (f64, f64) {
        if !(0.0..=1.0).contains(&u) {
            return (0.0, 0.0);
        }
        (
            100.0 * u * u * (1.0 - u).powi(2),
            200.0 * u * (1.0 - u) * (1.0 - 2.0 * u),
        )
    }
}

impl TriangulationSurface for ArchAlongU {
    fn point_at(&self, u: f64, v: f64) -> Option<Point3D<f64>> {
        Some(Point3D::new(u, v, Self::height(u).0))
    }
    fn normal_at(&self, u: f64, _v: f64) -> Option<Vector3D<f64>> {
        Some(Vector3D::new(-Self::height(u).1, 0.0, 1.0))
    }
    fn periods(&self) -> (Option<f64>, Option<f64>) {
        (None, None)
    }
    fn poles(&self) -> (Option<f64>, Option<f64>) {
        (None, None)
    }
    fn steps(&self, _: f64, _: Angle<f64>) -> (Option<f64>, Option<f64>) {
        (Some(0.01), None)
    }
}

#[test]
fn a_reversed_part_long_across_a_curved_direction_is_not_removed() {
    // 2 本の辺が (1, 0) で交わる 8 の字。左の部分（(0, −2), (0, 2), (1, 0) の三角形）は逆の向きで、三角形分割の座標
    // （u は刻み 0.01、v は範囲の幅 4 で割る）では平均の幅が約 0.5 だが、u の向きに 100 刻み伸びて山を越える。
    // 3 つの点の法線はそろい、点だけでは平らな三角形（平均の幅約 0.47）に見える
    let loops = vec![ring(
        0,
        [
            (0.0, -2.0),
            (0.0, 2.0),
            (2.0, -2.0),
            (6.0, -2.0),
            (6.0, 2.0),
            (2.0, 2.0),
        ],
    )];
    let settings = settings(0.01);
    let mut region = region(&loops, &ArchAlongU, &settings).unwrap();
    assert!(!region.crossing_edges().is_empty());
    region.remove_thin_crossings(&ArchAlongU, |_| 0.5);
    assert!(!region.crossing_edges().is_empty());
}

/// 円筒の面の、円の向きに長く続く細い部分を持つループ（細い部分の 2 辺の v の差 `gap`）
///
/// 底の辺が v = 0 を u が 0.5 から 3.4 まで進み、次の辺が (1, −`gap`) まで底の辺のすぐ下を戻り、その次の辺が、底の
/// 辺と u ≈ 1 で交わる。交わる点より先の細い部分は逆の向きで、円のまわりに 2.4 rad 続くので、法線が直角より大きく変わる
fn long_thin_part_around_a_cylinder(gap: f64) -> Vec<Vec<LoopPoint>> {
    vec![ring(
        0,
        [(0.5, 0.0), (3.4, 0.0), (1.0, -gap), (0.9, 1.0), (0.5, 1.0)],
    )]
}

/// 曲がった面に沿って長く続く細い部分の試験の、細い部分を捨てる幅の上限
const CURVED_THIN_PART_WIDTH: f64 = 0.05;

/// 曲がった面に沿って長く続く細い部分の試験の、許容弦誤差
const CURVED_THIN_PART_CHORD_TOLERANCE: f64 = 0.01;

/// 円筒の試験の半径
const CYLINDER_RADIUS: f64 = 10.0;

#[test]
fn a_thin_part_long_around_a_cylinder_is_removed() {
    // 細い部分の 2 辺の v の差（幅の上限より十分に小さい）
    const GAP: f64 = 0.001;
    let cylinder = Cylinder {
        radius: CYLINDER_RADIUS,
    };
    let settings = settings(CURVED_THIN_PART_CHORD_TOLERANCE);
    let mut region = region(&long_thin_part_around_a_cylinder(GAP), &cylinder, &settings).unwrap();
    assert!(!region.crossing_edges().is_empty());
    region.remove_thin_crossings(&cylinder, |_| CURVED_THIN_PART_WIDTH);
    assert!(region.crossing_edges().is_empty());
    let result = region.triangulate(&cylinder, &settings).unwrap();
    // 細い部分の先（底の辺の終わりと、戻る辺の終わり）は、三角形の頂点にならない
    let used: Vec<FaceVertex> = result.triangles.iter().flatten().copied().collect();
    for vertex in [1, 2] {
        assert!(!used.contains(&FaceVertex::Boundary(vertex)));
    }
}

#[test]
fn a_loop_whose_edge_runs_just_outside_the_seam_of_a_torus_is_triangulated() {
    // トーラスの面（u が 0 から π）で、継ぎ目の稜線が v = 0・v = 2π（大きな円の外側の赤道）を通る。継ぎ目を戻って
    // 頂点 0 に着いた次の稜線が、継ぎ目のすぐ外（v = 2π + GAP）を u = 1.7 まで進んでから継ぎ目を横切る。交わる点
    // より先の細い部分は、赤道に沿って 1.7 rad 続くので、法線が直角より大きく変わる
    const GAP: f64 = 0.0005;
    const SEAM_POINTS: usize = 40;
    const ALONG_SEAM_POINTS: usize = 24;
    let torus = Torus {
        major: 10.0,
        minor: 2.0,
    };
    let seam = |index: usize, v: f64| (index, (PI * index as f64 / SEAM_POINTS as f64, v));
    let mut points: Vec<(usize, (f64, f64))> =
        (0..SEAM_POINTS).map(|index| seam(index, 0.0)).collect();
    points.extend(
        line((PI, 0.0), (PI, TAU), SEAM_POINTS)
            .enumerate()
            .map(|(index, uv)| (if index == 0 { SEAM_POINTS } else { 100 + index }, uv)),
    );
    points.extend((1..=SEAM_POINTS).rev().map(|index| seam(index, TAU)));
    // 継ぎ目のすぐ外を進む稜線（頂点 0 から、番号 200 から）
    let along_seam: Vec<(f64, f64)> = line((0.0, TAU), (1.7, TAU + GAP), ALONG_SEAM_POINTS)
        .chain(line((1.7, TAU + GAP), (1.9, TAU - 0.3), 4))
        .chain(line((1.9, TAU - 0.3), (0.3, PI), 20))
        .chain(line((0.3, PI), (0.0, 0.0), 20))
        .collect();
    points.extend(
        along_seam
            .into_iter()
            .enumerate()
            .map(|(index, uv)| (if index == 0 { 0 } else { 200 + index }, uv)),
    );
    let loops = vec![numbered(points)];
    let settings = settings(CURVED_THIN_PART_CHORD_TOLERANCE);
    let mut region = region(&loops, &torus, &settings).unwrap();
    assert!(!region.crossing_edges().is_empty());
    region.remove_thin_crossings(&torus, |_| CURVED_THIN_PART_WIDTH);
    assert!(region.crossing_edges().is_empty());
    let result = region.triangulate(&torus, &settings).unwrap();
    // 継ぎ目のすぐ外を進む所の点は、三角形の頂点にならない
    let used: Vec<FaceVertex> = result.triangles.iter().flatten().copied().collect();
    for vertex in 201..200 + ALONG_SEAM_POINTS {
        assert!(!used.contains(&FaceVertex::Boundary(vertex)));
    }
}

/// 軸のまわりにゆるく巻くらせんの面（(v cos u, v sin u, 0.001 u)）。u が 2π 違う点は、3 次元でごく近い
struct LooseHelicoid;

impl TriangulationSurface for LooseHelicoid {
    fn point_at(&self, u: f64, v: f64) -> Option<Point3D<f64>> {
        Some(Point3D::new(v * u.cos(), v * u.sin(), 0.001 * u))
    }
    fn normal_at(&self, u: f64, v: f64) -> Option<Vector3D<f64>> {
        Some(Vector3D::new(-0.001 * u.sin(), 0.001 * u.cos(), -v))
    }
    fn periods(&self) -> (Option<f64>, Option<f64>) {
        (None, None)
    }
    fn poles(&self) -> (Option<f64>, Option<f64>) {
        (None, None)
    }
    fn steps(&self, _: f64, _: Angle<f64>) -> (Option<f64>, Option<f64>) {
        (Some(PI / 128.0), None)
    }
}

#[test]
fn a_wide_part_overlapping_itself_after_one_turn_is_not_removed() {
    // 2 本の辺が (0, 10) で交わる。交わる点より先の部分（u が 0 から 2π、v が −10 から 10）は逆の向きで、幅は約 10
    // だが、らせんを 1 周するので、u = 0 の辺と u = 2π の辺、v = −10 の辺と v = 10 の辺の反対側が、3 次元でごく近い
    let loops = vec![ring(
        0,
        [
            (-20.0, 20.0),
            (-20.0, 10.0),
            (TAU, 10.0),
            (TAU, -10.0),
            (0.0, -10.0),
            (0.0, 20.0),
        ],
    )];
    let settings = settings(CURVED_THIN_PART_CHORD_TOLERANCE);
    let mut region = region(&loops, &LooseHelicoid, &settings).unwrap();
    assert!(!region.crossing_edges().is_empty());
    region.remove_thin_crossings(&LooseHelicoid, |_| CURVED_THIN_PART_WIDTH);
    assert!(!region.crossing_edges().is_empty());
}

#[test]
fn a_part_long_around_a_cylinder_wider_than_the_limit_is_not_removed() {
    // 細い部分の 2 辺の v の差（幅の上限より大きい）
    const GAP: f64 = 0.2;
    let cylinder = Cylinder {
        radius: CYLINDER_RADIUS,
    };
    let settings = settings(CURVED_THIN_PART_CHORD_TOLERANCE);
    let mut region = region(&long_thin_part_around_a_cylinder(GAP), &cylinder, &settings).unwrap();
    assert!(!region.crossing_edges().is_empty());
    region.remove_thin_crossings(&cylinder, |_| CURVED_THIN_PART_WIDTH);
    assert!(!region.crossing_edges().is_empty());
}

#[test]
fn a_face_pinched_at_a_point_on_an_edge_with_nearly_parallel_edges_is_split_at_that_point() {
    // (10, 0) の点が (0, 0) から (20, 0) までの辺の上にあり、そこへ入る辺と出る辺が、底の辺と平行とみなすほど
    // わずかに傾く（交わる点は求められないが、端の点で分けられる）
    let height = 1.0e-10;
    let loops = vec![ring(
        0,
        [
            (0.0, 0.0),
            (20.0, 0.0),
            (20.0, height),
            (10.0, 0.0),
            (0.0, height),
        ],
    )];
    let settings = settings(0.01);
    let mut region = region(&loops, &Plane, &settings).unwrap();
    assert!(!region.crossing_edges().is_empty());
    region.remove_thin_crossings(&Plane, |_| 0.01);
    assert!(region.crossing_edges().is_empty());
    assert_eq!(region.polygons.len(), 2);
}

#[test]
fn a_pinched_face_far_from_the_origin_keeps_both_sides() {
    // くびれの左右（左は面積 0.5、右は面積 38）を、u・v とも 2^27 ずらす（座標そのものの積では、左の面積が丸めで
    // 落ちる）
    let offset = 2.0_f64.powi(27);
    let loops = vec![ring(
        0,
        [(0.0, 0.0), (20.0, 0.0), (20.0, 4.0), (1.0, 0.0), (0.0, 1.0)]
            .map(|(u, v)| (u + offset, v + offset)),
    )];
    let settings = settings(0.01);
    let mut region = region(&loops, &Plane, &settings).unwrap();
    assert!(!region.crossing_edges().is_empty());
    region.remove_thin_crossings(&Plane, |_| 0.01);
    assert!(region.crossing_edges().is_empty());
    assert_eq!(region.polygons.len(), 2);
}

#[test]
fn a_thin_crossing_with_another_crossing_inside_is_removed_after_the_inner_one_is_split() {
    // 2 つの稜線が、(10, 0) の頂点に細い先で集まり、x = 5.9 付近で交わり、その先の x = 9.04 付近でもまた交わる。
    // はじめの交わりの先の部分は、逆の向きの細い部分（x = 9.04 まで）と、元の向きの小さな先（その先）からなり、
    // 中でまだ交わる。先で分けた後は、逆の向きの細い部分だけになる
    let loops = vec![ring(
        0,
        [
            (0.0, -1.0),
            (2.0, -0.05),
            (6.0, 0.002),
            (9.8, -0.0005),
            (10.0, 0.0),
            (9.8, 0.0005),
            (6.0, -0.002),
            (2.0, 0.05),
            (0.0, 1.0),
        ],
    )];
    let settings = settings(0.01);
    let mut region = region(&loops, &Plane, &settings).unwrap();
    assert!(!region.crossing_edges().is_empty());
    region.remove_thin_crossings(&Plane, |_| 0.01);
    assert!(region.crossing_edges().is_empty());
}

#[test]
fn a_reversed_part_that_still_crosses_itself_is_not_removed() {
    // (0, 0) で交わり、右の部分の中の (2, 3) でもまた交わる。右の部分は、向きの違う 2 つの部分（どちらも面積 4）
    // の面積が打ち消し合い、面積がないように見える
    let loops = vec![ring(
        0,
        [
            (-4.0, -6.0),
            (4.0, 6.0),
            (0.0, 4.0),
            (4.0, 2.0),
            (-4.0, -2.0),
        ],
    )];
    let settings = settings(0.01);
    let mut region = region(&loops, &Plane, &settings).unwrap();
    assert!(!region.crossing_edges().is_empty());
    region.remove_thin_crossings(&Plane, |_| 0.01);
    // 右の部分は捨てない（右の部分の中の逆の向きの部分は幅が広く、交わりが残る）
    assert!(!region.crossing_edges().is_empty());
}

/// 20 × 20 の正方形（u・v が 0 から 20）の内側だけが滑らかに盛り上がる曲面（縁の高さと傾きは 0、山の高さ 4）。
/// 格子の刻みは両方向とも 1
struct SquareBump;

impl SquareBump {
    /// 高さと、その u・v の向きの傾き
    fn height(u: f64, v: f64) -> (f64, f64, f64) {
        if !((0.0..=20.0).contains(&u) && (0.0..=20.0).contains(&v)) {
            return (0.0, 0.0, 0.0);
        }
        let k = std::f64::consts::PI / 20.0;
        let (a, b) = ((k * u).sin().powi(2), (k * v).sin().powi(2));
        let (da, db) = ((2.0 * k * u).sin() * k, (2.0 * k * v).sin() * k);
        (4.0 * a * b, 4.0 * da * b, 4.0 * a * db)
    }
}

impl TriangulationSurface for SquareBump {
    fn point_at(&self, u: f64, v: f64) -> Option<Point3D<f64>> {
        Some(Point3D::new(u, v, Self::height(u, v).0))
    }
    fn normal_at(&self, u: f64, v: f64) -> Option<Vector3D<f64>> {
        let (_, du, dv) = Self::height(u, v);
        Some(Vector3D::new(-du, -dv, 1.0))
    }
    fn periods(&self) -> (Option<f64>, Option<f64>) {
        (None, None)
    }
    fn poles(&self) -> (Option<f64>, Option<f64>) {
        (None, None)
    }
    fn steps(&self, _: f64, _: Angle<f64>) -> (Option<f64>, Option<f64>) {
        (Some(1.0), Some(1.0))
    }
}

#[test]
fn a_reversed_part_with_a_wide_bumped_end_is_not_removed() {
    // 2 本の辺が (1020, 10) で交わる。左の部分は逆の向きで、20 × 20 の正方形に、長さ約 1000・幅 0.1 の細い部分が
    // つながる（三角形分割の座標での平均の幅は約 0.48）。正方形の内側には山があるが、縁の法線はそろう
    let loops = vec![ring(
        0,
        [
            (1019.0, 10.05),
            (1021.0, 9.95),
            (1021.0, 0.0),
            (1100.0, 0.0),
            (1100.0, 20.0),
            (1021.0, 20.0),
            (1021.0, 10.05),
            (1019.0, 9.95),
            (20.0, 9.95),
            (20.0, 0.0),
            (0.0, 0.0),
            (0.0, 20.0),
            (20.0, 20.0),
            (20.0, 10.05),
        ],
    )];
    let settings = settings(0.01);
    let mut region = region(&loops, &SquareBump, &settings).unwrap();
    assert!(!region.crossing_edges().is_empty());
    region.remove_thin_crossings(&SquareBump, |_| 0.5);
    assert!(!region.crossing_edges().is_empty());
}

#[test]
fn a_wide_crossing_is_not_removed() {
    // 2 つの稜線が、x = 10 の所で 1 だけ交わる
    let loops = vec![ring(
        0,
        [
            (0.0, -1.0),
            (5.0, -0.5),
            (10.0, 0.5),
            (15.0, -0.5),
            (20.0, -1.0),
            (20.0, 1.0),
            (15.0, 0.5),
            (10.0, -0.5),
            (5.0, 0.5),
            (0.0, 1.0),
        ],
    )];
    let settings = settings(0.01);
    let mut region = region(&loops, &Plane, &settings).unwrap();
    region.remove_thin_crossings(&Plane, |_| 0.01);
    assert!(!region.crossing_edges().is_empty());
    assert_eq!(
        region.triangulate(&Plane, &settings).unwrap_err(),
        FaceTriangulationError::Crossing
    );
}

#[test]
fn unsupported_loops_are_refused() {
    let settings = settings(0.01);
    let cylinder = Cylinder { radius: 5.0 };
    // 極のない円柱に、1 つだけまわるループ
    let single = ring(0, line((0.0, 0.0), (TAU, 0.0), 40));
    assert_eq!(
        region(std::slice::from_ref(&single), &cylinder, &settings).unwrap_err(),
        FaceTriangulationError::UnsupportedLoops
    );
    // 2 回まわるループ
    let twice = ring(0, line((0.0, 0.0), (2.0 * TAU, 1.0), 80));
    assert_eq!(
        region(&[twice], &cylinder, &settings).unwrap_err(),
        FaceTriangulationError::UnsupportedLoops
    );
    // 穴が u の全体を覆う帯
    let upper = ring(1000, line((TAU, 3.0), (0.0, 3.0), 40));
    let holes = (0..4).map(|index| {
        let low = (index as f64 * 1.6, 0.5 + (index % 2) as f64);
        rectangle(2000 + 10 * index, low, (low.0 + 2.0, low.1 + 0.4), 1, true)
    });
    let mut loops = vec![single, upper];
    loops.extend(holes);
    assert_eq!(
        region(&loops, &cylinder, &settings).unwrap_err(),
        FaceTriangulationError::NoCut
    );
    // 点が足りない
    let short = ring(0, [(0.0, 0.0), (1.0, 0.0)]);
    assert_eq!(
        region(&[short], &Plane, &settings).unwrap_err(),
        FaceTriangulationError::InvalidLoops
    );
    // 境界の 3 次元の点が有限でない
    let mut square = ring(0, [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]);
    square[2].point = Point3D::new(1.0, 1.0, f64::NAN);
    assert_eq!(
        FaceRegion::new(&[square], &Plane, &settings).unwrap_err(),
        FaceTriangulationError::InvalidLoops
    );
}

#[test]
fn too_many_points_are_refused() {
    let sphere = Sphere { radius: 10.0 };
    let settings = FaceTriangulationSettings {
        max_points: 100,
        ..settings(0.01)
    };
    // 切れ目と極の線の点だけで上限を超えれば、範囲を作るところで断る
    assert_eq!(
        region(&[], &sphere, &settings)
            .and_then(|region| region.triangulate(&sphere, &settings))
            .unwrap_err(),
        FaceTriangulationError::TooManyPoints
    );
}

#[test]
fn a_hemisphere_with_a_seam_through_the_pole_goes_once_around_the_pole() {
    // 継ぎ目の稜線を持つ半球: 赤道を u = 0 から 2π へ、継ぎ目を u = 2π で北極へ上り、北極で u = 0 へ移り、継ぎ目を
    // u = 0 で下る（北極では u が 1 周分減る）
    let sphere = Sphere { radius: 10.0 };
    let (corner, north) = (0, 1);
    let mut points = vec![LoopPoint {
        vertex: corner,
        uv: Point2D::new(0.0, 0.0),
        point: unplaced(),
    }];
    points.extend(ring(10, line((0.0, 0.0), (TAU, 0.0), 72).skip(1)));
    points.push(LoopPoint {
        vertex: corner,
        uv: Point2D::new(TAU, 0.0),
        point: unplaced(),
    });
    let seam: Vec<(f64, f64)> = line((0.0, 0.0), (0.0, FRAC_PI_2), 20).skip(1).collect();
    points.extend(seam.iter().enumerate().map(|(index, &(_, v))| LoopPoint {
        vertex: 100 + index,
        uv: Point2D::new(TAU, v),
        point: unplaced(),
    }));
    points.push(LoopPoint {
        vertex: north,
        uv: Point2D::new(TAU, FRAC_PI_2),
        point: unplaced(),
    });
    points.push(LoopPoint {
        vertex: north,
        uv: Point2D::new(0.0, FRAC_PI_2),
        point: unplaced(),
    });
    points.extend(
        seam.iter()
            .enumerate()
            .rev()
            .map(|(index, &(_, v))| LoopPoint {
                vertex: 100 + index,
                uv: Point2D::new(0.0, v),
                point: unplaced(),
            }),
    );
    triangulate(&[points], &sphere, 0.05);
}

#[test]
fn a_hole_past_the_end_of_the_period_is_avoided_by_the_cut() {
    // 球の全体に、u が周期の終わりを越えて 2.7 まで回り込む細長い穴と、その回り込んだ範囲の中の小さな穴がある。
    // 穴のない u の範囲は 2.7 から 3.0 だけ
    let sphere = Sphere { radius: 10.0 };
    let slot = rectangle(0, (3.0, 0.0), (3.0 + TAU - 0.3, 0.1), 40, true);
    let small = rectangle(1000, (0.5, 0.5), (1.0, 0.6), 4, true);
    triangulate(&[slot, small], &sphere, 0.05);
}

/// 刻みに 0 を返す曲面
struct ZeroStep;

impl TriangulationSurface for ZeroStep {
    fn point_at(&self, u: f64, v: f64) -> Option<Point3D<f64>> {
        Plane.point_at(u, v)
    }
    fn normal_at(&self, u: f64, v: f64) -> Option<Vector3D<f64>> {
        Plane.normal_at(u, v)
    }
    fn periods(&self) -> (Option<f64>, Option<f64>) {
        (None, None)
    }
    fn poles(&self) -> (Option<f64>, Option<f64>) {
        (None, None)
    }
    fn steps(&self, _: f64, _: Angle<f64>) -> (Option<f64>, Option<f64>) {
        (Some(0.0), None)
    }
}

#[test]
fn wrong_steps_are_refused() {
    let square = rectangle(0, (0.0, 0.0), (1.0, 1.0), 1, false);
    assert_eq!(
        region(&[square], &ZeroStep, &settings(0.01)).unwrap_err(),
        FaceTriangulationError::Evaluation
    );
}

#[test]
fn a_coarse_boundary_does_not_keep_adding_points() {
    // 境界の円を、許容弦誤差を少し超える粗さ（弦の離れが許容弦誤差の約 1.2 倍）で分けた円柱の帯。境界の辺は分け
    // られないので、その辺に接する三角形では、その辺の離れを上限にして、点を足し続けない
    let cylinder = Cylinder { radius: 5.0 };
    let lower = ring(0, line((0.0, 0.0), (TAU, 0.0), 45));
    let upper = ring(1000, line((TAU, 3.0), (0.0, 3.0), 45));
    let settings = settings(0.01);
    let region = region(&[lower, upper], &cylinder, &settings).unwrap();
    let result = region.triangulate(&cylinder, &settings).unwrap();
    assert_eq!(result.stopped_by, None);
}

#[test]
fn a_coarse_boundary_with_a_fine_tolerance_does_not_keep_adding_points() {
    // 境界の円を許容弦誤差の 6 倍ほど粗く分けた円柱の帯（弦の離れ 約 0.006）を、許容弦誤差 0.001 で分ける。円に沿って
    // 並ぶ点の三角形は、境界の辺の離れより小さくできないので、点を足し続けない
    let cylinder = Cylinder { radius: 5.0 };
    let loops = [
        ring(0, line((0.0, 0.0), (TAU, 0.0), 64)),
        ring(1000, line((TAU, 3.0), (0.0, 3.0), 64)),
    ];
    let settings = FaceTriangulationSettings {
        max_points: 50_000,
        ..settings(0.001)
    };
    let result = region(&loops, &cylinder, &settings)
        .unwrap()
        .triangulate(&cylinder, &settings)
        .unwrap();
    assert_eq!(result.stopped_by, None);
    // 境界の辺の離れのために、許容弦誤差を超える離れを受け入れた
    assert!(result.boundary_deviation_accepted);
}

/// `offset_band` の上の円の、初めの頂点の番号
const UPPER: usize = 100_000;

/// 半径 `radius` の円柱の帯の、境界の点を曲面から `offset` だけ外に離したループ（下の円と上の円を `divisions` に分ける）
fn offset_band(radius: f64, offset: f64, divisions: usize) -> [Vec<LoopPoint>; 2] {
    let lifted = |first: usize, uv: Vec<(f64, f64)>| -> Vec<LoopPoint> {
        uv.into_iter()
            .enumerate()
            .map(|(index, (u, v))| LoopPoint {
                vertex: first + index,
                uv: Point2D::new(u, v),
                point: Point3D::new((radius + offset) * u.cos(), (radius + offset) * u.sin(), v),
            })
            .collect()
    };
    [
        lifted(0, line((0.0, 0.0), (TAU, 0.0), divisions).collect()),
        lifted(UPPER, line((TAU, 3.0), (0.0, 3.0), divisions).collect()),
    ]
}

#[test]
fn deviations_from_an_offset_boundary_are_accepted_within_the_boundary_offset() {
    // 境界の点を曲面から 0.004 だけ離した円柱の帯（稜線の点が、曲面から稜線の許容誤差の半分ほど離れた面）を、許容弦
    // 誤差 0.001 で分ける。境界の点は動かせないので、境界のそばの三角形の離れは、境界の点の離れに許容弦誤差を足した
    // 値まで受け入れ、内側の三角形はそれを大きく超えて離れない
    let (radius, offset, tolerance) = (5.0, 0.004, 0.001);
    let cylinder = Cylinder { radius };
    let loops = offset_band(radius, offset, 2_000);
    let settings = settings(tolerance);
    let result = FaceRegion::new(&loops, &cylinder, &settings)
        .unwrap()
        .triangulate(&cylinder, &settings)
        .unwrap();
    assert_eq!(result.stopped_by, None);
    assert!(result.boundary_deviation_accepted);
    let point = |vertex: FaceVertex| match vertex {
        FaceVertex::Boundary(index) if index < UPPER => loops[0][index].point,
        FaceVertex::Boundary(index) => loops[1][index - UPPER].point,
        FaceVertex::Added(index) => result.added[index].point,
    };
    // 頂点・辺・内側の 28 点（重心座標が (i, j, k) / 6 の点）で、曲面からの離れが境界の点の離れと許容弦誤差の和以内
    // （離れは 2 次式の見積もりで確かめるので、わずかな超えを許す）
    let allowed = offset + tolerance;
    for triangle in &result.triangles {
        let [a, b, c] = triangle.map(point);
        for i in 0..=6 {
            for j in 0..=6 - i {
                let (s, t) = (i as f64 / 6.0, j as f64 / 6.0);
                let sample = Point3D::new(
                    a.x() * (1.0 - s - t) + b.x() * s + c.x() * t,
                    a.y() * (1.0 - s - t) + b.y() * s + c.y() * t,
                    a.z() * (1.0 - s - t) + b.z() * s + c.z() * t,
                );
                let distance = cylinder.distance(sample);
                assert!(
                    distance <= allowed * (1.0 + 1.0e-6),
                    "{distance} in {triangle:?}"
                );
            }
        }
    }
    // 境界から離れた内側の点（足した点）は、曲面の上にある
    for added in &result.added {
        assert!(cylinder.distance(added.point) < 1.0e-9);
    }
}

#[test]
fn boundaries_on_the_surface_are_not_marked() {
    // 境界の点が曲面の上にあり、境界の辺の離れも許容弦誤差に収まる面には、印を付けない
    let (radius, tolerance) = (5.0, 0.001);
    let cylinder = Cylinder { radius };
    let loops = offset_band(radius, 0.0, 2_000);
    let settings = settings(tolerance);
    let result = FaceRegion::new(&loops, &cylinder, &settings)
        .unwrap()
        .triangulate(&cylinder, &settings)
        .unwrap();
    assert_eq!(result.stopped_by, None);
    assert!(!result.boundary_deviation_accepted);
}

#[test]
fn triangles_tilted_by_a_boundary_chord_do_not_keep_adding_points() {
    // 斜めの平面で切った 4 分の 1 の円柱の面（下の境界は、平面との交わりの楕円を許容弦誤差で分けた点。上の境界は円）。
    // 下の境界の弦は 3 次元で曲面から離れるので、弦のそばの点と弦でできる三角形は傾く。点を足しても傾きは直らない
    // （足した点は弦により近い三角形を作る）ので、その傾きでは点を足し続けない
    let cylinder = Cylinder { radius: 3.048 };
    let cases: [(f64, &[(f64, f64)]); 2] = [
        (
            0.05,
            &[
                (5.497939, -1.457706),
                (5.531306, -1.446156),
                (5.832058, -1.270045),
                (6.132809, -1.177851),
                (6.433561, -1.177851),
                (6.734313, -1.270045),
                (7.035065, -1.447644),
                (7.068431, -1.456217),
            ],
        ),
        (
            0.02,
            &[
                (5.497939, -1.457706),
                (5.531306, -1.446156),
                (5.746129, -1.312359),
                (5.960951, -1.219591),
                (6.175774, -1.172116),
                (6.390597, -1.172116),
                (6.605419, -1.219591),
                (6.820242, -1.312359),
                (7.035065, -1.447644),
                (7.068431, -1.456217),
            ],
        ),
    ];
    for (tolerance, bottom) in cases {
        let count = circle_points(cylinder.radius, tolerance).div_ceil(4);
        let top = line((7.068431, 115.860515), (5.497939, 115.860515), count)
            .chain([(5.497939, 115.860515)]);
        let loops = vec![ring(0, bottom.iter().copied().chain(top))];
        let settings = settings(tolerance);
        let region = region(&loops, &cylinder, &settings).unwrap();
        assert!(region.crossing_edges().is_empty());
        let result = region.triangulate(&cylinder, &settings).unwrap();
        assert_eq!(result.stopped_by, None);
        assert!(result.added.len() < 2_000, "{}", result.added.len());
        // 傾きで分けない三角形も、内側で許容弦誤差を守る（境界の弦の離れは許容弦誤差より小さい）
        let point = |vertex: FaceVertex| match vertex {
            FaceVertex::Boundary(index) => {
                let uv = loops[0][index].uv;
                cylinder.point_at(uv.x(), uv.y()).unwrap()
            }
            FaceVertex::Added(index) => result.added[index].point,
        };
        for triangle in &result.triangles {
            let [a, b, c] = triangle.map(point);
            for i in 0..=6 {
                for j in 0..=6 - i {
                    let (s, t) = (i as f64 / 6.0, j as f64 / 6.0);
                    let sample = Point3D::new(
                        a.x() * (1.0 - s - t) + b.x() * s + c.x() * t,
                        a.y() * (1.0 - s - t) + b.y() * s + c.y() * t,
                        a.z() * (1.0 - s - t) + b.z() * s + c.z() * t,
                    );
                    let distance = cylinder.distance(sample);
                    assert!(
                        distance <= tolerance * (1.0 + 1.0e-9),
                        "{distance} in {triangle:?}"
                    );
                }
            }
        }
    }
}

/// v の線が u によって横にずれる平面（点は (u, v − `sag` × 4 u (1 − u), 0)。v が一定の線は、3 次元で放物線になる）。
/// u・v の両方に刻み `step` を持ち、内側に格子の点を置く
struct ShearedPlane {
    sag: f64,
    step: f64,
}

impl TriangulationSurface for ShearedPlane {
    fn point_at(&self, u: f64, v: f64) -> Option<Point3D<f64>> {
        Some(Point3D::new(u, v - self.sag * 4.0 * u * (1.0 - u), 0.0))
    }
    fn normal_at(&self, _: f64, _: f64) -> Option<Vector3D<f64>> {
        Some(Vector3D::new(0.0, 0.0, 1.0))
    }
    fn periods(&self) -> (Option<f64>, Option<f64>) {
        (None, None)
    }
    fn poles(&self) -> (Option<f64>, Option<f64>) {
        (None, None)
    }
    fn steps(&self, _: f64, _: Angle<f64>) -> (Option<f64>, Option<f64>) {
        (Some(self.step), Some(self.step))
    }
}

#[test]
fn triangles_flipped_beside_a_boundary_chord_do_not_keep_adding_points() {
    // 3 次元でまっすぐな境界の辺（下の辺。両端の 2 点だけ）が、(u, v) では曲がる曲面。(u, v) の線分を曲面に写した
    // 線は、3 次元の弦の横（曲面に沿う向き）に 0.03 ふくらむので、そのふくらみの内側にある格子の点と弦でできる
    // 三角形は、3 次元で裏返る。点を足しても直らない（足した点もふくらみの内側に入る）ので、その三角形と、弦に
    // 沿って並ぶ、幅が許容弦誤差より小さい三角形には、点を足し続けない
    let surface = ShearedPlane {
        sag: 0.03,
        step: 0.02,
    };
    let loops = vec![ring(0, [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)])];
    let settings = settings(0.01);
    let region = region(&loops, &surface, &settings).unwrap();
    assert!(region.crossing_edges().is_empty());
    let spacing = surface.step * GRID_DIAGONAL_TO_STEP_RATIO * std::f64::consts::FRAC_1_SQRT_2;
    let grid = (1.0 / spacing).ceil() as usize;
    let result = region.triangulate(&surface, &settings).unwrap();
    assert_eq!(result.stopped_by, None);
    assert!(
        result.added.len() < 2 * grid * grid,
        "{}",
        result.added.len()
    );
}

/// 頂点が原点にある円錐（v の位置の半径は v × 0.5。刻みは面の中の最も大きい半径 `max_radius` で決める）
struct Cone {
    max_radius: f64,
}

const CONE_SLOPE: f64 = 0.5;

impl TriangulationSurface for Cone {
    fn point_at(&self, u: f64, v: f64) -> Option<Point3D<f64>> {
        let radius = CONE_SLOPE * v;
        Some(Point3D::new(radius * u.cos(), radius * u.sin(), v))
    }
    fn normal_at(&self, u: f64, v: f64) -> Option<Vector3D<f64>> {
        let radius = CONE_SLOPE * v;
        Some(Vector3D::new(
            radius * u.cos(),
            radius * u.sin(),
            -CONE_SLOPE * radius,
        ))
    }
    fn periods(&self) -> (Option<f64>, Option<f64>) {
        (Some(TAU), None)
    }
    fn poles(&self) -> (Option<f64>, Option<f64>) {
        (Some(0.0), None)
    }
    fn steps(&self, chord_tolerance: f64, max_angle: Angle<f64>) -> (Option<f64>, Option<f64>) {
        (
            Some(angle_step(self.max_radius, chord_tolerance, max_angle)),
            None,
        )
    }
}

impl TestSurface for Cone {
    fn distance(&self, point: Point3D<f64>) -> f64 {
        (point.x().hypot(point.y()) - CONE_SLOPE * point.z()).abs()
            / (1.0 + CONE_SLOPE * CONE_SLOPE).sqrt()
    }
    fn normal(&self, point: Point3D<f64>) -> Vector3D<f64> {
        let radius = point.x().hypot(point.y());
        Vector3D::new(point.x(), point.y(), -CONE_SLOPE * radius)
    }
}

/// 半径 `radius` の円を、許容弦誤差と角度の上限で等しく分ける数
fn circle_points(radius: f64, chord_tolerance: f64) -> usize {
    let step = angle_step(
        radius,
        chord_tolerance,
        Angle::from_degrees(MAX_CHORD_ANGLE_DEGREES),
    );
    (TAU / step).ceil() as usize
}

#[test]
fn a_small_circle_near_a_pole_is_triangulated_without_flipped_triangles() {
    // 極の近くの緯線の境界は、自分の小さな半径で分けるので、辺の u の幅が球の u の刻みより広い
    let sphere = Sphere { radius: 10.0 };
    let tolerance = 0.005;
    for latitude in [1.45, 1.5, 1.52, 1.55] {
        let count = circle_points(10.0 * f64::cos(latitude), tolerance);
        // 北極までの面（u が増える向き）と、南極までの面（u が減る向き）
        let north = ring(0, line((0.0, latitude), (TAU, latitude), count));
        triangulate(&[north], &sphere, tolerance);
        let south = ring(0, line((TAU, -latitude), (0.0, -latitude), count));
        triangulate(&[south], &sphere, tolerance);
    }
}

#[test]
fn a_cone_frustum_with_a_small_top_circle_is_triangulated() {
    let cone = Cone { max_radius: 2.5 };
    let tolerance = 0.001;
    for small in [0.2, 0.4, 1.0, 2.0] {
        // 小さい円（v = small）は u が増える向き、大きい円（v = 5）は u が減る向き
        let lower = ring(
            0,
            line(
                (0.0, small),
                (TAU, small),
                circle_points(CONE_SLOPE * small, tolerance),
            ),
        );
        let upper = ring(
            1000,
            line((TAU, 5.0), (0.0, 5.0), circle_points(2.5, tolerance)),
        );
        triangulate(&[lower, upper], &cone, tolerance);
    }
}

#[test]
fn a_whole_sphere_and_a_whole_torus_meet_machining_tolerances_with_the_grid_alone() {
    // 工程の精度（0.001 と、細かい仕上げの 0.0001）で、内側に点を足さずに格子だけで許容弦誤差を守る。0.0001 は、
    // 大きさを 1/10 にした曲面で同じ細かさを確かめる（許容弦誤差と半径の比が同じなら、点の数も同じ）
    let grid_only = |tolerance: f64| FaceTriangulationSettings {
        max_passes: 0,
        ..settings(tolerance)
    };
    for (scale, tolerance) in [(1.0, 0.001), (0.1, 0.0001)] {
        let sphere = Sphere {
            radius: 10.0 * scale,
        };
        let torus = Torus {
            major: 20.0 * scale,
            minor: 5.0 * scale,
        };
        let settings = grid_only(tolerance);
        let result = region(&[], &sphere, &settings)
            .unwrap()
            .triangulate(&sphere, &settings)
            .unwrap();
        check(&[], &result, &sphere, tolerance);
        let result = region(&[], &torus, &settings)
            .unwrap()
            .triangulate(&torus, &settings)
            .unwrap();
        check(&[], &result, &torus, tolerance);
    }
}

#[test]
fn a_torus_with_a_hole_converges_at_a_machining_tolerance() {
    // 穴のまわりの、格子の点を置かない所に足す点が、隣の三角形の細分化を呼び続けない
    let torus = Torus {
        major: 2.0,
        minor: 0.5,
    };
    let holes = vec![rectangle(0, (1.0, 1.0), (1.2, 1.5), 50, true)];
    triangulate(&holes, &torus, 0.0001);
}

/// 上限で終えた結果の三角形が、3 次元で ∂u × ∂v の側を向くことを確かめる（面積が 0 の三角形は除く）
fn check_facing(loops: &[Vec<LoopPoint>], result: &FaceTriangulation, surface: &impl TestSurface) {
    let boundary: HashMap<usize, Point2D<f64>> = loops
        .iter()
        .flatten()
        .map(|point| (point.vertex, point.uv))
        .collect();
    for &triangle in &result.triangles {
        let [a, b, c] = triangle.map(|vertex| match vertex {
            FaceVertex::Boundary(index) => {
                let uv = boundary[&index];
                surface.point_at(uv.x(), uv.y()).unwrap()
            }
            FaceVertex::Added(index) => result.added[index].point,
        });
        let normal = Vector3D::from_points(a, b).cross(Vector3D::from_points(a, c));
        let center = Point3D::new(
            (a.x() + b.x() + c.x()) / 3.0,
            (a.y() + b.y() + c.y()) / 3.0,
            (a.z() + b.z() + c.z()) / 3.0,
        );
        let size = a.distance_to(b).max(b.distance_to(c)).max(c.distance_to(a));
        if normal.length() > 1.0e-9 * size * size {
            assert!(normal.dot(surface.normal(center)) > 0.0, "{triangle:?}");
        }
    }
}

/// u の向きにも v の向きにもまっすぐで、ねじれた曲面（(u, v, `twist` u v)）。刻みを持たないので、内側の点は、
/// 細分化だけで足す
struct Twisted {
    twist: f64,
}

impl TriangulationSurface for Twisted {
    fn point_at(&self, u: f64, v: f64) -> Option<Point3D<f64>> {
        Some(Point3D::new(u, v, self.twist * u * v))
    }
    fn normal_at(&self, u: f64, v: f64) -> Option<Vector3D<f64>> {
        Some(Vector3D::new(-self.twist * v, -self.twist * u, 1.0))
    }
    fn periods(&self) -> (Option<f64>, Option<f64>) {
        (None, None)
    }
    fn poles(&self) -> (Option<f64>, Option<f64>) {
        (None, None)
    }
    fn steps(&self, _: f64, _: Angle<f64>) -> (Option<f64>, Option<f64>) {
        (None, None)
    }
}

impl TestSurface for Twisted {
    fn distance(&self, point: Point3D<f64>) -> f64 {
        // 最も近い点の (u, v) を、ガウス・ニュートン法で求める
        let (mut u, mut v) = (point.x(), point.y());
        for _ in 0..16 {
            let offset = Vector3D::from_points(self.point_at(u, v).unwrap(), point);
            let along_u = Vector3D::new(1.0, 0.0, self.twist * v);
            let along_v = Vector3D::new(0.0, 1.0, self.twist * u);
            let (a, b, c) = (
                along_u.dot(along_u),
                along_u.dot(along_v),
                along_v.dot(along_v),
            );
            let (p, q) = (along_u.dot(offset), along_v.dot(offset));
            let determinant = a * c - b * b;
            u += (c * p - b * q) / determinant;
            v += (a * q - b * p) / determinant;
        }
        point.distance_to(self.point_at(u, v).unwrap())
    }
    fn normal(&self, point: Point3D<f64>) -> Vector3D<f64> {
        self.normal_at(point.x(), point.y()).unwrap()
    }
}

/// ねじれた曲面の正方形の面（辺は 3 次元でまっすぐなので、境界の点は角の 4 点だけ）
fn twisted_square() -> (Twisted, Vec<Vec<LoopPoint>>) {
    (
        Twisted { twist: 0.1 },
        vec![ring(
            0,
            [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)],
        )],
    )
}

#[test]
fn refinement_stopped_at_the_pass_limit_returns_the_triangles_so_far() {
    // 刻みを持たない曲面は、境界から細分化で点を足すので、繰り返しが 1 回では足りない
    let (surface, loops) = twisted_square();
    let tolerance = 0.001;
    let converged = triangulate(&loops, &surface, tolerance);
    let limited = FaceTriangulationSettings {
        max_passes: 1,
        ..settings(tolerance)
    };
    let result = region(&loops, &surface, &limited)
        .unwrap()
        .triangulate(&surface, &limited)
        .unwrap();
    assert_eq!(
        result.stopped_by,
        Some(FaceTriangulationError::NotConverged)
    );
    // 1 回分の点は足していて、足し終えた結果より少ない
    assert!(!result.added.is_empty());
    assert!(result.added.len() < converged.added.len());
    check_cover(&loops, &result);
    check_facing(&loops, &result, &surface);
}

#[test]
fn refinement_stopped_at_the_point_limit_returns_the_triangles_so_far() {
    let (surface, loops) = twisted_square();
    let tolerance = 0.001;
    let boundary: usize = loops.iter().map(Vec::len).sum();
    let converged = triangulate(&loops, &surface, tolerance);
    let max_points = boundary + 100;
    assert!(converged.added.len() + boundary > max_points);
    let limited = FaceTriangulationSettings {
        max_points,
        ..settings(tolerance)
    };
    let result = region(&loops, &surface, &limited)
        .unwrap()
        .triangulate(&surface, &limited)
        .unwrap();
    assert_eq!(
        result.stopped_by,
        Some(FaceTriangulationError::TooManyPoints)
    );
    assert!(result.added.len() + boundary <= max_points);
    check_cover(&loops, &result);
    check_facing(&loops, &result, &surface);
}

/// 長方形のループ（反時計回り）。u の向きの辺は `count_u`、v の向きの辺は `count_v` に分ける
fn divided_rectangle(
    low: (f64, f64),
    high: (f64, f64),
    (count_u, count_v): (usize, usize),
) -> Vec<LoopPoint> {
    let corners = [low, (high.0, low.1), high, (low.0, high.1)];
    ring(
        0,
        (0..4).flat_map(|index| {
            let count = if index % 2 == 0 { count_u } else { count_v };
            line(corners[index], corners[(index + 1) % 4], count)
        }),
    )
}

#[test]
fn points_added_to_a_grid_of_long_cells_do_not_advance_column_by_column() {
    // 管の細いトーラスの面は、u と v の曲がりが大きく違い、格子のマスが曲面の上で細長い（4 対 1 ほど）。曲面の上の
    // 長さに合わせた座標で分けると、格子の点を置かない境界のそばに足した点が、格子の列を飛ばしてつながり、その辺に
    // 足した点が次の列を飛ばす辺を作って、足す点が 1 回に 1 列ずつ進む（格子の点の 2 倍ほどの点を足す。面が広ければ、
    // 繰り返しの上限に届く）
    let torus = Torus {
        major: 92.0,
        minor: 6.0,
    };
    let tolerance = 0.001;
    let max_angle = Angle::from_degrees(MAX_CHORD_ANGLE_DEGREES);
    let (step_u, step_v) = torus.steps(tolerance, max_angle);
    let (low, high) = ((0.0, 4.7), (0.27, 6.2));
    // 境界の点は、境界の線（u の向きの辺は v = 4.7 と 6.2 の円、v の向きの辺は管の円）の半径で分ける
    let radius = |v: f64| torus.major + torus.minor * v.cos();
    let step = angle_step(radius(high.1), tolerance, max_angle).min(step_u.unwrap());
    let counts = (
        ((high.0 - low.0) / step).ceil() as usize,
        ((high.1 - low.1) / step_v.unwrap()).ceil() as usize,
    );
    let loops = vec![divided_rectangle(low, high, counts)];
    let settings = settings(tolerance);
    let region = region(&loops, &torus, &settings).unwrap();
    assert!(region.crossing_edges().is_empty());
    let grid = FaceTriangulationSettings {
        max_passes: 0,
        ..settings
    };
    let placed = region.triangulate(&torus, &grid).unwrap().added.len();
    let result = region.triangulate(&torus, &settings).unwrap();
    check(&loops, &result, &torus, tolerance);
    // 細分化で足す点は、境界のそばだけで、格子の点よりずっと少ない
    assert!(
        result.added.len() - placed < placed / 4,
        "{} points added to a grid of {placed}",
        result.added.len() - placed
    );
}

#[test]
fn a_grid_over_the_point_limit_is_made_coarse() {
    // トーラスの全体は、許容弦誤差 0.001 の格子で 12 万点ほどになる。上限が 5,000 点なら、上限に収まる粗い格子を
    // 置いて終える
    let torus = Torus {
        major: 20.0,
        minor: 5.0,
    };
    let limited = FaceTriangulationSettings {
        max_points: 5_000,
        ..settings(0.001)
    };
    let result = region(&[], &torus, &limited)
        .unwrap()
        .triangulate(&torus, &limited)
        .unwrap();
    assert_eq!(
        result.stopped_by,
        Some(FaceTriangulationError::TooManyPoints)
    );
    assert!(result.added.len() <= 5_000);
    // 上限の半分より多くの点を置く（格子を、要るより粗くしすぎない）
    assert!(result.added.len() > 2_500, "{}", result.added.len());
    check_cover(&[], &result);
    check_facing(&[], &result, &torus);
}

#[test]
fn coarse_grid_counts_fit_the_room_and_keep_inner_points() {
    use super::triangulate::coarse_grid_counts;
    // 同じ比で減らす
    let (u, v) = coarse_grid_counts((300.0, 150.0), 3_000.0);
    assert!(u * v <= 3_000 && u * v > 2_500, "{u} {v}");
    assert!((u as f64 / v as f64 - 2.0).abs() < 0.1, "{u} {v}");
    // 一方の向きの区間が 2 つだけの格子は、その向きの内側の点の列を残し、もう一方を減らす
    for counts in [(1_000_000.0, 2.0), (2.0, 1_000_000.0)] {
        let (u, v) = coarse_grid_counts(counts, 4_996.0);
        assert!(u >= 2 && v >= 2, "{u} {v}");
        assert!(u * v <= 4_996 && u * v > 4_000, "{u} {v}");
    }
    // 区間が 1 つの向き（内側に点がない）は、そのまま
    assert_eq!(coarse_grid_counts((10_000.0, 1.0), 100.0), (100, 1));
}

/// u・v の向きに別々の刻みを持つ平面（内側に格子の点を置く）
struct SteppedPlane {
    steps: (f64, f64),
}

impl TriangulationSurface for SteppedPlane {
    fn point_at(&self, u: f64, v: f64) -> Option<Point3D<f64>> {
        Some(Point3D::new(u, v, 0.0))
    }
    fn normal_at(&self, _: f64, _: f64) -> Option<Vector3D<f64>> {
        Some(Vector3D::new(0.0, 0.0, 1.0))
    }
    fn periods(&self) -> (Option<f64>, Option<f64>) {
        (None, None)
    }
    fn poles(&self) -> (Option<f64>, Option<f64>) {
        (None, None)
    }
    fn steps(&self, _: f64, _: Angle<f64>) -> (Option<f64>, Option<f64>) {
        (Some(self.steps.0), Some(self.steps.1))
    }
}

#[test]
fn a_grid_whose_inner_points_fit_the_point_limit_is_not_made_coarse() {
    // 一辺 1 の正方形に、u の向きに 2 区間・v の向きに 60 区間の格子。区間の数の積（120）は上限（100）を超えるが、
    // 内側の点は 1 × 59 = 59 個で、境界の 4 点を引いた残りに収まる
    let ratio = GRID_DIAGONAL_TO_STEP_RATIO * std::f64::consts::FRAC_1_SQRT_2;
    let surface = SteppedPlane {
        steps: (0.5 / ratio, 1.0 / 59.5 / ratio),
    };
    let loops = vec![rectangle(0, (0.0, 0.0), (1.0, 1.0), 1, false)];
    let limited = FaceTriangulationSettings {
        max_points: 100,
        ..settings(0.01)
    };
    let result = region(&loops, &surface, &limited)
        .unwrap()
        .triangulate(&surface, &limited)
        .unwrap();
    assert_eq!(result.stopped_by, None);
    assert_eq!(result.added.len(), 59);
    check_cover(&loops, &result);
}

#[test]
fn inside_points_near_an_offset_boundary_follow_the_boundary() {
    // トーラスの上の四角い面の境界の点を、曲面から法線の向きに 0.004 だけ離し、許容弦誤差 0.001 で分ける。境界の
    // そばの内側の点は、境界の浮きの側へ寄り（曲面から許容弦誤差より離れる）、どの内側の点も、境界の浮きより
    // 曲面から離れない。三角形は、元の曲面から、境界の浮きと許容弦誤差の和より離れない
    let (offset, tolerance) = (0.004, 0.001);
    let torus = Torus {
        major: 10.0,
        minor: 3.0,
    };
    let loops = [rectangle(0, (0.0, 0.5), (1.0, 1.5), 200, false)
        .into_iter()
        .map(|point| {
            let (u, v) = (point.uv.x(), point.uv.y());
            let on_surface = torus.point_at(u, v).unwrap();
            let normal = torus.normal_at(u, v).unwrap();
            let unit = normal * (1.0 / normal.length());
            LoopPoint {
                point: Point3D::new(
                    on_surface.x() + unit.x() * offset,
                    on_surface.y() + unit.y() * offset,
                    on_surface.z() + unit.z() * offset,
                ),
                ..point
            }
        })
        .collect::<Vec<_>>()];
    let settings = settings(tolerance);
    let result = FaceRegion::new(&loops, &torus, &settings)
        .unwrap()
        .triangulate(&torus, &settings)
        .unwrap();
    assert_eq!(result.stopped_by, None);
    assert!(result.boundary_deviation_accepted);
    assert!(
        result
            .added
            .iter()
            .any(|added| torus.distance(added.point) > tolerance)
    );
    for added in &result.added {
        assert!(torus.distance(added.point) <= offset * (1.0 + 1.0e-9));
    }
    let point = |vertex: FaceVertex| match vertex {
        FaceVertex::Boundary(index) => loops[0][index].point,
        FaceVertex::Added(index) => result.added[index].point,
    };
    let allowed = offset + tolerance;
    for triangle in &result.triangles {
        let [a, b, c] = triangle.map(point);
        for i in 0..=6 {
            for j in 0..=6 - i {
                let (s, t) = (i as f64 / 6.0, j as f64 / 6.0);
                let sample = Point3D::new(
                    a.x() * (1.0 - s - t) + b.x() * s + c.x() * t,
                    a.y() * (1.0 - s - t) + b.y() * s + c.y() * t,
                    a.z() * (1.0 - s - t) + b.z() * s + c.z() * t,
                );
                let distance = torus.distance(sample);
                assert!(
                    distance <= allowed * (1.0 + 1.0e-6),
                    "{distance} in {triangle:?}"
                );
            }
        }
    }
}

/// [`NarrowBend`] の細かい帯の u の範囲
const NARROW_BEND_BAND: (f64, f64) = (0.5, 0.51);

/// [`NarrowBend`] の細かい帯の u の向きの刻み（面の全体の刻み）
const NARROW_BEND_FINE_STEP: f64 = 0.001;

/// 平面に、u の向きの刻みを、u が 0.5〜0.51 の帯だけ細かく（0.001）、ほかは粗く（0.1）返す曲面（v の向きの刻みは
/// 0.01）。面の全体の刻みは、細かい帯の刻み
struct NarrowBend;

impl TriangulationSurface for NarrowBend {
    fn point_at(&self, u: f64, v: f64) -> Option<Point3D<f64>> {
        Plane.point_at(u, v)
    }
    fn normal_at(&self, u: f64, v: f64) -> Option<Vector3D<f64>> {
        Plane.normal_at(u, v)
    }
    fn periods(&self) -> (Option<f64>, Option<f64>) {
        (None, None)
    }
    fn poles(&self) -> (Option<f64>, Option<f64>) {
        (None, None)
    }
    fn steps(&self, _: f64, _: Angle<f64>) -> (Option<f64>, Option<f64>) {
        (Some(NARROW_BEND_FINE_STEP), Some(0.01))
    }
    fn local_steps(&self, _: f64, _: Angle<f64>) -> LocalSteps {
        let (start, end) = NARROW_BEND_BAND;
        (
            vec![(0.0, 0.1), (start, NARROW_BEND_FINE_STEP), (end, 0.1)],
            Vec::new(),
        )
    }
}

impl TestSurface for NarrowBend {
    fn distance(&self, point: Point3D<f64>) -> f64 {
        Plane.distance(point)
    }
    fn normal(&self, point: Point3D<f64>) -> Vector3D<f64> {
        Plane.normal(point)
    }
}

#[test]
fn a_grid_over_the_point_limit_follows_the_local_steps() {
    // 面の全体の刻みの格子（u に約 1,490 列・v に約 149 行）は、頂点の数の上限（20,000）を超える。場所ごとの刻みの
    // 格子は、細かい帯にだけ列を詰め（帯に約 15 列、ほかに約 15 列）、上限に収まるので、粗くしない
    let settings = FaceTriangulationSettings {
        max_points: 20_000,
        ..settings(0.001)
    };
    let loops = [rectangle(0, (0.0, 0.0), (1.0, 1.0), 4, false)];
    let result = region(&loops, &NarrowBend, &settings)
        .unwrap()
        .triangulate(&NarrowBend, &settings)
        .unwrap();
    assert_eq!(result.stopped_by, None);
    check(&loops, &result, &NarrowBend, 0.001);
    let columns = |from: f64, to: f64| {
        let mut columns: Vec<f64> = result
            .added
            .iter()
            .map(|point| point.uv.x())
            .filter(|&u| from < u && u < to)
            .collect();
        columns.sort_by(f64::total_cmp);
        columns.dedup();
        columns.len()
    };
    // 帯の幅 0.01 に、間隔 0.001 × 0.67 ほどで 14 列ほど。帯の外の幅 0.99 には、間隔 0.1 × 0.67 ほどで 14 列ほど
    assert!(
        (10..=20).contains(&columns(0.5, 0.51)),
        "{}",
        columns(0.5, 0.51)
    );
    assert!(columns(0.0, 0.5) + columns(0.51, 1.0) <= 20);
}

#[test]
fn center_lines_of_a_plane_with_a_hole_are_cut_by_the_hole() {
    // 10 × 4 の長方形の中央に 2 × 2 の穴がある面では、中央の線が穴で 2 つに分かれる
    let loops = vec![
        rectangle(0, (0.0, 0.0), (10.0, 4.0), 2, false),
        rectangle(100, (4.0, 1.0), (6.0, 3.0), 1, true),
    ];
    let lines = region(&loops, &Plane, &settings(0.01))
        .unwrap()
        .center_lines()
        .unwrap();
    assert_eq!((lines.u, lines.v), (5.0, 2.0));
    assert_eq!(lines.v_spans, vec![(0.0, 1.0), (3.0, 4.0)]);
    assert_eq!(lines.u_spans, vec![(0.0, 4.0), (6.0, 10.0)]);
}

/// 周期の全体を通る区間の長さを、周期と同じとみなす差
const PERIOD_LENGTH_TOLERANCE: f64 = 1.0e-12;

#[test]
fn center_lines_of_a_cylinder_band_cross_the_seam_as_one_line() {
    // 円柱の帯（継ぎ目の切れ目を入れた範囲）の v が一定の線は、周期の全体を 1 つの区間で通る
    let radius = 5.0;
    let cylinder = Cylinder { radius };
    let loops = [
        ring(0, line((0.0, 0.0), (TAU, 0.0), 36)),
        ring(UPPER, line((TAU, 3.0), (0.0, 3.0), 36)),
    ];
    let lines = region(&loops, &cylinder, &settings(0.01))
        .unwrap()
        .center_lines()
        .unwrap();
    assert_eq!(lines.v, 1.5);
    assert_eq!(lines.u_spans.len(), 1);
    let (start, end) = lines.u_spans[0];
    assert!(
        (end - start - TAU).abs() < PERIOD_LENGTH_TOLERANCE,
        "{start} {end}"
    );
    assert_eq!(lines.v_spans, vec![(0.0, 3.0)]);
}

#[test]
fn a_grid_within_the_point_limit_follows_the_local_steps_up_to_twice_the_whole_step() {
    // 面の全体の刻みの格子は頂点の数の上限に収まるが、場所ごとの刻みの格子にする。細かい帯の外の刻み（0.1）は、
    // 面の全体の刻み（0.001）の 2 倍までに抑えるので、帯の外の列は、面の全体の刻みの格子の半分ほどになる
    /// 面の u の向きの幅
    const WIDTH: f64 = 1.0;
    /// 帯の外の幅
    const OUTSIDE_WIDTH: f64 = WIDTH - (NARROW_BEND_BAND.1 - NARROW_BEND_BAND.0);
    /// 帯の外の列の数の、面の全体の刻みの格子の列の数に対する比の範囲（刻みが 2 倍なら 0.5）
    const EXPECTED_RATIO: std::ops::RangeInclusive<f64> = 0.45..=0.55;
    let settings = settings(NARROW_BEND_FINE_STEP);
    let loops = [rectangle(0, (0.0, 0.0), (WIDTH, 0.2), 4, false)];
    let result = region(&loops, &NarrowBend, &settings)
        .unwrap()
        .triangulate(&NarrowBend, &settings)
        .unwrap();
    check(&loops, &result, &NarrowBend, NARROW_BEND_FINE_STEP);
    let mut columns: Vec<f64> = result
        .added
        .iter()
        .map(|point| point.uv.x())
        .filter(|&u| !(NARROW_BEND_BAND.0..=NARROW_BEND_BAND.1).contains(&u))
        .collect();
    columns.sort_by(f64::total_cmp);
    columns.dedup();
    // 面の全体の刻みの格子の、帯の外の列の数（格子の間隔は、刻みに GRID_DIAGONAL_TO_STEP_RATIO / √2 を掛けた値）
    let whole = OUTSIDE_WIDTH
        / (NARROW_BEND_FINE_STEP * GRID_DIAGONAL_TO_STEP_RATIO * std::f64::consts::FRAC_1_SQRT_2);
    let ratio = columns.len() as f64 / whole;
    assert!(
        EXPECTED_RATIO.contains(&ratio),
        "{} of {whole}",
        columns.len()
    );
}
