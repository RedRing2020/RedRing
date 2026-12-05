//! 逆オフセット形状（工具を逆さまにして製品形状の上で掃引した形。その上側の面が CL の面）
//!
//! 製品形状の三角形メッシュの面・頂点・辺を工具の形でオフセットした要素の集まりとして持つ。工具は 3 次元の向きの
//! オフセット r2 と径の向きのオフセット r1 に分けて扱う（ボールは r1 = 0、フラットは r2 = 0）。
//!
//! | 要素 | ボール（半径 r2） | フラット（半径 r1） |
//! |---|---|---|
//! | 面 | 外向きの法線の向きに r2 ずらした三角形 | 外向きの法線を水平面に射影した向きに r1 ずらした三角形 |
//! | 頂点 | 球面。つながる辺に垂直な平面で切り取った部分 | 範囲に真上の向きがある（工具の底が乗る）頂点だけ、頂点の高さの水平な円板 |
//! | 辺 | 円柱面。軸から離れる向きが、隣り合うどの面の側にも向かない部分 | 水平な円板の縁を辺に沿って動かした形（斜円柱）のうち、隣り合う面ベクトルの間の向きで接する部分 |
//!
//! 形状ポリゴンの位相化（隣接）で、三角形の向きを塊ごとにそろえ、外（材料のない側）を決める。外は、塊の中の上から
//! 届く面（上側の包絡に出ている面）が上を向く向きとする（STL の頂点の順は外向きとは限らないため、形から決める）。
//! 外向きの法線で凹か平らな辺と、縁でなくつながる辺がすべて凹か平らな頂点を外す。外した要素は、隣り合う面の要素に
//! 覆われ、逆オフセット形状の面に出ない。向きをそろえられない塊・上から届く面がない塊は外を決められないため、面ごとに
//! 上向きにそろえ、辺・頂点を外さない。下を向く面は、閉じた塊（縁のない塊）では真上に塊の材料と上を向く面があり
//! 上から届かないため、高さを求める索引に入れない。開いた塊では面の両側から工具が届くことがあるため、上側に
//! ずらした要素も索引に入れ、下を向く面に隣り合う辺は外さない（隠れている面の上側の要素は、上から先に当たる面より
//! 低いため、高さを変えない）。辺の範囲は、辺から面の内側へ向かう向き（面の 3 つ目の頂点で決まる）で決める
//! （凸の辺では、外向きの法線の間と同じ範囲）。
//!
//! 要素と鉛直線の交点は geo_algorithms の交差演算で、要素の式から求める（要素を三角形に分けない）。要素は、決める
//! 高さの上限（最も高い点の高さ）の高い順に評価し、それまでの最も高い点が次の要素の上限以上になった時点で打ち切る
//! （面の向きによらず、結果を変えない）。走査線の区間の弦から上側の面が上に出る量の最大も、要素を走査線の鉛直な
//! 平面で切った形の式から求める（`rise_above_chord`）。

use geo_algorithms::{
    Circle2D, CrossIntersection, CylindricalSurface3D, Direction3D, IntersectionGeometry,
    LineSegment2D, Point2D, Point3D, Ray3D, SphericalSurface3D, Triangle3D, TriangleMesh3D,
    TriangleMeshAdjacency, Vector3D,
};
use geo_contracts::{
    Circle2DConstructor, CylindricalSurface3DConstructor, LineSegment2DConstructor,
    Ray3DConstructor, SphericalSurface3DConstructor, ToleranceSettings, Triangle3DBoundaryAccess,
    Triangle3DConstructor, default_kernel_numerical_zero_tolerance,
    default_orthogonality_dot_error_tolerance,
};

use crate::inverse_offset::{CutterShape, MeshTriangles, XyBucketIndex, cross, sub};
use crate::product_surface::ProductSurface;
use crate::solver::CamSolverError;

pub use display::{InverseOffsetPart, InverseOffsetPartKind};

/// 逆オフセット形状
///
/// 頂点・辺の要素は、製品形状の頂点の番号で持つ。球面・円柱面と辺の範囲を決める向きは持たず、使うときに頂点の位置と
/// 工具の半径から作る（細かいメッシュでもメモリを抑える）。
#[derive(Debug, Clone)]
pub struct InverseOffsetShape {
    shape: CutterShape,
    /// 製品形状の頂点
    points: Vec<[f64; 3]>,
    faces: Vec<Triangle3D<f64>>,
    /// 面ごとの役割（高さを求める索引に入るか、外を決められなかった塊の面か）
    face_kinds: Vec<InverseOffsetPartKind>,
    /// 開いた塊の下を向く面を、上側（外向きと逆の向き）にずらした三角形
    upper_sides: Vec<Triangle3D<f64>>,
    vertices: Vec<VertexElement>,
    /// 頂点の要素の、つながる辺のもう一方の端点（`points` の添字。要素ごとの範囲は `VertexElement::neighbors`）
    vertex_neighbors: Vec<u32>,
    edges: Vec<EdgeElement>,
    /// 辺の要素の、隣り合う面の辺にない頂点（`points` の添字。要素ごとの範囲は `EdgeElement::faces`）
    edge_faces: Vec<u32>,
    /// 要素の XY 範囲の索引（`elements` の添字を返す）
    index: XyBucketIndex,
    elements: Vec<Element>,
    /// 要素ごとの、要素が決める高さの上限（最も高い点の高さ）。要素は上限の高い順に並べる（升目の候補もこの順になり、
    /// 評価を打ち切れる）
    uppers: Vec<f64>,
    xy_min: [f64; 2],
    xy_max: [f64; 2],
}

/// 要素（それぞれの並びの添字）
#[derive(Debug, Clone, Copy)]
enum Element {
    Face(u32),
    UpperSide(u32),
    Vertex(u32),
    Edge(u32),
}

/// 三角形の外の決まり方
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outward {
    /// 外を決められない（面ごとに上向きにそろえた）
    Unknown,
    /// 閉じた塊（どの辺にも面がちょうど 2 つある塊）で外を決めた
    Closed,
    /// 開いた塊で外を決めた
    Open,
}

/// 頂点のオフセット（ボールは球面、フラットは水平な円板）
#[derive(Debug, Clone, Copy)]
struct VertexElement {
    /// 頂点（`points` の添字）
    point: u32,
    /// つながる辺のもう一方の端点（球面を切り取る平面を決める）の、`vertex_neighbors` の範囲
    neighbors: [u32; 2],
}

/// 辺のオフセット（ボールは円柱面、フラットは水平な円板の縁を辺に沿って動かした形）
#[derive(Debug, Clone, Copy)]
struct EdgeElement {
    /// 両端（`points` の添字）
    ends: [u32; 2],
    /// 隣り合う面の、辺にない頂点（範囲を決める向きを作る。`edge_range`）の、`edge_faces` の範囲
    faces: [u32; 2],
}

impl InverseOffsetShape {
    /// 製品形状の三角形メッシュと工具の形から作る（面積のない三角形は使わない）
    ///
    /// # Errors
    ///
    /// 工具の半径が正の有限値でない場合、面積のある三角形がない場合、頂点・三角形が多すぎて要素に番号を付けられない
    /// 場合。
    pub fn new(mesh: &TriangleMesh3D<f64>, shape: CutterShape) -> Result<Self, CamSolverError> {
        Self::build(mesh, shape, true)
    }

    /// `exclude_concave` が偽の場合は、凹の辺・凹の頂点も外さない（外しても上側の面が変わらないことの確かめに使う）
    fn build(
        mesh: &TriangleMesh3D<f64>,
        shape: CutterShape,
        exclude_concave: bool,
    ) -> Result<Self, CamSolverError> {
        let radius = shape.radius();
        if !(radius.is_finite() && radius > 0.0) {
            return Err(CamSolverError::InvalidInput(
                "inverse offset shape requires a positive finite cutter radius".to_string(),
            ));
        }
        let MeshTriangles {
            vertices,
            triangles,
            xy_min,
            xy_max,
        } = MeshTriangles::new(mesh)?;
        // 要素（面・上側の面は三角形ごと、辺は三角形ごとに 3 つまで、頂点）の数まで、番号を u32 で表せる大きさ
        if u32::try_from(vertices.len() + 6 * triangles.len()).is_err() {
            return Err(CamSolverError::InvalidInput(
                "geometry has too many triangles for the inverse offset shape".to_string(),
            ));
        }
        let adjacency = TriangleMeshAdjacency::from_triangles(vertices.len(), &triangles);
        let (triangles, outward) = orient_outward(mesh, &adjacency, triangles, &vertices)?;
        let normals: Vec<[f64; 3]> = triangles
            .iter()
            .map(|triangle| unit_normal(triangle.map(|vertex| vertices[vertex])))
            .collect();
        let kept_edges: Vec<bool> = (0..adjacency.edge_count())
            .map(|edge| {
                !exclude_concave
                    || !is_concave_or_flat(
                        adjacency.edge_vertices(edge),
                        adjacency.edge_triangles(edge),
                        (&triangles, &vertices),
                        &normals,
                        &outward,
                    )
            })
            .collect();

        let mut built = Self {
            shape,
            points: vertices,
            faces: Vec::new(),
            face_kinds: Vec::new(),
            upper_sides: Vec::new(),
            vertices: Vec::new(),
            vertex_neighbors: Vec::new(),
            edges: Vec::new(),
            edge_faces: Vec::new(),
            index: XyBucketIndex::from_bounds(0, |_| EMPTY_BOUNDS, radius, xy_min, xy_max),
            elements: Vec::new(),
            uppers: Vec::new(),
            xy_min,
            xy_max,
        };
        // 要素ごとの XY 範囲（索引に入れるまで持つ）
        let mut bounds = Vec::new();
        let flat = default_orthogonality_dot_error_tolerance::<f64>();
        for ((triangle, normal), &outward) in triangles.iter().zip(&normals).zip(&outward) {
            let corners = triangle.map(|vertex| built.points[vertex]);
            let Some(face) = offset_triangle(corners, *normal, shape) else {
                continue;
            };
            // 上を向かない面（鉛直な面・アンダーカットの面）の要素は、高さを求める索引に入れない
            if normal[2] >= flat {
                let element = Element::Face(built.faces.len() as u32);
                built.push_face(&face, element, &mut bounds);
            }
            built.faces.push(face);
            built.face_kinds.push(match outward {
                Outward::Unknown => InverseOffsetPartKind::UnorientedFace,
                _ if normal[2] >= flat => InverseOffsetPartKind::IndexedFace,
                _ => InverseOffsetPartKind::UnindexedFace,
            });
            // 開いた塊の下を向く面は、上から届くことがあるため、上側にずらした要素を索引に入れる
            if outward == Outward::Open && normal[2] <= -flat {
                let reversed = normal.map(|component| -component);
                if let Some(upper) = offset_triangle(corners, reversed, shape) {
                    let element = Element::UpperSide(built.upper_sides.len() as u32);
                    built.push_face(&upper, element, &mut bounds);
                    built.upper_sides.push(upper);
                }
            }
        }

        // 頂点・辺の要素の最も高い点の、頂点・辺からの高さ（ボールは球面・円柱面の半径、フラットは円板の高さのまま）
        let rise = match shape {
            CutterShape::Ball { radius } => radius,
            CutterShape::Flat { .. } => 0.0,
        };
        // 要素ごとの、範囲を決める向き（作り直さないように使い回す）
        let mut alongs: Vec<[f64; 3]> = Vec::new();
        for (vertex, &point) in built.points.iter().enumerate() {
            let edges = adjacency.vertex_edges(vertex);
            if edges.is_empty() {
                continue;
            }
            // 縁でなく、つながる辺がすべて凹（または平ら）の頂点は外す
            let interior = edges
                .iter()
                .all(|&edge| adjacency.edge_triangles(edge as usize).len() == 2);
            if interior && edges.iter().all(|&edge| !kept_edges[edge as usize]) {
                continue;
            }
            let neighbors = edges.iter().map(|&edge| {
                let [first, second] = adjacency.edge_vertices(edge as usize);
                if first == vertex { second } else { first }
            });
            alongs.clear();
            alongs.extend(
                neighbors
                    .clone()
                    .map(|neighbor| sub(built.points[neighbor], point)),
            );
            let center = [[point[0], point[1]]];
            let bound = match shape {
                // ボールの頂点は、球面のうち範囲の向きの部分が効く
                CutterShape::Ball { radius } => {
                    reach_bounds(&center, sphere_directions_xy(&alongs), radius)
                }
                // フラットの頂点は、範囲に真上の向きがある（工具の底が頂点に乗る）場合だけ円板になる。それ以外の範囲は
                // 工具の底の縁が頂点に接する円弧（面積がない）で、つながる辺の要素の端と同じため外す
                CutterShape::Flat { .. } => {
                    if !in_range([0.0, 0.0, 1.0], alongs.iter().copied()) {
                        continue;
                    }
                    xy_bounds(&center, radius)
                }
            };
            bounds.push(bound);
            built
                .elements
                .push(Element::Vertex(built.vertices.len() as u32));
            built.uppers.push(point[2] + rise);
            let start = built.vertex_neighbors.len() as u32;
            built
                .vertex_neighbors
                .extend(neighbors.map(|neighbor| neighbor as u32));
            built.vertices.push(VertexElement {
                point: vertex as u32,
                neighbors: [start, built.vertex_neighbors.len() as u32],
            });
        }

        for (edge, _) in kept_edges.iter().enumerate().filter(|(_, kept)| **kept) {
            let ends = adjacency.edge_vertices(edge);
            let [start, end] = ends.map(|vertex| built.points[vertex]);
            // ボールの辺は、辺に垂直で範囲にある向きに、フラットの辺は、範囲にある水平な向きに、半径だけ離れた所が効く
            let (first, second) = match shape {
                CutterShape::Ball { .. } => {
                    // 長さのない辺は、端点の球で決まる（円柱面を作れない）
                    let direction = sub(end, start);
                    let Some(axis) = Direction3D::new(direction[0], direction[1], direction[2])
                    else {
                        continue;
                    };
                    let reference = perpendicular(axis);
                    let [first, along] = [reference, axis].map(|d| [d.x(), d.y(), d.z()]);
                    (first, cross(along, first))
                }
                CutterShape::Flat { .. } => ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
            };
            let first_face = built.edge_faces.len() as u32;
            built.edge_faces.extend(
                adjacency
                    .edge_triangles(edge)
                    .iter()
                    .filter_map(|&triangle| {
                        triangles[triangle as usize]
                            .into_iter()
                            .find(|vertex| !ends.contains(vertex))
                    })
                    .map(|third| third as u32),
            );
            let element = EdgeElement {
                ends: ends.map(|vertex| vertex as u32),
                faces: [first_face, built.edge_faces.len() as u32],
            };
            alongs.clear();
            alongs.extend(built.edge_range(&element));
            let segment = [start, end].map(|p| [p[0], p[1]]);
            bounds.push(reach_bounds(
                &segment,
                circle_directions_xy(first, second, &alongs),
                radius,
            ));
            built.elements.push(Element::Edge(built.edges.len() as u32));
            built.uppers.push(start[2].max(end[2]) + rise);
            built.edges.push(element);
        }
        // 作るときだけ使うものを、索引を作る前に手放す
        drop((adjacency, triangles, normals, outward, kept_edges, alongs));

        // 上限の高い順（同じ上限は作った順）に並べてから索引に入れる（升目の候補も同じ順になる）
        let mut order: Vec<u32> = (0..built.elements.len() as u32).collect();
        order.sort_unstable_by(|&first, &second| {
            built.uppers[second as usize]
                .total_cmp(&built.uppers[first as usize])
                .then(first.cmp(&second))
        });
        built.elements = order.iter().map(|&k| built.elements[k as usize]).collect();
        built.uppers = order.iter().map(|&k| built.uppers[k as usize]).collect();
        built.index = XyBucketIndex::from_bounds(
            order.len(),
            |element| bounds[order[element] as usize],
            radius,
            xy_min,
            xy_max,
        );
        Ok(built)
    }

    /// 面の要素を加える（XY の範囲は、`face_height` が高さを返す、面の縁から許容誤差までを含める）
    fn push_face(
        &mut self,
        face: &Triangle3D<f64>,
        element: Element,
        bounds: &mut Vec<([f64; 2], [f64; 2])>,
    ) {
        let corners = [face.vertex_a(), face.vertex_b(), face.vertex_c()];
        bounds.push(xy_bounds(&corners.map(|p| [p.x(), p.y()]), tolerance()));
        self.elements.push(element);
        self.uppers.push(
            corners
                .map(|p| p.z())
                .into_iter()
                .fold(f64::NEG_INFINITY, f64::max),
        );
    }

    pub fn shape(&self) -> CutterShape {
        self.shape
    }

    /// 製品形状の XY 範囲（min, max）
    pub fn xy_bounds(&self) -> ([f64; 2], [f64; 2]) {
        (self.xy_min, self.xy_max)
    }

    /// (x, y) における工具先端の高さ（逆オフセット形状の上側の面の高さから求める）。工具が形状に接触しない場合は
    /// `None`
    pub fn tip_height_at(&self, x: f64, y: f64) -> Option<f64> {
        let (highest, _) = self.highest_at(x, y, true);
        // 基準点（ボールは球の中心、フラットは底面の中心）から工具先端へ
        Some(highest? - self.shape.reference_offset())
    }

    /// (x, y) の鉛直線と要素の交点のうち最も高い点の高さと、評価した要素の数
    ///
    /// 候補は上限の高い順のため、`cut_off` が真の場合は、それまでの最も高い点が次の候補の上限以上になった時点で
    /// 打ち切る（残りの候補はそれより高くならない。外を決められない塊・開いた形でも結果を変えない）。交点は許容
    /// 誤差の分だけ要素の外を含み、上限をわずかに超えうるため、上限に許容誤差を足して比べる。
    fn highest_at(&self, x: f64, y: f64, cut_off: bool) -> (Option<f64>, usize) {
        let (highest, evaluated) = self.highest_element_at(x, y, cut_off);
        (highest.map(|(height, _)| height), evaluated)
    }

    /// (x, y) における工具先端の高さと、CL の面を与える要素（最も高い交点を持つ要素の番号）。工具が形状に接触しない
    /// 場合は `None`
    ///
    /// 要素ごとの面（走査線の断面）は上に凸か直線で、要素が効く範囲は凸のため、走査線の区間の両端で同じ要素が CL の面を
    /// 与えるなら、区間の弦は CL の面より上を通らない。
    pub(crate) fn tip_height_and_element_at(&self, x: f64, y: f64) -> Option<(f64, usize)> {
        let (highest, _) = self.highest_element_at(x, y, true);
        highest.map(|(height, element)| (height - self.shape.reference_offset(), element))
    }

    /// (x, y) における、要素 `element` の面から求めた工具先端の高さ（(x, y) が要素の効く範囲の外なら `None`）
    pub(crate) fn element_tip_height_at(&self, element: usize, x: f64, y: f64) -> Option<f64> {
        Some(self.element_height(element, x, y)? - self.shape.reference_offset())
    }

    /// (x, y) の鉛直線と要素の交点のうち最も高い点の高さとその要素と、評価した要素の数（打ち切りは `highest_at` と同じ）
    fn highest_element_at(&self, x: f64, y: f64, cut_off: bool) -> (Option<(f64, usize)>, usize) {
        let mut highest: Option<(f64, usize)> = None;
        let mut evaluated = 0;
        for &element in self.index.candidates(x, y) {
            let element = element as usize;
            if cut_off
                && highest.is_some_and(|(height, _)| height >= self.uppers[element] + tolerance())
            {
                break;
            }
            evaluated += 1;
            if let Some(height) = self.element_height(element, x, y)
                && highest.is_none_or(|(current, _)| height > current || current.is_nan())
            {
                highest = Some((height, element));
            }
        }
        (highest, evaluated)
    }

    /// (x, y) の鉛直線と要素 `element` の交点のうち最も高い点の高さ
    fn element_height(&self, element: usize, x: f64, y: f64) -> Option<f64> {
        // 半直線の始点は要素ごとに、その要素の最も低い点のすぐ下に置く（ほかの要素の高さで、交点の高さが桁落ちしない）
        let radius = self.shape.radius();
        let lowest = match self.elements[element] {
            Element::Face(face) => lowest_corner(&self.faces[face as usize]),
            Element::UpperSide(face) => lowest_corner(&self.upper_sides[face as usize]),
            Element::Vertex(vertex) => {
                self.vertex_point(&self.vertices[vertex as usize])[2] - radius
            }
            Element::Edge(edge) => {
                let [start, end] = self.edge_ends(&self.edges[edge as usize]);
                start[2].min(end[2]) - radius
            }
        };
        let ray = Ray3D::new(
            Point3D::new(x, y, lowest - 1.0),
            Vector3D::new(0.0, 0.0, 1.0),
        )
        .expect("the vertical direction is not zero");
        match self.elements[element] {
            Element::Face(face) => face_height(&self.faces[face as usize], x, y, &ray),
            Element::UpperSide(face) => face_height(&self.upper_sides[face as usize], x, y, &ray),
            Element::Vertex(vertex) => {
                self.vertex_height(&self.vertices[vertex as usize], x, y, &ray)
            }
            Element::Edge(edge) => self.edge_height(&self.edges[edge as usize], x, y, &ray),
        }
    }

    /// (x, y) における工具先端位置（ToolPath 座標）
    pub fn tip_point_at(&self, x: f64, y: f64) -> Option<Point3D<f64>> {
        self.tip_height_at(x, y).map(|z| Point3D::new(x, y, z))
    }

    /// 頂点の要素の頂点の位置
    fn vertex_point(&self, vertex: &VertexElement) -> [f64; 3] {
        self.points[vertex.point as usize]
    }

    /// 頂点の要素の、つながる辺のもう一方の端点の位置
    fn vertex_neighbors(&self, vertex: &VertexElement) -> impl Iterator<Item = [f64; 3]> + '_ {
        let [first, last] = vertex.neighbors.map(|k| k as usize);
        self.vertex_neighbors[first..last]
            .iter()
            .map(|&neighbor| self.points[neighbor as usize])
    }

    /// 辺の要素の両端の位置
    fn edge_ends(&self, edge: &EdgeElement) -> [[f64; 3]; 2] {
        edge.ends.map(|end| self.points[end as usize])
    }

    /// 辺の要素の範囲を決める向き g（範囲は、どの g とも内積が 0 以下の向きの部分）
    ///
    /// ボールは、隣り合う面ごとの、辺から面の内側へ向かう向き（辺に垂直。軸から離れる向きの範囲を決める）。フラットは
    /// 水平な向き（辺の点から (x, y) への水平な向きの範囲を決める。`flat_edge_range`）。
    fn edge_range(&self, edge: &EdgeElement) -> impl Iterator<Item = [f64; 3]> + Clone + '_ {
        let [start, end] = self.edge_ends(edge);
        let direction = sub(end, start);
        let [first, last] = edge.faces.map(|k| k as usize);
        let into_faces = self.edge_faces[first..last]
            .iter()
            .map(move |&third| across(sub(self.points[third as usize], start), direction));
        // ボールは面の内側への向きのまま、フラットは水平な向きにする
        let flat = matches!(self.shape, CutterShape::Flat { .. });
        let horizontal = flat.then(|| flat_edge_range(direction, into_faces.clone()));
        let ball = (!flat).then_some(into_faces);
        ball.into_iter()
            .flatten()
            .chain(horizontal.into_iter().flatten())
    }

    fn vertex_height(
        &self,
        vertex: &VertexElement,
        x: f64,
        y: f64,
        ray: &Ray3D<f64>,
    ) -> Option<f64> {
        let point = self.vertex_point(vertex);
        match self.shape {
            // 球面のうち、つながる辺に垂直な平面（頂点を通る）の、辺と反対の側の部分
            CutterShape::Ball { radius } => {
                let sphere = SphericalSurface3D::new_standard(point_of(point), radius)
                    .expect("the tool radius is positive");
                highest(sphere.intersection(ray, tolerance()), |center| {
                    let outward = sub(center, point);
                    self.vertex_neighbors(vertex).all(|neighbor| {
                        let along = sub(neighbor, point);
                        dot(outward, along) <= range_slack(outward, along)
                    })
                })
            }
            CutterShape::Flat { radius } => {
                ((x - point[0]).hypot(y - point[1]) <= radius).then_some(point[2])
            }
        }
    }

    fn edge_height(&self, edge: &EdgeElement, x: f64, y: f64, ray: &Ray3D<f64>) -> Option<f64> {
        let [start, end] = self.edge_ends(edge);
        let direction = sub(end, start);
        let length_squared = dot(direction, direction);
        match self.shape {
            // 円柱面のうち、軸への垂線の足が辺の中にあり、軸から離れる向きが隣り合うどの面の側にも向かない部分（辺が
            // 最も近い点になる範囲）。長さのない辺は、作るときに外す
            CutterShape::Ball { radius } => {
                let axis = Direction3D::new(direction[0], direction[1], direction[2])?;
                let cylinder =
                    CylindricalSurface3D::new(point_of(start), axis, perpendicular(axis), radius)
                        .expect("the tool radius is positive");
                highest(cylinder.intersection(ray, tolerance()), |center| {
                    let along = dot(sub(center, start), direction) / length_squared;
                    if !(0.0..=1.0).contains(&along) {
                        return false;
                    }
                    let foot = [0, 1, 2].map(|k| start[k] + along * direction[k]);
                    let outward = sub(center, foot);
                    in_range(outward, self.edge_range(edge))
                })
            }
            // 円板を辺に沿って動かした形のうち範囲の部分: XY に投影した辺と、(x, y) を中心とする半径 r1 の円の交点の
            // うち、交点から (x, y) への向きが範囲にある点の高さ。辺の高さは辺に沿って線形に変わるため、円の内側の部分の
            // 最も高い点は交点か端点（端点が最も高い場合は、頂点の範囲に真上の向きがあり頂点の円板で決まるか、頂点に
            // つながる辺・面の要素がより高い）
            CutterShape::Flat { radius } => {
                let projected = LineSegment2D::new(
                    Point2D::new(start[0], start[1]),
                    Point2D::new(end[0], end[1]),
                )?;
                let circle =
                    Circle2D::new(Point2D::new(x, y), radius).expect("the tool radius is positive");
                let horizontal_squared = direction[0] * direction[0] + direction[1] * direction[1];
                // 交点は端点から許容誤差まで辺の外を含むため、辺の中に収めて高さを求める（辺の外へ延ばさない）
                let height = |point: Point2D<f64>| {
                    let along = ((point.x() - start[0]) * direction[0]
                        + (point.y() - start[1]) * direction[1])
                        / horizontal_squared;
                    start[2] + along.clamp(0.0, 1.0) * direction[2]
                };
                let geometry = projected.intersection(&circle, tolerance()).geometry;
                let points = match &geometry {
                    IntersectionGeometry::Point2D(point) => std::slice::from_ref(point),
                    IntersectionGeometry::Points2D(points) => points.as_slice(),
                    _ => &[],
                };
                points
                    .iter()
                    .filter(|point| {
                        in_range([x - point.x(), y - point.y(), 0.0], self.edge_range(edge))
                    })
                    .map(|&point| height(point))
                    .reduce(f64::max)
            }
        }
    }
}

/// 三角形の頂点の最も低い高さ
fn lowest_corner(face: &Triangle3D<f64>) -> f64 {
    [face.vertex_a(), face.vertex_b(), face.vertex_c()]
        .map(|p| p.z())
        .into_iter()
        .fold(f64::INFINITY, f64::min)
}

/// 面の要素と、(x, y) の鉛直線 `ray` の交点の高さ
///
/// 交点の判定の許容誤差は面の中の距離のため、急な面では XY で浮動小数点の 1 つ分より小さくなり、隣り合う要素との
/// 境目に、どの要素も高さを決めない隙間ができうる（走査線は要素の境目を浮動小数点の精度まで二分するため、その隙間に
/// 点を置き、低い要素の高さまで下ろす）。そのため、鉛直線が面から外れても、XY で面の縁から許容誤差までなら、縁の
/// 最も近い点の高さとする（工具の半径が許容誤差だけ大きい場合と同じで、削り込む側にはずれない）
fn face_height(face: &Triangle3D<f64>, x: f64, y: f64, ray: &Ray3D<f64>) -> Option<f64> {
    highest(face.intersection(ray, tolerance()), |_| true).or_else(|| {
        let corners =
            [face.vertex_a(), face.vertex_b(), face.vertex_c()].map(|p| [p.x(), p.y(), p.z()]);
        (0..3)
            .filter_map(|k| {
                let (start, end) = (corners[k], corners[(k + 1) % 3]);
                let along = sub(end, start);
                let length_squared = along[0] * along[0] + along[1] * along[1];
                if length_squared == 0.0 {
                    return None;
                }
                let t = (((x - start[0]) * along[0] + (y - start[1]) * along[1]) / length_squared)
                    .clamp(0.0, 1.0);
                let near = (x - (start[0] + t * along[0])).hypot(y - (start[1] + t * along[1]))
                    <= tolerance();
                near.then(|| start[2] + t * along[2])
            })
            .reduce(f64::max)
    })
}

/// 三角形 `corners` を、単位法線 `normal` の向きに工具の形でずらした三角形（ボールは法線の向きに半径、フラットは
/// 法線を水平面に射影した向きに半径）。面積がなくなる場合は `None`
fn offset_triangle(
    corners: [[f64; 3]; 3],
    normal: [f64; 3],
    shape: CutterShape,
) -> Option<Triangle3D<f64>> {
    let offset = match shape {
        CutterShape::Ball { radius } => normal.map(|component| component * radius),
        CutterShape::Flat { radius } => {
            let slope = normal[0].hypot(normal[1]);
            if slope < default_kernel_numerical_zero_tolerance::<f64>() {
                [0.0; 3]
            } else {
                [radius * normal[0] / slope, radius * normal[1] / slope, 0.0]
            }
        }
    };
    let [a, b, c] = corners.map(|p| point_of([0, 1, 2].map(|k| p[k] + offset[k])));
    Triangle3D::new(a, b, c)
}

/// 交点のうち、`in_range` を満たす最も高い点の高さ
fn highest(
    result: geo_algorithms::IntersectionResult<f64>,
    in_range: impl Fn([f64; 3]) -> bool,
) -> Option<f64> {
    let coordinates = |point: &Point3D<f64>| [point.x(), point.y(), point.z()];
    let points: Vec<[f64; 3]> = match result.geometry {
        IntersectionGeometry::Point(point) => vec![coordinates(&point)],
        IntersectionGeometry::Points(points) => points.iter().map(coordinates).collect(),
        _ => Vec::new(),
    };
    points
        .into_iter()
        .filter(|&point| in_range(point))
        .map(|point| point[2])
        .reduce(f64::max)
}

/// 交差演算の許容誤差
fn tolerance() -> f64 {
    default_kernel_numerical_zero_tolerance::<f64>()
}

/// 範囲の判定（内積が 0 以下）の、向きの長さに比べた余裕（境目では、隣の要素が同じ高さを決める）
fn range_slack(first: [f64; 3], second: [f64; 3]) -> f64 {
    default_orthogonality_dot_error_tolerance::<f64>()
        * dot(first, first).sqrt()
        * dot(second, second).sqrt()
}

/// 向き `direction` が範囲にあるか（範囲を決めるどの向き g とも、内積が余裕を含めて 0 以下）
fn in_range(direction: [f64; 3], range: impl IntoIterator<Item = [f64; 3]>) -> bool {
    range
        .into_iter()
        .all(|bound| dot(direction, bound) <= range_slack(direction, bound))
}

/// フラットの辺の範囲を決める水平な向き（`into_faces` は、隣り合う面ごとの、辺から面の内側へ向かう向き）
///
/// 工具は上から近づくため、工具の底の縁が辺の点に接するのは、隣り合う面ベクトルの間（辺に垂直で、どの面の内側へも
/// 向かない向き w）に、水平な成分が、辺の点から工具の中心 (x, y) への水平な向き h の向きで、上下の成分が下を向かない
/// ものがある場合。辺の向きを a（a_z >= 0 にそろえる）とすると、辺に垂直で水平な成分が h の向きの w は (a_z h, −h·a)
/// の向きのため、w の条件 w·t <= 0（t は面の内側への向き）は h の条件 h·(a_z t − t_z a)_xy <= 0 に、上下の成分の
/// 条件は h·a_xy <= 0（h は下りの向き）になる。水平な辺で、隣り合う面ベクトルの間に真上の向きがある場合（尾根）は、
/// 工具の底が辺に乗るため、すべての h を範囲にする（空の列を返す）
fn flat_edge_range(
    direction: [f64; 3],
    into_faces: impl Iterator<Item = [f64; 3]> + Clone,
) -> impl Iterator<Item = [f64; 3]> + Clone {
    let up = [0.0, 0.0, 1.0];
    let a = if direction[2] < 0.0 {
        direction.map(|component| -component)
    } else {
        direction
    };
    let ridge = a[2] <= range_slack(a, up) && in_range(up, into_faces.clone());
    // 長さのない向き（鉛直な辺の上下の条件、水平な面の内側への向き）は条件にならない
    into_faces
        .map(move |t| [a[2] * t[0] - t[2] * a[0], a[2] * t[1] - t[2] * a[1], 0.0])
        .chain([[a[0], a[1], 0.0]])
        .filter(move |bound| !ridge && (bound[0] != 0.0 || bound[1] != 0.0))
}

/// 三角形 `[a, b, c]` の、頂点の順（右ねじ）の単位法線
fn unit_normal([a, b, c]: [[f64; 3]; 3]) -> [f64; 3] {
    let n = cross(sub(b, a), sub(c, a));
    let norm = dot(n, n).sqrt();
    n.map(|component| component / norm)
}

/// 三角形の向きを塊ごとにそろえ、法線が外（材料のない側）を向くように頂点の順を決めた三角形と、三角形ごとの、外の
/// 決まり方
///
/// 外は、塊の中の、上から届く面（上側の包絡に出ている面。3 軸では工具が上から近づく）が上を向く向きとする。向きを
/// そろえられない塊と、上から届く面がない塊は外を決められないため、面ごとに上向きにそろえる。
fn orient_outward(
    mesh: &TriangleMesh3D<f64>,
    adjacency: &TriangleMeshAdjacency,
    mut triangles: Vec<[usize; 3]>,
    vertices: &[[f64; 3]],
) -> Result<(Vec<[usize; 3]>, Vec<Outward>), CamSolverError> {
    let orientation = adjacency.orient(&triangles);
    for (triangle, &reversed) in triangles.iter_mut().zip(&orientation.reversed) {
        if reversed {
            triangle.swap(1, 2);
        }
    }
    let corners = |triangle: &[usize; 3]| triangle.map(|vertex| vertices[vertex]);
    let centroid = |triangle: &[usize; 3]| {
        let [a, b, c] = corners(triangle);
        [0, 1, 2].map(|k| (a[k] + b[k] + c[k]) / 3.0)
    };
    // 高い面から順に、上から届くかを確かめる（塊ごとに、最初に見つかった面で外を決める）
    let surface = ProductSurface::new(mesh)?;
    let mut order: Vec<usize> = (0..triangles.len()).collect();
    order.sort_by(|&first, &second| {
        centroid(&triangles[second])[2].total_cmp(&centroid(&triangles[first])[2])
    });
    let mut flip: Vec<Option<bool>> = vec![None; orientation.orientable.len()];
    let mut undecided = orientation
        .orientable
        .iter()
        .filter(|&&orientable| orientable)
        .count();
    let tolerance = ToleranceSettings::<f64>::standard().distance_tolerance;
    for triangle in order {
        if undecided == 0 {
            break;
        }
        let component = orientation.components[triangle];
        if !orientation.orientable[component] || flip[component].is_some() {
            continue;
        }
        let normal = unit_normal(corners(&triangles[triangle]));
        if normal[2].abs() < default_orthogonality_dot_error_tolerance::<f64>() {
            continue;
        }
        let [x, y, z] = centroid(&triangles[triangle]);
        if surface
            .height_at(x, y)
            .is_some_and(|height| z >= height - tolerance)
        {
            flip[component] = Some(normal[2] < 0.0);
            undecided -= 1;
        }
    }
    // 縁の辺・3 つ以上の面の辺がある塊は開いている
    let mut open = vec![false; orientation.orientable.len()];
    for edge in 0..adjacency.edge_count() {
        let edge_triangles = adjacency.edge_triangles(edge);
        if edge_triangles.len() != 2 {
            for &triangle in edge_triangles {
                open[orientation.components[triangle as usize]] = true;
            }
        }
    }
    let mut outward = Vec::with_capacity(triangles.len());
    for (triangle, &component) in triangles.iter_mut().zip(&orientation.components) {
        let reverse = match flip[component] {
            Some(flip) => flip,
            None => unit_normal(corners(triangle))[2] < 0.0,
        };
        if reverse {
            triangle.swap(1, 2);
        }
        outward.push(match (flip[component], open[component]) {
            (None, _) => Outward::Unknown,
            (Some(_), false) => Outward::Closed,
            (Some(_), true) => Outward::Open,
        });
    }
    Ok((triangles, outward))
}

/// 辺が凹か平らか（隣り合う面がちょうど 2 つで、ともに外を決められた場合だけ判定し、それ以外は偽。開いた塊で下を
/// 向く面に隣り合う辺は、面の上側から工具が届くことがあり、上側から見ると凹凸が逆になるため偽）
///
/// 一方の面の外向きの法線で、もう一方の面の辺にない頂点が、面を含む平面の外の側にあれば凸。わずかでも凸の辺は残す
/// （面の要素は辺から離れる向きにずれ、間を辺の要素が埋めるため。フラットは面ごとに工具の半径だけずれるため、ほぼ
/// 平らな凸の辺でも間が大きく開く）。外向きの法線で決めるため、工具の向きによらない。
fn is_concave_or_flat(
    edge: [usize; 2],
    edge_triangles: &[u32],
    (triangles, vertices): (&[[usize; 3]], &[[f64; 3]]),
    normals: &[[f64; 3]],
    outward: &[Outward],
) -> bool {
    let &[first, second] = edge_triangles else {
        return false;
    };
    let (first, second) = (first as usize, second as usize);
    if outward[first] == Outward::Unknown || outward[second] == Outward::Unknown {
        return false;
    }
    let downward = |triangle: usize| {
        normals[triangle][2] <= -default_orthogonality_dot_error_tolerance::<f64>()
    };
    if (outward[first] == Outward::Open || outward[second] == Outward::Open)
        && (downward(first) || downward(second))
    {
        return false;
    }
    let Some(&other) = triangles[second]
        .iter()
        .find(|vertex| !edge.contains(vertex))
    else {
        return false;
    };
    let side = dot(sub(vertices[other], vertices[edge[0]]), normals[first]);
    // 法線が逆を向く（面が 90 度より深く折り返す）辺で、もう一方の面が同じ平面にある場合は、裏表の面が重なる厚みの
    // ない縁のため、凸として残す
    if dot(normals[first], normals[second]) < 0.0 {
        return side > tolerance();
    }
    side >= 0.0
}

/// `vector` の、向き `direction` に垂直な成分
fn across(vector: [f64; 3], direction: [f64; 3]) -> [f64; 3] {
    let scale = dot(vector, direction) / dot(direction, direction);
    [0, 1, 2].map(|k| vector[k] - scale * direction[k])
}

/// 軸 `axis` に垂直な向き
fn perpendicular(axis: Direction3D<f64>) -> Direction3D<f64> {
    let a = [axis.x(), axis.y(), axis.z()];
    let helper = if a[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let p = cross(a, helper);
    Direction3D::new(p[0], p[1], p[2]).expect("the helper axis is not parallel to the edge")
}

/// 点の列 `points` から、XY 成分が `directions`（min, max）に入る単位ベクトルの向きに `radius` だけ離れた点の XY 範囲
/// （頂点・辺の要素が効く XY 範囲）。`directions` がなければ（効く向きがない）、どの升目にも入らない空の範囲
///
/// 範囲の判定は内積に余裕 ε を持つため、効く向きは境から広がる。2 つの境がほとんど重なる角では、角が ε より大きく
/// 動くため、向きを √ε だけ広げる。交点は許容誤差の分だけ要素の外を含むため、その分も広げる。
fn reach_bounds(
    points: &[[f64; 2]],
    directions: Option<([f64; 2], [f64; 2])>,
    radius: f64,
) -> ([f64; 2], [f64; 2]) {
    let Some((low, high)) = directions else {
        return EMPTY_BOUNDS;
    };
    let (min, max) = xy_bounds(points, 0.0);
    let margin = radius * default_orthogonality_dot_error_tolerance::<f64>().sqrt() + tolerance();
    (
        [
            min[0] + radius * low[0] - margin,
            min[1] + radius * low[1] - margin,
        ],
        [
            max[0] + radius * high[0] + margin,
            max[1] + radius * high[1] + margin,
        ],
    )
}

/// どの升目にも入らない空の XY 範囲（min が max より大きい）
const EMPTY_BOUNDS: ([f64; 2], [f64; 2]) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);

/// 単位ベクトルにした `candidates` とその逆向きのうち、範囲 `range` にあるものの XY 成分の範囲（min, max。なければ
/// `None`）
fn directions_xy(candidates: &[[f64; 3]], range: &[[f64; 3]]) -> Option<([f64; 2], [f64; 2])> {
    candidates
        .iter()
        .filter_map(|&candidate| {
            let norm = dot(candidate, candidate).sqrt();
            (norm > 0.0).then(|| candidate.map(|component| component / norm))
        })
        .flat_map(|unit| [unit, unit.map(|component| -component)])
        .filter(|&unit| in_range(unit, range.iter().copied()))
        .fold(None, |bounds, unit| {
            let [x, y] = [unit[0], unit[1]];
            Some(match bounds {
                None => ([x, y], [x, y]),
                Some((min, max)) => (
                    [min[0].min(x), min[1].min(y)],
                    [max[0].max(x), max[1].max(y)],
                ),
            })
        })
}

/// 互いに垂直な単位ベクトル `first`・`second` の平面の単位円のうち、範囲 `range` にある向き（円の弧）の XY 成分の範囲
///
/// 範囲は原点を通る半平面の共通部分のため、円の弧になる。弧の上で X・Y 成分が最大・最小になるのは、弧の端（半平面の
/// 境の向き）か、円の全体で最大・最小になる向きのため、それらのうち範囲にあるものから求める。
fn circle_directions_xy(
    first: [f64; 3],
    second: [f64; 3],
    range: &[[f64; 3]],
) -> Option<([f64; 2], [f64; 2])> {
    let combine = |a: f64, b: f64| [0, 1, 2].map(|k| a * first[k] + b * second[k]);
    // 円の全体で X・Y 成分が最大・最小になる向きと、半平面の境の向き
    let candidates: Vec<[f64; 3]> = (0..2)
        .map(|axis| combine(first[axis], second[axis]))
        .chain(
            range
                .iter()
                .map(|bound| combine(-dot(*bound, second), dot(*bound, first))),
        )
        .collect();
    directions_xy(&candidates, range)
}

/// 単位球面のうち、範囲 `range` にある向き（球面の多角形）の XY 成分の範囲
///
/// 範囲は原点を通る半空間の共通部分のため、球面の多角形になる。その上で X・Y 成分が最大・最小になるのは、多角形の角
/// （2 つの境の大円の交点）、辺（境の大円）の上で最大・最小になる所、球面の全体で最大・最小になる向きのため、それらの
/// うち範囲にあるものから求める。角の候補は境の数の 2 乗に比例するため、境が `MAX_SPHERE_BOUNDS` より多い頂点（細かく
/// 分けた円の中心など）は、球面の全体（XY 成分は −1〜1）とする。
fn sphere_directions_xy(range: &[[f64; 3]]) -> Option<([f64; 2], [f64; 2])> {
    if range.len() > MAX_SPHERE_BOUNDS {
        return Some(([-1.0, -1.0], [1.0, 1.0]));
    }
    let axes = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    let mut candidates: Vec<[f64; 3]> = axes.to_vec();
    for (index, &bound) in range.iter().enumerate() {
        let length_squared = dot(bound, bound);
        if length_squared == 0.0 {
            continue;
        }
        // 境の大円の上で X・Y 成分が最大・最小になる向き（軸の向きを境の平面へ射影したもの）
        for axis in axes {
            let scale = dot(axis, bound) / length_squared;
            candidates.push([0, 1, 2].map(|k| axis[k] - scale * bound[k]));
        }
        // 2 つの境の大円の交点
        for &other in &range[index + 1..] {
            candidates.push(cross(bound, other));
        }
    }
    directions_xy(&candidates, range)
}

/// 効く向きを角から求める頂点の、つながる辺の数の上限
const MAX_SPHERE_BOUNDS: usize = 32;

/// 点の列の XY 範囲を `margin` だけ広げたもの
fn xy_bounds(points: &[[f64; 2]], margin: f64) -> ([f64; 2], [f64; 2]) {
    let mut min = [f64::INFINITY; 2];
    let mut max = [f64::NEG_INFINITY; 2];
    for point in points {
        for k in 0..2 {
            min[k] = min[k].min(point[k] - margin);
            max[k] = max[k].max(point[k] + margin);
        }
    }
    (min, max)
}

fn point_of(p: [f64; 3]) -> Point3D<f64> {
    Point3D::new(p[0], p[1], p[2])
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

mod chord_rise;
mod display;
#[cfg(test)]
mod tests;
