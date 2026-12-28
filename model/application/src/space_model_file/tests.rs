use std::num::NonZeroU32;
use std::sync::Arc;

use cam_core::{
    MachiningBoundary, MachiningStage, OperationSpec, RectangleBoundary, ScanlineCutDirection,
    ScanlineParams, ScanlineToolRange, StockMargins, ToleranceProfile, Tool,
};
use geo_algorithms::{
    NurbsSurface3D, NurbsSurface3DConstructor, Point3D, TriangleMesh3D, TriangleMesh3DConstructor,
    TriangleMesh3DProperties,
};
use geo_entity::{
    AttributeCode, AttributeValue, Attributes, DisplayAttributes, EntityId, FaceId, FaceReference,
    Metadata, OccurrenceId, StrokePattern,
};
use jiff::Timestamp;

use super::*;
use crate::background_task::{BackgroundTask, TaskOutcome};
use crate::machining_sequence::{
    MachiningOperationAttributes, MachiningOperationConditions, MachiningOperationContent,
    MachiningOperationId, MachiningOperationRecord, MachiningRevisionKey, MachiningSequenceId,
    MachiningSequenceRecord, MachiningStock, ToolLibraryId, ToolSetId, ToolSetReference,
};
use crate::model_tolerance::ModelTolerance;
use crate::product_shape::{MAX_OCCURRENCE_DEPTH, ProductFaceGeometry, ProductFaceRecord};

fn uuid(value: u128) -> Uuid {
    Uuid::from_u128(value)
}

fn triangle() -> TriangleMesh3D<f64> {
    TriangleMesh3D::new(
        vec![
            Point3D::new(0.0, 0.0, 0.0),
            Point3D::new(1.0, 0.0, 0.0),
            Point3D::new(0.0, 1.0, 0.5),
        ],
        vec![[0, 1, 2]],
    )
    .unwrap()
}

fn plane() -> NurbsSurface3D<f64> {
    NurbsSurface3D::new(
        1,
        1,
        vec![0.0, 0.0, 1.0, 1.0],
        vec![0.0, 0.0, 1.0, 1.0],
        &[
            vec![Point3D::new(0.0, 0.0, 0.0), Point3D::new(0.0, 5.0, 1.0)],
            vec![Point3D::new(5.0, 0.0, 2.0), Point3D::new(5.0, 5.0, 3.0)],
        ],
        Some(vec![vec![1.0, 0.5], vec![0.75, 1.0]]),
    )
    .unwrap()
}

fn user_code() -> AttributeCode {
    AttributeCode::try_new(10_01_02_02).unwrap()
}

/// ID・時刻を決めた面の記録（メッシュの面は表示の属性・属性・メタデータを変える）
fn face_records() -> Vec<ProductFaceRecord> {
    let time = Timestamp::new(1_700_000_000, 123_456_789).unwrap();
    let metadata = Metadata {
        name: None,
        description: None,
        tags: Vec::new(),
        created_at: time,
        modified_at: time,
        custom: Default::default(),
    };
    let mut attributes = Attributes::new();
    attributes
        .set(user_code(), AttributeValue::Float(180.0))
        .unwrap();
    let mut named = metadata.clone();
    named.name = Some("面 1".to_string());
    named.tags.push("見切り".to_string());
    named
        .custom
        .insert("取り込み元".to_string(), "a.stl".to_string());
    vec![
        ProductFaceRecord {
            entity_id: EntityId::from_uuid(uuid(1)),
            face_id: FaceId::from_uuid(uuid(2)),
            geometry: Arc::new(ProductFaceGeometry::Mesh(triangle())),
            display: DisplayAttributes {
                color: [0.2, 0.4, 0.6, 1.0],
                line_style: StrokePattern::Dashed,
                line_width: 2.0,
                layer: "補助".to_string(),
                visible: false,
            },
            attributes,
            metadata: named,
        },
        ProductFaceRecord {
            entity_id: EntityId::from_uuid(uuid(3)),
            face_id: FaceId::from_uuid(uuid(4)),
            geometry: Arc::new(ProductFaceGeometry::Surface(plane())),
            display: DisplayAttributes::default(),
            attributes: Attributes::new(),
            metadata,
        },
    ]
}

fn content(name: &str) -> MachiningOperationContent {
    let mut tool = Tool::ball_end_mill("BEM6".to_string(), 6.0, 30.0);
    tool.cutting_length = None;
    MachiningOperationContent {
        attributes: MachiningOperationAttributes {
            name: name.to_string(),
            stage: MachiningStage::SemiFinish,
            toolset: None,
        },
        conditions: MachiningOperationConditions {
            spec: OperationSpec::Scanline(ScanlineParams {
                stepover: 0.5,
                feed_rate: 1200.0,
                tool_range: ScanlineToolRange::GeometryExtent,
                cut_direction: ScanlineCutDirection::ZigZag,
                angle_degrees: 45.0,
            }),
            tool,
            boundary: Some(MachiningBoundary::Rectangle(RectangleBoundary {
                rect_min: [1.0, 2.0],
                rect_max: [3.0, 4.0],
            })),
            tolerance_profile: ToleranceProfile::MoldFinish,
        },
    }
}

/// ID を決めた加工手順の記録（加工の対象の 1 つは製品形状にない面）
fn sequence_records() -> Vec<MachiningSequenceRecord> {
    let mut rough = content("荒");
    rough.attributes.stage = MachiningStage::Rough;
    rough.conditions.boundary = None;
    rough.conditions.tool = Tool::flat_end_mill("EM10".to_string(), 10.0, 50.0);
    rough.conditions.tolerance_profile = ToleranceProfile::PressRough;
    // 中の工程は、ツールライブラリから工具を選んだ工程とする
    let mut semi_finish = content("中");
    semi_finish.attributes.toolset = Some(ToolSetReference {
        library: ToolLibraryId::from_uuid(uuid(15)),
        toolset: ToolSetId::from_uuid(uuid(16)),
        name: "R3 ボール".to_string(),
    });
    vec![MachiningSequenceRecord {
        id: MachiningSequenceId::from_uuid(uuid(10)),
        name: "手順".to_string(),
        target_faces: vec![
            FaceReference::root(FaceId::from_uuid(uuid(2))),
            FaceReference::root(FaceId::from_uuid(uuid(99))),
        ],
        stock: MachiningStock {
            margins: StockMargins {
                minus_x: 1.0,
                plus_x: 2.0,
                minus_y: 3.0,
                plus_y: 4.0,
                bottom: 0.0,
                top: 5.0,
            },
            precision: 0.05,
        },
        operations: vec![
            MachiningOperationRecord {
                id: MachiningOperationId::from_uuid(uuid(11)),
                content: rough,
                revision: NonZeroU32::new(1).unwrap(),
                revision_key: MachiningRevisionKey::from_uuid(uuid(12)),
                conditions_set: true,
            },
            MachiningOperationRecord {
                id: MachiningOperationId::from_uuid(uuid(13)),
                content: semi_finish,
                revision: NonZeroU32::new(3).unwrap(),
                revision_key: MachiningRevisionKey::from_uuid(uuid(14)),
                conditions_set: true,
            },
        ],
    }]
}

/// 試験のモデルの許容誤差（既定の値と違う値にし、読み書きで値が保たれることを確かめる）
fn sample_tolerance() -> ModelTolerance {
    ModelTolerance::new(0.01).unwrap()
}

fn sample_model() -> SpaceModel {
    SpaceModel {
        id: SpaceModelId(uuid(100)),
        tolerance: sample_tolerance(),
        shapes: ProductShapeStore::from_records(
            face_records(),
            Vec::new(),
            ProductStructureRecord::default(),
        )
        .unwrap(),
        sequences: MachiningSequenceStore::from_records(sequence_records()).unwrap(),
        toolpaths: ImportedToolpathStore::new(),
        preserved: Vec::new(),
        ext_attributes: Vec::new(),
    }
}

fn info() -> SpaceModelSaveInfo {
    SpaceModelSaveInfo {
        program_version: "0.1.3".to_string(),
        saved_at_ms: 1_700_000_000_123,
    }
}

fn bytes(model: &SpaceModel) -> Vec<u8> {
    let mut bytes = Vec::new();
    write_space_model(&mut bytes, &model.snapshot(), &info()).unwrap();
    bytes
}

fn read(bytes: &[u8]) -> Result<(SpaceModel, SpaceModelSaveInfo), SpaceModelFileError> {
    read_space_model(&mut &bytes[..])
}

/// 面の記録が同じか（形状は頂点・制御点で比べる）
fn assert_same_faces(actual: &[ProductFaceRecord], expected: &[ProductFaceRecord]) {
    assert_eq!(actual.len(), expected.len());
    for (a, e) in actual.iter().zip(expected) {
        assert_eq!((a.entity_id, a.face_id), (e.entity_id, e.face_id));
        assert_eq!(a.display, e.display);
        assert_eq!(a.attributes.len(), e.attributes.len());
        assert_eq!(a.attributes.get(user_code()), e.attributes.get(user_code()));
        let (am, em) = (&a.metadata, &e.metadata);
        assert_eq!(
            (&am.name, &am.description, &am.tags, &am.custom),
            (&em.name, &em.description, &em.tags, &em.custom)
        );
        assert_eq!(
            (am.created_at, am.modified_at),
            (em.created_at, em.modified_at)
        );
        match (a.geometry.as_ref(), e.geometry.as_ref()) {
            (ProductFaceGeometry::Mesh(a), ProductFaceGeometry::Mesh(e)) => {
                assert_eq!(a.vertices(), e.vertices());
                assert_eq!(a.indices(), e.indices());
            }
            (ProductFaceGeometry::Surface(a), ProductFaceGeometry::Surface(e)) => {
                assert_eq!(format!("{a:?}"), format!("{e:?}"));
            }
            _ => panic!("the face kinds differ"),
        }
    }
}

#[test]
fn space_models_round_trip_with_the_same_ids_and_contents() {
    let model = sample_model();
    let (read_model, read_info) = read(&bytes(&model)).unwrap();
    assert_eq!(read_model.id, model.id);
    assert_eq!(read_info, info());
    assert_same_faces(&read_model.shapes.records(), &face_records());
    assert_eq!(read_model.sequences.records(), sequence_records());
}

/// 必須でない・知らない区画 `kind` を、空間モデルのバイト列の最後に足す
fn with_extra_section(
    bytes: &[u8],
    kind: [u8; 4],
    version: u16,
    flags: u16,
    body: &[u8],
) -> Vec<u8> {
    let header_len = ArtifactHeaderV1::FIXED_HEADER_LEN;
    let mut payload = bytes[header_len..].to_vec();
    let count = u32::from_le_bytes(payload[0..4].try_into().unwrap());
    payload[0..4].copy_from_slice(&(count + 1).to_le_bytes());
    let mut section = ByteWriter::default();
    write_section(&mut section, kind, version, flags, body);
    payload.extend_from_slice(&section.into_bytes());
    let mut out = Vec::new();
    ArtifactHeaderV1::new(ArtifactKind::SpaceModel, payload.len() as u64)
        .write_to(&mut out)
        .unwrap();
    out.extend_from_slice(&payload);
    out
}

#[test]
fn operations_whose_conditions_are_not_set_round_trip() {
    let mut model = sample_model();
    let mut records = sequence_records();
    records[0].operations[1].conditions_set = false;
    model.sequences = MachiningSequenceStore::from_records(records.clone()).unwrap();
    let written = bytes(&model);
    // 設定していない工程があるときだけ、区画を書く
    assert!(written.windows(4).any(|kind| kind == b"NSET"));
    assert!(
        !bytes(&sample_model())
            .windows(4)
            .any(|kind| kind == b"NSET")
    );
    let (read_model, _) = read(&written).unwrap();
    assert_eq!(read_model.sequences.records(), records);
}

#[test]
fn operations_not_in_the_sequences_are_ignored_when_reading_the_conditions_not_set() {
    // 前の版が工程を消して書き戻した区画（手順にない工程の ID）
    let body = super::codec::write_operations_not_set(&[MachiningOperationId::from_uuid(uuid(99))])
        .unwrap();
    let original = with_extra_section(&bytes(&sample_model()), *b"NSET", 1, 0, &body);
    let (model, _) = read(&original).unwrap();
    assert_eq!(model.sequences.records(), sequence_records());
}

#[test]
fn unknown_optional_sections_are_written_back_unchanged() {
    let original = with_extra_section(&bytes(&sample_model()), *b"XTRA", 7, 0x0002, b"later");
    // 読めない版の CL の区画も、知らない区画と同じに残す
    let original = with_extra_section(&original, *b"CLDT", 2, 0, b"newer toolpaths");
    let (model, _) = read(&original).unwrap();
    // 読んで書き直しても、知らない区画は同じ種類・版・印・中身のまま残る
    let rewritten = bytes(&model);
    assert_eq!(rewritten, original);
}

#[test]
fn files_that_cannot_be_opened_safely_are_rejected_with_the_reason() {
    let valid = bytes(&sample_model());
    let required = with_extra_section(&valid, *b"FEAT", 1, SECTION_REQUIRED, b"");
    assert!(matches!(
        read(&required),
        Err(SpaceModelFileError::UnknownRequiredSection(kind)) if kind == *b"FEAT"
    ));

    let duplicate = with_extra_section(&valid, INFO, 1, SECTION_REQUIRED, b"");
    assert!(matches!(
        read(&duplicate),
        Err(SpaceModelFileError::DuplicateSection(kind)) if kind == INFO
    ));

    // 先頭の区画（INFO）の版を上げる（区画の数の 4 バイトと種類の 4 バイトの後ろ）
    let mut newer = valid.clone();
    let at = ArtifactHeaderV1::FIXED_HEADER_LEN + 4 + 4;
    newer[at..at + 2].copy_from_slice(&3_u16.to_le_bytes());
    assert!(matches!(
        read(&newer),
        Err(SpaceModelFileError::UnsupportedSectionVersion { kind, version: 3 }) if kind == INFO
    ));

    // 先頭の区画（INFO）の種類を、知らない必須でない区画に変えると、INFO がない
    let mut missing = valid.clone();
    let at = ArtifactHeaderV1::FIXED_HEADER_LEN + 4;
    missing[at..at + 4].copy_from_slice(b"XXXX");
    missing[at + 6..at + 8].copy_from_slice(&0_u16.to_le_bytes());
    assert!(matches!(
        read(&missing),
        Err(SpaceModelFileError::MissingSection(kind)) if kind == INFO
    ));

    // ほかの種類のファイル（ジョブの入力のヘッダ）
    let mut other = valid.clone();
    other[0..4].copy_from_slice(b"RRCI");
    assert!(matches!(
        read(&other),
        Err(SpaceModelFileError::Format(
            cam_core::BinaryFormatError::ArtifactKindMismatch { .. }
        ))
    ));
}

#[test]
fn bytes_after_the_body_are_rejected() {
    let mut bytes = bytes(&sample_model());
    bytes.push(0);
    assert!(matches!(
        read(&bytes),
        Err(SpaceModelFileError::InvalidSectionTable("trailing bytes"))
    ));
}

#[test]
fn header_extension_attributes_are_written_back_unchanged() {
    let valid = bytes(&sample_model());
    let payload = &valid[ArtifactHeaderV1::FIXED_HEADER_LEN..];
    let mut header = ArtifactHeaderV1::new(ArtifactKind::SpaceModel, payload.len() as u64);
    header.ext_attributes = vec![ExtAttribute::new(7, b"later".to_vec())];
    let mut original = Vec::new();
    header.write_to(&mut original).unwrap();
    original.extend_from_slice(payload);
    let (model, _) = read(&original).unwrap();
    assert_eq!(bytes(&model), original);
}

#[test]
fn all_known_header_minor_versions_are_accepted() {
    let mut older = bytes(&sample_model());
    for minor in cam_core::KNOWN_MINOR_VERSIONS_V0 {
        older[6..8].copy_from_slice(&minor.to_le_bytes());
        assert!(read(&older).is_ok(), "minor {minor}");
    }
}

#[test]
fn duplicate_ids_are_rejected_by_the_stores() {
    let mut faces = face_records();
    faces[1].face_id = faces[0].face_id;
    let model = SpaceModel {
        id: SpaceModelId(uuid(100)),
        tolerance: ModelTolerance::DEFAULT,
        // 保管先を通さずに書くため、重なった面をそれぞれ別の保管先に入れてから記録を並べる
        shapes: ProductShapeStore::from_records(
            vec![faces[0].clone()],
            Vec::new(),
            ProductStructureRecord::default(),
        )
        .unwrap(),
        sequences: MachiningSequenceStore::new(),
        toolpaths: ImportedToolpathStore::new(),
        preserved: Vec::new(),
        ext_attributes: Vec::new(),
    };
    let mut payload = ByteWriter::default();
    payload.count(3, "sections").unwrap();
    write_section(
        &mut payload,
        INFO,
        section_version(INFO),
        SECTION_REQUIRED,
        &codec::write_info(model.id.0, model.tolerance, &info()).unwrap(),
    );
    write_section(
        &mut payload,
        FACE,
        1,
        SECTION_REQUIRED,
        &codec::write_faces(&faces).unwrap(),
    );
    write_section(
        &mut payload,
        MSEQ,
        1,
        SECTION_REQUIRED,
        &codec::write_sequences(&[]).unwrap(),
    );
    let payload = payload.into_bytes();
    let mut file = Vec::new();
    ArtifactHeaderV1::new(ArtifactKind::SpaceModel, payload.len() as u64)
        .write_to(&mut file)
        .unwrap();
    file.extend_from_slice(&payload);
    assert!(matches!(
        read(&file),
        Err(SpaceModelFileError::ProductShape(
            ProductShapeRestoreError::DuplicateFace(_)
        ))
    ));
}

#[test]
fn corrupted_files_do_not_panic() {
    let bytes = bytes(&sample_model());
    for position in 0..bytes.len() {
        for value in [0x00, 0x01, 0x7f, 0x80, 0xff] {
            let mut corrupted = bytes.clone();
            corrupted[position] = value;
            let _ = read(&corrupted);
        }
        if position + 4 <= bytes.len() {
            let mut corrupted = bytes.clone();
            corrupted[position..position + 4].copy_from_slice(&u32::MAX.to_le_bytes());
            let _ = read(&corrupted);
        }
        let _ = read(&bytes[..position]);
    }
}

#[test]
fn files_are_saved_without_leaving_a_partial_file_and_loaded_again() {
    let dir = std::env::temp_dir().join(format!("redring-space-model-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("model.rrm");
    fs::write(&path, b"old").unwrap();

    save_space_model(&path, &sample_model().snapshot(), &info()).unwrap();
    // 一時のファイルを残さない
    let names: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(names, vec![std::ffi::OsString::from("model.rrm")]);
    let (model, saved) = load(&path).unwrap();
    assert_eq!(model.id, SpaceModelId(uuid(100)));
    assert_eq!(saved, info());

    // 書けないときは、前のファイルを残し、一時のファイルも残さない
    let missing_dir = dir.join("missing").join("model.rrm");
    assert!(matches!(
        save_space_model(&missing_dir, &sample_model().snapshot(), &info()),
        Err(SpaceModelFileError::Io(_))
    ));
    assert!(matches!(
        load(&missing_dir),
        Err(SpaceModelFileError::Io(_))
    ));
    let _ = fs::remove_dir_all(&dir);
}

/// 区画がすべて版 1 のモデルファイルのゴールデンのバイト列（区画 `MSEQ` が版 1 のときに `sample_model` と `info` を
/// 書いたもの。16 進数。中の工程のツールライブラリの項目は、版 1 では書かない）
const GOLDEN_V1: &str = concat!(
    "52524d4600000300010100000000020400000000000003000000494e464f010001002100000000000000000000000000",
    "0000000000000000006405000000302e312e337b68e5cf8b010000464143450100010041020000000000000200000000",
    "000000000000000000000000000001000000000000000000000000000000020103000000000000000000000000000000",
    "000000000000000000000000000000000000f03f00000000000000000000000000000000000000000000000000000000",
    "0000f03f000000000000e03f01000000000000000100000002000000cdcc4c3ecdcccc3e9a99193f0000803f02000000",
    "4006000000e8a39ce58aa900010000005abe98000300000000008066400105000000e99da22031000100000009000000",
    "e8a68be58887e3828a00f153650000000015cd5b0700f153650000000015cd5b07010000000f000000e58f96e3828ae8",
    "bebce381bfe5858305000000612e73746c00000000000000000000000000000003000000000000000000000000000000",
    "0402010000000100000002000000020000000400000000000000000000000000000000000000000000000000f03f0000",
    "00000000f03f0400000000000000000000000000000000000000000000000000f03f000000000000f03f000000000000",
    "00000000000000000000000000000000000000000000000000000000000000001440000000000000f03f000000000000",
    "144000000000000000000000000000000040000000000000144000000000000014400000000000000840010000000000",
    "00f03f000000000000e03f000000000000e83f000000000000f03f0000803f0000803f0000803f0000803f010000803f",
    "0100000030010000000000000000000000f153650000000015cd5b0700f153650000000015cd5b07000000004d534551",
    "010001006c01000000000000010000000000000000000000000000000000000a06000000e6898be9a086020000000000",
    "000000000000000000000000000200000000000000000000000000000063000000000000f03f00000000000000400000",
    "0000000008400000000000001040000000000000000000000000000014409a9999999999a93f02000000000000000000",
    "0000000000000000000b010000000000000000000000000000000000000c03000000e88d920101000000000000e03f00",
    "00000000c09240020300000000008046400104000000454d313000000000000024400000000000000000010000000000",
    "00494000010000000000000000000000000000000d030000000000000000000000000000000000000e03000000e4b8ad",
    "0201000000000000e03f0000000000c0924002030000000000804640030400000042454d360000000000001840000000",
    "00000008400001000000000000f03f00000000000000400000000000000840000000000000104002",
);

/// 区画 `MSEQ` が版 2、区画 `INFO` が版 1 のモデルファイルのゴールデンのバイト列（区画 `INFO` が版 1 のときに
/// `sample_model` と `info` を書いたもの。16 進数。モデルの許容誤差は、版 1 では書かない）
const GOLDEN_V2: &str = concat!(
    "52524d4600000300010100000000340400000000000003000000494e464f010001002100000000000000000000000000",
    "0000000000000000006405000000302e312e337b68e5cf8b010000464143450100010041020000000000000200000000",
    "000000000000000000000000000001000000000000000000000000000000020103000000000000000000000000000000",
    "000000000000000000000000000000000000f03f00000000000000000000000000000000000000000000000000000000",
    "0000f03f000000000000e03f01000000000000000100000002000000cdcc4c3ecdcccc3e9a99193f0000803f02000000",
    "4006000000e8a39ce58aa900010000005abe98000300000000008066400105000000e99da22031000100000009000000",
    "e8a68be58887e3828a00f153650000000015cd5b0700f153650000000015cd5b07010000000f000000e58f96e3828ae8",
    "bebce381bfe5858305000000612e73746c00000000000000000000000000000003000000000000000000000000000000",
    "0402010000000100000002000000020000000400000000000000000000000000000000000000000000000000f03f0000",
    "00000000f03f0400000000000000000000000000000000000000000000000000f03f000000000000f03f000000000000",
    "00000000000000000000000000000000000000000000000000000000000000001440000000000000f03f000000000000",
    "144000000000000000000000000000000040000000000000144000000000000014400000000000000840010000000000",
    "00f03f000000000000e03f000000000000e83f000000000000f03f0000803f0000803f0000803f0000803f010000803f",
    "0100000030010000000000000000000000f153650000000015cd5b0700f153650000000015cd5b07000000004d534551",
    "020001009e01000000000000010000000000000000000000000000000000000a06000000e6898be9a086020000000000",
    "000000000000000000000000000200000000000000000000000000000063000000000000f03f00000000000000400000",
    "0000000008400000000000001040000000000000000000000000000014409a9999999999a93f02000000000000000000",
    "0000000000000000000b010000000000000000000000000000000000000c03000000e88d92010001000000000000e03f",
    "0000000000c09240020300000000008046400104000000454d3130000000000000244000000000000000000100000000",
    "0000494000010000000000000000000000000000000d030000000000000000000000000000000000000e03000000e4b8",
    "ad02010000000000000000000000000000000f000000000000000000000000000000100c000000523320e3839ce383bc",
    "e383ab01000000000000e03f0000000000c0924002030000000000804640030400000042454d36000000000000184000",
    "000000000008400001000000000000f03f00000000000000400000000000000840000000000000104002",
);

/// 区画 `INFO` が版 2、区画 `MSEQ` が版 2 のモデルファイルのゴールデンのバイト列（区画 `MSEQ` が版 2 のときに
/// `sample_model` と `info` を書いたもの。16 進数。加工の対象は、面の ID だけで書く）
const GOLDEN_V3: &str = concat!(
    "52524d46000003000101000000003c0400000000000003000000494e464f020001002900000000000000000000000000",
    "0000000000000000006405000000302e312e337b68e5cf8b0100007b14ae47e17a843f46414345010001004102000000",
    "000000020000000000000000000000000000000000000100000000000000000000000000000002010300000000000000",
    "0000000000000000000000000000000000000000000000000000f03f0000000000000000000000000000000000000000",
    "00000000000000000000f03f000000000000e03f01000000000000000100000002000000cdcc4c3ecdcccc3e9a99193f",
    "0000803f020000004006000000e8a39ce58aa900010000005abe98000300000000008066400105000000e99da2203100",
    "0100000009000000e8a68be58887e3828a00f153650000000015cd5b0700f153650000000015cd5b07010000000f0000",
    "00e58f96e3828ae8bebce381bfe5858305000000612e73746c0000000000000000000000000000000300000000000000",
    "000000000000000004020100000001000000020000000200000004000000000000000000000000000000000000000000",
    "00000000f03f000000000000f03f0400000000000000000000000000000000000000000000000000f03f000000000000",
    "f03f00000000000000000000000000000000000000000000000000000000000000000000000000001440000000000000",
    "f03f00000000000014400000000000000000000000000000004000000000000014400000000000001440000000000000",
    "084001000000000000f03f000000000000e03f000000000000e83f000000000000f03f0000803f0000803f0000803f00",
    "00803f010000803f0100000030010000000000000000000000f153650000000015cd5b0700f153650000000015cd5b07",
    "000000004d534551020001009e01000000000000010000000000000000000000000000000000000a06000000e6898be9",
    "a086020000000000000000000000000000000000000200000000000000000000000000000063000000000000f03f0000",
    "00000000004000000000000008400000000000001040000000000000000000000000000014409a9999999999a93f0200",
    "00000000000000000000000000000000000b010000000000000000000000000000000000000c03000000e88d92010001",
    "000000000000e03f0000000000c09240020300000000008046400104000000454d313000000000000024400000000000",
    "00000001000000000000494000010000000000000000000000000000000d030000000000000000000000000000000000",
    "000e03000000e4b8ad02010000000000000000000000000000000f000000000000000000000000000000100c00000052",
    "3320e3839ce383bce383ab01000000000000e03f0000000000c0924002030000000000804640030400000042454d3600",
    "0000000000184000000000000008400001000000000000f03f0000000000000040000000000000084000000000000010",
    "4002",
);

/// 区画 `INFO` が版 2、区画 `MSEQ` が版 3 のモデルファイルのゴールデンのバイト列（`sample_model` と `info` を書いた
/// もの。16 進数）
///
/// 書き方・読み方の片方だけを変えて形式が壊れないようにする。区画の中身を変えるときは、区画の版を上げて、この
/// バイト列を前の版として読めることを確かめる。
const GOLDEN_V4: &str = concat!(
    "52524d4600000300010100000000440400000000000003000000494e464f020001002900000000000000000000000000",
    "0000000000000000006405000000302e312e337b68e5cf8b0100007b14ae47e17a843f46414345010001004102000000",
    "000000020000000000000000000000000000000000000100000000000000000000000000000002010300000000000000",
    "0000000000000000000000000000000000000000000000000000f03f0000000000000000000000000000000000000000",
    "00000000000000000000f03f000000000000e03f01000000000000000100000002000000cdcc4c3ecdcccc3e9a99193f",
    "0000803f020000004006000000e8a39ce58aa900010000005abe98000300000000008066400105000000e99da2203100",
    "0100000009000000e8a68be58887e3828a00f153650000000015cd5b0700f153650000000015cd5b07010000000f0000",
    "00e58f96e3828ae8bebce381bfe5858305000000612e73746c0000000000000000000000000000000300000000000000",
    "000000000000000004020100000001000000020000000200000004000000000000000000000000000000000000000000",
    "00000000f03f000000000000f03f0400000000000000000000000000000000000000000000000000f03f000000000000",
    "f03f00000000000000000000000000000000000000000000000000000000000000000000000000001440000000000000",
    "f03f00000000000014400000000000000000000000000000004000000000000014400000000000001440000000000000",
    "084001000000000000f03f000000000000e03f000000000000e83f000000000000f03f0000803f0000803f0000803f00",
    "00803f010000803f0100000030010000000000000000000000f153650000000015cd5b0700f153650000000015cd5b07",
    "000000004d53455103000100a601000000000000010000000000000000000000000000000000000a06000000e6898be9",
    "a08602000000000000000000000000000000000000000000000200000000000000000000000000000000000000630000",
    "00000000f03f000000000000004000000000000008400000000000001040000000000000000000000000000014409a99",
    "99999999a93f020000000000000000000000000000000000000b010000000000000000000000000000000000000c0300",
    "0000e88d92010001000000000000e03f0000000000c09240020300000000008046400104000000454d31300000000000",
    "002440000000000000000001000000000000494000010000000000000000000000000000000d03000000000000000000",
    "0000000000000000000e03000000e4b8ad02010000000000000000000000000000000f00000000000000000000000000",
    "0000100c000000523320e3839ce383bce383ab01000000000000e03f0000000000c09240020300000000008046400304",
    "00000042454d36000000000000184000000000000008400001000000000000f03f000000000000004000000000000008",
    "40000000000000104002",
);

fn from_hex(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
        .collect()
}

fn golden() -> Vec<u8> {
    from_hex(GOLDEN_V4)
}

#[test]
fn space_models_are_written_as_the_golden_bytes() {
    assert_eq!(bytes(&sample_model()), golden());
}

#[test]
fn the_golden_bytes_are_read() {
    let (model, saved) = read(&golden()).unwrap();
    assert_eq!(model.id, SpaceModelId(uuid(100)));
    assert_eq!(model.tolerance(), sample_tolerance());
    assert_eq!(saved, info());
    assert_same_faces(&model.shapes.records(), &face_records());
    assert_eq!(model.sequences.records(), sequence_records());
}

#[test]
fn files_with_the_version_1_info_are_read_with_the_default_model_tolerance() {
    let (model, saved) = read(&from_hex(GOLDEN_V2)).unwrap();
    assert_eq!(model.tolerance(), ModelTolerance::DEFAULT);
    assert_eq!(saved, info());
    assert_same_faces(&model.shapes.records(), &face_records());
    assert_eq!(model.sequences.records(), sequence_records());
    // 書き直すと、今の版（2）の区画になり、既定の値を書く
    let rewritten = bytes(&model);
    let at = rewritten
        .windows(4)
        .position(|kind| kind == b"INFO")
        .unwrap();
    assert_eq!(&rewritten[at + 4..at + 6], &2_u16.to_le_bytes());
    let (reread, _) = read(&rewritten).unwrap();
    assert_eq!(reread.tolerance(), ModelTolerance::DEFAULT);
}

#[test]
fn invalid_model_tolerances_are_rejected() {
    for value in [0.0, -1.0e-3, f64::NAN, f64::INFINITY] {
        let mut broken = golden();
        let at = broken.windows(4).position(|kind| kind == b"FACE").unwrap();
        broken[at - 8..at].copy_from_slice(&value.to_le_bytes());
        assert!(
            matches!(
                read(&broken),
                Err(SpaceModelFileError::InvalidSection { kind, field: "info.tolerance" })
                    if kind == INFO
            ),
            "{value}"
        );
    }
}

#[test]
fn files_with_the_version_1_sequences_are_read_without_toolsets() {
    let (model, saved) = read(&from_hex(GOLDEN_V1)).unwrap();
    assert_eq!(model.tolerance(), ModelTolerance::DEFAULT);
    assert_eq!(saved, info());
    let mut expected = sequence_records();
    for operation in &mut expected[0].operations {
        operation.content.attributes.toolset = None;
    }
    assert_eq!(model.sequences.records(), expected);
    // 書き直すと、今の版（3）の区画になる
    let rewritten = bytes(&model);
    let at = rewritten
        .windows(4)
        .position(|kind| kind == b"MSEQ")
        .unwrap();
    assert_eq!(&rewritten[at + 4..at + 6], &3_u16.to_le_bytes());
}

#[test]
fn sequences_of_a_newer_version_are_rejected() {
    let mut newer = golden();
    let at = newer.windows(4).position(|kind| kind == b"MSEQ").unwrap();
    newer[at + 4..at + 6].copy_from_slice(&4_u16.to_le_bytes());
    assert!(matches!(
        read(&newer),
        Err(SpaceModelFileError::UnsupportedSectionVersion { kind, version: 4 }) if kind == MSEQ
    ));
}

#[test]
fn a_snapshot_shares_the_large_data_and_is_not_changed_by_later_edits() {
    use crate::imported_toolpath::{ImportedToolpathRecord, tests::toolpath_artifact};
    let record = ImportedToolpathRecord {
        operation: MachiningOperationId::from_uuid(uuid(13)),
        revision: NonZeroU32::new(3).unwrap(),
        revision_key: MachiningRevisionKey::from_uuid(uuid(14)),
        edit_number: 2,
        artifact: toolpath_artifact(2.5).into(),
    };
    let mut written_model = sample_model();
    written_model.toolpaths = ImportedToolpathStore::from_records(vec![record]).unwrap();
    // 知らない区画を持つファイルを開いたモデル（区画を書き戻す）
    let original = with_extra_section(&bytes(&written_model), *b"ZZZZ", 1, 0, b"preserved");
    let (mut model, _) = read(&original).unwrap();

    let snapshot = model.snapshot();
    // 写しは、別のスレッドに渡して書ける
    fn sendable<T: Send + 'static>(_: &T) {}
    sendable(&snapshot);
    // 面の形状・CL・書き戻す区画は、コピーせずに共有する
    for (shared, held) in snapshot.faces.iter().zip(model.shapes.records()) {
        assert!(Arc::ptr_eq(&shared.geometry, &held.geometry));
    }
    assert!(Arc::ptr_eq(
        &snapshot.toolpaths[0].artifact,
        &model.toolpaths.records()[0].artifact
    ));
    assert!(Arc::ptr_eq(
        &snapshot.preserved[0].body,
        &model.preserved[0].body
    ));

    // 写しを作った後に変えても、写しは変わらない
    model.shapes.add_face(ProductFaceGeometry::Surface(plane()));
    model.toolpaths = ImportedToolpathStore::new();
    let mut written = Vec::new();
    write_space_model(&mut written, &snapshot, &info()).unwrap();
    assert_eq!(written, original);

    // シェルの B-rep の表も共有する
    let model = model_with_shells();
    let snapshot = model.snapshot();
    let held = model.shapes.shell_records();
    assert!(!held.is_empty());
    for (shared, held) in snapshot.shells.iter().zip(&held) {
        assert!(Arc::ptr_eq(&shared.brep, &held.brep));
    }
}

#[test]
fn imported_toolpaths_round_trip_in_an_optional_section() {
    use crate::imported_toolpath::{ImportedToolpathRecord, tests::toolpath_artifact};
    let record = ImportedToolpathRecord {
        operation: MachiningOperationId::from_uuid(uuid(13)),
        revision: NonZeroU32::new(3).unwrap(),
        revision_key: MachiningRevisionKey::from_uuid(uuid(14)),
        edit_number: 2,
        artifact: toolpath_artifact(2.5).into(),
    };
    let mut model = sample_model();
    model.toolpaths = ImportedToolpathStore::from_records(vec![record.clone()]).unwrap();
    let written = bytes(&model);
    let (read_model, _) = read(&written).unwrap();
    assert_eq!(read_model.toolpaths.records(), &[record]);
    // CL の区画は必須でない（古い版のアプリは、そのまま書き戻す）
    let body_at = written.len() - (4 + 48 + toolpath_artifact(2.5).len());
    let flags_at = body_at - 8 - 2;
    assert_eq!(&written[flags_at - 6..flags_at - 2], b"CLDT");
    assert_eq!(&written[flags_at..flags_at + 2], &0_u16.to_le_bytes());
    // CL を取り込んでいなければ、区画を書かない（ゴールデンのバイト列と同じ）
    assert_eq!(bytes(&sample_model()), golden());

    // 読めない CL は、開かない
    let mut broken = written.clone();
    let artifact_at = written.len() - toolpath_artifact(2.5).len();
    broken[artifact_at] = b'X';
    assert!(matches!(
        read(&broken),
        Err(SpaceModelFileError::ImportedToolpath(_))
    ));
}

/// 面単体と、同じ四面体の B-rep を共有する 2 つのシェル（1 つは配置と元の要素を持つ）の空間モデル
fn model_with_shells() -> SpaceModel {
    use crate::product_shape::test_fixtures::tetrahedron_brep;
    use crate::product_shape::{ShellSource, SimilarityTransform3D};
    use std::sync::Arc;
    let mut shapes = ProductShapeStore::from_records(
        face_records(),
        Vec::new(),
        ProductStructureRecord::default(),
    )
    .unwrap();
    let brep = Arc::new(tetrahedron_brep());
    let placement = SimilarityTransform3D::rotation_about_axis(
        geo_algorithms::Point3D::new(1.0, 2.0, 3.0),
        geo_algorithms::Direction3D::new(0.0, 0.6, 0.8).unwrap(),
        geo_algorithms::Angle::from_radians(0.7),
    );
    let first = shapes
        .add_shell(
            Arc::clone(&brep),
            placement,
            Some(ShellSource {
                file_name: "assembly.stp".to_string(),
                occurrences: vec![12, 34],
                faces: vec![101, 102, 103, 104],
            }),
        )
        .unwrap();
    shapes
        .add_shell(brep, SimilarityTransform3D::identity(), None)
        .unwrap();
    shapes.set_visible(first, false).unwrap();
    SpaceModel {
        id: SpaceModelId(uuid(100)),
        tolerance: sample_tolerance(),
        shapes,
        sequences: MachiningSequenceStore::from_records(sequence_records()).unwrap(),
        toolpaths: ImportedToolpathStore::new(),
        preserved: Vec::new(),
        ext_attributes: Vec::new(),
    }
}

#[test]
fn shells_round_trip_with_the_same_breps_and_face_ids() {
    let model = model_with_shells();
    let written = bytes(&model);
    let (loaded, _) = read(&written).unwrap();

    let (before, after) = (model.shapes.shell_records(), loaded.shapes.shell_records());
    assert_eq!(after.len(), 2);
    for (a, b) in after.iter().zip(&before) {
        assert_eq!(a.entity_id, b.entity_id);
        assert_eq!(a.face_ids, b.face_ids);
        assert_eq!(a.source, b.source);
        assert_eq!(
            a.placement.map(|placement| placement.to_matrix()),
            b.placement.map(|placement| placement.to_matrix())
        );
        assert_eq!(a.display, b.display);
        let (ra, rb) = (a.brep.records(), b.brep.records());
        assert_eq!(ra.vertices, rb.vertices);
        assert_eq!(ra.shells, rb.shells);
        assert_eq!(ra.solids, rb.solids);
        for (fa, fb) in ra.faces.iter().zip(&rb.faces) {
            assert_eq!((fa.same_sense, &fa.loops), (fb.same_sense, &fb.loops));
        }
    }
    // 同じ部品の出現は、読み直しても同じ表を共有する
    assert!(std::sync::Arc::ptr_eq(&after[0].brep, &after[1].brep));
    assert_same_faces(&loaded.shapes.records(), &model.shapes.records());
    // 開いて何も変えずに保存し直すと、同じバイト列になる
    assert_eq!(bytes(&loaded), written);
}

#[test]
fn models_without_shells_do_not_write_the_shell_section() {
    // シェルのないモデルファイルは、区画 SHEL を知らない前の版でも開ける
    let written = bytes(&sample_model());
    assert!(!written.windows(4).any(|window| window == SHEL));
    assert!(
        bytes(&model_with_shells())
            .windows(4)
            .any(|window| window == SHEL)
    );
}

#[test]
fn corrupted_files_with_shells_do_not_panic() {
    let bytes = bytes(&model_with_shells());
    for position in 0..bytes.len() {
        for value in [0x00, 0x7f, 0xff] {
            let mut corrupted = bytes.clone();
            corrupted[position] = value;
            let _ = read(&corrupted);
        }
        if position + 4 <= bytes.len() && position % 4 == 0 {
            let mut corrupted = bytes.clone();
            corrupted[position..position + 4].copy_from_slice(&u32::MAX.to_le_bytes());
            let _ = read(&corrupted);
        }
        if position % 16 == 0 {
            let _ = read(&bytes[..position]);
        }
    }
}

/// ID・時刻・形を決めたシェルの記録（三角形の平面の面 1 つの B-rep を、平行移動して置く）
fn shell_record() -> crate::product_shape::ProductShellRecord {
    use crate::product_shape::{Brep, ProductShellRecord, ShellSource, SimilarityTransform3D};
    use geo_contracts::{InfiniteLine3DConstructor, Plane3DConstructor};
    use geo_shapes::{CurveRef, SurfaceRef};
    use geo_topology::{EdgeUse, TopoInfiniteLine3D, TopoPlane3D, TopologyToleranceSettings};
    let mut brep = Brep::new(TopologyToleranceSettings::new(1.0e-6)).unwrap();
    let points = [
        geo_topology::Point3D::new(0.0, 0.0, 0.0),
        geo_topology::Point3D::new(2.0, 0.0, 0.0),
        geo_topology::Point3D::new(0.0, 2.0, 0.0),
    ];
    let vertices: Vec<_> = points
        .iter()
        .map(|&point| brep.add_vertex(point, 0.0).unwrap())
        .collect();
    let edges: Vec<_> = (0..3)
        .map(|index| {
            let (a, b) = (index, (index + 1) % 3);
            let line = TopoInfiniteLine3D::from_two_points(points[a], points[b]).unwrap();
            brep.add_edge(
                vertices[a],
                vertices[b],
                CurveRef::Line(line),
                (0.0, points[a].distance_to(points[b])),
                0.0,
            )
            .unwrap()
        })
        .collect();
    let plane = TopoPlane3D::from_three_points(points[0], points[1], points[2]).unwrap();
    brep.add_face(
        SurfaceRef::Plane(plane),
        true,
        vec![
            edges
                .iter()
                .map(|&edge| EdgeUse {
                    edge,
                    forward: true,
                })
                .collect(),
        ],
    )
    .unwrap();
    let face = face_records().remove(1);
    ProductShellRecord {
        entity_id: EntityId::from_uuid(uuid(20)),
        brep: std::sync::Arc::new(brep),
        placement: Some(SimilarityTransform3D::translation(
            geo_algorithms::Vector3D::new(10.0, 0.0, 0.0),
        )),
        face_ids: vec![FaceId::from_uuid(uuid(21))],
        source: Some(ShellSource {
            file_name: "p.stp".to_string(),
            occurrences: vec![7],
            faces: vec![99],
        }),
        display: face.display,
        attributes: face.attributes,
        metadata: face.metadata,
    }
}

/// 版 1 の区画 `SHEL` のゴールデンのバイト列（版 1 のときに `shell_record` を書いたもの。16 進数。シェルの配置の
/// 有無を書かない）
const SHELL_GOLDEN_V1: &str = concat!(
    "010000008dedb5a0f7c6b03e030000000000000000000000000000000000000000000000000000008dedb5a0f7c6b03e",
    "0000000000000040000000000000000000000000000000008dedb5a0f7c6b03e00000000000000000000000000000040",
    "00000000000000008dedb5a0f7c6b03e0300000001000000000000000000000000000000000000000000000000000000",
    "000000f03f000000000000000000000000000000000000000000000000000000000000004000000000010000008dedb5",
    "a0f7c6b03e01000000000000004000000000000000000000000000000000cc3b7f669ea0e6bfcc3b7f669ea0e63f0000",
    "0000000000000000000000000000cd3b7f669ea0064001000000020000008dedb5a0f7c6b03e01000000000000000000",
    "0000000000004000000000000000000000000000000000000000000000f0bf0000000000000000000000000000000000",
    "0000000000004002000000000000008dedb5a0f7c6b03e01000000010000000000000000000000000000000000000000",
    "0000000000000000000000000000000000000000000000000000f03f000000000000f03f000000000000000000000000",
    "000000000101000000030000000000000001010000000102000000010000000000000000010000000000000000000000",
    "000000000000001400000000000000000000f03f00000000000000000000000000000000000000000000244000000000",
    "00000000000000000000f03f000000000000000000000000000000000000000000000000000000000000000000000000",
    "0000f03f0000000000000000000000000000000000000000000000000000000000000000000000000000f03f01000000",
    "000000000000000000000000000000150105000000702e73747001000000070000000000000001000000630000000000",
    "00000000803f0000803f0000803f0000803f010000803f0100000030010000000000000000000000f153650000000015",
    "cd5b0700f153650000000015cd5b0700000000",
);

/// 版 3 の区画 `SHEL` のゴールデンのバイト列（`shell_record` を書いたもの。16 進数）
///
/// 書き方・読み方の片方だけを変えて形式が壊れないようにする。区画の中身を変えるときは、区画の版を上げて、この
/// バイト列を前の版として読めることを確かめる。
const SHELL_GOLDEN_V3: &str = concat!(
    "010000008dedb5a0f7c6b03e030000000000000000000000000000000000000000000000000000008dedb5a0f7c6b03e",
    "0000000000000040000000000000000000000000000000008dedb5a0f7c6b03e00000000000000000000000000000040",
    "00000000000000008dedb5a0f7c6b03e0300000001000000000000000000000000000000000000000000000000000000",
    "000000f03f000000000000000000000000000000000000000000000000000000000000004000000000010000008dedb5",
    "a0f7c6b03e01000000000000004000000000000000000000000000000000cc3b7f669ea0e6bfcc3b7f669ea0e63f0000",
    "0000000000000000000000000000cd3b7f669ea0064001000000020000008dedb5a0f7c6b03e01000000000000000000",
    "0000000000004000000000000000000000000000000000000000000000f0bf0000000000000000000000000000000000",
    "0000000000004002000000000000008dedb5a0f7c6b03e01000000010000000000000000000000000000000000000000",
    "0000000000000000000000000000000000000000000000000000f03f000000000000f03f000000000000000000000000",
    "000000000101000000030000000000000001010000000102000000010000000000000000010000000000000000000000",
    "00000000000000140000000001000000000000f03f000000000000000000000000000000000000000000002440000000",
    "0000000000000000000000f03f0000000000000000000000000000000000000000000000000000000000000000000000",
    "000000f03f0000000000000000000000000000000000000000000000000000000000000000000000000000f03f010000",
    "00000000000000000000000000000000150105000000702e737470010000000700000000000000010000006300000000",
    "0000000000803f0000803f0000803f0000803f010000803f0100000030010000000000000000000000f1536500000000",
    "15cd5b0700f153650000000015cd5b0700000000",
);

fn shell_golden() -> Vec<u8> {
    from_hex(SHELL_GOLDEN_V1)
}

#[test]
fn shells_are_written_as_the_golden_bytes() {
    assert_eq!(
        codec::write_shells(&[shell_record()]).unwrap(),
        from_hex(SHELL_GOLDEN_V3)
    );
}

#[test]
fn the_shell_golden_bytes_of_each_version_are_read() {
    for (golden, version) in [(shell_golden(), 1), (from_hex(SHELL_GOLDEN_V3), 3)] {
        assert_the_golden_shell(&golden, version);
    }
}

/// ゴールデンのバイト列 `golden`（区画 `SHEL` の版 `version`）が、`shell_record` のルートの形状のシェルとして読める
fn assert_the_golden_shell(golden: &[u8], version: u16) {
    let expected = shell_record();
    let [shell] = codec::read_shells(golden, version)
        .unwrap()
        .try_into()
        .unwrap();
    assert_eq!(shell.entity_id, expected.entity_id);
    assert_eq!(shell.face_ids, expected.face_ids);
    assert_eq!(shell.source, expected.source);
    assert_eq!(
        shell.placement.map(|placement| placement.to_matrix()),
        expected.placement.map(|placement| placement.to_matrix())
    );
    assert_eq!(shell.display, expected.display);
    let (read, written) = (shell.brep.records(), expected.brep.records());
    assert_eq!(read.tolerance, written.tolerance);
    assert_eq!(read.vertices, written.vertices);
    assert_eq!(read.faces[0].loops, written.faces[0].loops);
}

#[test]
fn breps_that_no_shell_refers_to_are_rejected() {
    // 2 つ目の表を足し、どのシェルも指さないようにする（表の数を 2 にして、同じ表をもう 1 つ書く）
    let golden = shell_golden();
    let brep_end = {
        let mut out = ByteWriter::default();
        codec::write_brep(&mut out, &shell_record().brep.records()).unwrap();
        4 + out.into_bytes().len()
    };
    let mut broken = 2_u32.to_le_bytes().to_vec();
    broken.extend_from_slice(&golden[4..brep_end]);
    broken.extend_from_slice(&golden[4..]);
    assert_eq!(codec::read_shells(&broken, 2).unwrap_err(), "breps");
}

#[test]
fn breps_whose_edges_or_loops_do_not_fit_are_rejected() {
    use crate::product_shape::test_fixtures::tetrahedron_brep;
    use crate::product_shape::{Brep, ProductShellRecord, SimilarityTransform3D};
    // 頂点を稜線から離した表と、ループの稜線の使用の向きを逆にした表は、表に足す処理は通るが、保存する表なら
    // 必ず満たす性質に合わない
    let mut moved = tetrahedron_brep().records();
    moved.vertices[0].point = geo_topology::Point3D::new(5.0, 5.0, 5.0);
    let mut reversed = tetrahedron_brep().records();
    reversed.faces[0].loops[0][0].1 = !reversed.faces[0].loops[0][0].1;
    for records in [moved, reversed] {
        let face = face_records().remove(1);
        let shell = ProductShellRecord {
            entity_id: EntityId::from_uuid(uuid(30)),
            brep: std::sync::Arc::new(
                Brep::from_records(records, &crate::product_shape::geometry_tolerances()).unwrap(),
            ),
            placement: Some(SimilarityTransform3D::identity()),
            face_ids: (0..4)
                .map(|index| FaceId::from_uuid(uuid(31 + index)))
                .collect(),
            source: None,
            display: face.display,
            attributes: face.attributes,
            metadata: face.metadata,
        };
        let bytes = codec::write_shells(&[shell]).unwrap();
        assert_eq!(
            codec::read_shells(&bytes, section_version(SHEL)).unwrap_err(),
            "brep"
        );
    }
}

#[test]
fn times_before_1970_are_written_as_floored_seconds_and_positive_nanoseconds() {
    // 1.5 秒前は、秒 -2 とナノ秒 500,000,000 で書き、同じ時刻に読む
    let time = Timestamp::new(-1, -500_000_000).unwrap();
    let mut records = face_records();
    for record in &mut records {
        record.metadata.created_at = time;
        record.metadata.modified_at = time;
    }
    let model = SpaceModel {
        shapes: ProductShapeStore::from_records(
            records.clone(),
            Vec::new(),
            ProductStructureRecord::default(),
        )
        .unwrap(),
        ..sample_model()
    };
    let bytes = bytes(&model);
    let mut written = (-2_i64).to_le_bytes().to_vec();
    written.extend_from_slice(&500_000_000_u32.to_le_bytes());
    assert!(bytes.windows(written.len()).any(|window| window == written));
    let (read_model, _) = read(&bytes).unwrap();
    assert_same_faces(&read_model.shapes.records(), &records);
}

/// 押し出しの面を持つ B-rep の表のシェル（NURBS 曲線と楕円を押し出した面）
fn extrusion_shells() -> Vec<crate::product_shape::ProductShellRecord> {
    use crate::product_shape::test_fixtures::{extruded_arch_brep, extruded_ellipse_brep};
    use crate::product_shape::{ProductShellRecord, SimilarityTransform3D};
    [(extruded_arch_brep(), 40), (extruded_ellipse_brep(), 50)]
        .into_iter()
        .map(|(brep, id)| {
            let face = face_records().remove(1);
            let face_count = brep.records().faces.len();
            ProductShellRecord {
                entity_id: EntityId::from_uuid(uuid(id)),
                brep: std::sync::Arc::new(brep),
                placement: Some(SimilarityTransform3D::identity()),
                face_ids: (0..face_count)
                    .map(|index| FaceId::from_uuid(uuid(id + 1 + index as u128)))
                    .collect(),
                source: None,
                display: face.display,
                attributes: face.attributes,
                metadata: face.metadata,
            }
        })
        .collect()
}

#[test]
fn extrusion_surfaces_are_written_and_read_back() {
    use geo_shapes::SurfaceRef;
    let shells = extrusion_shells();
    let bytes = codec::write_shells(&shells).unwrap();
    let read = codec::read_shells(&bytes, section_version(SHEL)).unwrap();
    assert_eq!(read.len(), shells.len());
    for (read, written) in read.iter().zip(&shells) {
        assert!(read.brep.validate().is_valid());
        let (read, written) = (read.brep.records(), written.brep.records());
        assert_eq!(read.faces.len(), written.faces.len());
        let mut extrusions = 0;
        for (a, b) in read.faces.iter().zip(&written.faces) {
            assert_eq!((a.same_sense, &a.loops), (b.same_sense, &b.loops));
            let (SurfaceRef::Extrusion(a), SurfaceRef::Extrusion(b)) = (&a.surface, &b.surface)
            else {
                continue;
            };
            extrusions += 1;
            assert_eq!(a.extrusion(), b.extrusion());
            for (u, v) in [(0.0, 0.0), (0.3, 0.6), (1.0, 1.0)] {
                assert_eq!(a.point_at_uv(u, v), b.point_at_uv(u, v));
            }
        }
        assert_eq!(extrusions, 1);
    }
    // 書き直しても、同じバイト列になる
    assert_eq!(codec::write_shells(&read).unwrap(), bytes);
}

#[test]
fn nurbs_surface_periods_are_written_and_read_back() {
    use crate::product_shape::test_fixtures::periodic_nurbs_tube_brep;
    use geo_shapes::SurfaceRef;
    let mut shells = extrusion_shells();
    shells.truncate(1);
    shells[0].brep = Arc::new(periodic_nurbs_tube_brep());
    let face_count = shells[0].brep.records().faces.len();
    shells[0].face_ids = (0..face_count)
        .map(|index| FaceId::from_uuid(uuid(60 + index as u128)))
        .collect();
    let bytes = codec::write_shells(&shells).unwrap();
    let read = codec::read_shells(&bytes, section_version(SHEL)).unwrap();
    assert!(read[0].brep.validate().is_valid());
    let periods: Vec<_> = read[0]
        .brep
        .records()
        .faces
        .iter()
        .filter_map(|face| match &face.surface {
            SurfaceRef::Nurbs(surface) => Some(surface.periods()),
            _ => None,
        })
        .collect();
    assert_eq!(periods, vec![(Some(1.0), None)]);
    assert_eq!(codec::write_shells(&read).unwrap(), bytes);
}

#[test]
fn extrusion_periods_are_written_and_read_back() {
    use crate::product_shape::test_fixtures::periodic_extrusion_tube_brep;
    use geo_shapes::SurfaceRef;
    let mut shells = extrusion_shells();
    shells.truncate(1);
    shells[0].brep = Arc::new(periodic_extrusion_tube_brep());
    let face_count = shells[0].brep.records().faces.len();
    shells[0].face_ids = (0..face_count)
        .map(|index| FaceId::from_uuid(uuid(70 + index as u128)))
        .collect();
    let bytes = codec::write_shells(&shells).unwrap();
    let read = codec::read_shells(&bytes, section_version(SHEL)).unwrap();
    assert!(read[0].brep.validate().is_valid());
    let periods: Vec<_> = read[0]
        .brep
        .records()
        .faces
        .iter()
        .filter_map(|face| match &face.surface {
            SurfaceRef::Extrusion(surface) => Some(surface.periods()),
            _ => None,
        })
        .collect();
    assert_eq!(periods, vec![(Some(1.0), None)]);
    assert_eq!(codec::write_shells(&read).unwrap(), bytes);

    // 楕円の押し出しの面（周期を曲線の型が決める）に周期の印 1 を書いたファイルと、知らない印のファイルは開かない
    let ellipse = extrusion_shells().split_off(1);
    let mut bytes = codec::write_shells(&ellipse).unwrap();
    let flag = extrusion_period_flag_position(&bytes);
    assert_eq!(bytes[flag], 0);
    for flag_value in [1, 2] {
        bytes[flag] = flag_value;
        assert_eq!(
            codec::read_shells(&bytes, section_version(SHEL)).unwrap_err(),
            "brep.face.surface.period"
        );
    }
}

/// 楕円の押し出しの面のシェルの区画 `bytes` の、押し出しの面の周期の印の位置（押し出しのベクトルの後。同じ値は上の
/// 断面の楕円の中心にも書くが、面は稜線の後に書くので、最後に出てくるもの）
fn extrusion_period_flag_position(bytes: &[u8]) -> usize {
    use crate::product_shape::test_fixtures::EXTRUSION;
    let vector: Vec<u8> = EXTRUSION
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect();
    let at = bytes
        .windows(vector.len())
        .rposition(|window| window == vector.as_slice())
        .expect("the extrusion vector is written");
    at + vector.len()
}

/// B-rep `brep` を持つ、シェル 1 つの区画を書いた値（面の ID は `first_id` から）
fn shell_bytes_of(brep: geo_topology::Brep<f64>, first_id: u128) -> Vec<u8> {
    let mut shells = extrusion_shells();
    shells.truncate(1);
    shells[0].brep = Arc::new(brep);
    let face_count = shells[0].brep.records().faces.len();
    shells[0].face_ids = (0..face_count)
        .map(|index| FaceId::from_uuid(uuid(first_id + index as u128)))
        .collect();
    codec::write_shells(&shells).unwrap()
}

#[test]
fn surfaces_of_revolution_are_written_and_read_back() {
    use crate::product_shape::test_fixtures::{revolved_ring_brep, revolved_vase_brep};
    use geo_shapes::SurfaceRef;
    let tau = Some(std::f64::consts::TAU);
    for (brep, first_id, period) in [
        (revolved_vase_brep(), 80, None),
        (revolved_ring_brep(), 90, Some(1.0)),
    ] {
        let bytes = shell_bytes_of(brep, first_id);
        let read = codec::read_shells(&bytes, section_version(SHEL)).unwrap();
        assert!(read[0].brep.validate().is_valid());
        let periods: Vec<_> = read[0]
            .brep
            .records()
            .faces
            .iter()
            .filter_map(|face| match &face.surface {
                SurfaceRef::Revolution(surface) => Some(surface.periods()),
                _ => None,
            })
            .collect();
        assert_eq!(periods, vec![(tau, period)]);
        assert_eq!(codec::write_shells(&read).unwrap(), bytes);
        // 版 2 の区画に回転の面の種類があれば、壊れたファイル
        assert_eq!(
            codec::read_shells(&bytes, 2).unwrap_err(),
            "brep.face.surface"
        );
    }
}

/// B-rep `brep` を持つシェル 1 つの区画の値で、表を、面の曲面を `change` で変えた表に入れ替えたもの
fn shell_bytes_with_surfaces(
    brep: geo_topology::Brep<f64>,
    first_id: u128,
    change: impl Fn(&geo_shapes::SurfaceRef<f64>) -> Option<geo_shapes::SurfaceRef<f64>>,
) -> Vec<u8> {
    let records = brep.records();
    let mut changed = records.clone();
    for face in &mut changed.faces {
        if let Some(surface) = change(&face.surface) {
            face.surface = surface;
        }
    }
    let brep_bytes = |records: &geo_topology::BrepRecords<f64>| {
        let mut out = ByteWriter::default();
        codec::write_brep(&mut out, records).unwrap();
        out.into_bytes()
    };
    let (plain, changed) = (brep_bytes(&records), brep_bytes(&changed));
    let mut bytes = shell_bytes_of(brep, first_id);
    let at = bytes
        .windows(plain.len())
        .position(|window| window == plain.as_slice())
        .expect("the B-rep is written");
    bytes.splice(at..at + plain.len(), changed);
    bytes
}

#[test]
fn a_slanted_axis_of_revolution_is_read_back_unchanged() {
    use crate::product_shape::test_fixtures::revolved_ring_brep;
    use geo_shapes::{RevolutionSurface3D, SurfaceRef};
    // 正規化した (1, 1, 7) は、正規化し直すと最後の桁が変わる
    let slanted =
        geo_primitives::Direction3D::from_vector(geo_topology::Vector3D::new(1.0, 1.0, 7.0))
            .unwrap();
    let bytes = shell_bytes_with_surfaces(revolved_ring_brep(), 90, |surface| match surface {
        SurfaceRef::Revolution(surface) => Some(SurfaceRef::Revolution(
            RevolutionSurface3D::new(surface.curve().clone(), surface.axis_point(), slanted)?
                .with_v_period()?,
        )),
        _ => None,
    });
    let read = codec::read_shells(&bytes, section_version(SHEL)).unwrap();
    assert_eq!(codec::write_shells(&read).unwrap(), bytes);
}

#[test]
fn an_axis_of_revolution_that_does_not_give_a_direction_is_rejected() {
    use crate::product_shape::test_fixtures::revolved_ring_brep;
    let written = shell_bytes_of(revolved_ring_brep(), 90);
    // 輪の表では、軸の向き (0, 0, 1) は同じ値の並びの最初
    let axis: Vec<u8> = [0.0_f64, 0.0, 1.0]
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect();
    let at = written
        .windows(axis.len())
        .position(|window| window == axis.as_slice())
        .expect("the axis is written");
    // 有限でない値と、有限でも長さが f64 を超える（正規化すると零になる）値
    for x in [f64::NAN, f64::MAX] {
        let mut bytes = written.clone();
        bytes[at..at + 8].copy_from_slice(&x.to_le_bytes());
        assert_eq!(
            codec::read_shells(&bytes, section_version(SHEL)).unwrap_err(),
            "brep.face.surface",
            "x = {x}"
        );
    }
}

#[test]
fn a_period_mark_that_does_not_fit_the_curve_of_revolution_is_rejected() {
    use crate::product_shape::test_fixtures::{revolved_ring_brep, revolved_vase_brep};
    // 回転の面だけの表（輪）では、周期の印は、軸の向き (0, 0, 1) の後（同じ値の並びの最初。シェルの配置の行列は
    // 表の後）
    let axis: Vec<u8> = [0.0_f64, 0.0, 1.0]
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect();
    let flag_of = |bytes: &[u8]| {
        bytes
            .windows(axis.len())
            .position(|window| window == axis.as_slice())
            .expect("the axis is written")
            + axis.len()
    };
    let mut ring = shell_bytes_of(revolved_ring_brep(), 90);
    let flag = flag_of(&ring);
    assert_eq!(ring[flag], 1);
    // 知らない印
    ring[flag] = 2;
    assert_eq!(
        codec::read_shells(&ring, section_version(SHEL)).unwrap_err(),
        "brep.face.surface.period"
    );
    // 開いた曲線の面（壺）に周期の印 1 を書いたファイルは、表を戻す処理が開かない
    let bytes = shell_bytes_with_surfaces(revolved_vase_brep(), 80, |surface| match surface {
        geo_shapes::SurfaceRef::Revolution(surface) => Some(geo_shapes::SurfaceRef::Revolution(
            surface.clone().with_v_period()?,
        )),
        _ => None,
    });
    assert_eq!(
        codec::read_shells(&bytes, section_version(SHEL)).unwrap_err(),
        "brep"
    );
}

#[test]
fn a_face_on_a_periodic_nurbs_surface_is_not_written_to_the_face_section() {
    let mut faces = face_records();
    faces[1].geometry = Arc::new(ProductFaceGeometry::Surface(
        plane().with_periods(true, false),
    ));
    assert!(matches!(
        codec::write_faces(&faces),
        Err(SpaceModelFileError::Format(
            cam_core::BinaryFormatError::InvalidPayload("face.surface.period")
        ))
    ));
}

#[test]
fn the_shell_section_is_written_in_version_3_and_version_1_has_no_extrusion() {
    let shells = extrusion_shells();
    let bytes = codec::write_shells(&shells).unwrap();
    assert_eq!(section_version(SHEL), 3);
    // 版 1 の区画に押し出しの面の種類があれば、壊れたファイル（B-rep の表は、シェルの前にあり、版 1 と同じ並び）
    assert_eq!(
        codec::read_shells(&bytes, 1).unwrap_err(),
        "brep.face.surface"
    );
    // 押し出しの面のない版 1 の区画は読める
    codec::read_shells(&shell_golden(), 1).unwrap();
}

#[test]
fn an_extrusion_vector_that_is_zero_is_rejected() {
    use crate::product_shape::test_fixtures::EXTRUSION;
    let bytes = codec::write_shells(&extrusion_shells()[..1]).unwrap();
    // 押し出しのベクトル（面の表は頂点・稜線の後なので、同じ値の並びの最後）を 0 にする
    let vector: Vec<u8> = EXTRUSION
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect();
    let at = bytes
        .windows(vector.len())
        .rposition(|window| window == vector.as_slice())
        .unwrap();
    let mut broken = bytes.clone();
    broken[at..at + vector.len()].fill(0);
    assert_eq!(
        codec::read_shells(&broken, section_version(SHEL)).unwrap_err(),
        "brep.face.surface"
    );
}

#[test]
fn the_model_reader_honors_the_shell_version_in_the_section_header() {
    let model = bytes(&sample_model());
    let old_file = with_extra_section(&model, SHEL, 1, 0, &shell_golden());
    let (loaded, _) = read(&old_file).unwrap();
    let [shell] = loaded.shapes.shell_records().try_into().unwrap();
    assert_eq!(shell.entity_id, shell_record().entity_id);

    let extrusion_body = codec::write_shells(&extrusion_shells()[..1]).unwrap();
    let current_file = with_extra_section(&model, SHEL, 3, 0, &extrusion_body);
    let (loaded, _) = read(&current_file).unwrap();
    let [shell] = loaded.shapes.shell_records().try_into().unwrap();
    assert!(
        shell
            .brep
            .records()
            .faces
            .iter()
            .any(|face| matches!(face.surface, geo_shapes::SurfaceRef::Extrusion(_)))
    );

    let mislabeled = with_extra_section(&model, SHEL, 1, 0, &extrusion_body);
    assert!(matches!(
        read(&mislabeled),
        Err(SpaceModelFileError::InvalidSection {
            kind: SHEL,
            field: "brep.face.surface",
        })
    ));
}

fn occurrence_id(value: u128) -> OccurrenceId {
    OccurrenceId::from_uuid(uuid(value))
}

/// 部品の定義（四面体のシェル `uuid(200)`）を、アセンブリの定義の中に 2 か所置き、アセンブリを根の出現で置いた
/// 製品構造と、ルートの形状のシェル（`uuid(210)`）を持つ空間モデル。加工の対象は、2 つ目の出現の面と、ルートの
/// 形状のシェルの面
fn model_with_structure() -> SpaceModel {
    use crate::product_shape::test_fixtures::tetrahedron_brep;
    use crate::product_shape::{
        OccurrenceRecord, PartDefinitionId, PartDefinitionRecord, PartDefinitionSource,
        ProductShellRecord, SimilarityTransform3D,
    };
    use std::sync::Arc;
    let brep = Arc::new(tetrahedron_brep());
    let face = face_records().remove(1);
    let shell = |id: u128, placement| ProductShellRecord {
        entity_id: EntityId::from_uuid(uuid(id)),
        brep: Arc::clone(&brep),
        placement,
        face_ids: (1..=4)
            .map(|index| FaceId::from_uuid(uuid(id + index)))
            .collect(),
        source: None,
        display: face.display.clone(),
        attributes: face.attributes.clone(),
        metadata: face.metadata.clone(),
    };
    let translation = |x: f64, z: f64| {
        SimilarityTransform3D::translation(geo_algorithms::Vector3D::new(x, 0.0, z))
    };
    let shells = vec![shell(200, None), shell(210, Some(translation(0.0, 50.0)))];
    let assembly = PartDefinitionId::from_uuid(uuid(220));
    let part = PartDefinitionId::from_uuid(uuid(221));
    let occurrence = |id: u128, definition, parent, x| OccurrenceRecord {
        id: occurrence_id(id),
        definition,
        parent,
        placement: translation(x, 0.0),
        name: format!("出現 {id}"),
        source: Some(id as u64),
    };
    let structure = ProductStructureRecord {
        definitions: vec![
            PartDefinitionRecord {
                id: assembly,
                name: "アセンブリ".to_string(),
                shells: Vec::new(),
                source: Some(PartDefinitionSource {
                    file_name: "a.stp".to_string(),
                    product: 52,
                }),
            },
            PartDefinitionRecord {
                id: part,
                name: "部品".to_string(),
                shells: vec![EntityId::from_uuid(uuid(200))],
                source: None,
            },
        ],
        occurrences: vec![
            occurrence(230, assembly, None, 0.0),
            occurrence(231, part, Some(assembly), 100.0),
            occurrence(232, part, Some(assembly), 200.0),
        ],
    };
    let mut sequences = sequence_records();
    sequences[0].target_faces = vec![
        FaceReference::new(
            vec![occurrence_id(230), occurrence_id(232)],
            FaceId::from_uuid(uuid(201)),
        ),
        FaceReference::root(FaceId::from_uuid(uuid(211))),
    ];
    SpaceModel {
        shapes: ProductShapeStore::from_records(face_records(), shells, structure).unwrap(),
        sequences: MachiningSequenceStore::from_records(sequences).unwrap(),
        ..sample_model()
    }
}

#[test]
fn product_structures_round_trip_with_the_targets_on_the_occurrences() {
    let model = model_with_structure();
    let written = bytes(&model);
    assert!(written.windows(4).any(|kind| kind == INST));
    let (loaded, _) = read(&written).unwrap();

    assert_eq!(
        loaded.shapes.structure_record(),
        model.shapes.structure_record()
    );
    let shells = loaded.shapes.shell_records();
    assert_eq!(shells.len(), 2);
    // 定義のシェルは配置を持たず、ルートの形状のシェルは配置を持つ
    assert!(shells[0].placement.is_none());
    assert!(shells[1].placement.is_some());
    for (after, before) in shells.iter().zip(model.shapes.shell_records()) {
        assert_eq!(
            (after.entity_id, &after.face_ids),
            (before.entity_id, &before.face_ids)
        );
    }
    assert_eq!(loaded.sequences.records(), model.sequences.records());
    // 定義を 2 か所に置いても、面の ID は定義の面の数だけ。面の参照は、置いた所ごと
    let references = loaded.shapes.face_references();
    assert_eq!(references.len(), 2 + 4 + 2 * 4);
    for target in &loaded.sequences.records()[0].target_faces {
        assert!(references.contains(target), "{target}");
    }
    // 開いて何も変えずに保存し直すと、同じバイト列になる
    assert_eq!(bytes(&loaded), written);
}

#[test]
fn models_without_a_product_structure_do_not_write_the_structure_section() {
    for model in [sample_model(), model_with_shells()] {
        assert!(!bytes(&model).windows(4).any(|kind| kind == INST));
    }
}

#[test]
fn files_of_the_previous_versions_open_with_root_shells_and_targets_without_paths() {
    // 区画 `MSEQ` が版 2 のファイルに、版 1 の区画 `SHEL` を足す（出現ごとにシェルを持つ、前の版のファイル）
    let old = with_extra_section(
        &from_hex(GOLDEN_V3),
        SHEL,
        1,
        SECTION_REQUIRED,
        &shell_golden(),
    );
    let (model, _) = read(&old).unwrap();
    // シェルは、配置を持つルートの形状のシェルで、製品構造はない
    let [shell] = model.shapes.shell_records().try_into().unwrap();
    assert!(shell.placement.is_some());
    assert_eq!(
        model.shapes.structure_record(),
        ProductStructureRecord::default()
    );
    // 加工の対象は、前の版の面の ID のままの、道筋のない参照
    assert_eq!(model.sequences.records(), sequence_records());
    // シェルの面は、道筋のない参照で指せる
    assert!(
        model
            .shapes
            .face_references()
            .contains(&FaceReference::root(shell.face_ids[0]))
    );
    // 書き直すと、今の版の区画になり、加工の対象も変わらない
    let (rewritten, _) = read(&bytes(&model)).unwrap();
    assert_eq!(rewritten.sequences.records(), sequence_records());
}

/// シェル `shells` の区画（今の版）と、中身が `structure` の区画 `INST` を、`sample_model` のバイト列に足す（保管先を
/// 通さずに書く）
fn with_structure(
    shells: &[crate::product_shape::ProductShellRecord],
    structure: &[u8],
) -> Vec<u8> {
    let file = with_extra_section(
        &bytes(&sample_model()),
        SHEL,
        section_version(SHEL),
        SECTION_REQUIRED,
        &codec::write_shells(shells).unwrap(),
    );
    with_extra_section(&file, INST, 1, SECTION_REQUIRED, structure)
}

#[test]
fn broken_product_structures_are_rejected_with_the_reason() {
    use crate::product_shape::{OccurrenceRecord, PartDefinitionId};
    let model = model_with_structure();
    let shells = model.shapes.shell_records();
    let structure = model.shapes.structure_record();
    let file = |structure: &ProductStructureRecord| {
        with_structure(
            &shells,
            &codec::write_structure(structure, &shells).unwrap(),
        )
    };
    let rejected = |file: &[u8]| match read(file) {
        Err(SpaceModelFileError::ProductShape(error)) => error,
        other => panic!("the structure is rejected: {other:?}"),
    };
    read(&file(&structure)).unwrap();
    let (assembly, part) = (structure.definitions[0].id, structure.definitions[1].id);

    // 定義の参照が輪になる（部品の中に、アセンブリを置く）
    let mut cycle = structure.clone();
    cycle.occurrences.push(OccurrenceRecord {
        id: occurrence_id(240),
        definition: assembly,
        parent: Some(part),
        ..structure.occurrences[1].clone()
    });
    assert!(matches!(
        rejected(&file(&cycle)),
        ProductShapeRestoreError::DefinitionCycle(_)
    ));
    // 出現の定義・親の定義がない
    let missing = PartDefinitionId::from_uuid(uuid(299));
    for broken in [
        |occurrence: &mut OccurrenceRecord, missing| occurrence.definition = missing,
        |occurrence: &mut OccurrenceRecord, missing| occurrence.parent = Some(missing),
    ] {
        let mut unknown = structure.clone();
        broken(&mut unknown.occurrences[1], missing);
        assert_eq!(
            rejected(&file(&unknown)),
            ProductShapeRestoreError::UnknownDefinition(missing)
        );
    }
    // 出現の ID が重なる
    let mut same_occurrence = structure.clone();
    same_occurrence.occurrences[2].id = same_occurrence.occurrences[1].id;
    assert_eq!(
        rejected(&file(&same_occurrence)),
        ProductShapeRestoreError::DuplicateOccurrence(structure.occurrences[1].id)
    );
    // 面の ID が、定義のシェルとルートの形状のシェルの間で重なる
    let mut same_face = shells.clone();
    same_face[1].face_ids[0] = same_face[0].face_ids[0];
    assert_eq!(
        rejected(&with_structure(
            &same_face,
            &codec::write_structure(&structure, &same_face).unwrap()
        )),
        ProductShapeRestoreError::DuplicateFace(shells[0].face_ids[0])
    );
    // 定義のシェルを、どの定義も使わない
    let mut unused = structure.clone();
    unused.definitions[1].shells.clear();
    assert_eq!(
        rejected(&file(&unused)),
        ProductShapeRestoreError::ShellNotInOneDefinition(shells[0].entity_id)
    );
    // 定義が、ルートの形状のシェルを持つ
    let mut placed = structure.clone();
    placed.definitions[1].shells.push(shells[1].entity_id);
    assert_eq!(
        rejected(&file(&placed)),
        ProductShapeRestoreError::RootShellInDefinition(shells[1].entity_id)
    );

    // 定義のシェルの番号が、区画 `SHEL` にない（シェルの順を入れ替えて書いた区画を、1 つ目のシェルだけと読む）
    let reversed: Vec<_> = shells.iter().rev().cloned().collect();
    let out_of_range = with_structure(
        &shells[..1],
        &codec::write_structure(&structure, &reversed).unwrap(),
    );
    assert!(matches!(
        read(&out_of_range),
        Err(SpaceModelFileError::InvalidSection {
            kind: INST,
            field: "inst.definition.shells"
        })
    ));
    // 外の定義は、今の版では持たない
    let mut external = codec::write_structure(&ProductStructureRecord::default(), &[]).unwrap();
    external[4..8].copy_from_slice(&1_u32.to_le_bytes());
    assert!(matches!(
        read(&with_structure(&[], &external)),
        Err(SpaceModelFileError::InvalidSection {
            kind: INST,
            field: "inst.external_definitions"
        })
    ));
    // 定義のシェルがあるのに、区画 `INST` がない
    let without_structure = with_extra_section(
        &bytes(&sample_model()),
        SHEL,
        section_version(SHEL),
        SECTION_REQUIRED,
        &codec::write_shells(&shells).unwrap(),
    );
    assert_eq!(
        rejected(&without_structure),
        ProductShapeRestoreError::ShellNotInOneDefinition(shells[0].entity_id)
    );
}

#[test]
fn corrupted_files_with_a_product_structure_do_not_panic() {
    let bytes = bytes(&model_with_structure());
    let start = bytes.windows(4).position(|kind| kind == INST).unwrap();
    // 区画 `INST` と、その後ろを壊す
    for position in start..bytes.len() {
        for value in [0x00, 0x01, 0x7f, 0xff] {
            let mut corrupted = bytes.clone();
            corrupted[position] = value;
            let _ = read(&corrupted);
        }
        if position + 4 <= bytes.len() {
            let mut corrupted = bytes.clone();
            corrupted[position..position + 4].copy_from_slice(&u32::MAX.to_le_bytes());
            let _ = read(&corrupted);
        }
        let _ = read(&bytes[..position]);
    }
}

#[test]
fn hidden_occurrence_paths_round_trip_in_an_optional_section() {
    let mut model = model_with_structure();
    // 隠した道筋がなければ、区画を書かない
    assert!(!bytes(&model).windows(4).any(|kind| kind == VIEW));
    let hidden = vec![occurrence_id(230), occurrence_id(231)];
    model.shapes.set_path_visible(&hidden, false).unwrap();
    let written = bytes(&model);
    assert!(written.windows(4).any(|kind| kind == VIEW));

    let (loaded, _) = read(&written).unwrap();
    assert_eq!(loaded.shapes.hidden_paths(), &[hidden]);
    // 隠したのは表示だけで、加工の対象は変わらない
    assert_eq!(loaded.sequences.records(), model.sequences.records());
    assert_eq!(bytes(&loaded), written);
}

#[test]
fn hidden_paths_not_in_the_product_structure_are_kept() {
    // 製品構造にない道筋（部品のファイルが見つからないときなど）も、捨てずに書き戻す
    let body = codec::write_view(&[vec![occurrence_id(999)]]).unwrap();
    let original = with_extra_section(&bytes(&model_with_structure()), VIEW, 1, 0, &body);
    let (model, _) = read(&original).unwrap();
    assert_eq!(model.shapes.hidden_paths(), &[vec![occurrence_id(999)]]);
    assert!(
        model
            .shapes
            .tree_rows()
            .iter()
            .filter(|row| matches!(
                row.item,
                crate::product_shape::ProductTreeItem::Occurrence(_)
            ))
            .all(|row| row.shown)
    );
    assert_eq!(bytes(&model), original);
}

#[test]
fn broken_hidden_paths_are_rejected_with_the_reason() {
    let path = vec![occurrence_id(230)];
    for (paths, field) in [
        (vec![Vec::new()], "view.hidden_path"),
        (
            vec![vec![occurrence_id(230); MAX_OCCURRENCE_DEPTH + 1]],
            "view.hidden_path",
        ),
        (
            vec![path.clone(), path.clone()],
            "view.hidden_path.duplicate",
        ),
    ] {
        let body = codec::write_view(&paths).unwrap();
        let file = with_extra_section(&bytes(&model_with_structure()), VIEW, 1, 0, &body);
        assert!(
            matches!(
                read(&file),
                Err(SpaceModelFileError::InvalidSection { kind: VIEW, field: actual }) if actual == field
            ),
            "{field}"
        );
    }
}

#[test]
fn models_with_more_sections_than_the_reader_accepts_are_not_written() {
    // 今の版の区画（INFO・FACE・MSEQ・SHEL・INST）と、知らない区画で、読める上限ちょうどの区画のファイル
    let mut file = bytes(&model_with_structure());
    for index in 0..MAX_SECTIONS - 5 {
        file = with_extra_section(&file, *b"XTRA", index as u16 + 1, 0, b"");
    }
    let (mut model, _) = read(&file).unwrap();
    assert_eq!(bytes(&model), file);
    // 道筋を隠すと区画 `VIEW` が加わり、上限を超えるため、書かない（知らない区画は捨てない）
    model
        .shapes
        .set_path_visible(&[occurrence_id(230)], false)
        .unwrap();
    assert!(matches!(
        write_space_model(&mut Vec::new(), &model.snapshot(), &info()),
        Err(SpaceModelFileError::InvalidSectionTable("sections"))
    ));
}

/// モデルファイル `path` を、今のスレッドで読む
fn load(path: &Path) -> Result<(SpaceModel, SpaceModelSaveInfo), SpaceModelFileError> {
    let mut task = BackgroundTask::run_on_current_thread(|context: &TaskContext<_>| {
        load_space_model(path, context)
    });
    match task.take_outcome().expect("the reading has finished") {
        TaskOutcome::Succeeded(loaded) => Ok(loaded),
        TaskOutcome::Failed(error) => Err(error),
        outcome => panic!("the reading did not finish: {outcome:?}"),
    }
}

#[test]
fn loading_reports_the_bytes_read_and_stops_when_cancellation_is_requested() {
    let dir = std::env::temp_dir().join(format!(
        "redring-space-model-progress-test-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("model.rrm");
    save_space_model(&path, &sample_model().snapshot(), &info()).unwrap();
    let total = fs::metadata(&path).unwrap().len();

    // 読み終えたら、ファイルのバイト数すべてを読んだと知らせる
    let mut task = BackgroundTask::run_on_current_thread(|context: &TaskContext<_>| {
        load_space_model(&path, context)
    });
    assert_eq!(
        task.progress(),
        Some(SpaceModelFileProgress { done: total, total })
    );
    assert!(matches!(
        task.take_outcome(),
        Some(TaskOutcome::Succeeded(_))
    ));

    // 取り消しを頼んでから読み始めると、読まずに止める
    let (start, started) = std::sync::mpsc::channel::<()>();
    let reading_path = path.clone();
    let mut task = BackgroundTask::spawn("model-file-test", move |context: &TaskContext<_>| {
        started.recv().unwrap();
        load_space_model(&reading_path, context)
    })
    .unwrap_or_else(|_| panic!("the reading thread is spawned"));
    task.request_cancel();
    start.send(()).unwrap();
    let outcome = loop {
        if let Some(outcome) = task.take_outcome() {
            break outcome;
        }
        std::thread::yield_now();
    };
    assert!(matches!(outcome, TaskOutcome::Cancelled), "{outcome:?}");
    assert_eq!(task.progress(), None);
    let _ = fs::remove_dir_all(&dir);
}
