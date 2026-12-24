use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use geo_contracts::FaceSetEntity3DProperties;
use geo_entity::Metadata;

use super::*;
use crate::background_task::{BackgroundTask, TaskOutcome};
use crate::product_shape::step_import::ImportedShell;
use crate::product_shape::step_import::tests::{ASSEMBLY, PART, step};
use crate::product_shape::{
    FaceReference, ProductShapeStore, ShellSource, StepImportStage, test_fixtures,
};

/// 表示用の三角形の許容弦誤差（mm）
const CHORD_TOLERANCE: f64 = 0.05;

/// STEP のバイト列 `bytes` を書いた、試験ごとの一時のファイル（並べて走る試験どうしで分ける）
fn temporary_step(bytes: &[u8]) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let path = std::env::temp_dir().join(format!(
        "redring_step_shapes_{}_{}.step",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::write(&path, bytes).unwrap();
    path
}

/// STEP ファイル `path` を、モデルの許容誤差 `model_tolerance` で終わりまで読む
fn read_step_file(
    path: &Path,
    model_tolerance: ModelTolerance,
    context: &TaskContext<StepImportProgress>,
) -> Result<StepShapes, TaskFailure<ProductShapeError>> {
    let contents = read_step_contents(path, context)?;
    build_step_shapes(contents, model_tolerance, context)
}

/// STEP のバイト列 `bytes` を、今のスレッドで終わりまで読んだ形状と、最後に知らせた進み具合
fn read(bytes: &[u8]) -> (StepShapes, Option<StepImportProgress>) {
    let path = temporary_step(bytes);
    let mut task = BackgroundTask::run_on_current_thread(|context| {
        read_step_file(&path, ModelTolerance::DEFAULT, context)
    });
    std::fs::remove_file(&path).unwrap();
    let progress = task.progress();
    match task.take_outcome() {
        Some(TaskOutcome::Succeeded(shapes)) => (shapes, progress),
        _ => panic!("the file is read"),
    }
}

/// 処理 `task` が終わるのを待って、結果を受け取る
fn wait_for<T, E, P>(task: &mut BackgroundTask<T, E, P>) -> TaskOutcome<T, E> {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(outcome) = task.take_outcome() {
            return outcome;
        }
        assert!(Instant::now() < deadline, "the task does not finish");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// B-rep `brep` の、読んだシェル
fn imported(brep: &Arc<Brep<f64>>) -> ImportedShell {
    ImportedShell {
        brep: Arc::clone(brep),
        source: ShellSource {
            file_name: "shapes.step".to_string(),
            occurrences: Vec::new(),
            faces: vec![0; brep.face_count()],
        },
        metadata: Metadata::default(),
    }
}

#[test]
fn read_shapes_are_added_as_one_definition_shell_placed_by_each_occurrence() {
    let (shapes, progress) = read(&step(&(PART.to_string() + ASSEMBLY)));
    // 読む処理は、B-rep を作る段まで知らせる
    assert_eq!(
        progress.map(|progress| progress.stage),
        Some(StepImportStage::Topology)
    );

    let mut store = ProductShapeStore::new();
    let report = store.add_step_shapes(shapes).unwrap();

    assert_eq!(report.shells, 2);
    assert_eq!(report.skipped_occurrences, 1);
    // 部品の定義のシェルは 1 つで、面の ID はその面の数だけ
    let [shell] = store.shells() else {
        panic!("one definition shell is added");
    };
    let face_ids = shell.face_ids();
    assert_eq!(face_ids.len(), 2);
    let structure = store.structure_record();
    assert_eq!(structure.definitions.len(), 2);
    let part = &structure.definitions[1];
    assert_eq!(part.shells, vec![shell.id()]);
    assert_eq!(part.name, "cone part");
    assert_eq!(part.source.as_ref().map(|source| source.product), Some(44));
    // 根の出現（アセンブリ）と、部品の 2 つの出現
    let [root, first, second] = structure.occurrences.as_slice() else {
        panic!("three occurrences are added");
    };
    assert_eq!(root.parent, None);
    assert_eq!(first.parent, Some(root.definition));
    assert_eq!((first.definition, second.definition), (part.id, part.id));
    // 同じ定義のシェルを、出現ごとの道筋で置く
    let placed = store.visible_placed_shells();
    assert_eq!(placed.len(), 2);
    assert!(placed.iter().all(|(placed, _)| placed.id() == shell.id()));
    let references = store.face_references();
    assert_eq!(
        references,
        [first.id, second.id]
            .into_iter()
            .flat_map(|occurrence| {
                face_ids
                    .iter()
                    .map(move |&face| FaceReference::new(vec![root.id, occurrence], face))
            })
            .collect::<Vec<_>>()
    );
}

/// モデルの既定の許容誤差より大きい、ファイルの許容誤差（mm）
const COARSE_FILE_TOLERANCE: f64 = 0.005;

#[test]
fn the_file_tolerance_is_known_before_the_shapes_are_built_with_the_chosen_tolerance() {
    let path = temporary_step(&step(&PART.replace(
        "LENGTH_MEASURE(1.E-07)",
        &format!("LENGTH_MEASURE({COARSE_FILE_TOLERANCE})"),
    )));
    let mut task = BackgroundTask::run_on_current_thread(|context| {
        let contents = read_step_contents(&path, context)?;
        let file = contents.file_tolerance();
        let shapes = build_step_shapes(
            contents,
            ModelTolerance::new(COARSE_FILE_TOLERANCE).unwrap(),
            context,
        )?;
        Ok::<_, TaskFailure<ProductShapeError>>((file, shapes))
    });
    std::fs::remove_file(&path).unwrap();

    let Some(TaskOutcome::Succeeded((file, shapes))) = task.take_outcome() else {
        panic!("the file is read");
    };
    assert_eq!(file, Some(COARSE_FILE_TOLERANCE));
    assert_eq!(
        shapes.model_tolerance(),
        ModelTolerance::new(COARSE_FILE_TOLERANCE).unwrap()
    );
    // ファイルの許容誤差に合わせたモデルの許容誤差では、粗いという結果にならない
    assert_eq!(shapes.report.coarse_tolerance, None);
}

#[test]
fn a_file_without_a_tolerance_has_no_file_tolerance() {
    let path = temporary_step(&step(
        &PART.replace(" GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((%4))", ""),
    ));
    let mut task = BackgroundTask::run_on_current_thread(|context| {
        read_step_contents(&path, context).map(|contents| contents.file_tolerance())
    });
    std::fs::remove_file(&path).unwrap();

    assert_eq!(task.take_outcome(), Some(TaskOutcome::Succeeded(None)));
}

#[test]
fn a_missing_file_fails_without_shapes() {
    let path = std::env::temp_dir().join("redring_step_shapes_missing.step");
    let mut task = BackgroundTask::run_on_current_thread(|context| {
        read_step_contents(&path, context).map(|_| ())
    });

    let Some(TaskOutcome::Failed(ProductShapeError::StepFile { kind, .. })) = task.take_outcome()
    else {
        panic!("the reading fails with the error of the file");
    };
    assert_eq!(kind, std::io::ErrorKind::NotFound);
}

#[test]
fn reading_stops_when_cancellation_is_requested() {
    let path = temporary_step(&step(PART));
    let (start, started) = std::sync::mpsc::channel::<()>();
    let reading_path = path.clone();
    let mut task = BackgroundTask::spawn("step-shapes-test", move |context| {
        // 取り消しを頼まれてから読み始める
        started.recv().unwrap();
        read_step_file(&reading_path, ModelTolerance::DEFAULT, context).map(|_| ())
    })
    .unwrap();
    task.request_cancel();
    start.send(()).unwrap();

    assert_eq!(wait_for(&mut task), TaskOutcome::Cancelled);
    std::fs::remove_file(&path).unwrap();
    // 初めの段の初めを知らせたところで止まる
    assert_eq!(
        task.progress(),
        Some(StepImportProgress::in_stage(StepImportStage::Syntax, 0, 1))
    );
}

#[test]
fn display_meshes_are_built_once_for_each_brep_before_the_shapes_are_added() {
    let (shapes, _) = read(&step(&(PART.to_string() + ASSEMBLY)));
    let work = shapes.display_mesh_work(Some(CHORD_TOLERANCE), CHORD_TOLERANCE);
    // 2 つの出現は、同じ B-rep を使う
    assert_eq!(work.brep_count(), 1);
    let before = work.progress();
    assert_eq!(before.stage, StepImportStage::DisplayMeshes);
    assert!(before.done < before.total);

    assert!(work.triangulate_next());
    assert!(!work.triangulate_next());

    let after = work.progress();
    assert_eq!(after.done, after.total);
    // 加えた後の表示は、作ってある三角形を使う
    let mut store = ProductShapeStore::new();
    store.add_step_shapes(shapes).unwrap();
    let [shell] = store.shells() else {
        panic!("one definition shell is added");
    };
    assert!(shell.shell().mesh_ready(CHORD_TOLERANCE));
    for face_id in shell.face_ids() {
        assert!(shell.face_display_mesh(face_id, CHORD_TOLERANCE).is_ok());
    }
    assert_eq!(shell.shell().meshes.lock().meshes.len(), 1);
}

#[test]
fn display_meshes_are_built_from_several_threads_without_repeating_a_brep() {
    let breps: Vec<Arc<Brep<f64>>> = [
        test_fixtures::tetrahedron_brep(),
        test_fixtures::cube_brep(),
        test_fixtures::cylinder_brep(),
        test_fixtures::sphere_brep(),
        test_fixtures::torus_brep(),
        test_fixtures::cone_brep(),
    ]
    .into_iter()
    .map(Arc::new)
    .collect();
    // 初めの B-rep は 2 回置く
    let shells = breps
        .iter()
        .chain(breps.first())
        .map(imported)
        .collect::<Vec<_>>();
    let root_shells = (0..shells.len()).collect();
    let shapes = StepShapes::new(
        ImportedShapes {
            file_name: "shapes.step".to_string(),
            shells,
            definitions: Vec::new(),
            roots: Vec::new(),
            root_shells,
        },
        StepImportReport::default(),
        ModelTolerance::DEFAULT,
    );
    let work = shapes.display_mesh_work(Some(CHORD_TOLERANCE), CHORD_TOLERANCE);
    assert_eq!(work.brep_count(), breps.len());
    // 面の多い B-rep から取る
    assert!(
        work.items
            .is_sorted_by_key(|item| std::cmp::Reverse(item.faces.len()))
    );

    let taken = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while work.triangulate_next() {
                    taken.fetch_add(1, Ordering::Relaxed);
                }
            });
        }
    });

    // どの B-rep も、1 回だけ取られ、三角形が置き場に残る
    assert_eq!(taken.load(Ordering::Relaxed), breps.len());
    let progress = work.progress();
    assert_eq!(progress.done, progress.total);
    let (_, meshes, _) = shapes.into_parts();
    for meshes in &meshes {
        let meshes = meshes.lock();
        assert_eq!(meshes.meshes.len(), 1);
        assert!(meshes.get(CHORD_TOLERANCE.to_bits()).is_some());
        assert!(meshes.building.is_empty());
    }
}

/// 部品（`PART`）を、モデルの許容誤差 `value`（mm）で読んだ形状
fn part_built_with(value: f64) -> StepShapes {
    let path = temporary_step(&step(PART));
    let mut task = BackgroundTask::run_on_current_thread(|context| {
        read_step_file(&path, ModelTolerance::new(value).unwrap(), context)
    });
    std::fs::remove_file(&path).unwrap();
    match task.take_outcome() {
        Some(TaskOutcome::Succeeded(shapes)) => shapes,
        _ => panic!("the file is read"),
    }
}

#[test]
fn a_model_without_shapes_takes_the_tolerance_the_shapes_were_built_with() {
    let mut model = crate::space_model_file::SpaceModel::new(
        ModelTolerance::DEFAULT,
        ProductShapeStore::new(),
        crate::machining_sequence::MachiningSequenceStore::new(),
    );

    model
        .add_step_shapes(part_built_with(COARSE_FILE_TOLERANCE))
        .unwrap();

    assert_eq!(
        model.tolerance(),
        ModelTolerance::new(COARSE_FILE_TOLERANCE).unwrap()
    );
}

#[test]
fn a_model_with_shapes_keeps_its_tolerance() {
    let mut model = crate::space_model_file::SpaceModel::new(
        ModelTolerance::DEFAULT,
        ProductShapeStore::new(),
        crate::machining_sequence::MachiningSequenceStore::new(),
    );
    model
        .add_step_shapes(part_built_with(ModelTolerance::DEFAULT.value()))
        .unwrap();
    let shells = model.shapes.shells().len();

    let error = model
        .add_step_shapes(part_built_with(COARSE_FILE_TOLERANCE))
        .unwrap_err();

    assert_eq!(error, ProductShapeError::ModelToleranceMismatch);
    assert_eq!(model.tolerance(), ModelTolerance::DEFAULT);
    assert_eq!(model.shapes.shells().len(), shells);
}
