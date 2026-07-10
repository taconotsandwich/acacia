//! Built-in component descriptor manifest assembly.
//!
//! The editor core (`acacia-editor`) is deliberately decoupled from engine
//! domain crates: it only knows the schema types in `acacia-api-desc`. The
//! concrete set of authoring components ships with the engine, so this crate is
//! responsible for harvesting it. It spins up a headless [`App`], lets the
//! engine plugins populate a [`NodeComponentRegistry`] at build time, and
//! snapshots the resulting [`ComponentDescriptor`]s into a [`DescriptorManifest`]
//! both the Slint shell and the headless CLI inject into their `EditorHost`.
//!
//! No `run()`/`run_once()` is invoked -- plugin `build` is the only phase that
//! touches the registry, and every plugin used here is headless-safe (no GPU,
//! window, or audio-device access). The plugin order matters: `NodePlugin` must
//! come first because it creates the registry and the downstream plugins only
//! register their descriptors when the registry already exists.

#[cfg(feature = "editor-package-acacia-animation")]
use acacia_animation::AnimationRuntimePlugin;
use acacia_api_desc::{
    ComponentDescriptor, DescriptorKey, DescriptorManifest, DescriptorRef, DescriptorValue,
    FieldDescriptor, FieldType,
};
use acacia_app::{App, MinimalPlugins};
#[cfg(feature = "editor-package-acacia-audio")]
use acacia_audio::AudioPlugin;
#[cfg(feature = "editor-package-acacia-cloth")]
use acacia_cloth::ClothPlugin;
use acacia_engine_packages::{ResolvedEnginePackages, REQUIRED_ENGINE_PACKAGE};
#[cfg(feature = "editor-package-acacia-render2d")]
use acacia_light2d::Light2DPlugin;
#[cfg(any(
    feature = "editor-package-acacia-navigation2d",
    feature = "editor-package-acacia-navigation3d"
))]
use acacia_navigation::NavigationPlugin;
use acacia_node::{NodeComponentRegistry, NodePlugin};
#[cfg(feature = "editor-package-acacia-physics2d")]
use acacia_physics2d_rapier::Physics2DPlugin;
#[cfg(feature = "editor-package-acacia-physics3d")]
use acacia_physics3d_rapier::Physics3DPlugin;
#[cfg(feature = "editor-package-acacia-render")]
use acacia_render::RenderGraphPlugin;
#[cfg(feature = "editor-package-acacia-render2d")]
use acacia_render2d::SpritePlugin;
#[cfg(feature = "editor-package-acacia-terrain")]
use acacia_terrain::TerrainPlugin;
#[cfg(feature = "editor-package-acacia-render2d")]
use acacia_tilemap::TilemapPlugin;
#[cfg(feature = "editor-package-acacia-ui")]
use acacia_ui::UiPlugin;
#[cfg(any(
    feature = "editor-package-acacia-particles2d",
    feature = "editor-package-acacia-particles3d"
))]
use acacia_vfx::VfxPlugin;
#[cfg(feature = "editor-package-acacia-video")]
use acacia_video::VideoPlugin;

/// Assemble the manifest of built-in authoring components by harvesting the
/// descriptors registered by the engine plugins during their headless `build`
/// phase.
pub fn build_builtin_manifest() -> DescriptorManifest {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);

    // NodePlugin first: it creates the NodeComponentRegistry (and registers
    // Layers / transforms). The render, physics, and audio plugins only add
    // their descriptors when the registry already exists.
    app.add_plugin(NodePlugin);
    #[cfg(feature = "editor-package-acacia-render")]
    app.add_plugin(RenderGraphPlugin);
    #[cfg(feature = "editor-package-acacia-physics3d")]
    app.add_plugin(Physics3DPlugin);
    #[cfg(feature = "editor-package-acacia-cloth")]
    app.add_plugin(ClothPlugin);
    #[cfg(feature = "editor-package-acacia-animation")]
    app.add_plugin(AnimationRuntimePlugin);
    // `without_output` keeps audio fully headless: it opens no output device and
    // wires the command channel to a no-op sink.
    #[cfg(feature = "editor-package-acacia-audio")]
    app.add_plugin(AudioPlugin::without_output());

    // Subsystems that landed after the editor branched. Each registers its
    // authoring component descriptors into the registry during `build` and is
    // headless-safe (descriptor registration is guarded on the registry; the
    // GPU render paths live in separate *RenderPlugin types we don't add here).
    // VFX particles (ParticleEmitter / ParticleEmitter2D).
    #[cfg(any(
        feature = "editor-package-acacia-particles2d",
        feature = "editor-package-acacia-particles3d"
    ))]
    app.add_plugin(VfxPlugin);
    // Heightmap terrain (Terrain).
    #[cfg(feature = "editor-package-acacia-terrain")]
    app.add_plugin(TerrainPlugin);
    // Navigation (NavMeshSurface / Agent / Obstacle / AreaModifier / OffMeshLink).
    #[cfg(any(
        feature = "editor-package-acacia-navigation2d",
        feature = "editor-package-acacia-navigation3d"
    ))]
    app.add_plugin(NavigationPlugin);
    // In-world video surface (VideoPlayer). Data-only here: the GPU cutscene
    // splice lives in `VideoCutsceneRenderPlugin`, which we deliberately omit so
    // this harvest stays headless and warning-free.
    #[cfg(feature = "editor-package-acacia-video")]
    app.add_plugin(VideoPlugin);

    // The 2D family. Each plugin's `build` is data-only (no GPU / window /
    // audio): descriptors register through the `NodeComponentRegistry` and the
    // GPU render paths live in separate *RenderPlugin types we don't add here
    // (`SpriteRenderPlugin`, `TilemapRenderPlugin`; `Light2DPlugin::try_init_gpu`
    // no-ops without a `GpuDevice`). Without these, the editor's Add Component
    // picker and node presets could attach ZERO 2D components.
    //
    // Ordering: `SpritePlugin` first (it owns the shared 2D transform / sort
    // registrations the tilemap relies on); `Physics2DPlugin` before
    // `TilemapPlugin` (the tilemap defensively re-registers Rigidbody2D /
    // Collider2D — idempotent either way, but keeping physics ahead matches the
    // normal install order). `Light2DPlugin` is independent.
    // Sprite (SpriteRenderer2D / Camera2D / Animator2D / YSort / IsometricSort /
    // ParallaxLayer).
    #[cfg(feature = "editor-package-acacia-render2d")]
    app.add_plugin(SpritePlugin);
    // 2D physics (Rigidbody2D / Collider2D / ColliderProps2D / Layers2D /
    // CharacterController2D).
    #[cfg(feature = "editor-package-acacia-physics2d")]
    app.add_plugin(Physics2DPlugin);
    // Tilemap (Tilemap).
    #[cfg(feature = "editor-package-acacia-render2d")]
    app.add_plugin(TilemapPlugin);
    // 2D lighting (PointLight2D / DirectionalLight2D / AmbientLight2D /
    // ShadowCaster2D).
    #[cfg(feature = "editor-package-acacia-render2d")]
    app.add_plugin(Light2DPlugin);
    // UI canvas authoring metadata. `UiPlugin` is headless-safe here: it seeds
    // UI resources and registers the UICanvas descriptor without requiring a
    // window or GPU device.
    #[cfg(feature = "editor-package-acacia-ui")]
    app.add_plugin(UiPlugin);

    let registry = app.world.resource::<NodeComponentRegistry>();
    let mut manifest = DescriptorManifest::new();
    manifest.components = registry
        .descriptors()
        .map(|descriptor| {
            let mut component = descriptor.component_descriptor.clone();
            // The registry's `default_fn` is the authoritative source of a
            // native component's real defaults (e.g. MeshRenderer3D's
            // `Enabled = true`). The cloned `ComponentDescriptor` only carries
            // field *types*, so without this its bool fields would seed as
            // `false`. Harvest the default TOML table and copy each field's
            // value into `FieldDescriptor.default_value` so downstream editor
            // consumers (add-component seeding, inspector display,
            // reset-to-default) read the correct value.
            if let Some(default_fn) = descriptor.default_fn.as_ref() {
                if let toml::Value::Table(table) = default_fn() {
                    seed_field_defaults(&mut component, &table);
                }
            }
            component
        })
        .collect();
    type_2d_asset_ref_fields(&mut manifest.components);
    manifest
}

pub fn build_builtin_manifest_for_packages(
    packages: &ResolvedEnginePackages,
) -> DescriptorManifest {
    let mut manifest = build_builtin_manifest();
    manifest
        .components
        .retain(|component| packages.contains(component_package_id(&component.name)));
    manifest
}

pub fn component_package_id(component_name: &str) -> &'static str {
    match component_name {
        "LocalTransform2D" | "GlobalTransform2D" => "acacia-render2d",
        "LocalTransform3D" | "GlobalTransform3D" => "acacia-render3d",

        "Camera2D" | "SpriteRenderer2D" | "Animator2D" | "YSort" | "IsometricSort"
        | "ParallaxLayer" => "acacia-render2d",

        "Camera3D"
        | "MeshFilter3D"
        | "MeshRenderer3D"
        | "BillboardRenderer3D"
        | "DirectionalLight3D"
        | "PointLight3D"
        | "SpotLight3D"
        | "ShadowCaster"
        | "LodGroup"
        | "LodIndex"
        | "LodCrossfade" => "acacia-render3d",

        "Rigidbody2D" | "Collider2D" | "ColliderProps2D" | "Layers2D" | "CharacterController2D" => {
            "acacia-physics2d"
        }

        "Rigidbody3D" | "Collider3D" | "ColliderProps3D" | "CharacterController3D" | "Joint3D" => {
            "acacia-physics3d"
        }

        "AudioSource2D" | "AudioListener2D" => "acacia-audio",
        "AudioSource3D" | "AudioListener3D" => "acacia-audio",

        "RootMotionDelta" => "acacia-animation",
        "SkeletonRef" | "PoseOutput" | "SocketAttachment" | "Animator3D" => "acacia-animation",

        "Tilemap" | "TilemapHydrationState" | "TilemapColliderState" | "TilemapColliderChild" => {
            "acacia-render2d"
        }

        "PointLight2D" | "DirectionalLight2D" | "AmbientLight2D" | "ShadowCaster2D" => {
            "acacia-render2d"
        }

        "NavMeshSurface"
        | "NavMeshAgent"
        | "NavMeshObstacle"
        | "NavMeshAreaModifier"
        | "OffMeshLink" => "acacia-navigation3d",
        "NavMeshSurface2D" | "NavMeshAgent2D" | "NavMeshObstacle2D" => "acacia-navigation2d",

        "Terrain" | "TerrainTile" | "TerrainCollider" | "TerrainGpuStorage" => "acacia-terrain",
        "Cloth3D" | "ClothMeshOutput" => "acacia-cloth",

        "ParticleEmitter" => "acacia-particles3d",
        "ParticleEmitter2D" => "acacia-particles2d",

        "UICanvas" => "acacia-ui",
        "VideoPlayer" => "acacia-video",

        _ => REQUIRED_ENGINE_PACKAGE,
    }
}

/// The expected asset `type_name` for each 2D-family `AssetRef` field that the
/// engine plugins register as a bare `AssetRef { asset_type: None }`. The key is
/// the asset registry's `type_name` (what the importers stamp: `Sprite`,
/// `AnimationClip2D`, `Tileset`, `TileData`); the reference picker filters
/// candidate assets against it so e.g. `Animator2D.Clip` lists only animation
/// clips, never audio or textures.
///
/// INVARIANT: every entry must be `(component_name, field_name, asset_type)`
/// where `field_name` commits an asset id (a `parse_asset_id_field` value), so
/// the picker's kind-filtered asset list and the field's value domain agree.
/// `SpriteRenderer2D.Sprite` is included: its serialized value is the sprite
/// asset's id (`r.sprite.id()`), not a named sub-asset, so it correctly lists
/// `Sprite` assets even though the inspector renders the resolved sprite's name.
const TYPED_2D_ASSET_REFS: &[(&str, &str, &str)] = &[
    ("Animator2D", "Clip", "AnimationClip2D"),
    ("SpriteRenderer2D", "Sprite", "Sprite"),
    ("Tilemap", "Tileset", "Tileset"),
    ("Tilemap", "TileData", "TileData"),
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

/// Copy default values from a harvested TOML table into the matching fields of
/// `component`, recursing into nested `Table` fields.
fn seed_field_defaults(
    component: &mut ComponentDescriptor,
    table: &toml::map::Map<String, toml::Value>,
) {
    seed_fields(&mut component.fields, table);
}

fn seed_fields(fields: &mut [FieldDescriptor], table: &toml::map::Map<String, toml::Value>) {
    for field in fields {
        let Some(value) = table.get(&field.name) else {
            continue;
        };
        if let acacia_api_desc::FieldType::Table {
            fields: nested_fields,
        } = &mut field.ty
        {
            if let toml::Value::Table(nested) = value {
                seed_fields(nested_fields, nested);
            }
        }
        field.default_value = Some(DescriptorValue(toml_to_json(value)));
    }
}

/// Convert a harvested TOML value into the `serde_json::Value` representation
/// stored in `FieldDescriptor.default_value`. The editor's
/// `descriptor_value_to_toml` reverses this exactly: floats stay floats (so
/// `as_i64()` returns `None` and the value round-trips to `Float`), integers
/// stay integers, and tables/arrays recurse.
fn toml_to_json(value: &toml::Value) -> serde_json::Value {
    match value {
        toml::Value::Boolean(value) => serde_json::Value::Bool(*value),
        toml::Value::Integer(value) => serde_json::Value::Number((*value).into()),
        toml::Value::Float(value) => serde_json::Number::from_f64(*value)
            .map(serde_json::Value::Number)
            .unwrap_or(serde_json::Value::Null),
        toml::Value::String(value) => serde_json::Value::String(value.clone()),
        toml::Value::Datetime(value) => serde_json::Value::String(value.to_string()),
        toml::Value::Array(values) => {
            serde_json::Value::Array(values.iter().map(toml_to_json).collect())
        }
        toml::Value::Table(values) => serde_json::Value::Object(
            values
                .iter()
                .map(|(key, value)| (key.clone(), toml_to_json(value)))
                .collect(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The manifest must carry every core authoring component the inspector is
    /// expected to render typed. This guards both the plugin set and their build
    /// ordering: drop a plugin and one of these names disappears.
    #[test]
    fn builtin_manifest_contains_core_authoring_components() {
        let manifest = build_builtin_manifest();
        let names: Vec<&str> = manifest
            .components
            .iter()
            .map(|component| component.name.as_str())
            .collect();

        for expected in [
            "Camera3D",
            "MeshRenderer3D",
            "DirectionalLight3D",
            "PointLight3D",
            "SpotLight3D",
            "Collider3D",
            "Rigidbody3D",
            "AudioListener3D",
            "Layers",
            "UICanvas",
        ] {
            assert!(
                names.contains(&expected),
                "built-in manifest is missing the `{expected}` authoring component; got {names:?}"
            );
        }
    }

    /// The subsystems that landed after the editor branched (vfx particles,
    /// terrain, cloth, navigation) must also surface in the manifest. This guards
    /// the `VfxPlugin` / `TerrainPlugin` / `ClothPlugin` / `NavigationPlugin` additions to the
    /// harvest: drop one and its components disappear from the inspector.
    #[test]
    fn builtin_manifest_contains_new_subsystem_components() {
        let manifest = build_builtin_manifest();
        let names: Vec<&str> = manifest
            .components
            .iter()
            .map(|component| component.name.as_str())
            .collect();

        for expected in [
            "ParticleEmitter",
            "ParticleEmitter2D",
            "Terrain",
            "Cloth3D",
            "NavMeshSurface",
            "NavMeshAgent",
            "NavMeshObstacle",
            "NavMeshAreaModifier",
            "OffMeshLink",
        ] {
            assert!(
                names.contains(&expected),
                "built-in manifest is missing the `{expected}` authoring component; got {names:?}"
            );
        }
    }

    /// The in-world video surface (`VideoPlugin`) must surface its `VideoPlayer`
    /// authoring component so the editor's Add Component picker offers it and a
    /// saved scene round-trips it. Drop `VideoPlugin` from the harvest and the
    /// component vanishes from the inspector. The `clip` field must harvest as an
    /// `AssetRef` so the inspector renders a clip reference picker.
    #[test]
    fn builtin_manifest_contains_video_player() {
        use acacia_api_desc::{ComponentCategory, FieldType};

        let manifest = build_builtin_manifest();
        let descriptor = component(&manifest, "VideoPlayer");

        assert_eq!(
            descriptor.category,
            ComponentCategory::Rendering,
            "VideoPlayer should be categorized Rendering, got {:?}",
            descriptor.category
        );
        assert!(
            descriptor.classification.authoring,
            "VideoPlayer should be authoring-classified so the Add Component picker offers it"
        );

        let field_names: Vec<&str> = descriptor
            .fields
            .iter()
            .map(|field| field.name.as_str())
            .collect();
        for expected in ["clip", "render_mode", "looping", "speed", "desired_state"] {
            assert!(
                field_names.contains(&expected),
                "VideoPlayer is missing the `{expected}` authored field; got {field_names:?}"
            );
        }

        let clip = field(descriptor, "clip");
        assert!(
            matches!(clip.ty, FieldType::AssetRef { .. }),
            "VideoPlayer.clip should harvest as an AssetRef so the inspector shows a clip picker, got {:?}",
            clip.ty
        );
    }

    /// The 2D family (`SpritePlugin` / `Physics2DPlugin` / `TilemapPlugin` /
    /// `Light2DPlugin`) must surface in the manifest with the right categories.
    /// Before these plugins were harvested the editor's Add Component picker and
    /// node presets could attach ZERO 2D components. Drop a plugin here and the
    /// whole sub-family vanishes from the inspector.
    #[test]
    fn builtin_manifest_contains_2d_components() {
        use acacia_api_desc::ComponentCategory;

        let manifest = build_builtin_manifest();

        // (name, expected category) for each newly-harvested 2D authoring
        // component. The category drives the Add Component picker grouping.
        let expected: &[(&str, ComponentCategory)] = &[
            // Sprite (rendering).
            ("SpriteRenderer2D", ComponentCategory::Rendering),
            ("Camera2D", ComponentCategory::Rendering),
            ("Animator2D", ComponentCategory::Rendering),
            ("YSort", ComponentCategory::Rendering),
            ("IsometricSort", ComponentCategory::Rendering),
            ("ParallaxLayer", ComponentCategory::Rendering),
            // Tilemap (rendering).
            ("Tilemap", ComponentCategory::Rendering),
            // 2D physics.
            ("Rigidbody2D", ComponentCategory::Physics),
            ("Collider2D", ComponentCategory::Physics),
            ("ColliderProps2D", ComponentCategory::Physics),
            ("Layers2D", ComponentCategory::Physics),
            ("CharacterController2D", ComponentCategory::Physics),
            // 2D lighting (rendering).
            ("PointLight2D", ComponentCategory::Rendering),
            ("DirectionalLight2D", ComponentCategory::Rendering),
            ("AmbientLight2D", ComponentCategory::Rendering),
            ("ShadowCaster2D", ComponentCategory::Rendering),
        ];

        for (name, category) in expected {
            let descriptor = component(&manifest, name);
            assert_eq!(
                descriptor.category, *category,
                "2D component `{name}` should be categorized as {category:?}, got {:?}",
                descriptor.category
            );
            assert!(
                descriptor.classification.authoring,
                "2D component `{name}` should be authoring-classified so the Add Component picker offers it"
            );
        }
    }

    #[test]
    fn builtin_manifest_carries_uicanvas_enum_fields() {
        let manifest = build_builtin_manifest();
        let canvas = component(&manifest, "UICanvas");

        let enum_variants = |field_name: &str| -> Vec<&str> {
            let field = canvas
                .fields
                .iter()
                .find(|field| field.name == field_name)
                .unwrap_or_else(|| panic!("UICanvas missing `{field_name}` field"));
            match &field.ty {
                FieldType::Enum { variants } => variants.iter().map(String::as_str).collect(),
                ty => panic!("UICanvas `{field_name}` should be enum, got {ty:?}"),
            }
        };

        assert_eq!(
            enum_variants("RenderMode"),
            vec!["ScreenSpaceOverlay", "ScreenSpaceCamera", "WorldSpace"]
        );
        assert_eq!(
            enum_variants("ScaleMode"),
            vec!["ConstantPixelSize", "ScaleWithScreenSize"]
        );
        assert_eq!(
            enum_variants("ScreenMatchMode"),
            vec!["MatchWidthOrHeight", "Expand", "Shrink"]
        );
    }

    /// The 2D-family `AssetRef` fields the engine plugins register as a bare
    /// `AssetRef { asset_type: None }` must be re-typed with the asset
    /// registry's `type_name` so the reference picker filters to the right
    /// asset kind (e.g. `Animator2D.Clip` lists only `AnimationClip2D` assets,
    /// not audio). Without `type_2d_asset_ref_fields` the picker fell back to
    /// listing EVERY asset for these fields.
    #[test]
    fn manifest_types_2d_asset_ref_fields() {
        use acacia_api_desc::FieldType;

        let manifest = build_builtin_manifest();

        let expected: &[(&str, &str, &str)] = &[
            ("Animator2D", "Clip", "AnimationClip2D"),
            ("SpriteRenderer2D", "Sprite", "Sprite"),
            ("Tilemap", "Tileset", "Tileset"),
            ("Tilemap", "TileData", "TileData"),
        ];

        for (component_name, field_name, asset_type) in expected {
            let descriptor = component(&manifest, component_name);
            let field = field(descriptor, field_name);
            match &field.ty {
                FieldType::AssetRef {
                    asset_type: Some(reference),
                } => assert_eq!(
                    reference.key.as_str(),
                    *asset_type,
                    "{component_name}.{field_name} should expect `{asset_type}` assets"
                ),
                other => panic!(
                    "{component_name}.{field_name} should be a typed AssetRef, got {other:?}"
                ),
            }
        }
    }

    /// Sanity-check the harvested defaults for the two preset-backing 2D
    /// components. A fresh `SpriteRenderer2D` must arrive visible with a unit
    /// tint and a centered pivot (not all-zero / invisible), and a fresh
    /// `Camera2D` must arrive enabled at unit zoom. This guards that the
    /// `default_fn` harvest threads real defaults through for the 2D family the
    /// same way it does for `MeshRenderer3D`.
    #[test]
    fn sprite_and_camera_2d_defaults_are_sane() {
        let manifest = build_builtin_manifest();

        let sprite = component(&manifest, "SpriteRenderer2D");
        assert_eq!(
            field(sprite, "Visible").default_value,
            Some(DescriptorValue::new(true)),
            "a fresh SpriteRenderer2D must be Visible"
        );
        assert_eq!(
            field(sprite, "UseAssetPivot").default_value,
            Some(DescriptorValue::new(true))
        );
        for channel in ["ColorR", "ColorG", "ColorB", "ColorA"] {
            assert_eq!(
                field(sprite, channel).default_value,
                Some(DescriptorValue::new(1.0_f64)),
                "SpriteRenderer2D.{channel} should default to a unit (white, opaque) tint"
            );
        }
        for axis in ["PivotX", "PivotY"] {
            assert_eq!(
                field(sprite, axis).default_value,
                Some(DescriptorValue::new(0.5_f64)),
                "SpriteRenderer2D.{axis} should default to a centered pivot"
            );
        }

        let camera = component(&manifest, "Camera2D");
        assert_eq!(
            field(camera, "Enabled").default_value,
            Some(DescriptorValue::new(true)),
            "a fresh Camera2D must be Enabled"
        );
        assert_eq!(
            field(camera, "Zoom").default_value,
            Some(DescriptorValue::new(1.0_f64)),
            "a fresh Camera2D must default to unit zoom (not 0, which would be degenerate)"
        );
    }

    /// The harvested builtin manifest must carry each component's node dimension
    /// so the editor's Add Component picker can filter by it. This proves the
    /// `ComponentDimension` classification set on the engine-side descriptors
    /// flows through the harvest (it rides on the cloned `ComponentDescriptor`)
    /// into the editor model unchanged.
    #[test]
    fn builtin_manifest_carries_component_dimensions() {
        use acacia_api_desc::ComponentDimension;

        let manifest = build_builtin_manifest();

        let expected: &[(&str, ComponentDimension)] = &[
            // 2D renderers / physics / lights require a 2D node.
            ("SpriteRenderer2D", ComponentDimension::Requires2D),
            ("Tilemap", ComponentDimension::Requires2D),
            ("Camera2D", ComponentDimension::Requires2D),
            ("Rigidbody2D", ComponentDimension::Requires2D),
            ("PointLight2D", ComponentDimension::Requires2D),
            ("ParticleEmitter2D", ComponentDimension::Requires2D),
            // 3D renderers / physics / lights require a 3D node.
            ("MeshRenderer3D", ComponentDimension::Requires3D),
            ("Camera3D", ComponentDimension::Requires3D),
            ("DirectionalLight3D", ComponentDimension::Requires3D),
            ("Rigidbody3D", ComponentDimension::Requires3D),
            ("ParticleEmitter", ComponentDimension::Requires3D),
            ("NavMeshSurface", ComponentDimension::Requires3D),
            ("AudioListener3D", ComponentDimension::Requires3D),
            // Dimension-agnostic components are `Any` and may attach to a general
            // node. Layers is a bare mask; UICanvas consumes a transform only
            // opportunistically (the spec precedent).
            ("Layers", ComponentDimension::Any),
        ];

        for (name, dimension) in expected {
            let descriptor = component(&manifest, name);
            assert_eq!(
                descriptor.dimension, *dimension,
                "builtin `{name}` should classify as {dimension:?}, got {:?}",
                descriptor.dimension
            );
        }
    }

    #[test]
    fn package_filtered_manifest_keeps_ui_general_without_dimension_rendering() {
        let packages = acacia_engine_packages::resolve_engine_packages(["acacia-ui"]).unwrap();
        let manifest = build_builtin_manifest_for_packages(&packages);

        component(&manifest, "UICanvas");
        assert!(component_opt(&manifest, "Camera2D").is_none());
        assert!(component_opt(&manifest, "Camera3D").is_none());
        assert!(component_opt(&manifest, "SpriteRenderer2D").is_none());
        assert!(component_opt(&manifest, "MeshRenderer3D").is_none());
    }

    #[test]
    fn package_filtered_manifest_separates_2d_and_3d_rendering() {
        let packages =
            acacia_engine_packages::resolve_engine_packages(["acacia-render2d", "acacia-ui"])
                .unwrap();
        let manifest = build_builtin_manifest_for_packages(&packages);

        component(&manifest, "Camera2D");
        component(&manifest, "SpriteRenderer2D");
        component(&manifest, "UICanvas");
        assert!(component_opt(&manifest, "Camera3D").is_none());
        assert!(component_opt(&manifest, "MeshRenderer3D").is_none());

        let packages =
            acacia_engine_packages::resolve_engine_packages(["acacia-render3d", "acacia-ui"])
                .unwrap();
        let manifest = build_builtin_manifest_for_packages(&packages);

        component(&manifest, "Camera3D");
        component(&manifest, "MeshRenderer3D");
        component(&manifest, "UICanvas");
        assert!(component_opt(&manifest, "Camera2D").is_none());
        assert!(component_opt(&manifest, "SpriteRenderer2D").is_none());
    }

    #[test]
    fn package_filtered_manifest_requires_explicit_terrain_package() {
        let packages =
            acacia_engine_packages::resolve_engine_packages(["acacia-render3d"]).unwrap();
        let manifest = build_builtin_manifest_for_packages(&packages);

        component(&manifest, "Camera3D");
        assert!(component_opt(&manifest, "Terrain").is_none());

        let packages = acacia_engine_packages::resolve_engine_packages(["acacia-terrain"]).unwrap();
        let manifest = build_builtin_manifest_for_packages(&packages);

        component(&manifest, "Terrain");
        component(&manifest, "Camera3D");
    }

    #[test]
    fn package_filtered_manifest_requires_explicit_cloth_package() {
        let packages =
            acacia_engine_packages::resolve_engine_packages(["acacia-render3d"]).unwrap();
        let manifest = build_builtin_manifest_for_packages(&packages);

        assert!(component_opt(&manifest, "Cloth3D").is_none());

        let packages = acacia_engine_packages::resolve_engine_packages(["acacia-cloth"]).unwrap();
        let manifest = build_builtin_manifest_for_packages(&packages);

        component(&manifest, "Cloth3D");
        component(&manifest, "MeshRenderer3D");
        component(&manifest, "Rigidbody3D");
    }

    #[test]
    fn package_filtered_manifest_separates_navigation_dimensions() {
        let packages =
            acacia_engine_packages::resolve_engine_packages(["acacia-navigation2d"]).unwrap();
        let manifest = build_builtin_manifest_for_packages(&packages);

        component(&manifest, "NavMeshAgent2D");
        assert!(component_opt(&manifest, "NavMeshAgent").is_none());

        let packages =
            acacia_engine_packages::resolve_engine_packages(["acacia-navigation3d"]).unwrap();
        let manifest = build_builtin_manifest_for_packages(&packages);

        component(&manifest, "NavMeshAgent");
        assert!(component_opt(&manifest, "NavMeshAgent2D").is_none());
    }

    #[test]
    fn suffixed_builtin_components_display_as_canonical_names() {
        let manifest = build_builtin_manifest();

        for descriptor in &manifest.components {
            if descriptor.name.ends_with("2D") || descriptor.name.ends_with("3D") {
                assert_eq!(
                    descriptor.display_name, descriptor.name,
                    "`{}` should display as its canonical suffixed component name",
                    descriptor.name
                );
            }
        }
    }

    fn component<'a>(manifest: &'a DescriptorManifest, name: &str) -> &'a ComponentDescriptor {
        manifest
            .components
            .iter()
            .find(|component| component.name == name)
            .unwrap_or_else(|| panic!("manifest missing `{name}` component"))
    }

    fn component_opt<'a>(
        manifest: &'a DescriptorManifest,
        name: &str,
    ) -> Option<&'a ComponentDescriptor> {
        manifest
            .components
            .iter()
            .find(|component| component.name == name)
    }

    fn field<'a>(component: &'a ComponentDescriptor, name: &str) -> &'a FieldDescriptor {
        component
            .fields
            .iter()
            .find(|field| field.name == name)
            .unwrap_or_else(|| panic!("`{}` missing `{name}` field", component.name))
    }

    /// Regression: native components must surface their real `Default` values in
    /// `FieldDescriptor.default_value`. Harvesting only the cloned
    /// `ComponentDescriptor` discarded the registry's `default_fn`, so bool
    /// fields seeded as `false` (a fresh MeshRenderer3D arrived with `Enabled`
    /// and `CastsShadows` unchecked). With the `default_fn` harvest in place
    /// these carry `true`.
    #[test]
    fn mesh_renderer_bool_defaults_are_true() {
        let manifest = build_builtin_manifest();
        let mesh = component(&manifest, "MeshRenderer3D");

        for field_name in ["Enabled", "CastsShadows"] {
            let value = field(mesh, field_name)
                .default_value
                .as_ref()
                .unwrap_or_else(|| panic!("MeshRenderer3D.{field_name} has no default_value"));
            assert_eq!(
                value,
                &DescriptorValue::new(true),
                "MeshRenderer3D.{field_name} default should be true"
            );
        }
    }

    /// Lights register through `register_with_default_component_descriptor`, so
    /// their `default_fn` is `toml::Value::try_from(T::default())`. The harvest
    /// must thread that through too: `DirectionalLight3D`'s `enabled` field
    /// defaults to `true`.
    #[test]
    fn directional_light_enabled_default_is_true() {
        let manifest = build_builtin_manifest();
        let light = component(&manifest, "DirectionalLight3D");
        let value = field(light, "enabled")
            .default_value
            .as_ref()
            .expect("DirectionalLight3D.enabled has no default_value");
        assert_eq!(value, &DescriptorValue::new(true));
    }

    /// The harvested defaults must round-trip back through the editor's
    /// `descriptor_value_to_toml`: floats stay floats, integers stay integers.
    /// MeshRenderer3D's `SortLayer`/`SortOrder` are integer defaults; asserting
    /// they harvest as JSON integers guards the int-vs-float conversion.
    #[test]
    fn integer_defaults_harvest_as_integers() {
        let manifest = build_builtin_manifest();
        let mesh = component(&manifest, "MeshRenderer3D");
        let value = field(mesh, "SortLayer")
            .default_value
            .as_ref()
            .expect("MeshRenderer3D.SortLayer has no default_value");
        assert_eq!(value, &DescriptorValue::new(0i64));
        assert!(
            value.0.as_i64().is_some(),
            "integer default should harvest as a JSON integer, got {:?}",
            value.0
        );
    }
}
