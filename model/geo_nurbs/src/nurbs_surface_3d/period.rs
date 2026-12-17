//! `NurbsSurface3D` の周期（u・v の向きに折れずに閉じた曲面）

use crate::NurbsSurface3D;
use geo_contracts::{Angle, NurbsSurface3DProperties, Scalar};

/// 閉じ方を確かめるとき、もう一方の向きのノットの区間 1 つを分ける数
const SEAM_SAMPLES_PER_SPAN: u32 = 4;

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
    /// - v の定義域をノットの区間ごとに分けた点で、u の両端の線の点の距離が `distance_tolerance` 以下で、
    ///   法線の角が `angle_tolerance` 以下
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
        let at = |parameter: T, other: T| {
            if along_u {
                (parameter, other)
            } else {
                (other, parameter)
            }
        };
        let angle_limit = angle_tolerance.to_radians();
        span_ends.windows(2).all(|span| {
            (0..=SEAM_SAMPLES_PER_SPAN).all(|step| {
                let fraction = T::from_f64(f64::from(step) / f64::from(SEAM_SAMPLES_PER_SPAN));
                let other = span[0] + (span[1] - span[0]) * fraction;
                let (low, high) = (at(start, other), at(end, other));
                let points = (
                    self.point_and_partials(low.0, low.1).0,
                    self.point_and_partials(high.0, high.1).0,
                );
                // 周期を持たせた曲面でも両端の線を比べるため、折り返さずに評価する
                let normals = (
                    self.normal_in_domain(low.0, low.1),
                    self.normal_in_domain(high.0, high.1),
                );
                let (Some(low_normal), Some(high_normal)) = normals else {
                    return false;
                };
                // 角は、内積と外積の大きさから求める（小さい角でも、cos のように 1 に丸まらない）
                let (low_normal, high_normal) = (low_normal.as_vector(), high_normal.as_vector());
                let angle = low_normal
                    .cross(high_normal)
                    .length()
                    .atan2(low_normal.dot(high_normal));
                points.0.distance_to(points.1) <= distance_tolerance && angle <= angle_limit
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
