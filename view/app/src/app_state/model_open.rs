//! AppState の、モデルファイルを開く処理を扱うモジュール。
//!
//! モデルファイルを読んだ後、表示用の三角形を別のスレッドで作る。作り終えるまで実行中のまま残るコマンドとして扱い、
//! 毎フレーム、進み具合を画面の下の行に出す。作り終えたら、空間モデルを入れ替えて表示し、コマンドを終える。取り消した
//! ときは、入れ替えずに今の空間モデルのままにする。

use std::path::PathBuf;
use std::time::Instant;

use viewmodel::display_mesh_preparation::{DisplayMeshPreparation, DisplayMeshPreparationOutcome};
use viewmodel::document_command::CommandId;
use viewmodel::space_model_document::SpaceModelDocument;

use super::AppState;
use super::model_file::{file_bytes, file_name, millis_since};
use crate::help_messages::resolve_help_text;
use crate::help_ui::{Notice, ProgressLine};

/// 開いた後、表示用の三角形を別のスレッドで作っているモデルファイル
pub(super) struct RunningModelOpen {
    /// 実行中のコマンドの識別子
    command: CommandId,
    /// 開いた空間モデルの文書（三角形を作り終えたら、今の文書と入れ替える）
    document: SpaceModelDocument,
    preparation: DisplayMeshPreparation,
    path: PathBuf,
    /// ファイルを読んだ時間（ミリ秒）
    read_ms: u64,
    /// 表示用の三角形を作り始めた時刻
    preparing: Instant,
}

impl AppState {
    /// モデルファイル `path` を開き、表示用の三角形を、コマンド `command` の処理として、別のスレッドで作り始める（開けない
    /// ときは、知らせてコマンドを終える）
    pub(super) fn start_model_open(&mut self, command: CommandId, path: PathBuf) {
        let started = Instant::now();
        let opened = super::machining_conditions::with_default_names(self.ui_locale, |names| {
            SpaceModelDocument::open(&path, names)
        });
        let read_ms = millis_since(started);
        match opened {
            Ok(document) => {
                let preparation = document.start_display_mesh_preparation();
                self.model_open = Some(RunningModelOpen {
                    command,
                    document,
                    preparation,
                    path,
                    read_ms,
                    preparing: Instant::now(),
                });
            }
            Err(error) => {
                tracing::warn!(path = %path.display(), elapsed_ms = read_ms, "model file open failed: {error}");
                self.set_notice(Notice::ModelOpenFailed {
                    file: file_name(&path),
                    reason: viewmodel::failure_message_mapper::model_file_failure_message(&error),
                });
                self.commands.finish(command);
            }
        }
    }

    /// 別のスレッドの表示用の三角形の作成が終わっていれば、空間モデルを入れ替えて表示し、コマンドを終える（取り消した
    /// ときは、入れ替えない。取り消しを頼んだ後に作り終えていたときも、取り消したものとして、入れ替えない）
    pub(super) fn finish_model_open(&mut self) {
        let Some(outcome) = self
            .model_open
            .as_mut()
            .and_then(|open| open.preparation.take_outcome())
        else {
            return;
        };
        let Some(open) = self.model_open.take() else {
            return;
        };
        self.commands.finish(open.command);
        let file = file_name(&open.path);
        let preparing_ms = millis_since(open.preparing);
        if outcome == DisplayMeshPreparationOutcome::Prepared
            && !open.preparation.is_cancel_requested()
        {
            // 読む時間と、表示用の三角形を作る時間と、製品形状を表示する時間を分けて出す
            let shown = Instant::now();
            self.replace_document(open.document);
            tracing::info!(
                path = %open.path.display(),
                elapsed_ms = open.read_ms,
                preparing_ms,
                display_ms = millis_since(shown),
                bytes = file_bytes(&open.path),
                "model file opened"
            );
            self.set_notice(Notice::ModelOpened { file });
        } else {
            tracing::info!(
                path = %open.path.display(),
                elapsed_ms = open.read_ms,
                preparing_ms,
                "model file open cancelled"
            );
            self.set_notice(Notice::ModelOpenCancelled { file });
        }
    }

    /// 開いているモデルファイルの、表示用の三角形の作成に取り消しを頼む（止まるのを待たない）
    pub(crate) fn cancel_model_open(&self) {
        if let Some(open) = &self.model_open {
            open.preparation.request_cancel();
        }
    }

    /// コマンド `command` が開いているモデルファイルなら、取り消しを頼む
    pub(super) fn cancel_model_open_command(&self, command: CommandId) {
        if self
            .model_open
            .as_ref()
            .is_some_and(|open| open.command == command)
        {
            self.cancel_model_open();
        }
    }

    /// 画面の下の行に出す、モデルファイルを開く進み具合（開いていなければ `None`）
    pub(super) fn model_open_progress(&self) -> Option<ProgressLine> {
        let open = self.model_open.as_ref()?;
        Some(ProgressLine {
            text: resolve_help_text(
                self.ui_locale,
                "progress.model_open",
                &[("file", file_name(&open.path))],
            ),
            fraction: open.preparation.progress(),
            cancelling: open.preparation.is_cancel_requested(),
        })
    }
}
