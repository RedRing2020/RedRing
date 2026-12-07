//! ログシステムの初期化と管理
//!
//! アプリケーション起動時のログ設定を管理します。
//! - コンソールとファイルの両方に出力
//! - 起動ごとにログファイルを新規作成（前の回までのログは、番号付きの名前で数回分を残す）
//! - モジュール別のログレベルフィルタリング

use logging_foundation::{LoggingInitConfig, init_logging as init_with_foundation};
use std::sync::OnceLock;

/// ログディレクトリのパス
const LOG_DIR: &str = "logs";

/// ログファイル名
const LOG_FILE_NAME: &str = "redring.log";

/// デフォルトのログフィルタ設定
///
/// wgpu/Vulkan関連は警告のみ、フレーム高頻度層はwarnで抑制。アプリの処理の記録（STEP の読み込みで飛ばした・直した
/// 要素、取り除いた CL など）は `application=info` で残す。
/// 必要時は RUST_LOG で明示的に詳細化する。
const DEFAULT_LOG_FILTER: &str = "warn,\
    wgpu=warn,wgpu_hal=warn,wgpu_core=warn,naga=warn,\
    redring=info,application=info,stage=warn,viewmodel_graphics=warn,viewmodel=warn,render=warn,cam_core=info";

/// 初期化のときに開いたログのファイルの絶対パス（作れずコンソールだけのときは設定しない）
static LOG_FILE_PATH: OnceLock<String> = OnceLock::new();

/// ログのファイルの場所（ヘルプ・異常終了の知らせに出す）。ファイルに書いていないときは `None`
pub fn log_file_path() -> Option<&'static str> {
    LOG_FILE_PATH.get().map(String::as_str)
}

/// ログシステムを初期化
///
/// コンソールとファイルの両方に出力するログシステムを設定します。
/// 前の回のログは番号付きの名前にずらして残し（`redring.1.log` など）、新規ログファイルを作成します。
///
/// # エラー処理
///
/// ログファイルの作成に失敗した場合は、コンソールのみのログに自動的にフォールバックします。
pub fn init_logging() {
    let config = LoggingInitConfig {
        default_filter: DEFAULT_LOG_FILTER,
        log_dir: LOG_DIR,
        log_file_name: LOG_FILE_NAME,
        app_name: "RedRing",
    };
    if let Some(path) = init_with_foundation(&config) {
        let absolute = std::path::absolute(&path).unwrap_or(path);
        let _ = LOG_FILE_PATH.set(absolute.display().to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    use logging_foundation::compose_log_file_path;

    #[test]
    fn test_log_file_path() {
        let log_file_path = compose_log_file_path(LOG_DIR, LOG_FILE_NAME);
        assert_eq!(log_file_path, PathBuf::from("logs/redring.log"));
    }
}
