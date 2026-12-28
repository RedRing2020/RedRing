//! 回転の面の縮退の確かめ（設計: BREP_AND_STEP_IMPORT_DESIGN.md 7.2.4）
//!
//! 元の曲線が軸に触れる点（∂u = k × (C − A) が 0 になる点）と、曲線の接線が回す向き（軸のまわりの円の向き）と
//! 平行になる点（∂u × ∂v が 0 になる点）があれば、縮退するとする。面の範囲は曲面を作るときには分からないので、
//! 元の曲線の定義域の全体で確かめる。元の曲線の端が軸の上にある面（極）は、ここに来る前に外す。
//!
//! 元の曲線を Bezier（重みを掛けた制御点）に分け（NURBS 曲線はノットの挿入、円・楕円は 1/4 周ごとの正確な有理
//! 2 次の Bezier）、区間ごとに下界を求める。
//!
//! - 軸との接触: 重みが正なら、曲線は制御点の凸包の中にある。制御点を軸に垂直な平面に写した凸包と軸の距離の
//!   下界が、距離の許容誤差を超えれば、区間は軸に触れない
//! - 回す向きとの平行: C = p / w（p は重みを掛けた点、w は重み）とすると、k × (C − A) = a / w
//!   （a = k × (p − A w)）、C′ = N / w²（N = p′w − p w′）なので、2 つの向きの角の正弦は |a × N| / (|a| |N|) で、
//!   w によらない。a × N は Bezier の積として正確に Bezier になり、その制御点の凸包を 0 から分けた距離を |a × N|
//!   の下界、制御点の大きさの最大を |a|・|N| の上界とし、正弦の下界を角度の許容誤差と比べる
//!
//! 決まらなければ、区間を 2 つに分けて（de Casteljau の分割）繰り返す。区間を囲む範囲（写した制御点どうし、
//! または a × N の制御点どうしの距離の最大）が許容誤差の大きさまで小さくなっても決まらない区間と、丸め誤差の幅
//! まで分けても制御点が変わらない区間は、縮退するとする（区間の中の点を選んで決めると、縮退する所から外れた点
//! で見落とすため）。

use super::bezier::{
    Homogeneous, bezier_segments, cross_product, hull_distance_lower_bound, quarter_arcs, split,
    spread, tangent_numerator,
};
use geo_contracts::{Circle3DProperties, Ellipse3DProperties};
use geo_core::{Point3D, Vector3D};
use geo_shapes::CurveRef;

/// 元の曲線 `curve` を、点 `axis_point` を通る単位の向き `axis` の軸のまわりに回した面が縮退するか（`distance`
/// は軸に触れるとみなす距離、`angle` は平行とみなす角度の許容誤差。決まらなければ、縮退するとする）
///
/// 直線は扱わない（縮退するとする。直線を回した面は、円柱・円錐として読む）。
pub(super) fn degenerates(
    curve: &CurveRef<f64>,
    axis_point: Point3D<f64>,
    axis: Vector3D<f64>,
    distance: f64,
    angle: f64,
) -> bool {
    let origin = Vector3D::new(axis_point.x(), axis_point.y(), axis_point.z());
    let segments = match curve {
        CurveRef::Line(_) => return true,
        CurveRef::Circle(circle) => {
            let x = circle.ref_direction().as_vector() * circle.radius();
            let y = circle
                .axis()
                .as_vector()
                .cross(circle.ref_direction().as_vector())
                * circle.radius();
            quarter_arcs(vector_of(circle.center()), x, y)
        }
        CurveRef::Ellipse(ellipse) => quarter_arcs(
            vector_of(ellipse.center()),
            ellipse.major_axis_direction().as_vector() * ellipse.semi_major_axis(),
            ellipse.minor_axis_direction().as_vector() * ellipse.semi_minor_axis(),
        ),
        CurveRef::Nurbs(nurbs) => match bezier_segments(nurbs) {
            Some(segments) => segments,
            None => return true,
        },
    };
    let axis_frame = Axis {
        origin,
        axis,
        distance,
        angle,
    };
    segments
        .iter()
        .any(|segment| axis_frame.segment_degenerates(segment))
}

/// 点 `point` の位置のベクトル
fn vector_of(point: Point3D<f64>) -> Vector3D<f64> {
    Vector3D::new(point.x(), point.y(), point.z())
}

/// 回転の軸と、確かめの許容誤差
struct Axis {
    origin: Vector3D<f64>,
    axis: Vector3D<f64>,
    distance: f64,
    angle: f64,
}

impl Axis {
    /// Bezier の区間 `segment`（重みを掛けた制御点）に、軸に触れる点か、接線が回す向きと平行になる点があるか
    fn segment_degenerates(&self, segment: &[Homogeneous]) -> bool {
        let mut pending = vec![segment.to_vec()];
        while let Some(segment) = pending.pop() {
            match self.touches_axis(&segment) {
                Some(true) => return true,
                Some(false) => match self.turns_along(&segment) {
                    Some(true) => return true,
                    Some(false) => continue,
                    None => {}
                },
                None => {}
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

    /// 区間が軸に触れるか（触れない: `Some(false)`、区間を囲む範囲が距離の許容誤差まで小さくなっても離れていると
    /// 言えない: `Some(true)`、決まらない: `None`）
    fn touches_axis(&self, segment: &[Homogeneous]) -> Option<bool> {
        let projected: Vec<Vector3D<f64>> = segment
            .iter()
            .map(|h| {
                let offset = h.point * (1.0 / h.weight) - self.origin;
                offset - self.axis * offset.dot(self.axis)
            })
            .collect();
        if hull_distance_lower_bound(&projected) > self.distance {
            return Some(false);
        }
        (spread(&projected) <= self.distance).then_some(true)
    }

    /// 区間の接線が回す向きと平行から角度の許容誤差以内になる点があるか（`touches_axis` と同じ形で返す）
    fn turns_along(&self, segment: &[Homogeneous]) -> Option<bool> {
        let around: Vec<Vector3D<f64>> = segment
            .iter()
            .map(|h| self.axis.cross(h.point - self.origin * h.weight))
            .collect();
        let numerator = tangent_numerator(segment);
        let upper = |vectors: &[Vector3D<f64>]| {
            vectors
                .iter()
                .map(|vector| vector.length())
                .fold(0.0, f64::max)
        };
        let (around_upper, numerator_upper) = (upper(&around), upper(&numerator));
        // 接線か回す向きが区間の全体で 0
        if around_upper <= 0.0 || numerator_upper <= 0.0 {
            return Some(true);
        }
        let scale = self.angle * around_upper * numerator_upper;
        let crosses = cross_product(&around, &numerator);
        if hull_distance_lower_bound(&crosses) > scale {
            return Some(false);
        }
        (spread(&crosses) <= scale).then_some(true)
    }
}

#[cfg(test)]
mod tests;
