//! 制約つきのドロネー分割と、許容弦誤差による細分化（設計書 6.1〜6.3）
//!
//! 範囲の多角形の辺を制約の辺にして、三角形分割の座標（格子の間隔で割った (u, v)。格子のマスが正方形になる）で
//! ドロネー分割する。外から制約の辺を越えるたびに内と外が入れ替わるとして、範囲の内側の三角形を選ぶ。
//!
//! u・v の両方に刻みのある曲面では、初めに範囲の内側に刻みの格子で点を置く。その後、内側の三角形ごとに、(u, v) の
//! 重心と 3 つの辺の中点を曲面の上で評価し、三角形（辺）の同じ位置の点との離れ（曲面の法線の向きの成分）を測る。
//! 重心の離れか、辺の中点の離れから見積もった三角形の中の離れの最大（2 次式で補う）が許容弦誤差を超えれば、重心と
//! 制約でない辺の中点のうち離れの大きいほうに点を足す。三角形の法線と、重心での曲面の法線のなす角が上限（60 度）を
//! 超える三角形（曲面に垂直に立つ三角形など。頂点は曲面の上にあるので、法線の向きの離れでは見つからない）には、
//! 重心に点を足す。極でつぶれて結果から除く三角形（2 つの頂点が同じ極の点）は、3 次元では線分で、それが (u, v) で
//! 覆う範囲は隣の三角形が 3 次元で覆うので、離れも法線も見ない。辺の (u, v) の幅では分けない（極や円錐の頂点の
//! 近くでは、(u, v) の幅が広くても曲面の上では短く、境界の辺に接する三角形を分け続けてしまうため）。
//!
//! 制約の辺（境界・切れ目・極の線）は分けない。制約の辺の中点の離れが許容弦誤差を超える三角形では、その離れを上限
//! とする（分けられない辺に接する三角形のほかの辺と内側は、どこに点を足してもその辺の離れの程度より小さくできない
//! ので、点を足し続けないため）。同じ理由で、制約の辺の離れだけで法線のなす角が上限を超えうる三角形は、法線の角
//! では分けない（`forced_by_constraint`）。
//!
//! 境界の点は、ループの点の 3 次元の点（隣の面と同じ点）を三角形の頂点にし、曲面の (u, v) の点から離れていてよい
//! （境界の浮き）。内側の点は、境界の浮きを境界のそばの内側へなめらかに広げた形（`blend`）の上に置き、離れも
//! その形から測る。境界のそばの三角形は、浮いた境界になめらかにつながる形に、許容弦誤差で沿う。元の曲面から
//! 許容弦誤差を超えて離れる三角形を、境界の浮きか制約の辺の離れのために受け入れたら、結果に印を付ける
//! （`FaceTriangulation::boundary_deviation_accepted`）。
//!
//! 3 次元の幅（最も長い辺に、向かいの頂点から下ろした高さ）が、許される離れ（許容弦誤差か、境界から来た離れ）より
//! 小さい三角形も、法線の角では分けない。三角形のどの点も、最も長い辺から幅より離れないので、傾いても、辺の離れより
//! 許される離れを超えては曲面から離れない。分けられない辺に沿って並ぶ細い三角形や、曲面が狭い幅で折り返す所の
//! 三角形は、どこまで分けても法線の向きが合わず、点を足し続けてしまうため。
//!
//! 頂点の数か繰り返しの回数の上限に届いたら、そこで点を足すのを終え、そこまでの三角形を、終えた理由と一緒に返す
//! （`FaceTriangulation::stopped_by`）。足す点が既にある点で、点を足しても変わらない三角形が残ったときも、繰り返しの
//! 上限に届いたときと同じく、足し終えていないとして返す（その三角形は、点を足さずに受け入れる）。どこで終えても、三角形は範囲の全体を覆う（点を 1 つ足すごとに、範囲の
//! 全体の三角形分割になっているため）。初めの格子の点の数が上限を超えるときは、上限に収まる粗い格子を置いて終える
//! （その後の細分化には入らない。頂点の数は、すでに上限の近くにあるため）。上限で終えた三角形には、許容弦誤差か
//! 法線の角の上限を超える三角形（曲面に垂直に立つ三角形を含む）が残りうる。

use std::collections::{HashMap, HashSet};

use spade::handles::{FixedFaceHandle, FixedVertexHandle, InnerTag};
use spade::{ConstrainedDelaunayTriangulation, Point2, PositionInTriangulation, Triangulation};

use super::blend::Blended;
use super::{
    AddedPoint, FaceRegion, FaceTriangulation, FaceTriangulationError, FaceTriangulationSettings,
    FaceVertex, MAX_TRIANGLE_NORMAL_ANGLE_DEGREES, TriangulationSurface, distance_to_segment,
};
use crate::{Point2D, Point3D, Vector3D};

type Cdt = ConstrainedDelaunayTriangulation<Point2<f64>>;

impl FaceRegion {
    /// 範囲を、多角形の辺を必ず辺に持つ三角形に分け、許容弦誤差と刻みを守るまで内側に点を足す
    ///
    /// 多角形の辺どうしが交わらないことは、先に [`FaceRegion::crossing_edges`] で確かめておく（同じ座標と、丸め誤差に
    /// 強い判定を使うので、交わらないと確かめた範囲は、ここでも交わるとはしない）。`settings` の許容弦誤差と角度の
    /// 上限は、範囲を作ったときと同じ値を渡す（三角形分割の座標を、範囲を作ったときの格子の間隔で決めているため）。
    ///
    /// 頂点の数か繰り返しの回数の上限に届いたら、そこまでの三角形を返す（[`FaceTriangulation::stopped_by`] に
    /// 理由を入れる）。その三角形は、範囲の全体を覆うが、許容弦誤差と法線の角の上限を守っていない所がある。
    ///
    /// # Errors
    ///
    /// 設定が正しくない、多角形の辺どうしが交わる、曲面を評価できない、境界の点だけで頂点の数が上限を超える、
    /// 初めの格子の区間の数が有限の値にならないとき。
    pub fn triangulate(
        &self,
        surface: &impl TriangulationSurface,
        settings: &FaceTriangulationSettings,
    ) -> Result<FaceTriangulation, FaceTriangulationError> {
        settings.check()?;
        let base = surface;
        let blended = Blended::new(surface, self)?;
        let surface = &blended;
        let scale = self.scale;
        let steps = super::checked_steps(surface, settings)?;
        let local_steps = super::checked_local_steps(surface, settings)?;
        let mut mesh = Mesh {
            cdt: Cdt::new(),
            vertices: Vec::new(),
            added: Vec::with_capacity(self.added.len()),
            scale,
            max_points: settings.max_points,
            grid: steps.0.is_some() && steps.1.is_some(),
            edge_deviations: HashMap::new(),
            boundary_edge_deviations: HashMap::new(),
            accepted: HashSet::new(),
            boundary_deviation_accepted: HashSet::new(),
            unrefinable: HashSet::new(),
        };
        for &uv in &self.added {
            mesh.added.push(AddedPoint {
                uv,
                point: evaluate(surface, uv)?,
            });
        }
        let mut polygons = Vec::with_capacity(self.polygons.len());
        for polygon in &self.polygons {
            let mut handles = Vec::with_capacity(polygon.len());
            for point in polygon {
                let boundary = match point.vertex {
                    FaceVertex::Boundary(vertex) => self.boundary_points.get(&vertex).copied(),
                    FaceVertex::Added(_) => None,
                };
                let handle = mesh.insert(surface, point.uv, Some((point.vertex, boundary)))?;
                if mesh.vertices[handle.index()].vertex != point.vertex {
                    // 違う点が (u, v) の同じ位置にある
                    return Err(FaceTriangulationError::Crossing);
                }
                handles.push(handle);
            }
            polygons.push(handles);
        }
        for vertex in &mut mesh.vertices {
            if matches!(vertex.vertex, FaceVertex::Boundary(_)) {
                vertex.lift = deviation(base, vertex.uv, vertex.point)?.length();
            }
        }
        for handles in &polygons {
            for (index, &from) in handles.iter().enumerate() {
                let to = handles[(index + 1) % handles.len()];
                if from != to && mesh.cdt.try_add_constraint(from, to).is_empty() {
                    return Err(FaceTriangulationError::Crossing);
                }
            }
        }
        // 制約の辺は分けないので、その中点の離れを両端の点に残す（端の点に接する三角形も、その辺の離れの程度より
        // 小さくできないため）
        for handles in &polygons {
            for (index, &from) in handles.iter().enumerate() {
                let to = handles[(index + 1) % handles.len()];
                if from == to {
                    continue;
                }
                let (start, end) = (&mesh.vertices[from.index()], &mesh.vertices[to.index()]);
                let sag = deviation(
                    surface,
                    start.uv.midpoint(end.uv),
                    start.point.midpoint(end.point),
                )?
                .length();
                for handle in [from, to] {
                    let vertex = &mut mesh.vertices[handle.index()];
                    vertex.sag = vertex.sag.max(sag);
                }
            }
        }
        let (grid, coarse) = mesh.grid_points(steps, &local_steps)?;
        for uv in grid {
            mesh.insert(surface, uv, None)?;
        }
        // 粗くした格子は、頂点の数の上限まで点を置いているので、細分化には入らない
        let mut stopped_by = coarse.then_some(FaceTriangulationError::TooManyPoints);
        let mut pass = 0;
        while stopped_by.is_none() {
            let points = mesh.points_to_add(surface, settings.chord_tolerance)?;
            if points.is_empty() {
                break;
            }
            if pass == settings.max_passes {
                stopped_by = Some(FaceTriangulationError::NotConverged);
                break;
            }
            pass += 1;
            if !mesh.insert_until_limit(surface, points)? {
                stopped_by = Some(FaceTriangulationError::TooManyPoints);
            }
        }
        let mut boundary_deviation_accepted = false;
        let mut unrefinable = false;
        let triangles = inside_faces(&mesh.cdt)
            .into_iter()
            .map(|face| {
                let handles = mesh
                    .cdt
                    .face(face)
                    .vertices()
                    .map(|vertex| vertex.fix().index());
                let mut key = handles;
                key.sort_unstable();
                boundary_deviation_accepted |= mesh.boundary_deviation_accepted.contains(&key);
                unrefinable |= mesh.unrefinable.contains(&key);
                handles.map(|index| mesh.vertices[index].vertex)
            })
            .filter(|[a, b, c]| a != b && b != c && c != a)
            .collect();
        // 点を足しても変わらないので受け入れた三角形が残れば、許容弦誤差と法線の角の上限を守るまで足し終えていない
        if stopped_by.is_none() && unrefinable {
            stopped_by = Some(FaceTriangulationError::NotConverged);
        }
        Ok(FaceTriangulation {
            added: mesh.added,
            triangles,
            stopped_by,
            boundary_deviation_accepted,
        })
    }
}

/// 三角形分割の頂点
struct Vertex {
    vertex: FaceVertex,
    uv: Point2D<f64>,
    point: Point3D<f64>,
    /// 点の、(u, v) の曲面の点からの離れ（法線の向きの成分の長さ。曲面の上で評価した点は 0）
    offset: f64,
    /// 点と、(u, v) の曲面の点の距離（曲面に沿う向きのずれを含む。曲面の上で評価した点は 0）
    distance: f64,
    /// 点を端に持つ制約の辺の、中点の離れの最大（制約の辺の端でない点は 0）
    sag: f64,
    /// 境界の点の浮き（元の曲面の (u, v) の点からの離れ。法線の向きの成分。内側の点は 0）
    lift: f64,
}

struct Mesh {
    cdt: Cdt,
    /// spade の頂点の番号の順
    vertices: Vec<Vertex>,
    added: Vec<AddedPoint>,
    scale: (f64, f64),
    max_points: usize,
    /// u・v の両方に刻みのある曲面か（格子を置く曲面。[`BOUNDARY_EDGE_DEVIATION_SAMPLES`] で測るか）
    grid: bool,
    /// 辺の中点の離れ（両端の spade の頂点の番号の、小さいほうから）
    edge_deviations: HashMap<[usize; 2], Vector3D<f64>>,
    /// 境界の点を端に持つ辺の、中点のほかの点（[`BOUNDARY_EDGE_DEVIATION_SAMPLES`]）の離れの最大（`edge_deviations`
    /// と同じ番号の組から）
    boundary_edge_deviations: HashMap<[usize; 2], f64>,
    /// 許容弦誤差と刻みを守っていると確かめた三角形（spade の頂点の番号を小さい順に並べたもの）
    accepted: HashSet<[usize; 3]>,
    /// `accepted` のうち、許容弦誤差を超える離れを、境界の点か制約の辺の離れのために受け入れた三角形
    boundary_deviation_accepted: HashSet<[usize; 3]>,
    /// `accepted` のうち、許容弦誤差か法線の角の上限を超えるが、足す点が既にある点で、点を足しても変わらないので
    /// 受け入れた三角形
    unrefinable: HashSet<[usize; 3]>,
}

impl Mesh {
    /// (u, v) の点の、三角形分割の座標
    fn position(&self, uv: Point2D<f64>) -> Point2<f64> {
        Point2::new(
            super::triangulation_coordinate(uv.x(), self.scale.0),
            super::triangulation_coordinate(uv.y(), self.scale.1),
        )
    }

    /// (u, v) の点を足す（`vertex` が `None` なら、足した点として番号を付ける。`vertex` の 3 次元の点が `None` なら、
    /// 曲面の上で評価した点にする）。同じ位置に点があれば、その点
    ///
    /// 頂点の数が上限に届いていれば、新しい点は足さずにエラーを返す（三角形分割は、足す前のまま使える）。
    fn insert(
        &mut self,
        surface: &impl TriangulationSurface,
        uv: Point2D<f64>,
        vertex: Option<(FaceVertex, Option<Point3D<f64>>)>,
    ) -> Result<FixedVertexHandle, FaceTriangulationError> {
        let position = self.position(uv);
        if self.vertices.len() >= self.max_points {
            return match self.cdt.locate(position) {
                PositionInTriangulation::OnVertex(handle) => Ok(handle),
                _ => Err(FaceTriangulationError::TooManyPoints),
            };
        }
        let handle = self
            .cdt
            .insert(position)
            .map_err(|_| FaceTriangulationError::InvalidLoops)?;
        if handle.index() < self.vertices.len() {
            return Ok(handle);
        }
        let on_surface = evaluate(surface, uv)?;
        let (vertex, point, offset) = match vertex {
            Some((vertex, Some(point))) => (vertex, point, deviation(surface, uv, point)?.length()),
            Some((vertex, None)) => (vertex, on_surface, 0.0),
            None => {
                self.added.push(AddedPoint {
                    uv,
                    point: on_surface,
                });
                (FaceVertex::Added(self.added.len() - 1), on_surface, 0.0)
            }
        };
        self.vertices.push(Vertex {
            vertex,
            uv,
            point,
            offset,
            distance: point.distance_to(on_surface),
            sag: 0.0,
            lift: 0.0,
        });
        Ok(handle)
    }

    /// 内側の点 `points` を順に足す。頂点の数が上限に届いたら、そこで足すのをやめて `false` を返す
    fn insert_until_limit(
        &mut self,
        surface: &impl TriangulationSurface,
        points: Vec<Point2D<f64>>,
    ) -> Result<bool, FaceTriangulationError> {
        for uv in points {
            match self.insert(surface, uv, None) {
                Ok(_) => {}
                Err(FaceTriangulationError::TooManyPoints) => return Ok(false),
                Err(error) => return Err(error),
            }
        }
        Ok(true)
    }

    /// u・v の両方に刻みのある曲面で、範囲の内側に刻みの格子で置く点の (u, v) と、格子を粗くしたか。境界の点と
    /// 制約の辺から、格子の間隔の半分より近い点は置かない（細い三角形を避けるため）
    ///
    /// 格子は、場所ごとの間隔 `local_steps`（u・v の向き。空の向きは `steps`。[`GridSpacing`]）を、その向きの
    /// `steps` の [`MAX_GRID_CELL_ASPECT_RATIO`] 倍までに抑えた間隔にする（面の一部だけが急に曲がる面で、平らな所まで
    /// 細かくしない）。抑えるのは、三角形分割の座標（`steps` の間隔で割った (u, v)）の上で、格子のマスを細長くしない
    /// ため（細長いマスでは、足した点から格子の行を飛ばす辺ができ、細分化が 1 行ずつ進んで繰り返しの上限に届く）。
    /// その点の数が、頂点の数の上限までの残りを超えるときは、抑えない場所ごとの間隔の格子にする。それも超えるときは、
    /// u・v の区間の数を減らし（[`coarse_grid_counts`]）、残りに収まる粗い格子を、範囲の全体に置く（刻みの格子を
    /// 途中まで置くと、範囲の一部にだけ点が並ぶため）。
    fn grid_points(
        &self,
        steps: (Option<f64>, Option<f64>),
        local_steps: &super::LocalSteps,
    ) -> Result<(Vec<Point2D<f64>>, bool), FaceTriangulationError> {
        let (Some(step_u), Some(step_v)) = steps else {
            return Ok((Vec::new(), false));
        };
        let (low, high) = self.vertices.iter().fold(
            (
                (f64::INFINITY, f64::INFINITY),
                (f64::NEG_INFINITY, f64::NEG_INFINITY),
            ),
            |(low, high), vertex| {
                (
                    (low.0.min(vertex.uv.x()), low.1.min(vertex.uv.y())),
                    (high.0.max(vertex.uv.x()), high.1.max(vertex.uv.y())),
                )
            },
        );
        let room = self.max_points.saturating_sub(self.vertices.len());
        let mut counts = (0.0, 0.0);
        let bounded = |pieces: &[(f64, f64)], step: f64| -> Vec<(f64, f64)> {
            pieces
                .iter()
                .map(|&(value, local)| (value, local.min(step * MAX_GRID_CELL_ASPECT_RATIO)))
                .collect()
        };
        let bounded = (
            bounded(&local_steps.0, step_u),
            bounded(&local_steps.1, step_v),
        );
        let mut spacings = None;
        for (index, local) in [&bounded, local_steps].into_iter().enumerate() {
            // 抑えても変わらない間隔は、2 度試さない
            if index > 0 && *local == bounded {
                break;
            }
            let spacing_u = GridSpacing::new(low.0, high.0, step_u, &local.0);
            let spacing_v = GridSpacing::new(low.1, high.1, step_v, &local.1);
            counts = (spacing_u.count().ceil(), spacing_v.count().ceil());
            if !(counts.0.is_finite() && counts.1.is_finite()) {
                return Err(FaceTriangulationError::TooManyPoints);
            }
            // 内側の格子の点の数（区間の数から 1 を引いた数の積）が上限を超える格子は、点を並べない。超えない
            // 格子は、境界の近くと範囲の外の点を除いた実際の点の数で、残りに収まるかを見る
            let candidates = (counts.0 - 1.0).max(0.0) * (counts.1 - 1.0).max(0.0);
            if candidates <= self.max_points as f64 {
                let points = self.grid_points_at(
                    (&spacing_u, counts.0 as usize),
                    (&spacing_v, counts.1 as usize),
                );
                if points.len() <= room {
                    return Ok((points, false));
                }
            }
            spacings = Some((spacing_u, spacing_v));
        }
        let (spacing_u, spacing_v) = spacings.expect("the grid spacing was tried");
        let (count_u, count_v) = coarse_grid_counts(counts, room as f64);
        Ok((
            self.grid_points_at((&spacing_u, count_u), (&spacing_v, count_v)),
            true,
        ))
    }

    /// u・v の向きの間隔の区間を、それぞれ数 `count_u`・`count_v` に分けた格子（[`GridSpacing::lines`]）の、範囲の
    /// 内側の点
    fn grid_points_at(
        &self,
        (spacing_u, count_u): (&GridSpacing, usize),
        (spacing_v, count_v): (&GridSpacing, usize),
    ) -> Vec<Point2D<f64>> {
        // 区間が 1 つ以下の向きには内側の線がなく、内側の点もない（もう一方の向きの線を作らない）
        if count_u < 2 || count_v < 2 {
            return Vec::new();
        }
        let inside: HashSet<FixedFaceHandle<InnerTag>> =
            inside_faces(&self.cdt).into_iter().collect();
        let (lines_u, lines_v) = (spacing_u.lines(count_u), spacing_v.lines(count_v));
        // 線のまわりの格子の間隔（三角形分割の座標）。両隣の線との間の小さいほうと、その場所の間隔の大きいほう
        // （粗くした格子では、間隔より広い）
        let widths = |spacing: &GridSpacing, lines: &[f64], scale: f64| -> Vec<f64> {
            (0..lines.len())
                .map(|index| {
                    let gap = match (index.checked_sub(1), lines.get(index + 1)) {
                        (Some(before), Some(after)) => {
                            (lines[index] - lines[before]).min(after - lines[index])
                        }
                        _ => 0.0,
                    };
                    gap.max(spacing.step_at(lines[index])) * scale
                })
                .collect()
        };
        let (widths_u, widths_v) = (
            widths(spacing_u, &lines_u, self.scale.0),
            widths(spacing_v, &lines_v, self.scale.1),
        );
        let mut points = Vec::new();
        for i in 1..lines_u.len().saturating_sub(1) {
            for j in 1..lines_v.len().saturating_sub(1) {
                let uv = Point2D::new(lines_u[i], lines_v[j]);
                let clearance = 0.5 * widths_u[i].min(widths_v[j]);
                let position = self.position(uv);
                // 点が三角形の辺の上にあれば（格子の点は、境界の点と同じ u・v の線に並ぶので、境界の点を結ぶ辺の上に
                // よく載る）、その辺の両側の三角形のうち、範囲の内側のほうで見る。制約の辺の上の点は置かない
                let face = match self.cdt.locate(position) {
                    PositionInTriangulation::OnFace(face) => Some(face),
                    PositionInTriangulation::OnEdge(edge) => {
                        let edge = self.cdt.directed_edge(edge);
                        if edge.as_undirected().is_constraint_edge() {
                            None
                        } else {
                            [edge.face(), edge.rev().face()]
                                .into_iter()
                                .filter_map(|face| face.as_inner())
                                .map(|face| face.fix())
                                .find(|face| inside.contains(face))
                        }
                    }
                    _ => None,
                };
                let Some(face) = face.filter(|face| inside.contains(face)) else {
                    continue;
                };
                // 点を含む三角形と、その隣の三角形の頂点・制約の辺との距離を見る（境界の辺の上の細い三角形の隣に
                // 入った点も、境界の辺から離す）
                let face = self.cdt.face(face);
                let mut faces = vec![face];
                faces.extend(
                    face.adjacent_edges()
                        .iter()
                        .filter_map(|edge| edge.rev().face().as_inner()),
                );
                let near = faces.iter().any(|face| {
                    face.vertices().iter().any(|vertex| {
                        vertex.position().distance_2(position) < clearance * clearance
                    }) || face.adjacent_edges().iter().any(|edge| {
                        edge.as_undirected().is_constraint_edge()
                            && edge.as_undirected().distance_2(position) < clearance * clearance
                    })
                });
                if !near {
                    points.push(uv);
                }
            }
        }
        points
    }

    /// 許容弦誤差か法線のなす角の上限を超える三角形に足す点の (u, v)（境界の点を角に持つ三角形は、角の境界の点の
    /// 離れの最大に許容弦誤差を足した値まで離れを許す。幅が許される離れより小さい三角形は、法線の角では見ない）
    ///
    /// 三角形ごとに、離れの最も大きい辺の中点か重心を足す。離れが許される値を超える三角形には、離れが許される値を
    /// 超えるほかの辺（境界の点を端に持つ辺を除く）の中点も足す。
    ///
    /// 離れは、境界の浮きを広げた形 `surface` から測る。許容弦誤差を超える離れを受け入れた三角形かどうかは、元の
    /// 曲面から測る（[`Mesh::deviation_from_base`]）。
    fn points_to_add<S: TriangulationSurface>(
        &mut self,
        surface: &Blended<'_, S>,
        chord_tolerance: f64,
    ) -> Result<Vec<Point2D<f64>>, FaceTriangulationError> {
        let min_cosine = MAX_TRIANGLE_NORMAL_ANGLE_DEGREES.to_radians().cos();
        let max_sine = MAX_TRIANGLE_NORMAL_ANGLE_DEGREES.to_radians().sin();
        let mut points = Vec::new();
        let mut seen = HashSet::new();
        for face in inside_faces(&self.cdt) {
            let face = self.cdt.face(face);
            let handles = face.vertices().map(|vertex| vertex.fix().index());
            let mut key = handles;
            key.sort_unstable();
            if self.accepted.contains(&key) {
                continue;
            }
            let constraints = face.adjacent_edges().map(|edge| {
                let [from, to] = edge.vertices().map(|vertex| vertex.fix().index());
                (
                    [from.min(to), from.max(to)],
                    edge.as_undirected().is_constraint_edge(),
                )
            });
            let corners = handles.map(|index| &self.vertices[index]);
            if collapsed(corners.map(|corner| corner.vertex)) {
                // 極でつぶれる三角形は結果から除く。3 次元では線分で、それが (u, v) で覆う範囲は、隣の三角形が
                // 3 次元で覆うので、離れも法線も見ない
                self.accepted.insert(key);
                continue;
            }
            let centroid = Point2D::new(
                corners.iter().map(|corner| corner.uv.x()).sum::<f64>() / 3.0,
                corners.iter().map(|corner| corner.uv.y()).sum::<f64>() / 3.0,
            );
            let linear = Point3D::new(
                corners.iter().map(|corner| corner.point.x()).sum::<f64>() / 3.0,
                corners.iter().map(|corner| corner.point.y()).sum::<f64>() / 3.0,
                corners.iter().map(|corner| corner.point.z()).sum::<f64>() / 3.0,
            );
            let centroid_vector = deviation(surface, centroid, linear)?;
            let centroid_deviation = centroid_vector.length();
            // 境界の点は動かせないので、角の境界の点の離れに許容弦誤差を足した値より厳しくは求めない。制約の辺も
            // 分けられないので、三角形の辺か角に接する制約の辺の中点の離れより厳しくは求めない。どちらも、その点・
            // 辺に接する三角形の、ほかの辺と内側の離れは、どこに点を足してもその程度より小さくできないため
            let (offset, distance, sag) = corners.iter().fold(
                (0.0_f64, 0.0_f64, 0.0_f64),
                |(offset, distance, sag), corner| {
                    (
                        offset.max(corner.offset),
                        distance.max(corner.distance),
                        sag.max(corner.sag),
                    )
                },
            );
            let mut allowed = (chord_tolerance + offset).max(sag);
            // 辺の中点の離れ（角の番号の組 (0, 1)・(1, 2)・(2, 0) の順）と、制約でない辺のうち離れの最も大きい辺の中点
            let mut deviations = [Vector3D::new(0.0, 0.0, 0.0); 3];
            let mut constrained = [false; 3];
            let mut worst_edge: Option<(f64, Point2D<f64>)> = None;
            let mut boundary_edge_deviation: f64 = 0.0;
            for corner in 0..3 {
                let (from, to) = (handles[corner], handles[(corner + 1) % 3]);
                let (start, end) = (&self.vertices[from], &self.vertices[to]);
                let middle = start.uv.midpoint(end.uv);
                let edge = [from.min(to), from.max(to)];
                let deviation = match self.edge_deviations.get(&edge) {
                    Some(&deviation) => deviation,
                    None => {
                        let deviation =
                            deviation(surface, middle, start.point.midpoint(end.point))?;
                        self.edge_deviations.insert(edge, deviation);
                        deviation
                    }
                };
                let constraint = constraints
                    .iter()
                    .any(|&(key, constraint)| key == edge && constraint);
                let length = deviation.length();
                deviations[corner] = deviation;
                constrained[corner] = constraint;
                // 境界の点を端に持つ辺は、中点のほかの点でも測る（[`BOUNDARY_EDGE_DEVIATION_SAMPLES`]）
                if self.grid
                    && !constraint
                    && [start, end]
                        .iter()
                        .any(|vertex| matches!(vertex.vertex, FaceVertex::Boundary(_)))
                {
                    let sampled = match self.boundary_edge_deviations.get(&edge) {
                        Some(&sampled) => sampled,
                        None => {
                            let mut sampled: f64 = 0.0;
                            for ratio in BOUNDARY_EDGE_DEVIATION_SAMPLES {
                                let uv = Point2D::new(
                                    start.uv.x() + (end.uv.x() - start.uv.x()) * ratio,
                                    start.uv.y() + (end.uv.y() - start.uv.y()) * ratio,
                                );
                                let linear = Point3D::new(
                                    start.point.x() + (end.point.x() - start.point.x()) * ratio,
                                    start.point.y() + (end.point.y() - start.point.y()) * ratio,
                                    start.point.z() + (end.point.z() - start.point.z()) * ratio,
                                );
                                sampled =
                                    sampled.max(self::deviation(surface, uv, linear)?.length());
                            }
                            self.boundary_edge_deviations.insert(edge, sampled);
                            sampled
                        }
                    };
                    boundary_edge_deviation = boundary_edge_deviation.max(sampled);
                }
                if constraint {
                    allowed = allowed.max(length);
                    continue;
                }
                if worst_edge.is_none_or(|(worst, _)| length > worst) {
                    worst_edge = Some((length, middle));
                }
            }
            let corner_points = corners.map(|corner| corner.point);
            // 幅が、許される離れか、角の境界の点の (u, v) の曲面の点からの距離（曲面に沿う向きのずれを含む）に許容
            // 弦誤差を足した値より小さい三角形は、法線の角では分けない（境界の点のずれで傾き、点を足しても直らない
            // ため。離れの判定は、そのまま当てる）
            let tilted = !narrower_than(corner_points, allowed.max(chord_tolerance + distance))
                && tilted(surface, centroid, corner_points, min_cosine)
                && !forced_by_constraint(surface, corners, constrained, max_sine);
            let largest = centroid_deviation
                .max(quadratic_maximum(&deviations))
                .max(boundary_edge_deviation);
            let deviated = largest > allowed;
            if !tilted && !deviated {
                // 元の曲面から許容弦誤差を超えて離れる三角形を、境界の浮きか制約の辺の離れのために受け入れた
                if self.deviation_from_base(surface, handles, centroid_vector, &deviations)
                    > chord_tolerance
                {
                    self.boundary_deviation_accepted.insert(key);
                }
                self.accepted.insert(key);
                continue;
            }
            let mut uv = match worst_edge {
                Some((length, middle)) if deviated && length > centroid_deviation => middle,
                _ => centroid,
            };
            // 足す点が、近くの境界の辺の帯に入るなら、重心にする。重心も帯に入り、三角形の離れが帯の幅以下なら、点を
            // 足さずに受け入れる（帯の中の点は、境界の辺と同じ程度にしか離れを小さくできず、境界の辺に沿う平たい三角形を
            // 作り続けるため）
            if self
                .boundary_band(surface, uv, handles, chord_tolerance)?
                .is_some()
            {
                uv = centroid;
                if self
                    .boundary_band(surface, uv, handles, chord_tolerance)?
                    .is_some_and(|band| largest <= band)
                {
                    if self.deviation_from_base(surface, handles, centroid_vector, &deviations)
                        > chord_tolerance
                    {
                        self.boundary_deviation_accepted.insert(key);
                    }
                    self.accepted.insert(key);
                    continue;
                }
            }
            // 足す点が既にある点なら、点を足しても三角形分割は変わらないので、点を足さずに受け入れ、足し終えていない
            // 三角形とする（境界の辺のそばで、(u, v) で点がほぼ一直線に並び、面積のほとんどない三角形。辺の中点も
            // 重心も、その直線の上の既にある点になる）
            if matches!(
                self.cdt.locate(self.position(uv)),
                PositionInTriangulation::OnVertex(_)
            ) {
                self.unrefinable.insert(key);
                self.accepted.insert(key);
                continue;
            }
            if seen.insert((uv.x().to_bits(), uv.y().to_bits())) {
                points.push(uv);
            }
            if deviated {
                // 離れの許される値を超える、ほかの辺の中点も足す（境界の辺の帯に入る点と、既にある点は除く）。足す点が
                // 三角形ごとに 1 つでは、格子の間隔より細い帯で曲がる所で、前の回に足した点の隣の辺を次の回に分ける
                // 形が続き、1 回に帯の中を少しずつしか進まず、繰り返しの上限に届くため。境界の点を端に持つ辺は除く
                // （分け続けると、足した点が分けられない境界の辺に寄り、境界の辺に沿う細長い三角形ができて、重心と
                // 辺の中点で測った離れより、三角形の中の離れが大きくなるため）
                for corner in 0..3 {
                    let ends = [handles[corner], handles[(corner + 1) % 3]];
                    if constrained[corner]
                        || deviations[corner].length() <= allowed
                        || ends.iter().any(|&end| {
                            matches!(self.vertices[end].vertex, FaceVertex::Boundary(_))
                        })
                    {
                        continue;
                    }
                    let middle = self.vertices[handles[corner]]
                        .uv
                        .midpoint(self.vertices[handles[(corner + 1) % 3]].uv);
                    if self
                        .boundary_band(surface, middle, handles, chord_tolerance)?
                        .is_some()
                        || matches!(
                            self.cdt.locate(self.position(middle)),
                            PositionInTriangulation::OnVertex(_)
                        )
                    {
                        continue;
                    }
                    if seen.insert((middle.x().to_bits(), middle.y().to_bits())) {
                        points.push(middle);
                    }
                }
            }
        }
        Ok(points)
    }

    /// 角が `handles`（spade の頂点の番号）の三角形の、元の曲面からの離れ（重心と辺の中点で測った離れと、それを
    /// 2 次式で補った三角形の中の最大と、角の境界の点の浮きの最大）
    ///
    /// 広げた形 `surface` から測った、重心の離れ `centroid` と辺の中点の離れ `deviations`（角の番号の組 (0, 1)・
    /// (1, 2)・(2, 0) の順）から、その点で広げた浮きの、その点の法線の向きの成分を引いて求める（[`lowered`]）。
    fn deviation_from_base<S: TriangulationSurface>(
        &self,
        surface: &Blended<'_, S>,
        handles: [usize; 3],
        centroid: Vector3D<f64>,
        deviations: &[Vector3D<f64>; 3],
    ) -> f64 {
        let corners = handles.map(|index| &self.vertices[index]);
        let lift = corners
            .iter()
            .fold(0.0_f64, |lift, corner| lift.max(corner.lift));
        if !surface.lifted() {
            return centroid
                .length()
                .max(quadratic_maximum(deviations))
                .max(lift);
        }
        let centroid_uv = Point2D::new(
            corners.iter().map(|corner| corner.uv.x()).sum::<f64>() / 3.0,
            corners.iter().map(|corner| corner.uv.y()).sum::<f64>() / 3.0,
        );
        let mut from_base = [Vector3D::new(0.0, 0.0, 0.0); 3];
        for corner in 0..3 {
            let middle = corners[corner].uv.midpoint(corners[(corner + 1) % 3].uv);
            from_base[corner] = lowered(surface, middle, deviations[corner]);
        }
        lowered(surface, centroid_uv, centroid)
            .length()
            .max(quadratic_maximum(&from_base))
            .max(lift)
    }

    /// (u, v) の点 `uv` の曲面の点が入る、近くの境界の辺（制約の辺）の帯の幅の最大（どの帯にも入らなければ `None`）
    ///
    /// 帯は、境界の辺の両端の 3 次元の点を結ぶ線分から、許容弦誤差に、辺の両端の制約の辺の中点の離れの最大と、
    /// 両端の境界の点の離れの最大を足した距離（帯の幅）まで。近くの境界の辺は、`uv` を含む三角形（辺・頂点の上なら、
    /// その辺・頂点）の頂点と、点を足す三角形の角 `corners`（spade の頂点の番号）に接する制約の辺。
    fn boundary_band(
        &self,
        surface: &impl TriangulationSurface,
        uv: Point2D<f64>,
        corners: [usize; 3],
        chord_tolerance: f64,
    ) -> Result<Option<f64>, FaceTriangulationError> {
        let mut handles: Vec<FixedVertexHandle> = match self.cdt.locate(self.position(uv)) {
            PositionInTriangulation::OnFace(face) => self
                .cdt
                .face(face)
                .vertices()
                .iter()
                .map(|vertex| vertex.fix())
                .collect(),
            PositionInTriangulation::OnEdge(edge) => self
                .cdt
                .directed_edge(edge)
                .vertices()
                .iter()
                .map(|vertex| vertex.fix())
                .collect(),
            PositionInTriangulation::OnVertex(vertex) => vec![vertex],
            _ => Vec::new(),
        };
        handles.extend(corners.map(FixedVertexHandle::from_index));
        let point = evaluate(surface, uv)?;
        let mut widest = None;
        for handle in handles {
            for edge in self.cdt.vertex(handle).out_edges() {
                if !edge.is_constraint_edge() {
                    continue;
                }
                let [from, to] = edge
                    .vertices()
                    .map(|vertex| &self.vertices[vertex.fix().index()]);
                let band = chord_tolerance + from.sag.max(to.sag) + from.lift.max(to.lift);
                if distance_to_segment(point, from.point, to.point) <= band {
                    widest = Some(widest.map_or(band, |widest: f64| widest.max(band)));
                }
            }
        }
        Ok(widest)
    }
}

/// 格子の u・v の区間の数 `counts`（1 以上）を、区間の数の積が `room` 以下になるように減らした数
///
/// 同じ比で減らす。ただし、内側に点のある向き（区間が 2 つ以上）は、2 つより少なくしない（内側の点の列をなくさない
/// ため）。それで積が `room` を超えれば、区間の多いほうの向きを、収まるまで減らす。
/// 格子の 1 つの向きの、場所ごとの間隔（区間 `low`〜`high` を、間隔の決まった小区間に分けたもの）
struct GridSpacing {
    low: f64,
    high: f64,
    /// 小区間（始め・終わり・間隔）。値の小さい順
    pieces: Vec<(f64, f64, f64)>,
}

impl GridSpacing {
    /// 区間 `low`〜`high` の間隔（場所ごとの間隔 `local`（(値, その値からの間隔) を値の順に）。空なら、全体で `step`）
    fn new(low: f64, high: f64, step: f64, local: &[(f64, f64)]) -> Self {
        let pieces = if local.is_empty() {
            vec![(low, high, step)]
        } else {
            (0..local.len())
                .filter_map(|index| {
                    let start = if index == 0 {
                        low
                    } else {
                        local[index].0.max(low)
                    };
                    let end = local.get(index + 1).map_or(high, |next| next.0.min(high));
                    (end > start).then_some((start, end, local[index].1))
                })
                .collect()
        };
        Self { low, high, pieces }
    }

    /// 値 `value` の場所の間隔（区間の外は、近い端の間隔）
    fn step_at(&self, value: f64) -> f64 {
        self.pieces
            .iter()
            .find(|(_, end, _)| value < *end)
            .or(self.pieces.last())
            .map_or(f64::INFINITY, |(_, _, step)| *step)
    }

    /// 区間を間隔で割った長さの和（区間の数の目安）
    fn count(&self) -> f64 {
        self.pieces
            .iter()
            .map(|(start, end, step)| (end - start) / step)
            .sum()
    }

    /// 間隔で割った長さが等しくなるように、区間を `count` に分けた線の位置（両端を含む）
    fn lines(&self, count: usize) -> Vec<f64> {
        let count = count.max(1);
        if let [(low, high, _)] = self.pieces[..] {
            // 間隔が 1 つなら、等しい間隔
            return (0..=count)
                .map(|index| match index {
                    0 => self.low,
                    _ if index == count => self.high,
                    _ => low + (high - low) * index as f64 / count as f64,
                })
                .collect();
        }
        let total = self.count();
        let mut lines = Vec::with_capacity(count + 1);
        lines.push(self.low);
        let mut pieces = self.pieces.iter();
        let mut piece = pieces.next();
        let mut before = 0.0;
        for index in 1..count {
            let target = total * index as f64 / count as f64;
            while let Some(&(start, end, step)) = piece {
                let length = (end - start) / step;
                if before + length >= target {
                    lines.push(start + (target - before) * step);
                    break;
                }
                before += length;
                piece = pieces.next();
            }
        }
        lines.push(self.high);
        lines
    }
}

pub(super) fn coarse_grid_counts(counts: (f64, f64), room: f64) -> (usize, usize) {
    let ratio = (room / (counts.0 * counts.1)).sqrt();
    let reduced = |count: f64| (count * ratio).floor().clamp(count.min(2.0), count);
    let (mut u, mut v) = (reduced(counts.0), reduced(counts.1));
    if u * v > room {
        if u >= v {
            u = (room / v).floor().max(1.0);
        } else {
            v = (room / u).floor().max(1.0);
        }
    }
    (u as usize, v as usize)
}

/// 2 つの頂点が同じ点の三角形（極でつぶれる三角形。結果から除く）か
fn collapsed([a, b, c]: [FaceVertex; 3]) -> bool {
    a == b || b == c || c == a
}

/// 三角形 `points` の幅（最も長い辺に、向かいの頂点から下ろした高さ）が `width` より小さいか
///
/// 幅で見るのは、曲面の上の 1 本の曲線にほぼ並ぶ 3 点の三角形（(u, v) でつぶれかけた三角形）が、重心に点を足しても同じ
/// 曲線の上にほぼ並ぶ三角形を作り続け、辺は長いまま、幅だけが曲線の曲がりの分（弦の離れ）にとどまるため。幅が小さく
/// ても、長い辺が曲面から大きく離れる三角形はあるので、離れの判定は残す（下限までを許す）
fn narrower_than([a, b, c]: [Point3D<f64>; 3], width: f64) -> bool {
    let longest = [a.distance_to(b), b.distance_to(c), c.distance_to(a)]
        .into_iter()
        .fold(0.0_f64, f64::max);
    let doubled_area = Vector3D::from_points(a, b)
        .cross(Vector3D::from_points(a, c))
        .length();
    doubled_area < width * longest
}

/// 格子の場所ごとの間隔の、面の全体の刻みに対する比の上限（三角形分割の座標の上の、格子のマスの縦と横の比の上限）
///
/// 公開されている STEP の工程の精度（許容弦誤差 0.001）で、3 倍では細分化が繰り返しの上限に届く面が残り、2 倍では
/// 残らなかった。
const MAX_GRID_CELL_ASPECT_RATIO: f64 = 2.0;

/// 境界の点を端に持つ、制約でない辺の離れを、中点のほかに測る位置（辺の上の割合）
///
/// 境界の辺は分けないので、点の少ない長い境界の辺には、頂点を 1 つだけ内側に置いた細い三角形ができる。その横の辺に
/// 沿う離れは辺の長さの 3 次の形になり、最大は辺の端から 1/3 ほどの所で、中点の離れの 1.2 倍ほどになる（中点の離れ
/// から 2 次の形で見積もる三角形の離れでは、許容弦誤差を超える所を見落とす）。測るのは、u・v の両方に刻みのある
/// 曲面だけとする。一方の向きにまっすぐな曲面（円柱・円錐）では、辺に沿う離れは辺の上の位置にほぼ対称で、中点の
/// 離れが最大に近い。そうした曲面でも測ると、半径の大きい円柱の面で、境界の点を端に持つ細長い三角形が重心に点を
/// 足しても同じ形で残り、繰り返しの上限に届いた。
const BOUNDARY_EDGE_DEVIATION_SAMPLES: [f64; 2] = [1.0 / 3.0, 2.0 / 3.0];

/// 制約の辺の (u, v) の線分を曲面に写した線が、3 次元の弦から離れる距離を測る位置（線分の上の割合）
const CONSTRAINT_OFFSET_SAMPLES: [f64; 3] = [0.25, 0.5, 0.75];

/// 三角形 `corners`（3 次元でつぶれていない）の傾きが、制約の辺の離れだけで法線のなす角の上限を超えうるか（辺
/// (0, 1)・(1, 2)・(2, 0) が制約の辺か `constrained`。`max_sine` は角の上限の正弦）
///
/// 制約の辺は分けられず、その (u, v) の線分を曲面に写した線は、3 次元の弦から `d` 離れたままになる。離れる向きは、
/// 曲面の法線の向きのほかに、曲面に沿う向きもある（3 次元でまっすぐな稜線が (u, v) で曲がる曲面では、(u, v) の線分
/// を写した線が、弦の横にふくらむ）。向かいの頂点（曲面の上）が弦から `h` の所にあって `h sin(上限) ≤ d` なら、
/// 三角形の傾き（法線の向きの離れでは `atan(d / s)`。`s` は辺から曲面に沿った距離で、`h = √(s² + d²)`）や裏返り
/// （横のふくらみの内側に頂点がある）は辺の離れが決めるもので、三角形の中に点を足しても直らない（足した点は辺の
/// そばに入り、辺により近い三角形を作る）。`d` は、線分の上の何点かで測った最大とする。頂点が辺の端の近くにある
/// 細い三角形も含むが、その三角形も辺に接していて、離れ（許容弦誤差）の判定はそのまま受ける。
fn forced_by_constraint(
    surface: &impl TriangulationSurface,
    corners: [&Vertex; 3],
    constrained: [bool; 3],
    max_sine: f64,
) -> bool {
    (0..3).any(|edge| {
        if !constrained[edge] {
            return false;
        }
        let (start, end, opposite) = (
            corners[edge],
            corners[(edge + 1) % 3],
            corners[(edge + 2) % 3],
        );
        let along = Vector3D::from_points(start.point, end.point);
        let length = along.length();
        if !(length.is_finite() && length > 0.0) {
            return false;
        }
        let distance = |point: Point3D<f64>| {
            along
                .cross(Vector3D::from_points(start.point, point))
                .length()
                / length
        };
        let offset = CONSTRAINT_OFFSET_SAMPLES
            .iter()
            .filter_map(|&ratio| {
                let uv = Point2D::new(
                    start.uv.x() + (end.uv.x() - start.uv.x()) * ratio,
                    start.uv.y() + (end.uv.y() - start.uv.y()) * ratio,
                );
                evaluate(surface, uv).ok().map(distance)
            })
            .fold(0.0, f64::max);
        distance(opposite.point) * max_sine <= offset
    })
}

/// 三角形 `points` の法線と、(u, v) の重心 `centroid` での曲面の法線のなす角の余弦が `min_cosine` より小さいか
/// （三角形がつぶれて法線が決まらないときも含む）。曲面の法線が決まらなければ、見ない
fn tilted(
    surface: &impl TriangulationSurface,
    centroid: Point2D<f64>,
    [a, b, c]: [Point3D<f64>; 3],
    min_cosine: f64,
) -> bool {
    let Some(normal) = surface
        .normal_at(centroid.x(), centroid.y())
        .filter(|normal| normal.length().is_finite() && normal.length() > 0.0)
    else {
        return false;
    };
    let face = Vector3D::from_points(a, b).cross(Vector3D::from_points(a, c));
    let length = face.length();
    length == 0.0 || face.dot(normal) < min_cosine * length * normal.length()
}

/// 角で 0、辺の中点で離れ `deviations`（辺 (0, 1)・(1, 2)・(2, 0)）になる 2 次式の、三角形の中の最大（6 等分の
/// 格子の点で測る）。曲面と三角形の離れを、辺の中点のほかでも見積もる
fn quadratic_maximum(deviations: &[Vector3D<f64>; 3]) -> f64 {
    let mut maximum: f64 = 0.0;
    for i in 0..=6 {
        for j in 0..=6 - i {
            let weights = [i as f64 / 6.0, j as f64 / 6.0, (6 - i - j) as f64 / 6.0];
            let value = (0..3).fold(Vector3D::new(0.0, 0.0, 0.0), |sum, edge| {
                sum + deviations[edge] * (4.0 * weights[edge] * weights[(edge + 1) % 3])
            });
            maximum = maximum.max(value.length());
        }
    }
    maximum
}

/// 広げた形から測った (u, v) の点 `uv` の離れ `deviation`（法線の向きの成分）から、その点で広げた浮きの、その点の
/// 法線の向きの成分を引いた離れ（元の曲面から測った離れ）
///
/// 離れが 0 でなければ、その向きを法線の向きとする（曲面を評価し直さない）。0 なら、曲面の法線を求める。法線が
/// 定まらなければ、浮きをそのまま引く。
fn lowered<S: TriangulationSurface>(
    surface: &Blended<'_, S>,
    uv: Point2D<f64>,
    deviation: Vector3D<f64>,
) -> Vector3D<f64> {
    let lift = surface.lift(uv.x(), uv.y());
    let length = deviation.length();
    let normal = if length > 0.0 {
        Some(deviation * (1.0 / length))
    } else {
        surface
            .normal_at(uv.x(), uv.y())
            .map(|normal| (normal, normal.length()))
            .filter(|(_, length)| length.is_finite() && *length > 0.0)
            .map(|(normal, length)| normal * (1.0 / length))
    };
    match normal {
        Some(unit) => deviation - unit * lift.dot(unit),
        None => deviation - lift,
    }
}

/// 三角形の点 `linear` と、同じ (u, v) の曲面の点の離れ（曲面の法線の向きの成分。法線が定まらなければ、点どうしの
/// 差）
///
/// 曲面の上の向きのずれは、(u, v) の付け方のゆがみ（極の近くなど）で、三角形が曲面から離れていなくても大きくなるので
/// 測らない。
pub(super) fn deviation(
    surface: &impl TriangulationSurface,
    uv: Point2D<f64>,
    linear: Point3D<f64>,
) -> Result<Vector3D<f64>, FaceTriangulationError> {
    let difference = Vector3D::from_points(linear, evaluate(surface, uv)?);
    let normal = surface
        .normal_at(uv.x(), uv.y())
        .map(|normal| (normal, normal.length()))
        .filter(|(_, length)| length.is_finite() && *length > 0.0);
    Ok(match normal {
        Some((normal, length)) => {
            let unit = normal * (1.0 / length);
            unit * difference.dot(unit)
        }
        None => difference,
    })
}

/// 曲面の点（有限の値でなければ評価できないとする）
fn evaluate(
    surface: &impl TriangulationSurface,
    uv: Point2D<f64>,
) -> Result<Point3D<f64>, FaceTriangulationError> {
    surface
        .point_at(uv.x(), uv.y())
        .filter(|point| point.x().is_finite() && point.y().is_finite() && point.z().is_finite())
        .ok_or(FaceTriangulationError::Evaluation)
}

/// 範囲の内側の三角形（外から制約の辺を越えるたびに、内と外が入れ替わる）
fn inside_faces(cdt: &Cdt) -> Vec<FixedFaceHandle<InnerTag>> {
    let mut inside: Vec<Option<bool>> = vec![None; cdt.num_all_faces()];
    let mut stack = Vec::new();
    for edge in cdt.convex_hull() {
        let face = if edge.face().is_outer() {
            edge.rev().face()
        } else {
            edge.face()
        };
        if let Some(face) = face.as_inner() {
            stack.push((face.fix(), edge.as_undirected().is_constraint_edge()));
        }
    }
    while let Some((face, value)) = stack.pop() {
        if inside[face.index()].is_some() {
            continue;
        }
        inside[face.index()] = Some(value);
        for edge in cdt.face(face).adjacent_edges() {
            if let Some(next) = edge.rev().face().as_inner()
                && inside[next.fix().index()].is_none()
            {
                stack.push((
                    next.fix(),
                    value != edge.as_undirected().is_constraint_edge(),
                ));
            }
        }
    }
    cdt.fixed_inner_faces()
        .filter(|face| inside[face.index()] == Some(true))
        .collect()
}
