//! 範囲の中央を通る面上線（設計: TRIMMED_FACE_TESSELLATION_DESIGN.md 13 章）
//!
//! 切れ目を入れた範囲の (u, v) の外接する長方形の中央を通る、u が一定の線と v が一定の線を、範囲の中の区間に切る。
//! 範囲は閉じた多角形の並びで、多角形の左にあるので、線と多角形の辺の交わりを並べ、2 つずつ組にした間が範囲の中に
//! なる。切れ目は左右の多角形の辺が重なるので、同じ値の交わりが 2 つ続き、その両側の区間は 1 つにつなぐ。

use super::FaceRegion;

/// 範囲の中央を通る、u が一定の線と v が一定の線の、範囲の中の区間
#[derive(Debug, Clone, PartialEq)]
pub struct CenterLines {
    /// u が一定の線の u
    pub u: f64,
    /// u が一定の線の、範囲の中の v の区間（小さい順）
    pub v_spans: Vec<(f64, f64)>,
    /// v が一定の線の v
    pub v: f64,
    /// v が一定の線の、範囲の中の u の区間（小さい順）
    pub u_spans: Vec<(f64, f64)>,
}

impl FaceRegion {
    /// 範囲の (u, v) の外接する長方形の中央を通る、u が一定の線と v が一定の線の、範囲の中の区間（範囲に点が
    /// なければ `None`）
    pub fn center_lines(&self) -> Option<CenterLines> {
        let mut points = self.polygons.iter().flatten().map(|point| point.uv);
        let first = points.next()?;
        let (low, high) = points.fold(
            ((first.x(), first.y()), (first.x(), first.y())),
            |(low, high), uv| {
                (
                    (low.0.min(uv.x()), low.1.min(uv.y())),
                    (high.0.max(uv.x()), high.1.max(uv.y())),
                )
            },
        );
        let u = (low.0 + high.0) / 2.0;
        let v = (low.1 + high.1) / 2.0;
        Some(CenterLines {
            u,
            v_spans: self.spans(u, |uv| (uv.x(), uv.y())),
            v,
            u_spans: self.spans(v, |uv| (uv.y(), uv.x())),
        })
    }

    /// 座標 `coordinate` で（線を横切る向きの値、線に沿う値）にしたとき、横切る向きの値が `value` の線の、範囲の
    /// 中の区間（線に沿う値。小さい順）
    fn spans(
        &self,
        value: f64,
        coordinate: impl Fn(crate::Point2D<f64>) -> (f64, f64),
    ) -> Vec<(f64, f64)> {
        let mut crossings: Vec<f64> = self
            .polygons
            .iter()
            .flat_map(|polygon| {
                (0..polygon.len())
                    .map(move |index| (polygon[index].uv, polygon[(index + 1) % polygon.len()].uv))
            })
            .filter_map(|(from, to)| {
                let (a, along_a) = coordinate(from);
                let (b, along_b) = coordinate(to);
                // 端の点が線の上にあるときに 2 回数えないよう、線の小さい側と大きい側を分ける（半開区間）
                ((a <= value) != (b <= value)).then(|| {
                    let t = (value - a) / (b - a);
                    along_a + (along_b - along_a) * t
                })
            })
            .collect();
        crossings.sort_by(f64::total_cmp);
        let mut spans: Vec<(f64, f64)> = Vec::with_capacity(crossings.len() / 2);
        for &[start, end] in crossings.as_chunks::<2>().0 {
            match spans.last_mut() {
                // 切れ目の左右の区間は、1 つにつなぐ
                Some(last) if last.1 == start => last.1 = end,
                _ => spans.push((start, end)),
            }
        }
        spans.retain(|(start, end)| end > start);
        spans
    }
}
