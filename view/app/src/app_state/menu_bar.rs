//! AppState のメニューバーの項目を扱うモジュール。

use super::AppState;
use super::model_file::FileAction;
use crate::machining_conditions_ui::ConditionDialog;
use crate::menu_bar_ui::{FileMenuItem, MachiningMenuItem, MenuBarUiState};

impl AppState {
    pub(crate) fn prepare_menu_bar_state(&self) -> MenuBarUiState {
        MenuBarUiState {
            locale: self.ui_locale,
            machining_sequence_open: self.machining_sequence_open,
            operation_list_shown: self.operation_list_shown,
            condition_dialog_open: self.is_condition_dialog_open(),
            product_tree_shown: self.product_tree_open,
            file_requested: None,
            machining_requested: None,
            product_tree_requested: false,
            locale_requested: None,
            controls_requested: false,
            about_requested: false,
        }
    }

    pub(crate) fn apply_menu_bar_state(&mut self, state: MenuBarUiState) {
        if let Some(item) = state.file_requested {
            self.request_file_action(match item {
                FileMenuItem::New => FileAction::New,
                FileMenuItem::Open => FileAction::Open,
                FileMenuItem::Save => FileAction::Save,
                FileMenuItem::SaveAs => FileAction::SaveAs,
                FileMenuItem::NewFromStep => FileAction::NewFromStep,
                FileMenuItem::Load => FileAction::Load,
                FileMenuItem::Exit => FileAction::Exit,
            });
        }
        match state.machining_requested {
            Some(MachiningMenuItem::OpenSequence) => self.open_machining_sequence(),
            Some(MachiningMenuItem::CloseSequence) => self.close_machining_sequence(),
            Some(MachiningMenuItem::OperationList) => self.toggle_operation_list(),
            Some(MachiningMenuItem::OperationSettings) => {
                self.open_condition_dialog(ConditionDialog::Operation);
            }
            Some(MachiningMenuItem::SequenceSettings) => {
                self.open_condition_dialog(ConditionDialog::Sequence);
            }
            Some(MachiningMenuItem::ToolLibrary) => self.open_tool_library_window(),
            None => {}
        }
        if state.product_tree_requested {
            self.product_tree_open = !self.product_tree_open;
        }
        if let Some(locale) = state.locale_requested {
            self.set_ui_locale(locale);
        }
        if state.controls_requested {
            self.open_help_controls();
        }
        if state.about_requested {
            self.open_help_about();
        }
    }

    /// ファイルを選ぶ画面が閉じていれば選んだ結果を受け取り、選ばれたメニューの項目・要求されたモデルファイルの操作を
    /// 行う（確かめの画面は描画を止めるため、描画の途中ではなく、イベントの処理が終わった後に呼ぶ）
    pub fn run_requested_menu_actions(&mut self) {
        self.receive_file_dialog_result();
        self.run_file_actions();
        self.run_tool_library_action();
        self.refresh_window_title();
    }
}
