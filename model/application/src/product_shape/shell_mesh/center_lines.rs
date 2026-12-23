//! 面の範囲の中央を通る u・v の面上線を、曲面の上の点に分ける（設計: TRIMMED_FACE_TESSELLATION_DESIGN.md 13 章）
//!
//! 三角形分割の前の段と同じく、稜線を点に分けて面ごとに切れ目を入れた範囲を作り、範囲の (u, v) の外接する長方形の
//! 中央を通る u が一定の線と v が一定の線を、範囲の中の区間に切る。区間は、曲面の刻み（許容弦誤差と角度の上限で
//! 決まるパラメータの幅）で分け、弦の中点の曲面からの離れが許容弦誤差を超える所を半分に分けていく。三角形は作ら
//! ない。

use geo_algorithms::{
    Angle, CenterLines, FaceTriangulationError, FaceTriangulationSettings, Point3D,
    TriangulationSurface,
};
use geo_topology::{Brep, FaceIndex};

use super::{
    EdgePoints, FaceSurface, MAX_CHORD_ANGLE_DEGREES, MAX_FACE_POINTS, MAX_REFINEMENT_PASSES,
    Points, ShellFaceError, prepare_face,
};

/// 面上線の 1 つの区間を、曲面の刻みで分ける数の上限
const MAX_SPAN_SEGMENTS: usize = 1_000;
/// 面上線の弦を、半分に分けていく回数の上限
const MAX_HALVINGS: usize = 8;

/// B-rep `brep` の面ごと（面の順）の、範囲の中央を通る u・v の面上線（区間ごとの点の並び。許容弦誤差
/// `chord_tolerance`）
pub(in crate::product_shape) fn brep_center_lines(
    brep: &Brep<f64>,
    chord_tolerance: f64,
) -> Vec<Result<Vec<Vec<Point3D<f64>>>, ShellFaceError>> {
    let settings = FaceTriangulationSettings {
        chord_tolerance,
        max_angle: Angle::from_degrees(MAX_CHORD_ANGLE_DEGREES),
        max_points: MAX_FACE_POINTS,
        max_passes: MAX_REFINEMENT_PASSES,
    };
    let faces: Vec<FaceIndex> = brep.face_indices().collect();
    let mut points = Points::default();
    let mut edges = EdgePoints::default();
    for &face in &faces {
        for &loop_index in brep.face(face).loops() {
            for edge_use in brep.face_loop(loop_index).uses() {
                if !edges.edges.contains_key(&edge_use.edge) {
                    edges.discretize(brep, edge_use.edge, &settings, 1.0, &mut points);
                }
            }
        }
    }
    faces
        .iter()
        .map(|&face| {
            let prepared = prepare_face(brep, face, &edges, &mut points, &settings)?;
            // 面積のないループだけの面には、範囲がない
            let Some(lines) = prepared
                .region
                .as_ref()
                .and_then(geo_algorithms::FaceRegion::center_lines)
            else {
                return Ok(Vec::new());
            };
            center_line_points(&prepared.surface, &lines, &settings)
        })
        .collect()
}

/// 面上線 `lines` の区間を、曲面 `surface` の上の点の並びにする
fn center_line_points(
    surface: &FaceSurface<'_>,
    lines: &CenterLines,
    settings: &FaceTriangulationSettings,
) -> Result<Vec<Vec<Point3D<f64>>>, ShellFaceError> {
    let (u_step, v_step) = surface.steps(settings.chord_tolerance, settings.max_angle);
    let u_line = lines.v_spans.iter().map(|&span| {
        line_points(span, v_step, settings.chord_tolerance, |v| {
            surface.point_at(lines.u, v)
        })
    });
    let v_line = lines.u_spans.iter().map(|&span| {
        line_points(span, u_step, settings.chord_tolerance, |u| {
            surface.point_at(u, lines.v)
        })
    });
    u_line
        .chain(v_line)
        .collect::<Option<Vec<_>>>()
        .ok_or(ShellFaceError::Triangulation(
            FaceTriangulationError::Evaluation,
        ))
}

/// 区間 `span` の面上線（パラメータから曲面の点を返す `point_at`）を、刻み `step`（`None` なら、その向きに
/// まっすぐ）で分け、弦の中点の離れが許容弦誤差 `chord_tolerance` を超える所を半分に分けた点の並び（評価できない
/// 点があれば `None`）
fn line_points(
    (start, end): (f64, f64),
    step: Option<f64>,
    chord_tolerance: f64,
    point_at: impl Fn(f64) -> Option<Point3D<f64>>,
) -> Option<Vec<Point3D<f64>>> {
    let segments = step
        .filter(|step| step.is_finite() && *step > 0.0)
        .map_or(1, |step| ((end - start) / step).ceil() as usize)
        .clamp(1, MAX_SPAN_SEGMENTS);
    // 終点は `end` そのものにする（丸めで曲面の定義域の外へ出ないように）
    let parameter = |index: usize| {
        if index == segments {
            end
        } else {
            start + (end - start) * index as f64 / segments as f64
        }
    };
    let mut points = vec![point_at(start)?];
    for index in 0..segments {
        let (from, to) = (parameter(index), parameter(index + 1));
        let to_point = point_at(to)?;
        halve(
            (from, *points.last()?),
            (to, to_point),
            chord_tolerance,
            MAX_HALVINGS,
            &point_at,
            &mut points,
        )?;
    }
    Some(points)
}

/// 弦（`from` から `to` へのパラメータと点）の中点の曲面からの離れが許容弦誤差 `chord_tolerance` を超えれば
/// 半分に分け（残りの回数 `halvings` まで）、`to` までの点を `points` に足す（`from` の点は足さない）
fn halve(
    from: (f64, Point3D<f64>),
    to: (f64, Point3D<f64>),
    chord_tolerance: f64,
    halvings: usize,
    point_at: &impl Fn(f64) -> Option<Point3D<f64>>,
    points: &mut Vec<Point3D<f64>>,
) -> Option<()> {
    if halvings > 0 {
        let middle = (from.0 + to.0) / 2.0;
        let middle_point = point_at(middle)?;
        let chord_middle = from.1.midpoint(to.1);
        if middle_point.distance_to(chord_middle) > chord_tolerance {
            halve(
                from,
                (middle, middle_point),
                chord_tolerance,
                halvings - 1,
                point_at,
                points,
            )?;
            halve(
                (middle, middle_point),
                to,
                chord_tolerance,
                halvings - 1,
                point_at,
                points,
            )?;
            return Some(());
        }
    }
    points.push(to.1);
    Some(())
}
