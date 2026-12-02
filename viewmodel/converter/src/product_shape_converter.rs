//! 製品形状のエンティティの描画用の変換

use application::product_shape::{
    EntityDisplayProperties, FaceSetEntity3DProperties, ProductShapeError, ProductShellEntity,
    SimilarityTransform3D, TriangleMesh3DProperties,
};

use crate::mesh_converter::VertexData;

/// 製品形状の表示の設定
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProductShapeDisplaySettings {
    /// 曲面を表示用の三角形に離散化する許容弦誤差（mm）
    pub chord_tolerance: f64,
}

impl Default for ProductShapeDisplaySettings {
    fn default() -> Self {
        Self {
            chord_tolerance: 0.05,
        }
    }
}

/// 1 つのエンティティの描画用のメッシュ（エンティティのすべての面をつなげる）
#[derive(Debug, Clone)]
pub struct ProductShapeMesh {
    pub vertices: Vec<VertexData>,
    pub indices: Vec<u32>,
    /// エンティティの表示色（透明度を含む）
    pub color: [f32; 4],
}

/// 部品の座標の描画用の三角形（同じ部品の配置で共有する）
#[derive(Debug, Clone)]
pub struct ProductShapePart {
    pub vertices: Vec<VertexData>,
    pub indices: Vec<u32>,
}

/// 表示する 1 つのエンティティ（部品の三角形を、配置の変換で描く）
#[derive(Debug, Clone, PartialEq)]
pub struct ProductShapePlacement {
    /// 部品（[`ProductShapeMeshes::parts`] の位置）
    pub part: usize,
    /// 部品の座標から表示の座標への変換（4×4 の行列の列の並び。相似変換）
    pub placement: [[f32; 4]; 4],
    /// エンティティの表示色（透明度を含む）
    pub color: [f32; 4],
}

/// 表示中のエンティティの描画用の三角形（部品ごとに 1 つの三角形と、エンティティごとの配置）
#[derive(Debug, Clone, Default)]
pub struct ProductShapeMeshes {
    pub parts: Vec<ProductShapePart>,
    /// エンティティの順
    pub placements: Vec<ProductShapePlacement>,
}

impl ProductShapeMeshes {
    /// すべての配置の、表示の座標の頂点の位置
    pub fn positions(&self) -> impl Iterator<Item = [f32; 3]> + '_ {
        self.placements.iter().flat_map(|placement| {
            let [c0, c1, c2, c3] = placement.placement;
            self.parts[placement.part]
                .vertices
                .iter()
                .map(move |vertex| {
                    let [x, y, z] = vertex.position;
                    [0, 1, 2].map(|row| c0[row] * x + c1[row] * y + c2[row] * z + c3[row])
                })
        })
    }

    /// 部品 `part` を、配置の変換 `placement`・色 `color` で表示する配置として足す
    fn place(&mut self, part: usize, placement: [[f32; 4]; 4], color: [f32; 4]) {
        self.placements.push(ProductShapePlacement {
            part,
            placement,
            color,
        });
    }
}

/// 恒等変換の行列（列の並び）
const IDENTITY_PLACEMENT: [[f32; 4]; 4] = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
];

/// 相似変換 `transform` の行列の列の並び
fn placement_columns(transform: &SimilarityTransform3D<f64>) -> [[f32; 4]; 4] {
    let mut columns = IDENTITY_PLACEMENT;
    for (column, values) in columns.iter_mut().zip(transform.to_matrix().columns()) {
        *column = values.map(|value| value as f32);
    }
    columns
}

/// 面を持つエンティティを、すべての面をつなげた描画用のメッシュにする（表示用の三角形を作れない面は除く。面ごとの
/// 理由は、三角形を作る Model 側が一度だけ警告に出す）
///
/// # Errors
///
/// どの面の表示用の三角形も作れない場合（初めの面の理由）。
pub fn face_set_entity_to_mesh<E>(
    entity: &E,
    chord_tolerance: f64,
) -> Result<ProductShapeMesh, E::DisplayMeshError>
where
    E: FaceSetEntity3DProperties<f64>,
{
    let part = faces_to_part(entity.face_ids(), |face_id| {
        entity.face_display_mesh(face_id, chord_tolerance)
    })?;
    Ok(ProductShapeMesh {
        vertices: part.vertices,
        indices: part.indices,
        color: entity.entity_color(),
    })
}

/// 面 `face_ids` の三角形（`face_mesh`）をつなげた描画用の三角形（作れない面は除く）
///
/// # Errors
///
/// どの面の三角形も作れない場合（初めの面の理由）。
fn faces_to_part<F, M, E>(
    face_ids: Vec<F>,
    mut face_mesh: impl FnMut(F) -> Result<M, E>,
) -> Result<ProductShapePart, E>
where
    M: TriangleMesh3DProperties<f64>,
{
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let mut first_error = None;
    let mut displayed = false;
    for face_id in face_ids {
        let mesh = match face_mesh(face_id) {
            Ok(mesh) => mesh,
            Err(error) => {
                first_error.get_or_insert(error);
                continue;
            }
        };
        displayed = true;
        let offset = vertices.len() as u32;
        let normals = mesh.normals();
        vertices.extend(mesh.vertices().iter().enumerate().map(|(index, point)| {
            let normal = normals.map_or([0.0; 3], |normals| {
                let normal = normals[index];
                [normal.x() as f32, normal.y() as f32, normal.z() as f32]
            });
            VertexData::new(
                [point.x() as f32, point.y() as f32, point.z() as f32],
                normal,
            )
        }));
        indices.extend(
            mesh.indices()
                .iter()
                .flat_map(|triangle| triangle.map(|index| offset + index as u32)),
        );
    }
    if let (false, Some(error)) = (displayed, first_error) {
        return Err(error);
    }
    Ok(ProductShapePart { vertices, indices })
}

/// 表示するエンティティの描画用の三角形を集める（面単体のエンティティは、それぞれを部品とする。シェルは、同じ部品の
/// 配置で部品の三角形を 1 つだけ作る）
#[derive(Default)]
pub(crate) struct ProductShapeMeshesBuilder<'a> {
    meshes: ProductShapeMeshes,
    /// 部品の三角形を作ったシェルと、その部品（作れなかったときは `None`）
    shell_parts: Vec<(&'a ProductShellEntity, Option<usize>)>,
}

impl<'a> ProductShapeMeshesBuilder<'a> {
    /// 配置のない部品 `part` を、色 `color` で足す
    pub(crate) fn add_unplaced(&mut self, part: ProductShapeMesh) {
        let index = self.meshes.parts.len();
        self.meshes.parts.push(ProductShapePart {
            vertices: part.vertices,
            indices: part.indices,
        });
        self.meshes.place(index, IDENTITY_PLACEMENT, part.color);
    }

    /// シェル `shell` を、許容弦誤差 `chord_tolerance` の部品の座標の三角形で足す（同じ部品の配置で作った部品が
    /// あれば、それを使う。表示用の三角形を作れない面は除く）
    ///
    /// # Errors
    ///
    /// どの面の表示用の三角形も作れない場合（初めの面の理由。同じ部品の配置では、初めの配置だけが理由を返し、ほかは
    /// 何も足さずに `Ok` を返す）。
    pub(crate) fn add_shell(
        &mut self,
        shell: &'a ProductShellEntity,
        chord_tolerance: f64,
    ) -> Result<(), ProductShapeError> {
        let found = self
            .shell_parts
            .iter()
            .find(|(placed, _)| placed.shares_part_with(shell))
            .map(|&(_, part)| part);
        let part = match found {
            Some(part) => part,
            None => {
                let built = faces_to_part(shell.face_ids(), |face_id| {
                    shell.face_part_mesh(face_id, chord_tolerance)
                });
                let part = built.as_ref().ok().map(|_| self.meshes.parts.len());
                self.shell_parts.push((shell, part));
                self.meshes.parts.push(built?);
                part
            }
        };
        if let Some(part) = part {
            self.meshes.place(
                part,
                placement_columns(shell.placement()),
                shell.entity_color(),
            );
        }
        Ok(())
    }

    pub(crate) fn finish(self) -> ProductShapeMeshes {
        self.meshes
    }
}

#[cfg(test)]
mod tests {
    use application::product_shape::{
        EntityDisplayProperties, ProductFaceGeometry, ProductShapeStore,
    };
    use geo_algorithms::{NurbsSurface3D, Point3D, TriangleMesh3D};
    use geo_contracts::{NurbsSurface3DConstructor, TriangleMesh3DConstructor};

    use super::*;

    fn pyramid() -> TriangleMesh3D<f64> {
        TriangleMesh3D::new(
            vec![
                Point3D::new(0.0, 0.0, 0.0),
                Point3D::new(10.0, 0.0, 0.0),
                Point3D::new(10.0, 10.0, 0.0),
                Point3D::new(0.0, 10.0, 0.0),
                Point3D::new(5.0, 5.0, 8.0),
            ],
            vec![[0, 1, 4], [1, 2, 4], [2, 3, 4], [3, 0, 4]],
        )
        .unwrap()
    }

    fn dome() -> NurbsSurface3D<f64> {
        let knots = vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
        let row = |x: f64, middle: f64| {
            vec![
                Point3D::new(x, 0.0, 0.0),
                Point3D::new(x, 10.0, middle),
                Point3D::new(x, 20.0, 0.0),
            ]
        };
        NurbsSurface3D::new(
            2,
            2,
            knots.clone(),
            knots,
            &[row(0.0, 0.0), row(10.0, 5.0), row(20.0, 0.0)],
            None,
        )
        .unwrap()
    }

    fn unit_length(normal: [f32; 3]) -> bool {
        let length = normal.iter().map(|value| value * value).sum::<f32>().sqrt();
        (length - 1.0).abs() < 1e-5
    }

    #[test]
    fn stl_and_surface_faces_are_converted_through_the_entity_trait() {
        let mut store = ProductShapeStore::new();
        store.add_face(ProductFaceGeometry::Mesh(pyramid()));
        store.add_face(ProductFaceGeometry::Surface(dome()));
        let [mesh_entity, surface_entity] = store.entities() else {
            panic!("two entities are held");
        };

        let mesh = face_set_entity_to_mesh(mesh_entity, 0.05).unwrap();
        assert_eq!(mesh.vertices.len(), 12);
        assert_eq!(mesh.indices.len(), 12);
        assert_eq!(mesh.color, mesh_entity.entity_color());

        let surface = face_set_entity_to_mesh(surface_entity, 0.05).unwrap();
        assert!(surface.indices.len() > 6);
        assert!(
            surface
                .indices
                .iter()
                .all(|&index| (index as usize) < surface.vertices.len())
        );
        for mesh in [&mesh, &surface] {
            assert!(
                mesh.vertices
                    .iter()
                    .all(|vertex| unit_length(vertex.normal))
            );
        }
    }
    /// 面ごとに、表示用の三角形を作れるか（`true`）を決めたエンティティ
    struct Faces(Vec<bool>);

    impl geo_contracts::EntityIdentity for Faces {
        type Id = u32;

        fn entity_id(&self) -> u32 {
            0
        }
    }

    impl EntityDisplayProperties for Faces {
        fn entity_visible(&self) -> bool {
            true
        }

        fn entity_color(&self) -> [f32; 4] {
            [1.0; 4]
        }
    }

    impl FaceSetEntity3DProperties<f64> for Faces {
        type FaceId = usize;
        type DisplayMesh = TriangleMesh3D<f64>;
        type DisplayMeshError = String;

        fn face_ids(&self) -> Vec<usize> {
            (0..self.0.len()).collect()
        }

        fn face_display_mesh(&self, face_id: usize, _: f64) -> Result<TriangleMesh3D<f64>, String> {
            if self.0[face_id] {
                Ok(pyramid())
            } else {
                Err(format!("face {face_id}"))
            }
        }
    }

    #[test]
    fn faces_without_triangles_are_left_out() {
        // 作れない面だけを除く
        let mesh = face_set_entity_to_mesh(&Faces(vec![false, true, false]), 0.05).unwrap();
        assert_eq!(mesh.indices.len(), 12);
        // どの面も作れなければ、初めの面の理由
        assert_eq!(
            face_set_entity_to_mesh(&Faces(vec![false, false]), 0.05).unwrap_err(),
            "face 0"
        );
    }
}
