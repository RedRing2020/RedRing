//! シェルの B-rep を、隣の面と境界の頂点をそろえた三角形に分ける（設計: TRIMMED_FACE_TESSELLATION_DESIGN.md 4〜8 章）
//!
//! 前の段（B-rep の全体）: 稜線を 1 回ずつ点に分け（端は頂点の点）、面ごとにパラメータ曲線で (u, v) の多角形に
//! し、切れ目を入れた範囲を作って、多角形の辺の交わりを確かめる。多角形の辺を曲面に写した線が、稜線の 2 点を結ぶ
//! 弦から曲面に沿って横にずれる稜線の区間は分けて、作り直す。交われば、稜線が接する所や、穴のループが外側の
//! ループに近づく所で交わった細い部分を除き、交わる辺を含む稜線を細かく分け直して、作り直す（回数の上限まで。
//! 細い部分を除いても交わりが残る辺の稜線のほかは、稜線の許容誤差より細かくは分け直さない）。
//!
//! 後の段（面ごと）: 交わりが残る面は三角形にできない面とし、ほかの面は、範囲を三角形に分け、面の向きに合わせて三角形の
//! 回りと頂点の法線をそろえる。頂点と稜線の点は B-rep の全体で通しの番号を持ち、隣り合う面の三角形は、境界で同じ
//! 番号を使う。
//!
//! 内側に点を足すのを上限（頂点の数・繰り返しの回数）で終えた面は、そこまでの三角形を、終えた理由と一緒に持つ
//! （設計書 6.2）。許容弦誤差を守っていない所があるので、許容弦誤差を守る三角形だけを返す口
//! （[`ShellMesh::face_within_tolerance`]）では、三角形にできない面と同じく断る。

use std::collections::{HashMap, HashSet};
use std::fmt;

use analysis::consts::numerical::POLE_PARAMETER_TOLERANCE;
use geo_algorithms::{
    Angle, CurveDiscretizationError, CurveDiscretizationSettings, CurvePoint, DiscretizableCurve,
    FaceRegion, FaceTriangulationError, FaceTriangulationSettings, FaceVertex, LocalSteps,
    LoopPoint, Point2D, Point3D, TriangulationSurface, Vector3D, chord_angle_step,
};
use geo_contracts::{
    ConicalSurface3DProperties, CylindricalSurface3DProperties, NurbsSurface3DProperties,
    SphericalSurface3DProperties, TorusSurface3DProperties,
};
use geo_shapes::{CurveRef, SurfaceRef};
use geo_topology::{Brep, BrepEdge, EdgeIndex, FaceIndex, VertexIndex};

/// 曲線を点に分けるとき・曲面を三角形に分けるときの、隣り合う弦のなす角の上限（度）。許容弦誤差が大きいときに、
/// 小さな円が多角形に見えすぎないようにする
const MAX_CHORD_ANGLE_DEGREES: f64 = 20.0;
/// 鞍の形の所だけのトーラスの面（面の中のどこでもガウス曲率が 0 以下。[`SADDLE_CONVEX_BEND_RATIO`]）で、u・v の
/// 刻みを決める許容弦誤差の、許容弦誤差に対する倍率（設計書 6.3）
///
/// 2 つの向きの曲がりが逆向きの所では、三角形と曲面の離れのいちばん大きい所が三角形の辺の上にあり、格子のマスの
/// 対角線の離れも、縦と横の辺の離れより大きくならない。同じ側に曲がる所に合わせた格子（対角線の離れが辺の 2 倍
/// になる）の倍の許容弦誤差で刻んでも、離れは許容弦誤差を超えない
const SADDLE_CHORD_TOLERANCE_RATIO: f64 = 2.0;
/// 鞍の形の所だけとみなすトーラスの面で、同じ側に曲がる所（ガウス曲率が正の所）の、u の向きの離れを決める半径の、
/// 面の中の最大に対する比の上限（設計書 6.3）
///
/// [`SADDLE_CHORD_TOLERANCE_RATIO`] 倍の許容弦誤差で刻んだ格子は、同じ側に曲がる所で、マスの対角線の離れが許容弦
/// 誤差の 0.9 × (1 + 比) 倍ほどになるので、許容弦誤差を超えない 0.1 とする。境界の円が、管のいちばん上や下から
/// わずかに外側にずれた面（パラメータ曲線の誤差の程度）も、鞍の形の面として扱うため
const SADDLE_CONVEX_BEND_RATIO: f64 = 0.1;
/// 1 本の稜線から作る点の数の上限
const MAX_EDGE_POINTS: usize = 100_000;
/// 稜線を点に分けるとき、角度の上限で分けない短い所の長さ（隣り合う 2 つの弦の長さの和）の、稜線の許容誤差に対する
/// 倍率
///
/// 稜線の形は、その許容誤差の中では決まらない（ファイルの精度の中の、ごく小さなとがりなど）。とがる所では、どこまで
/// 分けても弦のなす角が小さくならず、同じ所に重なる点を作り、(u, v) の多角形が行って戻って交わる。許容弦誤差は、
/// 短い所でも守る。
const SHORT_SPAN_EDGE_TOLERANCES: f64 = 2.0;
/// 1 つの面の頂点の数の上限（内側に点を足す間に届いた面は、そこまでの三角形で終える）
const MAX_FACE_POINTS: usize = 2_000_000;
/// 面の内側に点を足す繰り返しの回数の上限（届いた面は、そこまでの三角形で終える）
const MAX_REFINEMENT_PASSES: usize = 64;
/// (u, v) の多角形が交わるとき、稜線を分け直す回数の上限（1 回ごとに、その稜線の許容弦誤差を半分にする。稜線の許容
/// 誤差より小さくなるときは、細い部分を除いても交わりが残る辺の稜線のほかは分け直さない）
const MAX_RESPLITS: usize = 4;

mod center_lines;
pub(super) use center_lines::brep_center_lines;

/// 面を三角形にできない理由
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellFaceError {
    /// 面の稜線を点に分けられない
    Edge(CurveDiscretizationError),
    /// パラメータ曲線を評価できない
    ParameterCurve,
    /// 稜線を分け直しても、(u, v) の多角形の辺が交わる
    Crossing,
    /// 切れ目を入れた範囲を作れない、または三角形に分けられない
    Triangulation(FaceTriangulationError),
    /// シェルの配置を三角形に当てられない
    Placement,
}

impl fmt::Display for ShellFaceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Edge(error) => write!(f, "an edge of the face cannot be divided: {error}"),
            Self::ParameterCurve => f.write_str("a parameter curve cannot be evaluated"),
            Self::Crossing => f.write_str("the loops of the face cross"),
            Self::Triangulation(error) => write!(f, "the face cannot be triangulated: {error}"),
            Self::Placement => f.write_str("the placement cannot be applied to the triangles"),
        }
    }
}

impl std::error::Error for ShellFaceError {}

/// B-rep の三角形（点は B-rep の全体で通しの番号。面は B-rep の面の順）
#[derive(Debug)]
pub(crate) struct ShellMesh {
    pub(crate) points: Vec<Point3D<f64>>,
    pub(crate) faces: Vec<Result<FaceMesh, ShellFaceError>>,
}

impl ShellMesh {
    /// B-rep の面の順の位置 `position` の面の、許容弦誤差を守る三角形
    ///
    /// # Errors
    ///
    /// 面を三角形にできない、または内側に点を足すのを上限で終えた（許容弦誤差を守っていない所がある）とき。
    pub(crate) fn face_within_tolerance(
        &self,
        position: usize,
    ) -> Result<&FaceMesh, ShellFaceError> {
        let face = self.faces[position].as_ref().map_err(|error| *error)?;
        match face.stopped_by {
            Some(reason) => Err(ShellFaceError::Triangulation(reason)),
            None => Ok(face),
        }
    }
}

/// 面の三角形
#[derive(Debug)]
pub(crate) struct FaceMesh {
    /// 面の頂点の、B-rep の全体の点の番号（数が多いので u32 で持つ）
    pub(crate) vertices: Vec<u32>,
    /// 頂点の法線（面の外向き。`vertices` と同じ順。向きだけなので f32 で持つ）
    pub(crate) normals: Vec<Vector3D<f32>>,
    /// 三角形（`vertices` の位置。面の外向きの法線の側から見て反時計回り。数が多いので u32 で持つ）
    pub(crate) triangles: Vec<[u32; 3]>,
    /// 内側に点を足すのを、上限で終えた理由（頂点の数の上限か、繰り返しの回数の上限。足し終えていれば `None`）。
    /// 上限で終えた面の三角形は、面の全体を覆い、隣の面と境界の点をそろえているが、許容弦誤差と法線の角の上限を
    /// 守っていない所がある
    pub(crate) stopped_by: Option<FaceTriangulationError>,
    /// 境界から来た離れを受け入れた三角形があるか（境界の点・辺の曲面からの離れより小さくできないので、許容弦誤差を
    /// 超えて曲面から離れる三角形を、点を足さずに受け入れた。境界のそばは、境界の離れに許容弦誤差を足した程度までしか
    /// 曲面に沿わない）
    pub(crate) boundary_deviation_accepted: bool,
}

/// B-rep `brep` のすべての面を、許容弦誤差 `chord_tolerance` で三角形に分ける
pub(crate) fn triangulate_brep(brep: &Brep<f64>, chord_tolerance: f64) -> ShellMesh {
    triangulate_brep_within(
        brep,
        chord_tolerance,
        MAX_FACE_POINTS,
        MAX_REFINEMENT_PASSES,
    )
}

/// B-rep `brep` のすべての面を、許容弦誤差 `chord_tolerance` で三角形に分ける（1 つの面の頂点の数の上限
/// `max_points`、内側に点を足す繰り返しの回数の上限 `max_passes`）
fn triangulate_brep_within(
    brep: &Brep<f64>,
    chord_tolerance: f64,
    max_points: usize,
    max_passes: usize,
) -> ShellMesh {
    let settings = FaceTriangulationSettings {
        chord_tolerance,
        max_angle: Angle::from_degrees(MAX_CHORD_ANGLE_DEGREES),
        max_points,
        max_passes,
    };
    let faces: Vec<FaceIndex> = brep.face_indices().collect();
    let positions: HashMap<FaceIndex, usize> = faces
        .iter()
        .enumerate()
        .map(|(position, &face)| (face, position))
        .collect();
    let mut points = Points::default();
    let mut edges = EdgePoints::default();
    for &face in &faces {
        for &loop_index in brep.face(face).loops() {
            for edge_use in brep.face_loop(loop_index).uses() {
                if !edges.edges.contains_key(&edge_use.edge) {
                    edges.discretize(brep, edge_use.edge, &settings, 1.0, &mut points);
                }
            }
        }
    }
    let mut prepared: Vec<Result<Prepared<'_>, ShellFaceError>> = faces
        .iter()
        .map(|&face| prepare_face(brep, face, &edges, &mut points, &settings))
        .collect();
    // (u, v) の多角形の辺を曲面に写した線が、稜線の 2 点を結ぶ弦から曲面に沿って横にずれる稜線の区間を、母曲線の
    // パラメータの中点で分け、その稜線を使う面だけを作り直す。分けるたびに区間のパラメータの幅が半分になり、中点が
    // 区間の内側に入らない区間は分けないので、どの区間も分けられない回で終わる
    loop {
        let mut straying: HashMap<EdgeIndex, HashSet<(usize, usize)>> = HashMap::new();
        for face in prepared.iter().filter_map(|face| face.as_ref().ok()) {
            for (edge, segment) in straying_segments(brep, face, &edges, settings.chord_tolerance) {
                straying.entry(edge).or_default().insert(segment);
            }
        }
        if straying.is_empty() {
            break;
        }
        let mut affected = HashSet::new();
        for (edge, segments) in straying {
            if edges.split(brep, edge, &segments, &settings, &mut points) {
                affected.extend(brep.edge(edge).uses().iter().map(|location| location.face));
            }
        }
        if affected.is_empty() {
            break;
        }
        for face in affected {
            prepared[positions[&face]] = prepare_face(brep, face, &edges, &mut points, &settings);
        }
    }
    // 交わる辺を含む稜線を、許容弦誤差を半分にして分け直し、その稜線を使う面だけを作り直す。半分にした許容弦誤差が
    // 稜線の許容誤差より小さくなる稜線は、細い部分を捨てても交わりが残る辺の稜線のほかは、分け直さない（稜線は曲面
    // から稜線の許容誤差まで離れてよいので、それより細かく分けても、パラメータ曲線で写した点が稜線の許容誤差の程度で
    // 揺れて、交わりは消えない。かえって、揺れた点の間の辺が交わる所を増やす。細い部分を捨てても残る交わり（穴どうし
    // が、弦のたるみの程度に近づく所など）は、分け直すほかに除けない）
    let mut divisors: HashMap<EdgeIndex, f64> = HashMap::new();
    for _ in 0..MAX_RESPLITS {
        // 交わる辺の稜線と、そのうち細い部分を捨てても交わりが残る面の稜線（交わりで分けた辺は、元の辺の稜線で
        // 数えるため、面を作ったときの交わる辺で決める）
        let (mut crossing, mut remaining) = (HashSet::new(), HashSet::new());
        for face in prepared.iter().filter_map(|face| face.as_ref().ok()) {
            let face_edges = face
                .crossing
                .iter()
                .filter_map(|&[a, b]| edges.segments.get(&(a.min(b), a.max(b))).copied());
            if face.crosses {
                remaining.extend(face_edges.clone());
            }
            crossing.extend(face_edges);
        }
        let mut affected = HashSet::new();
        for edge in crossing {
            let divisor = divisors.entry(edge).or_insert(1.0);
            if settings.chord_tolerance / (*divisor * 2.0) < brep.edge(edge).tolerance()
                && !remaining.contains(&edge)
            {
                continue;
            }
            *divisor *= 2.0;
            edges.discretize(brep, edge, &settings, *divisor, &mut points);
            affected.extend(brep.edge(edge).uses().iter().map(|location| location.face));
        }
        if affected.is_empty() {
            break;
        }
        for face in affected {
            prepared[positions[&face]] = prepare_face(brep, face, &edges, &mut points, &settings);
        }
    }
    // 面の数で確保する（前の段の配列から作ると、その大きな領域を使い回して容量が余る）
    let mut meshes = Vec::with_capacity(prepared.len());
    for face in prepared {
        meshes.push(face.and_then(|face| face.triangulate(brep, &settings, &mut points)));
    }
    // 面の内側に足す点の数は、面を三角形に分けるまで分からないので、点は足しながら伸ばし、作り終えた後に縮める
    // （すべての面の分割の結果を同時に持って数えると、メモリの山が上がる）
    let mut points = points.points;
    points.shrink_to_fit();
    ShellMesh {
        points,
        faces: meshes,
    }
}

/// B-rep の全体の点（頂点の点と、稜線の点と、面の内側に足した点。稜線を分け直す前の点も残る）
#[derive(Default)]
struct Points {
    points: Vec<Point3D<f64>>,
    /// 頂点の点の番号
    vertices: HashMap<VertexIndex, usize>,
}

impl Points {
    fn push(&mut self, point: Point3D<f64>) -> usize {
        self.points.push(point);
        self.points.len() - 1
    }

    fn vertex(&mut self, brep: &Brep<f64>, vertex: VertexIndex) -> usize {
        if let Some(&index) = self.vertices.get(&vertex) {
            return index;
        }
        let index = self.push(brep.vertex(vertex).point());
        self.vertices.insert(vertex, index);
        index
    }
}

/// 稜線の点（母曲線のパラメータと点の番号。区間の小さい端から）と、隣り合う点の組から稜線への対応
#[derive(Default)]
struct EdgePoints {
    edges: HashMap<EdgeIndex, Result<Vec<(f64, usize)>, CurveDiscretizationError>>,
    segments: HashMap<(usize, usize), EdgeIndex>,
}

impl EdgePoints {
    /// 稜線 `edge` を、許容弦誤差を `divisor` で割って点に分ける（端は頂点の点。前の点は置き換える）
    fn discretize(
        &mut self,
        brep: &Brep<f64>,
        index: EdgeIndex,
        settings: &FaceTriangulationSettings,
        divisor: f64,
        points: &mut Points,
    ) {
        if let Some(Ok(previous)) = self.edges.get(&index) {
            for pair in previous.windows(2) {
                let (a, b) = (pair[0].1, pair[1].1);
                self.segments.remove(&(a.min(b), a.max(b)));
            }
        }
        let edge = brep.edge(index);
        let discretized = discretize_edge(edge, settings.chord_tolerance / divisor);
        let numbered = discretized.map(|curve_points: Vec<CurvePoint>| {
            let last = curve_points.len() - 1;
            curve_points
                .iter()
                .enumerate()
                .map(|(position, point)| {
                    let index = match position {
                        0 => points.vertex(brep, edge.start()),
                        _ if position == last => points.vertex(brep, edge.end()),
                        _ => points.push(point.point),
                    };
                    (point.parameter, index)
                })
                .collect::<Vec<_>>()
        });
        if let Ok(numbered) = &numbered {
            for pair in numbered.windows(2) {
                let (a, b) = (pair[0].1, pair[1].1);
                self.segments.insert((a.min(b), a.max(b)), index);
            }
        }
        self.edges.insert(index, numbered);
    }

    /// 稜線 `edge` の、隣り合う点の組 `segments`（番号の小さい順）の区間を、母曲線のパラメータの中点で分ける。分けた
    /// 2 つの区間は、稜線を点に分けるときと同じく、許容弦誤差と角度の上限でさらに分ける（中点で分けた区間は、元の
    /// 区間で測った離れの中に収まるとは限らないため）。中点が区間の内側に入らない区間（パラメータの幅が丸め誤差の
    /// 程度の区間）は分けない。どれかの区間を分けたかを返す
    fn split(
        &mut self,
        brep: &Brep<f64>,
        index: EdgeIndex,
        segments: &HashSet<(usize, usize)>,
        settings: &FaceTriangulationSettings,
        points: &mut Points,
    ) -> bool {
        let Some(Ok(previous)) = self.edges.get(&index) else {
            return false;
        };
        let edge = brep.edge(index);
        let mut split = Vec::with_capacity(previous.len() + segments.len());
        let mut divided = false;
        for pair in previous.windows(2) {
            let ((start, a), (end, b)) = (pair[0], pair[1]);
            split.push((start, a));
            let segment = (a.min(b), a.max(b));
            let middle = (start + end) / 2.0;
            if !segments.contains(&segment) || middle <= start || middle >= end {
                continue;
            }
            // 分けた 2 つの区間の点（それぞれの区間の始めの点を除く）。点に分けられなければ、中点だけを足す
            let halves = [(start, middle), (middle, end)]
                .map(|range| discretize_span(edge, range, settings.chord_tolerance).ok());
            let added: Vec<(f64, Point3D<f64>)> = match halves {
                [Some(first), Some(second)] => first
                    .iter()
                    .skip(1)
                    .chain(second.iter().skip(1))
                    .map(|point| (point.parameter, point.point))
                    .collect(),
                _ => vec![
                    (middle, edge.curve().point_at_parameter(middle)),
                    (end, points.points[b]),
                ],
            };
            self.segments.remove(&segment);
            let mut from = a;
            // 終わりの点は、元の区間の終わりの点 `b` を使う
            for &(parameter, point) in &added[..added.len() - 1] {
                let index_of_point = points.push(point);
                self.segments
                    .insert((from.min(index_of_point), from.max(index_of_point)), index);
                split.push((parameter, index_of_point));
                from = index_of_point;
            }
            self.segments.insert((from.min(b), from.max(b)), index);
            divided = true;
        }
        split.extend(previous.last().copied());
        self.edges.insert(index, Ok(split));
        divided
    }
}

/// 面 `face` の (u, v) の多角形の辺のうち、稜線の隣り合う 2 点を結ぶ辺で、(u, v) の中点を曲面に写した点が、2 点を
/// 結ぶ弦から、曲面に沿う向き（中点の法線に垂直な向き）に、許容弦誤差 `chord_tolerance` と、稜線の許容誤差か両端の
/// 点の曲面からの離れの大きいほうの和より離れる辺（稜線と、点の番号の組（小さい順））
///
/// 境界の辺は三角形に分けるときに分けないので、横にずれた辺のそばの三角形は、点を足すたびに新しい点がその辺へ寄り、
/// 許容弦誤差を超え続ける（境界の点に残す離れは、法線の向きの成分だけを測るので、横のずれを受け入れない）。両端の
/// 点が曲面から離れている程度のずれは、分けても小さくならないので除く。周期の継ぎ目をまたぐ辺と、弦が稜線の許容誤差
/// より短い辺は、分けない
fn straying_segments(
    brep: &Brep<f64>,
    face: &Prepared<'_>,
    edges: &EdgePoints,
    chord_tolerance: f64,
) -> Vec<(EdgeIndex, (usize, usize))> {
    let surface = brep.face(face.face).surface();
    let (u_period, v_period) = surface.periods();
    let across = |period: Option<f64>, from: f64, to: f64| {
        period.is_some_and(|period| (to - from).abs() > period / 2.0)
    };
    let mut straying = Vec::new();
    for loop_points in &face.loops {
        for (position, from) in loop_points.iter().enumerate() {
            let to = &loop_points[(position + 1) % loop_points.len()];
            let segment = (from.vertex.min(to.vertex), from.vertex.max(to.vertex));
            let Some(&edge) = edges.segments.get(&segment) else {
                continue;
            };
            let tolerance = brep.edge(edge).tolerance();
            let chord = Vector3D::from_points(from.point, to.point);
            if chord.length() <= tolerance
                || across(u_period, from.uv.x(), to.uv.x())
                || across(v_period, from.uv.y(), to.uv.y())
            {
                continue;
            }
            let middle = from.uv.midpoint(to.uv);
            let Some(on_surface) = surface.point_at_uv(middle.x(), middle.y()) else {
                continue;
            };
            // 中点を写した点から、弦の最も近い点への差
            let offset = Vector3D::from_points(from.point, on_surface);
            let along_chord = (offset.dot(chord) / chord.dot(chord)).clamp(0.0, 1.0);
            let offset = offset - chord * along_chord;
            let sideways = match surface
                .normal_at_uv(middle.x(), middle.y())
                .map(|normal| (normal, normal.length()))
                .filter(|(_, length)| length.is_finite() && *length > 0.0)
            {
                Some((normal, length)) => {
                    let unit = normal * (1.0 / length);
                    offset - unit * offset.dot(unit)
                }
                None => offset,
            };
            let off_surface = [from, to]
                .iter()
                .filter_map(|end| {
                    surface
                        .point_at_uv(end.uv.x(), end.uv.y())
                        .map(|point| point.distance_to(end.point))
                })
                .fold(tolerance, f64::max);
            if sideways.length() > chord_tolerance + off_surface {
                straying.push((edge, segment));
            }
        }
    }
    straying
}

/// 稜線 `edge` を、許容弦誤差 `chord_tolerance` で点に分ける（母曲線の区間の小さい端から）
pub(super) fn discretize_edge(
    edge: &BrepEdge<f64>,
    chord_tolerance: f64,
) -> Result<Vec<CurvePoint>, CurveDiscretizationError> {
    discretize_span(edge, edge.parameter_range(), chord_tolerance)
}

/// 稜線 `edge` の母曲線の区間 `range` を、許容弦誤差 `chord_tolerance` で点に分ける（区間の小さい端から）
fn discretize_span(
    edge: &BrepEdge<f64>,
    range: (f64, f64),
    chord_tolerance: f64,
) -> Result<Vec<CurvePoint>, CurveDiscretizationError> {
    let settings = CurveDiscretizationSettings {
        chord_tolerance,
        max_angle: Angle::from_degrees(MAX_CHORD_ANGLE_DEGREES),
        max_points: MAX_EDGE_POINTS,
        short_span: SHORT_SPAN_EDGE_TOLERANCES * edge.tolerance(),
    };
    match edge.curve() {
        CurveRef::Line(curve) => curve.discretize(range, &settings),
        CurveRef::Circle(curve) => curve.discretize(range, &settings),
        CurveRef::Ellipse(curve) => curve.discretize(range, &settings),
        CurveRef::Nurbs(curve) => curve.discretize(range, &settings),
    }
}

/// 切れ目を入れた範囲まで作った面
struct Prepared<'a> {
    face: FaceIndex,
    surface: FaceSurface<'a>,
    loops: Vec<Vec<LoopPoint>>,
    /// 切れ目を入れた範囲（面のどのループも面積のないループなら `None`。三角形を持たない）
    region: Option<FaceRegion>,
    /// 交わる (u, v) の多角形の辺（境界の点の番号の組）
    crossing: Vec<[usize; 2]>,
    /// 細い部分を捨てても、多角形の辺が交わるか（交われば、面を三角形に分けられない）
    crosses: bool,
}

/// 稜線の許容誤差（稜線の隣り合う 2 点の番号の組（小さい順）ごとと、点の番号ごと（その点を持つ稜線の最大））
#[derive(Default)]
struct EdgeTolerances {
    segments: HashMap<[usize; 2], f64>,
    points: HashMap<usize, f64>,
}

impl EdgeTolerances {
    /// 稜線の点 `points`（番号）と許容誤差 `tolerance` を覚える
    fn add(&mut self, points: &[(f64, usize)], tolerance: f64) {
        for &(_, index) in points {
            let entry = self.points.entry(index).or_insert(tolerance);
            *entry = entry.max(tolerance);
        }
        for pair in points.windows(2) {
            let (a, b) = (pair[0].1, pair[1].1);
            let entry = self
                .segments
                .entry([a.min(b), a.max(b)])
                .or_insert(tolerance);
            *entry = entry.max(tolerance);
        }
    }

    /// 多角形の辺（両端の頂点）の稜線の許容誤差。両端が稜線の点なら、その 2 点を結ぶ稜線のもの、片方が足した点
    /// なら、もう一方の点を持つ稜線の最大（どの稜線か決まらないため）。決まらなければ 0
    fn of_edge(&self, [from, to]: [FaceVertex; 2]) -> f64 {
        match (from, to) {
            (FaceVertex::Boundary(a), FaceVertex::Boundary(b)) => self
                .segments
                .get(&[a.min(b), a.max(b)])
                .copied()
                .unwrap_or(0.0),
            (FaceVertex::Boundary(index), FaceVertex::Added(_))
            | (FaceVertex::Added(_), FaceVertex::Boundary(index)) => {
                self.points.get(&index).copied().unwrap_or(0.0)
            }
            (FaceVertex::Added(_), FaceVertex::Added(_)) => 0.0,
        }
    }
}

/// 面 `face` のループを (u, v) の多角形にし、切れ目を入れた範囲を作って、交わる辺を確かめる
fn prepare_face<'a>(
    brep: &'a Brep<f64>,
    face: FaceIndex,
    edges: &EdgePoints,
    points: &mut Points,
    settings: &FaceTriangulationSettings,
) -> Result<Prepared<'a>, ShellFaceError> {
    let surface = brep.face(face).surface();
    let surface_poles = surface.poles();
    let surface_u_poles = surface.u_poles();
    let mut loops = Vec::with_capacity(brep.face(face).loops().len());
    // 球の極の点の番号（極を越える稜線のある面で、極の線の上に足す点。面の中で、極ごとに 1 つ）
    let mut poles: HashMap<u64, usize> = HashMap::new();
    let mut tolerances = EdgeTolerances::default();
    for &loop_index in brep.face(face).loops() {
        let face_loop = brep.face_loop(loop_index);
        let uses = face_loop.uses();
        let mut loop_points = Vec::new();
        for (position, (edge_use, curve)) in
            uses.iter().zip(face_loop.parameter_curves()).enumerate()
        {
            let edge_points = edges.edges[&edge_use.edge]
                .as_ref()
                .map_err(|error| ShellFaceError::Edge(*error))?;
            tolerances.add(edge_points, brep.edge(edge_use.edge).tolerance());
            let ordered: Vec<(f64, usize)> = if edge_use.forward {
                edge_points.clone()
            } else {
                edge_points.iter().rev().copied().collect()
            };
            // 使用の始めと終わりの頂点が極なら、極の線の値（v が一定の線なら v、V 方向の縮退点の u が一定の線なら
            // u）を極の値にそろえる。見分ける許容誤差は `PoleLine::of` で決める（頂点の許容誤差は、ほかの稜線を
            // 足すと広がるため使わない）
            let tolerance = |edge: EdgeIndex| brep.edge(edge).tolerance();
            let previous = uses[(position + uses.len() - 1) % uses.len()].edge;
            let next = uses[(position + 1) % uses.len()].edge;
            let start_pole = PoleLine::of(
                surface,
                brep.vertex(brep.use_start(*edge_use)).point(),
                [tolerance(previous), tolerance(edge_use.edge)],
            );
            let end_pole = PoleLine::of(
                surface,
                brep.vertex(brep.use_end(*edge_use)).point(),
                [tolerance(edge_use.edge), tolerance(next)],
            );
            let mut use_points = Vec::with_capacity(ordered.len());
            for (offset, &(parameter, index)) in ordered.iter().enumerate() {
                let uv = curve
                    .point_at(parameter)
                    .ok_or(ShellFaceError::ParameterCurve)?;
                let pole = match offset {
                    0 => start_pole,
                    _ if offset == ordered.len() - 1 => end_pole,
                    _ => None,
                };
                let uv = pole.map_or(uv, |line| line.at(line.along(uv)));
                use_points.push(LoopPoint {
                    vertex: index,
                    uv,
                    point: points.points[index],
                });
            }
            let mut use_points =
                pole_lines_inside_use(&use_points, &surface_poles, &surface_u_poles);
            if let SurfaceRef::Sphere(_) = surface {
                use_points = fold_over_poles(&use_points, |pole| {
                    let index = match poles.get(&pole.to_bits()) {
                        Some(&index) => index,
                        None => {
                            let index = points.push(surface.point_at_uv(0.0, pole)?);
                            poles.insert(pole.to_bits(), index);
                            index
                        }
                    };
                    Some((index, points.points[index]))
                })
                .ok_or(ShellFaceError::Triangulation(
                    FaceTriangulationError::Evaluation,
                ))?;
            }
            // 使用の終わりの点は、次の使用の始めの点と同じなので入れない。ただし極では、次の使用の極の線に沿う
            // 向きの値が違う（極の線に沿って進む）ので、この使用の値の極の点も入れる
            if end_pole.is_none() {
                use_points.pop();
            }
            loop_points.extend(use_points);
        }
        // ループは、面の外向きの法線の側から見て面を左に置く。面が曲面の法線と逆向きなら、(u, v) では面が右に
        // あるので、範囲を作る部品に合わせて逆にする（三角形の回りは、後で面の向きに戻す）
        if !brep.face(face).same_sense() {
            loop_points.reverse();
        }
        // 点が 3 つより少ないループは、同じ 2 点を結ぶ弦を行って戻る、面積のないループ（どの稜線も、点に分けると
        // 両端だけになり、弦が重なる）なので除く
        if loop_points.len() >= 3 {
            loops.push(loop_points);
        }
    }
    let mut surface = FaceSurface::new(surface, &loops);
    // どのループも面積のない面は、三角形を持たない（ループのない面は、閉じた曲面の全体）
    let mut region = if loops.is_empty() && !brep.face(face).loops().is_empty() {
        None
    } else {
        Some(FaceRegion::new(&loops, &surface, settings).map_err(ShellFaceError::Triangulation)?)
    };
    // トーラスの面は、範囲の v の範囲で刻みを決め直し、刻みが変われば範囲を作り直す（切れ目の点と三角形分割の
    // 座標は、範囲を作るときの刻みで決まるため）
    if let Some(built) = &region
        && surface.fit_torus(built.v_range())
    {
        region = Some(
            FaceRegion::new(&loops, &surface, settings).map_err(ShellFaceError::Triangulation)?,
        );
    }
    let has_crossings = region.as_ref().is_some_and(FaceRegion::has_crossings);
    let crossing = match &region {
        Some(region) if has_crossings => region.crossing_edges(),
        _ => Vec::new(),
    };
    // 交わる所のうち、稜線が接する所や、穴のループが外側のループに近づく所で、稜線の許容誤差と点の間の弦のずれの
    // 中で交わった細い部分を捨てる。許容誤差は、交わる 2 本の辺の稜線のものを使う
    let crosses = match region.as_mut() {
        Some(region) if has_crossings => {
            region.remove_thin_crossings(&surface, |[a, b, c, d]| {
                tolerances.of_edge([a, b]).max(tolerances.of_edge([c, d]))
                    + settings.chord_tolerance
            });
            region.has_crossings()
        }
        _ => false,
    };
    Ok(Prepared {
        face,
        surface,
        loops,
        region,
        crossing,
        crosses,
    })
}

/// 極の線（u によらず 1 点になる v の線か、v によらず 1 点になる u の線）の値
#[derive(Debug, Clone, Copy)]
enum PoleLine {
    /// v が一定の線（球の極・円錐の頂点・NURBS 曲面の U 方向の縮退点など）
    V(f64),
    /// u が一定の線（NURBS 曲面の V 方向の縮退点）
    U(f64),
}

impl PoleLine {
    /// 頂点の点 `point` が、曲面 `surface` の極の線にあれば、その線
    ///
    /// `tolerances` は、頂点で極の線に着く使用と極の線から出る使用の稜線の許容誤差。解析的な曲面の極は、B-rep が
    /// パラメータ曲線をつなぐときと同じく、着く使用の稜線の許容誤差で見分ける。NURBS 曲面の縮退点は、2 つの稜線の
    /// 許容誤差の小さいほうで見分ける（パラメータ曲線が曲面から大きく離れて、許容誤差を広げた稜線では、縮退点から
    /// 離れた頂点まで極の線に入れて、(u, v) の多角形をゆがめるため）
    fn of(surface: &SurfaceRef<f64>, point: Point3D<f64>, tolerances: [f64; 2]) -> Option<Self> {
        let tolerance = match surface {
            SurfaceRef::Nurbs(_) => tolerances[0].min(tolerances[1]),
            _ => tolerances[0],
        };
        surface
            .singular_v(point, tolerance)
            .map(Self::V)
            .or_else(|| surface.singular_u(point, tolerance).map(Self::U))
    }

    /// (u, v) `uv` が、この線から `POLE_PARAMETER_TOLERANCE` の中にあるか
    fn contains(self, uv: Point2D<f64>) -> bool {
        match self {
            Self::V(v) => (uv.y() - v).abs() <= POLE_PARAMETER_TOLERANCE,
            Self::U(u) => (uv.x() - u).abs() <= POLE_PARAMETER_TOLERANCE,
        }
    }

    /// (u, v) `uv` の、線に沿う向きの値（v が一定の線なら u、u が一定の線なら v）
    fn along(self, uv: Point2D<f64>) -> f64 {
        match self {
            Self::V(_) => uv.x(),
            Self::U(_) => uv.y(),
        }
    }

    /// 線の上の、線に沿う向きの値が `along` の (u, v)
    fn at(self, along: f64) -> Point2D<f64> {
        match self {
            Self::V(v) => Point2D::new(along, v),
            Self::U(u) => Point2D::new(u, along),
        }
    }
}

/// 稜線の使用の点 `use_points`（始めから終わりまで、使用のパラメータ曲線で求めた (u, v)）のうち、始めと終わりを除く
/// 点で、v が曲面の極 `poles` のどれかから `POLE_PARAMETER_TOLERANCE` 以内にあり、前の点と次の点の u が
/// `POLE_PARAMETER_TOLERANCE` より大きく違う点を、極の線の上の、前の点の u の点と次の点の u の点（同じ頂点と 3 次元の
/// 点。v は極の値）に置き換える。u が一定の極 `u_poles`（V 方向の縮退点）の上の点も、線に沿う向きを v にして同じに扱う
///
/// 極では u が決まらないので、極を通る稜線（球の経線など）のパラメータ曲線は、極の点に前か後の側の u を与え、極の先
/// では u が変わることがある。極の点を 1 つのまま置くと、(u, v) の多角形が極の線を通らずに、極から先の側の点へ斜めに
/// 進み、辺が交わる。前と次の点の u が同じ（極を越えて v が続くパラメータ曲線など）なら、極の線はないので変えない。
/// 使用の始めと終わりの点（頂点）は、前と次の使用の点で極の線を作る。
fn pole_lines_inside_use(
    use_points: &[LoopPoint],
    poles: &[f64],
    u_poles: &[f64],
) -> Vec<LoopPoint> {
    let lines: Vec<PoleLine> = poles
        .iter()
        .copied()
        .map(PoleLine::V)
        .chain(u_poles.iter().copied().map(PoleLine::U))
        .collect();
    let mut result = Vec::with_capacity(use_points.len());
    for (index, &point) in use_points.iter().enumerate() {
        let line = lines.iter().copied().find(|line| line.contains(point.uv));
        let sides = line.zip(index.checked_sub(1)).and_then(|(line, before)| {
            let after = use_points.get(index + 1)?;
            let sides = [line.along(use_points[before].uv), line.along(after.uv)];
            ((sides[0] - sides[1]).abs() > POLE_PARAMETER_TOLERANCE).then_some((line, sides))
        });
        match sides {
            Some((line, sides)) => {
                for along in sides {
                    result.push(LoopPoint {
                        uv: line.at(along),
                        ..point
                    });
                }
            }
            None => result.push(point),
        }
    }
    result
}

/// 球の面の稜線の使用の点（始めから終わりまで、使用のパラメータ曲線で求めた (u, v)）のうち、極を越えた (u, v)（v が
/// π/2 より大きいか −π/2 より小さい）を、極の反対側（u に π を足し、v を極で折り返す）に写し直し、隣り合う点の間で
/// 極をまたぐ所に、極の線の上の 2 点（越える前の側の u と、越えた後の側の u）を足す
///
/// 球のパラメータ曲線は、極を通る稜線（経線の円）を、v が極を越えて続く直線で持つことがある。極をまたぐかは、同じ
/// パラメータ曲線の点どうしで決める（隣の使用の始めの点は、同じ頂点でも極の反対側の表し方のことがある）。極の点の
/// 番号と 3 次元の点は `pole_point` で決める（極の値ごとに 1 つ。隣の面と、極の点はそろえない）。点が極にちょうど
/// 重なり、隣の点が極を越えるときは、重なる点の極の反対側の表し方（同じ頂点と 3 次元の点で、u に π を足した点）を、
/// その 2 点の間に足す。`pole_point` が極の点を求められなければ `None`
fn fold_over_poles(
    use_points: &[LoopPoint],
    mut pole_point: impl FnMut(f64) -> Option<(usize, Point3D<f64>)>,
) -> Option<Vec<LoopPoint>> {
    let pole = std::f64::consts::FRAC_PI_2;
    let beyond = |uv: Point2D<f64>| uv.y().abs() > pole;
    let folded = |uv: Point2D<f64>| {
        let v = uv.y();
        if v > pole {
            Point2D::new(uv.x() + std::f64::consts::PI, std::f64::consts::PI - v)
        } else if v < -pole {
            Point2D::new(uv.x() + std::f64::consts::PI, -std::f64::consts::PI - v)
        } else {
            uv
        }
    };
    if !use_points.iter().any(|point| beyond(point.uv)) {
        return Some(use_points.to_vec());
    }
    let mut result = Vec::with_capacity(use_points.len() + 2);
    for (index, &from) in use_points.iter().enumerate() {
        if index > 0 {
            let previous = use_points[index - 1];
            for crossed in [pole, -pole] {
                let (a, b) = (previous.uv.y() - crossed, from.uv.y() - crossed);
                // 極にちょうど重なる点と、極を越えた点の間には、重なる点の極の反対側の表し方（同じ頂点と 3 次元の点で、
                // u に π を足した点）を足す（極を越えた点は、極の反対側に写すため）
                let on_pole = match (a == 0.0, b == 0.0) {
                    (true, false) if b * crossed > 0.0 => Some(previous),
                    (false, true) if a * crossed > 0.0 => Some(from),
                    _ => None,
                };
                if let Some(on_pole) = on_pole {
                    result.push(LoopPoint {
                        uv: Point2D::new(on_pole.uv.x() + std::f64::consts::PI, crossed),
                        ..on_pole
                    });
                    continue;
                }
                if a * b >= 0.0 {
                    continue;
                }
                // 極をまたぐ所の u
                let u = previous.uv.x() + (from.uv.x() - previous.uv.x()) * a / (a - b);
                let (vertex, point) = pole_point(crossed)?;
                for side in [previous.uv, from.uv] {
                    let shift = if beyond(side) {
                        std::f64::consts::PI
                    } else {
                        0.0
                    };
                    result.push(LoopPoint {
                        vertex,
                        uv: Point2D::new(u + shift, crossed),
                        point,
                    });
                }
            }
        }
        result.push(LoopPoint {
            uv: folded(from.uv),
            ..from
        });
    }
    Some(result)
}

/// 点・頂点の番号を u32 にする（B-rep の点の数が u32 を超えるほどの三角形は、メモリに収まらない）
fn narrow(index: usize) -> u32 {
    u32::try_from(index).expect("a B-rep has fewer points than u32::MAX")
}

impl Prepared<'_> {
    /// 範囲を三角形に分け、面の向きに合わせて三角形の回りと頂点の法線をそろえる（足した点は `points` に加える）
    fn triangulate(
        mut self,
        brep: &Brep<f64>,
        settings: &FaceTriangulationSettings,
        points: &mut Points,
    ) -> Result<FaceMesh, ShellFaceError> {
        let Some(region) = self.region.as_mut() else {
            return Ok(FaceMesh {
                vertices: Vec::new(),
                normals: Vec::new(),
                triangles: Vec::new(),
                stopped_by: None,
                boundary_deviation_accepted: false,
            });
        };
        if self.crosses {
            return Err(ShellFaceError::Crossing);
        }
        let triangulation = region
            .triangulate(&self.surface, settings)
            .map_err(ShellFaceError::Triangulation)?;
        let same_sense = brep.face(self.face).same_sense();
        let boundary_uv: HashMap<usize, Point2D<f64>> = self
            .loops
            .iter()
            .flatten()
            .map(|point| (point.vertex, point.uv))
            .collect();
        let oriented = |normal: Vector3D<f64>| if same_sense { normal } else { -normal };
        // 面の頂点の数の上限（境界の点と足した点の数）で確保する
        let vertex_count = boundary_uv.len() + triangulation.added.len();
        let mut local: HashMap<FaceVertex, u32> = HashMap::with_capacity(vertex_count);
        // 法線は、法線が決まらない頂点を三角形の法線で決め直してから f32 にする
        let mut normals: Vec<Vector3D<f64>> = Vec::with_capacity(vertex_count);
        let mut uvs = Vec::with_capacity(vertex_count);
        let mut mesh = FaceMesh {
            vertices: Vec::with_capacity(vertex_count),
            normals: Vec::new(),
            triangles: Vec::with_capacity(triangulation.triangles.len()),
            stopped_by: triangulation.stopped_by,
            boundary_deviation_accepted: triangulation.boundary_deviation_accepted,
        };
        // 曲面の法線が決まらない頂点（円錐の頂点）
        let mut undetermined = Vec::new();
        for triangle in &triangulation.triangles {
            let corners = triangle.map(|vertex| {
                *local.entry(vertex).or_insert_with(|| {
                    let (index, uv) = match vertex {
                        FaceVertex::Boundary(index) => (index, boundary_uv[&index]),
                        FaceVertex::Added(added) => {
                            let added = triangulation.added[added];
                            (points.push(added.point), added.uv)
                        }
                    };
                    let normal = self.surface.normal_at(uv.x(), uv.y());
                    if normal.is_none() {
                        undetermined.push(mesh.vertices.len());
                    }
                    mesh.vertices.push(narrow(index));
                    normals.push(normal.map_or(Vector3D::new(0.0, 0.0, 0.0), oriented));
                    uvs.push(uv);
                    narrow(mesh.vertices.len() - 1)
                })
            });
            mesh.triangles.push(if same_sense {
                corners
            } else {
                [corners[0], corners[2], corners[1]]
            });
        }
        // 法線が決まらない頂点は、その頂点を含む三角形の法線の平均にする（和が 0 なら、その頂点を含む三角形の
        // (u, v) の重心の曲面の法線）
        for vertex in undetermined {
            let around: Vec<[usize; 3]> = mesh
                .triangles
                .iter()
                .filter(|triangle| triangle.contains(&narrow(vertex)))
                .map(|triangle| triangle.map(|corner| corner as usize))
                .collect();
            let sum = around
                .iter()
                .fold(Vector3D::new(0.0, 0.0, 0.0), |sum, &[a, b, c]| {
                    let [a, b, c] =
                        [a, b, c].map(|corner| points.points[mesh.vertices[corner] as usize]);
                    sum + Vector3D::from_points(a, b).cross(Vector3D::from_points(a, c))
                });
            let length = sum.length();
            normals[vertex] = if length.is_finite() && length > 0.0 {
                sum * (1.0 / length)
            } else {
                around
                    .iter()
                    .find_map(|triangle| {
                        let [u, v] = triangle.iter().fold([0.0, 0.0], |[u, v], &corner| {
                            [u + uvs[corner].x() / 3.0, v + uvs[corner].y() / 3.0]
                        });
                        self.surface.normal_at(u, v)
                    })
                    .map_or(Vector3D::new(0.0, 0.0, 1.0), oriented)
            };
        }
        mesh.normals = normals
            .into_iter()
            .map(|normal| Vector3D::new(normal.x() as f32, normal.y() as f32, normal.z() as f32))
            .collect();
        Ok(mesh)
    }
}

/// 面の曲面を、三角形に分ける部品が受ける形にしたもの（刻みの式は、設計書 6.3）
struct FaceSurface<'a> {
    surface: &'a SurfaceRef<f64>,
    /// 面の範囲の v の小さい側と大きい側の極
    poles: (Option<f64>, Option<f64>),
    /// 円錐の面の中の半径の絶対値の最大（頂点の先の、半径が負の側も含む）
    cone_radius: f64,
    /// トーラスの面の中で、u の向きの弦の、曲面の法線の向きの離れを決める半径の最大（軸からの距離と |cos v| の積。
    /// 外側の赤道を含む面は R + r）
    torus_u_radius: f64,
    /// トーラスの面を、鞍の形の所だけとみなすか（[`torus_bend`]）
    torus_saddle: bool,
    /// NURBS 曲面・押し出しの面の面の中で測った、u・v の向きの曲がり
    measure: Option<BendMeasure>,
}

/// NURBS 曲面・押し出しの面の面の (u, v) の範囲に格子で点を取って測った、u・v の向きの曲がり（設計書 6.3）
struct BendMeasure {
    /// 面の (u, v) の範囲の小さい側の端
    low: (f64, f64),
    /// 面の (u, v) の範囲の幅
    spans: (f64, f64),
    /// u・v の向きの、測った点ごとの曲がり（曲がっていない点は除く）
    bends: (Vec<Bend>, Vec<Bend>),
}

/// 面の中で測った 1 点の、u か v の向きの曲がり
struct Bend {
    /// 曲がりの半径
    radius: f64,
    /// パラメータあたりの曲面の上の長さ
    speed: f64,
    /// 曲がりを測った 3 点を結ぶ折れ線の長さ
    length: f64,
    /// 曲がりを測った 3 点の、パラメータの幅
    width: f64,
    /// 曲がりを測った点の、その向きの格子の位置（1 から `MEASURE_SEGMENTS` − 1）
    position: usize,
}

impl Bend {
    /// 許容弦誤差と角度の上限から決まる、この点の刻み（パラメータの幅。曲がっていないとみなす点は `None`）
    ///
    /// 測った 3 点を結ぶ長さが許容弦誤差の 2 倍以下の点は、その 3 点のパラメータの幅より細かい刻みを求めない。
    /// 長さ `L` の曲線は、その中のどの弦からも `L / 2` より離れないことからの目安（測るのは 3 点を結ぶ折れ線で、
    /// 3 点の間で曲線が大きく曲がれば、曲線の長さはそれより長い）。許容弦誤差は、三角形分割の細分化で守る。1 点に
    /// 縮退する辺（制御点の列が 1 点に集まる辺）の上の点では、u か v の向きの線の長さがほぼ 0 で、曲がりの半径が
    /// 丸め誤差で決まる小さな値になり、面の全体の刻みを極端に細かくするため。
    fn step(&self, chord_tolerance: f64, max_angle: Angle<f64>) -> Option<f64> {
        let step =
            chord_angle_step(self.radius, chord_tolerance, max_angle) * self.radius / self.speed;
        let step = if self.length <= 2.0 * chord_tolerance {
            step.max(self.width)
        } else {
            step
        };
        // 半径が許容弦誤差に比べて大きすぎて角の刻みが 0 になる点は、曲がっていない点とみなす
        (step.is_finite() && step > 0.0).then_some(step)
    }
}

/// 面の曲がりを測る格子の、u・v の向きの区間の数
const MEASURE_SEGMENTS: usize = 16;

impl BendMeasure {
    /// 面の (u, v) の範囲 `low`〜`high` に格子で点を取って測る（測れなければ `None`）
    fn new(surface: &SurfaceRef<f64>, low: (f64, f64), high: (f64, f64)) -> Option<Self> {
        let spans = (high.0 - low.0, high.1 - low.1);
        if !(spans.0 > 0.0 && spans.1 > 0.0 && spans.0.is_finite() && spans.1.is_finite()) {
            return None;
        }
        let count = MEASURE_SEGMENTS;
        let steps = (spans.0 / count as f64, spans.1 / count as f64);
        let mut grid = Vec::with_capacity((count + 1) * (count + 1));
        for i in 0..=count {
            for j in 0..=count {
                let uv = (low.0 + steps.0 * i as f64, low.1 + steps.1 * j as f64);
                grid.push(surface.point_at_uv(uv.0, uv.1));
            }
        }
        let at = |i: usize, j: usize| grid[i * (count + 1) + j];
        // u の向き（`along_u`）と v の向きに 3 点ずつ取り、差で 1 階と 2 階の微分を見積もる
        let measure = |along_u: bool| {
            let step = if along_u { steps.0 } else { steps.1 };
            let point = |line: usize, position: usize| {
                if along_u {
                    at(position, line)
                } else {
                    at(line, position)
                }
            };
            let (mut length, mut samples, mut bends) = (0.0, 0usize, Vec::new());
            for line in 0..=count {
                for position in 1..count {
                    let (Some(before), Some(middle), Some(after)) = (
                        point(line, position - 1),
                        point(line, position),
                        point(line, position + 1),
                    ) else {
                        continue;
                    };
                    let first = Vector3D::from_points(before, after) * (0.5 / step);
                    let second = (Vector3D::from_points(middle, after)
                        - Vector3D::from_points(before, middle))
                        * (1.0 / (step * step));
                    let speed = first.length();
                    length += speed;
                    samples += 1;
                    // 曲がりの半径は |S'|³ / |S' × S''|（曲がっていない点・速さが 0 の点は値が有限にならない）
                    let radius = speed.powi(3) / first.cross(second).length();
                    if radius.is_finite() && speed > 0.0 {
                        let length = before.distance_to(middle) + middle.distance_to(after);
                        bends.push(Bend {
                            radius,
                            speed,
                            length,
                            width: 2.0 * step,
                            position,
                        });
                    }
                }
            }
            (samples > 0).then(|| (length / samples as f64, bends))
        };
        let (speed_u, bends_u) = measure(true)?;
        let (speed_v, bends_v) = measure(false)?;
        // u か v の向きの長さがない面（線や点につぶれた面）は、測れないとする
        (speed_u > 0.0 && speed_v > 0.0).then_some(Self {
            low,
            spans,
            bends: (bends_u, bends_v),
        })
    }

    /// 許容弦誤差と角度の上限から決まる u・v の刻み（測った点ごとの刻み（[`Bend::step`]）の最小。曲がらなければ
    /// 範囲の幅）
    fn steps(&self, chord_tolerance: f64, max_angle: Angle<f64>) -> (f64, f64) {
        let step = |bends: &[Bend], span: f64| {
            bends
                .iter()
                .filter_map(|bend| bend.step(chord_tolerance, max_angle))
                .fold(span, f64::min)
        };
        (
            step(&self.bends.0, self.spans.0),
            step(&self.bends.1, self.spans.1),
        )
    }

    /// 許容弦誤差と角度の上限から決まる、u・v の向きの場所ごとの刻み（(u か v の値, その値からの刻み) を値の順に）
    ///
    /// 測った格子のその向きの位置ごとに、測った点の刻みの最小をとる（曲がらなければ範囲の幅）。隣り合う 2 つの
    /// 位置の間は、両方の刻みの小さいほうとし、範囲の端から初めの位置まで（最後の位置から端まで）は、その位置の
    /// 刻みとする。刻みの最小は [`BendMeasure::steps`] と同じになる。
    fn local_steps(&self, chord_tolerance: f64, max_angle: Angle<f64>) -> LocalSteps {
        let pieces = |bends: &[Bend], low: f64, span: f64| {
            let mut at = [span; MEASURE_SEGMENTS + 1];
            for bend in bends {
                if let Some(step) = bend.step(chord_tolerance, max_angle) {
                    at[bend.position] = at[bend.position].min(step);
                }
            }
            let width = span / MEASURE_SEGMENTS as f64;
            (0..MEASURE_SEGMENTS)
                .map(|segment| {
                    // 区間の両端の位置（範囲の端の区間は、内側の端の位置だけ）
                    let near = segment.max(1)..=(segment + 1).min(MEASURE_SEGMENTS - 1);
                    (
                        low + width * segment as f64,
                        at[near].iter().copied().fold(span, f64::min),
                    )
                })
                .collect()
        };
        (
            pieces(&self.bends.0, self.low.0, self.spans.0),
            pieces(&self.bends.1, self.low.1, self.spans.1),
        )
    }
}

impl<'a> FaceSurface<'a> {
    fn new(surface: &'a SurfaceRef<f64>, loops: &[Vec<LoopPoint>]) -> Self {
        let (low, high) = loops
            .iter()
            .flatten()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), point| {
                (low.min(point.uv.y()), high.max(point.uv.y()))
            });
        let mut poles = (None, None);
        for pole in surface.poles() {
            // ループのない面（球の全体）は、両側の極を持つ
            if loops.is_empty() || pole <= low {
                poles.0 = poles.0.or(Some(pole));
            }
            if loops.is_empty() || pole >= high {
                poles.1 = Some(pole);
            }
        }
        let cone_radius = match surface {
            SurfaceRef::Cone(cone) => {
                let slope = cone.semi_angle().to_radians().tan();
                loops
                    .iter()
                    .flatten()
                    .map(|point| (cone.radius() + point.uv.y() * slope).abs())
                    .fold(0.0, f64::max)
            }
            _ => 0.0,
        };
        // トーラスの面は、範囲を作った後に決め直す（[`FaceSurface::fit_torus`]）。それまでは 1 周の面と同じにする
        let (torus_u_radius, torus_saddle) = match surface {
            SurfaceRef::Torus(torus) => {
                torus_bend(torus.major_radius(), torus.minor_radius(), None)
            }
            _ => (0.0, false),
        };
        let measure = match surface {
            SurfaceRef::Nurbs(nurbs) if loops.is_empty() => {
                let ((u_min, u_max), (v_min, v_max)) = nurbs.parameter_domain();
                BendMeasure::new(surface, (u_min, v_min), (u_max, v_max))
            }
            // 両方の向きに閉じた回転の面は、穴のループだけの面もあるので、u・v とも 1 周の範囲で測る
            SurfaceRef::Revolution(revolution) if surface.is_closed() => {
                let (Some(u_period), Some(v_period)) = revolution.periods() else {
                    unreachable!("a closed surface of revolution has both periods");
                };
                let (u_start, v_start) = loops
                    .iter()
                    .flatten()
                    .fold((f64::INFINITY, f64::INFINITY), |(u, v), point| {
                        (u.min(point.uv.x()), v.min(point.uv.y()))
                    });
                let domain_start = revolution
                    .curve()
                    .parameter_domain()
                    .map_or(0.0, |(start, _)| start);
                let u_start = if u_start.is_finite() { u_start } else { 0.0 };
                let v_start = if v_start.is_finite() {
                    v_start
                } else {
                    domain_start
                };
                BendMeasure::new(
                    surface,
                    (u_start, v_start),
                    (u_start + u_period, v_start + v_period),
                )
            }
            // 押し出しの面と、v に周期のない回転の面は閉じた曲面でないので、いつもループがある
            SurfaceRef::Nurbs(_) | SurfaceRef::Extrusion(_) | SurfaceRef::Revolution(_) => {
                let (u_low, u_high) = loops
                    .iter()
                    .flatten()
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), point| {
                        (low.min(point.uv.x()), high.max(point.uv.x()))
                    });
                BendMeasure::new(surface, (u_low, low), (u_high, high))
            }
            _ => None,
        };
        Self {
            surface,
            poles,
            cone_radius,
            torus_u_radius,
            torus_saddle,
            measure,
        }
    }
}

impl FaceSurface<'_> {
    /// トーラスの面の刻みを、切れ目を入れた範囲の v の範囲 `v_range`（`None` は範囲の点がない）で決め直し、刻みが
    /// 変わったかを返す（トーラスでない面は変えない）
    ///
    /// ループの点の v の範囲は、v の周期をまわる帯の面などで、面の側と逆の側を囲むことがあるので、範囲の多角形で
    /// 決める。
    fn fit_torus(&mut self, v_range: Option<(f64, f64)>) -> bool {
        let SurfaceRef::Torus(torus) = self.surface else {
            return false;
        };
        let fitted = torus_bend(torus.major_radius(), torus.minor_radius(), v_range);
        let changed = fitted != (self.torus_u_radius, self.torus_saddle);
        (self.torus_u_radius, self.torus_saddle) = fitted;
        changed
    }
}

/// 中心の円の半径 `major`・管の半径 `minor` のトーラスの、v の範囲 `v_range`（面の全体を囲む範囲。`None` は 1 周）
/// の面の、u の向きの離れを決める半径の最大と、鞍の形の所だけとみなすか（設計書 6.3）
///
/// v の所の u の向きの弦は、半径が軸からの距離 `R + r cos v` の円の弦で、曲面の法線の向きの離れは、その円の弓形の
/// 高さの |cos v| 倍になる。半径の最大は、`c = cos v` の 2 次式 `|R + r c| |c|` の、範囲の両端と頂点
/// （`c = −R / 2r`）での値の最大。ガウス曲率は `c (R + r c)` と同じ符号で、この値が正の所の半径は `c (R + r c)`
/// そのもの。`c (R + r c)` は `c` の下に凸の 2 次式なので、範囲の中の最大は両端の値の大きいほうになる。それが、
/// 半径の最大の [`SADDLE_CONVEX_BEND_RATIO`] 倍以下なら、鞍の形の所だけとみなす。
fn torus_bend(major: f64, minor: f64, v_range: Option<(f64, f64)>) -> (f64, bool) {
    let Some((low, high)) = v_range else {
        return ((major + minor).abs(), false);
    };
    let tau = std::f64::consts::TAU;
    let pi = std::f64::consts::PI;
    // 範囲の中の cos v の最小と最大（範囲が 2πk か π + 2πk を含めば、-1 か 1）
    let ends = [low.cos(), high.cos()];
    let mut c_min = ends[0].min(ends[1]);
    let mut c_max = ends[0].max(ends[1]);
    if high - low >= tau || (low / tau).ceil() * tau <= high {
        c_max = 1.0;
    }
    if high - low >= tau || ((low - pi) / tau).ceil() * tau + pi <= high {
        c_min = -1.0;
    }
    let radius = |c: f64| (major + minor * c).abs() * c.abs();
    let vertex = -major / (2.0 * minor);
    let mut u_radius = radius(c_min).max(radius(c_max));
    if minor > 0.0 && (c_min..=c_max).contains(&vertex) {
        u_radius = u_radius.max(radius(vertex));
    }
    let convex = |c: f64| c * (major + minor * c);
    let saddle =
        minor > 0.0 && convex(c_min).max(convex(c_max)) <= u_radius * SADDLE_CONVEX_BEND_RATIO;
    (u_radius, saddle)
}

impl TriangulationSurface for FaceSurface<'_> {
    fn point_at(&self, u: f64, v: f64) -> Option<Point3D<f64>> {
        self.surface.point_at_uv(u, v)
    }

    fn normal_at(&self, u: f64, v: f64) -> Option<Vector3D<f64>> {
        self.surface.normal_at_uv(u, v)
    }

    fn periods(&self) -> (Option<f64>, Option<f64>) {
        self.surface.periods()
    }

    fn poles(&self) -> (Option<f64>, Option<f64>) {
        self.poles
    }

    fn steps(&self, chord_tolerance: f64, max_angle: Angle<f64>) -> (Option<f64>, Option<f64>) {
        let step = |radius: f64| Some(chord_angle_step(radius, chord_tolerance, max_angle));
        match self.surface {
            SurfaceRef::Plane(_) => (None, None),
            SurfaceRef::Nurbs(_) | SurfaceRef::Extrusion(_) | SurfaceRef::Revolution(_) => {
                self.measure.as_ref().map_or((None, None), |measure| {
                    let (u, v) = measure.steps(chord_tolerance, max_angle);
                    (Some(u), Some(v))
                })
            }
            SurfaceRef::Cylinder(cylinder) => (step(cylinder.radius()), None),
            SurfaceRef::Cone(_) => (step(self.cone_radius), None),
            SurfaceRef::Sphere(sphere) => (step(sphere.radius()), step(sphere.radius())),
            SurfaceRef::Torus(torus) => {
                let tolerance = if self.torus_saddle {
                    chord_tolerance * SADDLE_CHORD_TOLERANCE_RATIO
                } else {
                    chord_tolerance
                };
                let step = |radius: f64| Some(chord_angle_step(radius, tolerance, max_angle));
                (step(self.torus_u_radius), step(torus.minor_radius()))
            }
        }
    }

    fn local_steps(&self, chord_tolerance: f64, max_angle: Angle<f64>) -> LocalSteps {
        self.measure
            .as_ref()
            .map_or((Vec::new(), Vec::new()), |measure| {
                measure.local_steps(chord_tolerance, max_angle)
            })
    }
}

#[cfg(test)]
mod tests;
