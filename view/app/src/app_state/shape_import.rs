//! AppState の、別のスレッドで行う形状の読み込み（STEP・STL）を扱うモジュール。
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
use viewmodel::stl_reading::{StlReading, StlReadingOutcome};

use super::AppState;
use super::model_file::{file_bytes, file_name, is_step_file, millis_since};
use crate::help_messages::resolve_help_text;
use crate::help_ui::{Notice, ProgressLine, StepImportIssues};

/// 別のスレッドで行っている形状の読み込み
pub(super) struct RunningShapeImport {
    /// 実行中のコマンドの識別子
    command: CommandId,
    reading: ShapeReading,
    path: PathBuf,
    started: Instant,
    /// 新規読み込みの新しい文書（読めた形状を加えて、今の文書と入れ替える。今の文書に加えるときは `None`）
    new_document: Option<SpaceModelDocument>,
}

/// 形式ごとの、別のスレッドの読み込み
enum ShapeReading {
    /// STEP（止めて聞いている間の中身を持ち、大きいので箱に入れる）
    Step(Box<StepReading>),
    Stl(StlReading),
}

/// 形式ごとの、読み込みの結果
enum ShapeReadingOutcome {
    Step(StepReadingOutcome),
    Stl(StlReadingOutcome),
}

impl ShapeReading {
    /// 終わっていれば、結果を受け取る（終わっていないとき・受け取った後は `None`）
    fn take_outcome(&mut self) -> Option<ShapeReadingOutcome> {
        match self {
            Self::Step(reading) => reading.take_outcome().map(ShapeReadingOutcome::Step),
            Self::Stl(reading) => reading.take_outcome().map(ShapeReadingOutcome::Stl),
        }
    }

    /// 取り消しを頼む（止まるのを待たない）
    fn request_cancel(&self) {
        match self {
            Self::Step(reading) => reading.request_cancel(),
            Self::Stl(reading) => reading.request_cancel(),
        }
    }

    /// 取り消しを頼んであるか
    fn is_cancel_requested(&self) -> bool {
        match self {
            Self::Step(reading) => reading.is_cancel_requested(),
            Self::Stl(reading) => reading.is_cancel_requested(),
        }
    }

    /// 進み具合の割合（まだ知らせていなければ `None`）
    fn fraction(&self) -> Option<f32> {
        match self {
            Self::Step(reading) => reading
                .progress()
                .map(|progress| progress.done as f32 / progress.total.max(1) as f32),
            Self::Stl(reading) => reading
                .progress()
                .map(|progress| progress.done as f32 / progress.total.max(1) as f32),
        }
    }
}

impl AppState {
    /// 形状ファイル `path`（STEP・STL）の読み込みを、コマンド `command` の処理として、別のスレッドで始める
    pub(super) fn start_shape_import(&mut self, command: CommandId, path: PathBuf) {
        let reading = if is_step_file(&path) {
            self.before_visible_shells_change();
            ShapeReading::Step(Box::new(
                self.document
                    .start_step_reading(&path, self.app_settings.step_tolerance_matching()),
            ))
        } else {
            ShapeReading::Stl(self.document.start_stl_reading(&path))
        };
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
        // 読み終えると文書を入れ替えるため、今の文書のシェーディングの三角形の作成を止める（読み込むのを取り消した・
        // 読めなかったときは今の文書が残り、面の作り直しはそのときに始め直す）
        self.stop_shading_preparation_before_document_change();
        let mut document = super::machining_conditions::with_default_names(
            self.ui_locale,
            SpaceModelDocument::new,
        );
        document.set_display_settings(self.app_settings.product_shape_display());
        if let Some(stem) = path.file_stem() {
            document.set_unsaved_name(stem.to_string_lossy().into_owned());
        }
        let reading = ShapeReading::Step(Box::new(
            document.start_step_reading(&path, self.app_settings.step_tolerance_matching()),
        ));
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
        if let ShapeReadingOutcome::Step(StepReadingOutcome::Asking(question)) = outcome {
            self.answer_step_tolerance_question(question);
            return;
        }
        let Some(import) = self.shape_import.take() else {
            return;
        };
        self.commands.finish(import.command);
        match outcome {
            ShapeReadingOutcome::Step(outcome) => self.finish_step_import(import, outcome),
            ShapeReadingOutcome::Stl(outcome) => self.finish_stl_import(&import, outcome),
        }
        // 新しく読み込む間に変えた面と稜線の表示の許容誤差を、取り消した・読めなかったときも反映する
        self.apply_display_tolerances();
    }

    /// 終わった STEP の読み込み `import` の結果 `outcome` を、文書に反映する
    fn finish_step_import(&mut self, mut import: RunningShapeImport, outcome: StepReadingOutcome) {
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
                self.report_shape_import_cancelled(&import.path, file, elapsed_ms);
            }
        }
    }

    /// 終わった STL の読み込み `import` の結果 `outcome` を、今の文書に反映する
    fn finish_stl_import(&mut self, import: &RunningShapeImport, outcome: StlReadingOutcome) {
        let file = file_name(&import.path);
        let elapsed_ms = millis_since(import.started);
        match outcome {
            StlReadingOutcome::Read(shape) if !import.reading.is_cancel_requested() => {
                // 読む時間と、反映して製品形状を表示する時間を分けて出す
                let shown = Instant::now();
                self.document.add_stl_shape(shape);
                self.show_imported_shapes(Notice::ShapeImported { file });
                tracing::info!(
                    path = %import.path.display(),
                    elapsed_ms,
                    display_ms = millis_since(shown),
                    bytes = file_bytes(&import.path),
                    "product shape imported"
                );
            }
            StlReadingOutcome::Failed(error) => {
                self.report_shape_import_failure(
                    &import.path,
                    file,
                    elapsed_ms,
                    &error,
                    product_shape_failure_message(&error),
                );
            }
            StlReadingOutcome::Read(_) | StlReadingOutcome::Cancelled => {
                self.report_shape_import_cancelled(&import.path, file, elapsed_ms);
            }
        }
    }

    /// 形状ファイル `path`（名前 `file`）の読み込みを取り消したことを、ログと画面に出す
    fn report_shape_import_cancelled(&mut self, path: &Path, file: String, elapsed_ms: u64) {
        tracing::info!(
            path = %path.display(),
            elapsed_ms,
            "product shape import cancelled"
        );
        self.set_notice(Notice::ShapeImportCancelled { file });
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
        let Some(RunningShapeImport {
            reading: ShapeReading::Step(reading),
            ..
        }) = self.shape_import.as_mut()
        else {
            return;
        };
        tracing::info!(
            ?answer,
            file = question.file,
            model = question.model,
            "STEP tolerance question answered"
        );
        match answer {
            rfd::MessageDialogResult::Yes => reading.answer(true),
            rfd::MessageDialogResult::No => reading.answer(false),
            _ => reading.request_cancel(),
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
        let fraction = import.reading.fraction();
        Some(ProgressLine {
            text: resolve_help_text(
                self.ui_locale,
                "progress.shape_import",
                &[("file", file_name(&import.path))],
            ),
            fraction,
            cancelling: import.reading.is_cancel_requested(),
            cancellable: true,
        })
    }
}
