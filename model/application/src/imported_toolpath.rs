//! 空間モデルに取り込んだ CL（ツールパスの成果物）の保管（設計: JOB_MANAGER_STORAGE_DESIGN.md 6 章、
//! SPACE_MODEL_FILE_DESIGN.md 3 章）
//!
//! 加工工程は CL を 1 つだけ持ち、取り込むたびに上書きする。CL は、取り込んだときの工程の改訂の番号と改訂の鍵を
//! 持ち、工程の改訂の鍵と違えば、今の条件の結果ではない（前の条件の CL は使わないため、改訂が進んだら除く）。
//! 取り込んだ後は、ジョブマネージャーの成果物に頼らない。

use std::collections::HashMap;
use std::fmt;
use std::num::NonZeroU32;
use std::sync::Arc;

use cam_core::read_toolpath_artifact_v1;

use job_domain::CamJobSource;

use crate::cam_simulation_workflow::{CamSimulationWorkflowResult, CamToolpathResult};
use crate::machining_sequence::{
    MachiningOperationId, MachiningRevisionKey, MachiningSequenceError, MachiningSequenceId,
    MachiningSequenceStore,
};

/// 取り込んだ CL の記録（保管先から取り出し、保管先に戻す中身）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedToolpathRecord {
    /// もとにした加工工程
    pub operation: MachiningOperationId,
    /// 取り込んだときの工程の改訂の番号
    pub revision: NonZeroU32,
    /// 取り込んだときの工程の改訂の鍵
    pub revision_key: MachiningRevisionKey,
    /// CL の編集の番号（0 は、計算の結果から編集していない）
    pub edit_number: u32,
    /// CL（ツールパスの成果物のバイト列。書き替えないので、空間モデルの写しと共有する）
    pub artifact: Arc<[u8]>,
}

/// 取り込んだ CL が、加工工程の今の条件の結果か
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportedToolpathState {
    /// 取り込んでいない
    None,
    /// 今の条件（工程の今の改訂）の結果
    Current,
}

/// 記録から保管先に戻すときの誤り
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportedToolpathRestoreError {
    /// 同じ加工工程の CL が 2 つある
    DuplicateOperation(MachiningOperationId),
    /// CL のバイト列がツールパスの成果物として読めない
    InvalidArtifact(MachiningOperationId),
}

impl fmt::Display for ImportedToolpathRestoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateOperation(id) => {
                write!(f, "duplicate imported toolpath of machining operation {id}")
            }
            Self::InvalidArtifact(id) => {
                write!(f, "invalid imported toolpath of machining operation {id}")
            }
        }
    }
}

impl std::error::Error for ImportedToolpathRestoreError {}

/// 取り込んだ CL の保管先（取り込んだ順に保持する）
#[derive(Debug, Default)]
pub struct ImportedToolpathStore {
    toolpaths: Vec<ImportedToolpathRecord>,
}

impl ImportedToolpathStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// 記録 `records` を、その順に持つ保管先を作る
    ///
    /// もとにした加工工程がない CL も、そのまま戻す（加工工程の参照が切れたときと同じく、勝手に消さない）。
    ///
    /// # Errors
    ///
    /// 同じ加工工程の CL が 2 つある場合、CL がツールパスの成果物として読めない場合。
    pub fn from_records(
        records: Vec<ImportedToolpathRecord>,
    ) -> Result<Self, ImportedToolpathRestoreError> {
        let mut store = Self::new();
        for record in records {
            if store.get(record.operation).is_some() {
                return Err(ImportedToolpathRestoreError::DuplicateOperation(
                    record.operation,
                ));
            }
            if read_toolpath_artifact_v1(&mut &record.artifact[..]).is_err() {
                return Err(ImportedToolpathRestoreError::InvalidArtifact(
                    record.operation,
                ));
            }
            store.toolpaths.push(record);
        }
        Ok(store)
    }

    /// 保持している CL の記録（取り込んだ順）
    pub fn records(&self) -> &[ImportedToolpathRecord] {
        &self.toolpaths
    }

    /// 加工工程 `operation` の CL のツールパス（取り込んでいない・読めないときは `None`）
    pub fn toolpath(&self, operation: MachiningOperationId) -> Option<cam_core::ToolPath<f64>> {
        let record = self.get(operation)?;
        read_toolpath_artifact_v1(&mut &record.artifact[..])
            .ok()
            .map(|(_, toolpath)| toolpath)
    }

    /// 加工工程 `operation` の CL を除く（なければ何もしない）。除いたら `true`
    pub fn remove(&mut self, operation: MachiningOperationId) -> bool {
        let before = self.toolpaths.len();
        self.toolpaths
            .retain(|toolpath| toolpath.operation != operation);
        self.toolpaths.len() != before
    }

    /// 加工工程 `operation` の CL
    fn get(&self, operation: MachiningOperationId) -> Option<&ImportedToolpathRecord> {
        self.toolpaths
            .iter()
            .find(|toolpath| toolpath.operation == operation)
    }

    /// 加工手順 `sequence` の加工工程 `operation` の今の改訂で計算した結果 `result` の CL を取り込む（前の CL は
    /// 上書きする）。取り込んだ CL が前と変われば `true`
    ///
    /// `result` のジョブの投入元が、その工程の今の改訂（工程の ID と今の改訂の鍵）でなければ、取り込まずに `false` を
    /// 返す（前の条件の結果を、今の条件の結果として持たない）。
    ///
    /// # Errors
    ///
    /// 保管していない加工手順、または加工手順にない加工工程の場合。
    pub fn import(
        &mut self,
        sequences: &MachiningSequenceStore,
        sequence: MachiningSequenceId,
        operation: MachiningOperationId,
        result: &CamSimulationWorkflowResult,
    ) -> Result<bool, MachiningSequenceError> {
        self.import_artifact(
            sequences,
            sequence,
            operation,
            result.source.as_ref(),
            &result.toolpath_artifact,
        )
    }

    /// 加工手順 `sequence` の加工工程 `operation` の今の改訂で計算したツールパス生成の結果 `result` の CL を取り込む
    /// （前の CL は上書きする）。取り込んだ CL が前と変われば `true`。取り込まない場合は `Self::import` と同じ
    ///
    /// # Errors
    ///
    /// 保管していない加工手順、または加工手順にない加工工程の場合。
    pub fn import_toolpath(
        &mut self,
        sequences: &MachiningSequenceStore,
        sequence: MachiningSequenceId,
        operation: MachiningOperationId,
        result: &CamToolpathResult,
    ) -> Result<bool, MachiningSequenceError> {
        self.import_artifact(
            sequences,
            sequence,
            operation,
            result.source.as_ref(),
            &result.artifact,
        )
    }

    /// 投入元 `source` のジョブの CL `artifact` を、加工手順 `sequence` の加工工程 `operation` の CL として取り込む
    /// （投入元がその工程の今の改訂でない・CL が読めないときは取り込まない）
    fn import_artifact(
        &mut self,
        sequences: &MachiningSequenceStore,
        sequence: MachiningSequenceId,
        operation: MachiningOperationId,
        source: Option<&CamJobSource>,
        artifact: &[u8],
    ) -> Result<bool, MachiningSequenceError> {
        let current = sequences.operation(sequence, operation)?;
        let computed_for_current = source.is_some_and(|source| {
            source.source_id == operation.to_string()
                && source.revision_key.as_deref()
                    == Some(current.revision_key().to_string().as_str())
        });
        // 読めない CL は取り込まない（記録から戻すときと同じく、持つ CL はいつも読める）
        if !computed_for_current || read_toolpath_artifact_v1(&mut &artifact[..]).is_err() {
            return Ok(false);
        }
        let record = ImportedToolpathRecord {
            operation,
            revision: NonZeroU32::new(current.revision())
                .expect("the revision of an operation starts at 1 and only increases"),
            revision_key: current.revision_key(),
            edit_number: 0,
            artifact: Arc::from(artifact),
        };
        match self
            .toolpaths
            .iter_mut()
            .find(|toolpath| toolpath.operation == operation)
        {
            Some(existing) if *existing == record => Ok(false),
            Some(existing) => {
                *existing = record;
                Ok(true)
            }
            None => {
                self.toolpaths.push(record);
                Ok(true)
            }
        }
    }

    /// 加工手順 `sequence` の加工工程 `operation` の、今の条件の結果の CL（ツールパスの成果物のバイト列。取り込んで
    /// いない・前の条件の結果なら `None`）
    ///
    /// # Errors
    ///
    /// 保管していない加工手順、または加工手順にない加工工程の場合。
    pub(crate) fn current_artifact(
        &self,
        sequences: &MachiningSequenceStore,
        sequence: MachiningSequenceId,
        operation: MachiningOperationId,
    ) -> Result<Option<&[u8]>, MachiningSequenceError> {
        let key = sequences.operation_revision_key(sequence, operation)?;
        Ok(self
            .get(operation)
            .filter(|toolpath| toolpath.revision_key == key)
            .map(|toolpath| &toolpath.artifact[..]))
    }

    /// 加工手順 `sequence` の加工工程 `operation` の CL が、今の条件の結果か（前の条件の CL は、取り込んでいない
    /// ものとして扱う。[`Self::remove_outdated`] で除く前でも使わない）
    ///
    /// # Errors
    ///
    /// 保管していない加工手順、または加工手順にない加工工程の場合。
    pub fn state(
        &self,
        sequences: &MachiningSequenceStore,
        sequence: MachiningSequenceId,
        operation: MachiningOperationId,
    ) -> Result<ImportedToolpathState, MachiningSequenceError> {
        Ok(
            match self.current_artifact(sequences, sequence, operation)? {
                Some(_) => ImportedToolpathState::Current,
                None => ImportedToolpathState::None,
            },
        )
    }

    /// 加工手順 `sequence` の加工工程の CL のうち、前の条件の結果（工程の今の改訂の鍵と違う）を除き、除いた工程を
    /// 返す（手順にない工程の CL は、加工工程の参照が切れたときと同じく、勝手に消さない）
    ///
    /// # Errors
    ///
    /// 保管していない加工手順の場合。
    pub fn remove_outdated(
        &mut self,
        sequences: &MachiningSequenceStore,
        sequence: MachiningSequenceId,
    ) -> Result<Vec<MachiningOperationId>, MachiningSequenceError> {
        // 工程の並びと CL の並びを 1 回ずつたどる（工程と CL の数に比例する時間で済む）
        let keys: HashMap<MachiningOperationId, MachiningRevisionKey> = sequences
            .sequence(sequence)?
            .operations()
            .iter()
            .map(|operation| (operation.id(), operation.revision_key()))
            .collect();
        let mut removed = Vec::new();
        self.toolpaths.retain(|toolpath| {
            let outdated = keys
                .get(&toolpath.operation)
                .is_some_and(|key| *key != toolpath.revision_key);
            if outdated {
                let operation = toolpath.operation;
                tracing::info!(%operation, "Removed the CL of the previous conditions");
                removed.push(operation);
            }
            !outdated
        });
        Ok(removed)
    }
}

#[cfg(test)]
pub(crate) mod tests;
