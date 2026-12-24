use std::path::PathBuf;
use std::time::Instant;

use super::*;
use crate::product_shape_converter::ProductShapeDisplaySettings;
use crate::space_model_document::SpaceModelDocument;
use crate::space_model_document::tests::{NAMES, step_fixture};

/// 試験ごとの一時のモデルファイルの名前（並べて走る試験どうしで分ける）
fn temporary_model_file(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "redring_display_mesh_preparation_{}_{name}.rrm",
        std::process::id()
    ))
}

/// STEP の形状を読み込んで保存したモデルファイルを開いた文書（表示用の三角形は、まだ作っていない）
fn opened_document_with_a_shell(name: &str) -> SpaceModelDocument {
    let mut document = SpaceModelDocument::new(NAMES);
    document
        .import_step(&step_fixture("block_with_void.step"))
        .unwrap();
    let path = temporary_model_file(name);
    document.save_as(&path, "0.1.0").unwrap();
    let opened = SpaceModelDocument::open(&path, NAMES).unwrap();
    std::fs::remove_file(&path).unwrap();
    opened
}

/// 作成 `preparation` が終わるのを待って、結果を受け取る
fn wait_for(preparation: &mut DisplayMeshPreparation) -> DisplayMeshPreparationOutcome {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(outcome) = preparation.take_outcome() {
            return outcome;
        }
        assert!(Instant::now() < deadline, "the preparation does not finish");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn display_meshes_of_an_opened_model_are_built_on_another_thread() {
    let document = opened_document_with_a_shell("built");

    let mut preparation = document.start_display_mesh_preparation();

    assert_eq!(
        wait_for(&mut preparation),
        DisplayMeshPreparationOutcome::Prepared
    );
    // 結果は 1 回だけ受け取る
    assert!(preparation.take_outcome().is_none());
    assert_eq!(preparation.progress(), Some(1.0));
    let meshes = document.visible_meshes();
    let parts: Vec<_> = meshes.parts().collect();
    assert!(meshes.placements.iter().any(|placement| {
        parts[placement.part]
            .placed_positions(placement)
            .next()
            .is_some()
    }));
}

#[test]
fn building_display_meshes_stops_when_cancellation_is_requested() {
    let document = opened_document_with_a_shell("cancelled");
    let display = ProductShapeDisplaySettings::default();
    let work = Arc::new(
        document
            .shapes()
            .display_mesh_work(Some(display.chord_tolerance), display.edge_chord_tolerance),
    );
    assert_eq!(work.brep_count(), 1);
    // 取り消しを頼んでから始める（作り終える前に、取り消しを確かめる）
    let (start, started) = std::sync::mpsc::channel::<()>();
    let mut task = BackgroundTask::spawn("display-mesh-preparation-test", move |context| {
        started.recv().unwrap();
        triangulate_display_meshes::<f32, Infallible>(
            &work,
            context,
            DisplayMeshWork::finished_fraction,
        )
    })
    .unwrap();
    task.request_cancel();
    start.send(()).unwrap();

    let deadline = Instant::now() + Duration::from_secs(60);
    let outcome = loop {
        if let Some(outcome) = task.take_outcome() {
            break outcome;
        }
        assert!(Instant::now() < deadline, "the task does not finish");
        std::thread::sleep(Duration::from_millis(1));
    };

    assert_eq!(outcome, TaskOutcome::Cancelled);
}
