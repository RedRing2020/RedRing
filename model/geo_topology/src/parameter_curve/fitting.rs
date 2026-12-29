//! 正確な形にならない組と、NURBS 曲面・押し出しの面・回転の面の上の、パラメータ曲線の当てはめ（押し出しの面・
//! 回転の面の上の正確な形の直線の候補も、ここで点を写して作る）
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
use geo_nurbs::SurfaceSide;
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
/// 2 つの (u, v) の候補が同じ点かを確かめる、候補を結ぶ線分の分け方
const CANDIDATE_SEGMENTS: usize = 8;

/// 曲面 `surface` の上に当てはめた、母曲線 `curve` の区間 `range` のパラメータ曲線と、ずれの最大
///
/// ずれは、小区間ごとに測った点での、曲面の上で評価した点と母曲線の点の距離の最大（測った点の間では、
/// わずかに超えることがある）。分ける深さの上限まで分けても `tolerance` に収まらない小区間は、そのまま使う
/// （ずれは `tolerance` を超える）。曲面の点を求められない、またはずれが有限の値でなければ `None`。
///
/// NURBS 曲面に 1 点に縮退する辺があり、ずれが `tolerance` を超えるときは、縮退点の辺の上の点の扱いを変えて
/// 当てはめ直し（縮退点の辺の上の点の (u, v) は、辺に沿う向きの値が決まらないため、前の点の値にする）、さらに
/// 初めの点の (u, v) の候補（[`start_options`]）ごとに写し始めて当てはめ直し（縮退点の近くでは、辺の両側の
/// 縁がほとんど重なり、初めの点が両側のどちらにも写るため）、ずれの最も小さいものにする。初めから扱いを変えない
/// のは、今は収まっている稜線の写し方を変えないため。
pub(super) fn fit<T: Scalar>(
    surface: &SurfaceRef<T>,
    curve: &CurveRef<T>,
    range: (T, T),
    tolerance: T,
) -> Option<(ParameterCurve<T>, T)> {
    let mapper = Mapper::new(surface, curve, tolerance);
    let plain = Mapper {
        collapsed: Vec::new(),
        ..Mapper::new(surface, curve, tolerance)
    };
    let fitted = fit_with(&plain, range, None);
    if mapper.collapsed.is_empty()
        || fitted
            .as_ref()
            .is_some_and(|(_, deviation)| *deviation <= tolerance)
    {
        return fitted;
    }
    let refits = std::iter::once(fit_with(&mapper, range, None));
    fitted
        .into_iter()
        .chain(refits.flatten())
        .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
}

/// 初めの点の (u, v) を `first` にして当てはめた、区間 `range` のパラメータ曲線と、ずれの最大（`fit` を見る）
pub(super) fn fit_from<T: Scalar>(
    surface: &SurfaceRef<T>,
    curve: &CurveRef<T>,
    range: (T, T),
    tolerance: T,
    first: Point2D<T>,
) -> Option<(ParameterCurve<T>, T)> {
    fit_with(&Mapper::new(surface, curve, tolerance), range, Some(first))
}

/// NURBS 曲面の 1 点に縮退する辺のある曲面の上で、母曲線 `curve` の区間 `range` の初めの点の (u, v) の候補
/// （縮退点の辺のない曲面では空）
///
/// 初めの点が曲面の上で `tolerance` の中にある点の (u, v) を、離れた点ごとに 1 つずつ（[`candidates`]）。初めの
/// 点が縮退点の上にあれば、辺に沿う向きの値を、すぐ隣の点の候補ごとの値にした、辺の上の点にする。
pub(super) fn start_options<T: Scalar>(
    surface: &SurfaceRef<T>,
    curve: &CurveRef<T>,
    range: (T, T),
    tolerance: T,
) -> Vec<Point2D<T>> {
    Mapper::new(surface, curve, tolerance).start_options(range)
}

/// 押し出しの面・回転の面 `surface` の上で、母曲線 `curve` の区間 `range` の中の点の (u, v) を通る直線（区間を
/// `SAMPLE_SEGMENTS` に分けた中の点を、前の点から順に `tolerance` を目安に詰めて写し、初めと終わりの点を、母曲線
/// のパラメータの 1 次式で結ぶ。両端の点は、円柱などの直線と同じく使わない。写せなければ `None`）
///
/// 直線になるかは確かめない。呼び出し元が、曲面の上で評価したずれで確かめる。`tolerance` は、受け入れるずれの
/// 上限以下にする（詰めきらない点から引いた直線は、正確な直線でも上限を超えることがあるため）。
pub(super) fn line_in_uv<T: Scalar>(
    surface: &SurfaceRef<T>,
    curve: &CurveRef<T>,
    range: (T, T),
    tolerance: T,
) -> Option<ParameterCurve<T>> {
    let mapper = Mapper::new(surface, curve, tolerance);
    let mut first: Option<(T, Point2D<T>)> = None;
    let mut last: Option<(T, Point2D<T>)> = None;
    for index in 1..SAMPLE_SEGMENTS {
        let t = sample(range, index);
        let uv = mapper.uv(t, last.map(|(_, uv)| uv))?;
        first.get_or_insert((t, uv));
        last = Some((t, uv));
    }
    let ((t_first, uv_first), (t_last, uv_last)) = (first?, last?);
    let direction = (uv_last - uv_first) * (T::ONE / (t_last - t_first));
    Some(ParameterCurve::Line {
        origin: uv_first + direction * (-t_first),
        direction,
    })
}

/// 押し出しの面・回転の面の上の直線の候補のずれを測る、母曲線 `curve` の区間 `range` のパラメータ（初めの小区間
/// の境と、小区間ごとの、当てはめでずれを測る中の点。当てはめと同じ所で測り、直線を当てはめより粗く確かめない
/// ため）
pub(super) fn check_parameters<T: Scalar>(curve: &CurveRef<T>, range: (T, T)) -> Vec<T> {
    let breaks = initial_breaks(curve, range);
    let offset = 5.0_f64.sqrt() / 6.0;
    let fractions = [1.0 / 3.0, 0.5 - offset, 0.5, 0.5 + offset, 2.0 / 3.0];
    let mut parameters = vec![range.0];
    for pair in breaks.windows(2) {
        let (start, end) = (pair[0], pair[1]);
        parameters.extend(
            fractions
                .iter()
                .map(|&fraction| start + (end - start) * T::from_f64(fraction)),
        );
        parameters.push(end);
    }
    parameters
}

/// `mapper` で点を曲面に写して当てはめた、区間 `range` のパラメータ曲線と、ずれの最大（`fit` を見る）
///
/// 初めの点の (u, v) は、`first` があればそれにし、なければ写して求める。
fn fit_with<T: Scalar>(
    mapper: &Mapper<'_, T>,
    range: (T, T),
    first: Option<Point2D<T>>,
) -> Option<(ParameterCurve<T>, T)> {
    let (surface, curve, tolerance) = (mapper.surface, mapper.curve, mapper.tolerance);
    let breaks = initial_breaks(curve, range);
    let first = match first {
        Some(first) => first,
        None => {
            // 初めの点が極なら、u は極の線の上のどこでもよいので、すぐ隣の点の u にする。NURBS 曲面の 1 点に
            // 縮退する辺の上の点も同じく、辺に沿う向きの値を、すぐ隣の点の値にする（辺の上かは、当てはめの許容誤差
            // ではなく `Mapper::collapsed_side` で見分ける）
            let first = mapper.uv(range.0, None)?;
            let start = curve.point_at_parameter(range.0);
            let next = next_parameter(&breaks, range);
            if !matches!(surface, SurfaceRef::Nurbs(_))
                && surface.singular_v(start, tolerance).is_some()
            {
                Point2D::new(mapper.uv(next?, None)?.x(), first.y())
            } else if let Some(side) = mapper.collapsed_side(start, first) {
                side.with_free_value_of(mapper.uv(next?, None)?)
            } else {
                first
            }
        }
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

/// 区間 `range` の初めの点のすぐ隣の点のパラメータ（初めの小区間の境 `breaks` の、初めの小区間の 1/3 の点。
/// 区間の長さが 0 なら、ない）
fn next_parameter<T: Scalar>(breaks: &[T], range: (T, T)) -> Option<T> {
    breaks
        .get(1)
        .map(|&second| range.0 + (second - breaks[0]) / T::from_f64(3.0))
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
    /// NURBS 曲面の、1 点に縮退する辺と、その点（ほかの曲面では空）
    collapsed: Vec<(Side<T>, crate::Point3D<T>)>,
}

impl<'a, T: Scalar> Mapper<'a, T> {
    /// 曲面 `surface` の上に、母曲線 `curve` の点を、`tolerance` を目安に写す
    fn new(surface: &'a SurfaceRef<T>, curve: &'a CurveRef<T>, tolerance: T) -> Self {
        let collapsed = match surface {
            SurfaceRef::Nurbs(nurbs) => collapsed_sides(nurbs),
            _ => Vec::new(),
        };
        Self {
            surface,
            curve,
            tolerance,
            collapsed,
        }
    }

    /// 区間 `range` の初めの点の (u, v) の候補（`start_options` を見る）
    fn start_options(&self, range: (T, T)) -> Vec<Point2D<T>> {
        let SurfaceRef::Nurbs(nurbs) = self.surface else {
            return Vec::new();
        };
        if self.collapsed.is_empty() {
            return Vec::new();
        }
        let start = self.curve.point_at_parameter(range.0);
        let near = geo_contracts::default_distance_tolerance::<T>();
        match self
            .collapsed
            .iter()
            .find(|(_, at)| at.distance_to(start) <= near)
        {
            Some(&(side, _)) => {
                let Some(next) = next_parameter(&initial_breaks(self.curve, range), range) else {
                    return Vec::new();
                };
                candidates(nurbs, self.curve.point_at_parameter(next), self.tolerance)
                    .into_iter()
                    .map(|candidate| side.with_free_value_of(candidate))
                    .collect()
            }
            None => candidates(nurbs, start, self.tolerance),
        }
    }

    /// 母曲線のパラメータ `t` の点の (u, v)（`previous` は、母曲線に沿って前の点の (u, v)）
    ///
    /// 閉じた式で (u, v) の求まる曲面では、点の (u, v) を、周期の分だけ動かして前の点に近づける。極の点の u
    /// は、前の点の u にする。NURBS 曲面・押し出しの面では、前の点（初めの点は、曲面の上の格子の点で最も近い
    /// もの）から詰める（周期のある向きも、前の点から詰めるので、つながった値になる）。
    ///
    /// NURBS 曲面の縮退点の (u, v)（1 点に縮退する辺の上）からは詰めない。縮退点では辺に沿う向きの偏導関数が 0 で、
    /// そこから詰めると、辺に沿う向きの値が決まらず、辺の端の値に張り付いて点に着かないため。初めの点は、辺の上で
    /// ない格子の点で最も近いものから詰める。前の点が縮退点なら、点の (u, v) の候補（[`candidates`]）のうち辺の上で
    /// ないもので、辺に沿う向きの値が前の点に最も近いものから詰める（候補がなければ、初めの点と同じ）。
    fn uv(&self, t: T, previous: Option<Point2D<T>>) -> Option<Point2D<T>> {
        let point = self.curve.point_at_parameter(t);
        let start = previous.map(|previous| (previous.x(), previous.y()));
        match self.surface {
            SurfaceRef::Nurbs(surface) => {
                let on_side = |uv: Point2D<T>| {
                    self.collapsed
                        .iter()
                        .find(|(side, _)| side.contains(uv))
                        .map(|&(side, _)| side)
                };
                let nearest = || nearest_grid_point(surface, point, |uv| on_side(uv).is_none());
                let start = match previous {
                    Some(previous) => match on_side(previous) {
                        Some(side) => candidates(surface, point, self.tolerance)
                            .into_iter()
                            .filter(|&uv| on_side(uv).is_none())
                            .min_by(|a, b| {
                                let gap = |uv: Point2D<T>| {
                                    side.with_free_value_of(uv).distance_to(previous)
                                };
                                gap(*a)
                                    .partial_cmp(&gap(*b))
                                    .unwrap_or(std::cmp::Ordering::Equal)
                            })
                            .map(|uv| (uv.x(), uv.y()))
                            .or_else(nearest)?,
                        None => (previous.x(), previous.y()),
                    },
                    None => nearest()?,
                };
                let (u, v) = surface.parameter_for_point_from(point, start, self.tolerance)?;
                // 1 点に縮退する辺の上の点では、辺に沿う向きの値が決まらないので、前の点の値にする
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
            SurfaceRef::Revolution(surface) => {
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

    /// 点 `point`（写した (u, v) は `uv`）が、NURBS 曲面の 1 点に縮退する辺の上にあれば、その辺
    ///
    /// 辺の縮退点との距離が、当てはめの許容誤差ではなく既定の距離の許容誤差の中にあるか、写した (u, v) が
    /// ちょうど辺の上にあるときだけ、辺の上とみなす（当てはめの許容誤差が大きいと、縮退点から離れた点の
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
    /// 元の曲線の定義域に収める（v には限りがない。u に周期を持たせた面では、u も収めない）。NURBS 曲線の回転の
    /// 面では、v だけを同じく収める（u には周期がある。v に周期を持たせた面では、v も収めない）。ほかの曲面では、そのまま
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
                CurveRef::Nurbs(_) if surface.periods().0.is_none() => {
                    let (u_start, u_end) = surface
                        .curve()
                        .parameter_domain()
                        .expect("a NURBS curve has a domain");
                    Point2D::new(uv.x().max(u_start).min(u_end), uv.y())
                }
                _ => uv,
            },
            SurfaceRef::Revolution(surface) => match surface.curve() {
                CurveRef::Nurbs(_) if surface.periods().1.is_none() => {
                    let (v_start, v_end) = surface
                        .curve()
                        .parameter_domain()
                        .expect("a NURBS curve has a domain");
                    Point2D::new(uv.x(), uv.y().max(v_start).min(v_end))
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

/// 曲面 `surface` の上で、点 `point` から `tolerance` の中にある点の (u, v) を、離れた点ごとに 1 つずつ（近い順）
///
/// 曲面の上の格子の点のうち、隣の格子の点より `point` に遠くない点から詰め、`tolerance` の中に入ったものを候補に
/// する。2 つの候補を結ぶ (u, v) の線分の上で、曲面が `point` から両端より離れなければ（[`same_place`]）、
/// 同じ点として、近い方だけを残す（縮退点の辺の上の点は 1 つにまとまり、縮退点の近くでほとんど重なる辺の
/// 両側の縁は、縁の間の曲面が `tolerance` の中に収まるほど細くても、別の候補になる）。
pub(super) fn candidates<T: Scalar>(
    surface: &TopoNurbsSurface3D<T>,
    point: crate::Point3D<T>,
    tolerance: T,
) -> Vec<Point2D<T>> {
    let ((u_start, u_end), (v_start, v_end)) = surface.parameter_domain();
    let (u_segments, v_segments) = (
        grid_segments(surface.u_count()),
        grid_segments(surface.v_count()),
    );
    let grid_u = |i: usize| u_start + (u_end - u_start) * T::from_f64(i as f64 / u_segments as f64);
    let grid_v = |j: usize| v_start + (v_end - v_start) * T::from_f64(j as f64 / v_segments as f64);
    let mut distances = Vec::with_capacity((u_segments + 1) * (v_segments + 1));
    for i in 0..=u_segments {
        for j in 0..=v_segments {
            distances.push(
                surface
                    .point_at_uv(grid_u(i), grid_v(j))
                    .map_or(T::INFINITY, |at| at.distance_to(point)),
            );
        }
    }
    let distance = |i: usize, j: usize| distances[i * (v_segments + 1) + j];
    // 縮退点の辺の上の格子の点は、どれも同じ点に写るので、既定の距離の許容誤差より近い隣は、近いとみなさない
    let closer = geo_contracts::default_distance_tolerance::<T>();
    let mut found: Vec<(T, Point2D<T>)> = Vec::new();
    for i in 0..=u_segments {
        for j in 0..=v_segments {
            let here = distance(i, j);
            let neighbors = (i.saturating_sub(1)..=(i + 1).min(u_segments))
                .flat_map(|a| (j.saturating_sub(1)..=(j + 1).min(v_segments)).map(move |b| (a, b)));
            if !here.is_finite()
                || neighbors
                    .into_iter()
                    .any(|(a, b)| distance(a, b) < here - closer)
            {
                continue;
            }
            let Some((u, v)) =
                surface.parameter_for_point_from(point, (grid_u(i), grid_v(j)), tolerance)
            else {
                continue;
            };
            let Some(at) = surface.point_at_uv(u, v) else {
                continue;
            };
            let gap = at.distance_to(point);
            if gap <= tolerance {
                found.push((gap, Point2D::new(u, v)));
            }
        }
    }
    found.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut kept: Vec<Point2D<T>> = Vec::new();
    for (_, uv) in found {
        if !kept
            .iter()
            .any(|&other| same_place(surface, other, uv, point, tolerance))
        {
            kept.push(uv);
        }
    }
    kept
}

/// (u, v) の `a` と `b` が、曲面 `surface` の上で点 `point` の同じ写りか（両端が `point` から `tolerance` の中に
/// あり、両端を結ぶ (u, v) の線分を `CANDIDATE_SEGMENTS` に分けた点が、`point` から両端の遠い方より、既定の距離の
/// 許容誤差を超えて離れない）
pub(super) fn same_place<T: Scalar>(
    surface: &TopoNurbsSurface3D<T>,
    a: Point2D<T>,
    b: Point2D<T>,
    point: crate::Point3D<T>,
    tolerance: T,
) -> bool {
    let gap = |uv: Point2D<T>| {
        surface
            .point_at_uv(uv.x(), uv.y())
            .map_or(T::INFINITY, |at| at.distance_to(point))
    };
    let (gap_a, gap_b) = (gap(a), gap(b));
    if !(gap_a <= tolerance && gap_b <= tolerance) {
        return false;
    }
    let limit = gap_a.max(gap_b) + geo_contracts::default_distance_tolerance::<T>();
    (1..CANDIDATE_SEGMENTS).all(|index| {
        gap(a + (b - a) * T::from_f64(index as f64 / CANDIDATE_SEGMENTS as f64)) <= limit
    })
}

/// 曲面の上の格子の点のうち、`allowed` が真の (u, v) で、点 `point` に最も近いものの (u, v)
fn nearest_grid_point<T: Scalar>(
    surface: &TopoNurbsSurface3D<T>,
    point: crate::Point3D<T>,
    allowed: impl Fn(Point2D<T>) -> bool,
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
            if !allowed(Point2D::new(u, v)) {
                continue;
            }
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

/// 曲面の、1 点に縮退する辺（辺の制御点が、どれも既定の距離の許容誤差の中に集まる辺）と、その点
fn collapsed_sides<T: Scalar>(
    surface: &TopoNurbsSurface3D<T>,
) -> Vec<(Side<T>, crate::Point3D<T>)> {
    let ((u_start, u_end), (v_start, v_end)) = surface.parameter_domain();
    surface
        .collapsed_sides(geo_contracts::default_distance_tolerance::<T>())
        .into_iter()
        .map(|(side, point)| {
            let side = match side {
                SurfaceSide::UStart => Side::U(u_start),
                SurfaceSide::UEnd => Side::U(u_end),
                SurfaceSide::VStart => Side::V(v_start),
                SurfaceSide::VEnd => Side::V(v_end),
            };
            (side, point)
        })
        .collect()
}

/// 制御点 `count` 個の向きの、初めの点を探す格子の分け方
fn grid_segments(count: usize) -> usize {
    (count * GRID_SEGMENTS_PER_CONTROL_POINT).clamp(1, MAX_GRID_SEGMENTS)
}
