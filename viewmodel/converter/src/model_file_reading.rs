//! モデルファイルを、画面を止めずに読む処理
//!
//! ファイルを読み、空間モデルにするところまでを、別のスレッドで行う。始めた側は、進み具合と結果を待たずに問い合わせ、
//! 取り消しを頼む。読んだ空間モデルは、空間モデルの文書にするまで、今の文書を変えない。

#[cfg(test)]
mod tests;

#[cfg(test)]
use std::path::Path;
use std::path::PathBuf;

use application::background_task::{BackgroundTask, TaskContext, TaskOutcome};
/// 読み込みの進み具合（バイト数）
pub use application::space_model_file::SpaceModelFileProgress;
#[cfg(test)]
use application::space_model_file::SpaceModelSaveInfo;
use application::space_model_file::{SpaceModel, SpaceModelFileError, load_space_model};

/// 読んだモデルファイル（空間モデルの文書にする前のもの）
pub struct ModelFile {
    pub(crate) model: Box<SpaceModel>,
    pub(crate) path: PathBuf,
}

/// 別のスレッドで行っている、モデルファイルの読み込み
///
/// 結果を受け取らずに手放すと、取り消しを頼む。
pub struct ModelFileReading {
    task: BackgroundTask<ModelFile, SpaceModelFileError, SpaceModelFileProgress>,
}

/// モデルファイルの読み込みの結果
pub enum ModelFileReadingOutcome {
    /// 読めた
    Read(ModelFile),
    /// 読めなかった
    Failed(SpaceModelFileError),
    /// 取り消しを頼まれて止めた
    Cancelled,
}

impl ModelFileReading {
    /// モデルファイル `path` の読み込みを、別のスレッドで始める
    ///
    /// スレッドを作れなければ、今のスレッドで終わりまで行う（結果の受け取り方は同じ）。
    pub fn start(path: PathBuf) -> Self {
        let work = move |context: &TaskContext<SpaceModelFileProgress>| {
            load_space_model(&path, context).map(|(model, _)| ModelFile {
                model: Box::new(model),
                path,
            })
        };
        let task = BackgroundTask::spawn("model-file-reading", work).unwrap_or_else(|error| {
            tracing::warn!("reading the model file on the current thread: {error}");
            BackgroundTask::run_on_current_thread(error.into_work())
        });
        Self { task }
    }

    /// 最も新しい進み具合（まだ知らせていなければ `None`）
    pub fn progress(&self) -> Option<SpaceModelFileProgress> {
        self.task.progress()
    }

    /// 取り消しを頼む（止まるのを待たない。止まったら、結果が [`ModelFileReadingOutcome::Cancelled`] になる）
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
    pub fn take_outcome(&mut self) -> Option<ModelFileReadingOutcome> {
        Some(match self.task.take_outcome()? {
            TaskOutcome::Succeeded(file) => ModelFileReadingOutcome::Read(file),
            TaskOutcome::Failed(error) => ModelFileReadingOutcome::Failed(error),
            TaskOutcome::Cancelled => ModelFileReadingOutcome::Cancelled,
            TaskOutcome::Panicked(message) => panic!("{message}"),
        })
    }
}

/// モデルファイル `path` を、今のスレッドで読む（試験で、保存したファイルを確かめる）
#[cfg(test)]
pub(crate) fn load_on_current_thread(
    path: &Path,
) -> Result<(SpaceModel, SpaceModelSaveInfo), SpaceModelFileError> {
    let mut task =
        BackgroundTask::run_on_current_thread(|context: &TaskContext<SpaceModelFileProgress>| {
            load_space_model(path, context)
        });
    match task.take_outcome().expect("the reading has finished") {
        TaskOutcome::Succeeded(loaded) => Ok(loaded),
        TaskOutcome::Failed(error) => Err(error),
        TaskOutcome::Cancelled => unreachable!("the reading is not cancelled"),
        TaskOutcome::Panicked(message) => panic!("{message}"),
    }
}
