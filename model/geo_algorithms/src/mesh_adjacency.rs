//! 三角形メッシュの隣接（辺ごとの三角形・頂点につながる辺）と、三角形の向きをそろえること
//!
//! 辺ごとの三角形・頂点ごとの辺は、番号を 1 本の並びに続けて持ち、並びの始まりで分ける（細かいメッシュでも、辺・頂点
//! ごとに別の領域を確保しない）。番号は `u32` で持つ。

use std::collections::VecDeque;

/// 三角形メッシュの隣接
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TriangleMeshAdjacency {
    /// 辺ごとの、両端の頂点番号（小さい順）
    edge_vertices: Vec<[u32; 2]>,
    /// 辺ごとの、この辺を持つ三角形の番号の並びの始まり（`edge_triangles` の添字。最後に全体の数）
    edge_starts: Vec<u32>,
    edge_triangles: Vec<u32>,
    /// 頂点ごとの、つながる辺の番号の並びの始まり（`vertex_edges` の添字。最後に全体の数）
    vertex_starts: Vec<u32>,
    vertex_edges: Vec<u32>,
    /// 三角形ごとの、頂点 0→1・1→2・2→0 の辺の番号
    triangle_edges: Vec<[u32; 3]>,
}

/// 三角形の向きをそろえた結果（メッシュは書き換えない）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TriangleMeshOrientation {
    /// 三角形ごとの、頂点の順を逆にするか
    pub reversed: Vec<bool>,
    /// 三角形ごとの、つながった塊の番号（面がちょうど 2 つの辺を渡ってたどれる三角形の集まり）
    pub components: Vec<usize>,
    /// 塊ごとの、向きをそろえられたか（メビウスの帯のように、たどる道によって向きが食い違う塊は偽）
    pub orientable: Vec<bool>,
}

impl TriangleMeshAdjacency {
    /// 頂点の数 `vertex_count` と三角形の頂点番号の列 `triangles` から作る（辺は、三角形の順に最初に現れた順に並ぶ）
    ///
    /// # Panics
    ///
    /// 三角形の頂点番号が `vertex_count` 以上の場合と、頂点の数・三角形の数の 3 倍が `u32` で表せない場合。
    pub fn from_triangles(vertex_count: usize, triangles: &[[usize; 3]]) -> Self {
        let narrow =
            |value: usize| u32::try_from(value).expect("the mesh adjacency numbers fit in u32");
        narrow(vertex_count);
        narrow(3 * triangles.len());
        let sides = |&corners: &[usize; 3]| {
            (0..3).map(move |k| {
                let (a, b) = (corners[k], corners[(k + 1) % 3]);
                (a.min(b), a.max(b))
            })
        };
        // 小さい方の端点ごとに、三角形の辺（大きい方の端点と、三角形の辺の通し番号 3 × 三角形 + k）を置き、並べ替える。
        // 同じ辺は続けて並び、その先頭が、最初に現れた三角形の辺になる（並べ替えるため、1 つの頂点に多くの辺が
        // つながっても、探す回数が二乗に増えない）
        let low_starts = starts(
            vertex_count,
            triangles.iter().flat_map(sides).map(|(low, _)| low),
        );
        let mut found = vec![[0_u32; 2]; 3 * triangles.len()];
        let mut found_counts = vec![0_u32; vertex_count];
        for (side, (low, high)) in triangles.iter().flat_map(sides).enumerate() {
            let slot = low_starts[low] as usize + found_counts[low] as usize;
            found[slot] = [narrow(high), narrow(side)];
            found_counts[low] += 1;
        }
        drop(found_counts);
        // 三角形の辺ごとに、同じ辺の最初の三角形の辺の通し番号を置く（後で辺の番号に置き換える）
        let mut triangle_edges = vec![[0_u32; 3]; triangles.len()];
        let firsts = triangle_edges.as_flattened_mut();
        for low in 0..vertex_count {
            let bucket = &mut found[low_starts[low] as usize..low_starts[low + 1] as usize];
            bucket.sort_unstable();
            for run in bucket.chunk_by(|[a, _], [b, _]| a == b) {
                let first = run[0][1];
                for &[_, side] in run {
                    firsts[side as usize] = first;
                }
            }
        }
        drop((found, low_starts));
        // 辺の番号を、三角形の順に最初に現れた順に付ける（同じ辺の後の三角形の辺は、先に番号を付けた最初の辺に倣う）
        let mut edge_vertices: Vec<[u32; 2]> = Vec::new();
        for (side, (low, high)) in triangles.iter().flat_map(sides).enumerate() {
            let first = firsts[side] as usize;
            firsts[side] = if first == side {
                edge_vertices.push([narrow(low), narrow(high)]);
                narrow(edge_vertices.len() - 1)
            } else {
                firsts[first]
            };
        }
        let edge_starts = starts(
            edge_vertices.len(),
            triangle_edges.iter().flatten().map(|&edge| edge as usize),
        );
        let edge_triangles = grouped(
            &edge_starts,
            triangle_edges
                .iter()
                .enumerate()
                .flat_map(|(triangle, edges)| {
                    edges
                        .iter()
                        .map(move |&edge| (edge as usize, triangle as u32))
                }),
        );
        let vertex_starts = starts(
            vertex_count,
            edge_vertices
                .iter()
                .flatten()
                .map(|&vertex| vertex as usize),
        );
        let vertex_edges = grouped(
            &vertex_starts,
            edge_vertices
                .iter()
                .enumerate()
                .flat_map(|(edge, vertices)| {
                    vertices
                        .iter()
                        .map(move |&vertex| (vertex as usize, edge as u32))
                }),
        );
        Self {
            edge_vertices,
            edge_starts,
            edge_triangles,
            vertex_starts,
            vertex_edges,
            triangle_edges,
        }
    }

    /// 辺の数
    pub fn edge_count(&self) -> usize {
        self.edge_vertices.len()
    }

    /// 辺 `edge` の両端の頂点番号（小さい順）
    ///
    /// # Panics
    ///
    /// `edge` が辺の数以上の場合。
    pub fn edge_vertices(&self, edge: usize) -> [usize; 2] {
        self.edge_vertices[edge].map(|vertex| vertex as usize)
    }

    /// 辺 `edge` を持つ三角形の番号（小さい順。1 つなら縁の辺、3 つ以上なら多様体でない辺）
    ///
    /// # Panics
    ///
    /// `edge` が辺の数以上の場合。
    pub fn edge_triangles(&self, edge: usize) -> &[u32] {
        &self.edge_triangles[self.edge_starts[edge] as usize..self.edge_starts[edge + 1] as usize]
    }

    /// 頂点 `vertex` につながる辺の番号（辺の番号の小さい順）
    ///
    /// # Panics
    ///
    /// `vertex` が頂点の数以上の場合。
    pub fn vertex_edges(&self, vertex: usize) -> &[u32] {
        &self.vertex_edges
            [self.vertex_starts[vertex] as usize..self.vertex_starts[vertex + 1] as usize]
    }

    /// 三角形 `triangles`（隣接を作ったものと同じ）の向きを、塊ごとにそろえる
    ///
    /// 面がちょうど 2 つの辺で、2 つの三角形が辺を逆の向きにたどるように、塊の最初の三角形から順に向きを決める
    /// （最初の三角形は逆にしない）。縁の辺・3 つ以上の面の辺は渡らない。
    ///
    /// # Panics
    ///
    /// `triangles` が隣接を作った三角形と数が違う場合。
    pub fn orient(&self, triangles: &[[usize; 3]]) -> TriangleMeshOrientation {
        assert_eq!(
            triangles.len(),
            self.triangle_edges.len(),
            "the triangles must be those of the adjacency"
        );
        // 三角形 `triangle` が、向き `reversed` のとき、辺 `k`（頂点 k→k+1）を辺の頂点番号の小さい順にたどるか
        let forward = |triangle: usize, k: usize, reversed: bool| {
            let corners = triangles[triangle];
            (corners[k] < corners[(k + 1) % 3]) != reversed
        };
        let mut reversed = vec![false; triangles.len()];
        let mut components = vec![usize::MAX; triangles.len()];
        let mut orientable = Vec::new();
        let mut queue = VecDeque::new();
        for seed in 0..triangles.len() {
            if components[seed] != usize::MAX {
                continue;
            }
            let component = orientable.len();
            orientable.push(true);
            components[seed] = component;
            queue.push_back(seed);
            while let Some(triangle) = queue.pop_front() {
                for (k, &edge) in self.triangle_edges[triangle].iter().enumerate() {
                    let &[first, second] = self.edge_triangles(edge as usize) else {
                        continue;
                    };
                    let neighbor = (if first as usize == triangle {
                        second
                    } else {
                        first
                    }) as usize;
                    let k_neighbor = self.triangle_edges[neighbor]
                        .iter()
                        .position(|&other| other == edge)
                        .expect("the neighbor has the shared edge");
                    // 隣は、辺を逆の向きにたどる
                    let along = forward(triangle, k, reversed[triangle]);
                    let neighbor_reversed = forward(neighbor, k_neighbor, false) == along;
                    if components[neighbor] == usize::MAX {
                        components[neighbor] = component;
                        reversed[neighbor] = neighbor_reversed;
                        queue.push_back(neighbor);
                    } else if reversed[neighbor] != neighbor_reversed {
                        orientable[component] = false;
                    }
                }
            }
        }
        TriangleMeshOrientation {
            reversed,
            components,
            orientable,
        }
    }
}

/// 番号 `keys`（`count` 未満）ごとの数から、番号ごとの並びの始まり（最後に全体の数）
fn starts(count: usize, keys: impl Iterator<Item = usize>) -> Vec<u32> {
    let mut starts = vec![0_u32; count + 1];
    for key in keys {
        starts[key + 1] += 1;
    }
    for index in 1..starts.len() {
        starts[index] += starts[index - 1];
    }
    starts
}

/// 番号と値の組 `entries` を、番号ごとの並びの始まり `starts` の場所へ、現れた順に置いた並び
fn grouped(starts: &[u32], entries: impl Iterator<Item = (usize, u32)>) -> Vec<u32> {
    let mut next = starts[..starts.len() - 1].to_vec();
    let mut values = vec![0; starts.last().map_or(0, |&total| total as usize)];
    for (key, value) in entries {
        values[next[key] as usize] = value;
        next[key] += 1;
    }
    values
}

#[cfg(test)]
mod tests {
    use super::TriangleMeshAdjacency;

    /// 辺 (1, 2) を共有する 2 つの三角形と、同じ辺に付いた 3 つ目の三角形
    const TRIANGLES: [[usize; 3]; 3] = [[0, 1, 2], [2, 1, 3], [1, 2, 4]];

    /// 両端が `vertices` の辺の番号
    fn edge_of(adjacency: &TriangleMeshAdjacency, vertices: [usize; 2]) -> usize {
        (0..adjacency.edge_count())
            .find(|&edge| adjacency.edge_vertices(edge) == vertices)
            .unwrap()
    }

    #[test]
    fn shared_edges_list_every_triangle_and_vertices_list_their_edges() {
        let adjacency = TriangleMeshAdjacency::from_triangles(6, &TRIANGLES[..2]);
        assert_eq!(adjacency.edge_count(), 5);
        // 辺は、三角形の順に最初に現れた順に並ぶ
        let edges: Vec<[usize; 2]> = (0..adjacency.edge_count())
            .map(|edge| adjacency.edge_vertices(edge))
            .collect();
        assert_eq!(edges, vec![[0, 1], [1, 2], [0, 2], [1, 3], [2, 3]]);
        assert_eq!(
            adjacency.edge_triangles(edge_of(&adjacency, [1, 2])),
            &[0, 1]
        );
        // 共有しない辺は縁の辺
        assert_eq!(
            (0..adjacency.edge_count())
                .filter(|&edge| adjacency.edge_triangles(edge).len() == 1)
                .count(),
            4
        );
        let around_one: Vec<[usize; 2]> = adjacency
            .vertex_edges(1)
            .iter()
            .map(|&edge| adjacency.edge_vertices(edge as usize))
            .collect();
        assert_eq!(around_one, vec![[0, 1], [1, 2], [1, 3]]);
        // 三角形に使われていない頂点
        assert!(adjacency.vertex_edges(5).is_empty());
    }

    #[test]
    fn a_fan_around_one_vertex_numbers_its_edges_in_order_of_appearance() {
        // 極のように、頂点 0 に多くの三角形が集まる扇（閉じて、辺 (0, 1) を最後の三角形も持つ）
        let count = 20_000;
        let triangles: Vec<[usize; 3]> = (1..=count).map(|k| [0, k, k % count + 1]).collect();
        let adjacency = TriangleMeshAdjacency::from_triangles(count + 1, &triangles);
        assert_eq!(adjacency.edge_count(), 2 * count);
        // 三角形 k は、辺 (0, k)（最初の三角形だけ新しい）・(k, k + 1)・(0, k + 1) の順に現れる
        let mut expected = vec![[0, 1]];
        for k in 1..count {
            expected.extend([[k, k + 1], [0, k + 1]]);
        }
        expected.push([1, count]);
        let edges: Vec<[usize; 2]> = (0..adjacency.edge_count())
            .map(|edge| adjacency.edge_vertices(edge))
            .collect();
        assert_eq!(edges, expected);
        assert_eq!(adjacency.vertex_edges(0).len(), count);
        assert_eq!(adjacency.edge_triangles(0), &[0, count as u32 - 1]);
    }

    /// 三角形 `triangle` を、向き `reversed` で頂点の順にたどった辺（向き付き）
    fn directed_edges(triangle: [usize; 3], reversed: bool) -> [[usize; 2]; 3] {
        let [a, b, c] = if reversed {
            [triangle[0], triangle[2], triangle[1]]
        } else {
            triangle
        };
        [[a, b], [b, c], [c, a]]
    }

    #[test]
    fn orienting_makes_shared_edges_run_in_opposite_directions() {
        // 3 × 3 の格子の 2 つの正方形を三角形に分け、1 つおきに頂点の順を逆にしたもの
        let triangles = [
            [0, 1, 4],
            [0, 3, 4],
            [1, 2, 5],
            [1, 5, 4],
            [3, 4, 7],
            [3, 6, 7],
        ];
        let adjacency = TriangleMeshAdjacency::from_triangles(8, &triangles);
        let orientation = adjacency.orient(&triangles);
        assert_eq!(orientation.components, vec![0; 6]);
        assert_eq!(orientation.orientable, vec![true]);
        assert!(!orientation.reversed[0]);
        for edge in 0..adjacency.edge_count() {
            let &[first, second] = adjacency.edge_triangles(edge) else {
                continue;
            };
            let vertices = adjacency.edge_vertices(edge);
            let runs = |triangle: u32| {
                let triangle = triangle as usize;
                directed_edges(triangles[triangle], orientation.reversed[triangle])
                    .into_iter()
                    .find(|directed| {
                        directed[0].min(directed[1]) == vertices[0]
                            && directed[0].max(directed[1]) == vertices[1]
                    })
                    .unwrap()
            };
            assert_eq!(runs(first), [runs(second)[1], runs(second)[0]]);
        }
    }

    #[test]
    fn separate_pieces_are_separate_components_and_a_mobius_strip_cannot_be_oriented() {
        // 5 つの三角形を輪にしたメビウスの帯と、離れた三角形 1 つ
        let triangles = [
            [0, 1, 2],
            [1, 2, 3],
            [2, 3, 4],
            [3, 4, 0],
            [4, 0, 1],
            [5, 6, 7],
        ];
        let adjacency = TriangleMeshAdjacency::from_triangles(8, &triangles);
        let orientation = adjacency.orient(&triangles);
        assert_eq!(orientation.components, vec![0, 0, 0, 0, 0, 1]);
        assert_eq!(orientation.orientable, vec![false, true]);
    }

    #[test]
    fn an_edge_of_three_triangles_lists_all_of_them() {
        let adjacency = TriangleMeshAdjacency::from_triangles(5, &TRIANGLES);
        assert_eq!(
            adjacency.edge_triangles(edge_of(&adjacency, [1, 2])),
            &[0, 1, 2]
        );
    }
}
