//! 回転の面（元の曲線を、軸のまわりに回した曲面）
//!
//! σ(u, v) = A + R(u)(C(v) − A)。A は軸の点、R(u) は軸の向き k のまわりの角度 u の回転（右ねじの向き）、u = 0 は
//! 元の曲線、v は元の曲線のパラメータ。偏導関数は ∂u = k × (σ − A)、∂v = R(u) C′(v) で、法線は
//! ∂u × ∂v = R(u)((k × (C(v) − A)) × C′(v)) の向き。

use crate::CurveRef;
use geo_contracts::{Scalar, default_parallel_cross_error_tolerance};
use geo_core::{Direction3D, Point3D, Vector3D};
use geo_nurbs::constants::NEWTON_MAX_ITER;

/// 回転の面
#[derive(Debug, Clone)]
pub struct RevolutionSurface3D<T: Scalar> {
    curve: CurveRef<T>,
    axis_point: Point3D<T>,
    axis: Direction3D<T>,
    /// v に周期（元の NURBS 曲線の定義域の長さ）を持つか
    v_periodic: bool,
}

impl<T: Scalar> RevolutionSurface3D<T> {
    /// 元の曲線 `curve` を、点 `axis_point` を通る向き `axis` の軸のまわりに回した面（軸の点が有限の値でないか、
    /// 元の曲線が直線（円柱・円錐・回転の双曲面になり、定義域に限りがない）なら `None`）
    ///
    /// 元の曲線が軸に触れるか・接線が回す向きと平行になる点（縮退する点）があるかは確かめない。
    pub fn new(curve: CurveRef<T>, axis_point: Point3D<T>, axis: Direction3D<T>) -> Option<Self> {
        let finite =
            axis_point.x().is_finite() && axis_point.y().is_finite() && axis_point.z().is_finite();
        (finite && !matches!(curve, CurveRef::Line(_))).then_some(Self {
            curve,
            axis_point,
            axis,
            v_periodic: false,
        })
    }

    /// v に周期（元の曲線の定義域の長さ）を持たせた面（元の曲線が NURBS 曲線でなければ `None`）
    ///
    /// 元の曲線が折れずに閉じているかは確かめない（`NurbsCurve3D::closed_without_crease` で確かめた曲線の面に
    /// 持たせる）。周期を持たせると、点・法線は v を定義域に折り返して評価し、点の (u, v) を詰める処理は v を
    /// 定義域に収めない。
    pub fn with_v_period(self) -> Option<Self> {
        matches!(self.curve, CurveRef::Nurbs(_)).then_some(Self {
            v_periodic: true,
            ..self
        })
    }

    /// 元の曲線
    pub fn curve(&self) -> &CurveRef<T> {
        &self.curve
    }

    /// 軸の点
    pub fn axis_point(&self) -> Point3D<T> {
        self.axis_point
    }

    /// 軸の向き
    pub fn axis(&self) -> Direction3D<T> {
        self.axis
    }

    /// パラメータ (u, v) の点（元の曲線が周期を持たない NURBS 曲線で、v が定義域の外なら `None`）
    pub fn point_at_uv(&self, u: T, v: T) -> Option<Point3D<T>> {
        if !u.is_finite() {
            return None;
        }
        let v = self.inside_domain(v)?;
        Some(self.axis_point + self.rotate(self.curve.point_at_parameter(v) - self.axis_point, u))
    }

    /// パラメータ (u, v) の法線（∂u × ∂v の向きの単位ベクトル。元の曲線の点が軸の上にある点・接線が回す向きと
    /// 平行な点・v が定義域の外では `None`）
    pub fn normal_at_uv(&self, u: T, v: T) -> Option<Direction3D<T>> {
        if !u.is_finite() {
            return None;
        }
        let v = self.inside_domain(v)?;
        let around = self
            .axis
            .as_vector()
            .cross(self.curve.point_at_parameter(v) - self.axis_point);
        let tangent = self.curve.derivative_at_parameter(v);
        let cross = around.cross(tangent);
        if cross.length()
            <= default_parallel_cross_error_tolerance::<T>() * around.length() * tangent.length()
        {
            return None;
        }
        Direction3D::from_vector(self.rotate(cross, u))
    }

    /// u・v の周期（u は 2π。v は元の曲線の周期か、周期を持たせた面では元の曲線の定義域の長さ）
    pub fn periods(&self) -> (Option<T>, Option<T>) {
        let v = if self.v_periodic {
            self.curve
                .parameter_domain()
                .map(|(v_start, v_end)| v_end - v_start)
        } else {
            self.curve.period()
        };
        (Some(T::TAU), v)
    }

    /// 点 `point` に近い曲面の上の点の (u, v)（`start` から、ガウス・ニュートン法で詰める局所的な最近点）
    ///
    /// 止め方は押し出しの面の `parameter_for_point_from` と同じ。元の曲線が周期を持たない NURBS 曲線なら、v を
    /// 定義域に収める（u と、円・楕円と周期を持たせた面の v は収めない）。偏導関数が平行な点では、動かせる向き
    /// だけを動かす。`start` が有限の値でないか、詰める途中で v が有限の値でなくなれば `None`。
    pub fn parameter_for_point_from(
        &self,
        point: Point3D<T>,
        start: (T, T),
        tolerance: T,
    ) -> Option<(T, T)> {
        if !(start.0.is_finite() && start.1.is_finite()) {
            return None;
        }
        let domain = match self.curve {
            CurveRef::Nurbs(_) if !self.v_periodic => self.curve.parameter_domain(),
            _ => None,
        };
        let clamp = |v: T| domain.map_or(v, |(v_start, v_end)| v.max(v_start).min(v_end));
        let (mut u, mut v) = (start.0, clamp(start.1));
        let parallel = default_parallel_cross_error_tolerance::<T>();
        for _ in 0..NEWTON_MAX_ITER {
            let (at, partial_u, partial_v) = self.point_and_partials(u, v)?;
            let offset = point - at;
            let cross = partial_u.cross(partial_v);
            let (uu, vv) = (partial_u.dot(partial_u), partial_v.dot(partial_v));
            let (du, dv) = if cross.length() > parallel * partial_u.length() * partial_v.length() {
                // 点のずれを ∂u と ∂v の組で表す（|∂u × ∂v|² で割る式。内積の差で割ると、桁落ちで 0 になる）
                let area = cross.dot(cross);
                (
                    offset.cross(partial_v).dot(cross) / area,
                    partial_u.cross(offset).dot(cross) / area,
                )
            } else if vv > T::ZERO {
                (T::ZERO, partial_v.dot(offset) / vv)
            } else if uu > T::ZERO {
                (partial_u.dot(offset) / uu, T::ZERO)
            } else {
                break;
            };
            let next_v = clamp(v + dv);
            // v を定義域に収めたときは、収めた v で、点を ∂u の向きに写して u を決める
            let du = if next_v == v + dv || uu <= T::ZERO {
                du
            } else {
                let (at, partial_u, _) = self.point_and_partials(u, next_v)?;
                partial_u.dot(point - at) / partial_u.dot(partial_u)
            };
            let moved = (partial_u * du + partial_v * (next_v - v)).length();
            (u, v) = (u + du, next_v);
            if !u.is_finite() {
                return None;
            }
            if moved <= tolerance {
                break;
            }
        }
        Some((u, v))
    }

    /// 点 `point` の (u, v) を詰める初めの点
    ///
    /// 元の曲線の定義域を `segments` に分けた v（両端を含む）ごとに、u を、軸のまわりの元の曲線の点から点までの
    /// 角度とし、点に最も近いもの。
    pub fn initial_parameter_for_point(
        &self,
        point: Point3D<T>,
        segments: usize,
    ) -> Option<(T, T)> {
        let (v_start, v_end) = self.curve.parameter_domain()?;
        let k = self.axis.as_vector();
        let radial = |offset: Vector3D<T>| offset - k * offset.dot(k);
        let target = radial(point - self.axis_point);
        let segments = segments.max(1);
        let mut best: Option<(T, (T, T))> = None;
        for index in 0..=segments {
            let v = v_start + (v_end - v_start) * T::from_f64(index as f64 / segments as f64);
            let source = radial(self.curve.point_at_parameter(v) - self.axis_point);
            let u = source.cross(target).dot(k).atan2(source.dot(target));
            let distance = point.distance_to(self.point_at_uv(u, v)?);
            if best.is_none_or(|(nearest, _)| distance < nearest) {
                best = Some((distance, (u, v)));
            }
        }
        best.map(|(_, uv)| uv)
    }

    /// パラメータ (u, v) の点と、偏導関数 ∂u・∂v（v が定義域の外なら `None`）
    fn point_and_partials(&self, u: T, v: T) -> Option<(Point3D<T>, Vector3D<T>, Vector3D<T>)> {
        let v = self.inside_domain(v)?;
        let offset = self.rotate(self.curve.point_at_parameter(v) - self.axis_point, u);
        let partial_u = self.axis.as_vector().cross(offset);
        let partial_v = self.rotate(self.curve.derivative_at_parameter(v), u);
        Some((self.axis_point + offset, partial_u, partial_v))
    }

    /// ベクトル `vector` を、軸の向きのまわりに角度 `angle` だけ回したもの（ロドリゲスの回転の式）
    fn rotate(&self, vector: Vector3D<T>, angle: T) -> Vector3D<T> {
        let k = self.axis.as_vector();
        let (sin, cos) = (angle.sin(), angle.cos());
        vector * cos + k.cross(vector) * sin + k * (k.dot(vector) * (T::ONE - cos))
    }

    /// v を元の曲線の定義域に収めた値（NURBS 曲線の定義域の端のわずかなはみ出しより外なら `None`。周期を
    /// 持たせた面では、v を定義域に折り返す。円・楕円は、そのまま）
    fn inside_domain(&self, v: T) -> Option<T> {
        self.curve.inside_domain(v, self.v_periodic)
    }
}

#[cfg(test)]
mod tests;
