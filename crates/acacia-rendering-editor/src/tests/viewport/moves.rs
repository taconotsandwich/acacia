use super::*;
use acacia_editor::state::DISABLED_COMPONENT_KEY;
use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT;

/// The nodes of `edited` that differ from those of `before`, each with only
/// the components that differ and its marker for an inactive node.
pub fn edited_nodes(before: &NodeFile, edited: &NodeFile) -> Vec<NodeData> {
    assert_eq!(before.nodes.len(), edited.nodes.len());
    before
        .nodes
        .iter()
        .zip(&edited.nodes)
        .filter(|(before, edited)| before != edited)
        .map(|(before, edited)| {
            let others = |node: &NodeData| {
                let mut keys: Vec<String> = node.components.keys().cloned().collect();
                keys.retain(|key| key != DISABLED_COMPONENT_KEY);
                keys
            };
            assert_eq!(others(before), others(edited));
            let mut edited = edited.clone();
            edited
                .components
                .retain(|key, value| key == DISABLED_COMPONENT_KEY || before.components.get(key) != Some(value));
            edited
        })
        .collect()
}

/// Draw `before` in two views on `surface`, then show `edited` in one by editing
/// its nodes and in the other by loading the world again. Both must draw the
/// same picture, pixel for pixel, and another one than before the edit.
///
/// `settle` readies each view for its picture, after a load and an edit alike.
pub fn assert_an_edit_draws_as_a_reload(
    mut new_view: impl FnMut() -> ViewportRenderer,
    before: &NodeFile,
    edited: &NodeFile,
    surface: ViewportSurfaceKind,
    mut settle: impl FnMut(&mut ViewportRenderer),
) {
    let (mut editing, mut reloading) = (new_view(), new_view());
    if !gpu_ready_or_skip(editing.gpu_ready() && reloading.gpu_ready()) {
        return;
    }
    let load = |view: &mut ViewportRenderer, world: &NodeFile| {
        match surface {
            ViewportSurfaceKind::RuntimeGameView => view.reload_runtime_world(world),
            ViewportSurfaceKind::EditorWorld => view.reload_world(world),
        }
        .unwrap();
    };
    let mut capture = |view: &mut ViewportRenderer| {
        settle(view);
        view.capture_frame(surface, TEST_CAPTURE_TIMEOUT).unwrap()
    };
    load(&mut editing, before);
    load(&mut reloading, before);
    let first = capture(&mut editing);
    assert_same_picture(&first, &capture(&mut reloading), "the same world loaded twice");

    for (world, step) in [(edited, "the edit"), (before, "the edit back")] {
        let other = if step == "the edit" { before } else { edited };
        assert!(
            editing.edit_nodes(&edited_nodes(other, world)),
            "{step} needs no load of the world"
        );
        load(&mut reloading, world);
        let picture = capture(&mut editing);
        assert_same_picture(&picture, &capture(&mut reloading), step);
        if step == "the edit" {
            assert!(picture != first, "the edit is in the picture");
        }
    }
}

#[track_caller]
fn assert_same_picture(actual: &[u8], expected: &[u8], what: &str) {
    let differing = actual
        .as_chunks::<4>()
        .0
        .iter()
        .zip(expected.as_chunks::<4>().0)
        .filter(|(actual, expected)| actual != expected)
        .count();
    assert_eq!(actual.len(), expected.len());
    assert_eq!(differing, 0, "{what}: {differing} pixels differ");
}

#[cfg(test)]
mod unit {
    use std::cell::Cell;
    use std::rc::Rc;

    use acacia_core::engine::ToGlam;
    use acacia_core::{Vector2, Vector3};
    use acacia_ecs::{Transform2D, Transform3D, World, WorldTransform3D};
    use acacia_editor_host::world_view::extensions::WorldViewExtension;
    use acacia_gpu::TexturePool;
    use acacia_node::NodeData;
    use acacia_render::{TextRenderer, ViewHistoryStore, ViewKey, ViewShape, ViewTarget};
    use glam::Vec3;
    use uuid::Uuid;

    use super::*;

    /// A package that counts the moves that start it over, and may refuse.
    struct Restarts {
        count: Rc<Cell<usize>>,
        refuses: Rc<Cell<bool>>,
    }

    impl WorldViewExtension for Restarts {
        fn start_over(&self, _world: &mut World) -> bool {
            self.count.set(self.count.get() + 1);
            !self.refuses.get()
        }
    }

    fn view(nodes: Vec<NodeData>) -> ViewportRenderer {
        let mut view = ViewportRenderer::new_without_gpu(64, 64);
        view.reload_world(&test_world(nodes)).unwrap();
        view
    }

    fn position(view: &ViewportRenderer, id: Uuid) -> Vec3 {
        let entity = view.app.world.lookup_by_id(id).unwrap();
        let transform = view.app.world.get_component::<Transform3D>(entity).unwrap();
        transform.local_position().to_glam()
    }

    #[test]
    fn a_move_keeps_the_entities_and_takes_the_children_along() {
        let (parent, child, flat) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let mut below = node_3d(child, [0.0, 1.0, 0.0]);
        below.parent = Some(parent);
        let mut view = view(vec![node_3d(parent, [0.0; 3]), below, node_2d(flat, [0.0, 0.0])]);
        let entities = [parent, child, flat].map(|id| view.app.world.lookup_by_id(id).unwrap());

        assert!(view.edit_nodes(&[node_3d(parent, [2.0, 0.0, 0.0]), node_2d(flat, [4.0, 5.0])]));

        assert_eq!(
            [parent, child, flat].map(|id| view.app.world.lookup_by_id(id).unwrap()),
            entities
        );
        assert_eq!(position(&view, parent), Vec3::new(2.0, 0.0, 0.0));
        let world = &view.app.world;
        let child = world.get_component::<WorldTransform3D>(entities[1]).unwrap();
        assert_eq!(child.position(), Vector3::new(2.0, 1.0, 0.0));
        let flat = world.get_component::<Transform2D>(entities[2]).unwrap();
        assert_eq!(flat.local_position(), Vector2::new(4.0, 5.0));
    }

    #[test]
    fn a_node_may_shrink_to_nothing() {
        let id = Uuid::new_v4();
        let mut view = view(vec![node_3d(id, [0.0; 3])]);
        let mut node = node_3d(id, [0.0; 3]);
        node.transform_3d.as_mut().unwrap().scale = [0.0; 3];
        assert!(view.edit_nodes(&[node]));
        let entity = view.app.world.lookup_by_id(id).unwrap();
        let transform = view.app.world.get_component::<Transform3D>(entity).unwrap();
        assert_eq!(transform.local_scale(), Vector3::ZERO);
    }

    #[test]
    fn a_refused_move_leaves_every_node_where_it_was() {
        let (id, flat) = (Uuid::new_v4(), Uuid::new_v4());
        let mut view = view(vec![node_3d(id, [1.0; 3]), node_2d(flat, [0.0, 0.0])]);
        let good = node_3d(id, [2.0; 3]);
        let mut not_a_number = node_2d(flat, [f32::NAN, 0.0]);
        let mut no_rotation = good.clone();
        no_rotation.transform_3d.as_mut().unwrap().rotation = [0.0; 4];
        let mut infinite = good.clone();
        infinite.transform_3d.as_mut().unwrap().scale[1] = f32::INFINITY;
        let mut other_dimension = node_2d(id, [0.0, 0.0]);
        let mut flat_as_3d = node_3d(flat, [0.0; 3]);
        for node in [&mut not_a_number, &mut other_dimension, &mut flat_as_3d] {
            node.name = "Refused".into();
        }
        let unknown = node_3d(Uuid::new_v4(), [0.0; 3]);
        for refused in [
            not_a_number,
            no_rotation,
            infinite,
            other_dimension,
            flat_as_3d,
            unknown,
        ] {
            assert!(!view.edit_nodes(&[good.clone(), refused.clone()]), "{refused:?}");
            assert_eq!(position(&view, id), Vec3::ONE, "{refused:?}");
        }
    }

    #[test]
    fn an_entity_no_node_loaded_is_not_moved() {
        let mut view = view(vec![node_3d(Uuid::new_v4(), [0.0; 3])]);
        let id = Uuid::new_v4();
        let entity = view.app.world.spawn();
        view.app.world.add_component(entity, Transform3D::identity());
        view.app.world.assign_specific_id(entity, id);
        assert!(!view.edit_nodes(&[node_3d(id, [2.0; 3])]));
    }

    #[test]
    fn every_package_starts_over_or_the_world_is_loaded_again() {
        let id = Uuid::new_v4();
        let mut view = view(vec![node_3d(id, [1.0; 3])]);
        let (count, refuses) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(false)));
        view.extensions.push(Box::new(Restarts {
            count: Rc::clone(&count),
            refuses: Rc::clone(&refuses),
        }));
        assert!(view.edit_nodes(&[]));
        assert_eq!(count.get(), 1);
        refuses.set(true);
        assert!(!view.edit_nodes(&[node_3d(id, [2.0; 3])]));
        assert_eq!(count.get(), 2);
        assert_eq!(position(&view, id), Vec3::ONE);
    }

    #[test]
    fn a_move_restarts_the_world_s_cameras_and_not_the_editor_s() {
        let mut view = view(vec![node_3d(Uuid::new_v4(), [0.0; 3])]);
        let keys = [view.app.world.spawn(), view.camera].map(|camera| ViewKey {
            camera: Some(camera),
            kind: None,
            target: ViewTarget::Texture(0),
        });
        let mut pool = TexturePool::default();
        let mut store = ViewHistoryStore::default();
        let mut frames = |store: &mut ViewHistoryStore| {
            let shape = ViewShape {
                render_size: (64, 64),
                output_size: (64, 64),
                renderer: None,
            };
            keys.map(|key| store.begin(key, shape, None, &mut pool).frame_index())
        };
        assert_eq!([frames(&mut store), frames(&mut store)], [[0, 0], [1, 1]]);
        view.app.world.insert_resource(store);

        assert!(view.edit_nodes(&[]));

        let mut store = view.app.world.resource_mut::<ViewHistoryStore>();
        assert_eq!(frames(&mut store), [0, 2]);
    }

    fn table(source: &str) -> acacia_binary::Value {
        toml::from_str(source).unwrap()
    }

    fn component(node: Uuid, name: &str, value: &str) -> NodeData {
        let mut node = node_3d(node, [1.0; 3]);
        node.components.insert(name.into(), table(value));
        node
    }

    /// A view that shows the node `id` with a text, and a layer set that the
    /// view does not edit in place.
    fn text_view(id: Uuid) -> ViewportRenderer {
        let mut node = component(id, "TextRenderer", "Text = \"ONE\"");
        node.components.insert("RenderLayers".into(), table("mask = 1"));
        view(vec![node, node_3d(BARE, [1.0; 3])])
    }

    /// The node of [`text_view`] without a component.
    const BARE: Uuid = Uuid::from_u128(7);

    /// The texts the world shows, turned off ones left out.
    fn texts(view: &ViewportRenderer) -> Vec<String> {
        let mut texts = Vec::new();
        let world = &view.app.world;
        world.for_each_instance::<TextRenderer>(acacia_ecs::Active, |_, text| texts.push(text.text().to_string()));
        texts
    }

    #[test]
    fn an_edit_writes_the_components_it_names_and_moves_the_node() {
        let id = Uuid::new_v4();
        let mut view = text_view(id);
        let entity = view.app.world.lookup_by_id(id).unwrap();
        let mut node = component(id, "TextRenderer", "Text = \"TWO\"");
        node.transform_3d.as_mut().unwrap().position = [3.0; 3];
        assert!(view.edit_nodes(&[node]));
        assert_eq!(view.app.world.lookup_by_id(id), Some(entity));
        assert_eq!(texts(&view), ["TWO"]);
        assert_eq!(position(&view, id), Vec3::splat(3.0));
    }

    #[test]
    fn an_edit_turns_a_component_off_and_on() {
        let id = Uuid::new_v4();
        let mut view = text_view(id);
        let mut off = component(id, "TextRenderer", "Text = \"TWO\"");
        let text = off.components.get_mut("TextRenderer").unwrap();
        acacia_node::set_component_table_enabled(text.as_table_mut().unwrap(), false);
        assert!(view.edit_nodes(&[off]));
        assert!(texts(&view).is_empty());
        assert!(view.edit_nodes(&[component(id, "TextRenderer", "Text = \"THREE\"")]));
        assert_eq!(texts(&view), ["THREE"]);
    }

    fn disabled(mut node: NodeData) -> NodeData {
        let marker = acacia_binary::Table::new().into();
        node.components.insert(DISABLED_COMPONENT_KEY.into(), marker);
        node
    }

    #[test]
    fn an_edit_renames_a_node() {
        let mut view = view(vec![node_3d(BARE, [1.0; 3])]);
        let name = |view: &ViewportRenderer| {
            let entity = view.app.world.lookup_by_id(BARE).unwrap();
            let name = view.app.world.get_component::<acacia_ecs::Name>(entity);
            name.map_or_else(String::new, |name| name.as_str().to_owned())
        };
        let before = name(&view);
        let mut renamed = node_3d(BARE, [1.0; 3]);
        renamed.name = "Renamed".into();
        assert!(view.edit_nodes(&[renamed.clone()]));
        assert_eq!(name(&view), "Renamed");
        renamed.name = "a/b\0".into();
        assert!(!view.edit_nodes(&[renamed]), "the loader refuses the name");
        assert_eq!(name(&view), "Renamed");
        assert_ne!(before, "Renamed");
    }

    #[test]
    fn an_edit_turns_a_node_and_those_below_it_off_and_on() {
        let (parent, child) = (Uuid::new_v4(), Uuid::new_v4());
        let mut text = component(child, "TextRenderer", "Text = \"ONE\"");
        text.parent = Some(parent);
        let mut view = view(vec![node_3d(parent, [1.0; 3]), text.clone()]);
        text.components.clear();

        assert!(view.edit_nodes(&[disabled(node_3d(parent, [1.0; 3]))]));
        assert!(texts(&view).is_empty());
        assert!(view.edit_nodes(&[disabled(text.clone())]));
        assert!(view.edit_nodes(&[node_3d(parent, [1.0; 3])]));
        assert!(texts(&view).is_empty(), "the child is off by itself");
        assert!(view.edit_nodes(&[text]));
        assert_eq!(texts(&view), ["ONE"]);
    }

    #[test]
    fn a_node_with_a_component_not_edited_in_place_is_turned_by_a_load_alone() {
        let parent = Uuid::new_v4();
        let mut layers = component(BARE, "RenderLayers", "mask = 1");
        layers.parent = Some(parent);
        let mut view = view(vec![node_3d(parent, [1.0; 3]), layers.clone()]);
        layers.components.clear();
        for node in [node_3d(parent, [1.0; 3]), layers] {
            let entity = view.app.world.lookup_by_id(node.id).unwrap();
            assert!(!view.edit_nodes(&[disabled(node)]));
            assert!(view.app.world.get_component::<acacia_ecs::Disabled>(entity).is_none());
        }
    }

    /// Each is left to a load of the world, and leaves every node as it was.
    #[test]
    fn a_component_the_view_cannot_edit_in_place_edits_nothing() {
        let id = Uuid::new_v4();
        let two = "Text = \"TWO\"";
        let mut instance = component(id, "TextRenderer", two);
        instance.instance = Some("assets/text.acacia".into());
        let refused = [
            ("no package answers for it", component(id, "RenderLayers", "mask = 2")),
            ("it has no such field", component(id, "TextRenderer", "Height = 2.0")),
            ("nothing registers it", component(id, "Unknown", two)),
            ("the node does not have it", component(BARE, "TextRenderer", two)),
            ("the node is an instance", instance),
        ];
        for (why, refused) in refused {
            let mut view = text_view(id);
            let mut good = component(id, "TextRenderer", two);
            good.transform_3d.as_mut().unwrap().position = [5.0; 3];
            assert!(!view.edit_nodes(&[good, refused]), "{why}");
            assert_eq!(texts(&view), ["ONE"], "{why}");
            assert_eq!(position(&view, id), Vec3::ONE, "{why}");
        }
    }

    #[test]
    fn a_package_that_cannot_start_over_keeps_its_components_from_an_edit() {
        let id = Uuid::new_v4();
        let mut view = text_view(id);
        view.extensions.push(Box::new(Restarts {
            count: Rc::default(),
            refuses: Rc::new(Cell::new(true)),
        }));
        assert!(!view.edit_nodes(&[component(id, "TextRenderer", "Text = \"TWO\"")]));
        assert_eq!(texts(&view), ["ONE"]);
    }
}
