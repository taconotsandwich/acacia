use super::*;

/// The inspector offers the enable check only on a component whose type
/// declares enablement, and it learns that from the manifest.
#[test]
fn manifest_marks_the_components_that_declare_enablement() {
    let manifest = build_builtin_manifest();
    for name in ["Camera3D", "MeshRenderer3D", "PointLight3D"] {
        assert!(
            component(&manifest, name).enableable,
            "{name} declares enablement"
        );
    }
    assert!(
        !component(&manifest, "MeshFilter3D").enableable,
        "MeshFilter3D has no enable state"
    );
}
