use super::*;

mod component_defaults;
#[cfg(all(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-rendering3d",
    feature = "editor-package-acacia-lighting2d",
    feature = "editor-package-acacia-animation2d",
    feature = "editor-package-acacia-animation3d",
    feature = "editor-package-acacia-physics2d",
    feature = "editor-package-acacia-physics3d",
    feature = "editor-package-acacia-particles2d",
    feature = "editor-package-acacia-particles3d",
    feature = "editor-package-acacia-terrain2d",
    feature = "editor-package-acacia-terrain3d",
    feature = "editor-package-acacia-tilemap",
    feature = "editor-package-acacia-tilemap3d",
    feature = "editor-package-acacia-navigation2d",
    feature = "editor-package-acacia-navigation3d"
))]
mod dimension_marker_contract;
#[cfg(feature = "editor-package-acacia-rendering3d")]
mod enablement;
mod package_filter;

fn build_builtin_manifest() -> DescriptorManifest {
    super::build_builtin_manifest().unwrap()
}

#[cfg(any(
    feature = "editor-package-acacia-ui",
    feature = "editor-package-acacia-terrain3d",
    feature = "editor-package-acacia-tilemap3d",
    feature = "editor-package-acacia-cloth",
    feature = "editor-package-acacia-environment3d",
    all(
        feature = "editor-package-acacia-navigation2d",
        feature = "editor-package-acacia-navigation3d"
    )
))]
fn build_builtin_manifest_for_packages(packages: &ResolvedEnginePackages) -> DescriptorManifest {
    super::build_builtin_manifest_for_packages(packages).unwrap()
}

/// The manifest must carry every core authoring component the inspector is
/// expected to render typed. This guards both the plugin set and their build
/// ordering: drop a plugin and one of these names disappears.
#[cfg(all(
    feature = "editor-package-acacia-rendering3d",
    feature = "editor-package-acacia-physics3d",
    feature = "editor-package-acacia-audio",
    feature = "editor-package-acacia-ui"
))]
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
        "MeshRenderer",
        "LineRenderer",
        "TrailRenderer",
        "DirectionalLight3D",
        "PointLight3D",
        "SpotLight3D",
        "Collider3D",
        "Rigidbody3D",
        "Joint3D",
        "AudioListener3D",
        "RenderLayers",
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
/// the `VfxPlugin` / `TerrainPlugin3D` / `ClothPlugin` / dimension navigation plugin additions
/// to the harvest: drop one and its components disappear from the inspector.
#[cfg(all(
    feature = "editor-package-acacia-particles3d",
    feature = "editor-package-acacia-particles2d",
    feature = "editor-package-acacia-terrain3d",
    feature = "editor-package-acacia-cloth",
    feature = "editor-package-acacia-environment3d",
    feature = "editor-package-acacia-navigation3d",
    feature = "editor-package-acacia-water"
))]
#[test]
fn builtin_manifest_contains_new_subsystem_components() {
    let manifest = build_builtin_manifest();
    let names: Vec<&str> = manifest
        .components
        .iter()
        .map(|component| component.name.as_str())
        .collect();

    for expected in [
        "CpuParticleSystem3D",
        "GpuParticleSystem3D",
        "CpuParticleSystem2D",
        "GpuParticleSystem2D",
        "Terrain3D",
        "Cloth",
        "Atmosphere",
        "SkyCubemap",
        "NavMeshSurface3D",
        "NavMeshAgent3D",
        "NavMeshObstacle3D",
        "NavMeshAreaModifier",
        "OffMeshLink",
        "WaterSurface",
        "Buoyancy",
        "GizmoRenderer2D",
        "GizmoRenderer3D",
    ] {
        assert!(
            names.contains(&expected),
            "built-in manifest is missing the `{expected}` authoring component; got {names:?}"
        );
    }
}

/// The 2D family (`SpritePlugin` / `PhysicsPlugin2D` / `TilemapPlugin2D` /
/// `LightPlugin2D`) must surface in the manifest with the right categories.
/// Before these plugins were harvested the editor's Add Component picker and
/// node presets could attach ZERO 2D components. Drop a plugin here and the
/// whole sub-family vanishes from the inspector.
#[cfg(all(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-animation2d",
    feature = "editor-package-acacia-tilemap",
    feature = "editor-package-acacia-physics2d",
    feature = "editor-package-acacia-lighting2d"
))]
#[test]
fn builtin_manifest_contains_2d_components() {
    use acacia_api_desc::ComponentCategory;

    let manifest = build_builtin_manifest();

    // (name, expected category) for each newly-harvested 2D authoring
    // component. The category drives the Add Component picker grouping.
    let expected: &[(&str, ComponentCategory)] = &[
        // Sprite (rendering).
        ("SpriteRenderer", ComponentCategory::Rendering),
        ("Camera2D", ComponentCategory::Rendering),
        ("SpriteAnimator", ComponentCategory::Rendering),
        ("Animator2D", ComponentCategory::Animation),
        ("SkeletonRenderer", ComponentCategory::Rendering),
        ("SkeletonShadowCaster", ComponentCategory::Rendering),
        ("YSort", ComponentCategory::Rendering),
        ("IsometricSort", ComponentCategory::Rendering),
        ("ParallaxLayer", ComponentCategory::Rendering),
        ("SortingGroup", ComponentCategory::Rendering),
        ("SpriteMask", ComponentCategory::Rendering),
        // Tilemap (rendering).
        ("Tilemap2D", ComponentCategory::Rendering),
        ("TilemapAnimator", ComponentCategory::Rendering),
        // 2D physics.
        ("Rigidbody2D", ComponentCategory::Physics),
        ("Collider2D", ComponentCategory::Physics),
        ("CharacterController2D", ComponentCategory::Physics),
        ("Joint2D", ComponentCategory::Physics),
        // 2D lighting (rendering).
        ("PointLight2D", ComponentCategory::Rendering),
        ("SpotLight2D", ComponentCategory::Rendering),
        ("DirectionalLight2D", ComponentCategory::Rendering),
        ("AmbientLight", ComponentCategory::Rendering),
        ("ShadowCaster", ComponentCategory::Rendering),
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

    let spot = component(&manifest, "SpotLight2D");
    for field_name in ["InnerAngle", "OuterAngle"] {
        let field = spot
            .fields
            .iter()
            .find(|field| field.name == field_name)
            .unwrap_or_else(|| panic!("SpotLight2D missing `{field_name}`"));
        let tooltip = field
            .attributes
            .iter()
            .find(|attr| attr.name == "Tooltip")
            .and_then(|attr| attr.arguments.get("text"))
            .and_then(|value| value.as_str())
            .unwrap_or_else(|| panic!("SpotLight2D.{field_name} missing Tooltip attribute"));
        assert!(
            tooltip.contains("facing axis") && tooltip.contains("PI/6") && tooltip.contains("60"),
            "SpotLight2D.{field_name} tooltip must explain half-angle from facing axis: {tooltip}"
        );
    }
}

#[cfg(feature = "editor-package-acacia-ui")]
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
            FieldType::Enum { variants, .. } => variants.iter().map(String::as_str).collect(),
            ty => panic!("UICanvas `{field_name}` should be enum, got {ty:?}"),
        }
    };

    assert_eq!(
        enum_variants("RenderMode"),
        vec!["ScreenSpaceOverlay", "ScreenSpaceCamera", "WorldSpace"]
    );
    assert_eq!(enum_variants("FrameMode"), vec!["Window", "CameraFrame"]);
    assert_eq!(
        enum_variants("ScaleMode"),
        vec!["ConstantPixelSize", "ScaleWithScreenSize", "ConstantPhysicalSize"]
    );
    assert_eq!(
        enum_variants("ScreenMatchMode"),
        vec!["MatchWidthOrHeight", "Expand", "Shrink"]
    );
}

/// The 2D-family `AssetRef` fields the engine plugins register as a bare
/// `AssetRef { asset_type: None }` must be re-typed with the asset
/// registry's `type_name` so the reference picker filters to the right
/// asset kind (e.g. `SpriteAnimator.Clip` lists only sprite animation clip assets,
/// not audio). Without `type_2d_asset_ref_fields` the picker fell back to
/// listing EVERY asset for these fields.
#[cfg(all(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-animation2d",
    feature = "editor-package-acacia-tilemap"
))]
#[test]
fn manifest_types_2d_asset_ref_fields() {
    use acacia_api_desc::FieldType;

    let manifest = build_builtin_manifest();

    let expected: &[(&str, &str, &str)] = &[
        ("Animator2D", "Clip", "acacia.animation2d.animationclip2d"),
        ("Animator2D", "Skeleton", "acacia.animation2d.skeleton2d"),
        ("Animator2D", "Skin", "acacia.animation2d.skin2d"),
        ("SpriteAnimator", "Clip", "acacia.animation2d.spriteanimationclip"),
        ("SpriteRenderer", "Material", "acacia.material.materialinstance"),
        ("SpriteRenderer", "Sprite", "acacia.render2d.sprite"),
        ("SpriteMask", "Sprite", "acacia.render2d.sprite"),
        ("Tilemap2D", "Tileset", "acacia.tilemap.tileset"),
        ("Tilemap2D", "TileData", "acacia.tilemap.tiledata"),
        ("TilemapAnimator", "Clip", "acacia.tilemap.animationclip"),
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
            other => {
                panic!("{component_name}.{field_name} should be a typed AssetRef, got {other:?}")
            }
        }
    }
}

/// A camera's renderer reference is typed by the camera's family, so the
/// reference picker lists only the renderer assets that camera can draw with.
#[cfg(all(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-rendering3d"
))]
#[test]
fn manifest_types_camera_renderer_fields() {
    use acacia_api_desc::FieldType;

    let manifest = build_builtin_manifest();
    for (camera, asset_type) in [
        ("Camera2D", "acacia.render.renderer2d"),
        ("Camera3D", "acacia.render.renderer3d"),
    ] {
        match &field(component(&manifest, camera), "Renderer").ty {
            FieldType::AssetRef {
                asset_type: Some(reference),
            } => assert_eq!(reference.key.as_str(), asset_type, "{camera}.Renderer"),
            other => panic!("{camera}.Renderer should be a typed AssetRef, got {other:?}"),
        }
    }
}

/// Sanity-check the harvested defaults for the two preset-backing 2D
/// components. A fresh `SpriteRenderer` must arrive visible with a unit
/// tint and a centered pivot (not all-zero / invisible), and a fresh
/// `Camera2D` must arrive enabled at unit zoom. This guards that the
/// `default_fn` harvest threads real defaults through for the 2D family the
/// same way it does for `MeshRenderer`.
#[cfg(feature = "editor-package-acacia-rendering2d")]
#[test]
fn sprite_and_camera_2d_defaults_are_sane() {
    let manifest = build_builtin_manifest();

    let sprite = component(&manifest, "SpriteRenderer");
    assert_eq!(
        field(sprite, "Visible").default_value,
        Some(DescriptorValue::new(true)),
        "a fresh SpriteRenderer must be Visible"
    );
    assert_eq!(
        field(sprite, "UseAssetPivot").default_value,
        Some(DescriptorValue::new(true))
    );
    for channel in ["ColorR", "ColorG", "ColorB", "ColorA"] {
        assert_eq!(
            field(sprite, channel).default_value,
            Some(DescriptorValue::new(1.0_f64)),
            "SpriteRenderer.{channel} should default to a unit (white, opaque) tint"
        );
    }
    for axis in ["PivotX", "PivotY"] {
        assert_eq!(
            field(sprite, axis).default_value,
            Some(DescriptorValue::new(0.5_f64)),
            "SpriteRenderer.{axis} should default to a centered pivot"
        );
    }

    let camera = component(&manifest, "Camera2D");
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
#[cfg(all(
    feature = "editor-package-acacia-tilemap",
    feature = "editor-package-acacia-physics2d",
    feature = "editor-package-acacia-lighting2d",
    feature = "editor-package-acacia-particles2d",
    feature = "editor-package-acacia-rendering3d",
    feature = "editor-package-acacia-physics3d",
    feature = "editor-package-acacia-particles3d",
    feature = "editor-package-acacia-navigation3d",
    feature = "editor-package-acacia-audio"
))]
#[test]
fn builtin_manifest_carries_component_dimensions() {
    use acacia_api_desc::ComponentDimension;

    let manifest = build_builtin_manifest();

    let expected: &[(&str, ComponentDimension)] = &[
        // 2D renderers / physics / lights require a 2D node.
        ("SpriteRenderer", ComponentDimension::Requires2D),
        ("SortingGroup", ComponentDimension::Requires2D),
        ("SpriteMask", ComponentDimension::Requires2D),
        ("Tilemap2D", ComponentDimension::Requires2D),
        ("TilemapAnimator", ComponentDimension::Requires2D),
        ("Camera2D", ComponentDimension::Requires2D),
        ("Rigidbody2D", ComponentDimension::Requires2D),
        ("PointLight2D", ComponentDimension::Requires2D),
        ("CpuParticleSystem2D", ComponentDimension::Requires2D),
        ("GpuParticleSystem2D", ComponentDimension::Requires2D),
        // 3D renderers / physics / lights require a 3D node.
        ("MeshRenderer", ComponentDimension::Requires3D),
        ("Camera3D", ComponentDimension::Requires3D),
        ("DirectionalLight3D", ComponentDimension::Requires3D),
        ("Rigidbody3D", ComponentDimension::Requires3D),
        ("CpuParticleSystem3D", ComponentDimension::Requires3D),
        ("GpuParticleSystem3D", ComponentDimension::Requires3D),
        ("NavMeshSurface3D", ComponentDimension::Requires3D),
        ("AudioListener3D", ComponentDimension::Requires3D),
        // Dimension-agnostic components are `Any` and may attach to a general
        // node. RenderLayers is a bare mask; UICanvas consumes a transform only
        // opportunistically.
        ("RenderLayers", ComponentDimension::Any),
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

#[cfg(all(
    feature = "editor-package-acacia-physics2d",
    feature = "editor-package-acacia-particles2d",
    feature = "editor-package-acacia-water",
    feature = "editor-package-acacia-cloth",
    feature = "editor-package-acacia-environment3d"
))]
#[test]
fn suffixed_builtin_components_keep_canonical_dimensions_and_ids() {
    let manifest = build_builtin_manifest();

    for (name, stable_id, dimension) in [
        (
            "Camera2D",
            "acacia.render2d.Camera2D",
            acacia_api_desc::ComponentDimension::Requires2D,
        ),
        (
            "Rigidbody2D",
            "acacia.physics2d.Rigidbody2D",
            acacia_api_desc::ComponentDimension::Requires2D,
        ),
        (
            "GpuParticleSystem2D",
            "acacia.particles2d.GpuParticleSystem2D",
            acacia_api_desc::ComponentDimension::Requires2D,
        ),
        (
            "DirectionalLight3D",
            "acacia.render3d.DirectionalLight3D",
            acacia_api_desc::ComponentDimension::Requires3D,
        ),
        (
            "WaterSurface",
            "acacia.water.WaterSurface",
            acacia_api_desc::ComponentDimension::Requires3D,
        ),
        (
            "Buoyancy",
            "acacia.water.Buoyancy",
            acacia_api_desc::ComponentDimension::Requires3D,
        ),
        (
            "Cloth",
            "acacia.cloth.Cloth",
            acacia_api_desc::ComponentDimension::Requires3D,
        ),
        (
            "Atmosphere",
            "acacia.environment.Atmosphere",
            acacia_api_desc::ComponentDimension::Requires3D,
        ),
        (
            "SkyCubemap",
            "acacia.environment.SkyCubemap",
            acacia_api_desc::ComponentDimension::Requires3D,
        ),
    ] {
        let descriptor = component(&manifest, name);
        assert_eq!(descriptor.key.as_str(), stable_id);
        assert_eq!(descriptor.dimension, dimension);
    }
}

#[cfg(all(
    feature = "editor-package-acacia-particles2d",
    feature = "editor-package-acacia-particles3d"
))]
#[test]
fn particle_systems_carry_their_parent_group_into_the_manifest() {
    let manifest = build_builtin_manifest();

    for (name, group) in [
        ("CpuParticleSystem3D", "acacia.particles3d.ParticleSystem3D"),
        ("GpuParticleSystem3D", "acacia.particles3d.ParticleSystem3D"),
        ("CpuParticleSystem2D", "acacia.particles2d.ParticleSystem2D"),
        ("GpuParticleSystem2D", "acacia.particles2d.ParticleSystem2D"),
    ] {
        let groups: Vec<&str> = component(&manifest, name)
            .groups
            .iter()
            .map(|group| group.key.as_str())
            .collect();
        assert_eq!(groups, [group], "{name}");
    }
    // A group is not a component of its own.
    assert!(
        !manifest
            .components
            .iter()
            .any(|descriptor| descriptor.key.as_str() == "acacia.particles3d.ParticleSystem3D")
    );
}

/// Drift guard: walk every builtin descriptor and prove its package
/// attribution is deliberate. A component may resolve to the always-enabled
/// core package only if it is on the explicit core allowlist (`RenderLayers` /
/// `Disabled`); anything else that lands on `component_package_id`'s silent
/// `_ => REQUIRED_ENGINE_PACKAGE` fallback turns this red. That keeps the
/// editor's Add Component package filter aligned with the build-side authoring
/// provenance instead of silently attributing new components to core (which
/// would offer them in every project regardless of composition).
#[test]
fn every_builtin_component_has_a_deliberate_package_attribution() {
    // The authoring components genuinely owned by the always-enabled core
    // package: `RenderLayers`, `Tags`, `Disabled`, `NodeRole`, the splines
    // `Spline2D` / `Spline3D`, and core zone volumes `Zone2D` / `Zone3D`
    // (`acacia-zone`). Any other name resolving to core means a component was
    // misattributed to the fallback.
    const CORE_ALLOWLIST: &[&str] = &[
        "RenderLayers",
        "Tags",
        "Disabled",
        "NodeRole",
        "Spline2D",
        "Spline3D",
        "Zone2D",
        "Zone3D",
    ];

    let manifest = build_builtin_manifest();
    let drifted: Vec<&str> = manifest
        .components
        .iter()
        .filter(|component| component_package_id(&component.name) == REQUIRED_ENGINE_PACKAGE)
        .map(|component| component.name.as_str())
        .filter(|name| !CORE_ALLOWLIST.contains(name))
        .collect();
    assert!(
        drifted.is_empty(),
        "these components fall through to the silent core-package fallback: {drifted:?}; \
         add an explicit `component_package_id` arm for each one's owning engine package \
         (or, if genuinely core-owned, to CORE_ALLOWLIST)"
    );
}

/// Every package id `component_package_id` can return must name a real engine
/// package (the always-enabled core package, or a catalog spec). This walks
/// the harvested attributions so a typo or a stale package id fails loudly
/// rather than filtering that component out of every project.
#[test]
fn every_resolvable_package_id_is_a_catalog_engine_package() {
    let catalog = acacia_engine_packages::catalog();
    let is_engine_package = |id: &str| id == REQUIRED_ENGINE_PACKAGE || catalog.iter().any(|spec| spec.id == id);

    let manifest = build_builtin_manifest();
    let ids: Vec<&str> = manifest
        .components
        .iter()
        .map(|component| component_package_id(&component.name))
        .collect();

    for id in ids {
        assert!(
            is_engine_package(id),
            "component_package_id returned `{id}`, which is not an engine catalog package"
        );
    }
}

/// Spot-check the corrected attributions against the build-side authoring
/// provenance: the 2D lights belong to `acacia-lighting2d` (not `acacia-rendering2d`)
/// and `RenderLayers` to the core package.
#[test]
fn spot_check_component_package_attributions() {
    for light in ["PointLight2D", "DirectionalLight2D", "AmbientLight", "ShadowCaster"] {
        assert_eq!(
            component_package_id(light),
            "acacia-lighting2d",
            "{light} belongs to acacia-lighting2d"
        );
    }
    assert_eq!(component_package_id("RenderLayers"), REQUIRED_ENGINE_PACKAGE);
}

#[cfg(any(
    feature = "editor-package-acacia-ui",
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-rendering3d",
    all(
        feature = "editor-package-acacia-navigation2d",
        feature = "editor-package-acacia-navigation3d"
    )
))]
fn component<'a>(manifest: &'a DescriptorManifest, name: &str) -> &'a ComponentDescriptor {
    manifest
        .components
        .iter()
        .find(|component| component.name == name)
        .unwrap_or_else(|| panic!("manifest missing `{name}` component"))
}

#[cfg(any(
    feature = "editor-package-acacia-ui",
    feature = "editor-package-acacia-terrain3d",
    feature = "editor-package-acacia-tilemap3d",
    feature = "editor-package-acacia-cloth",
    feature = "editor-package-acacia-environment3d",
    all(
        feature = "editor-package-acacia-navigation2d",
        feature = "editor-package-acacia-navigation3d"
    )
))]
fn component_opt<'a>(manifest: &'a DescriptorManifest, name: &str) -> Option<&'a ComponentDescriptor> {
    manifest.components.iter().find(|component| component.name == name)
}

#[cfg(any(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-rendering3d"
))]
fn field<'a>(component: &'a ComponentDescriptor, name: &str) -> &'a FieldDescriptor {
    component
        .fields
        .iter()
        .find(|field| field.name == name)
        .unwrap_or_else(|| panic!("`{}` missing `{name}` field", component.name))
}

#[cfg(feature = "editor-package-acacia-rendering3d")]
#[test]
fn mesh_renderer_shadow_defaults_are_harvested() {
    let manifest = build_builtin_manifest();
    let mesh = component(&manifest, "MeshRenderer");
    assert_eq!(
        field(mesh, "ShadowCastingMode").default_value,
        Some(DescriptorValue::new("On"))
    );
    assert_eq!(
        field(mesh, "ReceiveShadows").default_value,
        Some(DescriptorValue::new(true))
    );
}

#[cfg(feature = "editor-package-acacia-rendering3d")]
#[test]
fn directional_light_intensity_default_is_harvested() {
    let manifest = build_builtin_manifest();
    let light = component(&manifest, "DirectionalLight3D");
    assert_eq!(
        field(light, "intensity").default_value,
        Some(DescriptorValue::new(100_000.0_f64))
    );
    assert_eq!(
        field(light, "angular_diameter")
            .default_value
            .as_ref()
            .and_then(|value| value.0.as_f64())
            .map(|value| value as f32),
        Some(0.00925)
    );
    let shadow_bias = field(light, "shadow_bias");
    assert_eq!(
        shadow_bias.default_value, None,
        "optional shadow_bias must harvest unset (None)"
    );
    match &shadow_bias.ty {
        FieldType::Table { fields } => {
            let defaults: Vec<(&str, Option<f64>)> = fields
                .iter()
                .map(|sub| (sub.name.as_str(), sub.default_value.as_ref().and_then(|v| v.0.as_f64())))
                .collect();
            assert_eq!(
                defaults,
                vec![("depth", Some(0.005)), ("slope", Some(1.5)), ("normal", Some(0.02))]
            );
        }
        other => panic!("DirectionalLight3D.shadow_bias should be Table, got {other:?}"),
    }
}

/// The harvested defaults must round-trip back through the editor's
/// `descriptor_value_to_toml`: floats stay floats, integers stay integers.
/// MeshRenderer's `SortLayer`/`SortOrder` are integer defaults; asserting
/// they harvest as JSON integers guards the int-vs-float conversion.
#[cfg(feature = "editor-package-acacia-rendering3d")]
#[test]
fn integer_defaults_harvest_as_integers() {
    let manifest = build_builtin_manifest();
    let mesh = component(&manifest, "MeshRenderer");
    let value = field(mesh, "SortLayer")
        .default_value
        .as_ref()
        .expect("MeshRenderer.SortLayer has no default_value");
    assert_eq!(value, &DescriptorValue::new(0i64));
    assert!(
        value.0.as_i64().is_some(),
        "integer default should harvest as a JSON integer, got {:?}",
        value.0
    );
}
