//! 読んだ STEP の形状（製品形状の保管先に加える前のもの）と、その表示用の三角形を作る仕事
//!
//! STEP の読み込みは、読む処理（ファイルを読み、保管先に加える前の形状にする）と、加える処理（保管先に加える）に
//! 分ける。読む処理は、区切りごとに進み具合を知らせ、取り消しを頼まれていれば止める。表示用の三角形は、保管先に
//! 加える前に、B-rep ごとに作って置き場に残せる。

#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::ops::ControlFlow;
use std::path::Path;
use std::sync::Arc;

use geo_topology::Brep;

use super::display_mesh_work::{DisplayMeshWork, MeshItem, MeshItemFaces};
use super::step_import::{
    self, ImportedShapes, StepImportError, StepImportProgress, StepImportReport,
};
use super::{ProductShapeError, ShellMeshCache};
use crate::background_task::{TaskContext, TaskFailure};
use crate::model_tolerance::ModelTolerance;

/// 読んだ STEP の形状（部品の定義と出現、そのシェル。同じ B-rep の表を持つシェルは、表と三角形の置き場を共有する）
pub struct StepShapes {
    shapes: ImportedShapes,
    /// シェルごとの、その B-rep の三角形の置き場
    meshes: Vec<Arc<ShellMeshCache>>,
    report: StepImportReport,
}

impl StepShapes {
    fn new(shapes: ImportedShapes, report: StepImportReport) -> Self {
        // 読んだ B-rep は保管先のどのシェルとも共有しないので、読んだシェルの間でだけ置き場を共有する
        let mut shared: HashMap<*const Brep<f64>, Arc<ShellMeshCache>> = HashMap::new();
        let meshes = shapes
            .shells
            .iter()
            .map(|shell| Arc::clone(shared.entry(Arc::as_ptr(&shell.brep)).or_default()))
            .collect();
        Self {
            shapes,
            meshes,
            report,
        }
    }

    /// 形状と、シェルごとの三角形の置き場と、読み込みの結果に分ける
    pub(super) fn into_parts(self) -> (ImportedShapes, Vec<Arc<ShellMeshCache>>, StepImportReport) {
        (self.shapes, self.meshes, self.report)
    }

    /// 表示用の三角形（許容弦誤差 `chord_tolerance`）を、B-rep ごとに作る仕事（同じ B-rep は 1 回）
    pub fn display_mesh_work(&self, chord_tolerance: f64) -> DisplayMeshWork {
        let mut seen = HashSet::new();
        let items = self
            .shapes
            .shells
            .iter()
            .zip(&self.meshes)
            .filter(|(shell, _)| seen.insert(Arc::as_ptr(&shell.brep)))
            .map(|(shell, meshes)| MeshItem {
                brep: Arc::clone(&shell.brep),
                meshes: Arc::clone(meshes),
                faces: MeshItemFaces::Step {
                    file_name: shell.source.file_name.clone(),
                    faces: shell.source.faces.clone(),
                },
            })
            .collect();
        DisplayMeshWork::new(items, chord_tolerance)
    }
}

/// STEP ファイル `path` を、モデルの許容誤差 `model_tolerance` で読み、製品形状の保管先に加える前の形状にする
/// （外した要素・直したことは、要素ごとにログに出す）
///
/// 段の初めと、段の中の区切りごとに、`context` に進み具合を知らせ、取り消しを頼まれていれば止める。
///
/// # Errors
///
/// ファイルを読めない、構文の誤り、上限を超える、形状が 1 つも読めない場合。取り消しを頼まれて止めた場合
/// （[`TaskFailure::Cancelled`]）。
pub fn read_step_file(
    path: &Path,
    model_tolerance: ModelTolerance,
    context: &TaskContext<StepImportProgress>,
) -> Result<StepShapes, TaskFailure<ProductShapeError>> {
    let file_error = |error: std::io::Error| {
        TaskFailure::Failed(ProductShapeError::StepFile {
            kind: error.kind(),
            reason: error.to_string(),
        })
    };
    let size = std::fs::metadata(path).map_err(file_error)?.len();
    let limits = geo_step::syntax::Limits::default();
    if size > limits.max_bytes as u64 {
        tracing::warn!(
            size,
            limit = limits.max_bytes,
            "STEP file exceeds the limit of the file size"
        );
        return Err(TaskFailure::Failed(ProductShapeError::Step(
            StepImportError::TooLarge,
        )));
    }
    let bytes = std::fs::read(path).map_err(file_error)?;
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (shapes, report) =
        step_import::read_step(&bytes, &file_name, model_tolerance, &mut |progress| {
            context.report_progress(progress);
            if context.is_cancel_requested() {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        })
        .map_err(|failure| match failure {
            TaskFailure::Cancelled => TaskFailure::Cancelled,
            TaskFailure::Failed(error) => TaskFailure::Failed(ProductShapeError::Step(error)),
        })?;
    Ok(StepShapes::new(shapes, report))
}
