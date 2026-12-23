//! AppState の、モデルファイルに保存する処理を扱うモジュール。
//!
//! 保存し始めた時点の空間モデルの写しを、別のスレッドでモデルファイルに書く。書き終えるまで実行中のまま残るコマンドと
//! して扱い、毎フレーム、保存していることを画面の下の行に出す。書き終えたら、保存したファイルを開いたファイルにし、
//! コマンドを終える（保存し始めた後に変えたものは、保存していない変更として残る）。保存は取り消せない。

use std::path::PathBuf;
use std::time::Instant;

use viewmodel::document_command::CommandId;
use viewmodel::model_file_saving::ModelFileSaving;

use super::AppState;
use super::model_file::{FileAction, file_bytes, file_name, millis_since};
use crate::help_messages::resolve_help_text;
use crate::help_ui::{Notice, ProgressLine};

/// 保存しているモデルファイル
pub(super) struct RunningModelSave {
    /// 実行中のコマンドの識別子
    command: CommandId,
    path: PathBuf,
    saving: ModelFileSaving,
    /// 保存し始めた時刻
    started: Instant,
    /// 保存できたら、続けて行うファイルの操作
    then: Option<FileAction>,
}

impl AppState {
    /// 今の空間モデルの、モデルファイル `path` への保存を、コマンド `command` の処理として、別のスレッドで始める
    /// （保存できたら、続けてファイルの操作 `then` を行う）
    pub(super) fn start_model_save(
        &mut self,
        command: CommandId,
        path: PathBuf,
        then: Option<FileAction>,
    ) {
        let saving = self
            .document
            .start_saving(path.clone(), env!("CARGO_PKG_VERSION"));
        self.model_save = Some(RunningModelSave {
            command,
            path,
            saving,
            started: Instant::now(),
            then,
        });
    }

    /// 保存し終えていれば、結果を反映してコマンドを終える（保存できたら、保存したファイルを開いたファイルにし、続けて
    /// 行う操作を、ほかに要求された操作より先に要求する）
    pub(super) fn finish_model_save(&mut self) {
        let Some(outcome) = self
            .model_save
            .as_mut()
            .and_then(|save| save.saving.take_outcome())
        else {
            return;
        };
        let Some(save) = self.model_save.take() else {
            return;
        };
        self.commands.finish(save.command);
        let file = file_name(&save.path);
        let elapsed_ms = millis_since(save.started);
        match outcome {
            Ok(saved) => {
                self.document.finish_saving(saved);
                tracing::info!(
                    path = %save.path.display(),
                    elapsed_ms,
                    bytes = file_bytes(&save.path),
                    "model file saved"
                );
                self.set_notice(Notice::ModelSaved { file });
                if let Some(action) = save.then {
                    // 工程の表で編集している名前は、確定してから行う（要求した操作と同じく）
                    if self.is_operation_name_editing() {
                        self.operation_name_confirm_requested = true;
                    }
                    self.file_actions.insert(0, action);
                }
            }
            Err(error) => {
                tracing::warn!(
                    path = %save.path.display(),
                    elapsed_ms,
                    "model file save failed: {error}"
                );
                self.set_notice(Notice::ModelSaveFailed {
                    file,
                    reason: viewmodel::failure_message_mapper::model_file_failure_message(&error),
                });
            }
        }
    }

    /// 画面の下の行に出す、保存していること（保存していなければ `None`）
    pub(super) fn model_save_progress(&self) -> Option<ProgressLine> {
        let save = self.model_save.as_ref()?;
        Some(ProgressLine {
            text: resolve_help_text(
                self.ui_locale,
                "progress.model_save",
                &[("file", file_name(&save.path))],
            ),
            fraction: None,
            cancelling: false,
            cancellable: false,
        })
    }

    /// 画面の下の行に出す、時間のかかる処理の進み具合（処理の最中でなければ `None`）
    ///
    /// 形状の読み込み・モデルファイルを開く処理・シェーディングの三角形の作成の行を出す。保存は、それらと同時に行っていれば、その行の後ろに
    /// 保存していることを足す（取り消しのボタンは、取り消せる処理のものを残す）。
    pub(super) fn progress_line(&self) -> Option<ProgressLine> {
        let line = self
            .shape_import_progress()
            .or_else(|| self.model_open_progress())
            .or_else(|| self.shading_progress());
        match (line, self.model_save_progress()) {
            (Some(mut line), Some(save)) => {
                line.text = format!("{} / {}", line.text, save.text);
                Some(line)
            }
            (line, save) => line.or(save),
        }
    }
}
