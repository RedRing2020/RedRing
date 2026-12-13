use std::time::{Duration, Instant};

use super::*;
use crate::space_model_document::SpaceModelDocument;
use crate::space_model_document::tests::{NAMES, pyramid, temporary_file};

/// 読み込み `reading` が終わるのを待って、結果を受け取る
fn wait_for(reading: &mut StlReading) -> StlReadingOutcome {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(outcome) = reading.take_outcome() {
            return outcome;
        }
        assert!(Instant::now() < deadline, "the reading does not finish");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn an_stl_file_is_read_on_another_thread_and_added_to_the_document_afterwards() {
    let path = temporary_file("stl");
    geo_io::stl::save_stl(&pyramid(), &path).unwrap();
    let mut document = SpaceModelDocument::new(NAMES);
    let mut reading = document.start_stl_reading(&path);
    assert!(!reading.is_cancel_requested());

    let outcome = wait_for(&mut reading);
    std::fs::remove_file(&path).unwrap();

    let StlReadingOutcome::Read(shape) = outcome else {
        panic!("the file is read");
    };
    // 結果は 1 回だけ受け取る
    assert!(reading.take_outcome().is_none());
    // 加えるまで、文書は変わらない
    assert!(document.shapes().entities().is_empty());
    assert!(!document.is_modified());

    document.add_stl_shape(shape);

    assert_eq!(document.shapes().entities().len(), 1);
    assert_eq!(document.target_face_count(), 1);
    assert!(document.is_modified());
}

#[test]
fn a_file_that_cannot_be_read_fails() {
    let document = SpaceModelDocument::new(NAMES);
    let mut reading = document.start_stl_reading(&temporary_file("stl"));

    let StlReadingOutcome::Failed(error) = wait_for(&mut reading) else {
        panic!("the reading fails");
    };
    assert!(
        matches!(error, ProductShapeError::StlFile { .. }),
        "{error}"
    );
}

#[test]
fn cancellation_is_requested_without_waiting_for_the_reading_to_stop() {
    let path = temporary_file("stl");
    geo_io::stl::save_stl(&pyramid(), &path).unwrap();
    let document = SpaceModelDocument::new(NAMES);
    let mut reading = document.start_stl_reading(&path);

    reading.request_cancel();

    assert!(reading.is_cancel_requested());
    // 小さなファイルは、取り消しを確かめる前に読み終えることがある（そのときは、読めた結果のまま）
    let outcome = wait_for(&mut reading);
    std::fs::remove_file(&path).unwrap();
    assert!(matches!(
        outcome,
        StlReadingOutcome::Cancelled | StlReadingOutcome::Read(_)
    ));
}
