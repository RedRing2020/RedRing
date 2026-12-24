//! メッシュレンダリングステージ
//!
//! STLファイルから読み込んだ3Dメッシュや幾何形状をレンダリングするステージです。
//! Phase 2拡張: 線分描画モード（RenderMode::Lines）に対応しました。

use logging_foundation::{frame_interval_from_env, should_log_every_n_frames};
use render::{
    gpu_buffer::GpuDataError,
    line::LineResources,
    mesh::MeshResources,
    mesh_list::{
        LinePattern, MeshListItem, MeshListPart, MeshListResources, PlacedMeshListItem,
        PlacedMeshesResult,
    },
    vertex_3d::MeshVertex,
};
use std::sync::atomic::{AtomicU64, Ordering};
use wgpu::{CommandEncoder, Device, TextureFormat, TextureView};

use crate::RenderStage;

/// 重ねて描くメッシュの線と、線を持つ部品の三角形の描き方
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PartLineSettings {
    /// 線を持つ部品の三角形（シェーディング）を描くか
    pub shading_visible: bool,
    /// 稜線の線を描くか
    pub edges_visible: bool,
    /// 面上線を描くか
    pub face_lines_visible: bool,
    /// 面上線の模様
    pub face_line_pattern: LinePattern,
    /// 線の点をカメラの側へ寄せる距離（表示の座標の長さ。面と稜線の表示の許容誤差の和）
    pub depth_offset: f32,
    /// 描く画面の高さ（画素。線の模様の長さを、画面の画素で決める）
    pub viewport_height: u32,
}

static MESH_STAGE_RENDER_LOG_COUNTER: AtomicU64 = AtomicU64::new(0);

fn should_log_render_trace() -> bool {
    let frame = MESH_STAGE_RENDER_LOG_COUNTER.fetch_add(1, Ordering::Relaxed) + 1;
    let interval = frame_interval_from_env("REDRING_LOG_FRAME_INTERVAL", 120);
    should_log_every_n_frames(frame, interval)
}

/// レンダリングモード
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderMode {
    /// ソリッド描画（三角形メッシュ）
    Solid,
    /// ワイヤーフレーム描画（三角形の辺のみ）
    Wireframe,
    /// 線分描画（LineListトポロジー）
    Lines,
}

/// メッシュレンダリングステージ
pub struct MeshStage {
    mesh_resources: MeshResources,
    line_resources: Option<LineResources>,
    overlay_toolpath_line_resources: Option<LineResources>,
    overlay_tool_line_resources: Option<LineResources>,
    /// 重畳するツールパス線分を描くか
    overlay_toolpath_visible: bool,
    /// 重畳する工具線分を描くか
    overlay_tool_visible: bool,
    /// 色の異なる複数のメッシュ（ソリッド表示に重ねて描く）
    mesh_list_resources: Option<MeshListResources>,
    render_mode: RenderMode,
    format: TextureFormat,
}

impl MeshStage {
    /// 新しいメッシュステージを作成
    pub fn new(device: &Device, format: TextureFormat) -> Self {
        let mesh_resources = MeshResources::new(device, format);

        Self {
            mesh_resources,
            line_resources: None,
            overlay_toolpath_line_resources: None,
            overlay_tool_line_resources: None,
            overlay_toolpath_visible: true,
            overlay_tool_visible: true,
            mesh_list_resources: None,
            render_mode: RenderMode::Solid,
            format,
        }
    }

    /// メッシュの基本色を設定（シェーディング時）
    pub fn set_mesh_base_color(&mut self, color: [f32; 4]) {
        self.mesh_resources.set_base_color(color);
    }

    /// メッシュデータを設定（ソリッド/ワイヤーフレーム用）
    ///
    /// # Errors
    ///
    /// GPU のメモリが足りないなどで、メッシュを置けない場合（メッシュは描かない）。
    pub fn set_mesh_data(
        &mut self,
        device: &Device,
        vertices: &[MeshVertex],
        indices: &[u32],
    ) -> Result<(), GpuDataError> {
        tracing::debug!(
            "Set mesh data: {} vertices, {} indices",
            vertices.len(),
            indices.len()
        );
        self.render_mode = RenderMode::Solid;
        self.mesh_resources
            .update_mesh_data(device, vertices, indices)
    }

    /// 線分データを設定（Lines用）
    ///
    /// # Errors
    ///
    /// GPU のメモリが足りず、線分を置けない場合（線分は描かない）。
    pub fn set_line_data(
        &mut self,
        device: &Device,
        vertices: &[MeshVertex],
    ) -> Result<(), GpuDataError> {
        tracing::debug!("Set line data: {} vertices", vertices.len());
        self.render_mode = RenderMode::Lines;
        let format = self.format;
        self.line_resources
            .get_or_insert_with(|| LineResources::new(device, format))
            .update_line_data(device, vertices)
    }

    /// ソリッド表示に重畳するツールパス線分データを設定
    ///
    /// # Errors
    ///
    /// GPU のメモリが足りず、線分を置けない場合（線分は描かない）。
    pub fn set_overlay_toolpath_line_data(
        &mut self,
        device: &Device,
        vertices: &[MeshVertex],
    ) -> Result<(), GpuDataError> {
        let format = self.format;
        self.overlay_toolpath_line_resources
            .get_or_insert_with(|| LineResources::new(device, format))
            .update_line_data(device, vertices)
    }

    /// ソリッド表示に重畳する工具線分データを設定
    ///
    /// # Errors
    ///
    /// GPU のメモリが足りず、線分を置けない場合（線分は描かない）。
    pub fn set_overlay_tool_line_data(
        &mut self,
        device: &Device,
        vertices: &[MeshVertex],
    ) -> Result<(), GpuDataError> {
        let format = self.format;
        self.overlay_tool_line_resources
            .get_or_insert_with(|| LineResources::new(device, format))
            .update_line_data(device, vertices)
    }

    /// 重畳するツールパス線分を描くか（線分データは保つ）
    pub fn set_overlay_toolpath_visible(&mut self, visible: bool) {
        self.overlay_toolpath_visible = visible;
    }

    /// 重畳する工具線分を描くか（線分データは保つ）
    pub fn set_overlay_tool_visible(&mut self, visible: bool) {
        self.overlay_tool_visible = visible;
    }

    /// ソリッド表示に重ねて描く、色の異なる複数のメッシュを設定（キーとメッシュの組。すべて置き換える）
    ///
    /// # Errors
    ///
    /// GPU のメモリが足りないなどで、置けないメッシュがある場合（そのメッシュは描かない）。
    pub fn set_mesh_list(
        &mut self,
        device: &Device,
        items: Vec<(u64, MeshListItem)>,
    ) -> Result<(), GpuDataError> {
        self.mesh_list(device).set_meshes(device, items)
    }

    /// 重ねて描くメッシュに、部品の三角形 `parts`（受け取りながら GPU に 1 つずつ置き、同じ部品のメッシュで共有する）と、キーと、部品を配置の変換で描くメッシュ `meshes` を加える（同じキーのメッシュは差し替える）
    ///
    /// 三角形・配置の変換を置けないメッシュは描かず、置けない線はその線だけを描かず、ほかは置いて、置けたかを返す。
    pub fn add_placed_mesh_list(
        &mut self,
        device: &Device,
        parts: impl IntoIterator<Item = MeshListPart>,
        meshes: Vec<(u64, PlacedMeshListItem)>,
    ) -> PlacedMeshesResult {
        self.mesh_list(device)
            .add_placed_meshes(device, parts, meshes)
    }

    /// 重ねて描くメッシュのうち、キー `key` のメッシュを差し替える（三角形がなければ削除する）
    ///
    /// # Errors
    ///
    /// GPU のメモリが足りないなどで、メッシュを置けない場合（前のメッシュも描かない）。
    pub fn set_mesh_list_item(
        &mut self,
        device: &Device,
        key: u64,
        item: MeshListItem,
    ) -> Result<(), GpuDataError> {
        self.mesh_list(device).set_mesh(device, key, item)
    }

    /// 重ねて描くメッシュのうち、キーが `keys` の範囲のメッシュの色を変える（メッシュは作り直さない）
    pub fn set_mesh_list_color(
        &mut self,
        device: &Device,
        keys: std::ops::RangeInclusive<u64>,
        color: [f32; 4],
    ) {
        self.mesh_list(device).set_color(device, keys, color);
    }

    fn mesh_list(&mut self, device: &Device) -> &mut MeshListResources {
        let format = self.format;
        self.mesh_list_resources
            .get_or_insert_with(|| MeshListResources::new(device, format))
    }

    /// ソリッド表示への線分重畳を無効化
    pub fn clear_overlay_line_data(&mut self) {
        self.overlay_toolpath_line_resources = None;
        self.overlay_tool_line_resources = None;
    }

    /// カメラ行列を更新
    pub fn update_camera_matrices(
        &mut self,
        queue: &wgpu::Queue,
        view_matrix: [[f32; 4]; 4],
        proj_matrix: [[f32; 4]; 4],
    ) {
        self.mesh_resources
            .update_camera(queue, view_matrix, proj_matrix);

        if let Some(mesh_list) = &mut self.mesh_list_resources {
            mesh_list.update_camera(queue, view_matrix, proj_matrix);
        }

        // 線分リソースのカメラも更新
        if let Some(line_res) = &mut self.line_resources {
            line_res.update_camera(queue, view_matrix, proj_matrix);
        }

        if let Some(line_res) = &mut self.overlay_toolpath_line_resources {
            line_res.update_camera(queue, view_matrix, proj_matrix);
        }

        if let Some(line_res) = &mut self.overlay_tool_line_resources {
            line_res.update_camera(queue, view_matrix, proj_matrix);
        }
    }

    /// 重ねて描くメッシュの線と、線を持つ部品の三角形の描き方を、`style` にする（メッシュを加えた後に設定する）
    pub fn set_part_line_settings(&mut self, queue: &wgpu::Queue, style: PartLineSettings) {
        if let Some(mesh_list) = &mut self.mesh_list_resources {
            mesh_list.set_shading_visible(queue, style.shading_visible);
            mesh_list.set_edges_visible(style.edges_visible);
            mesh_list.set_face_lines_visible(style.face_lines_visible);
            mesh_list.set_face_line_pattern(queue, style.face_line_pattern);
            mesh_list.set_line_depth_offset(queue, style.depth_offset);
            mesh_list.set_viewport_height(queue, style.viewport_height);
        }
    }

    /// 描く画面の高さ（画素）を `height` にする（線の模様の長さを、画面の画素で決める）
    pub fn set_viewport_height(&mut self, queue: &wgpu::Queue, height: u32) {
        if let Some(mesh_list) = &mut self.mesh_list_resources {
            mesh_list.set_viewport_height(queue, height);
        }
    }

    fn visible_overlay_toolpath_lines(&self) -> Option<&LineResources> {
        self.overlay_toolpath_line_resources
            .as_ref()
            .filter(|_| self.overlay_toolpath_visible)
    }

    fn visible_overlay_tool_lines(&self) -> Option<&LineResources> {
        self.overlay_tool_line_resources
            .as_ref()
            .filter(|_| self.overlay_tool_visible)
    }
}

impl RenderStage for MeshStage {
    fn render(&mut self, encoder: &mut CommandEncoder, view: &TextureView) {
        let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Mesh Render Pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: 0.0, // 黒に戻す
                        g: 0.0,
                        b: 0.0,
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });

        // レンダリングモードに応じた描画
        match self.render_mode {
            RenderMode::Solid | RenderMode::Wireframe => {
                self.mesh_resources.render(&mut render_pass);

                if let Some(line_res) = self.visible_overlay_toolpath_lines() {
                    line_res.render(&mut render_pass);
                }
                if let Some(line_res) = self.visible_overlay_tool_lines() {
                    line_res.render(&mut render_pass);
                }
            }
            RenderMode::Lines => {
                if let Some(line_res) = &self.line_resources {
                    line_res.render(&mut render_pass);
                } else {
                    tracing::debug!("LineResources is None");
                }
            }
        }
    }

    fn render_with_depth(
        &mut self,
        encoder: &mut CommandEncoder,
        view: &TextureView,
        depth_view: &TextureView,
    ) {
        let should_trace = should_log_render_trace();
        if should_trace {
            tracing::trace!(
                "MeshStage.render_with_depth() called, mode={:?}",
                self.render_mode
            );
        }

        if matches!(self.render_mode, RenderMode::Lines) {
            let mut line_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Mesh Line Render Pass (No Depth)"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.0,
                            g: 0.0,
                            b: 0.0,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            if let Some(line_res) = &self.line_resources {
                if should_trace {
                    tracing::trace!(
                        "Drawing lines (no depth): {} vertex buffers",
                        line_res.vertex_buffers.len()
                    );
                }
                line_res.render(&mut line_pass);
            } else {
                tracing::debug!("LineResources is None");
            }
            return;
        }

        let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Mesh Render Pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: 0.0, // 黒に戻す
                        g: 0.0,
                        b: 0.0,
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });

        // レンダリングモードに応じた描画
        match self.render_mode {
            RenderMode::Solid | RenderMode::Wireframe => {
                self.mesh_resources.render(&mut render_pass);
                if let Some(mesh_list) = &self.mesh_list_resources {
                    mesh_list.render(&mut render_pass);
                }
            }
            RenderMode::Lines => {
                if let Some(line_res) = &self.line_resources {
                    if should_trace {
                        tracing::trace!(
                            "Drawing lines: {} vertex buffers",
                            line_res.vertex_buffers.len()
                        );
                    }
                    line_res.render(&mut render_pass);
                } else {
                    tracing::debug!("LineResources is None");
                }
            }
        }

        if matches!(self.render_mode, RenderMode::Solid | RenderMode::Wireframe)
            && (self.overlay_toolpath_line_resources.is_some()
                || self.overlay_tool_line_resources.is_some())
        {
            drop(render_pass);
            let mut overlay_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Mesh Overlay Line Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            if let Some(line_res) = self.visible_overlay_toolpath_lines() {
                line_res.render(&mut overlay_pass);
            }
            if let Some(line_res) = self.visible_overlay_tool_lines() {
                line_res.render(&mut overlay_pass);
            }
        }
    }

    fn update(&mut self) {
        // 必要に応じてアニメーション更新等を実装
    }

    fn update_camera(
        &mut self,
        queue: &wgpu::Queue,
        view_matrix: [[f32; 4]; 4],
        proj_matrix: [[f32; 4]; 4],
    ) {
        self.update_camera_matrices(queue, view_matrix, proj_matrix);
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn set_mesh_base_color(&mut self, color: [f32; 4]) -> bool {
        self.set_mesh_base_color(color);
        true
    }
}
