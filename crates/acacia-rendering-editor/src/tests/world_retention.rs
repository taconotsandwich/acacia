use acacia_editor_host::world_view::WorldView;
use acacia_node::{NodeData, NodeFile, NodeHeader};

use crate::viewport::ViewportRenderer;

/// A world of one root node; a node file holds exactly one root.
fn single_root(name: &str, dimension: &str) -> (uuid::Uuid, NodeFile) {
    let id = uuid::Uuid::new_v4();
    let world = NodeFile {
        header: NodeHeader {
            id: uuid::Uuid::new_v4(),
            name: "World".into(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: Default::default(),
        },
        nodes: vec![NodeData {
            id,
            name: name.into(),
            order: 0,
            parent: None,
            dimension: Some(dimension.into()),
            transform_3d: (dimension == "3d").then(Default::default),
            transform_2d: None,
            components: Default::default(),
            scripts: Default::default(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        }],
    };
    (id, world)
}

fn reload(renderer: &mut ViewportRenderer, world: &NodeFile, runtime: bool) {
    if runtime {
        renderer.reload_runtime_world(world).unwrap();
    } else {
        renderer.reload_world(world).unwrap();
    }
}

#[test]
fn replacing_an_authored_world_with_an_empty_world_drops_its_nodes() {
    let (node, world) = single_root("Retained", "3d");
    // What the coordinator supplies once no world is open: a bare root.
    let (_, empty) = single_root("EmptyRoot", "general");

    for runtime in [false, true] {
        let mut renderer = ViewportRenderer::new_without_gpu(1, 1);
        reload(&mut renderer, &world, runtime);
        assert!(
            renderer
                .world()
                .expect("the rendering World View keeps a world")
                .lookup_by_id(node)
                .is_some()
        );
        reload(&mut renderer, &empty, runtime);
        assert!(
            renderer
                .world()
                .expect("the rendering World View keeps a world")
                .lookup_by_id(node)
                .is_none()
        );
    }
}

#[test]
fn the_world_view_compiles_the_3d_default_renderer_when_2d_package_is_absent() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path();
    std::fs::write(
        project.join("test-project.acaprj"),
        "[engine.packages]\nenabled = [\"acacia-rendering3d\"]\n",
    )
    .unwrap();
    let settings = project.join("settings/project/render_pipeline.acaciadata");
    std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
    std::fs::write(
        &settings,
        "type = \"acacia.render.renderpipeline\"\ndefault_camera3d_renderer = \"not-an-asset-id\"\n",
    )
    .unwrap();
    let error = (crate::world_view_factory::WORLD_VIEW_FACTORY.compile_renderer)(project)
        .err()
        .expect("a renderer reference that is no asset id fails the compile");
    assert!(
        error
            .to_string()
            .contains("renderer asset reference 'not-an-asset-id' is not a valid asset id"),
        "{error}"
    );
}

#[test]
fn the_world_view_distinguishes_missing_editor_import_manifest_from_broken_renderers() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path();
    std::fs::write(
        project.join("test-project.acaprj"),
        "[engine.packages]\nenabled = [\"acacia-rendering3d\"]\n",
    )
    .unwrap();
    let settings = project.join("settings/project/render_pipeline.acaciadata");
    std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
    std::fs::write(
        &settings,
        "type = \"acacia.render.renderpipeline\"\n\
         default_camera3d_renderer = \"11111111-1111-4111-8111-111111111111\"\n",
    )
    .unwrap();
    let error = (crate::world_view_factory::WORLD_VIEW_FACTORY.compile_renderer)(project)
        .err()
        .expect("a project opened before its first import has no editor manifest");
    assert!(
        matches!(
            error,
            acacia_editor_host::world_view::WorldViewError::MissingEditorImportManifest
        ),
        "{error}"
    );
}
