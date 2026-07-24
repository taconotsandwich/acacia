use super::*;

fn build_builtin_manifest() -> DescriptorManifest {
    super::build_builtin_manifest().unwrap()
}

fn build_builtin_manifest_for_packages(packages: &ResolvedEnginePackages) -> DescriptorManifest {
    super::build_builtin_manifest_for_packages(packages).unwrap()
}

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
        ("TilemapAnimator", ComponentCategory::Rendering),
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
        ("TilemapAnimator", "Clip", "TilemapAnimationClip"),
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
        ("TilemapAnimator", ComponentDimension::Requires2D),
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
        acacia_engine_packages::resolve_engine_packages(["acacia-render2d", "acacia-ui"]).unwrap();
    let manifest = build_builtin_manifest_for_packages(&packages);

    component(&manifest, "Camera2D");
    component(&manifest, "SpriteRenderer2D");
    component(&manifest, "UICanvas");
    assert!(component_opt(&manifest, "Camera3D").is_none());
    assert!(component_opt(&manifest, "MeshRenderer3D").is_none());

    let packages =
        acacia_engine_packages::resolve_engine_packages(["acacia-render3d", "acacia-ui"]).unwrap();
    let manifest = build_builtin_manifest_for_packages(&packages);

    component(&manifest, "Camera3D");
    component(&manifest, "MeshRenderer3D");
    component(&manifest, "UICanvas");
    assert!(component_opt(&manifest, "Camera2D").is_none());
    assert!(component_opt(&manifest, "SpriteRenderer2D").is_none());
}

#[test]
fn package_filtered_manifest_requires_explicit_terrain_package() {
    let packages = acacia_engine_packages::resolve_engine_packages(["acacia-render3d"]).unwrap();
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
    let packages = acacia_engine_packages::resolve_engine_packages(["acacia-render3d"]).unwrap();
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
            "ParticleEmitter2D",
            "acacia.particles2d.ParticleSystem2D",
            acacia_api_desc::ComponentDimension::Requires2D,
        ),
        (
            "DirectionalLight3D",
            "acacia.render3d.DirectionalLight3D",
            acacia_api_desc::ComponentDimension::Requires3D,
        ),
        (
            "Cloth3D",
            "acacia.cloth.Cloth3D",
            acacia_api_desc::ComponentDimension::Requires3D,
        ),
    ] {
        let descriptor = component(&manifest, name);
        assert_eq!(descriptor.key.as_str(), stable_id);
        assert_eq!(descriptor.dimension, dimension);
    }
}

/// Drift guard: walk every builtin descriptor and prove its package
/// attribution is deliberate. A component may resolve to the always-enabled
/// core package only if it is on the explicit core allowlist (`Layers` /
/// `Disabled`); anything else that lands on `component_package_id`'s silent
/// `_ => REQUIRED_ENGINE_PACKAGE` fallback turns this red. That keeps the
/// editor's Add Component package filter aligned with the build-side authoring
/// provenance instead of silently attributing new components to core (which
/// would offer them in every project regardless of composition).
#[test]
fn every_builtin_component_has_a_deliberate_package_attribution() {
    // The authoring components genuinely owned by the always-enabled core
    // package: `Layers` (`acacia.core.Layers`) and `Disabled`
    // (`acacia.core.Disabled`), both registered by `NodePlugin`. Any other name
    // resolving to core means a component was misattributed to the fallback.
    const CORE_ALLOWLIST: &[&str] = &["Layers", "Disabled"];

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
/// the harvested attributions plus the arms the headless harvest does not
/// exercise (`GraphView`), so a typo or a stale package id fails loudly rather
/// than filtering that component out of every project.
#[test]
fn every_resolvable_package_id_is_a_catalog_engine_package() {
    let catalog = acacia_engine_packages::catalog();
    let is_engine_package =
        |id: &str| id == REQUIRED_ENGINE_PACKAGE || catalog.iter().any(|spec| spec.id == id);

    let manifest = build_builtin_manifest();
    let mut ids: Vec<&str> = manifest
        .components
        .iter()
        .map(|component| component_package_id(&component.name))
        .collect();
    // `GraphView` maps to `acacia-graph` but is not harvested by the headless
    // manifest build (no graph plugin is added), so validate its arm directly.
    ids.push(component_package_id("GraphView"));

    for id in ids {
        assert!(
            is_engine_package(id),
            "component_package_id returned `{id}`, which is not an engine catalog package"
        );
    }
}

/// Spot-check the corrected attributions against the build-side authoring
/// provenance: the 2D lights belong to `acacia-light2d` (not `acacia-render2d`),
/// `GraphView` to `acacia-graph`, and `Layers` to the core package.
#[test]
fn spot_check_component_package_attributions() {
    for light in [
        "PointLight2D",
        "DirectionalLight2D",
        "AmbientLight2D",
        "ShadowCaster2D",
    ] {
        assert_eq!(
            component_package_id(light),
            "acacia-light2d",
            "{light} belongs to acacia-light2d"
        );
    }
    assert_eq!(component_package_id("GraphView"), "acacia-graph");
    assert_eq!(component_package_id("Layers"), REQUIRED_ENGINE_PACKAGE);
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
