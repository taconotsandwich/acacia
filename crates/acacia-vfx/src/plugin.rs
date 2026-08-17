//! Engine plugin entry point for the VFX subsystem.
//!
//! [`VfxPlugin`] registers the particle emitter components, ensures an
//! [`AssetServer`] exists so [`ParticleEffect`] assets can be resolved at
//! runtime, and schedules the CPU particle simulation in the `Update` phase.
//!
//! ## Scheduling
//!
//! The 3D and 2D simulate systems run in `Update` under the `"ParticleSimulate"`
//! set, after the script `Update()` pass, so script-driven emission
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
use acacia_node::NodeComponentRegistry;
use acacia_render::RenderPipeline;

use crate::budget::VfxBudget;
#[cfg(feature = "particles2d")]
use crate::emitter::ParticleSystem2D;
#[cfg(feature = "particles3d")]
use crate::emitter::ParticleSystem3D;
use crate::events::{ParticleCollisionEvent, ParticleDeathEvent};
use crate::node_descriptors::register_emitter_descriptors;
use crate::render::{register_vfx_render_systems, VfxBillboardFeature, VfxBillboardTarget};
#[cfg(feature = "particles3d")]
use crate::render_gpu::{register_vfx_gpu_systems, VfxGpuRenderFeature};
#[cfg(feature = "particles2d")]
use crate::simulate::particle_simulate_2d;
#[cfg(feature = "particles3d")]
use crate::simulate::particle_simulate_3d;
use crate::simulate::vfx_budget_begin_frame;

/// System-set label for the particle simulation systems within `Update`.
pub const PARTICLE_SIMULATE_SET: &str = "ParticleSimulate";

/// System-set label for the per-frame budget reset, ordered before
/// [`PARTICLE_SIMULATE_SET`].
pub const PARTICLE_BUDGET_SET: &str = "ParticleBudgetReset";

/// Plugin that wires the CPU particle subsystem into the engine.
#[derive(Debug, Clone, Copy, Default)]
pub struct VfxPlugin;

impl VfxPlugin {
    /// Create a new [`VfxPlugin`].
    pub fn new() -> Self {
        Self
    }
}

impl Plugin for VfxPlugin {
    fn build(&self, app: &mut App) {
        // Emitter component registration (mirrors acacia-render / acacia-render2d).
        #[cfg(feature = "particles3d")]
        app.world
            .register_component::<ParticleSystem3D>("ParticleSystem3D");
        #[cfg(feature = "particles2d")]
        app.world
            .register_component::<ParticleSystem2D>("ParticleSystem2D");

        // Node serialization descriptors so emitters resolve under their stable
        // keys (acacia.particles3d.ParticleSystem3D / acacia.particles2d.ParticleSystem2D) when
        // a scene is saved/loaded/inspected. No-op if the NodeComponentRegistry
        // resource is absent (e.g. a headless build without NodePlugin), exactly
        // as the render-domain component plugins guard it.
        if let Some(registry) = app.world.get_resource_mut::<NodeComponentRegistry>() {
            register_emitter_descriptors(registry);
        }

        // Ensure an AssetServer exists so ParticleEffect handles can be
        // resolved at runtime, then register the effect loader so authored
        // `.acaciadata` particle effects deserialize into ParticleEffect assets.
        if app.world.get_resource::<AssetServer>().is_none() {
            app.add_resource(AssetServer::new());
        }
        {
            let server = app.world.resource_mut::<AssetServer>();
            server.register_loader(crate::loader::ParticleEffectLoader);
        }

        // Global particle budget shared by all emitters.
        if app.world.get_resource::<VfxBudget>().is_none() {
            app.add_resource(VfxBudget::default());
        }

        // Per-mesh cache of built MeshSurface sampling data, consulted by the 3D
        // simulate system so a mesh's triangle/area-CDF data is built once per
        // unique mesh and reused every frame (the CPU analogue of the GPU
        // per-mesh triangle-buffer cache in GpuParticleState).
        #[cfg(feature = "particles3d")]
        if app
            .world
            .get_resource::<crate::shape::MeshSampleDataCache>()
            .is_none()
        {
            app.add_resource(crate::shape::MeshSampleDataCache::new());
        }

        // Particle events flow through the engine event bus.
        app.add_event::<ParticleDeathEvent>();
        app.add_event::<ParticleCollisionEvent>();

        // Reset the frame budget before any emitter is stepped.
        app.schedule
            .add_system_to_set(Phase::Update, PARTICLE_BUDGET_SET, vfx_budget_begin_frame);

        // CPU simulation runs in Update under the ParticleSimulate set, after
        // script Update() (see module docs). 3D and 2D operate on disjoint
        // archetypes, so they never conflict.
        #[cfg(feature = "particles3d")]
        app.schedule
            .add_system_to_set(Phase::Update, PARTICLE_SIMULATE_SET, particle_simulate_3d);
        #[cfg(feature = "particles2d")]
        app.schedule
            .add_system_to_set(Phase::Update, PARTICLE_SIMULATE_SET, particle_simulate_2d);

        // The budget reset must run before the simulate systems draw it down.
        app.schedule
            .configure_set_order(Phase::Update, PARTICLE_BUDGET_SET, PARTICLE_SIMULATE_SET);
    }
}

/// Plugin that wires the CPU particle *rendering* path into the engine.
///
/// Mirrors `acacia_render2d::RenderPlugin2D`: it adds
/// [`VfxBillboardFeature`](crate::render::VfxBillboardFeature) to the active
/// [`RenderPipeline`] resource (if present) and registers the lazy-init + per-
/// frame prep systems that build the cached GPU resources, view uniform, and
/// per-emitter instance buffers. All of these are no-ops when their
/// prerequisites are missing (no `RenderPipeline`, no `GpuDevice`), so the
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
        // The billboard feature writes the swapchain graph output by default so
        // particles are visible in a pure-2D pipeline (no material
        // tonemap/composite stage reads an `"hdr"` texture to the screen).
        // Record the same target in `VfxBillboardTarget` so the cached-pipeline
        // lazy-init builds a pipeline whose color format matches the pass.
        let billboard = VfxBillboardFeature::new();
        app.add_resource(VfxBillboardTarget::new(billboard.target().to_string()));
        if let Some(pipeline) = app.world.get_resource_mut::<RenderPipeline>() {
            pipeline.add_feature(Box::new(billboard));
            // GPU indirect particle pass, parallel to the CPU billboard pass
            // (compile-verified only; draws only `backend == Gpu` emitters).
            #[cfg(feature = "particles3d")]
            pipeline.add_feature(Box::new(VfxGpuRenderFeature::new()));
        } else {
            tracing::warn!(
                "VfxRenderPlugin: RenderPipeline resource missing; vfx render feature not registered"
            );
        }
        register_vfx_render_systems(app);
        // GPU particle simulation orchestration (PreRender). No-op without a GPU.
        #[cfg(feature = "particles3d")]
        register_vfx_gpu_systems(app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugin_registers_emitter_components_and_asset_server() {
        let mut app = App::new();
        app.add_plugin(VfxPlugin);
        // AssetServer is present for effect resolution.
        assert!(app.world.get_resource::<AssetServer>().is_some());
        // Components are registered (spawning + adding them does not panic).
        let e = app.world.spawn();
        app.world.add_component(e, ParticleSystem3D::default());
        app.world.add_component(e, ParticleSystem2D::default());
        assert!(app.world.get_component::<ParticleSystem3D>(e).is_some());
    }

    #[test]
    fn plugin_registers_effect_loader() {
        // After VfxPlugin::build the AssetServer must resolve an authored
        // `.acaciadata` particle effect through the registered loader.
        use acacia_core::AssetId;
        use acacia_loader::handle::HandleState;

        let mut app = App::new();
        app.add_plugin(VfxPlugin);

        let server = app.world.get_resource::<AssetServer>().unwrap();
        let effect = crate::effect::ParticleEffect {
            speed_range: (1.0, 2.0),
            lifetime_range: (0.5, 1.0),
            max_particles: 16,
            ..Default::default()
        };
        let bytes = acacia_binary::binary_value::encode(
            &acacia_binary::to_value(&effect).expect("effect encodes"),
        );
        let handle =
            server.load_from_bytes::<crate::effect::ParticleEffect>(AssetId::new(), &bytes);
        assert_eq!(handle.state(), HandleState::Loaded);
        let effect = handle.get().expect("loaded effect must be readable");
        assert_eq!(effect.max_particles, 16);
        assert_eq!(effect.speed_range, (1.0, 2.0));
    }

    #[test]
    fn plugin_registers_emitter_node_descriptors() {
        // VfxPlugin must register node descriptors under the stable particle keys so
        // a saved scene can resolve the emitter components.
        use acacia_api_desc::DescriptorKey;
        use acacia_node::{NodeComponentRegistry, NodePlugin};

        let mut app = App::new();
        app.add_plugin(NodePlugin);
        app.add_plugin(VfxPlugin);

        let registry = app
            .world
            .get_resource::<NodeComponentRegistry>()
            .expect("NodePlugin installs the registry");
        let key = DescriptorKey::new("acacia.particles3d.ParticleSystem3D").unwrap();
        let descriptor = registry
            .get_by_descriptor_key(&key)
            .expect("ParticleSystem3D resolves by acacia.particles3d.ParticleSystem3D");
        assert_eq!(descriptor.name, "ParticleSystem3D");
        assert!(registry.get_by_name("ParticleSystem2D").is_some());
    }

    #[test]
    fn plugin_emitter_node_round_trip_preserves_authored_fields() {
        // A ParticleSystem3D saved to a node file and loaded back must preserve
        // its authored fields, and `auto_play = false` must rebuild a non-playing
        // (Stopped) runtime state through the `#[serde(from = ...Authored)]`
        // shadow (mirrors acacia-render's node round-trip test).
        use acacia_core::{AssetId, AssetRef};
        use acacia_ecs::transform3d::LocalTransform3D;
        use acacia_node::{
            load_node, save_node, to_toml_string, NodeComponentRegistry, NodeDimension, NodePlugin,
        };
        use uuid::Uuid;

        use crate::emitter::{EmitterState, ParticleBackend};

        let mut app = App::new();
        app.add_plugin(NodePlugin);
        app.add_plugin(VfxPlugin);

        let effect = AssetId::new();
        let entity = app.world.spawn();
        app.world.assign_id(entity);
        app.world.add_component(entity, NodeDimension::D3);
        app.world
            .add_component(entity, LocalTransform3D::identity());
        let mut emitter = ParticleSystem3D::from_ref(AssetRef::new(effect));
        emitter.backend = ParticleBackend::Gpu;
        emitter.seed = 1234;
        emitter.max_particles = 777;
        emitter.auto_play = false;
        app.world.add_component(entity, emitter);

        let registry = app
            .world
            .remove_resource::<NodeComponentRegistry>()
            .unwrap();
        let node_file = save_node(
            &app.world,
            &registry,
            Uuid::new_v4(),
            "EmitterNode",
            &[entity],
        )
        .expect("emitter component should save");
        let toml = to_toml_string(&node_file).expect("node file should serialize");

        let mut loaded_app = App::new();
        loaded_app.add_plugin(NodePlugin);
        loaded_app.add_plugin(VfxPlugin);
        let loaded_registry = loaded_app
            .world
            .remove_resource::<NodeComponentRegistry>()
            .unwrap();
        let load = load_node(&mut loaded_app.world, &loaded_registry, &toml)
            .expect("emitter component should load");
        let loaded = load.root_entities[0];

        let parsed = loaded_app
            .world
            .get_component::<ParticleSystem3D>(loaded)
            .expect("emitter should load");
        assert_eq!(parsed.effect.id(), effect);
        assert_eq!(parsed.backend, ParticleBackend::Gpu);
        assert_eq!(parsed.seed, 1234);
        assert_eq!(parsed.max_particles, 777);
        assert!(!parsed.auto_play);
        // auto_play = false -> runtime state rebuilt as Stopped, not Playing.
        assert!(!parsed.is_playing());
        assert_eq!(parsed.state(), EmitterState::Stopped);
    }

    #[test]
    fn plugin_does_not_replace_existing_asset_server() {
        // A pre-existing AssetServer (e.g. added by another plugin) is kept.
        let mut app = App::new();
        app.add_resource(AssetServer::new());
        app.add_plugin(VfxPlugin);
        assert!(app.world.get_resource::<AssetServer>().is_some());
    }

    #[test]
    fn plugin_registers_default_budget() {
        let mut app = App::new();
        app.add_plugin(VfxPlugin);
        let budget = app
            .world
            .get_resource::<VfxBudget>()
            .expect("VfxBudget registered");
        assert_eq!(
            budget.global_particle_budget,
            crate::budget::DEFAULT_GLOBAL_PARTICLE_BUDGET
        );
    }

    #[test]
    fn plugin_keeps_existing_budget() {
        // A pre-existing budget (e.g. set by a platform profile) is not clobbered.
        let mut app = App::new();
        app.add_resource(VfxBudget::with_global_budget(20_000));
        app.add_plugin(VfxPlugin);
        assert_eq!(
            app.world
                .get_resource::<VfxBudget>()
                .unwrap()
                .global_particle_budget,
            20_000
        );
    }

    #[test]
    fn plugin_runs_update_without_panicking() {
        // Smoke test: with the budget reset + simulate systems scheduled and the
        // death event registered, an Update tick runs cleanly even with no
        // emitters present.
        let mut app = App::new();
        app.add_plugin(VfxPlugin);
        app.update();
        // Budget was reset to full for the frame.
        assert_eq!(
            app.world
                .get_resource::<VfxBudget>()
                .unwrap()
                .frame_remaining(),
            crate::budget::DEFAULT_GLOBAL_PARTICLE_BUDGET
        );
    }
}
