//! 空間モデルの文書（開いたモデルファイル・製品形状・加工手順・保存していない変更）
//!
//! 1 つのウィンドウで扱う空間モデルの状態をまとめて持つ（設計: SPACE_MODEL_FILE_DESIGN.md 6 章。タブで複数の空間
//! モデルを扱うときは、この文書を複数持つ）。加工手順は 1 つを、加工工程はそのうち選んだ 1 つを編集の対象とする。
//! 加工工程は、加えて・複写して・消して・並べ替えられる（手順には、いつも 1 つ以上の工程がある）。

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use application::cam_simulation_workflow::{CamSimulationWorkflowResult, CamToolpathResult};
pub use application::imported_toolpath::ImportedToolpathState;
pub use application::machining_sequence::MachiningOperationId;
use application::machining_sequence::ToolSetReference;
use application::machining_sequence::{
    MachiningOperationContent, MachiningSequenceId, MachiningSequenceStore, MachiningStage,
    MachiningStock, OperationSpec, ScanlineCutDirection, ScanlineParams, ScanlineToolRange,
    StockMargins, Tool, scanline_finish_operation_content,
};
use application::model_tolerance::ModelTolerance;
use application::product_shape::{
    EntityDisplayProperties, FaceReference, FaceSetEntity3DProperties, ProductFaceGeometry,
    ProductShapeError, ProductShapeStore, StepImportReport,
};
/// 製品構造の木の行
pub use application::product_shape::{ProductTreeItem, ProductTreeRow};
use application::space_model_file::SpaceModel;
#[cfg(test)]
use application::space_model_file::SpaceModelFileError;
use application::tool_library::align_sequence_tools;

use crate::cam_sim_visualization_converter::create_toolpath_wireframe_vertices;
use crate::cutting_simulation_session::CuttingToolKind;
use crate::display_mesh_preparation::DisplayMeshPreparation;
use crate::mesh_converter::WireframeVertex;
use crate::model_file_reading::ModelFile;
use crate::model_file_saving::{ModelFileSaving, SavedModelFile};
use crate::product_shape_converter::{
    ProductShapeDisplaySettings, ProductShapeMesh, ProductShapeMeshes, ProductShapeMeshesBuilder,
    face_set_entity_to_mesh,
};
use crate::step_reading::{ModelToleranceChoice, StepReading, StepShapes, StepToleranceMatching};
use crate::stl_reading::{StlReading, StlShape};
use crate::tool_library_session::ToolLibrarySession;
use crate::toolpath_converter::ToolPathVisualizationSettings;

/// 空間モデルに加工手順・加工工程がないときに作る、加工手順・加工工程の名前（画面の言語の名前を渡す）
#[derive(Debug, Clone, Copy)]
pub struct DefaultNames<'a> {
    pub sequence: &'a str,
    pub operation: &'a str,
}

/// 新しく作る、名前が `name` の加工工程の中身（直径 10 mm のボールエンドミル、ピックフィード 2 mm）
fn initial_operation_content(name: String) -> MachiningOperationContent {
    scanline_finish_operation_content(
        name,
        CuttingToolKind::BallEndMill.tool(10.0, None),
        ScanlineParams {
            stepover: 2.0,
            feed_rate: 1200.0,
            tool_range: ScanlineToolRange::default(),
            cut_direction: ScanlineCutDirection::default(),
            angle_degrees: 0.0,
        },
    )
}

/// 新しく作る加工手順の素材（製品形状を囲む箱、精度 0.05 mm）
fn initial_stock() -> MachiningStock {
    MachiningStock {
        margins: StockMargins::default(),
        precision: 0.05,
    }
}

/// 加工工程の一覧の 1 行
#[derive(Debug, Clone, PartialEq)]
pub struct OperationListItem {
    pub id: MachiningOperationId,
    pub name: String,
    pub stage: MachiningStage,
    pub spec: OperationSpec,
    pub tool: Tool<f64>,
    /// 工具を選んだツールライブラリの項目（ライブラリから選んでいない工程は `None`）
    pub toolset: Option<ToolSetReference>,
    /// 計算の条件を設定したか（設定していない工程は計算しない）
    pub conditions_set: bool,
}

/// 空間モデルの文書
#[derive(Debug)]
pub struct SpaceModelDocument {
    model: SpaceModel,
    /// 編集の対象の加工手順と加工工程
    sequence: MachiningSequenceId,
    operation: MachiningOperationId,
    /// 開いた・保存したモデルファイル（まだなければ `None`）
    path: Option<PathBuf>,
    /// まだ保存していない文書の名前（なければ `None`。保存すると、保存したファイルの名前になる）
    unsaved_name: Option<String>,
    /// 変更の番号（変えるたびに 1 つ進める）
    revision: u64,
    /// 保存した・開いたときの変更の番号（今の番号と違えば、保存していない変更がある）
    saved_revision: u64,
    display: ProductShapeDisplaySettings,
}

impl SpaceModelDocument {
    /// 空の空間モデル（製品形状なし。加工工程を 1 つ持つ加工手順。名前は `names`）の文書を作る
    pub fn new(names: DefaultNames<'_>) -> Self {
        Self::from_model(
            SpaceModel::new(
                ModelTolerance::DEFAULT,
                ProductShapeStore::new(),
                MachiningSequenceStore::new(),
            ),
            None,
            names,
        )
    }

    /// 読んだモデルファイル `file` を、空間モデルの文書にする
    ///
    /// 加工手順がなければ、加工工程を 1 つ持つ加工手順を作る。加工工程は、最初の加工手順の最初の加工工程を編集の
    /// 対象にする（なければ作る）。作る加工手順・加工工程の名前は `names`。
    pub fn from_model_file(file: ModelFile, names: DefaultNames<'_>) -> Self {
        Self::from_model(*file.model, Some(file.path), names)
    }

    /// モデルファイル `path` を、今のスレッドで読んで開く（試験で、保存したファイルを開く）
    #[cfg(test)]
    pub(crate) fn open(path: &Path, names: DefaultNames<'_>) -> Result<Self, SpaceModelFileError> {
        let (model, _) = crate::model_file_reading::load_on_current_thread(path)?;
        Ok(Self::from_model(model, Some(path.to_path_buf()), names))
    }

    fn from_model(mut model: SpaceModel, path: Option<PathBuf>, names: DefaultNames<'_>) -> Self {
        // 作る加工手順の加工の対象は、製品形状のすべての面にする
        let sequence = match model.sequences.sequence_ids().first() {
            Some(&sequence) => sequence,
            None => model.sequences.create_sequence(
                names.sequence.to_string(),
                model.shapes.face_references(),
                initial_stock(),
            ),
        };
        let operation = match model
            .sequences
            .operation_ids(sequence)
            .expect("the sequence is held")
            .first()
        {
            Some(&operation) => operation,
            None => model
                .sequences
                .add_operation(
                    sequence,
                    initial_operation_content(names.operation.to_string()),
                )
                .expect("the sequence is held"),
        };
        let mut document = Self {
            model,
            sequence,
            operation,
            path,
            unsaved_name: None,
            revision: 0,
            saved_revision: 0,
            display: ProductShapeDisplaySettings::default(),
        };
        // 前の版で残した、前の条件の CL を除く（すべての加工手順。利用者が変えたものではないため、保存していない変更に
        // しない）
        for sequence in document.model.sequences.sequence_ids() {
            document
                .model
                .toolpaths
                .remove_outdated(&document.model.sequences, sequence)
                .expect("the sequence is held");
        }
        document.saved_revision = document.revision;
        document
    }

    /// モデルの許容誤差
    pub fn model_tolerance(&self) -> ModelTolerance {
        self.model.tolerance()
    }

    /// 開いた・保存したモデルファイル
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// まだ保存していない文書の名前（保存した・開いた文書と、名前を付けていない文書は `None`）
    pub fn unsaved_name(&self) -> Option<&str> {
        match self.path {
            Some(_) => None,
            None => self.unsaved_name.as_deref(),
        }
    }

    /// まだ保存していない文書の名前を `name` にする（保存すると、保存したファイルの名前になる）
    pub fn set_unsaved_name(&mut self, name: String) {
        self.unsaved_name = Some(name);
    }

    /// 保存していない変更があるか
    pub fn is_modified(&self) -> bool {
        self.revision != self.saved_revision
    }

    /// 変えたことを記録する（保存していない変更にする）
    fn mark_modified(&mut self) {
        self.revision += 1;
    }

    /// 今の空間モデルの写しを、モデルファイル `path` に、別のスレッドで保存し始める（プログラムの版
    /// `program_version` を記録する）
    ///
    /// 保存し終えたら、結果を [`Self::finish_saving`] に渡す。保存し始めた後に変えたものは、保存しない。
    pub fn start_saving(&self, path: PathBuf, program_version: &str) -> ModelFileSaving {
        ModelFileSaving::start(self.model.snapshot(), self.revision, path, program_version)
    }

    /// 保存し終えたモデルファイル `saved` を、以後の開いたファイルとする（保存し始めた後に変えたものは、保存して
    /// いない変更として残す）
    pub fn finish_saving(&mut self, saved: SavedModelFile) {
        self.path = Some(saved.path);
        self.unsaved_name = None;
        self.saved_revision = saved.revision;
    }

    /// モデルファイル `path` に、今のスレッドで保存する（試験で、保存したファイルを用意する）
    #[cfg(test)]
    pub(crate) fn save_as(
        &mut self,
        path: &Path,
        program_version: &str,
    ) -> Result<(), SpaceModelFileError> {
        let saved = crate::model_file_saving::save_on_current_thread(
            self.model.snapshot(),
            self.revision,
            path.to_path_buf(),
            program_version,
        )?;
        self.finish_saving(saved);
        Ok(())
    }

    /// 製品形状
    pub fn shapes(&self) -> &ProductShapeStore {
        &self.model.shapes
    }

    /// STL ファイル `path` の読み込みを、別のスレッドで始める（文書は変えない。読めた形状は、
    /// [`Self::add_stl_shape`] で加える）
    pub fn start_stl_reading(&self, path: &Path) -> StlReading {
        StlReading::start(path.to_path_buf())
    }

    /// 読んだ STL の形状 `shape` を、面単体のエンティティとして今の空間モデルに加え、その面を編集の対象の加工手順の
    /// 加工の対象に加える
    pub fn add_stl_shape(&mut self, shape: StlShape) {
        let before = self.face_references_before_import();
        self.model
            .shapes
            .add_face(ProductFaceGeometry::Mesh(shape.mesh));
        self.target_imported_faces(&before);
    }

    /// STL ファイルを製品形状として取り込む（読み終えるまで、このスレッドで待つ）
    #[cfg(test)]
    pub(crate) fn import_stl(&mut self, path: &Path) -> Result<(), ProductShapeError> {
        use crate::stl_reading::StlReadingOutcome;

        let mut reading = self.start_stl_reading(path);
        loop {
            match reading.take_outcome() {
                Some(StlReadingOutcome::Read(shape)) => {
                    self.add_stl_shape(shape);
                    return Ok(());
                }
                Some(StlReadingOutcome::Failed(error)) => return Err(error),
                Some(StlReadingOutcome::Cancelled) => panic!("the reading is not cancelled"),
                None => std::thread::sleep(std::time::Duration::from_millis(1)),
            }
        }
    }

    /// STEP ファイル `path` の読み込みを、別のスレッドで始める（この文書のモデルの許容誤差で読み、表示の設定で、
    /// 表示用の三角形まで作る。文書は変えない。読めた形状は、[`Self::add_step_shapes`] で加える）
    ///
    /// 形状を持たないモデルでは、STEP の許容誤差がモデルの許容誤差より大きいとき、`matching` に従って、STEP の
    /// 許容誤差に合わせて読む・合わせるかを聞く。
    pub fn start_step_reading(&self, path: &Path, matching: StepToleranceMatching) -> StepReading {
        let tolerance = self.model_tolerance();
        let choice = if self.model.shapes.is_empty() {
            ModelToleranceChoice::Undecided(tolerance, matching)
        } else {
            ModelToleranceChoice::Keep(tolerance)
        };
        StepReading::start(path.to_path_buf(), choice, self.display)
    }

    /// 製品形状の表示の設定を `display` にする（面の表示の許容誤差は、表示用の三角形を作る前に設定する。作った後に
    /// 変えると、表示するときに、今のスレッドで三角形を作り直す）
    pub fn set_display_settings(&mut self, display: ProductShapeDisplaySettings) {
        self.display = display;
    }

    /// 製品形状の表示の設定
    pub fn display_settings(&self) -> ProductShapeDisplaySettings {
        self.display
    }

    /// 表示中のシェルの表示用の三角形（表示の設定の許容弦誤差）の作成を、別のスレッドで始める（作った三角形は、
    /// シェルの置き場に残り、[`Self::visible_meshes`] がそれを使う。文書は変えない）
    pub fn start_display_mesh_preparation(&self) -> DisplayMeshPreparation {
        DisplayMeshPreparation::start(self.model.shapes.display_mesh_work(
            self.display.shading.then_some(self.display.chord_tolerance),
            self.display.edge_chord_tolerance,
        ))
    }

    /// 表示中のシェルの表示用の三角形（面の表示の許容誤差）と線の作成を、表示の設定でシェーディングを出すかによらず、
    /// 別のスレッドで始める（シェーディングを出す前に作る。文書は変えない）
    pub fn start_shading_mesh_preparation(&self) -> DisplayMeshPreparation {
        DisplayMeshPreparation::start(self.model.shapes.display_mesh_work(
            Some(self.display.chord_tolerance),
            self.display.edge_chord_tolerance,
        ))
    }

    /// すべてのシェルの、面の表示の許容誤差の表示用の三角形を、置き場から捨てる（稜線の線と面上線と、CAM の入力の
    /// 三角形は残す）
    pub fn release_display_meshes(&self) {
        self.model
            .shapes
            .release_meshes(self.display.chord_tolerance);
    }

    /// 読んだ STEP の形状 `shapes`（部品の定義と出現）を、今の空間モデルに加え、その面を編集の対象の加工手順の
    /// 加工の対象に加えて、読み込みの結果を返す（形状を持たないモデルでは、モデルの許容誤差を、形状を作ったときの
    /// 許容誤差にする）
    ///
    /// # Errors
    ///
    /// 加えた後の製品形状が、上限を超える場合。形状を持つモデルで、形状を作ったときの許容誤差がモデルの許容誤差と
    /// 違う場合（何も加えない）。
    pub fn add_step_shapes(
        &mut self,
        shapes: StepShapes,
    ) -> Result<StepImportReport, ProductShapeError> {
        let before = self.face_references_before_import();
        let report = self.model.add_step_shapes(shapes)?;
        self.target_imported_faces(&before);
        Ok(report)
    }

    /// STEP ファイルを製品形状として取り込む（読み終えるまで、このスレッドで待つ）
    #[cfg(test)]
    pub(crate) fn import_step(
        &mut self,
        path: &Path,
    ) -> Result<StepImportReport, ProductShapeError> {
        use crate::step_reading::StepReadingOutcome;

        let mut reading = self.start_step_reading(path, StepToleranceMatching::Match);
        loop {
            match reading.take_outcome() {
                Some(StepReadingOutcome::Read(shapes)) => return self.add_step_shapes(shapes),
                Some(StepReadingOutcome::Failed(error)) => return Err(error),
                Some(StepReadingOutcome::Cancelled | StepReadingOutcome::Asking(_)) => {
                    panic!("the reading is neither cancelled nor asking")
                }
                None => std::thread::sleep(std::time::Duration::from_millis(1)),
            }
        }
    }

    /// 今の製品形状のすべての面の参照（取り込んだ後に、加わった面を見分けるために取っておく）
    fn face_references_before_import(&self) -> HashSet<FaceReference> {
        self.model.shapes.face_references().into_iter().collect()
    }

    /// 取り込む前の面 `before` になかった面を、編集の対象の加工手順の加工の対象に加え、保存していない変更にする
    /// （加工の対象が変われば、工程の改訂の番号が増える）
    fn target_imported_faces(&mut self, before: &HashSet<FaceReference>) {
        self.mark_modified();
        let mut targets = self
            .model
            .sequences
            .target_faces(self.sequence)
            .expect("the document holds its machining sequence")
            .to_vec();
        targets.extend(
            self.model
                .shapes
                .face_references()
                .into_iter()
                .filter(|face| !before.contains(face)),
        );
        self.edit_sequences(|sequences, sequence, _| {
            sequences
                .set_target_faces(sequence, targets)
                .expect("the document holds its machining sequence");
        });
    }

    /// 表示中のエンティティ（面単体の後にシェル）の描画用の三角形と稜線の線と面上線（同じ部品の配置は、部品の三角形と
    /// 線を共有する。表示用の三角形を作れないエンティティは除き、警告を出す。シェルの三角形は、表示の設定で作るときだけ）
    pub fn visible_meshes(&self) -> ProductShapeMeshes {
        let shapes = &self.model.shapes;
        shapes.build_lines(self.display.edge_chord_tolerance);
        let mut builder = ProductShapeMeshesBuilder::default();
        for entity in shapes
            .entities()
            .iter()
            .filter(|entity| entity.entity_visible())
        {
            if let Some(mesh) = self.display_mesh(entity, entity.id()) {
                builder.add_unplaced(mesh);
            }
        }
        for (shell, placement) in shapes.visible_placed_shells() {
            if let Err(error) = builder.add_shell(shell, placement, self.display) {
                tracing::warn!(entity_id = %shell.id(), "product shape is not displayed: {error}");
            }
        }
        builder.finish()
    }

    /// 製品構造の木の行（ルートの形状、続けて出現の道筋ごと。設計: PRODUCT_STRUCTURE_DESIGN.md 7.2）
    pub fn product_tree(&self) -> Vec<ProductTreeRow> {
        self.model.shapes.tree_rows()
    }

    /// 製品構造の木の行 `item` を、表示・非表示にする（出現の行は、その下の出現もすべて隠す）。変わったら、保存して
    /// いない変更にして `true` を返す（木にない行は、変えずに `false`）
    pub fn set_tree_item_visible(&mut self, item: &ProductTreeItem, visible: bool) -> bool {
        let changed = self
            .model
            .shapes
            .set_tree_item_visible(item, visible)
            .inspect_err(|error| tracing::warn!("product tree row is not changed: {error}"))
            .unwrap_or(false);
        if changed {
            self.mark_modified();
        }
        changed
    }

    /// エンティティ `entity_id` の描画用のメッシュ（作れなければ警告を出して `None`）
    fn display_mesh<E>(
        &self,
        entity: &E,
        entity_id: impl std::fmt::Display,
    ) -> Option<ProductShapeMesh>
    where
        E: FaceSetEntity3DProperties<f64, DisplayMeshError = ProductShapeError>,
    {
        face_set_entity_to_mesh(entity, self.display.chord_tolerance)
            .inspect_err(|error| {
                tracing::warn!(%entity_id, "product shape is not displayed: {error}");
            })
            .ok()
    }

    /// 編集の対象の加工手順の加工工程（加工の順）
    pub fn operations(&self) -> Vec<OperationListItem> {
        self.model
            .sequences
            .operation_ids(self.sequence)
            .expect("the document holds its machining sequence")
            .into_iter()
            .map(|id| {
                let content = self
                    .model
                    .sequences
                    .operation_content(self.sequence, id)
                    .expect("the listed operation is in the sequence");
                OperationListItem {
                    id,
                    name: content.attributes.name.clone(),
                    stage: content.attributes.stage,
                    spec: content.conditions.spec,
                    tool: content.conditions.tool.clone(),
                    toolset: content.attributes.toolset.clone(),
                    conditions_set: self.conditions_set_of(id),
                }
            })
            .collect()
    }

    /// 編集の対象の加工手順の名前
    pub fn sequence_name(&self) -> &str {
        self.model
            .sequences
            .sequence_name(self.sequence)
            .expect("the document holds its machining sequence")
    }

    /// 編集の対象の加工工程（選んだ工程）
    pub fn selected_operation(&self) -> MachiningOperationId {
        self.operation
    }

    /// 加工工程 `id` を編集の対象にする（手順にない工程は選ばずに `false`。選んでも、保存していない変更にしない）
    pub fn select_operation(&mut self, id: MachiningOperationId) -> bool {
        let held = self
            .model
            .sequences
            .operation_position(self.sequence, id)
            .is_ok();
        if held {
            self.operation = id;
        }
        held
    }

    /// 編集の対象の加工工程のすぐ後に、名前が `name` の新しい加工工程（既定の走査線の条件）を加え、編集の対象に
    /// する。工具は、編集の対象の加工工程の工具（選んだツールセットと値の写し）を引き継ぐ
    pub fn add_operation(&mut self, name: String) {
        let mut content = initial_operation_content(name);
        let selected = self.operation_content();
        content.conditions.tool = selected.conditions.tool.clone();
        content.attributes.toolset = selected.attributes.toolset.clone();
        self.insert_after_selected(content);
    }

    /// 編集の対象の加工工程と同じ中身で、名前が `name` の新しい加工工程をすぐ後に加え、編集の対象にする（新しい工程の
    /// 改訂の番号は 1 から。計算の条件を設定したかは受け継ぎ、計算の結果・取り込んだ CL は受け継がない）
    pub fn duplicate_operation(&mut self, name: String) {
        let mut content = self.operation_content().clone();
        content.attributes.name = name;
        let conditions_set = self.conditions_set_of(self.operation);
        self.insert_after_selected(content);
        if conditions_set {
            self.mark_conditions_set();
        }
    }

    /// 加工工程 `operation` の計算の条件を設定したか（手順にない工程は、設定していないとする）
    pub fn conditions_set_of(&self, operation: MachiningOperationId) -> bool {
        self.model
            .sequences
            .operation_conditions_set(self.sequence, operation)
            .unwrap_or(false)
    }

    /// 編集の対象の加工工程の計算の条件を、設定したことにする（設定していなかったら、保存していない変更にして `true`
    /// を返す。改訂は進めない）
    pub fn mark_conditions_set(&mut self) -> bool {
        let changed = self
            .model
            .sequences
            .mark_operation_conditions_set(self.sequence, self.operation)
            .expect("the document holds its machining operation");
        if changed {
            self.mark_modified();
        }
        changed
    }

    /// 加工工程 `operation` の今の改訂の鍵（手順にない工程は `None`）
    pub(crate) fn revision_key_of(
        &self,
        operation: MachiningOperationId,
    ) -> Option<application::machining_sequence::MachiningRevisionKey> {
        self.model
            .sequences
            .operation_revision_key(self.sequence, operation)
            .ok()
    }

    fn insert_after_selected(&mut self, content: MachiningOperationContent) {
        let index = self.selected_position() + 1;
        self.operation = self
            .model
            .sequences
            .insert_operation(self.sequence, index, content)
            .expect("the document holds its machining sequence");
        self.mark_modified();
    }

    /// 編集の対象の加工工程の名前を `name` にする（前後の空白を除く。空なら替えない）。替えたら保存していない変更にする
    /// （名前は計算に使わないため、工程の改訂は進めない）
    pub fn rename_selected_operation(&mut self, name: &str) {
        let name = name.trim();
        if name.is_empty() || name == self.operation_content().attributes.name {
            return;
        }
        let mut content = self.operation_content().clone();
        content.attributes.name = name.to_string();
        self.model
            .sequences
            .set_operation_content(self.sequence, self.operation, content)
            .expect("the document holds its machining operation");
        self.mark_modified();
    }

    /// 編集の対象の加工工程を消し、その工程の取り込んだ CL も消す。次の工程（最後の工程を消したときは前の工程）を
    /// 編集の対象にする。工程が 1 つだけなら消さずに `false`
    pub fn remove_selected_operation(&mut self) -> bool {
        let ids = self
            .model
            .sequences
            .operation_ids(self.sequence)
            .expect("the document holds its machining sequence");
        if ids.len() <= 1 {
            return false;
        }
        let index = self.selected_position();
        let next = ids
            .get(index + 1)
            .or_else(|| index.checked_sub(1).and_then(|before| ids.get(before)))
            .copied()
            .expect("another operation is held");
        self.model
            .remove_operation(self.sequence, self.operation)
            .expect("the document holds its machining operation");
        self.operation = next;
        self.mark_modified();
        true
    }

    /// 編集の対象の加工工程を、加工の順で `offset` だけ動かす（負は前へ。端を越える分は端で止める）。動いたら `true`
    pub fn move_selected_operation(&mut self, offset: isize) -> bool {
        let count = self
            .model
            .sequences
            .operation_ids(self.sequence)
            .expect("the document holds its machining sequence")
            .len();
        let from = self.selected_position();
        let to = from.saturating_add_signed(offset).min(count - 1);
        if to == from {
            return false;
        }
        self.model
            .sequences
            .move_operation(self.sequence, self.operation, to)
            .expect("the document holds its machining operation");
        self.mark_modified();
        true
    }

    /// 編集の対象の加工工程の、加工の順の位置
    fn selected_position(&self) -> usize {
        self.model
            .sequences
            .operation_position(self.sequence, self.operation)
            .expect("the document holds its machining operation")
    }

    /// 編集の対象の加工工程の中身（工具・走査線の条件）
    pub fn operation_content(&self) -> &MachiningOperationContent {
        self.model
            .sequences
            .operation_content(self.sequence, self.operation)
            .expect("the document holds its machining operation")
    }

    /// 編集の対象の加工工程の中身を `content` にする（今と違えば保存していない変更になり、計算の条件が違えば工程の
    /// 改訂の番号も増える）
    pub fn set_operation_content(&mut self, content: MachiningOperationContent) {
        // 属性（名前・加工の段階）だけを替えたときは改訂しないため、中身を比べて保存していない変更にする
        if *self.operation_content() != content {
            self.mark_modified();
        }
        self.edit_sequences(|sequences, sequence, operation| {
            sequences
                .set_operation_content(sequence, operation, content)
                .expect("the document holds its machining operation");
        });
    }

    /// 編集の対象の加工手順の素材（素材の余裕・精度）
    pub fn stock(&self) -> MachiningStock {
        *self
            .model
            .sequences
            .stock(self.sequence)
            .expect("the document holds its machining sequence")
    }

    /// 編集の対象の加工手順の素材を `stock` にする（今と違えば、工程の改訂の番号が増え、保存していない変更になる）
    pub fn set_stock(&mut self, stock: MachiningStock) {
        self.edit_sequences(|sequences, sequence, _| {
            sequences
                .set_stock(sequence, stock)
                .expect("the document holds its machining sequence");
        });
    }

    /// 編集の対象の加工工程のツールパス生成のトレランス（mm）
    pub fn toolpath_tolerance(&self) -> f64 {
        self.model
            .sequences
            .operation_tolerance(self.sequence, self.operation)
            .expect("the document holds its machining operation")
    }

    /// 編集の対象の加工手順の加工の対象の面の数（面の表示・非表示によらない）
    pub fn target_face_count(&self) -> usize {
        self.model
            .sequences
            .target_faces(self.sequence)
            .expect("the document holds its machining sequence")
            .len()
    }

    /// 加工工程 `operation` に取り込んだ CL が、今の条件の結果か（手順にない工程は、取り込んでいないとする）
    pub fn imported_toolpath_state_of(
        &self,
        operation: MachiningOperationId,
    ) -> ImportedToolpathState {
        self.model
            .toolpaths
            .state(&self.model.sequences, self.sequence, operation)
            .unwrap_or(ImportedToolpathState::None)
    }

    /// 編集の対象の加工工程に取り込んだ、今の条件の CL の線（今の表示の設定 `settings` で作る。取り込んでいなければ
    /// `None`）
    pub fn selected_toolpath_wireframe(
        &self,
        settings: &ToolPathVisualizationSettings,
    ) -> Option<Vec<WireframeVertex>> {
        if self.imported_toolpath_state() != ImportedToolpathState::Current {
            return None;
        }
        let toolpath = self.model.toolpaths.toolpath(self.operation)?;
        Some(create_toolpath_wireframe_vertices(&toolpath, settings))
    }

    /// 編集の対象の加工工程に取り込んだ CL が、今の条件の結果か
    pub fn imported_toolpath_state(&self) -> ImportedToolpathState {
        self.imported_toolpath_state_of(self.operation)
    }

    /// 編集の対象の加工工程の今の改訂で計算した結果 `result` の CL を取り込む（前の CL は上書きする。変われば、保存して
    /// いない変更になる）
    pub(crate) fn import_toolpath(&mut self, result: &CamSimulationWorkflowResult) {
        let changed = self
            .model
            .toolpaths
            .import(&self.model.sequences, self.sequence, self.operation, result)
            .expect("the document holds its machining operation");
        if changed {
            self.mark_modified();
        }
    }

    /// 編集の対象の加工工程の今の改訂で計算したツールパス生成の結果 `result` の CL を取り込む（前の CL は上書きする。
    /// 変われば、保存していない変更になる）
    pub(crate) fn import_toolpath_result(&mut self, result: &CamToolpathResult) {
        let changed = self
            .model
            .toolpaths
            .import_toolpath(&self.model.sequences, self.sequence, self.operation, result)
            .expect("the document holds its machining operation");
        if changed {
            self.mark_modified();
        }
    }

    /// 編集の対象の加工工程に取り込んだ CL を除く（除いたら、保存していない変更になる）
    pub(crate) fn remove_toolpath(&mut self) {
        if self.model.toolpaths.remove(self.operation) {
            self.mark_modified();
        }
    }

    /// 取り込んだ CL
    pub(crate) fn toolpaths(&self) -> &application::imported_toolpath::ImportedToolpathStore {
        &self.model.toolpaths
    }

    /// 製品形状・加工手順と、編集の対象の加工手順・加工工程
    pub(crate) fn machining(
        &self,
    ) -> (
        &ProductShapeStore,
        &MachiningSequenceStore,
        MachiningSequenceId,
        MachiningOperationId,
    ) {
        (
            &self.model.shapes,
            &self.model.sequences,
            self.sequence,
            self.operation,
        )
    }

    /// 加工手順を `edit` で編集し、編集の対象の加工工程の改訂が変われば、保存していない変更にして、改訂が進んだ工程の
    /// 前の条件の CL を除く（前の条件の CL は使わない。計算の条件・素材・加工の対象のどれを変えても、編集の対象の
    /// 工程の改訂は進む）
    fn edit_sequences(
        &mut self,
        edit: impl FnOnce(&mut MachiningSequenceStore, MachiningSequenceId, MachiningOperationId),
    ) {
        let before = self.revision_key();
        edit(&mut self.model.sequences, self.sequence, self.operation);
        if self.revision_key() != before {
            self.mark_modified();
            self.model
                .toolpaths
                .remove_outdated(&self.model.sequences, self.sequence)
                .expect("the document holds its machining sequence");
        }
    }

    /// 編集の対象の加工手順のすべての加工工程の工具を、参照しているツールセットの今の値と名前にそろえ、工具の値の
    /// 変わった工程の数を返す（ツールセットのない工程・ライブラリにない工程はそのまま。中身が変われば、保存していない
    /// 変更にし、今の条件の結果でなくなった CL を除く）
    pub fn align_sequence_tools(&mut self, tools: &ToolLibrarySession) -> usize {
        let before = self.model.sequences.records();
        let changed =
            align_sequence_tools(&mut self.model.sequences, self.sequence, tools.catalog())
                .expect("the document holds its machining sequence");
        if self.model.sequences.records() != before {
            self.mark_modified();
            self.model
                .toolpaths
                .remove_outdated(&self.model.sequences, self.sequence)
                .expect("the document holds its machining sequence");
        }
        changed
    }

    /// 面単体のエンティティのうち `index` 番目を隠す
    #[cfg(test)]
    pub(crate) fn hide_face_entity(&mut self, index: usize) {
        let entity = self.model.shapes.entities()[index].id();
        self.model
            .shapes
            .set_visible(entity, false)
            .expect("the entity is held");
    }

    fn revision_key(&self) -> application::machining_sequence::MachiningRevisionKey {
        self.model
            .sequences
            .operation_revision_key(self.sequence, self.operation)
            .expect("the document holds its machining operation")
    }
}

#[cfg(test)]
pub(crate) mod tests;
