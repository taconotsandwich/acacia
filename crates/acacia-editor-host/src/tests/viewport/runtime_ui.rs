use super::*;

#[cfg(feature = "editor-package-acacia-ui")]
use acacia_editor::play::{
    PlayUiDocumentSnapshot, PlayUiNodeKind, PlayUiNodeSnapshot, PlayUiPseudoState,
};

// --- 2D sprite/tilemap picking -----------------------------------------

/// Loaded `TextureAtlas` handle. Picking never touches the atlas, but
/// sprites need their `atlas` field resolvable for the render-parity skip
/// check to pass, and tilesets carry one too.
pub(super) fn loaded_atlas_2d() -> Handle<acacia_render2d::TextureAtlas> {
    let atlas = acacia_render2d::TextureAtlas {
        width: 256,
        height: 256,
        ..Default::default()
    };
    let h = Handle::<acacia_render2d::TextureAtlas>::new(AssetId::new());
    h.set_loading();
    h.set_loaded(atlas);
    h
}

/// Loaded sprite handle: a `size_px` × `size_px` rect at the given `ppu`
/// and `pivot`. Built directly (no importer / import cache), the same way
/// `acacia-render2d`'s render tests do.
pub(super) fn loaded_sprite_2d(
    size_px: f32,
    ppu: f32,
    pivot: Vec2,
) -> Handle<acacia_render2d::Sprite> {
    let sprite = acacia_render2d::Sprite::from_atlas(
        loaded_atlas_2d(),
        acacia_render2d::Rect2::new(Vec2::ZERO, Vec2::splat(size_px)),
        pivot,
        ppu,
    );
    let h = Handle::<acacia_render2d::Sprite>::new(AssetId::new());
    h.set_loading();
    h.set_loaded(sprite);
    h
}

/// Unloaded sprite handle: never resolves, so picking must skip it.
pub(super) fn unloaded_sprite_2d() -> Handle<acacia_render2d::Sprite> {
    Handle::<acacia_render2d::Sprite>::new(AssetId::new())
}

/// Spawn a sprite node and register it for picking. Returns the node id.
pub(super) fn spawn_sprite_node(
    r: &mut ViewportRenderer,
    id: &str,
    position: Vec2,
    renderer: acacia_render2d::SpriteRenderer,
) -> Entity {
    let entity = r.app.world.spawn();
    r.app.world.add_component(
        entity,
        GlobalTransform2D {
            position,
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );
    r.app.world.add_component(entity, renderer);
    r.entity_to_node.insert(entity, id.to_string());
    entity
}

/// Loaded tileset handle with the given pixel tile size. Tile defs are
/// irrelevant to whole-layer picking, so the list is empty.
#[cfg(feature = "editor-package-acacia-tilemap")]
pub(super) fn loaded_tileset_2d(tile_size: glam::UVec2) -> Handle<acacia_tilemap::Tileset> {
    let tileset = acacia_tilemap::Tileset {
        atlas: loaded_atlas_2d(),
        tile_size,
        tiles: Vec::new(),
    };
    let h = Handle::<acacia_tilemap::Tileset>::new(AssetId::new());
    h.set_loading();
    h.set_loaded(tileset);
    h
}
pub(super) fn world_space_canvas(
    placement: Entity,
    world_size: [f32; 2],
    sort_order: i32,
) -> acacia_ui::UICanvas {
    acacia_ui::UICanvas {
        document: Handle::<acacia_ui::UIDocument>::new(AssetId::new()),
        mode: acacia_ui::RenderMode::WorldSpace,
        scale_mode: acacia_ui::CanvasScaleMode::ConstantPixelSize,
        target_window: acacia_window::WindowId::PRIMARY,
        sort_order,
        target_camera: None,
        world_placement: Some(placement),
        reference_resolution: [1280.0, 720.0],
        screen_match_mode: acacia_ui::CanvasScreenMatchMode::MatchWidthOrHeight,
        match_width_or_height: 0.0,
        pixels_per_unit: 100.0,
        world_size,
        depth_test: false,
        face_camera: false,
    }
}

pub(super) fn screen_space_canvas(document: Handle<acacia_ui::UIDocument>) -> acacia_ui::UICanvas {
    acacia_ui::UICanvas {
        document,
        mode: acacia_ui::RenderMode::ScreenSpaceOverlay,
        scale_mode: acacia_ui::CanvasScaleMode::ScaleWithScreenSize,
        target_window: acacia_window::WindowId::PRIMARY,
        sort_order: 0,
        target_camera: None,
        world_placement: None,
        reference_resolution: [960.0, 540.0],
        screen_match_mode: acacia_ui::CanvasScreenMatchMode::MatchWidthOrHeight,
        match_width_or_height: 0.5,
        pixels_per_unit: 100.0,
        world_size: [1.0, 1.0],
        depth_test: false,
        face_camera: false,
    }
}

#[cfg(feature = "editor-package-acacia-ui")]
fn play_ui_canvas_snapshot(node_id: Uuid, document: acacia_ui::UIDocument) -> PlayUiCanvasSnapshot {
    PlayUiCanvasSnapshot {
        node_id,
        document: PlayUiDocumentSnapshot {
            root: document.dom.root,
            nodes: document
                .dom
                .nodes
                .into_iter()
                .map(|node| {
                    let kind = if node.is_element() {
                        PlayUiNodeKind::Element
                    } else {
                        PlayUiNodeKind::Text
                    };
                    let text_content = node.text().map(str::to_owned);
                    PlayUiNodeSnapshot {
                        kind,
                        tag: node.tag,
                        id: node.id,
                        classes: node.classes,
                        attributes: node.attributes,
                        text_content,
                        children: node.children,
                        pseudo_state: PlayUiPseudoState {
                            hovered: node.pseudo_state.contains(acacia_ui::PseudoState::HOVER),
                            active: node.pseudo_state.contains(acacia_ui::PseudoState::ACTIVE),
                            focused: node.pseudo_state.contains(acacia_ui::PseudoState::FOCUS),
                        },
                        scroll_offset: node.scroll_offset,
                    }
                })
                .collect(),
        },
    }
}

#[cfg(feature = "editor-package-acacia-ui")]
#[test]
fn runtime_ui_snapshots_replace_renderer_canvas_dom() {
    let mut renderer = ViewportRenderer::new(160, 90);
    let node_id = Uuid::new_v4();
    let entity = renderer.app.world.spawn();
    let authored_doc =
        acacia_ui::parse_ui_document(r#"<html><body><div id="play">old</div></body></html>"#);
    let handle = Handle::<acacia_ui::UIDocument>::new(AssetId::new());
    handle.set_loading();
    handle.set_loaded(authored_doc);
    renderer
        .app
        .world
        .add_component(entity, screen_space_canvas(handle));
    renderer.entity_to_node.insert(entity, node_id.to_string());

    acacia_ui::systems::ui_canvas_sync_system(&mut renderer.app.world);

    let mut document =
        acacia_ui::parse_ui_document(r#"<html><body><div id="play">new</div></body></html>"#);
    let play = document
        .dom
        .nodes
        .iter_mut()
        .find(|node| node.id.as_deref() == Some("play"))
        .expect("play node");
    play.attributes
        .push(("style:display".to_string(), "none".to_string()));

    renderer
        .apply_runtime_ui_snapshots(&[play_ui_canvas_snapshot(node_id, document)])
        .expect("runtime UI snapshot applies");

    let store = renderer
        .app
        .world
        .get_resource::<acacia_ui::UiDocumentStore>()
        .expect("UI document store");
    let state = store.get(entity).expect("mounted canvas");
    let play = state
        .dom
        .nodes
        .iter()
        .position(|node| node.id.as_deref() == Some("play"))
        .expect("play node");
    assert_eq!(
        state.dom.direct_text_content(play as u32).as_deref(),
        Some("new")
    );
    assert!(state
        .dom
        .node(play as u32)
        .attributes
        .iter()
        .any(|(name, value)| name == "style:display" && value == "none"));
}

#[cfg(feature = "editor-package-acacia-ui")]
#[test]
fn runtime_snapshot_applies_transform_and_runtime_ui_document_together() {
    let mut renderer = ViewportRenderer::new(160, 90);
    let node_id = Uuid::new_v4();
    let entity = renderer.app.world.spawn();
    renderer.app.world.assign_specific_id(entity, node_id);
    renderer.world_entities.push(entity);
    renderer.entity_to_node.insert(entity, node_id.to_string());
    renderer
        .app
        .world
        .add_component(entity, LocalTransform2D::identity());

    let authored_doc = acacia_ui::parse_ui_document(
        r#"<html><body><div id="state">static edit document</div></body></html>"#,
    );
    let handle = Handle::<acacia_ui::UIDocument>::new(AssetId::new());
    handle.set_loading();
    handle.set_loaded(authored_doc);
    renderer
        .app
        .world
        .add_component(entity, screen_space_canvas(handle));
    acacia_ui::systems::ui_canvas_sync_system(&mut renderer.app.world);

    let live = test_world(vec![node_2d(node_id, [12.0, 34.0])]);
    let runtime_doc = acacia_ui::parse_ui_document(
        r#"<html><body><div id="state">runtime composed document</div></body></html>"#,
    );

    renderer
        .apply_runtime_snapshot(&live, &[play_ui_canvas_snapshot(node_id, runtime_doc)])
        .expect("runtime snapshot applies");

    let transform = renderer
        .app
        .world
        .get_component::<LocalTransform2D>(entity)
        .expect("runtime transform");
    assert_eq!(transform.position, Vec2::new(12.0, 34.0));

    let store = renderer
        .app
        .world
        .get_resource::<acacia_ui::UiDocumentStore>()
        .expect("UI document store");
    let state = store.get(entity).expect("mounted canvas");
    let node = state
        .dom
        .nodes
        .iter()
        .position(|node| node.id.as_deref() == Some("state"))
        .expect("state node");
    assert_eq!(
        state.dom.direct_text_content(node as u32).as_deref(),
        Some("runtime composed document")
    );
}

// --- Preview click-to-select hit-test -------------------------------------
// A click in the rendered UIDocument Asset Preview resolves to the authored
// element's `data-acacia-id`. The click point is DERIVED from the computed
// layout tree (never hardcoded pixels): each element's absolute canvas rect is
// accumulated from taffy origins exactly as the runtime hit-test walks them,
// and its centre is normalized by the canvas layout size -- the same
// scale-invariant [0,1] fraction the panel emits. The two fixture elements are
// absolutely positioned into disjoint rects so each centre unambiguously hits
// one element.

#[cfg(feature = "editor-package-acacia-ui")]
pub(super) const PREVIEW_PICK_FIXTURE: &str = concat!(
    "<html><body>",
    "<div data-acacia-id=\"alpha\" ",
    "style=\"position: absolute; left: 12px; top: 16px; width: 80px; height: 48px;\"></div>",
    "<div data-acacia-id=\"beta\" ",
    "style=\"position: absolute; left: 12px; top: 96px; width: 80px; height: 48px;\"></div>",
    "</body></html>"
);

#[cfg(feature = "editor-package-acacia-ui")]
pub(super) fn loaded_ui_document(source: &str) -> Handle<acacia_ui::UIDocument> {
    let document = acacia_ui::parse_ui_document(source);
    let handle = Handle::<acacia_ui::UIDocument>::new(AssetId::new());
    handle.set_loading();
    handle.set_loaded(document);
    handle
}

#[cfg(feature = "editor-package-acacia-ui")]
pub(super) fn screen_camera_canvas(
    document: Handle<acacia_ui::UIDocument>,
    camera: acacia_core::Entity,
) -> acacia_ui::UICanvas {
    acacia_ui::UICanvas {
        document,
        mode: acacia_ui::RenderMode::ScreenSpaceCamera,
        scale_mode: acacia_ui::CanvasScaleMode::ScaleWithScreenSize,
        target_window: acacia_window::WindowId::PRIMARY,
        sort_order: 0,
        target_camera: Some(camera),
        world_placement: None,
        reference_resolution: [960.0, 540.0],
        screen_match_mode: acacia_ui::CanvasScreenMatchMode::MatchWidthOrHeight,
        match_width_or_height: 0.5,
        pixels_per_unit: 100.0,
        world_size: [1.0, 1.0],
        depth_test: false,
        face_camera: false,
    }
}

/// Drive the UI subsystems that the real preview render ticks each frame, in the
/// plugin's schedule order, so the canvas mounts, styles resolve, and taffy runs
/// against the preview window -- leaving a computed layout the hit-test can read.
#[cfg(feature = "editor-package-acacia-ui")]
pub(super) fn drive_preview_ui_systems(renderer: &mut ViewportRenderer) {
    acacia_ui::systems::ui_canvas_sync_system(&mut renderer.app.world);
    acacia_ui::systems::ui_style_resolution_system(&mut renderer.app.world);
    acacia_ui::systems::ui_frame_context_system(&mut renderer.app.world);
    acacia_ui::systems::ui_layout_system(&mut renderer.app.world);
}

#[cfg(feature = "editor-package-acacia-ui")]
pub(super) fn preview_canvas_state(
    renderer: &ViewportRenderer,
    entity: acacia_core::Entity,
) -> acacia_ecs::Borrow<'_, acacia_ui::UICanvasState> {
    let store = renderer
        .app
        .world
        .get_resource::<acacia_ui::UiDocumentStore>()
        .expect("UI document store");
    acacia_ecs::Borrow::map(store, |store| {
        store.get(entity).expect("mounted preview canvas")
    })
}

#[cfg(feature = "editor-package-acacia-ui")]
pub(super) fn preview_dom_index(state: &acacia_ui::UICanvasState, acacia_id: &str) -> u32 {
    state
        .dom
        .nodes
        .iter()
        .position(|node| {
            node.attributes
                .iter()
                .any(|(name, value)| name == "data-acacia-id" && value == acacia_id)
        })
        .expect("element present in preview DOM") as u32
}

/// Normalized centre of an element's computed rect, in the same [0,1] texture
/// space the panel produces. The absolute rect is accumulated from taffy origins
/// root -> element (matching `hit_test_node`), then divided by the canvas layout
/// size; for both overlay and full-window screen-camera previews this equals the
/// fraction of the preview window the panel maps a click to.
#[cfg(feature = "editor-package-acacia-ui")]
pub(super) fn preview_normalized_center(
    state: &acacia_ui::UICanvasState,
    acacia_id: &str,
) -> [f32; 2] {
    let dom_index = preview_dom_index(state, acacia_id);
    let mut path = Vec::new();
    let mut cursor = Some(dom_index);
    while let Some(idx) = cursor {
        path.push(idx);
        cursor = state.dom.nodes[idx as usize].parent;
    }
    let (mut x, mut y, mut w, mut h) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for &idx in path.iter().rev() {
        if let Some(taffy_id) = state.dom.nodes[idx as usize].taffy_node {
            let layout = state.layout_tree.layout(taffy_id);
            x += layout.x;
            y += layout.y;
            w = layout.width;
            h = layout.height;
        }
    }
    let [layout_w, layout_h] = state.last_layout_size.expect("layout size computed");
    [(x + w / 2.0) / layout_w, (y + h / 2.0) / layout_h]
}
