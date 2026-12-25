//! Engine plugin entry point for the VFX subsystem.
//!
//! [`VfxPlugin`] registers the particle system components, ensures an
//! [`AssetServer`] exists so [`ParticleEffect`] assets can be resolved at
//! runtime, and schedules the CPU particle simulation in the `Update` phase.
//!
//! ## Scheduling
//!
//! The simulate systems (one per particle system type) run in `Update` under
//! the `"ParticleSimulate"` set, after the script `Update()` pass, so script-driven emission
//! (`emitter.Emit(n)`) takes effect the same frame.
//! There is no shared, named script-update set in the engine schedule today
//! (the scripting plugin runs its update as an exclusive system), so this
//! plugin adds the systems to a named set in `Update` without an explicit
//! `configure_set_order`; if a `"ScriptUpdate"` set is introduced later, order
//! it before `"ParticleSimulate"` here.
//!
//! ## On `Assets<ParticleEffect>`
//!
//! The engine has no generic `Assets<T>` resource — runtime asset data is
//! reached through [`AssetServer`] + `Handle<T>`. "Registering the asset type"
//! therefore means making sure an [`AssetServer`] resource is present; this
//! plugin also registers the [`ParticleEffectLoader`](crate::loader::ParticleEffectLoader)
//! so authored `.acaciadata` particle effects resolve to [`ParticleEffect`]
//! assets through the `AssetServer`. The simulate systems resolve effects
//! defensively and skip emitters whose effect is not yet loaded.

use acacia_app::{App, Plugin};
use acacia_ecs::Phase;
use acacia_loader::AssetServer;
use acacia_render::AcaciaRenderer;

use crate::budget::VfxBudget;
use crate::render::feature::{AcaciaVfxBillboardFeature, register_vfx_render_systems};
use crate::render::targets::VfxBillboardTarget;
use crate::simulate::systems::vfx_budget_begin_frame;

/// System-set label for the particle simulation systems within `Update`.
pub const PARTICLE_SIMULATE_SET: &str = "ParticleSimulate";

/// System-set label for the per-frame budget reset, ordered before
/// [`PARTICLE_SIMULATE_SET`].
pub const PARTICLE_BUDGET_SET: &str = "ParticleBudgetReset";

pub const PARTICLE_BUDGET_ACCOUNT_SET: &str = "ParticleBudgetAccount";

/// Plugin that wires the CPU particle subsystem into the engine.
#[derive(Debug, Clone, Copy, Default)]
pub struct VfxPlugin;

struct VfxInitialized;
struct VfxRenderInitialized;
impl acacia_core::Resource for VfxInitialized {}
impl acacia_core::Resource for VfxRenderInitialized {}

impl VfxPlugin {
    /// Create a new [`VfxPlugin`].
    pub fn new() -> Self {
        Self
    }
}

impl Plugin for VfxPlugin {
    fn build(&self, app: &mut App) {
        if app.world.get_resource::<VfxInitialized>().is_some() {
            return;
        }
        app.add_resource(VfxInitialized);
        // Ensure an AssetServer exists so ParticleEffect handles can be
        // resolved at runtime, then register the world-scoped effect loader so
        // authored `.acaciadata` particle effects deserialize into
        // ParticleEffect assets and resolve 3D mesh dependencies once a
        // dimension installs VfxMeshSource.
        if app.world.get_resource::<AssetServer>().is_none() {
            app.add_resource(AssetServer::new());
        }
        let mesh_dependencies = crate::loader::VfxMeshDependencies::new();
        {
            let mut server = app.world.resource_mut::<AssetServer>();
            server.register_loader(mesh_dependencies.loader());
        }
        app.add_resource(mesh_dependencies);

        // Global particle budget shared by all emitters.
        if app.world.get_resource::<VfxBudget>().is_none() {
            app.add_resource(VfxBudget::default());
        }

        // Per-mesh cache of built MeshSurface sampling data, consulted by the 3D
        // simulate system so a mesh's triangle/area-CDF data is built once per
        // unique mesh and reused every frame (the CPU analogue of the GPU
        // per-mesh triangle-buffer cache in GpuParticleState).
        if app
            .world
            .get_resource::<crate::mesh_source::MeshSampleDataCache>()
            .is_none()
        {
            app.add_resource(crate::mesh_source::MeshSampleDataCache::new());
        }

        // Every loaded effect's compiled form, shared by all emitters using it.
        if app
            .world
            .get_resource::<crate::compiled::CompiledEffectCache>()
            .is_none()
        {
            app.add_resource(crate::compiled::CompiledEffectCache::default());
        }

        // Reset the frame budget before any emitter is stepped.
        app.schedule
            .add_system_to_set(Phase::Update, PARTICLE_BUDGET_SET, vfx_budget_begin_frame);

        // The budget reset must run before the simulate systems draw it down.
        app.schedule
            .configure_set_order(Phase::Update, PARTICLE_BUDGET_SET, PARTICLE_BUDGET_ACCOUNT_SET);
        app.schedule
            .configure_set_order(Phase::Update, PARTICLE_BUDGET_ACCOUNT_SET, PARTICLE_SIMULATE_SET);

        #[cfg(feature = "ui")]
        crate::ui::register_vfx_ui(app);
    }
}

/// Plugin that wires the CPU particle *rendering* path into the engine.
///
/// Mirrors `acacia_render2d::RenderPlugin2D`: it adds
/// the particle render feature to the active
/// [`AcaciaRenderer`] resource (if present) and registers the lazy-init + per-
/// frame prep systems that build the cached GPU resources, view uniform, and
/// per-emitter instance buffers. All of these are no-ops when their
/// prerequisites are missing (no `AcaciaRenderer`, no `GpuDevice`), so the
/// plugin is safe to bundle into headless / server builds unconditionally.
///
/// Kept separate from [`VfxPlugin`] (the data + simulation foundation) so a
/// headless build can bundle only [`VfxPlugin`].
#[derive(Debug, Clone, Copy, Default)]
pub struct VfxRenderPlugin;

impl VfxRenderPlugin {
    /// Create a new [`VfxRenderPlugin`].
    pub fn new() -> Self {
        Self
    }
}

impl Plugin for VfxRenderPlugin {
    fn build(&self, app: &mut App) {
        if app.world.get_resource::<VfxRenderInitialized>().is_some() {
            return;
        }
        app.add_resource(VfxRenderInitialized);
        // The billboard feature writes the swapchain graph output by default so
        // particles are visible in a pure-2D pipeline (no material
        // tonemap/composite stage reads an `"hdr"` texture to the screen).
        // Record the same target in `VfxBillboardTarget` so the cached-pipeline
        // lazy-init builds a pipeline whose color format matches the pass.
        // The same feature draws GPU emitters (and runs their depth
        // collisions), so one pass orders every emitter.
        let billboard = AcaciaVfxBillboardFeature::new();
        let billboard_target = billboard.target().to_string();
        app.add_resource(VfxBillboardTarget::new(billboard_target));
        if let Some(mut pipeline) = app.world.get_resource_mut::<AcaciaRenderer>() {
            pipeline.add_feature(Box::new(billboard));
        } else {
            tracing::warn!("VfxRenderPlugin: AcaciaRenderer resource missing; vfx render feature not registered");
        }
        if app.world.get_resource::<acacia_render::CameraRenderers>().is_none() {
            app.add_resource(acacia_render::CameraRenderers::default());
        }
        app.world
            .resource_mut::<acacia_render::CameraRenderers>()
            .register_kind_initializer(acacia_render::CameraSourceKind::Camera2D, insert_camera2d_vfx);
        // Includes the GPU executor (PreRender), a no-op without a GPU.
        register_vfx_render_systems(app);
    }
}

fn insert_camera2d_vfx(pipeline: &mut AcaciaRenderer) {
    use acacia_render::AcaciaRenderFeature;
    let feature = AcaciaVfxBillboardFeature::new();
    if !pipeline.has_feature(feature.id()) {
        pipeline.add_feature(Box::new(feature));
    }
}

/// Registers a dimension's CPU and GPU particle components, events, budget/simulate
/// systems, node descriptors, and [`VfxPlugin`].
pub fn build_particle_plugin<Cpu, Gpu, SimCpu, SimCpuMarker, SimGpu, SimGpuMarker>(
    app: &mut App,
    names: (&'static str, &'static str),
    setup_world: fn(&mut acacia_ecs::world::World),
    register_descriptors: fn(&mut acacia_node::NodeComponentRegistry),
    simulate: (SimCpu, SimGpu),
) where
    Cpu: crate::emitter::runtime::ParticleSystemComponent,
    Gpu: crate::emitter::runtime::ParticleSystemComponent,
    SimCpu: acacia_ecs::system::IntoSystem<SimCpuMarker, System: 'static>,
    SimGpu: acacia_ecs::system::IntoSystem<SimGpuMarker, System: 'static>,
{
    app.world.register_component::<Cpu>(names.0);
    app.world.register_component::<Gpu>(names.1);
    setup_world(&mut app.world);
    if let Some(mut registry) = app.world.get_resource_mut::<acacia_node::NodeComponentRegistry>() {
        register_descriptors(&mut registry);
    }
    app.add_event::<<Cpu::Events as crate::events::kit::ParticleEvents>::Death>();
    app.add_event::<<Cpu::Events as crate::events::kit::ParticleEvents>::Collision>();
    app.add_event::<<Cpu::Events as crate::events::kit::ParticleEvents>::Finished>();
    app.schedule.add_system_to_set(
        Phase::Update,
        PARTICLE_BUDGET_ACCOUNT_SET,
        crate::simulate::systems::vfx_budget_account::<Cpu>,
    );
    app.schedule.add_system_to_set(
        Phase::Update,
        PARTICLE_BUDGET_ACCOUNT_SET,
        crate::simulate::systems::vfx_budget_account::<Gpu>,
    );
    app.schedule
        .add_system_to_set(Phase::Update, PARTICLE_SIMULATE_SET, simulate.0);
    app.schedule
        .add_system_to_set(Phase::Update, PARTICLE_SIMULATE_SET, simulate.1);
    app.add_plugin(VfxPlugin);
    if app.world.get_resource::<crate::mesh_source::VfxMeshSource>().is_some() {
        app.world.resource::<crate::loader::VfxMeshDependencies>().enable();
    }
}

/// Registers a dimension's particle views and [`VfxRenderPlugin`].
pub fn build_particle_render_plugin(app: &mut App, register_views: fn(&mut acacia_ecs::world::World)) {
    register_views(&mut app.world);
    app.add_plugin(VfxRenderPlugin);
}

#[cfg(test)]
#[path = "tests/plugin/mod.rs"]
mod tests;
