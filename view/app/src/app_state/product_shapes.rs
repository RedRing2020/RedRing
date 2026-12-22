//! AppState の製品形状の取り込みと表示を扱うモジュール。

use super::AppState;
use super::cutting_simulation::line_vertices;
use render::mesh_list::{MeshListPart, PlacedMeshListItem};
use render::vertex_3d::convert_vertex_data_to_mesh_vertices;
use stage::MeshStage;
use viewmodel::product_shape_converter::ProductShapeMeshes;

/// 製品形状の描画用の三角形を、メッシュステージに置く部品の三角形と、キー（エンティティの順の番号）と配置のメッシュに
/// する
pub(super) fn product_mesh_list(
    meshes: ProductShapeMeshes,
) -> (Vec<MeshListPart>, Vec<(u64, PlacedMeshListItem)>) {
    let parts = meshes
        .parts
        .into_iter()
        .map(|part| MeshListPart {
            vertices: convert_vertex_data_to_mesh_vertices(&part.vertices),
            indices: part.indices,
            edge_points: part.edges.points,
            edge_starts: part.edges.starts,
        })
        .collect();
    let placements = meshes
        .placements
        .into_iter()
        .enumerate()
        .map(|(index, placement)| {
            let item = PlacedMeshListItem {
                part: placement.part,
                placement: placement.placement,
                color: placement.color,
            };
            (index as u64, item)
        })
        .collect();
    (parts, placements)
}

impl AppState {
    /// メッシュステージ `stage` の製品形状の稜線の線を、今の表示の切り替えと、文書の面と稜線の表示の許容誤差の和
    /// （稜線をカメラの側へ寄せる距離）で描くようにする
    pub(super) fn configure_edges(&self, stage: &mut MeshStage) {
        let display = self.document.display_settings();
        stage.set_edges_visible(self.edges_visible);
        stage.set_edge_depth_offset(
            &self.graphic.queue,
            (display.chord_tolerance + display.edge_chord_tolerance) as f32,
        );
    }

    /// 製品形状の稜線の線の表示を切り替える
    pub fn toggle_edges(&mut self) {
        self.edges_visible = !self.edges_visible;
        let visible = self.edges_visible;
        if let Some(stage) = self.main_mesh_stage() {
            stage.set_edges_visible(visible);
        }
        tracing::info!("Edge lines {}", if visible { "shown" } else { "hidden" });
    }

    /// 今の製品形状の表示の稜線の線が、設定の稜線の表示の許容誤差で作ったものでなければ、描き直す（切削
    /// アニメーションを出している間と、モデルを開く・新しく読み込む間は描き直さず、製品形状を出すとき・その処理を
    /// 終えたときに反映する。カメラは動かさない）
    pub(super) fn apply_edge_chord_tolerance(&mut self) {
        let edge_chord_tolerance = self
            .app_settings
            .product_shape_display()
            .edge_chord_tolerance;
        if self.drawn_edge_chord_tolerance != edge_chord_tolerance
            && self.cutting_animation.is_none()
            && self.product_tree_editable()
        {
            self.rebuild_product_shape_stage();
        }
    }

    /// 形状を取り込んだ後に、計算の条件を確かめ直し、取り込んだこと `notice` を出して、製品形状を表示する
    pub(super) fn show_imported_shapes(&mut self, notice: crate::help_ui::Notice) {
        self.invalidate_conditions();
        // 加工の対象が変わり、工程の改訂が進むため、前の条件の計算を取り消す（取り込んだことを画面の下の行に残すため、
        // 取り込んだことは取り消した後に出す）
        self.cancel_superseded_jobs();
        self.set_notice(notice);
        self.show_product_shapes();
    }

    /// 表示中の製品形状をメッシュステージに描き、全体が見えるようにカメラを合わせる
    pub(super) fn show_product_shapes(&mut self) {
        self.build_product_shape_stage(true);
    }

    /// 選んだ加工工程に合わせて表示する。取り込んだ切削アニメーションの工程を選んでいればそのまま出し、ほかの工程を
    /// 選んだら、切削アニメーションを閉じて（結果は大きいため、持ち続けない）、製品形状とその工程の CL の線を出す
    /// （カメラは動かさない）
    pub(super) fn show_selected_operation(&mut self) {
        let animation_of_selected = self.cutting_animation.is_some()
            && self.imported_operation == Some(self.document.selected_operation());
        if animation_of_selected {
            return;
        }
        if self.cutting_animation.is_some() {
            self.close_cutting_animation();
        } else {
            self.refresh_operation_toolpath_lines();
        }
    }

    /// 切削アニメーションを閉じて、製品形状と選んだ加工工程の CL の線を出す（カメラは動かさない）
    pub(super) fn close_cutting_animation(&mut self) {
        // デバッグ表示は取り込んだ切削アニメーションのものなので、通常の表示に戻してから閉じる
        self.restore_main_view();
        self.build_product_shape_stage(false);
    }

    /// 切削アニメーションを出していないときに、選んだ加工工程の空間モデルの CL の線を描き直す。CL の線は、加工手順を
    /// 開いている間だけ出す（閉じている・CL を取り込んでいなければ、線を消して放す）
    pub(super) fn refresh_operation_toolpath_lines(&mut self) {
        if self.cutting_animation.is_some() {
            return;
        }
        let shown = self.machining_sequence_open;
        self.drawn_toolpath_state = Some((
            self.document.selected_operation(),
            self.document.imported_toolpath_state(),
            shown,
        ));
        let wireframe = if shown {
            self.document
                .selected_toolpath_wireframe(&self.toolpath_visualization_settings)
        } else {
            None
        };
        let lines = wireframe
            .map(|vertices| line_vertices(&vertices, None))
            .unwrap_or_default();
        let visible = self.toolpath_lines_visible;
        let device = self.graphic.device.clone();
        if let Some(mesh_stage) = self.main_mesh_stage() {
            mesh_stage.set_overlay_toolpath_visible(visible);
            let lines = mesh_stage.set_overlay_toolpath_line_data(&device, &lines);
            self.report_not_drawn(lines, crate::help_ui::Notice::LinesNotDrawn);
        }
    }

    /// 製品構造の行の表示・非表示を変えられるか（モデルファイルを開いている間・新規読み込みの間は、開き終える・読み
    /// 終えると今の文書を入れ替えるため、変えられない）
    pub(super) fn product_tree_editable(&self) -> bool {
        self.model_open.is_none() && !self.new_model_import_running()
    }

    /// 製品構造のウィンドウを開いていて、木の行を作っていなければ作る
    pub(super) fn prepare_product_tree_rows(&mut self) {
        if self.product_tree_open && self.product_tree_rows.is_none() {
            self.product_tree_rows = Some(self.document.product_tree());
        }
    }

    /// 製品構造のウィンドウの開閉 `open` と、表示・非表示を切り替える行 `request` を受け取る。表示が変われば、製品
    /// 形状を描き直す（デバッグ表示は閉じる。切削アニメーションを出している間は描き直さず、製品形状を出すときに
    /// 反映する。カメラは動かさない）
    pub(super) fn apply_product_tree_state(
        &mut self,
        open: bool,
        request: Option<(viewmodel::space_model_document::ProductTreeItem, bool)>,
    ) {
        self.product_tree_open = open;
        if !open {
            self.product_tree_rows = None;
        }
        let Some((item, visible)) = request else {
            return;
        };
        if !self.product_tree_editable() || !self.document.set_tree_item_visible(&item, visible) {
            return;
        }
        self.product_tree_rows = None;
        if self.cutting_animation.is_none() {
            self.rebuild_product_shape_stage();
        }
    }

    /// 製品形状を、カメラを動かさずに描き直す（デバッグ表示は、前の製品形状のものなので、通常の表示に戻してから
    /// 描き直す。ワイヤーフレームの表示は引き継ぐ）
    fn rebuild_product_shape_stage(&mut self) {
        self.restore_main_view();
        let wireframe = self
            .main_mesh_stage()
            .is_some_and(|stage| stage.is_wireframe());
        self.build_product_shape_stage(false);
        if let Some(stage) = self.main_mesh_stage()
            && stage.is_wireframe() != wireframe
        {
            stage.toggle_wireframe();
        }
    }

    /// 表示中の製品形状をメッシュステージに描く（`fit_camera` のときは、全体が見えるようにカメラを合わせる）。選んだ
    /// 加工工程の CL の線も描く
    fn build_product_shape_stage(&mut self, fit_camera: bool) {
        self.product_tree_rows = None;
        self.discard_main_view();
        self.cutting_animation = None;
        self.cutting_animation_job_id = None;
        self.imported_conditions = None;
        self.imported_operation = None;
        self.debug_snapshot.clear();
        // 稜線の線は、設定の最新の許容誤差で作る（面の許容誤差は、作ってある三角形の値のままにする）
        let mut display = self.document.display_settings();
        display.edge_chord_tolerance = self
            .app_settings
            .product_shape_display()
            .edge_chord_tolerance;
        self.document.set_display_settings(display);
        self.drawn_edge_chord_tolerance = display.edge_chord_tolerance;
        let meshes = self.document.visible_meshes();
        // 頂点の位置を写さずに、メッシュから直に範囲を求める
        let fit = fit_camera.then(|| Self::build_camera_fit(meshes.positions()));
        let (parts, placements) = product_mesh_list(meshes);

        let mut mesh_stage = Box::new(MeshStage::new(
            &self.graphic.device,
            self.graphic.config.format,
        ));
        let meshes = mesh_stage.add_placed_mesh_list(&self.graphic.device, parts, placements);
        self.configure_edges(&mut mesh_stage);
        self.report_not_drawn(meshes, crate::help_ui::Notice::ShapesNotDrawn);
        if let Some(fit) = fit {
            match fit {
                Some(fit) => self.apply_camera_fit(fit),
                // 表示する形状がなければ、前の形状に合わせ直さない
                None => self.camera_fit = None,
            }
        }
        self.renderer.set_stage(mesh_stage);
        self.refresh_operation_toolpath_lines();
        self.update_camera_uniforms();
    }
}
