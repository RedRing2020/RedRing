use std::time::{Duration, Instant};

use super::*;
use crate::space_model_document::SpaceModelDocument;
use crate::space_model_document::tests::{NAMES, temporary_file};

/// 保存 `saving` が終わるのを待って、結果を受け取る
fn wait_for(saving: &mut ModelFileSaving) -> Result<SavedModelFile, SpaceModelFileError> {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(outcome) = saving.take_outcome() {
            return outcome;
        }
        assert!(Instant::now() < deadline, "the saving does not finish");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_document_is_saved_on_another_thread_as_it_was_when_saving_started() {
    let path = temporary_file("rrm");
    let mut document = SpaceModelDocument::new(NAMES);
    document.add_operation("second".to_string());
    assert!(document.is_modified());

    let mut saving = document.start_saving(path.clone(), "0.0.0");
    // 保存し始めた後の変更は、保存するファイルに入らず、保存していない変更として残る
    document.add_operation("third".to_string());
    let saved = wait_for(&mut saving).expect("the file is saved");
    // 結果は 1 回だけ受け取る
    assert!(saving.take_outcome().is_none());
    document.finish_saving(saved);

    assert_eq!(document.path(), Some(path.as_path()));
    assert!(document.is_modified());
    let opened = SpaceModelDocument::open(&path, NAMES).unwrap();
    std::fs::remove_file(&path).unwrap();
    let names: Vec<String> = opened
        .operations()
        .into_iter()
        .map(|item| item.name)
        .collect();
    assert_eq!(names, [NAMES.operation, "second"]);
}

#[test]
fn saving_without_later_changes_leaves_no_unsaved_changes() {
    let path = temporary_file("rrm");
    let mut document = SpaceModelDocument::new(NAMES);
    document.add_operation("second".to_string());

    let mut saving = document.start_saving(path.clone(), "0.0.0");
    let saved = wait_for(&mut saving).expect("the file is saved");
    document.finish_saving(saved);
    std::fs::remove_file(&path).unwrap();

    assert!(!document.is_modified());
    assert_eq!(document.unsaved_name(), None);
}

#[test]
fn a_failed_saving_keeps_the_document_unsaved() {
    // 無いフォルダの中には書けない
    let path = temporary_file("rrm").join("missing").join("model.rrm");
    let mut document = SpaceModelDocument::new(NAMES);
    document.add_operation("second".to_string());

    let mut saving = document.start_saving(path.clone(), "0.0.0");
    assert!(wait_for(&mut saving).is_err());

    assert_eq!(document.path(), None);
    assert!(document.is_modified());
    assert!(!path.exists());
}
