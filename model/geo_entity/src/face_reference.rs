use serde::{Deserialize, Serialize};
use std::fmt;
use uuid::Uuid;

use crate::FaceId;

/// 出現の ID（部品の定義を、親の定義の中の 1 か所に置いたものの ID。全体で一意）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct OccurrenceId(Uuid);

impl OccurrenceId {
    /// ランダムな ID を作る
    pub fn new_random() -> Self {
        Self(Uuid::new_v4())
    }

    /// UUID から作る（保存した出現の ID に戻すときに使う）
    pub fn from_uuid(uuid: Uuid) -> Self {
        Self(uuid)
    }

    pub fn as_uuid(&self) -> Uuid {
        self.0
    }
}

impl fmt::Display for OccurrenceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// 面の参照（出現の道筋と面の ID の組）
///
/// 道筋は、ルートの根の出現から順に並べる。道筋が空なら、ルートの形状の面を指す。面の ID は、道筋の最後の出現の
/// 部品の定義のシェルの面の ID。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FaceReference {
    path: Vec<OccurrenceId>,
    face_id: FaceId,
}

impl FaceReference {
    /// 道筋 `path` の出現の、面 `face_id` を指す参照
    pub fn new(path: Vec<OccurrenceId>, face_id: FaceId) -> Self {
        Self { path, face_id }
    }

    /// ルートの形状の面 `face_id` を指す参照（道筋が空）
    pub fn root(face_id: FaceId) -> Self {
        Self {
            path: Vec::new(),
            face_id,
        }
    }

    /// 出現の道筋（根の出現から）
    pub fn path(&self) -> &[OccurrenceId] {
        &self.path
    }

    pub fn face_id(&self) -> FaceId {
        self.face_id
    }
}

impl fmt::Display for FaceReference {
    /// 道筋の出現の ID と面の ID を `/` でつなぐ
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for occurrence in &self.path {
            write!(f, "{occurrence}/")?;
        }
        write!(f, "{}", self.face_id)
    }
}
