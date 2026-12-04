//! 境界の浮きを、境界のそばの内側へなめらかに広げた形（設計書 6.2）
//!
//! 境界の点の浮きは、境界の点の、曲面の (u, v) の点からの離れ（法線の向きの成分）とする。内側の点は、曲面の点に、
//! 近くの境界の辺の浮き（辺の両端の浮きを、辺に沿って直線で補った値）を足した点にする。足す浮きは、境界の上で境界の
//! 浮きに等しく、境界から三角形分割の座標で [`BLEND_RANGE`] 離れると 0 になる。複数の境界の辺が近ければ、距離の
//! 重みで合わせる。

use std::collections::HashMap;

use super::{FaceRegion, FaceTriangulationError, FaceVertex, TriangulationSurface};
use crate::{Angle, Point3D, Vector3D};

/// 浮きを広げる範囲（三角形分割の座標。格子の間隔の何個分か）
const BLEND_RANGE: f64 = 8.0;

/// 境界の辺（三角形分割の座標の両端と、両端の浮き）
struct Segment {
    start: (f64, f64),
    end: (f64, f64),
    start_lift: Vector3D<f64>,
    end_lift: Vector3D<f64>,
}

/// 曲面に、境界の浮きを広げて足した形
pub(super) struct Blended<'a, S> {
    surface: &'a S,
    scale: (f64, f64),
    segments: Vec<Segment>,
    /// 浮きのある境界の点があるか（なければ、元の曲面と同じ形）
    lifted: bool,
    /// 一辺が [`BLEND_RANGE`] の升目ごとの、その升目から [`BLEND_RANGE`] より近くを通りうる境界の辺の番号
    cells: HashMap<(i64, i64), Vec<usize>>,
}

impl<'a, S: TriangulationSurface> Blended<'a, S> {
    /// 範囲 `region` の境界の点の浮きを、曲面 `surface` に広げた形
    ///
    /// # Errors
    ///
    /// 境界の点の (u, v) で、曲面を評価できないとき。
    pub(super) fn new(surface: &'a S, region: &FaceRegion) -> Result<Self, FaceTriangulationError> {
        let scale = region.scale;
        let mut segments = Vec::new();
        for polygon in &region.polygons {
            let mut lifts = Vec::with_capacity(polygon.len());
            for point in polygon {
                let lift = match point.vertex {
                    FaceVertex::Boundary(vertex) => match region.boundary_points.get(&vertex) {
                        Some(&boundary) => {
                            super::triangulate::deviation(surface, point.uv, boundary)? * -1.0
                        }
                        None => Vector3D::new(0.0, 0.0, 0.0),
                    },
                    FaceVertex::Added(_) => Vector3D::new(0.0, 0.0, 0.0),
                };
                lifts.push(lift);
            }
            for index in 0..polygon.len() {
                let next = (index + 1) % polygon.len();
                let (start, end) = (polygon[index].uv, polygon[next].uv);
                segments.push(Segment {
                    start: (start.x() * scale.0, start.y() * scale.1),
                    end: (end.x() * scale.0, end.y() * scale.1),
                    start_lift: lifts[index],
                    end_lift: lifts[next],
                });
            }
        }
        let lifted = segments
            .iter()
            .any(|segment| segment.start_lift.length() > 0.0);
        let cell_of = |value: f64| (value / BLEND_RANGE).floor() as i64;
        let mut cells: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        // 浮きのない辺（極の線・切れ目など）も、そばの浮きを 0 に寄せるので、升目に入れる。辺に沿って升目の一辺ごとに
        // 置いた点の升目と、そのまわり 2 つまでの升目に入れる（辺を囲む長方形の升目の全体に入れると、長い斜めの辺で
        // 升目の数が大きくなりすぎるため）
        // 浮きがなければ、広げる浮きはどこでも 0 なので、升目を作らない
        for (index, segment) in segments.iter().enumerate().filter(|_| lifted) {
            let along = (
                segment.end.0 - segment.start.0,
                segment.end.1 - segment.start.1,
            );
            let length = (along.0 * along.0 + along.1 * along.1).sqrt();
            let count = (length / BLEND_RANGE).ceil() as usize;
            let mut covered = Vec::new();
            for step in 0..=count {
                let t = if count == 0 {
                    0.0
                } else {
                    step as f64 / count as f64
                };
                let cell = (
                    cell_of(segment.start.0 + along.0 * t),
                    cell_of(segment.start.1 + along.1 * t),
                );
                for i in cell.0 - 2..=cell.0 + 2 {
                    for j in cell.1 - 2..=cell.1 + 2 {
                        covered.push((i, j));
                    }
                }
            }
            covered.sort_unstable();
            covered.dedup();
            for cell in covered {
                cells.entry(cell).or_default().push(index);
            }
        }
        Ok(Self {
            surface,
            scale,
            lifted,
            segments,
            cells,
        })
    }

    /// 浮きのある境界の点があるか（なければ、元の曲面と同じ形）
    pub(super) fn lifted(&self) -> bool {
        self.lifted
    }

    /// (u, v) の点に足す浮き
    ///
    /// 近くの境界の辺ごとに、辺の上の最も近い点の浮き（両端の浮きを直線で補った値）を、距離 `d` の重み
    /// `f(d) / d²`（`f` は、境界で 1、[`BLEND_RANGE`] で 0 になる 3 次の式）で平均し、`f` の最大を掛ける。境界の
    /// 辺の上では、その辺の浮きに等しい。
    pub(super) fn lift(&self, u: f64, v: f64) -> Vector3D<f64> {
        let zero = Vector3D::new(0.0, 0.0, 0.0);
        if !self.lifted {
            return zero;
        }
        let point = (u * self.scale.0, v * self.scale.1);
        let cell = (
            (point.0 / BLEND_RANGE).floor() as i64,
            (point.1 / BLEND_RANGE).floor() as i64,
        );
        let Some(indices) = self.cells.get(&cell) else {
            return zero;
        };
        let mut sum = zero;
        let mut weights = 0.0;
        let mut nearest = 0.0_f64;
        for &index in indices {
            let segment = &self.segments[index];
            let along = (
                segment.end.0 - segment.start.0,
                segment.end.1 - segment.start.1,
            );
            let length2 = along.0 * along.0 + along.1 * along.1;
            let t = if length2 > 0.0 {
                (((point.0 - segment.start.0) * along.0 + (point.1 - segment.start.1) * along.1)
                    / length2)
                    .clamp(0.0, 1.0)
            } else {
                0.0
            };
            let gap = (
                segment.start.0 + along.0 * t - point.0,
                segment.start.1 + along.1 * t - point.1,
            );
            let distance = (gap.0 * gap.0 + gap.1 * gap.1).sqrt();
            let lift = segment.start_lift * (1.0 - t) + segment.end_lift * t;
            if distance == 0.0 {
                return lift;
            }
            let ratio = distance / BLEND_RANGE;
            if ratio >= 1.0 {
                continue;
            }
            let falloff = (1.0 - ratio) * (1.0 - ratio) * (1.0 + 2.0 * ratio);
            let weight = falloff / (distance * distance);
            sum = sum + lift * weight;
            weights += weight;
            nearest = nearest.max(falloff);
        }
        if weights > 0.0 {
            sum * (nearest / weights)
        } else {
            zero
        }
    }
}

impl<S: TriangulationSurface> TriangulationSurface for Blended<'_, S> {
    fn point_at(&self, u: f64, v: f64) -> Option<Point3D<f64>> {
        let point = self.surface.point_at(u, v)?;
        if !self.lifted {
            return Some(point);
        }
        let lift = self.lift(u, v);
        Some(Point3D::new(
            point.x() + lift.x(),
            point.y() + lift.y(),
            point.z() + lift.z(),
        ))
    }

    fn normal_at(&self, u: f64, v: f64) -> Option<Vector3D<f64>> {
        self.surface.normal_at(u, v)
    }

    fn periods(&self) -> (Option<f64>, Option<f64>) {
        self.surface.periods()
    }

    fn poles(&self) -> (Option<f64>, Option<f64>) {
        self.surface.poles()
    }

    fn steps(&self, chord_tolerance: f64, max_angle: Angle<f64>) -> (Option<f64>, Option<f64>) {
        self.surface.steps(chord_tolerance, max_angle)
    }

    fn local_steps(&self, chord_tolerance: f64, max_angle: Angle<f64>) -> super::LocalSteps {
        self.surface.local_steps(chord_tolerance, max_angle)
    }
}
