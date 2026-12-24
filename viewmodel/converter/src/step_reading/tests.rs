use std::time::{Duration, Instant};

use application::product_shape::{
    StepImportReport, StepImportStage, build_step_shapes, read_step_contents,
};

use super::*;
use crate::space_model_document::SpaceModelDocument;
use crate::space_model_document::tests::{NAMES, step_fixture};

/// 読み込み `reading` が終わるのを待って、結果を受け取る
fn wait_for(reading: &mut StepReading) -> StepReadingOutcome {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(outcome) = reading.take_outcome() {
            return outcome;
        }
        assert!(Instant::now() < deadline, "the reading does not finish");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// 取り消しを頼んでから処理 `work` を別のスレッドで始め、終わるのを待った結果
fn run_cancelled<T: Send + 'static>(
    work: impl FnOnce(&TaskContext<StepImportProgress>) -> Result<T, TaskFailure<ProductShapeError>>
    + Send
    + 'static,
) -> TaskOutcome<T, ProductShapeError> {
    let (start, started) = std::sync::mpsc::channel::<()>();
    let mut task = BackgroundTask::spawn("step-reading-test", move |context| {
        started.recv().unwrap();
        work(context)
    })
    .unwrap();
    task.request_cancel();
    start.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(outcome) = task.take_outcome() {
            return outcome;
        }
        assert!(Instant::now() < deadline, "the task does not finish");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_step_file_is_read_on_another_thread_up_to_the_display_meshes() {
    let display = ProductShapeDisplaySettings::default();
    let mut reading = StepReading::start(
        step_fixture("block_with_void.step"),
        ModelToleranceChoice::Keep(ModelTolerance::DEFAULT),
        display,
    );
    assert!(!reading.is_cancel_requested());

    let StepReadingOutcome::Read(shapes) = wait_for(&mut reading) else {
        panic!("the file is read");
    };
    // 結果は 1 回だけ受け取る
    assert!(reading.take_outcome().is_none());
    // 最後の進み具合は、表示用の三角形の段の終わり（すべての B-rep の三角形を作り終えている）
    let progress = reading.progress().unwrap();
    assert_eq!(progress.stage, StepImportStage::DisplayMeshes);
    assert_eq!(progress.done, progress.total);
    assert_eq!(
        shapes
            .display_mesh_work(Some(display.chord_tolerance), display.edge_chord_tolerance)
            .brep_count(),
        1
    );
}

#[test]
fn a_file_that_cannot_be_read_fails() {
    let mut reading = StepReading::start(
        step_fixture("missing.step"),
        ModelToleranceChoice::Keep(ModelTolerance::DEFAULT),
        ProductShapeDisplaySettings::default(),
    );

    let StepReadingOutcome::Failed(error) = wait_for(&mut reading) else {
        panic!("the reading fails");
    };
    assert!(matches!(error, ProductShapeError::StepFile { .. }));
}

#[test]
fn cancellation_is_requested_without_waiting_for_the_reading_to_stop() {
    let mut reading = StepReading::start(
        step_fixture("block.step"),
        ModelToleranceChoice::Keep(ModelTolerance::DEFAULT),
        ProductShapeDisplaySettings::default(),
    );

    reading.request_cancel();

    assert!(reading.is_cancel_requested());
    // 小さなファイルは、取り消しを確かめる前に読み終えることがある（そのときは、読めた結果のまま）
    assert!(matches!(
        wait_for(&mut reading),
        StepReadingOutcome::Cancelled | StepReadingOutcome::Read(_)
    ));
}

#[test]
fn reading_a_step_file_stops_when_cancellation_is_requested() {
    let path = step_fixture("block.step");
    let display = ProductShapeDisplaySettings::default();

    let outcome = run_cancelled(move |context| {
        let choice = ModelToleranceChoice::Keep(ModelTolerance::DEFAULT);
        read_step_shapes(&path, choice, display, context).map(|_| ())
    });

    assert_eq!(outcome, TaskOutcome::Cancelled);
}

#[test]
fn building_the_display_meshes_stops_when_cancellation_is_requested() {
    let path = step_fixture("block.step");
    let mut file_reading = BackgroundTask::run_on_current_thread(|context| {
        let contents = read_step_contents(&path, context)?;
        build_step_shapes(contents, ModelTolerance::DEFAULT, context)
    });
    let Some(TaskOutcome::Succeeded(shapes)) = file_reading.take_outcome() else {
        panic!("the file is read");
    };
    let display = ProductShapeDisplaySettings::default();
    let work = Arc::new(
        shapes.display_mesh_work(Some(display.chord_tolerance), display.edge_chord_tolerance),
    );

    let outcome = run_cancelled(move |context| {
        triangulate_display_meshes(&work, context, DisplayMeshWork::progress)
    });

    assert_eq!(outcome, TaskOutcome::Cancelled);
}

/// [`coarse_block`] のファイルの許容誤差（mm。モデルの既定の許容誤差より大きい）
pub(crate) const COARSE_FILE_TOLERANCE: f64 = 0.005;

/// 許容誤差を [`COARSE_FILE_TOLERANCE`] と宣言した直方体（`block.step`）を書いた、試験ごとの一時のファイル
pub(crate) fn coarse_block(name: &str) -> PathBuf {
    let text = std::fs::read_to_string(step_fixture("block.step")).unwrap();
    let path = std::env::temp_dir().join(format!(
        "redring_coarse_block_{name}_{}.step",
        std::process::id()
    ));
    std::fs::write(
        &path,
        text.replace("LENGTH_MEASURE(1.E-06)", "LENGTH_MEASURE(5.E-03)"),
    )
    .unwrap();
    path
}

/// 読んだ形状 `shapes` を、形状を持たない新しい文書に加えた、読み込みの結果とモデルの許容誤差
fn added_to_a_new_document(shapes: StepShapes) -> (StepImportReport, f64) {
    let mut document = SpaceModelDocument::new(NAMES);
    let report = document.add_step_shapes(shapes).unwrap();
    (report, document.model_tolerance().value())
}

/// 形状を持たないモデル（既定の許容誤差）で、決め方 `matching` の読み込みを始める
fn start_undecided(path: &Path, matching: StepToleranceMatching) -> StepReading {
    StepReading::start(
        path.to_path_buf(),
        ModelToleranceChoice::Undecided(ModelTolerance::DEFAULT, matching),
        ProductShapeDisplaySettings::default(),
    )
}

#[test]
fn a_coarser_file_is_read_without_asking_when_the_tolerance_is_matched() {
    let path = coarse_block("match");
    let mut reading = start_undecided(&path, StepToleranceMatching::Match);

    let outcome = wait_for(&mut reading);
    std::fs::remove_file(&path).unwrap();

    let StepReadingOutcome::Read(shapes) = outcome else {
        panic!("the file is read without asking");
    };
    // ファイルの許容誤差で作ったので、粗いという結果にならず、モデルの許容誤差はファイルの許容誤差になる
    let (report, tolerance) = added_to_a_new_document(shapes);
    assert_eq!(report.coarse_tolerance, None);
    assert_eq!(tolerance, COARSE_FILE_TOLERANCE);
}

#[test]
fn the_reading_stops_to_ask_and_goes_on_with_the_answer() {
    let path = coarse_block("ask");
    let mut reading = start_undecided(&path, StepToleranceMatching::Ask);

    let StepReadingOutcome::Asking(question) = wait_for(&mut reading) else {
        panic!("the reading asks");
    };
    assert_eq!(
        question,
        StepToleranceQuestion {
            file: COARSE_FILE_TOLERANCE,
            model: ModelTolerance::DEFAULT.value(),
        }
    );
    // 問いは 1 回だけ受け取る
    assert!(reading.take_outcome().is_none());

    reading.answer(false);
    let outcome = wait_for(&mut reading);
    std::fs::remove_file(&path).unwrap();

    let StepReadingOutcome::Read(shapes) = outcome else {
        panic!("the file is read after the answer");
    };
    // 合わせなかったので、モデルの許容誤差のまま読み、粗いという結果になる
    let (report, tolerance) = added_to_a_new_document(shapes);
    let coarse = report.coarse_tolerance.unwrap();
    assert_eq!(
        (coarse.file, coarse.model),
        (COARSE_FILE_TOLERANCE, ModelTolerance::DEFAULT.value())
    );
    assert_eq!(tolerance, ModelTolerance::DEFAULT.value());
}

#[test]
fn cancelling_while_asking_ends_the_reading() {
    let path = coarse_block("cancel");
    let mut reading = start_undecided(&path, StepToleranceMatching::Ask);
    assert!(matches!(
        wait_for(&mut reading),
        StepReadingOutcome::Asking(_)
    ));

    reading.request_cancel();
    std::fs::remove_file(&path).unwrap();

    assert!(matches!(
        reading.take_outcome(),
        Some(StepReadingOutcome::Cancelled)
    ));
    assert!(reading.take_outcome().is_none());
}

#[test]
fn a_reading_cancelled_before_its_question_is_taken_does_not_ask() {
    let path = coarse_block("cancel_before_asking");
    let read_path = path.clone();
    let display = ProductShapeDisplaySettings::default();
    // 問いを返して終わった処理の結果を、受け取る前に取り消しを頼む
    let mut reading = StepReading {
        task: BackgroundTask::run_on_current_thread(move |context| {
            read_step_shapes(
                &read_path,
                ModelToleranceChoice::Undecided(
                    ModelTolerance::DEFAULT,
                    StepToleranceMatching::Ask,
                ),
                display,
                context,
            )
        }),
        display,
        paused: None,
    };
    reading.request_cancel();
    std::fs::remove_file(&path).unwrap();

    assert!(matches!(
        reading.take_outcome(),
        Some(StepReadingOutcome::Cancelled)
    ));
    assert!(reading.take_outcome().is_none());
}

#[test]
fn a_model_with_shapes_is_not_asked() {
    let path = coarse_block("keep");
    let mut reading = StepReading::start(
        path.clone(),
        ModelToleranceChoice::Keep(ModelTolerance::DEFAULT),
        ProductShapeDisplaySettings::default(),
    );

    let outcome = wait_for(&mut reading);
    std::fs::remove_file(&path).unwrap();

    let StepReadingOutcome::Read(shapes) = outcome else {
        panic!("the file is read without asking");
    };
    let (report, tolerance) = added_to_a_new_document(shapes);
    assert!(report.coarse_tolerance.is_some());
    assert_eq!(tolerance, ModelTolerance::DEFAULT.value());
}
