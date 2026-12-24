//! 表示用の三角形と稜線の線と面上線を、B-rep ごとに作る仕事
//!
//! B-rep の三角形の置き場に、表示の許容弦誤差の三角形（シェーディングを出さないときは作らない）と、稜線の表示の
//! 許容弦誤差の線を作って残す。B-rep は 1 つずつ取るので、複数のスレッドから同時に
//! 進められる。読んだ STEP の形状（保管先に加える前）と、保管先の表示中のシェルの両方から作る。

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use geo_entity::{EntityId, FaceId};
use geo_topology::Brep;

use super::step_import::{StepImportProgress, StepImportStage};
use super::{ShellMeshCache, warn_shell_line_failures, warn_untriangulated_faces};

/// 表示用の三角形を、B-rep ごとに作る仕事
///
/// [`Self::triangulate_next`] は、複数のスレッドから同時に呼べる（B-rep は 1 つずつ取る）。作った三角形は、B-rep の
/// 置き場に残る。
pub struct DisplayMeshWork {
    /// 三角形を作る B-rep（面の多い順）
    pub(super) items: Vec<MeshItem>,
    /// 三角形の許容弦誤差のビット列（三角形を作らなければ `None`）
    key: Option<u64>,
    /// 稜線の線と面上線の許容弦誤差のビット列
    edge_key: u64,
    /// 次に取る B-rep の位置
    next: AtomicUsize,
    /// 三角形を作り終えた B-rep の面の数の合計
    finished_faces: AtomicUsize,
    /// すべての B-rep の面の数の合計
    total_faces: usize,
    /// 止めるよう頼まれた（これから作り始める三角形は作らない）
    stopped: AtomicBool,
}

/// 三角形を作る B-rep と、その置き場・三角形にできない面の警告に出す名前
pub(super) struct MeshItem {
    pub(super) brep: Arc<Brep<f64>>,
    pub(super) meshes: Arc<ShellMeshCache>,
    pub(super) faces: MeshItemFaces,
}

/// 三角形にできない面の警告に出す、B-rep の面の名前（B-rep の面の順）
pub(super) enum MeshItemFaces {
    /// 読んだ STEP の形状の、元のファイルの名前と面のエンティティの番号
    Step { file_name: String, faces: Vec<u64> },
    /// 保管先のシェルのエンティティと、面の ID
    Shell {
        entity_id: EntityId,
        face_ids: Vec<FaceId>,
    },
}

impl MeshItemFaces {
    pub(super) fn len(&self) -> usize {
        match self {
            Self::Step { faces, .. } => faces.len(),
            Self::Shell { face_ids, .. } => face_ids.len(),
        }
    }
}

impl DisplayMeshWork {
    /// B-rep の並び `items` の三角形を許容弦誤差 `chord_tolerance`（`None` なら作らない）で、稜線の線と面上線を
    /// 許容弦誤差 `edge_chord_tolerance` で作る仕事
    pub(super) fn new(
        mut items: Vec<MeshItem>,
        chord_tolerance: Option<f64>,
        edge_chord_tolerance: f64,
    ) -> Self {
        // 面の多い B-rep から取る（最も時間のかかる B-rep を、最後に残さない）
        items.sort_by_key(|item| std::cmp::Reverse(item.faces.len()));
        Self {
            total_faces: items.iter().map(|item| item.faces.len()).sum(),
            items,
            key: chord_tolerance.map(f64::to_bits),
            edge_key: edge_chord_tolerance.to_bits(),
            next: AtomicUsize::new(0),
            finished_faces: AtomicUsize::new(0),
            stopped: AtomicBool::new(false),
        }
    }

    /// これから作り始める三角形を作らないようにする（作っている途中の三角形は作り終える。止めた後に置き場から
    /// 捨てた三角形は、置き場に戻らない）
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
    }

    /// 三角形を作る B-rep の数
    pub fn brep_count(&self) -> usize {
        self.items.len()
    }

    /// まだ取られていない B-rep を 1 つ取り、三角形と稜線の線と面上線を作って置き場に残す（三角形にできない面と、
    /// 内側に点を足すのを上限で終えた面と、点に分けられない稜線と、面上線を作れない面は、別の警告に出す）
    ///
    /// 取る B-rep が残っていなければ、何もせずに `false` を返す。
    pub fn triangulate_next(&self) -> bool {
        let position = self.next.fetch_add(1, Ordering::Relaxed);
        let Some(item) = self.items.get(position) else {
            return false;
        };
        if let Some(key) = self.key {
            self.triangulate(item, key);
        }
        let (_, failed) = item.meshes.lines_or_build(self.edge_key, &item.brep);
        warn_shell_line_failures(failed, |message, failed| match &item.faces {
            MeshItemFaces::Step { file_name, .. } => {
                tracing::warn!(file = %file_name, failed, "{message}");
            }
            MeshItemFaces::Shell { entity_id, .. } => {
                tracing::warn!(%entity_id, failed, "{message}");
            }
        });
        self.finished_faces
            .fetch_add(item.faces.len(), Ordering::Relaxed);
        true
    }

    /// B-rep `item` の、許容弦誤差 `key` の三角形を作って置き場に残す（作ったときは、三角形にできない面と、内側に
    /// 点を足すのを上限で終えた面を、警告に出す）
    fn triangulate(&self, item: &MeshItem, key: u64) {
        let Some((mesh, built)) =
            item.meshes
                .mesh_or_build_unless_stopped(key, &item.brep, &self.stopped)
        else {
            return;
        };
        if built {
            match &item.faces {
                MeshItemFaces::Step { file_name, faces } => {
                    for (face, result) in faces.iter().zip(&mesh.faces) {
                        match result {
                            Err(error) => {
                                tracing::warn!(
                                    file = %file_name,
                                    face,
                                    "a shell face cannot be triangulated: {error}"
                                );
                            }
                            Ok(mesh) => {
                                if let Some(reason) = mesh.stopped_by {
                                    tracing::warn!(
                                        file = %file_name,
                                        face,
                                        "the refinement of a shell face stopped at a limit, its triangles may exceed the chord tolerance: {reason}"
                                    );
                                }
                            }
                        }
                    }
                }
                MeshItemFaces::Shell {
                    entity_id,
                    face_ids,
                } => warn_untriangulated_faces(&mesh, face_ids, *entity_id),
            }
        }
    }

    /// 三角形を作り終えた B-rep の面の数の、すべての B-rep の面の数に対する割合（面がなければ 1）
    pub fn finished_fraction(&self) -> f32 {
        if self.total_faces == 0 {
            return 1.0;
        }
        let finished = self
            .finished_faces
            .load(Ordering::Relaxed)
            .min(self.total_faces);
        finished as f32 / self.total_faces as f32
    }

    /// STEP の読み込みの全体の進み具合（三角形を作り終えた B-rep の面の数で測る）
    pub fn progress(&self) -> StepImportProgress {
        StepImportProgress::in_stage(
            StepImportStage::DisplayMeshes,
            self.finished_faces.load(Ordering::Relaxed),
            self.total_faces,
        )
    }
}
