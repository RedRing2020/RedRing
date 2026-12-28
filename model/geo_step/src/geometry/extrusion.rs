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

use super::bezier::{
    Homogeneous, bezier_segments, hull_distance_lower_bound, split, spread, tangent_numerator,
};
use geo_contracts::{Circle3DProperties, Ellipse3DProperties, InfiniteLine3DProperties};
use geo_core::Vector3D;
use geo_shapes::CurveRef;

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
        if spread(&crosses) <= scale {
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

#[cfg(test)]
mod tests;
