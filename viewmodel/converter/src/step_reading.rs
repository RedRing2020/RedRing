//! STEP ファイルを、画面を止めずに読む処理
//!
//! ファイルを読み、表示用の三角形を作るところまでを、別のスレッドで行う。始めた側は、進み具合と結果を待たずに
//! 問い合わせ、取り消しを頼む。読んだ形状は、空間モデルの文書に加えるまで、文書を変えない。

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use application::background_task::{BackgroundTask, TaskContext, TaskFailure, TaskOutcome};
use application::model_tolerance::ModelTolerance;
use application::product_shape::{DisplayMeshWork, ProductShapeError, read_step_file};
/// 読み込みの進み具合と、読んだ形状
pub use application::product_shape::{StepImportProgress, StepShapes};

use crate::display_mesh_preparation::triangulate_display_meshes;
use crate::product_shape_converter::ProductShapeDisplaySettings;

/// 別のスレッドで行っている、STEP ファイルの読み込み
///
/// 結果を受け取らずに手放すと、取り消しを頼む。
pub struct StepReading {
    task: BackgroundTask<StepShapes, ProductShapeError, StepImportProgress>,
}

/// STEP ファイルの読み込みの結果
pub enum StepReadingOutcome {
    /// 読めた（表示用の三角形を作り終えた形状）
    Read(StepShapes),
    /// 読めなかった
    Failed(ProductShapeError),
    /// 取り消しを頼まれて止めた
    Cancelled,
}

impl StepReading {
    /// STEP ファイル `path` の読み込みを、モデルの許容誤差 `model_tolerance` と表示の設定 `display` で、別の
    /// スレッドで始める
    ///
    /// スレッドを作れなければ、今のスレッドで終わりまで行う（結果の受け取り方は同じ）。
    pub(crate) fn start(
        path: PathBuf,
        model_tolerance: ModelTolerance,
        display: ProductShapeDisplaySettings,
    ) -> Self {
        let work = move |context: &TaskContext<StepImportProgress>| {
            read_step_shapes(&path, model_tolerance, display, context)
        };
        let task = BackgroundTask::spawn("step-reading", work).unwrap_or_else(|error| {
            tracing::warn!("reading the STEP file on the current thread: {error}");
            BackgroundTask::run_on_current_thread(error.into_work())
        });
        Self { task }
    }

    /// 最も新しい進み具合（まだ知らせていなければ `None`）
    pub fn progress(&self) -> Option<StepImportProgress> {
        self.task.progress()
    }

    /// 取り消しを頼む（止まるのを待たない。止まったら、結果が [`StepReadingOutcome::Cancelled`] になる）
    pub fn request_cancel(&self) {
        self.task.request_cancel();
    }

    /// 取り消しを頼んであるか
    pub fn is_cancel_requested(&self) -> bool {
        self.task.is_cancel_requested()
    }

    /// 終わっていれば、結果を受け取る（終わっていないとき・受け取った後は `None`）
    ///
    /// # Panics
    ///
    /// 読む処理の中で panic していた場合（その panic の文で panic する）。
    pub fn take_outcome(&mut self) -> Option<StepReadingOutcome> {
        Some(match self.task.take_outcome()? {
            TaskOutcome::Succeeded(shapes) => StepReadingOutcome::Read(shapes),
            TaskOutcome::Failed(error) => StepReadingOutcome::Failed(error),
            TaskOutcome::Cancelled => StepReadingOutcome::Cancelled,
            TaskOutcome::Panicked(message) => panic!("{message}"),
        })
    }
}

/// STEP ファイル `path` をモデルの許容誤差 `model_tolerance` で読み、表示の設定 `display` の表示用の三角形を
/// 作った形状にする
///
/// # Errors
///
/// STEP の読み込みの失敗。取り消しを頼まれて止めた場合（[`TaskFailure::Cancelled`]）。
fn read_step_shapes(
    path: &Path,
    model_tolerance: ModelTolerance,
    display: ProductShapeDisplaySettings,
    context: &TaskContext<StepImportProgress>,
) -> Result<StepShapes, TaskFailure<ProductShapeError>> {
    let shapes = read_step_file(path, model_tolerance, context)?;
    let work = Arc::new(shapes.display_mesh_work(display.chord_tolerance));
    triangulate_display_meshes(&work, context, DisplayMeshWork::progress)?;
    Ok(shapes)
}
