//! 製品構造のウィンドウの文言（日本語・英語）

use viewmodel::message_catalog::{
    TableMessageCatalog, UiLocale, UiMessage, UiMessageArg, resolve_message,
};

const PRODUCT_TREE_TEMPLATE_JA: &[(&str, &str)] = &[
    ("product_tree.window.title", "製品構造"),
    ("product_tree.empty", "製品形状がありません"),
    ("product_tree.unnamed.face", "名前のない面"),
    ("product_tree.unnamed.shell", "名前のないシェル"),
    ("product_tree.unnamed.occurrence", "名前のない部品"),
    ("product_tree.visible.hint", "表示・非表示を切り替えます"),
    ("product_tree.instances", "{index}/{count}"),
    (
        "product_tree.instances.hint",
        "同じ部品を {count} か所に置いたうちの {index} 番目です",
    ),
];

const PRODUCT_TREE_TEMPLATE_EN: &[(&str, &str)] = &[
    ("product_tree.window.title", "Product structure"),
    ("product_tree.empty", "No product shapes"),
    ("product_tree.unnamed.face", "Unnamed face"),
    ("product_tree.unnamed.shell", "Unnamed shell"),
    ("product_tree.unnamed.occurrence", "Unnamed part"),
    ("product_tree.visible.hint", "Shows or hides this row"),
    ("product_tree.instances", "{index}/{count}"),
    (
        "product_tree.instances.hint",
        "Placement {index} of the {count} placements of the same part",
    ),
];

const PRODUCT_TREE_MESSAGE_CATALOG: TableMessageCatalog = TableMessageCatalog::new(
    PRODUCT_TREE_TEMPLATE_JA,
    PRODUCT_TREE_TEMPLATE_EN,
    "__missing__",
    "__missing__",
);

pub(crate) fn resolve_product_tree_text(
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
    resolve_message(&PRODUCT_TREE_MESSAGE_CATALOG, locale, &message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_text_has_both_languages() {
        let ja: Vec<&str> = PRODUCT_TREE_TEMPLATE_JA
            .iter()
            .map(|(key, _)| *key)
            .collect();
        let en: Vec<&str> = PRODUCT_TREE_TEMPLATE_EN
            .iter()
            .map(|(key, _)| *key)
            .collect();
        assert_eq!(ja, en);
        for key in ja {
            for locale in [UiLocale::Ja, UiLocale::En] {
                assert_ne!(resolve_product_tree_text(locale, key, &[]), "__missing__");
            }
        }
    }
}
