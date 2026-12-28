//! モデルファイルの区画の中身のバイトの並び（`MSEQ`・`SHEL` は版 3、`INFO` は版 2、ほかの区画は版 1）
//!
//! 数値はすべてリトルエンディアン。文字列は長さ `u32` と UTF-8 のバイト列、有無は `u8`（0: なし、1: あり）、
//! ID と改訂の鍵は UUID の 16 バイト、時刻は UNIX 時刻の秒 `i64` とナノ秒 `u32` で表す。
//!
//! - `INFO`: 空間モデルの ID、保存したプログラムの版（文字列）、保存した時刻（UNIX 時刻のミリ秒 `u64`）、モデルの
//!   許容誤差（mm。`f64`。版 2 から。正の有限の値）。版 1 の区画は、モデルの許容誤差がないもの
//! - `FACE`: 面の数 `u32` と、面ごとに
//!   - エンティティの ID・面の ID
//!   - 形状: 種類 `u8`（1: 三角形メッシュ、2: NURBS 曲面）と、`geo_io::binary_geometry` の形状
//!   - 表示の属性: 色 `f32`×4、線の種類 `u8`（1: 実線、2: 破線、3: 点線、4: 一点鎖線、5: 二点鎖線、6: 隠れ線）、
//!     線の太さ `f32`、レイヤー（文字列）、見えるか `u8`
//!   - 属性: 数 `u32` と、属性ごとにコード `i32`・値の種類 `u8`（1: 文字列、2: 整数 `i64`、3: 実数 `f64`、
//!     4: 真偽 `u8`、5: 色 `f32`×4、6: バイト列（長さ `u32` とバイト））と値。コードの小さい順に並べる
//!   - メタデータ: 名前（有無と文字列）、説明（有無と文字列）、タグ（数 `u32` と文字列）、作った時刻・変えた時刻、
//!     そのほかの項目（数 `u32` と、名前と値の文字列。名前の順に並べる）
//! - `SHEL`（シェルがなければ書かない）: B-rep の表の数 `u32` と表、シェルの数 `u32` とシェル
//!   - B-rep の表: 全体の許容誤差 `f64`、頂点の数 `u32` と頂点ごとに点 `f64`×3・許容誤差 `f64`、稜線の数 `u32` と
//!     稜線ごとに曲線の種類 `u8`（1: 直線、2: 円、3: 楕円、4: NURBS 曲線）と `geo_io::binary_geometry` の曲線・区間
//!     `f64`×2・始点と終点の頂点の番号 `u32`×2・許容誤差 `f64`、面の数 `u32` と面ごとに曲面の種類 `u8`（1: 平面、
//!     2: 円柱、3: 円錐、4: 球、5: トーラス、6: NURBS 曲面、7: 押し出しの面（版 2 から）、8: 回転の面（版 3 から））と
//!     曲面（NURBS 曲面は、曲面と周期の印 `u8`（0: なし、1: u、2: v。版 3 から）。押し出しの面は、稜線と同じ曲線の
//!     種類 `u8` と曲線・押し出しのベクトル `f64`×3・u の周期の印 `u8`（0: なし、1: 元の NURBS 曲線の定義域の長さの
//!     周期。版 3 から）。回転の面は、稜線と同じ曲線の種類 `u8` と曲線・軸の点 `f64`×3・軸の向き `f64`×3・v の周期の
//!     印 `u8`（0: なし、1: 元の NURBS 曲線の定義域の長さの周期））・
//!     向き `u8`（1: 曲面の法線と同じ）・ループの数 `u32` とループごとに稜線の使用の数 `u32` と使用（稜線の番号
//!     `u32`・稜線の向きに沿うか `u8`）、シェルの数 `u32` とシェルごとに面の数 `u32` と面の番号 `u32`、立体の数
//!     `u32` と立体ごとにシェルの数 `u32` とシェルの番号 `u32`。番号は表の中の位置。版 1 の区画は、並びが同じで、
//!     押し出しの面がないもの。版 1・2 の区画は、周期の印と回転の面がないもの（周期のない曲面として読む）
//!   - シェル: エンティティの ID、B-rep の表の番号 `u32`（同じ表を持つシェルは同じ表を指す）、配置（有無と、4×4 の
//!     行列の `f64`×16。行の順。配置のあるシェルはルートの形状のシェル、ないシェルは定義のシェル（`INST` の中の
//!     定義が番号で指す））、面の数 `u32` と面の ID（B-rep の面の順）、元の要素（有無と、ファイルの名前（文字列）・
//!     出現の数 `u32` と出現のエンティティの番号 `u64`・面の数 `u32` と元の面のエンティティの番号 `u64`）、
//!     表示の属性・属性・メタデータ（`FACE` と同じ）。版 1・2 の区画は、配置の有無がなく、すべてのシェルが配置を
//!     持つもの（ルートの形状のシェルとして読む）
//! - `INST`（製品構造がなければ書かない）: 中の定義の数 `u32` と、定義ごとに定義の ID・名前（文字列）・シェルの数
//!   `u32` とシェルの番号 `u32`（区画 `SHEL` のシェルの順の位置）・元の要素（有無と、ファイルの名前（文字列）・製品の
//!   定義のエンティティの番号 `u64`）、外の定義の数 `u32`（今の版では 0）、出現の数 `u32` と、出現ごとに出現の ID・
//!   定義の ID・親の定義（有無と定義の ID。ない出現は根の出現）・配置（子の定義の座標から親の定義の座標への 4×4 の
//!   行列の `f64`×16。行の順）・名前（文字列）・元の要素（有無と、出現のエンティティの番号 `u64`）。同じ親の出現は、
//!   親の中の順に並べる
//! - `MSEQ`: 加工手順の数 `u32` と、手順ごとに
//!   - 加工手順の ID、名前（文字列）、加工の対象（数 `u32` と面の参照。面の参照は、道筋の出現の数 `u32` と出現の
//!     ID（根の出現から）・面の ID（版 3 から。版 1・2 の区画は、面の ID だけで、道筋のない参照として読む））
//!   - 素材: 余裕（−X・+X・−Y・+Y・底・上の `f64`×6）、精度 `f64`
//!   - 加工工程の数 `u32` と、工程ごとに、加工工程の ID・改訂の番号 `u32`（1 以上）・改訂の鍵と中身
//!     - 名前（文字列）、加工の段階 `u8`（1: 荒、2: 中、3: 仕上げ）
//!     - 工具を選んだツールライブラリの項目（版 2 から）: 有無と、ツールライブラリの ID・ツールセットの ID・
//!       ツールセットの名前（文字列）。版 1 の区画は、すべての工程を項目なしとして読む
//!     - 加工の種類 `u8`（1: 走査線）と条件: ピックフィード・送り `f64`、工具の移動範囲 `u8`（1: 工具の半径だけ
//!       広げる、2: 形状の範囲）、送り方 `u8`（1: ダウンカット、2: アップカット、3: ジグザグ）、走査線の角度 `f64`
//!     - 工具: ツールライブラリのファイルの工具と同じ並び（`tool_library::write_tool`）
//!     - 加工領域（有無と、長方形の最小・最大の XY の `f64`×4）、精度プロファイル `u8`（1: 大物プレス荒、
//!       2: 小物金型仕上げ）
//! - `NSET`（必須でない）: 計算の条件を設定していない加工工程の数 `u32` と、その加工工程の ID（なければ、すべての
//!   工程を設定した工程とする）
//! - `VIEW`（必須でない。隠した出現の道筋がなければ書かない）: 隠した出現の道筋の数 `u32` と、道筋ごとに出現の数
//!   `u32`（1 以上、道筋の深さの上限以下）と出現の ID（根の出現から）。同じ道筋は 2 回書かない
//! - `CLDT`（必須でない）: 取り込んだ CL の数 `u32` と、CL ごとに、もとにした加工工程の ID・取り込んだときの改訂の番号
//!   `u32`（1 以上）・改訂の鍵・CL の編集の番号 `u32`（0 は編集していない）・CL（ツールパスの成果物のバイト列の長さ
//!   `u64` とバイト列）

use std::collections::{HashMap, HashSet};
use std::num::NonZeroU32;
use std::sync::Arc;

use analysis::linalg::matrix::Matrix4x4;

use cam_core::{
    MachiningBoundary, MachiningStage, OperationSpec, RectangleBoundary, ScanlineCutDirection,
    ScanlineParams, ScanlineToolRange, StockMargins, ToleranceProfile,
};
use geo_entity::{
    AttributeCode, AttributeValue, Attributes, DisplayAttributes, EntityId, FaceId, FaceReference,
    Metadata, OccurrenceId, StrokePattern,
};
use geo_io::binary_geometry::{
    BinaryGeometryError, read_circle, read_cone, read_cylinder, read_ellipse, read_line,
    read_nurbs_curve, read_nurbs_surface, read_plane, read_sphere, read_torus, read_triangle_mesh,
    write_circle, write_cone, write_cylinder, write_ellipse, write_line, write_nurbs_curve,
    write_nurbs_surface, write_plane, write_sphere, write_torus, write_triangle_mesh,
};
use geo_shapes::{CurveRef, ExtrusionSurface3D, RevolutionSurface3D, SurfaceRef};
use geo_topology::{BrepRecords, EdgeRecord, FaceRecord, Point3D, Vector3D, VertexRecord};
use uuid::Uuid;

use super::{SpaceModelFileError, SpaceModelSaveInfo};
use crate::binary_section::{ByteReader, ByteWriter, FieldError};
use crate::imported_toolpath::ImportedToolpathRecord;
use crate::machining_sequence::{
    MachiningOperationAttributes, MachiningOperationConditions, MachiningOperationContent,
    MachiningOperationId, MachiningOperationRecord, MachiningRevisionKey, MachiningSequenceId,
    MachiningSequenceRecord, MachiningStock, ToolLibraryId, ToolSetId, ToolSetReference,
};
use crate::model_tolerance::ModelTolerance;
use crate::product_shape::{
    Brep, MAX_OCCURRENCE_DEPTH, OccurrenceRecord, PartDefinitionId, PartDefinitionRecord,
    PartDefinitionSource, ProductFaceGeometry, ProductFaceRecord, ProductShellRecord,
    ProductStructureRecord, ShellSource, SimilarityTransform3D, geometry_tolerances,
};
use crate::tool_library::{read_tool, write_tool};

fn geometry_write_error(error: BinaryGeometryError) -> SpaceModelFileError {
    SpaceModelFileError::Format(match error {
        BinaryGeometryError::LengthOverflow(field) => {
            cam_core::BinaryFormatError::LengthOverflow(field)
        }
        BinaryGeometryError::InvalidValue(field) => {
            cam_core::BinaryFormatError::InvalidPayload(field)
        }
        BinaryGeometryError::UnexpectedEnd => {
            cam_core::BinaryFormatError::InvalidPayload("geometry")
        }
    })
}

// ---- INFO ----

pub(super) fn write_info(
    id: Uuid,
    tolerance: ModelTolerance,
    info: &SpaceModelSaveInfo,
) -> Result<Vec<u8>, SpaceModelFileError> {
    let mut out = ByteWriter::default();
    out.uuid(id);
    out.string(&info.program_version, "info.program_version")?;
    out.u64(info.saved_at_ms);
    out.f64(tolerance.value());
    Ok(out.into_bytes())
}

/// 版 `version` の区画 `INFO` を読む（版 1 の区画は、モデルの許容誤差を既定の値にする）
pub(super) fn read_info(
    bytes: &[u8],
    version: u16,
) -> Result<(Uuid, ModelTolerance, SpaceModelSaveInfo), FieldError> {
    let mut cursor = ByteReader::new(bytes);
    let id = cursor.uuid()?;
    let program_version = cursor.string("info.program_version")?;
    let saved_at_ms = cursor.u64()?;
    let tolerance = if version >= 2 {
        ModelTolerance::new(cursor.f64()?).ok_or("info.tolerance")?
    } else {
        ModelTolerance::DEFAULT
    };
    cursor.finish()?;
    Ok((
        id,
        tolerance,
        SpaceModelSaveInfo {
            program_version,
            saved_at_ms,
        },
    ))
}

// ---- FACE ----

const GEOMETRY_TRIANGLE_MESH: u8 = 1;
const GEOMETRY_NURBS_SURFACE: u8 = 2;

pub(super) fn write_faces(faces: &[ProductFaceRecord]) -> Result<Vec<u8>, SpaceModelFileError> {
    let mut out = ByteWriter::default();
    out.count(faces.len(), "faces")?;
    for face in faces {
        out.uuid(face.entity_id.as_uuid());
        out.uuid(face.face_id.as_uuid());
        match face.geometry.as_ref() {
            ProductFaceGeometry::Mesh(mesh) => {
                out.u8(GEOMETRY_TRIANGLE_MESH);
                write_triangle_mesh(&mut out.0, mesh).map_err(geometry_write_error)?;
            }
            ProductFaceGeometry::Surface(surface) => {
                // 区画 FACE は周期の印を持たないので、周期のある曲面は書かない（読み戻すと周期が消える）
                if surface.periods() != (None, None) {
                    return Err(SpaceModelFileError::Format(
                        cam_core::BinaryFormatError::InvalidPayload("face.surface.period"),
                    ));
                }
                out.u8(GEOMETRY_NURBS_SURFACE);
                write_nurbs_surface(&mut out.0, surface).map_err(geometry_write_error)?;
            }
        }
        write_display(&mut out, &face.display)?;
        write_attributes(&mut out, &face.attributes)?;
        write_metadata(&mut out, &face.metadata)?;
    }
    Ok(out.into_bytes())
}

pub(super) fn read_faces(bytes: &[u8]) -> Result<Vec<ProductFaceRecord>, FieldError> {
    let mut cursor = ByteReader::new(bytes);
    // 面 1 つは、ID・形状の種類・表示の属性・属性の数・メタデータだけで 100 バイト以上
    let count = cursor.count(100).map_err(|_| "faces")?;
    let mut faces = Vec::with_capacity(count);
    for _ in 0..count {
        let entity_id = EntityId::from_uuid(cursor.uuid()?);
        let face_id = FaceId::from_uuid(cursor.uuid()?);
        let geometry = match cursor.u8()? {
            GEOMETRY_TRIANGLE_MESH => {
                ProductFaceGeometry::Mesh(cursor.geometry(read_triangle_mesh)?)
            }
            GEOMETRY_NURBS_SURFACE => {
                ProductFaceGeometry::Surface(cursor.geometry(read_nurbs_surface)?)
            }
            _ => return Err("face.geometry"),
        };
        faces.push(ProductFaceRecord {
            entity_id,
            face_id,
            geometry: Arc::new(geometry),
            display: read_display(&mut cursor)?,
            attributes: read_attributes(&mut cursor)?,
            metadata: read_metadata(&mut cursor)?,
        });
    }
    cursor.finish()?;
    Ok(faces)
}

fn write_display(
    out: &mut ByteWriter,
    display: &DisplayAttributes,
) -> Result<(), SpaceModelFileError> {
    for value in display.color {
        out.f32(value);
    }
    out.u8(match display.line_style {
        StrokePattern::Solid => 1,
        StrokePattern::Dashed => 2,
        StrokePattern::Dotted => 3,
        StrokePattern::DashDot => 4,
        StrokePattern::DashDotDot => 5,
        StrokePattern::Hidden => 6,
    });
    out.f32(display.line_width);
    out.string(&display.layer, "display.layer")?;
    out.bool(display.visible);
    Ok(())
}

fn read_display(cursor: &mut ByteReader<'_>) -> Result<DisplayAttributes, FieldError> {
    let color = [cursor.f32()?, cursor.f32()?, cursor.f32()?, cursor.f32()?];
    let line_style = match cursor.u8()? {
        1 => StrokePattern::Solid,
        2 => StrokePattern::Dashed,
        3 => StrokePattern::Dotted,
        4 => StrokePattern::DashDot,
        5 => StrokePattern::DashDotDot,
        6 => StrokePattern::Hidden,
        _ => return Err("display.line_style"),
    };
    Ok(DisplayAttributes {
        color,
        line_style,
        line_width: cursor.f32()?,
        layer: cursor.string("display.layer")?,
        visible: cursor.bool("display.visible")?,
    })
}

fn write_attributes(
    out: &mut ByteWriter,
    attributes: &Attributes,
) -> Result<(), SpaceModelFileError> {
    let mut entries: Vec<_> = attributes.iter().collect();
    entries.sort_by_key(|(code, _)| *code);
    out.count(entries.len(), "attributes")?;
    for (code, value) in entries {
        out.i32(code.raw());
        match value {
            AttributeValue::String(text) => {
                out.u8(1);
                out.string(text, "attribute.string")?;
            }
            AttributeValue::Integer(value) => {
                out.u8(2);
                out.i64(*value);
            }
            AttributeValue::Float(value) => {
                out.u8(3);
                out.f64(*value);
            }
            AttributeValue::Boolean(value) => {
                out.u8(4);
                out.bool(*value);
            }
            AttributeValue::Color(color) => {
                out.u8(5);
                for value in color {
                    out.f32(*value);
                }
            }
            AttributeValue::Binary(bytes) => {
                out.u8(6);
                out.count(bytes.len(), "attribute.binary")?;
                out.bytes(bytes);
            }
        }
    }
    Ok(())
}

fn read_attributes(cursor: &mut ByteReader<'_>) -> Result<Attributes, FieldError> {
    // 属性 1 つは、コードと値の種類と最も短い値（真偽）で 6 バイト以上
    let count = cursor.count(6).map_err(|_| "attributes")?;
    let mut attributes = Attributes::new();
    for _ in 0..count {
        let code = AttributeCode::try_new(cursor.i32()?).map_err(|_| "attribute.code")?;
        let value = match cursor.u8()? {
            1 => AttributeValue::String(cursor.string("attribute.string")?),
            2 => AttributeValue::Integer(cursor.i64()?),
            3 => AttributeValue::Float(cursor.f64()?),
            4 => AttributeValue::Boolean(cursor.bool("attribute.boolean")?),
            5 => {
                AttributeValue::Color([cursor.f32()?, cursor.f32()?, cursor.f32()?, cursor.f32()?])
            }
            6 => {
                let length = cursor.count(1).map_err(|_| "attribute.binary")?;
                AttributeValue::Binary(cursor.take(length)?.to_vec())
            }
            _ => return Err("attribute.kind"),
        };
        if attributes.contains(code) {
            return Err("attribute.duplicate");
        }
        // システムの属性は、定義にあるコードと値の種類だけを受け入れる
        attributes.set(code, value).map_err(|_| "attribute.value")?;
    }
    Ok(attributes)
}

fn write_metadata(out: &mut ByteWriter, metadata: &Metadata) -> Result<(), SpaceModelFileError> {
    out.optional_string(metadata.name.as_deref(), "metadata.name")?;
    out.optional_string(metadata.description.as_deref(), "metadata.description")?;
    out.count(metadata.tags.len(), "metadata.tags")?;
    for tag in &metadata.tags {
        out.string(tag, "metadata.tag")?;
    }
    out.time(metadata.created_at);
    out.time(metadata.modified_at);
    let mut custom: Vec<_> = metadata.custom.iter().collect();
    custom.sort();
    out.count(custom.len(), "metadata.custom")?;
    for (key, value) in custom {
        out.string(key, "metadata.custom.key")?;
        out.string(value, "metadata.custom.value")?;
    }
    Ok(())
}

fn read_metadata(cursor: &mut ByteReader<'_>) -> Result<Metadata, FieldError> {
    let name = cursor.optional_string("metadata.name")?;
    let description = cursor.optional_string("metadata.description")?;
    let tag_count = cursor.count(4).map_err(|_| "metadata.tags")?;
    let mut tags = Vec::with_capacity(tag_count);
    for _ in 0..tag_count {
        tags.push(cursor.string("metadata.tag")?);
    }
    let created_at = cursor.time("metadata.created_at")?;
    let modified_at = cursor.time("metadata.modified_at")?;
    let custom_count = cursor.count(8).map_err(|_| "metadata.custom")?;
    let mut custom = std::collections::HashMap::with_capacity(custom_count);
    for _ in 0..custom_count {
        let key = cursor.string("metadata.custom.key")?;
        let value = cursor.string("metadata.custom.value")?;
        if custom.insert(key, value).is_some() {
            return Err("metadata.custom.duplicate");
        }
    }
    Ok(Metadata {
        name,
        description,
        tags,
        created_at,
        modified_at,
        custom,
    })
}

// ---- NSET ----

/// 計算の条件を設定していない加工工程の ID（`NSET`）を書く
pub(super) fn write_operations_not_set(
    operations: &[MachiningOperationId],
) -> Result<Vec<u8>, SpaceModelFileError> {
    let mut out = ByteWriter::default();
    out.count(operations.len(), "operations_not_set")?;
    for operation in operations {
        out.uuid(operation.as_uuid());
    }
    Ok(out.into_bytes())
}

/// 計算の条件を設定していない加工工程の ID（`NSET`）を読む
pub(super) fn read_operations_not_set(
    bytes: &[u8],
) -> Result<Vec<MachiningOperationId>, FieldError> {
    let mut cursor = ByteReader::new(bytes);
    let count = cursor.count(16).map_err(|_| "operations_not_set")?;
    let mut operations = Vec::with_capacity(count);
    for _ in 0..count {
        operations.push(MachiningOperationId::from_uuid(cursor.uuid()?));
    }
    cursor.finish()?;
    Ok(operations)
}

// ---- VIEW ----

/// 隠した出現の道筋（`VIEW`）を書く
pub(super) fn write_view(
    hidden_paths: &[Vec<OccurrenceId>],
) -> Result<Vec<u8>, SpaceModelFileError> {
    let mut out = ByteWriter::default();
    out.count(hidden_paths.len(), "view.hidden_paths")?;
    for path in hidden_paths {
        out.count(path.len(), "view.hidden_path")?;
        for occurrence in path {
            out.uuid(occurrence.as_uuid());
        }
    }
    Ok(out.into_bytes())
}

/// 隠した出現の道筋（`VIEW`）を読む（出現のない道筋・深さの上限を超える道筋・重なった道筋は誤り）
pub(super) fn read_view(bytes: &[u8]) -> Result<Vec<Vec<OccurrenceId>>, FieldError> {
    let mut cursor = ByteReader::new(bytes);
    let count = cursor.count(4).map_err(|_| "view.hidden_paths")?;
    let mut paths = Vec::with_capacity(count);
    let mut seen = HashSet::with_capacity(count);
    for _ in 0..count {
        let length = cursor.count(16).map_err(|_| "view.hidden_path")?;
        if !(1..=MAX_OCCURRENCE_DEPTH).contains(&length) {
            return Err("view.hidden_path");
        }
        let mut path = Vec::with_capacity(length);
        for _ in 0..length {
            path.push(OccurrenceId::from_uuid(cursor.uuid()?));
        }
        if !seen.insert(path.clone()) {
            return Err("view.hidden_path.duplicate");
        }
        paths.push(path);
    }
    cursor.finish()?;
    Ok(paths)
}

// ---- MSEQ ----

pub(super) fn write_sequences(
    sequences: &[MachiningSequenceRecord],
) -> Result<Vec<u8>, SpaceModelFileError> {
    let mut out = ByteWriter::default();
    out.count(sequences.len(), "sequences")?;
    for sequence in sequences {
        out.uuid(sequence.id.as_uuid());
        out.string(&sequence.name, "sequence.name")?;
        out.count(sequence.target_faces.len(), "sequence.target_faces")?;
        for face in &sequence.target_faces {
            out.count(face.path().len(), "sequence.target_faces.path")?;
            for occurrence in face.path() {
                out.uuid(occurrence.as_uuid());
            }
            out.uuid(face.face_id().as_uuid());
        }
        let margins = sequence.stock.margins;
        for value in [
            margins.minus_x,
            margins.plus_x,
            margins.minus_y,
            margins.plus_y,
            margins.bottom,
            margins.top,
            sequence.stock.precision,
        ] {
            out.f64(value);
        }
        out.count(sequence.operations.len(), "sequence.operations")?;
        for operation in &sequence.operations {
            out.uuid(operation.id.as_uuid());
            out.u32(operation.revision.get());
            out.uuid(operation.revision_key.as_uuid());
            write_content(&mut out, &operation.content)?;
        }
    }
    Ok(out.into_bytes())
}

/// 加工の対象を面の参照（道筋と面の ID）で書く区画 `MSEQ` の版
const SEQUENCE_FACE_REFERENCE_VERSION: u16 = 3;

/// 版 `version` の区画 `MSEQ` の中身 `bytes` を読む（版 1・2 の区画の加工の対象は、道筋のない参照として読む）
pub(super) fn read_sequences(
    bytes: &[u8],
    version: u16,
) -> Result<Vec<MachiningSequenceRecord>, FieldError> {
    let mut cursor = ByteReader::new(bytes);
    // 手順 1 つは、ID・名前の長さ・加工の対象の数・素材・工程の数だけで 84 バイト以上
    let count = cursor.count(84).map_err(|_| "sequences")?;
    let mut sequences = Vec::with_capacity(count);
    for _ in 0..count {
        let id = MachiningSequenceId::from_uuid(cursor.uuid()?);
        let name = cursor.string("sequence.name")?;
        // 版 3 から、面の参照は道筋の出現の数と、面の ID で 20 バイト以上
        let face_len = if version >= SEQUENCE_FACE_REFERENCE_VERSION {
            20
        } else {
            16
        };
        let face_count = cursor
            .count(face_len)
            .map_err(|_| "sequence.target_faces")?;
        let mut target_faces = Vec::with_capacity(face_count);
        for _ in 0..face_count {
            let path = if version >= SEQUENCE_FACE_REFERENCE_VERSION {
                let length = cursor.count(16).map_err(|_| "sequence.target_faces.path")?;
                let mut path = Vec::with_capacity(length);
                for _ in 0..length {
                    path.push(OccurrenceId::from_uuid(cursor.uuid()?));
                }
                path
            } else {
                Vec::new()
            };
            target_faces.push(FaceReference::new(path, FaceId::from_uuid(cursor.uuid()?)));
        }
        let margins = StockMargins {
            minus_x: cursor.f64()?,
            plus_x: cursor.f64()?,
            minus_y: cursor.f64()?,
            plus_y: cursor.f64()?,
            bottom: cursor.f64()?,
            top: cursor.f64()?,
        };
        let stock = MachiningStock {
            margins,
            precision: cursor.f64()?,
        };
        // 工程 1 つは、ID・改訂の番号・改訂の鍵だけで 36 バイト以上
        let operation_count = cursor.count(36).map_err(|_| "sequence.operations")?;
        let mut operations = Vec::with_capacity(operation_count);
        for _ in 0..operation_count {
            let operation_id = MachiningOperationId::from_uuid(cursor.uuid()?);
            let revision = NonZeroU32::new(cursor.u32()?).ok_or("operation.revision")?;
            let revision_key = MachiningRevisionKey::from_uuid(cursor.uuid()?);
            // 計算の条件を設定していない工程は、別の区画（`NSET`）で表す。なければ設定した工程
            operations.push(MachiningOperationRecord {
                id: operation_id,
                content: read_content(&mut cursor, version)?,
                revision,
                revision_key,
                conditions_set: true,
            });
        }
        sequences.push(MachiningSequenceRecord {
            id,
            name,
            target_faces,
            stock,
            operations,
        });
    }
    cursor.finish()?;
    Ok(sequences)
}

fn write_content(
    out: &mut ByteWriter,
    content: &MachiningOperationContent,
) -> Result<(), SpaceModelFileError> {
    // 保存の形は、名前・加工の段階・ツールライブラリの項目・加工の種類と条件・工具・加工領域・精度の順。
    // 組の中まで分解し、項目を足したときに書き忘れをコンパイルで気づけるようにする
    let MachiningOperationContent {
        attributes:
            MachiningOperationAttributes {
                name,
                stage,
                toolset,
            },
        conditions:
            MachiningOperationConditions {
                spec,
                tool,
                boundary,
                tolerance_profile,
            },
    } = content;
    out.string(name, "operation.name")?;
    out.u8(match stage {
        MachiningStage::Rough => 1,
        MachiningStage::SemiFinish => 2,
        MachiningStage::Finish => 3,
    });
    match toolset {
        None => out.u8(0),
        Some(ToolSetReference {
            library,
            toolset,
            name,
        }) => {
            out.u8(1);
            out.uuid(library.as_uuid());
            out.uuid(toolset.as_uuid());
            out.string(name, "operation.toolset.name")?;
        }
    }
    let OperationSpec::Scanline(scanline) = spec;
    out.u8(1);
    out.f64(scanline.stepover);
    out.f64(scanline.feed_rate);
    out.u8(match scanline.tool_range {
        ScanlineToolRange::ExtendByToolRadius => 1,
        ScanlineToolRange::GeometryExtent => 2,
    });
    out.u8(match scanline.cut_direction {
        ScanlineCutDirection::DownCut => 1,
        ScanlineCutDirection::UpCut => 2,
        ScanlineCutDirection::ZigZag => 3,
    });
    out.f64(scanline.angle_degrees);
    write_tool(out, tool)?;
    match boundary {
        None => out.u8(0),
        Some(MachiningBoundary::Rectangle(rectangle)) => {
            out.u8(1);
            for value in [
                rectangle.rect_min[0],
                rectangle.rect_min[1],
                rectangle.rect_max[0],
                rectangle.rect_max[1],
            ] {
                out.f64(value);
            }
        }
    }
    out.u8(match tolerance_profile {
        ToleranceProfile::PressRough => 1,
        ToleranceProfile::MoldFinish => 2,
    });
    Ok(())
}

/// 版 `version` の区画 `MSEQ` の、加工工程の中身を読む
fn read_content(
    cursor: &mut ByteReader<'_>,
    version: u16,
) -> Result<MachiningOperationContent, FieldError> {
    let name = cursor.string("operation.name")?;
    let stage = match cursor.u8()? {
        1 => MachiningStage::Rough,
        2 => MachiningStage::SemiFinish,
        3 => MachiningStage::Finish,
        _ => return Err("operation.stage"),
    };
    // 版 1 は、ツールライブラリの項目を持たない
    let toolset = match if version >= 2 { cursor.u8()? } else { 0 } {
        0 => None,
        1 => Some(ToolSetReference {
            library: ToolLibraryId::from_uuid(cursor.uuid()?),
            toolset: ToolSetId::from_uuid(cursor.uuid()?),
            name: cursor.string("operation.toolset.name")?,
        }),
        _ => return Err("operation.toolset"),
    };
    if cursor.u8()? != 1 {
        return Err("operation.kind");
    }
    let stepover = cursor.f64()?;
    let feed_rate = cursor.f64()?;
    let tool_range = match cursor.u8()? {
        1 => ScanlineToolRange::ExtendByToolRadius,
        2 => ScanlineToolRange::GeometryExtent,
        _ => return Err("operation.tool_range"),
    };
    let cut_direction = match cursor.u8()? {
        1 => ScanlineCutDirection::DownCut,
        2 => ScanlineCutDirection::UpCut,
        3 => ScanlineCutDirection::ZigZag,
        _ => return Err("operation.cut_direction"),
    };
    let angle_degrees = cursor.f64()?;
    let tool = read_tool(cursor)?;
    let boundary = match cursor.u8()? {
        0 => None,
        1 => Some(MachiningBoundary::Rectangle(RectangleBoundary {
            rect_min: [cursor.f64()?, cursor.f64()?],
            rect_max: [cursor.f64()?, cursor.f64()?],
        })),
        _ => return Err("operation.boundary"),
    };
    let tolerance_profile = match cursor.u8()? {
        1 => ToleranceProfile::PressRough,
        2 => ToleranceProfile::MoldFinish,
        _ => return Err("operation.tolerance_profile"),
    };
    Ok(MachiningOperationContent {
        attributes: MachiningOperationAttributes {
            name,
            stage,
            toolset,
        },
        conditions: MachiningOperationConditions {
            spec: OperationSpec::Scanline(ScanlineParams {
                stepover,
                feed_rate,
                tool_range,
                cut_direction,
                angle_degrees,
            }),
            tool,
            boundary,
            tolerance_profile,
        },
    })
}

// ---- CLDT ----

pub(super) fn write_toolpaths(
    toolpaths: &[ImportedToolpathRecord],
) -> Result<Vec<u8>, SpaceModelFileError> {
    let mut out = ByteWriter::default();
    out.count(toolpaths.len(), "toolpaths")?;
    for toolpath in toolpaths {
        out.uuid(toolpath.operation.as_uuid());
        out.u32(toolpath.revision.get());
        out.uuid(toolpath.revision_key.as_uuid());
        out.u32(toolpath.edit_number);
        out.u64(toolpath.artifact.len() as u64);
        out.bytes(&toolpath.artifact);
    }
    Ok(out.into_bytes())
}

pub(super) fn read_toolpaths(bytes: &[u8]) -> Result<Vec<ImportedToolpathRecord>, FieldError> {
    let mut cursor = ByteReader::new(bytes);
    // CL 1 つは、ID・改訂の番号・改訂の鍵・編集の番号・長さだけで 48 バイト
    let count = cursor.count(48).map_err(|_| "toolpaths")?;
    let mut toolpaths = Vec::with_capacity(count);
    for _ in 0..count {
        let operation = MachiningOperationId::from_uuid(cursor.uuid()?);
        let revision = NonZeroU32::new(cursor.u32()?).ok_or("toolpath.revision")?;
        let revision_key = MachiningRevisionKey::from_uuid(cursor.uuid()?);
        let edit_number = cursor.u32()?;
        let length = usize::try_from(cursor.u64()?).map_err(|_| "toolpath.artifact")?;
        let artifact = Arc::from(cursor.take(length)?);
        toolpaths.push(ImportedToolpathRecord {
            operation,
            revision,
            revision_key,
            edit_number,
            artifact,
        });
    }
    cursor.finish()?;
    Ok(toolpaths)
}

// ---- SHEL ----

const CURVE_LINE: u8 = 1;
const CURVE_CIRCLE: u8 = 2;
const CURVE_ELLIPSE: u8 = 3;
const CURVE_NURBS: u8 = 4;
const SURFACE_PLANE: u8 = 1;
const SURFACE_CYLINDER: u8 = 2;
const SURFACE_CONE: u8 = 3;
const SURFACE_SPHERE: u8 = 4;
const SURFACE_TORUS: u8 = 5;
const SURFACE_NURBS: u8 = 6;
const SURFACE_EXTRUSION: u8 = 7;
/// 押し出しの面を書く区画 `SHEL` の版
const SHELL_EXTRUSION_VERSION: u16 = 2;
/// シェルの配置の有無を書く（定義のシェルを持つ）区画 `SHEL` の版
const SHELL_DEFINITION_VERSION: u16 = 3;
/// NURBS 曲面の周期の印を書く区画 `SHEL` の版（版 3 を書くアプリを出す前に足したので、版 3 のまま）
const SHELL_NURBS_PERIOD_VERSION: u16 = 3;
/// NURBS 曲面の周期の印（周期なし・u に周期・v に周期）
const NURBS_PERIOD_NONE: u8 = 0;
const NURBS_PERIOD_U: u8 = 1;
const NURBS_PERIOD_V: u8 = 2;
/// 押し出しの面の u の周期の印を書く区画 `SHEL` の版（版 3 を書くアプリを出す前に足したので、版 3 のまま）
const SHELL_EXTRUSION_PERIOD_VERSION: u16 = 3;
/// 押し出しの面の u の周期の印（周期なし・元の NURBS 曲線の定義域の長さの周期）。円・楕円の押し出しの面は、
/// 曲線の型が周期を決めるので、いつも周期なしと書く
const EXTRUSION_PERIOD_NONE: u8 = 0;
const EXTRUSION_PERIOD_U: u8 = 1;
const SURFACE_REVOLUTION: u8 = 8;
/// 回転の面を書く区画 `SHEL` の版（版 3 を書くアプリを出す前に足したので、版 3 のまま）
const SHELL_REVOLUTION_VERSION: u16 = 3;
/// 回転の面の v の周期の印（周期なし・元の NURBS 曲線の定義域の長さの周期）。円・楕円の回転の面は、曲線の型が
/// 周期を決めるので、いつも周期なしと書く
const REVOLUTION_PERIOD_NONE: u8 = 0;
const REVOLUTION_PERIOD_V: u8 = 1;

/// 配置（4×4 の行列の `f64`×16。行の順）を書く
fn write_placement(out: &mut ByteWriter, placement: &SimilarityTransform3D<f64>) {
    for row in placement.to_matrix().rows() {
        for value in row {
            out.f64(value);
        }
    }
}

/// 配置を読む（`field` は、有限でない値・相似変換でない行列のときの理由）
fn read_placement(
    cursor: &mut ByteReader<'_>,
    field: FieldError,
) -> Result<SimilarityTransform3D<f64>, FieldError> {
    let mut matrix = Matrix4x4::zeros();
    for row in 0..4 {
        let values = [cursor.f64()?, cursor.f64()?, cursor.f64()?, cursor.f64()?];
        if values.iter().any(|value| !value.is_finite()) {
            return Err(field);
        }
        matrix.set_row(row, values);
    }
    SimilarityTransform3D::from_matrix(matrix).map_err(|_| field)
}

/// シェルの記録を書く（同じ B-rep の表を共有するシェルは、表を 1 回だけ書いて番号で指す）
pub(super) fn write_shells(shells: &[ProductShellRecord]) -> Result<Vec<u8>, SpaceModelFileError> {
    let mut breps: Vec<&Arc<Brep<f64>>> = Vec::new();
    let mut index_of: HashMap<*const Brep<f64>, usize> = HashMap::new();
    let mut brep_of = Vec::with_capacity(shells.len());
    for shell in shells {
        let index = *index_of.entry(Arc::as_ptr(&shell.brep)).or_insert_with(|| {
            breps.push(&shell.brep);
            breps.len() - 1
        });
        brep_of.push(index);
    }
    let mut out = ByteWriter::default();
    out.count(breps.len(), "breps")?;
    for brep in breps {
        write_brep(&mut out, &brep.records())?;
    }
    out.count(shells.len(), "shells")?;
    for (shell, brep) in shells.iter().zip(brep_of) {
        out.uuid(shell.entity_id.as_uuid());
        out.count(brep, "shell.brep")?;
        match &shell.placement {
            None => out.u8(0),
            Some(placement) => {
                out.u8(1);
                write_placement(&mut out, placement);
            }
        }
        out.count(shell.face_ids.len(), "shell.faces")?;
        for face in &shell.face_ids {
            out.uuid(face.as_uuid());
        }
        match &shell.source {
            None => out.u8(0),
            Some(source) => {
                out.u8(1);
                out.string(&source.file_name, "shell.source.file_name")?;
                out.count(source.occurrences.len(), "shell.source.occurrences")?;
                for &occurrence in &source.occurrences {
                    out.u64(occurrence);
                }
                out.count(source.faces.len(), "shell.source.faces")?;
                for &face in &source.faces {
                    out.u64(face);
                }
            }
        }
        write_display(&mut out, &shell.display)?;
        write_attributes(&mut out, &shell.attributes)?;
        write_metadata(&mut out, &shell.metadata)?;
    }
    Ok(out.into_bytes())
}

pub(super) fn write_brep(
    out: &mut ByteWriter,
    brep: &BrepRecords<f64>,
) -> Result<(), SpaceModelFileError> {
    out.f64(brep.tolerance);
    out.count(brep.vertices.len(), "brep.vertices")?;
    for vertex in &brep.vertices {
        out.f64(vertex.point.x());
        out.f64(vertex.point.y());
        out.f64(vertex.point.z());
        out.f64(vertex.tolerance);
    }
    out.count(brep.edges.len(), "brep.edges")?;
    for edge in &brep.edges {
        write_curve(out, &edge.curve)?;
        out.f64(edge.parameter_range.0);
        out.f64(edge.parameter_range.1);
        out.count(edge.start, "brep.edge.start")?;
        out.count(edge.end, "brep.edge.end")?;
        out.f64(edge.tolerance);
    }
    out.count(brep.faces.len(), "brep.faces")?;
    for face in &brep.faces {
        match &face.surface {
            SurfaceRef::Plane(plane) => {
                out.u8(SURFACE_PLANE);
                write_plane(&mut out.0, plane);
            }
            SurfaceRef::Cylinder(cylinder) => {
                out.u8(SURFACE_CYLINDER);
                write_cylinder(&mut out.0, cylinder);
            }
            SurfaceRef::Cone(cone) => {
                out.u8(SURFACE_CONE);
                write_cone(&mut out.0, cone);
            }
            SurfaceRef::Sphere(sphere) => {
                out.u8(SURFACE_SPHERE);
                write_sphere(&mut out.0, sphere);
            }
            SurfaceRef::Torus(torus) => {
                out.u8(SURFACE_TORUS);
                write_torus(&mut out.0, torus);
            }
            SurfaceRef::Nurbs(nurbs) => {
                out.u8(SURFACE_NURBS);
                write_nurbs_surface(&mut out.0, nurbs).map_err(geometry_write_error)?;
                out.u8(match nurbs.periods() {
                    (None, None) => NURBS_PERIOD_NONE,
                    (Some(_), None) => NURBS_PERIOD_U,
                    (None, Some(_)) => NURBS_PERIOD_V,
                    // 表を戻す処理が受けない（読み込みは、1 つの向きにだけ周期を持たせる）
                    (Some(_), Some(_)) => {
                        return Err(SpaceModelFileError::Format(
                            cam_core::BinaryFormatError::InvalidPayload("brep.face.surface.period"),
                        ));
                    }
                });
            }
            SurfaceRef::Extrusion(extrusion) => {
                out.u8(SURFACE_EXTRUSION);
                write_curve(out, extrusion.curve())?;
                let vector = extrusion.extrusion();
                out.f64(vector.x());
                out.f64(vector.y());
                out.f64(vector.z());
                let periodic = matches!(extrusion.curve(), CurveRef::Nurbs(_))
                    && extrusion.periods().0.is_some();
                out.u8(if periodic {
                    EXTRUSION_PERIOD_U
                } else {
                    EXTRUSION_PERIOD_NONE
                });
            }
            SurfaceRef::Revolution(revolution) => {
                out.u8(SURFACE_REVOLUTION);
                write_curve(out, revolution.curve())?;
                let (point, axis) = (revolution.axis_point(), revolution.axis().as_vector());
                for value in [
                    point.x(),
                    point.y(),
                    point.z(),
                    axis.x(),
                    axis.y(),
                    axis.z(),
                ] {
                    out.f64(value);
                }
                let periodic = matches!(revolution.curve(), CurveRef::Nurbs(_))
                    && revolution.periods().1.is_some();
                out.u8(if periodic {
                    REVOLUTION_PERIOD_V
                } else {
                    REVOLUTION_PERIOD_NONE
                });
            }
        }
        out.bool(face.same_sense);
        out.count(face.loops.len(), "brep.face.loops")?;
        for uses in &face.loops {
            out.count(uses.len(), "brep.loop.uses")?;
            for &(edge, forward) in uses {
                out.count(edge, "brep.use.edge")?;
                out.bool(forward);
            }
        }
    }
    for (groups, field) in [(&brep.shells, "brep.shells"), (&brep.solids, "brep.solids")] {
        out.count(groups.len(), field)?;
        for members in groups {
            out.count(members.len(), field)?;
            for &member in members {
                out.count(member, field)?;
            }
        }
    }
    Ok(())
}

/// 曲線の種類と曲線を書く
fn write_curve(out: &mut ByteWriter, curve: &CurveRef<f64>) -> Result<(), SpaceModelFileError> {
    match curve {
        CurveRef::Line(line) => {
            out.u8(CURVE_LINE);
            write_line(&mut out.0, line);
        }
        CurveRef::Circle(circle) => {
            out.u8(CURVE_CIRCLE);
            write_circle(&mut out.0, circle);
        }
        CurveRef::Ellipse(ellipse) => {
            out.u8(CURVE_ELLIPSE);
            write_ellipse(&mut out.0, ellipse);
        }
        CurveRef::Nurbs(nurbs) => {
            out.u8(CURVE_NURBS);
            write_nurbs_curve(&mut out.0, nurbs).map_err(geometry_write_error)?;
        }
    }
    Ok(())
}

/// 版 `version` の区画 `SHEL` の中身 `bytes` を読む
pub(super) fn read_shells(
    bytes: &[u8],
    version: u16,
) -> Result<Vec<ProductShellRecord>, FieldError> {
    let mut cursor = ByteReader::new(bytes);
    // B-rep の表 1 つは、許容誤差と要素の数だけで 28 バイト以上
    let brep_count = cursor.count(28).map_err(|_| "breps")?;
    let mut breps = Vec::with_capacity(brep_count);
    for _ in 0..brep_count {
        let records = read_brep(&mut cursor, version)?;
        // NURBS 曲面の周期は、STEP の読み込みが周期を決めたのと同じ許容誤差で確かめ直す
        let brep = Brep::from_records(records, &geometry_tolerances()).map_err(|_| "brep")?;
        // 保存する表なら必ず満たす性質（稜線の端と頂点の一致・ループのつながり）だけを確かめる。面の向きなどは、
        // 取り込んだ表で合わないことがあるため求めない
        let report = brep.validate();
        if !report.edges_off_vertices.is_empty() || !report.disconnected_loops.is_empty() {
            return Err("brep");
        }
        breps.push(Arc::new(brep));
    }
    // シェル 1 つは、ID・表の番号・配置・面の数・元の要素の有無・表示の属性などだけで 200 バイト以上（版 3 からは、
    // 配置のない定義のシェルがあり、88 バイト以上）
    let shell_len = if version >= SHELL_DEFINITION_VERSION {
        88
    } else {
        200
    };
    let count = cursor.count(shell_len).map_err(|_| "shells")?;
    let mut referenced = vec![false; breps.len()];
    let mut shells = Vec::with_capacity(count);
    for _ in 0..count {
        let entity_id = EntityId::from_uuid(cursor.uuid()?);
        let index = cursor.u32()? as usize;
        let brep = breps.get(index).cloned().ok_or("shell.brep")?;
        if let Some(flag) = referenced.get_mut(index) {
            *flag = true;
        }
        let placed = version < SHELL_DEFINITION_VERSION || cursor.bool("shell.placement")?;
        let placement = if placed {
            Some(read_placement(&mut cursor, "shell.placement")?)
        } else {
            None
        };
        let face_count = cursor.count(16).map_err(|_| "shell.faces")?;
        let mut face_ids = Vec::with_capacity(face_count);
        for _ in 0..face_count {
            face_ids.push(FaceId::from_uuid(cursor.uuid()?));
        }
        let source = if cursor.bool("shell.source")? {
            let file_name = cursor.string("shell.source.file_name")?;
            let occurrences = read_u64_list(&mut cursor, "shell.source.occurrences")?;
            let faces = read_u64_list(&mut cursor, "shell.source.faces")?;
            Some(ShellSource {
                file_name,
                occurrences,
                faces,
            })
        } else {
            None
        };
        shells.push(ProductShellRecord {
            entity_id,
            brep,
            placement,
            face_ids,
            source,
            display: read_display(&mut cursor)?,
            attributes: read_attributes(&mut cursor)?,
            metadata: read_metadata(&mut cursor)?,
        });
    }
    cursor.finish()?;
    // どのシェルも指さない表は書かないので、あれば壊れたファイル
    if referenced.contains(&false) {
        return Err("breps");
    }
    Ok(shells)
}

fn read_u64_list(cursor: &mut ByteReader<'_>, field: FieldError) -> Result<Vec<u64>, FieldError> {
    let count = cursor.count(8).map_err(|_| field)?;
    let mut values = Vec::with_capacity(count);
    for _ in 0..count {
        values.push(cursor.u64()?);
    }
    Ok(values)
}

/// 曲線の種類と曲線を読む（`field` は、知らない種類のときの理由）
fn read_curve(cursor: &mut ByteReader<'_>, field: FieldError) -> Result<CurveRef<f64>, FieldError> {
    Ok(match cursor.u8()? {
        CURVE_LINE => CurveRef::Line(cursor.geometry(read_line)?),
        CURVE_CIRCLE => CurveRef::Circle(cursor.geometry(read_circle)?),
        CURVE_ELLIPSE => CurveRef::Ellipse(cursor.geometry(read_ellipse)?),
        CURVE_NURBS => CurveRef::Nurbs(cursor.geometry(read_nurbs_curve)?),
        _ => return Err(field),
    })
}

fn read_brep(cursor: &mut ByteReader<'_>, version: u16) -> Result<BrepRecords<f64>, FieldError> {
    let tolerance = cursor.f64()?;
    let count = cursor.count(32).map_err(|_| "brep.vertices")?;
    let mut vertices = Vec::with_capacity(count);
    for _ in 0..count {
        vertices.push(VertexRecord {
            point: Point3D::new(cursor.f64()?, cursor.f64()?, cursor.f64()?),
            tolerance: cursor.f64()?,
        });
    }
    // 稜線 1 つは、曲線の種類・区間・始点と終点・許容誤差だけで 33 バイト以上
    let count = cursor.count(33).map_err(|_| "brep.edges")?;
    let mut edges = Vec::with_capacity(count);
    for _ in 0..count {
        let curve = read_curve(cursor, "brep.edge.curve")?;
        edges.push(EdgeRecord {
            curve,
            parameter_range: (cursor.f64()?, cursor.f64()?),
            start: cursor.u32()? as usize,
            end: cursor.u32()? as usize,
            tolerance: cursor.f64()?,
        });
    }
    // 面 1 つは、曲面の種類・向き・ループの数だけで 6 バイト以上
    let count = cursor.count(6).map_err(|_| "brep.faces")?;
    let mut faces = Vec::with_capacity(count);
    for _ in 0..count {
        let surface = match cursor.u8()? {
            SURFACE_PLANE => SurfaceRef::Plane(cursor.geometry(read_plane)?),
            SURFACE_CYLINDER => SurfaceRef::Cylinder(cursor.geometry(read_cylinder)?),
            SURFACE_CONE => SurfaceRef::Cone(cursor.geometry(read_cone)?),
            SURFACE_SPHERE => SurfaceRef::Sphere(cursor.geometry(read_sphere)?),
            SURFACE_TORUS => SurfaceRef::Torus(cursor.geometry(read_torus)?),
            SURFACE_NURBS => {
                let surface = cursor.geometry(read_nurbs_surface)?;
                // 印が曲面の形に合うかは、表を戻す処理が確かめる
                let period = if version >= SHELL_NURBS_PERIOD_VERSION {
                    cursor.u8()?
                } else {
                    NURBS_PERIOD_NONE
                };
                SurfaceRef::Nurbs(match period {
                    NURBS_PERIOD_NONE => surface,
                    NURBS_PERIOD_U => surface.with_periods(true, false),
                    NURBS_PERIOD_V => surface.with_periods(false, true),
                    _ => return Err("brep.face.surface.period"),
                })
            }
            SURFACE_EXTRUSION if version >= SHELL_EXTRUSION_VERSION => {
                let curve = read_curve(cursor, "brep.face.surface")?;
                let vector = Vector3D::new(cursor.f64()?, cursor.f64()?, cursor.f64()?);
                let surface = ExtrusionSurface3D::new(curve, vector).ok_or("brep.face.surface")?;
                // 印が元の曲線の形に合うかは、表を戻す処理が確かめる
                let period = if version >= SHELL_EXTRUSION_PERIOD_VERSION {
                    cursor.u8()?
                } else {
                    EXTRUSION_PERIOD_NONE
                };
                SurfaceRef::Extrusion(match period {
                    EXTRUSION_PERIOD_NONE => surface,
                    EXTRUSION_PERIOD_U => {
                        surface.with_u_period().ok_or("brep.face.surface.period")?
                    }
                    _ => return Err("brep.face.surface.period"),
                })
            }
            SURFACE_REVOLUTION if version >= SHELL_REVOLUTION_VERSION => {
                let curve = read_curve(cursor, "brep.face.surface")?;
                let point = Point3D::new(cursor.f64()?, cursor.f64()?, cursor.f64()?);
                let axis = Vector3D::new(cursor.f64()?, cursor.f64()?, cursor.f64()?);
                if !(axis.x().is_finite() && axis.y().is_finite() && axis.z().is_finite()) {
                    return Err("brep.face.surface");
                }
                // 書いた単位ベクトルを正規化し直さない（保存と読み込みを繰り返しても、値が変わらない）。長さが
                // f64 を超える軸は、正規化すると零になるので受け付けない
                let axis = geo_primitives::Direction3D::from_unit_vector(axis)
                    .filter(|direction| direction.as_vector().length_squared() > 0.0)
                    .ok_or("brep.face.surface")?;
                let surface =
                    RevolutionSurface3D::new(curve, point, axis).ok_or("brep.face.surface")?;
                // 印が元の曲線の形に合うかは、表を戻す処理が確かめる
                SurfaceRef::Revolution(match cursor.u8()? {
                    REVOLUTION_PERIOD_NONE => surface,
                    REVOLUTION_PERIOD_V => {
                        surface.with_v_period().ok_or("brep.face.surface.period")?
                    }
                    _ => return Err("brep.face.surface.period"),
                })
            }
            _ => return Err("brep.face.surface"),
        };
        let same_sense = cursor.bool("brep.face.same_sense")?;
        let loop_count = cursor.count(4).map_err(|_| "brep.face.loops")?;
        let mut loops = Vec::with_capacity(loop_count);
        for _ in 0..loop_count {
            let use_count = cursor.count(5).map_err(|_| "brep.loop.uses")?;
            let mut uses = Vec::with_capacity(use_count);
            for _ in 0..use_count {
                uses.push((cursor.u32()? as usize, cursor.bool("brep.use.forward")?));
            }
            loops.push(uses);
        }
        faces.push(FaceRecord {
            surface,
            same_sense,
            loops,
        });
    }
    let mut groups = Vec::with_capacity(2);
    for field in ["brep.shells", "brep.solids"] {
        let count = cursor.count(4).map_err(|_| field)?;
        let mut members_of = Vec::with_capacity(count);
        for _ in 0..count {
            let member_count = cursor.count(4).map_err(|_| field)?;
            let mut members = Vec::with_capacity(member_count);
            for _ in 0..member_count {
                members.push(cursor.u32()? as usize);
            }
            members_of.push(members);
        }
        groups.push(members_of);
    }
    let solids = groups.pop().unwrap_or_default();
    let shells = groups.pop().unwrap_or_default();
    Ok(BrepRecords {
        tolerance,
        vertices,
        edges,
        faces,
        shells,
        solids,
    })
}

// ---- INST ----

/// 製品構造 `structure` を書く（定義のシェルは、シェルの記録 `shells` の中の位置で指す）
pub(super) fn write_structure(
    structure: &ProductStructureRecord,
    shells: &[ProductShellRecord],
) -> Result<Vec<u8>, SpaceModelFileError> {
    let position_of: HashMap<EntityId, usize> = shells
        .iter()
        .enumerate()
        .map(|(position, shell)| (shell.entity_id, position))
        .collect();
    let mut out = ByteWriter::default();
    out.count(structure.definitions.len(), "inst.definitions")?;
    for definition in &structure.definitions {
        out.uuid(definition.id.as_uuid());
        out.string(&definition.name, "inst.definition.name")?;
        out.count(definition.shells.len(), "inst.definition.shells")?;
        for shell in &definition.shells {
            let position = position_of
                .get(shell)
                .copied()
                .ok_or(SpaceModelFileError::Format(
                    cam_core::BinaryFormatError::InvalidPayload("inst.definition.shells"),
                ))?;
            out.count(position, "inst.definition.shells")?;
        }
        match &definition.source {
            None => out.u8(0),
            Some(source) => {
                out.u8(1);
                out.string(&source.file_name, "inst.definition.source.file_name")?;
                out.u64(source.product);
            }
        }
    }
    // 外の定義（部品のファイルの参照）は、まだ持たない
    out.count(0, "inst.external_definitions")?;
    out.count(structure.occurrences.len(), "inst.occurrences")?;
    for occurrence in &structure.occurrences {
        out.uuid(occurrence.id.as_uuid());
        out.uuid(occurrence.definition.as_uuid());
        match occurrence.parent {
            None => out.u8(0),
            Some(parent) => {
                out.u8(1);
                out.uuid(parent.as_uuid());
            }
        }
        write_placement(&mut out, &occurrence.placement);
        out.string(&occurrence.name, "inst.occurrence.name")?;
        match occurrence.source {
            None => out.u8(0),
            Some(source) => {
                out.u8(1);
                out.u64(source);
            }
        }
    }
    Ok(out.into_bytes())
}

/// 区画 `INST` の中身 `bytes` を読む（定義のシェルの番号は、シェルの記録 `shells` の中の位置）
pub(super) fn read_structure(
    bytes: &[u8],
    shells: &[ProductShellRecord],
) -> Result<ProductStructureRecord, FieldError> {
    let mut cursor = ByteReader::new(bytes);
    // 定義 1 つは、ID・名前の長さ・シェルの数・元の要素の有無だけで 25 バイト以上
    let definition_count = cursor.count(25).map_err(|_| "inst.definitions")?;
    let mut definitions = Vec::with_capacity(definition_count);
    for _ in 0..definition_count {
        let id = PartDefinitionId::from_uuid(cursor.uuid()?);
        let name = cursor.string("inst.definition.name")?;
        let shell_count = cursor.count(4).map_err(|_| "inst.definition.shells")?;
        let mut definition_shells = Vec::with_capacity(shell_count);
        for _ in 0..shell_count {
            let shell = shells
                .get(cursor.u32()? as usize)
                .ok_or("inst.definition.shells")?;
            definition_shells.push(shell.entity_id);
        }
        let source = if cursor.bool("inst.definition.source")? {
            Some(PartDefinitionSource {
                file_name: cursor.string("inst.definition.source.file_name")?,
                product: cursor.u64()?,
            })
        } else {
            None
        };
        definitions.push(PartDefinitionRecord {
            id,
            name,
            shells: definition_shells,
            source,
        });
    }
    // 外の定義（部品のファイルの参照）は、今の版では持たない
    if cursor.u32()? != 0 {
        return Err("inst.external_definitions");
    }
    // 出現 1 つは、ID・定義の ID・親の有無・配置・名前の長さ・元の要素の有無だけで 166 バイト以上
    let occurrence_count = cursor.count(166).map_err(|_| "inst.occurrences")?;
    let mut occurrences = Vec::with_capacity(occurrence_count);
    for _ in 0..occurrence_count {
        let id = OccurrenceId::from_uuid(cursor.uuid()?);
        let definition = PartDefinitionId::from_uuid(cursor.uuid()?);
        let parent = if cursor.bool("inst.occurrence.parent")? {
            Some(PartDefinitionId::from_uuid(cursor.uuid()?))
        } else {
            None
        };
        let placement = read_placement(&mut cursor, "inst.occurrence.placement")?;
        let name = cursor.string("inst.occurrence.name")?;
        let source = if cursor.bool("inst.occurrence.source")? {
            Some(cursor.u64()?)
        } else {
            None
        };
        occurrences.push(OccurrenceRecord {
            id,
            definition,
            parent,
            placement,
            name,
            source,
        });
    }
    cursor.finish()?;
    Ok(ProductStructureRecord {
        definitions,
        occurrences,
    })
}
