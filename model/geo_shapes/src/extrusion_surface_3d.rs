//! 押し出しの面（元の曲線を、押し出しのベクトルの向きに動かした曲面）
//!
//! σ(u, v) = C(u) + v V。u は元の曲線のパラメータ、v は押し出しのベクトル V の長さを 1 とする量。法線は
//! ∂u × ∂v = C′(u) × V の向き。

use crate::CurveRef;
use geo_contracts::{InfiniteLine3DEvaluation, Scalar, default_parallel_cross_error_tolerance};
use geo_core::{Direction3D, Point3D, Vector3D};
use geo_nurbs::constants::NEWTON_MAX_ITER;

/// 押し出しの面
#[derive(Debug, Clone)]
pub struct ExtrusionSurface3D<T: Scalar> {
    curve: CurveRef<T>,
    extrusion: Vector3D<T>,
    /// u に周期（元の NURBS 曲線の定義域の長さ）を持つか
    u_periodic: bool,
}

impl<T: Scalar> ExtrusionSurface3D<T> {
    /// 元の曲線 `curve` を、押し出しのベクトル `extrusion` の向きに動かした面（ベクトルが有限の値でないか 0 なら
    /// `None`）
    ///
    /// 押し出しのベクトルが曲線の接線と平行になる点（縮退する点）があるかは確かめない。
    pub fn new(curve: CurveRef<T>, extrusion: Vector3D<T>) -> Option<Self> {
        let finite =
            extrusion.x().is_finite() && extrusion.y().is_finite() && extrusion.z().is_finite();
        (finite && extrusion.length() > T::ZERO).then_some(Self {
            curve,
            extrusion,
            u_periodic: false,
        })
    }

    /// u に周期（元の曲線の定義域の長さ）を持たせた面（元の曲線が NURBS 曲線でなければ `None`）
    ///
    /// 元の曲線が折れずに閉じているかは確かめない（`NurbsCurve3D::closed_without_crease` で確かめた曲線の面に
    /// 持たせる）。周期を持たせると、点・法線は u を定義域に折り返して評価し、点の (u, v) を詰める処理は u を
    /// 定義域に収めない。
    pub fn with_u_period(self) -> Option<Self> {
        matches!(self.curve, CurveRef::Nurbs(_)).then_some(Self {
            u_periodic: true,
            ..self
        })
    }

    /// 元の曲線
    pub fn curve(&self) -> &CurveRef<T> {
        &self.curve
    }

    /// 押し出しのベクトル（向きと長さ）
    pub fn extrusion(&self) -> Vector3D<T> {
        self.extrusion
    }

    /// パラメータ (u, v) の点（元の曲線が周期を持たない NURBS 曲線で、u が定義域の外なら `None`）
    pub fn point_at_uv(&self, u: T, v: T) -> Option<Point3D<T>> {
        let u = self.inside_domain(u)?;
        Some(self.curve.point_at_parameter(u) + self.extrusion * v)
    }

    /// パラメータ (u, v) の法線（∂u × ∂v の向きの単位ベクトル。押し出しのベクトルが曲線の接線と平行な点や、
    /// u が定義域の外では `None`）
    pub fn normal_at_uv(&self, u: T, _v: T) -> Option<Direction3D<T>> {
        let partial_u = self.curve.derivative_at_parameter(self.inside_domain(u)?);
        let cross = partial_u.cross(self.extrusion);
        if cross.length()
            <= default_parallel_cross_error_tolerance::<T>()
                * partial_u.length()
                * self.extrusion.length()
        {
            return None;
        }
        Direction3D::from_vector(cross)
    }

    /// u・v の周期（u は元の曲線の周期か、周期を持たせた面では元の曲線の定義域の長さ。v には周期がない）
    pub fn periods(&self) -> (Option<T>, Option<T>) {
        let u = if self.u_periodic {
            self.curve
                .parameter_domain()
                .map(|(u_start, u_end)| u_end - u_start)
        } else {
            self.curve.period()
        };
        (u, None)
    }

    /// 点 `point` に近い曲面の上の点の (u, v)（`start` から、ガウス・ニュートン法で詰める局所的な最近点）
    ///
    /// 止め方は NURBS 曲面の `parameter_for_point_from` と同じ。1 回に動く量を曲面の上の長さにした値が
    /// `tolerance` 以下になるか、繰り返しの上限で止める。元の曲線が周期を持たない NURBS 曲線なら、u を定義域に
    /// 収める（円・楕円と周期を持たせた面の u と、v には限りがないので収めない）。偏導関数が平行な点では、u だけを動かす。`start` が有限の値でないか、
    /// 詰める途中で u が有限の値でなくなれば `None`。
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
            CurveRef::Nurbs(_) if !self.u_periodic => self.curve.parameter_domain(),
            _ => None,
        };
        let clamp = |u: T| domain.map_or(u, |(u_start, u_end)| u.max(u_start).min(u_end));
        let (mut u, mut v) = (clamp(start.0), start.1);
        let partial_v = self.extrusion;
        let vv = partial_v.dot(partial_v);
        let parallel = default_parallel_cross_error_tolerance::<T>();
        for _ in 0..NEWTON_MAX_ITER {
            // 周期を持たせた面では、u を定義域に折り返して曲線を評価する（ほかの面の u は収めてある）
            let at = self.inside_domain(u)?;
            let partial_u = self.curve.derivative_at_parameter(at);
            let offset = point - (self.curve.point_at_parameter(at) + partial_v * v);
            let uu = partial_u.dot(partial_u);
            let cross = partial_u.cross(partial_v);
            let (du, dv) = if cross.length() > parallel * partial_u.length() * partial_v.length() {
                // 点のずれを ∂u と ∂v の組で表す（|∂u × ∂v|² で割る式。内積の差で割ると、桁落ちで 0 になる）
                let area = cross.dot(cross);
                (
                    offset.cross(partial_v).dot(cross) / area,
                    partial_u.cross(offset).dot(cross) / area,
                )
            } else if uu > T::ZERO {
                (partial_u.dot(offset) / uu, T::ZERO)
            } else {
                (T::ZERO, partial_v.dot(offset) / vv)
            };
            let next_u = clamp(u + du);
            // u を定義域に収めたときは、収めた u で、点を V の向きに写して v を決める
            let dv = if next_u == u + du {
                dv
            } else {
                let offset = point
                    - (self.curve.point_at_parameter(self.inside_domain(next_u)?) + partial_v * v);
                partial_v.dot(offset) / vv
            };
            let moved = (partial_u * (next_u - u) + partial_v * dv).length();
            (u, v) = (next_u, v + dv);
            if moved <= tolerance {
                break;
            }
        }
        Some((u, v))
    }

    /// 点 `point` の (u, v) を詰める初めの点
    ///
    /// 元の曲線の定義域を `segments` に分けた u（両端を含む）ごとに、v を (P − C(u))·V / (V·V) とし、点に最も
    /// 近いもの。元の曲線が直線なら、点を直線に写した u から決める。
    pub fn initial_parameter_for_point(
        &self,
        point: Point3D<T>,
        segments: usize,
    ) -> Option<(T, T)> {
        let v_of = |u: T| {
            (point - self.curve.point_at_parameter(u)).dot(self.extrusion)
                / self.extrusion.dot(self.extrusion)
        };
        let Some((u_start, u_end)) = self.curve.parameter_domain() else {
            let CurveRef::Line(line) = &self.curve else {
                return None;
            };
            let u = line.parameter_for_point(point);
            return Some((u, v_of(u)));
        };
        let segments = segments.max(1);
        let mut best: Option<(T, (T, T))> = None;
        for index in 0..=segments {
            let u = u_start + (u_end - u_start) * T::from_f64(index as f64 / segments as f64);
            let v = v_of(u);
            let distance = point.distance_to(self.point_at_uv(u, v)?);
            if best.is_none_or(|(nearest, _)| distance < nearest) {
                best = Some((distance, (u, v)));
            }
        }
        best.map(|(_, uv)| uv)
    }

    /// u を元の曲線の定義域に収めた値（NURBS 曲線の定義域の端のわずかなはみ出しより外なら `None`。周期を
    /// 持たせた面では、u を定義域に折り返す。円・楕円・直線は、そのまま）
    fn inside_domain(&self, u: T) -> Option<T> {
        if !u.is_finite() {
            return None;
        }
        match &self.curve {
            CurveRef::Nurbs(_) if self.u_periodic => {
                let (u_start, u_end) = self.curve.parameter_domain()?;
                let (period, offset) = (u_end - u_start, u - u_start);
                let wrapped = u_start + (offset - (offset / period).floor() * period);
                // 折り返しの丸めで、定義域の端をわずかに越えることがある（u が周期に比べて大きいほど、越える量は
                // 大きい）
                Some(wrapped.max(u_start).min(u_end))
            }
            CurveRef::Nurbs(_) => {
                let (u_start, u_end) = self.curve.parameter_domain()?;
                let tolerance = CurveRef::<T>::nurbs_parameter_tolerance_for_domain(u_start, u_end);
                (u >= u_start - tolerance && u <= u_end + tolerance)
                    .then(|| u.max(u_start).min(u_end))
            }
            _ => Some(u),
        }
    }
}

#[cfg(test)]
mod tests;
