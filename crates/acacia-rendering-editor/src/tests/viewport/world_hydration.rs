use std::cell::RefCell;

use acacia_asset::{ImportTarget, ProjectImportStore};
use acacia_ecs::{Resource, World};
use acacia_node::{NODE_FILE_FORMAT, NodeData, NodeFile, NodeHeader, NodeSettings, ScenePreparers, TransformData3D};
use uuid::Uuid;

use super::finish_import_reads;
use crate::viewport::ViewportRenderer;
use crate::viewport::test_support::install_test_view_3d_with_hydrated_materials;

#[derive(Default)]
struct PrepareCounter(usize);

impl Resource for PrepareCounter {}

fn count_prepare(world: &mut World) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    world.resource_mut::<PrepareCounter>().0 += 1;
    Ok(())
}

fn plain_world() -> NodeFile {
    NodeFile {
        header: NodeHeader {
            id: Uuid::new_v4(),
            name: "HydrationTest".to_string(),
            format_version: NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes: vec![NodeData {
            id: Uuid::new_v4(),
            name: "Root".into(),
            order: 0,
            parent: None,
            dimension: Some("3d".into()),
            transform_3d: Some(TransformData3D::default()),
            transform_2d: None,
            components: acacia_binary::Table::new(),
            scripts: acacia_binary::Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        }],
    }
}

#[test]
fn finish_import_reads_returns_first_error_when_present() {
    finish_import_reads(RefCell::new(None)).unwrap();
    let error = finish_import_reads(RefCell::new(Some(acacia_asset::AssetRegistryError::Io(
        std::io::Error::other("boom"),
    ))))
    .unwrap_err();
    assert!(
        matches!(error, super::ViewportError::ReadImportOutput(ref source) if source.to_string().contains("boom")),
        "unexpected error: {error}"
    );
}

#[test]
fn hydrate_loaded_world_assets_returns_hydrated_material_count_and_drives_preparation() {
    let project = tempfile::tempdir().unwrap();
    let mut write = ProjectImportStore::begin_write(project.path()).unwrap();
    let _ = write.manifest_mut(&ImportTarget::editor());
    write.commit().unwrap();

    let mut renderer = ViewportRenderer::new_without_gpu(32, 32);
    renderer
        .set_project_import_store(project.path().to_path_buf(), ImportTarget::editor())
        .unwrap();
    renderer.app.world.insert_resource(PrepareCounter::default());
    ScenePreparers::register(&mut renderer.app.world, count_prepare);

    install_test_view_3d_with_hydrated_materials(&mut renderer, None, 0, 0);
    assert_eq!(renderer.hydrate_loaded_world_assets().unwrap(), 0);
    renderer.set_world(&plain_world()).unwrap();
    // `load_node_file_into_world_with_sources` prepares once; 0 hydrated materials adds no extra pass.
    assert_eq!(renderer.app.world.resource::<PrepareCounter>().0, 1);

    install_test_view_3d_with_hydrated_materials(&mut renderer, None, 0, 2);
    assert_eq!(renderer.hydrate_loaded_world_assets().unwrap(), 2);
    renderer.reload_world(&plain_world()).unwrap();
    // `load_node_file_into_world_with_sources` prepares once and `prepare_world_after_hydration` once more.
    assert_eq!(renderer.app.world.resource::<PrepareCounter>().0, 3);
}
