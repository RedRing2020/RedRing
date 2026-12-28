//! STEP ファイルの読み込みの段 4（製品構造）（設計: BREP_AND_STEP_IMPORT_DESIGN.md 4.1・10 章）
//!
//! 段 1〜3（`geo_step`）で作った B-rep を、製品構造（製品・アセンブリの出現・配置）に沿ってたどり、製品ごとに部品の
//! 定義（その形状のシェルと子の出現）を作る（設計: PRODUCT_STRUCTURE_DESIGN.md 4 章）。同じ部品は、何か所に置かれて
//! いても定義を 1 つだけ作る。STEP の根の製品は、根の出現で置く。製品構造に含まれない B-rep は、配置なしのルートの
//! 形状のシェルにする。出現の配置は、子の製品の座標から親の製品の座標への変換のまま持ち、`geo_step` が配置の記録から
//! 作る（座標系の作り方を 1 か所にまとめる）。

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fmt;
use std::ops::ControlFlow;
use std::rc::Rc;
use std::sync::Arc;

use geo_contracts::{NurbsCurve3DProperties, NurbsSurface3DProperties, ToleranceSettings};
use geo_entity::Metadata;
use geo_shapes::{CurveRef, SurfaceRef};
use geo_step::geometry::{Geometries, PlacementError, rigid_transformation};
use geo_step::record::Records;
use geo_step::syntax::{Limits, SyntaxError, SyntaxErrorKind};
use geo_step::topology::{BuildError, Built, Correction, ImportToleranceSettings, Topologies};
use geo_topology::{Brep, TopologyToleranceSettings};

use super::product_structure::MAX_OCCURRENCE_DEPTH;
use super::{ShellSource, SimilarityTransform3D};
use crate::background_task::TaskFailure;
use crate::model_tolerance::ModelTolerance;

/// アセンブリの深さ（たどる出現の数）の上限。製品構造の道筋の深さの上限より、根の製品を置く根の出現の分だけ小さい
const MAX_ASSEMBLY_DEPTH: usize = MAX_OCCURRENCE_DEPTH - 1;
/// 出現をたどる回数の上限（共有した部分アセンブリでの増えすぎを止める）
const MAX_OCCURRENCE_VISITS: usize = 100_000;
/// 1 つのファイルの面の数の上限（置いた所ごとに数える）
const MAX_FACES_PER_FILE: usize = 5_000_000;
/// 1 つのファイルで、作った B-rep の曲線・曲面の制御点の合計の上限（同じ部品の出現は B-rep を共有するので、
/// B-rep ごとに数える）
const MAX_CONTROL_POINTS_PER_FILE: usize = 50_000_000;
/// 読み込みで頂点・稜線の許容誤差を広げるときの設定（設計: BREP_AND_STEP_IMPORT_DESIGN.md 6.1）。要素の許容誤差の
/// 上限は、読み込む立体の大きさ（外形の箱の対角の長さ）の 1e-3 倍。広げるときは、測ったずれの 2 倍にする（要素と、要素を使う稜線・面の離れを、要素の許容誤差の半分に収める）
const IMPORT_TOLERANCE_SETTINGS: ImportToleranceSettings = ImportToleranceSettings {
    limit_ratio: 1.0e-3,
    deviation_factor: 2.0,
};

/// エンティティの属性に残す、立体の名前のキー
pub const SOLID_NAME_KEY: &str = "step.solid_name";
/// エンティティの属性に残す、製品の名前のキー
pub const PRODUCT_NAME_KEY: &str = "step.product_name";

/// STEP ファイルを読めない理由
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepImportError {
    /// ファイルが、構文の段の上限（大きさ・エンティティの表のメモリの量・入れ子の深さ・複合のエンティティの部分の
    /// 数）を超える（超えた上限は、ログに出す）
    TooLarge,
    /// 構文の誤り
    Syntax(SyntaxError),
    /// 段 4 の上限を超えた
    Limit(StepImportLimit),
    /// 形状が 1 つも読めない
    NoShapes,
}

impl fmt::Display for StepImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge => f.write_str("the file exceeds the limits of the syntax"),
            Self::Syntax(error) => write!(f, "{error}"),
            Self::Limit(limit) => write!(f, "the file exceeds the limit of {limit:?}"),
            Self::NoShapes => f.write_str("no shapes can be read"),
        }
    }
}

impl std::error::Error for StepImportError {}

/// 段 4 の上限（設計 4.3）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepImportLimit {
    /// アセンブリの深さ（製品の参照の輪を含む）
    AssemblyDepth,
    /// 出現をたどる回数
    OccurrenceVisits,
    /// 1 つのファイルの面の数
    FacesPerFile,
    /// 1 つのファイルの、曲線・曲面の制御点の合計
    ControlPointsPerFile,
    /// 加えた後の製品形状の全体の、出現の道筋の数（モデルファイルを開くときの上限と同じ）
    OccurrencePaths,
    /// 加えた後の製品形状の全体の、道筋に置いた定義のシェルの面の数（モデルファイルを開くときの上限と同じ）
    PlacedFaces,
    /// 出現の配置を重ねた全体の配置が、数で表せる範囲を超える
    PlacementRange,
}

/// 読み込みの結果（画面には、外した要素・外した出現・配置なしで読んだ出現の数を種類ごとに出し、要素ごとの理由は
/// ログに出す）
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StepImportReport {
    /// 置いたシェルの数（同じ部品の定義のシェルは、置いた所ごとに数える）
    pub shells: usize,
    /// 読めた立体の数（同じ部品は 1 回）
    pub solids: usize,
    /// 外した面・シェル・立体の数
    pub skipped_elements: usize,
    /// 直した向きの数（面を裏返した・ループを逆にした）
    pub reoriented: usize,
    /// 広げた頂点・稜線の許容誤差の数
    pub widened_tolerances: usize,
    /// 配置を読めず、配置なしで読んだ出現の数
    pub unplaced_occurrences: usize,
    /// 回転と移動でない配置（拡大・鏡映）のため外した出現の数
    pub skipped_occurrences: usize,
    /// ファイルの許容誤差が、モデルの許容誤差より大きい（データの精度がモデルより粗い）ときの、その値
    pub coarse_tolerance: Option<CoarseTolerance>,
}

/// モデルの許容誤差より大きい、ファイルの許容誤差（mm）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CoarseTolerance {
    /// ファイルの許容誤差（読めた立体・シェルを要素に持つ表現の文脈の許容誤差の最大。頂点・稜線の許容誤差の初めの
    /// 値を決める文脈）
    pub file: f64,
    /// モデルの許容誤差
    pub model: f64,
}

/// STEP の読み込みの段
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepImportStage {
    /// 構文を読む
    Syntax,
    /// エンティティを、幾何と位相の記録にする
    Records,
    /// 曲線・曲面を作る
    Geometry,
    /// B-rep を作り、製品構造に沿ってシェルにする
    Topology,
    /// 表示用の三角形を作る
    DisplayMeshes,
}

impl StepImportStage {
    /// 全体を [`PROGRESS_TOTAL`] としたときの、段の初めまでの量と、段の量（段にかかる時間の、おおよその割合）
    const fn span(self) -> (u32, u32) {
        match self {
            Self::Syntax => (0, 50),
            Self::Records => (50, 50),
            Self::Geometry => (100, 20),
            Self::Topology => (120, 530),
            Self::DisplayMeshes => (650, 350),
        }
    }
}

/// 読み込みの全体の量
const PROGRESS_TOTAL: u32 = 1000;

/// STEP の読み込みの進み具合（段と、段ごとの重みでまとめた全体の量）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepImportProgress {
    /// 今の段
    pub stage: StepImportStage,
    /// 全体のうち、済んだ量
    pub done: u32,
    /// 全体の量
    pub total: u32,
}

impl StepImportProgress {
    /// 段 `stage` で、全体の数 `total` のうち `done` が済んだときの、全体の進み具合
    pub(crate) fn in_stage(stage: StepImportStage, done: usize, total: usize) -> Self {
        let (start, span) = stage.span();
        let within = if total == 0 {
            0
        } else {
            // 済んだ数は、全体の数までにそろえる（段の量を超えない）
            (done.min(total) as u128 * u128::from(span) / total as u128) as u32
        };
        Self {
            stage,
            done: start + within,
            total: PROGRESS_TOTAL,
        }
    }
}

/// 読み込んだシェル（B-rep・元の要素・名前）
pub(crate) struct ImportedShell {
    pub(crate) brep: Arc<Brep<f64>>,
    pub(crate) source: ShellSource,
    pub(crate) metadata: Metadata,
}

/// 読み込んだ部品の定義（STEP の製品ごと）
pub(crate) struct ImportedDefinition {
    /// 製品の定義のエンティティの番号
    pub(crate) product: u64,
    /// 製品の名前
    pub(crate) name: String,
    /// 定義のシェル（[`ImportedShapes::shells`] の位置）
    pub(crate) shells: Vec<usize>,
    pub(crate) occurrences: Vec<ImportedOccurrence>,
}

/// 読み込んだ出現
pub(crate) struct ImportedOccurrence {
    /// 置く定義（[`ImportedShapes::definitions`] の位置）
    pub(crate) definition: usize,
    /// 子の製品の座標から、親の製品の座標への変換
    pub(crate) placement: SimilarityTransform3D<f64>,
    /// 出現の名前
    pub(crate) name: String,
    /// 出現のエンティティの番号（根の製品を置く根の出現は `None`）
    pub(crate) source: Option<u64>,
}

/// 読み込んだ形状（製品構造と、そのシェル）
pub(crate) struct ImportedShapes {
    /// ファイルの名前
    pub(crate) file_name: String,
    /// シェル（定義のシェルと、ルートの形状のシェル）
    pub(crate) shells: Vec<ImportedShell>,
    /// 部品の定義（初めてたどった順）
    pub(crate) definitions: Vec<ImportedDefinition>,
    /// 根の出現（STEP の根の製品ごと）
    pub(crate) roots: Vec<ImportedOccurrence>,
    /// ルートの形状のシェル（製品構造でたどれなかった B-rep。`shells` の位置）
    pub(crate) root_shells: Vec<usize>,
}

/// 進み具合を受け取り、続けるか止めるかを返す閉包
pub(crate) type ReportProgress<'a> = dyn FnMut(StepImportProgress) -> ControlFlow<()> + 'a;

/// 段 1〜3 まで読んだ STEP（幾何と位相の記録と、曲線・曲面。B-rep はまだ作らない）
pub(crate) struct StepContents {
    records: Records,
    geometries: Geometries,
}

impl StepContents {
    /// ファイルの許容誤差（mm）。立体・シェルを載せた表現の文脈の許容誤差の最大（なければ `None`）
    pub(crate) fn file_tolerance(&self) -> Option<f64> {
        self.records
            .representations
            .values()
            .filter_map(|representation| self.records.contexts.get(&representation.context))
            .filter_map(|context| context.uncertainty_mm)
            .filter(|value| value.is_finite() && *value > 0.0)
            .reduce(f64::max)
    }
}

/// STEP のバイト列 `bytes` を、段 1〜3（構文・記録・曲線と曲面）まで読む
///
/// 段の初めと、段の中の区切り（エンティティ 4,096 個ごと）で、`progress` に進み具合を知らせる。
///
/// # Errors
///
/// 構文の誤り、構文の段の上限を超える場合。`progress` が止めると返した場合（[`TaskFailure::Cancelled`]）。
pub(crate) fn read_contents(
    bytes: &[u8],
    progress: &mut ReportProgress<'_>,
) -> Result<StepContents, TaskFailure<StepImportError>> {
    let mut report_stage = |stage: StepImportStage, done: usize, total: usize| {
        progress(StepImportProgress::in_stage(stage, done, total))
    };

    begin(&mut report_stage, StepImportStage::Syntax)?;
    let file = geo_step::syntax::parse(bytes, &Limits::default(), &mut |done, total| {
        report_stage(StepImportStage::Syntax, done, total)
    })
    .map_err(|error| match error.kind {
        SyntaxErrorKind::Cancelled => TaskFailure::Cancelled,
        SyntaxErrorKind::TooLarge
        | SyntaxErrorKind::TableTooLarge
        | SyntaxErrorKind::TooDeep
        | SyntaxErrorKind::TooManyRecords => {
            tracing::warn!(limit = ?error.kind, line = error.line, "STEP file exceeds a limit of the syntax");
            TaskFailure::Failed(StepImportError::TooLarge)
        }
        _ => TaskFailure::Failed(StepImportError::Syntax(error)),
    })?;

    begin(&mut report_stage, StepImportStage::Records)?;
    let records = geo_step::record::read(file, &mut |done, total| {
        report_stage(StepImportStage::Records, done, total)
    })
    .map_err(|geo_step::Cancelled| TaskFailure::Cancelled)?;

    begin(&mut report_stage, StepImportStage::Geometry)?;
    let tolerances = geometry_tolerances();
    let geometries = geo_step::geometry::convert(&records, &tolerances, &mut |done, total| {
        report_stage(StepImportStage::Geometry, done, total)
    })
    .map_err(|geo_step::Cancelled| TaskFailure::Cancelled)?;
    Ok(StepContents {
        records,
        geometries,
    })
}

/// 段 1〜3 まで読んだ STEP `contents`（ファイルの名前 `file_name`）から、モデルの許容誤差 `model_tolerance` で
/// B-rep を作り、部品の定義と出現、そのシェルにする（B-rep の全体の許容誤差を、モデルの許容誤差にする）
///
/// 段の初めと、B-rep を作る段の表現の要素ごとに、`progress` に進み具合を知らせる。
///
/// # Errors
///
/// 上限を超える、形状が 1 つも読めない場合。`progress` が止めると返した場合（[`TaskFailure::Cancelled`]）。
pub(crate) fn build_shapes(
    contents: StepContents,
    file_name: &str,
    model_tolerance: ModelTolerance,
    progress: &mut ReportProgress<'_>,
) -> Result<(ImportedShapes, StepImportReport), TaskFailure<StepImportError>> {
    let mut report_stage = |stage: StepImportStage, done: usize, total: usize| {
        progress(StepImportProgress::in_stage(stage, done, total))
    };
    let StepContents {
        records,
        geometries,
    } = contents;
    let tolerances = ToleranceSettings::<f64>::standard();

    begin(&mut report_stage, StepImportStage::Topology)?;
    let topologies = geo_step::topology::build(
        &records,
        &geometries,
        TopologyToleranceSettings::new(model_tolerance.value()),
        IMPORT_TOLERANCE_SETTINGS,
        &mut |done, total| report_stage(StepImportStage::Topology, done, total),
    )
    .map_err(|error| match error {
        BuildError::Cancelled => TaskFailure::Cancelled,
        BuildError::Brep(_) => TaskFailure::Failed(StepImportError::NoShapes),
    })?;
    let mut report = report_and_log(&records, &geometries, &topologies);
    report.coarse_tolerance = coarse_tolerance(&records, &topologies, model_tolerance);
    let (shapes, placed) =
        Expansion::new(&records, topologies, &tolerances, file_name, &mut report)
            .run()
            .map_err(TaskFailure::Failed)?;
    if shapes.shells.is_empty() {
        return Err(TaskFailure::Failed(StepImportError::NoShapes));
    }
    report.shells = placed;
    Ok((shapes, report))
}

/// 段 `stage` の初めを知らせる（区切りに届かない小さなファイルでも、段の間で止められるようにする）
fn begin(
    report_stage: &mut impl FnMut(StepImportStage, usize, usize) -> ControlFlow<()>,
    stage: StepImportStage,
) -> Result<(), TaskFailure<StepImportError>> {
    match report_stage(stage, 0, 1) {
        ControlFlow::Continue(()) => Ok(()),
        ControlFlow::Break(()) => Err(TaskFailure::Cancelled),
    }
}

/// 段 1〜3 で外した要素・直したことを、件数にまとめ、要素ごとにログに出す
fn report_and_log(
    records: &Records,
    geometries: &geo_step::geometry::Geometries,
    topologies: &Topologies,
) -> StepImportReport {
    for skipped in &records.skipped {
        tracing::info!(id = skipped.id, name = %skipped.name, reason = ?skipped.reason, "STEP element skipped");
    }
    for skipped in &geometries.skipped {
        tracing::info!(id = skipped.id, reason = ?skipped.reason, "STEP geometry skipped");
    }
    for skipped in &topologies.skipped {
        tracing::warn!(id = skipped.id, cause = skipped.cause, reason = ?skipped.reason, "STEP element skipped");
    }
    let mut report = StepImportReport {
        skipped_elements: topologies.skipped.len(),
        ..StepImportReport::default()
    };
    for built in &topologies.items {
        if built.solid.is_some() {
            report.solids += 1;
        }
        for correction in &built.corrections {
            tracing::info!(item = built.item, ?correction, "STEP shape corrected");
            match correction {
                Correction::FaceReversed { .. } | Correction::LoopReversed { .. } => {
                    report.reoriented += 1;
                }
                Correction::VertexToleranceWidened { .. }
                | Correction::EdgeToleranceWidened { .. } => report.widened_tolerances += 1,
                _ => {}
            }
        }
        if !built.unoriented_faces.is_empty() {
            tracing::warn!(item = built.item, faces = ?built.unoriented_faces, "STEP faces with undecided orientation");
        }
        if !built.open_shells.is_empty() {
            tracing::warn!(item = built.item, shells = ?built.open_shells, "STEP closed shells that are not closed");
        }
    }
    if topologies.tolerance_below_precision {
        tracing::warn!("the tolerance is below the precision of the coordinates of the STEP file");
    }
    report
}

/// 読めた立体・シェルを要素に持つ表現の文脈（頂点・稜線の許容誤差の初めの値を決める文脈）の許容誤差のうち、
/// モデルの許容誤差 `model_tolerance` より大きいものの最大（なければ `None`。警告をログに出す）。配置だけの表現など、
/// 頂点・稜線の許容誤差を決めない表現の文脈は見ない
fn coarse_tolerance(
    records: &Records,
    topologies: &Topologies,
    model_tolerance: ModelTolerance,
) -> Option<CoarseTolerance> {
    let built: HashSet<u64> = topologies.items.iter().map(|built| built.item).collect();
    let file = records
        .representations
        .values()
        .filter(|representation| representation.items.iter().any(|item| built.contains(item)))
        .filter_map(|representation| records.contexts.get(&representation.context))
        .filter_map(|context| context.uncertainty_mm)
        .filter(|value| value.is_finite() && *value > model_tolerance.value())
        .reduce(f64::max)?;
    let coarse = CoarseTolerance {
        file,
        model: model_tolerance.value(),
    };
    tracing::warn!(
        file_tolerance = coarse.file,
        model_tolerance = coarse.model,
        "the tolerance of the STEP file is larger than the model tolerance"
    );
    Some(coarse)
}

/// 作った B-rep の、展開に使う中身（B-rep は、初めに使うときに共有の表に移す）
struct Item {
    /// 表現の要素のファイルの番号
    item: u64,
    /// B-rep の面の順の、元の面のエンティティの番号
    faces: Vec<u64>,
    face_count: usize,
    /// まだ共有の表に移していない B-rep
    brep: Option<Brep<f64>>,
    /// 共有の表
    shared: Option<Arc<Brep<f64>>>,
}

/// 製品構造の展開
struct Expansion<'a> {
    records: &'a Records,
    tolerances: &'a ToleranceSettings<f64>,
    file_name: &'a str,
    report: &'a mut StepImportReport,
    items: Vec<Item>,
    /// 表現の要素から、その要素から作った B-rep（`items` の位置）
    items_of: HashMap<u64, Vec<usize>>,
    /// 形状の表現の間のつながり（向きを問わない）
    links: HashMap<u64, Vec<u64>>,
    /// 親の製品から、その出現
    children: BTreeMap<u64, Vec<u64>>,
    /// 製品の形状の表現（つながりをたどったものも含む。製品ごとに 1 回だけ集める）
    representations: HashMap<u64, Rc<HashSet<u64>>>,
    /// 製品構造でたどった（外した出現の下も含む）B-rep
    reached: HashSet<usize>,
    /// 製品から、その部品の定義（`shapes.definitions` の位置）
    definition_of: HashMap<u64, usize>,
    /// 部品の定義（`shapes.definitions` の位置）ごとの、外した子・配置を読めなかった子（同じ製品をまたたどるときに、
    /// 置いた所ごとに数える）
    child_notes: HashMap<usize, ChildNotes>,
    /// たどった（外した出現の下も含む）製品
    seen_products: HashSet<u64>,
    /// たどっている出現の並びの製品（定義の参照の輪を見つける）
    visiting: HashSet<u64>,
    visits: usize,
    faces: usize,
    control_points: usize,
    /// 置いたシェルの数（出現ごと）
    placed_shells: usize,
    shapes: ImportedShapes,
}

/// 部品の定義の、子の出現のうち、外したもの（子の製品）と、配置を読めなかったものの数
#[derive(Debug, Clone, Default)]
struct ChildNotes {
    skipped: Vec<u64>,
    unplaced: usize,
}

impl<'a> Expansion<'a> {
    fn new(
        records: &'a Records,
        topologies: Topologies,
        tolerances: &'a ToleranceSettings<f64>,
        file_name: &'a str,
        report: &'a mut StepImportReport,
    ) -> Self {
        let items: Vec<Item> = topologies
            .items
            .into_iter()
            .map(|built| Item {
                item: built.item,
                faces: source_faces(&built),
                face_count: built.brep.face_count(),
                brep: Some(built.brep),
                shared: None,
            })
            .collect();
        let mut items_of: HashMap<u64, Vec<usize>> = HashMap::new();
        for (position, item) in items.iter().enumerate() {
            items_of.entry(item.item).or_default().push(position);
        }
        let mut links: HashMap<u64, Vec<u64>> = HashMap::new();
        for &(first, second) in &records.representation_links {
            links.entry(first).or_default().push(second);
            links.entry(second).or_default().push(first);
        }
        let mut children: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        for (&id, occurrence) in &records.occurrences {
            children.entry(occurrence.parent).or_default().push(id);
        }
        Self {
            records,
            tolerances,
            file_name,
            report,
            items,
            items_of,
            links,
            children,
            representations: HashMap::new(),
            reached: HashSet::new(),
            definition_of: HashMap::new(),
            child_notes: HashMap::new(),
            seen_products: HashSet::new(),
            visiting: HashSet::new(),
            visits: 0,
            faces: 0,
            control_points: 0,
            placed_shells: 0,
            shapes: ImportedShapes {
                file_name: file_name.to_string(),
                shells: Vec::new(),
                definitions: Vec::new(),
                roots: Vec::new(),
                root_shells: Vec::new(),
            },
        }
    }

    /// 製品構造をたどり、読んだ形状と、置いたシェルの数（出現ごと）を返す
    fn run(mut self) -> Result<(ImportedShapes, usize), StepImportError> {
        let child_products: HashSet<u64> = self
            .records
            .occurrences
            .values()
            .map(|occurrence| occurrence.child)
            .collect();
        let roots: Vec<u64> = self
            .records
            .products
            .keys()
            .copied()
            .filter(|product| !child_products.contains(product))
            .collect();
        for root in roots {
            // 形状も子の出現もない製品は、定義にしない
            if self.positions_of(root).is_empty() && !self.children.contains_key(&root) {
                continue;
            }
            let definition = self.visit(root, 0)?;
            self.shapes.roots.push(ImportedOccurrence {
                definition,
                placement: SimilarityTransform3D::identity(),
                name: String::new(),
                source: None,
            });
        }
        // 根からたどれない出現は、根のない輪（またはその下）にある
        if self.records.occurrences.values().any(|occurrence| {
            self.records.products.contains_key(&occurrence.parent)
                && !self.seen_products.contains(&occurrence.parent)
        }) {
            return Err(StepImportError::Limit(StepImportLimit::AssemblyDepth));
        }
        // 製品構造でたどれなかった B-rep は、配置なしのルートの形状のシェルにする
        for position in 0..self.items.len() {
            if !self.reached.contains(&position) {
                self.place_faces(position)?;
                if let Some(shell) = self.shell(position, None)? {
                    self.shapes.root_shells.push(shell);
                }
            }
        }
        Ok((self.shapes, self.placed_shells))
    }

    /// 製品 `product` を、深さ `depth`（たどった出現の数）で置き、その部品の定義を返す（定義は、初めてたどったときに
    /// 作る。同じ製品をまたたどるときは、上限と警告を置いた所ごとに数えるために、作った子の出現と外した子をたどる）
    fn visit(&mut self, product: u64, depth: usize) -> Result<usize, StepImportError> {
        self.count_visit(depth)?;
        self.seen_products.insert(product);
        // 出現の並びの中に同じ製品があれば、輪になる
        if !self.visiting.insert(product) {
            return Err(StepImportError::Limit(StepImportLimit::AssemblyDepth));
        }
        let positions = self.positions_of(product);
        for &position in &positions {
            self.reached.insert(position);
            self.place_faces(position)?;
        }
        let definition = match self.definition_of.get(&product) {
            Some(&definition) => {
                let children: Vec<u64> = self.shapes.definitions[definition]
                    .occurrences
                    .iter()
                    .map(|occurrence| self.shapes.definitions[occurrence.definition].product)
                    .collect();
                for child in children {
                    self.visit(child, depth + 1)?;
                }
                let notes = self
                    .child_notes
                    .get(&definition)
                    .cloned()
                    .unwrap_or_default();
                self.report.unplaced_occurrences += notes.unplaced;
                self.report.skipped_occurrences += notes.skipped.len();
                for child in notes.skipped {
                    self.mark_reached(child, depth + 1)?;
                }
                definition
            }
            None => self.define(product, depth, &positions)?,
        };
        self.visiting.remove(&product);
        Ok(definition)
    }

    /// 製品 `product`（深さ `depth`。形状は B-rep `positions`）の部品の定義を作り、子の出現をたどる
    fn define(
        &mut self,
        product: u64,
        depth: usize,
        positions: &[usize],
    ) -> Result<usize, StepImportError> {
        let definition = self.shapes.definitions.len();
        let name = self
            .records
            .products
            .get(&product)
            .map(|product| product.name.clone())
            .unwrap_or_default();
        self.shapes.definitions.push(ImportedDefinition {
            product,
            name,
            shells: Vec::new(),
            occurrences: Vec::new(),
        });
        self.definition_of.insert(product, definition);
        for &position in positions {
            if let Some(shell) = self.shell(position, Some(product))? {
                self.shapes.definitions[definition].shells.push(shell);
            }
        }
        let mut notes = ChildNotes::default();
        for id in self.children.get(&product).cloned().unwrap_or_default() {
            let Some(occurrence) = self.records.occurrences.get(&id) else {
                continue;
            };
            let unplaced = self.report.unplaced_occurrences;
            let placement = self.local_placement(id, depth)?;
            notes.unplaced += self.report.unplaced_occurrences - unplaced;
            let Some(placement) = placement else {
                notes.skipped.push(occurrence.child);
                continue;
            };
            let child = self.visit(occurrence.child, depth + 1)?;
            self.shapes.definitions[definition]
                .occurrences
                .push(ImportedOccurrence {
                    definition: child,
                    placement,
                    name: occurrence.name.clone(),
                    source: Some(id),
                });
        }
        self.child_notes.insert(definition, notes);
        Ok(definition)
    }

    /// 出現 `id`（親の深さ `depth`）の配置（子の製品の座標から、親の製品の座標への変換）。拡大・鏡映の配置の出現は
    /// 外し、その下の B-rep をたどったものとして `None` を返す
    fn local_placement(
        &mut self,
        id: u64,
        depth: usize,
    ) -> Result<Option<SimilarityTransform3D<f64>>, StepImportError> {
        let occurrence = &self.records.occurrences[&id];
        let Some(placement) = occurrence.placement.as_ref() else {
            tracing::warn!(
                occurrence = id,
                "a STEP occurrence without a placement is read in place"
            );
            self.report.unplaced_occurrences += 1;
            return Ok(Some(SimilarityTransform3D::identity()));
        };
        // 関係の 2 つ目の表現が子の形状なら、逆の変換にする
        let child = self.representations_of(occurrence.child);
        let reversed = child.contains(&placement.representation_2)
            && !child.contains(&placement.representation_1);
        match rigid_transformation(
            self.records,
            &placement.transformation,
            reversed,
            self.tolerances,
        ) {
            Ok(local) => Ok(Some(local)),
            Err(PlacementError::Geometry(reason)) => {
                tracing::warn!(
                    occurrence = id,
                    ?reason,
                    "a STEP occurrence with an unreadable placement is read in place"
                );
                self.report.unplaced_occurrences += 1;
                Ok(Some(SimilarityTransform3D::identity()))
            }
            Err(PlacementError::NotRigid) => {
                tracing::warn!(
                    occurrence = id,
                    "a STEP occurrence placed with a scale or a mirror is skipped"
                );
                self.report.skipped_occurrences += 1;
                // 外した出現の下の B-rep は、配置なしでも読まない
                self.mark_reached(occurrence.child, depth + 1)?;
                Ok(None)
            }
        }
    }

    /// 製品 `product` とその下の出現の B-rep を、たどったものとする（加えない）
    fn mark_reached(&mut self, product: u64, depth: usize) -> Result<(), StepImportError> {
        if depth > MAX_ASSEMBLY_DEPTH {
            return Err(StepImportError::Limit(StepImportLimit::AssemblyDepth));
        }
        self.seen_products.insert(product);
        self.visits += 1;
        if self.visits > MAX_OCCURRENCE_VISITS {
            return Err(StepImportError::Limit(StepImportLimit::OccurrenceVisits));
        }
        let positions = self.positions_of(product);
        self.reached.extend(positions);
        for id in self.children.get(&product).cloned().unwrap_or_default() {
            if let Some(occurrence) = self.records.occurrences.get(&id) {
                self.mark_reached(occurrence.child, depth + 1)?;
            }
        }
        Ok(())
    }

    /// 深さ `depth`（たどった出現の数）の製品をたどることを、深さと回数の上限で確かめる
    fn count_visit(&mut self, depth: usize) -> Result<(), StepImportError> {
        if depth > MAX_ASSEMBLY_DEPTH {
            return Err(StepImportError::Limit(StepImportLimit::AssemblyDepth));
        }
        self.visits += 1;
        if self.visits > MAX_OCCURRENCE_VISITS {
            return Err(StepImportError::Limit(StepImportLimit::OccurrenceVisits));
        }
        Ok(())
    }

    /// 製品 `product` の形状の表現の要素から作った B-rep（`items` の位置）
    fn positions_of(&mut self, product: u64) -> Vec<usize> {
        let representations = self.representations_of(product);
        let mut elements: Vec<u64> = representations
            .iter()
            .filter_map(|representation| self.records.representations.get(representation))
            .flat_map(|representation| representation.items.iter().copied())
            .collect();
        elements.sort_unstable();
        elements.dedup();
        elements
            .into_iter()
            .flat_map(|element| self.items_of.get(&element).cloned().unwrap_or_default())
            .collect()
    }

    /// 製品 `product` の形状の表現（形状の表現の間のつながりをたどったものも含む）
    fn representations_of(&mut self, product: u64) -> Rc<HashSet<u64>> {
        if let Some(found) = self.representations.get(&product) {
            return Rc::clone(found);
        }
        let mut found = HashSet::new();
        let mut queue: VecDeque<u64> = self
            .records
            .products
            .get(&product)
            .map(|product| product.representations.iter().copied().collect())
            .unwrap_or_default();
        while let Some(representation) = queue.pop_front() {
            if found.insert(representation) {
                queue.extend(self.links.get(&representation).into_iter().flatten());
            }
        }
        let found = Rc::new(found);
        self.representations.insert(product, Rc::clone(&found));
        found
    }

    /// B-rep `position` を 1 か所に置くことを、面の数の上限で確かめて数える（面は、置くたびに数える）
    fn place_faces(&mut self, position: usize) -> Result<(), StepImportError> {
        let Some(item) = self.items.get(position) else {
            return Ok(());
        };
        if item.brep.is_none() && item.shared.is_none() {
            return Ok(());
        }
        self.faces += item.face_count;
        if self.faces > MAX_FACES_PER_FILE {
            return Err(StepImportError::Limit(StepImportLimit::FacesPerFile));
        }
        self.placed_shells += 1;
        Ok(())
    }

    /// B-rep `position` を、製品 `product` の形状のシェルにし、その位置（`shapes.shells` の位置）を返す（製品がなければ、
    /// ルートの形状のシェル。B-rep がなければ `None`）
    fn shell(
        &mut self,
        position: usize,
        product: Option<u64>,
    ) -> Result<Option<usize>, StepImportError> {
        let Some(item) = self.items.get_mut(position) else {
            return Ok(None);
        };
        let brep = match (&item.shared, item.brep.take()) {
            (Some(shared), _) => Arc::clone(shared),
            (None, Some(brep)) => {
                self.control_points += control_points(&brep);
                if self.control_points > MAX_CONTROL_POINTS_PER_FILE {
                    return Err(StepImportError::Limit(
                        StepImportLimit::ControlPointsPerFile,
                    ));
                }
                let shared = Arc::new(brep);
                item.shared = Some(Arc::clone(&shared));
                shared
            }
            (None, None) => return Ok(None),
        };
        let solid_name = self
            .records
            .item_names
            .get(&item.item)
            .cloned()
            .unwrap_or_default();
        let faces = item.faces.clone();
        let product_name = product
            .and_then(|product| self.records.products.get(&product))
            .map(|product| product.name.clone())
            .unwrap_or_default();
        let name = [&solid_name, &product_name]
            .into_iter()
            .find(|name| !name.is_empty())
            .cloned();
        let mut metadata = Metadata {
            name,
            ..Metadata::default()
        };
        metadata
            .custom
            .insert(SOLID_NAME_KEY.to_string(), solid_name);
        metadata
            .custom
            .insert(PRODUCT_NAME_KEY.to_string(), product_name);
        self.shapes.shells.push(ImportedShell {
            source: ShellSource {
                file_name: self.file_name.to_string(),
                occurrences: Vec::new(),
                faces,
            },
            brep,
            metadata,
        });
        Ok(Some(self.shapes.shells.len() - 1))
    }
}

/// B-rep の面の順の、元の面のエンティティの番号（見つからない面は 0）
fn source_faces(built: &Built) -> Vec<u64> {
    let of_face: HashMap<_, u64> = built
        .faces
        .iter()
        .map(|(&source, &face)| (face, source))
        .collect();
    built
        .brep
        .face_indices()
        .map(|face| of_face.get(&face).copied().unwrap_or(0))
        .collect()
}

/// B-rep の曲線・曲面の制御点の数の合計（押し出しの面は、元の曲線の制御点を数える）
fn control_points(brep: &Brep<f64>) -> usize {
    let records = brep.records();
    let curve_points = |curve: &CurveRef<f64>| match curve {
        CurveRef::Nurbs(curve) => curve.control_point_count(),
        _ => 0,
    };
    let curves: usize = records
        .edges
        .iter()
        .map(|edge| curve_points(&edge.curve))
        .sum();
    let surfaces: usize = records
        .faces
        .iter()
        .map(|face| match &face.surface {
            SurfaceRef::Nurbs(surface) => surface.u_count() * surface.v_count(),
            SurfaceRef::Extrusion(surface) => curve_points(surface.curve()),
            SurfaceRef::Revolution(surface) => curve_points(surface.curve()),
            _ => 0,
        })
        .sum();
    curves + surfaces
}

/// STEP の要素を形状に変える許容誤差（閉じた NURBS 曲面に周期を持たせるかを判定する距離・角度を含む）
pub(crate) fn geometry_tolerances() -> ToleranceSettings<f64> {
    ToleranceSettings::standard()
}

#[cfg(test)]
pub(super) mod tests;
