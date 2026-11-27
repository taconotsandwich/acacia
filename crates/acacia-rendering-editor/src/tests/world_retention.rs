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
            format_version: 1,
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
