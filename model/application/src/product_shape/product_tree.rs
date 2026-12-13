//! 製品構造の木の行と、出現の道筋ごとの表示・非表示（設計: PRODUCT_STRUCTURE_DESIGN.md 6 章・7.2）
//!
//! 木の行は、製品構造を出現の道筋ごとに広げる（同じ部品の定義を 2 か所に置けば、行も 2 つ）。表示・非表示は道筋
//! ごとに持ち、隠した道筋で始まる道筋の面をすべて隠す。同じ部品のほかの出現は隠さない。隠したかどうかは表示だけの
//! 属性で、加工の対象に影響しない。

use std::collections::HashSet;

use geo_entity::{EntityId, OccurrenceId};

use super::{EntityDisplayProperties, ProductShapeError, ProductShapeStore};

/// 製品構造の木の行が指すもの
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ProductTreeItem {
    /// ルートの形状の面単体
    Face(EntityId),
    /// ルートの形状のシェル
    Shell(EntityId),
    /// 出現の道筋（根の出現から）
    Occurrence(Vec<OccurrenceId>),
}

/// 製品構造の木の 1 行
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProductTreeRow {
    pub item: ProductTreeItem,
    /// 木の深さ（ルートの形状と根の出現は 0）
    pub depth: usize,
    /// 行の名前（出現の名前、なければ部品の定義の名前。ルートの形状は、エンティティの名前。どれもなければ空）
    pub name: String,
    /// 同じ部品の定義の出現が、木の中にいくつあるか（ルートの形状は 1）
    pub instances: usize,
    /// 同じ部品の定義の出現のうち、木の上から何番目か（1 から。ルートの形状は 1）
    pub instance: usize,
    /// この行を隠したか
    pub hidden: bool,
    /// 表示されているか（この行も、その上の行も隠していない）
    pub shown: bool,
}

impl ProductShapeStore {
    /// 製品構造の木の行（面単体、続けてルートの形状のシェル、続けて出現の道筋ごと。それぞれ加えた順で、道筋は根の
    /// 出現から深さ優先の順）
    pub fn tree_rows(&self) -> Vec<ProductTreeRow> {
        let root_row = |item, name: Option<&String>, visible: bool| ProductTreeRow {
            item,
            depth: 0,
            name: name.cloned().unwrap_or_default(),
            instances: 1,
            instance: 1,
            hidden: !visible,
            shown: visible,
        };
        let singles = self.entities.iter().map(|entity| {
            root_row(
                ProductTreeItem::Face(entity.id()),
                entity.0.metadata().name.as_ref(),
                entity.entity_visible(),
            )
        });
        let roots = self
            .shells
            .iter()
            .filter(|entity| entity.shell().placement.is_some())
            .map(|entity| {
                root_row(
                    ProductTreeItem::Shell(entity.id()),
                    entity.0.metadata().name.as_ref(),
                    entity.entity_visible(),
                )
            });
        let mut rows: Vec<ProductTreeRow> = singles.chain(roots).collect();

        let definitions = self.structure.definitions();
        let paths = self.structure.paths();
        let mut instances = vec![0_usize; definitions.len()];
        for placed in paths {
            instances[placed.definition] += 1;
        }
        let hidden: HashSet<&[OccurrenceId]> =
            self.hidden_paths.iter().map(Vec::as_slice).collect();
        let shown = self.shown_paths();
        let mut ordinals = vec![0_usize; definitions.len()];
        let mut index = 0;
        self.structure.walk(&mut |depth, occurrence| {
            let path = &paths[index].path;
            let name = if occurrence.name.is_empty() {
                &definitions[occurrence.definition].name
            } else {
                &occurrence.name
            };
            ordinals[occurrence.definition] += 1;
            rows.push(ProductTreeRow {
                item: ProductTreeItem::Occurrence(path.clone()),
                depth,
                name: name.clone(),
                instances: instances[occurrence.definition],
                instance: ordinals[occurrence.definition],
                hidden: hidden.contains(path.as_slice()),
                shown: shown[index],
            });
            index += 1;
        });
        rows
    }

    /// 木の行 `item` を、表示・非表示にする（面単体の行は面単体、シェルの行はルートの形状のシェルだけを指す。出現の
    /// 行は [`Self::set_path_visible`]）。変わったかを返す
    ///
    /// # Errors
    ///
    /// 行の指すものが木にない場合（定義のシェルを指すシェルの行を含む）。
    pub fn set_tree_item_visible(
        &mut self,
        item: &ProductTreeItem,
        visible: bool,
    ) -> Result<bool, ProductShapeError> {
        let entity = match item {
            ProductTreeItem::Occurrence(path) => return self.set_path_visible(path, visible),
            ProductTreeItem::Face(entity) => self
                .entities
                .iter()
                .any(|face| face.id() == *entity)
                .then_some(*entity),
            ProductTreeItem::Shell(entity) => self
                .shells
                .iter()
                .any(|shell| shell.id() == *entity && shell.shell().placement.is_some())
                .then_some(*entity),
        };
        let entity = entity.ok_or(match item {
            ProductTreeItem::Face(entity) | ProductTreeItem::Shell(entity) => {
                ProductShapeError::UnknownEntity(*entity)
            }
            ProductTreeItem::Occurrence(_) => ProductShapeError::UnknownOccurrencePath,
        })?;
        self.set_visible(entity, visible)
    }

    /// 出現の道筋 `path` の行を、表示・非表示にする（隠した道筋で始まる道筋の面を、すべて隠す。同じ部品のほかの
    /// 出現は隠さない）。変わったかを返す
    ///
    /// # Errors
    ///
    /// 道筋が製品構造にない場合。
    pub fn set_path_visible(
        &mut self,
        path: &[OccurrenceId],
        visible: bool,
    ) -> Result<bool, ProductShapeError> {
        if self.structure.path_position(path).is_none() {
            return Err(ProductShapeError::UnknownOccurrencePath);
        }
        let position = self.hidden_paths.iter().position(|hidden| hidden == path);
        match (position, visible) {
            (Some(position), true) => {
                self.hidden_paths.remove(position);
                Ok(true)
            }
            (None, false) => {
                self.hidden_paths.push(path.to_vec());
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    /// 隠した出現の道筋（隠した順）
    pub fn hidden_paths(&self) -> &[Vec<OccurrenceId>] {
        &self.hidden_paths
    }

    /// 隠した出現の道筋を `paths` にする（保存したものから戻す。製品構造にない道筋も、そのまま持って書き戻す）
    pub(crate) fn restore_hidden_paths(&mut self, paths: Vec<Vec<OccurrenceId>>) {
        self.hidden_paths = paths;
    }

    /// 出現の道筋ごと（製品構造の道筋の順）に、表示されているか（その道筋も、その上の道筋も隠していない）
    pub(super) fn shown_paths(&self) -> Vec<bool> {
        let paths = self.structure.paths();
        if self.hidden_paths.is_empty() {
            return vec![true; paths.len()];
        }
        let hidden: HashSet<&[OccurrenceId]> =
            self.hidden_paths.iter().map(Vec::as_slice).collect();
        // 道筋は深さ優先の順のため、深さごとの上の道筋の表示を、たどりながら持てばよい
        let mut ancestors: Vec<bool> = Vec::new();
        paths
            .iter()
            .map(|placed| {
                ancestors.truncate(placed.path.len() - 1);
                let shown = ancestors.last().copied().unwrap_or(true)
                    && !hidden.contains(placed.path.as_slice());
                ancestors.push(shown);
                shown
            })
            .collect()
    }
}

#[cfg(test)]
mod tests;
