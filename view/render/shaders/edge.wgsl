// 稜線の線のシェーダー
// 部品の座標の点を配置の変換で置き、面の三角形に隠れないように、カメラの側へ寄せて描く

struct EdgeUniforms {
    view_proj: mat4x4<f32>,
    color: vec4<f32>,
    // 点をカメラの側へ寄せる距離（表示の座標の長さ。面の三角形と稜線の離れの上限）
    depth_offset: f32,
}

@group(0) @binding(0)
var<uniform> uniforms: EdgeUniforms;

// メッシュごとの配置の変換（4×4 の行列の列。相似変換）
struct PlacementInput {
    @location(2) column0: vec4<f32>,
    @location(3) column1: vec4<f32>,
    @location(4) column2: vec4<f32>,
    @location(5) column3: vec4<f32>,
}

// 行列 `m` の行 `r` の、初めの 3 成分
fn row3(m: mat4x4<f32>, r: i32) -> vec3<f32> {
    return vec3<f32>(m[0][r], m[1][r], m[2][r]);
}

@vertex
fn vs_edge(@location(0) position: vec3<f32>, placement: PlacementInput) -> @builtin(position) vec4<f32> {
    let placement_matrix = mat4x4<f32>(
        placement.column0,
        placement.column1,
        placement.column2,
        placement.column3,
    );
    let world = placement_matrix * vec4<f32>(position, 1.0);
    // カメラへ向かう向き（透視投影では w の行が視線の向き、平行投影では w の行が奥行きを持たないので z の行で
    // 決める。どちらも、奥ほど値が大きい）
    let w_row = row3(uniforms.view_proj, 3);
    let away = select(row3(uniforms.view_proj, 2), w_row, dot(w_row, w_row) > 0.0);
    let toward_camera = -normalize(away);
    return uniforms.view_proj * vec4<f32>(world.xyz + toward_camera * uniforms.depth_offset, 1.0);
}

@fragment
fn fs_edge() -> @location(0) vec4<f32> {
    return uniforms.color;
}
