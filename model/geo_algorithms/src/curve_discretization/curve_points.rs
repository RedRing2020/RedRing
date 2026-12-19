//! 曲線の区間を、許容弦誤差と角度の上限で点に分ける（設計: TRIMMED_FACE_TESSELLATION_DESIGN.md 5.1）
//!
//! 弦（隣り合う点を結ぶ線分）と曲線の離れが許容弦誤差以下になり、隣り合う弦のなす角が角度の上限以下になる
//! ように、区間の両端を含めた点を、パラメータの増える順に返す（曲線そのものが折れる点（ノットで折れる NURBS 曲線）
//! では、そこで隣り合う弦のなす角は上限を超えうる。NURBS 曲線では、隣り合う 2 つの弦の長さの和が、設定の
//! 短い所の長さ（`short_span`）以下の所でも超えうる）。
//!
//! - 直線: 分けない（両端だけ）
//! - 円: 角の刻み `θ(r) = 2 acos(max(1 − ε / r, cos(θmax / 2)))` で等しく分ける
//! - 楕円: 許容弦誤差の刻みを長半径で、角度の上限の刻みを短半径の側（`θmax × 短半径 / 長半径`）で決め、小さいほうで
//!   等しく分ける（長軸の端では、隣り合う弦のなす角が刻みの 長半径 / 短半径 倍になるため）
//! - NURBS 曲線: 区間の中のノット（区間の端にごく近いノットを除く）で分けた後、弦と曲線の離れ（区間を 8 つに分けた 7 点で測る）が許容弦誤差を超えるか、
//!   区間の前半と後半の弦のなす角が上限の半分を超える区間を 2 つに分ける（接線はノットで折れることがあるため、弦で
//!   測る）。その後、隣り合う弦のなす角をつなぎ目で確かめ、超えれば両隣の弦を真ん中で分け、分けた区間も同じ規則で
//!   さらに分ける。角度は、2 つの弦の長さの和が短い所の長さを超える所だけで確かめる（曲線のとがる所では、どこまで
//!   分けても弦のなす角が小さくならず、同じ所に重なる点を作り続けるため、形を見分けなくてよい長さより短い所では
//!   確かめない）。弦と曲線の離れは 7 点で測る目安なので、点と点の間では許容弦誤差をわずかに超えることがある（円・楕円は式で決めるので超えない）

use geo_contracts::{
    Circle3DEvaluation, Circle3DProperties, Ellipse3DEvaluation, Ellipse3DProperties,
    InfiniteLine3DEvaluation, NurbsCurve3DEvaluation, NurbsCurve3DProperties,
};

use crate::{
    Angle, Circle3D, Ellipse3D, InfiniteLine3D, LineSegment3D, LineSegment3DConstructor,
    LineSegment3DDistance, NurbsCurve3D, Point3D, Vector3D,
};

/// 曲線を点に分ける設定
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurveDiscretizationSettings {
    /// 許容弦誤差（弦と曲線の離れの上限。正）
    pub chord_tolerance: f64,
    /// 隣り合う弦のなす角の上限（0 より大きく 180 度より小さい）
    pub max_angle: Angle<f64>,
    /// 1 つの区間から作る点の数の上限
    pub max_points: usize,
    /// 角度の上限で分けない短い所の長さ（隣り合う 2 つの弦の長さの和の上限。0 以上の有限の値。0 なら、どこでも
    /// 角度の上限で分ける。NURBS 曲線だけに使う）
    pub short_span: f64,
}

/// 曲線の上の点（曲線のパラメータと点）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurvePoint {
    pub parameter: f64,
    pub point: Point3D<f64>,
}

/// 曲線を点に分けられない理由
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CurveDiscretizationError {
    /// 設定が正しくない（許容弦誤差が正の有限の値でない、角度の上限が範囲の外、点の数の上限が 2 より小さい）
    InvalidSettings,
    /// 区間が正しくない（有限の値でない、空、NURBS 曲線の定義域の外）
    InvalidRange,
    /// 点の数が上限を超える
    TooManyPoints,
    /// NURBS 曲線を評価できない
    Evaluation,
}

impl std::fmt::Display for CurveDiscretizationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidSettings => "invalid curve discretization settings",
            Self::InvalidRange => "invalid curve range",
            Self::TooManyPoints => "too many points",
            Self::Evaluation => "the curve cannot be evaluated",
        })
    }
}

impl std::error::Error for CurveDiscretizationError {}

/// 区間を点に分けられる曲線
pub trait DiscretizableCurve {
    /// 区間 `range`（パラメータの小さいほうから大きいほう）を、設定 `settings` で点に分ける（両端を含み、パラメータの
    /// 増える順）
    ///
    /// # Errors
    ///
    /// 設定・区間が正しくない、点の数が上限を超える、曲線を評価できないとき。
    fn discretize(
        &self,
        range: (f64, f64),
        settings: &CurveDiscretizationSettings,
    ) -> Result<Vec<CurvePoint>, CurveDiscretizationError>;
}

impl DiscretizableCurve for InfiniteLine3D<f64> {
    fn discretize(
        &self,
        range: (f64, f64),
        settings: &CurveDiscretizationSettings,
    ) -> Result<Vec<CurvePoint>, CurveDiscretizationError> {
        check(range, settings)?;
        Ok([range.0, range.1]
            .into_iter()
            .map(|parameter| CurvePoint {
                parameter,
                point: self.point_at_parameter(parameter),
            })
            .collect())
    }
}

impl DiscretizableCurve for Circle3D<f64> {
    fn discretize(
        &self,
        range: (f64, f64),
        settings: &CurveDiscretizationSettings,
    ) -> Result<Vec<CurvePoint>, CurveDiscretizationError> {
        check(range, settings)?;
        let step = angle_step(self.radius(), settings);
        uniform(range, step, settings, |t| self.point_at_parameter(t))
    }
}

impl DiscretizableCurve for Ellipse3D<f64> {
    fn discretize(
        &self,
        range: (f64, f64),
        settings: &CurveDiscretizationSettings,
    ) -> Result<Vec<CurvePoint>, CurveDiscretizationError> {
        check(range, settings)?;
        let (major, minor) = (self.semi_major_axis(), self.semi_minor_axis());
        let step = angle_step(major, settings).min(settings.max_angle.to_radians() * minor / major);
        uniform(range, step, settings, |t| self.point_at_parameter(t))
    }
}

impl DiscretizableCurve for NurbsCurve3D<f64> {
    fn discretize(
        &self,
        range: (f64, f64),
        settings: &CurveDiscretizationSettings,
    ) -> Result<Vec<CurvePoint>, CurveDiscretizationError> {
        check(range, settings)?;
        let (lower, upper) = self.parameter_domain();
        if range.0 < lower || range.1 > upper {
            return Err(CurveDiscretizationError::InvalidRange);
        }
        let point = |t: f64| {
            self.point_at_parameter(t)
                .ok_or(CurveDiscretizationError::Evaluation)
        };
        // 区間の中のノットで初めに分ける（ノットでは曲線が折れることがあるため）。区間の端にごく近く、その点が端の点と
        // 許容弦誤差以内に重なるノットでは分けない（丸め誤差で区間の端がノットのわずかに外に出ると、幅のほとんどない
        // 小区間ができ、長さのほとんどない弦の角度で分け続けて、同じ所に重なる点を作る。端から離れた所で折れる
        // ノットは、パラメータで端に近くても分ける）
        let margin = (range.1 - range.0) * KNOT_END_MARGIN_FRACTION;
        let ends = (point(range.0)?, point(range.1)?);
        let mut seeds = vec![range.0];
        for &knot in <NurbsCurve3D<f64> as NurbsCurve3DProperties<f64>>::knot_vector(self) {
            if !(knot > range.0 && knot < range.1 && seeds.last().is_some_and(|&last| knot > last))
            {
                continue;
            }
            let near_end = if knot <= range.0 + margin {
                Some(ends.0)
            } else if knot >= range.1 - margin {
                Some(ends.1)
            } else {
                None
            };
            if let Some(end) = near_end
                && point(knot)?.distance_to(end) <= settings.chord_tolerance
            {
                continue;
            }
            seeds.push(knot);
        }
        seeds.push(range.1);
        let mut points = vec![CurvePoint {
            parameter: range.0,
            point: point(range.0)?,
        }];
        for pair in seeds.windows(2) {
            let (start, end) = (pair[0], pair[1]);
            subdivide(
                (start, point(start)?),
                (end, point(end)?),
                settings,
                &point,
                &mut points,
            )?;
        }
        // 区間ごとの確かめは、隣り合う区間の弦のなす角を見ないので、つなぎ目で確かめ、超えれば両隣を分ける（曲線
        // そのものが折れるノットのつなぎ目は除く）
        let corners: Vec<f64> = seeds
            .iter()
            .copied()
            .filter(|&knot| knot > range.0 && knot < range.1)
            .map(|knot| Ok((knot, is_corner(knot, range, settings, &point)?)))
            .collect::<Result<Vec<_>, CurveDiscretizationError>>()?
            .into_iter()
            .filter_map(|(knot, corner)| corner.then_some(knot))
            .collect();
        for _ in 0..MAX_JOINT_PASSES {
            let mut inserted = Vec::new();
            for (index, triple) in points.windows(3).enumerate() {
                let (a, b, c) = (triple[0], triple[1], triple[2]);
                if !corners.contains(&b.parameter)
                    && !is_short(a.point, b.point, c.point, settings)
                    && chord_angle(a.point, b.point, c.point) > settings.max_angle.to_radians()
                {
                    inserted.push(index);
                    inserted.push(index + 1);
                }
            }
            if inserted.is_empty() {
                return Ok(points);
            }
            inserted.dedup();
            // 分ける弦を真ん中で 2 つにし、それぞれを、許容弦誤差（と角度の上限）でさらに分ける（真ん中で分けた区間
            // は、元の区間で測った離れの中に収まるとは限らないため）
            let mut divided = Vec::with_capacity(points.len() + inserted.len());
            divided.push(points[0]);
            let mut next = inserted.iter().peekable();
            for (index, pair) in points.windows(2).enumerate() {
                let (a, b) = (pair[0], pair[1]);
                if next.next_if_eq(&&index).is_none() {
                    if divided.len() >= settings.max_points {
                        return Err(CurveDiscretizationError::TooManyPoints);
                    }
                    divided.push(b);
                    continue;
                }
                let middle = (a.parameter + b.parameter) / 2.0;
                let pm = point(middle)?;
                subdivide(
                    (a.parameter, a.point),
                    (middle, pm),
                    settings,
                    &point,
                    &mut divided,
                )?;
                subdivide(
                    (middle, pm),
                    (b.parameter, b.point),
                    settings,
                    &point,
                    &mut divided,
                )?;
            }
            points = divided;
        }
        Err(CurveDiscretizationError::TooManyPoints)
    }
}

/// NURBS 曲線の区間（始めと終わりのパラメータと点）を、許容弦誤差と角度の上限で分けた点を、`points` に足す（始めの
/// 点は足さず、終わりの点まで足す）
fn subdivide(
    start: (f64, Point3D<f64>),
    end: (f64, Point3D<f64>),
    settings: &CurveDiscretizationSettings,
    point: &impl Fn(f64) -> Result<Point3D<f64>, CurveDiscretizationError>,
    points: &mut Vec<CurvePoint>,
) -> Result<(), CurveDiscretizationError> {
    // 分ける区間（両端のパラメータと点）を、後ろから積む（前から順に取り出す）
    let mut pending = vec![(start.0, start.1, end.0, end.1)];
    while let Some((a, pa, b, pb)) = pending.pop() {
        match split_point(a, pa, b, pb, settings, point)? {
            Some((middle, pm)) => {
                if middle <= a || middle >= b {
                    return Err(CurveDiscretizationError::TooManyPoints);
                }
                pending.push((middle, pm, b, pb));
                pending.push((a, pa, middle, pm));
            }
            None => {
                if points.len() >= settings.max_points {
                    return Err(CurveDiscretizationError::TooManyPoints);
                }
                points.push(CurvePoint {
                    parameter: b,
                    point: pb,
                });
            }
        }
    }
    Ok(())
}

/// 初めに分けないノットの、区間の端からの近さの、区間の幅に対する割合
const KNOT_END_MARGIN_FRACTION: f64 = 1.0e-9;

/// つなぎ目の角度を確かめ直す回数の上限
const MAX_JOINT_PASSES: usize = 32;

/// 弦との離れを測る、区間を分けた点の割合
const CHORD_SAMPLES: [f64; 7] = [0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875];

/// NURBS 曲線の区間 `[a, b]`（両端の点 `pa`・`pb`）を、許容弦誤差か角度の上限で分ける必要があれば、分ける点（中ほどの
/// パラメータと点）を返す
///
/// 弦との離れは、区間を 8 つに分けた 7 点で測る。角度は、前半と後半の弦のなす角を上限の半分と比べる（区間の中で曲線が
/// 向きを変える量の目安。半分と比べると、隣の区間の弦とのなす角も、ほぼ上限に収まる）。前半と後半の弦の長さの和が
/// 設定の短い所の長さ以下なら、角度で分けない。
fn split_point(
    a: f64,
    pa: Point3D<f64>,
    b: f64,
    pb: Point3D<f64>,
    settings: &CurveDiscretizationSettings,
    point: &impl Fn(f64) -> Result<Point3D<f64>, CurveDiscretizationError>,
) -> Result<Option<(f64, Point3D<f64>)>, CurveDiscretizationError> {
    let middle = (a + b) / 2.0;
    let mut pm = None;
    let mut exceeds = false;
    for fraction in CHORD_SAMPLES {
        let inner = point(a + (b - a) * fraction)?;
        if fraction == 0.5 {
            pm = Some(inner);
        }
        if distance_to_segment(inner, pa, pb) > settings.chord_tolerance {
            exceeds = true;
        }
    }
    let pm = match pm {
        Some(pm) => pm,
        None => point(middle)?,
    };
    if exceeds
        || (!is_short(pa, pm, pb, settings)
            && chord_angle(pa, pm, pb) > settings.max_angle.to_radians() / 2.0)
    {
        return Ok(Some((middle, pm)));
    }
    Ok(None)
}

/// ノット `knot` で曲線そのものが折れるか（両側のごく短い弦のなす角が、角度の上限を超えるか）。弦の端は区間
/// `range` の中に収める
fn is_corner(
    knot: f64,
    range: (f64, f64),
    settings: &CurveDiscretizationSettings,
    point: &impl Fn(f64) -> Result<Point3D<f64>, CurveDiscretizationError>,
) -> Result<bool, CurveDiscretizationError> {
    let offset = (range.1 - range.0) * CORNER_PROBE_FRACTION;
    Ok(chord_angle(
        point((knot - offset).max(range.0))?,
        point(knot)?,
        point((knot + offset).min(range.1))?,
    ) > settings.max_angle.to_radians())
}

/// 点 `a` から `b`、`b` から `c` の 2 つの弦の長さの和が、設定の短い所の長さ以下か（角度の上限で分けない所か）
fn is_short(
    a: Point3D<f64>,
    b: Point3D<f64>,
    c: Point3D<f64>,
    settings: &CurveDiscretizationSettings,
) -> bool {
    a.distance_to(b) + b.distance_to(c) <= settings.short_span
}

/// 折れを確かめる短い弦の、区間の幅に対する割合
const CORNER_PROBE_FRACTION: f64 = 1.0e-6;

/// 点 `a` から `b`、`b` から `c` の 2 つの弦のなす角（ラジアン。弦の長さが 0 なら 0）
fn chord_angle(a: Point3D<f64>, b: Point3D<f64>, c: Point3D<f64>) -> f64 {
    let (first, second) = (Vector3D::from_points(a, b), Vector3D::from_points(b, c));
    let lengths = first.length() * second.length();
    if lengths > 0.0 {
        (first.dot(second) / lengths).clamp(-1.0, 1.0).acos()
    } else {
        0.0
    }
}

/// 点 `point` と、`start` から `end` への線分の距離（線分の長さが 0 なら、`start` との距離）
fn distance_to_segment(point: Point3D<f64>, start: Point3D<f64>, end: Point3D<f64>) -> f64 {
    match <LineSegment3D<f64> as LineSegment3DConstructor<f64>>::new(start, end) {
        Some(segment) => segment.distance_to_point(point),
        None => point.distance_to(start),
    }
}

/// 半径 `radius` の円を、許容弦誤差 `chord_tolerance` と、隣り合う弦のなす角の上限 `max_angle` で分ける角の刻み
/// （`2 acos(max(1 − 許容弦誤差 / 半径, cos(上限 / 2)))`。許容弦誤差が半径に比べて大きくても、上限を超えない）
pub fn chord_angle_step(radius: f64, chord_tolerance: f64, max_angle: Angle<f64>) -> f64 {
    let half_max = (max_angle.to_radians() / 2.0).cos();
    2.0 * (1.0 - chord_tolerance / radius).max(half_max).acos()
}

fn angle_step(radius: f64, settings: &CurveDiscretizationSettings) -> f64 {
    chord_angle_step(radius, settings.chord_tolerance, settings.max_angle)
}

/// 区間 `range` を、刻み `step` 以下の等しい幅で分ける
fn uniform(
    range: (f64, f64),
    step: f64,
    settings: &CurveDiscretizationSettings,
    point: impl Fn(f64) -> Point3D<f64>,
) -> Result<Vec<CurvePoint>, CurveDiscretizationError> {
    let segments = ((range.1 - range.0) / step).ceil().max(1.0);
    if !segments.is_finite() || segments + 1.0 > settings.max_points as f64 {
        return Err(CurveDiscretizationError::TooManyPoints);
    }
    let segments = segments as usize;
    Ok((0..=segments)
        .map(|index| {
            let parameter = if index == segments {
                range.1
            } else {
                range.0 + (range.1 - range.0) * (index as f64 / segments as f64)
            };
            CurvePoint {
                parameter,
                point: point(parameter),
            }
        })
        .collect())
}

/// 設定と区間を確かめる
fn check(
    range: (f64, f64),
    settings: &CurveDiscretizationSettings,
) -> Result<(), CurveDiscretizationError> {
    let max_angle = settings.max_angle.to_radians();
    if !(settings.chord_tolerance > 0.0 && settings.chord_tolerance.is_finite())
        || !(max_angle > 0.0 && max_angle < std::f64::consts::PI)
        || settings.max_points < 2
        || !(settings.short_span >= 0.0 && settings.short_span.is_finite())
    {
        return Err(CurveDiscretizationError::InvalidSettings);
    }
    if !(range.0.is_finite() && range.1.is_finite() && range.0 < range.1) {
        return Err(CurveDiscretizationError::InvalidRange);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
