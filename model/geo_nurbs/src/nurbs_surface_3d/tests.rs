//! `NurbsSurface3D` のテスト

use super::*;
use crate::{AdaptiveTessellationSettings, NurbsSurfaceAdaptiveTessellation};
use crate::{clamped_knot_vector, uniform_knot_vector};
use analysis::test_constants::{
    FINITE_DIFFERENCE_STEP_F64, FINITE_DIFFERENCE_TOLERANCE_F64, TOLERANCE_F64,
};
use geo_contracts::{Angle, Bounded, PrimitiveKind, PrimitiveMetadata};
use std::f64::consts::FRAC_1_SQRT_2;

/// (0, 0, 0)-(1, 1, 0) の XY 平面上の 1 次の曲面
fn unit_square() -> NurbsSurface3D<f64> {
    NurbsSurface3D::new(
        1,
        1,
        clamped_knot_vector(1, 2),
        clamped_knot_vector(1, 2),
        &[
            vec![Point3D::new(0.0, 0.0, 0.0), Point3D::new(0.0, 1.0, 0.0)],
            vec![Point3D::new(1.0, 0.0, 0.0), Point3D::new(1.0, 1.0, 0.0)],
        ],
        None,
    )
    .unwrap()
}

/// Z 軸まわりの半径 1・高さ 2 の円柱面の 1/4（u: 有理 2 次の円弧、v: 1 次の母線）
fn quarter_cylinder() -> NurbsSurface3D<f64> {
    let column = |x: f64, y: f64| vec![Point3D::new(x, y, 0.0), Point3D::new(x, y, 2.0)];
    NurbsSurface3D::new(
        2,
        1,
        clamped_knot_vector(2, 3),
        clamped_knot_vector(1, 2),
        &[column(1.0, 0.0), column(1.0, 1.0), column(0.0, 1.0)],
        Some(vec![
            vec![1.0, 1.0],
            vec![FRAC_1_SQRT_2, FRAC_1_SQRT_2],
            vec![1.0, 1.0],
        ]),
    )
    .unwrap()
}

#[test]
fn test_creation_and_properties() {
    let surface = quarter_cylinder();
    assert_eq!(surface.primitive_kind(), PrimitiveKind::NurbsSurface3D);
    assert_eq!((surface.u_degree(), surface.v_degree()), (2, 1));
    assert_eq!((surface.u_count(), surface.v_count()), (3, 2));
    assert_eq!(surface.u_knots(), &[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]);
    assert_eq!(surface.v_knots(), &[0.0, 0.0, 1.0, 1.0]);
    assert_eq!(
        surface.control_point(1, 1),
        Some(Point3D::new(1.0, 1.0, 2.0))
    );
    assert_eq!(surface.control_point(3, 0), None);
    assert_eq!(surface.weight(1, 0), Some(FRAC_1_SQRT_2));
    assert_eq!(surface.weight(0, 2), None);
    assert_eq!(surface.parameter_domain(), ((0.0, 1.0), (0.0, 1.0)));

    // 座標・重みの配列は u 方向優先
    assert_eq!(&surface.coordinates()[3..6], &[1.0, 0.0, 2.0]);
    assert_eq!(
        surface.weights(),
        Some(&[1.0, 1.0, FRAC_1_SQRT_2, FRAC_1_SQRT_2, 1.0, 1.0][..])
    );
    assert_eq!(unit_square().weights(), None);
}

#[test]
fn test_point_at_uv() {
    let square = unit_square();
    assert_eq!(
        square.point_at_uv(0.0, 0.0),
        Some(Point3D::new(0.0, 0.0, 0.0))
    );
    assert!(
        square
            .point_at_uv(0.25, 0.75)
            .unwrap()
            .distance_to(Point3D::new(0.25, 0.75, 0.0))
            < TOLERANCE_F64
    );

    // 有理曲面の点は円柱面上
    let cylinder = quarter_cylinder();
    for (u, v) in [(0.0, 0.0), (0.3, 0.5), (0.7, 1.0), (1.0, 0.2)] {
        let point = cylinder.point_at_uv(u, v).unwrap();
        assert!((point.x().hypot(point.y()) - 1.0).abs() < TOLERANCE_F64);
        assert!((point.z() - 2.0 * v).abs() < TOLERANCE_F64);
    }
}

#[test]
fn test_normal_at() {
    // 平面の法線は Z 方向
    let normal = unit_square().normal_at(0.5, 0.5).unwrap();
    assert!((normal.as_vector() - Vector3D::new(0.0, 0.0, 1.0)).length() < TOLERANCE_F64);

    // 円柱面の法線は軸から離れる向き（∂u × ∂v の向き）
    let cylinder = quarter_cylinder();
    for (u, v) in [(0.0, 0.5), (0.4, 0.1), (1.0, 0.9)] {
        let point = cylinder.point_at_uv(u, v).unwrap();
        let radial = Vector3D::new(point.x(), point.y(), 0.0);
        let normal = cylinder.normal_at(u, v).unwrap();
        assert!(
            (normal.as_vector() - radial).length() < TOLERANCE_F64,
            "(u, v) = ({u}, {v})"
        );
    }
}

/// 単位球の 1/8（x, y, z ≥ 0）。Z 軸まわりの 1/4 円（u）と、XY 平面から +Z 側の極への 1/4 円（v）の
/// 有理 2 次の回転面。v = 1 の辺は +Z 側の極 (0, 0, 1) の 1 点に縮退する
fn sphere_octant() -> NurbsSurface3D<f64> {
    let circle = [(1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
    let profile = [(1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
    let weights = [1.0, FRAC_1_SQRT_2, 1.0];
    let control_points: Vec<Vec<Point3D<f64>>> = circle
        .iter()
        .map(|&(x, y)| {
            profile
                .iter()
                .map(|&(radius, z)| Point3D::new(radius * x, radius * y, z))
                .collect()
        })
        .collect();
    let weight_grid = weights
        .iter()
        .map(|&wu| weights.iter().map(|&wv| wu * wv).collect())
        .collect();
    NurbsSurface3D::new(
        2,
        2,
        clamped_knot_vector(2, 3),
        clamped_knot_vector(2, 3),
        &control_points,
        Some(weight_grid),
    )
    .unwrap()
}

#[test]
fn test_normal_at_sphere_pole() {
    let sphere = sphere_octant();

    // 極以外では、単位球の法線は位置ベクトルと一致する
    for (u, v) in [(0.0, 0.0), (0.3, 0.4), (0.8, 0.9)] {
        let point = sphere.point_at_uv(u, v).unwrap();
        let normal = sphere.normal_at(u, v).unwrap();
        assert!(
            (normal.as_vector() - Vector3D::from_points(Point3D::origin(), point)).length()
                < TOLERANCE_F64
        );
    }

    // 縮退した +Z 側の極（v = 1）では、極限の法線として +Z の方向を返す
    for u in [0.0, 0.5, 1.0] {
        assert!(
            sphere
                .point_at_uv(u, 1.0)
                .unwrap()
                .distance_to(Point3D::new(0.0, 0.0, 1.0))
                < TOLERANCE_F64
        );
        let normal = sphere.normal_at(u, 1.0).unwrap();
        assert!(
            (normal.as_vector() - Vector3D::new(0.0, 0.0, 1.0)).length() < TOLERANCE_F64,
            "u = {u}"
        );
    }
}

#[test]
fn test_second_partial_derivatives() {
    // 有理曲面の 2 階の偏導関数を、1 階の偏導関数の中心差分と比べる
    let sphere = sphere_octant();
    let (u, v, h) = (0.3, 0.4, FINITE_DIFFERENCE_STEP_F64);
    let derivatives = sphere.partial_derivatives(u, v, 2);
    let first = |u, v| {
        let d = sphere.partial_derivatives(u, v, 1);
        (to_vector(d[1][0]), to_vector(d[0][1]))
    };
    let (u_ahead, v_ahead) = (first(u + h, v), first(u, v + h));
    let (u_behind, v_behind) = (first(u - h, v), first(u, v - h));
    let expected = [
        ((u_ahead.0 - u_behind.0) * (0.5 / h), derivatives[2][0]),
        ((v_ahead.0 - v_behind.0) * (0.5 / h), derivatives[1][1]),
        ((u_ahead.1 - u_behind.1) * (0.5 / h), derivatives[1][1]),
        ((v_ahead.1 - v_behind.1) * (0.5 / h), derivatives[0][2]),
    ];
    for (difference, derivative) in expected {
        assert!((difference - to_vector(derivative)).length() < FINITE_DIFFERENCE_TOLERANCE_F64);
    }
}

#[test]
fn test_normal_at_degenerate_edge() {
    // u = 0 の辺が 1 点に縮退した平面上の曲面（三角形）でも、法線は平面の法線
    let surface = NurbsSurface3D::new(
        1,
        1,
        clamped_knot_vector(1, 2),
        clamped_knot_vector(1, 2),
        &[
            vec![Point3D::new(0.0, 0.0, 0.0), Point3D::new(0.0, 0.0, 0.0)],
            vec![Point3D::new(1.0, 0.0, 0.0), Point3D::new(1.0, 1.0, 0.0)],
        ],
        None,
    )
    .unwrap();
    let normal = surface.normal_at(0.0, 0.5).unwrap();
    assert!((normal.as_vector() - Vector3D::new(0.0, 0.0, 1.0)).length() < TOLERANCE_F64);

    // v = 1 の辺（定義域の終了側）が 1 点に縮退した曲面でも、近づく側から求めた法線は平面の法線
    let surface = NurbsSurface3D::new(
        1,
        1,
        clamped_knot_vector(1, 2),
        clamped_knot_vector(1, 2),
        &[
            vec![Point3D::new(0.0, 0.0, 0.0), Point3D::new(0.5, 1.0, 0.0)],
            vec![Point3D::new(1.0, 0.0, 0.0), Point3D::new(0.5, 1.0, 0.0)],
        ],
        None,
    )
    .unwrap();
    for u in [0.0, 0.5, 1.0] {
        let normal = surface.normal_at(u, 1.0).unwrap();
        assert!(
            (normal.as_vector() - Vector3D::new(0.0, 0.0, 1.0)).length() < TOLERANCE_F64,
            "u = {u}"
        );
    }

    // 曲面全体が 1 点に縮退している場合は定まらない
    let p = Point3D::new(1.0, 2.0, 3.0);
    let point_surface = NurbsSurface3D::new(
        1,
        1,
        clamped_knot_vector(1, 2),
        clamped_knot_vector(1, 2),
        &[vec![p, p], vec![p, p]],
        None,
    )
    .unwrap();
    assert!(point_surface.normal_at(0.5, 0.5).is_none());
}

#[test]
fn test_evaluation_outside_domain() {
    let square = unit_square();
    assert!(square.point_at_uv(-0.1, 0.5).is_none());
    assert!(square.point_at_uv(0.5, 1.1).is_none());
    assert!(square.normal_at(f64::NAN, 0.5).is_none());
}

#[test]
fn test_invalid_creation() {
    let knots = clamped_knot_vector::<f64>(1, 2);
    let new = |points: &[Vec<Point3D<f64>>], weights| {
        NurbsSurface3D::new(1, 1, knots.clone(), knots.clone(), points, weights).unwrap_err()
    };
    let p = Point3D::new(0.0, 0.0, 0.0);

    assert_eq!(new(&[], None), NurbsError::EmptyControlGrid);
    assert_eq!(
        new(&[vec![p, p], vec![p]], None),
        NurbsError::ControlGridRowMismatch {
            row: 1,
            actual: 1,
            expected: 2,
        }
    );
    assert_eq!(
        new(
            &[vec![p, p], vec![p, p]],
            Some(vec![vec![1.0, 1.0], vec![1.0, -1.0]])
        ),
        NurbsError::NonPositiveWeight {
            index: 3,
            weight: -1.0,
        }
    );
    assert_eq!(
        new(&[vec![p, p]], None),
        NurbsError::InsufficientControlPoints {
            actual: 1,
            required: 2,
            degree: 1,
        }
    );
}

#[test]
fn test_bounded_aabb() {
    let bbox = quarter_cylinder().aabb().unwrap();
    assert_eq!(bbox.min(), Point3D::new(0.0, 0.0, 0.0));
    assert_eq!(bbox.max(), Point3D::new(1.0, 1.0, 2.0));
}

#[test]
fn test_surface_adaptive_params_plane() {
    let surface = unit_square();
    let settings = AdaptiveTessellationSettings::default_with_tolerance(0.01);
    let grid = surface.adaptive_params_surface(&settings);

    assert!(grid.u_params.len() > settings.min_segments as usize);
    assert!(grid.v_params.len() > settings.min_segments as usize);

    let ((u_min, u_max), (v_min, v_max)) = surface.parameter_domain();
    assert!((grid.u_params.first().unwrap() - u_min).abs() < TOLERANCE_F64);
    assert!((grid.u_params.last().unwrap() - u_max).abs() < TOLERANCE_F64);
    assert!((grid.v_params.first().unwrap() - v_min).abs() < TOLERANCE_F64);
    assert!((grid.v_params.last().unwrap() - v_max).abs() < TOLERANCE_F64);
}

#[test]
fn a_point_on_the_surface_is_found_from_a_nearby_start() {
    let surface = quarter_cylinder();
    let (u, v) = (0.37, 0.62);
    let point = surface.point_at_uv(u, v).unwrap();
    let found = surface
        .parameter_for_point_from(point, (0.5, 0.5), 1.0e-12)
        .unwrap();
    assert!(
        surface
            .point_at_uv(found.0, found.1)
            .unwrap()
            .distance_to(point)
            < 1.0e-10
    );
    assert!(
        (found.0 - u).abs() < 1.0e-8 && (found.1 - v).abs() < 1.0e-8,
        "{found:?}"
    );
}

#[test]
fn a_point_beyond_the_domain_is_found_on_the_border() {
    // 平面の外の点は、定義域の端の近い点になる
    let surface = unit_square();
    let found = surface
        .parameter_for_point_from(Point3D::new(1.5, 0.25, 0.3), (0.5, 0.5), 1.0e-12)
        .unwrap();
    assert!(
        (found.0 - 1.0).abs() < 1.0e-12 && (found.1 - 0.25).abs() < 1.0e-12,
        "{found:?}"
    );
    assert!(
        surface
            .parameter_for_point_from(Point3D::new(0.5, 0.5, 0.0), (f64::NAN, 0.5), 1.0e-12)
            .is_none()
    );
}

#[test]
fn a_point_near_a_degenerate_edge_is_found() {
    // 極（1 点に縮退した辺）の近くでも、0 でない偏導関数の向きに動いて点を見つける
    let surface = sphere_octant();
    let ((u_start, u_end), (v_start, v_end)) = surface.parameter_domain();
    let point = surface
        .point_at_uv(
            u_start + (u_end - u_start) * 0.4,
            v_start + (v_end - v_start) * 0.97,
        )
        .unwrap();
    for start in [(u_start, v_end), (u_end, v_end), (u_start, v_start)] {
        let found = surface
            .parameter_for_point_from(point, start, 1.0e-12)
            .unwrap();
        let distance = surface
            .point_at_uv(found.0, found.1)
            .unwrap()
            .distance_to(point);
        assert!(distance < 1.0e-9, "from {start:?}: {distance}");
    }
}

/// xy の閉じた 3 次の B-spline `profile`（両端の制御点が重なる）を、z の方向に 0〜1 押し出した曲面（u: 断面、
/// v: 高さ）
fn extruded_profile(profile: &[(f64, f64)]) -> NurbsSurface3D<f64> {
    let control_points: Vec<Vec<Point3D<f64>>> = profile
        .iter()
        .map(|&(x, y)| vec![Point3D::new(x, y, 0.0), Point3D::new(x, y, 1.0)])
        .collect();
    NurbsSurface3D::new(
        3,
        1,
        clamped_knot_vector(3, profile.len()),
        clamped_knot_vector(1, 2),
        &control_points,
        None,
    )
    .unwrap()
}

/// 継ぎ目の法線の角の許容誤差（読み込みが使う標準の角度。共有の角度の定数より緩い）
const SEAM_ANGLE: f64 = 1.0e-4;

/// cos が f64 で 1 に丸まるほど小さい、継ぎ目の法線の角の許容誤差（cos の丸めは 1e-8 ほどから）
const TINY_SEAM_ANGLE: f64 = 1.0e-10;

/// 点の (u, v) を詰めるときの許容誤差と、詰めた (u, v) を確かめる許容誤差
const PARAMETER_SEARCH_TOLERANCE: f64 = 1.0e-12;
const PARAMETER_CHECK_TOLERANCE: f64 = 1.0e-9;

/// 両端の接線が同じ向き（+y）の、折れずに閉じた断面
const SMOOTH_PROFILE: [(f64, f64); 6] = [
    (1.0, 0.0),
    (1.0, 1.0),
    (-1.0, 1.0),
    (-1.0, -1.0),
    (1.0, -1.0),
    (1.0, 0.0),
];

#[test]
fn a_surface_closed_without_a_crease_is_detected() {
    let tolerance = TOLERANCE_F64;
    let angle = Angle::from_radians(SEAM_ANGLE);
    assert_eq!(
        extruded_profile(&SMOOTH_PROFILE).closed_without_crease(tolerance, angle),
        (true, false)
    );
    // 角度の許容誤差がごく小さくても（cos が 1 に丸まる大きさ）、滑らかな継ぎ目は閉じている
    assert_eq!(
        extruded_profile(&SMOOTH_PROFILE)
            .closed_without_crease(tolerance, Angle::from_radians(TINY_SEAM_ANGLE)),
        (true, false)
    );
    // 終わりの接線が (1, 1) の向きで、始まりの +y と違う（継ぎ目で折れる）
    let mut creased = SMOOTH_PROFILE;
    creased[4] = (0.0, -1.0);
    assert_eq!(
        extruded_profile(&creased).closed_without_crease(tolerance, angle),
        (false, false)
    );
    // 両端が重ならない
    let mut open = SMOOTH_PROFILE;
    open[5] = (1.0, -0.5);
    assert_eq!(
        extruded_profile(&open).closed_without_crease(tolerance, angle),
        (false, false)
    );
    // 上の辺が 1 点に縮んだ曲面（端の 2 つの制御点が重なる列がある）は、閉じていないとする
    let control_points: Vec<Vec<Point3D<f64>>> = SMOOTH_PROFILE
        .iter()
        .map(|&(x, y)| vec![Point3D::new(x, y, 0.0), Point3D::new(0.0, 0.0, 1.0)])
        .collect();
    let cone = NurbsSurface3D::new(
        3,
        1,
        clamped_knot_vector(3, SMOOTH_PROFILE.len()),
        clamped_knot_vector(1, 2),
        &control_points,
        None,
    )
    .unwrap();
    assert_eq!(cone.closed_without_crease(tolerance, angle), (false, false));
    // u の制御点が 1 列だけ（0 次）の曲面は、u の向きに閉じない（両端の線が同じ 1 本の線）
    let line = NurbsSurface3D::new(
        0,
        1,
        vec![0.0, 1.0],
        clamped_knot_vector(1, 2),
        &[vec![
            Point3D::new(0.0, 0.0, 0.0),
            Point3D::new(0.0, 0.0, 1.0),
        ]],
        None,
    )
    .unwrap();
    assert!(!line.closed_without_crease(tolerance, angle).0);
}

/// 5 次の多項式 1024 v (v - 1/4) (v - 1/2) (v - 3/4) (v - 1) の、ベジエの係数（v の 4 等分の点で 0）
const CREASE_BETWEEN_QUARTERS: [f64; 6] =
    [0.0, 96.0 / 5.0, -208.0 / 5.0, 208.0 / 5.0, -96.0 / 5.0, 0.0];

#[test]
fn a_crease_between_the_compared_points_is_found() {
    // u の断面の 4 つめの制御点の y を、v の 4 等分の点で 0 になる 5 次の多項式で動かす。継ぎ目の法線は、
    // v の 4 等分の点ではそろい、その間（v = 1/8 など）では 70° ほど折れる
    let control_points: Vec<Vec<Point3D<f64>>> =
        [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, 0.0)]
            .iter()
            .enumerate()
            .map(|(index, &(x, y))| {
                // v の制御点は、z = 0 から 1 まで等間隔（5 次の 6 つ）
                CREASE_BETWEEN_QUARTERS
                    .iter()
                    .zip(0_u32..)
                    .map(|(&crease, j)| {
                        let offset = if index == 3 { crease } else { 0.0 };
                        Point3D::new(x, y + offset, f64::from(j) / 5.0)
                    })
                    .collect()
            })
            .collect();
    let surface = NurbsSurface3D::new(
        3,
        5,
        clamped_knot_vector(3, 5),
        clamped_knot_vector(5, CREASE_BETWEEN_QUARTERS.len()),
        &control_points,
        None,
    )
    .unwrap();
    let angle = Angle::from_radians(SEAM_ANGLE);
    assert_eq!(
        surface.closed_without_crease(TOLERANCE_F64, angle),
        (false, false)
    );
}

#[test]
fn a_smooth_seam_of_a_tiny_surface_is_detected() {
    // 偏導関数の長さが距離の許容誤差の既定の値（1e-6）より短い、ごく小さい曲面でも、法線を大きさによらずに
    // 比べる
    const SCALE: f64 = 1.0e-7;
    let tiny: Vec<(f64, f64)> = SMOOTH_PROFILE
        .iter()
        .map(|&(x, y)| (x * SCALE, y * SCALE))
        .collect();
    let control_points: Vec<Vec<Point3D<f64>>> = tiny
        .iter()
        .map(|&(x, y)| vec![Point3D::new(x, y, 0.0), Point3D::new(x, y, SCALE)])
        .collect();
    let surface = NurbsSurface3D::new(
        3,
        1,
        clamped_knot_vector(3, tiny.len()),
        clamped_knot_vector(1, 2),
        &control_points,
        None,
    )
    .unwrap();
    let angle = Angle::from_radians(SEAM_ANGLE);
    assert_eq!(
        surface.closed_without_crease(TOLERANCE_F64, angle),
        (true, false)
    );
}

#[test]
fn a_crease_of_a_tiny_f32_surface_is_found() {
    // 大きさ 1e-7 の f32 の曲面では、法線を長さ 1 にせずに角を求めると、外積の長さの 2 乗が 0 に丸まり、
    // 折れを見落とす
    const SCALE: f32 = 1.0e-7;
    // 制御点の大きさ（1e-7）より十分小さい、距離の許容誤差
    const DISTANCE: f32 = 1.0e-9;
    // 読み込みが使う標準の角度（SEAM_ANGLE と同じ値）
    const ANGLE: f32 = 1.0e-4;
    // 始まりの接線は +x、終わりの接線は (1, 1) の向き（継ぎ目で 45° 折れる）
    let control_points: Vec<Vec<Point3D<f32>>> =
        [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (-1.0, -1.0), (0.0, 0.0)]
            .iter()
            .map(|&(x, y): &(f32, f32)| {
                vec![
                    Point3D::new(x * SCALE, y * SCALE, 0.0),
                    Point3D::new(x * SCALE, y * SCALE, SCALE),
                ]
            })
            .collect();
    let surface = NurbsSurface3D::new(
        3,
        1,
        clamped_knot_vector(3, 5),
        clamped_knot_vector(1, 2),
        &control_points,
        None,
    )
    .unwrap();
    assert_eq!(
        surface.closed_without_crease(DISTANCE, Angle::from_radians(ANGLE)),
        (false, false)
    );
}

#[test]
fn a_smooth_seam_of_an_f32_surface_with_extreme_domains_is_detected() {
    // u の定義域が 1e25、v が 1e-10 の幅の f32 の曲面では、u の偏導関数の成分が 1e-24 ほどで、成分の
    // 2 乗が 0 に丸まる。最も大きい成分で割ってから長さを求め、0 でない偏導関数として扱う
    const U_WIDTH: f32 = 1.0e25;
    const V_WIDTH: f32 = 1.0e-10;
    // 制御点の大きさ（1）より十分小さい、距離の許容誤差
    const DISTANCE: f32 = 1.0e-4;
    // 読み込みが使う標準の角度（SEAM_ANGLE と同じ値）
    const ANGLE: f32 = 1.0e-4;
    // SMOOTH_PROFILE と同じ断面
    let profile: [(f32, f32); 6] = [
        (1.0, 0.0),
        (1.0, 1.0),
        (-1.0, 1.0),
        (-1.0, -1.0),
        (1.0, -1.0),
        (1.0, 0.0),
    ];
    let control_points: Vec<Vec<Point3D<f32>>> = profile
        .iter()
        .map(|&(x, y)| vec![Point3D::new(x, y, 0.0), Point3D::new(x, y, 1.0)])
        .collect();
    let surface = NurbsSurface3D::new(
        3,
        1,
        uniform_knot_vector(3, profile.len(), 0.0, U_WIDTH),
        uniform_knot_vector(1, 2, 0.0, V_WIDTH),
        &control_points,
        None,
    )
    .unwrap();
    assert_eq!(
        surface.closed_without_crease(DISTANCE, Angle::from_radians(ANGLE)),
        (true, false)
    );
}

#[test]
fn a_periodic_surface_wraps_its_parameter_into_the_domain() {
    let plain = extruded_profile(&SMOOTH_PROFILE);
    assert_eq!(plain.periods(), (None, None));
    assert_eq!(plain.point_at_uv(-0.25, 0.5), None);

    let periodic = plain.clone().with_periods(true, false);
    assert_eq!(periodic.periods(), (Some(1.0), None));
    for u in [-0.25, 1.75, 3.0] {
        let wrapped = u - f64::floor(u);
        let point = periodic.point_at_uv(u, 0.5).unwrap();
        assert!(point.distance_to(plain.point_at_uv(wrapped, 0.5).unwrap()) < TOLERANCE_F64);
        let normal = periodic.normal_at(u, 0.5).unwrap();
        let expected = plain.normal_at(wrapped, 0.5).unwrap();
        assert!((normal.as_vector() - expected.as_vector()).length() < TOLERANCE_F64);
    }
    // 周期のない向き（v）は、今までどおり定義域の外を評価しない
    assert_eq!(periodic.point_at_uv(0.5, 1.5), None);
}

#[test]
fn a_point_past_the_seam_is_found_without_wrapping_the_parameter() {
    let periodic = extruded_profile(&SMOOTH_PROFILE).with_periods(true, false);
    let target = periodic.point_at_uv(0.05, 0.5).unwrap();
    // 継ぎ目の手前から詰めると、u は定義域の端で止まらず、継ぎ目の先のつながった値になる
    let (u, v) = periodic
        .parameter_for_point_from(target, (0.95, 0.5), PARAMETER_SEARCH_TOLERANCE)
        .unwrap();
    assert!((u - 1.05).abs() < PARAMETER_CHECK_TOLERANCE, "u {u}");
    assert!((v - 0.5).abs() < PARAMETER_CHECK_TOLERANCE);

    let plain = extruded_profile(&SMOOTH_PROFILE);
    let (u, _) = plain
        .parameter_for_point_from(target, (0.95, 0.5), PARAMETER_SEARCH_TOLERANCE)
        .unwrap();
    assert_eq!(u, 1.0);
}

/// 3×3 の制御点（`rows[u][v]`）の、2 次・2 次の曲面
fn three_by_three(rows: [[Point3D<f64>; 3]; 3]) -> NurbsSurface3D<f64> {
    let control_points: Vec<Vec<Point3D<f64>>> = rows.iter().map(|row| row.to_vec()).collect();
    NurbsSurface3D::new(
        2,
        2,
        clamped_knot_vector(2, 3),
        clamped_knot_vector(2, 3),
        &control_points,
        None,
    )
    .unwrap()
}

/// 1 点に縮退する辺の判定に渡す距離の許容誤差
const COLLAPSE_TOLERANCE: f64 = 1.0e-6;

/// 重みに掛ける、とても小さい数（重みどうしを掛けると、f64 で 0 になる大きさ）
const TINY_WEIGHT_SCALE: f64 = 1.0e-200;

/// とても大きい重み（`TINY_WEIGHT_SCALE` で割ると、f64 で無限大になる大きさ）
const LARGE_WEIGHT: f64 = 1.0e110;

#[test]
fn collapsed_sides_are_found_from_the_control_points() {
    let apex = Point3D::new(0.0, 0.0, 1.0);
    let bottom = Point3D::new(0.0, 0.0, -1.0);
    let ring = |v: u8| {
        let angle = std::f64::consts::FRAC_PI_2 * f64::from(v);
        Point3D::new(angle.cos(), angle.sin(), 0.0)
    };
    let middle = [ring(0), ring(1), ring(2)];
    // u の初めの辺だけが 1 点に縮退する（円錐のような曲面）
    let cone = three_by_three([
        [apex; 3],
        middle,
        [ring(0), ring(1), ring(2)].map(|p| p + Vector3D::new(0.0, 0.0, -1.0)),
    ]);
    assert_eq!(
        cone.collapsed_sides(COLLAPSE_TOLERANCE),
        vec![(SurfaceSide::UStart, apex)]
    );
    assert!(!cone.collapses_to_curve(COLLAPSE_TOLERANCE));
    // 向かい合う 2 辺が 1 点に縮退する（球のような曲面）
    let lemon = three_by_three([[apex; 3], middle, [bottom; 3]]);
    assert_eq!(
        lemon.collapsed_sides(COLLAPSE_TOLERANCE),
        vec![(SurfaceSide::UStart, apex), (SurfaceSide::UEnd, bottom)]
    );
    // 隣り合う 2 辺は、共通の角の点に縮退する（三角形の曲面）
    let corner = Point3D::new(0.0, 0.0, 0.0);
    let triangle = three_by_three([
        [corner; 3],
        [
            corner,
            Point3D::new(1.0, 0.5, 0.0),
            Point3D::new(1.0, 1.0, 0.0),
        ],
        [
            corner,
            Point3D::new(2.0, 1.0, 0.0),
            Point3D::new(2.0, 2.0, 0.0),
        ],
    ]);
    assert_eq!(
        triangle.collapsed_sides(COLLAPSE_TOLERANCE),
        vec![(SurfaceSide::UStart, corner), (SurfaceSide::VStart, corner)]
    );
    // 辺の両端の制御点が重なっても、中の制御点が離れていれば、辺は 1 点に縮退しない（点と点の間で外へ出る）
    let bulge = three_by_three([
        [apex, Point3D::new(0.0, 0.5, 1.0), apex],
        middle,
        [bottom; 3],
    ]);
    assert_eq!(
        bulge.collapsed_sides(COLLAPSE_TOLERANCE),
        vec![(SurfaceSide::UEnd, bottom)]
    );
}

#[test]
fn a_surface_whose_lines_all_collapse_is_a_curve() {
    // u を決めた制御点の列が、どれも 1 点に集まる（曲面は、u の向きの曲線になる）
    let point = |x: f64| [Point3D::new(x, 0.0, 0.0); 3];
    let curve = three_by_three([point(0.0), point(1.0), point(2.0)]);
    assert!(curve.collapses_to_curve(COLLAPSE_TOLERANCE));
    // 向かい合う 2 辺だけが 1 点に縮退する曲面は、曲線ではない
    let apex = Point3D::new(0.0, 0.0, 1.0);
    let bottom = Point3D::new(0.0, 0.0, -1.0);
    let lemon = three_by_three([
        [apex; 3],
        [
            Point3D::new(1.0, 0.0, 0.0),
            Point3D::new(1.0, 1.0, 0.0),
            Point3D::new(0.0, 1.0, 0.0),
        ],
        [bottom; 3],
    ]);
    assert!(!lemon.collapses_to_curve(COLLAPSE_TOLERANCE));
}

#[test]
fn a_rational_surface_is_a_curve_only_when_its_weights_are_a_product() {
    // 制御点は、u を決めた列ごとに 1 点に集まる（重みがすべて 1 なら、曲面は曲線になる）
    let rows = [
        [Point3D::new(0.0, 0.0, 0.0); 3],
        [Point3D::new(1.0, 0.0, 0.0); 3],
        [Point3D::new(0.0, 1.0, 0.0); 3],
    ];
    let control_points: Vec<Vec<Point3D<f64>>> = rows.iter().map(|row| row.to_vec()).collect();
    let with_weights = |weights: [[f64; 3]; 3]| {
        NurbsSurface3D::new(
            2,
            2,
            clamped_knot_vector(2, 3),
            clamped_knot_vector(2, 3),
            &control_points,
            Some(weights.iter().map(|row| row.to_vec()).collect()),
        )
        .unwrap()
    };
    // 重みが積なら、u を決めた線は、どれも 1 点に縮退する
    let product = with_weights([[1.0, 2.0, 0.5], [3.0, 6.0, 1.5], [1.0, 2.0, 0.5]]);
    assert!(product.collapses_to_curve(COLLAPSE_TOLERANCE));
    // 重みが積でなければ、列ごとの点を v で変わる割合で混ぜるので、面積がある
    let mixed = with_weights([[1.0, 1.0, 1.0], [1.0, 2.0, 3.0], [1.0, 1.0, 1.0]]);
    assert!(!mixed.collapses_to_curve(COLLAPSE_TOLERANCE));
    // 重みをすべて同じ数倍しても曲面は変わらないので、とても小さい重みでも、曲線としない
    let tiny = with_weights(
        [[1.0, 1.0, 1.0], [1.0, 2.0, 3.0], [1.0, 1.0, 1.0]]
            .map(|row| row.map(|w| w * TINY_WEIGHT_SCALE)),
    );
    assert!(!tiny.collapses_to_curve(COLLAPSE_TOLERANCE));
    // 重みの大きさが離れて、重みどうしの比が f64 で無限大になっても、積でなければ曲線としない
    let (small, large) = (TINY_WEIGHT_SCALE, LARGE_WEIGHT);
    let far_apart = with_weights([[1.0; 3], [small, large, small], [1.0; 3]]);
    assert!(!far_apart.collapses_to_curve(COLLAPSE_TOLERANCE));
    // 大きさが離れていても、積の重みなら曲線とする
    let far_product = with_weights([
        [1.0, large, 1.0],
        [small, small * large, small],
        [1.0, large, 1.0],
    ]);
    assert!(far_product.collapses_to_curve(COLLAPSE_TOLERANCE));
    let (u, v) = (0.25, 0.5);
    let along_v = mixed
        .point_at_uv(u, 0.0)
        .unwrap()
        .distance_to(mixed.point_at_uv(u, v).unwrap());
    assert!(along_v > COLLAPSE_TOLERANCE);
}

/// 3×3 の制御点（`rows[u]` の 3 点は同じ点）と重みの、2 次・2 次の曲面
fn collapsed_rows_with_weights(
    rows: [Point3D<f64>; 3],
    weights: [[f64; 3]; 3],
) -> NurbsSurface3D<f64> {
    weighted_three_by_three(rows.map(|point| [point; 3]), weights)
}

/// 3×3 の制御点（`rows[u][v]`）と重みの、2 次・2 次の曲面
fn weighted_three_by_three(
    rows: [[Point3D<f64>; 3]; 3],
    weights: [[f64; 3]; 3],
) -> NurbsSurface3D<f64> {
    let control_points: Vec<Vec<Point3D<f64>>> = rows.iter().map(|row| row.to_vec()).collect();
    NurbsSurface3D::new(
        2,
        2,
        clamped_knot_vector(2, 3),
        clamped_knot_vector(2, 3),
        &control_points,
        Some(weights.iter().map(|row| row.to_vec()).collect()),
    )
    .unwrap()
}

/// 遠く離れた制御点の座標（重みの積からのわずかなずれでも、線の上の点が大きく動く大きさ）
const FAR_COORDINATE: f64 = 1.0e8;

/// 重みの積からの、わずかなずれ（`FAR_COORDINATE` の離れ方では、線の上の点が距離の許容誤差より大きく動く）
const SLIGHT_WEIGHT_OFFSET: f64 = 2.0e-12;

/// 重みに掛ける 2 の負のべきの指数（対数が大きな値になり、そのまま対数を取ると差の丸めが大きくなる大きさ）
const EXTREME_SCALE_EXPONENT: i32 = 800;

#[test]
fn a_curve_is_judged_from_how_far_the_lines_move() {
    let mixed = [[1.0, 1.0, 1.0], [1.0, 2.0, 3.0], [1.0, 1.0, 1.0]];
    // 制御点が 1 本の直線の上にあれば、重みによらず曲線とする
    let on_a_line = collapsed_rows_with_weights(
        [
            Point3D::new(0.0, 0.0, 0.0),
            Point3D::new(1.0, 0.0, 0.0),
            Point3D::new(2.0, 0.0, 0.0),
        ],
        mixed,
    );
    assert!(on_a_line.collapses_to_curve(COLLAPSE_TOLERANCE));
    // 制御点がすべて同じ点でも、重みによらず曲線とする
    let one_point = collapsed_rows_with_weights([Point3D::new(0.0, 0.0, 0.0); 3], mixed);
    assert!(one_point.collapses_to_curve(COLLAPSE_TOLERANCE));
    // 重みの積からのずれがわずかでも、列ごとの点が遠く離れていれば、線の上の点は大きく動くので、曲線としない。
    // 重みをすべて同じ数倍しても、同じ
    let far = [
        Point3D::new(0.0, 0.0, 0.0),
        Point3D::new(FAR_COORDINATE, 0.0, 0.0),
        Point3D::new(0.0, FAR_COORDINATE, 0.0),
    ];
    let slight = [
        [1.0, 1.0, 1.0],
        [1.0, 1.0 + SLIGHT_WEIGHT_OFFSET, 1.0],
        [1.0, 1.0, 1.0],
    ];
    assert!(!collapsed_rows_with_weights(far, slight).collapses_to_curve(COLLAPSE_TOLERANCE));
    let scaled = slight.map(|row| row.map(|w| w * TINY_WEIGHT_SCALE));
    assert!(!collapsed_rows_with_weights(far, scaled).collapses_to_curve(COLLAPSE_TOLERANCE));
    // 重みが積なら、重みをすべてとても小さい数倍しても、曲線とする
    let product = [[1.0, 2.0, 1.0], [2.0, 4.0, 2.0], [1.0, 2.0, 1.0]];
    assert!(collapsed_rows_with_weights(far, product).collapses_to_curve(COLLAPSE_TOLERANCE));
    let tiny_scale = 0.5_f64.powi(EXTREME_SCALE_EXPONENT);
    let tiny_product = product.map(|row| row.map(|w| w * tiny_scale));
    assert!(collapsed_rows_with_weights(far, tiny_product).collapses_to_curve(COLLAPSE_TOLERANCE));
}

/// 列の中の制御点の、列の初めの制御点からの離れ方の、距離の許容誤差に対する割合（許容誤差の中に収まる大きさ）
const NEAR_TOLERANCE_RATIO: f64 = 0.999;

/// 重みの積からの小さいずれ（列ごとの点を混ぜて動く幅だけなら、距離の許容誤差の中に収まる大きさ）
const SMALL_WEIGHT_OFFSET: f64 = 1.0e-7;

/// 制御点どうしの距離が f64 で無限大になる座標
const OVERFLOWING_COORDINATE: f64 = 1.0e155;

#[test]
fn a_curve_is_judged_from_both_the_rows_and_the_mixing() {
    let deviation =
        Vector3D::new(2.0, -1.0, 0.0).normalize() * (NEAR_TOLERANCE_RATIO * COLLAPSE_TOLERANCE);
    let row = |point: Point3D<f64>| [point, point - deviation, point + deviation];
    let rows = [
        row(Point3D::new(0.0, 0.0, 0.0)),
        row(Point3D::new(1.0, 0.0, 0.0)),
        row(Point3D::new(0.0, 1.0, 0.0)),
    ];
    // 列の中の離れ方だけなら、許容誤差の中に収まる
    assert!(weighted_three_by_three(rows, [[1.0; 3]; 3]).collapses_to_curve(COLLAPSE_TOLERANCE));
    // 列の中の離れ方と、列ごとの点を混ぜて動く幅を合わせると、許容誤差を超えるので、曲線としない
    let offset = [
        [1.0; 3],
        [1.0, 1.0 - SMALL_WEIGHT_OFFSET, 1.0 + SMALL_WEIGHT_OFFSET],
        [1.0; 3],
    ];
    assert!(!weighted_three_by_three(rows, offset).collapses_to_curve(COLLAPSE_TOLERANCE));
    // 列の中の離れ方がなければ、混ぜて動く幅だけで、許容誤差の中に収まる
    let collapsed = rows.map(|row| [row[0]; 3]);
    assert!(weighted_three_by_three(collapsed, offset).collapses_to_curve(COLLAPSE_TOLERANCE));
}

#[test]
fn a_surface_too_far_to_measure_is_not_a_curve() {
    let point = |x: f64, y: f64, z: f64| {
        Point3D::new(
            x * OVERFLOWING_COORDINATE,
            y * OVERFLOWING_COORDINATE,
            z * OVERFLOWING_COORDINATE,
        )
    };
    // 制御点どうしの距離が無限大でも、面積のある曲面を、直線の近くとしない
    let surface = three_by_three([
        [
            point(0.0, 0.0, 0.0),
            point(1.0, 0.0, 0.0),
            point(2.0, 0.0, 0.0),
        ],
        [
            point(0.0, 1.0, 0.0),
            point(1.0, 1.0, 1.0),
            point(2.0, 1.0, 0.0),
        ],
        [
            point(0.0, 2.0, 0.0),
            point(1.0, 2.0, 0.0),
            point(2.0, 2.0, 0.0),
        ],
    ]);
    assert!(!surface.collapses_to_curve(COLLAPSE_TOLERANCE));
}
