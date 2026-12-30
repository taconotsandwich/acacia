//! Editor shell Create menu entry for 3D terrain assets.

use acacia_editor_ui::panels::{ASSET_CREATE_ITEMS, AssetCreateItems};

#[linkme::distributed_slice(ASSET_CREATE_ITEMS)]
static ASSETS: AssetCreateItems = AssetCreateItems {
    package: crate::PACKAGE,
    items: |snapshot| {
        if acacia_editor::project_capabilities::editor_package_capabilities_for_project(std::path::Path::new(
            &snapshot.project_path,
        ))
        .can_create_terrain3d
        {
            vec![("asset:terrain3d".into(), "New 3D Terrain".into())]
        } else {
            Vec::new()
        }
    },
};
