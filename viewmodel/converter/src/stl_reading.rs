//! STL ファイルを、画面を止めずに読む処理
//!
//! ファイルを読み、メッシュにするところまでを、別のスレッドで行う。始めた側は、進み具合と結果を待たずに問い合わせ、
//! 取り消しを頼む。読んだ形状は、空間モデルの文書に加えるまで、文書を変えない。

#[cfg(test)]
mod tests;

use std::path::PathBuf;

use application::background_task::{BackgroundTask, TaskContext, TaskOutcome};
/// 読み込みの進み具合（バイト数）
pub use application::product_shape::StlImportProgress;
use application::product_shape::{ProductShapeError, TriangleMesh3D, read_stl_mesh};

/// 読んだ STL の形状（メッシュ全体を 1 つの面にする。空間モデルの文書に加える前のもの）
pub struct StlShape {
    pub(crate) mesh: TriangleMesh3D<f64>,
}

/// 別のスレッドで行っている、STL ファイルの読み込み
///
/// 結果を受け取らずに手放すと、取り消しを頼む。
pub struct StlReading {
    task: BackgroundTask<StlShape, ProductShapeError, StlImportProgress>,
}

/// STL ファイルの読み込みの結果
pub enum StlReadingOutcome {
    /// 読めた
    Read(StlShape),
    /// 読めなかった
    Failed(ProductShapeError),
    /// 取り消しを頼まれて止めた
    Cancelled,
}

impl StlReading {
    /// STL ファイル `path` の読み込みを、別のスレッドで始める
    ///
    /// スレッドを作れなければ、今のスレッドで終わりまで行う（結果の受け取り方は同じ）。
    pub(crate) fn start(path: PathBuf) -> Self {
        let work = move |context: &TaskContext<StlImportProgress>| {
            read_stl_mesh(&path, context).map(|mesh| StlShape { mesh })
        };
        let task = BackgroundTask::spawn("stl-reading", work).unwrap_or_else(|error| {
            tracing::warn!("reading the STL file on the current thread: {error}");
            BackgroundTask::run_on_current_thread(error.into_work())
        });
        Self { task }
    }

    /// 最も新しい進み具合（まだ知らせていなければ `None`）
    pub fn progress(&self) -> Option<StlImportProgress> {
        self.task.progress()
    }

    /// 取り消しを頼む（止まるのを待たない。止まったら、結果が [`StlReadingOutcome::Cancelled`] になる）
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
    pub fn take_outcome(&mut self) -> Option<StlReadingOutcome> {
        Some(match self.task.take_outcome()? {
            TaskOutcome::Succeeded(shape) => StlReadingOutcome::Read(shape),
            TaskOutcome::Failed(error) => StlReadingOutcome::Failed(error),
            TaskOutcome::Cancelled => StlReadingOutcome::Cancelled,
            TaskOutcome::Panicked(message) => panic!("{message}"),
        })
    }
}
