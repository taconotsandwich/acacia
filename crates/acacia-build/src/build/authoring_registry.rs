//! The build tool's authoring-side component registry.
//!
//! Players decode only descriptor-id component keys, so the node packer must
//! rewrite authored component names before any node data ships. That rewrite
//! needs every engine package's descriptor schema without booting a runtime
//! app, so this module assembles them directly from each package crate's
//! registration functions. A component missing here cannot be hand-authored
//! in TOML worlds; packing fails loudly rather than shipping a key no player
//! can decode.
//!
//! Each engine package registers its descriptors when this build tool is
//! compiled with its feature, and a project that enables a package the build
//! tool lacks is refused before packing (see `BuildContext`). The registry is
//! a superset of the project's packages, so a hand-authored component from a
//! package the game disables canonicalizes cleanly and would only fail at
//! player boot as an unknown descriptor id. To fail the build
//! instead, each registered descriptor is attributed to its owning engine
//! package(s) while the registry is assembled; [`AuthoringComponents`] then
//! validates canonical keys against the project's enabled packages.

use std::collections::{HashMap, HashSet};

use acacia_api_desc::DescriptorId;
use acacia_node::{NodeComponentRegistry, NodeFile};

/// The authoring component registry paired with each descriptor's owning
/// engine package(s), so node packing can reject components a game disables.
pub(super) struct AuthoringComponents {
    pub(super) registry: NodeComponentRegistry,
    owners: HashMap<DescriptorId, &'static [&'static str]>,
}

const PACKAGES_2D: &[&str] = &["acacia-rendering2d", "acacia-physics2d", "acacia-navigation2d"];
const PACKAGES_3D: &[&str] = &["acacia-rendering3d", "acacia-physics3d", "acacia-navigation3d"];

pub(super) fn authoring_components() -> AuthoringComponents {
    let mut seed_app = acacia_app::App::new();
    acacia_node::ensure_node_runtime(&mut seed_app.world);
    let mut registry = seed_app
        .world
        .remove_resource::<NodeComponentRegistry>()
        .unwrap_or_default();
    let mut owners: HashMap<DescriptorId, &'static [&'static str]> = HashMap::new();

    // `ensure_node_runtime` registers the core node descriptors (`Disabled`,
    // `RenderLayers`, `Tags`) and the dimension transform descriptors.
    for descriptor in registry.descriptors() {
        let packages: &'static [&'static str] = match descriptor.name {
            "LocalTransform2D" | "GlobalTransform2D" => PACKAGES_2D,
            "LocalTransform3D" | "GlobalTransform3D" => PACKAGES_3D,
            _ => &["acacia-core"],
        };
        owners.insert(descriptor.descriptor.id, packages);
    }

    #[cfg(feature = "acacia-rendering3d")]
    register_owned(&mut registry, &mut owners, &["acacia-rendering3d"], |registry| {
        acacia_render3d::camera_serde::register_camera_descriptor(registry);
        acacia_render3d::mesh_renderer_serde::register_mesh_renderer_descriptor(registry);
        acacia_render3d::mesh_filter_serde::register_mesh_filter_descriptor(registry);
        acacia_render3d::node_descriptors::register_skinned_mesh_renderer_descriptor(registry);
        acacia_render3d::node_descriptors::register_billboard_renderer_descriptor(registry);
        acacia_render3d::node_descriptors::register_decal_descriptor(registry);
        let mut light_app = acacia_app::App::new();
        light_app.world.insert_resource(std::mem::take(registry));
        light_app.add_plugin(acacia_light3d::LightPlugin3D);
        *registry = light_app
            .world
            .remove_resource::<NodeComponentRegistry>()
            .unwrap_or_default();
    });

    #[cfg(feature = "acacia-rendering2d")]
    register_owned(&mut registry, &mut owners, &["acacia-rendering2d"], |registry| {
        acacia_render2d::camera2d_serde::register_camera2d_descriptor(registry);
        acacia_render2d::sprite_renderer_serde::register_sprite_renderer_descriptor(registry);
        acacia_render2d::sort_serde::register_ysort_descriptor(registry);
        acacia_render2d::sort_serde::register_isometric_sort_descriptor(registry);
        acacia_render2d::sort_serde::register_parallax_layer_descriptor(registry);
    });

    #[cfg(feature = "acacia-animation2d")]
    register_owned(&mut registry, &mut owners, &["acacia-animation2d"], |registry| {
        acacia_animation2d::node_descriptors::register_animator2d_descriptor(registry);
    });

    #[cfg(feature = "acacia-tilemap")]
    register_owned(&mut registry, &mut owners, &["acacia-tilemap"], |registry| {
        acacia_tilemap::register_tilemap_descriptor(registry);
        acacia_tilemap::register_tilemap_animator_descriptor(registry);
    });

    #[cfg(feature = "acacia-tilemap3d")]
    register_owned(&mut registry, &mut owners, &["acacia-tilemap3d"], |registry| {
        acacia_tilemap::tilemap3d::register_tilemap3d_descriptor(registry);
    });

    #[cfg(feature = "acacia-ui")]
    register_owned(&mut registry, &mut owners, &["acacia-ui"], |registry| {
        acacia_ui::register_ui_canvas_descriptor(registry);
        acacia_ui::register_text_renderer_descriptor(registry);
    });

    #[cfg(feature = "acacia-graph")]
    register_owned(&mut registry, &mut owners, &["acacia-graph"], |registry| {
        acacia_graph_view_ui::register_graph_view_descriptor(registry);
    });

    #[cfg(feature = "acacia-audio")]
    register_owned(&mut registry, &mut owners, &["acacia-audio"], |registry| {
        acacia_audio::register_audio_source3d_descriptor(registry);
        acacia_audio::register_audio_source2d_descriptor(registry);
        acacia_audio::register_audio_listener3d_descriptor(registry);
        acacia_audio::register_audio_listener2d_descriptor(registry);
        acacia_audio::spatial::rooms::descriptors::register_audio_room_descriptor(registry);
        acacia_audio::spatial::rooms::descriptors::register_audio_portal_descriptor(registry);
        acacia_audio::spatial::rooms::descriptors::register_audio_surface_descriptor(registry);
        acacia_audio::spatial::rooms::descriptors::register_multi_position_emitter_descriptor(registry);
    });

    #[cfg(feature = "acacia-animation3d")]
    register_owned(&mut registry, &mut owners, &["acacia-animation3d"], |registry| {
        acacia_animation3d::node_descriptors::register_animation_node_descriptors(registry);
    });

    #[cfg(feature = "acacia-navigation2d")]
    register_owned(&mut registry, &mut owners, &["acacia-navigation2d"], |registry| {
        acacia_navigation2d::register_navigation2d_node_descriptors(registry);
    });

    #[cfg(feature = "acacia-navigation3d")]
    register_owned(&mut registry, &mut owners, &["acacia-navigation3d"], |registry| {
        acacia_navigation3d::register_navigation3d_node_descriptors(registry);
    });

    #[cfg(feature = "acacia-terrain2d")]
    register_owned(&mut registry, &mut owners, &["acacia-terrain2d"], |registry| {
        acacia_terrain::terrain2d::register_terrain2d_descriptor(registry);
    });

    #[cfg(feature = "acacia-terrain3d")]
    register_owned(&mut registry, &mut owners, &["acacia-terrain3d"], |registry| {
        acacia_terrain::register_terrain_descriptor(registry);
    });

    #[cfg(feature = "acacia-physics3d")]
    register_owned(&mut registry, &mut owners, &["acacia-physics3d"], |registry| {
        acacia_physics3d::register_collider_descriptor(registry);
        acacia_physics3d::register_collider_props_descriptor(registry);
        acacia_physics3d::register_rigidbody_descriptor(registry);
        acacia_physics3d::register_character_controller_descriptor(registry);
    });

    #[cfg(feature = "acacia-physics2d")]
    register_owned(&mut registry, &mut owners, &["acacia-physics2d"], |registry| {
        acacia_physics2d::register_rigidbody_descriptor_2d(registry);
        acacia_physics2d::register_collider_props_descriptor_2d(registry);
        acacia_physics2d::register_character_controller_descriptor_2d(registry);
        acacia_physics2d::register_collider_descriptor_2d(registry);
    });

    #[cfg(feature = "acacia-cloth")]
    register_owned(&mut registry, &mut owners, &["acacia-cloth"], |registry| {
        acacia_cloth::register_cloth_descriptor(registry);
    });

    #[cfg(feature = "acacia-environment3d")]
    register_owned(&mut registry, &mut owners, &["acacia-environment3d"], |registry| {
        acacia_environment::register_atmosphere_descriptor(registry);
        acacia_environment::register_sky_cubemap_descriptor(registry);
        acacia_environment::register_clouds_descriptor(registry);
        acacia_environment::register_fog_descriptor(registry);
    });

    // The 2D lights ship in their own package, not acacia-rendering2d.
    #[cfg(feature = "acacia-lighting2d")]
    register_owned(&mut registry, &mut owners, &["acacia-lighting2d"], |registry| {
        acacia_light2d::node_descriptors::register_ambient_light2d_descriptor(registry);
        acacia_light2d::node_descriptors::register_directional_light2d_descriptor(registry);
        acacia_light2d::node_descriptors::register_point_light2d_descriptor(registry);
        acacia_light2d::node_descriptors::register_shadow_caster2d_descriptor(registry);
    });

    // The vfx crate exposes a combined `register_emitter_descriptors`, but the
    // two dimensions live in distinct packages, so they register separately
    // here (each registers its CPU and GPU particle system).
    #[cfg(feature = "acacia-particles3d")]
    register_owned(&mut registry, &mut owners, &["acacia-particles3d"], |registry| {
        acacia_particles3d::unstable::register_particle_system_3d_descriptors(registry);
    });

    #[cfg(feature = "acacia-particles2d")]
    register_owned(&mut registry, &mut owners, &["acacia-particles2d"], |registry| {
        acacia_particles2d::unstable::register_particle_system_2d_descriptors(registry);
    });

    #[cfg(feature = "acacia-water")]
    register_owned(&mut registry, &mut owners, &["acacia-water"], |registry| {
        acacia_water::register_water_surface_descriptor(registry);
        acacia_water::register_buoyancy_descriptor(registry);
    });

    // Zones are core to every game: the runtime registers Zone2D exactly
    // when it is built with 2D and Zone3D when it is built with 3D, which
    // these packages enable.
    register_owned(&mut registry, &mut owners, PACKAGES_2D, |registry| {
        acacia_zone::Zones::register_zone2d_descriptor(registry);
    });

    register_owned(&mut registry, &mut owners, PACKAGES_3D, |registry| {
        acacia_zone::Zones::register_zone3d_descriptor(registry);
    });

    AuthoringComponents { registry, owners }
}

/// Core-only authoring registry used by tests to exercise components whose
/// owning engine package is not compiled into the tool.
#[cfg(test)]
pub(super) fn core_only_authoring_components() -> AuthoringComponents {
    let mut seed_app = acacia_app::App::new();
    acacia_node::ensure_node_runtime(&mut seed_app.world);
    let registry = seed_app
        .world
        .remove_resource::<NodeComponentRegistry>()
        .unwrap_or_default();
    let mut owners: HashMap<DescriptorId, &'static [&'static str]> = HashMap::new();
    for descriptor in registry.descriptors() {
        let packages: &'static [&'static str] = match descriptor.name {
            "LocalTransform2D" | "GlobalTransform2D" => PACKAGES_2D,
            "LocalTransform3D" | "GlobalTransform3D" => PACKAGES_3D,
            _ => &["acacia-core"],
        };
        owners.insert(descriptor.descriptor.id, packages);
    }
    AuthoringComponents { registry, owners }
}

/// Register every ECS component type backing [`authoring_components`] on `app`
/// so component deserializers run with the same component storage and
/// enablement metadata the runtime uses.
pub(super) fn register_authoring_ecs_components(app: &mut acacia_app::App) {
    acacia_node::register_node_runtime_components(&mut app.world);

    #[cfg(feature = "acacia-rendering")]
    if app
        .world
        .get_resource::<acacia_render::CameraViewportProviders>()
        .is_none()
    {
        app.add_resource(acacia_render::CameraViewportProviders::new());
    }

    #[cfg(feature = "acacia-rendering3d")]
    {
        app.world.register_component::<acacia_render3d::Camera3D>("Camera3D");
        app.world
            .register_component::<acacia_render3d::MeshRenderer3D>("MeshRenderer3D");
        app.world
            .register_component::<acacia_render3d::MeshFilter3D>("MeshFilter3D");
        app.world
            .register_component::<acacia_render3d::SkinnedMeshRenderer3D>("SkinnedMeshRenderer3D");
        app.world
            .register_component::<acacia_render3d::BillboardRenderer>("BillboardRenderer");
        app.world.register_component::<acacia_render3d::Decal>("Decal");
        app.world
            .register_component::<acacia_light3d::DirectionalLight3D>("DirectionalLight3D");
        app.world
            .register_component::<acacia_light3d::PointLight3D>("PointLight3D");
        app.world
            .register_component::<acacia_light3d::SpotLight3D>("SpotLight3D");
        app.world.register_component::<acacia_light3d::RectLight>("RectLight");
        app.world.register_component::<acacia_light3d::DiscLight>("DiscLight");
        app.world
            .register_component::<acacia_light3d::ReflectionProbe>("ReflectionProbe");
        app.world
            .register_component::<acacia_light3d::ProbeVolume>("ProbeVolume");
        app.world
            .resource_mut::<acacia_render::CameraViewportProviders>()
            .register_target_validator(acacia_render3d::is_camera3d_target);
    }

    #[cfg(feature = "acacia-rendering2d")]
    {
        app.world.register_component::<acacia_render2d::Camera2D>("Camera2D");
        app.world
            .register_component::<acacia_render2d::SpriteRenderer>("SpriteRenderer");
        app.world.register_component::<acacia_render2d::YSort>("YSort");
        app.world
            .register_component::<acacia_render2d::IsometricSort>("IsometricSort");
        app.world
            .register_component::<acacia_render2d::ParallaxLayer>("ParallaxLayer");
        app.world
            .resource_mut::<acacia_render::CameraViewportProviders>()
            .register_target_validator(|world, target| {
                world.get_component::<acacia_render2d::Camera2D>(target).is_some()
            });
    }

    #[cfg(feature = "acacia-animation2d")]
    {
        app.world
            .register_component::<acacia_animation2d::Animator2D>("Animator2D");
    }

    #[cfg(feature = "acacia-tilemap")]
    {
        app.world.register_component::<acacia_tilemap::Tilemap2D>("Tilemap2D");
        app.world
            .register_component::<acacia_tilemap::TilemapAnimator>("TilemapAnimator");
    }

    #[cfg(feature = "acacia-tilemap3d")]
    {
        app.world
            .register_component::<acacia_tilemap::tilemap3d::Tilemap3D>("Tilemap3D");
    }

    #[cfg(feature = "acacia-ui")]
    {
        app.world.register_component::<acacia_ui::UICanvas>("UICanvas");
        app.world.register_component::<acacia_ui::TextRenderer>("TextRenderer");
    }

    #[cfg(feature = "acacia-graph")]
    {
        app.add_plugin(acacia_graph_view_ui::GraphViewUiPlugin);
        let _ = app.world.remove_resource::<acacia_loader::AssetServer>();
    }

    #[cfg(feature = "acacia-audio")]
    {
        app.world
            .register_component::<acacia_audio::AudioSource3D>("AudioSource3D");
        app.world
            .register_component::<acacia_audio::AudioSource2D>("AudioSource2D");
        app.world
            .register_component::<acacia_audio::AudioListener3D>("AudioListener3D");
        app.world
            .register_component::<acacia_audio::AudioListener2D>("AudioListener2D");
        app.world.register_component::<acacia_audio::AudioRoom>("AudioRoom");
        app.world.register_component::<acacia_audio::AudioPortal>("AudioPortal");
        app.world
            .register_component::<acacia_audio::AudioSurface>("AudioSurface");
        app.world
            .register_component::<acacia_audio::MultiPositionEmitter>("MultiPositionEmitter");
    }

    #[cfg(feature = "acacia-animation3d")]
    {
        app.world
            .register_component::<acacia_animation3d::components::SkeletonRef>("SkeletonRef");
        app.world.register_component::<acacia_animation3d::SkinRef>("SkinRef");
        app.world
            .register_component::<acacia_animation3d::MorphTargetRef>("MorphTargetRef");
        app.world
            .register_component::<acacia_animation3d::MorphWeights>("MorphWeights");
        app.world
            .register_component::<acacia_animation3d::Animator3D>("Animator3D");
        app.world
            .register_component::<acacia_animation3d::components::PoseOutput>("PoseOutput");
        app.world
            .register_component::<acacia_animation3d::SkinningData>("SkinningData");
        app.world
            .register_component::<acacia_animation3d::TransformAnimationTarget3D>("TransformAnimationTarget3D");
    }

    #[cfg(feature = "acacia-navigation2d")]
    {
        acacia_navigation2d::register_navigation2d_components(app);
    }

    #[cfg(feature = "acacia-navigation3d")]
    {
        acacia_navigation3d::register_navigation3d_components(app);
    }

    #[cfg(feature = "acacia-terrain2d")]
    {
        app.world
            .register_component::<acacia_terrain::terrain2d::Terrain2D>("Terrain2D");
    }

    #[cfg(feature = "acacia-terrain3d")]
    {
        app.world.register_component::<acacia_terrain::Terrain3D>("Terrain3D");
        app.world
            .register_component::<acacia_terrain::TerrainStreamingSource>("TerrainStreamingSource");
    }

    #[cfg(feature = "acacia-physics3d")]
    {
        app.world
            .register_component::<acacia_physics3d::Collider3D>("Collider3D");
        app.world
            .register_component::<acacia_physics3d::ColliderProps3D>("ColliderProps3D");
        app.world
            .register_component::<acacia_physics3d::Rigidbody3D>("Rigidbody3D");
        app.world
            .register_component::<acacia_physics3d::CharacterController3D>("CharacterController3D");
    }

    #[cfg(feature = "acacia-physics2d")]
    {
        app.world
            .register_component::<acacia_physics2d::Rigidbody2D>("Rigidbody2D");
        app.world
            .register_component::<acacia_physics2d::ColliderProps2D>("ColliderProps2D");
        app.world
            .register_component::<acacia_physics2d::CharacterController2D>("CharacterController2D");
        app.world
            .register_component::<acacia_physics2d::Collider2D>("Collider2D");
    }

    #[cfg(feature = "acacia-cloth")]
    {
        app.world.register_component::<acacia_cloth::ClothData>("Cloth");
    }

    #[cfg(feature = "acacia-environment3d")]
    {
        app.world
            .register_component::<acacia_environment::Atmosphere>("Atmosphere");
        app.world
            .register_component::<acacia_environment::SkyCubemap>("SkyCubemap");
        app.world
            .register_component::<acacia_environment::VolumetricClouds>("VolumetricClouds");
        app.world
            .register_component::<acacia_environment::VolumetricFog>("VolumetricFog");
    }

    #[cfg(feature = "acacia-lighting2d")]
    {
        app.world
            .register_component::<acacia_light2d::AmbientLight2D>("AmbientLight2D");
        app.world
            .register_component::<acacia_light2d::DirectionalLight2D>("DirectionalLight2D");
        app.world
            .register_component::<acacia_light2d::PointLight2D>("PointLight2D");
        app.world
            .register_component::<acacia_light2d::ShadowCaster2D>("ShadowCaster2D");
    }

    #[cfg(feature = "acacia-particles3d")]
    {
        app.world
            .register_component::<acacia_particles3d::CpuParticleSystem3D>("CpuParticleSystem3D");
        app.world
            .register_component::<acacia_particles3d::GpuParticleSystem3D>("GpuParticleSystem3D");
    }

    #[cfg(feature = "acacia-particles2d")]
    {
        app.world
            .register_component::<acacia_particles2d::CpuParticleSystem2D>("CpuParticleSystem2D");
        app.world
            .register_component::<acacia_particles2d::GpuParticleSystem2D>("GpuParticleSystem2D");
    }

    #[cfg(feature = "acacia-water")]
    {
        app.world
            .register_component::<acacia_water::WaterSurface>("WaterSurface");
        app.world.register_component::<acacia_water::Buoyancy>("Buoyancy");
    }

    app.world.register_component::<acacia_zone::Zone2D>("Zone2D");
    app.world.register_component::<acacia_zone::Zone3D>("Zone3D");
}

/// Register the descriptors added by `register` and attribute every newly
/// added descriptor id to `packages`. Snapshotting the registry's ids before
/// and after the call means a package's registration functions do not have to
/// enumerate the exact descriptors they produce.
fn register_owned(
    registry: &mut NodeComponentRegistry,
    owners: &mut HashMap<DescriptorId, &'static [&'static str]>,
    packages: &'static [&'static str],
    register: impl FnOnce(&mut NodeComponentRegistry),
) {
    let before: HashSet<DescriptorId> = registry
        .descriptors()
        .map(|descriptor| descriptor.descriptor.id)
        .collect();
    register(registry);
    for descriptor in registry.descriptors() {
        let id = descriptor.descriptor.id;
        if !before.contains(&id) {
            owners.insert(id, packages);
        }
    }
}

impl AuthoringComponents {
    /// Report every canonical component whose owning engine package(s) are all
    /// disabled. Runs after canonicalization, so keys are descriptor ids. Keys
    /// with no owners entry (script/native-plugin components) pass through:
    /// the packer already validated those elsewhere.
    pub(super) fn validate_enabled_packages(
        &self,
        node_file: &NodeFile,
        is_enabled: impl Fn(&str) -> bool,
    ) -> Vec<String> {
        let mut issues = Vec::new();
        for node in &node_file.nodes {
            for key in node.components.keys() {
                let Ok(descriptor_id) = key.parse::<DescriptorId>() else {
                    continue;
                };
                let Some(owners) = self.owners.get(&descriptor_id) else {
                    continue;
                };
                if owners.iter().any(|owner| is_enabled(owner)) {
                    continue;
                }
                let component = self
                    .registry
                    .get_by_descriptor_id(descriptor_id)
                    .map(|descriptor| descriptor.name)
                    .unwrap_or("<unknown>");
                let requirement = if let [only] = owners {
                    format!("the disabled engine package '{only}'")
                } else {
                    let names = owners
                        .iter()
                        .map(|owner| format!("'{owner}'"))
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!("one of the disabled engine packages {names}")
                };
                issues.push(format!(
                    "component '{component}' on node '{}' requires {requirement}; \
                     add it to [engine.packages] enabled in acacia.toml",
                    node.name
                ));
            }
        }
        issues
    }
}

#[cfg(test)]
#[path = "../tests/build/authoring_registry/mod.rs"]
mod tests;
