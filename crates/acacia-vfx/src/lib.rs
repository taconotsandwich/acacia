//! Particle effects for the acacia engine.
//!
//! A [`ParticleEffect`] asset describes what an emitter spawns, how its
//! particles behave and how they draw. A particle system component plays one
//! effect on a node. Dimension-specific components choose the backend
//! ([`ParticleBackend`]); [`VfxPlugin`] supplies their shared simulation
//! resources and [`VfxRenderPlugin`] draws their registered views.
//!
//! The crate root is the whole supported API. [`engine`] holds engine
//! tooling hooks that may change in any release.
//!
//! # Model
//!
//! An effect ([`ParticleEffect`], asset type `acacia.vfx.particleeffect`)
//! says what a system spawns, how its particles behave and how they draw. It
//! does not depend on dimension or backend. A particle system is a component
//! on a node that plays one effect. There is one component per dimension and
//! backend:
//!
//! | Component | Package | Simulates on |
//! |---|---|---|
//! | `CpuParticleSystem3D` | `acacia-particles3d` | the CPU |
//! | `GpuParticleSystem3D` | `acacia-particles3d` | the GPU |
//! | `CpuParticleSystem2D` | `acacia-particles2d` | the CPU |
//! | `GpuParticleSystem2D` | `acacia-particles2d` | the GPU |
//!
//! The component type is the backend: a system never changes backend on its
//! own, and swapping one component for the other starts over with no live
//! particles. A node plays at most one particle system per dimension;
//! `acacia-build` fails a build whose node carries a CPU and a GPU system of
//! the same dimension. A node may carry a 2D and a 3D system; they are
//! independent.
//!
//! `ParticleSystem3D` and `ParticleSystem2D` name the two systems of their
//! dimension together. In C# they are the abstract parents of the CPU and GPU
//! types. Their keys (`acacia.particles3d.ParticleSystem3D`,
//! `acacia.particles2d.ParticleSystem2D`) are component groups: a lookup or a
//! component reference typed by a parent accepts a node carrying either
//! system, and a node file that names a parent as a component fails to load
//! with the two systems to choose from.
//!
//! A system's authored fields are per instance, the same on all four (the
//! default in parentheses):
//!
//! - `effect` (nil): the effect to play. A system without an effect spawns
//!   nothing.
//! - `seed` (`0`): the random seed (see
//!   [randomness and seeds](#randomness-and-seeds)).
//! - `seed_mode` ([`Fixed`](ParticleSeedMode::Fixed)): whether every play replays
//!   `seed` or draws a new one.
//! - `max_particles` (`0`): the most particles the system spawns up to; `0`
//!   takes the effect's `lifecycle.max_particles`. Raising it while playing
//!   keeps every live particle; lowering it kills none, and nothing spawns
//!   until fewer are alive.
//! - `auto_play` (`true`): whether a new system starts
//!   [`Playing`](ParticleSystemState::Playing) (otherwise
//!   [`Stopped`](ParticleSystemState::Stopped)).
//! - `simulation_speed` (`1`): how fast the system's time runs relative to the
//!   frame's. A negative or non-finite value counts as `0`.
//! - `sort_layer` (`0`) and `sort_order` (`0`): draw order among systems
//!   (see [drawing](#drawing)).
//! - `finished_action` ([`None`](ParticleFinishedAction::None)): what happens to the
//!   node when the system finishes.
//! - `parameter_overrides` (empty, serialized as `parameters`): per-instance
//!   [parameter](#parameters) overrides.
//!
//! # Backends and dimensions
//!
//! Every combination of dimension (2D, 3D) and backend (CPU, GPU) runs the
//! same core feature set from one compiled program: emission, shapes, initial
//! values, every modifier, sub-emitters, trails, sorting, blending,
//! stretching, texture sheets, local and world space, prewarm and seeking.
//! "The same" means spawn counts, the set of live particles and the playback
//! lifecycle match exactly, and per-particle values match within
//! floating-point tolerance.
//!
//! A backend runs some features the other cannot; those are listed under
//! [backend capabilities](#backend-capabilities). An effect that turns on a
//! feature its system's backend or dimension does not run is an error: the
//! system never falls back to another backend on its own.
//! [`validate_effect_for`] reports it, `acacia-build` fails a build that
//! pairs such an effect with such a system, and at runtime the feature is
//! skipped with a one-time warning.
//!
//! The GPU backend keeps its particles on the device. Its `particle_count` is
//! the device's count as of the latest readback, a few frames behind (and `0`
//! on the web, where there is no readback). A finishing GPU system never
//! finishes before its last particle has died: it finishes once a readback
//! taken after its last spawn counts none, a few frames after the CPU
//! backend would. On the web it waits out the longest lifetime any particle
//! it released could have (an `emit_with` lifetime and parameter values
//! included) and then its sub-emitters' longest, counted from its last spawn.
//! Everything else about its lifecycle is exact.
//!
//! A 2D system lives in the XY plane: its shapes are 2D shapes, its noise is
//! 2D, and its particles never leave the plane. The
//! [`Mesh`](RenderMode::Mesh) render mode draws billboards in 2D-only builds.
//!
//! # Backend capabilities
//!
//! [`CAPABILITIES`] lists the features only some backends run. "2D" says
//! whether 2D systems run the feature on the backends marked; 3D systems run
//! every feature their backend does.
//!
//! | Field | Feature | CPU | GPU | 2D |
//! |---|---|---|---|---|
//! | `collision.mode` | world collision (physics queries whose hits name the collider) | yes | no | yes |
//! | `collision.mode` | depth-buffer collision | no | yes | no |
//! | `events.death` | death events for game code | yes | no | yes |
//! | `events.collision` | collision events for game code | yes | no | yes |
//!
//! Reading and writing individual particles is also CPU-only (see
//! [particle access](#particle-access)).
//!
//! # Playback
//!
//! A system is in one of four [`ParticleSystemState`]s:
//!
//! | State | Simulates | Emits | Draws |
//! |---|---|---|---|
//! | `Playing` | yes | yes | yes |
//! | `Finishing` | yes | no | yes |
//! | `Paused` | no | no | yes |
//! | `Stopped` | no | no | no (no particle is alive) |
//!
//! The operations:
//!
//! - `play`: from `Stopped`, start the effect from the beginning (after its
//!   start delay). From `Paused`, resume where it paused (`Playing` or
//!   `Finishing`). From `Finishing`, start a new play of the effect while the
//!   live particles stay. From `Playing`, nothing.
//! - `pause`: freeze a `Playing` or `Finishing` system, keeping its
//!   particles.
//! - `stop`, or `stop_with` and [`StopEmitting`](ParticleStopBehavior::StopEmitting):
//!   stop emitting; the live particles finish their lifetimes (`Finishing`,
//!   then `Stopped`). A paused system stays paused and finishes once resumed.
//!   This is the default stop.
//! - `stop_with` and
//!   [`StopEmittingAndClear`](ParticleStopBehavior::StopEmittingAndClear): stop at
//!   once and remove every particle (`Stopped`).
//! - `restart(keep_seed)`: remove every particle and play from the beginning.
//! - `clear`: remove every live particle (sub-emitters' included), queued
//!   emit and queued seek, without changing the state.
//! - `simulate(seconds, restart)`: see [time](#time).
//! - `emit` and `emit_with`: see [emission](#emission).
//!
//! A system finishes when it is `Finishing` (its emission ended, or it was
//! stopped with `StopEmitting`), nothing is queued, and its last particle,
//! its sub-emitters' included, has died. It becomes `Stopped`, raises
//! `ParticleSystemFinishedEvent2D` or `ParticleSystemFinishedEvent3D`, and
//! applies its [`ParticleFinishedAction`]. Stopping with `StopEmittingAndClear` is
//! not finishing. A looping effect never finishes on its own.
//!
//! A disabled component (or inactive node) neither simulates nor draws.
//!
//! # Emission
//!
//! An effect emits by `emission.rate_over_time` (particles per second),
//! `emission.rate_over_distance` (particles per unit the system moves) and
//! `emission.bursts` (each a [`Burst`]). Fractions carry from frame to frame,
//! so the long-run count does not depend on the frame rate.
//!
//! `emit(count)` queues `count` particles for the next update, spawned like
//! the effect's own emission. `emit_with(count, params)` does the same with
//! [`ParticleEmitParams`] replacing the spawn position, velocity, lifetime, size,
//! rotation, angular velocity or color, or giving the particles custom data;
//! unset fields keep what the effect would give. Positions and velocities are
//! world space.
//!
//! A 3D particle's rotation is a unit quaternion and its angular velocity
//! spins it about each axis of its own frame; the effect's authored angles
//! and spins turn it about its `+Y`, which rolls a billboard and yaws a mesh.
//! A 2D particle's rotation is an angle and its angular velocity a rate.
//! Custom data is a `Vector4` per particle that scripts set and read; the
//! simulation never changes it.
//!
//! Emitting into a `Stopped` system starts it without its own emission: the
//! queued particles spawn, the system is `Finishing`, and it finishes once
//! they die. Every spawn, on either backend, respects the particle cap and
//! the global budget: one cap, `max_particles` or else the effect's, sizes
//! the CPU buffer and the GPU pool and limits spawns and writes.
//!
//! # Randomness and seeds
//!
//! Every random draw is a counter-based hash of the seed, the spawn index and
//! the channel, identical on both backends, so a system replays exactly from
//! the same seed. With [`ParticleSeedMode::Fixed`] every play uses `seed` as is. With
//! [`ParticleSeedMode::Random`] each play from `Stopped` and each `restart(false)`
//! draws a fresh seed derived from `seed`, so repeated plays and copies
//! differ. `restart(true)` keeps the current seed.
//!
//! # Time
//!
//! A system advances by the frame's delta times its `simulation_speed`. An
//! effect lasts `lifecycle.duration` seconds (or forever when unset), loops
//! when `lifecycle.looping`, and starts after `lifecycle.start_delay`.
//! `lifecycle.prewarm` starts a looping effect with a finite duration as if
//! it had already run exactly one full cycle (see [`LifecycleConfig`]).
//!
//! `simulate(seconds, restart)` advances the system by `seconds` at its next
//! update and leaves it `Paused`: use it to start an effect partway through
//! or to scrub it. A seek, like a prewarm, runs whole 1/30 s steps and then
//! one shorter step for the rest, so it covers exactly `seconds` and replays
//! the same way at any frame rate. One seek or prewarm runs at most 10,000
//! steps (about five and a half minutes); a longer one is cut short with a
//! one-time warning. With `restart` it first starts over with the same seed;
//! otherwise it continues from where it is (a stopped system starts
//! playing). Repeated calls add up. Events are not reported for skipped time,
//! and sub-emitters do not advance.
//!
//! # Spaces
//!
//! With `lifecycle.simulation_space = "Local"` particles live in the system's
//! space and move with its node; with `"World"` they stay where they spawned
//! (see [`SimulationSpace`]). Forces given in world space (gravity,
//! world-space velocity) are rotated into local space for local systems.
//! Everything the API hands out (particles, events, emit parameters) is world
//! space whatever the simulation space.
//!
//! # Parameters
//!
//! An effect declares named parameters (`[[parameters]]`, each a
//! [`ParameterDecl`] with a `name` and a typed `default`: a float, int, bool,
//! `Vector2`, `Vector3` or color). Any value can bind to one
//! (`{ mode = "Binding", parameter = "name" }`). A system overrides
//! parameters per instance; other systems playing the same effect keep the
//! defaults.
//!
//! A system runs with its override when one is set and has the declared
//! type, otherwise the declared default. An override of the wrong type is
//! ignored with a one-time warning. An override of a name the effect does not
//! declare is kept and applies once the system's effect declares it. Reading
//! a parameter gives the value the system runs with. A system takes on its
//! effect's declarations (and simulation space) in the first frame after the
//! effect loads or is swapped, whether or not it simulates: a stopped, paused
//! or disabled system, or one on a node without a transform, reads them too.
//! Nothing is declared before then.
//!
//! Parameters are addressed by the [`ParticleParameter`] key made from their
//! name (UTF-8 over the C ABI), with one call per type. An effect that
//! declares an empty or duplicate name fails validation. An effect holds its
//! colors as linear RGBA; `set_color` converts the sRGB `Color` it takes, and
//! `set_color_linear` takes the linear value, HDR included.
//!
//! # Particle access
//!
//! A script can read the live particles of a CPU system (`particles` as an
//! iterator, `particles_into` clearing and filling a `Vec`; C# `Particles` into
//! a span, returning the live count, or into a list it clears and fills) and
//! replace them (`set_particles`, C# `SetParticles`), in world space, each
//! as a [`Particle`]; Rust can also write them from an iterator
//! (`set_particles_from`) without an intermediate buffer.
//!
//! A read is a snapshot of the particles alive at that moment, in no
//! specified order; particles have no identity that lasts from one frame to
//! the next. A write replaces every live particle. The `i`-th particle
//! written takes the random seed of the particle a read would return `i`-th,
//! and one written past the live count draws a fresh seed, so a
//! read-modify-write that keeps the order and only drops or appends
//! particles at the end keeps every survivor's per-particle random values. A
//! written color, size or rotation becomes the particle's start value, which
//! over-lifetime modifiers keep scaling. The first `max_particles` written
//! are kept (the effect's cap when it is `0`), and none before the effect has
//! loaded.
//!
//! GPU systems keep their particles on the device and have neither call;
//! over the C ABI, the GPU backend code fails both with `InvalidArgument`.
//!
//! # Events
//!
//! - `ParticleDeathEvent2D` and `ParticleDeathEvent3D` are raised by CPU
//!   systems whose effect sets `events.death`. They carry the emitter and the
//!   particle's position, velocity and lifetime.
//! - `ParticleCollisionEvent2D` and `ParticleCollisionEvent3D` are raised by
//!   CPU systems whose effect sets `events.collision`. They carry the
//!   emitter, the contact position and normal, and the collider's entity.
//! - `ParticleSystemFinishedEvent2D` and `ParticleSystemFinishedEvent3D` are
//!   raised by every system that finishes. They carry the emitter.
//!
//! Rust systems read them as ECS events in the frame the simulation raised
//! them. C# scripts receive them one frame later, as `ParticleDeathEvent3D`,
//! `ParticleCollisionEvent3D` and `ParticleSystemFinishedEvent3D` for 3D
//! systems and the `*2D` types for 2D systems. The emitter is `null` in C#
//! once its node is gone. Events of one frame arrive in no specified order,
//! within a kind and across emitters.
//!
//! # Drawing
//!
//! A system draws for the cameras that see its node's render layers. Systems
//! draw by `sort_layer`, then `sort_order` (lower first, so higher shows on
//! top); systems of the same layer and order sort by camera distance. Within a system, `render.sort`
//! ([`SortMode`]) orders the particles and `render.blend` ([`BlendMode`])
//! says how they blend. `render.mode` ([`RenderMode`]) is `Billboard` (a
//! camera-facing quad), `StretchedBillboard` (stretched along the velocity by
//! `render.stretch`), `Mesh` (the effect's mesh per particle) or `Trail` (a
//! ribbon through the particle's recent positions, shaped by `render.trail`
//! and sampled in time so its shape does not depend on the frame rate).
//!
//! # Level of detail, culling and budgets
//!
//! `lod` ([`LodConfig`]) scales spawning by the system's distance to the
//! camera: the full rate up to `near`, `factor` times the rate up to `far`,
//! and nothing beyond `far`. Particles already alive finish their lifetimes
//! and keep drawing, so crossing `far` never pops.
//!
//! A system outside the view is not drawn. With
//! [`culling.simulate_off_screen`](CullingConfig::simulate_off_screen) (the
//! default) it keeps simulating so it is in the right state when it comes
//! back into view; otherwise it pauses while culled.
//!
//! [`VfxBudget`] caps the live particles of all systems together; when it is
//! reached, spawns are throttled and live particles are never killed. It also
//! caps the GPU backend's buffers, and a GPU system that does not fit never
//! moves to the CPU.
//!
//! # Effect documents
//!
//! An effect is a `.acaciadata` document with
//! `type = "acacia.vfx.particleeffect"` and a schema field equal to [`CURRENT_SCHEMA`]; [`ParticleEffect`]
//! lists its sections and [`decode_effect`] reads it. A value that can vary
//! ([`ParticleValue`], [`ParticleColor`]) is a bare constant or a table with
//! a `mode`:
//!
//! ```toml
//! speed = 5.0
//! lifetime = { mode = "Range", min = 1.0, max = 2.0 }
//! size = { mode = "Curve", curve = { keys = [{ time = 0.0, value = 1.0 }, { time = 1.0, value = 0.0 }] } }
//! drag = { mode = "Binding", parameter = "wind_drag" }
//! ```
//!
//! `Expression` is reserved: it parses, and the validator rejects it.
//!
//! A document is read strictly: an unknown key is an error. A document
//! without `schema`, or with any other version, is refused. Effects are
//! always written in the current schema. An effect the validator reports
//! errors for does not load.
//!
//! The crate's `tests/fixtures/effects` directory holds example effects; its
//! tests decode each one and validate it on the targets it names.

#![forbid(unsafe_code)]

pub mod script;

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
mod error;
mod events;
mod geometry;
mod gpu;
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
pub use emitter::access::Particle;
pub use emitter::control::{ParticleEmitParams, ParticleFinishedAction, ParticleSeedMode, ParticleStopBehavior};
pub use emitter::{ParticleBackend, ParticleSystemState};
pub use error::ParticleSystemError;
pub use events::{CollisionConfig, CollisionMode, EventConfig, ParticleDimension};
pub use lod::LodConfig;
pub use parameters::{
    ParameterDecl, ParameterValue, ParticleParameter, ParticleParameterOverrides, ParticleParameters,
    ParticleParametersMut,
};
pub use plugin::{PARTICLE_SIMULATE_SET, VfxPlugin, VfxRenderPlugin};
pub use validate::capability::{CAPABILITIES, Capability, ValidationTarget, validate_effect_for};
pub use validate::{Diagnostic, EffectReport, Severity, validate_effect};
pub use value::color::ParticleColor;
pub use value::{ParticleValue, RandomMode, ValueType};

/// Engine tooling hooks: node-descriptor registration for the authoring
/// registry, effect field helpers, and the shader sources the offline
/// compiler bakes.
///
/// Nothing here is part of the supported API; game code should not depend on
/// it.
pub mod engine {
    pub mod effect {
        use crate::budget::CullingConfig;
        use crate::effect::{
            EmissionConfig, EmitterShapeDesc, InitialValues, LifecycleConfig, ModifierDesc, ParticleEffect,
            RenderConfig, ShapeOptions, SubEmitterDesc,
        };
        use crate::events::{CollisionConfig, EventConfig};
        use crate::lod::LodConfig;
        use crate::parameters::ParameterDecl;

        pub fn parameters(effect: &ParticleEffect) -> &[ParameterDecl] {
            &effect.parameters
        }

        pub fn parameters_mut(effect: &mut ParticleEffect) -> &mut Vec<ParameterDecl> {
            &mut effect.parameters
        }

        pub fn lifecycle(effect: &ParticleEffect) -> &LifecycleConfig {
            &effect.lifecycle
        }

        pub fn lifecycle_mut(effect: &mut ParticleEffect) -> &mut LifecycleConfig {
            &mut effect.lifecycle
        }

        pub fn emission(effect: &ParticleEffect) -> &EmissionConfig {
            &effect.emission
        }

        pub fn emission_mut(effect: &mut ParticleEffect) -> &mut EmissionConfig {
            &mut effect.emission
        }

        pub fn shape(effect: &ParticleEffect) -> &EmitterShapeDesc {
            &effect.shape
        }

        pub fn shape_mut(effect: &mut ParticleEffect) -> &mut EmitterShapeDesc {
            &mut effect.shape
        }

        pub fn shape_options(effect: &ParticleEffect) -> &ShapeOptions {
            &effect.shape_options
        }

        pub fn shape_options_mut(effect: &mut ParticleEffect) -> &mut ShapeOptions {
            &mut effect.shape_options
        }

        pub fn initial(effect: &ParticleEffect) -> &InitialValues {
            &effect.initial
        }

        pub fn initial_mut(effect: &mut ParticleEffect) -> &mut InitialValues {
            &mut effect.initial
        }

        pub fn modifiers(effect: &ParticleEffect) -> &[ModifierDesc] {
            &effect.modifiers
        }

        pub fn modifiers_mut(effect: &mut ParticleEffect) -> &mut Vec<ModifierDesc> {
            &mut effect.modifiers
        }

        pub fn render(effect: &ParticleEffect) -> &RenderConfig {
            &effect.render
        }

        pub fn render_mut(effect: &mut ParticleEffect) -> &mut RenderConfig {
            &mut effect.render
        }

        pub fn collision(effect: &ParticleEffect) -> &CollisionConfig {
            &effect.collision
        }

        pub fn collision_mut(effect: &mut ParticleEffect) -> &mut CollisionConfig {
            &mut effect.collision
        }

        pub fn events(effect: &ParticleEffect) -> &EventConfig {
            &effect.events
        }

        pub fn events_mut(effect: &mut ParticleEffect) -> &mut EventConfig {
            &mut effect.events
        }

        pub fn lod(effect: &ParticleEffect) -> Option<&LodConfig> {
            effect.lod.as_ref()
        }

        pub fn lod_mut(effect: &mut ParticleEffect) -> &mut Option<LodConfig> {
            &mut effect.lod
        }

        pub fn culling(effect: &ParticleEffect) -> &CullingConfig {
            &effect.culling
        }

        pub fn culling_mut(effect: &mut ParticleEffect) -> &mut CullingConfig {
            &mut effect.culling
        }

        pub fn sub_emitters(effect: &ParticleEffect) -> &[SubEmitterDesc] {
            &effect.sub_emitters
        }

        pub fn sub_emitters_mut(effect: &mut ParticleEffect) -> &mut Vec<SubEmitterDesc> {
            &mut effect.sub_emitters
        }
    }
    #[cfg(feature = "shader-authoring")]
    pub use crate::shader_registry::{
        DRAW_GPU, PARTICLE_COLLISION, PARTICLE_COMPACT, PARTICLE_EVENTS, PARTICLE_SIM, PARTICLE_SORT, PARTICLE_SPAWN,
        SHADER_VARIANT_SETS,
    };

    /// Authoring metadata and mounted UI extension for `<acacia-vfx>`.
    #[cfg(any(feature = "ui-authoring", feature = "ui"))]
    pub mod ui {
        pub use crate::authoring::{
            VFX_AUTHORING_OWNER, VFX_AUTHORING_SCHEMA_VERSION, VFX_RUNTIME_EXTENSION, vfx_authoring_fragment,
        };
        #[cfg(feature = "ui")]
        pub use crate::ui::VfxUIExtension;
    }

    /// What a particle system component is built from:
    /// [`define_particle_system!`](crate::define_particle_system) and the
    /// engine-side contract its expansion implements.
    pub mod component_kit {
        pub use crate::buffer::ParticleVec;
        pub use crate::compiled::CompiledEffectCache;
        pub use crate::emitter::core::EmitterCore;
        pub use crate::emitter::runtime::{AuthoredParticleSystem, ParticleSystemAuthored, ParticleSystemComponent};
        pub use crate::emitter::system;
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
        pub use crate::render::registry::{VfxViewCamera, VfxViewDescriptor, VfxViewRegistry, register_vfx_view};
        pub use crate::render::targets::VfxViewUniform;
        #[cfg(not(target_arch = "wasm32"))]
        pub use crate::render_gpu::inspect::read_gpu_pool;
        pub use crate::render_gpu::output_sort::prepare_particle_draw_order;
        pub use crate::render_gpu::registry::{is_gpu_particle_system_registered, register_gpu_particle_system};
        pub use crate::simulate::frame::{SimulationInputs, SimulationResources, simulate_particle_system};
        pub use crate::simulate::systems::{ParticleOutputs, resolve_world_effect, vfx_budget_account};
        pub use crate::space::SimVec;
        pub use acacia_core::ClockId;
    }

    /// Run the GPU particle executor once, as `PreRender` does: replay every
    /// GPU emitter's recorded frame plan on the world's device.
    pub fn run_gpu_particles(world: &mut acacia_ecs::world::World) {
        crate::render_gpu::compute::prepare_gpu_particles_system(world);
    }

    /// Turn the GPU particle alive-count readback off (or back on), as it is
    /// on the web: a finishing GPU system then waits out the longest lifetime
    /// its particles can have. For the completion tests.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn set_gpu_particle_readback(world: &mut acacia_ecs::world::World, enabled: bool) {
        if enabled {
            world.remove_resource::<crate::render_gpu::readback::GpuReadbackOff>();
        } else {
            world.insert_resource(crate::render_gpu::readback::GpuReadbackOff);
        }
    }
}
