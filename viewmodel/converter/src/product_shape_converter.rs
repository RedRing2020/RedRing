//! 製品形状のエンティティの描画用の変換

use application::product_shape::{
    EntityDisplayProperties, FaceSetEntity3DProperties, Polylines, ProductFaceEntity,
    ProductShellEntity, SimilarityTransform3D, TriangleMesh3DProperties,
};

use crate::mesh_converter::VertexData;

/// 製品形状の表示の設定
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProductShapeDisplaySettings {
    /// 面の表示の許容誤差（曲面を表示用の三角形に離散化する許容弦誤差。mm）
    pub chord_tolerance: f64,
    /// 稜線の表示の許容誤差（稜線と面上線を、面の三角形とは別に線の点に分ける許容弦誤差。mm）
    pub edge_chord_tolerance: f64,
    /// シェルの面の三角形を作るか（作らなければ、稜線の線と面上線だけを作る）
    pub shading: bool,
}

impl Default for ProductShapeDisplaySettings {
    fn default() -> Self {
        Self {
            chord_tolerance: 0.05,
            edge_chord_tolerance: 0.01,
            shading: true,
        }
    }
}

/// 部品の座標の描画用の三角形と稜線の線と面上線（同じ部品の配置で共有する。三角形を作らない部品は、三角形が空）
#[derive(Debug, Clone)]
pub struct ProductShapePart {
    pub vertices: Vec<VertexData>,
    pub indices: Vec<u32>,
    pub edges: ProductShapeLines,
    pub face_lines: ProductShapeLines,
}

/// 部品の座標の線（線ごとの点の並びを、続けて並べたもの）
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProductShapeLines {
    pub points: Vec<[f32; 3]>,
    /// 線ごとの、`points` の初めの位置（線は 2 点以上）
    pub starts: Vec<u32>,
}

impl ProductShapeLines {
    /// 線 `lines` の点を、描画用の座標にする
    fn from_lines(lines: &Polylines) -> Self {
        let mut edges = Self::default();
        for polyline in lines.polylines() {
            edges.starts.push(edges.points.len() as u32);
            edges.points.extend(
                polyline
                    .iter()
                    .map(|point| [point.x() as f32, point.y() as f32, point.z() as f32]),
            );
        }
        edges
    }
}

/// 表示する 1 つのエンティティ（部品の三角形を、配置の変換で描く）
#[derive(Debug, Clone, PartialEq)]
pub struct ProductShapePlacement {
    /// 部品（[`ProductShapeMeshes::parts`] が作る順の位置）
    pub part: usize,
    /// 部品の座標から表示の座標への変換（4×4 の行列の列の並び。相似変換）
    pub placement: [[f32; 4]; 4],
    /// エンティティの表示色（透明度を含む）
    pub color: [f32; 4],
}

impl ProductShapePart {
    /// 配置 `placement` を当てた、表示の座標の三角形の頂点の位置（三角形のない部品は、稜線の線と面上線の点の位置）
    pub fn placed_positions(
        &self,
        placement: &ProductShapePlacement,
    ) -> impl Iterator<Item = [f32; 3]> + '_ {
        let [c0, c1, c2, c3] = placement.placement;
        let vertices = self.vertices.iter().map(|vertex| vertex.position);
        let line_points = self
            .edges
            .points
            .iter()
            .chain(&self.face_lines.points)
            .copied();
        let points: Box<dyn Iterator<Item = [f32; 3]>> = if self.vertices.is_empty() {
            Box::new(line_points)
        } else {
            Box::new(vertices)
        };
        points.map(move |[x, y, z]| {
            [0, 1, 2].map(|row| c0[row] * x + c1[row] * y + c2[row] * z + c3[row])
        })
    }
}

/// 表示中のエンティティの配置と、配置する部品の元（部品の三角形と線は、[`Self::parts`] で 1 つずつ作る）
pub struct ProductShapeMeshes<'a> {
    /// エンティティの順
    pub placements: Vec<ProductShapePlacement>,
    /// 部品ごとの元（[`ProductShapePlacement::part`] の位置）
    sources: Vec<PartSource<'a>>,
    display: ProductShapeDisplaySettings,
}

/// 部品の元
enum PartSource<'a> {
    /// 面単体のエンティティ（配置のない部品）
    Face(&'a ProductFaceEntity),
    /// シェル（同じ部品の配置では、初めの配置のシェル）
    Shell(&'a ProductShellEntity),
}

impl ProductShapeMeshes<'_> {
    /// 部品の三角形と稜線の線と面上線を、部品の順に 1 つずつ作る（作った部品は、受け取った側が持つ。表示用の
    /// 三角形を作れない部品は、三角形も線も持たない空の部品にして、警告を出す。シェルの三角形は、表示の設定で
    /// 作るときだけ）
    pub fn parts(&self) -> impl Iterator<Item = ProductShapePart> + '_ {
        self.sources
            .iter()
            .map(|source| source.build(self.display).unwrap_or_else(empty_part))
    }
}

impl PartSource<'_> {
    /// 部品の三角形と線（作れなければ、警告を出して `None`）
    fn build(&self, display: ProductShapeDisplaySettings) -> Option<ProductShapePart> {
        match *self {
            Self::Face(entity) => face_set_entity_to_mesh(entity, display.chord_tolerance)
                .inspect_err(|error| {
                    tracing::warn!(entity_id = %entity.id(), "product shape is not displayed: {error}");
                })
                .ok(),
            Self::Shell(shell) => {
                let built = if display.shading {
                    faces_to_part(shell.face_ids(), |face_id| {
                        shell.face_part_mesh(face_id, display.chord_tolerance)
                    })
                } else {
                    Ok(empty_part())
                };
                let mut built = built
                    .inspect_err(|error| {
                        tracing::warn!(entity_id = %shell.id(), "product shape is not displayed: {error}");
                    })
                    .ok()?;
                let lines = shell.part_lines(display.edge_chord_tolerance);
                built.edges = ProductShapeLines::from_lines(&lines.edges);
                built.face_lines = ProductShapeLines::from_lines(&lines.faces);
                Some(built)
            }
        }
    }
}

/// 三角形も線も持たない部品
fn empty_part() -> ProductShapePart {
    ProductShapePart {
        vertices: Vec::new(),
        indices: Vec::new(),
        edges: ProductShapeLines::default(),
        face_lines: ProductShapeLines::default(),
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

/// 面を持つエンティティを、すべての面をつなげた描画用の三角形の部品にする（線は持たない。表示用の三角形を作れない
/// 面は除く。面ごとの理由は、三角形を作る Model 側が一度だけ警告に出す）
///
/// # Errors
///
/// どの面の表示用の三角形も作れない場合（初めの面の理由）。
pub fn face_set_entity_to_mesh<E>(
    entity: &E,
    chord_tolerance: f64,
) -> Result<ProductShapePart, E::DisplayMeshError>
where
    E: FaceSetEntity3DProperties<f64>,
{
    faces_to_part(entity.face_ids(), |face_id| {
        entity.face_display_mesh(face_id, chord_tolerance)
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
    Ok(ProductShapePart {
        vertices,
        indices,
        ..empty_part()
    })
}

/// 表示するエンティティの配置と部品の元を集める（面単体のエンティティは、それぞれを部品とする。シェルは、同じ部品の
/// 配置で部品を 1 つだけにする）
pub(crate) struct ProductShapeMeshesBuilder<'a> {
    meshes: ProductShapeMeshes<'a>,
    /// 部品の元にしたシェルと、その部品
    shell_parts: Vec<(&'a ProductShellEntity, usize)>,
}

impl<'a> ProductShapeMeshesBuilder<'a> {
    /// 表示の設定 `display` で部品を作る、空の集まり
    pub(crate) fn new(display: ProductShapeDisplaySettings) -> Self {
        Self {
            meshes: ProductShapeMeshes {
                placements: Vec::new(),
                sources: Vec::new(),
                display,
            },
            shell_parts: Vec::new(),
        }
    }

    /// 面単体のエンティティ `entity` を、配置のない部品として足す
    pub(crate) fn add_unplaced(&mut self, entity: &'a ProductFaceEntity) {
        let part = self.add_source(PartSource::Face(entity));
        self.place(part, IDENTITY_PLACEMENT, entity.entity_color());
    }

    /// シェル `shell` を、配置 `placement` で足す（同じ部品の配置で足した部品があれば、それを使う）
    pub(crate) fn add_shell(
        &mut self,
        shell: &'a ProductShellEntity,
        placement: &SimilarityTransform3D<f64>,
    ) {
        let found = self
            .shell_parts
            .iter()
            .find(|(placed, _)| placed.shares_part_with(shell))
            .map(|&(_, part)| part);
        let part = found.unwrap_or_else(|| {
            let part = self.add_source(PartSource::Shell(shell));
            self.shell_parts.push((shell, part));
            part
        });
        self.place(part, placement_columns(placement), shell.entity_color());
    }

    /// 部品の元 `source` を足し、その部品の位置を返す
    fn add_source(&mut self, source: PartSource<'a>) -> usize {
        self.meshes.sources.push(source);
        self.meshes.sources.len() - 1
    }

    /// 部品 `part` を、配置の変換 `placement`・色 `color` で表示する配置として足す
    fn place(&mut self, part: usize, placement: [[f32; 4]; 4], color: [f32; 4]) {
        self.meshes.placements.push(ProductShapePlacement {
            part,
            placement,
            color,
        });
    }

    pub(crate) fn finish(self) -> ProductShapeMeshes<'a> {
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
