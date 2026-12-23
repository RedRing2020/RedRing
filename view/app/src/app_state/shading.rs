//! AppState の、製品形状のシェーディングと線の表示を扱うモジュール。
//!
//! シェーディング（面の三角形）を出す・消すを切り替える。消し方は 2 つあり、三角形を残して描かないだけにする（もう
//! 一度出すのが速い）か、三角形を置き場と GPU から放す（メモリを減らす）。三角形のない表示から出すときは、表示用の
//! 三角形を別のスレッドで作り、作り終えるまで稜線の線と面上線だけの表示のままにする。作る間は、進み具合を画面の下の
//! 行に出し、取り消せる。

use std::time::Instant;

use stage::{MeshStage, PartLineSettings};
use viewmodel::display_mesh_preparation::{DisplayMeshPreparation, DisplayMeshPreparationOutcome};

use super::AppState;
use super::model_file::millis_since;
use crate::app_settings::{PartLineDisplay, ShadingOff};
use crate::help_messages::resolve_help_text;
use crate::help_ui::ProgressLine;

/// シェーディングを出す前に、表示用の三角形を作っている処理
pub(super) struct RunningShadingPreparation {
    preparation: DisplayMeshPreparation,
    /// 作り始めた時刻
    started: Instant,
}

impl AppState {
    /// 製品形状の線と三角形の、今の設定の描き方（線をカメラの側へ寄せる距離は、文書の面と稜線の表示の許容誤差の和）
    fn part_line_settings(&self) -> PartLineSettings {
        let display = self.document.display_settings();
        let lines = self.app_settings.part_line_display();
        PartLineSettings {
            shading_visible: self.app_settings.product_shape_display().shading,
            edges_visible: lines.edges,
            face_lines_visible: lines.face_lines,
            face_line_pattern: lines.face_line_pattern,
            depth_offset: (display.chord_tolerance + display.edge_chord_tolerance) as f32,
            viewport_height: self.graphic.config.height,
        }
    }

    /// メッシュステージ `stage` の製品形状の線と三角形を、今の設定で描くようにする
    pub(super) fn configure_part_lines(&self, stage: &mut MeshStage) {
        stage.set_part_line_settings(&self.graphic.queue, self.part_line_settings());
    }

    /// 今の製品形状の表示に、線とシェーディングの設定をし直す
    pub(super) fn reconfigure_part_lines(&mut self) {
        let settings = self.part_line_settings();
        let queue = self.graphic.queue.clone();
        if let Some(stage) = self.main_mesh_stage() {
            stage.set_part_line_settings(&queue, settings);
        }
    }

    /// シェーディングを出す・消すを切り替える（三角形を作っている間なら、作るのを取り消す。モデルを開く・新しく読み込む
    /// 間は、開き終える・読み終えると今の文書を入れ替えるため、切り替えない）
    pub fn toggle_shading(&mut self) {
        if !self.product_tree_editable() {
            tracing::info!("Shading is not switched while a model is being opened");
            return;
        }
        if let Some(running) = &self.shading_preparation {
            running.preparation.request_cancel();
            return;
        }
        let shown = self.app_settings.product_shape_display().shading;
        if shown {
            self.hide_shading();
        } else {
            self.show_shading();
        }
    }

    /// シェーディングを消す（設定の消し方で、三角形を残すか放す）
    fn hide_shading(&mut self) {
        self.app_settings.set_shading(false);
        self.save_app_settings();
        match self.app_settings.part_line_display().shading_off {
            ShadingOff::Hide => self.reconfigure_part_lines(),
            ShadingOff::Release => self.release_shading_meshes(),
        }
        tracing::info!("Shading hidden");
    }

    /// 文書の表示用の三角形を放し、三角形のない表示に描き直す（文書が三角形を作らない設定でも、置き場と表示に残って
    /// いる三角形は放す。描き直せない間は、線の描き方だけをシェーディングを消した設定にする）
    fn release_shading_meshes(&mut self) {
        let mut display = self.document.display_settings();
        display.shading = false;
        self.document.set_display_settings(display);
        self.document.release_display_meshes();
        if self.cutting_animation.is_none() && self.product_tree_editable() {
            self.rebuild_product_shape_stage();
        } else {
            self.reconfigure_part_lines();
        }
    }

    /// 取り消したシェーディングの三角形の作成で作り終えた三角形を、消し方がメモリ優先なら放す（作成が止まった後、
    /// または止まるのを頼んだ後に呼ぶ）
    fn release_cancelled_shading_meshes(&self) {
        if self.app_settings.part_line_display().shading_off == ShadingOff::Release {
            self.document.release_display_meshes();
        }
    }

    /// シェーディングを出す（表示に三角形があればすぐ出し、なければ、別のスレッドで作り始める）
    fn show_shading(&mut self) {
        if self.document.display_settings().shading {
            self.app_settings.set_shading(true);
            self.save_app_settings();
            self.reconfigure_part_lines();
            tracing::info!("Shading shown");
            return;
        }
        self.start_shading_preparation();
    }

    /// シェーディングを出す前の、表示用の三角形の作成を別のスレッドで始める
    fn start_shading_preparation(&mut self) {
        self.shading_preparation = Some(RunningShadingPreparation {
            preparation: self.document.start_shading_mesh_preparation(),
            started: Instant::now(),
        });
    }

    /// 表示中のシェルが変わる前に呼ぶ。シェーディングを消してあれば、文書に、新しく表示するシェルの三角形を作らない
    /// ようにさせる（作ってある三角形は放さない）
    pub(super) fn before_visible_shells_change(&mut self) {
        let mut display = self.document.display_settings();
        if !self.app_settings.product_shape_display().shading && display.shading {
            display.shading = false;
            self.document.set_display_settings(display);
        }
    }

    /// 表示中のシェルが変わった後に呼ぶ。シェーディングの三角形を作っている途中なら、新しく表示したシェルの三角形も
    /// 作るよう、作り直す（取り消しを頼まれていれば、作り直さず、止まった後に取り消しとして受け取る）
    pub(super) fn after_visible_shells_change(&mut self) {
        let restart = self
            .shading_preparation
            .as_ref()
            .is_some_and(|running| !running.preparation.is_cancel_requested());
        if restart && let Some(running) = self.shading_preparation.take() {
            running.preparation.request_cancel();
            self.start_shading_preparation();
        }
    }

    /// シェーディングの三角形の作成を取り消す（空間モデルを入れ替えるとき。止まるのを待たない）
    pub(super) fn discard_shading_preparation(&mut self) {
        if let Some(running) = self.shading_preparation.take() {
            running.preparation.request_cancel();
        }
    }

    /// 別のスレッドで作っていたシェーディングの三角形を作り終えていれば、シェーディングを出して描き直す（取り消した
    /// ときは、三角形のない表示のままにする。形状を読み込んでいる間は受け取らず、読み込んだ形状を加えた後に作り
    /// 直した三角形を待つ）
    pub(super) fn finish_shading_preparation(&mut self) {
        if self.shape_import.is_some() {
            return;
        }
        let Some(outcome) = self
            .shading_preparation
            .as_mut()
            .and_then(|running| running.preparation.take_outcome())
        else {
            return;
        };
        let Some(running) = self.shading_preparation.take() else {
            return;
        };
        let elapsed_ms = millis_since(running.started);
        if outcome != DisplayMeshPreparationOutcome::Prepared
            || running.preparation.is_cancel_requested()
        {
            self.release_cancelled_shading_meshes();
            tracing::info!(elapsed_ms, "shading preparation cancelled");
            return;
        }
        let mut display = self.document.display_settings();
        display.shading = true;
        self.document.set_display_settings(display);
        self.app_settings.set_shading(true);
        self.save_app_settings();
        if self.cutting_animation.is_none() && self.product_tree_editable() {
            self.rebuild_product_shape_stage();
        } else {
            self.reconfigure_part_lines();
        }
        tracing::info!(elapsed_ms, "Shading shown");
    }

    /// 画面の下の行に出す、シェーディングの三角形を作る進み具合（作っていなければ `None`）
    pub(super) fn shading_progress(&self) -> Option<ProgressLine> {
        let running = self.shading_preparation.as_ref()?;
        Some(ProgressLine {
            text: resolve_help_text(self.ui_locale, "progress.shading", &[]),
            fraction: running.preparation.progress(),
            cancelling: running.preparation.is_cancel_requested(),
            cancellable: true,
        })
    }

    /// シェーディングの三角形の作成に、取り消しを頼む（止まるのを待たない）
    pub(crate) fn cancel_shading_preparation(&self) {
        if let Some(running) = &self.shading_preparation {
            running.preparation.request_cancel();
        }
    }

    /// 線とシェーディングの消し方の設定を `lines` にして、今の表示に反映する（シェーディングを消してある表示で、
    /// 消し方を三角形を放す方にしたら、残してある三角形を放す）
    pub(super) fn apply_part_line_display(&mut self, lines: PartLineDisplay) {
        if self.app_settings.part_line_display() == lines {
            return;
        }
        self.app_settings.set_part_line_display(lines);
        self.save_app_settings();
        if lines.shading_off == ShadingOff::Release
            && !self.app_settings.product_shape_display().shading
        {
            self.release_shading_meshes();
        }
        self.reconfigure_part_lines();
    }
}
