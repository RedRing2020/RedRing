//! AppState の、別のスレッドで行う形状の読み込み（STEP）を扱うモジュール。
//!
//! 読み込みは、終わるまで実行中のまま残るコマンドとして始める。毎フレーム、進み具合を画面の下の行に出し、終わって
//! いれば、結果を文書に反映してコマンドを終える。新規読み込みでは、新しい文書に加え、今の文書と入れ替える。
//! 形状のないモデルで、モデルの許容誤差を STEP に合わせるかを聞く設定のときは、読み込みが止まったところで聞き、
//! 答えで続ける。

use std::path::{Path, PathBuf};
use std::time::Instant;

use viewmodel::document_command::CommandId;
use viewmodel::failure_message_mapper::product_shape_failure_message;
use viewmodel::message_catalog::UiMessage;
use viewmodel::space_model_document::SpaceModelDocument;
use viewmodel::step_reading::{StepReading, StepReadingOutcome, StepToleranceQuestion};

use super::AppState;
use super::model_file::{file_bytes, file_name, millis_since};
use crate::help_messages::resolve_help_text;
use crate::help_ui::{Notice, ProgressLine, StepImportIssues};

/// 別のスレッドで行っている形状の読み込み
pub(super) struct RunningShapeImport {
    /// 実行中のコマンドの識別子
    command: CommandId,
    reading: StepReading,
    path: PathBuf,
    started: Instant,
    /// 新規読み込みの新しい文書（読めた形状を加えて、今の文書と入れ替える。今の文書に加えるときは `None`）
    new_document: Option<SpaceModelDocument>,
}

impl AppState {
    /// 形状ファイル `path`（STEP）の読み込みを、コマンド `command` の処理として、別のスレッドで始める
    pub(super) fn start_shape_import(&mut self, command: CommandId, path: PathBuf) {
        let reading = self
            .document
            .start_step_reading(&path, self.app_settings.step_tolerance_matching());
        self.shape_import = Some(RunningShapeImport {
            command,
            reading,
            path,
            started: Instant::now(),
            new_document: None,
        });
    }

    /// STEP ファイル `path` から新しい空間モデルを作る読み込みを、コマンド `command` の処理として、別のスレッドで
    /// 始める（新しい文書は、既定のモデルの許容誤差で作り、名前は STEP のファイルの名前にする）
    pub(super) fn start_new_model_import(&mut self, command: CommandId, path: PathBuf) {
        let mut document = super::machining_conditions::with_default_names(
            self.ui_locale,
            SpaceModelDocument::new,
        );
        if let Some(stem) = path.file_stem() {
            document.set_unsaved_name(stem.to_string_lossy().into_owned());
        }
        let reading =
            document.start_step_reading(&path, self.app_settings.step_tolerance_matching());
        self.shape_import = Some(RunningShapeImport {
            command,
            reading,
            path,
            started: Instant::now(),
            new_document: Some(document),
        });
    }

    /// 新規読み込みで、今の文書を入れ替えようとしているか（その間に今の文書を変えても、入れ替えで捨てる）
    pub(super) fn new_model_import_running(&self) -> bool {
        self.shape_import
            .as_ref()
            .is_some_and(|import| import.new_document.is_some())
    }

    /// 別のスレッドの形状の読み込みが終わっていれば、結果を文書に反映して、コマンドを終える（取り消した・読めなかった
    /// ときは、何も加えない。取り消しを頼んだ後に読み終えていたときも、取り消したものとして、加えない）
    pub(super) fn finish_shape_import(&mut self) {
        let Some(outcome) = self
            .shape_import
            .as_mut()
            .and_then(|import| import.reading.take_outcome())
        else {
            return;
        };
        if let StepReadingOutcome::Asking(question) = outcome {
            self.answer_step_tolerance_question(question);
            return;
        }
        let Some(mut import) = self.shape_import.take() else {
            return;
        };
        self.commands.finish(import.command);
        let file = file_name(&import.path);
        let elapsed_ms = millis_since(import.started);
        let cancel_requested = import.reading.is_cancel_requested();
        match outcome {
            StepReadingOutcome::Read(shapes) if !cancel_requested => {
                // 読む時間と、反映して製品形状を表示する時間を分けて出す
                let shown = Instant::now();
                let document = import.new_document.as_mut().unwrap_or(&mut self.document);
                let tolerance_before = document.model_tolerance();
                let report = match document.add_step_shapes(shapes) {
                    Ok(report) => report,
                    Err(error) => {
                        self.report_shape_import_failure(
                            &import.path,
                            file,
                            elapsed_ms,
                            &error,
                            product_shape_failure_message(&error),
                        );
                        return;
                    }
                };
                let tolerance = document.model_tolerance();
                let notice = Notice::StepImported {
                    file,
                    shapes: report.shells,
                    matched_tolerance: (tolerance != tolerance_before).then(|| tolerance.value()),
                    issues: StepImportIssues {
                        skipped_elements: report.skipped_elements,
                        unplaced_parts: report.unplaced_occurrences,
                        skipped_parts: report.skipped_occurrences,
                        coarse_tolerance: report
                            .coarse_tolerance
                            .map(|coarse| (coarse.file, coarse.model)),
                    },
                };
                let new_model = import.new_document.is_some();
                match import.new_document.take() {
                    // 新規読み込みは、読めたときだけ、今の文書と入れ替える（入れ替えで、製品形状を描き直す）
                    Some(document) => {
                        self.replace_document(document);
                        self.set_notice(notice);
                    }
                    None => self.show_imported_shapes(notice),
                }
                tracing::info!(
                    path = %import.path.display(),
                    new_model,
                    elapsed_ms,
                    display_ms = millis_since(shown),
                    bytes = file_bytes(&import.path),
                    "product shape imported"
                );
            }
            StepReadingOutcome::Failed(error) => {
                self.report_shape_import_failure(
                    &import.path,
                    file,
                    elapsed_ms,
                    &error,
                    product_shape_failure_message(&error),
                );
            }
            StepReadingOutcome::Read(_)
            | StepReadingOutcome::Cancelled
            | StepReadingOutcome::Asking(_) => {
                tracing::info!(
                    path = %import.path.display(),
                    elapsed_ms,
                    "product shape import cancelled"
                );
                self.set_notice(Notice::ShapeImportCancelled { file });
            }
        }
    }

    /// 読み込みを止めて聞いている問い `question`（モデルの許容誤差を STEP に合わせるか）を、OS のメッセージの画面で
    /// 聞き、答えで読み込みを続ける（取り消すと、読み込みを取り消す。ボタンは OS の標準の「はい・いいえ・
    /// キャンセル」）
    fn answer_step_tolerance_question(&mut self, question: StepToleranceQuestion) {
        let answer = rfd::MessageDialog::new()
            .set_parent(&*self.window)
            .set_level(rfd::MessageLevel::Info)
            .set_title(crate::app::APP_TITLE)
            .set_description(resolve_help_text(
                self.ui_locale,
                "confirm.step_tolerance",
                &[
                    ("file", question.file.to_string()),
                    ("model", question.model.to_string()),
                ],
            ))
            .set_buttons(rfd::MessageButtons::YesNoCancel)
            .show();
        let Some(import) = self.shape_import.as_mut() else {
            return;
        };
        tracing::info!(
            ?answer,
            file = question.file,
            model = question.model,
            "STEP tolerance question answered"
        );
        match answer {
            rfd::MessageDialogResult::Yes => import.reading.answer(true),
            rfd::MessageDialogResult::No => import.reading.answer(false),
            _ => import.reading.request_cancel(),
        }
    }

    /// 形状ファイル `path`（名前 `file`）の読み込みの失敗 `error` を、ログに出し、画面に理由 `reason` を出す
    fn report_shape_import_failure(
        &mut self,
        path: &Path,
        file: String,
        elapsed_ms: u64,
        error: &dyn std::fmt::Display,
        reason: UiMessage,
    ) {
        tracing::warn!(
            path = %path.display(),
            elapsed_ms,
            "product shape import failed: {error}"
        );
        self.set_notice(Notice::ShapeImportFailed { file, reason });
    }

    /// 別のスレッドの形状の読み込みに、取り消しを頼む（止まるのを待たない）
    pub(crate) fn cancel_shape_import(&self) {
        if let Some(import) = &self.shape_import {
            import.reading.request_cancel();
        }
    }

    /// コマンド `command` が別のスレッドの形状の読み込みか、開いているモデルファイルなら、取り消しを頼む
    pub(super) fn cancel_command(&self, command: CommandId) {
        if self
            .shape_import
            .as_ref()
            .is_some_and(|import| import.command == command)
        {
            self.cancel_shape_import();
        }
        self.cancel_model_open_command(command);
    }

    /// 画面の下の行に出す、形状の読み込みの進み具合（読み込んでいなければ `None`）
    pub(super) fn shape_import_progress(&self) -> Option<ProgressLine> {
        let import = self.shape_import.as_ref()?;
        let fraction = import
            .reading
            .progress()
            .map(|progress| progress.done as f32 / progress.total.max(1) as f32);
        Some(ProgressLine {
            text: resolve_help_text(
                self.ui_locale,
                "progress.shape_import",
                &[("file", file_name(&import.path))],
            ),
            fraction,
            cancelling: import.reading.is_cancel_requested(),
        })
    }
}
