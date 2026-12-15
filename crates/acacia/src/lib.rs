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

/// Math primitives: glam's linear-algebra types, canonical geometry bounds, and [`Uuid`].
pub mod mathematics {
    pub use acacia_core::{Aabb2D, Aabb3D, BoundsInt, Frustum, Plane, Rect, RectInt};
    pub use glam::*;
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
        ParticleEffect, ParticleEmitParams, ParticleFinishedAction, ParticleParameter, ParticleParameters,
        ParticleSeedMode, ParticleStopBehavior, ParticleSystemState, ParticleValue, RandomMode, RenderConfig,
        RenderMode, RotationModifier, Severity, ShapeOptions, SimulationSpace, SizeModifier, SortMode, StretchConfig,
        SubEmitterDesc, SubEmitterEventDesc, TextureSheetModifier, TrailConfig, ValidationTarget, ValueType,
        VelocityModifier, VfxBudget, VfxPlugin, VfxRenderPlugin, decode_effect, unstable, validate_effect,
        validate_effect_for,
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
    pub use acacia_physics3d::*;
    pub use acacia_physics3d_rapier::PhysicsPlugin3D;
}
/// 2D physics: the backend-agnostic API from `acacia-physics2d`, plus the
/// rapier-backed [`PhysicsPlugin2D`] from `acacia-physics2d-rapier`.
#[cfg(feature = "acacia-physics2d")]
pub mod physics2d {
    pub use acacia_physics2d::*;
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
