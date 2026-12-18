#![forbid(unsafe_code)]
#![cfg_attr(not(feature = "std"), no_std)]
#![warn(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    clippy::alloc_instead_of_core
)]

//! Acacia engine facade: the Rust-library distribution surface for games. The
//! feature lattice below is generated from the engine-package catalog; every
//! feature name is an engine package id — the same vocabulary a C# game names
//! in `acacia.toml`.

extern crate alloc;

#[cfg(all(test, not(feature = "std")))]
extern crate std;

pub use acacia_app as app;
pub use acacia_asset as asset;
pub use acacia_core as core;
pub use acacia_curve as curve;
pub use acacia_curve::{Curve, CurveInterpolation, CurveKey, Ease, EaseDirection, StepPosition, ValueCurve};
pub use acacia_ecs as ecs;
pub use acacia_loader as loader;
pub use acacia_node as node;
pub mod profiler;
pub use acacia_value as value;

/// What the engine's macros expand through in a game, which names no engine
/// crate but this one. Not an API: its paths change with the macros.
#[doc(hidden)]
pub mod __private {
    #[cfg(feature = "acacia-networking")]
    pub use acacia_net as net;
    pub use acacia_script_rs::__private as script;
}

/// Math primitives: glam's linear-algebra types, canonical geometry bounds, and [`Uuid`].
pub mod mathematics {
    pub use acacia_core::{Aabb2D, Aabb3D, BoundsInt, Frustum, Plane, Rect, RectInt};
    pub use glam::{
        Affine2, Affine3A, BVec2, BVec3, BVec3A, BVec4, BVec4A, DAffine2, DAffine3, DMat2, DMat3, DMat4, DQuat, DVec2,
        DVec3, DVec4, EulerRot, I8Vec2, I8Vec3, I8Vec4, I16Vec2, I16Vec3, I16Vec4, I64Vec2, I64Vec3, I64Vec4, IVec2,
        IVec3, IVec4, Mat2, Mat3, Mat3A, Mat4, Quat, U8Vec2, U8Vec3, U8Vec4, U16Vec2, U16Vec3, U16Vec4, U64Vec2,
        U64Vec3, U64Vec4, UVec2, UVec3, UVec4, Vec2, Vec2Swizzles, Vec3, Vec3A, Vec3Swizzles, Vec4, Vec4Swizzles,
        dmat2, dmat3, dmat4, dquat, dvec2, dvec3, dvec4, i8vec2, i8vec3, i8vec4, i16vec2, i16vec3, i16vec4, i64vec2,
        i64vec3, i64vec4, ivec2, ivec3, ivec4, mat2, mat3, mat3a, mat4, quat, u8vec2, u8vec3, u8vec4, u16vec2, u16vec3,
        u16vec4, u64vec2, u64vec3, u64vec4, uvec2, uvec3, uvec4, vec2, vec3, vec3a, vec4,
    };
    pub use uuid::Uuid;
}

#[cfg(feature = "acacia-animation2d")]
pub use acacia_animation2d as animation2d;
#[cfg(feature = "acacia-audio")]
pub use acacia_audio as audio;
#[cfg(feature = "acacia-rendering")]
pub use acacia_gizmos as gizmos;
#[cfg(feature = "acacia-rendering")]
pub use acacia_gpu as gpu;
#[cfg(feature = "acacia-graph")]
pub use acacia_graph_view_ui as graph;
#[cfg(feature = "acacia-rendering")]
pub use acacia_image as image;
#[cfg(feature = "acacia-input")]
pub use acacia_input as input;
#[cfg(feature = "acacia-lighting2d")]
pub use acacia_light2d as lighting2d;
#[cfg(feature = "acacia-rendering3d")]
pub use acacia_light3d as lighting3d;
#[cfg(feature = "acacia-rendering3d")]
pub use acacia_line as line;
#[cfg(feature = "acacia-rendering3d")]
pub use acacia_material as material;
#[cfg(feature = "acacia-rendering3d")]
pub use acacia_mesh as mesh;
#[cfg(feature = "acacia-post")]
pub use acacia_post as post;
#[cfg(feature = "acacia-rendering")]
pub use acacia_render as rendering;
#[cfg(feature = "acacia-rendering2d")]
pub use acacia_render2d as rendering2d;
#[cfg(feature = "acacia-rendering3d")]
pub use acacia_render3d as rendering3d;
#[cfg(feature = "acacia-rendering")]
pub use acacia_shader as shader;
#[cfg(feature = "acacia-tilemap")]
pub use acacia_tilemap as tilemap2d;
#[cfg(feature = "acacia-tilemap3d")]
pub use acacia_tilemap::tilemap3d;
#[cfg(feature = "acacia-ui")]
pub use acacia_ui as ui;
#[cfg(any(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
pub mod particles {
    #[cfg(feature = "acacia-particles2d")]
    pub use acacia_particles2d::{
        CpuParticleSystem2D, GpuParticleSystem2D, Particle2D, ParticleCollisionEvent2D, ParticleDeathEvent2D,
        ParticleEmitParams2D, ParticlePlugin2D, ParticleRenderPlugin2D, ParticleSystemFinishedEvent2D,
    };
    #[cfg(feature = "acacia-particles3d")]
    pub use acacia_particles3d::{
        CpuParticleSystem3D, GpuParticleSystem3D, Particle3D, ParticleCollisionEvent3D, ParticleDeathEvent3D,
        ParticleEmitParams3D, ParticlePlugin3D, ParticleRenderPlugin3D, ParticleSystemFinishedEvent3D,
    };
    pub use acacia_vfx::{
        BlendMode, Burst, CAPABILITIES, CURRENT_SCHEMA, Capability, CollisionConfig, CollisionMode, ColorModifier,
        CullingConfig, Curve, CurveKey, DEFAULT_CPU_BUDGET_BYTES, DEFAULT_GLOBAL_PARTICLE_BUDGET,
        DEFAULT_GPU_BUDGET_BYTES, Diagnostic, DragModifier, EffectDecodeError, EffectReport, EmissionConfig, EmitFrom,
        EmitterShapeDesc, EventConfig, ForceModifier, GravityModifier, InheritModeDesc, InheritVelocityModifier,
        InitialValues, LifecycleConfig, LimitVelocityModifier, LodConfig, MeshRef, ModifierDesc, NoiseModifier,
        PARTICLE_SIMULATE_SET, ParameterDecl, Particle, ParticleBackend, ParticleColor, ParticleDimension,
        ParticleEffect, ParticleEmitParams, ParticleFinishedAction, ParticleParameter, ParticleParameterOverrides,
        ParticleParameters, ParticleParametersMut, ParticleSeedMode, ParticleStopBehavior, ParticleSystemState,
        ParticleValue, RandomMode, RenderConfig, RenderMode, RotationModifier, Severity, ShapeOptions, SimulationSpace,
        SizeModifier, SortMode, StretchConfig, SubEmitterDesc, SubEmitterEventDesc, TextureSheetModifier, TrailConfig,
        ValidationTarget, ValueType, VelocityModifier, VfxBudget, VfxPlugin, VfxRenderPlugin, decode_effect, unstable,
        validate_effect, validate_effect_for,
    };
}
#[cfg(feature = "acacia-video")]
pub use acacia_video as video;
#[cfg(feature = "acacia-water")]
pub use acacia_water as water;
#[cfg(feature = "acacia-window")]
pub use acacia_window as window;
/// 3D physics: the backend-agnostic API from `acacia-physics3d`, plus the
/// rapier-backed [`PhysicsPlugin3D`] from `acacia-physics3d-rapier`.
#[cfg(feature = "acacia-physics3d")]
pub mod physics3d {
    pub use acacia_physics3d::{
        CharacterController3D, CharacterMotionBuffer3D, CharacterShape3D, Collider3D, ColliderProps3D,
        CollisionEvent3D, ContactPoint3D, DebugDrawBuffer, DebugDrawCommand, ForceBuffer3D, ForceEntry3D, Joint3D,
        JointAxesMask, JointBrokenEvent3D, JointType3D, PhysicsBackend3D, PhysicsDebugConfig, PhysicsDebugFlags,
        PhysicsHit3D, PhysicsLayerMask, PhysicsOverlap3D, PhysicsQueryFilter3D, PhysicsSettings3D, PhysicsWorld3D,
        QueryShape3D, QueryTriggerMode3D, Rigidbody3D, TriggerEvent3D, backend, character_clear_deactivated_3d,
        character_move_3d, components, events, joint_break_check_3d, joint_sync_3d, node_descriptors,
        physics_cleanup_3d, physics_debug_draw, physics_publish_events_3d, physics_step_3d, physics_sync_3d,
        physics_writeback_3d, queries, register_character_controller_descriptor_3d, register_collider_descriptor_3d,
        register_collider_props_descriptor_3d, register_physics_3d_inspection, register_rigidbody_descriptor_3d,
        resources, systems,
    };
    pub use acacia_physics3d_rapier::PhysicsPlugin3D;
}
/// 2D physics: the backend-agnostic API from `acacia-physics2d`, plus the
/// rapier-backed [`PhysicsPlugin2D`] from `acacia-physics2d-rapier`.
#[cfg(feature = "acacia-physics2d")]
pub mod physics2d {
    pub use acacia_physics2d::{
        AppPhysicsExt2D, CharacterController2D, CharacterMotionBuffer2D, CharacterShape2D, Collider2D, ColliderProps2D,
        CollisionEvent2D, ContactPoint2D, ForceBuffer2D, ForceEntry2D, Interpolation, Joint2D, JointBrokenEvent2D,
        JointType2D, PhysicsBackend2D, PhysicsBackendFactory2D, PhysicsHit2D, PhysicsLayerMask, PhysicsOverlap2D,
        PhysicsQueryFilter2D, PhysicsSettings2D, PhysicsSyncScratch2D, PhysicsWorld2D, PhysicsWorlds2D,
        PrevWorldTransform2D, QueryShape2D, QueryTriggerMode2D, Rigidbody2D, SimulationMode2D, TriggerEvent2D,
        WorldId2D, app_ext, backend, character_clear_deactivated_2d, character_move_2d, components, events,
        joint_break_check_2d, joint_sync_2d, node_descriptors, physics_cleanup_2d, physics_publish_events_2d,
        physics_step_2d, physics_sync_2d, physics_writeback_2d, queries, register_character_controller_descriptor_2d,
        register_collider_descriptor_2d, register_collider_props_descriptor_2d, register_physics_2d_inspection,
        register_rigidbody_descriptor_2d, resources, systems,
    };
    pub use acacia_physics2d_rapier::PhysicsPlugin2D;
}
#[cfg(feature = "acacia-animation3d")]
pub use acacia_animation3d as animation3d;
#[cfg(feature = "acacia-behavior")]
pub use acacia_behavior as behavior;
#[cfg(feature = "acacia-cloth")]
pub use acacia_cloth_runtime as cloth;
#[cfg(feature = "acacia-collections")]
pub use acacia_collections as collections;
#[cfg(feature = "acacia-environment3d")]
pub use acacia_environment as environment;
#[cfg(feature = "acacia-http-server")]
pub use acacia_http_server as http_server;
#[cfg(feature = "acacia-navigation")]
pub use acacia_navigation as navigation;

#[cfg(feature = "acacia-navigation2d")]
pub use acacia_navigation2d as navigation2d;
#[cfg(feature = "acacia-navigation3d")]
pub use acacia_navigation3d as navigation3d;
#[cfg(feature = "acacia-networking")]
pub use acacia_net as networking;
#[cfg(feature = "acacia-persistence")]
pub use acacia_storage as persistence;
#[cfg(feature = "acacia-terrain3d")]
pub use acacia_terrain_runtime as terrain3d;
#[cfg(feature = "acacia-tweening")]
pub use acacia_tween as tweening;

#[cfg(feature = "acacia-terrain2d")]
pub use acacia_terrain_runtime::terrain2d;
