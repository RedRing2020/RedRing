use std::time::{Duration, Instant};

use super::*;
use crate::space_model_document::SpaceModelDocument;
use crate::space_model_document::tests::{NAMES, temporary_file};

/// 読み込み `reading` が終わるのを待って、結果を受け取る
fn wait_for(reading: &mut ModelFileReading) -> ModelFileReadingOutcome {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(outcome) = reading.take_outcome() {
            return outcome;
        }
        assert!(Instant::now() < deadline, "the reading does not finish");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// 新しい空間モデルを保存したモデルファイル
fn saved_model_file() -> PathBuf {
    let path = temporary_file("rrm");
    SpaceModelDocument::new(NAMES)
        .save_as(&path, "0.0.0")
        .unwrap();
    path
}

#[test]
fn a_model_file_is_read_on_another_thread_and_becomes_a_document_afterwards() {
    let path = saved_model_file();
    let total = std::fs::metadata(&path).unwrap().len();
    let mut reading = ModelFileReading::start(path.clone());
    assert!(!reading.is_cancel_requested());

    let outcome = wait_for(&mut reading);
    std::fs::remove_file(&path).unwrap();

    let ModelFileReadingOutcome::Read(file) = outcome else {
        panic!("the file is read");
    };
    // 読み終えたら、ファイルのバイト数すべてを読んだと知らせている
    assert_eq!(
        reading.progress(),
        Some(SpaceModelFileProgress { done: total, total })
    );
    // 結果は 1 回だけ受け取る
    assert!(reading.take_outcome().is_none());

    let document = SpaceModelDocument::from_model_file(file, NAMES);
    assert_eq!(document.path(), Some(path.as_path()));
    assert!(!document.is_modified());
}

#[test]
fn a_file_that_cannot_be_read_fails() {
    let mut reading = ModelFileReading::start(temporary_file("rrm"));

    let ModelFileReadingOutcome::Failed(error) = wait_for(&mut reading) else {
        panic!("the reading fails");
    };
    assert!(matches!(error, SpaceModelFileError::Io(_)), "{error}");
}

#[test]
fn cancellation_is_requested_without_waiting_for_the_reading_to_stop() {
    let path = saved_model_file();
    let mut reading = ModelFileReading::start(path.clone());

    reading.request_cancel();

    assert!(reading.is_cancel_requested());
    // 小さなファイルは、取り消しを確かめる前に読み終えることがある（そのときは、読めた結果のまま）
    let outcome = wait_for(&mut reading);
    std::fs::remove_file(&path).unwrap();
    assert!(matches!(
        outcome,
        ModelFileReadingOutcome::Cancelled | ModelFileReadingOutcome::Read(_)
    ));
}
