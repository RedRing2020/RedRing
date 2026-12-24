use super::AppState;
use crate::settings_panel_ui::SettingsPanelUiState;
use viewmodel::product_shape_converter::ProductShapeDisplaySettings;

impl AppState {
    pub fn toggle_settings_panel(&mut self) {
        self.settings_panel_open = !self.settings_panel_open;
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
            product_shape_display: self.product_shape_display,
            product_shape_display_committed: false,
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

        self.product_shape_display = ProductShapeDisplaySettings {
            shading: self.app_settings.product_shape_display().shading,
            ..panel_state.product_shape_display
        };
        if panel_state.product_shape_display_committed {
            if self.app_settings.product_shape_display() != self.product_shape_display {
                self.app_settings
                    .set_product_shape_display(self.product_shape_display);
                self.save_app_settings();
            }
            self.apply_edge_chord_tolerance();
        }

        self.apply_part_line_display(panel_state.part_line_display);

        if panel_state.redraw_animation_requested {
            self.redraw_cutting_animation();
        }
        if let Some(action) = panel_state.debug_scene_requested {
            self.show_debug_scene(action);
        }
    }
}
