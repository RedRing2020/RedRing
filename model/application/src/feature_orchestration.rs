//! Feature向け orchestration 境界。

use crate::geometry_orchestration::{
    CreateArcGeometryRequest, CreateCircleGeometryRequest, CreateLineGeometryRequest,
    CurveGeometryMutationPort, GeometryOrchestrationError, GeometryOrchestrator,
};
use crate::model_tolerance::ModelTolerance;
/// 作ったエンティティの向き（`Direction3D::as_vector`）を計算に使うベクトルの型
pub use crate::primitives::Vector3D;
use crate::primitives::{Angle, Arc3D, Circle3D, Direction3D, LineSegment3D, Point3D};
use crate::topology_orchestration::{
    CreateArcTopologyRequest, CreateCircleTopologyRequest, CreateLineTopologyRequest,
    CurveTopologyMutationPort, TopologyOrchestrationError, TopologyOrchestrator,
};
use geo_contracts::{
    Arc3DProperties, Circle3DProperties, EntityDisplayProperties, EntityIdentity,
    LineSegment3DProperties, StrokeDisplayProperties, StrokePattern,
};
/// 作った線分・円・円弧のエンティティの形を読むための trait
pub use geo_contracts::{ArcEntity3DProperties, CircleEntity3DProperties, LineEntity3DProperties};
use geo_entity::{EntityId, GeometricEntity};
use geo_topology::Brep;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

type StoredLineEntity = GeometricEntity<f64, LineSegment3D<f64>>;
type StoredLineEntityMap = HashMap<EntityId, StoredLineEntity>;
type SharedLineEntityStore = Mutex<StoredLineEntityMap>;
type StoredCurveTopology = Brep<f64>;
/// エンティティごとの、線・円・円弧の B-rep
type StoredCurveTopologyMap = HashMap<EntityId, StoredCurveTopology>;
type SharedCurveTopologyStore = Mutex<StoredCurveTopologyMap>;
type StoredCircleEntity = GeometricEntity<f64, Circle3D<f64>>;
type StoredCircleEntityMap = HashMap<EntityId, StoredCircleEntity>;
type SharedCircleEntityStore = Mutex<StoredCircleEntityMap>;
type StoredArcEntity = GeometricEntity<f64, Arc3D<f64>>;
type StoredArcEntityMap = HashMap<EntityId, StoredArcEntity>;
type SharedArcEntityStore = Mutex<StoredArcEntityMap>;

static LINE_ENTITY_STORE: OnceLock<SharedLineEntityStore> = OnceLock::new();
static CURVE_TOPOLOGY_STORE: OnceLock<SharedCurveTopologyStore> = OnceLock::new();
static CIRCLE_ENTITY_STORE: OnceLock<SharedCircleEntityStore> = OnceLock::new();
static ARC_ENTITY_STORE: OnceLock<SharedArcEntityStore> = OnceLock::new();

fn line_entity_store() -> &'static SharedLineEntityStore {
    LINE_ENTITY_STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn curve_topology_store() -> &'static SharedCurveTopologyStore {
    CURVE_TOPOLOGY_STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn circle_entity_store() -> &'static SharedCircleEntityStore {
    CIRCLE_ENTITY_STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn arc_entity_store() -> &'static SharedArcEntityStore {
    ARC_ENTITY_STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 将来の feature orchestration ユースケース向けマーカー入力境界。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeatureOrchestrationRequest {
    pub feature_name: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CreateLineFeatureRequest {
    pub feature_id: String,
    pub feature_name: String,
    pub output_index: u32,
    pub local_key: String,
    pub start: [f64; 3],
    pub end: [f64; 3],
    /// 作る B-rep の表の全体の許容誤差（モデルの許容誤差）
    pub tolerance: ModelTolerance,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CreateCircleFeatureRequest {
    pub feature_id: String,
    pub feature_name: String,
    pub output_index: u32,
    pub local_key: String,
    pub center: [f64; 3],
    pub radius: f64,
    /// 作る B-rep の表の全体の許容誤差（モデルの許容誤差）
    pub tolerance: ModelTolerance,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CreateArcFeatureRequest {
    pub feature_id: String,
    pub feature_name: String,
    pub output_index: u32,
    pub local_key: String,
    pub center: [f64; 3],
    pub radius: f64,
    pub start_angle_radians: f64,
    pub end_angle_radians: f64,
    /// 作る B-rep の表の全体の許容誤差（モデルの許容誤差）
    pub tolerance: ModelTolerance,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StoredLineEntityDto {
    pub entity_id: EntityId,
    pub feature_name: String,
    pub start: [f64; 3],
    pub end: [f64; 3],
    pub color: [f32; 4],
    pub line_style: StrokePattern,
    pub line_width: f32,
    pub visible: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StoredCurveTopologyDto {
    pub valid: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StoredCircleEntityDto {
    pub entity_id: EntityId,
    pub feature_name: String,
    pub center: [f64; 3],
    pub radius: f64,
    pub axis: [f64; 3],
    pub color: [f32; 4],
    pub line_style: StrokePattern,
    pub line_width: f32,
    pub visible: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StoredArcEntityDto {
    pub entity_id: EntityId,
    pub feature_name: String,
    pub center: [f64; 3],
    pub radius: f64,
    pub start_angle_radians: f64,
    pub end_angle_radians: f64,
    pub normal: [f64; 3],
    pub start_direction: [f64; 3],
    pub color: [f32; 4],
    pub line_style: StrokePattern,
    pub line_width: f32,
    pub visible: bool,
}

impl EntityIdentity for StoredLineEntityDto {
    type Id = EntityId;

    fn entity_id(&self) -> Self::Id {
        self.entity_id
    }
}

impl EntityDisplayProperties for StoredLineEntityDto {
    fn entity_visible(&self) -> bool {
        self.visible
    }

    fn entity_color(&self) -> [f32; 4] {
        self.color
    }
}

impl LineEntity3DProperties<f64> for StoredLineEntityDto {
    fn line_start(&self) -> Point3D<f64> {
        Point3D::new(self.start[0], self.start[1], self.start[2])
    }

    fn line_end(&self) -> Point3D<f64> {
        Point3D::new(self.end[0], self.end[1], self.end[2])
    }
}

impl StrokeDisplayProperties for StoredLineEntityDto {
    fn entity_stroke_pattern(&self) -> StrokePattern {
        self.line_style
    }

    fn entity_stroke_width(&self) -> f32 {
        self.line_width
    }
}

impl EntityIdentity for StoredCircleEntityDto {
    type Id = EntityId;

    fn entity_id(&self) -> Self::Id {
        self.entity_id
    }
}

impl EntityDisplayProperties for StoredCircleEntityDto {
    fn entity_visible(&self) -> bool {
        self.visible
    }

    fn entity_color(&self) -> [f32; 4] {
        self.color
    }
}

impl CircleEntity3DProperties<f64> for StoredCircleEntityDto {
    fn circle_center(&self) -> Point3D<f64> {
        Point3D::new(self.center[0], self.center[1], self.center[2])
    }

    fn circle_radius(&self) -> f64 {
        self.radius
    }

    fn circle_axis(&self) -> Direction3D<f64> {
        Direction3D::new(self.axis[0], self.axis[1], self.axis[2])
            .expect("stored direction should be non-zero")
    }
}

impl StrokeDisplayProperties for StoredCircleEntityDto {
    fn entity_stroke_pattern(&self) -> StrokePattern {
        self.line_style
    }

    fn entity_stroke_width(&self) -> f32 {
        self.line_width
    }
}

impl EntityIdentity for StoredArcEntityDto {
    type Id = EntityId;

    fn entity_id(&self) -> Self::Id {
        self.entity_id
    }
}

impl EntityDisplayProperties for StoredArcEntityDto {
    fn entity_visible(&self) -> bool {
        self.visible
    }

    fn entity_color(&self) -> [f32; 4] {
        self.color
    }
}

impl ArcEntity3DProperties<f64> for StoredArcEntityDto {
    fn arc_center(&self) -> Point3D<f64> {
        Point3D::new(self.center[0], self.center[1], self.center[2])
    }

    fn arc_radius(&self) -> f64 {
        self.radius
    }

    fn arc_start_angle(&self) -> Angle<f64> {
        Angle::from_radians(self.start_angle_radians)
    }

    fn arc_end_angle(&self) -> Angle<f64> {
        Angle::from_radians(self.end_angle_radians)
    }

    fn arc_normal(&self) -> Direction3D<f64> {
        Direction3D::new(self.normal[0], self.normal[1], self.normal[2])
            .expect("stored direction should be non-zero")
    }

    fn arc_start_direction(&self) -> Direction3D<f64> {
        Direction3D::new(
            self.start_direction[0],
            self.start_direction[1],
            self.start_direction[2],
        )
        .expect("stored direction should be non-zero")
    }
}

impl StrokeDisplayProperties for StoredArcEntityDto {
    fn entity_stroke_pattern(&self) -> StrokePattern {
        self.line_style
    }

    fn entity_stroke_width(&self) -> f32 {
        self.line_width
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CreateLineFeatureResult {
    pub entity: StoredLineEntityDto,
    pub topology: StoredCurveTopologyDto,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CreateCircleFeatureResult {
    pub entity: StoredCircleEntityDto,
    pub topology: StoredCurveTopologyDto,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CreateArcFeatureResult {
    pub entity: StoredArcEntityDto,
    pub topology: StoredCurveTopologyDto,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeatureOrchestrationError {
    InvalidLineGeometry,
    InvalidLineTopology,
    InvalidCircleGeometry,
    InvalidCircleTopology,
    InvalidArcGeometry,
    InvalidArcTopology,
    InvalidTriangleGeometry,
    InvalidTriangleTopology,
    EntityStorePoisoned,
}

impl std::fmt::Display for FeatureOrchestrationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidLineGeometry => write!(f, "invalid line geometry"),
            Self::InvalidLineTopology => write!(f, "invalid line topology"),
            Self::InvalidCircleGeometry => write!(f, "invalid circle geometry"),
            Self::InvalidCircleTopology => write!(f, "invalid circle topology"),
            Self::InvalidArcGeometry => write!(f, "invalid arc geometry"),
            Self::InvalidArcTopology => write!(f, "invalid arc topology"),
            Self::InvalidTriangleGeometry => write!(f, "invalid triangle geometry"),
            Self::InvalidTriangleTopology => write!(f, "invalid triangle topology"),
            Self::EntityStorePoisoned => write!(f, "entity store poisoned"),
        }
    }
}

impl std::error::Error for FeatureOrchestrationError {}

impl From<GeometryOrchestrationError> for FeatureOrchestrationError {
    fn from(value: GeometryOrchestrationError) -> Self {
        match value {
            GeometryOrchestrationError::InvalidLineEndpoints => Self::InvalidLineGeometry,
            GeometryOrchestrationError::InvalidCircleParameters => Self::InvalidCircleGeometry,
            GeometryOrchestrationError::InvalidArcParameters => Self::InvalidArcGeometry,
            GeometryOrchestrationError::InvalidTriangleVertices => Self::InvalidTriangleGeometry,
        }
    }
}

impl From<TopologyOrchestrationError> for FeatureOrchestrationError {
    fn from(value: TopologyOrchestrationError) -> Self {
        match value {
            TopologyOrchestrationError::InvalidLineTopology => Self::InvalidLineTopology,
            TopologyOrchestrationError::InvalidArcTopology => Self::InvalidArcTopology,
            TopologyOrchestrationError::InvalidCircleTopology => Self::InvalidCircleTopology,
            TopologyOrchestrationError::InvalidTriangleTopology => Self::InvalidTriangleTopology,
        }
    }
}

pub trait FeatureCommandOrchestration {
    fn create_line_feature(
        &self,
        request: CreateLineFeatureRequest,
    ) -> Result<CreateLineFeatureResult, FeatureOrchestrationError>;

    fn create_circle_feature(
        &self,
        request: CreateCircleFeatureRequest,
    ) -> Result<CreateCircleFeatureResult, FeatureOrchestrationError>;

    fn create_arc_feature(
        &self,
        request: CreateArcFeatureRequest,
    ) -> Result<CreateArcFeatureResult, FeatureOrchestrationError>;
}

pub(crate) trait LineEntityStorePort {
    fn insert_line_entity(
        &self,
        entity: StoredLineEntity,
        feature_name: String,
    ) -> Result<StoredLineEntityDto, FeatureOrchestrationError>;
    #[cfg(test)]
    fn contains(&self, entity_id: EntityId) -> Result<bool, FeatureOrchestrationError>;
}

pub(crate) trait CurveTopologyStorePort {
    fn insert_curve_topology(
        &self,
        entity_id: EntityId,
        brep: StoredCurveTopology,
        valid: bool,
    ) -> Result<StoredCurveTopologyDto, FeatureOrchestrationError>;
    #[cfg(test)]
    fn contains_topology(&self, entity_id: EntityId) -> Result<bool, FeatureOrchestrationError>;
}

pub(crate) trait CircleEntityStorePort {
    fn insert_circle_entity(
        &self,
        entity: StoredCircleEntity,
        feature_name: String,
    ) -> Result<StoredCircleEntityDto, FeatureOrchestrationError>;
    #[cfg(test)]
    fn contains_circle(&self, entity_id: EntityId) -> Result<bool, FeatureOrchestrationError>;
}

pub(crate) trait ArcEntityStorePort {
    fn insert_arc_entity(
        &self,
        entity: StoredArcEntity,
        feature_name: String,
    ) -> Result<StoredArcEntityDto, FeatureOrchestrationError>;
    #[cfg(test)]
    fn contains_arc(&self, entity_id: EntityId) -> Result<bool, FeatureOrchestrationError>;
}

#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct InMemoryLineEntityStore;

#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct InMemoryCurveTopologyStore;

#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct InMemoryCircleEntityStore;

#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct InMemoryArcEntityStore;

impl LineEntityStorePort for InMemoryLineEntityStore {
    fn insert_line_entity(
        &self,
        entity: StoredLineEntity,
        feature_name: String,
    ) -> Result<StoredLineEntityDto, FeatureOrchestrationError> {
        let dto = StoredLineEntityDto {
            entity_id: entity.id(),
            feature_name,
            start: [
                entity.geometry().start_point().x(),
                entity.geometry().start_point().y(),
                entity.geometry().start_point().z(),
            ],
            end: [
                entity.geometry().end_point().x(),
                entity.geometry().end_point().y(),
                entity.geometry().end_point().z(),
            ],
            color: entity.display().color,
            line_style: entity.display().line_style,
            line_width: entity.display().line_width,
            visible: entity.display().visible,
        };

        let mut store = line_entity_store()
            .lock()
            .map_err(|_| FeatureOrchestrationError::EntityStorePoisoned)?;
        store.insert(entity.id(), entity);
        Ok(dto)
    }

    #[cfg(test)]
    fn contains(&self, entity_id: EntityId) -> Result<bool, FeatureOrchestrationError> {
        let store = line_entity_store()
            .lock()
            .map_err(|_| FeatureOrchestrationError::EntityStorePoisoned)?;
        Ok(store.contains_key(&entity_id))
    }
}

impl CurveTopologyStorePort for InMemoryCurveTopologyStore {
    fn insert_curve_topology(
        &self,
        entity_id: EntityId,
        brep: StoredCurveTopology,
        valid: bool,
    ) -> Result<StoredCurveTopologyDto, FeatureOrchestrationError> {
        let mut store = curve_topology_store()
            .lock()
            .map_err(|_| FeatureOrchestrationError::EntityStorePoisoned)?;
        store.insert(entity_id, brep);
        Ok(StoredCurveTopologyDto { valid })
    }

    #[cfg(test)]
    fn contains_topology(&self, entity_id: EntityId) -> Result<bool, FeatureOrchestrationError> {
        let store = curve_topology_store()
            .lock()
            .map_err(|_| FeatureOrchestrationError::EntityStorePoisoned)?;
        Ok(store.contains_key(&entity_id))
    }
}

impl CircleEntityStorePort for InMemoryCircleEntityStore {
    fn insert_circle_entity(
        &self,
        entity: StoredCircleEntity,
        feature_name: String,
    ) -> Result<StoredCircleEntityDto, FeatureOrchestrationError> {
        let center = Circle3DProperties::center(entity.geometry());
        let axis = Circle3DProperties::axis(entity.geometry());
        let dto = StoredCircleEntityDto {
            entity_id: entity.id(),
            feature_name,
            center: [center.x(), center.y(), center.z()],
            radius: Circle3DProperties::radius(entity.geometry()),
            axis: [axis.x(), axis.y(), axis.z()],
            color: entity.display().color,
            line_style: entity.display().line_style,
            line_width: entity.display().line_width,
            visible: entity.display().visible,
        };

        let mut store = circle_entity_store()
            .lock()
            .map_err(|_| FeatureOrchestrationError::EntityStorePoisoned)?;
        store.insert(entity.id(), entity);
        Ok(dto)
    }

    #[cfg(test)]
    fn contains_circle(&self, entity_id: EntityId) -> Result<bool, FeatureOrchestrationError> {
        let store = circle_entity_store()
            .lock()
            .map_err(|_| FeatureOrchestrationError::EntityStorePoisoned)?;
        Ok(store.contains_key(&entity_id))
    }
}

impl ArcEntityStorePort for InMemoryArcEntityStore {
    fn insert_arc_entity(
        &self,
        entity: StoredArcEntity,
        feature_name: String,
    ) -> Result<StoredArcEntityDto, FeatureOrchestrationError> {
        let center = Arc3DProperties::center(entity.geometry());
        let normal = entity.geometry().normal().as_vector();
        let start_direction = entity.geometry().start_direction().as_vector();
        let dto = StoredArcEntityDto {
            entity_id: entity.id(),
            feature_name,
            center: [center.x(), center.y(), center.z()],
            radius: Arc3DProperties::radius(entity.geometry()),
            start_angle_radians: entity.geometry().start_angle().to_radians(),
            end_angle_radians: entity.geometry().end_angle().to_radians(),
            normal: [normal.x(), normal.y(), normal.z()],
            start_direction: [
                start_direction.x(),
                start_direction.y(),
                start_direction.z(),
            ],
            color: entity.display().color,
            line_style: entity.display().line_style,
            line_width: entity.display().line_width,
            visible: entity.display().visible,
        };

        let mut store = arc_entity_store()
            .lock()
            .map_err(|_| FeatureOrchestrationError::EntityStorePoisoned)?;
        store.insert(entity.id(), entity);
        Ok(dto)
    }

    #[cfg(test)]
    fn contains_arc(&self, entity_id: EntityId) -> Result<bool, FeatureOrchestrationError> {
        let store = arc_entity_store()
            .lock()
            .map_err(|_| FeatureOrchestrationError::EntityStorePoisoned)?;
        Ok(store.contains_key(&entity_id))
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct FeatureOrchestrator;

impl FeatureCommandOrchestration for FeatureOrchestrator {
    fn create_line_feature(
        &self,
        request: CreateLineFeatureRequest,
    ) -> Result<CreateLineFeatureResult, FeatureOrchestrationError> {
        let geometry = GeometryOrchestrator.create_line_geometry(CreateLineGeometryRequest {
            start: request.start,
            end: request.end,
        })?;

        let topology = TopologyOrchestrator.create_line_topology(CreateLineTopologyRequest {
            line: geometry.line,
            tolerance: request.tolerance,
        })?;

        let entity = GeometricEntity::from_feature_output(
            geometry.line,
            &request.feature_id,
            request.output_index,
            &request.local_key,
        );
        let topology_dto = InMemoryCurveTopologyStore.insert_curve_topology(
            entity.id(),
            topology.brep,
            topology.validation.is_valid(),
        )?;
        let dto = InMemoryLineEntityStore.insert_line_entity(entity, request.feature_name)?;

        Ok(CreateLineFeatureResult {
            entity: dto,
            topology: topology_dto,
        })
    }

    fn create_circle_feature(
        &self,
        request: CreateCircleFeatureRequest,
    ) -> Result<CreateCircleFeatureResult, FeatureOrchestrationError> {
        let geometry =
            GeometryOrchestrator.create_circle_geometry(CreateCircleGeometryRequest {
                center: request.center,
                radius: request.radius,
            })?;

        let topology =
            TopologyOrchestrator.create_circle_topology(CreateCircleTopologyRequest {
                circle: geometry.circle,
                tolerance: request.tolerance,
            })?;

        let entity = GeometricEntity::from_feature_output(
            geometry.circle,
            &request.feature_id,
            request.output_index,
            &request.local_key,
        );
        let topology_dto = InMemoryCurveTopologyStore.insert_curve_topology(
            entity.id(),
            topology.brep,
            topology.validation.is_valid(),
        )?;
        let dto = InMemoryCircleEntityStore.insert_circle_entity(entity, request.feature_name)?;

        Ok(CreateCircleFeatureResult {
            entity: dto,
            topology: topology_dto,
        })
    }

    fn create_arc_feature(
        &self,
        request: CreateArcFeatureRequest,
    ) -> Result<CreateArcFeatureResult, FeatureOrchestrationError> {
        let geometry = GeometryOrchestrator.create_arc_geometry(CreateArcGeometryRequest {
            center: request.center,
            radius: request.radius,
            start_angle_radians: request.start_angle_radians,
            end_angle_radians: request.end_angle_radians,
        })?;

        let topology = TopologyOrchestrator.create_arc_topology(CreateArcTopologyRequest {
            arc: geometry.arc,
            tolerance: request.tolerance,
        })?;

        let entity = GeometricEntity::from_feature_output(
            geometry.arc,
            &request.feature_id,
            request.output_index,
            &request.local_key,
        );
        let topology_dto = InMemoryCurveTopologyStore.insert_curve_topology(
            entity.id(),
            topology.brep,
            topology.validation.is_valid(),
        )?;
        let dto = InMemoryArcEntityStore.insert_arc_entity(entity, request.feature_name)?;

        Ok(CreateArcFeatureResult {
            entity: dto,
            topology: topology_dto,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ArcEntityStorePort, CircleEntityStorePort, CreateArcFeatureRequest,
        CreateCircleFeatureRequest, CreateLineFeatureRequest, CurveTopologyStorePort,
        FeatureCommandOrchestration, FeatureOrchestrator, InMemoryArcEntityStore,
        InMemoryCircleEntityStore, InMemoryCurveTopologyStore, InMemoryLineEntityStore,
        LineEntityStorePort,
    };
    use crate::model_tolerance::ModelTolerance;

    #[test]
    fn create_line_feature_stores_entity_and_returns_line_dto() {
        let result = FeatureOrchestrator
            .create_line_feature(CreateLineFeatureRequest {
                feature_id: "debug_line".to_string(),
                feature_name: "Debug Line".to_string(),
                output_index: 0,
                local_key: "line_a".to_string(),
                start: [-50.0, 0.0, 0.0],
                end: [50.0, 0.0, 0.0],
                tolerance: ModelTolerance::DEFAULT,
            })
            .expect("line feature creation should succeed");

        assert_eq!(result.entity.feature_name, "Debug Line");
        assert_eq!(result.entity.start, [-50.0, 0.0, 0.0]);
        assert_eq!(result.entity.end, [50.0, 0.0, 0.0]);
        assert!(result.topology.valid);
        assert!(
            InMemoryLineEntityStore
                .contains(result.entity.entity_id)
                .expect("entity store should be readable")
        );
        assert!(
            InMemoryCurveTopologyStore
                .contains_topology(result.entity.entity_id)
                .expect("topology store should be readable")
        );
    }

    #[test]
    fn create_circle_feature_stores_entity_and_returns_circle_dto() {
        let result = FeatureOrchestrator
            .create_circle_feature(CreateCircleFeatureRequest {
                feature_id: "debug_circle".to_string(),
                feature_name: "Debug Circle".to_string(),
                output_index: 0,
                local_key: "circle_a".to_string(),
                center: [0.0, 0.0, 0.0],
                radius: 5.0,
                tolerance: ModelTolerance::DEFAULT,
            })
            .expect("circle feature creation should succeed");

        assert_eq!(result.entity.feature_name, "Debug Circle");
        assert_eq!(result.entity.center, [0.0, 0.0, 0.0]);
        assert_eq!(result.entity.radius, 5.0);
        assert!(result.topology.valid);
        assert!(
            InMemoryCircleEntityStore
                .contains_circle(result.entity.entity_id)
                .expect("circle entity store should be readable")
        );
        assert!(
            InMemoryCurveTopologyStore
                .contains_topology(result.entity.entity_id)
                .expect("topology store should be readable")
        );
    }

    #[test]
    fn create_arc_feature_stores_entity_and_returns_arc_dto() {
        let result = FeatureOrchestrator
            .create_arc_feature(CreateArcFeatureRequest {
                feature_id: "debug_arc".to_string(),
                feature_name: "Debug Arc".to_string(),
                output_index: 0,
                local_key: "arc_a".to_string(),
                center: [0.0, 0.0, 0.0],
                radius: 1.5,
                start_angle_radians: 0.0,
                end_angle_radians: std::f64::consts::FRAC_PI_2,
                tolerance: ModelTolerance::DEFAULT,
            })
            .expect("arc feature creation should succeed");

        assert_eq!(result.entity.feature_name, "Debug Arc");
        assert_eq!(result.entity.center, [0.0, 0.0, 0.0]);
        assert_eq!(result.entity.radius, 1.5);
        assert!(result.topology.valid);
        assert!(
            InMemoryArcEntityStore
                .contains_arc(result.entity.entity_id)
                .expect("arc entity store should be readable")
        );
        assert!(
            InMemoryCurveTopologyStore
                .contains_topology(result.entity.entity_id)
                .expect("topology store should be readable")
        );
    }
}
