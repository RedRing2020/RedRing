//! 製品形状のエンティティの保持・取り込みと、CAM の入力の形状への解決（設計: PRODUCT_SHAPE_ENTITY_DESIGN.md）。
//!
//! 製品形状のエンティティは、シェルと面単体を別の種類とする。面単体は、トリムなしの NURBS 曲面 1 枚、または
//! 三角形メッシュ 1 つを持つ。シェルは B-rep の表（読み込んだ立体・シェル）を持つ。
//!
//! 製品形状は、製品構造（部品の定義と出現の木）のまま持つ（設計: PRODUCT_STRUCTURE_DESIGN.md 4 章）。部品の定義は、
//! 定義の座標のシェル（定義のシェル）と子の出現を持ち、同じ部品をいくつ置いても、定義のシェルは 1 つ。出現の外に
//! ある面単体とシェルは、ルートの形状とし、ファイルの座標への配置を持つ。面の ID（`FaceId`）は面ごとに 1 つで、
//! 保管先の中で一意。面への参照は、出現の道筋と面の ID の組（`FaceReference`）で指す。
//!
//! シェルの面の表示用の三角形は、B-rep の全体を一度に分けて（隣の面と境界の頂点をそろえる）、B-rep の表と一緒に
//! 共有する置き場に許容弦誤差ごとに残し、同じ部品の出現で使い回す（設計: TRIMMED_FACE_TESSELLATION_DESIGN.md 7 章）。

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::num::NonZeroUsize;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use cam_algorithms::SolverGeometry;
/// 表示用の三角形を、B-rep ごとに作る仕事
pub use display_mesh_work::DisplayMeshWork;
use display_mesh_work::{MeshItem, MeshItemFaces};
/// 製品形状の面の形（NURBS 曲面・三角形メッシュ）の型
pub use geo_algorithms::{NurbsSurface3D, TriangleMesh3D};
use geo_algorithms::{
    SurfaceTessellationError, TessellationLimits, Vector3D, concatenate_triangle_meshes,
    tessellate_surfaces,
};
/// 製品形状のエンティティの表示・面と、面の表示用のメッシュのメソッドを呼ぶための trait
pub use geo_contracts::{
    EntityDisplayProperties, FaceSetEntity3DProperties, TriangleMesh3DProperties,
};
use geo_contracts::{EntityIdentity, SimilarityTransformable3D, TriangleMesh3DConstructor};
/// 面の参照（出現の道筋と面の ID の組）
pub use geo_entity::FaceReference;
use geo_entity::{
    Attributes, DisplayAttributes, EntityId, FaceId, GeometricEntity, Metadata, OccurrenceId,
};
/// シェルの B-rep の表と、配置の型
pub use geo_primitives::SimilarityTransform3D;
pub use geo_topology::Brep;
use product_structure::{Occurrence, PartDefinition, ProductStructure};
/// 製品構造の記録の型
pub use product_structure::{
    OccurrenceRecord, PartDefinitionId, PartDefinitionRecord, PartDefinitionSource,
    ProductStructureRecord,
};
pub use shell_lines::{Polylines, ShellLines};
use shell_lines::{ShellLineFailures, brep_shell_lines};
/// シェルの面の、配置した三角形メッシュと、境界から来た離れを受け入れた面の位置と目安の組
type SolverMesh = (TriangleMesh3D<f64>, Vec<(usize, f64)>);

/// 出現の道筋の深さの上限
pub(crate) use product_structure::MAX_OCCURRENCE_DEPTH;
/// 製品構造の木の行
pub use product_tree::{ProductTreeItem, ProductTreeRow};
/// シェルの面を三角形にできない理由
pub use shell_mesh::ShellFaceError;
use shell_mesh::{ShellMesh, triangulate_brep};
/// STEP の読み込みの結果・進み具合・読めない理由・属性のキー
pub use step_import::{
    CoarseTolerance, PRODUCT_NAME_KEY, SOLID_NAME_KEY, StepImportError, StepImportLimit,
    StepImportProgress, StepImportReport, StepImportStage,
};
/// STEP の読み込みの読む処理と、読んだ形状
pub use step_shapes::{StepFileContents, StepShapes, build_step_shapes, read_step_contents};
pub use stl_import::{StlImportProgress, read_stl_mesh};

/// 面の形状
#[derive(Debug, Clone)]
pub enum ProductFaceGeometry {
    /// トリムなしの NURBS 曲面
    Surface(NurbsSurface3D<f64>),
    /// 三角形メッシュ
    Mesh(TriangleMesh3D<f64>),
}

/// 面（面の ID と形状）
#[derive(Debug, Clone)]
pub struct ProductFace {
    id: FaceId,
    /// 形状（書き替えないので、空間モデルの写しと共有する）
    geometry: Arc<ProductFaceGeometry>,
}

impl ProductFace {
    pub fn id(&self) -> FaceId {
        self.id
    }

    pub(crate) fn geometry(&self) -> &ProductFaceGeometry {
        self.geometry.as_ref()
    }
}

/// 面単体の製品形状のエンティティ
#[derive(Debug, Clone)]
pub struct ProductFaceEntity(GeometricEntity<f64, ProductFace>);

impl ProductFaceEntity {
    pub fn id(&self) -> EntityId {
        self.0.id()
    }

    pub(crate) fn face(&self) -> &ProductFace {
        self.0.geometry()
    }

    pub(crate) fn display(&self) -> &DisplayAttributes {
        self.0.display()
    }
}

impl EntityIdentity for ProductFaceEntity {
    type Id = EntityId;

    fn entity_id(&self) -> EntityId {
        self.0.id()
    }
}

impl EntityDisplayProperties for ProductFaceEntity {
    fn entity_visible(&self) -> bool {
        self.0.entity_visible()
    }

    fn entity_color(&self) -> [f32; 4] {
        self.0.entity_color()
    }
}

impl FaceSetEntity3DProperties<f64> for ProductFaceEntity {
    type FaceId = FaceId;
    type DisplayMesh = TriangleMesh3D<f64>;
    type DisplayMeshError = ProductShapeError;

    fn face_ids(&self) -> Vec<FaceId> {
        vec![self.face().id()]
    }

    fn face_display_mesh(
        &self,
        face_id: FaceId,
        chord_tolerance: f64,
    ) -> Result<TriangleMesh3D<f64>, ProductShapeError> {
        if face_id != self.face().id() {
            return Err(ProductShapeError::UnknownFace(face_id));
        }
        match self.face().geometry() {
            ProductFaceGeometry::Surface(surface) => tessellate_surfaces(
                std::slice::from_ref(surface),
                chord_tolerance,
                TessellationLimits::default(),
            )
            .map_err(ProductShapeError::Tessellation),
            ProductFaceGeometry::Mesh(mesh) => Ok(with_triangle_normals(mesh)),
        }
    }
}

/// 頂点法線を持たないメッシュは、三角形ごとに頂点を分け、三角形の法線を頂点法線とする
fn with_triangle_normals(mesh: &TriangleMesh3D<f64>) -> TriangleMesh3D<f64> {
    if mesh.normals().is_some() {
        return mesh.clone();
    }
    let source = mesh.vertices();
    let mut vertices = Vec::with_capacity(mesh.triangle_count() * 3);
    let mut normals = Vec::with_capacity(mesh.triangle_count() * 3);
    let mut indices = Vec::with_capacity(mesh.triangle_count());
    for &[a, b, c] in mesh.indices() {
        let normal = Vector3D::from_points(source[a], source[b])
            .cross(Vector3D::from_points(source[a], source[c]))
            .normalize();
        let first = vertices.len();
        vertices.extend([source[a], source[b], source[c]]);
        normals.extend([normal; 3]);
        indices.push([first, first + 1, first + 2]);
    }
    TriangleMesh3D::with_normals(vertices, indices, normals)
        .expect("one normal is given for each vertex of valid triangles")
}

/// シェルの元の要素（読み込んだファイルの中の対応）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellSource {
    /// ファイルの名前
    pub file_name: String,
    /// アセンブリの出現の並び（根から、出現のエンティティの番号。出現ごとにシェルを置いた前の版の形のシェルだけが
    /// 持つ。定義のシェルの出現は、製品構造の出現が持つ）
    pub occurrences: Vec<u64>,
    /// 面ごとの、元の面のエンティティの番号（B-rep の面の順）
    pub faces: Vec<u64>,
}

/// 置き場に残す B-rep の三角形の数（許容弦誤差の違う組。表示と、CAM の入力の精度プロファイルの 2 つで 1 つずつ。
/// 面の表示の許容誤差を変えて作り直す間は、表示の前の値と新しい値で 2 つ）
const CACHED_SHELL_MESHES: usize = 3;

/// B-rep の三角形の置き場（同じ B-rep の表を持つシェルで共有する）
#[derive(Default)]
struct ShellMeshCache {
    state: Mutex<ShellMeshes>,
    /// 作っていた三角形を作り終えた（置き場に残した、または作れずにやめた）
    built: Condvar,
    /// 最後に作った稜線の線と面上線と、その許容弦誤差のビット列（表示の 1 つの許容弦誤差の分だけ残す）
    lines: Mutex<Option<(u64, Arc<ShellLines>)>>,
}

/// 置き場の中身
#[derive(Default)]
struct ShellMeshes {
    /// 許容弦誤差のビット列と三角形（古い順）
    meshes: Vec<(u64, Arc<ShellMesh>)>,
    /// 作っている三角形の、許容弦誤差のビット列
    building: Vec<u64>,
    /// 別のスレッドで作る途中で panic した三角形の、許容弦誤差のビット列（別のスレッドで作り直さない）
    failed: Vec<u64>,
    /// 作っている間に捨てるよう頼まれた三角形の、許容弦誤差のビット列（作り終えても置き場に残さない）
    released: Vec<u64>,
}

impl ShellMeshCache {
    fn lock(&self) -> MutexGuard<'_, ShellMeshes> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// B-rep `brep` の、許容弦誤差 `key` の三角形と、この呼び出しで作ったか（置き場になければ作って残す。置き場が
    /// 一杯なら、古いものを捨てる。別のスレッドで作っていれば、作り終えるのを待つ）
    fn mesh_or_build(self: &Arc<Self>, key: u64, brep: &Brep<f64>) -> (Arc<ShellMesh>, bool) {
        self.mesh_or_build_unless_stopped(key, brep, &AtomicBool::new(false))
            .expect("the triangulation is never stopped")
    }

    /// [`Self::mesh_or_build`] と同じ。ただし、作り始める前に `stopped` が立っていれば、作らずに `None` を返す
    /// （`stopped` は置き場の鍵を持って確かめる。`stopped` を立てた後に [`Self::release`] で捨てれば、捨てた後に
    /// 三角形が置き場に残らない）
    fn mesh_or_build_unless_stopped(
        self: &Arc<Self>,
        key: u64,
        brep: &Brep<f64>,
        stopped: &AtomicBool,
    ) -> Option<(Arc<ShellMesh>, bool)> {
        let mut meshes = self.lock();
        loop {
            if let Some(mesh) = meshes.get(key) {
                return Some((mesh, false));
            }
            if stopped.load(Ordering::SeqCst) {
                return None;
            }
            if !meshes.building.contains(&key) {
                break;
            }
            meshes = self
                .built
                .wait(meshes)
                .unwrap_or_else(PoisonError::into_inner);
        }
        let building = Building::start(self, &mut meshes, key);
        drop(meshes);
        Some((building.build(brep), true))
    }
}

impl ShellMeshCache {
    /// B-rep `brep` の、許容弦誤差 `key` の稜線の線と面上線と、この呼び出しで作ったときは、作れなかった稜線と面の数
    /// （置き場になければ作って残す。置き場には、最後に作った許容弦誤差の分だけ残す。作る間は、同じ置き場の線を
    /// 待たせる）
    fn lines_or_build(
        &self,
        key: u64,
        brep: &Brep<f64>,
    ) -> (Arc<ShellLines>, Option<ShellLineFailures>) {
        let mut cached = self.lines.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((cached_key, lines)) = cached.as_ref()
            && *cached_key == key
        {
            return (Arc::clone(lines), None);
        }
        let (lines, failed) = brep_shell_lines(brep, f64::from_bits(key));
        let lines = Arc::new(lines);
        *cached = Some((key, Arc::clone(&lines)));
        (lines, Some(failed))
    }

    /// 許容弦誤差 `key` の三角形を、置き場から捨てる（作っている途中の三角形は、作り終えても置き場に残さない）
    fn release(&self, key: u64) {
        let mut meshes = self.lock();
        meshes.meshes.retain(|(cached, _)| *cached != key);
        if meshes.building.contains(&key) && !meshes.released.contains(&key) {
            meshes.released.push(key);
        }
    }
}

/// 作れなかった稜線と面の数 `failed` を、`warn` で警告に出す（どちらもなければ出さない）
fn warn_shell_line_failures(failed: Option<ShellLineFailures>, warn: impl Fn(&str, usize)) {
    let Some(failed) = failed else {
        return;
    };
    if failed.edges > 0 {
        warn(
            "edges of a shell cannot be divided into lines",
            failed.edges,
        );
    }
    if failed.faces > 0 {
        warn("center lines of shell faces cannot be made", failed.faces);
    }
}

impl ShellMeshes {
    fn get(&self, key: u64) -> Option<Arc<ShellMesh>> {
        self.meshes
            .iter()
            .find(|(cached, _)| *cached == key)
            .map(|(_, mesh)| Arc::clone(mesh))
    }
}

/// 作っている三角形の印（作り終えたら、または作る途中で panic したら、印を外して待っているスレッドを起こす）
struct Building {
    cache: Arc<ShellMeshCache>,
    key: u64,
}

impl Building {
    /// 許容弦誤差 `key` の三角形を作り始めたことを、置き場 `meshes`（`cache` の中身）に記す
    fn start(cache: &Arc<ShellMeshCache>, meshes: &mut ShellMeshes, key: u64) -> Self {
        meshes.building.push(key);
        Self {
            cache: Arc::clone(cache),
            key,
        }
    }

    /// B-rep `brep` を許容弦誤差 `key` で三角形に分けて置き場に残す（置き場が一杯なら、古いものを捨てる。作って
    /// いる間に捨てるよう頼まれていれば、残さない）
    fn build(self, brep: &Brep<f64>) -> Arc<ShellMesh> {
        let mesh = Arc::new(triangulate_brep(brep, f64::from_bits(self.key)));
        let mut meshes = self.cache.lock();
        if meshes.released.contains(&self.key) {
            return mesh;
        }
        if meshes.meshes.len() == CACHED_SHELL_MESHES {
            meshes.meshes.remove(0);
        }
        meshes.meshes.push((self.key, Arc::clone(&mesh)));
        mesh
    }
}

/// 三角形 `mesh` の、三角形にできない面と、内側に点を足すのを上限で終えた面（面の ID は `face_ids`。B-rep の面の
/// 順）を、別の警告に出す
fn warn_untriangulated_faces(mesh: &ShellMesh, face_ids: &[FaceId], entity_id: EntityId) {
    for (face_id, face) in face_ids.iter().zip(&mesh.faces) {
        match face {
            Err(error) => {
                tracing::warn!(%entity_id, %face_id, "a shell face cannot be triangulated: {error}");
            }
            Ok(face) => {
                if let Some(reason) = face.stopped_by {
                    tracing::warn!(
                        %entity_id,
                        %face_id,
                        "the refinement of a shell face stopped at a limit, its triangles may exceed the chord tolerance: {reason}"
                    );
                }
            }
        }
    }
}

impl Drop for Building {
    fn drop(&mut self) {
        let mut meshes = self.cache.lock();
        meshes.building.retain(|key| *key != self.key);
        meshes.released.retain(|key| *key != self.key);
        if std::thread::panicking() {
            meshes.failed.push(self.key);
        }
        self.cache.built.notify_all();
    }
}

/// シェルの三角形を別のスレッドで作る数の上限と、作っている数
struct ThreadSlots {
    running: AtomicUsize,
    limit: fn() -> usize,
}

/// 別のスレッドでシェルの三角形を作る枠（作るスレッドの数を、使えるスレッドの数から 1 つ引いた数までにする。画面の
/// スレッドの分を残す。1 つは作る）
static SHELL_MESH_THREADS: ThreadSlots = ThreadSlots {
    running: AtomicUsize::new(0),
    limit: || {
        std::thread::available_parallelism()
            .map_or(1, NonZeroUsize::get)
            .saturating_sub(1)
            .max(1)
    },
};

impl ThreadSlots {
    /// 枠が空いていれば 1 つ取る（空いていなければ `None`）
    fn take(&self) -> Option<ThreadSlot<'_>> {
        let limit = (self.limit)();
        self.running
            .try_update(Ordering::AcqRel, Ordering::Acquire, |running| {
                (running < limit).then_some(running + 1)
            })
            .ok()
            .map(|_| ThreadSlot { slots: self })
    }
}

/// 取った枠（手放すと、枠を返す）
struct ThreadSlot<'a> {
    slots: &'a ThreadSlots,
}

impl Drop for ThreadSlot<'_> {
    fn drop(&mut self) {
        self.slots.running.fetch_sub(1, Ordering::AcqRel);
    }
}

impl fmt::Debug for ShellMeshCache {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // 三角形の点の並びは大きいので出さない
        f.debug_struct("ShellMeshCache").finish_non_exhaustive()
    }
}

/// シェル（B-rep の表と配置、B-rep の面の順の面の ID、元の要素）
#[derive(Debug, Clone)]
pub(crate) struct ProductShell {
    brep: Arc<Brep<f64>>,
    /// ルートの形状のシェルの、ファイルの座標への配置（定義のシェルは `None`。定義の座標で持ち、出現の道筋の配置で
    /// 置く）
    placement: Option<SimilarityTransform3D<f64>>,
    face_ids: Vec<FaceId>,
    /// 面の ID から、B-rep の面の順の位置
    face_positions: HashMap<FaceId, usize>,
    source: Option<ShellSource>,
    meshes: Arc<ShellMeshCache>,
}

impl ProductShell {
    fn new(
        brep: Arc<Brep<f64>>,
        placement: Option<SimilarityTransform3D<f64>>,
        face_ids: Vec<FaceId>,
        source: Option<ShellSource>,
        meshes: Arc<ShellMeshCache>,
    ) -> Self {
        let face_positions = face_ids
            .iter()
            .enumerate()
            .map(|(position, &id)| (id, position))
            .collect();
        Self {
            brep,
            placement,
            face_ids,
            face_positions,
            source,
            meshes,
        }
    }

    /// 許容弦誤差 `chord_tolerance` の B-rep の三角形（置き場になければ作って残し、三角形にできない面を警告に
    /// 出す。置き場が一杯なら、古いものを捨てる。別のスレッドで作っていれば、作り終えるのを待つ）
    fn mesh(&self, chord_tolerance: f64, entity_id: EntityId) -> Arc<ShellMesh> {
        let (mesh, built) = self
            .meshes
            .mesh_or_build(chord_tolerance.to_bits(), &self.brep);
        if built {
            warn_untriangulated_faces(&mesh, &self.face_ids, entity_id);
        }
        mesh
    }

    /// 許容弦誤差 `chord_tolerance` の B-rep の三角形を、置き場に残しているか（なければ、別のスレッドで作り始める。
    /// 作るスレッドの数が上限に達していれば、まだ始めない。作っている間・始めていない間は、残していないとする。
    /// 別のスレッドで作れなかった（panic した・スレッドを作れない）三角形は、別のスレッドでは作り直さずに、残して
    /// いるとする。使うときに、そのスレッドで作る）
    fn prepare_mesh(&self, chord_tolerance: f64, entity_id: EntityId) -> bool {
        let key = chord_tolerance.to_bits();
        let mut meshes = self.meshes.lock();
        if meshes.get(key).is_some() || meshes.failed.contains(&key) {
            return true;
        }
        if meshes.building.contains(&key) {
            return false;
        }
        let Some(slot) = SHELL_MESH_THREADS.take() else {
            return false;
        };
        let building = Building::start(&self.meshes, &mut meshes, key);
        drop(meshes);
        let (brep, face_ids) = (Arc::clone(&self.brep), self.face_ids.clone());
        let spawned = std::thread::Builder::new()
            .name("shell-mesh".to_string())
            .spawn(move || {
                // 作り終えたら（panic しても）、枠を返す
                let _slot = slot;
                let mesh = building.build(&brep);
                warn_untriangulated_faces(&mesh, &face_ids, entity_id);
            });
        match spawned {
            Ok(_) => false,
            Err(error) => {
                // スレッドを作れなければ（作る途中の印は外れる）、このスレッドで作る（確かめ中のままにしない）
                tracing::warn!(%entity_id, "cannot start a thread to triangulate a shell: {error}");
                self.mesh(chord_tolerance, entity_id);
                true
            }
        }
    }

    /// 許容弦誤差 `chord_tolerance` の B-rep の三角形を、置き場に残しているか（別のスレッドで作れなかった三角形は、
    /// 残しているとする）
    fn mesh_ready(&self, chord_tolerance: f64) -> bool {
        let key = chord_tolerance.to_bits();
        let meshes = self.meshes.lock();
        meshes.get(key).is_some() || meshes.failed.contains(&key)
    }

    /// B-rep の面の位置 `positions` の三角形を、境界の頂点を共有した 1 つの三角形メッシュにして、配置 `placement` を
    /// 当てる（法線は持たない）。配置した後の許容弦誤差を `chord_tolerance` にする（配置の拡大の分、B-rep の座標では
    /// 小さくする）。境界から来た離れを受け入れた面も使い、その面の位置と、境界のそばで三角形が曲面に沿う程度の目安
    /// （[`BoundaryDeviationFace::bound`]）を返す
    ///
    /// # Errors
    ///
    /// 三角形にできない面か、内側に点を足すのを上限で終えた面が、`positions` にあるとき。
    fn solver_mesh(
        &self,
        positions: &[usize],
        placement: &SimilarityTransform3D<f64>,
        chord_tolerance: f64,
        entity_id: EntityId,
    ) -> Result<SolverMesh, ProductShapeError> {
        let mesh = self.mesh(chord_tolerance / placement.scale_factor(), entity_id);
        // シェルの点の番号から、メッシュの頂点の番号
        let mut vertex_of: Vec<Option<usize>> = vec![None; mesh.points.len()];
        let mut vertices = Vec::new();
        let mut triangles = Vec::new();
        let mut deviated = Vec::new();
        for &position in positions {
            // 内側に点を足すのを上限で終えた面は、許容弦誤差を守っていない所があるので、加工の形状にしない
            let face = mesh
                .face_within_tolerance(position)
                .map_err(ProductShapeError::ShellFace)?;
            if face.boundary_deviation_accepted {
                deviated.push((
                    position,
                    self.boundary_deviation_bound(position, placement, chord_tolerance),
                ));
            }
            for triangle in &face.triangles {
                triangles.push(triangle.map(|corner| {
                    let point = face.vertices[corner as usize] as usize;
                    *vertex_of[point].get_or_insert_with(|| {
                        vertices.push(placement.apply_point(mesh.points[point]));
                        vertices.len() - 1
                    })
                }));
            }
        }
        let mesh = TriangleMesh3D::new(vertices, triangles)
            .expect("the triangles of the faces index the points taken from the shell");
        Ok((mesh, deviated))
    }

    /// B-rep の面の位置 `position` の面の、境界のそばで三角形が曲面に沿う程度の目安（配置 `placement` で置いた後の
    /// 座標。配置した後の許容弦誤差 `chord_tolerance`。[`BoundaryDeviationFace::bound`]）
    fn boundary_deviation_bound(
        &self,
        position: usize,
        placement: &SimilarityTransform3D<f64>,
        chord_tolerance: f64,
    ) -> f64 {
        let brep = &self.brep;
        let face = brep
            .face_indices()
            .nth(position)
            .expect("the face is in the B-rep");
        let boundary = brep
            .face(face)
            .loops()
            .iter()
            .flat_map(|&loop_index| brep.face_loop(loop_index).uses())
            .map(|edge_use| {
                let edge = brep.edge(edge_use.edge);
                [edge.start(), edge.end()]
                    .map(|vertex| (brep.vertex(vertex).tolerance() + edge.tolerance()) / 2.0)
                    .into_iter()
                    .fold(edge.tolerance() / 2.0, f64::max)
            })
            .fold(0.0_f64, f64::max);
        boundary * placement.scale_factor() + chord_tolerance
    }
}

/// ツールパス生成の入力の形状にした、境界から来た離れを受け入れた面（境界の点・辺が曲面から離れているので、面の
/// 三角形が、許容弦誤差を超えて曲面から離れる所がある）
#[derive(Debug, Clone, PartialEq)]
pub struct BoundaryDeviationFace {
    pub face: FaceReference,
    /// 境界のそばで三角形が曲面に沿う程度の目安（mm。配置した後の座標）。面の稜線の点で稜線の許容誤差の半分、頂点の
    /// 点で頂点と稜線の許容誤差の和の半分の、面の中の最大に、許容弦誤差を足した値。どれも、離れを測る点での目安で、
    /// 点の間ではわずかに超えうる
    pub bound: f64,
}

/// 面の ID が指す面（面単体の番号、またはシェルの番号と B-rep の面の順の位置）
#[derive(Debug, Clone, Copy)]
enum FaceLocation {
    Single(usize),
    Shell { shell: usize, position: usize },
}

/// 同じ B-rep の表を持つシェルが `shells` にあれば、その三角形の置き場。なければ新しい置き場
fn shared_meshes<'a>(
    mut shells: impl Iterator<Item = &'a ProductShellEntity>,
    brep: &Arc<Brep<f64>>,
) -> Arc<ShellMeshCache> {
    shells
        .find(|shell| Arc::ptr_eq(&shell.shell().brep, brep))
        .map_or_else(Arc::default, |shell| Arc::clone(&shell.shell().meshes))
}

/// シェルの製品形状のエンティティ
#[derive(Debug, Clone)]
pub struct ProductShellEntity(GeometricEntity<f64, ProductShell>);

impl ProductShellEntity {
    pub fn id(&self) -> EntityId {
        self.0.id()
    }

    fn shell(&self) -> &ProductShell {
        self.0.geometry()
    }

    /// `other` と、部品の座標の三角形が同じか（B-rep の三角形の置き場を共有する。面は、面の ID の並びの同じ位置
    /// どうしが同じ面になる）
    pub fn shares_part_with(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.shell().meshes, &other.shell().meshes)
    }

    /// 稜線と面上線を許容弦誤差 `chord_tolerance` で点に分けた線を、配置を当てずに部品の座標で返す（閉じた面の
    /// 継ぎ目の稜線は除く。置き場になければ作って残し、作れない稜線と面の数を警告に出す。置き場には、最後に作った
    /// 許容弦誤差の分だけ残す）
    pub fn part_lines(&self, chord_tolerance: f64) -> Arc<ShellLines> {
        let shell = self.shell();
        let (lines, failed) = shell
            .meshes
            .lines_or_build(chord_tolerance.to_bits(), &shell.brep);
        let entity_id = self.id();
        warn_shell_line_failures(failed, |message, failed| {
            tracing::warn!(%entity_id, failed, "{message}");
        });
        lines
    }

    /// 面 `face_id` の三角形を、配置を当てずに部品の座標で返す（B-rep の全体を一度に分けた三角形の、その面の分）。
    /// 内側に点を足すのを上限で終えた面は、そこまでの三角形を返す（表示では、面を欠かさない）
    ///
    /// # Errors
    ///
    /// 面がシェルにない場合・面を三角形にできない場合。
    pub fn face_part_mesh(
        &self,
        face_id: FaceId,
        chord_tolerance: f64,
    ) -> Result<TriangleMesh3D<f64>, ProductShapeError> {
        let shell = self.shell();
        let position = *shell
            .face_positions
            .get(&face_id)
            .ok_or(ProductShapeError::UnknownFace(face_id))?;
        let mesh = shell.mesh(chord_tolerance, self.id());
        let face = mesh.faces[position]
            .as_ref()
            .map_err(|error| ProductShapeError::ShellFace(*error))?;
        let vertices = face
            .vertices
            .iter()
            .map(|&index| mesh.points[index as usize])
            .collect();
        let triangles = face
            .triangles
            .iter()
            .map(|triangle| triangle.map(|corner| corner as usize))
            .collect();
        let normals = face
            .normals
            .iter()
            .map(|normal| {
                Vector3D::new(
                    f64::from(normal.x()),
                    f64::from(normal.y()),
                    f64::from(normal.z()),
                )
            })
            .collect();
        Ok(TriangleMesh3D::with_normals(vertices, triangles, normals)
            .expect("the triangles of a face index its vertices, with one normal each"))
    }
}

impl EntityIdentity for ProductShellEntity {
    type Id = EntityId;

    fn entity_id(&self) -> EntityId {
        self.0.id()
    }
}

impl EntityDisplayProperties for ProductShellEntity {
    fn entity_visible(&self) -> bool {
        self.0.entity_visible()
    }

    fn entity_color(&self) -> [f32; 4] {
        self.0.entity_color()
    }
}

impl FaceSetEntity3DProperties<f64> for ProductShellEntity {
    type FaceId = FaceId;
    type DisplayMesh = TriangleMesh3D<f64>;
    type DisplayMeshError = ProductShapeError;

    fn face_ids(&self) -> Vec<FaceId> {
        self.shell().face_ids.clone()
    }

    /// 面 `face_id` の三角形を、ルートの形状のシェルは配置を当てて返す（[`ProductShellEntity::face_part_mesh`] に
    /// 配置を当てたもの。定義のシェルは、定義の座標のまま返す）
    fn face_display_mesh(
        &self,
        face_id: FaceId,
        chord_tolerance: f64,
    ) -> Result<TriangleMesh3D<f64>, ProductShapeError> {
        let mesh = self.face_part_mesh(face_id, chord_tolerance)?;
        match &self.shell().placement {
            Some(placement) => mesh
                .transform_similarity(placement)
                .map_err(|_| ProductShapeError::ShellFace(ShellFaceError::Placement)),
            None => Ok(mesh),
        }
    }
}

/// 加えた面単体のエンティティと、その面
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AddedProductFace {
    pub entity_id: EntityId,
    pub face_id: FaceId,
}

/// 製品形状の保持・取り込み・解決の失敗
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProductShapeError {
    /// STL のファイルを読めない（誤りの種類と理由）
    StlFile {
        kind: std::io::ErrorKind,
        reason: String,
    },
    /// STL の内容を形状にできない（理由）
    Stl(String),
    /// 保持していないエンティティ
    UnknownEntity(EntityId),
    /// 保持していない面
    UnknownFace(FaceId),
    /// 保持していない面、または道筋の決まりに合わない面の参照
    UnknownFaceReference(FaceReference),
    /// NURBS 曲面と三角形メッシュの面が混ざっている
    MixedFaceKinds,
    /// 表示用の三角形への離散化の失敗
    Tessellation(SurfaceTessellationError),
    /// 面がない
    NoFaces,
    /// シェルの元の要素の面の数が、B-rep の面の数と合わない
    SourceFaceCountMismatch,
    /// シェルの面を三角形にできない
    ShellFace(ShellFaceError),
    /// STEP のファイルを読めない（誤りの種類と理由）
    StepFile {
        kind: std::io::ErrorKind,
        reason: String,
    },
    /// STEP の内容を形状にできない
    Step(StepImportError),
    /// 製品構造にない出現の道筋
    UnknownOccurrencePath,
    /// 読んだ STEP の形状を作ったときの許容誤差が、形状のあるモデルの許容誤差と違う（読み込みの間に形状が加わった）
    ModelToleranceMismatch,
}

impl fmt::Display for ProductShapeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::StlFile { reason, .. } => write!(f, "failed to read the STL file: {reason}"),
            Self::Stl(reason) => write!(f, "failed to load STL: {reason}"),
            Self::UnknownEntity(id) => write!(f, "unknown product shape entity: {id}"),
            Self::UnknownFace(id) => write!(f, "unknown product face: {id}"),
            Self::UnknownFaceReference(reference) => {
                write!(f, "unknown product face reference: {reference}")
            }
            Self::MixedFaceKinds => write!(f, "NURBS surface faces and mesh faces are mixed"),
            Self::Tessellation(error) => write!(f, "failed to tessellate a surface face: {error}"),
            Self::NoFaces => write!(f, "no faces are given"),
            Self::SourceFaceCountMismatch => {
                write!(f, "the source faces do not match the faces of the B-rep")
            }
            Self::ShellFace(error) => write!(f, "failed to triangulate a shell face: {error}"),
            Self::StepFile { reason, .. } => write!(f, "failed to read the STEP file: {reason}"),
            Self::Step(error) => write!(f, "failed to load STEP: {error}"),
            Self::UnknownOccurrencePath => f.write_str("unknown occurrence path"),
            Self::ModelToleranceMismatch => f.write_str(
                "the shapes were built with a tolerance other than that of the model with shapes",
            ),
        }
    }
}

impl std::error::Error for ProductShapeError {}

/// 面単体のエンティティの記録（保管先から取り出し、保管先に戻す中身。選択の状態は持たない）
#[derive(Debug, Clone)]
pub struct ProductFaceRecord {
    pub entity_id: EntityId,
    pub face_id: FaceId,
    /// 形状（保管先の面と共有する）
    pub geometry: Arc<ProductFaceGeometry>,
    pub display: DisplayAttributes,
    pub attributes: Attributes,
    pub metadata: Metadata,
}

/// シェルのエンティティの記録（保管先から取り出し、保管先に戻す中身。選択の状態は持たない）
#[derive(Debug, Clone)]
pub struct ProductShellRecord {
    pub entity_id: EntityId,
    /// B-rep の表（同じ表を持つシェルは、表を共有する）
    pub brep: Arc<Brep<f64>>,
    /// ルートの形状のシェルの、ファイルの座標への配置（定義のシェルは `None`）
    pub placement: Option<SimilarityTransform3D<f64>>,
    /// 面の ID（B-rep の面の順）
    pub face_ids: Vec<FaceId>,
    pub source: Option<ShellSource>,
    pub display: DisplayAttributes,
    pub attributes: Attributes,
    pub metadata: Metadata,
}

/// 記録から製品形状の保管先に戻すときの誤り
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProductShapeRestoreError {
    /// エンティティの ID が重なっている
    DuplicateEntity(EntityId),
    /// 面の ID が重なっている
    DuplicateFace(FaceId),
    /// シェルの面の ID・元の要素の面の数が、B-rep の面の数と合わない
    FaceCountMismatch(EntityId),
    /// 部品の定義の ID が重なっている
    DuplicateDefinition(PartDefinitionId),
    /// 出現の ID が重なっている
    DuplicateOccurrence(OccurrenceId),
    /// 出現の定義、または親の定義がない
    UnknownDefinition(PartDefinitionId),
    /// 定義のシェルがない
    UnknownShell(EntityId),
    /// 定義が、ルートの形状のシェル（配置を持つシェル）を持つ
    RootShellInDefinition(EntityId),
    /// 定義のシェル（配置を持たないシェル）が、ちょうど 1 つの定義から使われていない
    ShellNotInOneDefinition(EntityId),
    /// 定義の参照が輪になる（子の出現をたどって、その定義に戻る）
    DefinitionCycle(PartDefinitionId),
    /// 出現の道筋の深さか数が、上限を超える
    OccurrencePathLimit,
    /// 道筋に置いた定義のシェルの面の数（道筋ごとに数える）が、上限を超える
    PlacedFaceLimit,
    /// 出現を道筋で置いた全体の配置が、有限でない
    NonFinitePlacement(OccurrenceId),
}

impl fmt::Display for ProductShapeRestoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateEntity(id) => write!(f, "duplicate product shape entity: {id}"),
            Self::DuplicateFace(id) => write!(f, "duplicate product face: {id}"),
            Self::FaceCountMismatch(id) => {
                write!(f, "the faces of product shell {id} do not match its B-rep")
            }
            Self::DuplicateDefinition(id) => write!(f, "duplicate part definition: {id}"),
            Self::DuplicateOccurrence(id) => write!(f, "duplicate occurrence: {id}"),
            Self::UnknownDefinition(id) => write!(f, "unknown part definition: {id}"),
            Self::UnknownShell(id) => write!(f, "unknown shell of a part definition: {id}"),
            Self::RootShellInDefinition(id) => {
                write!(f, "a part definition has a placed shell: {id}")
            }
            Self::ShellNotInOneDefinition(id) => write!(
                f,
                "shell {id} without a placement is not in exactly one part definition"
            ),
            Self::DefinitionCycle(id) => {
                write!(
                    f,
                    "part definition {id} contains itself through occurrences"
                )
            }
            Self::OccurrencePathLimit => {
                write!(
                    f,
                    "the occurrence paths exceed the limit of the depth or the number"
                )
            }
            Self::PlacedFaceLimit => {
                f.write_str("the faces placed along the occurrence paths exceed the limit")
            }
            Self::NonFinitePlacement(id) => {
                write!(
                    f,
                    "occurrence {id} is placed with a non-finite transformation"
                )
            }
        }
    }
}

impl std::error::Error for ProductShapeRestoreError {}

/// 製品形状のエンティティの保管先（面単体とシェルを、それぞれ加えた順に保持する。シェルは、ルートの形状のシェルと
/// 定義のシェルの両方を持ち、製品構造の定義は、定義のシェルを保管先の位置で指す）
#[derive(Debug, Default)]
pub struct ProductShapeStore {
    entities: Vec<ProductFaceEntity>,
    shells: Vec<ProductShellEntity>,
    structure: ProductStructure,
    /// 隠した出現の道筋（隠した順。設計: PRODUCT_STRUCTURE_DESIGN.md 6 章）
    hidden_paths: Vec<Vec<OccurrenceId>>,
}

/// 面の参照が指す面
enum ReferencedFace<'a> {
    /// 面単体の番号
    Single(usize),
    /// シェルの番号と B-rep の面の順の位置、全体の座標への配置と、道筋の位置（ルートの形状のシェルは `None`）
    Shell {
        shell: usize,
        position: usize,
        placement: &'a SimilarityTransform3D<f64>,
        path: Option<usize>,
    },
}

/// 形状にするシェルの面（同じシェル・同じ道筋の面を 1 つにまとめる）
struct ShellFaces<'a> {
    shell: usize,
    path: Option<usize>,
    placement: &'a SimilarityTransform3D<f64>,
    /// B-rep の面の順の位置（初めに選んだ順）
    positions: Vec<usize>,
}

impl ProductShapeStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// 面単体の記録 `records` とシェルの記録 `shells` を、その順に持ち、製品構造を `structure` とする保管先を作る
    /// （ID は記録のまま）
    ///
    /// # Errors
    ///
    /// エンティティの ID、または面の ID が（面単体とシェルをまたいでも）重なっている場合、シェルの面の ID・元の
    /// 要素の面の数が、B-rep の面の数と合わない場合。製品構造が正しくない場合（定義・出現の ID の重なり・ない定義・
    /// ないシェル・ルートの形状のシェルを持つ定義・ちょうど 1 つの定義から使われていない定義のシェル・定義の参照の
    /// 輪・道筋の上限）。
    pub fn from_records(
        records: Vec<ProductFaceRecord>,
        shells: Vec<ProductShellRecord>,
        structure: ProductStructureRecord,
    ) -> Result<Self, ProductShapeRestoreError> {
        let mut entity_ids = HashSet::new();
        let mut face_ids = HashSet::new();
        let mut entities = Vec::with_capacity(records.len());
        for record in records {
            if !entity_ids.insert(record.entity_id) {
                return Err(ProductShapeRestoreError::DuplicateEntity(record.entity_id));
            }
            if !face_ids.insert(record.face_id) {
                return Err(ProductShapeRestoreError::DuplicateFace(record.face_id));
            }
            entities.push(ProductFaceEntity(GeometricEntity::restore(
                record.entity_id,
                ProductFace {
                    id: record.face_id,
                    geometry: record.geometry,
                },
                record.display,
                record.attributes,
                record.metadata,
            )));
        }
        let mut shell_entities = Vec::with_capacity(shells.len());
        // 同じ B-rep の表を持つシェルの三角形の置き場
        let mut shared: HashMap<*const Brep<f64>, Arc<ShellMeshCache>> = HashMap::new();
        for record in shells {
            if !entity_ids.insert(record.entity_id) {
                return Err(ProductShapeRestoreError::DuplicateEntity(record.entity_id));
            }
            let face_count = record.brep.face_count();
            let source_matches = record
                .source
                .as_ref()
                .is_none_or(|source| source.faces.len() == face_count);
            if record.face_ids.len() != face_count || !source_matches {
                return Err(ProductShapeRestoreError::FaceCountMismatch(
                    record.entity_id,
                ));
            }
            if let Some(&duplicate) = record.face_ids.iter().find(|&&id| !face_ids.insert(id)) {
                return Err(ProductShapeRestoreError::DuplicateFace(duplicate));
            }
            let meshes = Arc::clone(shared.entry(Arc::as_ptr(&record.brep)).or_default());
            shell_entities.push(ProductShellEntity(GeometricEntity::restore(
                record.entity_id,
                ProductShell::new(
                    record.brep,
                    record.placement,
                    record.face_ids,
                    record.source,
                    meshes,
                ),
                record.display,
                record.attributes,
                record.metadata,
            )));
        }
        let kinds: Vec<(EntityId, bool, usize)> = shell_entities
            .iter()
            .map(|entity| {
                let shell = entity.shell();
                (
                    entity.id(),
                    shell.placement.is_none(),
                    shell.brep.face_count(),
                )
            })
            .collect();
        let structure = ProductStructure::from_record(structure, &kinds)?;
        Ok(Self {
            entities,
            shells: shell_entities,
            structure,
            hidden_paths: Vec::new(),
        })
    }

    /// 保持しているシェルのエンティティの記録（加えた順）
    pub fn shell_records(&self) -> Vec<ProductShellRecord> {
        self.shells
            .iter()
            .map(|entity| {
                let shell = entity.shell();
                ProductShellRecord {
                    entity_id: entity.id(),
                    brep: Arc::clone(&shell.brep),
                    placement: shell.placement,
                    face_ids: shell.face_ids.clone(),
                    source: shell.source.clone(),
                    display: entity.0.display().clone(),
                    attributes: entity.0.attributes().clone(),
                    metadata: entity.0.metadata().clone(),
                }
            })
            .collect()
    }

    /// 製品構造の記録（定義は加えた順。出現は、根の出現、続けて定義の順に、その子の出現）
    pub(crate) fn structure_record(&self) -> ProductStructureRecord {
        let shell_ids: Vec<EntityId> = self.shells.iter().map(ProductShellEntity::id).collect();
        self.structure.record(&shell_ids)
    }

    /// B-rep の表 `brep` を配置 `placement` で置く、ルートの形状のシェルのエンティティを加える（面ごとに新しい面の
    /// ID を作る。同じ表を渡したシェルは、表と三角形を共有する。配置は、合成の丸めで回転が直交からずれていても、
    /// 直交に直して持つ）
    ///
    /// # Errors
    ///
    /// 元の要素 `source` の面の数が、B-rep の面の数と合わない場合。
    pub fn add_shell(
        &mut self,
        brep: Arc<Brep<f64>>,
        placement: SimilarityTransform3D<f64>,
        source: Option<ShellSource>,
    ) -> Result<EntityId, ProductShapeError> {
        let face_count = brep.face_count();
        if source
            .as_ref()
            .is_some_and(|source| source.faces.len() != face_count)
        {
            return Err(ProductShapeError::SourceFaceCountMismatch);
        }
        let meshes = shared_meshes(self.shells.iter(), &brep);
        let position = self.push_shell(
            brep,
            Some(placement.renormalized()),
            source,
            Metadata::default(),
            meshes,
        );
        Ok(self.shells[position].id())
    }

    /// シェルのエンティティを、三角形の置き場 `meshes` と一緒に加え、その位置を返す（面ごとに新しい面の ID を作る。
    /// 面の数は確かめてある）
    fn push_shell(
        &mut self,
        brep: Arc<Brep<f64>>,
        placement: Option<SimilarityTransform3D<f64>>,
        source: Option<ShellSource>,
        metadata: Metadata,
        meshes: Arc<ShellMeshCache>,
    ) -> usize {
        let face_count = brep.face_count();
        let entity = ProductShellEntity(GeometricEntity::restore(
            EntityId::new_random(),
            ProductShell::new(
                brep,
                placement,
                (0..face_count).map(|_| FaceId::new_random()).collect(),
                source,
                meshes,
            ),
            DisplayAttributes::default(),
            Attributes::new(),
            metadata,
        ));
        self.shells.push(entity);
        self.shells.len() - 1
    }

    /// 読んだ STEP の形状 `shapes` を加え、読み込みの結果を返す（製品の定義ごとに部品の定義を作り、その形状を定義の
    /// シェルにする。STEP の根の製品は、根の出現で置く。製品構造でたどれなかった形状は、ルートの形状のシェルにする。
    /// 作ってある表示用の三角形は、そのまま使う）
    ///
    /// # Errors
    ///
    /// 加えた後の製品形状の全体の、出現の道筋・道筋に置いた面の数が上限を超える、または道筋の全体の配置が有限で
    /// ない場合（何も加えない。上限を超えたモデルファイルは、開けないため）。
    pub fn add_step_shapes(
        &mut self,
        shapes: StepShapes,
    ) -> Result<StepImportReport, ProductShapeError> {
        let (imported, meshes, report) = shapes.into_parts();
        let first = self.shells.len();
        let occurrence = |occurrence: step_import::ImportedOccurrence| Occurrence {
            id: OccurrenceId::new_random(),
            definition: occurrence.definition,
            placement: occurrence.placement,
            name: occurrence.name,
            source: occurrence.source,
        };
        let shells = &imported.shells;
        let definitions = imported
            .definitions
            .into_iter()
            .map(|definition| PartDefinition {
                id: PartDefinitionId::new_random(),
                name: definition.name,
                faces: definition
                    .shells
                    .iter()
                    .map(|&shell| shells[shell].brep.face_count())
                    .sum(),
                shells: definition
                    .shells
                    .into_iter()
                    .map(|shell| first + shell)
                    .collect(),
                occurrences: definition.occurrences.into_iter().map(occurrence).collect(),
                source: Some(PartDefinitionSource {
                    file_name: imported.file_name.clone(),
                    product: definition.product,
                }),
            })
            .collect();
        let roots = imported.roots.into_iter().map(occurrence).collect();
        // 道筋が多すぎれば、シェルも加えない
        self.structure.append(definitions, roots).map_err(|error| {
            let limit = match error {
                ProductShapeRestoreError::PlacedFaceLimit => StepImportLimit::PlacedFaces,
                ProductShapeRestoreError::NonFinitePlacement(_) => StepImportLimit::PlacementRange,
                _ => StepImportLimit::OccurrencePaths,
            };
            ProductShapeError::Step(StepImportError::Limit(limit))
        })?;
        let root_shells: HashSet<usize> = imported.root_shells.iter().copied().collect();
        for (index, (shell, meshes)) in imported.shells.into_iter().zip(meshes).enumerate() {
            // 製品構造でたどれなかった形状は、配置なしで置く
            let placement = root_shells
                .contains(&index)
                .then(SimilarityTransform3D::identity);
            self.push_shell(
                shell.brep,
                placement,
                Some(shell.source),
                shell.metadata,
                meshes,
            );
        }
        Ok(report)
    }

    /// 保持しているエンティティの記録（加えた順）
    pub fn records(&self) -> Vec<ProductFaceRecord> {
        self.entities
            .iter()
            .map(|entity| ProductFaceRecord {
                entity_id: entity.id(),
                face_id: entity.face().id(),
                geometry: Arc::clone(&entity.face().geometry),
                display: entity.display().clone(),
                attributes: entity.0.attributes().clone(),
                metadata: entity.0.metadata().clone(),
            })
            .collect()
    }

    /// 形状 `geometry` の面を 1 つ持つ面単体のエンティティを加える
    pub fn add_face(&mut self, geometry: ProductFaceGeometry) -> AddedProductFace {
        let face_id = FaceId::new_random();
        let entity = ProductFaceEntity(GeometricEntity::new(ProductFace {
            id: face_id,
            geometry: Arc::new(geometry),
        }));
        let added = AddedProductFace {
            entity_id: entity.id(),
            face_id,
        };
        self.entities.push(entity);
        added
    }

    /// 保持している面単体のエンティティ（加えた順）
    pub fn entities(&self) -> &[ProductFaceEntity] {
        &self.entities
    }

    /// 形状（面単体のエンティティ・シェル）を 1 つも持っていないか
    pub fn is_empty(&self) -> bool {
        self.entities.is_empty() && self.shells.is_empty()
    }

    /// 保持しているシェルのエンティティ（加えた順。ルートの形状のシェルと定義のシェル）
    pub fn shells(&self) -> &[ProductShellEntity] {
        &self.shells
    }

    /// 表示中のシェルと、その全体の座標への配置（ルートの形状のシェル、続けて表示中の道筋ごとに、その定義のシェル。
    /// 道筋は、根の出現から深さ優先の順。同じ定義のシェルは、表示中の道筋の数だけ現れる）
    pub fn visible_placed_shells(&self) -> Vec<(&ProductShellEntity, &SimilarityTransform3D<f64>)> {
        let roots = self.shells.iter().filter_map(|entity| {
            entity
                .shell()
                .placement
                .as_ref()
                .map(|placement| (entity, placement))
        });
        let definitions = self.structure.definitions();
        let shown = self.shown_paths();
        let placed = self
            .structure
            .paths()
            .iter()
            .zip(shown)
            .filter(|(_, shown)| *shown)
            .flat_map(|(path, _)| {
                definitions[path.definition]
                    .shells
                    .iter()
                    .map(move |&shell| (&self.shells[shell], &path.placement))
            });
        roots
            .chain(placed)
            .filter(|(entity, _)| entity.entity_visible())
            .collect()
    }

    /// 表示中のシェルの稜線の線と面上線（許容弦誤差 `chord_tolerance`）のうち、置き場にないものを、B-rep ごとに別の
    /// スレッドに並べて作り、作り終えるまで待つ（同じ B-rep は 1 回。スレッドの数は、使えるスレッドの数まで。スレッドを
    /// 作れなければ、残りはこのスレッドで作る）
    pub fn build_lines(&self, chord_tolerance: f64) {
        let mut seen = HashSet::new();
        let shells: Vec<&ProductShellEntity> = self
            .visible_placed_shells()
            .into_iter()
            .map(|(shell, _)| shell)
            .filter(|shell| seen.insert(Arc::as_ptr(&shell.shell().meshes)))
            .collect();
        let threads = std::thread::available_parallelism()
            .map_or(1, NonZeroUsize::get)
            .min(shells.len());
        let next = AtomicUsize::new(0);
        let build_rest = || {
            while let Some(shell) = shells.get(next.fetch_add(1, Ordering::Relaxed)) {
                shell.part_lines(chord_tolerance);
            }
        };
        std::thread::scope(|scope| {
            for _ in 1..threads {
                let spawned = std::thread::Builder::new()
                    .name("shell-lines".to_string())
                    .spawn_scoped(scope, build_rest);
                if let Err(error) = spawned {
                    tracing::warn!(
                        "cannot start a thread to divide edges and faces into lines: {error}"
                    );
                    break;
                }
            }
            build_rest();
        });
    }

    /// 表示中のシェルの表示用の三角形（許容弦誤差 `chord_tolerance`。`None` なら作らない）と稜線の線と面上線
    /// （許容弦誤差 `edge_chord_tolerance`）を、B-rep ごとに作る仕事（同じ B-rep は 1 回。定義のシェルは、その定義の
    /// 出現の道筋のどれかが表示中のときだけ）
    pub fn display_mesh_work(
        &self,
        chord_tolerance: Option<f64>,
        edge_chord_tolerance: f64,
    ) -> DisplayMeshWork {
        let shown_definitions: HashSet<usize> = self
            .structure
            .paths()
            .iter()
            .zip(self.shown_paths())
            .filter(|(_, shown)| *shown)
            .map(|(path, _)| path.definition)
            .collect();
        let mut seen = HashSet::new();
        let items = self
            .shells
            .iter()
            .enumerate()
            .filter(|(index, entity)| {
                entity.shell().placement.is_some()
                    || self
                        .structure
                        .definition_of_shell(*index)
                        .is_some_and(|definition| shown_definitions.contains(&definition))
            })
            .map(|(_, entity)| entity)
            .filter(|entity| entity.entity_visible())
            .filter(|entity| seen.insert(Arc::as_ptr(&entity.shell().meshes)))
            .map(|entity| {
                let shell = entity.shell();
                MeshItem {
                    brep: Arc::clone(&shell.brep),
                    meshes: Arc::clone(&shell.meshes),
                    faces: MeshItemFaces::Shell {
                        entity_id: entity.id(),
                        face_ids: shell.face_ids.clone(),
                    },
                }
            })
            .collect();
        DisplayMeshWork::new(items, chord_tolerance, edge_chord_tolerance)
    }

    /// すべてのシェルの、許容弦誤差 `chord_tolerance` の三角形を、置き場から捨てる（ほかの許容弦誤差の三角形と、
    /// 稜線の線と面上線は残す）
    pub fn release_meshes(&self, chord_tolerance: f64) {
        let mut seen = HashSet::new();
        for entity in &self.shells {
            let meshes = &entity.shell().meshes;
            if seen.insert(Arc::as_ptr(meshes)) {
                meshes.release(chord_tolerance.to_bits());
            }
        }
    }

    /// エンティティ `entity_id`（面単体かシェル）の表示・非表示を切り替える（定義のシェルは、その定義のすべての
    /// 出現で切り替わる）。変わったかを返す
    ///
    /// # Errors
    ///
    /// エンティティを保持していない場合。
    pub fn set_visible(
        &mut self,
        entity_id: EntityId,
        visible: bool,
    ) -> Result<bool, ProductShapeError> {
        let display = match self
            .entities
            .iter_mut()
            .find(|entity| entity.id() == entity_id)
        {
            Some(entity) => entity.0.display_mut(),
            None => self
                .shells
                .iter_mut()
                .find(|shell| shell.id() == entity_id)
                .ok_or(ProductShapeError::UnknownEntity(entity_id))?
                .0
                .display_mut(),
        };
        let changed = display.visible != visible;
        display.visible = visible;
        Ok(changed)
    }

    /// すべての面の参照（表示・非表示によらない。[`Self::visible_face_references`] と同じ順）
    pub fn face_references(&self) -> Vec<FaceReference> {
        self.face_references_where(false)
    }

    /// 表示中のすべての面の参照（面単体、続けてルートの形状のシェルの面、続けて表示中の道筋ごとに、その定義の
    /// シェルの面。それぞれ加えた順で、道筋は [`Self::visible_placed_shells`] の順、シェルの面は B-rep の面の順）
    pub fn visible_face_references(&self) -> Vec<FaceReference> {
        self.face_references_where(true)
    }

    /// 面の参照（`visible_only` なら、表示中のエンティティと道筋の面だけ）
    fn face_references_where(&self, visible_only: bool) -> Vec<FaceReference> {
        let shown = move |display: &DisplayAttributes| !visible_only || display.visible;
        let shown_paths = if visible_only {
            self.shown_paths()
        } else {
            vec![true; self.structure.paths().len()]
        };
        let singles = self
            .entities
            .iter()
            .filter(|entity| shown(entity.display()))
            .map(|entity| FaceReference::root(entity.face().id()));
        let roots = self
            .shells
            .iter()
            .filter(|entity| entity.shell().placement.is_some() && shown(entity.0.display()))
            .flat_map(|entity| {
                entity
                    .shell()
                    .face_ids
                    .iter()
                    .copied()
                    .map(FaceReference::root)
            });
        let definitions = self.structure.definitions();
        let placed = self
            .structure
            .paths()
            .iter()
            .zip(shown_paths)
            .filter(|(_, path_shown)| *path_shown)
            .flat_map(move |(path, _)| {
                definitions[path.definition]
                    .shells
                    .iter()
                    .map(|&shell| &self.shells[shell])
                    .filter(move |entity| shown(entity.0.display()))
                    .flat_map(move |entity| {
                        entity
                            .shell()
                            .face_ids
                            .iter()
                            .map(move |&face_id| FaceReference::new(path.path.clone(), face_id))
                    })
            });
        singles.chain(roots).chain(placed).collect()
    }

    /// すべての面の ID が指す面
    fn face_locations(&self) -> HashMap<FaceId, FaceLocation> {
        let singles = self
            .entities
            .iter()
            .enumerate()
            .map(|(index, entity)| (entity.face().id(), FaceLocation::Single(index)));
        let shells = self.shells.iter().enumerate().flat_map(|(shell, entity)| {
            entity
                .shell()
                .face_ids
                .iter()
                .enumerate()
                .map(move |(position, &id)| (id, FaceLocation::Shell { shell, position }))
        });
        singles.chain(shells).collect()
    }

    /// 面の参照 `reference` が指す面（`locations` は [`Self::face_locations`]）。道筋の決まりに合わない参照（ルートの
    /// 形状の面に道筋がある・定義のシェルの面に、その定義の出現で終わる道筋がない）は `None`
    fn locate(
        &self,
        locations: &HashMap<FaceId, FaceLocation>,
        reference: &FaceReference,
    ) -> Option<ReferencedFace<'_>> {
        match *locations.get(&reference.face_id())? {
            FaceLocation::Single(index) => reference
                .path()
                .is_empty()
                .then_some(ReferencedFace::Single(index)),
            FaceLocation::Shell { shell, position } => {
                let (placement, path) = match &self.shells[shell].shell().placement {
                    Some(placement) => (placement, None),
                    None => {
                        let index = self.structure.path_position(reference.path())?;
                        let placed = &self.structure.paths()[index];
                        if self.structure.definition_of_shell(shell) != Some(placed.definition) {
                            return None;
                        }
                        (&placed.placement, Some(index))
                    }
                };
                if path.is_none() && !reference.path().is_empty() {
                    return None;
                }
                Some(ReferencedFace::Shell {
                    shell,
                    position,
                    placement,
                    path,
                })
            }
        }
    }

    /// 面の参照の集合を、ツールパス生成の入力の形状にする
    ///
    /// 面単体の三角形メッシュの面とシェルの面は 1 つのメッシュにつなげ、NURBS 曲面の面単体は曲面の集合にする。シェル
    /// の面は、許容弦誤差 `chord_tolerance` で三角形に分け、シェルと道筋の組ごとに境界の頂点を共有して、道筋の全体の
    /// 配置で置く。同じ面の参照は 1 回だけ使う。
    ///
    /// # Errors
    ///
    /// 面がない場合、保持していない面・道筋の決まりに合わない参照がある場合、NURBS 曲面の面単体とほかの面が混ざって
    /// いる場合、シェルの面を三角形に分けられない場合。
    ///
    /// 形状と一緒に、シェルの面のうち、境界から来た離れを受け入れた面を返す（面の参照の順）。
    pub(crate) fn resolve_solver_geometry(
        &self,
        faces: &[FaceReference],
        chord_tolerance: f64,
    ) -> Result<(SolverGeometry, Vec<BoundaryDeviationFace>), ProductShapeError> {
        let locations = self.face_locations();
        let mut seen = HashSet::new();
        let mut singles = Vec::new();
        // シェルと道筋の組ごとの面（初めに選んだ順）
        let mut shell_faces: Vec<ShellFaces<'_>> = Vec::new();
        let mut group_of: HashMap<(usize, Option<usize>), usize> = HashMap::new();
        for reference in faces {
            if !seen.insert(reference) {
                continue;
            }
            let located = self
                .locate(&locations, reference)
                .ok_or_else(|| ProductShapeError::UnknownFaceReference(reference.clone()))?;
            match located {
                ReferencedFace::Single(index) => {
                    singles.push(self.entities[index].face().geometry())
                }
                ReferencedFace::Shell {
                    shell,
                    position,
                    placement,
                    path,
                } => {
                    let group = *group_of.entry((shell, path)).or_insert_with(|| {
                        shell_faces.push(ShellFaces {
                            shell,
                            path,
                            placement,
                            positions: Vec::new(),
                        });
                        shell_faces.len() - 1
                    });
                    shell_faces[group].positions.push(position);
                }
            }
        }
        if singles.is_empty() && shell_faces.is_empty() {
            return Err(ProductShapeError::NoFaces);
        }

        if shell_faces.is_empty()
            && singles
                .iter()
                .all(|geometry| matches!(geometry, ProductFaceGeometry::Surface(_)))
        {
            let surfaces = singles
                .into_iter()
                .filter_map(|geometry| match geometry {
                    ProductFaceGeometry::Surface(surface) => Some(surface.clone()),
                    ProductFaceGeometry::Mesh(_) => None,
                })
                .collect();
            return Ok((SolverGeometry::NurbsSurfaceSet(surfaces), Vec::new()));
        }

        let single_meshes = singles
            .into_iter()
            .map(|geometry| match geometry {
                ProductFaceGeometry::Mesh(mesh) => Ok(mesh),
                ProductFaceGeometry::Surface(_) => Err(ProductShapeError::MixedFaceKinds),
            })
            .collect::<Result<Vec<_>, _>>()?;
        let (shell_meshes, deviated): (Vec<_>, Vec<_>) = shell_faces
            .iter()
            .map(|group| self.shell_solver_mesh(group, chord_tolerance))
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .unzip();
        let meshes: Vec<&TriangleMesh3D<f64>> =
            single_meshes.into_iter().chain(&shell_meshes).collect();
        // 面の参照の順にする
        let mut deviated: Vec<BoundaryDeviationFace> = deviated.into_iter().flatten().collect();
        let order: HashMap<&FaceReference, usize> = faces
            .iter()
            .enumerate()
            .rev()
            .map(|(position, face)| (face, position))
            .collect();
        deviated.sort_by_key(|face| order[&face.face]);
        Ok((
            SolverGeometry::TriangleMesh(concatenate_triangle_meshes(&meshes)),
            deviated,
        ))
    }

    /// シェルと道筋の組 `group` の面を、許容弦誤差 `chord_tolerance` で三角形に分けて道筋の全体の配置で置き、境界から
    /// 来た離れを受け入れた面を返す
    fn shell_solver_mesh(
        &self,
        group: &ShellFaces<'_>,
        chord_tolerance: f64,
    ) -> Result<(TriangleMesh3D<f64>, Vec<BoundaryDeviationFace>), ProductShapeError> {
        let entity = &self.shells[group.shell];
        let shell = entity.shell();
        let (mesh, deviated) = shell.solver_mesh(
            &group.positions,
            group.placement,
            chord_tolerance,
            entity.id(),
        )?;
        let path = group
            .path
            .map_or(&[][..], |index| &self.structure.paths()[index].path[..]);
        let deviated = deviated
            .into_iter()
            .map(|(position, bound)| BoundaryDeviationFace {
                face: FaceReference::new(path.to_vec(), shell.face_ids[position]),
                bound,
            })
            .collect();
        Ok((mesh, deviated))
    }

    /// 面の参照の集合 `faces` を [`Self::resolve_solver_geometry`] で形状にするときに、シェルの面を許容弦誤差
    /// `chord_tolerance` で三角形に分け終えているか（分けていないシェルは、別のスレッドで分け始める。シェルの面が
    /// なければ、分け終えているとする）
    pub(crate) fn prepare_solver_geometry(
        &self,
        faces: &[FaceReference],
        chord_tolerance: f64,
    ) -> bool {
        let locations = self.face_locations();
        // 加工の対象の面を持つシェルと、B-rep の座標の許容弦誤差（同じ組は 1 回）
        let mut targets: Vec<(&ProductShellEntity, f64)> = Vec::new();
        let mut seen = HashSet::new();
        for reference in faces {
            if let Some(ReferencedFace::Shell {
                shell, placement, ..
            }) = self.locate(&locations, reference)
            {
                let tolerance = chord_tolerance / placement.scale_factor();
                if seen.insert((shell, tolerance.to_bits())) {
                    targets.push((&self.shells[shell], tolerance));
                }
            }
        }
        // 同じ置き場で、置き場に入らない数の許容弦誤差が要る（同じ B-rep を違う拡大で置いた）ときは、作り終えた
        // 三角形が互いを捨て合うため、別のスレッドでは作らない（形状にするときに、そのスレッドで作る）
        let mut keys: Vec<(*const ShellMeshCache, u64)> = targets
            .iter()
            .map(|(entity, tolerance)| (Arc::as_ptr(&entity.shell().meshes), tolerance.to_bits()))
            .collect();
        keys.sort_unstable();
        keys.dedup();
        let crowded = keys
            .chunk_by(|a, b| a.0 == b.0)
            .any(|same| same.len() > CACHED_SHELL_MESHES);
        if crowded {
            return true;
        }
        // すべてのシェルを分け始めるため、途中でやめない
        let started = targets.iter().fold(true, |ready, (entity, tolerance)| {
            let prepared = entity.shell().prepare_mesh(*tolerance, entity.id());
            ready && prepared
        });
        // 分け終えた三角形が、ほかの三角形を作り終えて捨てられていないかを、最後にまとめて確かめる
        started
            && targets
                .iter()
                .all(|(entity, tolerance)| entity.shell().mesh_ready(*tolerance))
    }
}

mod display_mesh_work;
mod product_structure;
mod product_tree;
mod shell_lines;
mod shell_mesh;
mod step_import;
pub(crate) use step_import::geometry_tolerances;
mod step_shapes;
mod stl_import;

#[cfg(test)]
mod tests;

#[cfg(test)]
pub(crate) mod test_fixtures;
