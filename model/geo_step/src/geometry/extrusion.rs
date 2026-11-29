//! 押し出しの面の縮退の確かめ（設計: BREP_AND_STEP_IMPORT_DESIGN.md 7.2.4）
//!
//! 押し出しのベクトル V が、元の曲線の接線と平行になる点（∂u × ∂v = C′ × V が 0 になる点）があれば、縮退
//! するとする。面の範囲は曲面を作るときには分からないので、元の曲線の定義域の全体で確かめる。
//!
//! - 直線・円・楕円は、閉じた式で確かめる（円・楕円は、V が曲線の平面の上にあれば縮退する）
//! - NURBS 曲線は、Bezier に分け（ノットの挿入）、区間ごとに、接線と V の角の正弦の下界を求める。C = p / w
//!   （p は重みを掛けた点、w は重み）とすると C′ = (p′w − p w′) / w² なので、角の正弦は
//!   |V × N| / (|V| |N|)（N = p′w − p w′）で、w によらない。N は Bezier の積として正確に Bezier になり、
//!   |V × N| の下界は、V × N の制御点の凸包を 0 から分ける平面までの距離、|N| の上界は、N の制御点の大きさの
//!   最大とする。下界が角度の許容誤差を超えなければ、区間を 2 つに分けて（de Casteljau の分割）繰り返す。
//!   V × N の制御点どうしの距離の最大が、角度の許容誤差 × |V| × |N| の上界以下になっても決まらなければ、
//!   その区間は縮退するとする（区間の中の点を選んで決めると、縮退する所から外れた点で見落とすため）

use geo_contracts::{
    Circle3DProperties, Ellipse3DProperties, InfiniteLine3DProperties, NurbsCurve3DProperties,
};
use geo_core::Vector3D;
use geo_nurbs::NurbsCurve3D;
use geo_shapes::CurveRef;

/// 重みを掛けた制御点（重みを掛けた座標と、重み）
#[derive(Debug, Clone, Copy, PartialEq)]
struct Homogeneous {
    point: Vector3D<f64>,
    weight: f64,
}

impl Homogeneous {
    /// `self` を `alpha`、`other` を 1 − `alpha` の割合で混ぜた点
    fn blend(self, other: Self, alpha: f64) -> Self {
        Self {
            point: self.point * alpha + other.point * (1.0 - alpha),
            weight: self.weight * alpha + other.weight * (1.0 - alpha),
        }
    }

    /// `self` と `other` の中点
    fn middle(self, other: Self) -> Self {
        self.blend(other, 0.5)
    }
}

/// 元の曲線 `curve` を押し出しのベクトル `extrusion` で押し出した面が縮退するか（`angle` は、平行とみなす角度
/// の許容誤差。決まらなければ、縮退するとする）
pub(super) fn degenerates(curve: &CurveRef<f64>, extrusion: Vector3D<f64>, angle: f64) -> bool {
    let length = extrusion.length();
    match curve {
        CurveRef::Line(line) => {
            line.direction().as_vector().cross(extrusion).length() <= angle * length
        }
        CurveRef::Circle(circle) => {
            circle.axis().as_vector().dot(extrusion).abs() <= angle * length
        }
        CurveRef::Ellipse(ellipse) => {
            ellipse.normal().as_vector().dot(extrusion).abs() <= angle * length
        }
        CurveRef::Nurbs(nurbs) => match bezier_segments(nurbs) {
            Some(segments) => segments
                .iter()
                .any(|segment| segment_degenerates(segment, extrusion, angle)),
            None => true,
        },
    }
}

/// Bezier の区間 `segment`（重みを掛けた制御点）で、接線が `extrusion` と平行から `angle` 以内になる点があるか
fn segment_degenerates(segment: &[Homogeneous], extrusion: Vector3D<f64>, angle: f64) -> bool {
    let mut pending = vec![segment.to_vec()];
    while let Some(segment) = pending.pop() {
        let numerator = tangent_numerator(&segment);
        let upper = numerator
            .iter()
            .map(|vector| vector.length())
            .fold(0.0, f64::max);
        // 接線が区間の全体で 0（点につぶれた区間）
        if upper <= 0.0 {
            return true;
        }
        let crosses: Vec<Vector3D<f64>> = numerator
            .iter()
            .map(|vector| extrusion.cross(*vector))
            .collect();
        let scale = angle * extrusion.length() * upper;
        if hull_distance_lower_bound(&crosses) > scale {
            continue;
        }
        let spread = crosses
            .iter()
            .flat_map(|a| crosses.iter().map(move |b| (*a - *b).length()))
            .fold(0.0, f64::max);
        if spread <= scale {
            return true;
        }
        let (left, right) = split(&segment);
        // 分けても制御点が変わらない（丸め誤差の幅まで分けた）区間は、決まらない
        if left == segment || right == segment {
            return true;
        }
        pending.push(left);
        pending.push(right);
    }
    false
}

/// 制御点 `points` の凸包と 0 の点の距離の下界（制御点の平均の向きの平面で、凸包を 0 から分けた距離。分けられ
/// なければ 0）
fn hull_distance_lower_bound(points: &[Vector3D<f64>]) -> f64 {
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
fn tangent_numerator(segment: &[Homogeneous]) -> Vec<Vector3D<f64>> {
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
fn product(vectors: &[Vector3D<f64>], values: &[f64]) -> Vec<Vector3D<f64>> {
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
fn split(segment: &[Homogeneous]) -> (Vec<Homogeneous>, Vec<Homogeneous>) {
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
fn bezier_segments(curve: &NurbsCurve3D<f64>) -> Option<Vec<Vec<Homogeneous>>> {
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

#[cfg(test)]
mod tests;
