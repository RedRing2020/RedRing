use crate::app_settings::{
    EDGE_DISPLAY_TOLERANCE_RANGE_MM, FACE_DISPLAY_TOLERANCE_RANGE_MM, PartLineDisplay, ShadingOff,
    TOOLPATH_CHORD_TOLERANCE_RANGE_MM, TOOLPATH_MAX_ANGLE_RANGE_DEG, TOOLPATH_MAX_DIVISIONS_LIMIT,
    TOOLPATH_MIN_DIVISIONS_RANGE,
};
use crate::app_state::SnapshotShadedColorSettings;
use crate::settings_panel_messages::{
    resolve_settings_panel_text, resolve_settings_panel_text_with_args,
};
use crate::settings_panel_renderer::window_body_max_height;
use crate::snapshot_overlay_renderer::SnapshotOverlayStyle;
use egui::{
    Align2, CollapsingHeader, Context, DragValue, Rect, RichText, ScrollArea, Slider, Window,
};
use render::mesh_list::LinePattern;
use viewmodel::cam_sim_visualization_converter::ToolWireframeVisualizationSettings;
use viewmodel::message_catalog::UiLocale;
use viewmodel::product_shape_converter::ProductShapeDisplaySettings;
use viewmodel::step_reading::StepToleranceMatching;
use viewmodel::toolpath_converter::{
    DisplayCurveDiscretizationSettings, ToolPathVisualizationSettings,
};
use viewmodel_graphics::CameraControlSensitivity;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsPanelTab {
    #[default]
    Display,
    Graphics,
    Tool,
    File,
    Debug,
}

/// 設定パネルのデバッグタブから表示する、デバッグ用の表示
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DebugSceneAction {
    /// 取っておいた通常の表示（製品形状・切削アニメーション）に戻す
    MainView,
    Line,
    Circle,
    Arc,
    Triangle,
    /// 加工の対象の面と計算条件の工具で、逆オフセット形状の要素を表示する
    InverseOffsetShape,
}

/// デバッグタブのボタンの並び（見出しの文言のキーと、ボタンの文言のキー・表示）
const DEBUG_SCENE_GROUPS: &[(&str, &[(&str, DebugSceneAction)])] = &[
    (
        "settings.debug.header.view",
        &[("settings.debug.main_view", DebugSceneAction::MainView)],
    ),
    (
        "settings.debug.header.shapes",
        &[
            ("settings.debug.line", DebugSceneAction::Line),
            ("settings.debug.circle", DebugSceneAction::Circle),
            ("settings.debug.arc", DebugSceneAction::Arc),
            ("settings.debug.triangle", DebugSceneAction::Triangle),
        ],
    ),
    (
        "settings.debug.header.inverse_offset_shape",
        &[(
            "settings.debug.inverse_offset_shape",
            DebugSceneAction::InverseOffsetShape,
        )],
    ),
];

#[derive(Debug, Clone)]
pub struct SettingsPanelUiState {
    pub open: bool,
    pub active_tab: SettingsPanelTab,
    pub locale: UiLocale,
    pub camera_control_sensitivity: CameraControlSensitivity,
    pub snapshot_overlay_style: SnapshotOverlayStyle,
    pub snapshot_shaded_colors: SnapshotShadedColorSettings,
    pub tool_wireframe_settings: ToolWireframeVisualizationSettings,
    pub toolpath_settings: ToolPathVisualizationSettings,
    /// 形状のないモデルに STEP を読むときの、モデルの許容誤差の決め方
    pub step_tolerance_matching: StepToleranceMatching,
    /// コマ送り（k キー・j キー）で経路に沿って移る距離（mm）
    pub frame_step_distance_mm: f64,
    /// コマ送りの移動量の初期値（取り込んでいなければ `None`）
    pub initial_frame_step_distance_mm: Option<f64>,
    pub current_animation_label: Option<String>,
    pub redraw_animation_requested: bool,
    /// デバッグタブで押されたデバッグ用の表示
    pub debug_scene_requested: Option<DebugSceneAction>,
    /// デバッグ用の表示の間か（「通常の表示に戻す」を押せる）
    pub debug_view_shown: bool,
    /// 効いているグラフィックスの値
    pub(crate) graphics_applied: GraphicsSettings,
    /// グラフィックスのタブの欄の値（「適用」を押すまで効かせない）
    pub(crate) graphics_draft: GraphicsSettings,
    /// グラフィックスのタブの「適用」が押されたか
    pub graphics_apply_requested: bool,
    /// 製品形状の線の表示と、シェーディングの消し方
    pub(crate) part_line_display: PartLineDisplay,
}

/// 製品形状の表示の許容誤差を、つまみで動かすときの 1 画素あたりの量と、入力の小数の桁数（mm）
const DISPLAY_TOLERANCE_DRAG_SPEED_MM: f64 = 0.001;
const DISPLAY_TOLERANCE_DECIMALS: usize = 3;

/// ツールパスの曲線の最大角度を、つまみで動かすときの 1 画素あたりの量（度）と、入力の小数の桁数
const TOOLPATH_MAX_ANGLE_DRAG_SPEED_DEG: f64 = 0.1;
const TOOLPATH_MAX_ANGLE_DECIMALS: usize = 1;

/// グラフィックスのタブの値（製品形状の面と稜線の表示の許容誤差（mm）と、ツールパスの曲線の細かさ）
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct GraphicsSettings {
    pub(crate) face_chord_tolerance: f64,
    pub(crate) edge_chord_tolerance: f64,
    pub(crate) curve: DisplayCurveDiscretizationSettings,
}

/// グラフィックスの全体の段階（製品形状の面と稜線の表示の許容誤差と、ツールパスの曲線の細かさの組）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GraphicsPreset {
    Performance,
    Standard,
    Quality,
}

impl GraphicsPreset {
    const ALL: [Self; 3] = [Self::Performance, Self::Standard, Self::Quality];

    fn label_key(self) -> &'static str {
        match self {
            Self::Performance => "settings.graphics_preset.performance",
            Self::Standard => "settings.graphics_preset.standard",
            Self::Quality => "settings.graphics_preset.quality",
        }
    }

    /// 面と稜線の表示の許容誤差（mm）
    fn tolerances(self) -> (f64, f64) {
        match self {
            Self::Performance => (0.1, 0.02),
            Self::Standard => {
                let default = ProductShapeDisplaySettings::default();
                (default.chord_tolerance, default.edge_chord_tolerance)
            }
            Self::Quality => (0.01, 0.005),
        }
    }

    fn curve_discretization(self) -> DisplayCurveDiscretizationSettings {
        match self {
            Self::Performance => DisplayCurveDiscretizationSettings::performance_preset(),
            Self::Standard => DisplayCurveDiscretizationSettings::balanced_preset(),
            Self::Quality => DisplayCurveDiscretizationSettings::fine_preset(),
        }
    }

    /// この段階の値
    fn settings(self) -> GraphicsSettings {
        let (face_chord_tolerance, edge_chord_tolerance) = self.tolerances();
        GraphicsSettings {
            face_chord_tolerance,
            edge_chord_tolerance,
            curve: self.curve_discretization(),
        }
    }

    /// 値 `settings` がすべて合う段階（どれにも合わなければ、カスタムとして `None`）
    fn matching(settings: &GraphicsSettings) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|preset| preset.settings() == *settings)
    }
}

fn set_curve_discretization_max_angle_deg(
    curve: &mut DisplayCurveDiscretizationSettings,
    max_angle_deg: f64,
) {
    curve.max_angle_step_rad = max_angle_deg.to_radians();
}

fn set_curve_discretization_min_divisions(
    curve: &mut DisplayCurveDiscretizationSettings,
    min_divisions: usize,
) {
    curve.min_divisions = min_divisions;
    curve.max_divisions = curve.max_divisions.max(min_divisions);
}

impl SettingsPanelUiState {
    fn text(&self, key: &str) -> String {
        resolve_settings_panel_text(self.locale, key)
    }

    fn text_with_args(&self, key: &str, args: &[(&str, String)]) -> String {
        resolve_settings_panel_text_with_args(self.locale, key, args)
    }

    /// ウィンドウを、範囲 `area`（メニューバーの下）の右上に置く
    pub fn show(&mut self, ctx: &Context, area: Rect) {
        if !self.open {
            return;
        }

        let mut open = self.open;

        Window::new(self.text("settings.window.title"))
            .anchor(Align2::RIGHT_TOP, [-16.0, 16.0])
            .constrain_to(area)
            .default_width(360.0)
            .resizable(true)
            .open(&mut open)
            .show(ctx, |ui| {
                // すべての分類を開いても下まで見られるよう、中身は範囲 `area` に収まる高さでスクロールする
                ScrollArea::vertical()
                    .max_height(window_body_max_height(ui, area))
                    .show(ui, |ui| {
                        let display_tab_label = self.text("settings.tab.display");
                        let graphics_tab_label = self.text("settings.tab.graphics");
                        let tool_tab_label = self.text("settings.tab.tool");
                        let file_tab_label = self.text("settings.tab.file");
                        let debug_tab_label = self.text("settings.tab.debug");

                        ui.label(self.text("settings.intro"));
                        ui.separator();

                        ui.horizontal(|ui| {
                            ui.selectable_value(
                                &mut self.active_tab,
                                SettingsPanelTab::Display,
                                display_tab_label,
                            );
                            ui.selectable_value(
                                &mut self.active_tab,
                                SettingsPanelTab::Graphics,
                                graphics_tab_label,
                            );
                            ui.selectable_value(
                                &mut self.active_tab,
                                SettingsPanelTab::Tool,
                                tool_tab_label,
                            );
                            ui.selectable_value(
                                &mut self.active_tab,
                                SettingsPanelTab::File,
                                file_tab_label,
                            );
                            ui.selectable_value(
                                &mut self.active_tab,
                                SettingsPanelTab::Debug,
                                debug_tab_label,
                            );
                        });
                        ui.separator();

                        match self.active_tab {
                            SettingsPanelTab::Display => self.show_display_tab(ui),
                            SettingsPanelTab::Graphics => self.show_graphics_tab(ui),
                            SettingsPanelTab::Tool => self.show_tool_tab(ui),
                            SettingsPanelTab::File => self.show_file_tab(ui),
                            SettingsPanelTab::Debug => self.show_debug_tab(ui),
                        }

                        ui.separator();
                        match &self.current_animation_label {
                            Some(label) => {
                                ui.label(self.text_with_args(
                                    "settings.current_animation",
                                    &[("label", label.clone())],
                                ));
                                if ui.button(self.text("settings.apply")).clicked() {
                                    self.redraw_animation_requested = true;
                                }
                            }
                            None => {
                                ui.label(self.text("settings.no_active_animation"));
                            }
                        }
                    });
            });

        self.open = open;
    }

    fn show_display_tab(&mut self, ui: &mut egui::Ui) {
        let frame_step_label = self.text("settings.frame_step.distance");
        CollapsingHeader::new(self.text("settings.header.frame_step"))
            .default_open(true)
            .show(ui, |ui| {
                ui.label(self.text("settings.frame_step.reset_on_import"));
                ui.horizontal(|ui| {
                    ui.add(
                        DragValue::new(&mut self.frame_step_distance_mm)
                            .range(0.0..=f64::MAX)
                            .speed(1.0)
                            .suffix(" mm"),
                    );
                    ui.label(frame_step_label);
                });
                if let Some(initial) = self.initial_frame_step_distance_mm {
                    let reset_label = self.text_with_args(
                        "settings.frame_step.reset",
                        &[("distance", format!("{initial:.3}"))],
                    );
                    if ui.button(reset_label).clicked() {
                        self.frame_step_distance_mm = initial;
                    }
                }
            });

        CollapsingHeader::new(self.text("settings.header.product_shape_display"))
            .default_open(true)
            .show(ui, |ui| self.show_part_line_display(ui));

        CollapsingHeader::new(self.text("settings.header.view_controls"))
            .default_open(true)
            .show(ui, |ui| {
                ui.label(self.text_with_args(
                    "settings.view.controls_summary",
                    &[
                        (
                            "rotate",
                            format!("{:.3}", self.camera_control_sensitivity.rotate),
                        ),
                        (
                            "arcball",
                            format!("{:.3}", self.camera_control_sensitivity.arcball),
                        ),
                        ("pan", format!("{:.3}", self.camera_control_sensitivity.pan)),
                    ],
                ));
                ui.label(self.text_with_args(
                    "settings.view.zoom_summary",
                    &[
                        (
                            "zoom_drag",
                            format!("{:.3}", self.camera_control_sensitivity.zoom_drag),
                        ),
                        (
                            "zoom_wheel",
                            format!("{:.3}", self.camera_control_sensitivity.zoom_wheel),
                        ),
                        (
                            "pixel_to_line",
                            format!("{:.3}", self.camera_control_sensitivity.wheel_pixel_to_line),
                        ),
                    ],
                ));
            });

        CollapsingHeader::new(self.text("settings.header.snapshot_overlay"))
            .default_open(false)
            .show(ui, |ui| {
                ui.label(self.text_with_args(
                    "settings.snapshot_overlay.block_count",
                    &[("count", self.snapshot_overlay_style.block_count.to_string())],
                ));
                ui.label(self.text_with_args(
                    "settings.snapshot_overlay.track",
                    &[
                        (
                            "r",
                            format!("{:.2}", self.snapshot_overlay_style.track_color[0]),
                        ),
                        (
                            "g",
                            format!("{:.2}", self.snapshot_overlay_style.track_color[1]),
                        ),
                        (
                            "b",
                            format!("{:.2}", self.snapshot_overlay_style.track_color[2]),
                        ),
                        (
                            "a",
                            format!("{:.2}", self.snapshot_overlay_style.track_color[3]),
                        ),
                    ],
                ));
                ui.label(self.text_with_args(
                    "settings.snapshot_overlay.done",
                    &[
                        (
                            "r",
                            format!("{:.2}", self.snapshot_overlay_style.done_color[0]),
                        ),
                        (
                            "g",
                            format!("{:.2}", self.snapshot_overlay_style.done_color[1]),
                        ),
                        (
                            "b",
                            format!("{:.2}", self.snapshot_overlay_style.done_color[2]),
                        ),
                        (
                            "a",
                            format!("{:.2}", self.snapshot_overlay_style.done_color[3]),
                        ),
                    ],
                ));
            });

        let work_label = self.text("settings.snapshot_shading.work");
        let tool_label = self.text("settings.snapshot_shading.tool");
        let deviations_label = self.text("settings.snapshot_shading.deviations");
        let gouge_label = self.text("settings.snapshot_shading.gouge");
        let within_label = self.text("settings.snapshot_shading.within");
        let uncut_label = self.text("settings.snapshot_shading.uncut");
        CollapsingHeader::new(self.text("settings.header.snapshot_shading"))
            .default_open(false)
            .show(ui, |ui| {
                ui.label(self.text("settings.snapshot_shading.apply"));
                ui.horizontal(|ui| {
                    ui.color_edit_button_rgba_unmultiplied(
                        &mut self.snapshot_shaded_colors.work_solid_color,
                    );
                    ui.label(work_label);
                });
                ui.horizontal(|ui| {
                    ui.color_edit_button_rgb(&mut self.snapshot_shaded_colors.tool_wire_color);
                    ui.label(tool_label);
                });
                let deviations = &mut self.snapshot_shaded_colors.deviations;
                ui.checkbox(&mut deviations.shown, deviations_label);
                for (color, label) in [
                    (&mut deviations.gouge_color, gouge_label),
                    (&mut deviations.within_color, within_label),
                    (&mut deviations.uncut_color, uncut_label),
                ] {
                    ui.horizontal(|ui| {
                        ui.color_edit_button_rgba_unmultiplied(color);
                        ui.label(label);
                    });
                }
            });
    }

    /// 製品形状の稜線と面上線の表示、面上線の線の種類、シェーディングの消し方
    fn show_part_line_display(&mut self, ui: &mut egui::Ui) {
        let edges_label = self.text("settings.part_lines.edges");
        let face_lines_label = self.text("settings.part_lines.face_lines");
        ui.checkbox(&mut self.part_line_display.edges, edges_label);
        ui.checkbox(&mut self.part_line_display.face_lines, face_lines_label);
        ui.label(self.text("settings.part_lines.pattern"));
        let patterns = [
            (LinePattern::Solid, "settings.part_lines.pattern.solid"),
            (LinePattern::Dashed, "settings.part_lines.pattern.dashed"),
            (LinePattern::DashDot, "settings.part_lines.pattern.dash_dot"),
        ];
        ui.horizontal(|ui| {
            for (pattern, key) in patterns {
                let label = self.text(key);
                ui.radio_value(
                    &mut self.part_line_display.face_line_pattern,
                    pattern,
                    label,
                );
            }
        });
        ui.separator();
        ui.label(self.text("settings.shading_off.intro"));
        for (shading_off, key) in [
            (ShadingOff::Hide, "settings.shading_off.hide"),
            (ShadingOff::Release, "settings.shading_off.release"),
        ] {
            let label = self.text(key);
            ui.radio_value(&mut self.part_line_display.shading_off, shading_off, label);
        }
    }

    fn show_file_tab(&mut self, ui: &mut egui::Ui) {
        let choices = [
            (
                StepToleranceMatching::Match,
                self.text("settings.step_tolerance.match"),
            ),
            (
                StepToleranceMatching::Ask,
                self.text("settings.step_tolerance.ask"),
            ),
        ];
        CollapsingHeader::new(self.text("settings.header.step_import"))
            .default_open(true)
            .show(ui, |ui| {
                ui.label(self.text("settings.step_tolerance.intro"));
                for (matching, label) in choices {
                    ui.radio_value(&mut self.step_tolerance_matching, matching, label);
                }
            });
    }

    fn show_tool_tab(&mut self, ui: &mut egui::Ui) {
        let flat_circle_label = self.text("settings.tool.flat_circle_divisions");
        let ball_circle_label = self.text("settings.tool.ball_circle_divisions");
        let ball_latitudes_label = self.text("settings.tool.ball_latitudes");
        let ball_meridians_label = self.text("settings.tool.ball_meridians");

        CollapsingHeader::new(self.text("settings.header.tool_wireframe"))
            .default_open(true)
            .show(ui, |ui| {
                ui.label(RichText::new(self.text("settings.tool.manual_apply")).strong());

                let mut flat_circle = self.tool_wireframe_settings.flat_circle_divisions as u32;
                if ui
                    .add(Slider::new(&mut flat_circle, 8..=96).text(flat_circle_label))
                    .changed()
                {
                    self.tool_wireframe_settings.flat_circle_divisions = flat_circle as usize;
                }

                let mut ball_circle = self.tool_wireframe_settings.ball_circle_divisions as u32;
                if ui
                    .add(Slider::new(&mut ball_circle, 8..=128).text(ball_circle_label))
                    .changed()
                {
                    self.tool_wireframe_settings.ball_circle_divisions = ball_circle as usize;
                }

                let mut ball_latitudes =
                    self.tool_wireframe_settings.ball_hemisphere_divisions as u32;
                if ui
                    .add(Slider::new(&mut ball_latitudes, 2..=24).text(ball_latitudes_label))
                    .changed()
                {
                    self.tool_wireframe_settings.ball_hemisphere_divisions =
                        ball_latitudes as usize;
                }

                let mut ball_meridians = self.tool_wireframe_settings.ball_meridian_count as u32;
                if ui
                    .add(Slider::new(&mut ball_meridians, 4..=32).text(ball_meridians_label))
                    .changed()
                {
                    self.tool_wireframe_settings.ball_meridian_count = ball_meridians as usize;
                }
            });
    }

    /// グラフィックスのタブ（段階を選ぶ・欄を変えると欄の値だけを変え、「適用」で効かせる）
    fn show_graphics_tab(&mut self, ui: &mut egui::Ui) {
        ui.label(self.text("settings.graphics.intro"));
        CollapsingHeader::new(self.text("settings.header.graphics_preset"))
            .default_open(true)
            .show(ui, |ui| {
                ui.label(self.text("settings.graphics_preset.intro"));
                let current = GraphicsPreset::matching(&self.graphics_draft);
                ui.horizontal(|ui| {
                    for preset in GraphicsPreset::ALL {
                        let label = self.text(preset.label_key());
                        if ui
                            .selectable_label(current == Some(preset), label)
                            .clicked()
                        {
                            self.graphics_draft = preset.settings();
                        }
                    }
                    // カスタムは、値を個別に変えたときの表示で、選べない
                    let custom = self.text("settings.graphics_preset.custom");
                    ui.add_enabled(false, egui::Button::selectable(current.is_none(), custom));
                });
                self.show_graphics_values(ui);
                self.show_graphics_apply(ui);
            });
    }

    /// グラフィックスの欄（面と稜線の表示の許容誤差と、ツールパスの曲線の細かさ）
    fn show_graphics_values(&mut self, ui: &mut egui::Ui) {
        let face_label = self.text("settings.product_shape_display.face");
        let edge_label = self.text("settings.product_shape_display.edge");
        let chord_label = self.text("settings.toolpath.chord_tolerance");
        let max_angle_label = self.text("settings.toolpath.max_angle");
        let divisions_label = self.text("settings.toolpath.divisions");
        let draft = &mut self.graphics_draft;
        egui::Grid::new("graphics_values")
            .num_columns(2)
            .show(ui, |ui| {
                for (label, value, range) in [
                    (
                        face_label,
                        &mut draft.face_chord_tolerance,
                        FACE_DISPLAY_TOLERANCE_RANGE_MM,
                    ),
                    (
                        edge_label,
                        &mut draft.edge_chord_tolerance,
                        EDGE_DISPLAY_TOLERANCE_RANGE_MM,
                    ),
                    (
                        chord_label,
                        &mut draft.curve.chord_tolerance_mm,
                        TOOLPATH_CHORD_TOLERANCE_RANGE_MM,
                    ),
                ] {
                    ui.label(label);
                    ui.add(
                        DragValue::new(value)
                            .range(range)
                            .speed(DISPLAY_TOLERANCE_DRAG_SPEED_MM)
                            .max_decimals(DISPLAY_TOLERANCE_DECIMALS)
                            .suffix(" mm"),
                    );
                    ui.end_row();
                }

                // 角は、変えたときだけ度から換算し直す（段階の値を、換算の丸めで変えない）
                ui.label(max_angle_label);
                let mut max_angle_deg = draft.curve.max_angle_step_rad.to_degrees();
                if ui
                    .add(
                        DragValue::new(&mut max_angle_deg)
                            .range(TOOLPATH_MAX_ANGLE_RANGE_DEG)
                            .speed(TOOLPATH_MAX_ANGLE_DRAG_SPEED_DEG)
                            .max_decimals(TOOLPATH_MAX_ANGLE_DECIMALS)
                            .suffix("°"),
                    )
                    .changed()
                {
                    set_curve_discretization_max_angle_deg(&mut draft.curve, max_angle_deg);
                }
                ui.end_row();

                ui.label(divisions_label);
                ui.horizontal(|ui| {
                    let mut min_divisions = draft.curve.min_divisions;
                    if ui
                        .add(DragValue::new(&mut min_divisions).range(TOOLPATH_MIN_DIVISIONS_RANGE))
                        .changed()
                    {
                        set_curve_discretization_min_divisions(&mut draft.curve, min_divisions);
                    }
                    ui.label("〜");
                    let min_max = draft.curve.min_divisions;
                    ui.add(
                        DragValue::new(&mut draft.curve.max_divisions)
                            .range(min_max..=TOOLPATH_MAX_DIVISIONS_LIMIT),
                    );
                });
                ui.end_row();
            });
    }

    /// 「適用」と「元に戻す」（欄の値が効いている値と違うときだけ押せる）
    fn show_graphics_apply(&mut self, ui: &mut egui::Ui) {
        let changed = self.graphics_draft != self.graphics_applied;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    changed,
                    egui::Button::new(self.text("settings.graphics.apply")),
                )
                .clicked()
            {
                self.graphics_apply_requested = true;
            }
            if ui
                .add_enabled(
                    changed,
                    egui::Button::new(self.text("settings.graphics.revert")),
                )
                .clicked()
            {
                self.graphics_draft = self.graphics_applied;
            }
            if changed {
                ui.label(self.text("settings.graphics.unapplied"));
            }
        });
    }

    fn show_debug_tab(&mut self, ui: &mut egui::Ui) {
        ui.label(self.text("settings.debug.intro"));
        for &(header, buttons) in DEBUG_SCENE_GROUPS {
            CollapsingHeader::new(self.text(header))
                .default_open(true)
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for &(label, action) in buttons {
                            let enabled =
                                action != DebugSceneAction::MainView || self.debug_view_shown;
                            if ui
                                .add_enabled(enabled, egui::Button::new(self.text(label)))
                                .clicked()
                            {
                                self.debug_scene_requested = Some(action);
                            }
                        }
                    });
                });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        GraphicsPreset, GraphicsSettings, set_curve_discretization_max_angle_deg,
        set_curve_discretization_min_divisions,
    };
    use viewmodel::product_shape_converter::ProductShapeDisplaySettings;
    use viewmodel::toolpath_converter::DisplayCurveDiscretizationSettings;

    /// 角の度からの換算を比べる許容誤差（ラジアン）
    const ANGLE_TOLERANCE_RAD: f64 = 1e-12;

    #[test]
    fn the_default_settings_are_the_standard_graphics_preset() {
        let display = ProductShapeDisplaySettings::default();
        let settings = GraphicsSettings {
            face_chord_tolerance: display.chord_tolerance,
            edge_chord_tolerance: display.edge_chord_tolerance,
            curve: DisplayCurveDiscretizationSettings::default(),
        };

        assert_eq!(
            GraphicsPreset::matching(&settings),
            Some(GraphicsPreset::Standard)
        );
    }

    #[test]
    fn a_chosen_graphics_preset_is_matched_until_a_value_is_changed() {
        for preset in GraphicsPreset::ALL {
            let mut settings = preset.settings();
            assert_eq!(GraphicsPreset::matching(&settings), Some(preset));
            // 1 つの値を個別に変えると、どの段階にも合わない（カスタム）
            settings.curve.max_divisions += 1;
            assert_eq!(GraphicsPreset::matching(&settings), None);
        }
    }

    #[test]
    fn finer_graphics_presets_have_smaller_tolerances() {
        let settings = GraphicsPreset::ALL.map(GraphicsPreset::settings);
        for pair in settings.windows(2) {
            assert!(pair[1].face_chord_tolerance < pair[0].face_chord_tolerance);
            assert!(pair[1].edge_chord_tolerance < pair[0].edge_chord_tolerance);
            assert!(pair[1].curve.chord_tolerance_mm < pair[0].curve.chord_tolerance_mm);
        }
    }

    #[test]
    fn set_curve_discretization_max_angle_deg_converts_to_radians() {
        let mut curve = DisplayCurveDiscretizationSettings::default();

        set_curve_discretization_max_angle_deg(&mut curve, 45.0);

        assert!(
            (curve.max_angle_step_rad - std::f64::consts::FRAC_PI_4).abs() < ANGLE_TOLERANCE_RAD
        );
    }

    #[test]
    fn set_curve_discretization_min_divisions_clamps_max_divisions() {
        let mut curve = DisplayCurveDiscretizationSettings {
            max_divisions: 12,
            ..DisplayCurveDiscretizationSettings::default()
        };

        set_curve_discretization_min_divisions(&mut curve, 24);

        assert_eq!(curve.min_divisions, 24);
        assert_eq!(curve.max_divisions, 24);
    }
}
