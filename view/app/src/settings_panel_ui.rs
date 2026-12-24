use crate::app_settings::{PartLineDisplay, ShadingOff};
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
    /// 製品形状の面と稜線の表示の許容誤差
    pub product_shape_display: ProductShapeDisplaySettings,
    /// 製品形状の表示の許容誤差を変え終えたか（つまみを放した・入力を終えた）
    pub product_shape_display_committed: bool,
    /// 製品形状の線の表示と、シェーディングの消し方
    pub(crate) part_line_display: PartLineDisplay,
}

/// 設定の画面で選べる、製品形状の表示の許容誤差の最小（mm）
const MIN_DISPLAY_TOLERANCE_MM: f64 = 0.001;
/// 設定の画面で選べる、製品形状の表示の許容誤差の最大（mm）
const MAX_DISPLAY_TOLERANCE_MM: f64 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CurveDiscretizationPreset {
    Performance,
    Balanced,
    Fine,
}

fn apply_curve_discretization_preset(
    settings: &mut ToolPathVisualizationSettings,
    preset: CurveDiscretizationPreset,
) {
    settings.curve_discretization = match preset {
        CurveDiscretizationPreset::Performance => {
            DisplayCurveDiscretizationSettings::performance_preset()
        }
        CurveDiscretizationPreset::Balanced => {
            DisplayCurveDiscretizationSettings::balanced_preset()
        }
        CurveDiscretizationPreset::Fine => DisplayCurveDiscretizationSettings::fine_preset(),
    };
}

fn set_curve_discretization_max_angle_deg(
    settings: &mut ToolPathVisualizationSettings,
    max_angle_deg: f64,
) {
    settings.curve_discretization.max_angle_step_rad = max_angle_deg.to_radians();
}

fn set_curve_discretization_min_divisions(
    settings: &mut ToolPathVisualizationSettings,
    min_divisions: usize,
) {
    settings.curve_discretization.min_divisions = min_divisions;
    settings.curve_discretization.max_divisions = settings
        .curve_discretization
        .max_divisions
        .max(min_divisions);
}

fn set_curve_discretization_max_divisions(
    settings: &mut ToolPathVisualizationSettings,
    max_divisions: usize,
) {
    settings.curve_discretization.max_divisions = max_divisions;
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

        let face_label = self.text("settings.product_shape_display.face");
        let edge_label = self.text("settings.product_shape_display.edge");
        CollapsingHeader::new(self.text("settings.header.product_shape_display"))
            .default_open(true)
            .show(ui, |ui| {
                ui.label(self.text("settings.product_shape_display.intro"));
                for (value, label) in [
                    (&mut self.product_shape_display.chord_tolerance, face_label),
                    (
                        &mut self.product_shape_display.edge_chord_tolerance,
                        edge_label,
                    ),
                ] {
                    ui.horizontal(|ui| {
                        let response = ui.add(
                            DragValue::new(value)
                                .range(MIN_DISPLAY_TOLERANCE_MM..=MAX_DISPLAY_TOLERANCE_MM)
                                .speed(MIN_DISPLAY_TOLERANCE_MM)
                                .max_decimals(3)
                                .suffix(" mm"),
                        );
                        if response.drag_stopped() || response.lost_focus() {
                            self.product_shape_display_committed = true;
                        }
                        ui.label(label);
                    });
                }
                self.show_part_line_display(ui);
            });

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
        ui.separator();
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
        let preset_label = self.text("settings.toolpath.preset");
        let preset_performance_label = self.text("settings.toolpath.preset.performance");
        let preset_balanced_label = self.text("settings.toolpath.preset.balanced");
        let preset_fine_label = self.text("settings.toolpath.preset.fine");
        let chord_tolerance_label = self.text("settings.toolpath.chord_tolerance");
        let max_angle_deg_label = self.text("settings.toolpath.max_angle_deg");
        let min_divisions_label = self.text("settings.toolpath.min_divisions");
        let max_divisions_label = self.text("settings.toolpath.max_divisions");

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

        CollapsingHeader::new(self.text("settings.header.toolpath_discretization"))
            .default_open(true)
            .show(ui, |ui| {
                ui.label(RichText::new(self.text("settings.toolpath.display_only")).strong());

                ui.horizontal(|ui| {
                    ui.label(preset_label);
                    if ui.button(preset_performance_label).clicked() {
                        apply_curve_discretization_preset(
                            &mut self.toolpath_settings,
                            CurveDiscretizationPreset::Performance,
                        );
                    }
                    if ui.button(preset_balanced_label).clicked() {
                        apply_curve_discretization_preset(
                            &mut self.toolpath_settings,
                            CurveDiscretizationPreset::Balanced,
                        );
                    }
                    if ui.button(preset_fine_label).clicked() {
                        apply_curve_discretization_preset(
                            &mut self.toolpath_settings,
                            CurveDiscretizationPreset::Fine,
                        );
                    }
                });

                let angle_deg = self
                    .toolpath_settings
                    .curve_discretization
                    .max_angle_step_rad
                    .to_degrees();
                ui.label(
                    self.text_with_args(
                        "settings.toolpath.current_values",
                        &[
                            (
                                "chord_tolerance_mm",
                                format!(
                                    "{:.3}",
                                    self.toolpath_settings
                                        .curve_discretization
                                        .chord_tolerance_mm
                                ),
                            ),
                            ("max_angle_deg", format!("{:.1}", angle_deg)),
                            (
                                "min_divisions",
                                self.toolpath_settings
                                    .curve_discretization
                                    .min_divisions
                                    .to_string(),
                            ),
                            (
                                "max_divisions",
                                self.toolpath_settings
                                    .curve_discretization
                                    .max_divisions
                                    .to_string(),
                            ),
                        ],
                    ),
                );

                ui.add(
                    Slider::new(
                        &mut self
                            .toolpath_settings
                            .curve_discretization
                            .chord_tolerance_mm,
                        0.01..=1.0,
                    )
                    .text(chord_tolerance_label),
                );

                let mut max_angle_deg = self
                    .toolpath_settings
                    .curve_discretization
                    .max_angle_step_rad
                    .to_degrees();
                ui.add(Slider::new(&mut max_angle_deg, 3.0..=90.0).text(max_angle_deg_label));
                set_curve_discretization_max_angle_deg(&mut self.toolpath_settings, max_angle_deg);

                let mut min_divisions =
                    self.toolpath_settings.curve_discretization.min_divisions as u32;
                if ui
                    .add(Slider::new(&mut min_divisions, 4..=64).text(min_divisions_label))
                    .changed()
                {
                    set_curve_discretization_min_divisions(
                        &mut self.toolpath_settings,
                        min_divisions as usize,
                    );
                }

                let min_max = self.toolpath_settings.curve_discretization.min_divisions as u32;
                let mut max_divisions =
                    self.toolpath_settings.curve_discretization.max_divisions as u32;
                if ui
                    .add(Slider::new(&mut max_divisions, min_max..=256).text(max_divisions_label))
                    .changed()
                {
                    set_curve_discretization_max_divisions(
                        &mut self.toolpath_settings,
                        max_divisions as usize,
                    );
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
        CurveDiscretizationPreset, apply_curve_discretization_preset,
        set_curve_discretization_max_angle_deg, set_curve_discretization_max_divisions,
        set_curve_discretization_min_divisions,
    };
    use viewmodel::toolpath_converter::ToolPathVisualizationSettings;

    #[test]
    fn curve_discretization_preset_updates_settings() {
        let mut settings = ToolPathVisualizationSettings::default();

        apply_curve_discretization_preset(&mut settings, CurveDiscretizationPreset::Performance);
        let performance = settings.curve_discretization;

        apply_curve_discretization_preset(&mut settings, CurveDiscretizationPreset::Fine);
        let fine = settings.curve_discretization;

        assert!(performance.chord_tolerance_mm > fine.chord_tolerance_mm);
        assert!(performance.max_divisions < fine.max_divisions);
    }

    #[test]
    fn set_curve_discretization_max_angle_deg_converts_to_radians() {
        let mut settings = ToolPathVisualizationSettings::default();

        set_curve_discretization_max_angle_deg(&mut settings, 45.0);

        assert!(
            (settings.curve_discretization.max_angle_step_rad - std::f64::consts::FRAC_PI_4).abs()
                < 1e-12
        );
    }

    #[test]
    fn set_curve_discretization_min_divisions_clamps_max_divisions() {
        let mut settings = ToolPathVisualizationSettings::default();
        settings.curve_discretization.max_divisions = 12;

        set_curve_discretization_min_divisions(&mut settings, 24);

        assert_eq!(settings.curve_discretization.min_divisions, 24);
        assert_eq!(settings.curve_discretization.max_divisions, 24);
    }

    #[test]
    fn set_curve_discretization_max_divisions_updates_value() {
        let mut settings = ToolPathVisualizationSettings::default();

        set_curve_discretization_max_divisions(&mut settings, 72);

        assert_eq!(settings.curve_discretization.max_divisions, 72);
    }
}
