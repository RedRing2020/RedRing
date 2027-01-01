//! アプリの設定（表示の言語・使うツールライブラリのファイルの一覧・STEP の読み込みでのモデルの許容誤差の決め方・製品形状の面と稜線の表示の許容誤差・シェーディングと線の表示・ツールパスの曲線の表示の細かさ）を、利用者ごとのフォルダの JSON のファイルに保存する。
//!
//! 置き場所は、Windows では `%APPDATA%\RedRing\settings.json`、ほかの OS では `$XDG_CONFIG_HOME/RedRing/settings.json`
//! （ない場合は `~/.config/RedRing/settings.json`）。知らない項目は、書くときにそのまま残す（後の版の設定を消さない）。
//! 知らない値は既定の値として扱う。

use serde::{Deserialize, Serialize};
use std::io::Read;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

use render::mesh_list::LinePattern;
use viewmodel::message_catalog::UiLocale;
use viewmodel::product_shape_converter::ProductShapeDisplaySettings;
use viewmodel::step_reading::StepToleranceMatching;
use viewmodel::toolpath_converter::DisplayCurveDiscretizationSettings;

/// 設定のフォルダの名前
const SETTINGS_DIR_NAME: &str = "RedRing";
/// 設定のファイルの名前
const SETTINGS_FILE_NAME: &str = "settings.json";
/// 読む設定のファイルの大きさの上限（細工した大きなファイルでメモリを使い切らない）
const MAX_SETTINGS_FILE_BYTES: u64 = 64 * 1024;

/// 製品形状の面の表示の許容誤差の範囲（mm）。下限は、面の三角形が増えすぎてメモリを使い切らない値（サンプルデータで
/// 0.005 mm の三角形は 0.05 mm の約 4.3 倍）
pub(crate) const FACE_DISPLAY_TOLERANCE_RANGE_MM: RangeInclusive<f64> = 0.005..=1.0;
/// 製品形状の稜線の表示の許容誤差の範囲（mm）
pub(crate) const EDGE_DISPLAY_TOLERANCE_RANGE_MM: RangeInclusive<f64> = 0.001..=1.0;
/// ツールパスの曲線の表示の弦誤差の範囲（mm）
pub(crate) const TOOLPATH_CHORD_TOLERANCE_RANGE_MM: RangeInclusive<f64> = 0.01..=1.0;
/// ツールパスの曲線の表示の、1 つの線分の角の上限の範囲（度）
pub(crate) const TOOLPATH_MAX_ANGLE_RANGE_DEG: RangeInclusive<f64> = 3.0..=90.0;
/// ツールパスの曲線の表示の、最小の分割数の範囲
pub(crate) const TOOLPATH_MIN_DIVISIONS_RANGE: RangeInclusive<usize> = 4..=64;
/// ツールパスの曲線の表示の、最大の分割数の上限（下限は最小の分割数）
pub(crate) const TOOLPATH_MAX_DIVISIONS_LIMIT: usize = 256;

/// 保存する設定
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct AppSettings {
    /// 表示の言語（`ja`・`en`）
    #[serde(skip_serializing_if = "Option::is_none")]
    locale: Option<String>,
    /// 使うツールライブラリのファイルの場所（一覧の順）
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tool_libraries: Vec<PathBuf>,
    /// 形状のないモデルに STEP を読むときの、モデルの許容誤差の決め方（`match`・`ask`）
    #[serde(skip_serializing_if = "Option::is_none")]
    step_tolerance: Option<String>,
    /// 製品形状の面の表示の許容誤差（mm）
    #[serde(skip_serializing_if = "Option::is_none")]
    face_display_tolerance: Option<f64>,
    /// 製品形状の稜線の表示の許容誤差（mm）
    #[serde(skip_serializing_if = "Option::is_none")]
    edge_display_tolerance: Option<f64>,
    /// 製品形状のシェーディングを出すか
    #[serde(skip_serializing_if = "Option::is_none")]
    shading: Option<bool>,
    /// シェーディングを消すときの、面の三角形の扱い（`hide`・`release`）
    #[serde(skip_serializing_if = "Option::is_none")]
    shading_off: Option<String>,
    /// 製品形状の稜線の線を出すか
    #[serde(skip_serializing_if = "Option::is_none")]
    edge_lines: Option<bool>,
    /// 製品形状の面上線を出すか
    #[serde(skip_serializing_if = "Option::is_none")]
    face_lines: Option<bool>,
    /// 面上線の線の種類（`solid`・`dashed`・`dash_dot`）
    #[serde(skip_serializing_if = "Option::is_none")]
    face_line_pattern: Option<String>,
    /// ツールパスの曲線の表示の弦誤差（mm）
    #[serde(skip_serializing_if = "Option::is_none")]
    toolpath_chord_tolerance: Option<f64>,
    /// ツールパスの曲線の表示の、1 つの線分の角の上限（ラジアン）
    #[serde(skip_serializing_if = "Option::is_none")]
    toolpath_max_angle: Option<f64>,
    /// ツールパスの曲線の表示の、最小の分割数
    #[serde(skip_serializing_if = "Option::is_none")]
    toolpath_min_divisions: Option<usize>,
    /// ツールパスの曲線の表示の、最大の分割数
    #[serde(skip_serializing_if = "Option::is_none")]
    toolpath_max_divisions: Option<usize>,
    /// この版の知らない項目（書くときにそのまま残す）
    #[serde(flatten)]
    other: serde_json::Map<String, serde_json::Value>,
}

impl AppSettings {
    /// 表示の言語（ない・知らない値のときは日本語）
    pub(crate) fn locale(&self) -> UiLocale {
        match self.locale.as_deref() {
            Some("en") => UiLocale::En,
            _ => UiLocale::Ja,
        }
    }

    pub(crate) fn set_locale(&mut self, locale: UiLocale) {
        let code = match locale {
            UiLocale::Ja => "ja",
            UiLocale::En => "en",
        };
        self.locale = Some(code.to_string());
    }

    /// 使うツールライブラリのファイルの場所（一覧の順）
    pub(crate) fn tool_libraries(&self) -> &[PathBuf] {
        &self.tool_libraries
    }

    pub(crate) fn set_tool_libraries(&mut self, paths: Vec<PathBuf>) {
        self.tool_libraries = paths;
    }

    /// 形状のないモデルに STEP を読むときの、モデルの許容誤差の決め方（ない・知らない値のときは、合わせる）
    pub(crate) fn step_tolerance_matching(&self) -> StepToleranceMatching {
        match self.step_tolerance.as_deref() {
            Some("ask") => StepToleranceMatching::Ask,
            _ => StepToleranceMatching::Match,
        }
    }

    pub(crate) fn set_step_tolerance_matching(&mut self, matching: StepToleranceMatching) {
        let code = match matching {
            StepToleranceMatching::Match => "match",
            StepToleranceMatching::Ask => "ask",
        };
        self.step_tolerance = Some(code.to_string());
    }
}

impl AppSettings {
    /// 製品形状の表示の設定（ない・正の有限の値でない許容誤差は既定の値にし、範囲の外の許容誤差は範囲の端にする）
    pub(crate) fn product_shape_display(&self) -> ProductShapeDisplaySettings {
        let default = ProductShapeDisplaySettings::default();
        let valid = |value: Option<f64>, default: f64, range: RangeInclusive<f64>| {
            value
                .filter(|value| value.is_finite() && *value > 0.0)
                .map_or(default, |value| value.clamp(*range.start(), *range.end()))
        };
        ProductShapeDisplaySettings {
            chord_tolerance: valid(
                self.face_display_tolerance,
                default.chord_tolerance,
                FACE_DISPLAY_TOLERANCE_RANGE_MM,
            ),
            edge_chord_tolerance: valid(
                self.edge_display_tolerance,
                default.edge_chord_tolerance,
                EDGE_DISPLAY_TOLERANCE_RANGE_MM,
            ),
            shading: self.shading.unwrap_or(default.shading),
        }
    }

    /// 製品形状の表示の設定のうち、面と稜線の表示の許容誤差を `display` のものにする（シェーディングを出すかは、
    /// [`Self::set_shading`] で変える）
    pub(crate) fn set_product_shape_display(&mut self, display: ProductShapeDisplaySettings) {
        self.face_display_tolerance = Some(display.chord_tolerance);
        self.edge_display_tolerance = Some(display.edge_chord_tolerance);
    }

    /// ツールパスの曲線の表示の細かさ（ない・有限の値でない値は既定の値にし、範囲の外の値は範囲の端にする。最大の
    /// 分割数は、最小の分割数より少なくしない）
    pub(crate) fn toolpath_curve_discretization(&self) -> DisplayCurveDiscretizationSettings {
        let default = DisplayCurveDiscretizationSettings::default();
        let real = |value: Option<f64>, default: f64, range: RangeInclusive<f64>| {
            value
                .filter(|value| value.is_finite())
                .map_or(default, |value| value.clamp(*range.start(), *range.end()))
        };
        let min_divisions = self
            .toolpath_min_divisions
            .unwrap_or(default.min_divisions)
            .clamp(
                *TOOLPATH_MIN_DIVISIONS_RANGE.start(),
                *TOOLPATH_MIN_DIVISIONS_RANGE.end(),
            );
        DisplayCurveDiscretizationSettings {
            chord_tolerance_mm: real(
                self.toolpath_chord_tolerance,
                default.chord_tolerance_mm,
                TOOLPATH_CHORD_TOLERANCE_RANGE_MM,
            ),
            max_angle_step_rad: real(
                self.toolpath_max_angle,
                default.max_angle_step_rad,
                TOOLPATH_MAX_ANGLE_RANGE_DEG.start().to_radians()
                    ..=TOOLPATH_MAX_ANGLE_RANGE_DEG.end().to_radians(),
            ),
            min_divisions,
            max_divisions: self
                .toolpath_max_divisions
                .unwrap_or(default.max_divisions)
                .clamp(min_divisions, TOOLPATH_MAX_DIVISIONS_LIMIT),
        }
    }

    pub(crate) fn set_toolpath_curve_discretization(
        &mut self,
        curve: DisplayCurveDiscretizationSettings,
    ) {
        self.toolpath_chord_tolerance = Some(curve.chord_tolerance_mm);
        self.toolpath_max_angle = Some(curve.max_angle_step_rad);
        self.toolpath_min_divisions = Some(curve.min_divisions);
        self.toolpath_max_divisions = Some(curve.max_divisions);
    }

    /// 製品形状のシェーディングを出すかを `shading` にする
    pub(crate) fn set_shading(&mut self, shading: bool) {
        self.shading = Some(shading);
    }

    /// 製品形状の線とシェーディングの消し方の設定（ない・知らない値のときは、既定の値）
    pub(crate) fn part_line_display(&self) -> PartLineDisplay {
        let default = PartLineDisplay::default();
        PartLineDisplay {
            edges: self.edge_lines.unwrap_or(default.edges),
            face_lines: self.face_lines.unwrap_or(default.face_lines),
            face_line_pattern: match self.face_line_pattern.as_deref() {
                Some("solid") => LinePattern::Solid,
                Some("dashed") => LinePattern::Dashed,
                Some("dash_dot") => LinePattern::DashDot,
                _ => default.face_line_pattern,
            },
            shading_off: match self.shading_off.as_deref() {
                Some("release") => ShadingOff::Release,
                Some("hide") => ShadingOff::Hide,
                _ => default.shading_off,
            },
        }
    }

    pub(crate) fn set_part_line_display(&mut self, display: PartLineDisplay) {
        self.edge_lines = Some(display.edges);
        self.face_lines = Some(display.face_lines);
        let pattern = match display.face_line_pattern {
            LinePattern::Solid => "solid",
            LinePattern::Dashed => "dashed",
            LinePattern::DashDot => "dash_dot",
        };
        self.face_line_pattern = Some(pattern.to_string());
        let shading_off = match display.shading_off {
            ShadingOff::Hide => "hide",
            ShadingOff::Release => "release",
        };
        self.shading_off = Some(shading_off.to_string());
    }
}

/// シェーディングを消すときの、面の三角形の扱い
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ShadingOff {
    /// 三角形を残して、描かないだけにする（もう一度出すのが速い）
    Hide,
    /// 三角形を放す（メモリを減らす。もう一度出すときに作り直す）
    Release,
}

/// 製品形状の線とシェーディングの消し方の設定
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PartLineDisplay {
    /// 稜線の線を出すか
    pub(crate) edges: bool,
    /// 面上線を出すか
    pub(crate) face_lines: bool,
    /// 面上線の線の種類
    pub(crate) face_line_pattern: LinePattern,
    /// シェーディングを消すときの、面の三角形の扱い
    pub(crate) shading_off: ShadingOff,
}

impl Default for PartLineDisplay {
    fn default() -> Self {
        Self {
            edges: true,
            face_lines: true,
            face_line_pattern: LinePattern::DashDot,
            shading_off: ShadingOff::Hide,
        }
    }
}

/// 設定のファイルの場所（利用者ごとのフォルダが分からないときは `None`）
pub(crate) fn settings_file_path() -> Option<PathBuf> {
    Some(
        platform_foundation::folder::user_config_folder()?
            .join(SETTINGS_DIR_NAME)
            .join(SETTINGS_FILE_NAME),
    )
}

/// 設定を読む（ファイルがないときは既定の設定）
pub(crate) fn load_settings(path: &Path) -> std::io::Result<AppSettings> {
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(AppSettings::default());
        }
        Err(error) => return Err(error),
    };
    let mut bytes = Vec::new();
    file.take(MAX_SETTINGS_FILE_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_SETTINGS_FILE_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("the settings file is larger than {MAX_SETTINGS_FILE_BYTES} bytes"),
        ));
    }
    serde_json::from_slice(&bytes)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))
}

/// 設定を書く（書きかけのファイルに書き、ドライブまで書き込んでから名前を替え、途中で止まっても前の設定を壊さない）
pub(crate) fn save_settings(path: &Path, settings: &AppSettings) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = serde_json::to_string_pretty(settings).map_err(std::io::Error::other)?;
    // 書きかけのファイルの名前は、プロセスごとに分ける（2 つ起動していても、互いの書きかけを替えない）
    let temp = path.with_file_name(format!("{SETTINGS_FILE_NAME}.{}.tmp", std::process::id()));
    platform_foundation::file::replace_file(path, &temp, |file| {
        std::io::Write::write_all(file, text.as_bytes())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_settings_path(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "redring_settings_test_{name}_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join(SETTINGS_FILE_NAME)
    }

    #[test]
    fn saved_locale_is_read_back() {
        let path = temp_settings_path("roundtrip");
        let mut settings = AppSettings::default();
        settings.set_locale(UiLocale::En);
        save_settings(&path, &settings).unwrap();
        assert_eq!(load_settings(&path).unwrap().locale(), UiLocale::En);
        settings.set_locale(UiLocale::Ja);
        save_settings(&path, &settings).unwrap();
        assert_eq!(load_settings(&path).unwrap().locale(), UiLocale::Ja);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn saved_tool_libraries_are_read_back_and_kept_with_unknown_fields() {
        let path = temp_settings_path("tool_libraries");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, r#"{"locale":"en","future":1}"#).unwrap();
        let mut settings = load_settings(&path).unwrap();
        assert!(settings.tool_libraries().is_empty());
        let libraries = vec![
            PathBuf::from("C:/tools/mc1.rrtl"),
            PathBuf::from("//server/share/mc2.rrtl"),
        ];
        settings.set_tool_libraries(libraries.clone());
        save_settings(&path, &settings).unwrap();
        let read = load_settings(&path).unwrap();
        assert_eq!(read.tool_libraries(), libraries);
        assert_eq!(read.locale(), UiLocale::En);
        let saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved["future"], 1);
        // 一覧が空なら、項目を書かない
        settings.set_tool_libraries(Vec::new());
        save_settings(&path, &settings).unwrap();
        let saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert!(saved.get("tool_libraries").is_none());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn the_saved_way_of_deciding_the_step_tolerance_is_read_back() {
        let path = temp_settings_path("step_tolerance");
        let mut settings = AppSettings::default();
        // 既定は、合わせる
        assert_eq!(
            settings.step_tolerance_matching(),
            StepToleranceMatching::Match
        );
        settings.set_step_tolerance_matching(StepToleranceMatching::Ask);
        save_settings(&path, &settings).unwrap();
        assert_eq!(
            load_settings(&path).unwrap().step_tolerance_matching(),
            StepToleranceMatching::Ask
        );
        let unknown: AppSettings = serde_json::from_str(r#"{"step_tolerance":"later"}"#).unwrap();
        assert_eq!(
            unknown.step_tolerance_matching(),
            StepToleranceMatching::Match
        );
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn the_saved_display_tolerances_are_read_back_and_invalid_values_give_the_default() {
        let path = temp_settings_path("display_tolerances");
        let mut settings = AppSettings::default();
        let default = ProductShapeDisplaySettings::default();
        assert_eq!(settings.product_shape_display(), default);
        let changed = ProductShapeDisplaySettings {
            chord_tolerance: 0.2,
            edge_chord_tolerance: 0.005,
            ..default
        };
        settings.set_product_shape_display(changed);
        save_settings(&path, &settings).unwrap();
        assert_eq!(
            load_settings(&path).unwrap().product_shape_display(),
            changed
        );
        let invalid: AppSettings =
            serde_json::from_str(r#"{"face_display_tolerance":0.0,"edge_display_tolerance":-1.0}"#)
                .unwrap();
        assert_eq!(invalid.product_shape_display(), default);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn display_tolerances_out_of_the_range_are_read_as_the_nearest_end() {
        let settings: AppSettings = serde_json::from_str(&format!(
            r#"{{"face_display_tolerance":{},"edge_display_tolerance":{}}}"#,
            FACE_DISPLAY_TOLERANCE_RANGE_MM.start() / 2.0,
            EDGE_DISPLAY_TOLERANCE_RANGE_MM.end() * 2.0,
        ))
        .unwrap();
        let display = settings.product_shape_display();
        assert_eq!(
            display.chord_tolerance,
            *FACE_DISPLAY_TOLERANCE_RANGE_MM.start()
        );
        assert_eq!(
            display.edge_chord_tolerance,
            *EDGE_DISPLAY_TOLERANCE_RANGE_MM.end()
        );
    }

    #[test]
    fn the_saved_toolpath_curve_discretization_is_read_back_exactly() {
        let path = temp_settings_path("toolpath_curve");
        let mut settings = AppSettings::default();
        assert_eq!(
            settings.toolpath_curve_discretization(),
            DisplayCurveDiscretizationSettings::default()
        );
        // 角を度に換算せずに残し、段階の値と同じ値に読み戻す
        let fine = DisplayCurveDiscretizationSettings::fine_preset();
        settings.set_toolpath_curve_discretization(fine);
        save_settings(&path, &settings).unwrap();
        assert_eq!(
            load_settings(&path)
                .unwrap()
                .toolpath_curve_discretization(),
            fine
        );
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn toolpath_curve_values_out_of_the_range_are_read_as_the_nearest_end() {
        let settings: AppSettings = serde_json::from_str(&format!(
            r#"{{"toolpath_chord_tolerance":{},"toolpath_max_angle":{},"toolpath_min_divisions":{},"toolpath_max_divisions":{}}}"#,
            TOOLPATH_CHORD_TOLERANCE_RANGE_MM.end() * 2.0,
            TOOLPATH_MAX_ANGLE_RANGE_DEG.start().to_radians() / 2.0,
            TOOLPATH_MIN_DIVISIONS_RANGE.end() * 2,
            TOOLPATH_MIN_DIVISIONS_RANGE.start(),
        ))
        .unwrap();
        let curve = settings.toolpath_curve_discretization();
        assert_eq!(
            curve.chord_tolerance_mm,
            *TOOLPATH_CHORD_TOLERANCE_RANGE_MM.end()
        );
        assert_eq!(
            curve.max_angle_step_rad,
            TOOLPATH_MAX_ANGLE_RANGE_DEG.start().to_radians()
        );
        assert_eq!(curve.min_divisions, *TOOLPATH_MIN_DIVISIONS_RANGE.end());
        // 最大の分割数は、最小の分割数より少なくしない
        assert_eq!(curve.max_divisions, curve.min_divisions);
    }

    #[test]
    fn the_saved_shading_and_line_display_are_read_back_and_unknown_values_give_the_default() {
        let path = temp_settings_path("line_display");
        let mut settings = AppSettings::default();
        assert_eq!(settings.part_line_display(), PartLineDisplay::default());
        assert!(settings.product_shape_display().shading);
        let changed = PartLineDisplay {
            edges: false,
            face_lines: true,
            face_line_pattern: LinePattern::Dashed,
            shading_off: ShadingOff::Release,
        };
        settings.set_part_line_display(changed);
        settings.set_shading(false);
        save_settings(&path, &settings).unwrap();
        let loaded = load_settings(&path).unwrap();
        assert_eq!(loaded.part_line_display(), changed);
        assert!(!loaded.product_shape_display().shading);
        let unknown: AppSettings =
            serde_json::from_str(r#"{"face_line_pattern":"wavy","shading_off":"later"}"#).unwrap();
        assert_eq!(unknown.part_line_display(), PartLineDisplay::default());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn missing_file_gives_the_default_settings() {
        let path = temp_settings_path("missing");
        let settings = load_settings(&path).unwrap();
        assert_eq!(settings, AppSettings::default());
        assert_eq!(settings.locale(), UiLocale::Ja);
    }

    #[test]
    fn unknown_fields_are_kept_when_saving() {
        let path = temp_settings_path("unknown_fields");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, r#"{"locale":"ja","future":{"a":1}}"#).unwrap();
        let mut settings = load_settings(&path).unwrap();
        settings.set_locale(UiLocale::En);
        save_settings(&path, &settings).unwrap();
        let saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved["locale"], "en");
        assert_eq!(saved["future"]["a"], 1);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn unknown_fields_and_values_fall_back_to_japanese() {
        let settings: AppSettings = serde_json::from_str(r#"{"locale":"fr","future":1}"#).unwrap();
        assert_eq!(settings.locale(), UiLocale::Ja);
    }

    #[test]
    fn broken_or_large_files_are_errors() {
        let path = temp_settings_path("broken");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "{ not json").unwrap();
        assert!(load_settings(&path).is_err());
        let large = " ".repeat(MAX_SETTINGS_FILE_BYTES as usize + 1);
        std::fs::write(&path, large).unwrap();
        assert!(load_settings(&path).is_err());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
