//! 部品の線（稜線・面上線）の描画
//!
//! 線は、点の並びを線の帯で描く（線の間は、頂点番号の区切りで切る）。点ごとに線の初めからの長さを持ち、シェーダーで
//! 画面の画素の長さにして、線の模様（破線・一点鎖線）を描く。稜線と面上線は、同じ描き方で、色と模様の違う uniform を
//! 使う。

use wgpu::util::DeviceExt;

use crate::gpu_buffer::{GpuDataError, checked_buffer};

/// 線の頂点番号で、線の区切りを表す値（線の帯を切る）
pub(super) const LINE_STRIP_RESTART: u32 = u32::MAX;

/// 線の模様
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LinePattern {
    /// 実線
    #[default]
    Solid,
    /// 破線
    Dashed,
    /// 一点鎖線
    DashDot,
}

impl LinePattern {
    /// 模様の 1 周期の、描く・描かない・描く・描かないの画素の数（実線は 0）
    fn pixels(self) -> [f32; 4] {
        match self {
            Self::Solid => [0.0; 4],
            Self::Dashed => [8.0, 5.0, 0.0, 0.0],
            Self::DashDot => [14.0, 4.0, 2.0, 4.0],
        }
    }
}

/// 部品の線の uniform（シェーダーの `PartLineUniforms` と同じ並び）
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct PartLineUniforms {
    view_proj: [[f32; 4]; 4],
    color: [f32; 4],
    depth_offset: f32,
    pixels_per_unit: f32,
    pattern_period: f32,
    _padding: f32,
    pattern: [f32; 4],
}

/// GPU に置いた 1 つの部品の線（点と、線の帯の頂点番号）
pub(super) struct GpuLines {
    points: wgpu::Buffer,
    indices: wgpu::Buffer,
    index_count: u32,
}

impl GpuLines {
    /// 配置の変換 `placement` で描く
    pub(super) fn draw<'a>(
        &'a self,
        render_pass: &mut wgpu::RenderPass<'a>,
        placement: &'a wgpu::Buffer,
    ) {
        render_pass.set_vertex_buffer(0, self.points.slice(..));
        render_pass.set_vertex_buffer(1, placement.slice(..));
        render_pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        render_pass.draw_indexed(0..self.index_count, 0, 0..1);
    }
}

/// 色と模様の決まった線の描き方（uniform と、描くか）
pub(super) struct PartLineStyle {
    uniforms: PartLineUniforms,
    buffer: wgpu::Buffer,
    pub(super) bind_group: wgpu::BindGroup,
    pub(super) visible: bool,
}

impl PartLineStyle {
    /// 色 `color`・模様 `pattern` の線の描き方（bind group の並び `layout`）
    pub(super) fn new(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        view_proj: [[f32; 4]; 4],
        color: [f32; 4],
        pattern: LinePattern,
    ) -> Self {
        let mut uniforms = PartLineUniforms {
            view_proj,
            color,
            depth_offset: 0.0,
            pixels_per_unit: 0.0,
            pattern_period: 0.0,
            _padding: 0.0,
            pattern: [0.0; 4],
        };
        set_pattern(&mut uniforms, pattern);
        let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Mesh List Part Line Uniform Buffer"),
            contents: bytemuck::cast_slice(&[uniforms]),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
            label: Some("mesh_list_part_line_bind_group"),
        });
        Self {
            uniforms,
            buffer,
            bind_group,
            visible: true,
        }
    }

    /// 行列 `view_proj` と、表示の座標の長さ 1 の画素の数（クリップ座標の w が 1 の所）`pixels_per_unit` を書く
    pub(super) fn set_camera(
        &mut self,
        queue: &wgpu::Queue,
        view_proj: [[f32; 4]; 4],
        pixels_per_unit: f32,
    ) {
        self.uniforms.view_proj = view_proj;
        self.uniforms.pixels_per_unit = pixels_per_unit;
        self.write(queue);
    }

    /// 点をカメラの側へ寄せる距離を `offset` にする
    pub(super) fn set_depth_offset(&mut self, queue: &wgpu::Queue, offset: f32) {
        self.uniforms.depth_offset = offset;
        self.write(queue);
    }

    /// 色を `color` にする
    pub(super) fn set_color(&mut self, queue: &wgpu::Queue, color: [f32; 4]) {
        self.uniforms.color = color;
        self.write(queue);
    }

    /// 模様を `pattern` にする
    pub(super) fn set_pattern(&mut self, queue: &wgpu::Queue, pattern: LinePattern) {
        set_pattern(&mut self.uniforms, pattern);
        self.write(queue);
    }

    fn write(&self, queue: &wgpu::Queue) {
        queue.write_buffer(&self.buffer, 0, bytemuck::cast_slice(&[self.uniforms]));
    }
}

/// uniform `uniforms` の模様を `pattern` にする
fn set_pattern(uniforms: &mut PartLineUniforms, pattern: LinePattern) {
    let pixels = pattern.pixels();
    uniforms.pattern = pixels;
    uniforms.pattern_period = pixels.iter().sum();
}

/// 部品の線の頂点の入力（部品の座標の位置と、線の初めからの長さ）
pub(super) fn line_vertex_layout<'a>() -> wgpu::VertexBufferLayout<'a> {
    const ATTRIBUTES: &[wgpu::VertexAttribute] =
        &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32];
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<[f32; 4]>() as wgpu::BufferAddress,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: ATTRIBUTES,
    }
}

/// 線ごとの初めの位置 `starts` の、点の数 `count` の線の帯の頂点番号（線の間に区切りを入れる）
pub(super) fn line_strip_indices(starts: &[u32], count: u32) -> Vec<u32> {
    let mut indices = Vec::with_capacity(count as usize + starts.len());
    let ends = starts.iter().skip(1).copied().chain([count]);
    for (&start, end) in starts.iter().zip(ends) {
        if !indices.is_empty() {
            indices.push(LINE_STRIP_RESTART);
        }
        indices.extend(start..end);
    }
    indices
}

/// 線ごとの初めの位置 `starts` の点 `points` に、線の初めからの長さを付けた頂点
pub(super) fn line_vertices(points: &[[f32; 3]], starts: &[u32]) -> Vec<[f32; 4]> {
    let mut vertices = Vec::with_capacity(points.len());
    let ends = starts
        .iter()
        .skip(1)
        .map(|&start| start as usize)
        .chain([points.len()]);
    for (&start, end) in starts.iter().zip(ends) {
        let mut distance = 0.0_f32;
        for index in start as usize..end {
            if index > start as usize {
                let [a, b] = [points[index - 1], points[index]];
                distance +=
                    ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2) + (b[2] - a[2]).powi(2)).sqrt();
            }
            let [x, y, z] = points[index];
            vertices.push([x, y, z, distance]);
        }
    }
    vertices
}

/// 線（点 `points`、線ごとの初めの位置 `starts`。名前 `what`）を GPU に置く（線がなければ `None`）
///
/// # Errors
///
/// GPU のメモリが足りないなどで置けない場合。
pub(super) fn place_lines(
    device: &wgpu::Device,
    what: &'static str,
    points: &[[f32; 3]],
    starts: &[u32],
) -> Result<Option<GpuLines>, GpuDataError> {
    if points.is_empty() || starts.is_empty() {
        return Ok(None);
    }
    let error = |reason| GpuDataError {
        what,
        count: points.len(),
        reason,
    };
    let vertices = line_vertices(points, starts);
    let indices = line_strip_indices(starts, points.len() as u32);
    let point_buffer = checked_buffer(
        device,
        "Mesh List Part Line Point Buffer",
        wgpu::BufferUsages::VERTEX,
        bytemuck::cast_slice(&vertices),
    )
    .map_err(error)?;
    let index_buffer = checked_buffer(
        device,
        "Mesh List Part Line Index Buffer",
        wgpu::BufferUsages::INDEX,
        bytemuck::cast_slice(&indices),
    )
    .map_err(error)?;
    Ok(Some(GpuLines {
        points: point_buffer,
        indices: index_buffer,
        index_count: indices.len() as u32,
    }))
}

#[cfg(test)]
mod tests {
    use super::{LINE_STRIP_RESTART, line_strip_indices, line_vertices};

    #[test]
    fn line_strips_are_separated_by_the_restart_index() {
        assert_eq!(
            line_strip_indices(&[0, 2, 5], 7),
            vec![0, 1, LINE_STRIP_RESTART, 2, 3, 4, LINE_STRIP_RESTART, 5, 6]
        );
        assert_eq!(line_strip_indices(&[0], 2), vec![0, 1]);
    }

    #[test]
    fn the_distance_along_each_line_starts_again_at_zero() {
        let points = [
            [0.0, 0.0, 0.0],
            [3.0, 4.0, 0.0],
            [3.0, 4.0, 2.0],
            [1.0, 1.0, 1.0],
            [1.0, 1.0, 2.0],
        ];
        let distances: Vec<f32> = line_vertices(&points, &[0, 3])
            .iter()
            .map(|vertex| vertex[3])
            .collect();
        assert_eq!(distances, vec![0.0, 5.0, 7.0, 0.0, 1.0]);
    }
}
