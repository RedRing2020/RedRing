//! AppState のモデルファイルの操作（新規・開く・保存・名前を付けて保存・新規読み込み・読み込み・終了）と、保存して
//! いない変更の確かめを扱うモジュール。
//!
//! 確かめの画面は描画を止めるため、操作は要求として積み、イベントの処理が終わった後に行う。ファイルを選ぶ画面は
//! 別のスレッドで開き、閉じるまで残りの操作を待たせる。
//!
//! 操作は、コマンドとして行う。別のスレッドの形状の読み込みの最中は、製品形状を変える・空間モデルを入れ替える操作を
//! 待たせ、読み込みが終わってから行う。アプリを終える操作は、読み込みを取り消し、止まってから行う。保存は、保存し
//! 始めた時点の写しを別のスレッドで書き、その間は、続けての保存・空間モデルを入れ替える操作・アプリを終える操作を、
//! 書き終えるまで待たせる。

use std::path::{Path, PathBuf};
use std::time::Instant;

use super::AppState;
use super::file_dialog::{FileDialogPurpose, one_file};
use crate::help_ui::Notice;
use crate::menu_bar_messages::resolve_menu_bar_text;
use viewmodel::document_command::{DocumentCommandKind, Started, Submission};
use viewmodel::space_model_document::SpaceModelDocument;

/// 読み込める形状ファイルの形式（ファイルを開く画面の種類の名前と拡張子。大文字・小文字を区別する OS のため両方）
/// STEP ファイルの拡張子（大文字と小文字は区別しない）
const STEP_EXTENSIONS: &[&str] = &["step", "stp", "STEP", "STP"];
const SHAPE_FILE_FORMATS: &[(&str, &[&str])] =
    &[("STL", &["stl", "STL"]), ("STEP", STEP_EXTENSIONS)];

/// STEP ファイルか（拡張子で決める）
pub(super) fn is_step_file(path: &Path) -> bool {
    path.extension().is_some_and(|extension| {
        STEP_EXTENSIONS
            .iter()
            .any(|step| extension.eq_ignore_ascii_case(step))
    })
}

/// モデルファイルの拡張子
const MODEL_FILE_EXTENSION: &str = "rrm";

/// モデルファイルを選ぶ画面の拡張子（大文字・小文字を区別する OS のため両方）
const MODEL_FILE_EXTENSIONS: &[&str] = &["rrm", "RRM"];

/// モデルファイルの操作
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FileAction {
    /// 空の空間モデルにする
    New,
    /// モデルファイルを選んで開く（選んだファイルは `OpenPath` として開く）
    Open,
    /// モデルファイル（ドロップしたファイル・選んだファイル）を開く（保存していない変更は、開き始めるときに確かめる）
    OpenPath(PathBuf),
    /// 開いたファイルに保存する（まだなければ、名前を付けて保存）
    Save,
    /// ファイルを選んで保存する（選んだファイルは `SaveTo` として保存する）
    SaveAs,
    /// ファイル `path` に、別のスレッドで保存する（保存できたら、続けて操作 `then` を行う）
    SaveTo {
        path: PathBuf,
        then: Option<Box<FileAction>>,
    },
    /// STEP ファイルを選んで、新しい空間モデルを作る（選んだファイルは `NewFromStepPath` として読む）
    NewFromStep,
    /// STEP ファイルを別のスレッドで読み、読めたら、その形状の新しい空間モデルと入れ替える（保存していない変更は、
    /// 読み始めるときに確かめる）
    NewFromStepPath(PathBuf),
    /// 形状ファイルを選んで、今の空間モデルに加える
    Load,
    /// 形状ファイル（ドロップしたファイル）を、今の空間モデルに加える
    LoadPath(PathBuf),
    /// アプリを終える
    Exit,
}

impl FileAction {
    /// 操作のコマンドの種類（実行中のコマンドの最中に来たときの、受け付け方を決める）
    fn command_kind(&self) -> DocumentCommandKind {
        match self {
            Self::New => DocumentCommandKind::ReplaceModel,
            // 別のスレッドで読み、表示用の三角形を作る
            Self::OpenPath(_) | Self::NewFromStepPath(_) => {
                DocumentCommandKind::ReplaceModelInBackground
            }
            // 名前を付けて保存は、ファイルを選ぶ画面を、保存の最中には開かない
            Self::Save | Self::SaveAs | Self::SaveTo { .. } => DocumentCommandKind::SaveModel,
            // ファイルを選ぶ画面を開くだけで、選んだファイルは `OpenPath`・`LoadPath` として開く・読み込む
            Self::Open | Self::NewFromStep | Self::Load => DocumentCommandKind::NoAccess,
            Self::LoadPath(_) => DocumentCommandKind::ImportShapeInBackground,
            Self::Exit => DocumentCommandKind::Exit,
        }
    }
}

/// 保存していない変更の確かめの答え
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiscardAnswer {
    Save,
    DontSave,
    Cancel,
}

impl AppState {
    /// モデルファイルの操作 `action` を要求する（イベントの処理が終わった後に、要求の順に行う。同じ操作がまだ残って
    /// いれば・待たせてあれば、重ねない）
    pub(crate) fn request_file_action(&mut self, action: FileAction) {
        // 工程の表で編集している名前は、確定してから行う（保存する文書に入れるため）。確定は、まだ入力欄が受け取って
        // いない打った文字を入れるよう、次の画面の描画で行う
        if self.is_operation_name_editing() {
            self.operation_name_confirm_requested = true;
        }
        if !self.file_actions.contains(&action) && !self.waiting_file_actions.contains(&action) {
            self.file_actions.push(action);
        }
    }

    /// ウィンドウに落としたファイルを、モデルファイルなら開き、それ以外は形状ファイルとして読み込む（いくつか落とした
    /// ときは、落とした順に行う）
    pub fn drop_file(&mut self, path: PathBuf) {
        if is_model_file(&path) {
            self.request_file_action(FileAction::OpenPath(path));
        } else {
            self.request_file_action(FileAction::LoadPath(path));
        }
    }

    /// アプリを終えてよいことが決まったか（保存していない変更を確かめた後）
    pub fn exit_confirmed(&self) -> bool {
        self.exit_confirmed
    }

    /// 要求されたモデルファイルの操作を、コマンドとして、要求の順に行う（ファイルを選ぶ画面を開いたら、閉じるまで
    /// 残りを待たせる）。別のスレッドの形状の読み込みが終わっていれば、先に結果を反映する
    ///
    /// 実行中のコマンド（別のスレッドの形状の読み込み）が許さない操作は待たせ、読み込みが終わってから行う。待たせた
    /// 操作が、読み込みを取り消してから行うもの（アプリを終える）なら、読み込みに取り消しを頼む。
    ///
    /// 要求された操作は、終わった読み込みを反映する前に出す。読み込みの最中に頼んだ保存は、読み込む前の空間モデルを
    /// 書き、読み込みの最中に頼んだ終了は、読み終えていても、読み込みを取り消して（加えずに）から行う。
    pub(super) fn run_file_actions(&mut self) {
        // 保存は、保存し始めた時点の写しを書くので、ファイルを選ぶ画面を開いている間も、書き終えたら反映する（続けて
        // 行う操作は、画面を閉じてから出す）
        self.finish_model_save();
        if self.file_dialog_open() {
            return;
        }
        if self.waits_for_operation_name_confirm() {
            return;
        }
        self.submit_requested_file_actions();
        // 要求した操作がファイルを選ぶ画面を開いた（名前を付けて保存など）ら、閉じるまで読み込みの結果を反映しない（選んだ
        // ファイルに、読み込む前の空間モデルを書くため）
        if self.file_dialog_open() {
            return;
        }
        // 今の空間モデルに加える読み込みは、待たせた保存があれば、その保存を始めるまで反映しない（読み込みの最中に
        // 頼んだ保存が、読み込む前の空間モデルを書くように）。新しい空間モデルを作る読み込みは、保存の方が待つので
        // 待たせない
        if self.new_model_import_running() || !self.save_waiting() {
            self.finish_shape_import();
        }
        self.finish_model_open();
        self.finish_shading_preparation();
        // 待たせた操作を行う前にも、工程の表で編集している名前を確定する（要求した後に編集を始めた名前も、文書に
        // 入れてから行う）
        if self.file_actions.is_empty()
            && self.can_start_file_action()
            && self.commands.has_ready()
            && self.is_operation_name_editing()
        {
            self.operation_name_confirm_requested = true;
            if self.waits_for_operation_name_confirm() {
                return;
            }
        }
        // 待たせた操作のうち、行えるようになったもの（1 つ行うたびに、残りを確かめ直す）。行った操作が要求した操作
        // （保存していない変更の保存）があれば、それを先に出し、残りは次のフレームに行う
        while self.can_start_file_action()
            && self.file_actions.is_empty()
            && let Some(started) = self.commands.take_ready()
        {
            self.waiting_file_actions
                .retain(|waiting| *waiting != started.command);
            self.run_started(started);
        }
        // 待たせていた操作を行う間に要求された操作
        self.submit_requested_file_actions();
    }

    /// ファイルの操作が残っているか（別のスレッドの処理か、ファイルを選ぶ画面の結果を待っているか、まだ行っていない
    /// 操作がある）
    pub(crate) fn file_work_pending(&self) -> bool {
        self.shape_import.is_some()
            || self.model_open.is_some()
            || self.shading_preparation.is_some()
            || self.model_save.is_some()
            || self.file_dialog_open()
            || !self.file_actions.is_empty()
            || self.commands.has_ready()
    }

    /// 確定を頼んだ、編集している名前を、まだ確定していないか（確定は、まだ入力欄が受け取っていない打った文字を
    /// 入れるよう、次の画面の描画で行う。最小化して描かない間は、待たずに今の名前で確定する）
    fn waits_for_operation_name_confirm(&mut self) -> bool {
        if !self.operation_name_confirm_requested || !self.is_operation_name_editing() {
            return false;
        }
        if self.window.is_minimized() != Some(true) {
            return true;
        }
        self.operation_name_confirm_requested = false;
        self.confirm_operation_name_edit();
        false
    }

    /// 要求された操作を、要求の順に実行の係に出す（すぐ実行できるものは行い、ほかは待たせる）。待たせた操作が、取り消して
    /// から行うものなら、取り消すコマンドに取り消しを頼む
    fn submit_requested_file_actions(&mut self) {
        while self.can_start_file_action() && !self.file_actions.is_empty() {
            let action = self.file_actions.remove(0);
            match self
                .commands
                .submit(action.command_kind().declaration(), action.clone())
            {
                Submission::Started(started) => self.run_started(started),
                Submission::Queued => self.waiting_file_actions.push(action),
                // 受け付けないと宣言した操作はない
                Submission::Rejected(_) => {}
            }
        }
        for command in self.commands.take_cancel_requests() {
            self.cancel_command(command);
        }
    }

    /// 待たせた操作に、保存があるか
    fn save_waiting(&self) -> bool {
        self.waiting_file_actions.iter().any(|action| {
            matches!(
                action,
                FileAction::Save | FileAction::SaveAs | FileAction::SaveTo { .. }
            )
        })
    }

    /// 次のモデルファイルの操作を始めてよいか（終えることが決まった後・ファイルを選ぶ画面を開いている間は、始めない）
    fn can_start_file_action(&self) -> bool {
        !self.exit_confirmed && !self.file_dialog_open()
    }

    /// 実行を始めたコマンド `started` の操作を行う。その場で終わる操作は、行ってからコマンドを終える。別のスレッドの
    /// 形状の読み込みと、モデルファイルを開く・保存する処理は、終わったときにコマンドを終える
    fn run_started(&mut self, started: Started<FileAction>) {
        let Started { id, command } = started;
        match command {
            FileAction::LoadPath(path) => self.start_shape_import(id, path),
            FileAction::OpenPath(path) => {
                if self.confirm_discard(&FileAction::OpenPath(path.clone())) {
                    self.start_model_open(id, path);
                } else {
                    self.commands.finish(id);
                }
            }
            FileAction::NewFromStepPath(path) => {
                if self.confirm_discard(&FileAction::NewFromStepPath(path.clone())) {
                    self.start_new_model_import(id, path);
                } else {
                    self.commands.finish(id);
                }
            }
            FileAction::Save => match self.document.path().map(Path::to_path_buf) {
                Some(path) => self.start_model_save(id, path, None),
                None => {
                    self.save_document_as(None);
                    self.commands.finish(id);
                }
            },
            FileAction::SaveTo { path, then } => {
                self.start_model_save(id, path, then.map(|then| *then))
            }
            action => {
                self.run_file_action(action);
                self.commands.finish(id);
            }
        }
    }

    fn run_file_action(&mut self, action: FileAction) {
        match action {
            FileAction::New => {
                if self.confirm_discard(&FileAction::New) {
                    let mut document = super::machining_conditions::with_default_names(
                        self.ui_locale,
                        SpaceModelDocument::new,
                    );
                    document.set_display_settings(self.app_settings.product_shape_display());
                    self.replace_document(document);
                    self.set_notice(Notice::ModelCreated);
                }
            }
            // 保存していない変更は、選んだファイルを開き始めるときに確かめる（確かめた後に、ほかの操作で空間
            // モデルが変わらないように）
            FileAction::Open => {
                let picking = self.model_file_dialog().pick_file();
                self.open_file_dialog(FileDialogPurpose::OpenModel, one_file(picking));
            }
            FileAction::OpenPath(_) => {
                unreachable!("a model file is opened by a command that stays running")
            }
            FileAction::NewFromStep => self.pick_step_file_for_new_model(),
            FileAction::NewFromStepPath(_) => {
                unreachable!("a STEP file is read by a command that stays running")
            }
            FileAction::Save | FileAction::SaveTo { .. } => {
                unreachable!("a model file is saved by a command that stays running")
            }
            FileAction::SaveAs => self.save_document_as(None),
            FileAction::Load => self.load_shape_file(),
            FileAction::LoadPath(_) => {
                unreachable!("a shape file is read by a command that stays running")
            }
            FileAction::Exit => {
                if self.confirm_discard(&FileAction::Exit) {
                    self.exit_confirmed = true;
                }
            }
        }
    }

    /// 保存していない変更があれば、保存するかを確かめる。続けてよければ `true`（保存しない・変更がない）。保存する
    /// ときは、保存を要求して（まだ名前のない文書は、名前を付けて保存する画面を開いて）`false` を返し、保存できたら
    /// 操作 `then` をし直す
    fn confirm_discard(&mut self, then: &FileAction) -> bool {
        if !self.document.is_modified() {
            return true;
        }
        match self.ask_discard() {
            DiscardAnswer::Save => {
                match self.document.path().map(Path::to_path_buf) {
                    Some(path) => self.request_save_to(path, Some(then.clone())),
                    None => self.save_document_as(Some(then.clone())),
                }
                false
            }
            DiscardAnswer::DontSave => true,
            DiscardAnswer::Cancel => false,
        }
    }

    /// 保存していない変更を保存するかを、OS のメッセージの画面で確かめる（ボタンは OS の標準の「はい・いいえ・
    /// キャンセル」で、名前は OS の言語で出る。Windows の標準の画面は、ボタンの名前を変えられないため）
    fn ask_discard(&self) -> DiscardAnswer {
        let answer = rfd::MessageDialog::new()
            .set_parent(&*self.window)
            .set_level(rfd::MessageLevel::Warning)
            .set_title(crate::app::APP_TITLE)
            .set_description(resolve_menu_bar_text(
                self.ui_locale,
                "file.confirm.unsaved",
            ))
            .set_buttons(rfd::MessageButtons::YesNoCancel)
            .show();
        match answer {
            rfd::MessageDialogResult::Yes => DiscardAnswer::Save,
            rfd::MessageDialogResult::No => DiscardAnswer::DontSave,
            _ => DiscardAnswer::Cancel,
        }
    }

    /// 名前を付けて保存する画面を開く（保存できたら、続けて操作 `then` を行う）
    fn save_document_as(&mut self, then: Option<FileAction>) {
        let mut dialog = self.model_file_dialog();
        dialog = match self.document.path() {
            Some(path) => match path.file_name() {
                Some(name) => dialog.set_file_name(name.to_string_lossy()),
                None => dialog,
            },
            None => dialog.set_file_name(format!(
                "{}.{MODEL_FILE_EXTENSION}",
                self.unsaved_document_name()
            )),
        };
        let picking = dialog.save_file();
        self.open_file_dialog(FileDialogPurpose::SaveModelAs { then }, one_file(picking));
    }

    /// 名前を付けて保存する画面で選んだ `path` への保存を要求する（モデルファイルの拡張子がなければ足す。保存できたら、
    /// 続けて操作 `then` を行う）
    pub(super) fn request_save_to_new_file(&mut self, path: PathBuf, then: Option<FileAction>) {
        self.request_save_to(with_model_file_extension(path), then);
    }

    /// ファイル `path` への保存を、ほかに要求された操作より先に要求する（保存できたら、続けて操作 `then` を行う）
    fn request_save_to(&mut self, path: PathBuf, then: Option<FileAction>) {
        self.file_actions.insert(
            0,
            FileAction::SaveTo {
                path,
                then: then.map(Box::new),
            },
        );
    }

    /// 空間モデルの文書を `document` に置き換え、その製品形状を表示する
    pub(super) fn replace_document(&mut self, document: SpaceModelDocument) {
        self.discard_shading_preparation();
        self.document = document;
        self.cutting_simulation.forget_condition_checks();
        // 開いたモデルファイル・新規の空間モデルでは、加工手順を開かない（CAM の表示は、製品形状を描き直すときに放す）
        self.forget_machining_sequence_state();
        self.show_product_shapes();
    }

    /// モデルファイルを選ぶ画面（開く・保存）
    fn model_file_dialog(&self) -> rfd::AsyncFileDialog {
        let mut dialog = rfd::AsyncFileDialog::new()
            .set_parent(&*self.window)
            .add_filter(
                resolve_menu_bar_text(self.ui_locale, "file.model_file"),
                MODEL_FILE_EXTENSIONS,
            );
        if let Some(folder) = self.document.path().and_then(Path::parent) {
            dialog = dialog.set_directory(folder);
        }
        dialog
    }

    /// 形状ファイルを選ぶ画面を開く（選んだファイルは、ドラッグ＆ドロップと同じ経路で読み込む）
    fn load_shape_file(&mut self) {
        let supported: Vec<&str> = SHAPE_FILE_FORMATS
            .iter()
            .flat_map(|(_, extensions)| extensions.iter().copied())
            .collect();
        let mut dialog = rfd::AsyncFileDialog::new()
            .set_parent(&*self.window)
            .add_filter(
                resolve_menu_bar_text(self.ui_locale, "menu.file.load.supported"),
                &supported,
            );
        for (name, extensions) in SHAPE_FILE_FORMATS {
            dialog = dialog.add_filter(*name, extensions);
        }
        let picking = dialog.pick_file();
        self.open_file_dialog(FileDialogPurpose::LoadShape, one_file(picking));
    }

    /// STEP ファイルを選ぶ画面を開く（選んだファイルから、新しい空間モデルを作る）
    fn pick_step_file_for_new_model(&mut self) {
        let picking = rfd::AsyncFileDialog::new()
            .set_parent(&*self.window)
            .add_filter("STEP", STEP_EXTENSIONS)
            .pick_file();
        self.open_file_dialog(FileDialogPurpose::NewModelFromStep, one_file(picking));
    }

    /// まだ保存していない文書の名前（名前を付けていなければ「無題」）
    fn unsaved_document_name(&self) -> String {
        self.document.unsaved_name().map_or_else(
            || resolve_menu_bar_text(self.ui_locale, "file.untitled"),
            str::to_string,
        )
    }

    /// ウィンドウのタイトルの先頭（モデルファイルの名前と、保存していない変更の印）
    pub(super) fn document_title(&self) -> String {
        let name = self
            .document
            .path()
            .map_or_else(|| self.unsaved_document_name(), file_name);
        let modified = if self.document.is_modified() { "*" } else { "" };
        format!("{name}{modified}")
    }

    /// ウィンドウのタイトルを今の文書に合わせる（文書のタイトルが変わったときだけ出し直す。切削シミュレーションの時点を
    /// 出している間は、その後ろに時点を出す）
    pub fn refresh_window_title(&mut self) {
        let document_title = self.document_title();
        if document_title == self.window_title {
            return;
        }
        self.window_title = document_title;
        if self.cutting_animation.is_some() && !self.debug_view_shown() {
            self.refresh_snapshot_window_title();
        } else {
            self.window.set_title(&format!(
                "{} - {}",
                self.window_title,
                crate::app::APP_TITLE
            ));
        }
    }
}

/// モデルファイル（拡張子が `.rrm`）か
fn is_model_file(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case(MODEL_FILE_EXTENSION))
}

/// パス `path` のファイルの名前（名前がなければパスそのもの）
pub(super) fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// `started` から今までのミリ秒（時間のかかる処理のログに出す）
pub(super) fn millis_since(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// ファイル `path` の大きさ（バイト。読めなければ `None`。時間のかかる処理のログに出す）
pub(super) fn file_bytes(path: &Path) -> Option<u64> {
    std::fs::metadata(path).ok().map(|metadata| metadata.len())
}

/// モデルファイルの拡張子でなければ、モデルファイルの拡張子を足す（名前の中の `.` は残す）
fn with_model_file_extension(path: PathBuf) -> PathBuf {
    if is_model_file(&path) {
        return path;
    }
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".");
    name.push(MODEL_FILE_EXTENSION);
    path.with_file_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_actions_are_commands_of_the_kind_of_what_they_touch() {
        let kind = |action: FileAction| action.command_kind();
        assert_eq!(kind(FileAction::New), DocumentCommandKind::ReplaceModel);
        assert_eq!(kind(FileAction::Open), DocumentCommandKind::NoAccess);
        // モデルファイルは、開いた後、表示用の三角形を別のスレッドで作る
        assert_eq!(
            kind(FileAction::OpenPath(PathBuf::from("a.rrm"))),
            DocumentCommandKind::ReplaceModelInBackground
        );
        assert_eq!(kind(FileAction::Save), DocumentCommandKind::SaveModel);
        assert_eq!(kind(FileAction::SaveAs), DocumentCommandKind::SaveModel);
        assert_eq!(
            kind(FileAction::SaveTo {
                path: PathBuf::from("a.rrm"),
                then: Some(Box::new(FileAction::Exit)),
            }),
            DocumentCommandKind::SaveModel
        );
        assert_eq!(kind(FileAction::Load), DocumentCommandKind::NoAccess);
        // STEP から新しい空間モデルを作るのは、読み終えてから入れ替える
        assert_eq!(kind(FileAction::NewFromStep), DocumentCommandKind::NoAccess);
        assert_eq!(
            kind(FileAction::NewFromStepPath(PathBuf::from("a.step"))),
            DocumentCommandKind::ReplaceModelInBackground
        );
        assert_eq!(kind(FileAction::Exit), DocumentCommandKind::Exit);
        // 形状ファイルは、形式によらず別のスレッドで読む
        for shape in ["a.step", "a.STP", "a.stl"] {
            assert_eq!(
                kind(FileAction::LoadPath(PathBuf::from(shape))),
                DocumentCommandKind::ImportShapeInBackground
            );
        }
    }

    #[test]
    fn saved_files_always_get_the_model_file_extension() {
        assert_eq!(
            with_model_file_extension(PathBuf::from("a/model")),
            PathBuf::from("a/model.rrm")
        );
        assert_eq!(
            with_model_file_extension(PathBuf::from("a/model.rrm")),
            PathBuf::from("a/model.rrm")
        );
        assert_eq!(
            with_model_file_extension(PathBuf::from("a/model.RRM")),
            PathBuf::from("a/model.RRM")
        );
        assert_eq!(
            with_model_file_extension(PathBuf::from("a/part.v2")),
            PathBuf::from("a/part.v2.rrm")
        );
    }
}
