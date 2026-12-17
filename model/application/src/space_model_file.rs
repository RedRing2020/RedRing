//! 空間モデル（モデルファイル `.rrm`）の読み書き（設計: SPACE_MODEL_FILE_DESIGN.md）
//!
//! 成果物と同じ共通のヘッダ（種類 `RRMF`）の後ろに、区画を並べる。区画は、種類 `[u8; 4]`・版 `u16`・印 `u16`
//! （bit0: 必須）・長さ `u64` と中身を持つ。読む側が知らない必須の区画があれば開かず、知らない必須でない区画は
//! そのままのバイト列で持って、保存のときに書き戻す。
//!
//! 区画の中身のバイトの並びは `codec` に書く。読み込みは信用できない入力として扱う（個数・長さは残りのバイトの数で
//! 確かめてから確保する。区画は長さちょうどを読み終える）。

mod codec;
#[cfg(test)]
mod tests;

use std::fmt;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use cam_core::{ArtifactHeaderV1, ArtifactKind, ArtifactPayload, ExtAttribute, read_artifact_v1};
/// 共通のヘッダ・形式の誤り（[`SpaceModelFileError::Format`] の中身）と、読める共通のヘッダの大きい版
pub use cam_core::{BinaryFormatError, FORMAT_VERSION_MAJOR_V1};
use geo_entity::OccurrenceId;
use uuid::Uuid;

use crate::background_task::{TaskContext, TaskFailure};
use crate::binary_section::{ByteWriter, SECTION_REQUIRED, read_sections, write_section};
use crate::imported_toolpath::{
    ImportedToolpathRecord, ImportedToolpathRestoreError, ImportedToolpathStore,
};
use crate::machining_sequence::{
    MachiningOperationId, MachiningSequenceError, MachiningSequenceId, MachiningSequenceRecord,
    MachiningSequenceRestoreError, MachiningSequenceStore,
};
use crate::model_tolerance::ModelTolerance;
use crate::product_shape::{
    ProductFaceRecord, ProductShapeError, ProductShapeRestoreError, ProductShapeStore,
    ProductShellRecord, ProductStructureRecord, StepImportReport, StepShapes,
};

/// 読み込むモデルファイルの大きさの上限（バイト）
pub const MAX_SPACE_MODEL_FILE_BYTES: u64 = 2 << 30;

/// 区画の数の上限
const MAX_SECTIONS: usize = 64;

const INFO: [u8; 4] = *b"INFO";
const FACE: [u8; 4] = *b"FACE";
/// シェルのエンティティ（シェルがあるときだけ書く。面の ID を加工の対象から参照されるため、必須）
const SHEL: [u8; 4] = *b"SHEL";
/// 製品構造（部品の定義と出現。製品構造があるときだけ書く。定義のシェルの置き場と、加工の対象の面の参照の道筋を
/// 決めるため、必須）
const INST: [u8; 4] = *b"INST";
const MSEQ: [u8; 4] = *b"MSEQ";
/// 取り込んだ CL（必須でない区画。古い版のアプリは、そのまま書き戻す）
const CLDT: [u8; 4] = *b"CLDT";
/// 計算の条件を設定していない加工工程（必須でない区画。古い版のアプリは、すべての工程を設定したものとして読み、
/// そのまま書き戻す）
const NSET: [u8; 4] = *b"NSET";
/// 隠した出現の道筋（必須でない区画。隠した道筋があるときだけ書く。古い版のアプリは、すべて表示として読み、そのまま
/// 書き戻す）
const VIEW: [u8; 4] = *b"VIEW";
/// 区画 `INFO`・`MSEQ`・`SHEL` のほかの区画の版
const SECTION_VERSION: u16 = 1;
/// 区画 `INFO` の版（2: モデルの許容誤差を足した。1 も読み、モデルの許容誤差を既定の値にする）
const INFO_VERSION: u16 = 2;
/// 区画 `MSEQ` の版（2: 加工工程の属性に、工具を選んだツールライブラリの項目を足した。3: 加工の対象を、面の ID から
/// 面の参照（出現の道筋と面の ID の組）にした。1・2 も読み、加工の対象を道筋のない参照にする）
const MSEQ_VERSION: u16 = 3;
/// 区画 `SHEL` の版（2: B-rep の表の曲面の種類に、押し出しの面を足した。3: 配置を持たない定義のシェルと、NURBS 曲面の
/// 周期の印を足した。1・2 も読み、すべてのシェルをルートの形状のシェルにし、NURBS 曲面を周期のない曲面にする）
const SHEL_VERSION: u16 = 3;

/// 本モジュールが区画の種類 `kind` を書く版（これより新しい版の区画は、新しい版のアプリで保存したもの）
pub fn section_version(kind: [u8; 4]) -> u16 {
    match kind {
        INFO => INFO_VERSION,
        MSEQ => MSEQ_VERSION,
        SHEL => SHEL_VERSION,
        _ => SECTION_VERSION,
    }
}

/// 空間モデルの ID（全体で一意で、保存・読み込みで変えない）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SpaceModelId(Uuid);

impl SpaceModelId {
    /// ランダムな ID を作る
    pub(crate) fn new_random() -> Self {
        Self(Uuid::new_v4())
    }
}

impl fmt::Display for SpaceModelId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// 読む側が知らない、必須でない区画（そのまま書き戻す）
#[derive(Debug, Clone, PartialEq, Eq)]
struct PreservedSection {
    kind: [u8; 4],
    version: u16,
    flags: u16,
    /// 中身（書き替えないので、空間モデルの写しと共有する）
    body: Arc<[u8]>,
}

/// 空間モデル（モデルの許容誤差、製品形状と加工手順・加工工程、取り込んだ CL）
#[derive(Debug)]
pub struct SpaceModel {
    pub id: SpaceModelId,
    /// モデルの許容誤差（作るときに決める。形状を持たない間だけ、STEP の読み込みで決め直せる）
    tolerance: ModelTolerance,
    pub shapes: ProductShapeStore,
    pub sequences: MachiningSequenceStore,
    pub toolpaths: ImportedToolpathStore,
    /// 読んだファイルにあった、知らない必須でない区画（読んだ順）
    preserved: Vec<PreservedSection>,
    /// 読んだファイルの共通のヘッダの拡張属性（そのまま書き戻す）
    ext_attributes: Vec<ExtAttribute>,
}

/// ある時点の空間モデルの写し（モデルファイルに書く中身）
///
/// 面の形状・B-rep の表・CL・書き戻す区画は、空間モデルと共有する（写しを作っても、大きなデータはコピーしない）。
/// 写しを作った後に空間モデルを変えても、写しは変わらない。
#[derive(Debug)]
pub struct SpaceModelSnapshot {
    id: SpaceModelId,
    tolerance: ModelTolerance,
    faces: Vec<ProductFaceRecord>,
    shells: Vec<ProductShellRecord>,
    structure: ProductStructureRecord,
    hidden_paths: Vec<Vec<OccurrenceId>>,
    sequences: Vec<MachiningSequenceRecord>,
    toolpaths: Vec<ImportedToolpathRecord>,
    preserved: Vec<PreservedSection>,
    ext_attributes: Vec<ExtAttribute>,
}

impl SpaceModel {
    /// モデルの許容誤差
    pub fn tolerance(&self) -> ModelTolerance {
        self.tolerance
    }

    /// 今の空間モデルの写し（モデルファイルに書く中身）
    pub fn snapshot(&self) -> SpaceModelSnapshot {
        SpaceModelSnapshot {
            id: self.id,
            tolerance: self.tolerance,
            faces: self.shapes.records(),
            shells: self.shapes.shell_records(),
            structure: self.shapes.structure_record(),
            hidden_paths: self.shapes.hidden_paths().to_vec(),
            sequences: self.sequences.records(),
            toolpaths: self.toolpaths.records().to_vec(),
            preserved: self.preserved.clone(),
            ext_attributes: self.ext_attributes.clone(),
        }
    }

    /// 読んだ STEP の形状 `shapes` を製品形状に加え、読み込みの結果を返す
    ///
    /// 形状を持たないモデルでは、モデルの許容誤差を、形状を作ったときの許容誤差に決め直す（形状を加えられたとき
    /// だけ）。
    ///
    /// # Errors
    ///
    /// 形状を持つモデルで、形状を作ったときの許容誤差がモデルの許容誤差と違う場合
    /// （[`ProductShapeError::ModelToleranceMismatch`]）。加えた後の製品形状が上限を超える場合（何も加えない）。
    pub fn add_step_shapes(
        &mut self,
        shapes: StepShapes,
    ) -> Result<StepImportReport, ProductShapeError> {
        let tolerance = shapes.model_tolerance();
        if tolerance != self.tolerance && !self.shapes.is_empty() {
            return Err(ProductShapeError::ModelToleranceMismatch);
        }
        let report = self.shapes.add_step_shapes(shapes)?;
        self.tolerance = tolerance;
        Ok(report)
    }

    /// 加工手順 `sequence` から加工工程 `operation` を除き、その工程の取り込んだ CL も除く
    ///
    /// # Errors
    ///
    /// 保管していない加工手順、または加工手順にない加工工程の場合。
    pub fn remove_operation(
        &mut self,
        sequence: MachiningSequenceId,
        operation: MachiningOperationId,
    ) -> Result<(), MachiningSequenceError> {
        self.sequences.remove_operation(sequence, operation)?;
        self.toolpaths.remove(operation);
        Ok(())
    }

    /// 新しい ID で、モデルの許容誤差を `tolerance` にし、製品形状 `shapes` と加工手順 `sequences` を持ち、CL を
    /// 取り込んでいない空間モデルを作る
    pub fn new(
        tolerance: ModelTolerance,
        shapes: ProductShapeStore,
        sequences: MachiningSequenceStore,
    ) -> Self {
        Self {
            id: SpaceModelId::new_random(),
            tolerance,
            shapes,
            sequences,
            toolpaths: ImportedToolpathStore::new(),
            preserved: Vec::new(),
            ext_attributes: Vec::new(),
        }
    }
}

/// 保存したときの情報（区画 `INFO`）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpaceModelSaveInfo {
    /// 保存したプログラムの版
    pub program_version: String,
    /// 保存した時刻（UNIX 時刻のミリ秒）
    pub saved_at_ms: u64,
}

/// モデルファイルの読み書きの誤り
#[derive(Debug)]
pub enum SpaceModelFileError {
    /// ファイルを読めない・書けない
    Io(std::io::Error),
    /// ファイルが大きさの上限を超える
    TooLarge,
    /// 共通のヘッダ・形式の誤り（種類の違い・知らない版を含む）
    Format(cam_core::BinaryFormatError),
    /// 読む側が知らない必須の区画
    UnknownRequiredSection([u8; 4]),
    /// 読めない版の区画
    UnsupportedSectionVersion { kind: [u8; 4], version: u16 },
    /// 必須の区画がない
    MissingSection([u8; 4]),
    /// 同じ区画が 2 つある
    DuplicateSection([u8; 4]),
    /// 区画の並び（区画の数・区画の種類と長さ・余り）が正しくない（項目の名前）
    InvalidSectionTable(&'static str),
    /// 区画の中身が正しくない（区画と項目の名前）
    InvalidSection { kind: [u8; 4], field: &'static str },
    /// 製品形状の検証の誤り（ID の重なり・製品構造の誤り）
    ProductShape(ProductShapeRestoreError),
    /// 加工手順の検証の誤り（ID の重なり）
    MachiningSequence(MachiningSequenceRestoreError),
    /// 取り込んだ CL の検証の誤り（工程の重なり・読めない CL）
    ImportedToolpath(ImportedToolpathRestoreError),
}

impl fmt::Display for SpaceModelFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = |kind: &[u8; 4]| String::from_utf8_lossy(kind).into_owned();
        match self {
            Self::Io(error) => write!(f, "model file I/O error: {error}"),
            Self::TooLarge => write!(
                f,
                "the model file is larger than {MAX_SPACE_MODEL_FILE_BYTES} bytes"
            ),
            Self::Format(error) => write!(f, "invalid model file: {error}"),
            Self::UnknownRequiredSection(k) => write!(f, "unknown required section: {}", kind(k)),
            Self::UnsupportedSectionVersion { kind: k, version } => {
                write!(f, "unsupported version {version} of section {}", kind(k))
            }
            Self::MissingSection(k) => write!(f, "missing section: {}", kind(k)),
            Self::DuplicateSection(k) => write!(f, "duplicate section: {}", kind(k)),
            Self::InvalidSectionTable(field) => write!(f, "invalid section table: {field}"),
            Self::InvalidSection { kind: k, field } => {
                write!(f, "invalid section {}: {field}", kind(k))
            }
            Self::ProductShape(error) => write!(f, "invalid model file: {error}"),
            Self::MachiningSequence(error) => write!(f, "invalid model file: {error}"),
            Self::ImportedToolpath(error) => write!(f, "invalid model file: {error}"),
        }
    }
}

impl std::error::Error for SpaceModelFileError {}

impl From<std::io::Error> for SpaceModelFileError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<cam_core::BinaryFormatError> for SpaceModelFileError {
    fn from(error: cam_core::BinaryFormatError) -> Self {
        Self::Format(error)
    }
}

/// 空間モデルの写し `model` を、保存したときの情報 `info` とともにモデルファイルの形式で書く
///
/// # Errors
///
/// 書き込みの失敗、個数・長さが形式に収まらない場合、区画の数が読み込みの上限を超える場合。
pub(crate) fn write_space_model<W: Write>(
    writer: &mut W,
    model: &SpaceModelSnapshot,
    info: &SpaceModelSaveInfo,
) -> Result<(), SpaceModelFileError> {
    let mut sections = vec![
        (
            INFO,
            SECTION_REQUIRED,
            codec::write_info(model.id.0, model.tolerance, info)?,
        ),
        (FACE, SECTION_REQUIRED, codec::write_faces(&model.faces)?),
        (
            MSEQ,
            SECTION_REQUIRED,
            codec::write_sequences(&model.sequences)?,
        ),
    ];
    // シェルがなければ、区画を書かない（シェルのないモデルファイルは、区画を知らない前の版でも開ける）
    if !model.shells.is_empty() {
        sections.push((SHEL, SECTION_REQUIRED, codec::write_shells(&model.shells)?));
    }
    // 製品構造がなければ、区画を書かない
    let structure = &model.structure;
    if !structure.definitions.is_empty() || !structure.occurrences.is_empty() {
        sections.push((
            INST,
            SECTION_REQUIRED,
            codec::write_structure(structure, &model.shells)?,
        ));
    }
    // 隠した道筋がなければ、区画を書かない
    if !model.hidden_paths.is_empty() {
        sections.push((VIEW, 0, codec::write_view(&model.hidden_paths)?));
    }
    // 取り込んだ CL がなければ、区画を書かない
    if !model.toolpaths.is_empty() {
        sections.push((CLDT, 0, codec::write_toolpaths(&model.toolpaths)?));
    }
    // 計算の条件を設定していない工程がなければ、区画を書かない
    let not_set: Vec<MachiningOperationId> = model
        .sequences
        .iter()
        .flat_map(|sequence| &sequence.operations)
        .filter(|operation| !operation.conditions_set)
        .map(|operation| operation.id)
        .collect();
    if !not_set.is_empty() {
        sections.push((NSET, 0, codec::write_operations_not_set(&not_set)?));
    }
    // 読む側の区画の数の上限を超えるファイルは、書けても開けないため、書かない（書き戻す区画は捨てない）
    if sections.len() + model.preserved.len() > MAX_SECTIONS {
        return Err(SpaceModelFileError::InvalidSectionTable("sections"));
    }
    let mut payload = ByteWriter::default();
    // 書き戻す区画は、今の版で書いた区画と同じ種類（読めない版の CL と、その後で取り込んだ CL）でも、すべて残す
    payload.count(sections.len() + model.preserved.len(), "sections")?;
    for (kind, flags, body) in &sections {
        write_section(&mut payload, *kind, section_version(*kind), *flags, body);
    }
    for section in &model.preserved {
        write_section(
            &mut payload,
            section.kind,
            section.version,
            section.flags,
            &section.body,
        );
    }
    let payload = payload.into_bytes();
    let mut header = ArtifactHeaderV1::new(ArtifactKind::SpaceModel, payload.len() as u64);
    header.ext_attributes = model.ext_attributes.clone();
    header.write_to(writer)?;
    writer.write_all(&payload)?;
    Ok(())
}

/// モデルファイルの形式のバイト列から、空間モデルと保存したときの情報を読む
///
/// # Errors
///
/// 読み込みの失敗、形式の誤り（本体の後ろに余りがある場合を含む）、知らない必須の区画・読めない版の区画がある場合、
/// 必須の区画がない場合、ID が重なっている場合。
pub(crate) fn read_space_model<R: Read>(
    reader: &mut R,
) -> Result<(SpaceModel, SpaceModelSaveInfo), SpaceModelFileError> {
    let (header, payload) = read_artifact_v1(reader)?;
    if reader.read(&mut [0_u8; 1])? != 0 {
        return Err(SpaceModelFileError::InvalidSectionTable("trailing bytes"));
    }
    let ArtifactPayload::SpaceModel(payload) = payload else {
        return Err(cam_core::BinaryFormatError::ArtifactKindMismatch {
            expected: ArtifactKind::SpaceModel,
            found: header.kind,
        }
        .into());
    };
    let sections =
        read_sections(&payload, MAX_SECTIONS).map_err(SpaceModelFileError::InvalidSectionTable)?;
    let mut info = None;
    let mut faces = None;
    let mut shells = None;
    let mut structure = None;
    let mut sequences = None;
    let mut info_version = INFO_VERSION;
    let mut sequences_version = MSEQ_VERSION;
    let mut shells_version = SHEL_VERSION;
    let mut toolpaths = None;
    let mut not_set = None;
    let mut view = None;
    let mut preserved = Vec::new();
    for section in sections {
        let (kind, version, body) = (section.kind, section.version, section.body);
        // 必須でない区画は、読めない版なら知らない区画と同じに、そのまま書き戻す
        let readable_optional = section.required() || version == section_version(kind);
        let slot = match kind {
            INFO => Some(&mut info),
            FACE => Some(&mut faces),
            SHEL => Some(&mut shells),
            INST => Some(&mut structure),
            MSEQ => Some(&mut sequences),
            CLDT if readable_optional => Some(&mut toolpaths),
            NSET if readable_optional => Some(&mut not_set),
            VIEW if readable_optional => Some(&mut view),
            _ => None,
        };
        let Some(slot) = slot else {
            if section.required() {
                return Err(SpaceModelFileError::UnknownRequiredSection(kind));
            }
            preserved.push(PreservedSection {
                kind,
                version,
                flags: section.flags,
                body: Arc::from(body),
            });
            continue;
        };
        if slot.is_some() {
            return Err(SpaceModelFileError::DuplicateSection(kind));
        }
        // 区画 `INFO`・`MSEQ`・`SHEL` は前の版も読む。ほかの区画は、今の版だけを読む
        if version == 0 || version > section_version(kind) {
            return Err(SpaceModelFileError::UnsupportedSectionVersion { kind, version });
        }
        match kind {
            INFO => info_version = version,
            MSEQ => sequences_version = version,
            SHEL => shells_version = version,
            _ => {}
        }
        *slot = Some(body);
    }

    let section_error = |kind| move |field| SpaceModelFileError::InvalidSection { kind, field };
    let (id, tolerance, save_info) = codec::read_info(
        info.ok_or(SpaceModelFileError::MissingSection(INFO))?,
        info_version,
    )
    .map_err(section_error(INFO))?;
    let faces = codec::read_faces(faces.ok_or(SpaceModelFileError::MissingSection(FACE))?)
        .map_err(section_error(FACE))?;
    let shells = match shells {
        Some(bytes) => codec::read_shells(bytes, shells_version).map_err(section_error(SHEL))?,
        None => Vec::new(),
    };
    let structure = match structure {
        Some(bytes) => codec::read_structure(bytes, &shells).map_err(section_error(INST))?,
        None => ProductStructureRecord::default(),
    };
    let mut sequences = codec::read_sequences(
        sequences.ok_or(SpaceModelFileError::MissingSection(MSEQ))?,
        sequences_version,
    )
    .map_err(section_error(MSEQ))?;
    // 計算の条件を設定していない工程（区画がなければ、すべて設定した工程。手順にない工程の ID は使わない）
    if let Some(bytes) = not_set {
        let not_set: std::collections::HashSet<MachiningOperationId> =
            codec::read_operations_not_set(bytes)
                .map_err(section_error(NSET))?
                .into_iter()
                .collect();
        for operation in sequences
            .iter_mut()
            .flat_map(|sequence| &mut sequence.operations)
            .filter(|operation| not_set.contains(&operation.id))
        {
            operation.conditions_set = false;
        }
    }
    let toolpaths = match toolpaths {
        Some(bytes) => codec::read_toolpaths(bytes).map_err(section_error(CLDT))?,
        None => Vec::new(),
    };
    let mut shapes = ProductShapeStore::from_records(faces, shells, structure)
        .map_err(SpaceModelFileError::ProductShape)?;
    if let Some(bytes) = view {
        shapes.restore_hidden_paths(codec::read_view(bytes).map_err(section_error(VIEW))?);
    }
    let model = SpaceModel {
        id: SpaceModelId(id),
        tolerance,
        shapes,
        sequences: MachiningSequenceStore::from_records(sequences)
            .map_err(SpaceModelFileError::MachiningSequence)?,
        toolpaths: ImportedToolpathStore::from_records(toolpaths)
            .map_err(SpaceModelFileError::ImportedToolpath)?,
        preserved,
        ext_attributes: header.ext_attributes,
    };
    Ok((model, save_info))
}

/// 空間モデルの写し `model` をモデルファイル `path` に保存する（一時の名前で書き終えてから名前を変え、書きかけの
/// ファイルを残さない）
///
/// # Errors
///
/// 書き込み・名前の変更の失敗、個数・長さが形式に収まらない場合。
pub fn save_space_model(
    path: &Path,
    model: &SpaceModelSnapshot,
    info: &SpaceModelSaveInfo,
) -> Result<(), SpaceModelFileError> {
    platform_foundation::file::replace_file(path, &temporary_path(path), |file| {
        let mut writer = std::io::BufWriter::new(file);
        write_space_model(&mut writer, model, info)?;
        writer.flush()?;
        Ok(())
    })
}

/// モデルファイルの読み込みの進み具合（バイト数）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpaceModelFileProgress {
    /// 読んだバイト数
    pub done: u64,
    /// ファイルのバイト数
    pub total: u64,
}

/// 一度に読むバイト数の上限（この区切りごとに、進み具合を知らせ、取り消しを確かめる）
const READ_CHUNK_BYTES: usize = 1 << 20;

/// 読んだバイト数を `context` に知らせ、取り消しを頼まれていれば読むのをやめる読み手
struct ReportingReader<'a, R> {
    inner: R,
    context: &'a TaskContext<SpaceModelFileProgress>,
    done: u64,
    total: u64,
}

impl<R: Read> Read for ReportingReader<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.context.is_cancel_requested() {
            return Err(std::io::Error::other(
                "the model file reading was cancelled",
            ));
        }
        let limit = buf.len().min(READ_CHUNK_BYTES);
        let read = self.inner.read(&mut buf[..limit])?;
        self.done += read as u64;
        self.context.report_progress(SpaceModelFileProgress {
            done: self.done.min(self.total),
            total: self.total,
        });
        Ok(read)
    }
}

/// モデルファイル `path` を読む（読んだバイト数を `context` に知らせ、取り消しを頼まれていれば止める）
///
/// # Errors
///
/// ファイルを読めない場合、大きさの上限を超える場合、`read_space_model` の誤り。取り消しを頼まれて止めた場合
/// （[`TaskFailure::Cancelled`]）。
pub fn load_space_model(
    path: &Path,
    context: &TaskContext<SpaceModelFileProgress>,
) -> Result<(SpaceModel, SpaceModelSaveInfo), TaskFailure<SpaceModelFileError>> {
    let file = fs::File::open(path).map_err(|error| TaskFailure::Failed(error.into()))?;
    let total = file
        .metadata()
        .map_err(|error| TaskFailure::Failed(error.into()))?
        .len();
    if total > MAX_SPACE_MODEL_FILE_BYTES {
        return Err(TaskFailure::Failed(SpaceModelFileError::TooLarge));
    }
    // 開いた後に大きくなっても、上限より多くは読まない（上限を超えた分は、本体の後ろの余りの誤りになる）
    let mut reader = std::io::BufReader::new(ReportingReader {
        inner: file.take(MAX_SPACE_MODEL_FILE_BYTES + 1),
        context,
        done: 0,
        total,
    });
    read_space_model(&mut reader).map_err(|error| {
        // 取り消しで読むのをやめたときの誤りは、取り消しにする
        if context.is_cancel_requested() {
            TaskFailure::Cancelled
        } else {
            TaskFailure::Failed(error)
        }
    })
}

/// 保存の一時のファイルの名前（同じフォルダに置き、名前の変更で置き換える。保存ごとに違う名前にし、同時の保存・
/// ほかのファイルと重ならないようにする）
fn temporary_path(path: &Path) -> PathBuf {
    let mut name = std::ffi::OsString::from(".");
    name.push(path.file_name().unwrap_or_default());
    name.push(format!(".{}.tmp", Uuid::new_v4().simple()));
    path.with_file_name(name)
}
