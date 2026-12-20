//! `NurbsSurface3D` の、1 点につぶれた辺（縮退パッチ）

use crate::NurbsSurface3D;
use analysis::consts::numerical::ROUNDING_EPSILON_FACTOR;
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

    /// 1 つの向きの線（u を決めた線か、v を決めた線）が、どれも 1 点につぶれるか（曲面が曲線になり、面積がない）
    ///
    /// u を決めた制御点の列が、どの u でも `distance_tolerance` の中に集まり、重みが u だけの値と v だけの値の
    /// 積（`w[i][j] = a[i] * b[j]`）なら、u を決めた線は、どれも 1 点につぶれる（v も同じ）。重みが積でなければ、
    /// u を決めた線の上の点は、列ごとの点を v で変わる割合で混ぜた点になり、1 点につぶれない。
    #[must_use]
    pub fn collapses_to_curve(&self, distance_tolerance: T) -> bool {
        self.weights_are_a_product()
            && ((0..self.u_count).all(|index| {
                self.collapsed_row(true, index, distance_tolerance)
                    .is_some()
            }) || (0..self.v_count).all(|index| {
                self.collapsed_row(false, index, distance_tolerance)
                    .is_some()
            }))
    }

    /// 重みが、u だけの値と v だけの値の積か（どの `ln w[i][j] - ln w[i][0]` も、丸めの範囲で
    /// `ln w[0][j] - ln w[0][0]`）
    ///
    /// 重みどうしの積や比は、重みの大きさが離れていると 0 や無限大になるので、対数の差で比べる（重みは正なので、
    /// 対数はどれも有限）。
    fn weights_are_a_product(&self) -> bool {
        if self.weights.as_slice().is_none() {
            return true;
        }
        let log = |u: usize, v: usize| self.weights.weight(u * self.v_count + v).ln();
        let rounding = T::EPSILON * T::from_f64(ROUNDING_EPSILON_FACTOR);
        let corner = log(0, 0);
        (0..self.u_count).all(|u| {
            (0..self.v_count).all(|v| {
                let logs = [log(u, v), log(u, 0), log(0, v), corner];
                let scale = logs.iter().fold(T::ONE, |sum, value| sum + value.abs());
                ((logs[0] - logs[1]) - (logs[2] - logs[3])).abs() <= rounding * scale
            })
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
        let point = |other: usize| {
            if fixed_u {
                self.control_point(index, other)
            } else {
                self.control_point(other, index)
            }
        };
        let count = if fixed_u { self.v_count } else { self.u_count };
        let first = point(0)?;
        (1..count)
            .all(|other| point(other).is_some_and(|at| at.distance_to(first) <= distance_tolerance))
            .then_some(first)
    }
}
