//! STL ファイルの読み込み（製品形状の保管先に加える前のメッシュにする）
//!
//! 読む処理は、区切りごとに進み具合を知らせ、取り消しを頼まれていれば止める。読んだメッシュは、
//! [`ProductShapeStore::add_face`](super::ProductShapeStore::add_face) で、面単体のエンティティとして加える。

use std::ops::ControlFlow;
use std::path::Path;

use geo_algorithms::TriangleMesh3D;
use geo_contracts::TriangleMesh3DProperties;

use super::ProductShapeError;
use crate::background_task::{TaskContext, TaskFailure};

/// STL の読み込みの進み具合（バイト数）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StlImportProgress {
    /// 読んだバイト数
    pub done: u64,
    /// ファイルのバイト数
    pub total: u64,
}

/// STL ファイル `path` を読み、メッシュ全体を 1 つにしたメッシュを返す（進み具合を `context` に知らせ、取り消しを
/// 頼まれていれば止める）
///
/// # Errors
///
/// STL の読み込みの失敗（三角形がないときも）。取り消しを頼まれて止めた場合（[`TaskFailure::Cancelled`]）。
pub fn read_stl_mesh(
    path: &Path,
    context: &TaskContext<StlImportProgress>,
) -> Result<TriangleMesh3D<f64>, TaskFailure<ProductShapeError>> {
    let mut progress = |done, total| {
        context.report_progress(StlImportProgress { done, total });
        if context.is_cancel_requested() {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    };
    let mesh = geo_io::stl::load_stl::<f64>(path, &mut progress).map_err(|error| match &error {
        geo_io::StlError::Cancelled => TaskFailure::Cancelled,
        geo_io::StlError::Io(geo_io::IoError::FileSystem(io)) => {
            TaskFailure::Failed(ProductShapeError::StlFile {
                kind: io.kind(),
                reason: error.to_string(),
            })
        }
        _ => TaskFailure::Failed(ProductShapeError::Stl(error.to_string())),
    })?;
    if mesh.is_empty() {
        return Err(TaskFailure::Failed(ProductShapeError::Stl(
            "the STL file has no triangles".to_string(),
        )));
    }
    Ok(mesh)
}
