use crate::bake_tiled::{FfiNavMeshBakeSettings3D, acacia_nav3d_bake_tiled_count, acacia_nav3d_bake_tiled_destroy};

#[test]
fn bake_settings_layout_matches_the_bindgen_contract() {
    assert_eq!(std::mem::size_of::<FfiNavMeshBakeSettings3D>(), 40);
    assert_eq!(std::mem::align_of::<FfiNavMeshBakeSettings3D>(), 4);
}

#[test]
fn bake_handles_reject_invalid_values() {
    assert_eq!(acacia_nav3d_bake_tiled_count(0), -1);
    assert!(!acacia_nav3d_bake_tiled_destroy(0));
}
