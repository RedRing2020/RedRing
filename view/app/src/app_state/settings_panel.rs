use super::AppState;
use crate::settings_panel_ui::{GraphicsSettings, SettingsPanelUiState};

impl AppState {
    pub fn toggle_settings_panel(&mut self) {
        self.settings_panel_open = !self.settings_panel_open;
        if !self.settings_panel_open {
            // 適用しないまま閉じたら、グラフィックスの変更を捨てる
            self.graphics_draft = None;
        }
        tracing::info!(
            "Settings panel {} (Shift+S)",
            if self.settings_panel_open {
                "shown"
            } else {
                "hidden"
            }
        );
    }

    pub fn handle_settings_window_event(&mut self, event: &winit::event::WindowEvent) -> bool {
        self.renderer
            .handle_settings_window_event(&self.window, event)
    }

    /// ポインタが egui（メニューバー・ウィンドウ）の上にあるか、egui が使っている
    pub fn ui_wants_pointer(&self) -> bool {
        self.renderer.ui_wants_pointer()
    }

    pub fn handle_settings_mouse_motion(&mut self, delta: (f64, f64)) {
        self.renderer.handle_settings_mouse_motion(delta);
    }

    pub(crate) fn prepare_settings_panel_state(&self) -> SettingsPanelUiState {
        SettingsPanelUiState {
            open: self.settings_panel_open,
            active_tab: self.settings_panel_active_tab,
            locale: self.ui_locale,
            step_tolerance_matching: self.app_settings.step_tolerance_matching(),
            camera_control_sensitivity: self.viewing_operation_settings.camera_control_sensitivity,
            snapshot_overlay_style: self.snapshot_overlay_style,
            snapshot_shaded_colors: self.snapshot_shaded_color_settings,
            tool_wireframe_settings: self.tool_wireframe_visualization_settings,
            toolpath_settings: self.toolpath_visualization_settings.clone(),
            frame_step_distance_mm: self.debug_snapshot.frame_step_distance_mm,
            initial_frame_step_distance_mm: self.initial_frame_step_distance_mm(),
            current_animation_label: self
                .cutting_animation_job_id
                .map(|job_id| job_id.to_string()),
            redraw_animation_requested: false,
            debug_scene_requested: None,
            debug_view_shown: self.debug_view_shown(),
            graphics_applied: self.graphics_settings(),
            graphics_draft: self
                .graphics_draft
                .unwrap_or_else(|| self.graphics_settings()),
            graphics_apply_requested: false,
            part_line_display: self.app_settings.part_line_display(),
        }
    }

    pub(crate) fn apply_settings_panel_state(&mut self, panel_state: SettingsPanelUiState) {
        self.settings_panel_open = panel_state.open;
        self.settings_panel_active_tab = panel_state.active_tab;
        self.set_snapshot_shaded_color_settings(panel_state.snapshot_shaded_colors);
        self.tool_wireframe_visualization_settings = panel_state.tool_wireframe_settings;
        self.toolpath_visualization_settings = panel_state.toolpath_settings;
        self.debug_snapshot.frame_step_distance_mm = panel_state.frame_step_distance_mm;
        if panel_state.step_tolerance_matching != self.app_settings.step_tolerance_matching() {
            self.app_settings
                .set_step_tolerance_matching(panel_state.step_tolerance_matching);
            self.save_app_settings();
        }

        let draft = panel_state.graphics_draft;
        if panel_state.graphics_apply_requested {
            self.graphics_draft = None;
            self.apply_graphics_settings(draft);
        } else {
            // 適用しないまま閉じたら、変更を捨てる
            self.graphics_draft =
                (panel_state.open && draft != panel_state.graphics_applied).then_some(draft);
        }

        self.apply_part_line_display(panel_state.part_line_display);

        if panel_state.redraw_animation_requested {
            self.redraw_cutting_animation();
        }
        if let Some(action) = panel_state.debug_scene_requested {
            self.show_debug_scene(action);
        }
    }

    /// 効いているグラフィックスの値（設定の、面と稜線の表示の許容誤差と、ツールパスの曲線の細かさ）
    fn graphics_settings(&self) -> GraphicsSettings {
        let display = self.app_settings.product_shape_display();
        GraphicsSettings {
            face_chord_tolerance: display.chord_tolerance,
            edge_chord_tolerance: display.edge_chord_tolerance,
            curve: self.app_settings.toolpath_curve_discretization(),
        }
    }

    /// グラフィックスの値 `settings` を設定に残して、表示に効かせる（面の表示の許容誤差を変えて三角形を作り直す
    /// 間と、シェーディングを出している・出す三角形を作っていて作り直しを後に回している間は、適用する前の値を
    /// 取っておき、作り直しを取り消したら戻す）
    fn apply_graphics_settings(&mut self, settings: GraphicsSettings) {
        let before = self.graphics_settings();
        let mut display = self.app_settings.product_shape_display();
        display.chord_tolerance = settings.face_chord_tolerance;
        display.edge_chord_tolerance = settings.edge_chord_tolerance;
        self.app_settings.set_product_shape_display(display);
        self.app_settings
            .set_toolpath_curve_discretization(settings.curve);
        self.save_app_settings();
        self.toolpath_visualization_settings.curve_discretization = settings.curve;
        self.apply_display_tolerances();
        if settings.curve != before.curve {
            self.redraw_cutting_animation();
        }
        // シェーディングを初めて出す三角形を作っている間も、設定のシェーディングは作り終えるまで消えたままのため、
        // 作っていることも見る
        let rebuild_deferred = (self.app_settings.product_shape_display().shading
            || self.shading_preparation.is_some())
            && self.face_chord_tolerance_pending();
        if self.face_chord_tolerance_preparing() || rebuild_deferred {
            // 作り直している間や後に回している間に適用し直したら、最初に適用する前の値に戻す
            self.graphics_before_apply.get_or_insert(before);
        } else {
            self.graphics_before_apply = None;
        }
    }
}
