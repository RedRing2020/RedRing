//! 製品構造のウィンドウ（「表示」→「製品構造」。設計: PRODUCT_STRUCTURE_DESIGN.md 7.2）
//!
//! 製品構造の木を、出現の道筋ごとの行に広げて出し、行ごとに表示・非表示を切り替える。切り替えはここでは行わず、
//! 要求として返す。

use crate::product_tree_messages::resolve_product_tree_text;
use egui::{Context, Id, Rect, ScrollArea, Window};
use viewmodel::message_catalog::UiLocale;
use viewmodel::space_model_document::{ProductTreeItem, ProductTreeRow};

/// ウィンドウの幅（点）
const WINDOW_WIDTH: f32 = 320.0;
/// 行の一覧の高さの上限（点）
const LIST_MAX_HEIGHT: f32 = 420.0;
/// 木の 1 段の字下げ（点）
const INDENT: f32 = 16.0;

/// ウィンドウの 1 フレームの状態
pub struct ProductTreeUiState<'a> {
    pub locale: UiLocale,
    /// ウィンドウを開いているか
    pub open: bool,
    /// 表示・非表示を変えられるか
    pub editable: bool,
    /// 製品構造の木の行
    pub rows: &'a [ProductTreeRow],
    /// 表示・非表示を切り替える行と、表示にするか
    pub requested: Option<(ProductTreeItem, bool)>,
}

impl ProductTreeUiState<'_> {
    fn text(&self, key: &str) -> String {
        resolve_product_tree_text(self.locale, key, &[])
    }

    fn text_with(&self, key: &str, args: &[(&str, String)]) -> String {
        resolve_product_tree_text(self.locale, key, args)
    }

    pub fn show(&mut self, ctx: &Context, area: Rect) {
        if !self.open {
            return;
        }
        let mut open = true;
        Window::new(self.text("product_tree.window.title"))
            .id(Id::unique("product_tree_window"))
            .default_pos(area.left_top() + egui::vec2(24.0, 24.0))
            .constrain_to(area)
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.set_width(WINDOW_WIDTH);
                if self.rows.is_empty() {
                    ui.weak(self.text("product_tree.empty"));
                    return;
                }
                let row_height = ui.spacing().interact_size.y;
                ScrollArea::vertical()
                    .max_height(LIST_MAX_HEIGHT)
                    .auto_shrink([false, true])
                    .show_rows(ui, row_height, self.rows.len(), |ui, range| {
                        for index in range {
                            self.show_row(ui, index);
                        }
                    });
            });
        self.open = open;
    }

    /// 行の名前（名前がなければ、行の種類の文言）
    fn row_label(&self, row: &ProductTreeRow) -> String {
        if !row.name.is_empty() {
            return row.name.clone();
        }
        let key = match row.item {
            ProductTreeItem::Face(_) => "product_tree.unnamed.face",
            ProductTreeItem::Shell(_) => "product_tree.unnamed.shell",
            ProductTreeItem::Occurrence(_) => "product_tree.unnamed.occurrence",
        };
        self.text(key)
    }

    fn show_row(&mut self, ui: &mut egui::Ui, index: usize) {
        let row = &self.rows[index];
        let label = self.row_label(row);
        let instances = (row.instances > 1).then(|| {
            let count = [
                ("index", row.instance.to_string()),
                ("count", row.instances.to_string()),
            ];
            (
                self.text_with("product_tree.instances", &count),
                self.text_with("product_tree.instances.hint", &count),
            )
        });
        let mut checked = !row.hidden;
        let mut toggled = false;
        ui.horizontal(|ui| {
            ui.add_space(INDENT * row.depth as f32);
            toggled = ui
                .add_enabled(self.editable, egui::Checkbox::without_text(&mut checked))
                .on_hover_text(self.text("product_tree.visible.hint"))
                .changed();
            // 名前は 1 行に収め（行の高さをそろえる）、収まらない分は、重ねたときに全文を出す。上の行を隠して見えない
            // 行は、薄く出す
            let text = egui::RichText::new(label);
            let text = if row.shown { text } else { text.weak() };
            ui.add(egui::Label::new(text).truncate());
            if let Some((mark, hint)) = instances {
                ui.weak(mark).on_hover_text(hint);
            }
        });
        if toggled {
            self.requested = Some((row.item.clone(), checked));
        }
    }
}
