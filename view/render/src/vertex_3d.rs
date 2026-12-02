use bytemuck::{Pod, Zeroable};
use viewmodel::mesh_converter::VertexData;
use wgpu::vertex_attr_array;

/// メッシュレンダリング用の頂点型（位置 + 法線）
#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct MeshVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
}

impl MeshVertex {
    pub fn new(position: [f32; 3], normal: [f32; 3]) -> Self {
        Self { position, normal }
    }

    /// viewmodelのVertexDataから変換
    pub fn from_vertex_data(vertex_data: &VertexData) -> Self {
        Self {
            position: vertex_data.position,
            normal: vertex_data.normal,
        }
    }

    pub fn desc<'a>() -> wgpu::VertexBufferLayout<'a> {
        const ATTRIBUTES: &[wgpu::VertexAttribute] = &vertex_attr_array![
            0 => Float32x3, // position @location(0)
            1 => Float32x3, // normal @location(1)
        ];

        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<MeshVertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: ATTRIBUTES,
        }
    }
}

/// 法線を詰めた、GPU に置く頂点（位置 f32 × 3 と、法線を八面体に写した 16 ビット × 2。16 バイト）
///
/// 法線の向きのずれは最大で約 0.004°（陰影に見える違いは出ない）。シェーダーで 3 成分に戻す。
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Pod, Zeroable)]
pub struct PackedMeshVertex {
    pub position: [f32; 3],
    pub normal: [i16; 2],
}

impl PackedMeshVertex {
    /// 頂点 `vertex` の法線を詰める
    pub fn pack(vertex: &MeshVertex) -> Self {
        Self {
            position: vertex.position,
            normal: pack_normal(vertex.normal),
        }
    }

    pub fn desc<'a>() -> wgpu::VertexBufferLayout<'a> {
        const ATTRIBUTES: &[wgpu::VertexAttribute] = &vertex_attr_array![
            0 => Float32x3, // position @location(0)
            1 => Snorm16x2, // 八面体に写した法線 @location(1)
        ];

        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<PackedMeshVertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: ATTRIBUTES,
        }
    }
}

/// 法線 `normal` を、八面体に写した 2 成分（-1〜1）にして、16 ビットの符号つきの正規化した整数にする（長さ 0 の
/// 法線は +z にする）
fn pack_normal(normal: [f32; 3]) -> [i16; 2] {
    let [x, y, z] = normal;
    let length = x.abs() + y.abs() + z.abs();
    if !(length > 0.0 && length.is_finite()) {
        return [0, 0];
    }
    let (x, y, z) = (x / length, y / length, z / length);
    // 下の半分（z < 0）は、八面体を開いて四隅に折り返す
    let (u, v) = if z < 0.0 {
        ((1.0 - y.abs()) * x.signum(), (1.0 - x.abs()) * y.signum())
    } else {
        (x, y)
    };
    let quantize = |value: f32| (value.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16;
    [quantize(u), quantize(v)]
}

/// VertexDataのベクタをMeshVertexのベクタに変換
pub fn convert_vertex_data_to_mesh_vertices(vertex_data: &[VertexData]) -> Vec<MeshVertex> {
    vertex_data
        .iter()
        .map(MeshVertex::from_vertex_data)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 詰めた法線を 3 成分に戻す（シェーダーの `unpack_normal` と同じ式）
    fn unpack_normal(packed: [i16; 2]) -> [f32; 3] {
        // Snorm16 の読み方（-32768 は -1 にする）
        let read = |value: i16| (f32::from(value) / f32::from(i16::MAX)).max(-1.0);
        let (u, v) = (read(packed[0]), read(packed[1]));
        let z = 1.0 - u.abs() - v.abs();
        let t = (-z).max(0.0);
        let x = if u >= 0.0 { u - t } else { u + t };
        let y = if v >= 0.0 { v - t } else { v + t };
        let length = (x * x + y * y + z * z).sqrt();
        [x / length, y / length, z / length]
    }

    /// 2 つの単位ベクトルの間の角（度）
    fn angle_degrees(a: [f32; 3], b: [f32; 3]) -> f64 {
        let dot: f64 = a
            .iter()
            .zip(&b)
            .map(|(p, q)| f64::from(*p) * f64::from(*q))
            .sum();
        let cross = [
            f64::from(a[1]) * f64::from(b[2]) - f64::from(a[2]) * f64::from(b[1]),
            f64::from(a[2]) * f64::from(b[0]) - f64::from(a[0]) * f64::from(b[2]),
            f64::from(a[0]) * f64::from(b[1]) - f64::from(a[1]) * f64::from(b[0]),
        ];
        let sin = cross.iter().map(|c| c * c).sum::<f64>().sqrt();
        sin.atan2(dot).to_degrees()
    }

    #[test]
    fn packed_normals_point_within_a_hundredth_of_a_degree() {
        // 球の上に緯度・経度でとった向きと、座標軸・八面体の辺の上の向き
        let mut normals: Vec<[f32; 3]> = Vec::new();
        for i in 0..=180 {
            let theta = std::f64::consts::PI * f64::from(i) / 180.0;
            for j in 0..360 {
                let phi = std::f64::consts::TAU * f64::from(j) / 360.0;
                normals.push([
                    (theta.sin() * phi.cos()) as f32,
                    (theta.sin() * phi.sin()) as f32,
                    theta.cos() as f32,
                ]);
            }
        }
        let s = std::f32::consts::FRAC_1_SQRT_2;
        normals.extend([
            [1.0, 0.0, 0.0],
            [0.0, -1.0, 0.0],
            [0.0, 0.0, -1.0],
            [s, 0.0, -s],
            [-s, s, 0.0],
        ]);
        let worst = normals
            .iter()
            .map(|&n| angle_degrees(n, unpack_normal(pack_normal(n))))
            .fold(0.0, f64::max);
        assert!(worst < 0.01, "worst {worst}°");
        // 長さによらない
        let n = [0.3, -0.4, -0.5];
        assert_eq!(pack_normal(n), pack_normal(n.map(|c| c * 7.0)));
    }

    #[test]
    fn normals_without_a_direction_become_plus_z() {
        assert_eq!(pack_normal([0.0, 0.0, 0.0]), [0, 0]);
        assert_eq!(pack_normal([f32::NAN, 0.0, 1.0]), [0, 0]);
        assert_eq!(unpack_normal([0, 0]), [0.0, 0.0, 1.0]);
    }

    #[test]
    fn a_packed_vertex_is_sixteen_bytes() {
        assert_eq!(std::mem::size_of::<PackedMeshVertex>(), 16);
        let vertex = MeshVertex::new([1.0, 2.0, 3.0], [0.0, 0.0, -1.0]);
        let packed = PackedMeshVertex::pack(&vertex);
        assert_eq!(packed.position, [1.0, 2.0, 3.0]);
        assert_eq!(unpack_normal(packed.normal), [0.0, 0.0, -1.0]);
    }
}
