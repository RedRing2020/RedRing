//! シェルの B-rep の稜線を、面の三角形とは別の許容弦誤差で点に分けた線（設計: TRIMMED_FACE_TESSELLATION_DESIGN.md 12 章）
//!
//! 稜線を 1 本ずつ、端を頂点の点にして点に分ける。閉じた面の継ぎ目の稜線（同じ 1 つの面だけが使う稜線）は、形の
//! 輪郭ではないので線にしない。

use std::collections::HashSet;

use geo_algorithms::Point3D;
use geo_topology::{Brep, EdgeIndex};

use super::shell_mesh::discretize_edge;

/// B-rep の稜線の線（稜線ごとの点の並び。部品の座標）
#[derive(Debug, Default)]
pub struct EdgeLines {
    points: Vec<Point3D<f64>>,
    /// 線ごとの、`points` の初めの位置
    starts: Vec<usize>,
}

impl EdgeLines {
    /// 線（稜線ごとの点の並び。2 点以上）
    pub fn polylines(&self) -> impl Iterator<Item = &[Point3D<f64>]> {
        let ends = self
            .starts
            .iter()
            .skip(1)
            .copied()
            .chain([self.points.len()]);
        self.starts
            .iter()
            .zip(ends)
            .map(|(&start, end)| &self.points[start..end])
    }
}

/// B-rep `brep` の稜線を、許容弦誤差 `chord_tolerance` で点に分けた線と、点に分けられなかった稜線の数
pub(super) fn brep_edge_lines(brep: &Brep<f64>, chord_tolerance: f64) -> (EdgeLines, usize) {
    let mut lines = EdgeLines::default();
    let mut failed = 0;
    let mut seen: HashSet<EdgeIndex> = HashSet::new();
    for face in brep.face_indices() {
        for &loop_index in brep.face(face).loops() {
            for edge_use in brep.face_loop(loop_index).uses() {
                if !seen.insert(edge_use.edge) {
                    continue;
                }
                let edge = brep.edge(edge_use.edge);
                let uses = edge.uses();
                if uses.len() > 1 && uses.iter().all(|location| location.face == uses[0].face) {
                    continue;
                }
                let Ok(curve_points) = discretize_edge(edge, chord_tolerance) else {
                    failed += 1;
                    continue;
                };
                let last = curve_points.len() - 1;
                lines.starts.push(lines.points.len());
                lines
                    .points
                    .extend(curve_points.iter().enumerate().map(
                        |(position, point)| match position {
                            0 => brep.vertex(edge.start()).point(),
                            _ if position == last => brep.vertex(edge.end()).point(),
                            _ => point.point,
                        },
                    ));
            }
        }
    }
    lines.points.shrink_to_fit();
    (lines, failed)
}

#[cfg(test)]
mod tests;
