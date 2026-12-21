//! 1 点につぶれた辺のある NURBS 曲面（縮退パッチ）の上の、ループ単位のパラメータ曲線の決め方
//!
//! つぶれた点の近くでは、辺の両側の縁がほとんど重なり、1 つの頂点が曲面の上で両側の縁のどちらにも写る。
//! 頂点の (u, v) は、頂点ごとではなく、ループの中で頂点が出てくるつなぎ目ごとに決まる。稜線の使用ごとに、
//! 初めの点の候補から曲面に沿ってたどって当てはめ、終わりの点がどの候補に着くかを求め、つなぎ目がすべて
//! つながる組み合わせを選ぶ（側が 1 つに決まる頂点や稜線の途中から、ループのつながりで側が伝わる）。
//! （設計: BREP_AND_STEP_IMPORT_DESIGN.md 5.5.2）

use super::ParameterCurve;
use super::fitting::{candidates, same_place};
use crate::{Point2D, Point3D, TopoNurbsSurface3D};
use geo_contracts::Scalar;
use geo_shapes::{CurveRef, SurfaceRef};
use std::collections::{HashMap, HashSet};

/// 1 つのループで集める、つなぎ目のつながる組み合わせの数の上限
const MAX_LOOP_CHOICES: usize = 64;
/// 面の全体で比べる、ループごとの組み合わせを合わせた数の上限
const MAX_FACE_CHOICES: usize = 256;
/// ループの交わりと回る向きを確かめる (u, v) の多角形で、稜線の使用 1 つを分ける数
const OUTLINE_SEGMENTS: usize = 16;

/// ループの稜線の使用（ループ単位の決め方に渡す形）
#[derive(Debug, Clone, Copy)]
pub struct LoopUse<'a, T: Scalar> {
    /// 稜線の母曲線と区間
    pub curve: &'a CurveRef<T>,
    pub range: (T, T),
    /// 母曲線の向きに使うか
    pub forward: bool,
    /// 稜線の許容誤差（当てはめの目安は、この半分）
    pub tolerance: T,
    /// 使用の初めと終わりの頂点
    pub start: LoopVertex<T>,
    pub end: LoopVertex<T>,
}

/// ループの頂点（`key` が同じものを同じ頂点とする。稜線の端の点は、頂点から `tolerance` まで離れてよい）
#[derive(Debug, Clone, Copy)]
pub struct LoopVertex<T: Scalar> {
    pub key: u64,
    pub point: Point3D<T>,
    pub tolerance: T,
}

impl<T: Scalar> LoopUse<'_, T> {
    /// 使用の初めと終わりの、母曲線のパラメータ
    fn parameters(&self) -> (T, T) {
        if self.forward {
            self.range
        } else {
            (self.range.1, self.range.0)
        }
    }

    /// 当てはめの目安
    fn target(&self) -> T {
        self.tolerance * T::from_f64(0.5)
    }
}

/// ループごと・使用ごとの、パラメータ曲線とずれ
type LoopCurves<T> = Vec<Vec<(ParameterCurve<T>, T)>>;

/// 稜線の使用 1 つの、当てはめとずれの並び
type UseFits<T> = Vec<(ParameterCurve<T>, T)>;

/// 稜線の使用の、初めの点の候補の 1 つから当てはめた写し方
struct UseOption<T: Scalar> {
    /// 使用の初めの頂点の、候補の番号
    start: usize,
    /// 使用の終わりの頂点の、候補の番号
    end: usize,
    curve: ParameterCurve<T>,
    deviation: T,
    /// ずれの、目安に対する割合
    ratio: T,
}

/// 写し方の組み合わせを比べる値（初めの 3 つは偽がよく、`worst` は小さいほどよい）
struct ChoiceKey<T: Scalar> {
    /// (u, v) のループが、自分かほかのループと交わる
    crosses: bool,
    /// ループの回る向きが、面の向きに合わない
    turned: bool,
    /// ずれが目安を超える稜線の使用がある
    exceeds: bool,
    /// ずれの、目安に対する割合の最大
    worst: T,
}

impl<T: Scalar> ChoiceKey<T> {
    /// `other` よりよいか
    fn better_than(&self, other: &Self) -> bool {
        match (self.crosses, self.turned, self.exceeds).cmp(&(
            other.crosses,
            other.turned,
            other.exceeds,
        )) {
            std::cmp::Ordering::Less => true,
            std::cmp::Ordering::Greater => false,
            std::cmp::Ordering::Equal => self.worst < other.worst,
        }
    }
}

/// 頂点の (u, v) の候補（空なら、候補がない頂点として、どの (u, v) も候補の番号 0 とする）
struct VertexCandidates<T: Scalar> {
    point: Point3D<T>,
    tolerance: T,
    uvs: Vec<Point2D<T>>,
}

/// 1 点につぶれた辺のある NURBS 曲面 `surface` の上のループ `loops` の、使用ごとのパラメータ曲線とずれ
/// （ループ単位で決める。`ParameterCurve::collapsed_loop_curves` を見る）
pub(super) fn collapsed_loop_curves<T: Scalar>(
    surface: &SurfaceRef<T>,
    same_sense: bool,
    loops: &[Vec<LoopUse<'_, T>>],
) -> Option<LoopCurves<T>> {
    let SurfaceRef::Nurbs(nurbs) = surface else {
        return None;
    };
    if nurbs
        .collapsed_sides(geo_contracts::default_distance_tolerance::<T>())
        .is_empty()
        || loops.iter().any(Vec::is_empty)
    {
        return None;
    }
    // 稜線ごとの当てはめのずれまで、頂点の候補を探し、初めの頂点の候補から当てはめ直す
    let mut fits: Vec<Vec<UseFits<T>>> = loops
        .iter()
        .map(|uses| {
            uses.iter()
                .map(|edge_use| {
                    let (curve, range, target) =
                        (edge_use.curve, edge_use.range, edge_use.target());
                    ParameterCurve::with_deviation(surface, curve, range, target)
                        .into_iter()
                        .collect()
                })
                .collect()
        })
        .collect();
    let vertices = vertex_candidates(nurbs, loops, &fits);
    for (edge_use, use_fits) in loops.iter().flatten().zip(fits.iter_mut().flatten()) {
        // 当てはめは、母曲線の区間の初めから進む（逆に使う使用では、使用の終わりの頂点）
        let first = if edge_use.forward {
            edge_use.start
        } else {
            edge_use.end
        };
        let reach = vertices[&first.key].tolerance;
        refit_from_starts(surface, edge_use, reach, use_fits);
    }
    let mut loop_options = Vec::with_capacity(loops.len());
    let mut loop_choices = Vec::with_capacity(loops.len());
    for (uses, fits) in loops.iter().zip(fits) {
        let options: Vec<Vec<UseOption<T>>> = uses
            .iter()
            .zip(fits)
            .map(|(edge_use, fits)| use_options(nurbs, &vertices, edge_use, fits))
            .collect();
        let mut choices = joined_choices(uses, &options, &vertices);
        if choices.is_empty() {
            return None;
        }
        let worst = |choice: &Vec<usize>| {
            choice
                .iter()
                .zip(&options)
                .fold(T::ZERO, |worst, (&index, use_options)| {
                    worst.max(use_options[index].ratio)
                })
        };
        choices.sort_by(|a, b| {
            worst(a)
                .partial_cmp(&worst(b))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        loop_options.push(options);
        loop_choices.push(choices);
    }
    // 比べる数を上限に収める（ずれの小さい組み合わせを残す）
    while loop_choices.iter().fold(1_usize, |product, choices| {
        product.saturating_mul(choices.len())
    }) > MAX_FACE_CHOICES
    {
        if let Some(longest) = loop_choices.iter_mut().max_by_key(|choices| choices.len()) {
            longest.truncate(longest.len().div_ceil(2));
        }
    }
    let mut best: Option<(ChoiceKey<T>, Vec<usize>)> = None;
    let mut picked = vec![0; loops.len()];
    loop {
        let key = choice_key(loops, &loop_options, &loop_choices, &picked, same_sense);
        if best
            .as_ref()
            .is_none_or(|(best_key, _)| key.better_than(best_key))
        {
            best = Some((key, picked.clone()));
        }
        // 次の組み合わせ（ループごとの番号を、桁のように進める）
        let Some(position) =
            (0..loops.len()).find(|&position| picked[position] + 1 < loop_choices[position].len())
        else {
            break;
        };
        picked[position] += 1;
        picked[..position].iter_mut().for_each(|index| *index = 0);
    }
    let (_, picked) = best?;
    let curves = loop_options
        .into_iter()
        .zip(&loop_choices)
        .zip(picked)
        .map(|((options, choices), index)| {
            options
                .into_iter()
                .zip(&choices[index])
                .map(|(mut use_options, &option)| {
                    let option = use_options.swap_remove(option);
                    (option.curve, option.deviation)
                })
                .collect()
        })
        .collect();
    Some(curves)
}

/// ループ `loops` の頂点ごとの (u, v) の候補（頂点の許容誤差と、頂点を使う稜線の使用の目安と、使用の当てはめ
/// `fits` のずれのうち、最も大きいものの中にある点。稜線の端が曲面から離れていても、当てはめが着く側を候補に
/// 含める）
fn vertex_candidates<T: Scalar>(
    nurbs: &TopoNurbsSurface3D<T>,
    loops: &[Vec<LoopUse<'_, T>>],
    fits: &[Vec<UseFits<T>>],
) -> HashMap<u64, VertexCandidates<T>> {
    let mut found: HashMap<u64, (Point3D<T>, T)> = HashMap::new();
    for (edge_use, use_fits) in loops.iter().flatten().zip(fits.iter().flatten()) {
        let target = use_fits
            .iter()
            .fold(edge_use.target(), |reach, (_, deviation)| {
                reach.max(*deviation)
            });
        for vertex in [edge_use.start, edge_use.end] {
            let entry = found
                .entry(vertex.key)
                .or_insert((vertex.point, vertex.tolerance));
            entry.1 = entry.1.max(target);
        }
    }
    found
        .into_iter()
        .map(|(key, (point, tolerance))| {
            let uvs = candidates(nurbs, point, tolerance);
            (
                key,
                VertexCandidates {
                    point,
                    tolerance,
                    uvs,
                },
            )
        })
        .collect()
}

/// 稜線の使用 `edge_use` の当てはめ `fits` に、曲線の初めの点から `reach` の中にある (u, v) の候補ごとの当てはめを
/// 足す
fn refit_from_starts<T: Scalar>(
    surface: &SurfaceRef<T>,
    edge_use: &LoopUse<'_, T>,
    reach: T,
    fits: &mut UseFits<T>,
) {
    let (curve, range, target) = (edge_use.curve, edge_use.range, edge_use.target());
    let starts = ParameterCurve::start_options(surface, curve, range, reach);
    fits.extend(
        starts
            .into_iter()
            .filter_map(|first| ParameterCurve::fitted_from(surface, curve, range, target, first)),
    );
}

/// 稜線の使用 `edge_use` の写し方（当てはめ `fits` の両端の点が着く頂点の候補を求める。両端の候補が同じ写し方は、
/// ずれの小さい方だけを残し、同じずれなら先の当てはめを残す）
fn use_options<T: Scalar>(
    nurbs: &TopoNurbsSurface3D<T>,
    vertices: &HashMap<u64, VertexCandidates<T>>,
    edge_use: &LoopUse<'_, T>,
    fits: UseFits<T>,
) -> Vec<UseOption<T>> {
    let target = edge_use.target();
    let (t_start, t_end) = edge_use.parameters();
    let mut options: Vec<UseOption<T>> = Vec::new();
    for (fitted, deviation) in fits {
        let (Some(start_uv), Some(end_uv)) = (fitted.point_at(t_start), fitted.point_at(t_end))
        else {
            continue;
        };
        let (Some(start), Some(end)) = (
            candidate_of(nurbs, &vertices[&edge_use.start.key], start_uv),
            candidate_of(nurbs, &vertices[&edge_use.end.key], end_uv),
        ) else {
            continue;
        };
        let option = UseOption {
            start,
            end,
            curve: fitted,
            deviation,
            ratio: deviation / target,
        };
        match options
            .iter_mut()
            .find(|other| other.start == start && other.end == end)
        {
            Some(other) if option.ratio < other.ratio => *other = option,
            Some(_) => {}
            None => options.push(option),
        }
    }
    options
}

/// ループ `uses` の、つなぎ目がすべてつながる写し方の組み合わせ（使用ごとの写し方の番号の並び。
/// `MAX_LOOP_CHOICES` まで）
fn joined_choices<T: Scalar>(
    uses: &[LoopUse<'_, T>],
    options: &[Vec<UseOption<T>>],
    vertices: &HashMap<u64, VertexCandidates<T>>,
) -> Vec<Vec<usize>> {
    let first = &vertices[&uses[0].start.key];
    let mut choices = Vec::new();
    let mut chosen = Vec::with_capacity(uses.len());
    for closing in 0..first.uvs.len().max(1) {
        let mut dead = HashSet::new();
        extend_choices(
            options,
            closing,
            closing,
            &mut chosen,
            &mut choices,
            &mut dead,
        );
    }
    choices
}

/// ループごとの組み合わせ `picked` の比べる値
fn choice_key<T: Scalar>(
    loops: &[Vec<LoopUse<'_, T>>],
    loop_options: &[Vec<Vec<UseOption<T>>>],
    loop_choices: &[Vec<Vec<usize>>],
    picked: &[usize],
    same_sense: bool,
) -> ChoiceKey<T> {
    let mut outlines = Vec::with_capacity(loops.len());
    let mut worst = T::ZERO;
    for ((uses, options), (choices, &index)) in loops
        .iter()
        .zip(loop_options)
        .zip(loop_choices.iter().zip(picked))
    {
        let mut outline = Vec::new();
        for ((edge_use, use_options), &option) in uses.iter().zip(options).zip(&choices[index]) {
            let option = &use_options[option];
            worst = worst.max(option.ratio);
            let (t_start, t_end) = edge_use.parameters();
            outline.extend((0..=OUTLINE_SEGMENTS).filter_map(|step| {
                let fraction = T::from_f64(step as f64 / OUTLINE_SEGMENTS as f64);
                option
                    .curve
                    .point_at(t_start + (t_end - t_start) * fraction)
            }));
        }
        outlines.push(outline);
    }
    let area = outlines
        .iter()
        .fold(T::ZERO, |area, outline| area + signed_area(outline));
    let turned = !(if same_sense {
        area > T::ZERO
    } else {
        area < T::ZERO
    });
    ChoiceKey {
        crosses: crosses(&outlines),
        turned,
        exceeds: worst > T::ONE,
        worst,
    }
}

/// 写し方の組み合わせを、使用 `chosen.len()` 番目から延ばす（使用の初めの頂点の候補が `current`。ループを閉じる
/// 頂点の候補が `closing`）。組み合わせが 1 つでもできたか、上限に達したら `true`
///
/// `dead` は、組み合わせのできなかった使用の番号と頂点の候補（`closing` ごと）。同じ行き止まりを探し直さない。
fn extend_choices<T: Scalar>(
    options: &[Vec<UseOption<T>>],
    current: usize,
    closing: usize,
    chosen: &mut Vec<usize>,
    choices: &mut Vec<Vec<usize>>,
    dead: &mut HashSet<(usize, usize)>,
) -> bool {
    if choices.len() >= MAX_LOOP_CHOICES {
        return true;
    }
    let position = chosen.len();
    let Some(use_options) = options.get(position) else {
        if current == closing {
            choices.push(chosen.clone());
            return true;
        }
        return false;
    };
    if dead.contains(&(position, current)) {
        return false;
    }
    let mut joined = false;
    for (index, option) in use_options.iter().enumerate() {
        if option.start == current {
            chosen.push(index);
            joined |= extend_choices(options, option.end, closing, chosen, choices, dead);
            chosen.pop();
        }
    }
    if !joined {
        dead.insert((position, current));
    }
    joined
}

/// (u, v) `uv` が、頂点の候補 `vertex` のどれと同じ点か（候補のない頂点では 0）
fn candidate_of<T: Scalar>(
    nurbs: &TopoNurbsSurface3D<T>,
    vertex: &VertexCandidates<T>,
    uv: Point2D<T>,
) -> Option<usize> {
    if vertex.uvs.is_empty() {
        return Some(0);
    }
    vertex
        .uvs
        .iter()
        .enumerate()
        .filter(|&(_, &candidate)| same_place(nurbs, candidate, uv, vertex.point, vertex.tolerance))
        .min_by(|(_, a), (_, b)| {
            a.distance_to(uv)
                .partial_cmp(&b.distance_to(uv))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|(index, _)| index)
}

/// 閉じた多角形 `outline` の符号付きの面積（左回りが正）
fn signed_area<T: Scalar>(outline: &[Point2D<T>]) -> T {
    let twice = outline
        .iter()
        .zip(outline.iter().cycle().skip(1))
        .fold(T::ZERO, |sum, (a, b)| sum + (a.x() * b.y() - b.x() * a.y()));
    twice / T::from_f64(2.0)
}

/// 閉じた多角形の並び `outlines` の辺のうち、隣り合わない 2 つの辺が、端の点の外で交わるか
fn crosses<T: Scalar>(outlines: &[Vec<Point2D<T>>]) -> bool {
    let segments: Vec<(usize, usize, Point2D<T>, Point2D<T>)> = outlines
        .iter()
        .enumerate()
        .flat_map(|(outline_index, outline)| {
            (0..outline.len()).filter_map(move |index| {
                let (a, b) = (outline[index], outline[(index + 1) % outline.len()]);
                (a != b).then_some((outline_index, index, a, b))
            })
        })
        .collect();
    segments
        .iter()
        .enumerate()
        .any(|(position, &(outline, index, a, b))| {
            segments[position + 1..]
                .iter()
                .any(|&(other_outline, other_index, c, d)| {
                    let count = outlines[outline].len();
                    let adjacent = outline == other_outline
                        && (other_index == (index + 1) % count
                            || index == (other_index + 1) % count);
                    !adjacent && properly_cross(a, b, c, d)
                })
        })
}

/// 線分 `a`〜`b` と `c`〜`d` が、どちらの端の点でもない点で交わるか
fn properly_cross<T: Scalar>(a: Point2D<T>, b: Point2D<T>, c: Point2D<T>, d: Point2D<T>) -> bool {
    let side = |p: Point2D<T>, q: Point2D<T>, r: Point2D<T>| {
        (q.x() - p.x()) * (r.y() - p.y()) - (q.y() - p.y()) * (r.x() - p.x())
    };
    let (d1, d2) = (side(a, b, c), side(a, b, d));
    let (d3, d4) = (side(c, d, a), side(c, d, b));
    ((d1 > T::ZERO && d2 < T::ZERO) || (d1 < T::ZERO && d2 > T::ZERO))
        && ((d3 > T::ZERO && d4 < T::ZERO) || (d3 < T::ZERO && d4 > T::ZERO))
}
