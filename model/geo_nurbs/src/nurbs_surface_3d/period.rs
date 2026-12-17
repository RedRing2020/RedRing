//! `NurbsSurface3D` の周期（u・v の向きに折れずに閉じた曲面）

use crate::NurbsSurface3D;
use geo_contracts::{
    Angle, NurbsSurface3DProperties, Scalar, default_parallel_cross_error_tolerance,
};
use geo_core::Vector3D;

/// 閉じ方を確かめるとき、もう一方の向きのノットの区間 1 つを、その向きの次数の何倍に分けるか
///
/// 区間の中では、両端の線の法線（偏導関数の外積）の外積は、次数で決まる次数の多項式（有理の曲面は分母を
/// 払った多項式）になる。その次数（有理の曲面でも、もう一方の向きの次数の 8 倍以下）より多くの点で両端の
/// 法線がそろえば、区間の中のどこでもそろう。
const SEAM_SAMPLES_PER_DEGREE: u32 = 8;

impl<T: Scalar> NurbsSurface3D<T> {
    /// u・v の向きに周期を持たせた曲面（`u`・`v` が真の向きに持たせる。周期は定義域の幅）
    ///
    /// 曲面がその向きに折れずに閉じているかは確かめない（`closed_without_crease` で確かめた向きに持たせる）。
    /// 周期のある向きでは、点・法線を、パラメータを周期で折り返して評価し、点の (u, v) を詰める処理は
    /// パラメータを定義域に収めない。
    #[must_use]
    pub fn with_periods(mut self, u: bool, v: bool) -> Self {
        self.periodic = (u, v);
        self
    }

    /// u・v の周期（定義域の幅。周期を持たせていない向きは `None`）
    #[must_use]
    pub fn periods(&self) -> (Option<T>, Option<T>) {
        let ((u_start, u_end), (v_start, v_end)) = self.parameter_domain();
        (
            self.periodic.0.then(|| u_end - u_start),
            self.periodic.1.then(|| v_end - v_start),
        )
    }

    /// u・v の向きに、折れずに閉じているか
    ///
    /// u の向きでは、次のすべてを満たすとき閉じているとする（v も同じ）。
    ///
    /// - v の制御点の列ごとに、u の両端の制御点の距離が `distance_tolerance` 以下で、端の 2 つの制御点の
    ///   距離が `distance_tolerance` より大きい（端の線が 1 点に縮んだ辺のある曲面は、閉じていないとする）
    /// - v の定義域のノットの区間を、v の次数の 8 倍に分けた点で、u の両端の線の点の距離が
    ///   `distance_tolerance` 以下で、法線の角が `angle_tolerance` 以下。法線は偏導関数の外積で、曲面の
    ///   大きさによらずに求める（偏導関数が 0 か平行で法線が決まらない点があれば、閉じていないとする）
    ///
    /// 接線の大きさ（パラメータの速さ）は比べない。両端の線の上の点・法線が同じなら、違うのは両側の偏導関数の
    /// 大きさだけになる。
    #[must_use]
    pub fn closed_without_crease(
        &self,
        distance_tolerance: T,
        angle_tolerance: Angle<T>,
    ) -> (bool, bool) {
        (
            self.closed_along(true, distance_tolerance, angle_tolerance),
            self.closed_along(false, distance_tolerance, angle_tolerance),
        )
    }

    /// u の向き（`along_u` が偽なら v の向き）に折れずに閉じているか
    fn closed_along(
        &self,
        along_u: bool,
        distance_tolerance: T,
        angle_tolerance: Angle<T>,
    ) -> bool {
        let (count, other_count) = if along_u {
            (self.u_count, self.v_count)
        } else {
            (self.v_count, self.u_count)
        };
        let control = |index: usize, other: usize| {
            if along_u {
                self.control_point(index, other)
            } else {
                self.control_point(other, index)
            }
        };
        // 制御点が 1 列だけの向きは、両端の線が同じ 1 本の線なので、閉じた曲面にならない
        if count < 2 {
            return false;
        }
        let rows_close = (0..other_count).all(|other| {
            let points = [0, 1, count - 2, count - 1].map(|index| control(index, other));
            let [Some(first), Some(second), Some(before_last), Some(last)] = points else {
                return false;
            };
            first.distance_to(last) <= distance_tolerance
                && first.distance_to(second) > distance_tolerance
                && before_last.distance_to(last) > distance_tolerance
        });
        if !rows_close {
            return false;
        }

        let ((u_start, u_end), (v_start, v_end)) = self.parameter_domain();
        let (start, end) = if along_u {
            (u_start, u_end)
        } else {
            (v_start, v_end)
        };
        let (knots, degree) = if along_u {
            (self.v_knots(), self.v_degree)
        } else {
            (self.u_knots(), self.u_degree)
        };
        let span_ends = &knots[degree..knots.len() - degree];
        let samples = u32::try_from(degree.max(1)).map_or(u32::MAX, |degree| {
            degree.saturating_mul(SEAM_SAMPLES_PER_DEGREE)
        });
        let at = |parameter: T, other: T| {
            if along_u {
                (parameter, other)
            } else {
                (other, parameter)
            }
        };
        let angle_limit = angle_tolerance.to_radians();
        span_ends.windows(2).all(|span| {
            (0..=samples).all(|step| {
                let fraction = T::from_f64(f64::from(step) / f64::from(samples));
                let other = span[0] + (span[1] - span[0]) * fraction;
                let (low, high) = (at(start, other), at(end, other));
                // 周期を持たせた曲面でも両端の線を比べるため、折り返さずに評価する
                let (low_point, low_u, low_v) = self.point_and_partials(low.0, low.1);
                let (high_point, high_u, high_v) = self.point_and_partials(high.0, high.1);
                let (Some(low_normal), Some(high_normal)) =
                    (normal_of(low_u, low_v), normal_of(high_u, high_v))
                else {
                    return false;
                };
                // 角は、内積と外積の大きさから求める（小さい角でも、cos のように 1 に丸まらない）
                let angle = low_normal
                    .cross(high_normal)
                    .length()
                    .atan2(low_normal.dot(high_normal));
                low_point.distance_to(high_point) <= distance_tolerance && angle <= angle_limit
            })
        })
    }

    /// 周期のある向きのパラメータを、周期で折り返して定義域に入れた `(u, v)`（周期のない向きはそのまま）
    pub(super) fn wrapped(&self, u: T, v: T) -> (T, T) {
        let wrap = |t: T, (start, end): (T, T)| {
            let width = end - start;
            let offset = t - start;
            start + (offset - (offset / width).floor() * width)
        };
        let (u_domain, v_domain) = self.parameter_domain();
        (
            if self.periodic.0 {
                wrap(u, u_domain)
            } else {
                u
            },
            if self.periodic.1 {
                wrap(v, v_domain)
            } else {
                v
            },
        )
    }
}

/// 偏導関数の外積の、長さ 1 の法線（偏導関数が 0 か平行なら `None`）
///
/// 偏導関数を長さ 1 にしてから外積をとる。ごく小さい曲面でも、長さの 2 乗が 0 に丸まらず、平行の判定と
/// 法線どうしの角が曲面の大きさによらない。
fn normal_of<T: Scalar>(partial_u: Vector3D<T>, partial_v: Vector3D<T>) -> Option<Vector3D<T>> {
    let normal = unit_of(partial_u)?.cross(unit_of(partial_v)?);
    let length = normal.length();
    (length > default_parallel_cross_error_tolerance::<T>()).then(|| normal / length)
}

/// 長さ 1 のベクトル（0 なら `None`）
///
/// 絶対値の最も大きい成分で割ってから長さを求める（成分がごく小さくても、2 乗が 0 に丸まらない）。
fn unit_of<T: Scalar>(vector: Vector3D<T>) -> Option<Vector3D<T>> {
    let largest = vector.x().abs().max(vector.y().abs()).max(vector.z().abs());
    if largest == T::ZERO {
        return None;
    }
    let scaled = vector / largest;
    Some(scaled / scaled.length())
}
