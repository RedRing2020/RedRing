//! AppState の、モデルファイルを開く処理を扱うモジュール。
//!
//! モデルファイルを別のスレッドで読み、読み終えたら、表示用の三角形を別のスレッドで作る。作り終えるまで実行中のまま
//! 残るコマンドとして扱い、毎フレーム、進み具合を画面の下の行に出す。作り終えたら、空間モデルを入れ替えて表示し、
//! コマンドを終える。取り消したとき・読めなかったときは、入れ替えずに今の空間モデルのままにする。

use std::path::PathBuf;
use std::time::Instant;

use viewmodel::display_mesh_preparation::{DisplayMeshPreparation, DisplayMeshPreparationOutcome};
use viewmodel::document_command::CommandId;
use viewmodel::model_file_reading::{ModelFileReading, ModelFileReadingOutcome};
use viewmodel::space_model_document::SpaceModelDocument;

use super::AppState;
use super::model_file::{file_bytes, file_name, millis_since};
use crate::help_messages::resolve_help_text;
use crate::help_ui::{Notice, ProgressLine};

/// 開いているモデルファイル
pub(super) struct RunningModelOpen {
    /// 実行中のコマンドの識別子
    command: CommandId,
    path: PathBuf,
    stage: ModelOpenStage,
}

/// モデルファイルを開く段
enum ModelOpenStage {
    /// モデルファイルを別のスレッドで読んでいる
    Reading {
        reading: ModelFileReading,
        /// 読み始めた時刻
        started: Instant,
    },
    /// 読んだ後、表示用の三角形を別のスレッドで作っている
    Preparing {
        /// 開いた空間モデルの文書（三角形を作り終えたら、今の文書と入れ替える）
        document: Box<SpaceModelDocument>,
        preparation: DisplayMeshPreparation,
        /// ファイルを読んだ時間（ミリ秒）
        read_ms: u64,
        /// 表示用の三角形を作り始めた時刻
        preparing: Instant,
    },
}

impl ModelOpenStage {
    fn request_cancel(&self) {
        match self {
            Self::Reading { reading, .. } => reading.request_cancel(),
            Self::Preparing { preparation, .. } => preparation.request_cancel(),
        }
    }

    fn is_cancel_requested(&self) -> bool {
        match self {
            Self::Reading { reading, .. } => reading.is_cancel_requested(),
            Self::Preparing { preparation, .. } => preparation.is_cancel_requested(),
        }
    }

    /// 今の段の進み具合（0〜1。まだ知らせていなければ `None`）
    fn fraction(&self) -> Option<f32> {
        match self {
            Self::Reading { reading, .. } => reading
                .progress()
                .map(|progress| progress.done as f32 / progress.total.max(1) as f32),
            Self::Preparing { preparation, .. } => preparation.progress(),
        }
    }
}

impl AppState {
    /// モデルファイル `path` の読み込みを、コマンド `command` の処理として、別のスレッドで始める
    pub(super) fn start_model_open(&mut self, command: CommandId, path: PathBuf) {
        // 開き終えると文書を入れ替えるため、今の文書のシェーディングの三角形の作成を止める（開くのを取り消した・
        // 開けなかったときは今の文書が残り、面の作り直しはそのときに始め直す）
        self.stop_shading_preparation_before_document_change();
        self.model_open = Some(RunningModelOpen {
            command,
            stage: ModelOpenStage::Reading {
                reading: ModelFileReading::start(path.clone()),
                started: Instant::now(),
            },
            path,
        });
    }

    /// 別のスレッドの処理が終わっていれば、次の段に進める（読み終えたら表示用の三角形を作り始め、作り終えたら空間
    /// モデルを入れ替えて表示し、コマンドを終える。取り消したとき・読めなかったときは、入れ替えずにコマンドを終える。
    /// 取り消しを頼んだ後に終えていたときも、取り消したものとして、入れ替えない）
    pub(super) fn finish_model_open(&mut self) {
        let Some(open) = self.model_open.as_mut() else {
            return;
        };
        match &mut open.stage {
            ModelOpenStage::Reading { reading, .. } => {
                if let Some(outcome) = reading.take_outcome() {
                    self.finish_model_file_reading(outcome);
                }
            }
            ModelOpenStage::Preparing { preparation, .. } => {
                if let Some(outcome) = preparation.take_outcome() {
                    self.finish_display_mesh_preparation(outcome);
                }
            }
        }
        // 開く間に変えた面と稜線の表示の許容誤差を、取り消した・開けなかったときも反映する
        self.apply_display_tolerances();
    }

    /// モデルファイルの読み込みの結果 `outcome` を受け取り、読めたら表示用の三角形を作り始める
    fn finish_model_file_reading(&mut self, outcome: ModelFileReadingOutcome) {
        let Some(open) = self.model_open.take() else {
            return;
        };
        let ModelOpenStage::Reading { reading, started } = &open.stage else {
            unreachable!("the model file is being read");
        };
        let read_ms = millis_since(*started);
        match outcome {
            ModelFileReadingOutcome::Read(file) if !reading.is_cancel_requested() => {
                let mut document =
                    super::machining_conditions::with_default_names(self.ui_locale, |names| {
                        SpaceModelDocument::from_model_file(file, names)
                    });
                document.set_display_settings(self.app_settings.product_shape_display());
                let preparation = document.start_display_mesh_preparation();
                self.model_open = Some(RunningModelOpen {
                    command: open.command,
                    path: open.path,
                    stage: ModelOpenStage::Preparing {
                        document: Box::new(document),
                        preparation,
                        read_ms,
                        preparing: Instant::now(),
                    },
                });
            }
            ModelFileReadingOutcome::Failed(error) => {
                tracing::warn!(
                    path = %open.path.display(),
                    elapsed_ms = read_ms,
                    "model file open failed: {error}"
                );
                self.set_notice(Notice::ModelOpenFailed {
                    file: file_name(&open.path),
                    reason: viewmodel::failure_message_mapper::model_file_failure_message(&error),
                });
                self.commands.finish(open.command);
            }
            ModelFileReadingOutcome::Read(_) | ModelFileReadingOutcome::Cancelled => {
                tracing::info!(
                    path = %open.path.display(),
                    elapsed_ms = read_ms,
                    "model file open cancelled"
                );
                self.set_notice(Notice::ModelOpenCancelled {
                    file: file_name(&open.path),
                });
                self.commands.finish(open.command);
            }
        }
    }

    /// 表示用の三角形の作成の結果 `outcome` を受け取り、作り終えていれば、空間モデルを入れ替えて表示する
    fn finish_display_mesh_preparation(&mut self, outcome: DisplayMeshPreparationOutcome) {
        let Some(open) = self.model_open.take() else {
            return;
        };
        let ModelOpenStage::Preparing {
            document,
            preparation,
            read_ms,
            preparing,
        } = open.stage
        else {
            unreachable!("the display meshes are being prepared");
        };
        self.commands.finish(open.command);
        let file = file_name(&open.path);
        let preparing_ms = millis_since(preparing);
        if outcome == DisplayMeshPreparationOutcome::Prepared && !preparation.is_cancel_requested()
        {
            // 読む時間と、表示用の三角形を作る時間と、製品形状を表示する時間を分けて出す
            let shown = Instant::now();
            self.replace_document(*document);
            tracing::info!(
                path = %open.path.display(),
                elapsed_ms = read_ms,
                preparing_ms,
                display_ms = millis_since(shown),
                bytes = file_bytes(&open.path),
                "model file opened"
            );
            self.set_notice(Notice::ModelOpened { file });
        } else {
            tracing::info!(
                path = %open.path.display(),
                elapsed_ms = read_ms,
                preparing_ms,
                "model file open cancelled"
            );
            self.set_notice(Notice::ModelOpenCancelled { file });
        }
    }

    /// 開いているモデルファイルの、読み込み・表示用の三角形の作成に取り消しを頼む（止まるのを待たない）
    pub(crate) fn cancel_model_open(&self) {
        if let Some(open) = &self.model_open {
            open.stage.request_cancel();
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
            fraction: open.stage.fraction(),
            cancelling: open.stage.is_cancel_requested(),
            cancellable: true,
        })
    }
}
