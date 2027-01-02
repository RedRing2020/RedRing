use crate::app_renderer::{AppRenderer, AppRendererFactory};
use crate::app_settings::AppSettings;
use crate::entity_manager::EntityManager;
use crate::graphic::{Graphic, init_graphic};
use crate::help_ui::Notice;
use crate::machining_conditions_ui::{JobStatusLine, OperationNameEdit, OperationSettingsPage};
use crate::mouse_input::MouseInput;
use crate::selection_rect::SelectionRect;
use crate::settings_panel_ui::SettingsPanelTab;
use crate::snapshot_overlay_renderer::SnapshotOverlayStyle;
use analysis::{LengthUnit, Tolerance};
use debug_snapshot_state::DebugSnapshotState;
use std::path::PathBuf;
use std::sync::Arc;
use viewmodel::cam_sim_visualization_converter::ToolWireframeVisualizationSettings;
use viewmodel::cutting_animation::CuttingAnimation;
use viewmodel::cutting_simulation_session::{
    ConditionIssue, CuttingSimulationSession, ImportedConditions, OperationFailure,
};
use viewmodel::document_command::DocumentCommandScheduler;
use viewmodel::message_catalog::UiLocale;
use viewmodel::space_model_document::MachiningOperationId;
use viewmodel::space_model_document::SpaceModelDocument;
use viewmodel::tool_library_session::ToolLibrarySession;
use viewmodel::toolpath_converter::ToolPathVisualizationSettings;
use viewmodel_graphics::{Camera, CameraControlSensitivity};
use winit::window::Window;

// AppState の画面ライフサイクル処理（主にリサイズ）
mod app_lifecycle;
// AppState の切削シミュレーションの投入・実行・取り込みと切削アニメーションの描画
mod cutting_simulation;
// AppState の加工手順の画面（工程リストと条件の編集のダイアログ。計算条件の入力と投入）
mod machining_conditions;
// AppState のファイルを選ぶ画面
mod file_dialog;
// AppState のメニューバーの項目
mod menu_bar;
// AppState のモデルファイルの操作と、保存していない変更の確かめ
mod model_file;
// AppState のツールライブラリのウィンドウ
mod tool_library;

mod help;
// AppState のデバッグスナップショット状態
mod debug_snapshot_state;

// AppState の通常の表示とデバッグ表示の切り替え
mod main_view;
// AppState のデバッグ表示（形状・逆オフセット形状）
mod debug_scene;
// AppState の表示モード・カメラ制御
mod display_controls;
// AppState の基盤設定（単位系・トレランス）
mod foundation_settings;
// AppState のキーボード入力ハンドリング
mod input_actions;
// AppState のマウス入力ハンドリング
mod mouse_actions;
// AppState の、モデルファイルを開く処理（表示用の三角形を別のスレッドで作る）
mod model_open;
mod shading;
// AppState の、モデルファイルに保存する処理（保存し始めた時点の写しを別のスレッドで書く）
mod model_save;
// AppState の製品形状の取り込みと表示
mod product_shapes;
// AppState の設定アクセサ（種類別: Snapshot/Camera）
mod settings_accessors;
// AppState の設定パネル状態と適用
mod settings_panel;
// AppState の、別のスレッドで行う形状の読み込み
mod shape_import;
// AppState の Snapshot 再生・スクラブ制御
mod snapshot_playback;
// AppState のステージ更新オーケストレーション
mod stage_orchestration;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ViewingOperationSettings {
    pub camera_control_sensitivity: CameraControlSensitivity,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SnapshotShadedColorSettings {
    // Snapshotシェーディング時のワーク色（RGBA）
    pub work_solid_color: [f32; 4],
    // Snapshotシェーディング時の工具ワイヤー色（RGB）
    pub tool_wire_color: [f32; 3],
    /// 最後の時点の素材の面の、製品形状との比較による色分け
    pub deviations: DeviationColorSettings,
}

impl Default for SnapshotShadedColorSettings {
    fn default() -> Self {
        Self {
            work_solid_color: [0.95, 0.55, 0.25, 1.0],
            tool_wire_color: [0.9, 0.95, 1.0],
            deviations: DeviationColorSettings::default(),
        }
    }
}

/// 最後の時点の素材の面の、製品形状との比較（削り込み・トレランスの中・削り残し）による色分け（比べていない所は
/// 素材の色）
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DeviationColorSettings {
    /// 色分けするか
    pub shown: bool,
    /// 削り込みの色（RGBA）
    pub gouge_color: [f32; 4],
    /// トレランスの中の色（RGBA）
    pub within_color: [f32; 4],
    /// 削り残しの色（RGBA）
    pub uncut_color: [f32; 4],
}

impl Default for DeviationColorSettings {
    fn default() -> Self {
        Self {
            shown: true,
            gouge_color: [0.9, 0.15, 0.15, 1.0],
            within_color: [0.2, 0.75, 0.3, 1.0],
            uncut_color: [0.25, 0.45, 0.95, 1.0],
        }
    }
}

pub struct AppState {
    pub window: Arc<Window>,
    pub graphic: Graphic,
    pub renderer: AppRenderer,
    pub camera: Camera,
    pub mouse_input: MouseInput,
    pub entity_manager: EntityManager,
    pub active_selection_rect: Option<SelectionRect>,
    pub last_selection_rect: Option<SelectionRect>,

    /// アプリケーション単位系（CAD標準: ミリメートル）
    ///
    /// 全ての幾何データはこの単位で解釈されます。
    /// デフォルト: ミリメートル（浮動小数点誤差を最小化）
    pub unit_system: LengthUnit,

    /// 表示トレランス（CAD標準: 0.01mm）
    ///
    /// 曲線のテッセレーション（分割）や近似計算で使用される許容誤差。
    /// この値により、曲線から生成される線分の精度が決まります。
    pub display_tolerance: Tolerance,

    /// ビュー操作設定（setting画面向けの保持値）
    pub viewing_operation_settings: ViewingOperationSettings,

    /// Snapshot進捗バー表示設定
    pub snapshot_overlay_style: SnapshotOverlayStyle,

    /// Snapshotシェーディング時の色設定
    pub snapshot_shaded_color_settings: SnapshotShadedColorSettings,

    /// Toolワイヤーフレーム可視化設定
    tool_wireframe_visualization_settings: ToolWireframeVisualizationSettings,

    /// ToolPath表示設定
    toolpath_visualization_settings: ToolPathVisualizationSettings,

    /// 空間モデルの文書（製品形状・加工手順・開いたファイル・保存していない変更）
    document: SpaceModelDocument,

    /// 切削シミュレーションの投入・実行・取り込み
    cutting_simulation: CuttingSimulationSession,

    /// 取り込んだ切削シミュレーションの切削アニメーション
    cutting_animation: Option<CuttingAnimation>,

    /// 切削アニメーションを描いている色（取り込みと「設定を反映」で、設定の色にする）
    cutting_animation_colors: SnapshotShadedColorSettings,

    /// 工程の設定のダイアログの、工具長を指定するときの入力値（mm）
    /// 工程の設定の工具の欄で選んでいるライブラリ（一覧の番号）と、ツールセットの名前の絞り込み
    operation_tool_library: usize,
    operation_tool_filter: String,

    /// 加工手順を開いているか（開いている間だけ、CAM の操作・表示を出す。閉じたら CAM の表示を放す）
    machining_sequence_open: bool,
    /// 工程リストを出しているか（加工手順を開いている間だけ出せる）
    operation_list_shown: bool,
    /// 開いている条件の編集のダイアログと、編集している条件（加工手順を開いている間だけ開ける）
    condition_draft: Option<machining_conditions::ConditionDraft>,
    /// 編集している条件と、その条件の問題（条件が変わったら確かめ直す）
    draft_issues: Option<machining_conditions::DraftIssues>,
    /// 工程の表の名前の欄で編集している名前（確定するまで工程に入れない。選んだ工程が替わったら捨てる）
    operation_name_edit: Option<OperationNameEdit>,
    /// 名前の欄で編集を始めた回数（編集ごとに入力欄を分ける）
    operation_name_edit_sessions: u64,
    /// 名前の欄で編集している名前を、次の画面の描画で受け取ってから確定する（ファイルの操作の前。まだ受け取っていない
    /// 打った文字も入れるため）
    operation_name_confirm_requested: bool,
    /// 工程の設定のダイアログで出している頁（次に開いたときも同じ頁を出す）
    operation_settings_page: OperationSettingsPage,
    /// 工程の設定を適用すると同時に投入する
    submit_on_apply: bool,

    /// 次に投入する計算条件の問題（`None` は、条件・製品形状が変わって確かめ直す必要がある）
    condition_issues: Option<Vec<ConditionIssue>>,
    /// 加工手順の工程のうち、計算の条件に誤りがある工程と、その問題（確かめていなければ `None`）
    operation_condition_errors: Option<
        std::collections::HashMap<
            viewmodel::space_model_document::MachiningOperationId,
            Vec<ConditionIssue>,
        >,
    >,

    /// 取り込んだ切削シミュレーションの計算に使った条件
    imported_conditions: Option<ImportedConditions>,

    /// 加工工程の今の改訂の計算の状態と、読んだ時刻（ジョブの保存先は一定の間隔で読む）
    cutting_simulation_job_status: JobStatusLine,
    /// 選んだ工程の今の改訂の計算が失敗した理由（失敗していない・理由を受け取れなかったときは `None`）
    cutting_simulation_job_failure: Option<OperationFailure>,
    job_status_read_at: Option<std::time::Instant>,
    /// ジョブマネージャーが動いていない・見つからないことを、最後に画面の下の行に出した状態（`None` は、出していない・
    /// 動いている）
    job_manager_unavailable: Option<JobStatusLine>,
    /// 最後に読めた状態に、計算待ち・計算中の工程があったか
    jobs_pending: bool,
    /// 加工手順のすべての加工工程の、今の改訂の計算の状態（加工の順）
    operation_job_statuses: Vec<(MachiningOperationId, JobStatusLine)>,
    /// 取り込んだ切削シミュレーションの加工工程（取り込んだ条件は、その工程を選んでいるときだけ出す）
    imported_operation: Option<MachiningOperationId>,
    /// 描いている CL の線の工程と、そのときの CL の状態・加工手順を開いていたか（条件を変えて状態が変わったら
    /// 線の色を描き直し、加工手順を開いた・閉じたら線を出す・消す）
    drawn_toolpath_state: Option<(
        MachiningOperationId,
        viewmodel::space_model_document::ImportedToolpathState,
        bool,
    )>,

    /// 要求されたモデルファイルの操作（イベントの処理が終わった後に、コマンドとして行う）
    file_actions: Vec<model_file::FileAction>,
    /// 実行中のコマンドと、実行中のコマンドが許さないため待たせたモデルファイルの操作
    commands: DocumentCommandScheduler<model_file::FileAction>,
    /// 待たせたモデルファイルの操作（同じ操作を重ねて待たせないために覚える）
    waiting_file_actions: Vec<model_file::FileAction>,
    /// 別のスレッドで行っている形状の読み込み
    shape_import: Option<shape_import::RunningShapeImport>,
    /// 開いた後、表示用の三角形を別のスレッドで作っているモデルファイル
    model_open: Option<model_open::RunningModelOpen>,
    /// 別のスレッドで保存しているモデルファイル
    model_save: Option<model_save::RunningModelSave>,
    /// 開いているファイルを選ぶ画面（閉じたら、選んだ結果を受け取る）
    file_dialog: Option<file_dialog::PendingFileDialog>,
    /// アプリを終えてよいことが決まった（保存していない変更を確かめた後）
    exit_confirmed: bool,
    /// 今のウィンドウのタイトル（文書のタイトルを出しているときだけ。出し直すときは空にする）
    window_title: String,

    /// 切削アニメーションのツールパスの線を描くか
    toolpath_lines_visible: bool,

    /// 切削アニメーションの工具の線を描くか
    tool_lines_visible: bool,
    /// 製品形状の稜線の線を描くか
    /// シェーディングを出す前に、表示用の三角形を作っている処理
    shading_preparation: Option<shading::RunningShadingPreparation>,
    /// 設定パネルのグラフィックスのタブで変えて、まだ適用していない値（なければ `None`）
    graphics_draft: Option<crate::settings_panel_ui::GraphicsSettings>,
    /// 面の表示の許容誤差を変えて適用し、三角形を作り直している間の、適用する前のグラフィックスの値（作り直しを
    /// 取り消したら、この値に戻す）
    graphics_before_apply: Option<crate::settings_panel_ui::GraphicsSettings>,
    /// 今の製品形状の表示の稜線の線を作った、稜線の表示の許容誤差
    drawn_edge_chord_tolerance: f64,

    /// 取り込んだ切削シミュレーションのジョブの番号
    cutting_animation_job_id: Option<u64>,

    /// 設定パネル表示状態
    settings_panel_open: bool,

    /// 設定パネルの選択中タブ
    settings_panel_active_tab: SettingsPanelTab,

    /// 画面の文言の言語（「表示」→「言語」で選び、アプリの設定に保存する）
    ui_locale: UiLocale,
    /// アプリの設定（表示の言語）と、その保存のファイル（利用者ごとのフォルダが分からないとき・読めなかったときは
    /// `None`。読めなかったファイルは上書きしない）
    app_settings: AppSettings,
    app_settings_path: Option<PathBuf>,

    /// 使うツールライブラリの一覧（アプリの設定に保存する）
    tool_library: ToolLibrarySession,
    /// ツールライブラリのウィンドウの状態
    tool_library_window: crate::tool_library_ui::ToolLibraryWindow,
    /// 要求されたツールライブラリの操作（描画の後に行う）
    tool_library_action: Option<crate::tool_library_ui::ToolLibraryAction>,

    /// 製品構造のウィンドウを開いているか
    product_tree_open: bool,
    /// 製品構造の木の行（ウィンドウを開いている間に作り、製品形状を描き直す・表示を切り替えるときに捨てる）
    product_tree_rows: Option<Vec<viewmodel::space_model_document::ProductTreeRow>>,

    /// ヘルプの「操作の一覧」のウィンドウを開いているか
    help_controls_open: bool,
    /// ヘルプの「バージョンの情報」のウィンドウを開いているか
    help_about_open: bool,
    /// 画面の下の知らせの行に出している、最後の知らせ
    notice: Notice,
    /// 最近のメッセージ（新しい順。数に上限がある）と、まだ一覧を開いていない注意・失敗のうち最も重いもの
    notice_history: std::collections::VecDeque<Notice>,
    unread_notice: Option<crate::help_ui::NoticeLevel>,

    /// デバッグ用: シミュレーションスナップショット状態
    debug_snapshot: DebugSnapshotState,
    /// デバッグ表示の間、取っておく通常の表示（ステージとカメラ。通常の表示の間は `None`）
    main_view: Option<main_view::MainView>,
    /// 通常の表示で最後に合わせた形状の全体（カメラのリセットで合わせ直す。まだ合わせていなければ `None`）
    camera_fit: Option<debug_scene::camera_fit::CameraFit>,
    snapshot_scrub_active: bool,

    cursor_position: Option<(f32, f32)>,
    last_cursor_position: Option<(f32, f32)>,
    arcball_drag_start: Option<(f32, f32)>,
    arcball_virtual_cursor: Option<(f32, f32)>,
    selection_rect_drag_origin: Option<(f32, f32)>,
}

impl AppState {
    fn apply_viewing_operation_settings(&mut self) {
        self.camera
            .set_control_sensitivity(self.viewing_operation_settings.camera_control_sensitivity);
    }

    pub fn new(window: Arc<Window>) -> Self {
        // 描画の準備で異常になっても選んだ言語で知らせられるよう、設定を先に読む
        let (app_settings, app_settings_path, settings_notice) = load_app_settings();
        let ui_locale = app_settings.locale();
        crate::fatal_error_dialog::set_fatal_error_locale(ui_locale);
        let graphic = init_graphic(window.clone());
        let renderer = AppRendererFactory::create_empty(
            &window,
            &graphic.device,
            &graphic.config,
            graphic.ui_format,
        );
        let viewing_operation_settings = ViewingOperationSettings::default();

        let first_notice = settings_notice.unwrap_or(Notice::Startup);
        let tool_library =
            tool_library::open_tool_libraries(app_settings.tool_libraries().to_vec());
        let mut app_state = Self {
            window,
            graphic,
            renderer,
            camera: Camera::new(),
            mouse_input: MouseInput::new(),
            entity_manager: EntityManager::new(),
            active_selection_rect: None,
            last_selection_rect: None,
            // CAD標準設定
            unit_system: LengthUnit::Millimeter,
            display_tolerance: Tolerance::default(), // 0.01mm
            viewing_operation_settings,
            snapshot_overlay_style: SnapshotOverlayStyle::default(),
            snapshot_shaded_color_settings: SnapshotShadedColorSettings::default(),
            tool_wireframe_visualization_settings: ToolWireframeVisualizationSettings::default(),
            toolpath_visualization_settings: ToolPathVisualizationSettings {
                curve_discretization: app_settings.toolpath_curve_discretization(),
                ..ToolPathVisualizationSettings::default()
            },
            document: {
                let mut document =
                    machining_conditions::with_default_names(ui_locale, SpaceModelDocument::new);
                document.set_display_settings(app_settings.product_shape_display());
                document
            },
            cutting_simulation: CuttingSimulationSession::default(),
            cutting_animation: None,
            cutting_animation_colors: SnapshotShadedColorSettings::default(),
            operation_tool_library: 0,
            operation_tool_filter: String::new(),
            machining_sequence_open: false,
            operation_list_shown: false,
            condition_draft: None,
            draft_issues: None,
            operation_name_edit: None,
            operation_name_edit_sessions: 0,
            operation_name_confirm_requested: false,
            operation_settings_page: OperationSettingsPage::default(),
            submit_on_apply: false,
            condition_issues: None,
            operation_condition_errors: None,
            imported_conditions: None,
            cutting_simulation_job_status: JobStatusLine::NotSubmitted,
            cutting_simulation_job_failure: None,
            operation_job_statuses: Vec::new(),
            job_manager_unavailable: None,
            jobs_pending: false,
            imported_operation: None,
            drawn_toolpath_state: None,
            job_status_read_at: None,
            file_actions: Vec::new(),
            commands: DocumentCommandScheduler::default(),
            waiting_file_actions: Vec::new(),
            shape_import: None,
            model_open: None,
            model_save: None,
            file_dialog: None,
            exit_confirmed: false,
            window_title: String::new(),
            toolpath_lines_visible: true,
            tool_lines_visible: true,
            shading_preparation: None,
            graphics_draft: None,
            graphics_before_apply: None,
            drawn_edge_chord_tolerance: app_settings.product_shape_display().edge_chord_tolerance,
            cutting_animation_job_id: None,
            settings_panel_open: false,
            settings_panel_active_tab: SettingsPanelTab::default(),
            ui_locale,
            app_settings,
            app_settings_path,
            tool_library,
            tool_library_window: crate::tool_library_ui::ToolLibraryWindow::default(),
            tool_library_action: None,
            product_tree_open: false,
            product_tree_rows: None,
            help_controls_open: false,
            help_about_open: false,
            notice: Notice::Startup,
            notice_history: std::collections::VecDeque::new(),
            unread_notice: None,
            debug_snapshot: DebugSnapshotState::default(),
            main_view: None,
            camera_fit: None,
            snapshot_scrub_active: false,
            cursor_position: None,
            last_cursor_position: None,
            arcball_drag_start: None,
            arcball_virtual_cursor: None,
            selection_rect_drag_origin: None,
        };

        app_state.apply_viewing_operation_settings();
        // 最初のメッセージ（起動の案内・設定を読めなかったこと）も、最近のメッセージの一覧に入れる
        app_state.set_notice(first_notice);
        app_state
    }
}

/// アプリの設定を読む。読めないときは既定の設定にし（そのファイルは上書きしないため、保存の場所を返さない）、
/// 知らせの行に出す知らせを返す
fn load_app_settings() -> (AppSettings, Option<PathBuf>, Option<Notice>) {
    let Some(path) = crate::app_settings::settings_file_path() else {
        tracing::warn!("The per-user folder is unknown, so the app settings are not saved");
        return (AppSettings::default(), None, None);
    };
    match crate::app_settings::load_settings(&path) {
        Ok(settings) => (settings, Some(path), None),
        Err(error) => {
            tracing::warn!(path = %path.display(), kind = ?error.kind(), "Cannot read the app settings; starting with the defaults: {error}");
            let notice = Notice::SettingsLoadFailed {
                reason: viewmodel::failure_message_mapper::file_failure_message(error.kind()),
            };
            (AppSettings::default(), None, Some(notice))
        }
    }
}
