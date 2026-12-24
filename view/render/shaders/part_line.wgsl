// 部品の線（稜線・面上線）のシェーダー
// 部品の座標の点を配置の変換で置き、面の三角形に隠れないように、カメラの側へ寄せて描く。線の模様（破線・一点鎖線）は、
// 線の初めからの長さを画面の画素の長さにして、模様の 1 周期の中の位置で、描く所と描かない所を分ける

struct PartLineUniforms {
    view_proj: mat4x4<f32>,
    color: vec4<f32>,
    // 点をカメラの側へ寄せる距離（表示の座標の長さ。面の三角形と線の離れの上限）
    depth_offset: f32,
    // 表示の座標の長さ 1 の、クリップ座標の w が 1 の所での画面の画素の数
    pixels_per_unit: f32,
    // 模様の 1 周期の画素の数（0 なら実線）
    pattern_period: f32,
    _padding: f32,
    // 模様の 1 周期の、描く・描かない・描く・描かないの画素の数
    pattern: vec4<f32>,
}

@group(0) @binding(0)
var<uniform> uniforms: PartLineUniforms;

// メッシュごとの配置の変換（4×4 の行列の列。相似変換）
struct PlacementInput {
    @location(2) column0: vec4<f32>,
    @location(3) column1: vec4<f32>,
    @location(4) column2: vec4<f32>,
    @location(5) column3: vec4<f32>,
}

struct LineOutput {
    @builtin(position) position: vec4<f32>,
    // 線の初めからの長さ（画面の画素）
    @location(0) pixels: f32,
}

// 行列 `m` の行 `r` の、初めの 3 成分
fn row3(m: mat4x4<f32>, r: i32) -> vec3<f32> {
    return vec3<f32>(m[0][r], m[1][r], m[2][r]);
}

@vertex
fn vs_line(
    @location(0) position: vec3<f32>,
    @location(1) distance: f32,
    placement: PlacementInput,
) -> LineOutput {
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
    var output: LineOutput;
    output.position = uniforms.view_proj * vec4<f32>(world.xyz + toward_camera * uniforms.depth_offset, 1.0);
    // 配置の倍率を掛けた長さを、その点の奥行きでの画素の数にする
    let scale = length(placement.column0.xyz);
    output.pixels = distance * scale * uniforms.pixels_per_unit / max(output.position.w, 1.0e-6);
    return output;
}

@fragment
fn fs_line(input: LineOutput) -> @location(0) vec4<f32> {
    if (uniforms.pattern_period > 0.0) {
        let t = input.pixels - floor(input.pixels / uniforms.pattern_period) * uniforms.pattern_period;
        let first = uniforms.pattern.x;
        let second = first + uniforms.pattern.y;
        let third = second + uniforms.pattern.z;
        if (!(t < first || (t >= second && t < third))) {
            discard;
        }
    }
    return uniforms.color;
}
