//! ヘルプ（操作の一覧・バージョンの情報）のウィンドウと、画面の下の知らせの行

use crate::help_messages::resolve_help_text;
use crate::machining_conditions_ui::{OperationStatus, operation_status_text};
use crate::settings_panel_renderer::SYMBOL_FONT_FAMILY;
use egui::containers::menu::{MenuButton, MenuConfig};
use egui::{
    Align, Align2, Button, Color32, Context, Grid, Label, Layout, Panel, PopupCloseBehavior,
    ProgressBar, Rect, RichText, ScrollArea, Ui, Window,
};
use std::collections::VecDeque;
use viewmodel::failure_message_catalog::resolve_failure_message;
use viewmodel::message_catalog::{UiLocale, UiMessage};

/// アプリの版
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// 操作の一覧の分類（見出しの文言のキーと、行の操作と説明。操作は、`help.` で始まるものは文言のキー、ほかはキーの名前）
const HELP_SECTIONS: &[(&str, &[(&str, &str)])] = &[
    (
        "help.header.camera",
        &[
            ("help.input.ctrl_left_drag", "help.camera.rotate"),
            ("help.input.ctrl_middle_drag", "help.camera.pan"),
            ("help.input.ctrl_right_drag", "help.camera.zoom"),
            ("r", "help.camera.reset"),
            ("t", "help.camera.standard"),
            ("f", "help.camera.front"),
            ("e", "help.camera.escape"),
        ],
    ),
    (
        "help.header.cutting",
        &[
            ("Shift+M", "help.cutting.conditions"),
            ("F2", "help.cutting.rename"),
            ("Shift+L", "help.cutting.import"),
            ("k / j", "help.cutting.step"),
            (". / ,", "help.cutting.endpoint"),
            ("Space", "help.cutting.play"),
            ("Shift+J", "help.cutting.stop"),
            ("+ / -", "help.cutting.speed"),
            ("help.input.progress_drag", "help.cutting.scrub"),
        ],
    ),
    (
        "help.header.display",
        &[
            ("w", "help.display.wireframe"),
            ("Shift+W", "help.display.edges"),
            ("v", "help.display.toolpath"),
            ("Shift+V", "help.display.tool"),
        ],
    ),
    (
        "help.header.app",
        &[
            ("Ctrl+N", "help.app.new"),
            ("Ctrl+O", "help.app.open"),
            ("Ctrl+S", "help.app.save"),
            ("Ctrl+Shift+S", "help.app.save_as"),
            ("help.input.drop", "help.app.drop"),
            ("Shift+S", "help.app.settings"),
            ("F1 / h", "help.app.help"),
            ("Esc", "help.app.quit"),
        ],
    ),
];

/// 知らせの重さ
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum NoticeLevel {
    Info,
    Warning,
    Error,
}

/// 画面の下の知らせの行に出す知らせ
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Notice {
    /// 起動したときの案内
    Startup,
    /// 形状を読み込んだ（ファイルの名前）
    ShapeImported { file: String },
    /// 形状を読み込めない（ファイルの名前と理由）
    ShapeImportFailed { file: String, reason: UiMessage },
    /// 形状の読み込みを取り消した（ファイルの名前）
    ShapeImportCancelled { file: String },
    /// STEP ファイルを読み込んだ（ファイルの名前・加えた形状の数・モデルの許容誤差をファイルに合わせたときのその値・
    /// 注意として知らせる数。理由はログに出す）
    StepImported {
        file: String,
        shapes: usize,
        matched_tolerance: Option<f64>,
        issues: StepImportIssues,
    },
    /// 切削シミュレーションを取り込む前に、再生の操作をした
    NotImported,
    /// ツールパスに区間がないため、工具を区間の端点へ移せない
    NoToolSegments,
    /// 線（CL・工具など）が多すぎて GPU のメモリが足りないため、表示できない
    LinesNotDrawn,
    /// 形状（製品形状・素材の面など）が大きすぎて GPU のメモリが足りないため、表示できない
    ShapesNotDrawn,
    /// 切削アニメーションの表示中ではないため、設定を反映できない
    ApplyWithoutAnimation,
    /// デバッグ表示の間は、切削アニメーションのコマを動かさない
    DebugViewShown,
    /// 取り込んだ結果の工具と今の計算条件の工具が違い、ツールパスの線は逆オフセット形状に乗らない
    InverseOffsetToolDiffers,
    /// アプリの設定を読めないため、既定の設定で起動した（理由）
    SettingsLoadFailed { reason: UiMessage },
    /// 設定のファイルを使えない（利用者ごとのフォルダが分からない・読めなかった）ため、設定を保存しない
    SettingsNotSaved,
    /// アプリの設定を保存できない（理由）
    SettingsSaveFailed { reason: UiMessage },
    /// 投入・実行・取り込みの結果（工程リストの結果の行と同じ文言）
    Operation(OperationStatus),
    /// 空の空間モデルにした
    ModelCreated,
    /// モデルファイルを開いた（ファイルの名前）
    ModelOpened { file: String },
    /// モデルファイルを開けない（ファイルの名前と理由）
    ModelOpenFailed { file: String, reason: UiMessage },
    /// モデルファイルを開くのを取り消した（ファイルの名前）
    ModelOpenCancelled { file: String },
    /// ジョブマネージャーが動いていないため、計算の状態が分からない（計算開始すると起動する）
    JobManagerNotRunning,
    /// ジョブマネージャーが見つからないため、計算の投入と状態の確認ができない
    JobManagerNotFound,
    /// 計算待ち・計算中のジョブがあるのに、ジョブマネージャーが停止中のため計算されていない
    JobManagerStopped,
    /// 動いていなかったジョブマネージャーにつながり、計算の状態を読めた
    JobManagerAvailable,
    /// モデルファイルに保存した（ファイルの名前）
    ModelSaved { file: String },
    /// モデルファイルに保存できない（ファイルの名前と理由）
    ModelSaveFailed { file: String, reason: UiMessage },
    /// ツールライブラリに書けない・作れない（ファイルの名前と理由）
    ToolLibraryFailed { file: String, reason: UiMessage },
    /// 手順の工程の工具を、ライブラリの値にそろえた（工具の値が変わった工程の数）
    ToolsAligned { count: usize },
}

/// STEP の読み込みで、注意として知らせること（種類ごと。知らせには、0 でない・あるものだけを出す）
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct StepImportIssues {
    /// 読めずに外した要素（面・シェル・立体）の数
    pub(crate) skipped_elements: usize,
    /// 配置を読めず、配置なしで置いた部品の数
    pub(crate) unplaced_parts: usize,
    /// 扱えない配置（拡大・鏡映）のため、読まなかった部品の数
    pub(crate) skipped_parts: usize,
    /// モデルの許容誤差より大きい、ファイルの許容誤差（ファイルの値とモデルの値。mm）
    pub(crate) coarse_tolerance: Option<(f64, f64)>,
}

impl StepImportIssues {
    /// 知らせることが 1 つもないか
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// 0 でない・あるものだけを並べた文
    fn text(&self, locale: UiLocale) -> String {
        let kinds = [
            ("notice.step_issue.skipped_elements", self.skipped_elements),
            ("notice.step_issue.unplaced_parts", self.unplaced_parts),
            ("notice.step_issue.skipped_parts", self.skipped_parts),
        ];
        let mut items: Vec<String> = kinds
            .into_iter()
            .filter(|(_, count)| *count > 0)
            .map(|(key, count)| resolve_help_text(locale, key, &[("count", count.to_string())]))
            .collect();
        if let Some((file, model)) = self.coarse_tolerance {
            items.push(resolve_help_text(
                locale,
                "notice.step_issue.coarse_tolerance",
                &[("file", file.to_string()), ("model", model.to_string())],
            ));
        }
        items.join(&resolve_help_text(
            locale,
            "notice.step_issue.separator",
            &[],
        ))
    }
}

impl Notice {
    pub(crate) fn level(&self) -> NoticeLevel {
        match self {
            Self::Startup
            | Self::ShapeImported { .. }
            | Self::ShapeImportCancelled { .. }
            | Self::ModelCreated
            | Self::ModelOpened { .. }
            | Self::ModelOpenCancelled { .. }
            | Self::ModelSaved { .. }
            | Self::JobManagerNotRunning
            | Self::ToolsAligned { .. }
            | Self::JobManagerAvailable => NoticeLevel::Info,
            Self::StepImported { issues, .. } => {
                if issues.is_empty() {
                    NoticeLevel::Info
                } else {
                    NoticeLevel::Warning
                }
            }
            Self::ShapeImportFailed { .. }
            | Self::ModelOpenFailed { .. }
            | Self::ModelSaveFailed { .. }
            | Self::ToolLibraryFailed { .. }
            | Self::JobManagerNotFound => NoticeLevel::Error,
            Self::NotImported
            | Self::NoToolSegments
            | Self::LinesNotDrawn
            | Self::ShapesNotDrawn
            | Self::ApplyWithoutAnimation
            | Self::DebugViewShown
            | Self::InverseOffsetToolDiffers
            | Self::SettingsLoadFailed { .. }
            | Self::SettingsNotSaved
            | Self::SettingsSaveFailed { .. }
            | Self::JobManagerStopped => NoticeLevel::Warning,
            Self::Operation(status) => match status {
                OperationStatus::SubmitFailed(_)
                | OperationStatus::SequenceSubmitFailed { .. }
                | OperationStatus::ImportFailed(_)
                | OperationStatus::JobManagerFailed(_)
                | OperationStatus::SequenceStatusUnreadable(_)
                | OperationStatus::StopFailed(_) => NoticeLevel::Error,
                OperationStatus::NothingToImport
                | OperationStatus::NoToolpathToImport
                | OperationStatus::AlreadyCalculated
                | OperationStatus::AlreadyImported
                | OperationStatus::RecalculationWaiting
                | OperationStatus::StopNotYetAccepted
                | OperationStatus::NothingToStop => NoticeLevel::Warning,
                OperationStatus::Submitted { .. }
                | OperationStatus::Resumed
                | OperationStatus::Redone { .. }
                | OperationStatus::Stopped
                | OperationStatus::EarlierConditionsCanceled
                | OperationStatus::SequenceSubmitted { .. }
                | OperationStatus::Imported { .. }
                | OperationStatus::ToolpathImported { .. } => NoticeLevel::Info,
            },
        }
    }

    pub(crate) fn text(&self, locale: UiLocale) -> String {
        match self {
            Self::Startup => resolve_help_text(locale, "notice.startup", &[]),
            Self::ShapeImported { file } => {
                resolve_help_text(locale, "notice.shape_imported", &[("file", file.clone())])
            }
            Self::StepImported {
                file,
                shapes,
                matched_tolerance,
                issues,
            } => {
                let mut args = vec![("file", file.clone()), ("shapes", shapes.to_string())];
                let key = if issues.is_empty() {
                    "notice.step_imported"
                } else {
                    args.push(("issues", issues.text(locale)));
                    "notice.step_imported_with_issues"
                };
                let imported = resolve_help_text(locale, key, &args);
                match matched_tolerance {
                    Some(value) => resolve_help_text(
                        locale,
                        "notice.step_tolerance_matched",
                        // ファイルの名前を置き換え直さないよう、読み込みの文は最後に埋める
                        &[("value", value.to_string()), ("imported", imported)],
                    ),
                    None => imported,
                }
            }
            Self::ShapeImportFailed { file, reason } => resolve_help_text(
                locale,
                "notice.shape_import_failed",
                &[
                    ("file", file.clone()),
                    ("reason", resolve_failure_message(locale, reason)),
                ],
            ),
            Self::ShapeImportCancelled { file } => resolve_help_text(
                locale,
                "notice.shape_import_cancelled",
                &[("file", file.clone())],
            ),
            Self::NotImported => resolve_help_text(locale, "notice.not_imported", &[]),
            Self::NoToolSegments => resolve_help_text(locale, "notice.no_tool_segments", &[]),
            Self::LinesNotDrawn => resolve_help_text(locale, "notice.lines_not_drawn", &[]),
            Self::ShapesNotDrawn => resolve_help_text(locale, "notice.shapes_not_drawn", &[]),
            Self::ApplyWithoutAnimation => {
                resolve_help_text(locale, "notice.apply_without_animation", &[])
            }
            Self::DebugViewShown => resolve_help_text(locale, "notice.debug_view_shown", &[]),
            Self::InverseOffsetToolDiffers => {
                resolve_help_text(locale, "notice.inverse_offset_tool_differs", &[])
            }
            Self::SettingsLoadFailed { reason } => resolve_help_text(
                locale,
                "notice.settings_load_failed",
                &[("reason", resolve_failure_message(locale, reason))],
            ),
            Self::SettingsNotSaved => resolve_help_text(locale, "notice.settings_not_saved", &[]),
            Self::SettingsSaveFailed { reason } => resolve_help_text(
                locale,
                "notice.settings_save_failed",
                &[("reason", resolve_failure_message(locale, reason))],
            ),
            Self::Operation(status) => operation_status_text(locale, status),
            Self::ModelCreated => resolve_help_text(locale, "notice.model_created", &[]),
            Self::JobManagerNotRunning => {
                resolve_help_text(locale, "notice.job_manager_not_running", &[])
            }
            Self::JobManagerNotFound => {
                resolve_help_text(locale, "notice.job_manager_not_found", &[])
            }
            Self::JobManagerStopped => resolve_help_text(locale, "notice.job_manager_stopped", &[]),
            Self::JobManagerAvailable => {
                resolve_help_text(locale, "notice.job_manager_available", &[])
            }
            Self::ModelOpened { file } => {
                resolve_help_text(locale, "notice.model_opened", &[("file", file.clone())])
            }
            Self::ModelSaved { file } => {
                resolve_help_text(locale, "notice.model_saved", &[("file", file.clone())])
            }
            Self::ModelOpenCancelled { file } => resolve_help_text(
                locale,
                "notice.model_open_cancelled",
                &[("file", file.clone())],
            ),
            Self::ModelOpenFailed { file, reason } => resolve_help_text(
                locale,
                "notice.model_open_failed",
                &[
                    ("file", file.clone()),
                    ("reason", resolve_failure_message(locale, reason)),
                ],
            ),
            Self::ModelSaveFailed { file, reason } => resolve_help_text(
                locale,
                "notice.model_save_failed",
                &[
                    ("file", file.clone()),
                    ("reason", resolve_failure_message(locale, reason)),
                ],
            ),
            Self::ToolsAligned { count } => resolve_help_text(
                locale,
                "notice.tools_aligned",
                &[("count", count.to_string())],
            ),
            Self::ToolLibraryFailed { file, reason } => resolve_help_text(
                locale,
                "notice.tool_library_failed",
                &[
                    ("file", file.clone()),
                    ("reason", resolve_failure_message(locale, reason)),
                ],
            ),
        }
    }
}

/// 画面の下の行に出す、時間のかかる処理の進み具合
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ProgressLine {
    /// 処理の名前
    pub(crate) text: String,
    /// 全体のうち済んだ割合（0 から 1。まだ分からなければ `None`）
    pub(crate) fraction: Option<f32>,
    /// 取り消しを頼んであり、止まるのを待っているか
    pub(crate) cancelling: bool,
    /// 取り消せるか（取り消せない処理には、取り消しのボタンを出さない）
    pub(crate) cancellable: bool,
}

/// 進み具合の棒の幅
const PROGRESS_BAR_WIDTH: f32 = 120.0;

/// 画面の下の行（最後のメッセージを 1 行で出し、📋 から最近のメッセージと選んだ工程の状態の一覧を開く。時間のかかる
/// 処理の最中は、その進み具合と取り消しのボタンも出す）
#[derive(Debug, Clone)]
pub struct NoticeBarUiState<'a> {
    pub locale: UiLocale,
    pub(crate) notice: &'a Notice,
    /// 最近のメッセージ（新しい順）
    pub(crate) history: &'a VecDeque<Notice>,
    /// まだ一覧を開いていない、注意・失敗のメッセージのうち最も重いもの（`None` はない）
    pub(crate) unread: Option<NoticeLevel>,
    /// 一覧に出す、選んだ工程の状態の行（重さと文言。加工手順を開いていなければ空）
    pub(crate) details: Vec<(NoticeLevel, String)>,
    /// 一覧を開いた（まだ開いていないメッセージの印を消す）
    pub(crate) log_opened: bool,
    /// 右に出す、次にできることの案内（選んだ工程の状態に応じて。`None` は出さない）
    pub(crate) navigation: Option<String>,
    /// 時間のかかる処理の進み具合（処理の最中でなければ `None`）
    pub(crate) progress: Option<ProgressLine>,
    /// 取り消しのボタンを押した
    pub(crate) cancel_requested: bool,
}

/// 重さ `level` の文字の色（普段の文字は `None`）
fn level_color(ui: &Ui, level: NoticeLevel) -> Option<Color32> {
    match level {
        NoticeLevel::Info => None,
        NoticeLevel::Warning => Some(ui.visuals().warn_fg_color),
        NoticeLevel::Error => Some(ui.visuals().error_fg_color),
    }
}

/// 重さ `level` の色を付けた文字 `text`
fn level_text(ui: &Ui, level: NoticeLevel, text: String) -> RichText {
    match level_color(ui, level) {
        Some(color) => RichText::new(text).color(color),
        None => RichText::new(text),
    }
}

impl NoticeBarUiState<'_> {
    /// 画面の下の行に、一覧を開く 📋 と、最後のメッセージを 1 行で出す（長い文は切り詰める。全文は一覧で見る）
    pub fn show(&mut self, ui: &mut Ui) {
        Panel::bottom("notice_bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                // まだ開いていない注意・失敗があれば、その重さの色にする（記号のフォントは単色のため、色を付けられる）
                let icon = match self.unread {
                    Some(level) => level_text(ui, level, "📋".to_string()),
                    None => RichText::new("📋"),
                }
                .family(egui::FontFamily::Name(SYMBOL_FONT_FAMILY.into()));
                // 一覧の中の文字を選ぶ・スクロールするときに閉じないよう、外を押したときだけ閉じる
                let config =
                    MenuConfig::new().close_behavior(PopupCloseBehavior::CloseOnClickOutside);
                let (response, log) = MenuButton::new(icon)
                    .config(config)
                    .ui(ui, |ui| self.show_log(ui));
                if log.is_some() {
                    self.log_opened = true;
                }
                response.on_hover_text(resolve_help_text(self.locale, "notice.log.hint", &[]));
                self.show_progress(ui);
                let text = level_text(ui, self.notice.level(), self.notice.text(self.locale));
                // 案内を右に寄せて先に置き、メッセージは残りの幅で切り詰める
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some(navigation) = &self.navigation {
                        ui.label(navigation);
                        ui.separator();
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(Label::new(text).truncate());
                    });
                });
            });
        });
    }

    /// 時間のかかる処理の最中は、進み具合（割合が分からなければ、動いている印）・処理の名前・取り消しのボタン（取り
    /// 消せる処理だけ）を出す（取り消しを頼んだ後は、止まるまで、ボタンを押せなくして取り消し中と出す）
    fn show_progress(&mut self, ui: &mut Ui) {
        let Some(progress) = &self.progress else {
            return;
        };
        match progress.fraction {
            Some(fraction) => {
                ui.add(
                    ProgressBar::new(fraction)
                        .desired_width(PROGRESS_BAR_WIDTH)
                        .show_percentage(),
                );
            }
            None => {
                ui.spinner();
            }
        }
        ui.label(&progress.text);
        if !progress.cancellable {
            ui.separator();
            return;
        }
        let key = if progress.cancelling {
            "progress.cancelling"
        } else {
            "progress.cancel"
        };
        let cancel = Button::new(resolve_help_text(self.locale, key, &[]));
        if ui.add_enabled(!progress.cancelling, cancel).clicked() {
            self.cancel_requested = true;
        }
        ui.separator();
    }

    /// 一覧（選んだ工程の状態と、最近のメッセージ。メッセージの文は写せるように選べる）
    fn show_log(&self, ui: &mut Ui) {
        ui.set_max_width(LOG_WIDTH);
        ScrollArea::vertical()
            .max_height(LOG_MAX_HEIGHT)
            .show(ui, |ui| {
                if !self.details.is_empty() {
                    ui.strong(resolve_help_text(self.locale, "notice.log.state", &[]));
                    for (level, text) in &self.details {
                        ui.label(level_text(ui, *level, text.clone()));
                    }
                    ui.separator();
                }
                ui.strong(resolve_help_text(self.locale, "notice.log.history", &[]));
                for notice in self.history {
                    let text = level_text(ui, notice.level(), notice.text(self.locale));
                    ui.add(Label::new(text).wrap().selectable(true));
                }
            });
    }
}

/// 最近のメッセージの一覧 `history`（新しい順）に、メッセージ `notice` を足す（上限 `limit` を超えた古いものは
/// 捨てる）。同じメッセージが続くときは足さない（キーを押し続けたときに、一覧が同じメッセージで埋まらないように）
pub(crate) fn push_notice_history(history: &mut VecDeque<Notice>, notice: &Notice, limit: usize) {
    if history.front() == Some(notice) {
        return;
    }
    history.push_front(notice.clone());
    history.truncate(limit);
}

/// まだ一覧を開いていないメッセージのうち最も重いもの `unread` に、重さ `level` のメッセージを加えた結果（注意・
/// 失敗だけを数える）
pub(crate) fn next_unread(unread: Option<NoticeLevel>, level: NoticeLevel) -> Option<NoticeLevel> {
    if level > NoticeLevel::Info {
        unread.max(Some(level))
    } else {
        unread
    }
}

/// メッセージの一覧の幅・最も高い高さ（論理座標）
const LOG_WIDTH: f32 = 520.0;
const LOG_MAX_HEIGHT: f32 = 360.0;

/// ヘルプのウィンドウ（操作の一覧・バージョンの情報）の開閉と中身
#[derive(Debug, Clone)]
pub struct HelpUiState {
    pub locale: UiLocale,
    pub controls_open: bool,
    pub about_open: bool,
    /// ログのファイルの場所（ファイルに書いていないときは `None`）
    pub log_path: Option<&'static str>,
}

impl HelpUiState {
    fn text(&self, key: &str) -> String {
        resolve_help_text(self.locale, key, &[])
    }

    /// ウィンドウを、範囲 `area`（メニューバーと知らせの行の間）に置く
    pub fn show(&mut self, ctx: &Context, area: Rect) {
        self.show_controls(ctx, area);
        self.show_about(ctx, area);
    }

    fn show_controls(&mut self, ctx: &Context, area: Rect) {
        if !self.controls_open {
            return;
        }
        let mut open = self.controls_open;
        let sections: Vec<(String, Vec<(String, String)>)> = HELP_SECTIONS
            .iter()
            .map(|(header, rows)| {
                (
                    self.text(header),
                    rows.iter()
                        .map(|(input, description)| {
                            let input = if input.starts_with("help.") {
                                self.text(input)
                            } else {
                                (*input).to_string()
                            };
                            (input, self.text(description))
                        })
                        .collect(),
                )
            })
            .collect();
        let note = self.text("help.note.text_input");
        Window::new(self.text("help.window.title"))
            .anchor(Align2::RIGHT_TOP, [-16.0, 16.0])
            .constrain_to(area)
            .default_width(420.0)
            // 一覧が画面の高さに収まらないときは、ウィンドウの中をスクロールする
            .default_height((area.height() - 32.0).max(120.0))
            .vscroll(true)
            .resizable(true)
            .open(&mut open)
            .show(ctx, |ui| {
                for (header, rows) in &sections {
                    ui.strong(header);
                    Grid::new(header.as_str())
                        .num_columns(2)
                        .striped(true)
                        .show(ui, |ui| {
                            for (input, description) in rows {
                                ui.monospace(input);
                                ui.label(description);
                                ui.end_row();
                            }
                        });
                    ui.add_space(8.0);
                }
                ui.separator();
                ui.colored_label(Color32::GRAY, note);
            });
        self.controls_open = open;
    }

    fn show_about(&mut self, ctx: &Context, area: Rect) {
        if !self.about_open {
            return;
        }
        let mut open = self.about_open;
        let version = resolve_help_text(
            self.locale,
            "about.version",
            &[("version", APP_VERSION.to_string())],
        );
        let log_file = match self.log_path {
            Some(path) => {
                resolve_help_text(self.locale, "about.log_file", &[("path", path.to_string())])
            }
            None => self.text("about.no_log_file"),
        };
        let manual = self.text("about.manual");
        // マニュアル（GitHub Pages）は、画面の言語のものを開く
        let manual_url = self.text("about.manual.url");
        Window::new(self.text("about.window.title"))
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .constrain_to(area)
            .resizable(false)
            .collapsible(false)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.heading(version);
                // ログのファイルの場所は、写せるように選べる（ほかの文字は選べない）
                ui.add(Label::new(log_file).selectable(true));
                ui.hyperlink_to(manual, &manual_url);
            });
        self.about_open = open;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_notice_log_has_texts_and_errors_are_heavier_than_warnings() {
        for locale in [UiLocale::Ja, UiLocale::En] {
            for key in [
                "notice.log.hint",
                "notice.log.state",
                "notice.log.history",
                "progress.cancel",
                "progress.cancelling",
            ] {
                assert!(
                    !resolve_help_text(locale, key, &[]).contains("__missing__"),
                    "{key}"
                );
            }
        }
        // 📋 の印は、まだ開いていない注意・失敗のうち最も重いものの色にする（情報は印にしない）
        assert_eq!(next_unread(None, NoticeLevel::Info), None);
        assert_eq!(
            next_unread(None, NoticeLevel::Warning),
            Some(NoticeLevel::Warning)
        );
        assert_eq!(
            next_unread(Some(NoticeLevel::Warning), NoticeLevel::Error),
            Some(NoticeLevel::Error)
        );
        assert_eq!(
            next_unread(Some(NoticeLevel::Error), NoticeLevel::Warning),
            Some(NoticeLevel::Error)
        );
        assert_eq!(
            next_unread(Some(NoticeLevel::Error), NoticeLevel::Info),
            Some(NoticeLevel::Error)
        );
    }

    #[test]
    fn the_history_keeps_the_newest_messages_without_repeating_the_same_one() {
        let mut history = VecDeque::new();
        push_notice_history(&mut history, &Notice::NotImported, 2);
        push_notice_history(&mut history, &Notice::NotImported, 2);
        assert_eq!(history, [Notice::NotImported]);
        push_notice_history(&mut history, &Notice::ModelCreated, 2);
        push_notice_history(&mut history, &Notice::SettingsNotSaved, 2);
        assert_eq!(history, [Notice::SettingsNotSaved, Notice::ModelCreated]);
    }

    #[test]
    fn every_help_row_and_notice_has_a_text() {
        for locale in [UiLocale::Ja, UiLocale::En] {
            for (header, rows) in HELP_SECTIONS {
                assert!(!resolve_help_text(locale, header, &[]).contains("__missing__"));
                for (input, description) in *rows {
                    let text = resolve_help_text(locale, description, &[]);
                    assert!(!text.contains("__missing__"), "{description}");
                    if input.starts_with("help.") {
                        let text = resolve_help_text(locale, input, &[]);
                        assert!(!text.contains("__missing__"), "{input}");
                    }
                }
            }
            let notices = [
                Notice::Startup,
                Notice::ShapeImported {
                    file: "a.stl".to_string(),
                },
                Notice::StepImported {
                    file: "a.step".to_string(),
                    shapes: 2,
                    matched_tolerance: None,
                    issues: StepImportIssues::default(),
                },
                Notice::StepImported {
                    file: "a.step".to_string(),
                    shapes: 2,
                    matched_tolerance: Some(MATCHED_MODEL_TOLERANCE),
                    issues: StepImportIssues::default(),
                },
                Notice::StepImported {
                    file: "a.step".to_string(),
                    shapes: 2,
                    matched_tolerance: None,
                    issues: StepImportIssues {
                        skipped_elements: 1,
                        unplaced_parts: 2,
                        skipped_parts: 3,
                        coarse_tolerance: Some((0.005, 0.001)),
                    },
                },
                Notice::ShapeImportFailed {
                    file: "a.stl".to_string(),
                    reason: UiMessage {
                        key: "failure.shape.stl".to_string(),
                        args: Vec::new(),
                    },
                },
                Notice::ShapeImportCancelled {
                    file: "a.step".to_string(),
                },
                Notice::ModelOpenCancelled {
                    file: "a.rrm".to_string(),
                },
                Notice::NotImported,
                Notice::NoToolSegments,
                Notice::ApplyWithoutAnimation,
                Notice::DebugViewShown,
                Notice::InverseOffsetToolDiffers,
                Notice::SettingsLoadFailed {
                    reason: UiMessage {
                        key: "failure.file.invalid_data".to_string(),
                        args: Vec::new(),
                    },
                },
                Notice::SettingsNotSaved,
                Notice::SettingsSaveFailed {
                    reason: UiMessage {
                        key: "failure.file.permission_denied".to_string(),
                        args: Vec::new(),
                    },
                },
                Notice::Operation(OperationStatus::SubmitFailed(UiMessage {
                    key: "failure.job_manager_not_found".to_string(),
                    args: Vec::new(),
                })),
                Notice::JobManagerNotRunning,
                Notice::JobManagerNotFound,
                Notice::JobManagerStopped,
                Notice::JobManagerAvailable,
                Notice::ToolsAligned { count: 2 },
                Notice::ToolLibraryFailed {
                    file: "mc1.rrtl".to_string(),
                    reason: UiMessage {
                        key: "failure.tool_library.read_only".to_string(),
                        args: Vec::new(),
                    },
                },
            ];
            for notice in notices {
                let text = notice.text(locale);
                assert!(
                    !text.contains("__missing__") && !text.contains('{'),
                    "{notice:?}: {text}"
                );
            }
        }
    }

    #[test]
    fn a_step_import_notice_lists_only_the_kinds_of_issues_that_occurred() {
        let notice = |issues| Notice::StepImported {
            file: "a.step".to_string(),
            shapes: 93,
            matched_tolerance: None,
            issues,
        };
        let elements_only = notice(StepImportIssues {
            skipped_elements: 6,
            ..StepImportIssues::default()
        });
        // 読めなかった要素だけのときは、配置のことを出さない
        let japanese = elements_only.text(UiLocale::Ja);
        assert!(japanese.contains("読めなかった要素 6 個"), "{japanese}");
        assert!(
            !japanese.contains("配置") && !japanese.contains("部品"),
            "{japanese}"
        );
        let english = elements_only.text(UiLocale::En);
        assert!(english.contains("6 elements not loaded"), "{english}");
        assert!(
            !english.contains("placement") && !english.contains("parts"),
            "{english}"
        );
        assert_eq!(elements_only.level(), NoticeLevel::Warning);

        // いくつかの種類が起きたときは、起きた種類を並べる
        let all = notice(StepImportIssues {
            skipped_elements: 6,
            unplaced_parts: 2,
            skipped_parts: 1,
            coarse_tolerance: None,
        })
        .text(UiLocale::Ja);
        assert!(
            all.contains("読めなかった要素 6 個、配置を読めず、配置なしで置いた部品 2 個、拡大・鏡映の配置のため読まなかった部品 1 個"),
            "{all}"
        );

        // ファイルの許容誤差がモデルより大きいときは、両方の値を出して注意にする
        let coarse = notice(StepImportIssues {
            coarse_tolerance: Some((0.005, 0.001)),
            ..StepImportIssues::default()
        });
        assert_eq!(coarse.level(), NoticeLevel::Warning);
        let japanese = coarse.text(UiLocale::Ja);
        assert!(
            japanese.contains("ファイルの許容誤差 0.005 mm がモデルの許容誤差 0.001 mm より大きく"),
            "{japanese}"
        );
        let english = coarse.text(UiLocale::En);
        assert!(
            english.contains(
                "the file tolerance 0.005 mm is larger than the model tolerance 0.001 mm"
            ),
            "{english}"
        );

        // 何も起きなければ、注意にせず、数も出さない
        let clean = notice(StepImportIssues::default());
        assert_eq!(clean.level(), NoticeLevel::Info);
        assert!(!clean.text(UiLocale::Ja).contains("読めなかった"));
    }

    /// 合わせた後のモデルの許容誤差（mm）
    const MATCHED_MODEL_TOLERANCE: f64 = 0.005;

    #[test]
    fn a_step_import_notice_tells_that_the_model_tolerance_was_matched() {
        let notice = Notice::StepImported {
            file: "a.step".to_string(),
            shapes: 1,
            matched_tolerance: Some(MATCHED_MODEL_TOLERANCE),
            issues: StepImportIssues::default(),
        };
        // 合わせたことは注意ではない
        assert_eq!(notice.level(), NoticeLevel::Info);
        let japanese = notice.text(UiLocale::Ja);
        assert!(
            japanese.ends_with(
                "（形状 1 個）。モデルの許容誤差を、ファイルの許容誤差に合わせて 0.005 mm にしました"
            ),
            "{japanese}"
        );
        let english = notice.text(UiLocale::En);
        assert!(
            english.ends_with("(1 shapes). Set the model tolerance to the file tolerance 0.005 mm"),
            "{english}"
        );
    }

    #[test]
    fn the_file_name_in_a_matched_tolerance_notice_is_kept_as_it_is() {
        let notice = Notice::StepImported {
            file: "{value}.step".to_string(),
            shapes: 1,
            matched_tolerance: Some(MATCHED_MODEL_TOLERANCE),
            issues: StepImportIssues::default(),
        };
        let japanese = notice.text(UiLocale::Ja);
        assert!(japanese.contains("{value}.step"), "{japanese}");
    }

    #[test]
    fn failures_are_errors_and_results_are_information() {
        assert_eq!(
            Notice::ShapeImportFailed {
                file: String::new(),
                reason: UiMessage {
                    key: String::new(),
                    args: Vec::new()
                }
            }
            .level(),
            NoticeLevel::Error
        );
        assert_eq!(
            Notice::Operation(OperationStatus::ImportFailed(UiMessage {
                key: String::new(),
                args: Vec::new()
            }))
            .level(),
            NoticeLevel::Error
        );
        assert_eq!(
            Notice::Operation(OperationStatus::NothingToImport).level(),
            NoticeLevel::Warning
        );
        assert_eq!(
            Notice::Operation(OperationStatus::Submitted {
                simulation_only: true
            })
            .level(),
            NoticeLevel::Info
        );
        assert_eq!(Notice::NotImported.level(), NoticeLevel::Warning);
        assert_eq!(Notice::JobManagerStopped.level(), NoticeLevel::Warning);
    }
}
