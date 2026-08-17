use std::collections::BTreeSet;

use super::build_builtin_manifest;

/// A listed component's other-dimension twin is not built yet; the marker
/// stays and the twin is owed.
const DEFERRED_DIMENSION_TWIN_DEBTS: &[&str] = &[
    "AmbientLight2D",
    "Layers2D",
    "MeshFilter3D",
    "MeshRenderer3D",
    // ShadowCaster3D exists at runtime but has no authoring descriptor.
    "ShadowCaster2D",
    "SkinnedMeshRenderer3D",
    "SpotLight3D",
    "Terrain3D",
    "Tilemap2D",
    "TransformAnimationTarget3D",
];

/// A listed bare name shares a stem with a marked component of a different
/// concept; they are not twins.
const UNRELATED_MARKED_STEM_COLLISIONS: &[&str] = &["Layers"];

fn is_dimensioned(name: &str) -> bool {
    name.ends_with("2D") || name.ends_with("3D")
}

fn dimension_twin(name: &str) -> Option<String> {
    if let Some(stem) = name.strip_suffix("2D") {
        Some(format!("{stem}3D"))
    } else {
        name.strip_suffix("3D").map(|stem| format!("{stem}2D"))
    }
}

#[test]
fn builtin_component_names_obey_the_dimension_marker_contract() {
    let manifest = build_builtin_manifest();
    let names = manifest
        .components
        .iter()
        .map(|component| component.name.as_str())
        .collect::<BTreeSet<_>>();

    for &name in DEFERRED_DIMENSION_TWIN_DEBTS {
        assert!(
            names.contains(name),
            "deferred dimension-twin debt `{name}` is not a registered component; remove the stale debt"
        );
        let twin = dimension_twin(name).unwrap_or_else(|| {
            panic!("deferred dimension-twin debt `{name}` has no terminal `2D` or `3D` marker")
        });
        assert!(
            !names.contains(twin.as_str()),
            "deferred dimension-twin debt `{name}` now has registered twin `{twin}`; remove the paid debt"
        );
    }

    for &name in UNRELATED_MARKED_STEM_COLLISIONS {
        assert!(
            names.contains(name),
            "unrelated marked-stem collision `{name}` is not a registered bare component; remove the stale entry"
        );
        assert!(
            [format!("{name}2D"), format!("{name}3D")]
                .iter()
                .any(|marked| names.contains(marked.as_str())),
            "unrelated marked-stem collision `{name}` has no registered marked sibling; remove the stale entry"
        );
    }

    let mut bare_collisions = Vec::new();
    for &name in &names {
        if is_dimensioned(name) || UNRELATED_MARKED_STEM_COLLISIONS.contains(&name) {
            continue;
        }
        for marker in ["2D", "3D"] {
            let marked = format!("{name}{marker}");
            if names.contains(marked.as_str()) {
                bare_collisions.push(format!("`{name}` has marked sibling `{marked}`"));
            }
        }
    }
    assert!(
        bare_collisions.is_empty(),
        "bare registered component names may not have marked siblings: {}",
        bare_collisions.join(", ")
    );

    let mut missing_twins = Vec::new();
    for &name in &names {
        if !is_dimensioned(name) || DEFERRED_DIMENSION_TWIN_DEBTS.contains(&name) {
            continue;
        }
        let twin = dimension_twin(name).expect("dimensioned names have a twin spelling");
        if !names.contains(twin.as_str()) {
            missing_twins.push(format!("`{name}` is missing registered twin `{twin}`"));
        }
    }
    assert!(
        missing_twins.is_empty(),
        "marked registered component names must have registered twins or explicit deferred debts: {}",
        missing_twins.join(", ")
    );
}
