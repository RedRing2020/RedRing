//! geo_shapes - 形状の層のクレート
//!
//! 基本の形状（直線・円・楕円・解析的な曲面）と NURBS の曲線・曲面の、どちらの型も持つ形状を提供する。
//! 現在の提供:
//! - CurveRef: 稜線が参照する母曲線
//! - SurfaceRef: 面が載る曲面
//! - ExtrusionSurface3D: 押し出しの面
//! - RevolutionSurface3D: 回転の面

pub mod curve_ref;
pub mod extrusion_surface_3d;
pub mod revolution_surface_3d;
pub mod surface_ref;

pub use curve_ref::CurveRef;
pub use extrusion_surface_3d::ExtrusionSurface3D;
pub use revolution_surface_3d::RevolutionSurface3D;
pub use surface_ref::SurfaceRef;

// CurveRef・SurfaceRef が持つ形状の型（crate の中だけで使う）
pub(crate) use geo_nurbs::{NurbsCurve3D, NurbsSurface3D, SurfaceSide};
pub(crate) use geo_primitives::{
    Circle3D, ConicalSurface3D, CylindricalSurface3D, Ellipse3D, InfiniteLine3D, Plane3D,
    SphericalSurface3D, TorusSurface3D,
};
