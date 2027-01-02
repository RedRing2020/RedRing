//! AppState の、製品形状のシェーディングと線の表示を扱うモジュール。
//!
//! シェーディング（面の三角形）を出す・消すを切り替える。消し方は 2 つあり、三角形を残して描かないだけにする（もう
//! 一度出すのが速い）か、三角形を置き場と GPU から放す（メモリを減らす）。三角形のない表示から出すときは、表示用の
//! 三角形を別のスレッドで作り、作り終えるまで稜線の線と面上線だけの表示のままにする。作る間は、進み具合を画面の下の
//! 行に出し、取り消せる。
//!
//! 面の表示の許容誤差を変えたときも、シェーディングを出していれば、新しい許容誤差の三角形を別のスレッドで作り、作り
//! 終えるまで前の三角形のまま表示する。作り終えたら差し替えて、前の三角形を放す。取り消したら、前の三角形のまま
//! にし、一緒に適用した稜線の表示の許容誤差とツールパスの曲線の細かさも含めて、設定を適用する前の値に戻す。
//! シェーディングを消してあれば、前の三角形を放して値だけを変え、次に出すときに新しい値で作る。

use std::time::Instant;

use stage::{MeshStage, PartLineSettings};
use viewmodel::display_mesh_preparation::{DisplayMeshPreparation, DisplayMeshPreparationOutcome};

use super::AppState;
use super::model_file::millis_since;
use crate::app_settings::{PartLineDisplay, ShadingOff};
use crate::help_messages::resolve_help_text;
use crate::help_ui::ProgressLine;

/// シェーディングを出す前と、面の表示の許容誤差を変えたときに、表示用の三角形を作っている処理
pub(super) struct RunningShadingPreparation {
    preparation: DisplayMeshPreparation,
    /// 作っている三角形の、面の表示の許容誤差
    chord_tolerance: f64,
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
        self.document
            .release_display_meshes(display.chord_tolerance);
        if self.cutting_animation.is_none() && self.product_tree_editable() {
            self.rebuild_product_shape_stage();
        } else {
            self.reconfigure_part_lines();
        }
    }

    /// 取り消した三角形の作成（面の表示の許容誤差 `chord_tolerance`）で作り終えた三角形を放す。文書の許容誤差と
    /// 違う（許容誤差を変えて作っていた）三角形はいつも放し、同じ（シェーディングを出す前に作っていた）三角形は、
    /// 消し方がメモリ優先なら放す（作成が止まった後、または止まるのを頼んだ後に呼ぶ）
    fn release_cancelled_shading_meshes(&self, chord_tolerance: f64) {
        if chord_tolerance != self.document.display_settings().chord_tolerance
            || self.app_settings.part_line_display().shading_off == ShadingOff::Release
        {
            self.document.release_display_meshes(chord_tolerance);
        }
    }

    /// シェーディングを出す（表示に三角形があればすぐ出し、なければ、設定の面の表示の許容誤差の三角形を、別の
    /// スレッドで作り始める）
    fn show_shading(&mut self) {
        if self.document.display_settings().shading {
            self.app_settings.set_shading(true);
            self.save_app_settings();
            self.reconfigure_part_lines();
            tracing::info!("Shading shown");
            return;
        }
        self.start_shading_preparation(self.app_settings.product_shape_display().chord_tolerance);
    }

    /// 面の表示の許容誤差 `chord_tolerance` の表示用の三角形の作成を、別のスレッドで始める
    fn start_shading_preparation(&mut self, chord_tolerance: f64) {
        self.shading_preparation = Some(RunningShadingPreparation {
            preparation: self
                .document
                .start_shading_mesh_preparation(chord_tolerance),
            chord_tolerance,
            started: Instant::now(),
        });
    }

    /// 面の表示の許容誤差の設定が、文書の値と違い、その値の三角形を作ってもいないか（設定の値に合わせる処理が
    /// 残っているか）
    pub(super) fn face_chord_tolerance_pending(&self) -> bool {
        let target = self.app_settings.product_shape_display().chord_tolerance;
        let preparing = self
            .shading_preparation
            .as_ref()
            .map(|running| running.chord_tolerance);
        target != self.document.display_settings().chord_tolerance && preparing != Some(target)
    }

    /// 面の表示の許容誤差を変えて、三角形を作り直しているか
    pub(super) fn face_chord_tolerance_preparing(&self) -> bool {
        self.shading_preparation.as_ref().is_some_and(|running| {
            running.chord_tolerance != self.document.display_settings().chord_tolerance
        })
    }

    /// シェーディングを消してある間に、文書の面の表示の許容誤差を設定の値にする（前の値の三角形は放し、文書に三角形を
    /// 作らないようにさせる。次にシェーディングを出すときに、新しい値で作る。シェーディングを出す前の三角形を作って
    /// いれば、新しい値で作り直す。製品形状を描く前に呼ぶ）
    pub(super) fn apply_face_chord_tolerance_without_shading(&mut self) {
        if self.app_settings.product_shape_display().shading || !self.face_chord_tolerance_pending()
        {
            return;
        }
        // 面の値をここで合わせるので、作り直しの取り消しで戻す値は要らない
        self.graphics_before_apply = None;
        let preparing = self.shading_preparation.take().map(|running| {
            running.preparation.request_cancel();
            self.document
                .release_display_meshes(running.chord_tolerance);
        });
        let target = self.app_settings.product_shape_display().chord_tolerance;
        let mut display = self.document.display_settings();
        self.document
            .release_display_meshes(display.chord_tolerance);
        display.chord_tolerance = target;
        display.shading = false;
        self.document.set_display_settings(display);
        if preparing.is_some() {
            self.start_shading_preparation(target);
        }
    }

    /// シェーディングを出している間に、設定の面の表示の許容誤差の三角形を、別のスレッドで作り始める（作り終えるまで、
    /// 前の三角形のまま表示する。別の値で作っていれば、それを取り消して作り直す）
    pub(super) fn start_face_chord_tolerance_preparation(&mut self) {
        if !self.app_settings.product_shape_display().shading {
            return;
        }
        let target = self.app_settings.product_shape_display().chord_tolerance;
        if let Some(running) = self
            .shading_preparation
            .take_if(|running| running.chord_tolerance != target)
        {
            running.preparation.request_cancel();
            self.release_cancelled_shading_meshes(running.chord_tolerance);
        }
        // 前の値に戻したなら、作っていた三角形を取り消すだけにする
        if self.face_chord_tolerance_pending() {
            self.start_shading_preparation(target);
        }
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
            self.start_shading_preparation(running.chord_tolerance);
        }
    }

    /// シェーディングの三角形の作成を取り消す（空間モデルを入れ替えるとき。止まるのを待たない）
    pub(super) fn discard_shading_preparation(&mut self) {
        if let Some(running) = self.shading_preparation.take() {
            running.preparation.request_cancel();
        }
        self.graphics_before_apply = None;
    }

    /// 別のスレッドで作っていたシェーディングの三角形を作り終えていれば、シェーディングを出して描き直す。面の表示の
    /// 許容誤差を変えて作っていたなら、前の値の三角形を放して差し替える（取り消したときは、前の表示のままにし、変えた
    /// 面の表示の許容誤差の設定を前の値に戻す。作っている間に別の値を適用していたら、作った三角形は使わない。形状を
    /// 読み込んでいる間は受け取らず、読み込んだ形状を加えた後に作り直した三角形を待つ）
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
            self.release_cancelled_shading_meshes(running.chord_tolerance);
            self.restore_graphics_settings_before_apply();
            tracing::info!(elapsed_ms, "shading preparation cancelled");
            return;
        }
        let shown = self.document.display_settings().chord_tolerance;
        if running.chord_tolerance != shown
            && running.chord_tolerance != self.app_settings.product_shape_display().chord_tolerance
        {
            // 作っている間に別の値を適用したので、古い値の三角形は使わない。新しい値で作り直す間は、取り消したときに
            // 戻す値を残す
            self.release_cancelled_shading_meshes(running.chord_tolerance);
            if !self.face_chord_tolerance_pending() {
                self.graphics_before_apply = None;
            }
            tracing::info!(elapsed_ms, "shading preparation superseded");
            return;
        }
        // 別の値の作り直しを後に回していれば、取り消したときに戻す値を残す
        if running.chord_tolerance == self.app_settings.product_shape_display().chord_tolerance {
            self.graphics_before_apply = None;
        }
        let mut display = self.document.display_settings();
        if display.chord_tolerance != running.chord_tolerance {
            self.document
                .release_display_meshes(display.chord_tolerance);
            display.chord_tolerance = running.chord_tolerance;
        }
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

    /// 面の表示の許容誤差の設定を、文書の値（表示している三角形の値）に戻し、一緒に適用した稜線の表示の許容誤差と
    /// ツールパスの曲線の細かさも、適用する前の値に戻す（変えた値の三角形の作成を取り消したとき）
    fn restore_graphics_settings_before_apply(&mut self) {
        let before = self.graphics_before_apply.take();
        let shown = self.document.display_settings().chord_tolerance;
        let mut display = self.app_settings.product_shape_display();
        if display.chord_tolerance == shown && before.is_none() {
            return;
        }
        display.chord_tolerance = shown;
        let curve_changed = before.is_some_and(|before| {
            before.curve != self.app_settings.toolpath_curve_discretization()
        });
        if let Some(before) = before {
            display.edge_chord_tolerance = before.edge_chord_tolerance;
            self.app_settings
                .set_toolpath_curve_discretization(before.curve);
            self.toolpath_visualization_settings.curve_discretization = before.curve;
        }
        self.app_settings.set_product_shape_display(display);
        self.save_app_settings();
        // 戻した稜線の表示の許容誤差とツールパスの曲線の細かさで、線を描き直す
        self.apply_display_tolerances();
        if curve_changed {
            self.redraw_cutting_animation();
        }
    }

    /// 画面の下の行に出す、シェーディングの三角形を作る進み具合（作っていなければ `None`。面の表示の許容誤差を変えて
    /// 作っているときは、作り直していることを出す）
    pub(super) fn shading_progress(&self) -> Option<ProgressLine> {
        let running = self.shading_preparation.as_ref()?;
        let key = if running.chord_tolerance == self.document.display_settings().chord_tolerance {
            "progress.shading"
        } else {
            "progress.face_tolerance"
        };
        Some(ProgressLine {
            text: resolve_help_text(self.ui_locale, key, &[]),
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

    /// 文書を入れ替える処理を始める前に、シェーディングの三角形の作成を止めて、作っていた三角形を放す（止まるのを
    /// 待たない。利用者の取り消しではないため、適用した値は戻さない。入れ替えを取り消した・できなかったときに面の
    /// 作り直しを始め直すなら、その取り消しで戻す値を残す）
    pub(super) fn stop_shading_preparation_before_document_change(&mut self) {
        if let Some(running) = self.shading_preparation.take() {
            running.preparation.request_cancel();
            self.release_cancelled_shading_meshes(running.chord_tolerance);
        }
        if !self.face_chord_tolerance_pending() {
            self.graphics_before_apply = None;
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
