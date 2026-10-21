use super::*;

#[test]
fn asset_overrides_resolve_assigned_then_project_then_builtin() {
    let assigned = AssetId::from_stable_name("assigned");
    let project = AssetId::from_stable_name("project");
    assert_eq!(
        resolve_asset_reference(Some(assigned), Some(project), |_| true),
        AssetReferenceResolution::Assigned(assigned)
    );
    assert_eq!(
        resolve_asset_reference(Some(assigned), Some(project), |id| id == project),
        AssetReferenceResolution::ProjectDefault(project)
    );
    assert_eq!(
        resolve_asset_reference(None, Some(project), |_| true),
        AssetReferenceResolution::ProjectDefault(project)
    );
    assert_eq!(
        resolve_asset_reference(Some(AssetId::NIL), None, |_| true),
        AssetReferenceResolution::BuiltIn
    );
    assert_eq!(
        resolve_asset_reference(Some(assigned), Some(project), |_| false),
        AssetReferenceResolution::BuiltIn
    );
}
