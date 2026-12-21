//! 縮退パッチの面のループの、ループ単位で決めたパラメータ曲線（`ParameterCurve::collapsed_loop_curves`）

#[cfg(test)]
mod tests;

use super::{Brep, EdgeUse, VertexIndex};
use crate::{LoopUse, LoopVertex, ParameterCurve};
use geo_contracts::Scalar;
use geo_shapes::SurfaceRef;

/// 曲面 `surface` が、縮退パッチ（周期のない、1 点につぶれた辺のある NURBS 曲面）か
pub(super) fn is_collapsed_patch<T: Scalar>(surface: &SurfaceRef<T>) -> bool {
    let SurfaceRef::Nurbs(nurbs) = surface else {
        return false;
    };
    surface.periods() == (None, None)
        && !nurbs
            .collapsed_sides(geo_contracts::default_distance_tolerance::<T>())
            .is_empty()
}

impl<T: Scalar> Brep<T> {
    /// 1 点につぶれた辺のある NURBS 曲面の上のループ `loops` の、使用ごとのパラメータ曲線（ループ単位で決める）
    ///
    /// ほかの曲面では `None`（ループごとに、今までどおり作る）。つなぎ目がすべてつながる組み合わせのないループが
    /// あるか、選んだ組み合わせのずれが目安（稜線の許容誤差の半分）を超えるか、つなぎ目が (u, v) でつながらない
    /// ときも `None`。
    pub(super) fn collapsed_patch_curves(
        &self,
        surface: &SurfaceRef<T>,
        same_sense: bool,
        loops: &[Vec<EdgeUse>],
    ) -> Option<Vec<Vec<ParameterCurve<T>>>> {
        let vertex = |index: VertexIndex| LoopVertex {
            key: index.0 as u64,
            point: self.vertex(index).point,
            tolerance: self.vertex(index).tolerance,
        };
        let loop_uses: Vec<Vec<LoopUse<'_, T>>> = loops
            .iter()
            .map(|uses| {
                uses.iter()
                    .map(|&edge_use| {
                        let edge = self.edge(edge_use.edge);
                        LoopUse {
                            curve: &edge.curve,
                            range: edge.parameter_range,
                            forward: edge_use.forward,
                            tolerance: edge.tolerance,
                            start: vertex(self.use_start(edge_use)),
                            end: vertex(self.use_end(edge_use)),
                        }
                    })
                    .collect()
            })
            .collect();
        let chosen = ParameterCurve::collapsed_loop_curves(surface, same_sense, &loop_uses)?;
        let within = loops.iter().zip(&chosen).all(|(uses, curves)| {
            uses.iter().zip(curves).all(|(&edge_use, (_, deviation))| {
                *deviation <= self.edge(edge_use.edge).tolerance * T::from_f64(0.5)
            })
        });
        if !within {
            return None;
        }
        let loop_curves: Vec<Vec<ParameterCurve<T>>> = chosen
            .into_iter()
            .map(|curves| curves.into_iter().map(|(curve, _)| curve).collect())
            .collect();
        loops
            .iter()
            .zip(&loop_curves)
            .all(|(uses, curves)| {
                self.check_parameter_curve_joints(surface, uses, curves)
                    .is_ok()
            })
            .then_some(loop_curves)
    }
}
