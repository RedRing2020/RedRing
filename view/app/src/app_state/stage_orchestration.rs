//! AppState のステージ更新オーケストレーションを扱うモジュール。

use super::AppState;
use crate::help_ui::NoticeBarUiState;
use crate::product_tree_ui::ProductTreeUiState;
use crate::settings_panel_renderer::UiFrameStates;
use stage::MeshStage;

impl AppState {
    pub(super) fn rebuild_stage_from_entities(&mut self) {
        if !self.entity_manager.is_dirty() {
            return;
        }

        let vertices = self.entity_manager.line_list_vertices();
        if vertices.is_empty() {
            self.entity_manager.clear_dirty();
            return;
        }

        let mut mesh_stage = Box::new(MeshStage::new(
            &self.graphic.device,
            self.graphic.config.format,
        ));
        let lines = mesh_stage.set_line_data(&self.graphic.device, &vertices);
        self.report_not_drawn(lines, crate::help_ui::Notice::LinesNotDrawn);

        // エンティティの線は、デバッグ用の表示として描く（通常の表示は取っておく）
        self.show_debug_stage(mesh_stage, false);
        self.entity_manager.clear_dirty();
    }

    pub fn render(&mut self) {
        if self.debug_snapshot.frame_update_required && !self.debug_view_shown() {
            self.sync_snapshot_visual_frame();
        }
        self.apply_cutting_animation_update();
        self.renderer.update();
        {
            let stage = self.renderer.get_stage_mut();
            stage.update_with_device(&self.graphic.device);
        }

        let mut menu_bar_state = self.prepare_menu_bar_state();
        let mut settings_panel_state = self.prepare_settings_panel_state();
        let mut machining_conditions_state = self.prepare_machining_conditions_state();
        let mut help_state = self.prepare_help_state();
        let mut tool_library_state = self.prepare_tool_library_state();
        self.prepare_product_tree_rows();
        let mut product_tree_state = ProductTreeUiState {
            locale: self.ui_locale,
            open: self.product_tree_open,
            editable: self.product_tree_editable(),
            rows: self.product_tree_rows.as_deref().unwrap_or_default(),
            requested: None,
        };
        let mut notice_bar_state = NoticeBarUiState {
            locale: self.ui_locale,
            notice: &self.notice,
            history: &self.notice_history,
            unread: self.unread_notice,
            details: self.notice_details(),
            log_opened: false,
            navigation: self.navigation_text(),
            progress: self
                .shape_import_progress()
                .or_else(|| self.model_open_progress()),
            cancel_requested: false,
        };
        self.renderer.prepare_ui_windows(
            &self.window,
            &mut UiFrameStates {
                menu: &mut menu_bar_state,
                notice: &mut notice_bar_state,
                panel: &mut settings_panel_state,
                conditions: &mut machining_conditions_state,
                help: &mut help_state,
                tool_library: &mut tool_library_state,
                product_tree: &mut product_tree_state,
            },
        );
        let (product_tree_open, product_tree_request) =
            (product_tree_state.open, product_tree_state.requested);
        let (log_opened, cancel_requested) = (
            notice_bar_state.log_opened,
            notice_bar_state.cancel_requested,
        );
        self.apply_notice_bar_state(log_opened, cancel_requested);
        self.apply_help_state(help_state);
        self.apply_tool_library_state(tool_library_state);
        self.apply_product_tree_state(product_tree_open, product_tree_request);
        self.apply_settings_panel_state(settings_panel_state);
        self.apply_machining_conditions_state(machining_conditions_state);
        self.apply_menu_bar_state(menu_bar_state);

        self.update_camera_uniforms();

        self.renderer.update_selection_rect_overlay(
            &self.graphic.queue,
            self.active_selection_rect,
            self.graphic.config.width,
            self.graphic.config.height,
        );
        self.renderer.update_snapshot_overlay(
            &self.graphic.queue,
            self.snapshot_progress_ratio(),
            &self.snapshot_overlay_style,
            self.graphic.config.width,
            self.graphic.config.height,
        );
        self.graphic.render(&mut self.renderer);
    }

    /// 3D の表示に使う帯の上端と高さ（物理ピクセル。メニューバーの下から、工程リスト・ステータスバーの上まで。帯は
    /// 1 ピクセル以上の高さにする）
    pub(super) fn view_band(&self) -> (f32, f32) {
        let screen_height = (self.graphic.config.height as f32).max(1.0);
        let top = self.renderer.top_inset().clamp(0.0, screen_height - 1.0);
        let bottom = (screen_height - self.renderer.bottom_inset()).clamp(top + 1.0, screen_height);
        (top, bottom - top)
    }

    /// カメラのユニフォームを更新（見る中心を、メニューバーと工程リスト・ステータスバーの間の帯の中心にする。拡大
    /// 縮小率はウィンドウの全体で決め、工程リストの高さを変えても変えない）
    pub fn update_camera_uniforms(&mut self) {
        let view_matrix = self.camera.view_matrix();
        let (band_top, band_height) = self.view_band();
        let screen_height = (self.graphic.config.height as f32).max(1.0);
        let aspect = self.graphic.config.width as f32 / screen_height;
        let projection_matrix = viewmodel_graphics::center_in_band(
            self.camera.projection_matrix(aspect),
            screen_height,
            band_top,
            band_height,
        );

        tracing::debug!(
            "Camera updated: mode={:?}, aspect={:.3}, target=({:.1}, {:.1}, {:.1}), distance={:.1}, bounds={:?}",
            self.camera.projection_mode,
            aspect,
            self.camera.target.x(),
            self.camera.target.y(),
            self.camera.target.z(),
            self.camera.distance,
            self.camera.orthographic_bounds
        );

        let stage = self.renderer.get_stage_mut();
        stage.update_camera(&self.graphic.queue, view_matrix, projection_matrix);
    }
}
