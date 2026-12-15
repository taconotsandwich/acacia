use super::*;

#[test]
fn every_registered_authoring_component_declares_an_editor_icon() {
    let authoring = authoring_components();
    let mut missing = Vec::new();
    for registration in authoring.registry.descriptors() {
        let descriptor = &registration.component_descriptor;
        if descriptor.classification.authoring {
            if !descriptor
                .icon
                .as_deref()
                .is_some_and(|icon| acacia_api_desc::EditorIcons::name(icon).is_some())
            {
                missing.push(descriptor.name.clone());
            }
            descriptor.validate().unwrap();
        }
    }
    missing.sort();
    assert!(missing.is_empty(), "components without editor icons: {missing:?}");
}

/// Guards the assembly against silent re-export or feature-gate drift:
/// every hand-authorable component name a 2D or 3D world can use must
/// resolve to a descriptor with a stable id.
#[test]
fn authoring_registry_resolves_authorable_component_names() {
    let registry = authoring_components().registry;
    for name in [
        "RenderLayers",
        "Tags",
        #[cfg(feature = "acacia-rendering3d")]
        "Camera3D",
        #[cfg(feature = "acacia-rendering3d")]
        "MeshRenderer3D",
        #[cfg(feature = "acacia-rendering3d")]
        "RectLight",
        #[cfg(feature = "acacia-rendering3d")]
        "DiscLight",
        #[cfg(feature = "acacia-rendering3d")]
        "ReflectionProbe",
        #[cfg(feature = "acacia-rendering3d")]
        "ProbeVolume",
        #[cfg(feature = "acacia-rendering2d")]
        "Camera2D",
        #[cfg(feature = "acacia-rendering2d")]
        "SpriteRenderer",
        #[cfg(feature = "acacia-animation2d")]
        "Animator2D",
        #[cfg(feature = "acacia-tilemap")]
        "Tilemap2D",
        #[cfg(feature = "acacia-tilemap")]
        "TilemapAnimator",
        #[cfg(feature = "acacia-tilemap3d")]
        "Tilemap3D",
        #[cfg(feature = "acacia-ui")]
        "UICanvas",
        #[cfg(feature = "acacia-ui")]
        "TextRenderer",
        #[cfg(feature = "acacia-audio")]
        "AudioSource2D",
        #[cfg(feature = "acacia-audio")]
        "AudioSource3D",
        #[cfg(feature = "acacia-navigation3d")]
        "NavMeshAgent3D",
        #[cfg(feature = "acacia-terrain2d")]
        "Terrain2D",
        #[cfg(feature = "acacia-terrain3d")]
        "Terrain3D",
        #[cfg(feature = "acacia-physics3d")]
        "Rigidbody3D",
        #[cfg(feature = "acacia-physics2d")]
        "Rigidbody2D",
        #[cfg(feature = "acacia-cloth")]
        "Cloth",
        #[cfg(feature = "acacia-environment3d")]
        "Atmosphere",
        #[cfg(feature = "acacia-environment3d")]
        "SkyCubemap",
        #[cfg(feature = "acacia-environment3d")]
        "VolumetricClouds",
        #[cfg(feature = "acacia-environment3d")]
        "VolumetricFog",
        #[cfg(feature = "acacia-lighting2d")]
        "PointLight2D",
        #[cfg(feature = "acacia-particles3d")]
        "CpuParticleSystem3D",
        #[cfg(feature = "acacia-particles3d")]
        "GpuParticleSystem3D",
        #[cfg(feature = "acacia-particles2d")]
        "CpuParticleSystem2D",
        #[cfg(feature = "acacia-particles2d")]
        "GpuParticleSystem2D",
        #[cfg(feature = "acacia-water")]
        "WaterSurface",
        #[cfg(feature = "acacia-water")]
        "Buoyancy",
        "Zone2D",
        "Zone3D",
    ] {
        let descriptor = registry
            .get_by_name(name)
            .unwrap_or_else(|| panic!("'{name}' must be registered for authoring"));
        assert_eq!(
            descriptor.descriptor.id,
            descriptor.component_descriptor.key.descriptor_id(),
            "'{name}' descriptor id must derive from its key"
        );
    }
}

#[test]
fn every_descriptor_has_an_owning_package() {
    let authoring = authoring_components();
    for descriptor in authoring.registry.descriptors() {
        assert!(
            authoring.owners.contains_key(&descriptor.descriptor.id),
            "descriptor '{}' has no owning engine package",
            descriptor.name
        );
    }
}

#[test]
fn default_authored_tables_only_use_declared_fields() {
    let registry = authoring_components().registry;
    let mut checked = Vec::new();
    let mut failures = Vec::new();
    for descriptor in registry.descriptors() {
        let Some(default_fn) = descriptor.default_fn.as_ref() else {
            continue;
        };
        let authored = match default_fn() {
            Ok(authored) => authored,
            Err(error) => {
                failures.push(format!("'{}' default failed: {error}", descriptor.name));
                continue;
            }
        };
        checked.push(descriptor.name);
        if let Err(error) = acacia_node::file::encode_component_payload(&descriptor.component_descriptor, authored) {
            failures.push(format!(
                "'{}' default violates its descriptor: {error}",
                descriptor.name
            ));
        }
    }

    #[cfg(feature = "acacia-animation3d")]
    assert!(
        checked.contains(&"MorphWeights"),
        "the registry guard must cover MorphWeights"
    );
    failures.sort();
    assert!(
        failures.is_empty(),
        "default authored tables violated their descriptors:\n{}",
        failures.join("\n")
    );
}

#[test]
fn every_owner_is_a_catalog_engine_package() {
    let authoring = authoring_components();
    let catalog = acacia_engine_packages::catalog();
    for packages in authoring.owners.values() {
        for package in *packages {
            assert!(
                *package == "acacia-core" || catalog.iter().any(|spec| spec.id == *package),
                "owner '{package}' is not a catalog engine package"
            );
        }
    }
}

#[test]
fn spot_check_descriptor_attributions() {
    let authoring = authoring_components();
    let owner_of = |name: &str| -> &[&str] {
        let id = authoring
            .registry
            .get_by_name(name)
            .unwrap_or_else(|| panic!("'{name}' must be registered"))
            .descriptor
            .id;
        authoring
            .owners
            .get(&id)
            .copied()
            .unwrap_or_else(|| panic!("'{name}' must be attributed to a package"))
    };
    // 2D lights are their own package, not render2d.
    #[cfg(feature = "acacia-lighting2d")]
    assert_eq!(owner_of("PointLight2D"), &["acacia-lighting2d"][..]);
    #[cfg(feature = "acacia-rendering3d")]
    assert_eq!(owner_of("Camera3D"), &["acacia-rendering3d"][..]);
    // The 3D particle systems are particles3d only.
    #[cfg(feature = "acacia-particles3d")]
    assert_eq!(owner_of("CpuParticleSystem3D"), &["acacia-particles3d"][..]);
    #[cfg(feature = "acacia-particles3d")]
    assert_eq!(owner_of("GpuParticleSystem3D"), &["acacia-particles3d"][..]);
    #[cfg(feature = "acacia-particles2d")]
    assert_eq!(owner_of("GpuParticleSystem2D"), &["acacia-particles2d"][..]);
    #[cfg(feature = "acacia-water")]
    assert_eq!(owner_of("WaterSurface"), &["acacia-water"][..]);
    #[cfg(feature = "acacia-water")]
    assert_eq!(owner_of("Buoyancy"), &["acacia-water"][..]);
    #[cfg(feature = "acacia-navigation2d")]
    assert_eq!(owner_of("NavMeshAgent2D"), &["acacia-navigation2d"][..]);
    #[cfg(feature = "acacia-navigation3d")]
    assert_eq!(owner_of("NavMeshAgent3D"), &["acacia-navigation3d"][..]);
    #[cfg(feature = "acacia-terrain2d")]
    assert_eq!(owner_of("Terrain2D"), &["acacia-terrain2d"][..]);
    #[cfg(feature = "acacia-terrain3d")]
    assert_eq!(owner_of("Terrain3D"), &["acacia-terrain3d"][..]);
    #[cfg(feature = "acacia-environment3d")]
    assert_eq!(owner_of("Atmosphere"), &["acacia-environment3d"][..]);
    #[cfg(feature = "acacia-environment3d")]
    assert_eq!(owner_of("SkyCubemap"), &["acacia-environment3d"][..]);
    #[cfg(feature = "acacia-environment3d")]
    assert_eq!(owner_of("VolumetricClouds"), &["acacia-environment3d"][..]);
    #[cfg(feature = "acacia-environment3d")]
    assert_eq!(owner_of("VolumetricFog"), &["acacia-environment3d"][..]);
    assert_eq!(owner_of("RenderLayers"), &["acacia-core"][..]);
}

/// Zone2D ships in every game whose runtime has 2D and Zone3D in every game
/// whose runtime has 3D, so each is owned by exactly the packages that turn
/// that dimension of the runtime on.
#[test]
fn zones_are_owned_by_the_packages_that_enable_their_dimension() {
    let authoring = authoring_components();
    for (zone, dimension) in [("Zone2D", "dimension-2d"), ("Zone3D", "dimension-3d")] {
        let id = authoring
            .registry
            .get_by_name(zone)
            .unwrap_or_else(|| panic!("'{zone}' must be registered"))
            .descriptor
            .id;
        let mut owners = authoring
            .owners
            .get(&id)
            .unwrap_or_else(|| panic!("'{zone}' must be attributed to a package"))
            .to_vec();
        owners.sort_unstable();
        let mut enabling: Vec<&str> = acacia_engine_packages::catalog()
            .iter()
            .map(|spec| spec.id)
            .filter(|package| {
                acacia_engine_packages::cargo_feature_entries_for_package(
                    acacia_engine_packages::CargoFeatureContext::Runtime,
                    package,
                )
                .contains(&dimension)
            })
            .collect();
        enabling.sort_unstable();
        assert_eq!(owners, enabling, "{zone}");
    }
}

#[cfg(feature = "acacia-rendering2d")]
#[test]
fn validate_enabled_packages_gates_on_owner_availability() {
    use acacia_node::NODE_FILE_FORMAT as NODE_FORMAT;

    let authoring = authoring_components();
    let authored = &*format!(
        r#"[node_file]
id = "f3a214e9-4c28-4e6a-a264-2e65efaaf920"
name = "main"
format_version = {NODE_FORMAT}

[[node]]
id = "b2f0380c-e332-437f-b66c-6d9a77e050a3"
name = "MainCamera"
order = 0
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]

[node.components.Camera2D]
Zoom = 1.0
BackgroundR = 0.08
BackgroundG = 0.10
BackgroundB = 0.14
BackgroundA = 1.0
Priority = 0
"#
    );
    let node_file = acacia_node::parse_node_file(authored).unwrap();
    let (canonical, issues) = acacia_node::canonicalize_node_components(&node_file, &authoring.registry);
    assert!(issues.is_empty(), "unexpected canonicalize issues: {issues:?}");

    let enabled = authoring.validate_enabled_packages(&canonical, |package| package == "acacia-rendering2d");
    assert!(enabled.is_empty(), "an enabled owner must pass: {enabled:?}");

    let disabled = authoring.validate_enabled_packages(&canonical, |_| false);
    assert_eq!(disabled.len(), 1, "{disabled:?}");
    let message = &disabled[0];
    assert!(message.contains("Camera2D"), "names the component: {message}");
    assert!(message.contains("MainCamera"), "names the node: {message}");
    assert!(message.contains("acacia-rendering2d"), "names the package: {message}");
    assert!(
        message.contains("[engine.packages]"),
        "hints at the acacia.toml fix: {message}"
    );
}

/// Guards `register_authoring_ecs_components` against drift: every descriptor
/// in `authoring_components()` must have its ECS component registered on the
/// validation world and decode its own default table without errors.
#[test]
fn every_authoring_descriptor_registers_its_ecs_component_and_decodes_its_default() {
    let authoring = authoring_components();
    let mut app = acacia_app::App::new();
    register_authoring_ecs_components(&mut app);

    let mut unregistered = Vec::new();
    let mut decode_failures = Vec::new();
    for descriptor in authoring.registry.descriptors() {
        if app.world.component_registry().get(descriptor.type_id).is_none() {
            unregistered.push(descriptor.name);
            continue;
        }
        let Some(default_fn) = descriptor.default_fn.as_ref() else {
            continue;
        };
        let default_value = match default_fn() {
            Ok(value) => value,
            Err(error) => {
                decode_failures.push(format!("'{}' default failed: {error}", descriptor.name));
                continue;
            }
        };
        let (dimension, transform) = match descriptor.component_descriptor.dimension {
            acacia_api_desc::ComponentDimension::Requires2D => (
                "2d",
                "[node.transform_2d]\nposition = [0.0, 0.0]\nrotation = 0.0\nscale = [1.0, 1.0]\n",
            ),
            acacia_api_desc::ComponentDimension::Requires3D | acacia_api_desc::ComponentDimension::Any => (
                "3d",
                "[node.transform_3d]\nposition = [0.0, 0.0, 0.0]\n\
                 rotation = [0.0, 0.0, 0.0, 1.0]\nscale = [1.0, 1.0, 1.0]\n",
            ),
        };
        let mut node_file = acacia_node::parse_node_file(&format!(
            r#"[node_file]
id = "f3a214e9-4c28-4e6a-a264-2e65efaaf920"
name = "default-check"
format_version = {format}

[[node]]
id = "b2f0380c-e332-437f-b66c-6d9a77e050a3"
name = "Subject"
order = 0
dimension = "{dimension}"

{transform}
"#,
            format = acacia_node::NODE_FILE_FORMAT
        ))
        .unwrap();
        node_file.nodes[0]
            .components
            .insert(descriptor.name.to_string(), default_value);

        let issues = super::super::node_validation::validate_authored_node_file(&authoring, &node_file, None, None);
        if !issues.is_empty() {
            decode_failures.push(format!("'{}': {}", descriptor.name, issues.join("; ")));
        }
    }

    unregistered.sort_unstable();
    assert!(
        unregistered.is_empty(),
        "authoring descriptors missing ECS registration: {unregistered:?}"
    );
    decode_failures.sort();
    assert!(
        decode_failures.is_empty(),
        "authoring descriptor defaults failed validation:\n{}",
        decode_failures.join("\n")
    );
}

#[test]
fn validator_rejects_component_from_unlinked_package() {
    let authoring = core_only_authoring_components();
    let unknown_id = acacia_api_desc::DescriptorKey::new("acacia.render3d.DirectionalLight3D")
        .unwrap()
        .descriptor_id();
    let authored = format!(
        r#"[node_file]
id = "f3a214e9-4c28-4e6a-a264-2e65efaaf920"
name = "unlinked"
format_version = {format}

[[node]]
id = "b2f0380c-e332-437f-b66c-6d9a77e050a3"
name = "Sun"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components.DirectionalLight3D]
intensity = 100000.0

[[node]]
id = "b2f0380c-e332-437f-b66c-6d9a77e050a4"
name = "CanonicalSun"
order = 1
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components."{unknown_id}".fields]
"#,
        format = acacia_node::NODE_FILE_FORMAT
    );
    let node_file = acacia_node::parse_node_file(&authored).unwrap();
    let issues = super::super::node_validation::validate_authored_node_file(&authoring, &node_file, None, None);
    assert_eq!(issues.len(), 2, "{issues:?}");
    assert!(
        issues.iter().any(|issue| issue.contains("DirectionalLight3D")
            && issue.contains("Sun")
            && issue.contains("no runtime descriptor registered")),
        "authored name from unlinked package must fail: {issues:?}"
    );
    assert!(
        issues.iter().any(|issue| issue.contains(&unknown_id.to_string())
            && issue.contains("CanonicalSun")
            && issue.contains("unknown component")),
        "canonical descriptor id from unlinked package must fail: {issues:?}"
    );
}

#[cfg(feature = "acacia-rendering3d")]
#[test]
fn validator_checks_enablement_metadata_like_the_runtime() {
    let authoring = authoring_components();
    let authored = format!(
        r#"[node_file]
id = "f3a214e9-4c28-4e6a-a264-2e65efaaf920"
name = "enablement"
format_version = {format}

[[node]]
id = "b2f0380c-e332-437f-b66c-6d9a77e050a3"
name = "Sun"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components.DirectionalLight3D]
atmosphere_light = "None"
color = [1.0, 1.0, 1.0]
intensity = 100000.0
casts_shadows = true
contact_shadows = false
angular_diameter = 0.53
shadow_resolution = 1024
__acacia = {{ enabled = true }}

[node.components.RenderLayers]
mask = 1
__acacia = {{ enabled = false }}
"#,
        format = acacia_node::NODE_FILE_FORMAT
    );
    let node_file = acacia_node::parse_node_file(&authored).unwrap();
    let issues = super::super::node_validation::validate_authored_node_file(&authoring, &node_file, None, None);
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert!(
        issues[0].contains("node 'Sun'")
            && issues[0].contains("RenderLayers")
            && issues[0].contains("component does not support enablement metadata"),
        "non-enableable component with __acacia.enabled must fail: {issues:?}"
    );
}

#[cfg(feature = "acacia-terrain2d")]
#[test]
fn validator_validates_terrain2d_node_file() {
    let validator = super::super::node_validation::NodeComponentValidator::new();
    let authored = format!(
        r#"[node_file]
id = "f3a214e9-4c28-4e6a-a264-2e65efaaf920"
name = "terrain2d-world"
format_version = {format}

[[node]]
id = "b2f0380c-e332-437f-b66c-6d9a77e050a3"
name = "Ground"
order = 0
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]

[node.components.Terrain2D]
IsOpenEnded = false
SplineDetail = 16
CornerAngleThreshold = 30.0
FillPixelsPerUnit = 100.0
ColorR = 1.0
ColorG = 1.0
ColorB = 1.0
ColorA = 1.0
UpdateCollider = true
ColliderDetail = 8
ColliderOffset = 0.0
Points = [
    {{ PositionX = -2.0, PositionY = 0.0, TangentMode = "Linear", Height = 1.0, Corner = true }},
    {{ PositionX = 2.0, PositionY = 0.0, TangentMode = "Linear", Height = 1.0, Corner = true }},
    {{ PositionX = 0.0, PositionY = 2.0, TangentMode = "Linear", Height = 1.0, Corner = true }},
]
"#,
        format = acacia_node::NODE_FILE_FORMAT
    );
    let node_file = acacia_node::parse_node_file(&authored).unwrap();

    let enabled = vec![
        "acacia-core".to_string(),
        "acacia-rendering".to_string(),
        "acacia-rendering2d".to_string(),
        "acacia-terrain2d".to_string(),
    ];
    let issues = validator.validate_node_file(&node_file, None, Some(&enabled));
    assert!(issues.is_empty(), "valid Terrain2D node must pass: {issues:?}");

    let without_terrain2d = vec![
        "acacia-core".to_string(),
        "acacia-rendering".to_string(),
        "acacia-rendering2d".to_string(),
    ];
    let disabled_issues = validator.validate_node_file(&node_file, None, Some(&without_terrain2d));
    assert_eq!(disabled_issues.len(), 1, "{disabled_issues:?}");
    assert!(
        disabled_issues[0].contains("Terrain2D")
            && disabled_issues[0].contains("Ground")
            && disabled_issues[0].contains("acacia-terrain2d"),
        "disabled package diagnostic must name Terrain2D, node, and package: {disabled_issues:?}"
    );

    let invalid_file =
        acacia_node::parse_node_file(&authored.replace("SplineDetail = 16", "SplineDetail = 0")).unwrap();
    let invalid_issues = validator.validate_node_file(&invalid_file, None, Some(&enabled));
    assert_eq!(invalid_issues.len(), 1, "{invalid_issues:?}");
    assert!(
        invalid_issues[0].contains("node 'Ground'") && invalid_issues[0].contains("Terrain2D"),
        "invalid Terrain2D field must fail validation: {invalid_issues:?}"
    );
}

#[cfg(feature = "acacia-environment3d")]
#[test]
fn validator_validates_volumetric_fog_node_file() {
    let validator = super::super::node_validation::NodeComponentValidator::new();
    let authored = format!(
        r#"[node_file]
id = "f3a214e9-4c28-4e6a-a264-2e65efaaf920"
name = "fog-world"
format_version = {format}

[[node]]
id = "b2f0380c-e332-437f-b66c-6d9a77e050a3"
name = "SceneFog"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components.VolumetricFog]
density = 0.05
scattering = 0.6
absorption = 0.2
anisotropy = 0.35
"#,
        format = acacia_node::NODE_FILE_FORMAT
    );
    let node_file = acacia_node::parse_node_file(&authored).unwrap();

    let enabled = vec![
        "acacia-core".to_string(),
        "acacia-rendering".to_string(),
        "acacia-post".to_string(),
        "acacia-rendering3d".to_string(),
        "acacia-environment3d".to_string(),
    ];
    let issues = validator.validate_node_file(&node_file, None, Some(&enabled));
    assert!(issues.is_empty(), "valid VolumetricFog node must pass: {issues:?}");

    let without_environment = vec![
        "acacia-core".to_string(),
        "acacia-rendering".to_string(),
        "acacia-post".to_string(),
        "acacia-rendering3d".to_string(),
    ];
    let disabled_issues = validator.validate_node_file(&node_file, None, Some(&without_environment));
    assert_eq!(disabled_issues.len(), 1, "{disabled_issues:?}");
    assert!(
        disabled_issues[0].contains("VolumetricFog")
            && disabled_issues[0].contains("SceneFog")
            && disabled_issues[0].contains("acacia-environment3d"),
        "disabled package diagnostic must name VolumetricFog, node, and package: {disabled_issues:?}"
    );

    let invalid_file =
        acacia_node::parse_node_file(&authored.replace("anisotropy = 0.35", "anisotropy = 1.5")).unwrap();
    let invalid_issues = validator.validate_node_file(&invalid_file, None, Some(&enabled));
    assert_eq!(invalid_issues.len(), 1, "{invalid_issues:?}");
    assert!(
        invalid_issues[0].contains("node 'SceneFog'") && invalid_issues[0].contains("VolumetricFog"),
        "invalid VolumetricFog field must fail validation: {invalid_issues:?}"
    );
}

#[cfg(feature = "acacia-ui")]
#[test]
fn validator_validates_world_space_ui_canvas_placement() {
    fn world_space_canvas_node_file(placement_dimension: &str, transform_section: &str) -> acacia_node::NodeFile {
        let authored = format!(
            r#"[node_file]
id = "f3a214e9-4c28-4e6a-a264-2e65efaaf920"
name = "ui-world-space"
format_version = {format}

[[node]]
id = "b2f0380c-e332-437f-b66c-6d9a77e050a3"
name = "Placement"
order = 0
dimension = "{placement_dimension}"
{transform_section}
[[node]]
id = "b2f0380c-e332-437f-b66c-6d9a77e050a4"
name = "WorldCanvas"
order = 1
dimension = "general"

[node.components.UICanvas]
Document = "00000000-0000-0000-0000-000000000000"
RenderMode = "WorldSpace"
ScaleMode = "ConstantPixelSize"
TargetWindow = 0
SortLayer = 1
SortOrder = 0
TargetCamera = ""
WorldPlacement = "b2f0380c-e332-437f-b66c-6d9a77e050a3"
ReferenceResolution = [960.0, 540.0]
ScreenMatchMode = "MatchWidthOrHeight"
MatchWidthOrHeight = 0.5
PixelsPerUnit = 100.0
WorldSize = [1.0, 1.0]
DepthTest = true
FaceCamera = false
Clock = ""
"#,
            format = acacia_node::NODE_FILE_FORMAT
        );
        acacia_node::parse_node_file(&authored).unwrap()
    }

    let validator = super::super::node_validation::NodeComponentValidator::new();
    let enabled = vec![
        "acacia-core".to_string(),
        "acacia-input".to_string(),
        "acacia-rendering".to_string(),
        "acacia-window".to_string(),
        "acacia-ui".to_string(),
    ];

    let placement_2d = world_space_canvas_node_file(
        "2d",
        "\n[node.transform_2d]\nposition = [0.0, 0.0]\nrotation = 0.0\nscale = [1.0, 1.0]\n",
    );
    let issues_2d = validator.validate_node_file(&placement_2d, None, Some(&enabled));
    assert!(
        issues_2d.is_empty(),
        "world-space UICanvas placed on a 2D node must pass: {issues_2d:?}"
    );

    let placement_3d = world_space_canvas_node_file(
        "3d",
        "\n[node.transform_3d]\nposition = [0.0, 0.0, 0.0]\n\
         rotation = [0.0, 0.0, 0.0, 1.0]\nscale = [1.0, 1.0, 1.0]\n",
    );
    let issues_3d = validator.validate_node_file(&placement_3d, None, Some(&enabled));
    assert!(
        issues_3d.is_empty(),
        "world-space UICanvas placed on a 3D node must pass: {issues_3d:?}"
    );

    let placement_general = world_space_canvas_node_file("general", "");
    let issues_general = validator.validate_node_file(&placement_general, None, Some(&enabled));
    assert_eq!(issues_general.len(), 1, "{issues_general:?}");
    assert!(
        issues_general[0].contains("node 'WorldCanvas'")
            && issues_general[0].contains("UICanvas")
            && issues_general[0].contains("WorldPlacement must reference a 2D or 3D node"),
        "world-space UICanvas placed on a general node must fail validation: {issues_general:?}"
    );
}
