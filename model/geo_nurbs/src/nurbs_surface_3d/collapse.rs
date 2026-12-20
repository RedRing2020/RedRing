//! `NurbsSurface3D` の、1 点につぶれた辺（縮退パッチ）

use crate::NurbsSurface3D;
use geo_contracts::{NurbsSurface3DProperties, Scalar};
use geo_core::Point3D;

/// NURBS 曲面の四辺の 1 つ
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceSide {
    /// u が定義域の初めの辺（辺に沿って v が動く）
    UStart,
    /// u が定義域の終わりの辺
    UEnd,
    /// v が定義域の初めの辺（辺に沿って u が動く）
    VStart,
    /// v が定義域の終わりの辺
    VEnd,
}

impl<T: Scalar> NurbsSurface3D<T> {
    /// 1 点につぶれた辺と、つぶれた点（u の初め・終わり、v の初め・終わりの順）
    ///
    /// 辺の制御点（ノットベクトルの両端を固定しているので、辺の曲線の制御点は、制御点の端の行か端の列）が、
    /// どれも辺の初めの制御点から `distance_tolerance` の中にある辺を、つぶれた辺とする。重みは正なので、辺の
    /// 曲線は制御点の凸包の中にあり、点と点の間でも外へ出ない。つぶれた点は、辺の初めの制御点（曲面の角の点）。
    #[must_use]
    pub fn collapsed_sides(&self, distance_tolerance: T) -> Vec<(SurfaceSide, Point3D<T>)> {
        let (u_last, v_last) = (self.u_count - 1, self.v_count - 1);
        [
            (SurfaceSide::UStart, true, 0),
            (SurfaceSide::UEnd, true, u_last),
            (SurfaceSide::VStart, false, 0),
            (SurfaceSide::VEnd, false, v_last),
        ]
        .into_iter()
        .filter_map(|(side, fixed_u, index)| {
            self.collapsed_row(fixed_u, index, distance_tolerance)
                .map(|point| (side, point))
        })
        .collect()
    }

    /// 曲面が曲線になり、面積がないか
    ///
    /// 次のどちらかなら、曲線とする。
    /// - 制御点が、どれも 1 本の直線から `distance_tolerance` の中にある（曲面は制御点の凸包の中にあるので、
    ///   重みによらず、直線の近くに収まる）
    /// - 1 つの向きの線（u を決めた線か、v を決めた線）が、どれも `distance_tolerance` の中に収まる。u を
    ///   決めた制御点の列が、どの u でも 1 点に集まっても、重みが u だけの値と v だけの値の積でなければ、u を
    ///   決めた線の上の点は、列ごとの点を v で変わる割合で混ぜた点になり、動く。動く幅を、重みの積からのずれと
    ///   列ごとの点の離れ方から見積もる（v も同じ）
    #[must_use]
    pub fn collapses_to_curve(&self, distance_tolerance: T) -> bool {
        self.lies_near_a_line(distance_tolerance)
            || self.lines_collapse(true, distance_tolerance)
            || self.lines_collapse(false, distance_tolerance)
    }

    /// 制御点が、どれも 1 本の直線（初めの制御点と、そこからいちばん遠い制御点を通る直線）から
    /// `distance_tolerance` の中にあるか
    fn lies_near_a_line(&self, distance_tolerance: T) -> bool {
        let points: Vec<Point3D<T>> = (0..self.u_count)
            .flat_map(|u| (0..self.v_count).filter_map(move |v| self.control_point(u, v)))
            .collect();
        let first = points[0];
        let farthest = points.iter().copied().fold(first, |far, point| {
            if point.distance_to(first) > far.distance_to(first) {
                point
            } else {
                far
            }
        });
        let length = farthest.distance_to(first);
        // 座標が大きく、距離が無限大になれば、直線からの距離を比べられないので、直線の近くとしない
        if !length.is_finite() {
            return false;
        }
        if length <= distance_tolerance {
            return true;
        }
        let along = farthest - first;
        points
            .iter()
            .all(|&point| (point - first).cross(along).length() <= distance_tolerance * length)
    }

    /// u を決めた線（`fixed_u` が偽なら、v を決めた線）が、どれも `distance_tolerance` の中に収まるか
    ///
    /// 列ごとの初めの制御点を `P[i]`、列の中の制御点の `P[i]` からの離れ方の最大を `d`、重みの積からのずれ
    /// （対数の差）の最大を `R` とする。線の上の点は、列ごとに `P[i]` を混ぜた点から `d` の中にある。混ぜる
    /// 割合は、重みが積のときの割合（線の上で変わらない）から、合わせて `exp(2R) - 1` までしか変わらないので、
    /// 線の上の点は、重みが積のときの割合で `P[i]` を混ぜた 1 点から `(exp(2R) - 1) * max |P[i] - P[0]| + d` の
    /// 中にある。これが `distance_tolerance` 以下なら、線は 1 点に収まるとする。
    fn lines_collapse(&self, fixed_u: bool, distance_tolerance: T) -> bool {
        let count = if fixed_u { self.u_count } else { self.v_count };
        let Some(rows) = (0..count)
            .map(|index| self.row_reach(fixed_u, index))
            .collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        let deviation = rows
            .iter()
            .fold(T::ZERO, |deviation, &(_, reach)| deviation.max(reach));
        let reach = rows.iter().fold(T::ZERO, |reach, &(point, _)| {
            reach.max(point.distance_to(rows[0].0))
        });
        let spread = self.weight_spread();
        let mixing = (spread + spread).exp() - T::ONE;
        mixing * reach + deviation <= distance_tolerance
    }

    /// 重みの、u だけの値と v だけの値の積からのずれ（`(ln w[i][j] - ln w[i][0]) - (ln w[0][j] - ln w[0][0])` の
    /// 絶対値の最大。非有理なら 0）
    ///
    /// 重みをすべて同じ数倍しても曲面は変わらないので、重みを初めの重み `w[0][0]` で割ってから対数を取る（そのまま
    /// 対数を取ると、とても小さい重みや大きい重みでは対数の値が大きく、差の丸めが大きくなる）。割った値が 0 や
    /// 無限大になるほど重みの大きさが離れていれば、ずれを無限大とする（曲線としない）。
    fn weight_spread(&self) -> T {
        if self.weights.as_slice().is_none() {
            return T::ZERO;
        }
        let corner = self.weights.weight(0);
        let mut logs = Vec::with_capacity(self.u_count * self.v_count);
        for index in 0..self.u_count * self.v_count {
            let ratio = self.weights.weight(index) / corner;
            if !(ratio.is_finite() && ratio > T::ZERO) {
                return T::INFINITY;
            }
            logs.push(ratio.ln());
        }
        let log = |u: usize, v: usize| logs[u * self.v_count + v];
        (0..self.u_count)
            .flat_map(|u| (0..self.v_count).map(move |v| (u, v)))
            .fold(T::ZERO, |spread, (u, v)| {
                spread.max(((log(u, v) - log(u, 0)) - log(0, v)).abs())
            })
    }

    /// u の番号 `index` の制御点の列（`fixed_u` が偽なら、v の番号 `index` の列）が、列の初めの制御点から
    /// `distance_tolerance` の中に集まれば、その点
    fn collapsed_row(
        &self,
        fixed_u: bool,
        index: usize,
        distance_tolerance: T,
    ) -> Option<Point3D<T>> {
        let (first, reach) = self.row_reach(fixed_u, index)?;
        (reach <= distance_tolerance).then_some(first)
    }

    /// u の番号 `index` の制御点の列（`fixed_u` が偽なら、v の番号 `index` の列）の初めの制御点と、列の中の
    /// 制御点の、そこからの距離の最大
    fn row_reach(&self, fixed_u: bool, index: usize) -> Option<(Point3D<T>, T)> {
        let point = |other: usize| {
            if fixed_u {
                self.control_point(index, other)
            } else {
                self.control_point(other, index)
            }
        };
        let count = if fixed_u { self.v_count } else { self.u_count };
        let first = point(0)?;
        (1..count).try_fold((first, T::ZERO), |(first, reach), other| {
            point(other).map(|at| (first, reach.max(at.distance_to(first))))
        })
    }
}
