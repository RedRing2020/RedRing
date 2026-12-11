//! 大きなファイルの試験（設計: BREP_AND_STEP_IMPORT_DESIGN.md 11 章）。公開されている STEP のファイルは
//! リポジトリに置かず、`tests/fixtures/step/large_files.txt` の一覧（SHA-256 とパス）と、`README.md` の取得の手順
//! だけを置く
//!
//! 取得したフォルダを環境の変数 `REDRING_STEP_LARGE_FILES` に渡して、`cargo test --release -p application --lib
//! large_files -- --nocapture` で実行する。変数がなければ、何も読まずに終わる。

use sha2::{Digest, Sha256};

use super::super::super::shell_mesh::triangulate_brep;
use super::*;

/// 三角形に分ける許容弦誤差（mm）
const CHORD_TOLERANCE: f64 = 0.01;

/// 一覧の行（SHA-256 と、フォルダからのパス）
fn listed_files() -> Vec<(String, String)> {
    let list = include_str!("../../../../../../tests/fixtures/step/large_files.txt");
    list.lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            let (hash, path) = line.split_once(' ').unwrap();
            (hash.to_string(), path.to_string())
        })
        .collect()
}

#[test]
fn public_large_files_are_read_and_triangulated() {
    let Ok(folder) = std::env::var("REDRING_STEP_LARGE_FILES") else {
        return;
    };
    for (hash, path) in listed_files() {
        let full_path = std::path::Path::new(&folder).join(&path);
        let bytes = std::fs::read(&full_path).unwrap_or_else(|error| panic!("{path}: {error}"));
        let actual: String = Sha256::digest(&bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        assert_eq!(actual, hash, "{path}: the file differs from the list");
        let (shapes, report) =
            read_shells(&bytes, &path).unwrap_or_else(|error| panic!("{path}: {error}"));
        let mut faces = 0;
        // 三角形にできない面と、内側に点を足すのを上限で終えた面（表示はできるが、許容弦誤差を守っていない所が
        // ある）の、理由ごとの数
        let mut failures: std::collections::BTreeMap<String, usize> = Default::default();
        let mut stopped: std::collections::BTreeMap<String, usize> = Default::default();
        // 同じ部品の定義のシェルは、1 回だけ分ける
        for shell in &shapes.shells {
            let mesh = triangulate_brep(&shell.brep, CHORD_TOLERANCE);
            faces += mesh.faces.len();
            for face in &mesh.faces {
                match face {
                    Err(error) => *failures.entry(error.to_string()).or_default() += 1,
                    Ok(face) => {
                        if let Some(reason) = face.stopped_by {
                            *stopped.entry(reason.to_string()).or_default() += 1;
                        }
                    }
                }
            }
        }
        let failed_faces: usize = failures.values().sum();
        let stopped_faces: usize = stopped.values().sum();
        println!(
            "{path}: {report:?}, faces {faces}, faces not triangulated {failed_faces} {failures:?}, faces stopped at a limit {stopped_faces} {stopped:?}"
        );
        assert!(report.shells > 0, "{path}");
        assert_eq!(failed_faces, 0, "{path}: {failures:?}");
        assert_eq!(stopped_faces, 0, "{path}: {stopped:?}");
    }
}
