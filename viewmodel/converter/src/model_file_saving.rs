//! モデルファイルを、画面を止めずに保存する処理
//!
//! 保存し始めた時点の空間モデルの写しを、別のスレッドでモデルファイルに書く。始めた側は、結果を待たずに問い合わせる。
//! 保存は取り消せない。書き終えた結果を空間モデルの文書に渡すと、保存し始めた時点までの変更を保存したものとする。

#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use application::background_task::{BackgroundTask, TaskContext, TaskFailure, TaskOutcome};
use application::space_model_file::{
    SpaceModelFileError, SpaceModelSaveInfo, SpaceModelSnapshot, save_space_model,
};

/// 保存し終えたモデルファイル（空間モデルの文書に渡す前のもの）
pub struct SavedModelFile {
    pub(crate) path: PathBuf,
    /// 保存し始めたときの、文書の変更の番号
    pub(crate) revision: u64,
}

/// 別のスレッドで行っている、モデルファイルの保存
pub struct ModelFileSaving {
    task: BackgroundTask<SavedModelFile, SpaceModelFileError, ()>,
}

impl ModelFileSaving {
    /// 写し `snapshot`（変更の番号 `revision` の時点のもの）の、モデルファイル `path` への保存を、別のスレッドで
    /// 始める（プログラムの版 `program_version` を記録する）
    ///
    /// スレッドを作れなければ、今のスレッドで終わりまで行う（結果の受け取り方は同じ）。
    pub(crate) fn start(
        snapshot: SpaceModelSnapshot,
        revision: u64,
        path: PathBuf,
        program_version: &str,
    ) -> Self {
        let work = saving_work(snapshot, revision, path, program_version);
        let task = BackgroundTask::spawn("model-file-saving", work).unwrap_or_else(|error| {
            tracing::warn!("saving the model file on the current thread: {error}");
            BackgroundTask::run_on_current_thread(error.into_work())
        });
        Self { task }
    }

    /// 終わっていれば、結果を受け取る（終わっていないとき・受け取った後は `None`）
    ///
    /// # Panics
    ///
    /// 保存する処理の中で panic していた場合（その panic の文で panic する）。
    pub fn take_outcome(&mut self) -> Option<Result<SavedModelFile, SpaceModelFileError>> {
        Some(match self.task.take_outcome()? {
            TaskOutcome::Succeeded(saved) => Ok(saved),
            TaskOutcome::Failed(error) => Err(error),
            TaskOutcome::Cancelled => unreachable!("saving is not cancelled"),
            TaskOutcome::Panicked(message) => panic!("{message}"),
        })
    }
}

/// 写し `snapshot` を、モデルファイル `path` に書く処理
fn saving_work(
    snapshot: SpaceModelSnapshot,
    revision: u64,
    path: PathBuf,
    program_version: &str,
) -> impl FnOnce(&TaskContext<()>) -> Result<SavedModelFile, TaskFailure<SpaceModelFileError>>
+ Send
+ 'static {
    let saved_at_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as u64);
    let info = SpaceModelSaveInfo {
        program_version: program_version.to_string(),
        saved_at_ms,
    };
    move |_: &TaskContext<()>| {
        save_space_model(&path, &snapshot, &info).map_err(TaskFailure::Failed)?;
        Ok(SavedModelFile { path, revision })
    }
}

/// 写し `snapshot` を、モデルファイル `path` に、今のスレッドで書く（試験で、保存したファイルを開く）
#[cfg(test)]
pub(crate) fn save_on_current_thread(
    snapshot: SpaceModelSnapshot,
    revision: u64,
    path: PathBuf,
    program_version: &str,
) -> Result<SavedModelFile, SpaceModelFileError> {
    let mut task = BackgroundTask::run_on_current_thread(saving_work(
        snapshot,
        revision,
        path,
        program_version,
    ));
    match task.take_outcome().expect("the saving has finished") {
        TaskOutcome::Succeeded(saved) => Ok(saved),
        TaskOutcome::Failed(error) => Err(error),
        TaskOutcome::Cancelled => unreachable!("saving is not cancelled"),
        TaskOutcome::Panicked(message) => panic!("{message}"),
    }
}
