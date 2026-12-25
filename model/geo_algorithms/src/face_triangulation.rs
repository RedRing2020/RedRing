//! トリムした面の (u, v) の範囲を、境界の点をそのまま使って三角形に分ける（設計:
//! TRIMMED_FACE_TESSELLATION_DESIGN.md 5.3・6 章）
//!
//! 1. [`FaceRegion::new`] で、面のループ（(u, v) の点と頂点の番号の並び）から、切れ目を入れた範囲（閉じた多角形の
//!    並び）を作る
//! 2. [`FaceRegion::crossing_edges`] で、多角形の辺どうしが交わらないかを、三角形分割と同じ座標で確かめる（交われば、
//!    呼び出し元が稜線を分け直す）。分け直しても交わる所は、[`FaceRegion::remove_thin_crossings`] で、稜線が接する
//!    所の細い交わりを除ける
//! 3. [`FaceRegion::triangulate`] で、多角形の辺を必ず辺に持つ制約つきのドロネー分割をし、許容弦誤差と刻みで内側に
//!    点を足す
//!
//! 境界の点は、そのまま三角形の頂点にする（境界に点を足さない）。足すのは、切れ目と極の点と、内側の点だけ。

mod blend;
mod center_lines;
mod region;
mod triangulate;

#[cfg(test)]
mod tests;

pub use center_lines::CenterLines;
pub use region::FaceRegion;

/// 曲面の内側に置く格子のマスの対角線の、許容弦誤差から決まる刻みに対する比。マスを分けた三角形の離れを
/// 許容弦誤差の 0.9 倍ほどにし、細分化で点を足さずに済ませる（1 だと離れが許容弦誤差の 2 倍になり、ほぼすべての
/// マスに点を足す）
const GRID_DIAGONAL_TO_STEP_RATIO: f64 = 0.95;

/// 曲面を分けた三角形の法線と、重心での曲面の法線のなす角の上限（度）。曲面に垂直に立つ三角形を見つける。極の
/// 近くでは、許容弦誤差を守る細長い三角形でも 30 度ほど傾くので、それより大きくする
const MAX_TRIANGLE_NORMAL_ANGLE_DEGREES: f64 = 60.0;

use crate::{Angle, Point2D, Point3D, Vector3D};

/// u・v の向きの、場所ごとの刻み（それぞれ、(u か v の値, その値から次の値までの刻み) を値の小さい順に並べたもの）
pub type LocalSteps = (Vec<(f64, f64)>, Vec<(f64, f64)>);

/// 三角形に分ける面が載る曲面
pub trait TriangulationSurface {
    /// パラメータ (u, v) の点（評価できなければ `None`）
    fn point_at(&self, u: f64, v: f64) -> Option<Point3D<f64>>;

    /// パラメータ (u, v) の法線（∂u × ∂v の向き。極などで定まらなければ `None`）
    fn normal_at(&self, u: f64, v: f64) -> Option<Vector3D<f64>>;

    /// u・v の周期（周期のない方向は `None`）
    fn periods(&self) -> (Option<f64>, Option<f64>);

    /// u によらず 1 点になる v（球の極・円錐の頂点・NURBS 曲面の U 方向の縮退点）。小さい側と大きい側（ない側は
    /// `None`）
    fn poles(&self) -> (Option<f64>, Option<f64>);

    /// 許容弦誤差 `chord_tolerance` と角度の上限 `max_angle` から決まる u・v の刻み（刻みで点を足さない方向は
    /// `None`）
    fn steps(&self, chord_tolerance: f64, max_angle: Angle<f64>) -> (Option<f64>, Option<f64>);

    /// u・v の向きの、場所ごとの刻み（(u か v の値, その値から次の値までの刻み) を、値の小さい順に並べたもの。初めの
    /// 刻みは、初めの値より小さい側にも、最後の刻みは、最後の値より大きい側にも使う）。格子の線の間隔を、場所ごとの
    /// 曲がりに合わせるのに使う。空の向きは、[`TriangulationSurface::steps`] の刻みを面の全体に使う
    ///
    /// 刻みの最小は、[`TriangulationSurface::steps`] の刻みと同じにする（三角形分割の座標を、その刻みで決めるため）。
    fn local_steps(&self, _chord_tolerance: f64, _max_angle: Angle<f64>) -> LocalSteps {
        (Vec::new(), Vec::new())
    }
}

/// 面を三角形に分ける設定
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FaceTriangulationSettings {
    /// 許容弦誤差（三角形と曲面の離れの上限。正）
    pub chord_tolerance: f64,
    /// 刻みを決める角度の上限（0 より大きく 180 度より小さい）
    pub max_angle: Angle<f64>,
    /// 1 つの面の頂点の数の上限（内側に点を足す間に届けば、そこで足すのを終える）
    pub max_points: usize,
    /// 内側に点を足す繰り返しの回数の上限（届けば、そこで足すのを終える）
    pub max_passes: usize,
}

impl FaceTriangulationSettings {
    fn check(&self) -> Result<(), FaceTriangulationError> {
        let angle = self.max_angle.to_radians();
        if self.chord_tolerance.is_finite()
            && self.chord_tolerance > 0.0
            && angle > 0.0
            && angle < std::f64::consts::PI
            && self.max_points >= 3
        {
            Ok(())
        } else {
            Err(FaceTriangulationError::InvalidSettings)
        }
    }
}

/// 格子と切れ目・極の線に置く点の、u・v の間隔（刻みのある方向は、正の有限の値でなければ、曲面の値が正しくない
/// とする）
///
/// 間隔は、曲面の刻みに `GRID_DIAGONAL_TO_STEP_RATIO / √2` を掛けた値とする。刻みのままでは、マスの対角線と、
/// 切れ目の辺に接する三角形の内側の離れが許容弦誤差を超え、細分化で点を 1 つずつ足し続けるため
fn checked_steps(
    surface: &impl TriangulationSurface,
    settings: &FaceTriangulationSettings,
) -> Result<(Option<f64>, Option<f64>), FaceTriangulationError> {
    let steps = surface.steps(settings.chord_tolerance, settings.max_angle);
    let valid = |step: Option<f64>| step.is_none_or(|step| step.is_finite() && step > 0.0);
    if valid(steps.0) && valid(steps.1) {
        let ratio = GRID_DIAGONAL_TO_STEP_RATIO * std::f64::consts::FRAC_1_SQRT_2;
        Ok((
            steps.0.map(|step| step * ratio),
            steps.1.map(|step| step * ratio),
        ))
    } else {
        Err(FaceTriangulationError::Evaluation)
    }
}

/// 格子に置く点の、u・v の向きの場所ごとの間隔（[`TriangulationSurface::local_steps`] の刻みに、[`checked_steps`] と
/// 同じ比を掛けた値。刻みが正の有限の値でなければ、曲面の値が正しくないとする）
fn checked_local_steps(
    surface: &impl TriangulationSurface,
    settings: &FaceTriangulationSettings,
) -> Result<LocalSteps, FaceTriangulationError> {
    let (u, v) = surface.local_steps(settings.chord_tolerance, settings.max_angle);
    let ratio = GRID_DIAGONAL_TO_STEP_RATIO * std::f64::consts::FRAC_1_SQRT_2;
    let checked = |pieces: Vec<(f64, f64)>| {
        pieces
            .into_iter()
            .map(|(value, step)| {
                (value.is_finite() && step.is_finite() && step > 0.0)
                    .then_some((value, step * ratio))
                    .ok_or(FaceTriangulationError::Evaluation)
            })
            .collect::<Result<Vec<_>, _>>()
    };
    Ok((checked(u)?, checked(v)?))
}

/// 三角形分割の座標の値（u か v の値 `value` に、倍率 `scale` を掛けた値）
///
/// 絶対値が、三角形分割のクレートが扱える最小の値（`spade::MIN_ALLOWED_VALUE`。2 の −142 乗）より小さい値は、0 に
/// する。0 のはずの u・v が、丸め誤差で 0 にごく近い値になっていると、そのまま渡した三角形分割が点を受け取らない
/// ため。
fn triangulation_coordinate(value: f64, scale: f64) -> f64 {
    let coordinate = value * scale;
    if coordinate.abs() < spade::MIN_ALLOWED_VALUE {
        0.0
    } else {
        coordinate
    }
}

/// 点 `point` と、`start`〜`end` の線分の距離
fn distance_to_segment(point: Point3D<f64>, start: Point3D<f64>, end: Point3D<f64>) -> f64 {
    let along = Vector3D::from_points(start, end);
    let length2 = along.dot(along);
    let t = if length2 > 0.0 {
        (Vector3D::from_points(start, point).dot(along) / length2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let nearest = Point3D::new(
        start.x() + along.x() * t,
        start.y() + along.y() * t,
        start.z() + along.z() * t,
    );
    nearest.distance_to(point)
}

/// ループの点（境界の頂点の番号と (u, v)、3 次元の点）
///
/// 極（`TriangulationSurface::poles`）の上の点は、v を極の値に合わせて渡す（差が
/// `analysis::consts::numerical::POLE_PARAMETER_TOLERANCE` より大きいと、極の点として扱わない）。
///
/// 3 次元の点は、三角形の頂点に使う境界の点（隣の面と同じ点）とする。曲面の (u, v) の点から離れていてよく、三角形の
/// 曲面からの離れは、この点を頂点にして測る。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LoopPoint {
    pub vertex: usize,
    pub uv: Point2D<f64>,
    pub point: Point3D<f64>,
}

/// 三角形の頂点
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum FaceVertex {
    /// 境界の点（ループの点の頂点の番号）
    Boundary(usize),
    /// 足した点（[`FaceTriangulation::added`] の位置）
    Added(usize),
}

/// 足した点
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AddedPoint {
    pub uv: Point2D<f64>,
    pub point: Point3D<f64>,
}

/// 面を三角形に分けた結果
#[derive(Debug, Clone, PartialEq)]
pub struct FaceTriangulation {
    /// 足した点（切れ目・極・内側の点）
    pub added: Vec<AddedPoint>,
    /// 三角形（(u, v) で反時計回り）。極でつぶれる三角形は含めない
    pub triangles: Vec<[FaceVertex; 3]>,
    /// 内側に点を足すのを、上限で終えた理由（頂点の数の上限なら `TooManyPoints`、繰り返しの回数の上限か、足す点が
    /// 既にある点で点を足しても変わらない三角形が残ったなら `NotConverged`。許容弦誤差と法線の角の上限を守るまで
    /// 足し終えていれば `None`）
    ///
    /// 上限で終えた三角形は、範囲の全体を覆うが、許容弦誤差か法線の角の上限を超える三角形（曲面に垂直に立つ
    /// 三角形を含む）が残りうる。
    pub stopped_by: Option<FaceTriangulationError>,
    /// 境界から来た離れを受け入れた三角形があるか（曲面からの離れが許容弦誤差を超えるが、境界の点・辺の曲面からの
    /// 離れより小さくできないので、点を足さずに受け入れた三角形）
    ///
    /// その三角形は、境界の点の離れに許容弦誤差を足した程度まで、曲面から離れうる。
    pub boundary_deviation_accepted: bool,
}

/// 面を三角形に分けられない理由
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaceTriangulationError {
    /// 設定が正しくない（許容弦誤差が正の有限の値でない、角度の上限が範囲の外、頂点の数の上限が 3 より小さい）
    InvalidSettings,
    /// ループが正しくない（有限の値でない、周期をまわらないループの点が 3 つより少ない）
    InvalidLoops,
    /// 扱えないループの組（周期を 2 回以上まわる、u と v の両方にまわる、外側のループが決まらないなど）
    UnsupportedLoops,
    /// 穴を避けて切れ目を置けない
    NoCut,
    /// 多角形の辺どうしが交わる
    Crossing,
    /// 曲面を評価できない（点が有限の値でない、刻みが正の有限の値でない）
    Evaluation,
    /// 頂点の数が上限を超える（境界の点だけで超えれば、三角形に分けられない。内側に点を足す間に届けば、そこまでの
    /// 三角形を返す）
    TooManyPoints,
    /// 繰り返しの回数の上限までに、許容弦誤差と刻みを守れない（そこまでの三角形を返す）
    NotConverged,
}

impl std::fmt::Display for FaceTriangulationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidSettings => "invalid face triangulation settings",
            Self::InvalidLoops => "invalid face loops",
            Self::UnsupportedLoops => "unsupported face loops",
            Self::NoCut => "no cut avoids the holes",
            Self::Crossing => "the face loops cross",
            Self::Evaluation => "the surface cannot be evaluated",
            Self::TooManyPoints => "too many points",
            Self::NotConverged => "the refinement does not converge",
        })
    }
}

impl std::error::Error for FaceTriangulationError {}
