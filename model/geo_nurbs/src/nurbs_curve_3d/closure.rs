//! `NurbsCurve3D` の閉じ方（両端の点が重なり、両端で折れない曲線）

use crate::NurbsCurve3D;
use geo_contracts::{Angle, NurbsCurve3DProperties, Scalar};

impl<T: Scalar> NurbsCurve3D<T> {
    /// 両端の点が重なり、両端で折れずに閉じているか
    ///
    /// 両端を固定した曲線として、最初と最後の制御点の距離が `distance_tolerance` 以下で、両端の接線（端の 2 つの
    /// 制御点の差。重みが正なので、有理の曲線でも端の接線の向き）の向きの角が `angle_tolerance` 以下のとき、
    /// 閉じているとする。端の 2 つの制御点の距離が `distance_tolerance` 以下の（端の接線が決まらない）曲線は、
    /// 閉じていないとする。
    ///
    /// 接線の大きさ（パラメータの速さ）は比べない。
    #[must_use]
    pub fn closed_without_crease(&self, distance_tolerance: T, angle_tolerance: Angle<T>) -> bool {
        let count = self.control_point_count();
        if count < 3 {
            return false;
        }
        let points = [0, 1, count - 2, count - 1].map(|index| self.control_point(index));
        let [Some(first), Some(second), Some(before_last), Some(last)] = points else {
            return false;
        };
        if first.distance_to(last) > distance_tolerance
            || first.distance_to(second) <= distance_tolerance
            || before_last.distance_to(last) <= distance_tolerance
        {
            return false;
        }
        let (start, end) = (second - first, last - before_last);
        // 角は、内積と外積の大きさから求める（小さい角でも、cos のように 1 に丸まらない）
        let angle = start.cross(end).length().atan2(start.dot(end));
        angle <= angle_tolerance.to_radians()
    }
}
