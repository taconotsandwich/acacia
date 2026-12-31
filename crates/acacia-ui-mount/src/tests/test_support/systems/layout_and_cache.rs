
use acacia_app::{SortLayer, SortOrder};
use acacia_ui_style::LengthPercentageAuto;

// -----------------------------------------------------------------------
// Constrained-width text measurement during layout
// -----------------------------------------------------------------------

/// Build a world with a single canvas: a fixed-`width`px column container
/// holding one text child carrying `text`. The container clamps the width
/// at which the text wraps. Font resources are installed so the measure
/// hook can shape.
pub fn world_with_text_in_container(width: f32, text: &str) -> (World, acacia_core::Entity) {
    let mut dom = DomTree::new(); // root index 0 ("html")
    let _ = dom.add_text(0, text);

    let mut world = World::new();
    world.insert_resource(FontSystem::new());
    world.insert_resource(GlyphAtlas::new());
    world.insert_resource(UIDocumentStore::new());
    let entity = world.spawn();

    let mut state = MountedUIInstance::mount(
        &mut world,
        entity,
        std::sync::Arc::new(crate::test_support::from_dom(dom, Vec::new())),
        None,
    );
    let root = state.root();
    let text_entity = world
        .get::<acacia_ecs::Children>(root)
        .expect("root has text child")
        .0[0];
    {
        let mut entry = world
            .get_component_mut::<crate::components::UIComputedStyle>(root)
            .unwrap();
        let mut style = entry.computed().clone();
        style.display = Display::Flex;
        style.flex_direction = acacia_ui_style::FlexDirection::Column;
        style.width = LengthPercentageAuto::Px(width);
        style.height = LengthPercentageAuto::Auto;
        entry.set_computed(style);
    }
    {
        let mut entry = world
            .get_component_mut::<crate::components::UIComputedStyle>(text_entity)
            .unwrap();
        let mut style = entry.computed().clone();
        style.width = LengthPercentageAuto::Auto;
        style.height = LengthPercentageAuto::Auto;
        entry.set_computed(style);
    }

    let nodes = [root, text_entity];
    for node in nodes {
        let style = computed_to_taffy(&state.style(&world, node));
        let id = state.layout_tree.add_node(style, node);
        world
            .get_component_mut::<crate::components::UILayoutState>(node)
            .unwrap()
            .taffy_node = Some(id);
    }
    let parent_taffy = world
        .get::<crate::components::UILayoutState>(root)
        .unwrap()
        .taffy_node
        .unwrap();
    let child_taffy = world
        .get::<crate::components::UILayoutState>(text_entity)
        .unwrap()
        .taffy_node
        .unwrap();
    state.layout_tree.add_child(parent_taffy, child_taffy);
    state.mark_all_dirty(&mut world, DirtyFlags::all());
    state.needs_full_rebuild = false;
    state.reference_resolution = [960.0, 540.0];
    state.depth_test = false;

    world
        .get_resource_mut::<UIDocumentStore>()
        .unwrap()
        .insert(entity, state);
    (world, entity)
}

pub fn text_child_idx(world: &World, canvas_entity: acacia_core::Entity) -> acacia_core::Entity {
    let root = canvas(world, canvas_entity).root();
    world
        .get::<acacia_ecs::Children>(root)
        .expect("root has text child")
        .0[0]
}

pub fn scaled_overlay_state(reference_resolution: [f32; 2]) -> (World, MountedUIInstance) {
    let document = crate::test_support::document(
        r#"<style>#root { width: 100%; height: 100%; }</style><div id="root"></div>"#,
    );
    let mut world = World::new();
    let canvas_entity = world.spawn();
    let state = build_canvas_state_from_doc(
        &mut world,
        canvas_entity,
        &document,
        None,
        UICanvasBuildConfig {
            mode: crate::canvas::RenderMode::ScreenSpaceOverlay,
            scale_mode: CanvasScaleMode::ScaleWithScreenSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_layer: SortLayer::new(1),
            sort_order: SortOrder::new(0),
            target_camera: None,
            world_placement: None,
            reference_resolution,
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: false,
            face_camera: false,
            clock: acacia_core::ClockId::REAL,
        },
    );
    (world, state)
}
