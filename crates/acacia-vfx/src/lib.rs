//! Particle effects for the acacia engine.
//!
//! A [`ParticleEffect`] asset describes what an emitter spawns, how its
//! particles behave and how they draw. A particle system component plays one
//! effect on a node. Dimension-specific components choose the backend
//! ([`ParticleBackend`]); [`VfxPlugin`] supplies their shared simulation
//! resources and [`VfxRenderPlugin`] draws their registered views.
//!
//! The crate root is the whole supported API, frozen as [`spec`] describes.
//! [`unstable`] holds engine tooling hooks that may change in any release.

#![deny(unsafe_code)]
#[cfg(test)]
#[path = "tests/authored_ledger/mod.rs"]
mod authored_ledger;
#[cfg(any(feature = "ui-authoring", feature = "ui"))]
mod authoring;
mod budget;
mod buffer;
mod compiled;
#[cfg(test)]
#[path = "tests/curve/mod.rs"]
mod curve_tests;
mod effect;
mod emitter;
mod events;
mod geometry;
mod gpu;
mod instance;
mod kill;
mod loader;
mod lod;
mod mesh_source;
mod node_descriptors;
mod parameters;
mod plugin;
mod random;
mod render;
mod render_gpu;
#[cfg(any(feature = "shader-authoring", test))]
mod shader_registry;
mod simulate;
mod space;
mod sub_emitter;
#[cfg(test)]
#[path = "tests/support/mod.rs"]
mod test_support;
#[cfg(feature = "ui")]
mod ui;
mod validate;
mod value;

pub use acacia_curve::{Curve, CurveKey};
pub use budget::{
    CullingConfig, DEFAULT_CPU_BUDGET_BYTES, DEFAULT_GLOBAL_PARTICLE_BUDGET, DEFAULT_GPU_BUDGET_BYTES, VfxBudget,
};
pub use effect::{
    BlendMode, Burst, CURRENT_SCHEMA, ColorModifier, DragModifier, EffectDecodeError, EmissionConfig, EmitFrom,
    EmitterShapeDesc, ForceModifier, GravityModifier, InheritModeDesc, InheritVelocityModifier, InitialValues,
    LifecycleConfig, LimitVelocityModifier, MeshRef, ModifierDesc, NoiseModifier, ParticleEffect, RenderConfig,
    RenderMode, RotationModifier, ShapeOptions, SimulationSpace, SizeModifier, SortMode, StretchConfig, SubEmitterDesc,
    SubEmitterEventDesc, TextureSheetModifier, TrailConfig, VelocityModifier, decode_effect,
};
pub use emitter::{EmitParams, EmitterState, FinishedAction, Particle, ParticleBackend, SeedMode, StopBehavior};
pub use events::{CollisionConfig, CollisionMode, EventConfig, ParticleDimension};
pub use lod::LodConfig;
pub use parameters::{ParameterDecl, ParameterId, ParameterOverrides};
pub use plugin::{PARTICLE_SIMULATE_SET, VfxPlugin, VfxRenderPlugin};
pub use validate::{
    CAPABILITIES, Capability, Diagnostic, EffectReport, Severity, ValidationTarget, validate_effect,
    validate_effect_for,
};
pub use value::{ParticleColor, ParticleValue, RandomMode, ValueType};

#[doc = include_str!("../SPEC.md")]
pub mod spec {}

/// Engine tooling hooks: node-descriptor registration for the authoring
/// registry and the shader sources the offline compiler bakes.
///
/// Nothing here is part of the frozen surfaces [`spec`] lists; game code
/// should not depend on it.
#[doc(hidden)]
pub mod unstable {
    #[cfg(feature = "shader-authoring")]
    pub use crate::shader_registry::*;

    /// Authoring metadata and mounted UI extension for `<vfx-view>`.
    #[cfg(any(feature = "ui-authoring", feature = "ui"))]
    pub mod ui {
        pub use crate::authoring::{
            VFX_AUTHORING_OWNER, VFX_AUTHORING_SCHEMA_VERSION, VFX_RUNTIME_EXTENSION, vfx_authoring_fragment,
        };
        #[cfg(feature = "ui")]
        pub use crate::ui::VfxUiExtension;
    }

    /// What a particle system component is built from:
    /// [`define_particle_system!`](crate::define_particle_system) and the
    /// engine-side contract its expansion implements.
    pub mod component_kit {
        pub use crate::buffer::ParticleVec;
        pub use crate::compiled::CompiledEffectCache;
        pub use crate::emitter::system;
        pub use crate::emitter::{
            AuthoredParticleSystem, EmitterCore, ParticleSystemAuthored, ParticleSystemComponent,
        };
        pub use crate::events::kit::ParticleEvents;
        pub use crate::events::{
            CollisionHit, CollisionProvider, publish_collision_to_engine_queue, publish_death_to_engine_queue,
            publish_finished_to_engine_queue,
        };
        pub use crate::geometry::VfxGeometryVertex;
        pub use crate::loader::ParticleEffectLoader;
        pub use crate::mesh_source::{
            MESH_TRIANGLE_GPU_STRIDE, MeshSampleDataCache, MeshTriangleGpu, SurfaceSamples, VfxMeshSource,
        };
        pub use crate::node_descriptors::{ParticleSystemDescriptor, register_particle_system_descriptor};
        pub use crate::plugin::{PARTICLE_BUDGET_ACCOUNT_SET, build_particle_plugin, build_particle_render_plugin};
        pub use crate::render::{VfxViewCamera, VfxViewDescriptor, VfxViewRegistry, VfxViewUniform, register_vfx_view};
        #[cfg(not(target_arch = "wasm32"))]
        pub use crate::render_gpu::read_gpu_pool;
        pub use crate::render_gpu::{prepare_particle_draw_order, register_gpu_particle_system};
        pub use crate::simulate::{
            ParticleOutputs, SimulationInputs, SimulationResources, simulate_particle_system, vfx_budget_account,
        };
        pub use crate::space::SimVec;
        pub use acacia_core::ClockId;
    }

    /// Run the GPU particle executor once, as `PreRender` does: replay every
    /// GPU emitter's recorded frame plan on the world's device.
    pub fn run_gpu_particles(world: &mut acacia_ecs::world::World) {
        crate::render_gpu::prepare_gpu_particles_system(world);
    }

    /// Turn the GPU particle alive-count readback off (or back on), as it is
    /// on the web: a finishing GPU system then waits out the longest lifetime
    /// its particles can have. For the completion tests.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn set_gpu_particle_readback(world: &mut acacia_ecs::world::World, enabled: bool) {
        if enabled {
            world.remove_resource::<crate::render_gpu::GpuReadbackOff>();
        } else {
            world.insert_resource(crate::render_gpu::GpuReadbackOff);
        }
    }
}
