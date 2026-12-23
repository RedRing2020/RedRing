//! STEP ファイルを、画面を止めずに読む処理
//!
//! ファイルを読み、表示用の三角形を作るところまでを、別のスレッドで行う。始めた側は、進み具合と結果を待たずに
//! 問い合わせ、取り消しを頼む。読んだ形状は、空間モデルの文書に加えるまで、文書を変えない。
//!
//! 形状を持たないモデルでは、B-rep を作る前に STEP の許容誤差を見て、モデルの許容誤差を決める（合わせるかを聞く
//! ときは、そこで止め、答えを受けてから続ける。STEP は 1 度だけ読む）。

#[cfg(test)]
pub(crate) mod tests;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use application::background_task::{BackgroundTask, TaskContext, TaskFailure, TaskOutcome};
use application::model_tolerance::ModelTolerance;
use application::product_shape::{
    DisplayMeshWork, ProductShapeError, StepFileContents, build_step_shapes, read_step_contents,
};
/// 読み込みの進み具合と、読んだ形状
pub use application::product_shape::{StepImportProgress, StepShapes};

use crate::display_mesh_preparation::triangulate_display_meshes;
use crate::product_shape_converter::ProductShapeDisplaySettings;

/// 形状を持たないモデルに STEP を読むとき、STEP の許容誤差がモデルの許容誤差より大きい場合の、モデルの許容誤差の
/// 決め方
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StepToleranceMatching {
    /// 聞かずに、STEP の許容誤差に合わせる
    #[default]
    Match,
    /// 読み込みを途中で止めて、合わせるかを聞く
    Ask,
}

/// 読み込みに使うモデルの許容誤差の決め方
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum ModelToleranceChoice {
    /// モデルの許容誤差のまま読む（形状を持つモデル）
    Keep(ModelTolerance),
    /// 形状を持たないモデル。STEP の許容誤差の方が大きいときは、決め方に従う
    Undecided(ModelTolerance, StepToleranceMatching),
}

/// モデルの許容誤差を、STEP の許容誤差に合わせるかの問い（mm）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StepToleranceQuestion {
    /// STEP の許容誤差
    pub file: f64,
    /// モデルの許容誤差
    pub model: f64,
}

/// 別のスレッドで行っている、STEP ファイルの読み込み
///
/// 結果を受け取らずに手放すと、取り消しを頼む。
pub struct StepReading {
    task: BackgroundTask<ReadStep, ProductShapeError, StepImportProgress>,
    display: ProductShapeDisplaySettings,
    /// 止めて聞いている間の、読んだ中身と、選べる 2 つの許容誤差
    paused: Option<Paused>,
}

/// STEP ファイルの読み込みの結果
pub enum StepReadingOutcome {
    /// 読めた（表示用の三角形を作り終えた形状）
    Read(StepShapes),
    /// 読めなかった
    Failed(ProductShapeError),
    /// 取り消しを頼まれて止めた
    Cancelled,
    /// 読み込みを止めて、モデルの許容誤差を STEP の許容誤差に合わせるかを聞いている（[`StepReading::answer`] で
    /// 続ける。読み込みは終わっていない）
    Asking(StepToleranceQuestion),
}

/// 別のスレッドの処理の結果
enum ReadStep {
    Shapes(StepShapes),
    /// 合わせるかを聞くため、B-rep を作る前で止めた
    Question(Paused),
}

/// B-rep を作る前で止めた読み込み
struct Paused {
    contents: StepFileContents,
    /// STEP の許容誤差（合わせるときに使う）
    file: ModelTolerance,
    /// モデルの許容誤差（合わせないときに使う）
    model: ModelTolerance,
}

impl Paused {
    fn question(&self) -> StepToleranceQuestion {
        StepToleranceQuestion {
            file: self.file.value(),
            model: self.model.value(),
        }
    }
}

impl StepReading {
    /// STEP ファイル `path` の読み込みを、モデルの許容誤差の決め方 `choice` と表示の設定 `display` で、別の
    /// スレッドで始める
    ///
    /// スレッドを作れなければ、今のスレッドで終わりまで行う（結果の受け取り方は同じ）。
    pub(crate) fn start(
        path: PathBuf,
        choice: ModelToleranceChoice,
        display: ProductShapeDisplaySettings,
    ) -> Self {
        let work = move |context: &TaskContext<StepImportProgress>| {
            read_step_shapes(&path, choice, display, context)
        };
        Self {
            task: spawn(work),
            display,
            paused: None,
        }
    }

    /// 最も新しい進み具合（まだ知らせていなければ `None`）
    pub fn progress(&self) -> Option<StepImportProgress> {
        self.task.progress()
    }

    /// 取り消しを頼む（止まるのを待たない。止まったら、結果が [`StepReadingOutcome::Cancelled`] になる。止めて
    /// 聞いている間なら、続けずに取り消す）
    pub fn request_cancel(&self) {
        self.task.request_cancel();
    }

    /// 取り消しを頼んであるか
    pub fn is_cancel_requested(&self) -> bool {
        self.task.is_cancel_requested()
    }

    /// 終わっていれば、結果を受け取る（終わっていないとき・受け取った後は `None`）。止めて聞いているときは、問いを
    /// 1 回だけ返す（取り消しを頼んであれば、聞かずに取り消す）
    ///
    /// # Panics
    ///
    /// 読む処理の中で panic していた場合（その panic の文で panic する）。
    pub fn take_outcome(&mut self) -> Option<StepReadingOutcome> {
        if self.paused.is_some() {
            if !self.task.is_cancel_requested() {
                return None;
            }
            self.paused = None;
            return Some(StepReadingOutcome::Cancelled);
        }
        Some(match self.task.take_outcome()? {
            TaskOutcome::Succeeded(ReadStep::Shapes(shapes)) => StepReadingOutcome::Read(shapes),
            TaskOutcome::Succeeded(ReadStep::Question(_)) if self.task.is_cancel_requested() => {
                StepReadingOutcome::Cancelled
            }
            TaskOutcome::Succeeded(ReadStep::Question(paused)) => {
                let question = paused.question();
                self.paused = Some(paused);
                StepReadingOutcome::Asking(question)
            }
            TaskOutcome::Failed(error) => StepReadingOutcome::Failed(error),
            TaskOutcome::Cancelled => StepReadingOutcome::Cancelled,
            TaskOutcome::Panicked(message) => panic!("{message}"),
        })
    }

    /// 聞いている問いに答え、読み込みを別のスレッドで続ける（`matched` なら STEP の許容誤差、でなければモデルの
    /// 許容誤差で、B-rep を作る。聞いていないとき・取り消しを頼んであるときは何もしない）
    pub fn answer(&mut self, matched: bool) {
        if self.task.is_cancel_requested() {
            return;
        }
        let Some(Paused {
            contents,
            file,
            model,
        }) = self.paused.take()
        else {
            return;
        };
        let tolerance = if matched { file } else { model };
        let display = self.display;
        self.task = spawn(move |context: &TaskContext<StepImportProgress>| {
            build_with_display_meshes(contents, tolerance, display, context).map(ReadStep::Shapes)
        });
    }
}

/// 処理 `work` を別のスレッドで始める（スレッドを作れなければ、今のスレッドで終わりまで行う）
fn spawn<W>(work: W) -> BackgroundTask<ReadStep, ProductShapeError, StepImportProgress>
where
    W: FnOnce(&TaskContext<StepImportProgress>) -> Result<ReadStep, TaskFailure<ProductShapeError>>
        + Send
        + 'static,
{
    BackgroundTask::spawn("step-reading", work).unwrap_or_else(|error| {
        tracing::warn!("reading the STEP file on the current thread: {error}");
        BackgroundTask::run_on_current_thread(error.into_work())
    })
}

/// STEP ファイル `path` を、モデルの許容誤差の決め方 `choice` で読み、表示の設定 `display` の表示用の三角形を
/// 作った形状にする（合わせるかを聞くときは、B-rep を作る前で止める）
///
/// # Errors
///
/// STEP の読み込みの失敗。取り消しを頼まれて止めた場合（[`TaskFailure::Cancelled`]）。
fn read_step_shapes(
    path: &Path,
    choice: ModelToleranceChoice,
    display: ProductShapeDisplaySettings,
    context: &TaskContext<StepImportProgress>,
) -> Result<ReadStep, TaskFailure<ProductShapeError>> {
    let contents = read_step_contents(path, context)?;
    let tolerance = match choice {
        ModelToleranceChoice::Keep(model) => model,
        ModelToleranceChoice::Undecided(model, matching) => {
            let larger = contents
                .file_tolerance()
                .and_then(ModelTolerance::new)
                .filter(|file| file.value() > model.value());
            match (larger, matching) {
                (None, _) => model,
                (Some(file), StepToleranceMatching::Match) => file,
                (Some(file), StepToleranceMatching::Ask) => {
                    return Ok(ReadStep::Question(Paused {
                        contents,
                        file,
                        model,
                    }));
                }
            }
        }
    };
    build_with_display_meshes(contents, tolerance, display, context).map(ReadStep::Shapes)
}

/// 段 1〜3 まで読んだ STEP `contents` から、モデルの許容誤差 `tolerance` で形状を作り、表示の設定 `display` の
/// 表示用の三角形を作る
fn build_with_display_meshes(
    contents: StepFileContents,
    tolerance: ModelTolerance,
    display: ProductShapeDisplaySettings,
    context: &TaskContext<StepImportProgress>,
) -> Result<StepShapes, TaskFailure<ProductShapeError>> {
    let shapes = build_step_shapes(contents, tolerance, context)?;
    let work = Arc::new(shapes.display_mesh_work(
        display.shading.then_some(display.chord_tolerance),
        display.edge_chord_tolerance,
    ));
    triangulate_display_meshes(&work, context, DisplayMeshWork::progress)?;
    Ok(shapes)
}
