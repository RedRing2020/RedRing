//! AppState のデバッグ表示向けカメラfit処理を扱うモジュール。

use super::super::AppState;
use analysis::linalg::{quaternion::Quaternionf, vector::Vec3f};

#[derive(Clone, Copy)]
pub(in crate::app_state) struct CameraFit {
    pub(in crate::app_state) center_x: f32,
    pub(in crate::app_state) center_y: f32,
    pub(in crate::app_state) center_z: f32,
    pub(in crate::app_state) size_z: f32,
    pub(in crate::app_state) half_extent_xy: f32,
}

impl AppState {
    /// 頂点の位置 `positions` の全体が見えるカメラの合わせ方（頂点がなければ `None`）
    pub(in crate::app_state) fn build_camera_fit<'a>(
        positions: impl IntoIterator<Item = &'a [f32; 3]>,
    ) -> Option<CameraFit> {
        let mut positions = positions.into_iter().peekable();
        positions.peek()?;

        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut min_z = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        let mut max_z = f32::NEG_INFINITY;

        for pos in positions {
            min_x = min_x.min(pos[0]);
            min_y = min_y.min(pos[1]);
            min_z = min_z.min(pos[2]);
            max_x = max_x.max(pos[0]);
            max_y = max_y.max(pos[1]);
            max_z = max_z.max(pos[2]);
        }

        let center_x = (min_x + max_x) * 0.5;
        let center_y = (min_y + max_y) * 0.5;
        let center_z = (min_z + max_z) * 0.5;
        let size_x = (max_x - min_x).max(1.0);
        let size_y = (max_y - min_y).max(1.0);
        let size_z = (max_z - min_z).max(1.0);
        let half_extent_xy = (size_x.max(size_y) * 0.5 * 1.4).max(10.0);

        Some(CameraFit {
            center_x,
            center_y,
            center_z,
            size_z,
            half_extent_xy,
        })
    }

    /// カメラを、形 `fit` の全体が見えるように合わせる。拡大縮小率はウィンドウの全体の高さで決まるため、見える範囲
    /// （メニューバーと工程リスト・ステータスバーの間の帯）の高さの割合だけ表示の範囲を上下に広げ、帯に収める（左右は
    /// 広げない。縦長のウィンドウで、幅が基準になったときに小さく出さないように）。合わせた形は、カメラのリセットで
    /// 合わせ直すために残す
    pub(in crate::app_state) fn apply_camera_fit(&mut self, fit: CameraFit) {
        self.camera_fit = Some(fit);
        tracing::info!(
            center = ?[fit.center_x, fit.center_y, fit.center_z],
            half_extent_xy = fit.half_extent_xy,
            size_z = fit.size_z,
            "Fitted the camera to the shapes"
        );
        let (_, band_height) = self.view_band();
        let screen_height = (self.graphic.config.height as f32).max(1.0);
        let half_width = fit.half_extent_xy;
        let half_height = fit.half_extent_xy * screen_height / band_height;
        self.camera.target = Vec3f::new(fit.center_x, fit.center_y, fit.center_z);
        self.camera.distance = (fit.size_z * 6.0 + fit.half_extent_xy).max(80.0);
        self.camera.zoom = 1.0;
        self.camera.rotation = Quaternionf::identity();
        self.camera
            .set_projection_mode(viewmodel_graphics::camera::ProjectionMode::Orthographic);
        self.camera
            .set_orthographic_bounds(-half_width, half_width, -half_height, half_height);
    }
}
