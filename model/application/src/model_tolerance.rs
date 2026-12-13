//! モデルの許容誤差（設計: GEOMETRIC_TOLERANCE_USAGE_RULES.md の「モデルの許容誤差」）

/// モデルの許容誤差（mm）
///
/// モデルで作る B-rep の表の全体の許容誤差（頂点・稜線の許容誤差の下限）。モデルを作るときに決め、形状を持つ
/// モデルでは変えない（形状を持たない間だけ、STEP の読み込みで決め直せる）。モデルファイルに保存する。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModelTolerance(f64);

impl ModelTolerance {
    /// 新しいモデルの既定の値（0.001 mm）
    pub const DEFAULT: Self = Self(1.0e-3);

    /// 値 `value`（mm）のモデルの許容誤差（正の有限の値でなければ `None`）
    pub fn new(value: f64) -> Option<Self> {
        (value > 0.0 && value.is_finite()).then_some(Self(value))
    }

    /// 値（mm）
    pub fn value(self) -> f64 {
        self.0
    }
}
