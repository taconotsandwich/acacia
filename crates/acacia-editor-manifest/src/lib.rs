//! Built-in component descriptor manifest assembly.
//!
//! The editor core (`acacia-editor`) is deliberately decoupled from engine
//! domain crates: it only knows the schema types in `acacia-api-desc` and the
//! manifest wire layer in `acacia-api-manifest`. The
//! concrete set of authoring components ships with the engine, so this crate is
//! responsible for harvesting it. It spins up a headless [`App`], lets the
//! engine plugins populate a [`NodeComponentRegistry`] at build time, and
//! snapshots the resulting [`ComponentDescriptor`]s into a [`DescriptorManifest`]
//! both the editor application and the headless CLI inject into their `EditorHost`.
//!
//! No `run()`/`run_once()` is invoked -- plugin `build` is the only phase that
//! touches the registry, and every plugin used here is headless-safe (no GPU,
//! window, or audio-device access). The plugin order matters: `NodePlugin` must
//! come first because it creates the registry and the downstream plugins only
//! register their descriptors when the registry already exists.

#![forbid(unsafe_code)]

pub mod native_manifest;
pub mod node_instances;
pub use node_instances::ProjectRegistryResolver;
mod native_refresh;
pub use native_refresh::{NativeRefreshError, NativeScriptManifestRefresh, refresh_native_script_manifest};

mod settings;
pub use settings::{ProjectSettingsMetadata, project_settings_metadata};

#[cfg(feature = "editor-package-acacia-animation2d")]
use acacia_animation2d::AnimationPlugin2D;
#[cfg(feature = "editor-package-acacia-animation3d")]
use acacia_animation3d::AnimationRuntimePlugin;
use acacia_api_desc::{ComponentDescriptor, DescriptorKey, DescriptorRef, DescriptorValue, FieldDescriptor, FieldType};
use acacia_api_manifest::DescriptorManifest;
use acacia_app::{App, MinimalPlugins};
#[cfg(feature = "editor-package-acacia-audio")]
use acacia_audio::AudioPlugin;
#[cfg(feature = "editor-package-acacia-cloth")]
use acacia_cloth::ClothPlugin;
use acacia_engine_packages::{REQUIRED_ENGINE_PACKAGE, ResolvedEnginePackages};
#[cfg(feature = "editor-package-acacia-environment3d")]
use acacia_environment::EnvironmentPlugin;
#[cfg(feature = "editor-package-acacia-lighting2d")]
use acacia_light2d::LightPlugin2D;
#[cfg(feature = "editor-package-acacia-navigation2d")]
use acacia_navigation2d::NavigationPlugin2D;
#[cfg(feature = "editor-package-acacia-navigation3d")]
use acacia_navigation3d::NavigationPlugin3D;
use acacia_node::{NodeComponentRegistry, NodePlugin};
#[cfg(feature = "editor-package-acacia-physics2d")]
use acacia_physics2d_rapier::PhysicsPlugin2D;
#[cfg(feature = "editor-package-acacia-physics3d")]
use acacia_physics3d_rapier::PhysicsPlugin3D;
#[cfg(feature = "editor-package-acacia-rendering2d")]
use acacia_render2d::SpritePlugin;
#[cfg(feature = "editor-package-acacia-rendering3d")]
use acacia_render3d::RenderPlugin3D;
#[cfg(feature = "editor-package-acacia-terrain3d")]
use acacia_terrain::TerrainPlugin3D;
#[cfg(feature = "editor-package-acacia-tilemap")]
use acacia_tilemap::TilemapPlugin2D;
#[cfg(feature = "editor-package-acacia-tilemap3d")]
use acacia_tilemap3d::TilemapPlugin3D;
#[cfg(feature = "editor-package-acacia-ui")]
use acacia_ui::UIPlugin;
#[cfg(feature = "editor-package-acacia-water")]
use acacia_water::WaterPlugin;

/// A headless app with the plugin of every engine package this crate is
/// compiled with, whose `build` registered the package's components and their
/// descriptors.
fn engine_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);

    // NodePlugin first: it creates the NodeComponentRegistry (and registers
    // RenderLayers / transforms). The splines, render, physics, and audio plugins
    // only add their descriptors when the registry already exists.
    app.add_plugin(NodePlugin);
    acacia_spline::engine::install_splines(&mut app.world);
    #[cfg(all(
        feature = "editor-package-acacia-rendering",
        not(feature = "editor-package-acacia-rendering3d")
    ))]
    app.add_plugin(acacia_render::RenderCorePlugin);
    #[cfg(feature = "editor-package-acacia-rendering")]
    app.add_plugin(acacia_gizmos::GizmosPlugin);
    #[cfg(feature = "editor-package-acacia-post")]
    acacia_post::install_fullscreen_pipelines(&mut app.world);
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    {
        app.add_plugin(RenderPlugin3D);
        app.add_plugin(acacia_line::LinePlugin);
        acacia_material::ZoneOverrides::register(&mut app.world);
    }
    #[cfg(feature = "editor-package-acacia-physics3d")]
    app.add_plugin(PhysicsPlugin3D);
    #[cfg(feature = "editor-package-acacia-cloth")]
    app.add_plugin(ClothPlugin);
    #[cfg(feature = "editor-package-acacia-environment3d")]
    app.add_plugin(EnvironmentPlugin);
    #[cfg(feature = "editor-package-acacia-animation3d")]
    app.add_plugin(AnimationRuntimePlugin);
    // `without_output` keeps audio fully headless: it opens no output device and
    // wires the command channel to a no-op sink.
    #[cfg(feature = "editor-package-acacia-audio")]
    app.add_plugin(AudioPlugin::without_output());

    // Subsystems that landed after the editor branched. Each registers its
    // authoring component descriptors into the registry during `build` and is
    // headless-safe (descriptor registration is guarded on the registry; the
    // GPU render paths live in separate *RenderPlugin types we don't add here).
    // VFX particles (the CPU and GPU particle systems of each dimension).
    #[cfg(feature = "editor-package-acacia-particles3d")]
    app.add_plugin(acacia_particles3d::ParticlePlugin3D);
    #[cfg(feature = "editor-package-acacia-particles2d")]
    app.add_plugin(acacia_particles2d::ParticlePlugin2D);
    // Heightmap terrain (Terrain).
    #[cfg(feature = "editor-package-acacia-terrain3d")]
    app.add_plugin(TerrainPlugin3D);
    // 3D tilemaps (Tilemap3D).
    #[cfg(feature = "editor-package-acacia-tilemap3d")]
    app.add_plugin(TilemapPlugin3D);
    #[cfg(feature = "editor-package-acacia-navigation2d")]
    app.add_plugin(NavigationPlugin2D);
    #[cfg(feature = "editor-package-acacia-navigation3d")]
    app.add_plugin(NavigationPlugin3D);
    #[cfg(feature = "editor-package-acacia-water")]
    app.add_plugin(WaterPlugin);
    // The 2D family. Each plugin's `build` is data-only (no GPU / window /
    // audio): descriptors register through the `NodeComponentRegistry` and the
    // GPU render paths live in separate *RenderPlugin types we don't add here
    // (`RenderPlugin2D`, `TilemapRenderPlugin2D`; `LightPlugin2D::try_init_gpu`
    // no-ops without a `GpuDevice`). Without these, the editor's Add Component
    // picker and node presets could attach ZERO 2D components.
    //
    // Ordering: `SpritePlugin` first (it owns the shared 2D transform / sort
    // registrations the tilemap relies on); `PhysicsPlugin2D` before
    // `TilemapPlugin2D` (the tilemap defensively re-registers Rigidbody2D /
    // Collider2D — idempotent either way, but keeping physics ahead matches the
    // normal install order). `LightPlugin2D` is independent.
    // Sprite (SpriteRenderer / Camera2D / YSort / IsometricSort /
    // ParallaxLayer).
    #[cfg(feature = "editor-package-acacia-rendering2d")]
    app.add_plugin(SpritePlugin);
    // 2D sprite animation (SpriteAnimator).
    #[cfg(feature = "editor-package-acacia-animation2d")]
    app.add_plugin(AnimationPlugin2D);
    // 2D physics (Rigidbody2D / Collider2D / CharacterController2D / Joint2D).
    #[cfg(feature = "editor-package-acacia-physics2d")]
    app.add_plugin(PhysicsPlugin2D);
    // Tilemap (Tilemap).
    #[cfg(feature = "editor-package-acacia-tilemap")]
    app.add_plugin(TilemapPlugin2D);
    #[cfg(feature = "editor-package-acacia-terrain2d")]
    app.add_plugin(acacia_terrain2d::TerrainPlugin2D);
    // 2D lighting (PointLight2D / DirectionalLight2D / AmbientLight /
    // ShadowCaster).
    #[cfg(feature = "editor-package-acacia-lighting2d")]
    app.add_plugin(LightPlugin2D);
    // UI canvas authoring metadata. `UIPlugin` is headless-safe here: it seeds
    // UI resources and registers the UICanvas descriptor without requiring a
    // window or GPU device.
    #[cfg(feature = "editor-package-acacia-ui")]
    app.add_plugin(UIPlugin);

    app
}

/// Assemble the manifest of built-in authoring components by harvesting the
/// descriptors registered by the engine plugins during their headless `build`
/// phase.
pub fn build_builtin_manifest() -> Result<DescriptorManifest, acacia_node::NodeError> {
    let app = engine_app();
    let registry = app.world.resource::<NodeComponentRegistry>();
    let mut manifest = DescriptorManifest::new();
    manifest.components = registry
        .descriptors()
        .map(|descriptor| {
            let mut component = descriptor.component_descriptor.clone();
            component.enableable = app.world.component_is_enableable(descriptor.type_id);
            // The registry's `default_fn` is the authoritative source of a
            // native component's real defaults (e.g. MeshRenderer's
            // `ReceiveShadows = true` and `ShadowCastingMode = "On"`). The cloned `ComponentDescriptor` only carries
            // field *types*, so without this its bool fields would seed as
            // `false`. Harvest the default value table and copy each field's
            // value into `FieldDescriptor.default_value` so downstream editor
            // consumers (add-component seeding, inspector display,
            // reset-to-default) read the correct value.
            if let Some(default_fn) = descriptor.default_fn.as_ref()
                && let acacia_binary::Value::Table(table) = default_fn()?
            {
                seed_field_defaults(&mut component, &table);
            }
            Ok(component)
        })
        .collect::<Result<Vec<_>, acacia_node::NodeError>>()?;
    type_2d_asset_ref_fields(&mut manifest.components);
    Ok(manifest)
}

pub fn build_builtin_manifest_for_packages(
    packages: &ResolvedEnginePackages,
) -> Result<DescriptorManifest, acacia_node::NodeError> {
    let mut manifest = build_builtin_manifest()?;
    manifest
        .components
        .retain(|component| packages.contains(component_package_id(&component.name)));
    Ok(manifest)
}

/// Failure building the built-in component descriptor manifest for a project.
#[derive(Debug, thiserror::Error)]
pub enum ProjectComponentManifestError {
    #[error("{0}")]
    ProjectManifest(#[source] acacia_project::manifest::ManifestError),
    #[error("{0}")]
    Node(#[source] acacia_node::NodeError),
}

pub fn build_project_component_manifest(
    project_root: &std::path::Path,
) -> Result<DescriptorManifest, ProjectComponentManifestError> {
    let manifest = acacia_project::manifest::ProjectManifest::load(project_root)
        .map_err(ProjectComponentManifestError::ProjectManifest)?;
    let packages = manifest
        .resolve_engine_packages()
        .map_err(ProjectComponentManifestError::ProjectManifest)?;
    build_builtin_manifest_for_packages(&packages).map_err(ProjectComponentManifestError::Node)
}

pub fn component_package_id(component_name: &str) -> &'static str {
    match component_name {
        "Transform2D" | "WorldTransform2D" => "acacia-rendering2d",
        "Transform3D" | "WorldTransform3D" => "acacia-rendering3d",

        "Camera2D" | "SpriteRenderer" | "SortingGroup" | "SpriteMask" | "YSort" | "IsometricSort" | "ParallaxLayer" => {
            "acacia-rendering2d"
        }
        "SpriteAnimator"
        | "Animator2D"
        | "SkeletonRenderer"
        | "SkeletonShadowCaster"
        | "SocketAttachment2D"
        | "TransformAnimationTarget2D"
        | "SkeletonCollider"
        | "RagdollMapping2D" => "acacia-animation2d",

        "Camera3D"
        | "MeshFilter"
        | "MeshRenderer"
        | "InstancedMeshRenderer"
        | "SkinnedMeshRenderer"
        | "BillboardRenderer"
        | "Decal"
        | "LineRenderer"
        | "TrailRenderer"
        | "DirectionalLight3D"
        | "PointLight3D"
        | "SpotLight3D"
        | "RectLight"
        | "DiscLight"
        | "ReflectionProbe"
        | "ProbeVolume"
        | "LodGroup"
        | "LodIndex"
        | "LodCrossfade" => "acacia-rendering3d",

        "Rigidbody2D" | "Collider2D" | "CharacterController2D" | "Joint2D" => "acacia-physics2d",

        "Rigidbody3D" | "Collider3D" | "CharacterController3D" | "Joint3D" => "acacia-physics3d",

        "AudioSource2D" | "AudioListener2D" => "acacia-audio",
        "AudioSource3D" | "AudioListener3D" => "acacia-audio",
        "AudioRoom" | "AudioPortal" | "AudioSurface" | "MultiPositionEmitter" => "acacia-audio",

        "RootMotionDelta" => "acacia-animation3d",
        "SkeletonRef"
        | "PoseOutput"
        | "SocketAttachment3D"
        | "Animator3D"
        | "SkinningData"
        | "SkinRef"
        | "MorphTargetRef"
        | "MorphWeights"
        | "TransformAnimationTarget3D"
        | "RagdollMapping3D" => "acacia-animation3d",

        "Tilemap2D" | "TilemapAnimator" | "TilemapHydrationState" | "TilemapColliderState" | "TilemapColliderChild" => {
            "acacia-tilemap"
        }

        "Tilemap3D" | "Tilemap3DHydrationState" | "ChunkColliderState" | "ChunkColliderChild" => "acacia-tilemap3d",

        "PointLight2D" | "SpotLight2D" | "DirectionalLight2D" | "AmbientLight" | "ShadowCaster" => "acacia-lighting2d",

        "NavMeshSurface3D" | "NavMeshAgent3D" | "NavMeshObstacle3D" | "NavMeshAreaModifier" | "OffMeshLink" => {
            "acacia-navigation3d"
        }
        "NavMeshSurface2D" | "NavMeshAgent2D" | "NavMeshObstacle2D" => "acacia-navigation2d",

        "Terrain2D" | "ShapeMeshCache" => "acacia-terrain2d",
        "Terrain3D" | "TerrainTile" | "TerrainCollider" | "TerrainGpuStorage" | "TerrainStreamingSource" => {
            "acacia-terrain3d"
        }
        "Cloth" | "ClothMeshOutput" => "acacia-cloth",
        "Atmosphere" | "SkyCubemap" | "VolumetricClouds" | "VolumetricFog" => "acacia-environment3d",

        "CpuParticleSystem3D" | "GpuParticleSystem3D" => "acacia-particles3d",
        "CpuParticleSystem2D" | "GpuParticleSystem2D" => "acacia-particles2d",
        "WaterSurface" | "Buoyancy" => "acacia-water",

        "TextRenderer" | "CameraRenderOverrides" | "GizmoRenderer2D" | "GizmoRenderer3D" => "acacia-rendering",
        "UICanvas" => "acacia-ui",
        // `RenderLayers`, `Tags`, `Disabled`, `NodeRole`, `Spline2D`,
        // `Spline3D`, `Zone2D`, and `Zone3D` are the authoring components owned
        // by the always-enabled core package (`NodePlugin`, `acacia-spline`,
        // `acacia-zone`).
        // Naming them explicitly keeps them out of the silent `_` fallback so
        // the drift guard can treat core as a deliberate attribution here and a
        // bug everywhere else.
        "RenderLayers" | "Tags" | "Disabled" | "NodeRole" | "Spline2D" | "Spline3D" | "Zone2D" | "Zone3D" => {
            REQUIRED_ENGINE_PACKAGE
        }

        _ => REQUIRED_ENGINE_PACKAGE,
    }
}

/// The expected asset `type_name` for each 2D-family `AssetRef` field that the
/// engine plugins register as a bare `AssetRef { asset_type: None }`. The key is
/// the asset registry's `type_name` (what the importers stamp:
/// `acacia.render2d.sprite`, `acacia.animation2d.spriteanimationclip`,
/// `acacia.tilemap.tileset`, `acacia.tilemap.tiledata`); the reference picker filters
/// candidate assets against it so e.g. `SpriteAnimator.Clip` lists only animation
/// clips, never audio or textures.
///
/// INVARIANT: every entry must be `(component_name, field_name, asset_type)`
/// where `field_name` commits an asset id (a `parse_asset_id_field` value), so
/// the picker's kind-filtered asset list and the field's value domain agree.
/// `SpriteRenderer.Sprite` is included: its serialized value is the sprite
/// asset's id (`r.sprite.id()`), not a named sub-asset, so it correctly lists
/// sprite assets even though the inspector renders the resolved sprite's name.
const TYPED_2D_ASSET_REFS: &[(&str, &str, &str)] = &[
    ("Animator2D", "Clip", "acacia.animation2d.animationclip2d"),
    ("Animator2D", "Skeleton", "acacia.animation2d.skeleton2d"),
    ("Animator2D", "Skin", "acacia.animation2d.skin2d"),
    ("SpriteAnimator", "Clip", "acacia.animation2d.spriteanimationclip"),
    ("SpriteMask", "Sprite", "acacia.render2d.sprite"),
    ("SpriteRenderer", "Material", "acacia.material.materialinstance"),
    ("SpriteRenderer", "Sprite", "acacia.render2d.sprite"),
    ("Terrain2D", "Profile", "acacia.terrain.shapeprofile"),
    ("Tilemap2D", "Tileset", "acacia.tilemap.tileset"),
    ("Tilemap2D", "TileData", "acacia.tilemap.tiledata"),
    ("TilemapAnimator", "Clip", "acacia.tilemap.animationclip"),
];

/// Thread the expected asset kind onto the 2D-family `AssetRef` fields harvested
/// as bare `AssetRef { asset_type: None }`. The editor core derives
/// `InspectorField.asset_type` from `AssetRef`'s `asset_type` descriptor, so
/// without this the reference picker for these fields falls back to listing
/// EVERY asset (audio clips included). Only fields that are still a bare
/// `AssetRef` are rewritten, so a future engine-side typing would take
/// precedence and this never clobbers a declared type.
fn type_2d_asset_ref_fields(components: &mut [ComponentDescriptor]) {
    for component in components {
        for (target_component, target_field, asset_type) in TYPED_2D_ASSET_REFS {
            if component.name != *target_component {
                continue;
            }
            for field in &mut component.fields {
                if field.name != *target_field {
                    continue;
                }
                if matches!(field.ty, FieldType::AssetRef { asset_type: None }) {
                    // `type_name` strings are non-empty, whitespace-free, and
                    // control-free, so `DescriptorKey::new` cannot fail here; an
                    // unexpected failure leaves the field untyped (picker lists
                    // all assets) rather than panicking the harvest.
                    if let Ok(key) = DescriptorKey::new(*asset_type) {
                        field.ty = FieldType::AssetRef {
                            asset_type: Some(DescriptorRef::new(key)),
                        };
                    }
                }
            }
        }
    }
}

/// Copy default values from a harvested value table into the matching fields of
/// `component`, recursing into nested `Table` fields.
fn seed_field_defaults(component: &mut ComponentDescriptor, table: &acacia_binary::Table) {
    seed_fields(&mut component.fields, table);
}

fn seed_fields(fields: &mut [FieldDescriptor], table: &acacia_binary::Table) {
    for field in fields {
        let Some(value) = table.get(&field.name) else {
            continue;
        };
        if let acacia_api_desc::FieldType::Table { fields: nested_fields } = &mut field.ty
            && let acacia_binary::Value::Table(nested) = value
        {
            seed_fields(nested_fields, nested);
        }
        field.default_value = Some(DescriptorValue(value_to_json(value)));
    }
}

/// Convert a harvested value into the `serde_json::Value` representation
/// stored in `FieldDescriptor.default_value`. The editor's
/// `descriptor_value_to_toml` reverses this exactly: floats stay floats (so
/// `as_i64()` returns `None` and the value round-trips to `Float`), integers
/// stay integers, and tables/arrays recurse.
fn value_to_json(value: &acacia_binary::Value) -> serde_json::Value {
    match value {
        acacia_binary::Value::Boolean(value) => serde_json::Value::Bool(*value),
        acacia_binary::Value::Integer(value) => serde_json::Value::Number((*value).into()),
        acacia_binary::Value::Float(value) => serde_json::Number::from_f64(*value)
            .map(serde_json::Value::Number)
            .unwrap_or(serde_json::Value::Null),
        acacia_binary::Value::String(value) | acacia_binary::Value::Datetime(value) => {
            serde_json::Value::String(value.clone())
        }
        acacia_binary::Value::Array(values) => serde_json::Value::Array(values.iter().map(value_to_json).collect()),
        acacia_binary::Value::Table(values) => serde_json::Value::Object(
            values
                .iter()
                .map(|(key, value)| (key.clone(), value_to_json(value)))
                .collect(),
        ),
    }
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
