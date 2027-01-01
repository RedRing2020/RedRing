use viewmodel::message_catalog::{
    TableMessageCatalog, UiLocale, UiMessage, UiMessageArg, resolve_message,
};

const SETTINGS_PANEL_TEMPLATE_JA: &[(&str, &str)] = &[
    ("settings.window.title", "設定"),
    ("settings.intro", "カテゴリごとに設定を確認・調整します。"),
    ("settings.tab.display", "表示"),
    ("settings.tab.graphics", "グラフィックス"),
    ("settings.tab.tool", "工具"),
    ("settings.tab.file", "ファイル"),
    ("settings.tab.debug", "デバッグ"),
    ("settings.header.step_import", "STEP の読み込み"),
    (
        "settings.step_tolerance.intro",
        "形状のないモデルに読み込むとき、ファイルの許容誤差がモデルの許容誤差より大きい場合の、モデルの許容誤差",
    ),
    (
        "settings.step_tolerance.match",
        "ファイルの許容誤差に合わせる",
    ),
    (
        "settings.step_tolerance.ask",
        "読み込みの途中で、合わせるかを聞く",
    ),
    (
        "settings.debug.intro",
        "開発用の確認の表示です。押すと今の表示を置き換えます。",
    ),
    ("settings.debug.header.view", "表示"),
    ("settings.debug.main_view", "通常の表示に戻す"),
    ("settings.debug.header.shapes", "形状"),
    ("settings.debug.line", "線分"),
    ("settings.debug.circle", "円"),
    ("settings.debug.arc", "円弧"),
    ("settings.debug.triangle", "三角形"),
    (
        "settings.debug.header.inverse_offset_shape",
        "逆オフセット形状",
    ),
    (
        "settings.debug.inverse_offset_shape",
        "表示（製品形状と計算条件の工具）",
    ),
    (
        "settings.current_animation",
        "表示中の切削シミュレーション: ジョブ {label}",
    ),
    ("settings.apply", "設定を反映"),
    (
        "settings.no_active_animation",
        "切削シミュレーションが取り込まれていません。変更は次の取り込みから反映されます。",
    ),
    ("settings.header.frame_step", "コマ送り（k / j キー）"),
    (
        "settings.frame_step.distance",
        "コマ送りの移動量（経路に沿った距離）",
    ),
    ("settings.frame_step.reset", "初期値に戻す（{distance} mm）"),
    (
        "settings.frame_step.reset_on_import",
        "取り込むたびに、ツールパスの全長の 1/100 に戻します。1 コマより短い場合は 1 コマ移ります。",
    ),
    ("settings.header.product_shape_display", "製品形状の表示"),
    (
        "settings.product_shape_display.face",
        "面の表示の許容誤差（面と三角形の離れ）",
    ),
    (
        "settings.product_shape_display.edge",
        "稜線の表示の許容誤差（稜線と線の離れ）",
    ),
    ("settings.part_lines.edges", "稜線を表示する"),
    (
        "settings.part_lines.face_lines",
        "面上線（面の範囲の中央の U・V 方向の線）を表示する",
    ),
    ("settings.part_lines.pattern", "面上線の線の種類"),
    ("settings.part_lines.pattern.solid", "実線"),
    ("settings.part_lines.pattern.dashed", "破線"),
    ("settings.part_lines.pattern.dash_dot", "一点鎖線"),
    ("settings.shading_off.intro", "シェーディングを消すとき"),
    (
        "settings.shading_off.hide",
        "シェーディング非表示（速さ優先。面の三角形を残し、すぐに表示し直せます）",
    ),
    (
        "settings.shading_off.release",
        "シェーディング OFF（メモリ優先。面の三角形を放し、表示し直すときに作り直します）",
    ),
    ("settings.header.view_controls", "View 操作設定"),
    (
        "settings.view.controls_summary",
        "rotate={rotate}, arcball={arcball}, pan={pan}",
    ),
    (
        "settings.view.zoom_summary",
        "zoom_drag={zoom_drag}, zoom_wheel={zoom_wheel}, pixel_to_line={pixel_to_line}",
    ),
    ("settings.header.snapshot_overlay", "Snapshot Overlay 設定"),
    (
        "settings.snapshot_overlay.block_count",
        "block_count={count}",
    ),
    (
        "settings.snapshot_overlay.track",
        "track=({r}, {g}, {b}, {a})",
    ),
    (
        "settings.snapshot_overlay.done",
        "done=({r}, {g}, {b}, {a})",
    ),
    ("settings.header.snapshot_shading", "切削アニメーションの色"),
    (
        "settings.snapshot_shading.apply",
        "「設定を反映」で表示に反映します",
    ),
    ("settings.snapshot_shading.work", "素材（透明度を含む）"),
    ("settings.snapshot_shading.tool", "工具の線"),
    (
        "settings.snapshot_shading.deviations",
        "最後の時点の素材の面を、製品形状との比較で色分けする",
    ),
    ("settings.snapshot_shading.gouge", "削り込み"),
    ("settings.snapshot_shading.within", "トレランスの中"),
    ("settings.snapshot_shading.uncut", "削り残し"),
    ("settings.header.tool_wireframe", "Tool Wireframe 設定"),
    (
        "settings.tool.manual_apply",
        "このタブの設定は手動で反映します",
    ),
    ("settings.tool.flat_circle_divisions", "flat 円周分割"),
    ("settings.tool.ball_circle_divisions", "ball 円周分割"),
    ("settings.tool.ball_latitudes", "ball 半球緯線分割"),
    ("settings.tool.ball_meridians", "ball 半球経線本数"),
    (
        "settings.graphics.intro",
        "表示の細かさを、この PC の性能に合わせて選びます。CAM の計算には使いません。",
    ),
    ("settings.header.graphics_preset", "全体の段階"),
    ("settings.graphics_preset.performance", "パフォーマンス"),
    ("settings.graphics_preset.standard", "標準"),
    ("settings.graphics_preset.quality", "品質"),
    ("settings.graphics_preset.custom", "カスタム"),
    (
        "settings.graphics_preset.intro",
        "段階を選ぶと、製品形状の面と稜線の細かさと、ツールパスの曲線の細かさの値が、下の欄に入ります。欄の値を個別に変えると、カスタムになります。「適用」を押すと、値を効かせます（面の値を変えたときは、開いているモデルの面の三角形を作り直し、作り終えるまで前の表示のままです）。",
    ),
    (
        "settings.toolpath.chord_tolerance",
        "ツールパスの曲線の弦誤差",
    ),
    ("settings.toolpath.max_angle", "ツールパスの曲線の最大角度"),
    (
        "settings.toolpath.divisions",
        "ツールパスの曲線の分割数（最小〜最大）",
    ),
    ("settings.graphics.apply", "適用"),
    ("settings.graphics.revert", "元に戻す"),
    (
        "settings.graphics.unapplied",
        "適用していない変更があります",
    ),
];

const SETTINGS_PANEL_TEMPLATE_EN: &[(&str, &str)] = &[
    ("settings.window.title", "Settings"),
    ("settings.intro", "Review and adjust settings by category."),
    ("settings.tab.display", "Display"),
    ("settings.tab.graphics", "Graphics"),
    ("settings.tab.tool", "Tool"),
    ("settings.tab.file", "File"),
    ("settings.tab.debug", "Debug"),
    ("settings.header.step_import", "STEP loading"),
    (
        "settings.step_tolerance.intro",
        "The model tolerance when the file tolerance is larger than it, for a model without shapes",
    ),
    ("settings.step_tolerance.match", "Match the file tolerance"),
    (
        "settings.step_tolerance.ask",
        "Ask whether to match it during the loading",
    ),
    (
        "settings.debug.intro",
        "Development views. Each button replaces the current view.",
    ),
    ("settings.debug.header.view", "View"),
    ("settings.debug.main_view", "Back to the normal view"),
    ("settings.debug.header.shapes", "Shapes"),
    ("settings.debug.line", "Line segment"),
    ("settings.debug.circle", "Circle"),
    ("settings.debug.arc", "Arc"),
    ("settings.debug.triangle", "Triangle"),
    (
        "settings.debug.header.inverse_offset_shape",
        "Inverse Offset Shape",
    ),
    (
        "settings.debug.inverse_offset_shape",
        "Show (product shape and the tool of the conditions)",
    ),
    (
        "settings.current_animation",
        "Displayed cutting simulation: job {label}",
    ),
    ("settings.apply", "Apply Settings"),
    (
        "settings.no_active_animation",
        "No cutting simulation is imported. Changes will be applied the next time one is imported.",
    ),
    ("settings.header.frame_step", "Frame Step (k / j keys)"),
    (
        "settings.frame_step.distance",
        "Frame step distance (along the path)",
    ),
    (
        "settings.frame_step.reset",
        "Reset to the initial value ({distance} mm)",
    ),
    (
        "settings.frame_step.reset_on_import",
        "Reset to 1/100 of the toolpath length on each import. Moves at least one frame.",
    ),
    (
        "settings.header.product_shape_display",
        "Product Shape Display",
    ),
    (
        "settings.product_shape_display.face",
        "Face display tolerance (faces to triangles)",
    ),
    (
        "settings.product_shape_display.edge",
        "Edge display tolerance (edges to lines)",
    ),
    ("settings.part_lines.edges", "Show edges"),
    (
        "settings.part_lines.face_lines",
        "Show face lines (U and V lines through the middle of each face)",
    ),
    ("settings.part_lines.pattern", "Face line type"),
    ("settings.part_lines.pattern.solid", "Solid"),
    ("settings.part_lines.pattern.dashed", "Dashed"),
    ("settings.part_lines.pattern.dash_dot", "Dash-dot"),
    ("settings.shading_off.intro", "When shading is turned off"),
    (
        "settings.shading_off.hide",
        "Hide shading (speed first: keeps the face triangles so shading comes back at once)",
    ),
    (
        "settings.shading_off.release",
        "Shading off (memory first: frees the face triangles and makes them again when shading comes back)",
    ),
    ("settings.header.view_controls", "View Controls"),
    (
        "settings.view.controls_summary",
        "rotate={rotate}, arcball={arcball}, pan={pan}",
    ),
    (
        "settings.view.zoom_summary",
        "zoom_drag={zoom_drag}, zoom_wheel={zoom_wheel}, pixel_to_line={pixel_to_line}",
    ),
    ("settings.header.snapshot_overlay", "Snapshot Overlay"),
    (
        "settings.snapshot_overlay.block_count",
        "block_count={count}",
    ),
    (
        "settings.snapshot_overlay.track",
        "track=({r}, {g}, {b}, {a})",
    ),
    (
        "settings.snapshot_overlay.done",
        "done=({r}, {g}, {b}, {a})",
    ),
    (
        "settings.header.snapshot_shading",
        "Cutting Animation Colors",
    ),
    (
        "settings.snapshot_shading.apply",
        "Applied to the display with \"Apply Settings\".",
    ),
    ("settings.snapshot_shading.work", "stock (with opacity)"),
    ("settings.snapshot_shading.tool", "tool lines"),
    (
        "settings.snapshot_shading.deviations",
        "Color the stock at the last frame by comparison with the product shape",
    ),
    ("settings.snapshot_shading.gouge", "gouge"),
    ("settings.snapshot_shading.within", "within tolerance"),
    ("settings.snapshot_shading.uncut", "uncut"),
    ("settings.header.tool_wireframe", "Tool Wireframe"),
    (
        "settings.tool.manual_apply",
        "Changes on this tab are applied manually.",
    ),
    (
        "settings.tool.flat_circle_divisions",
        "flat circle divisions",
    ),
    (
        "settings.tool.ball_circle_divisions",
        "ball circle divisions",
    ),
    (
        "settings.tool.ball_latitudes",
        "ball hemisphere latitude divisions",
    ),
    (
        "settings.tool.ball_meridians",
        "ball hemisphere meridian count",
    ),
    (
        "settings.graphics.intro",
        "Choose how finely shapes are drawn to suit this PC. These settings are not used in CAM calculations.",
    ),
    ("settings.header.graphics_preset", "Overall Level"),
    ("settings.graphics_preset.performance", "Performance"),
    ("settings.graphics_preset.standard", "Standard"),
    ("settings.graphics_preset.quality", "Quality"),
    ("settings.graphics_preset.custom", "Custom"),
    (
        "settings.graphics_preset.intro",
        "Choosing a level puts its values for the fineness of product shape faces and edges and of toolpath curves into the fields below. Changing a field makes it Custom. Apply puts the values into effect (when the face value changes, the face triangles of the open model are rebuilt, and the current display stays until they are ready).",
    ),
    (
        "settings.toolpath.chord_tolerance",
        "Toolpath curve chord tolerance",
    ),
    ("settings.toolpath.max_angle", "Toolpath curve max angle"),
    (
        "settings.toolpath.divisions",
        "Toolpath curve divisions (min to max)",
    ),
    ("settings.graphics.apply", "Apply"),
    ("settings.graphics.revert", "Revert"),
    (
        "settings.graphics.unapplied",
        "There are changes not applied yet",
    ),
];

pub const SETTINGS_PANEL_MESSAGE_CATALOG: TableMessageCatalog = TableMessageCatalog::new(
    SETTINGS_PANEL_TEMPLATE_JA,
    SETTINGS_PANEL_TEMPLATE_EN,
    "__missing__",
    "__missing__",
);

pub fn resolve_settings_panel_text(locale: UiLocale, key: &str) -> String {
    resolve_settings_panel_text_with_args(locale, key, &[])
}

pub fn resolve_settings_panel_text_with_args(
    locale: UiLocale,
    key: &str,
    args: &[(&str, String)],
) -> String {
    let message = UiMessage {
        key: key.to_string(),
        args: args
            .iter()
            .map(|(name, value)| UiMessageArg {
                name: (*name).to_string(),
                value: value.clone(),
            })
            .collect(),
    };

    resolve_message(&SETTINGS_PANEL_MESSAGE_CATALOG, locale, &message)
}

#[cfg(test)]
mod tests {
    use super::{resolve_settings_panel_text, resolve_settings_panel_text_with_args};
    use viewmodel::message_catalog::UiLocale;

    #[test]
    fn resolves_settings_panel_text_for_ja_and_en() {
        assert_eq!(
            resolve_settings_panel_text(UiLocale::Ja, "settings.window.title"),
            "設定"
        );
        assert_eq!(
            resolve_settings_panel_text(UiLocale::En, "settings.window.title"),
            "Settings"
        );
    }

    #[test]
    fn resolves_settings_panel_text_with_args() {
        let ja = resolve_settings_panel_text_with_args(
            UiLocale::Ja,
            "settings.current_animation",
            &[("label", "2".to_string())],
        );
        let en = resolve_settings_panel_text_with_args(
            UiLocale::En,
            "settings.current_animation",
            &[("label", "2".to_string())],
        );

        assert_eq!(ja, "表示中の切削シミュレーション: ジョブ 2");
        assert_eq!(en, "Displayed cutting simulation: job 2");
    }
}
