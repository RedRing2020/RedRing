//! 同じ位置の頂点を 1 つにまとめる

use geo_contracts::Scalar;
use geo_primitives::Point3D;
use std::collections::HashMap;

/// 格子の 1 ますの長さの、`T::EPSILON` に対する倍率
///
/// 頂点の座標の差の上限（`T::EPSILON`）よりずっと大きくして、調べる範囲がますの境目をまたぐことを少なくする。
const CELL_SIZE_FACTOR: f64 = 1024.0;

/// 調べる範囲の、頂点の座標からの広さの、`T::EPSILON` に対する倍率
///
/// 座標の差の上限より広くして、丸め誤差の余裕を取る。
const SEARCH_MARGIN_FACTOR: f64 = 2.0;

/// ますの番号（座標をますの長さで割って丸めた値の、ビットの並び）
type Cell = [u64; 3];

/// 頂点を順に受け取り、どの軸の座標の差も `T::EPSILON` 以下の頂点を、先に受け取った頂点にまとめる
///
/// 受け取った頂点を格子のますに分けておき、新しい頂点の近くのますだけを調べる。
pub(super) struct VertexMerger<T: Scalar> {
    /// まとめた後の頂点（受け取った順）
    vertices: Vec<Point3D<T>>,
    /// ますごとの、最後に入れた頂点の番号
    last_in_cell: HashMap<Cell, usize>,
    /// 頂点ごとの、同じますに 1 つ前に入れた頂点の番号
    previous_in_cell: Vec<Option<usize>>,
}

impl<T: Scalar> VertexMerger<T> {
    pub(super) fn new() -> Self {
        Self {
            vertices: Vec::new(),
            last_in_cell: HashMap::new(),
            previous_in_cell: Vec::new(),
        }
    }

    /// 頂点 `vertex` の番号を返す。同じ位置の頂点がなければ足し、いくつもあれば、いちばん小さい番号を返す
    pub(super) fn add_or_find(&mut self, vertex: Point3D<T>) -> usize {
        let coordinates = [vertex.x(), vertex.y(), vertex.z()].map(|value| value.to_f64());
        let added = self.vertices.len();
        if !coordinates.iter().all(|value| value.is_finite()) {
            // 無限大と非数は、どの頂点との差も `T::EPSILON` 以下にならない
            self.vertices.push(vertex);
            self.previous_in_cell.push(None);
            return added;
        }
        if let Some(found) = self.find(vertex, coordinates) {
            return found;
        }
        self.vertices.push(vertex);
        let previous = self
            .last_in_cell
            .insert(coordinates.map(cell_number::<T>), added);
        self.previous_in_cell.push(previous);
        added
    }

    /// まとめた後の頂点
    pub(super) fn into_vertices(self) -> Vec<Point3D<T>> {
        self.vertices
    }

    /// `vertex`（座標は `coordinates`）と同じ位置の頂点のうち、いちばん小さい番号
    fn find(&self, vertex: Point3D<T>, coordinates: [f64; 3]) -> Option<usize> {
        let margin = SEARCH_MARGIN_FACTOR * T::EPSILON.to_f64();
        // 調べる範囲はますより狭いので、軸ごとに、両端のますだけにかかる
        let [x, y, z] = coordinates.map(|value| {
            let low = cell_number::<T>(value - margin);
            let high = cell_number::<T>(value + margin);
            std::iter::once(low).chain((high != low).then_some(high))
        });
        let mut found: Option<usize> = None;
        for x in x {
            for y in y.clone() {
                for z in z.clone() {
                    let mut next = self.last_in_cell.get(&[x, y, z]).copied();
                    while let Some(index) = next {
                        if vertex_equals(self.vertices[index], vertex) {
                            found = Some(found.map_or(index, |found| found.min(index)));
                        }
                        next = self.previous_in_cell[index];
                    }
                }
            }
        }
        found
    }
}

/// 座標 `value` が入るますの番号
///
/// いちばん近い整数に丸め、ますの境目を、ますの長さの整数倍から半分だけずらす。`f32` から変えた座標は、ほとんどが
/// ますの長さの整数倍なので、境目に重ならない。
fn cell_number<T: Scalar>(value: f64) -> u64 {
    let number = (value / (CELL_SIZE_FACTOR * T::EPSILON.to_f64())).round();
    // −0 を 0 にそろえる
    (number + 0.0).to_bits()
}

/// 頂点が等しいかどうかを判定（浮動小数点比較）
fn vertex_equals<T: Scalar>(a: Point3D<T>, b: Point3D<T>) -> bool {
    let tolerance = T::EPSILON;
    (a.x() - b.x()).abs() <= tolerance
        && (a.y() - b.y()).abs() <= tolerance
        && (a.z() - b.z()).abs() <= tolerance
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 頂点を 1 つずつ、それまでの頂点のすべてと比べてまとめた結果（頂点と、受け取った頂点ごとの番号）
    fn merged_by_comparing_all<T: Scalar>(points: &[Point3D<T>]) -> (Vec<Point3D<T>>, Vec<usize>) {
        let mut vertices: Vec<Point3D<T>> = Vec::new();
        let numbers = points
            .iter()
            .map(|&point| {
                vertices
                    .iter()
                    .position(|&vertex| vertex_equals(vertex, point))
                    .unwrap_or_else(|| {
                        vertices.push(point);
                        vertices.len() - 1
                    })
            })
            .collect();
        (vertices, numbers)
    }

    /// 座標のビットの並び（非数も比べられるようにする）
    fn bits<T: Scalar>(vertices: &[Point3D<T>]) -> Vec<[u64; 3]> {
        vertices
            .iter()
            .map(|vertex| [vertex.x(), vertex.y(), vertex.z()].map(|v| v.to_f64().to_bits()))
            .collect()
    }

    fn assert_same_as_comparing_all<T: Scalar>(points: &[Point3D<T>]) {
        let mut merger = VertexMerger::new();
        let numbers: Vec<usize> = points.iter().map(|&p| merger.add_or_find(p)).collect();
        let (expected_vertices, expected_numbers) = merged_by_comparing_all(points);
        assert_eq!(numbers, expected_numbers);
        assert_eq!(bits(&merger.into_vertices()), bits(&expected_vertices));
    }

    /// 0 以上 `count` 未満の、決まった並びの数を返す閉包
    fn sequence() -> impl FnMut(usize) -> usize {
        let mut state = 1u64;
        move |count| {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (state >> 33) as usize % count
        }
    }

    /// `T::EPSILON` の前後の差で並ぶ座標の頂点を、ますの境目・原点・大きな座標のまわりに作って比べる
    fn assert_near_points_are_merged_as_before<T: Scalar>() {
        let epsilon = T::EPSILON.to_f64();
        let cell = CELL_SIZE_FACTOR * epsilon;
        let centers = [0.0, 0.5 * cell, -0.5 * cell, 1.5 * cell, 1.0, -1.0, 100.0];
        let steps = [-2.0, -1.5, -1.0, -0.5, -1e-9, 0.0, 1e-9, 0.5, 1.0, 1.5, 2.0];
        let mut next = sequence();
        let points: Vec<Point3D<T>> = (0..4000)
            .map(|_| {
                let [x, y, z] = [(); 3].map(|()| {
                    let center = centers[next(centers.len())];
                    T::from_f64(center + steps[next(steps.len())] * epsilon)
                });
                Point3D::new(x, y, z)
            })
            .collect();
        assert_same_as_comparing_all(&points);
        // 1 つの軸だけが違う頂点は、互いに近いものが多い
        for center in centers {
            let points: Vec<Point3D<T>> = (0..200)
                .map(|_| {
                    let x = T::from_f64(center + steps[next(steps.len())] * epsilon);
                    Point3D::new(x, T::ZERO, T::ZERO)
                })
                .collect();
            assert_same_as_comparing_all(&points);
        }
    }

    #[test]
    fn near_points_are_merged_as_when_comparing_all_vertices() {
        assert_near_points_are_merged_as_before::<f64>();
        assert_near_points_are_merged_as_before::<f32>();
    }

    #[test]
    fn two_vertices_across_a_cell_boundary_are_merged() {
        let boundary = 0.5 * CELL_SIZE_FACTOR * f64::EPSILON;
        let (below, above) = (
            boundary - 0.25 * f64::EPSILON,
            boundary + 0.25 * f64::EPSILON,
        );
        assert_ne!(cell_number::<f64>(below), cell_number::<f64>(above));
        for (first, second) in [(below, above), (above, below)] {
            for axis in 0..3 {
                let at = |value: f64| {
                    let mut coordinates = [0.0; 3];
                    coordinates[axis] = value;
                    let [x, y, z] = coordinates;
                    Point3D::new(x, y, z)
                };
                let mut merger = VertexMerger::new();
                assert_eq!(merger.add_or_find(at(first)), 0);
                assert_eq!(merger.add_or_find(at(second)), 0);
                assert_eq!(merger.into_vertices(), [at(first)]);
            }
        }
    }

    #[test]
    fn a_difference_rounded_to_the_tolerance_is_merged() {
        // 丸める前の差は `EPSILON` よりわずかに大きく、丸めると `EPSILON` になる
        let points = [-1e-40, f64::EPSILON].map(|x| Point3D::new(x, 0.0, 0.0));
        assert_same_as_comparing_all(&points);
        let mut merger = VertexMerger::new();
        assert_eq!(points.map(|point| merger.add_or_find(point)), [0, 0]);
    }

    #[test]
    fn zeros_of_both_signs_are_merged_and_values_that_are_not_finite_are_not() {
        let points = [
            0.0,
            -0.0,
            f64::NAN,
            f64::NAN,
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::MAX,
            f64::MAX,
            f64::MIN,
        ]
        .map(|x| Point3D::new(x, 1.0, 2.0));
        assert_same_as_comparing_all(&points);
    }
}
