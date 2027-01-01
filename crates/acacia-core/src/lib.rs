#![cfg_attr(not(feature = "std"), no_std)]
#![warn(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    clippy::alloc_instead_of_core
)]

extern crate alloc;

#[cfg(all(test, not(feature = "std")))]
extern crate std;

#[doc(hidden)]
pub mod __private;
mod aabb3d;
pub mod acacia_math;
pub mod asset_id;
mod asset_resolution;
pub mod asset_state;
mod bool_vector;
mod bounds_int;
mod capsule;
mod circle;
pub mod clock;
pub mod color;
pub mod compression;
pub mod cursor;
pub mod dependency_graph;
pub mod entity;
mod frustum;
mod geometry;
pub mod graph;
pub mod graphics;
pub mod hash;
mod matrix3x2;
mod matrix4x4;
mod mesh_ref;
mod node_pose;
mod noise;
mod object_pool;
mod oriented_box;
pub mod persistence;
pub mod physics;
pub mod playback;
mod quaternion;
pub mod random;
mod range_int;
mod ray;
mod ray2d;
mod rect;
mod rect_int;
mod ring_buffer;
mod seeded_random;
mod setting;
mod skin;
pub mod slot_map;
mod sphere;
mod task;
mod texture_ref;
mod triangle;
mod tuple_serde;
mod vector;
mod vector_int;
mod window_id;
#[cfg(feature = "std")]
mod worker_pool;

pub use aabb3d::Aabb3D;
pub use acacia_reflect::component;
pub use acacia_reflect::{
    CloneBehavior, CloneFn, ComponentInfo, ComponentRegistry, ComponentTypeId, DropFn, RemovalPolicy,
    RequiredComponent, RequiredDefaultFn, TypedComponentTypeId,
};
pub use asset_id::{Asset, AssetId, AssetIdParseError, AssetRef, AssetTypeId, Resource};
pub use asset_resolution::{AssetReferenceResolution, resolve_asset_reference};
pub use asset_state::AssetState;
pub use bool_vector::{BVec2, BVec3};
pub use bounds_int::BoundsInt;
pub use capsule::Capsule;
pub use circle::Circle;
pub use clock::{ClockId, ClockIdError};
pub use color::{Color, Color32};
pub use compression::PackCompression;
pub use cursor::CursorLockMode;
pub use dependency_graph::{DependencyGraph, DependencyGraphError};
pub use entity::{ArchetypeId, Entity, EntityId, EntityMeta};
pub use frustum::{Frustum, Plane};
pub use geometry::{Geometry2D, Geometry3D};
pub use graph::{DiagnosticSeverity, PortCapacity, PortDirection, VariableScope};
pub use graphics::{
    AlphaMode, CompareFunction, DevicePreference, FilterMode, FrontFace, GizmoPivotMode, GizmoTool,
    GraphicsBackendPreference, HeightmapFormat, MaterialPipelineKind, ShaderBackend, ShadowCastingMode,
    SoftwareAdapterPolicy, TextureColorSpace, TextureWrapMode, TransformSpace,
};
pub use hash::{Fnv1a64, fnv1a32, fnv1a64};
pub use matrix3x2::Matrix3x2;
pub use matrix4x4::Matrix4x4;
pub use mesh_ref::{MeshKind, MeshRef};
pub use node_pose::{NodePose2D, NodePose3D};
pub use noise::Noise;
pub use object_pool::ObjectPool;
pub use oriented_box::OrientedBox;
pub use persistence::{
    AutoSaveConfig, MAX_SLOT_NAME_LEN, OptionsChangedHandle, PersistenceError, PersistenceFieldSchema,
    PersistenceTypeSchema, RawAutoSaveConfig, SaveDocument, SaveMetadata, SavePayload, SaveReadResult, SaveSlotInfo,
    SaveStorageAvailability, SaveStorageStatus, SaveTask, SaveThumbnail, validate_slot_name,
};
pub use physics::{BodyType, CombineMode, PhysicsEventPhase};
pub use quaternion::Quaternion;
pub use range_int::RangeInt;
pub use ray::Ray;
pub use ray2d::Ray2D;
pub use rect::Rect;
pub use rect_int::RectInt;
pub use ring_buffer::{OverflowPolicy, RingBuffer};
pub use seeded_random::SeededRandom;
pub use setting::{
    SettingBlend, SettingBlock, SettingEnumValue, SettingError, SettingErrorCode, SettingField, SettingOverride,
    SettingRange, SettingSchema, SettingValue, SettingValueKind,
};
pub use skin::{SkinInfluence, SkinInfluences, SkinInfluencesError};
pub use slot_map::SlotTable;
pub use sphere::Sphere;
pub use task::{Task, TaskHandle};
pub use texture_ref::{TextureKind, TextureRef};
pub use triangle::Triangle;
pub use vector::{Vector2, Vector3, Vector4};
pub use vector_int::{Vector2Int, Vector3Int};
pub use window_id::WindowId;
#[cfg(feature = "std")]
pub use worker_pool::{JobHandle, JobPanicked, WorkerPool};

pub use __private::set_fresh_id_seed;

pub mod engine;
pub mod script;

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;
