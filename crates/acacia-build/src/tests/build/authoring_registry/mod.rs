use acacia_import::authoring_components;

use super::*;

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
    for descriptor in authoring.registry().descriptors() {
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
    let authoring = authoring_components();
    let unknown_id = acacia_api_desc::DescriptorKey::new("acacia.unlinked.UnlinkedLight")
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

[node.components.UnlinkedLight]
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
        issues.iter().any(|issue| issue.contains("UnlinkedLight")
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
angular_diameter = 0.00925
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
Closed = true
SplineDetail = 16
CornerAngleThreshold = 0.5235988
FillPixelsPerUnit = 100.0
ColorR = 1.0
ColorG = 1.0
ColorB = 1.0
ColorA = 1.0
UpdateCollider = true
ColliderDetail = 8
ColliderOffset = 0.0
Points = [
    {{ Position = [-2.0, 0.0], Mode = "Linear", Height = 1.0, SpriteVariant = 0, Corner = true }},
    {{ Position = [2.0, 0.0], Mode = "Linear", Height = 1.0, SpriteVariant = 0, Corner = true }},
    {{ Position = [0.0, 2.0], Mode = "Linear", Height = 1.0, SpriteVariant = 0, Corner = true }},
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
