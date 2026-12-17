//! 同じ位置の頂点を 1 つにまとめる

use geo_contracts::Scalar;
use geo_primitives::Point3D;
use std::collections::HashMap;

/// 格子の 1 ますの長さの、`T::EPSILON` に対する倍率
///
/// 調べる範囲（幅は [`SEARCH_MARGIN_FACTOR`] の 2 倍）より大きくし、範囲が軸ごとに 2 つのますまでにかかるようにする。
/// 小さくしておき、1 つのますに入る、まとまらない頂点の数（軸ごとに、`T::EPSILON` より離れて並ぶ数の積）を少なく
/// 抑える。
pub(super) const CELL_SIZE_FACTOR: f64 = 8.0;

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
pub(super) fn cell_number<T: Scalar>(value: f64) -> u64 {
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
