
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
    let text_idx = dom.add_text(0, text);
    let children: Vec<Vec<u32>> = dom.nodes.iter().map(|node| node.children.clone()).collect();

    let mut state = MountedUiInstance::new(
        std::sync::Arc::new(crate::test_support::from_dom(dom, Vec::new())),
        None,
    );
    {
        let mut root = state.live_node_mut(0).unwrap();
        let style = &mut root.state_mut().computed_style;
        style.display = Display::Flex;
        style.flex_direction = acacia_ui_style::FlexDirection::Column;
        style.width = LengthPercentageAuto::Px(width);
        style.height = LengthPercentageAuto::Auto;
    }
    {
        let mut text = state.live_node_mut(text_idx).unwrap();
        let style = &mut text.state_mut().computed_style;
        style.width = LengthPercentageAuto::Auto;
        style.height = LengthPercentageAuto::Auto;
    }

    for i in 0..state.node_count() as u32 {
        let style = computed_to_taffy(state.style(i));
        let id = state.layout_tree.add_node(style, i);
        state.live_node_mut(i).unwrap().state_mut().taffy_node = Some(id);
    }
    for (i, own) in children.iter().enumerate() {
        let parent_taffy = state.view().live_node(i as u32).unwrap().state().taffy_node;
        for &child in own {
            let child_taffy = state.view().live_node(child).unwrap().state().taffy_node;
            if let (Some(p), Some(c)) = (parent_taffy, child_taffy) {
                state.layout_tree.add_child(p, c);
            }
        }
    }
    state.mark_all_dirty(DirtyFlags::all());
    state.needs_full_rebuild = false;
    state.reference_resolution = [960.0, 540.0];
    state.depth_test = false;

    let mut world = World::new();
    world.insert_resource(FontSystem::new());
    world.insert_resource(GlyphAtlas::new());
    world.insert_resource(UiDocumentStore::new());
    let entity = world.spawn();
    world
        .get_resource_mut::<UiDocumentStore>()
        .unwrap()
        .insert(entity, state);
    (world, entity)
}

pub fn text_child_idx() -> u32 {
    1
}

pub fn scaled_overlay_state(reference_resolution: [f32; 2]) -> MountedUiInstance {
    let document = crate::test_support::document(
        r#"<style>#root { width: 100%; height: 100%; }</style><div id="root"></div>"#,
    );
    build_canvas_state_from_doc(
        &document,
        None,
        UiCanvasBuildConfig {
            mode: crate::canvas::RenderMode::ScreenSpaceOverlay,
            scale_mode: CanvasScaleMode::ScaleWithScreenSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_layer: 1,
            sort_order: 0,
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
    )
}
