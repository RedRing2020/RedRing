//! Bezier の区間の計算（縮退の確かめの共通の部品。設計: BREP_AND_STEP_IMPORT_DESIGN.md 7.2.4）
//!
//! NURBS 曲線をノットの区間ごとの Bezier（重みを掛けた制御点）に分け、区間を de Casteljau の方法で分け、
//! Bezier の積の制御点と、制御点の凸包の下界・上界を求める。

use geo_contracts::NurbsCurve3DProperties;
use geo_core::Vector3D;
use geo_nurbs::NurbsCurve3D;

/// 重みを掛けた制御点（重みを掛けた座標と、重み）
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Homogeneous {
    pub(super) point: Vector3D<f64>,
    pub(super) weight: f64,
}

impl Homogeneous {
    /// `self` を `alpha`、`other` を 1 − `alpha` の割合で混ぜた点
    pub(super) fn blend(self, other: Self, alpha: f64) -> Self {
        Self {
            point: self.point * alpha + other.point * (1.0 - alpha),
            weight: self.weight * alpha + other.weight * (1.0 - alpha),
        }
    }

    /// `self` と `other` の中点
    pub(super) fn middle(self, other: Self) -> Self {
        self.blend(other, 0.5)
    }
}

/// 制御点 `points` の凸包と 0 の点の距離の下界（制御点の平均の向きの平面で、凸包を 0 から分けた距離。分けられ
/// なければ 0）
pub(super) fn hull_distance_lower_bound(points: &[Vector3D<f64>]) -> f64 {
    let sum = points
        .iter()
        .fold(Vector3D::new(0.0, 0.0, 0.0), |sum, point| sum + *point);
    let length = sum.length();
    if length <= 0.0 {
        return 0.0;
    }
    let direction = sum * (1.0 / length);
    points
        .iter()
        .map(|point| point.dot(direction))
        .fold(f64::INFINITY, f64::min)
        .max(0.0)
}

/// Bezier の区間（重みを掛けた制御点）の、接線の分子 N = p′w − p w′ の制御点（次数は元の 2 倍 − 1。パラメータ
/// は区間の 0〜1）
pub(super) fn tangent_numerator(segment: &[Homogeneous]) -> Vec<Vector3D<f64>> {
    let scale = segment.len().saturating_sub(1) as f64;
    let points: Vec<Vector3D<f64>> = segment.iter().map(|h| h.point).collect();
    let weights: Vec<f64> = segment.iter().map(|h| h.weight).collect();
    let point_derivative: Vec<Vector3D<f64>> =
        pairs(&points).map(|(a, b)| (*b - *a) * scale).collect();
    let weight_derivative: Vec<f64> = pairs(&weights).map(|(a, b)| (b - a) * scale).collect();
    let first = product(&point_derivative, &weights);
    let second = product(&points, &weight_derivative);
    first.iter().zip(&second).map(|(a, b)| *a - *b).collect()
}

/// 隣り合う 2 つの組
fn pairs<T>(values: &[T]) -> impl Iterator<Item = (&T, &T)> {
    values.iter().zip(values.iter().skip(1))
}

/// Bezier のベクトル `vectors`（次数 m）と Bezier の値 `values`（次数 n）の積（次数 m + n）の制御点
pub(super) fn product(vectors: &[Vector3D<f64>], values: &[f64]) -> Vec<Vector3D<f64>> {
    let (m, n) = (
        vectors.len().saturating_sub(1),
        values.len().saturating_sub(1),
    );
    let mut result = vec![Vector3D::new(0.0, 0.0, 0.0); m + n + 1];
    for (i, vector) in vectors.iter().enumerate() {
        for (j, value) in values.iter().enumerate() {
            if let Some(slot) = result.get_mut(i + j) {
                let factor = binomial(m, i) * binomial(n, j) / binomial(m + n, i + j);
                *slot = *slot + *vector * (factor * value);
            }
        }
    }
    result
}

/// 二項係数 `n` C `k`
fn binomial(n: usize, k: usize) -> f64 {
    (0..k).fold(1.0, |value, i| value * (n - i) as f64 / (i + 1) as f64)
}

/// Bezier の区間を、パラメータの中ほどで 2 つに分けた制御点（de Casteljau の分割）
pub(super) fn split(segment: &[Homogeneous]) -> (Vec<Homogeneous>, Vec<Homogeneous>) {
    let mut row = segment.to_vec();
    let mut left: Vec<Homogeneous> = row.first().copied().into_iter().collect();
    let mut right: Vec<Homogeneous> = row.last().copied().into_iter().collect();
    while row.len() > 1 {
        row = pairs(&row).map(|(a, b)| a.middle(*b)).collect();
        left.extend(row.first().copied());
        right.extend(row.last().copied());
    }
    right.reverse();
    (left, right)
}

/// NURBS 曲線を、ノットの区間ごとの Bezier（重みを掛けた制御点）に分けたもの（両端を固定していない曲線・次数が
/// 0 の曲線は `None`）
pub(super) fn bezier_segments(curve: &NurbsCurve3D<f64>) -> Option<Vec<Vec<Homogeneous>>> {
    let degree = curve.degree();
    let knots = curve.knot_vector();
    let points: Vec<Homogeneous> = (0..curve.control_point_count())
        .map(|index| {
            let point = curve.control_point(index)?;
            let weight = curve.weight(index)?;
            Some(Homogeneous {
                point: Vector3D::new(point.x(), point.y(), point.z()) * weight,
                weight,
            })
        })
        .collect::<Option<_>>()?;
    let (&first, &last) = (knots.first()?, knots.last()?);
    let clamped = knots.iter().take(degree + 1).all(|&knot| knot == first)
        && knots
            .iter()
            .rev()
            .take(degree + 1)
            .all(|&knot| knot == last);
    if degree == 0 || knots.len() != points.len() + degree + 1 || !clamped {
        return None;
    }
    // 幅が正のノットの区間ごとに、その区間に効く制御点（次数 + 1 個）とノット（2 × 次数 + 2 個）だけを取り出し、
    // 区間の両端のノットを、重なりが次数になるまで挿入する
    (degree..points.len())
        .filter(|&span| knots.get(span) < knots.get(span + 1))
        .map(|span| {
            let start = span - degree;
            let mut local_knots = knots.get(start..=span + degree + 1)?.to_vec();
            let mut local_points = points.get(start..=span)?.to_vec();
            let (&from, &to) = (knots.get(span)?, knots.get(span + 1)?);
            for knot in [from, to] {
                let multiplicity = local_knots.iter().filter(|&&value| value == knot).count();
                for _ in multiplicity..degree {
                    insert_knot(&mut local_knots, &mut local_points, degree, knot)?;
                }
            }
            // knots[local] = from < knots[local + 1] = to の区間の Bezier の制御点
            let local = local_knots.iter().rposition(|&value| value <= from)?;
            Some(
                local_points
                    .get(local.checked_sub(degree)?..=local)?
                    .to_vec(),
            )
        })
        .collect()
}

/// ノット `knot` を 1 回挿入する（Boehm の方法。重みを掛けた制御点で行う。番号が合わなければ `None`）
fn insert_knot(
    knots: &mut Vec<f64>,
    points: &mut Vec<Homogeneous>,
    degree: usize,
    knot: f64,
) -> Option<()> {
    // knots[span] <= knot < knots[span + 1]
    let span = knots.iter().rposition(|&value| value <= knot)?;
    let multiplicity = knots.iter().filter(|&&value| value == knot).count();
    let mut inserted = Vec::with_capacity(points.len() + 1);
    for index in 0..=points.len() {
        let previous = || points.get(index.checked_sub(1)?).copied();
        let point = if index + degree <= span {
            *points.get(index)?
        } else if index + multiplicity > span {
            previous()?
        } else {
            let (start, end) = (*knots.get(index)?, *knots.get(index + degree)?);
            let alpha = (knot - start) / (end - start);
            points.get(index)?.blend(previous()?, alpha)
        };
        inserted.push(point);
    }
    *points = inserted;
    knots.insert(span + 1, knot);
    Some(())
}

/// ベクトル `points` どうしの距離の最大
pub(super) fn spread(points: &[Vector3D<f64>]) -> f64 {
    points
        .iter()
        .flat_map(|a| points.iter().map(move |b| (*a - *b).length()))
        .fold(0.0, f64::max)
}

/// Bezier のベクトル `a`（次数 m）と `b`（次数 n）の外積（次数 m + n）の制御点
pub(super) fn cross_product(a: &[Vector3D<f64>], b: &[Vector3D<f64>]) -> Vec<Vector3D<f64>> {
    let (m, n) = (a.len().saturating_sub(1), b.len().saturating_sub(1));
    let mut result = vec![Vector3D::new(0.0, 0.0, 0.0); m + n + 1];
    for (i, left) in a.iter().enumerate() {
        for (j, right) in b.iter().enumerate() {
            if let Some(slot) = result.get_mut(i + j) {
                let factor = binomial(m, i) * binomial(n, j) / binomial(m + n, i + j);
                *slot = *slot + left.cross(*right) * factor;
            }
        }
    }
    result
}

/// 中心 `center` と、角度 0 と直角の向きの半径のベクトル `x`・`y` の楕円（円を含む）の 1 周を、1/4 周ごとの有理
/// 2 次の Bezier（重みを掛けた制御点。両端の重み 1、中の重み 1/√2 で、楕円と正確に同じ形）に分けたもの
pub(super) fn quarter_arcs(
    center: Vector3D<f64>,
    x: Vector3D<f64>,
    y: Vector3D<f64>,
) -> Vec<Vec<Homogeneous>> {
    let middle = std::f64::consts::FRAC_1_SQRT_2;
    let at = |quarter: usize| match quarter % 4 {
        0 => x,
        1 => y,
        2 => -x,
        _ => -y,
    };
    (0..4)
        .map(|quarter| {
            let (start, end) = (at(quarter), at(quarter + 1));
            vec![
                Homogeneous {
                    point: center + start,
                    weight: 1.0,
                },
                Homogeneous {
                    point: (center + start + end) * middle,
                    weight: middle,
                },
                Homogeneous {
                    point: center + end,
                    weight: 1.0,
                },
            ]
        })
        .collect()
}
