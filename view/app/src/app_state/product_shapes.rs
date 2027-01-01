//! AppState の製品形状の取り込みと表示を扱うモジュール。

use super::AppState;
use super::cutting_simulation::line_vertices;
use render::mesh_list::{MeshListPart, PlacedMeshListItem, PlacedMeshesResult};
use render::vertex_3d::convert_vertex_data_to_mesh_vertices;
use stage::MeshStage;
use viewmodel::product_shape_converter::{ProductShapeMeshes, ProductShapePlacement};

/// 製品形状の部品を 1 つずつ作ってメッシュステージに置き（作った部品の配列は、GPU に置いたらすぐに放す）、キー
/// （エンティティの順の番号）と配置のメッシュを加える。`bounds` があれば、部品を持っている間に、その部品の配置ごとの
/// 表示の座標の範囲（最小と最大の位置）を足して、置けたかを返す（置けないメッシュは描かず、置けない線は、その線だけを
/// 描かない）
pub(super) fn add_product_shapes(
    mesh_stage: &mut MeshStage,
    device: &wgpu::Device,
    meshes: &ProductShapeMeshes<'_>,
    mut bounds: Option<&mut Vec<[f32; 3]>>,
) -> PlacedMeshesResult {
    let mut part_placements: Vec<Vec<&ProductShapePlacement>> = Vec::new();
    for placement in &meshes.placements {
        if part_placements.len() <= placement.part {
            part_placements.resize_with(placement.part + 1, Vec::new);
        }
        part_placements[placement.part].push(placement);
    }
    let parts = meshes.parts().enumerate().map(|(index, part)| {
        if let Some(bounds) = bounds.as_deref_mut() {
            for placement in part_placements.get(index).into_iter().flatten() {
                bounds.extend(
                    position_range(part.placed_positions(placement))
                        .into_iter()
                        .flatten(),
                );
            }
        }
        MeshListPart {
            vertices: convert_vertex_data_to_mesh_vertices(&part.vertices),
            indices: part.indices,
            edge_points: part.edges.points,
            edge_starts: part.edges.starts,
            face_line_points: part.face_lines.points,
            face_line_starts: part.face_lines.starts,
        }
    });
    let items = meshes
        .placements
        .iter()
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
    mesh_stage.add_placed_mesh_list(device, parts, items)
}

/// 位置 `positions` の範囲の、最小と最大の位置（位置がなければ `None`）
fn position_range(positions: impl Iterator<Item = [f32; 3]>) -> Option<[[f32; 3]; 2]> {
    positions.fold(None, |range, position| {
        let [low, high] = range.unwrap_or([position; 2]);
        Some([
            [0, 1, 2].map(|axis| low[axis].min(position[axis])),
            [0, 1, 2].map(|axis| high[axis].max(position[axis])),
        ])
    })
}

impl AppState {
    /// 今の製品形状の表示を、設定の面と稜線の表示の許容誤差に合わせる。稜線の線が設定の値で作ったものでないか、
    /// シェーディングを消してある間に面の値を変えたなら、描き直す。シェーディングを出している間に面の値を変えたなら、
    /// 新しい値の三角形を別のスレッドで作り始める（切削アニメーションを出している間と、モデルを開く・新しく読み込む
    /// 間は合わせず、製品形状を出すとき・その処理を終えたときに合わせる。カメラは動かさない）
    pub(super) fn apply_display_tolerances(&mut self) {
        if self.cutting_animation.is_some() || !self.product_tree_editable() {
            return;
        }
        let display = self.app_settings.product_shape_display();
        let edge_changed = self.drawn_edge_chord_tolerance != display.edge_chord_tolerance;
        let face_changed_without_shading = !display.shading && self.face_chord_tolerance_pending();
        if edge_changed || face_changed_without_shading {
            self.rebuild_product_shape_stage();
        } else {
            self.start_face_chord_tolerance_preparation();
        }
    }

    /// 形状を取り込んだ後に、計算の条件を確かめ直し、取り込んだこと `notice` を出して、製品形状を表示する
    pub(super) fn show_imported_shapes(&mut self, notice: crate::help_ui::Notice) {
        self.invalidate_conditions();
        // 加工の対象が変わり、工程の改訂が進むため、前の条件の計算を取り消す（取り込んだことを画面の下の行に残すため、
        // 取り込んだことは取り消した後に出す）
        self.cancel_superseded_jobs();
        self.set_notice(notice);
        self.after_visible_shells_change();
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
        if !self.product_tree_editable() {
            return;
        }
        let display = self.document.display_settings();
        self.before_visible_shells_change();
        if !self.document.set_tree_item_visible(&item, visible) {
            self.document.set_display_settings(display);
            return;
        }
        self.after_visible_shells_change();
        self.product_tree_rows = None;
        if self.cutting_animation.is_none() {
            self.rebuild_product_shape_stage();
        }
    }

    /// 製品形状を、カメラを動かさずに描き直す（デバッグ表示は、前の製品形状のものなので、通常の表示に戻してから
    /// 描き直す）
    pub(super) fn rebuild_product_shape_stage(&mut self) {
        self.restore_main_view();
        self.build_product_shape_stage(false);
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
        let editable = self.product_tree_editable();
        if editable {
            self.apply_face_chord_tolerance_without_shading();
        }
        // 稜線の線は、設定の最新の許容誤差で作る（シェーディングを出している間は、面の許容誤差は、作ってある三角形の
        // 値のままにし、設定の値の三角形は描いた後に別のスレッドで作る）
        let mut display = self.document.display_settings();
        display.edge_chord_tolerance = self
            .app_settings
            .product_shape_display()
            .edge_chord_tolerance;
        self.document.set_display_settings(display);
        self.drawn_edge_chord_tolerance = display.edge_chord_tolerance;
        let mut mesh_stage = Box::new(MeshStage::new(
            &self.graphic.device,
            self.graphic.config.format,
        ));
        // 頂点の位置を写さずに、部品を置きながら、配置ごとの範囲だけを集める
        let mut bounds = fit_camera.then(Vec::new);
        let placed = add_product_shapes(
            &mut mesh_stage,
            &self.graphic.device,
            &self.document.visible_meshes(),
            bounds.as_mut(),
        );
        let fit = bounds.map(Self::build_camera_fit);
        self.configure_part_lines(&mut mesh_stage);
        self.report_not_drawn(placed.meshes, crate::help_ui::Notice::ShapesNotDrawn);
        self.report_not_drawn(placed.lines, crate::help_ui::Notice::LinesNotDrawn);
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
        if editable {
            self.start_face_chord_tolerance_preparation();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::position_range;

    #[test]
    fn the_range_of_positions_is_their_smallest_and_largest_coordinates() {
        // 軸ごとの最小と最大が、それぞれ別の点にある
        const SMALLEST_X_Z_LARGEST_Y: [f32; 3] = [-1.0, 4.0, 0.0];
        const LARGEST_X_SMALLEST_Y: [f32; 3] = [1.0, -2.0, 3.0];
        const LARGEST_Z: [f32; 3] = [0.5, 0.0, 5.0];
        const LOWEST: [f32; 3] = [-1.0, -2.0, 0.0];
        const HIGHEST: [f32; 3] = [1.0, 4.0, 5.0];

        let positions = [LARGEST_X_SMALLEST_Y, SMALLEST_X_Z_LARGEST_Y, LARGEST_Z];
        assert_eq!(
            position_range(positions.into_iter()),
            Some([LOWEST, HIGHEST])
        );
        assert_eq!(position_range(std::iter::empty()), None);
    }
}
