//! シェルの B-rep の稜線と面上線を、面の三角形とは別の許容弦誤差で点に分けた線（設計:
//! TRIMMED_FACE_TESSELLATION_DESIGN.md 12・13 章）
//!
//! 稜線を 1 本ずつ、端を頂点の点にして点に分ける。閉じた面の継ぎ目の稜線（同じ 1 つの面だけが使う稜線）は、形の
//! 輪郭ではないので線にしない。面上線は、面ごとに、範囲の中央を通る u・v の線を、範囲の中の区間ごとに点に分ける。

use std::collections::HashSet;

use geo_algorithms::Point3D;
use geo_topology::{Brep, EdgeIndex};

use super::shell_mesh::{brep_center_lines, discretize_edge};

/// B-rep の稜線の線と面上線（部品の座標）
#[derive(Debug, Default)]
pub struct ShellLines {
    /// 稜線ごとの線
    pub edges: Polylines,
    /// 面上線の区間ごとの線
    pub faces: Polylines,
}

/// 点の並びの線の集まり
#[derive(Debug, Default)]
pub struct Polylines {
    points: Vec<Point3D<f64>>,
    /// 線ごとの、`points` の初めの位置
    starts: Vec<usize>,
}

impl Polylines {
    /// 線（点の並び。2 点以上）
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

    /// 点の並び `points`（2 点以上）を、線として足す
    fn push(&mut self, points: impl IntoIterator<Item = Point3D<f64>>) {
        self.starts.push(self.points.len());
        self.points.extend(points);
    }
}

/// 線を作れなかった稜線と面の数
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct ShellLineFailures {
    /// 点に分けられなかった稜線の数
    pub(super) edges: usize,
    /// 面上線を作れなかった面の数
    pub(super) faces: usize,
}

/// B-rep `brep` の稜線と面上線を、許容弦誤差 `chord_tolerance` で点に分けた線と、作れなかった稜線と面の数
pub(super) fn brep_shell_lines(
    brep: &Brep<f64>,
    chord_tolerance: f64,
) -> (ShellLines, ShellLineFailures) {
    let (edges, edge_failures) = brep_edge_lines(brep, chord_tolerance);
    let mut faces = Polylines::default();
    let mut face_failures = 0;
    for face in brep_center_lines(brep, chord_tolerance) {
        match face {
            Ok(lines) => {
                for line in lines.into_iter().filter(|line| line.len() >= 2) {
                    faces.push(line);
                }
            }
            Err(_) => face_failures += 1,
        }
    }
    faces.points.shrink_to_fit();
    (
        ShellLines { edges, faces },
        ShellLineFailures {
            edges: edge_failures,
            faces: face_failures,
        },
    )
}

/// B-rep `brep` の稜線を、許容弦誤差 `chord_tolerance` で点に分けた線と、点に分けられなかった稜線の数
fn brep_edge_lines(brep: &Brep<f64>, chord_tolerance: f64) -> (Polylines, usize) {
    let mut lines = Polylines::default();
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
                lines.push(curve_points.iter().enumerate().map(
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
