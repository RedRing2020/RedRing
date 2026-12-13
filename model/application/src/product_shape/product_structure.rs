//! 製品構造（部品の定義と出現の木）と、道筋ごとの全体の配置（設計: PRODUCT_STRUCTURE_DESIGN.md 4 章）
//!
//! 部品の定義は、定義の座標のシェルと子の出現を持つ。出現は、定義を親の定義の中の 1 か所に置く。開いたモデル
//! ファイルをルートとし、ルートは根の出現を持つ。道筋（根の出現から並べた出現の ID）ごとの全体の配置は、製品構造を
//! 変えたときに作り直し、引くたびにかけ直さない。

use std::collections::{HashMap, HashSet};
use std::fmt;

use geo_entity::{EntityId, OccurrenceId};
use uuid::Uuid;

use super::{ProductShapeRestoreError, SimilarityTransform3D};

/// 出現の道筋の深さ（道筋の出現の数）の上限
pub(crate) const MAX_OCCURRENCE_DEPTH: usize = 32;
/// 記録から戻す製品構造の道筋の数の上限（共有した部品の重なりで、道筋が増えすぎるのを止める）
const MAX_OCCURRENCE_PATHS: usize = 1_000_000;
/// 製品構造の、道筋に置いた定義のシェルの面の数（道筋ごとに数える）の上限（共有した部品の重なりで、表示や
/// 加工対象の面が増えすぎるのを止める）
const MAX_PLACED_FACES: usize = 10_000_000;

/// 部品の定義の ID（全体で一意）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PartDefinitionId(Uuid);

impl PartDefinitionId {
    /// ランダムな ID を作る
    pub(crate) fn new_random() -> Self {
        Self(Uuid::new_v4())
    }

    /// UUID から作る（保存した定義の ID に戻すときに使う）
    pub fn from_uuid(uuid: Uuid) -> Self {
        Self(uuid)
    }

    pub fn as_uuid(&self) -> Uuid {
        self.0
    }
}

impl fmt::Display for PartDefinitionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// 部品の定義の元の要素（読み込んだファイルの中の対応）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartDefinitionSource {
    /// ファイルの名前
    pub file_name: String,
    /// 製品の定義のエンティティの番号
    pub product: u64,
}

/// 部品の定義の記録
#[derive(Debug, Clone, PartialEq)]
pub struct PartDefinitionRecord {
    pub id: PartDefinitionId,
    pub name: String,
    /// 定義のシェル（シェルのエンティティの ID。定義の座標で持つ）
    pub shells: Vec<EntityId>,
    pub source: Option<PartDefinitionSource>,
}

/// 出現の記録
#[derive(Debug, Clone, PartialEq)]
pub struct OccurrenceRecord {
    pub id: OccurrenceId,
    /// 置く定義
    pub definition: PartDefinitionId,
    /// 親の定義（根の出現は `None`）
    pub parent: Option<PartDefinitionId>,
    /// 配置（子の定義の座標から、親の定義の座標への変換）
    pub placement: SimilarityTransform3D<f64>,
    pub name: String,
    /// 元の要素（出現のエンティティの番号）
    pub source: Option<u64>,
}

/// 製品構造の記録（保管先から取り出し、保管先に戻す中身）
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProductStructureRecord {
    pub definitions: Vec<PartDefinitionRecord>,
    /// 出現（同じ親の出現は、親の中の順に並べる）
    pub occurrences: Vec<OccurrenceRecord>,
}

/// 部品の定義
#[derive(Debug, Clone)]
pub(super) struct PartDefinition {
    pub(super) id: PartDefinitionId,
    pub(super) name: String,
    /// 定義のシェル（保管先のシェルの位置）
    pub(super) shells: Vec<usize>,
    /// 定義のシェルの面の数の合計
    pub(super) faces: usize,
    /// 子の出現
    pub(super) occurrences: Vec<Occurrence>,
    pub(super) source: Option<PartDefinitionSource>,
}

/// 出現
#[derive(Debug, Clone)]
pub(super) struct Occurrence {
    pub(super) id: OccurrenceId,
    /// 置く定義（定義の並びの位置）
    pub(super) definition: usize,
    pub(super) placement: SimilarityTransform3D<f64>,
    pub(super) name: String,
    pub(super) source: Option<u64>,
}

/// 道筋と、その全体の配置
#[derive(Debug, Clone)]
pub(super) struct PlacedPath {
    /// 出現の ID（根の出現から）
    pub(super) path: Vec<OccurrenceId>,
    /// 道筋の最後の出現の定義（定義の並びの位置）
    pub(super) definition: usize,
    /// 定義の座標から、全体の座標への変換
    pub(super) placement: SimilarityTransform3D<f64>,
}

/// 製品構造と、道筋ごとの全体の配置
#[derive(Debug, Clone, Default)]
pub(super) struct ProductStructure {
    definitions: Vec<PartDefinition>,
    roots: Vec<Occurrence>,
    /// 道筋（根の出現から、深さ優先の順）
    paths: Vec<PlacedPath>,
    /// 道筋から、`paths` の位置
    path_index: HashMap<Vec<OccurrenceId>, usize>,
    /// 定義のシェル（保管先のシェルの位置）から、その定義（定義の並びの位置）
    definition_of_shell: HashMap<usize, usize>,
}

impl ProductStructure {
    /// 記録 `record` から製品構造を作る。`shells` は保管先のシェルのエンティティの ID と、定義のシェルか（配置を
    /// 持たないか）と、面の数の組（保管先の順）
    ///
    /// # Errors
    ///
    /// 定義・出現の ID が重なっている、出現の定義・親の定義がない、定義のシェルがない・ルートの形状のシェルを指す、
    /// 定義のシェルがちょうど 1 つの定義から使われていない、定義の参照が輪になる、道筋・道筋に置いた面の数が上限を
    /// 超える、道筋の全体の配置が有限でない場合。
    pub(super) fn from_record(
        record: ProductStructureRecord,
        shells: &[(EntityId, bool, usize)],
    ) -> Result<Self, ProductShapeRestoreError> {
        let shell_position: HashMap<EntityId, usize> = shells
            .iter()
            .enumerate()
            .map(|(position, &(id, _, _))| (id, position))
            .collect();
        let mut index_of = HashMap::with_capacity(record.definitions.len());
        let mut uses = vec![0_usize; shells.len()];
        let mut definitions = Vec::with_capacity(record.definitions.len());
        for definition in record.definitions {
            if index_of.insert(definition.id, definitions.len()).is_some() {
                return Err(ProductShapeRestoreError::DuplicateDefinition(definition.id));
            }
            let mut positions = Vec::with_capacity(definition.shells.len());
            let mut faces = 0_usize;
            for shell in definition.shells {
                let position = *shell_position
                    .get(&shell)
                    .ok_or(ProductShapeRestoreError::UnknownShell(shell))?;
                if !shells[position].1 {
                    return Err(ProductShapeRestoreError::RootShellInDefinition(shell));
                }
                uses[position] += 1;
                faces = faces.saturating_add(shells[position].2);
                positions.push(position);
            }
            definitions.push(PartDefinition {
                id: definition.id,
                name: definition.name,
                shells: positions,
                faces,
                occurrences: Vec::new(),
                source: definition.source,
            });
        }
        if let Some(((id, _, _), _)) = shells
            .iter()
            .zip(&uses)
            .find(|&(&(_, in_definition, _), &count)| in_definition && count != 1)
        {
            return Err(ProductShapeRestoreError::ShellNotInOneDefinition(*id));
        }
        let mut occurrence_ids = HashSet::with_capacity(record.occurrences.len());
        let mut roots = Vec::new();
        for occurrence in record.occurrences {
            if !occurrence_ids.insert(occurrence.id) {
                return Err(ProductShapeRestoreError::DuplicateOccurrence(occurrence.id));
            }
            let index = |id: PartDefinitionId| {
                index_of
                    .get(&id)
                    .copied()
                    .ok_or(ProductShapeRestoreError::UnknownDefinition(id))
            };
            let placed = Occurrence {
                id: occurrence.id,
                definition: index(occurrence.definition)?,
                placement: occurrence.placement,
                name: occurrence.name,
                source: occurrence.source,
            };
            match occurrence.parent {
                None => roots.push(placed),
                Some(parent) => definitions[index(parent)?].occurrences.push(placed),
            }
        }
        if let Some(definition) = find_cycle(&definitions) {
            return Err(ProductShapeRestoreError::DefinitionCycle(
                definitions[definition].id,
            ));
        }
        let mut structure = Self {
            definitions,
            roots,
            ..Self::default()
        };
        structure.place_paths(MAX_OCCURRENCE_PATHS)?;
        Ok(structure)
    }

    /// 製品構造の記録（`shell_ids` は、保管先のシェルの位置からエンティティの ID）
    pub(super) fn record(&self, shell_ids: &[EntityId]) -> ProductStructureRecord {
        let definitions = self
            .definitions
            .iter()
            .map(|definition| PartDefinitionRecord {
                id: definition.id,
                name: definition.name.clone(),
                shells: definition
                    .shells
                    .iter()
                    .map(|&shell| shell_ids[shell])
                    .collect(),
                source: definition.source.clone(),
            })
            .collect();
        let occurrence =
            |occurrence: &Occurrence, parent: Option<PartDefinitionId>| OccurrenceRecord {
                id: occurrence.id,
                definition: self.definitions[occurrence.definition].id,
                parent,
                placement: occurrence.placement,
                name: occurrence.name.clone(),
                source: occurrence.source,
            };
        let roots = self.roots.iter().map(|root| occurrence(root, None));
        let children = self.definitions.iter().flat_map(|definition| {
            definition
                .occurrences
                .iter()
                .map(move |child| occurrence(child, Some(definition.id)))
        });
        ProductStructureRecord {
            definitions,
            occurrences: roots.chain(children).collect(),
        }
    }

    /// 定義 `definitions` と根の出現 `roots` を加える（出現の定義は、`definitions` の中の位置で指す）
    ///
    /// # Errors
    ///
    /// 加えた後の道筋・道筋に置いた面の数が、保存したものから戻すときの上限を超える、道筋の全体の配置が有限でない
    /// 場合（何も加えない）。
    pub(super) fn append(
        &mut self,
        definitions: Vec<PartDefinition>,
        roots: Vec<Occurrence>,
    ) -> Result<(), ProductShapeRestoreError> {
        if self
            .paths
            .len()
            .saturating_add(path_count(&definitions, &roots))
            > MAX_OCCURRENCE_PATHS
        {
            return Err(ProductShapeRestoreError::OccurrencePathLimit);
        }
        let offset = self.definitions.len();
        let shift = |mut occurrence: Occurrence| {
            occurrence.definition += offset;
            occurrence
        };
        self.definitions
            .extend(definitions.into_iter().map(|mut definition| {
                definition.occurrences = definition.occurrences.into_iter().map(shift).collect();
                definition
            }));
        let root_count = self.roots.len();
        self.roots.extend(roots.into_iter().map(shift));
        if let Err(error) = self.place_paths(MAX_OCCURRENCE_PATHS) {
            self.definitions.truncate(offset);
            self.roots.truncate(root_count);
            return Err(error);
        }
        Ok(())
    }

    pub(super) fn definitions(&self) -> &[PartDefinition] {
        &self.definitions
    }

    /// 道筋（根の出現から、深さ優先の順）
    pub(super) fn paths(&self) -> &[PlacedPath] {
        &self.paths
    }

    /// 出現を、道筋の順（[`Self::paths`] と同じ順）に、その深さ（根の出現は 0）とともにたどる
    pub(super) fn walk(&self, visit: &mut impl FnMut(usize, &Occurrence)) {
        self.walk_below(&self.roots, 0, visit);
    }

    fn walk_below(
        &self,
        occurrences: &[Occurrence],
        depth: usize,
        visit: &mut impl FnMut(usize, &Occurrence),
    ) {
        for occurrence in occurrences {
            visit(depth, occurrence);
            let children = &self.definitions[occurrence.definition].occurrences;
            self.walk_below(children, depth + 1, visit);
        }
    }

    /// 定義のシェル `shell`（保管先のシェルの位置）の定義（定義の並びの位置）
    pub(super) fn definition_of_shell(&self, shell: usize) -> Option<usize> {
        self.definition_of_shell.get(&shell).copied()
    }

    /// 道筋 `path` の位置（道筋の決まりに合わなければ `None`）
    pub(super) fn path_position(&self, path: &[OccurrenceId]) -> Option<usize> {
        self.path_index.get(path).copied()
    }

    /// 道筋ごとの全体の配置を作り直す（道筋の数が `limit` を超える、深さ・道筋に置いた面の数が上限を超える、または
    /// 全体の配置が有限でないなら、誤り。誤りのときは、前の道筋のままにする）
    fn place_paths(&mut self, limit: usize) -> Result<(), ProductShapeRestoreError> {
        let mut paths = Vec::new();
        self.place(
            &self.roots,
            &mut Vec::new(),
            &SimilarityTransform3D::identity(),
            limit,
            &mut 0,
            &mut paths,
        )?;
        self.definition_of_shell = self
            .definitions
            .iter()
            .enumerate()
            .flat_map(|(index, definition)| {
                definition.shells.iter().map(move |&shell| (shell, index))
            })
            .collect();
        self.path_index = paths
            .iter()
            .enumerate()
            .map(|(position, placed)| (placed.path.clone(), position))
            .collect();
        self.paths = paths;
        Ok(())
    }

    /// 出現 `occurrences` を、親の道筋 `path`・親の全体の配置 `parent` の下に置き、その下もたどる（`faces` は、
    /// 道筋に置いた定義のシェルの面の数）
    fn place(
        &self,
        occurrences: &[Occurrence],
        path: &mut Vec<OccurrenceId>,
        parent: &SimilarityTransform3D<f64>,
        limit: usize,
        faces: &mut usize,
        paths: &mut Vec<PlacedPath>,
    ) -> Result<(), ProductShapeRestoreError> {
        for occurrence in occurrences {
            if path.len() >= MAX_OCCURRENCE_DEPTH || paths.len() >= limit {
                return Err(ProductShapeRestoreError::OccurrencePathLimit);
            }
            *faces = faces.saturating_add(self.definitions[occurrence.definition].faces);
            if *faces > MAX_PLACED_FACES {
                return Err(ProductShapeRestoreError::PlacedFaceLimit);
            }
            // 合成の丸めで回転が直交からずれていても、直交に直して持つ（下の出現には、直す前の配置を合成する）
            let placement = occurrence.placement.then(parent);
            // それぞれは有限な配置でも、重ねると平行移動があふれることがある
            if placement
                .to_matrix()
                .rows()
                .flatten()
                .any(|value| !value.is_finite())
            {
                return Err(ProductShapeRestoreError::NonFinitePlacement(occurrence.id));
            }
            path.push(occurrence.id);
            paths.push(PlacedPath {
                path: path.clone(),
                definition: occurrence.definition,
                placement: placement.renormalized(),
            });
            let children = &self.definitions[occurrence.definition].occurrences;
            self.place(children, path, &placement, limit, faces, paths)?;
            path.pop();
        }
        Ok(())
    }
}

/// 根の出現 `roots` から定義 `definitions`（輪のないもの）の子の出現をたどった、道筋の数（数え切れないほど多ければ
/// `usize::MAX`）
fn path_count(definitions: &[PartDefinition], roots: &[Occurrence]) -> usize {
    // 定義ごとの、その中の出現から始まる道筋の数（同じ定義は 1 回だけ数える）
    fn below(
        definition: usize,
        definitions: &[PartDefinition],
        counts: &mut [Option<usize>],
    ) -> usize {
        if let Some(count) = counts[definition] {
            return count;
        }
        let count = definitions[definition]
            .occurrences
            .iter()
            .fold(0_usize, |sum, child| {
                sum.saturating_add(1)
                    .saturating_add(below(child.definition, definitions, counts))
            });
        counts[definition] = Some(count);
        count
    }
    let mut counts = vec![None; definitions.len()];
    roots.iter().fold(0_usize, |sum, root| {
        sum.saturating_add(1)
            .saturating_add(below(root.definition, definitions, &mut counts))
    })
}

/// 子の出現をたどって自分に戻る定義があれば、その 1 つ（定義の並びの位置）
fn find_cycle(definitions: &[PartDefinition]) -> Option<usize> {
    #[derive(Clone, Copy, PartialEq)]
    enum Mark {
        New,
        Visiting,
        Done,
    }
    let mut marks = vec![Mark::New; definitions.len()];
    for start in 0..definitions.len() {
        if marks[start] != Mark::New {
            continue;
        }
        // たどっている定義と、次に見る子の出現の位置（深い製品構造でも、呼び出しを重ねない）
        let mut stack = vec![(start, 0_usize)];
        marks[start] = Mark::Visiting;
        while let Some((definition, next)) = stack.last_mut() {
            match definitions[*definition].occurrences.get(*next) {
                Some(child) => {
                    *next += 1;
                    let child = child.definition;
                    match marks[child] {
                        Mark::Visiting => return Some(child),
                        Mark::New => {
                            marks[child] = Mark::Visiting;
                            stack.push((child, 0));
                        }
                        Mark::Done => {}
                    }
                }
                None => {
                    marks[*definition] = Mark::Done;
                    stack.pop();
                }
            }
        }
    }
    None
}
