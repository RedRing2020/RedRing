// メッシュレンダリング用シェーダー
// 位置と法線を持つ頂点を処理し、ライティングを適用

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
}

// 法線を詰めた頂点（法線は八面体に写した 2 成分。-1〜1）
struct PackedVertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec2<f32>,
}

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) world_normal: vec3<f32>,
    @location(1) world_position: vec3<f32>,
}

struct Uniforms {
    view_proj: mat4x4<f32>,
    model: mat4x4<f32>,
    base_color: vec4<f32>,
}

@group(0) @binding(0)
var<uniform> uniforms: Uniforms;

// メッシュごとの配置の変換（4×4 の行列の列。相似変換）
struct PlacementInput {
    @location(2) column0: vec4<f32>,
    @location(3) column1: vec4<f32>,
    @location(4) column2: vec4<f32>,
    @location(5) column3: vec4<f32>,
}

// 頂点を、モデル行列 `model` でワールド座標に変換する
fn transform_vertex(input: VertexInput, model: mat4x4<f32>) -> VertexOutput {
    var out: VertexOutput;

    // モデル行列を適用してワールド座標に変換
    let world_position = model * vec4<f32>(input.position, 1.0);
    out.world_position = world_position.xyz;

    // ビュー・プロジェクション行列を適用
    out.clip_position = uniforms.view_proj * world_position;

    // 法線をワールド座標に変換（回転と一様な拡大のみ。長さはフラグメントで正規化する）
    out.world_normal = (model * vec4<f32>(input.normal, 0.0)).xyz;

    return out;
}

// 八面体に写した法線 `packed` を、3 成分の単位ベクトルに戻す
fn unpack_normal(packed: vec2<f32>) -> vec3<f32> {
    let z = 1.0 - abs(packed.x) - abs(packed.y);
    // 下の半分（z < 0）は、四隅に折り返した分を戻す
    let t = max(-z, 0.0);
    let xy = packed + select(vec2<f32>(t), vec2<f32>(-t), packed >= vec2<f32>(0.0));
    return normalize(vec3<f32>(xy, z));
}

@vertex
fn vs_main(input: VertexInput) -> VertexOutput {
    return transform_vertex(input, uniforms.model);
}

// 法線を詰めた頂点に、配置の変換を当ててから、モデル行列を適用する（同じ三角形を、配置を変えて描く）
@vertex
fn vs_placed(packed: PackedVertexInput, placement: PlacementInput) -> VertexOutput {
    var input: VertexInput;
    input.position = packed.position;
    input.normal = unpack_normal(packed.normal);
    let placement_matrix = mat4x4<f32>(
        placement.column0,
        placement.column1,
        placement.column2,
        placement.column3,
    );
    return transform_vertex(input, uniforms.model * placement_matrix);
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    // 法線を正規化
    let normal = normalize(input.world_normal);

    // シンプルな拡散ライティング（固定ライト方向）
    let light_dir = normalize(vec3<f32>(1.0, 1.0, 1.0));
    let diffuse = max(dot(normal, light_dir), 0.1); // 最小値0.1でアンビエント効果

    // 基本マテリアルカラー（CPU側から設定）
    let base_color = uniforms.base_color.xyz;

    // 最終カラー
    let final_color = base_color * diffuse;

    return vec4<f32>(final_color, uniforms.base_color.w);
}
