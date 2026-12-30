//! 切れ目を入れた範囲（設計書 5.3）と、多角形の辺の交わりの確かめ（6.1）
//!
//! 周期的な曲面では、ループの点を、隣り合う点の差が周期の半分以下になるようにつなげ直し（極の線の上では、範囲が
//! 左に来る向き）、ループが u・v の周期を何回まわるか（巻き数）を数える。周期をまわるループのある面と、ループが穴
//! だけの閉じた曲面の面は、ループの既にある点（と極）を結ぶ切れ目で、閉じた多角形にする。切れ目の上には、切れ目の
//! 向きの刻みで点を置き、左右で同じ頂点にする。v の向きにまわるループ（トーラスの管のまわり）は、u と v を入れ
//! 替えて同じように扱う。

use std::collections::{HashMap, HashSet};

use analysis::consts::numerical::POLE_PARAMETER_TOLERANCE;
use geo_contracts::default_parallel_cross_error_tolerance;

use super::{
    FaceTriangulationError, FaceTriangulationSettings, FaceVertex, LoopPoint, TriangulationSurface,
    distance_to_segment,
};
use crate::{Point2D, Point3D};

/// 三角形分割の座標にするために、u・v に掛ける値（格子の間隔 `steps` の逆数）
///
/// 三角形分割の座標は、格子のマスが正方形になる座標とする。格子の間隔は、その向きの曲がりで許容弦誤差を守る幅
/// なので、この座標の上の長さは、u・v のどちらの向きでも、曲面からの離れやすさを表す。曲面の上の長さに合わせた
/// 座標では、格子のマスが細長くなる曲面（u と v の曲がりの違う曲面）で、足した点が格子の列を飛ばしてつながり、
/// その辺に足した点が次の列を飛ばす辺を作って、足す点が 1 列ずつ進む。
///
/// 刻みのない向き（その向きにまっすぐな曲面）は、範囲の多角形 `polygons` のその向きの幅を間隔とみなす（まっすぐな
/// 向きは、範囲の端から端までを 1 つの辺で渡せる）。どちらの向きにも刻みがなければ（平面）、(u, v) のままとする。
fn triangulation_scale(
    polygons: &[Vec<RegionPoint>],
    steps: (Option<f64>, Option<f64>),
) -> (f64, f64) {
    if steps == (None, None) {
        return (1.0, 1.0);
    }
    let span = |coordinate: fn(&RegionPoint) -> f64| {
        let (low, high) = polygons
            .iter()
            .flatten()
            .map(coordinate)
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), value| {
                (low.min(value), high.max(value))
            });
        high - low
    };
    let scale = |step: Option<f64>, coordinate: fn(&RegionPoint) -> f64| {
        let spacing = step.unwrap_or_else(|| span(coordinate));
        // 幅のない範囲は三角形にならないので、倍率は何でもよい
        if spacing > 0.0 { 1.0 / spacing } else { 1.0 }
    };
    (
        scale(steps.0, |point| point.uv.x()),
        scale(steps.1, |point| point.uv.y()),
    )
}

/// 細い交わりの部分の幅を求めるときに、法線と 3 次元の点を測る点の数の上限
const MAX_WIDTH_SAMPLES: usize = 100_000;

/// 細い交わりの部分の幅を両側の距離で測るときの、点の数の 2 乗の上限（距離を求める点と辺の組の数の程度）
const MAX_SIDE_DISTANCE_PAIRS: usize = 10_000_000;

/// 同じ境界の頂点の 2 つの (u, v) を、同じ位置とみなす三角形分割の座標の差の上限（u・v のそれぞれ。格子の刻みが 1）
const SAME_VERTEX_POSITION_TOLERANCE: f64 = 1.0e-9;

/// 同じ 2 つの頂点の間を行って戻る辺の、行きと帰りの端の (u, v) を、同じとみなす差
///
/// 行きと帰りの (u, v) は、同じ稜線を 2 つの使用のパラメータ曲線で別々に求めるので、丸め誤差だけ違う。
const RETRACED_EDGE_TOLERANCE: f64 = 1.0e-9;

/// 範囲の多角形 `polygons` の、同じ境界の頂点の点のうち、三角形分割の座標（倍率 `scale`）で
/// [`SAME_VERTEX_POSITION_TOLERANCE`] 以内の違う (u, v) にある点を、その頂点の先に出た点の (u, v) にそろえる
///
/// ループが同じ頂点を 2 回通る面（穴の角に、小さな四角の穴が頂点で接する形など）では、頂点の (u, v) を、その頂点
/// から始まる 2 つの稜線の使用のパラメータ曲線で別々に求めるので、丸め誤差だけ違う。違う位置のままでは、その頂点に
/// 集まる辺が、端の点を共有せずに交わるか接する。周期の分だけ違う点（継ぎ目の左右）と、極の線の上で u の違う点は、
/// 離れているのでそろえない。そろえて同じ点が続けば、1 つにする。
fn same_vertex_positions(
    polygons: Vec<Vec<RegionPoint>>,
    scale: (f64, f64),
) -> Vec<Vec<RegionPoint>> {
    let position = |uv: Point2D<f64>| {
        (
            super::triangulation_coordinate(uv.x(), scale.0),
            super::triangulation_coordinate(uv.y(), scale.1),
        )
    };
    // 先に出た点（出た順の番号と (u, v)。違う位置ごとに 1 つ）
    type Seen = Vec<(usize, Point2D<f64>)>;
    let cell = |value: f64| (value / SAME_VERTEX_POSITION_TOLERANCE).floor() as i64;
    // 頂点と、三角形分割の座標を許容差の幅で区切ったマスごとの、先に出た点。隣のマスまで見れば、許容差の内の点は
    // すべて見つかる（極の線の上の点のように、同じ頂点の点が多くても、先に出たすべての点と比べない）
    let mut seen: HashMap<(usize, i64, i64), Seen> = HashMap::new();
    let mut order = 0;
    polygons
        .into_iter()
        .map(|polygon| {
            let polygon = polygon
                .into_iter()
                .map(|point| {
                    let FaceVertex::Boundary(vertex) = point.vertex else {
                        return point;
                    };
                    let (a, b) = position(point.uv);
                    let (cell_a, cell_b) = (cell(a), cell(b));
                    let same = (cell_a.saturating_sub(1)..=cell_a.saturating_add(1))
                        .flat_map(|i| {
                            (cell_b.saturating_sub(1)..=cell_b.saturating_add(1))
                                .map(move |j| (i, j))
                        })
                        .filter_map(|(i, j)| seen.get(&(vertex, i, j)))
                        .flatten()
                        .filter(|&&(_, uv)| {
                            let (c, d) = position(uv);
                            (a - c).abs() <= SAME_VERTEX_POSITION_TOLERANCE
                                && (b - d).abs() <= SAME_VERTEX_POSITION_TOLERANCE
                        })
                        .min_by_key(|&&(order, _)| order)
                        .map(|&(_, uv)| uv);
                    match same {
                        Some(uv) => RegionPoint { uv, ..point },
                        None => {
                            seen.entry((vertex, cell_a, cell_b))
                                .or_default()
                                .push((order, point.uv));
                            order += 1;
                            point
                        }
                    }
                })
                .collect();
            without_repeats(polygon)
        })
        .collect()
}

/// 範囲の多角形の点
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct RegionPoint {
    pub(super) vertex: FaceVertex,
    pub(super) uv: Point2D<f64>,
}

/// 切れ目を入れた範囲（閉じた多角形の並び。どの多角形も最後の点から最初の点へ閉じる）
#[derive(Debug, Clone, PartialEq)]
pub struct FaceRegion {
    pub(super) polygons: Vec<Vec<RegionPoint>>,
    /// 足した点（切れ目・極）の (u, v)。`FaceVertex::Added` の番号の順
    pub(super) added: Vec<Point2D<f64>>,
    /// 三角形分割の座標にするために、u・v に掛ける値（範囲を作ったときの設定の、格子の間隔の逆数）
    pub(super) scale: (f64, f64),
    /// 境界の点の 3 次元の点（ループの点の頂点の番号から）
    pub(super) boundary_points: HashMap<usize, Point3D<f64>>,
}

impl FaceRegion {
    /// 面のループ `loops`（それぞれ、同じ点を最後に繰り返さない点の並び）から、切れ目を入れた範囲を作る
    ///
    /// # Errors
    ///
    /// 設定・ループが正しくない、扱えないループの組、穴を避けて切れ目を置けない、曲面の刻みが正しくないとき。
    pub fn new(
        loops: &[Vec<LoopPoint>],
        surface: &impl TriangulationSurface,
        settings: &FaceTriangulationSettings,
    ) -> Result<Self, FaceTriangulationError> {
        settings.check()?;
        let periods = surface.periods();
        let poles = surface.poles();
        let rings = loops
            .iter()
            .map(|points| Ring::unwrap(points, periods, poles))
            .collect::<Result<Vec<_>, _>>()?;
        let rings: Vec<Ring> = rings
            .into_iter()
            .flat_map(|ring| ring.without_retraced_edges(periods))
            .collect();
        // 行って戻る辺だけのループは範囲を囲まない。ほかのループがなければ、範囲が決まらない
        if rings.is_empty() && !loops.is_empty() {
            return Err(FaceTriangulationError::InvalidLoops);
        }
        let unsupported = rings.iter().any(|ring| {
            let (wu, wv) = ring.winding;
            wu.abs() > 1 || wv.abs() > 1 || (wu != 0 && wv != 0)
        });
        let swap = rings.iter().any(|ring| ring.winding.1 != 0);
        if unsupported || (swap && rings.iter().any(|ring| ring.winding.0 != 0)) {
            return Err(FaceTriangulationError::UnsupportedLoops);
        }
        let swapped = |pair: (Option<f64>, Option<f64>)| {
            if swap { (pair.1, pair.0) } else { pair }
        };
        let steps = super::checked_steps(surface, settings)?;
        let mut builder = Builder {
            swap,
            periods: swapped(periods),
            poles: if swap { (None, None) } else { poles },
            steps: swapped(steps),
            max_points: settings.max_points,
            added: Vec::new(),
        };
        let (wrapping, holes): (Vec<Ring>, Vec<Ring>) = rings
            .into_iter()
            .map(|ring| ring.into_frame(swap))
            .partition(|ring| ring.winding != (0, 0));
        let polygons = match wrapping.as_slice() {
            [] => builder.without_wrapping(holes)?,
            [ring] => builder.cap(ring, holes)?,
            [first, second] => builder.band(first, second, holes)?,
            _ => return Err(FaceTriangulationError::UnsupportedLoops),
        };
        let polygons: Vec<Vec<RegionPoint>> = polygons
            .iter()
            .map(|polygon| {
                Ok(builder
                    .split_pole_lines(polygon)?
                    .into_iter()
                    .map(|point| RegionPoint {
                        vertex: point.vertex,
                        uv: builder.to_uv(point.a, point.b),
                    })
                    .collect())
            })
            .collect::<Result<_, FaceTriangulationError>>()?;
        let scale = triangulation_scale(&polygons, steps);
        if !(scale.0.is_finite() && scale.1.is_finite()) {
            // 刻みが小さすぎて、逆数が有限の値にならない
            return Err(FaceTriangulationError::Evaluation);
        }
        let polygons = same_vertex_positions(polygons, scale);
        let boundary_points = loops
            .iter()
            .flatten()
            .map(|point| (point.vertex, point.point))
            .collect();
        Ok(Self {
            polygons,
            added: builder.added,
            scale,
            boundary_points,
        })
    }

    /// 範囲の多角形の点の v の最小と最大（点がなければ `None`）
    pub fn v_range(&self) -> Option<(f64, f64)> {
        let (low, high) = self
            .polygons
            .iter()
            .flatten()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), point| {
                (low.min(point.uv.y()), high.max(point.uv.y()))
            });
        (low <= high).then_some((low, high))
    }

    /// 多角形の辺どうしが交わるか（両端が境界の点の辺のほか、切れ目・極の線と、交わりで分けた辺も含む）
    ///
    /// 交わるかは、[`FaceRegion::crossing_edges`] と同じに決める。
    pub fn has_crossings(&self) -> bool {
        find_crossing(&self.edges(), |_, _| Some(())).is_some()
    }

    /// 交わる多角形の辺のうち、両端が境界の点の辺（頂点の番号の組）
    ///
    /// 辺どうしが端の点のほかで交わるか接すれば、交わるとする。三角形分割と同じ座標（格子の間隔で割った (u, v)）と、
    /// 丸め誤差に強い向きの判定で確かめる。呼び出し元は、その辺を含む稜線を分け直して、範囲を作り直す。
    pub fn crossing_edges(&self) -> Vec<[usize; 2]> {
        let edges = self.edges();
        let mut crossing = vec![false; edges.len()];
        find_crossing(&edges, |first, second| {
            crossing[first] = true;
            crossing[second] = true;
            None::<()>
        });
        let mut result: Vec<[usize; 2]> = edges
            .iter()
            .zip(crossing)
            .filter(|(_, crossing)| *crossing)
            .filter_map(|(edge, _)| match edge.vertices {
                [FaceVertex::Boundary(from), FaceVertex::Boundary(to)] => Some([from, to]),
                _ => None,
            })
            .collect();
        result.sort_unstable();
        result.dedup();
        result
    }

    /// 同じ多角形の辺どうしが交わる所で、多角形を交わる点で 2 つに分け、面の外に出た細い部分を捨てる
    ///
    /// 面の 2 本の稜線が接する所（細い先で頂点に集まる、途中でくびれる）では、稜線が許容誤差の中でずれ、点の間を
    /// 直線とみなした多角形が交わる。交わる点で多角形をつなぎ替えると、2 つの部分に分かれる。
    ///
    /// - 両方が元の多角形と同じ向きなら、くびれの左右なので、両方を残す（範囲は変わらない）
    /// - 片方が逆の向きか面積がなければ、面の外に出た部分なので、平均の幅（3 次元の面積の 2 倍を周の長さで割った
    ///   値）が、交わる 2 本の辺の端の点（4 点）を `max_width` に渡して得る上限以下なら捨てる
    ///
    /// 外側のループと穴のループが、稜線の許容誤差の中で近づいて交わる所は、向きの違う 2 つの多角形を交わる点で 1 つに
    /// つなぎ（[`FaceRegion::join_at_crossing`]）、残りの交わりを同じ多角形の交わりとして分ける。
    ///
    /// 交わる点は、足した点として、残す部分に入れる。幅が広い・交わる点が決まらない（辺が平行）交わりと、向きの
    /// 同じ多角形（穴どうし）の辺の交わりと、つなぐと面積が 0 以下になる（穴の方が大きいか、同じ大きさ）多角形の交わりは、そのまま残す（[`FaceRegion::crossing_edges`] が返す）。捨てる部分の
    /// 中でまだ辺が交わる交わりは、ほかの交わりで多角形を分けた後に確かめ直し、そのときも中で交われば残す。捨てた部分の境界の点は、
    /// この面の三角形の頂点にならない（隣の面とは、捨てた部分の幅の程度で離れる）。
    pub fn remove_thin_crossings(
        &mut self,
        surface: &impl TriangulationSurface,
        max_width: impl Fn([FaceVertex; 4]) -> f64,
    ) {
        // 分けなかった組（多角形を分けるまで、確かめ直さない）
        let mut kept: HashSet<[[FaceVertex; 2]; 2]> = HashSet::new();
        let limit = self.polygons.iter().map(Vec::len).sum::<usize>();
        let mut splits = 0;
        loop {
            let edges = self.edges();
            let areas: Vec<f64> = self
                .polygons
                .iter()
                .map(|polygon| self.signed_area(polygon))
                .collect();
            let found = find_crossing(&edges, |first, second| {
                let (first, second) = (first.min(second), first.max(second));
                let pair = [edges[first].vertices, edges[second].vertices];
                // 多角形の点の並びが変わっても、同じ 2 本の辺の組は同じ組とする
                let key = [pair[0].min(pair[1]), pair[0].max(pair[1])];
                let polygons = (edges[first].polygon, edges[second].polygon);
                // 範囲は多角形の左にあるので、外側のループは正、穴は負の面積。つないだ面積が 0 以下（穴の方が大きいか、
                // 同じ大きさ）なら、分けた部分のどちらが面の外に出た部分か決まらないので、つながない
                let (one, other) = (areas[polygons.0], areas[polygons.1]);
                let handled = polygons.0 == polygons.1 || (one * other < 0.0 && one + other > 0.0);
                (handled && !kept.contains(&key)).then_some((first, second, pair, key))
            });
            let Some((first, second, pair, key)) = found else {
                return;
            };
            let [[a, b], [c, d]] = pair;
            let max_width = max_width([a, b, c, d]);
            let changed = if edges[first].polygon == edges[second].polygon {
                self.split_at_crossing(&edges[first], &edges[second], surface, max_width)
            } else {
                self.join_at_crossing(&edges[first], &edges[second])
            };
            if changed {
                // 形が変わったので、分けなかった組も確かめ直す（捨てる部分の中の交わりを分けた後は、捨てられる
                // ことがある）
                kept.clear();
                splits += 1;
                if splits >= limit {
                    return;
                }
            } else {
                kept.insert(key);
            }
        }
    }

    /// 同じ多角形の辺 `first` と `second`（`first` が前）の交わる点で多角形を分け、くびれの左右なら両方を残し、面の外
    /// に出た細い部分なら捨てる（分けたか）
    ///
    /// 一方の辺の端の点が、もう一方の辺の上にある（辺が点で接する）ときは、その端の点で分ける（同じ位置に足した点を
    /// 作ると、三角形分割で同じ位置の違う点になるため）。
    fn split_at_crossing(
        &mut self,
        first: &Edge,
        second: &Edge,
        surface: &impl TriangulationSurface,
        max_width: f64,
    ) -> bool {
        let segments = ((first.from, first.to), (second.from, second.to));
        let polygon = &self.polygons[first.polygon];
        let next = |index: usize| (index + 1) % polygon.len();
        let ends = [
            first.index,
            next(first.index),
            second.index,
            next(second.index),
        ];
        // 端の点の接触は、向きの判定で決める（ほぼ平行な辺でも、交わる点を求めずに分けられる）
        let point = match end_on_other(segments.0, segments.1) {
            Some(end) => polygon[ends[end]],
            None => {
                let Some(crossing) = intersection(segments.0, segments.1) else {
                    return false;
                };
                RegionPoint {
                    vertex: FaceVertex::Added(self.added.len()),
                    uv: Point2D::new(crossing.0 / self.scale.0, crossing.1 / self.scale.1),
                }
            }
        };
        // 交わる点から、first の終わりの点から second の始めの点までを通って、交わる点に戻る部分と、残りの部分
        // 端の点で分けたときは、その点が続けて 2 回並ぶので、1 つにする
        let inner = without_repeats(
            std::iter::once(point)
                .chain(polygon[first.index + 1..=second.index].iter().copied())
                .collect(),
        );
        let outer = without_repeats(
            std::iter::once(point)
                .chain(polygon[second.index + 1..].iter().copied())
                .chain(polygon[..=first.index].iter().copied())
                .collect(),
        );
        let area = self.signed_area(polygon);
        let (inner_area, outer_area) = (self.signed_area(&inner), self.signed_area(&outer));
        match (inner_area * area, outer_area * area) {
            // くびれた所で、面が 2 つの部分に分かれる（両方を残す。範囲は変わらない）
            (inner_sign, outer_sign) if inner_sign > 0.0 && outer_sign > 0.0 => {
                self.polygons[first.polygon] = outer;
                self.polygons.push(inner);
            }
            (inner_sign, outer_sign) => {
                // 逆の向きか、面積のない（点が 1 つの線の上に並ぶ）方を捨てる
                let (removed, rest) = match (inner_sign <= 0.0, outer_sign <= 0.0) {
                    (true, false) => (inner, outer),
                    (false, true) => (outer, inner),
                    _ => return false,
                };
                // 捨てる部分の中でまだ辺が交わると、向きの違う部分の面積が打ち消し合い、幅を小さく見る
                if find_crossing(
                    &self.polygon_edges(first.polygon, &removed),
                    |_, _| Some(()),
                )
                .is_some()
                {
                    return false;
                }
                if !self
                    .mean_width(&removed, surface)
                    .is_some_and(|width| width <= max_width)
                {
                    return false;
                }
                self.polygons[first.polygon] = rest;
            }
        }
        if matches!(point.vertex, FaceVertex::Added(_)) {
            self.added.push(point.uv);
        }
        true
    }

    /// 向きの違う 2 つの多角形の辺 `first` と `second` の交わる点で、2 つの多角形を 1 つにつなぐ（つないだか）
    ///
    /// 交わる点から `first` の多角形を 1 周して交わる点に戻り、続けて `second` の多角形を 1 周する多角形にする
    /// （交わる点で自分に接する。符号つきの面積は 2 つの和）。外側のループと穴のループ（向きが違う）が交われば、交わる
    /// 点は偶数あるので、つないだ多角形の中に、残りの交わりが同じ多角形の辺の交わりとして残る。それを
    /// [`FaceRegion::split_at_crossing`] で分けると、面の部分と、穴のうち外側のループの外に出た部分（逆の向き）に分かれ、
    /// 後の方が細ければ捨てる。交わる点の足し方は、[`FaceRegion::split_at_crossing`] と同じ。
    ///
    /// 一方の辺の端の点が、もう一方の辺の上にある（辺が点で接する）ときと、2 つの多角形が同じ位置の点を持つときと、
    /// 交わる点がどちらかの多角形の点と同じ位置のときは、つながない。同じ位置の点は、つないだ多角形の中で交わりと
    /// みなさないので、その点で外に出た部分の幅を確かめずに残すため。外側のループと穴が交われば、ほかの交わる点で
    /// つなぎ、辺が点で接する所は同じ多角形の交わりとして分ける。
    fn join_at_crossing(&mut self, first: &Edge, second: &Edge) -> bool {
        let segments = ((first.from, first.to), (second.from, second.to));
        if end_on_other(segments.0, segments.1).is_some() {
            return false;
        }
        let position = |point: &RegionPoint| {
            // −0 と 0 を同じ位置にする（辺の交わりは、座標を == で比べる）
            let (u, v) = self.position(point.uv);
            ((u + 0.0).to_bits(), (v + 0.0).to_bits())
        };
        let mut positions: HashSet<(u64, u64)> =
            self.polygons[first.polygon].iter().map(position).collect();
        let others: Vec<(u64, u64)> = self.polygons[second.polygon].iter().map(position).collect();
        if others.iter().any(|other| positions.contains(other)) {
            return false;
        }
        positions.extend(others);
        let Some(crossing) = intersection(segments.0, segments.1) else {
            return false;
        };
        let point = RegionPoint {
            vertex: FaceVertex::Added(self.added.len()),
            uv: Point2D::new(crossing.0 / self.scale.0, crossing.1 / self.scale.1),
        };
        if positions.contains(&position(&point)) {
            return false;
        }
        let (one, other) = (
            &self.polygons[first.polygon],
            &self.polygons[second.polygon],
        );
        let joined = without_repeats(
            std::iter::once(point)
                .chain(one[first.index + 1..].iter().copied())
                .chain(one[..=first.index].iter().copied())
                .chain(std::iter::once(point))
                .chain(other[second.index + 1..].iter().copied())
                .chain(other[..=second.index].iter().copied())
                .collect(),
        );
        let (kept, removed) = (
            first.polygon.min(second.polygon),
            first.polygon.max(second.polygon),
        );
        self.polygons[kept] = joined;
        self.polygons.remove(removed);
        self.added.push(point.uv);
        true
    }

    /// 多角形の、三角形分割の座標での符号つきの面積（反時計回りが正）。座標の大きさで丸め落ちないように、最初の点
    /// からの差で求める
    fn signed_area(&self, polygon: &[RegionPoint]) -> f64 {
        let Some(first) = polygon.first() else {
            return 0.0;
        };
        let origin = self.position(first.uv);
        let position = |point: &RegionPoint| {
            let (x, y) = self.position(point.uv);
            (x - origin.0, y - origin.1)
        };
        (0..polygon.len())
            .map(|index| {
                let (a, b) = (
                    position(&polygon[index]),
                    position(&polygon[(index + 1) % polygon.len()]),
                );
                a.0 * b.1 - a.1 * b.0
            })
            .sum::<f64>()
            / 2.0
    }

    /// 多角形の 3 次元の平均の幅（面積の 2 倍を周の長さで割った値）。三角形分割の座標での平均の幅が 1（格子の刻み
    /// 1 つ）より大きい、点を曲面に写せない、点の法線が決まらない多角形は `None`（幅を小さく見ずには決められない）
    ///
    /// 法線の向きが最初の点の法線から直角以上に変わる多角形（曲がった面に沿って長く続く細い部分）は、面積からは幅を
    /// 決められないので、両側の距離で測る幅（[`side_width`]）とする
    ///
    /// 法線は、多角形の点、三角形分割の座標で 1 より長い辺を長さ 1 以下に等しく分けた点（3 次元の点もここで測る）
    /// と、多角形の内側の格子の点（三角形分割の座標が整数の点）で測る。多角形のどの点も、測る点から格子の刻み 2 つ
    /// 程度の内にある（内側の点は、4 隅が多角形の内側の格子のマスにあるか、多角形の辺から刻み √2 以内にある）ので、
    /// 測る点の間で曲面が曲がらないと言える（格子の刻みは、その向きの曲がりで許容弦誤差と法線の角の上限を守る幅）。
    /// 刻みのない向きは、三角形分割の座標で範囲の全体が 1 なので、その向きには分けない。測る点が
    /// [`MAX_WIDTH_SAMPLES`] を超える多角形も `None`
    ///
    /// 面積は、辺の上の測る点の 3 次元の多角形の面積ベクトルの長さを、測る点の法線と最初の点の法線のなす角の最大 θ
    /// の cos で割った値とする。曲がった面の上の多角形では、面積ベクトルの和の、向きの違う部分が打ち消し合う。面積ベクトルの和の
    /// 長さは、最初の点の法線の向きの成分より短くなく、その成分は、法線が θ 以内で変わる面の面積の cos θ 倍より
    /// 小さくないので、cos θ で割った値は、面積より小さくならない（法線は測る点でだけ測る）。点の間の小さな凹凸は、
    /// 面積ベクトルの和で打ち消し合ったままにする（凹凸を足し合わせると、細い部分の面積を大きく見るため）。
    fn mean_width(
        &self,
        polygon: &[RegionPoint],
        surface: &impl TriangulationSurface,
    ) -> Option<f64> {
        let flat_lengths: Vec<f64> = (0..polygon.len())
            .map(|index| {
                let (a, b) = (
                    self.position(polygon[index].uv),
                    self.position(polygon[(index + 1) % polygon.len()].uv),
                );
                (b.0 - a.0).hypot(b.1 - a.1)
            })
            .collect();
        let flat_width = 2.0 * self.signed_area(polygon).abs() / flat_lengths.iter().sum::<f64>();
        if flat_width.is_nan() || flat_width > 1.0 {
            return None;
        }
        // 測る点の (u, v) と、多角形の点なら 3 次元の点を写す前の点
        let mut samples: Vec<(Point2D<f64>, Option<RegionPoint>)> = Vec::new();
        for (index, &length) in flat_lengths.iter().enumerate() {
            let (a, b) = (polygon[index], polygon[(index + 1) % polygon.len()]);
            let count = length.ceil().max(1.0);
            if !(count.is_finite() && samples.len() as f64 + count <= MAX_WIDTH_SAMPLES as f64) {
                return None;
            }
            samples.push((a.uv, Some(a)));
            for step in 1..count as usize {
                let t = step as f64 / count;
                samples.push((
                    Point2D::new(
                        a.uv.x() + (b.uv.x() - a.uv.x()) * t,
                        a.uv.y() + (b.uv.y() - a.uv.y()) * t,
                    ),
                    None,
                ));
            }
        }
        let points = samples
            .iter()
            .map(|&(uv, point)| match point.map(|point| point.vertex) {
                Some(FaceVertex::Boundary(vertex)) => self.boundary_points.get(&vertex).copied(),
                _ => surface.point_at(uv.x(), uv.y()),
            })
            .collect::<Option<Vec<Point3D<f64>>>>()?;
        let inside = self.grid_points_inside(polygon, MAX_WIDTH_SAMPLES - samples.len())?;
        let normals = samples
            .iter()
            .map(|&(uv, _)| uv)
            .chain(inside)
            .map(|uv| {
                let normal = surface.normal_at(uv.x(), uv.y())?;
                let length = normal.length();
                (length.is_finite() && length > 0.0).then(|| normal * (1.0 / length))
            })
            .collect::<Option<Vec<crate::Vector3D<f64>>>>()?;
        let cos = normals
            .iter()
            .map(|normal| normal.dot(normals[0]))
            .fold(1.0_f64, f64::min);
        if cos <= 0.0 {
            let flat: Vec<Point3D<f64>> = samples
                .iter()
                .map(|&(uv, _)| {
                    let (x, y) = self.position(uv);
                    Point3D::new(x, y, 0.0)
                })
                .collect();
            return side_width(&points, &flat);
        }
        let origin = points[0];
        let mut area = crate::Vector3D::new(0.0, 0.0, 0.0);
        let mut perimeter = 0.0;
        for index in 0..points.len() {
            let (a, b) = (points[index], points[(index + 1) % points.len()]);
            area = area + (a - origin).cross(b - origin);
            perimeter += a.distance_to(b);
        }
        let width = if perimeter > 0.0 {
            area.length() / cos / perimeter
        } else {
            0.0
        };
        width.is_finite().then_some(width)
    }

    /// 多角形の内側の、三角形分割の座標が整数の点の (u, v)。`limit` 個を超えれば `None`
    fn grid_points_inside(
        &self,
        polygon: &[RegionPoint],
        limit: usize,
    ) -> Option<Vec<Point2D<f64>>> {
        let positions: Vec<(f64, f64)> = polygon
            .iter()
            .map(|point| self.position(point.uv))
            .collect();
        let (low, high) = positions
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), point| {
                (low.min(point.1), high.max(point.1))
            });
        let rows = (low.ceil(), high.floor());
        if !(rows.0.is_finite() && rows.1.is_finite()) || rows.1 - rows.0 > limit as f64 {
            return None;
        }
        let mut points = Vec::new();
        let mut row = rows.0;
        while row <= rows.1 {
            // 行の直線と辺の交わる点の u（下の端を含み、上の端を含まない）を並べ、組ごとの間が内側
            let mut crossings: Vec<f64> = (0..positions.len())
                .filter_map(|index| {
                    let (a, b) = (positions[index], positions[(index + 1) % positions.len()]);
                    ((a.1 <= row) != (b.1 <= row))
                        .then(|| a.0 + (row - a.1) / (b.1 - a.1) * (b.0 - a.0))
                })
                .collect();
            crossings.sort_by(f64::total_cmp);
            for &[low, high] in crossings.as_chunks::<2>().0 {
                let (from, to) = (low.ceil(), high.floor());
                if to - from + 1.0 > (limit - points.len()) as f64 {
                    return None;
                }
                let mut column = from;
                while column <= to {
                    points.push(Point2D::new(column / self.scale.0, row / self.scale.1));
                    column += 1.0;
                }
            }
            row += 1.0;
        }
        Some(points)
    }

    /// (u, v) の点の、三角形分割の座標
    fn position(&self, uv: Point2D<f64>) -> (f64, f64) {
        (
            super::triangulation_coordinate(uv.x(), self.scale.0),
            super::triangulation_coordinate(uv.y(), self.scale.1),
        )
    }

    /// 多角形の辺（三角形分割の座標）
    fn edges(&self) -> Vec<Edge> {
        self.polygons
            .iter()
            .enumerate()
            .flat_map(|(polygon_index, polygon)| self.polygon_edges(polygon_index, polygon))
            .collect()
    }

    /// `polygon_index` 番目の多角形を `polygon` とした辺（三角形分割の座標）
    fn polygon_edges(&self, polygon_index: usize, polygon: &[RegionPoint]) -> Vec<Edge> {
        (0..polygon.len())
            .map(|index| {
                let (from, to) = (polygon[index], polygon[(index + 1) % polygon.len()]);
                Edge {
                    polygon: polygon_index,
                    index,
                    vertices: [from.vertex, to.vertex],
                    from: self.position(from.uv),
                    to: self.position(to.uv),
                }
            })
            .collect()
    }
}

/// 多角形の点 `points`（3 次元の点）を、最初の点と、周の長さの半分の所の点で、行きと帰りの 2 本の線に分けたときの、
/// どちらかの線の点から、もう一方の線までの距離の最大（両側の距離で測る幅）
///
/// 細い部分の最初の点（交わる点）から測るので、周の長さの半分の所は、細い部分の先の近くにある。どちらの線のどの点
/// も、もう一方の線から幅の内にあれば、細い部分は幅の内に収まる。分ける点は、周の長さの半分の所の前と後の点を
/// 試し、幅の小さい方とする（細い部分の先の点で分けないと、先の点からもう一方の線までが、辺 1 つの長さほど離れる）。
///
/// 点からもう一方の線までの距離は、同じ点の三角形分割の座標 `flat` で、点から 1（格子の刻み 1 つ）以内にある辺
/// だけで測る。3 次元で近くても、曲面の上で離れた所（曲面が折り返す所や、1 周して重なる所の向こう側）の辺を、
/// 相手にしないため。格子の刻み 1 つの内では、曲面が曲がらないと言える。そうした辺のない点がある分け方は使わない。
/// どちらの分け方も使えない多角形と、点の数の 2 乗が [`MAX_SIDE_DISTANCE_PAIRS`] を超える多角形は `None`
fn side_width(points: &[Point3D<f64>], flat: &[Point3D<f64>]) -> Option<f64> {
    if points.len() < 3 || points.len().saturating_mul(points.len()) > MAX_SIDE_DISTANCE_PAIRS {
        return None;
    }
    let lengths: Vec<f64> = (0..points.len())
        .map(|index| points[index].distance_to(points[(index + 1) % points.len()]))
        .collect();
    let half = lengths.iter().sum::<f64>() / 2.0;
    let mut walked = 0.0;
    // 周の長さの半分の所の後の点
    let after = lengths.iter().position(|&length| {
        walked += length;
        walked >= half
    })? + 1;
    // 点 `middle` で分けたときの両側の距離（三角形分割の座標で近い辺のない点があれば無限大）
    let farthest = |middle: usize| {
        let going: Vec<usize> = (0..=middle).collect();
        let returning: Vec<usize> = (middle..points.len()).chain(std::iter::once(0)).collect();
        let distance = |from: &[usize], to: &[usize]| {
            from.iter()
                .map(|&point| {
                    to.windows(2)
                        .filter(|ends| {
                            distance_to_segment(flat[point], flat[ends[0]], flat[ends[1]]) <= 1.0
                        })
                        .map(|ends| {
                            distance_to_segment(points[point], points[ends[0]], points[ends[1]])
                        })
                        .fold(f64::INFINITY, f64::min)
                })
                .fold(0.0_f64, f64::max)
        };
        distance(&going, &returning).max(distance(&returning, &going))
    };
    [after - 1, after]
        .into_iter()
        .filter(|&middle| (1..points.len()).contains(&middle))
        .map(farthest)
        .filter(|width| width.is_finite())
        .reduce(f64::min)
}

/// 交わる辺の組（`edges` の位置）を 1 組ずつ `found` に渡し、`found` が値を返したら、そこでやめてその値を返す
///
/// 組を並べて持たない（交わる組がとても多い多角形でも、組の数だけのメモリを使わない）。
fn find_crossing<T>(edges: &[Edge], mut found: impl FnMut(usize, usize) -> Option<T>) -> Option<T> {
    let mut order: Vec<usize> = (0..edges.len()).collect();
    order.sort_by(|&a, &b| edges[a].min_u().total_cmp(&edges[b].min_u()));
    for (position, &first) in order.iter().enumerate() {
        for &second in &order[position + 1..] {
            if edges[second].min_u() > edges[first].max_u() {
                break;
            }
            if segments_cross(
                (edges[first].from, edges[first].to),
                (edges[second].from, edges[second].to),
            ) && let Some(value) = found(first, second)
            {
                return Some(value);
            }
        }
    }
    None
}

/// 2 つの線分を延ばした直線の交わる点（平行とみなせば `None`）
///
/// 平行は、2 つの線分の向きの単位ベクトルの外積の大きさを、外積を 0 とみなす固定のしきい値と比べて決める。
fn intersection(p: Segment, q: Segment) -> Option<(f64, f64)> {
    let (dp, dq) = (
        (p.1.0 - p.0.0, p.1.1 - p.0.1),
        (q.1.0 - q.0.0, q.1.1 - q.0.1),
    );
    let denominator = dp.0 * dq.1 - dp.1 * dq.0;
    let lengths = dp.0.hypot(dp.1) * dq.0.hypot(dq.1);
    if denominator.abs() <= default_parallel_cross_error_tolerance::<f64>() * lengths {
        return None;
    }
    let t = ((q.0.0 - p.0.0) * dq.1 - (q.0.1 - p.0.1) * dq.0) / denominator;
    let point = (p.0.0 + t * dp.0, p.0.1 + t * dp.1);
    (point.0.is_finite() && point.1.is_finite()).then_some(point)
}

/// 閉じた多角形 `points` から、前の点（最初の点は最後の点）と同じ点（頂点と (u, v) の両方が同じ点）を除いたもの
///
/// 極の線の上には、同じ極の頂点が違う u で並ぶので、頂点だけでは同じ点としない。
fn without_repeats(mut points: Vec<RegionPoint>) -> Vec<RegionPoint> {
    points.dedup();
    if points.len() > 1 && points.first() == points.last() {
        points.pop();
    }
    points
}

/// 線分 `p` と `q` の端の点（`p` の始め・終わり、`q` の始め・終わりの順に 0〜3）のうち、もう一方の線分の上にある点
/// （端の点を共有しない線分で。丸め誤差に強い向きの判定で確かめる）
fn end_on_other(p: Segment, q: Segment) -> Option<usize> {
    let on = |point: (f64, f64), (a, b): Segment| {
        point != a
            && point != b
            && robust::orient2d(
                robust::Coord { x: a.0, y: a.1 },
                robust::Coord { x: b.0, y: b.1 },
                robust::Coord {
                    x: point.0,
                    y: point.1,
                },
            ) == 0.0
            && point.0 >= a.0.min(b.0)
            && point.0 <= a.0.max(b.0)
            && point.1 >= a.1.min(b.1)
            && point.1 <= a.1.max(b.1)
    };
    [(p.0, q), (p.1, q), (q.0, p), (q.1, p)]
        .into_iter()
        .position(|(point, other)| on(point, other))
}

/// (u, v) の線分（a と b、または u と v の組の 2 点）
type Segment = ((f64, f64), (f64, f64));

/// 多角形の辺（`polygon` 番目の多角形の、`index` 番目の点から次の点まで）
struct Edge {
    polygon: usize,
    index: usize,
    vertices: [FaceVertex; 2],
    from: (f64, f64),
    to: (f64, f64),
}

impl Edge {
    fn min_u(&self) -> f64 {
        self.from.0.min(self.to.0)
    }

    fn max_u(&self) -> f64 {
        self.from.0.max(self.to.0)
    }
}

/// 切れ目を作るときの点（a は周期をまわる向き、b はもう一方の向き。v の向きにまわるときは u と v を入れ替える）
#[derive(Debug, Clone, Copy, PartialEq)]
struct Point {
    vertex: FaceVertex,
    a: f64,
    b: f64,
}

impl Point {
    fn shifted(self, da: f64, db: f64) -> Self {
        Self {
            a: self.a + da,
            b: self.b + db,
            ..self
        }
    }

    fn position(self) -> (f64, f64) {
        (self.a, self.b)
    }
}

/// 周期をつなげ直したループ
#[derive(Debug, Clone)]
struct Ring {
    points: Vec<Point>,
    /// u・v の周期をまわる回数（`into_frame` の後は (a の回数, b の回数)）
    winding: (i32, i32),
}

impl Ring {
    fn unwrap(
        points: &[LoopPoint],
        periods: (Option<f64>, Option<f64>),
        poles: (Option<f64>, Option<f64>),
    ) -> Result<Self, FaceTriangulationError> {
        let mut unwrapped: Vec<Point> = Vec::with_capacity(points.len());
        for point in points {
            let (u, v) = (point.uv.x(), point.uv.y());
            let at = point.point;
            if !(u.is_finite()
                && v.is_finite()
                && at.x().is_finite()
                && at.y().is_finite()
                && at.z().is_finite())
            {
                return Err(FaceTriangulationError::InvalidLoops);
            }
            let next = match unwrapped.last() {
                None => Point {
                    vertex: FaceVertex::Boundary(point.vertex),
                    a: u,
                    b: v,
                },
                Some(&previous) => {
                    let (du, dv) = unwrapped_step(previous, u, v, periods, poles);
                    Point {
                        vertex: FaceVertex::Boundary(point.vertex),
                        a: previous.a + du,
                        b: previous.b + dv,
                    }
                }
            };
            if unwrapped.last() != Some(&next) {
                unwrapped.push(next);
            }
        }
        let (Some(&first), Some(&last)) = (unwrapped.first(), unwrapped.last()) else {
            return Err(FaceTriangulationError::InvalidLoops);
        };
        let (du, dv) = unwrapped_step(last, first.a, first.b, periods, poles);
        let turns = |period: Option<f64>, total: f64| {
            period.map_or(0, |period| (total / period).round() as i32)
        };
        let winding = (
            turns(periods.0, last.a + du - first.a),
            turns(periods.1, last.b + dv - first.b),
        );
        if winding == (0, 0) && unwrapped.len() < 3 {
            return Err(FaceTriangulationError::InvalidLoops);
        }
        Ok(Self {
            points: unwrapped,
            winding,
        })
    }

    /// 同じ 2 つの頂点の間を、同じ (u, v) で行って戻る辺の組を除き、残った辺をつないだループにする（どの辺も除かれれば
    /// 空）
    ///
    /// 面の内側を横切る稜線を、同じループが行きと帰りで 2 回通る面がある。その辺の両側はどちらも面なので、除いても
    /// 範囲は変わらない。行きと帰りの間のループは、残りのループから離れる（外側のループと穴を結ぶ稜線なら、外側の
    /// ループと穴に分かれる）。継ぎ目の稜線は、行きと帰りの (u, v) が周期の分だけ離れるので除かない。ただし、周期を
    /// まわるループでは、始めの点の選び方で、行きと帰りがループの 1 周の分だけ離れることがあり、それは同じ (u, v) と
    /// みなす（残りの部分は、どちらかが周期をまわらないので、継ぎ目ではない）。
    ///
    /// 辺は、稜線を点に分けた後の線分なので、別々の稜線の辺でも、両端の頂点と (u, v) が同じなら同じ線分で、間に面積は
    /// ない。除いても範囲は変わらず、その辺の外側の面どうしは、同じ 2 つの頂点の辺で接する。
    fn without_retraced_edges(self, periods: (Option<f64>, Option<f64>)) -> Vec<Self> {
        let count = self.points.len();
        let turn = (
            f64::from(self.winding.0) * periods.0.unwrap_or(0.0),
            f64::from(self.winding.1) * periods.1.unwrap_or(0.0),
        );
        let edge = |index: usize| {
            let to = if index + 1 == count {
                self.points[0].shifted(turn.0, turn.1)
            } else {
                self.points[index + 1]
            };
            (self.points[index], to)
        };
        let same = |p: Point, q: Point| {
            (p.a - q.a).abs() <= RETRACED_EDGE_TOLERANCE
                && (p.b - q.b).abs() <= RETRACED_EDGE_TOLERANCE
        };
        // 辺 `back` が、先に出た辺 `forth` を戻るか
        let retraces = |forth: usize, back: usize| {
            let ((from, to), (back_from, back_to)) = (edge(forth), edge(back));
            [(0.0, 0.0), (-turn.0, -turn.1)].iter().any(|&(da, db)| {
                same(from, back_to.shifted(da, db)) && same(to, back_from.shifted(da, db))
            })
        };
        // 辺の次と前の辺。組を除くたびに、行きの前を帰りの次に、帰りの前を行きの次につなぐ
        let mut next: Vec<usize> = (0..count).map(|index| (index + 1) % count).collect();
        let mut previous: Vec<usize> = (0..count)
            .map(|index| (index + count - 1) % count)
            .collect();
        let mut removed = vec![false; count];
        // まだ組になっていない辺（始めと終わりの頂点ごと）
        let mut open: HashMap<[FaceVertex; 2], Vec<usize>> = HashMap::with_capacity(count);
        for back in 0..count {
            let (from, to) = edge(back);
            if from.vertex == to.vertex {
                // 極の線の上の辺
                continue;
            }
            let forth = open.get_mut(&[to.vertex, from.vertex]).and_then(|edges| {
                let position = edges.iter().position(|&forth| retraces(forth, back))?;
                Some(edges.remove(position))
            });
            let Some(forth) = forth else {
                open.entry([from.vertex, to.vertex]).or_default().push(back);
                continue;
            };
            let (before_forth, after_forth) = (previous[forth], next[forth]);
            let (before_back, after_back) = (previous[back], next[back]);
            for (before, after) in [(before_forth, after_back), (before_back, after_forth)] {
                next[before] = after;
                previous[after] = before;
            }
            removed[forth] = true;
            removed[back] = true;
        }
        if !removed.contains(&true) {
            return vec![self];
        }
        // 点 `to` から点 `from` への差のうち、周期の整数倍の分
        let whole = |to: Point, from: Point| {
            let of = |period: Option<f64>, delta: f64| {
                period.map_or(0.0, |period| (delta / period).round() * period)
            };
            (of(periods.0, to.a - from.a), of(periods.1, to.b - from.b))
        };
        let turns = |period: Option<f64>, total: f64| {
            period.map_or(0, |period| (total / period).round() as i32)
        };
        let mut rings = Vec::new();
        for start in 0..count {
            if removed[start] {
                continue;
            }
            let mut points = Vec::new();
            // 残った辺をたどる。ループの終わりをまたぐ所では、周期の分だけ動かしてつなげる
            let mut shift = (0.0, 0.0);
            let mut index = start;
            while !removed[index] {
                removed[index] = true;
                let (from, to) = edge(index);
                points.push(from.shifted(shift.0, shift.1));
                index = next[index];
                let jump = whole(to, self.points[index]);
                shift = (shift.0 + jump.0, shift.1 + jump.1);
            }
            rings.push(Self {
                points,
                winding: (turns(periods.0, shift.0), turns(periods.1, shift.1)),
            });
        }
        rings
    }

    fn into_frame(self, swap: bool) -> Self {
        if !swap {
            return self;
        }
        Self {
            points: self
                .points
                .into_iter()
                .map(|point| Point {
                    a: point.b,
                    b: point.a,
                    ..point
                })
                .collect(),
            winding: (self.winding.1, self.winding.0),
        }
    }

    /// 周期をまわらないループの符号つきの面積（反時計回りで正）
    fn area(&self) -> f64 {
        let count = self.points.len();
        (0..count)
            .map(|index| {
                let (p, q) = (self.points[index], self.points[(index + 1) % count]);
                p.a * q.b - q.a * p.b
            })
            .sum::<f64>()
            / 2.0
    }

    fn range(&self, of: impl Fn(&Point) -> f64) -> (f64, f64) {
        self.points
            .iter()
            .map(of)
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), value| {
                (low.min(value), high.max(value))
            })
    }

    fn mean_b(&self) -> f64 {
        self.points.iter().map(|point| point.b).sum::<f64>() / self.points.len() as f64
    }

    /// 周期をまわらないループを、最初の点が `[start, start + 周期)` に入るよう、周期の分だけ動かす
    fn shifted_into(
        &self,
        start: (Option<f64>, Option<f64>),
        periods: (Option<f64>, Option<f64>),
    ) -> Self {
        let shift = |start: Option<f64>, period: Option<f64>, value: f64| match (start, period) {
            (Some(start), Some(period)) => -((value - start) / period).floor() * period,
            _ => 0.0,
        };
        let first = self.points[0];
        let (da, db) = (
            shift(start.0, periods.0, first.a),
            shift(start.1, periods.1, first.b),
        );
        Self {
            points: self
                .points
                .iter()
                .map(|point| point.shifted(da, db))
                .collect(),
            winding: self.winding,
        }
    }

    /// 周期をまわるループを、`start` 番目の点から 1 周たどった点の並び（最後に、最初の点を周期の分だけ動かした点を
    /// 含む）。すべての点を a の向きに `shift` だけ動かす
    fn rotated(&self, start: usize, period: f64, shift: f64) -> Vec<Point> {
        let count = self.points.len();
        let turn = f64::from(self.winding.0) * period;
        (0..=count)
            .map(|offset| {
                let index = (start + offset) % count;
                let da = if start + offset >= count {
                    turn + shift
                } else {
                    shift
                };
                self.points[index].shifted(da, 0.0)
            })
            .collect()
    }

    /// 閉じた多角形としての辺
    fn closed_edges(&self) -> impl Iterator<Item = Segment> + '_ {
        let count = self.points.len();
        (0..count).map(move |index| {
            (
                self.points[index].position(),
                self.points[(index + 1) % count].position(),
            )
        })
    }
}

/// 点 `previous` から (u, v) への差を、周期の分だけ動かして近い向きにする。極の線の上では、範囲が左に来る向き
/// （大きい側の極では u が減る向き、小さい側の極では u が増える向き）にし、u の値が周期の整数倍だけ違えば、極の線を
/// 1 周する（継ぎ目の稜線が極を通るループ）
fn unwrapped_step(
    previous: Point,
    u: f64,
    v: f64,
    periods: (Option<f64>, Option<f64>),
    poles: (Option<f64>, Option<f64>),
) -> (f64, f64) {
    let near = |pole: Option<f64>| {
        pole.is_some_and(|pole| {
            (previous.b - pole).abs() <= POLE_PARAMETER_TOLERANCE
                && (v - pole).abs() <= POLE_PARAMETER_TOLERANCE
        })
    };
    let mut du = u - previous.a;
    if let Some(period) = periods.0 {
        let upper = near(poles.1);
        if upper || near(poles.0) {
            // u が増える向き・減る向きに進む量。どちらかがほぼ 0 なら、値が周期の整数倍だけ違うので 1 周する
            let forward = du.rem_euclid(period);
            let backward = (-du).rem_euclid(period);
            let whole = forward <= POLE_PARAMETER_TOLERANCE || backward <= POLE_PARAMETER_TOLERANCE;
            du = if du.abs() <= POLE_PARAMETER_TOLERANCE {
                0.0
            } else if whole {
                if upper { -period } else { period }
            } else if upper {
                -backward
            } else {
                forward
            };
        } else {
            du -= (du / period).round() * period;
        }
    }
    let mut dv = v - previous.b;
    if let Some(period) = periods.1 {
        dv -= (dv / period).round() * period;
    }
    (du, dv)
}

/// 切れ目を入れた範囲を作るときの曲面の情報と、足した点
struct Builder {
    swap: bool,
    periods: (Option<f64>, Option<f64>),
    poles: (Option<f64>, Option<f64>),
    steps: (Option<f64>, Option<f64>),
    /// 1 つの面の頂点の数の上限（切れ目と極の線に置く点の数を抑える）
    max_points: usize,
    added: Vec<Point2D<f64>>,
}

impl Builder {
    fn to_uv(&self, a: f64, b: f64) -> Point2D<f64> {
        if self.swap {
            Point2D::new(b, a)
        } else {
            Point2D::new(a, b)
        }
    }

    fn add(&mut self, a: f64, b: f64) -> FaceVertex {
        self.added.push(self.to_uv(a, b));
        FaceVertex::Added(self.added.len() - 1)
    }

    /// 周期をまわるループのない面: 外側のループが 1 つなら、そのまま。ループが穴だけなら、閉じた曲面の全体
    fn without_wrapping(
        &mut self,
        rings: Vec<Ring>,
    ) -> Result<Vec<Vec<Point>>, FaceTriangulationError> {
        let (outer, holes): (Vec<Ring>, Vec<Ring>) =
            rings.into_iter().partition(|ring| ring.area() > 0.0);
        match outer.as_slice() {
            [outer] => {
                let start = (Some(outer.range(|p| p.a).0), Some(outer.range(|p| p.b).0));
                let mut polygons = vec![outer.points.clone()];
                polygons.extend(
                    holes
                        .iter()
                        .map(|hole| hole.shifted_into(start, self.periods).points),
                );
                Ok(polygons)
            }
            [] => match (self.periods, self.poles) {
                ((Some(period), _), (Some(low), Some(high))) => {
                    self.whole_with_poles(period, (low, high), &holes)
                }
                ((Some(period_a), Some(period_b)), _) => {
                    self.whole_torus((period_a, period_b), &holes)
                }
                _ => Err(FaceTriangulationError::UnsupportedLoops),
            },
            _ => Err(FaceTriangulationError::UnsupportedLoops),
        }
    }

    /// 1 つのループが 1 回まわる面（極までの面）
    fn cap(
        &mut self,
        ring: &Ring,
        holes: Vec<Ring>,
    ) -> Result<Vec<Vec<Point>>, FaceTriangulationError> {
        let Some(period) = self.periods.0 else {
            return Err(FaceTriangulationError::UnsupportedLoops);
        };
        let turn = f64::from(ring.winding.0) * period;
        // 範囲は、まわる向きの左の側（a が増える向きなら b の大きい側）
        let pole = if ring.winding.0 > 0 {
            self.poles.1
        } else {
            self.poles.0
        }
        .ok_or(FaceTriangulationError::UnsupportedLoops)?;
        for start in candidates(ring, &holes, period) {
            let first = ring.points[start];
            let window = first.a.min(first.a + turn);
            let holes: Vec<Ring> = holes
                .iter()
                .map(|hole| hole.shifted_into((Some(window), None), self.periods))
                .collect();
            let boundary = ring.rotated(start, period, 0.0);
            let top = (first.a, pole);
            let cuts = [
                (first.position(), top),
                (first.shifted(turn, 0.0).position(), (top.0 + turn, top.1)),
            ];
            if blocked(&cuts, &holes, &[&boundary]) {
                continue;
            }
            let pole_vertex = self.add(top.0, top.1);
            let cut = self.cut_points(first.position(), top, 1)?;
            let mut polygon = boundary;
            polygon.extend(cut.iter().map(|point| point.shifted(turn, 0.0)));
            polygon.push(Point {
                vertex: pole_vertex,
                a: top.0 + turn,
                b: top.1,
            });
            polygon.push(Point {
                vertex: pole_vertex,
                a: top.0,
                b: top.1,
            });
            polygon.extend(cut.iter().rev());
            let mut polygons = vec![polygon];
            polygons.extend(holes.into_iter().map(|hole| hole.points));
            return Ok(polygons);
        }
        Err(FaceTriangulationError::NoCut)
    }

    /// 2 つのループが逆向きに 1 回ずつまわる面（円柱の帯など）
    fn band(
        &mut self,
        first: &Ring,
        second: &Ring,
        holes: Vec<Ring>,
    ) -> Result<Vec<Vec<Point>>, FaceTriangulationError> {
        let Some(period) = self.periods.0 else {
            return Err(FaceTriangulationError::UnsupportedLoops);
        };
        // 範囲は、まわる向きの左の側。u と v を入れ替えたときは右の側
        let side = |ring: &Ring| ring.winding.0 * if self.swap { -1 } else { 1 };
        let (lower, upper) = match (side(first), side(second)) {
            (1, -1) => (first, second),
            (-1, 1) => (second, first),
            _ => return Err(FaceTriangulationError::UnsupportedLoops),
        };
        let mut upper = upper.clone();
        if let Some(period_b) = self.periods.1 {
            // 上のループを、下のループの 1 周の中に動かす
            let start = lower.points[0].b;
            let shift = -((upper.points[0].b - start) / period_b).ceil() * period_b + period_b;
            upper = Ring {
                points: upper.points.iter().map(|p| p.shifted(0.0, shift)).collect(),
                winding: upper.winding,
            };
        }
        if upper.mean_b() <= lower.mean_b() {
            return Err(FaceTriangulationError::UnsupportedLoops);
        }
        let turn = f64::from(lower.winding.0) * period;
        let low_b = lower.range(|p| p.b).0;
        for start in candidates(lower, &holes, period) {
            let from = lower.points[start];
            // 上のループの点のうち、a が最も近い点。周期の分だけ動かして、a の差を周期の半分以下にする
            let (target, offset) = upper
                .points
                .iter()
                .enumerate()
                .map(|(index, point)| {
                    let offset = -((point.a - from.a) / period).round() * period;
                    (index, offset, (point.a + offset - from.a).abs())
                })
                .min_by(|x, y| x.2.total_cmp(&y.2))
                .map(|(index, offset, _)| (index, offset))
                .expect("a ring has points");
            let upper_ring = Ring {
                points: upper
                    .points
                    .iter()
                    .map(|p| p.shifted(offset, 0.0))
                    .collect(),
                winding: upper.winding,
            };
            let to = upper_ring.points[target];
            let left_a = |b: f64| {
                let span = to.b - from.b;
                if span == 0.0 {
                    return from.a;
                }
                from.a + (to.a - from.a) * ((b - from.b) / span).clamp(0.0, 1.0)
            };
            let holes: Vec<Ring> = holes
                .iter()
                .map(|hole| {
                    let b = hole.points[0].b;
                    hole.shifted_into(
                        (Some(left_a(b).min(left_a(b) + turn)), Some(low_b)),
                        self.periods,
                    )
                })
                .collect();
            let lower_path = lower.rotated(start, period, 0.0);
            let upper_path = upper_ring.rotated(target, period, turn);
            let cuts = [
                (from.position(), to.position()),
                (
                    from.shifted(turn, 0.0).position(),
                    to.shifted(turn, 0.0).position(),
                ),
            ];
            if blocked(&cuts, &holes, &[&lower_path, &upper_path]) {
                continue;
            }
            let cut = self.cut_points(from.position(), to.position(), 1)?;
            let mut polygon = lower_path;
            polygon.extend(cut.iter().map(|point| point.shifted(turn, 0.0)));
            polygon.extend(upper_path);
            polygon.extend(cut.iter().rev());
            let mut polygons = vec![polygon];
            polygons.extend(holes.into_iter().map(|hole| hole.points));
            return Ok(polygons);
        }
        Err(FaceTriangulationError::NoCut)
    }

    /// 両側に極のある閉じた曲面（球）の全体。極から極への切れ目を入れた長方形にする
    fn whole_with_poles(
        &mut self,
        period: f64,
        (low, high): (f64, f64),
        holes: &[Ring],
    ) -> Result<Vec<Vec<Point>>, FaceTriangulationError> {
        for start in gap_centers(holes, period, |p| p.a) {
            let holes: Vec<Ring> = holes
                .iter()
                .map(|hole| hole.shifted_into((Some(start), None), self.periods))
                .collect();
            let cuts = [
                ((start, low), (start, high)),
                ((start + period, low), (start + period, high)),
            ];
            if blocked(&cuts, &holes, &[]) {
                continue;
            }
            let south = self.add(start, low);
            let north = self.add(start, high);
            let cut = self.cut_points((start, low), (start, high), 1)?;
            let mut polygon = vec![
                Point {
                    vertex: south,
                    a: start,
                    b: low,
                },
                Point {
                    vertex: south,
                    a: start + period,
                    b: low,
                },
            ];
            polygon.extend(cut.iter().map(|point| point.shifted(period, 0.0)));
            polygon.push(Point {
                vertex: north,
                a: start + period,
                b: high,
            });
            polygon.push(Point {
                vertex: north,
                a: start,
                b: high,
            });
            polygon.extend(cut.iter().rev());
            let mut polygons = vec![polygon];
            polygons.extend(holes.into_iter().map(|hole| hole.points));
            return Ok(polygons);
        }
        Err(FaceTriangulationError::NoCut)
    }

    /// u・v の両方に周期のある閉じた曲面（トーラス）の全体。u・v の切れ目を入れた長方形にする
    fn whole_torus(
        &mut self,
        (period_a, period_b): (f64, f64),
        holes: &[Ring],
    ) -> Result<Vec<Vec<Point>>, FaceTriangulationError> {
        let starts_b = gap_centers(holes, period_b, |p| p.b);
        for start_a in gap_centers(holes, period_a, |p| p.a) {
            for &start_b in &starts_b {
                let holes: Vec<Ring> = holes
                    .iter()
                    .map(|hole| hole.shifted_into((Some(start_a), Some(start_b)), self.periods))
                    .collect();
                let (end_a, end_b) = (start_a + period_a, start_b + period_b);
                let cuts = [
                    ((start_a, start_b), (end_a, start_b)),
                    ((start_a, end_b), (end_a, end_b)),
                    ((start_a, start_b), (start_a, end_b)),
                    ((end_a, start_b), (end_a, end_b)),
                ];
                if blocked(&cuts, &holes, &[]) {
                    continue;
                }
                let corner = self.add(start_a, start_b);
                let bottom = self.cut_points((start_a, start_b), (end_a, start_b), 3)?;
                let left = self.cut_points((start_a, start_b), (start_a, end_b), 3)?;
                let at = |a: f64, b: f64| Point {
                    vertex: corner,
                    a,
                    b,
                };
                let mut polygon = vec![at(start_a, start_b)];
                polygon.extend(bottom.iter().copied());
                polygon.push(at(end_a, start_b));
                polygon.extend(left.iter().map(|point| point.shifted(period_a, 0.0)));
                polygon.push(at(end_a, end_b));
                polygon.extend(
                    bottom
                        .iter()
                        .rev()
                        .map(|point| point.shifted(0.0, period_b)),
                );
                polygon.push(at(start_a, end_b));
                polygon.extend(left.iter().rev());
                let mut polygons = vec![polygon];
                polygons.extend(holes.into_iter().map(|hole| hole.points));
                return Ok(polygons);
            }
        }
        Err(FaceTriangulationError::NoCut)
    }

    /// 長さ `delta` を刻み `step` で分ける数（刻みがなければ 0）。頂点の数の上限を超えればエラー
    fn segments(&self, delta: f64, step: Option<f64>) -> Result<usize, FaceTriangulationError> {
        let Some(step) = step else {
            return Ok(0);
        };
        let count = (delta.abs() / step).ceil();
        if count.is_finite() && count <= self.max_points as f64 {
            Ok(count as usize)
        } else {
            Err(FaceTriangulationError::TooManyPoints)
        }
    }

    /// 切れ目 `from`→`to` の、両端を除く点（切れ目の向きの刻みで、少なくとも `min_segments` に分ける）
    fn cut_points(
        &mut self,
        from: (f64, f64),
        to: (f64, f64),
        min_segments: usize,
    ) -> Result<Vec<Point>, FaceTriangulationError> {
        let count = self
            .segments(to.0 - from.0, self.steps.0)?
            .max(self.segments(to.1 - from.1, self.steps.1)?)
            .max(min_segments);
        Ok((1..count)
            .map(|index| {
                let t = index as f64 / count as f64;
                let (a, b) = (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
                Point {
                    vertex: self.add(a, b),
                    a,
                    b,
                }
            })
            .collect())
    }

    /// 極の線の上の辺（両端が同じ頂点で、同じ極にある辺）を、a の刻みで分ける（足す点は同じ頂点）
    fn split_pole_lines(&self, polygon: &[Point]) -> Result<Vec<Point>, FaceTriangulationError> {
        let on_pole = |point: Point, pole: Option<f64>| {
            pole.is_some_and(|pole| (point.b - pole).abs() <= POLE_PARAMETER_TOLERANCE)
        };
        let mut result = Vec::with_capacity(polygon.len());
        for (index, &from) in polygon.iter().enumerate() {
            result.push(from);
            let to = polygon[(index + 1) % polygon.len()];
            let same_pole = (on_pole(from, self.poles.0) && on_pole(to, self.poles.0))
                || (on_pole(from, self.poles.1) && on_pole(to, self.poles.1));
            if !same_pole || from.vertex != to.vertex {
                continue;
            }
            let count = self.segments(to.a - from.a, self.steps.0)?;
            result.extend((1..count).map(|index| Point {
                a: from.a + (to.a - from.a) * index as f64 / count as f64,
                ..from
            }));
        }
        Ok(result)
    }
}

/// 周期をまわるループ `ring` の、切れ目の始まりの点の候補（よいものから）。穴があれば、穴のない a の範囲の中ほどに
/// 近い点。穴がなければ、ループの点の間の最も広い a の範囲の中ほどに近い点
fn candidates(ring: &Ring, holes: &[Ring], period: f64) -> Vec<usize> {
    let gaps = if holes.is_empty() {
        let mut values: Vec<f64> = ring.points.iter().map(|p| p.a.rem_euclid(period)).collect();
        values.sort_by(f64::total_cmp);
        let widest = (0..values.len())
            .map(|index| {
                let next = values.get(index + 1).copied().unwrap_or(values[0] + period);
                (values[index], next - values[index])
            })
            .max_by(|x, y| x.1.total_cmp(&y.1))
            .expect("a ring has points");
        vec![(widest.0, widest.1, true)]
    } else {
        free_gaps(holes, period, |p| p.a)
            .into_iter()
            .map(|(start, length)| (start, length, false))
            .collect()
    };
    let mut result = Vec::new();
    for (start, length, everywhere) in gaps {
        let center = start + length / 2.0;
        let mut inside: Vec<(usize, f64)> = ring
            .points
            .iter()
            .enumerate()
            .filter(|(_, point)| {
                let offset = (point.a - start).rem_euclid(period);
                everywhere || (offset > 0.0 && offset < length)
            })
            .map(|(index, point)| {
                let distance = (point.a - center).rem_euclid(period);
                (index, distance.min(period - distance))
            })
            .collect();
        inside.sort_by(|x, y| x.1.total_cmp(&y.1));
        result.extend(inside.into_iter().map(|(index, _)| index));
    }
    result
}

/// 穴のない範囲の中ほど（広いものから）。穴がなければ 0
fn gap_centers(holes: &[Ring], period: f64, of: impl Fn(&Point) -> f64) -> Vec<f64> {
    if holes.is_empty() {
        return vec![0.0];
    }
    free_gaps(holes, period, of)
        .into_iter()
        .map(|(start, length)| start + length / 2.0)
        .collect()
}

/// 穴の範囲（`of` の値の範囲）が覆わない、周期 `period` の中の範囲（始まりと長さ。広いものから）
fn free_gaps(holes: &[Ring], period: f64, of: impl Fn(&Point) -> f64) -> Vec<(f64, f64)> {
    let mut intervals: Vec<(f64, f64)> = Vec::with_capacity(holes.len());
    for hole in holes {
        let (low, high) = hole.range(&of);
        if high - low >= period {
            return Vec::new();
        }
        let start = low.rem_euclid(period);
        let end = start + high - low;
        if end > period {
            // 周期の終わりを越える範囲は、2 つに分ける
            intervals.push((start, period));
            intervals.push((0.0, end - period));
        } else {
            intervals.push((start, end));
        }
    }
    intervals.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut merged: Vec<(f64, f64)> = Vec::with_capacity(intervals.len());
    for (start, end) in intervals {
        match merged.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => merged.push((start, end)),
        }
    }
    let mut gaps: Vec<(f64, f64)> = (0..merged.len())
        .map(|index| {
            let next = merged
                .get(index + 1)
                .map_or(merged[0].0 + period, |next| next.0);
            (merged[index].1, next - merged[index].1)
        })
        .filter(|gap| gap.1 > 0.0)
        .map(|(start, length)| (start.rem_euclid(period), length))
        .collect();
    gaps.sort_by(|x, y| y.1.total_cmp(&x.1));
    gaps
}

/// 切れ目 `cuts` のどれかが、穴 `holes` か、周期をまわるループの点の並び `paths` の辺と交わるか
fn blocked(cuts: &[Segment], holes: &[Ring], paths: &[&Vec<Point>]) -> bool {
    let path_edges = paths.iter().flat_map(|path| {
        path.windows(2)
            .map(|pair| (pair[0].position(), pair[1].position()))
    });
    let edges: Vec<Segment> = holes
        .iter()
        .flat_map(Ring::closed_edges)
        .chain(path_edges)
        .collect();
    cuts.iter()
        .any(|&cut| edges.iter().any(|&edge| segments_cross(cut, edge)))
}

/// 線分 `p`・`q` が、共有する端の点のほかで交わるか接するか
fn segments_cross(p: Segment, q: Segment) -> bool {
    let shared = [(p.0, q.0), (p.0, q.1), (p.1, q.0), (p.1, q.1)]
        .into_iter()
        .filter(|(x, y)| x == y)
        .count();
    if shared >= 2 {
        // 同じ線分（行って戻る辺）
        return p.0 != p.1;
    }
    let orient = |a: (f64, f64), b: (f64, f64), c: (f64, f64)| {
        let coord = |point: (f64, f64)| robust::Coord {
            x: point.0,
            y: point.1,
        };
        let value = robust::orient2d(coord(a), coord(b), coord(c));
        value.partial_cmp(&0.0).map_or(0, |order| order as i32)
    };
    let on_segment = |a: (f64, f64), b: (f64, f64), c: (f64, f64)| {
        c.0 >= a.0.min(b.0) && c.0 <= a.0.max(b.0) && c.1 >= a.1.min(b.1) && c.1 <= a.1.max(b.1)
    };
    if shared == 1 {
        // 端の点を共有する 2 つの辺は、同じ向きに重なるときだけ交わる
        let (common, x, y) = if p.0 == q.0 || p.0 == q.1 {
            (p.0, p.1, if p.0 == q.0 { q.1 } else { q.0 })
        } else {
            (p.1, p.0, if p.1 == q.0 { q.1 } else { q.0 })
        };
        let along = (x.0 - common.0) * (y.0 - common.0) + (x.1 - common.1) * (y.1 - common.1);
        return orient(common, x, y) == 0 && along > 0.0;
    }
    let (o1, o2) = (orient(p.0, p.1, q.0), orient(p.0, p.1, q.1));
    let (o3, o4) = (orient(q.0, q.1, p.0), orient(q.0, q.1, p.1));
    if o1 * o2 < 0 && o3 * o4 < 0 {
        return true;
    }
    (o1 == 0 && on_segment(p.0, p.1, q.0))
        || (o2 == 0 && on_segment(p.0, p.1, q.1))
        || (o3 == 0 && on_segment(q.0, q.1, p.0))
        || (o4 == 0 && on_segment(q.0, q.1, p.1))
}
