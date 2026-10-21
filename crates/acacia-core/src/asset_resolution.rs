use crate::AssetId;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetReferenceResolution {
    Assigned(AssetId),
    ProjectDefault(AssetId),
    BuiltIn,
}

pub fn resolve_asset_reference(
    assigned: Option<AssetId>,
    project_default: Option<AssetId>,
    mut available: impl FnMut(AssetId) -> bool,
) -> AssetReferenceResolution {
    if let Some(id) = assigned.filter(|id| *id != AssetId::NIL && available(*id)) {
        return AssetReferenceResolution::Assigned(id);
    }
    if let Some(id) = project_default.filter(|id| *id != AssetId::NIL && available(*id)) {
        return AssetReferenceResolution::ProjectDefault(id);
    }
    AssetReferenceResolution::BuiltIn
}

#[cfg(test)]
#[path = "tests/asset_resolution/mod.rs"]
mod tests;
