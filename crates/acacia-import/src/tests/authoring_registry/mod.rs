use super::*;

#[test]
fn every_registered_authoring_component_declares_an_editor_icon() {
    let authoring = authoring_components();
    let mut missing = Vec::new();
    for registration in authoring.registry().descriptors() {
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
    let authoring = authoring_components();
    for name in [
        "RenderLayers",
        "Tags",
        #[cfg(feature = "acacia-rendering3d")]
        "Camera3D",
        #[cfg(feature = "acacia-rendering3d")]
        "MeshRenderer",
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
        #[cfg(feature = "acacia-rendering")]
        "TextRenderer",
        #[cfg(feature = "acacia-rendering")]
        "CameraRenderOverrides",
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
        "Spline2D",
        "Spline3D",
        "Zone2D",
        "Zone3D",
    ] {
        let descriptor = authoring
            .registry()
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
    for descriptor in authoring.registry().descriptors() {
        assert!(
            authoring.owners.contains_key(&descriptor.descriptor.id),
            "descriptor '{}' has no owning engine package",
            descriptor.name
        );
    }
}

#[test]
fn default_authored_tables_only_use_declared_fields() {
    let authoring = authoring_components();
    let mut checked = Vec::new();
    let mut failures = Vec::new();
    for descriptor in authoring.registry().descriptors() {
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
            .registry()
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

/// Zone2D and Spline2D ship in every game whose runtime has 2D, and Zone3D and
/// Spline3D in every game whose runtime has 3D, so each is owned by exactly the
/// packages that turn that dimension of the runtime on, directly or through a
/// package they require.
#[test]
fn zones_and_splines_are_owned_by_the_packages_that_enable_their_dimension() {
    let authoring = authoring_components();
    for (zone, dimension) in [
        ("Zone2D", "dimension-2d"),
        ("Zone3D", "dimension-3d"),
        ("Spline2D", "dimension-2d"),
        ("Spline3D", "dimension-3d"),
    ] {
        let id = authoring
            .registry()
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
        let turns_on = |package: &str| {
            acacia_engine_packages::cargo_feature_entries_for_package(
                acacia_engine_packages::CargoFeatureContext::Runtime,
                package,
            )
            .contains(&dimension)
        };
        let mut enabling: Vec<&str> = acacia_engine_packages::catalog()
            .iter()
            .map(|spec| spec.id)
            .filter(|package| {
                turns_on(package)
                    || acacia_engine_packages::package_spec(package)
                        .is_some_and(|spec| spec.requires.iter().any(|required| turns_on(required)))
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
    let (canonical, issues) = acacia_node::canonicalize_node_components(&node_file, authoring.registry());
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

#[cfg(feature = "acacia-rendering2d")]
#[test]
fn strip_components_outside_removes_components_no_owner_keeps() {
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
    let (canonical, issues) = acacia_node::canonicalize_node_components(&node_file, authoring.registry());
    assert!(issues.is_empty(), "unexpected canonicalize issues: {issues:?}");

    let mut kept = canonical.clone();
    let none = authoring.strip_components_outside(&mut kept, |package| package == "acacia-rendering2d");
    assert!(none.is_empty(), "{none:?}");
    assert_eq!(kept, canonical);

    let mut stripped = canonical.clone();
    let removed = authoring.strip_components_outside(&mut stripped, |package| package == "acacia-physics2d");
    assert_eq!(removed, ["Camera2D"]);
    assert!(stripped.nodes[0].components.len() < canonical.nodes[0].components.len());
    assert!(
        authoring
            .validate_enabled_packages(&stripped, |package| package == "acacia-physics2d")
            .is_empty()
    );
}

#[cfg(feature = "acacia-rendering2d")]
#[test]
fn a_dimension_keeps_its_core_components_for_any_package_that_enables_it() {
    use acacia_node::NODE_FILE_FORMAT as NODE_FORMAT;

    let authoring = authoring_components();
    let authored = format!(
        r#"[node_file]
id = "f3a214e9-4c28-4e6a-a264-2e65efaaf920"
name = "main"
format_version = {NODE_FORMAT}

[[node]]
id = "b2f0380c-e332-437f-b66c-6d9a77e050a3"
name = "MainCamera"
order = 0
dimension = "2d"

[node.components.Camera2D]
Zoom = 1.0
BackgroundR = 0.08
BackgroundG = 0.10
BackgroundB = 0.14
BackgroundA = 1.0
Priority = 0
"#
    );
    let node_file = acacia_node::parse_node_file(&authored).unwrap();
    let (mut canonical, issues) = acacia_node::canonicalize_node_components(&node_file, authoring.registry());
    assert!(issues.is_empty(), "unexpected canonicalize issues: {issues:?}");
    let camera = canonical.nodes[0].components.values().next().unwrap().clone();
    for name in ["Transform2D", "WorldTransform2D"] {
        let id = authoring
            .registry()
            .descriptors()
            .find(|descriptor| descriptor.name == name)
            .unwrap()
            .descriptor
            .id;
        canonical.nodes[0].components.insert(id.to_string(), camera.clone());
    }

    for only in [
        "acacia-tilemap",
        "acacia-terrain2d",
        "acacia-particles2d",
        "acacia-lighting2d",
        "acacia-animation2d",
    ] {
        let mut stripped = canonical.clone();
        let removed = authoring.strip_components_outside(&mut stripped, |package| package == only);
        assert_eq!(removed, ["Camera2D"], "{only}");
        assert_eq!(stripped.nodes[0].components.len(), 2, "{only}");
    }
}
