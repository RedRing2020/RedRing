//! 色の異なる複数のメッシュの描画（半透明を含む）
//!
//! メッシュは数値のキーで持ち、キーごとに差し替え・削除できる。不透明なメッシュを先に描き、半透明（色のアルファ < 1）の
//! メッシュは色を混ぜて、深度を書かずに後から描く。ワイヤーフレームの表示では、すべてのメッシュの三角形の辺を描く。
//!
//! 行列と色の uniform は色ごとに 1 つ持ち、同じ色のメッシュで共有する（カメラが動いたときの書き込みを色の数だけにする）。
//!
//! メッシュは、配置の変換で三角形を描く。同じ部品の配置は、GPU に置いた部品の三角形（頂点と頂点番号）を共有し、
//! メッシュごとには配置の変換（4×4 の行列）だけを持つ。
//!
//! GPU には、法線を詰めた頂点（16 バイト）と u16 の頂点番号で置く（頂点が u16 で指せる数を超えるメッシュは、
//! 塊に分ける）。
//!
//! 部品は、三角形とは別に稜線の線を持てる。稜線は、不透明なメッシュの後に、奥行きを比べて描く。稜線の点は、面の
//! 三角形からの離れ（最大で面と稜線の表示の許容誤差の和）の分だけカメラの側へ寄せて描き、面に隠れないようにする。

use std::collections::{BTreeMap, HashMap};
use std::ops::RangeInclusive;
use std::sync::Arc;

use crate::gpu_buffer::{GpuDataError, IndexedPart, checked_buffer, compact_indexed_parts};
use crate::mesh::MeshUniforms;
use crate::shader;
use crate::vertex_3d::{MeshVertex, PackedMeshVertex};
use viewmodel_graphics::build_view_projection_matrix;
use wgpu::util::DeviceExt;

/// 描画する 1 つのメッシュ（頂点・頂点番号・色）
pub struct MeshListItem {
    pub vertices: Vec<MeshVertex>,
    pub indices: Vec<u32>,
    pub color: [f32; 4],
}

/// 部品の座標の三角形（頂点と頂点番号）と稜線の線（GPU に 1 つだけ置き、同じ部品のメッシュで共有する）
pub struct MeshListPart {
    pub vertices: Vec<MeshVertex>,
    pub indices: Vec<u32>,
    /// 稜線の線の点（線ごとの点の並びを、続けて並べたもの）
    pub edge_points: Vec<[f32; 3]>,
    /// 線ごとの、`edge_points` の初めの位置
    pub edge_starts: Vec<u32>,
}

/// 稜線の線の色
const EDGE_COLOR: [f32; 4] = [0.1, 0.1, 0.1, 1.0];
/// 稜線の線の頂点番号で、線の区切りを表す値（線の帯を切る）
const EDGE_STRIP_RESTART: u32 = u32::MAX;

/// 稜線の線の uniform（シェーダーの `EdgeUniforms` と同じ並び）
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct EdgeUniforms {
    view_proj: [[f32; 4]; 4],
    color: [f32; 4],
    depth_offset: f32,
    _padding: [f32; 3],
}

/// 稜線の線の頂点の入力（部品の座標の位置）
fn edge_vertex_layout<'a>() -> wgpu::VertexBufferLayout<'a> {
    const ATTRIBUTES: &[wgpu::VertexAttribute] = &wgpu::vertex_attr_array![0 => Float32x3];
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<[f32; 3]>() as wgpu::BufferAddress,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: ATTRIBUTES,
    }
}

/// 線ごとの初めの位置 `starts` の、点の数 `count` の線の帯の頂点番号（線の間に区切りを入れる）
fn edge_strip_indices(starts: &[u32], count: u32) -> Vec<u32> {
    let mut indices = Vec::with_capacity(count as usize + starts.len());
    let ends = starts.iter().skip(1).copied().chain([count]);
    for (&start, end) in starts.iter().zip(ends) {
        if !indices.is_empty() {
            indices.push(EDGE_STRIP_RESTART);
        }
        indices.extend(start..end);
    }
    indices
}

/// 部品の三角形を、配置の変換で描くメッシュ
pub struct PlacedMeshListItem {
    /// 部品（`add_placed_meshes` に渡した部品の位置）
    pub part: usize,
    /// 部品の座標から描く座標への変換（4×4 の行列の列の並び。相似変換）
    pub placement: [[f32; 4]; 4],
    pub color: [f32; 4],
}

/// 恒等変換の行列（列の並び）
const IDENTITY_PLACEMENT: [[f32; 4]; 4] = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
];

/// 配置の変換の頂点の入力（メッシュごとに 1 つ。4×4 の行列の列）
fn placement_layout<'a>() -> wgpu::VertexBufferLayout<'a> {
    const ATTRIBUTES: &[wgpu::VertexAttribute] = &wgpu::vertex_attr_array![
        2 => Float32x4,
        3 => Float32x4,
        4 => Float32x4,
        5 => Float32x4,
    ];
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<[[f32; 4]; 4]>() as wgpu::BufferAddress,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: ATTRIBUTES,
    }
}

/// 配置の変換 `placement` を置いたバッファー
///
/// # Errors
///
/// GPU のメモリが足りないなどで置けない場合。
fn placement_buffer(
    device: &wgpu::Device,
    placement: [[f32; 4]; 4],
) -> Result<wgpu::Buffer, GpuDataError> {
    checked_buffer(
        device,
        "Mesh List Placement Buffer",
        wgpu::BufferUsages::VERTEX,
        bytemuck::cast_slice(&[placement]),
    )
    .map_err(|reason| GpuDataError {
        what: "mesh placement",
        count: 1,
        reason,
    })
}

/// GPU に置いた部品（同じ部品のメッシュで共有する）
type GpuPart = Arc<GpuPartData>;

/// GPU に置いた部品の三角形（バッファー 1 つの大きさの上限に収まるように分けた塊）と稜線の線
struct GpuPartData {
    triangles: Vec<IndexedPart>,
    edges: Option<GpuEdges>,
}

/// GPU に置いた稜線の線（点と、線の帯の頂点番号）
struct GpuEdges {
    points: wgpu::Buffer,
    indices: wgpu::Buffer,
    index_count: u32,
}

/// GPU に置いた 1 つのメッシュ
struct GpuMesh {
    part: GpuPart,
    placement: Arc<wgpu::Buffer>,
    color: [f32; 4],
}

impl GpuMesh {
    fn is_translucent(&self) -> bool {
        self.color[3] < 1.0
    }
}

/// 1 つの色の、行列と色の uniform
struct ColorUniform {
    uniform_buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

/// 色ごとに 1 つ持つ値と、その色を使うメッシュの数（使うメッシュがなくなった色の値は消す）
struct SharedByColor<T> {
    entries: HashMap<[u32; 4], (T, usize)>,
}

impl<T> Default for SharedByColor<T> {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
        }
    }
}

impl<T> SharedByColor<T> {
    /// 色 `color` を使うメッシュを 1 つ増やす（その色の値がなければ `make` で作る）
    fn acquire(&mut self, color: [f32; 4], make: impl FnOnce() -> T) {
        self.entries
            .entry(color_key(color))
            .or_insert_with(|| (make(), 0))
            .1 += 1;
    }

    /// 色 `color` を使うメッシュを 1 つ減らす（使うメッシュがなくなれば値を消す）
    fn release(&mut self, color: [f32; 4]) {
        let key = color_key(color);
        if let Some((_, count)) = self.entries.get_mut(&key) {
            *count -= 1;
            if *count == 0 {
                self.entries.remove(&key);
            }
        }
    }

    fn get(&self, color: [f32; 4]) -> Option<&T> {
        self.entries.get(&color_key(color)).map(|(value, _)| value)
    }

    /// 色と値の組
    fn iter(&self) -> impl Iterator<Item = ([f32; 4], &T)> {
        self.entries
            .iter()
            .map(|(key, (value, _))| (key.map(f32::from_bits), value))
    }

    fn clear(&mut self) {
        self.entries.clear();
    }
}

/// 色を表のキーにする（成分のビット列）
fn color_key(color: [f32; 4]) -> [u32; 4] {
    color.map(f32::to_bits)
}

/// 色の異なる複数のメッシュの描画リソース
pub struct MeshListResources {
    opaque_pipeline: wgpu::RenderPipeline,
    translucent_pipeline: wgpu::RenderPipeline,
    wireframe_pipeline: wgpu::RenderPipeline,
    edge_pipeline: wgpu::RenderPipeline,
    edge_uniforms: EdgeUniforms,
    edge_uniform_buffer: wgpu::Buffer,
    edge_bind_group: wgpu::BindGroup,
    bind_group_layout: wgpu::BindGroupLayout,
    meshes: BTreeMap<u64, GpuMesh>,
    colors: SharedByColor<ColorUniform>,
    /// 配置のないメッシュが共有する、恒等変換の配置
    identity_placement: Arc<wgpu::Buffer>,
    /// 最後に設定したビュー・プロジェクション行列（後から加えたメッシュにも使う）
    view_proj: [[f32; 4]; 4],
    wireframe: bool,
    /// 稜線の線を描くか
    edges_visible: bool,
}

impl MeshListResources {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = shader::mesh_shader(device);
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
            label: Some("mesh_list_bind_group_layout"),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Mesh List Pipeline Layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
        let pipeline = |label: &str,
                        blend: wgpu::BlendState,
                        depth_write: bool,
                        polygon_mode: wgpu::PolygonMode| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_placed"),
                    buffers: &[Some(PackedMeshVertex::desc()), Some(placement_layout())],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    polygon_mode,
                    unclipped_depth: false,
                    conservative: false,
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: Some(depth_write),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: 1,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                multiview_mask: None,
                cache: None,
            })
        };
        let edge_shader = shader::edge_shader(device);
        let edge_uniforms = EdgeUniforms {
            view_proj: MeshUniforms::default().view_proj,
            color: EDGE_COLOR,
            depth_offset: 0.0,
            _padding: [0.0; 3],
        };
        let edge_uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Mesh List Edge Uniform Buffer"),
            contents: bytemuck::cast_slice(&[edge_uniforms]),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let edge_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            layout: &bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: edge_uniform_buffer.as_entire_binding(),
            }],
            label: Some("mesh_list_edge_bind_group"),
        });
        let edge_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Mesh List Edge Pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &edge_shader,
                entry_point: Some("vs_edge"),
                buffers: &[Some(edge_vertex_layout()), Some(placement_layout())],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &edge_shader,
                entry_point: Some("fs_edge"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::LineStrip,
                strip_index_format: Some(wgpu::IndexFormat::Uint32),
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: 1,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview_mask: None,
            cache: None,
        });
        Self {
            opaque_pipeline: pipeline(
                "Mesh List Opaque Pipeline",
                wgpu::BlendState::REPLACE,
                true,
                wgpu::PolygonMode::Fill,
            ),
            translucent_pipeline: pipeline(
                "Mesh List Translucent Pipeline",
                // 色だけを混ぜ、描画先のアルファは変えない（ウィンドウが透けないようにする）
                wgpu::BlendState {
                    color: wgpu::BlendState::ALPHA_BLENDING.color,
                    alpha: wgpu::BlendComponent {
                        src_factor: wgpu::BlendFactor::Zero,
                        dst_factor: wgpu::BlendFactor::One,
                        operation: wgpu::BlendOperation::Add,
                    },
                },
                false,
                wgpu::PolygonMode::Fill,
            ),
            wireframe_pipeline: pipeline(
                "Mesh List Wireframe Pipeline",
                wgpu::BlendState::REPLACE,
                true,
                wgpu::PolygonMode::Line,
            ),
            edge_pipeline,
            edge_uniforms,
            edge_uniform_buffer,
            edge_bind_group,
            bind_group_layout,
            meshes: BTreeMap::new(),
            colors: SharedByColor::default(),
            // パイプラインと同じく、描画の準備の 1 つとして作る
            identity_placement: Arc::new(device.create_buffer_init(
                &wgpu::util::BufferInitDescriptor {
                    label: Some("Mesh List Identity Placement Buffer"),
                    contents: bytemuck::cast_slice(&[IDENTITY_PLACEMENT]),
                    usage: wgpu::BufferUsages::VERTEX,
                },
            )),
            view_proj: MeshUniforms::default().view_proj,
            wireframe: false,
            edges_visible: true,
        }
    }

    /// 描画するメッシュをすべて置き換える（三角形のないメッシュは描かない）
    ///
    /// # Errors
    ///
    /// GPU のメモリが足りないなどで置けないメッシュがある場合（そのメッシュは描かず、ほかのメッシュは置く。最初の
    /// 誤りを返す）。
    pub fn set_meshes(
        &mut self,
        device: &wgpu::Device,
        items: Vec<(u64, MeshListItem)>,
    ) -> Result<(), GpuDataError> {
        self.meshes.clear();
        self.colors.clear();
        let mut result = Ok(());
        for (key, item) in items {
            // 最初の誤りを残す
            result = result.and(self.set_mesh(device, key, item));
        }
        result
    }

    /// キー `key` のメッシュを差し替える（三角形がなければ削除する）
    ///
    /// # Errors
    ///
    /// GPU のメモリが足りないなどで置けない場合（前のメッシュも削除し、描かない）。
    pub fn set_mesh(
        &mut self,
        device: &wgpu::Device,
        key: u64,
        item: MeshListItem,
    ) -> Result<(), GpuDataError> {
        // 前のメッシュを先に放す（新しいメッシュを置くメモリに使えるように）
        let previous = self.meshes.remove(&key).map(|mesh| mesh.color);
        let (part, placed) = match place_part(device, &item.vertices, &item.indices, &[], &[]) {
            Ok(part) => (part, Ok(())),
            Err(error) => (None, Err(error)),
        };
        let identity = part.map(|part| (part, Arc::clone(&self.identity_placement)));
        self.replace_mesh(device, key, previous, identity, item.color);
        placed
    }

    /// 部品の三角形 `parts` を GPU に 1 つずつ置き、キーと、部品を配置の変換で描くメッシュ
    /// `meshes` を加える（同じキーのメッシュは差し替える。三角形のない部品のメッシュは描かない）
    ///
    /// # Errors
    ///
    /// GPU のメモリが足りないなどで置けない部品や配置の変換がある場合（その部品・配置のメッシュは描かず、ほかの
    /// メッシュは置く。最初の誤りを返す）。
    pub fn add_placed_meshes(
        &mut self,
        device: &wgpu::Device,
        parts: Vec<MeshListPart>,
        meshes: Vec<(u64, PlacedMeshListItem)>,
    ) -> Result<(), GpuDataError> {
        let mut result = Ok(());
        let mut placed_parts: Vec<Option<GpuPart>> = Vec::with_capacity(parts.len());
        // 部品を 1 つずつ置き、置いた部品の頂点と頂点番号はすぐに放す
        for part in parts {
            match place_part(
                device,
                &part.vertices,
                &part.indices,
                &part.edge_points,
                &part.edge_starts,
            ) {
                Ok(part) => placed_parts.push(part),
                Err(error) => {
                    // 最初の誤りを残す
                    result = result.and(Err(error));
                    placed_parts.push(None);
                }
            }
        }
        for (key, item) in meshes {
            let previous = self.meshes.remove(&key).map(|mesh| mesh.color);
            let Some(part) = placed_parts.get(item.part).cloned().flatten() else {
                self.replace_mesh(device, key, previous, None, item.color);
                continue;
            };
            let placed = placement_buffer(device, item.placement)
                .map(|placement| (part, Arc::new(placement)));
            if let Err(error) = &placed {
                // 最初の誤りを残す
                result = result.and(Err(error.clone()));
            }
            self.replace_mesh(device, key, previous, placed.ok(), item.color);
        }
        result
    }

    /// キー `key` に、部品の三角形と配置の変換の組 `placed` を色 `color` で描くメッシュを置く（`placed` が
    /// なければ置かない）。前のメッシュの色 `previous` は、新しい色を数えてから減らす（同じ色への差し替えでは
    /// uniform を作り直さない）
    fn replace_mesh(
        &mut self,
        device: &wgpu::Device,
        key: u64,
        previous: Option<[f32; 4]>,
        placed: Option<(GpuPart, Arc<wgpu::Buffer>)>,
        color: [f32; 4],
    ) {
        if let Some((part, placement)) = placed {
            let (view_proj, layout) = (self.view_proj, &self.bind_group_layout);
            self.colors
                .acquire(color, || color_uniform(device, layout, view_proj, color));
            self.meshes.insert(
                key,
                GpuMesh {
                    part,
                    placement,
                    color,
                },
            );
        }
        if let Some(previous) = previous {
            self.colors.release(previous);
        }
    }

    /// キーが `keys` の範囲のメッシュの色を `color` にする（頂点と頂点番号のバッファは作り直さない）
    pub fn set_color(&mut self, device: &wgpu::Device, keys: RangeInclusive<u64>, color: [f32; 4]) {
        let (view_proj, layout) = (self.view_proj, &self.bind_group_layout);
        for mesh in self.meshes.range_mut(keys).map(|(_, mesh)| mesh) {
            self.colors
                .acquire(color, || color_uniform(device, layout, view_proj, color));
            self.colors.release(mesh.color);
            mesh.color = color;
        }
    }

    /// ワイヤーフレームの表示にするか
    pub fn set_wireframe(&mut self, wireframe: bool) {
        self.wireframe = wireframe;
    }

    /// 稜線の線を描くか
    pub fn set_edges_visible(&mut self, visible: bool) {
        self.edges_visible = visible;
    }

    pub fn edges_visible(&self) -> bool {
        self.edges_visible
    }

    /// 稜線の点をカメラの側へ寄せる距離（表示の座標の長さ。面と稜線の表示の許容誤差の和）を `offset` にする
    pub fn set_edge_depth_offset(&mut self, queue: &wgpu::Queue, offset: f32) {
        self.edge_uniforms.depth_offset = offset;
        queue.write_buffer(
            &self.edge_uniform_buffer,
            0,
            bytemuck::cast_slice(&[self.edge_uniforms]),
        );
    }

    /// カメラ行列を更新する
    pub fn update_camera(
        &mut self,
        queue: &wgpu::Queue,
        view_matrix: [[f32; 4]; 4],
        proj_matrix: [[f32; 4]; 4],
    ) {
        let view_proj = build_view_projection_matrix(view_matrix, proj_matrix);
        self.view_proj = view_proj;
        self.edge_uniforms.view_proj = view_proj;
        queue.write_buffer(
            &self.edge_uniform_buffer,
            0,
            bytemuck::cast_slice(&[self.edge_uniforms]),
        );
        for (color, uniform) in self.colors.iter() {
            let uniforms = MeshUniforms {
                view_proj,
                base_color: color,
                ..MeshUniforms::default()
            };
            queue.write_buffer(
                &uniform.uniform_buffer,
                0,
                bytemuck::cast_slice(&[uniforms]),
            );
        }
    }

    /// 不透明なメッシュ、稜線の線、半透明のメッシュの順に描く（ワイヤーフレームの表示では、すべてのメッシュの
    /// 三角形の辺と、稜線の線を描く）
    pub fn render<'a>(&'a self, render_pass: &mut wgpu::RenderPass<'a>) {
        if self.wireframe {
            render_pass.set_pipeline(&self.wireframe_pipeline);
            for mesh in self.meshes.values() {
                draw(render_pass, &self.colors, mesh);
            }
            self.render_edges(render_pass);
            return;
        }
        for translucent in [false, true] {
            if translucent {
                self.render_edges(render_pass);
            }
            let pipeline = if translucent {
                &self.translucent_pipeline
            } else {
                &self.opaque_pipeline
            };
            render_pass.set_pipeline(pipeline);
            for mesh in self
                .meshes
                .values()
                .filter(|mesh| mesh.is_translucent() == translucent)
            {
                draw(render_pass, &self.colors, mesh);
            }
        }
    }
}

impl MeshListResources {
    /// すべてのメッシュの稜線の線を描く（描かない設定なら描かない）
    fn render_edges<'a>(&'a self, render_pass: &mut wgpu::RenderPass<'a>) {
        if !self.edges_visible {
            return;
        }
        render_pass.set_pipeline(&self.edge_pipeline);
        render_pass.set_bind_group(0, &self.edge_bind_group, &[]);
        for mesh in self.meshes.values() {
            let Some(edges) = &mesh.part.edges else {
                continue;
            };
            render_pass.set_vertex_buffer(0, edges.points.slice(..));
            render_pass.set_vertex_buffer(1, mesh.placement.slice(..));
            render_pass.set_index_buffer(edges.indices.slice(..), wgpu::IndexFormat::Uint32);
            render_pass.draw_indexed(0..edges.index_count, 0, 0..1);
        }
    }
}

/// 色 `color` の、行列と色の uniform を作る
fn color_uniform(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    view_proj: [[f32; 4]; 4],
    color: [f32; 4],
) -> ColorUniform {
    let uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Mesh List Uniform Buffer"),
        contents: bytemuck::cast_slice(&[MeshUniforms {
            view_proj,
            base_color: color,
            ..MeshUniforms::default()
        }]),
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: uniform_buffer.as_entire_binding(),
        }],
        label: Some("mesh_list_bind_group"),
    });
    ColorUniform {
        uniform_buffer,
        bind_group,
    }
}

fn draw<'a>(
    render_pass: &mut wgpu::RenderPass<'a>,
    colors: &'a SharedByColor<ColorUniform>,
    mesh: &'a GpuMesh,
) {
    let uniform = colors
        .get(mesh.color)
        .expect("every mesh's color has a uniform");
    render_pass.set_bind_group(0, &uniform.bind_group, &[]);
    render_pass.set_vertex_buffer(1, mesh.placement.slice(..));
    for part in &mesh.part.triangles {
        part.draw(render_pass);
    }
}

/// 部品の三角形（頂点 `vertices` と頂点番号 `indices`）と稜線の線（点 `edge_points`、線ごとの初めの位置
/// `edge_starts`）を GPU に置く（三角形がなければ `None`。稜線の線を置けなければ、警告を出し、三角形だけを置く）
///
/// # Errors
///
/// GPU のメモリが足りないなどで、三角形を置けない場合。
fn place_part(
    device: &wgpu::Device,
    vertices: &[MeshVertex],
    indices: &[u32],
    edge_points: &[[f32; 3]],
    edge_starts: &[u32],
) -> Result<Option<GpuPart>, GpuDataError> {
    if vertices.is_empty() || indices.is_empty() {
        return Ok(None);
    }
    let triangles = compact_indexed_parts(device, "Mesh List Buffer", vertices, indices)?;
    let edges = place_edges(device, edge_points, edge_starts).unwrap_or_else(|error| {
        tracing::warn!("the edge lines of a part are not drawn: {error}");
        None
    });
    Ok(Some(Arc::new(GpuPartData { triangles, edges })))
}

/// 稜線の線（点 `points`、線ごとの初めの位置 `starts`）を GPU に置く（線がなければ `None`）
///
/// # Errors
///
/// GPU のメモリが足りないなどで置けない場合。
fn place_edges(
    device: &wgpu::Device,
    points: &[[f32; 3]],
    starts: &[u32],
) -> Result<Option<GpuEdges>, GpuDataError> {
    if points.is_empty() || starts.is_empty() {
        return Ok(None);
    }
    let error = |reason| GpuDataError {
        what: "edge points",
        count: points.len(),
        reason,
    };
    let indices = edge_strip_indices(starts, points.len() as u32);
    let point_buffer = checked_buffer(
        device,
        "Mesh List Edge Point Buffer",
        wgpu::BufferUsages::VERTEX,
        bytemuck::cast_slice(points),
    )
    .map_err(error)?;
    let index_buffer = checked_buffer(
        device,
        "Mesh List Edge Index Buffer",
        wgpu::BufferUsages::INDEX,
        bytemuck::cast_slice(&indices),
    )
    .map_err(error)?;
    Ok(Some(GpuEdges {
        points: point_buffer,
        indices: index_buffer,
        index_count: indices.len() as u32,
    }))
}

#[cfg(test)]
mod tests {
    use super::{EDGE_STRIP_RESTART, SharedByColor, color_key, edge_strip_indices};

    #[test]
    fn edge_strips_are_separated_by_the_restart_index() {
        assert_eq!(
            edge_strip_indices(&[0, 2, 5], 7),
            vec![0, 1, EDGE_STRIP_RESTART, 2, 3, 4, EDGE_STRIP_RESTART, 5, 6]
        );
        assert_eq!(edge_strip_indices(&[0], 2), vec![0, 1]);
    }

    const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
    const GLASS: [f32; 4] = [0.5, 0.5, 0.5, 0.4];

    /// 色と、その色の値（作った順の番号）と、その色を使うメッシュの数（値の順）
    fn entries(shared: &SharedByColor<usize>) -> Vec<([f32; 4], usize, usize)> {
        let mut entries: Vec<_> = shared
            .iter()
            .map(|(color, &value)| (color, value, shared.entries[&color_key(color)].1))
            .collect();
        entries.sort_by_key(|&(_, value, _)| value);
        entries
    }

    /// 呼ぶたびに次の番号を返す、値の作り方
    fn numbering() -> impl FnMut() -> usize {
        let mut made = 0;
        move || {
            made += 1;
            made
        }
    }

    #[test]
    fn meshes_of_the_same_color_share_one_value_until_the_last_is_released() {
        let mut shared = SharedByColor::default();
        let mut make = numbering();
        shared.acquire(RED, &mut make);
        shared.acquire(RED, &mut make);
        shared.acquire(GLASS, &mut make);
        assert_eq!(entries(&shared), vec![(RED, 1, 2), (GLASS, 2, 1)]);
        assert_eq!(shared.get(RED), Some(&1));
        shared.release(RED);
        assert_eq!(entries(&shared), vec![(RED, 1, 1), (GLASS, 2, 1)]);
        shared.release(RED);
        assert_eq!(shared.get(RED), None);
        assert_eq!(entries(&shared), vec![(GLASS, 2, 1)]);
        // 使わなくなった色をもう一度使うと、値を作り直す
        shared.acquire(RED, &mut make);
        assert_eq!(shared.get(RED), Some(&3));
    }

    #[test]
    fn replacing_a_mesh_keeps_the_value_of_the_same_color_and_moves_to_another_color() {
        let mut shared = SharedByColor::default();
        let mut make = numbering();
        // 差し替えは、新しい色を数えてから前の色を減らす
        shared.acquire(RED, &mut make);
        shared.acquire(RED, &mut make);
        shared.release(RED);
        assert_eq!(entries(&shared), vec![(RED, 1, 1)]);
        shared.acquire(GLASS, &mut make);
        shared.release(RED);
        assert_eq!(entries(&shared), vec![(GLASS, 2, 1)]);
    }

    #[test]
    fn recoloring_meshes_makes_the_new_color_once_and_drops_the_old_after_the_last() {
        let mut shared = SharedByColor::default();
        let mut make = numbering();
        for _ in 0..3 {
            shared.acquire(RED, &mut make);
        }
        // メッシュごとに、新しい色を数えてから前の色を減らす（`set_color`）
        for remaining in (0..3).rev() {
            shared.acquire(GLASS, &mut make);
            shared.release(RED);
            let red = (remaining > 0).then_some((RED, 1, remaining));
            let glass = (GLASS, 2, 3 - remaining);
            assert_eq!(
                entries(&shared),
                red.into_iter().chain([glass]).collect::<Vec<_>>()
            );
        }
    }
}
