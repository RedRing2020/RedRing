use geo_algorithms::{Aabb3D, LineSegment3D, LineSegment3DProperties};

use cam_algorithms::ProductSurface;
use cam_core::{Tool, ToolPath};

use crate::constants::{KEYFRAME_INTERVAL_MM, SNAPSHOT_GRID_SPACING_MULTIPLE};
use crate::error::SimulationError;
use crate::product_deviation::{ProductDeviations, compare_with_product};
use crate::simulation_artifact::{CuttingSimulationArtifact, StockDexels};
use crate::stock_model::StockModel;
use crate::tri_dexel::{TriDexelModel, dexel_spacing};

mod config;
mod engine;
mod segments;

pub(crate) use segments::is_valid_arc_chord_tolerance;
pub use segments::{
    collect_toolpath_line_segments, collect_toolpath_line_segments_with_arc_options,
};

/// スナップショット保存間隔の指定方法。
#[derive(Debug, Clone, Default)]
pub enum SnapshotInterval {
    /// 工具の半径と、素材の格子の間隔の数倍の、短いほうの移動距離ごと（区間の端点は含めない）
    #[default]
    ByToolAndGrid,
    ByDistance {
        interval_mm: f64,
        include_segment_endpoints: bool,
    },
    ByAutoDistance {
        target_count: usize,
        min_interval_mm: f64,
        include_segment_endpoints: bool,
    },
}

impl SnapshotInterval {
    /// 間隔の指定が有効か（間隔・最小の間隔が正の有限値、目標の記録数が 1 以上）
    pub(crate) fn is_valid(&self) -> bool {
        match *self {
            Self::ByToolAndGrid => true,
            Self::ByDistance { interval_mm, .. } => interval_mm.is_finite() && interval_mm > 0.0,
            Self::ByAutoDistance {
                target_count,
                min_interval_mm,
                ..
            } => target_count > 0 && min_interval_mm.is_finite() && min_interval_mm > 0.0,
        }
    }
}

/// 経路上の位置（どのセグメントのどこか）を表す。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PathPosition {
    pub segment_index: usize,
    pub t: f64,
    pub accumulated_distance: f64,
}

/// 1時点のシミュレーション結果。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SimulationSnapshot {
    pub position: PathPosition,
    /// その区間までの切削を終えた時点の残りの体積
    pub remaining_volume: f64,
}

/// ViewModel連携用のスナップショット出力DTO（単位付きのf64へ正規化）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SimulationSnapshotExport {
    pub segment_index: usize,
    pub segment_t: f64,
    pub accumulated_distance_mm: f64,
    pub remaining_volume_mm3: f64,
}

/// 切削シミュレーション本体（設計: CUTTING_SIMULATION_STOCK_MODEL_DESIGN.md）。
///
/// - 入力: 素材（直方体）・ToolPath・Tool
/// - 素材の正本（`StockModel`）と表示用のトリデクセル（`TriDexelModel`）を作り、
///   経路の距離に沿ったスナップショットの時点と残りの体積を記録する
#[derive(Debug, Clone)]
pub struct CuttingSimulator {
    stock: Aabb3D<f64>,
    interval: SnapshotInterval,
    snapshots: Vec<SimulationSnapshot>,
    /// 各スナップショットの時点までに差し引いた掃引体（切削の区間）の数
    pub(crate) snapshot_applied: Vec<usize>,
    /// 成果物のキーフレームを置くスナップショットの番号
    keyframe_snapshots: Vec<usize>,
    /// 最後に実行した結果の表示用のトリデクセル
    pub(crate) dexels: Option<TriDexelModel>,
    /// 最後に実行した結果の、最後の時点の素材と製品形状の比較
    product_deviations: Option<ProductDeviations>,
    /// 最後に実行した結果の、始まりの素材の素材の範囲から変わったデクセル
    start_stock: StockDexels,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct SnapshotConfig {
    pub(super) actual_interval_mm: f64,
    pub(super) include_endpoints: bool,
}

impl CuttingSimulator {
    /// 新しいシミュレータを作成する。
    pub fn new(stock: Aabb3D<f64>, interval: SnapshotInterval) -> Self {
        Self {
            stock,
            interval,
            snapshots: Vec::new(),
            snapshot_applied: Vec::new(),
            keyframe_snapshots: Vec::new(),
            dexels: None,
            product_deviations: None,
            start_stock: StockDexels::default(),
        }
    }

    /// 記録済みスナップショットを取得する。
    pub fn snapshots(&self) -> &[SimulationSnapshot] {
        &self.snapshots
    }

    /// 記録済みスナップショットをViewModel連携向けDTOへ変換して返す。
    pub fn snapshot_exports_f64(&self) -> Vec<SimulationSnapshotExport> {
        self.snapshots
            .iter()
            .map(|snapshot| SimulationSnapshotExport {
                segment_index: snapshot.position.segment_index,
                segment_t: snapshot.position.t,
                accumulated_distance_mm: snapshot.position.accumulated_distance,
                remaining_volume_mm3: snapshot.remaining_volume,
            })
            .collect()
    }

    /// 最後に実行した結果の成果物の中身（実行していない場合は `None`）
    pub fn artifact(&self) -> Option<CuttingSimulationArtifact> {
        let dexels = self.dexels.as_ref()?;
        Some(CuttingSimulationArtifact {
            snapshots: self.snapshot_exports_f64(),
            snapshot_applied: self.snapshot_applied.clone(),
            grids: dexels.layouts(),
            keyframe_snapshots: self.keyframe_snapshots.clone(),
            keyframe_changes: dexels.keyframe_changes().clone(),
            product_deviations: self.product_deviations.clone(),
            start_stock: self.start_stock.clone(),
        })
    }

    /// 最後に実行した結果の、最後の時点の素材の範囲から変わったデクセル（実行していない場合は `None`）
    pub(crate) fn end_stock(&self) -> Option<StockDexels> {
        Some(self.dexels.as_ref()?.stock_dexels())
    }

    /// 最後に実行した結果の最後の時点の素材を、製品形状 `surface` と比べ、成果物に加える（判定の許容値は
    /// `tolerance`。実行していない場合は何もしない）
    pub fn compare_with_product(&mut self, surface: &ProductSurface, tolerance: f64) {
        if let Some(dexels) = &self.dexels {
            self.product_deviations = Some(compare_with_product(dexels, surface, tolerance));
        }
    }

    /// ToolPathをシミュレーションする。
    ///
    /// 円弧は弦の許容誤差 `arc_chord_tolerance` で直線の区間の列にする。トリデクセルの格子の間隔は、素材の精度
    /// `precision` と工具の半径から決める（`dexel_spacing`）。
    ///
    /// # Errors
    ///
    /// 経路が空の場合・工具がフラット・ボールエンドミルでない場合・記録の間隔が不正な場合・弦の許容誤差が有限でない・
    /// 下限より小さい場合。
    pub fn simulate(
        &mut self,
        toolpath: &ToolPath<f64>,
        tool: &Tool<f64>,
        precision: f64,
        arc_chord_tolerance: f64,
    ) -> Result<(), SimulationError> {
        self.simulate_reporting(
            toolpath,
            tool,
            arc_chord_tolerance,
            dexel_spacing(tool.radius(), precision),
            StockDexels::default(),
            &mut |_, _| {},
        )
    }

    /// [`Self::simulate`] と同じくシミュレーションし、掃引体をトリデクセルから差し引く前に、`progress` に差し引いた
    /// 掃引体の数と、差し引く掃引体の数を知らせる（掃引体を作る間・記録の時点を決める間は知らせない）
    ///
    /// 円弧は弦の許容誤差 `arc_chord_tolerance` で直線の区間の列にする。格子の間隔は `spacing` 以下とし、素材の
    /// 範囲を始まりの素材 `start`（素材の範囲から変わったデクセル。格子は素材と `spacing` から決まるもの）に変えて
    /// から差し引く。
    pub(crate) fn simulate_reporting(
        &mut self,
        toolpath: &ToolPath<f64>,
        tool: &Tool<f64>,
        arc_chord_tolerance: f64,
        spacing: f64,
        start: StockDexels,
        progress: &mut dyn FnMut(usize, usize),
    ) -> Result<(), SimulationError> {
        let segments = collect_toolpath_line_segments(toolpath, arc_chord_tolerance)?;
        if segments.is_empty() {
            return Err(SimulationError::EmptyToolpath);
        }
        let model = StockModel::from_segments(self.stock, &segments, tool)?;
        let config = self.calculate_snapshot_config(
            segments
                .iter()
                .map(|(segment, _)| segment_length(segment))
                .sum(),
            tool.radius().min(SNAPSHOT_GRID_SPACING_MULTIPLE * spacing),
        )?;
        self.record_snapshots(&segments, config);
        self.keyframe_snapshots = keyframe_snapshots(&self.snapshots, KEYFRAME_INTERVAL_MM);
        let keyframe_applied: Vec<usize> = self
            .keyframe_snapshots
            .iter()
            .map(|&snapshot| self.snapshot_applied[snapshot])
            .collect();
        let dexels = TriDexelModel::from_stock_model_reporting(
            &model,
            spacing,
            &start,
            &keyframe_applied,
            progress,
        );
        for (snapshot, &applied) in self.snapshots.iter_mut().zip(&self.snapshot_applied) {
            snapshot.remaining_volume = dexels.remaining_volume_at(applied);
        }
        self.dexels = Some(dexels);
        self.product_deviations = None;
        self.start_stock = start;
        Ok(())
    }
}

/// キーフレームを置くスナップショットの番号（前のキーフレーム（最初は経路の始まり）から経路の距離で `interval_mm`
/// 以上進んだ最初の時点と、最後の時点）
fn keyframe_snapshots(snapshots: &[SimulationSnapshot], interval_mm: f64) -> Vec<usize> {
    let mut keyframes = Vec::new();
    let mut last_distance = 0.0;
    for (index, snapshot) in snapshots.iter().enumerate() {
        let distance = snapshot.position.accumulated_distance;
        if distance - last_distance >= interval_mm || index + 1 == snapshots.len() {
            keyframes.push(index);
            last_distance = distance;
        }
    }
    keyframes
}

/// 線分の長さ
fn segment_length(segment: &LineSegment3D<f64>) -> f64 {
    segment.start_point().distance_to(segment.end_point())
}
