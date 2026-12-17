use super::vertex_merger::{CELL_SIZE_FACTOR, VertexMerger, cell_number};
use super::*;

/// 近い頂点の並びの頂点の数
const NEAR_POINT_COUNT: usize = 4000;
/// 1 つの軸だけが違う、近い頂点の並びの頂点の数
const NEAR_POINT_ON_A_LINE_COUNT: usize = 200;
/// 近い頂点の座標の、中心からのずれの `EPSILON` に対する倍率。差がちょうど `EPSILON` になる組、それより
/// 少し大きい・小さい組ができるように選ぶ
const NEAR_STEPS: [f64; 11] = [
    -2.0, -1.5, -1.0, -0.5, -TINY_STEP, 0.0, TINY_STEP, 0.5, 1.0, 1.5, 2.0,
];
/// 中心からのずれの、丸めると 0 か `EPSILON` の 1 目盛りになる、ごく小さな倍率
const TINY_STEP: f64 = 1e-9;
/// 近い頂点を置く、ますの境目でも原点でもない座標（1 目盛りが `EPSILON` より大きい、大きな座標も含める）
const PLAIN_CENTERS: [f64; 3] = [1.0, -1.0, 100.0];
/// ますの境目をまたいで置く 2 つの頂点の、境目からの離れの `EPSILON` に対する倍率
const ACROSS_BOUNDARY_OFFSET: f64 = 0.25;
/// `EPSILON` との差が丸めで消える、0 にごく近い座標
const ALMOST_ZERO: f64 = -1e-40;

/// 2 つの頂点の、どの軸の座標の差も `T::EPSILON` 以下か
fn within_epsilon<T: Scalar>(a: Point3D<T>, b: Point3D<T>) -> bool {
    (a.x() - b.x()).abs() <= T::EPSILON
        && (a.y() - b.y()).abs() <= T::EPSILON
        && (a.z() - b.z()).abs() <= T::EPSILON
}

/// 頂点を 1 つずつ、それまでの頂点のすべてと比べてまとめた結果（頂点と、受け取った頂点ごとの番号）
fn merged_by_comparing_all<T: Scalar>(points: &[Point3D<T>]) -> (Vec<Point3D<T>>, Vec<usize>) {
    let mut vertices: Vec<Point3D<T>> = Vec::new();
    let numbers = points
        .iter()
        .map(|&point| {
            vertices
                .iter()
                .position(|&vertex| within_epsilon(vertex, point))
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

/// `T::EPSILON` の前後の差で並ぶ座標の頂点を、ますの境目・原点・ほかの座標のまわりに作って比べる
fn assert_near_points_are_merged_as_before<T: Scalar>() {
    let epsilon = T::EPSILON.to_f64();
    let cell = CELL_SIZE_FACTOR * epsilon;
    let centers: Vec<f64> = [0.0, 0.5 * cell, -0.5 * cell, 1.5 * cell]
        .into_iter()
        .chain(PLAIN_CENTERS)
        .collect();
    let mut next = sequence();
    let points: Vec<Point3D<T>> = (0..NEAR_POINT_COUNT)
        .map(|_| {
            let [x, y, z] = [(); 3].map(|()| {
                let center = centers[next(centers.len())];
                T::from_f64(center + NEAR_STEPS[next(NEAR_STEPS.len())] * epsilon)
            });
            Point3D::new(x, y, z)
        })
        .collect();
    assert_same_as_comparing_all(&points);
    // 1 つの軸だけが違う頂点は、互いに近いものが多い
    for &center in &centers {
        let points: Vec<Point3D<T>> = (0..NEAR_POINT_ON_A_LINE_COUNT)
            .map(|_| {
                let x = T::from_f64(center + NEAR_STEPS[next(NEAR_STEPS.len())] * epsilon);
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
    let offset = ACROSS_BOUNDARY_OFFSET * f64::EPSILON;
    let (below, above) = (boundary - offset, boundary + offset);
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
    let points = [ALMOST_ZERO, f64::EPSILON].map(|x| Point3D::new(x, 0.0, 0.0));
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
