//! 製品構造の木の行と、道筋ごとの表示・非表示のテスト

use std::sync::Arc;

use super::*;
use crate::product_shape::test_fixtures;
use crate::product_shape::{
    OccurrenceRecord, PartDefinitionId, PartDefinitionRecord, ProductFaceGeometry,
    ProductStructureRecord, SimilarityTransform3D,
};
use geo_algorithms::{Point3D, TriangleMesh3D};
use geo_contracts::TriangleMesh3DConstructor;
use geo_entity::FaceReference;

/// 木の出現と、その道筋
struct Assembly {
    store: ProductShapeStore,
    /// ルートの形状の面単体
    face: EntityId,
    /// 組立の出現（根）、その中の部品の出現 2 つ、根に直に置いた部品の出現
    outer: Vec<OccurrenceId>,
    left: Vec<OccurrenceId>,
    right: Vec<OccurrenceId>,
    lone: Vec<OccurrenceId>,
}

/// 組立（部品を 2 か所に置く）を根に 1 つ、同じ部品を根に直に 1 つ置き、ルートの形状の面単体を 1 つ持つ保管先
fn assembly() -> Assembly {
    let mut store = ProductShapeStore::new();
    store
        .add_shell(
            Arc::new(test_fixtures::tetrahedron_brep()),
            SimilarityTransform3D::identity(),
            None,
        )
        .unwrap();
    let mut shell = store.shell_records().remove(0);
    shell.placement = None;
    let (group, part) = (
        PartDefinitionId::new_random(),
        PartDefinitionId::new_random(),
    );
    let definition = |id, name: &str, shells| PartDefinitionRecord {
        id,
        name: name.to_string(),
        shells,
        source: None,
    };
    let occurrence = |definition, parent, name: &str| OccurrenceRecord {
        id: OccurrenceId::new_random(),
        definition,
        parent,
        placement: SimilarityTransform3D::identity(),
        name: name.to_string(),
        source: None,
    };
    let outer = occurrence(group, None, "上の組立");
    let lone = occurrence(part, None, "");
    let left = occurrence(part, Some(group), "左");
    let right = occurrence(part, Some(group), "");
    let paths = (
        vec![outer.id],
        vec![outer.id, left.id],
        vec![outer.id, right.id],
        vec![lone.id],
    );
    let mut store = ProductShapeStore::from_records(
        Vec::new(),
        vec![shell.clone()],
        ProductStructureRecord {
            definitions: vec![
                definition(group, "組立", Vec::new()),
                definition(part, "部品", vec![shell.entity_id]),
            ],
            occurrences: vec![outer, lone, left, right],
        },
    )
    .unwrap();
    let mesh = TriangleMesh3D::new(
        vec![
            Point3D::new(0.0, 0.0, 0.0),
            Point3D::new(1.0, 0.0, 0.0),
            Point3D::new(0.0, 1.0, 0.0),
        ],
        vec![[0, 1, 2]],
    )
    .unwrap();
    let face = store.add_face(ProductFaceGeometry::Mesh(mesh)).entity_id;
    Assembly {
        store,
        face,
        outer: paths.0,
        left: paths.1,
        right: paths.2,
        lone: paths.3,
    }
}

/// 行の道筋（出現の行でなければ `None`）
fn path_of(row: &ProductTreeRow) -> Option<&[OccurrenceId]> {
    match &row.item {
        ProductTreeItem::Occurrence(path) => Some(path),
        _ => None,
    }
}

/// 道筋 `path` の行
fn row<'a>(rows: &'a [ProductTreeRow], path: &[OccurrenceId]) -> &'a ProductTreeRow {
    rows.iter()
        .find(|row| path_of(row) == Some(path))
        .expect("the path has a row")
}

#[test]
fn tree_rows_expand_the_structure_per_path_with_names_and_shared_definitions() {
    let assembly = assembly();
    let rows = assembly.store.tree_rows();

    // ルートの形状、続けて道筋ごと（深さ優先）。同じ部品を置いた 3 か所は、行も 3 つ
    let items: Vec<ProductTreeItem> = rows.iter().map(|row| row.item.clone()).collect();
    assert_eq!(
        items,
        vec![
            ProductTreeItem::Face(assembly.face),
            ProductTreeItem::Occurrence(assembly.outer.clone()),
            ProductTreeItem::Occurrence(assembly.left.clone()),
            ProductTreeItem::Occurrence(assembly.right.clone()),
            ProductTreeItem::Occurrence(assembly.lone.clone()),
        ]
    );
    let depths: Vec<usize> = rows.iter().map(|row| row.depth).collect();
    assert_eq!(depths, vec![0, 0, 1, 1, 0]);
    // 出現の名前、なければ部品の定義の名前
    let names: Vec<&str> = rows.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(names, vec!["", "上の組立", "左", "部品", "部品"]);
    let instances: Vec<usize> = rows.iter().map(|row| row.instances).collect();
    assert_eq!(instances, vec![1, 1, 3, 3, 3]);
    // 同じ部品の出現は、木の上から 1・2・3 番目
    let instance: Vec<usize> = rows.iter().map(|row| row.instance).collect();
    assert_eq!(instance, vec![1, 1, 1, 2, 3]);
    assert!(rows.iter().all(|row| row.shown && !row.hidden));
}

#[test]
fn hiding_a_path_hides_the_paths_below_it_but_not_other_occurrences_of_the_part() {
    let mut assembly = assembly();
    let all = assembly.store.face_references();
    assert!(
        assembly
            .store
            .set_path_visible(&assembly.outer, false)
            .unwrap()
    );

    let rows = assembly.store.tree_rows();
    for path in [&assembly.outer, &assembly.left, &assembly.right] {
        assert!(!row(&rows, path).shown);
    }
    assert!(row(&rows, &assembly.outer).hidden);
    assert!(!row(&rows, &assembly.left).hidden);
    assert!(row(&rows, &assembly.lone).shown);
    assert_eq!(assembly.store.hidden_paths(), &[assembly.outer.clone()]);

    // 表示中の面と描くシェルは、根に直に置いた部品と面単体だけ。加工の対象に使うすべての面の参照は変わらない
    let shell_faces = assembly.store.shells()[0].shell().face_ids.clone();
    let mut visible: Vec<FaceReference> = vec![FaceReference::root(
        assembly.store.entities()[0].face().id(),
    )];
    visible.extend(
        shell_faces
            .iter()
            .map(|face| FaceReference::new(assembly.lone.clone(), *face)),
    );
    assert_eq!(assembly.store.visible_face_references(), visible);
    assert_eq!(assembly.store.visible_placed_shells().len(), 1);
    assert_eq!(assembly.store.face_references(), all);
    assert_eq!(
        assembly
            .store
            .display_mesh_work(Some(0.1), 0.1)
            .brep_count(),
        1
    );

    // 部品のすべての出現を隠せば、部品の三角形は作らない
    assembly
        .store
        .set_path_visible(&assembly.lone, false)
        .unwrap();
    assert_eq!(
        assembly
            .store
            .display_mesh_work(Some(0.1), 0.1)
            .brep_count(),
        0
    );
    assert!(assembly.store.visible_placed_shells().is_empty());

    // 隠し直しても変わらない。表示に戻せば、下の道筋も表示に戻る
    assert!(
        !assembly
            .store
            .set_path_visible(&assembly.lone, false)
            .unwrap()
    );
    assembly
        .store
        .set_path_visible(&assembly.outer, true)
        .unwrap();
    assembly
        .store
        .set_path_visible(&assembly.lone, true)
        .unwrap();
    assert!(assembly.store.tree_rows().iter().all(|row| row.shown));
    assert!(assembly.store.hidden_paths().is_empty());
}

#[test]
fn hiding_one_occurrence_inside_a_subassembly_keeps_the_other_shown() {
    let mut assembly = assembly();
    assembly
        .store
        .set_path_visible(&assembly.left, false)
        .unwrap();

    let rows = assembly.store.tree_rows();
    assert!(row(&rows, &assembly.outer).shown);
    assert!(!row(&rows, &assembly.left).shown);
    assert!(row(&rows, &assembly.right).shown);
    assert_eq!(assembly.store.visible_placed_shells().len(), 2);
}

#[test]
fn a_path_not_in_the_structure_is_refused() {
    let mut assembly = assembly();
    // 根の出現から始まらない道筋・ない出現の道筋
    for path in [
        vec![assembly.left[1]],
        vec![OccurrenceId::new_random()],
        Vec::new(),
    ] {
        assert_eq!(
            assembly.store.set_path_visible(&path, false),
            Err(ProductShapeError::UnknownOccurrencePath)
        );
    }
    assert!(assembly.store.hidden_paths().is_empty());
}

#[test]
fn face_and_shell_rows_point_only_at_root_shapes() {
    let mut assembly = assembly();
    // 面単体の行は、その面単体を隠す
    assert_eq!(
        assembly
            .store
            .set_tree_item_visible(&ProductTreeItem::Face(assembly.face), false),
        Ok(true)
    );
    assert!(!assembly.store.tree_rows()[0].shown);
    // 定義のシェルには行がないため、シェルの行として指しても変えない（同じ部品のすべての出現を消さない）
    let definition_shell = assembly.store.shells()[0].id();
    assert_eq!(
        assembly
            .store
            .set_tree_item_visible(&ProductTreeItem::Shell(definition_shell), false),
        Err(ProductShapeError::UnknownEntity(definition_shell))
    );
    // 面単体を、シェルの行として指しても変えない
    assert!(
        assembly
            .store
            .set_tree_item_visible(&ProductTreeItem::Shell(assembly.face), true)
            .is_err()
    );
    assert_eq!(assembly.store.visible_placed_shells().len(), 3);
}
