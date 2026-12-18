//! 正確な形にならない組と、NURBS 曲面・押し出しの面の上の、パラメータ曲線の当てはめ
//!
//! 母曲線の区間を小区間に分け、小区間ごとに、両端と 1/3・2/3 の 4 点を曲面に写した (u, v) を通る 3 次の
//! Bezier にする。写した点と、小区間の中の 3 点（4 点を通す 3 次の補間の誤差の主な項が大きくなる、
//! 1/2 と 1/2 ± √5/6）で、曲面の上で評価した点と母曲線の点のずれを測り、中の 3 点のずれが `tolerance` を超える
//! 小区間を 2 つに分ける。ただし、母曲線が曲面から離れていて、写した点のずれ（曲面からの離れ）が `tolerance` を
//! 超える小区間は、中の 3 点のずれが、写した点のずれに `tolerance` を足した値を超えるときだけ分ける（分けても、
//! 曲面からの離れより小さくならないため）。小区間を、
//! つなぎ目で C0 の、有理でない 3 次の NURBS 曲線にまとめる（設計: BREP_AND_STEP_IMPORT_DESIGN.md 5.5）。

#[cfg(test)]
mod tests;

use super::{ParameterCurve, SAMPLE_SEGMENTS, sample, unwrap};
use crate::{Point2D, TopoNurbsCurve2D, TopoNurbsSurface3D};
use geo_contracts::{
    NurbsCurve2DConstructor, NurbsCurve3DProperties, NurbsSurface3DEvaluation,
    NurbsSurface3DProperties, Scalar,
};
use geo_shapes::{CurveRef, SurfaceRef};

/// 小区間を 2 つに分ける深さの上限（初めの小区間 1 つが、最大で 2 の この数 乗の小区間に分かれる）
const MAX_SPLIT_DEPTH: usize = 10;
/// NURBS 曲面・押し出しの面の上の初めの点を探す格子の、1 方向の分け方の上限（押し出しの面の元の曲線が円・
/// 楕円なら、この数で分ける）
const MAX_GRID_SEGMENTS: usize = 32;
/// NURBS 曲面・押し出しの面の上の初めの点を探す格子の、制御点 1 つあたりの分け方
const GRID_SEGMENTS_PER_CONTROL_POINT: usize = 2;
/// 当てはめる曲線の次数
const DEGREE: usize = 3;

/// 曲面 `surface` の上に当てはめた、母曲線 `curve` の区間 `range` のパラメータ曲線と、ずれの最大
///
/// ずれは、小区間ごとに測った点での、曲面の上で評価した点と母曲線の点の距離の最大（測った点の間では、
/// わずかに超えることがある）。分ける深さの上限まで分けても `tolerance` に収まらない小区間は、そのまま使う
/// （ずれは `tolerance` を超える）。曲面の点を求められない、またはずれが有限の値でなければ `None`。
///
/// NURBS 曲面に 1 点につぶれた辺があり、ずれが `tolerance` を超えるときは、つぶれた辺の上の点の扱いを変えて
/// 当てはめ直し、ずれの小さい方にする（つぶれた辺の上の点の (u, v) は、辺に沿う向きの値が決まらないため）。
pub(super) fn fit<T: Scalar>(
    surface: &SurfaceRef<T>,
    curve: &CurveRef<T>,
    range: (T, T),
    tolerance: T,
) -> Option<(ParameterCurve<T>, T)> {
    let mut mapper = Mapper {
        surface,
        curve,
        tolerance,
        collapsed: Vec::new(),
    };
    let fitted = fit_with(&mapper, range);
    if fitted
        .as_ref()
        .is_some_and(|(_, deviation)| *deviation <= tolerance)
    {
        return fitted;
    }
    let SurfaceRef::Nurbs(nurbs) = surface else {
        return fitted;
    };
    mapper.collapsed = collapsed_sides(nurbs);
    if mapper.collapsed.is_empty() {
        return fitted;
    }
    match (fitted, fit_with(&mapper, range)) {
        (Some(fitted), Some(refitted)) if refitted.1 < fitted.1 => Some(refitted),
        (Some(fitted), _) => Some(fitted),
        (None, refitted) => refitted,
    }
}

/// `mapper` で点を曲面に写して当てはめた、区間 `range` のパラメータ曲線と、ずれの最大（`fit` を見る）
fn fit_with<T: Scalar>(mapper: &Mapper<'_, T>, range: (T, T)) -> Option<(ParameterCurve<T>, T)> {
    let (surface, curve, tolerance) = (mapper.surface, mapper.curve, mapper.tolerance);
    let breaks = initial_breaks(curve, range);
    // 初めの点が極なら、u は極の線の上のどこでもよいので、すぐ隣の点の u にする。NURBS 曲面の 1 点につぶれた
    // 辺の上の点も同じく、辺に沿う向きの値を、すぐ隣の点の値にする
    let first = mapper.uv(range.0, None)?;
    let start = curve.point_at_parameter(range.0);
    // すぐ隣の点のパラメータ（区間の長さが 0 なら、ない）
    let next = breaks
        .get(1)
        .map(|&second| range.0 + (second - breaks[0]) / T::from_f64(3.0));
    let first = if surface.singular_v(start, tolerance).is_some() {
        Point2D::new(mapper.uv(next?, None)?.x(), first.y())
    } else if let Some(side) = mapper.collapsed_side(start, first) {
        side.with_free_value_of(mapper.uv(next?, None)?)
    } else {
        first
    };

    let mut knots = vec![range.0; DEGREE + 1];
    let mut points = vec![first];
    let mut deviation = mapper.deviation(range.0, first);
    let mut current = first;
    // 左の小区間から順に取り出すため、右から積む
    let mut pending: Vec<(T, T, usize)> = breaks
        .windows(2)
        .rev()
        .map(|pair| (pair[0], pair[1], 0))
        .collect();
    while let Some((start, end, depth)) = pending.pop() {
        let (piece, residual, interpolation) = mapper.piece(start, end, current)?;
        if interpolation > split_threshold(tolerance, residual) && depth < MAX_SPLIT_DEPTH {
            let middle = (start + end) / T::from_f64(2.0);
            pending.push((middle, end, depth + 1));
            pending.push((start, middle, depth + 1));
            continue;
        }
        deviation = deviation.max(residual).max(interpolation);
        points.extend(piece);
        knots.extend([end; DEGREE]);
        current = piece[2];
    }
    // 終わりの点は、定義域の端なので次数 + 1 回並べる
    knots.push(range.1);
    if !deviation.is_finite() {
        return None;
    }
    let curve =
        <TopoNurbsCurve2D<T> as NurbsCurve2DConstructor<T>>::new(DEGREE, knots, &points, None)
            .ok()?;
    Some((ParameterCurve::Nurbs(curve), deviation))
}

/// 中の 3 点のずれがこれを超える小区間を 2 つに分ける値（写した点のずれ `residual` が `tolerance` 以下なら
/// `tolerance`、超えるなら `residual` に `tolerance` を足した値）
fn split_threshold<T: Scalar>(tolerance: T, residual: T) -> T {
    if residual <= tolerance {
        tolerance
    } else {
        tolerance + residual
    }
}

/// 初めの小区間の境（区間を `SAMPLE_SEGMENTS` に分けた点と、NURBS 曲線の区間の中のノット。小さい順）
///
/// ノットで分けるのは、NURBS 曲線がノットで折れることがあり、折れた点を小区間の中に含めないため。
fn initial_breaks<T: Scalar>(curve: &CurveRef<T>, range: (T, T)) -> Vec<T> {
    // 両端は、区間の端の値そのものにする（分けた点の計算の丸めで、定義域の端がずれないため）
    let mut breaks: Vec<T> = std::iter::once(range.0)
        .chain((1..SAMPLE_SEGMENTS).map(|index| sample(range, index)))
        .chain(std::iter::once(range.1))
        .collect();
    if let CurveRef::Nurbs(nurbs) = curve {
        breaks.extend(
            nurbs
                .knot_vector()
                .iter()
                .copied()
                .filter(|&knot| knot > range.0 && knot < range.1),
        );
    }
    breaks.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    breaks.dedup();
    breaks
}

/// 母曲線の点を曲面の (u, v) に写す
struct Mapper<'a, T: Scalar> {
    surface: &'a SurfaceRef<T>,
    curve: &'a CurveRef<T>,
    tolerance: T,
    /// NURBS 曲面の、1 点につぶれた辺と、その点（空なら、つぶれた辺の上の点を、ほかの点と同じく扱う）
    collapsed: Vec<(Side<T>, crate::Point3D<T>)>,
}

impl<T: Scalar> Mapper<'_, T> {
    /// 母曲線のパラメータ `t` の点の (u, v)（`previous` は、母曲線に沿って前の点の (u, v)）
    ///
    /// 閉じた式で (u, v) の求まる曲面では、点の (u, v) を、周期の分だけ動かして前の点に近づける。極の点の u
    /// は、前の点の u にする。NURBS 曲面・押し出しの面では、前の点（初めの点は、曲面の上の格子の点で最も近い
    /// もの）から詰める（周期のある向きも、前の点から詰めるので、つながった値になる）。
    fn uv(&self, t: T, previous: Option<Point2D<T>>) -> Option<Point2D<T>> {
        let point = self.curve.point_at_parameter(t);
        let start = previous.map(|previous| (previous.x(), previous.y()));
        match self.surface {
            SurfaceRef::Nurbs(surface) => {
                let start = match start {
                    Some(start) => start,
                    None => nearest_grid_point(surface, point)?,
                };
                let (u, v) = surface.parameter_for_point_from(point, start, self.tolerance)?;
                // 1 点につぶれた辺の上の点では、辺に沿う向きの値が決まらないので、前の点の値にする
                if let Some(previous) = previous
                    && let Some(side) = self.collapsed_side(point, Point2D::new(u, v))
                {
                    return Some(side.with_free_value_of(previous));
                }
                return Some(Point2D::new(u, v));
            }
            SurfaceRef::Extrusion(surface) => {
                let start = match start {
                    Some(start) => start,
                    None => {
                        let segments = match surface.curve() {
                            CurveRef::Nurbs(nurbs) => grid_segments(nurbs.control_point_count()),
                            _ => MAX_GRID_SEGMENTS,
                        };
                        surface.initial_parameter_for_point(point, segments)?
                    }
                };
                let (u, v) = surface.parameter_for_point_from(point, start, self.tolerance)?;
                return Some(Point2D::new(u, v));
            }
            _ => {}
        }
        let (u, v) = self.surface.uv_of(point)?;
        let Some(previous) = previous else {
            return Some(Point2D::new(u, v));
        };
        let (u_period, v_period) = self.surface.periods();
        let u = if self.surface.singular_v(point, self.tolerance).is_some() {
            previous.x()
        } else {
            unwrap(u, previous.x(), u_period)
        };
        Some(Point2D::new(u, unwrap(v, previous.y(), v_period)))
    }

    /// 点 `point`（写した (u, v) は `uv`）が、NURBS 曲面の 1 点につぶれた辺の上にあれば、その辺
    ///
    /// 辺のつぶれた点との距離が、当てはめの許容誤差ではなく既定の距離の許容誤差の中にあるか、写した (u, v) が
    /// ちょうど辺の上にあるときだけ、辺の上とみなす（当てはめの許容誤差が大きいと、つぶれた点から離れた点の
    /// (u, v) まで変えてしまうため）
    fn collapsed_side(&self, point: crate::Point3D<T>, uv: Point2D<T>) -> Option<Side<T>> {
        let near = geo_contracts::default_distance_tolerance::<T>();
        self.collapsed
            .iter()
            .find(|(side, at)| at.distance_to(point) <= near || side.contains(uv))
            .map(|&(side, _)| side)
    }

    /// NURBS 曲面では、(u, v) を定義域に収めた値（Bezier は制御点の凸包の中にあるので、中の制御点を収めれば、
    /// 定義域の端の近くを通る稜線でも、Bezier が定義域の外に出ない。周期のある向きは収めない）。NURBS 曲線の押し出しの面では、u だけを
    /// 元の曲線の定義域に収める（v には限りがない）。ほかの曲面では、そのまま
    fn inside(&self, uv: Point2D<T>) -> Point2D<T> {
        match self.surface {
            SurfaceRef::Nurbs(surface) => {
                let ((u_start, u_end), (v_start, v_end)) = surface.parameter_domain();
                let (u_period, v_period) = surface.periods();
                let clamp = |value: T, start: T, end: T, period: Option<T>| match period {
                    Some(_) => value,
                    None => value.max(start).min(end),
                };
                Point2D::new(
                    clamp(uv.x(), u_start, u_end, u_period),
                    clamp(uv.y(), v_start, v_end, v_period),
                )
            }
            SurfaceRef::Extrusion(surface) => match surface.curve() {
                CurveRef::Nurbs(_) => {
                    let (u_start, u_end) = surface
                        .curve()
                        .parameter_domain()
                        .expect("a NURBS curve has a domain");
                    Point2D::new(uv.x().max(u_start).min(u_end), uv.y())
                }
                _ => uv,
            },
            _ => uv,
        }
    }

    /// (u, v) を曲面の上で評価した点と、母曲線のパラメータ `t` の点の距離（曲面の点がなければ無限大）
    fn deviation(&self, t: T, uv: Point2D<T>) -> T {
        let on_curve = self.curve.point_at_parameter(t);
        self.surface
            .point_at_uv(uv.x(), uv.y())
            .map_or(T::INFINITY, |point| point.distance_to(on_curve))
    }

    /// 小区間 `start`〜`end`（初めの点の (u, v) は `first`）の Bezier の、初めの点の次からの 3 つの制御点と、
    /// 写した 3 点のずれの最大と、小区間の中の 3 点のずれの最大
    fn piece(&self, start: T, end: T, first: Point2D<T>) -> Option<([Point2D<T>; 3], T, T)> {
        let at = |fraction: f64| start + (end - start) * T::from_f64(fraction);
        let third = self.uv(at(1.0 / 3.0), Some(first))?;
        let two_thirds = self.uv(at(2.0 / 3.0), Some(third))?;
        let last = self.uv(end, Some(two_thirds))?;
        // 1/3・2/3 で 2 つの点を通る 3 次の Bezier の、中の 2 つの制御点
        let six = T::from_f64(6.0);
        let inner = |a: Point2D<T>, b: Point2D<T>, c: Point2D<T>, d: Point2D<T>| {
            Point2D::new(
                (T::from_f64(-5.0) * a.x() + T::from_f64(18.0) * b.x() - T::from_f64(9.0) * c.x()
                    + T::from_f64(2.0) * d.x())
                    / six,
                (T::from_f64(-5.0) * a.y() + T::from_f64(18.0) * b.y() - T::from_f64(9.0) * c.y()
                    + T::from_f64(2.0) * d.y())
                    / six,
            )
        };
        let control = [
            first,
            self.inside(inner(first, third, two_thirds, last)),
            self.inside(inner(last, two_thirds, third, first)),
            last,
        ];
        let mut residual = T::ZERO;
        for (fraction, uv) in [(1.0 / 3.0, third), (2.0 / 3.0, two_thirds), (1.0, last)] {
            residual = residual.max(self.deviation(at(fraction), uv));
        }
        let mut interpolation = T::ZERO;
        // 補間の誤差の主な項は τ(τ - 1/3)(τ - 2/3)(τ - 1) に比例し、1/2 ± √5/6 で最も大きく、1/2 で極になる
        let offset = 5.0_f64.sqrt() / 6.0;
        for fraction in [0.5 - offset, 0.5, 0.5 + offset] {
            interpolation =
                interpolation.max(self.deviation(at(fraction), bezier(&control, fraction)));
        }
        Some((
            [control[1], control[2], control[3]],
            residual,
            interpolation,
        ))
    }
}

/// 3 次の Bezier の、パラメータ `fraction`（0〜1）の点
fn bezier<T: Scalar>(control: &[Point2D<T>; 4], fraction: f64) -> Point2D<T> {
    let s = T::from_f64(fraction);
    let r = T::ONE - s;
    let three = T::from_f64(3.0);
    let weights = [r * r * r, three * r * r * s, three * r * s * s, s * s * s];
    let (x, y) = control
        .iter()
        .zip(weights)
        .fold((T::ZERO, T::ZERO), |(x, y), (point, weight)| {
            (x + point.x() * weight, y + point.y() * weight)
        });
    Point2D::new(x, y)
}

/// 曲面の上の格子の点のうち、点 `point` に最も近いものの (u, v)
fn nearest_grid_point<T: Scalar>(
    surface: &TopoNurbsSurface3D<T>,
    point: crate::Point3D<T>,
) -> Option<(T, T)> {
    let ((u_start, u_end), (v_start, v_end)) = surface.parameter_domain();
    let (u_segments, v_segments) = (
        grid_segments(surface.u_count()),
        grid_segments(surface.v_count()),
    );
    let mut best: Option<(T, (T, T))> = None;
    for i in 0..=u_segments {
        let u = u_start + (u_end - u_start) * T::from_f64(i as f64 / u_segments as f64);
        for j in 0..=v_segments {
            let v = v_start + (v_end - v_start) * T::from_f64(j as f64 / v_segments as f64);
            let distance = surface.point_at_uv(u, v)?.distance_to(point);
            if best.is_none_or(|(nearest, _)| distance < nearest) {
                best = Some((distance, (u, v)));
            }
        }
    }
    best.map(|(_, uv)| uv)
}

/// 曲面の定義域の辺（u・v の一方が端の値の線）
#[derive(Clone, Copy)]
enum Side<T> {
    /// u がこの値の辺（辺に沿って v が動く）
    U(T),
    /// v がこの値の辺（辺に沿って u が動く）
    V(T),
}

impl<T: Scalar> Side<T> {
    /// (u, v) `uv` が、ちょうどこの辺の上にあるか
    fn contains(self, uv: Point2D<T>) -> bool {
        match self {
            Self::U(u) => uv.x() == u,
            Self::V(v) => uv.y() == v,
        }
    }

    /// この辺の上の (u, v) のうち、辺に沿う向きの値を `other` の値にしたもの
    fn with_free_value_of(self, other: Point2D<T>) -> Point2D<T> {
        match self {
            Self::U(u) => Point2D::new(u, other.y()),
            Self::V(v) => Point2D::new(other.x(), v),
        }
    }
}

/// 曲面の、1 点につぶれた辺（辺の上の格子の点が、どれも辺の初めの点から既定の距離の許容誤差の中にある辺）と、
/// その点
fn collapsed_sides<T: Scalar>(
    surface: &TopoNurbsSurface3D<T>,
) -> Vec<(Side<T>, crate::Point3D<T>)> {
    let tolerance = geo_contracts::default_distance_tolerance::<T>();
    let ((u_start, u_end), (v_start, v_end)) = surface.parameter_domain();
    let (u_segments, v_segments) = (
        grid_segments(surface.u_count()),
        grid_segments(surface.v_count()),
    );
    let at = |start: T, end: T, index: usize, segments: usize| {
        start + (end - start) * T::from_f64(index as f64 / segments as f64)
    };
    // 辺の上の格子の点（`uv` は、何番目の点の (u, v) か）が 1 点に集まっていれば、その点
    let collapsed = |uv: &dyn Fn(usize) -> (T, T), segments: usize| {
        let (u, v) = uv(0);
        let first = surface.point_at_uv(u, v)?;
        (1..=segments)
            .all(|index| {
                let (u, v) = uv(index);
                surface
                    .point_at_uv(u, v)
                    .is_some_and(|on_side| on_side.distance_to(first) <= tolerance)
            })
            .then_some(first)
    };
    let mut sides = Vec::new();
    for u in [u_start, u_end] {
        if let Some(point) = collapsed(
            &|index| (u, at(v_start, v_end, index, v_segments)),
            v_segments,
        ) {
            sides.push((Side::U(u), point));
        }
    }
    for v in [v_start, v_end] {
        if let Some(point) = collapsed(
            &|index| (at(u_start, u_end, index, u_segments), v),
            u_segments,
        ) {
            sides.push((Side::V(v), point));
        }
    }
    sides
}

/// 制御点 `count` 個の向きの、初めの点を探す格子の分け方
fn grid_segments(count: usize) -> usize {
    (count * GRID_SEGMENTS_PER_CONTROL_POINT).clamp(1, MAX_GRID_SEGMENTS)
}
