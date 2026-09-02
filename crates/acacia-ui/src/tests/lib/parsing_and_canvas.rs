use acacia_app::App;
use acacia_core::AssetId;
use acacia_loader::{AssetEvent, Handle};
use acacia_node::{NodeComponentRegistry, NodePlugin};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_paint::{
    UiDrawList, UiGpuBuffers, UiOverlayDrawList, UiScreenCameraAuthoringPreview,
    UiScreenCameraDrawList, UiWorldSpaceDrawList,
};
use acacia_ui_text::{FontSystem, GlyphAtlas};
use acacia_ui_style::{parse_stylesheet, StyleResolver};
use acacia_window::{WindowState, PRIMARY_WINDOW_ID};

use crate::canvas::{CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas};
use crate::canvas_state::{UiDocumentStore, UiFontAssets};
use crate::document::UIDocument;
use crate::runtime_document::UIDocumentLoader;
use crate::geometry_cache::NodeGeometry;
use crate::runtime_document::parse_html;
use crate::plugin::UiPlugin;
use crate::systems::{
    build_canvas_state_from_doc, ui_canvas_sync_system, ui_layout_system, ui_paint_system,
    ui_style_resolution_system, UICanvasBuildConfig,
};

#[test]
fn parse_simple_html() {
    let dom = parse_html(r#"<div id="a"><span class="b">hello</span></div>"#);

    // html5ever wraps content in html > head + body, so we look for our
    // elements within the generated structure.
    let div = dom.query_selector("#a").expect("should find div#a");
    let div_node = dom.node(div);
    assert_eq!(div_node.tag, "div");
    assert_eq!(div_node.id.as_deref(), Some("a"));

    let span = dom.query_selector(".b").expect("should find span.b");
    let span_node = dom.node(span);
    assert_eq!(span_node.tag, "span");
    assert!(span_node.classes.contains(&"b".to_string()));
    assert_eq!(dom.direct_text_content(span).as_deref(), Some("hello"));
}

#[test]
fn parse_preserves_sibling_elements() {
    let dom = parse_html(r#"<div id="a"></div><div id="b"></div>"#);
    let a = dom.query_selector("#a").expect("should find div#a");
    let b = dom.query_selector("#b").expect("should find div#b");

    assert_eq!(
        dom.node(a).parent,
        dom.node(b).parent,
        "adjacent elements should remain siblings"
    );
}

#[test]
fn parse_preserves_mixed_content_in_source_order() {
    let dom = parse_html(
        r#"<div id="mixed">before<span id="middle">middle</span>after</div>"#,
    );
    let mixed = dom.query_selector("#mixed").expect("mixed element");
    let middle = dom.query_selector("#middle").expect("middle element");
    let children = &dom.node(mixed).children;

    assert_eq!(children.len(), 3);
    assert_eq!(dom.node(children[0]).text(), Some("before"));
    assert_eq!(children[1], middle);
    assert!(dom.node(children[1]).is_element());
    assert_eq!(dom.node(children[2]).text(), Some("after"));
    assert_eq!(dom.element_children(mixed).collect::<Vec<_>>(), vec![middle]);
    assert!(dom.query_selector("").is_none(), "text nodes are not query results");
}

#[test]
fn structural_selectors_ignore_text_nodes_but_empty_observes_them() {
    let dom = parse_html(
        r#"<div id="mixed">before<span id="only"></span>after</div><div id="text-only">content</div>"#,
    );
    let only = dom.query_selector("#only").expect("only element child");
    let text_only = dom.query_selector("#text-only").expect("text-only element");
    let sheet = parse_stylesheet(
        "#only:first-child:last-child { opacity: 0.25; } #text-only:empty { opacity: 0.5; }",
    )
    .expect("valid stylesheet");

    let only_style = StyleResolver::resolve(&dom, only, None, std::slice::from_ref(&sheet));
    let text_only_style = StyleResolver::resolve(&dom, text_only, None, &[sheet]);

    assert_eq!(only_style.opacity, 0.25);
    assert_eq!(text_only_style.opacity, 1.0);
}

#[test]
fn parse_malformed_html() {
    let dom = parse_html("<div><span>unclosed");
    // html5ever recovers from malformed HTML gracefully
    let span = dom.query_selector("span");
    assert!(span.is_some(), "html5ever should recover and create span");
}

#[test]
fn query_selector_by_tag() {
    let dom = parse_html("<div><p>text</p></div>");
    let p = dom.query_selector("p");
    assert!(p.is_some());
    let p_node = dom.node(p.unwrap());
    assert_eq!(p_node.tag, "p");
}

#[test]
fn query_selector_by_id() {
    let dom = parse_html(r#"<div id="foo">test</div>"#);
    let found = dom.query_selector("#foo");
    assert!(found.is_some());
    assert_eq!(dom.node(found.unwrap()).tag, "div");
}

#[test]
fn query_selector_by_class() {
    let dom = parse_html(r#"<span class="bar baz">test</span>"#);
    let found = dom.query_selector(".bar");
    assert!(found.is_some());
    let found_baz = dom.query_selector(".baz");
    assert!(found_baz.is_some());
}

#[test]
fn query_selector_not_found() {
    let dom = parse_html("<div>hello</div>");
    assert!(dom.query_selector("#nonexistent").is_none());
    assert!(dom.query_selector(".nonexistent").is_none());
    assert!(dom.query_selector("button").is_none());
}

#[test]
fn css_extraction_from_style_tag() {
    use acacia_core::AssetId;
    use acacia_loader::loader::{AssetLoader, LoadContext};

    let html = r#"<html><head><style>.x { color: red; }</style></head><body><div class="x">test</div></body></html>"#;
    let loader = UIDocumentLoader;
    let mut ctx = LoadContext::new(AssetId::new());
    let doc = loader.load(html.as_bytes(), &mut ctx).unwrap();
    assert!(
        !doc.stylesheets.is_empty(),
        "should extract at least one stylesheet from <style> tag"
    );
    assert!(
        !doc.stylesheets[0].rules.is_empty(),
        "stylesheet should contain parsed rules"
    );
}

#[test]
fn document_loader_accepts_only_html_extension() {
    use acacia_loader::loader::AssetLoader;

    let loader = UIDocumentLoader;

    assert_eq!(loader.extensions(), &["html"]);
}

#[test]
fn plugin_registers_resources() {
    let mut app = App::new();
    app.add_plugin(UiPlugin);

    assert!(
        app.world.get_resource::<UiDocumentStore>().is_some(),
        "UiDocumentStore should be registered"
    );
    assert!(
        app.world.get_resource::<UiDrawList>().is_some(),
        "UiDrawList should be registered"
    );
    assert!(
        app.world.get_resource::<FontSystem>().is_some(),
        "FontSystem should be registered"
    );
    assert!(
        app.world.get_resource::<GlyphAtlas>().is_some(),
        "GlyphAtlas should be registered"
    );
    assert!(
        app.world.get_resource::<UiFontAssets>().is_some(),
        "UiFontAssets should be registered"
    );
    assert!(
        app.world.get_resource::<UiGpuBuffers>().is_some(),
        "UiGpuBuffers should be registered"
    );
}

#[test]
fn plugin_registers_ui_document_loader() {
    use acacia_loader::handle::HandleState;
    use acacia_loader::AssetServer;

    let mut app = App::new();
    app.add_plugin(UiPlugin);

    let server = app
        .world
        .get_resource::<AssetServer>()
        .expect("AssetServer should be inserted by UiPlugin");

    let html = b"<html><body><div id=\"a\">hi</div></body></html>";
    let id = AssetId::new();
    let handle = server.load_from_bytes::<UIDocument>(id, html);

    assert_eq!(
        handle.state(),
        HandleState::Loaded,
        "UIDocumentLoader should hydrate raw HTML bytes synchronously"
    );
    let doc = handle.get().expect("UIDocument should be available");
    assert!(
        doc.dom.query_selector("#a").is_some(),
        "loader output should expose the parsed DOM"
    );
}

#[test]
fn ui_layout_recomputes_when_screen_space_viewport_changes() {
    let document = crate::parse_ui_document(
        r#"<style>#root { width: 100%; height: 100%; }</style><div id="root"></div>"#,
    );
    let mut world = acacia_ecs::World::new();
    let entity = world.spawn();
    let mut store = UiDocumentStore::new();
    store.insert(
        entity,
        build_canvas_state_from_doc(
            &document,
            None,
            UICanvasBuildConfig {
                mode: RenderMode::ScreenSpaceOverlay,
                scale_mode: CanvasScaleMode::ConstantPixelSize,
                target_window: PRIMARY_WINDOW_ID,
                sort_order: 0,
                target_camera: None,
                world_placement: None,
                reference_resolution: [960.0, 540.0],
                screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
                match_width_or_height: 0.5,
                pixels_per_unit: 100.0,
                world_size: [1.0, 1.0],
                depth_test: false,
                face_camera: false,
            },
        ),
    );
    world.insert_resource(store);
    world.insert_resource(WindowState {
        width: 800,
        height: 600,
        scale_factor: 1.0,
        ..WindowState::default()
    });

    ui_layout_system(&mut world);
    {
        let store = world.resource::<UiDocumentStore>();
        let state = store.get(entity).expect("canvas should exist");
        assert_eq!(state.last_layout_size, Some([800.0, 600.0]));
    }
    {
        let state = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .expect("canvas should exist");
        state.geometry_cache.insert(0, NodeGeometry::default());
    }
    {
        let window = world.resource_mut::<WindowState>();
        window.width = 1024;
        window.height = 768;
        window.resized = true;
    }

    ui_layout_system(&mut world);

    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).expect("canvas should exist");
    assert_eq!(state.last_layout_size, Some([1024.0, 768.0]));
    assert!(
        state.geometry_cache.get(0).is_none(),
        "viewport resize should clear cached geometry"
    );
}

#[test]
fn scale_with_screen_size_uses_reference_resolution_for_same_aspect_viewport() {
    let document = crate::parse_ui_document(
        r#"<style>#root { width: 100%; height: 100%; }</style><div id="root"></div>"#,
    );
    let mut world = acacia_ecs::World::new();
    let entity = world.spawn();
    let mut store = UiDocumentStore::new();
    store.insert(
        entity,
        build_canvas_state_from_doc(
            &document,
            None,
            UICanvasBuildConfig {
                mode: RenderMode::ScreenSpaceOverlay,
                scale_mode: CanvasScaleMode::ScaleWithScreenSize,
                target_window: PRIMARY_WINDOW_ID,
                sort_order: 0,
                target_camera: None,
                world_placement: None,
                reference_resolution: [960.0, 448.0],
                screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
                match_width_or_height: 0.5,
                pixels_per_unit: 100.0,
                world_size: [1.0, 1.0],
                depth_test: false,
                face_camera: false,
            },
        ),
    );
    world.insert_resource(store);
    world.insert_resource(WindowState {
        width: 600,
        height: 280,
        scale_factor: 1.0,
        ..WindowState::default()
    });

    ui_layout_system(&mut world);

    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).expect("canvas should exist");
    let [width, height] = state.last_layout_size.expect("layout should run");
    assert!((width - 960.0).abs() < 0.001);
    assert!((height - 448.0).abs() < 0.001);
}

fn layout_size_for_screen_match_mode(
    screen_match_mode: CanvasScreenMatchMode,
    viewport_size: [u32; 2],
) -> [f32; 2] {
    let document = crate::parse_ui_document(
        r#"<style>#root { width: 100%; height: 100%; }</style><div id="root"></div>"#,
    );
    let mut world = acacia_ecs::World::new();
    let entity = world.spawn();
    let mut store = UiDocumentStore::new();
    store.insert(
        entity,
        build_canvas_state_from_doc(
            &document,
            None,
            UICanvasBuildConfig {
                mode: RenderMode::ScreenSpaceOverlay,
                scale_mode: CanvasScaleMode::ScaleWithScreenSize,
                target_window: PRIMARY_WINDOW_ID,
                sort_order: 0,
                target_camera: None,
                world_placement: None,
                reference_resolution: [960.0, 448.0],
                screen_match_mode,
                match_width_or_height: 0.5,
                pixels_per_unit: 100.0,
                world_size: [1.0, 1.0],
                depth_test: false,
                face_camera: false,
            },
        ),
    );
    world.insert_resource(store);
    world.insert_resource(WindowState {
        width: viewport_size[0],
        height: viewport_size[1],
        scale_factor: 1.0,
        ..WindowState::default()
    });

    ui_layout_system(&mut world);

    let size = world
        .resource::<UiDocumentStore>()
        .get(entity)
        .expect("canvas should exist")
        .last_layout_size
        .expect("layout should run");
    size
}

#[test]
fn scale_with_screen_size_expand_keeps_layout_area_at_least_reference() {
    let [width, height] =
        layout_size_for_screen_match_mode(CanvasScreenMatchMode::Expand, [1280, 448]);

    assert!((width - 1280.0).abs() < 0.001);
    assert!((height - 448.0).abs() < 0.001);
}

#[test]
fn scale_with_screen_size_shrink_keeps_layout_area_within_reference() {
    let [width, height] =
        layout_size_for_screen_match_mode(CanvasScreenMatchMode::Shrink, [1280, 448]);

    assert!((width - 960.0).abs() < 0.001);
    assert!((height - 336.0).abs() < 0.001);
}

#[test]
fn screen_space_camera_scaled_canvas_uses_full_target_without_authoring_rect() {
    let document = crate::parse_ui_document(
        r#"<style>#root { width: 100%; height: 100%; background-color: #00ff00; }</style><div id="root"></div>"#,
    );
    let mut world = acacia_ecs::World::new();
    let entity = world.spawn();
    let camera = world.spawn();
    let mut store = UiDocumentStore::new();
    store.insert(
        entity,
        build_canvas_state_from_doc(
            &document,
            None,
            UICanvasBuildConfig {
                mode: RenderMode::ScreenSpaceCamera,
                scale_mode: CanvasScaleMode::ScaleWithScreenSize,
                target_window: PRIMARY_WINDOW_ID,
                sort_order: 0,
                target_camera: Some(camera),
                world_placement: None,
                reference_resolution: [960.0, 448.0],
                screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
                match_width_or_height: 0.5,
                pixels_per_unit: 100.0,
                world_size: [1.0, 1.0],
                depth_test: false,
                face_camera: false,
            },
        ),
    );
    world.insert_resource(store);
    world.insert_resource(WindowState {
        width: 1280,
        height: 720,
        scale_factor: 1.0,
        ..WindowState::default()
    });
    world.insert_resource(UiDrawList::new());
    world.insert_resource(UiOverlayDrawList::new());
    world.insert_resource(UiScreenCameraDrawList::new());
    world.insert_resource(UiWorldSpaceDrawList::new());

    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    ui_paint_system(&mut world);

    let camera_entries = &world.resource::<UiScreenCameraDrawList>().entries;
    assert_eq!(camera_entries.len(), 1);
    assert_eq!(camera_entries[0].screen_rect, None);
    assert_eq!(camera_entries[0].target_camera, Some(camera));
}

#[test]
fn screen_space_overlay_scaled_canvas_uses_authoring_preview_rect() {
    let document = crate::parse_ui_document(
        r#"<style>#root { width: 100%; height: 100%; background-color: #00ff00; }</style><div id="root"></div>"#,
    );
    let mut world = acacia_ecs::World::new();
    let entity = world.spawn();
    let camera = world.spawn();
    let mut store = UiDocumentStore::new();
    store.insert(
        entity,
        build_canvas_state_from_doc(
            &document,
            None,
            UICanvasBuildConfig {
                mode: RenderMode::ScreenSpaceOverlay,
                scale_mode: CanvasScaleMode::ScaleWithScreenSize,
                target_window: PRIMARY_WINDOW_ID,
                sort_order: 0,
                target_camera: None,
                world_placement: None,
                reference_resolution: [960.0, 448.0],
                screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
                match_width_or_height: 0.5,
                pixels_per_unit: 100.0,
                world_size: [1.0, 1.0],
                depth_test: false,
                face_camera: false,
            },
        ),
    );
    world.insert_resource(store);
    world.insert_resource(WindowState {
        width: 1280,
        height: 720,
        scale_factor: 1.0,
        ..WindowState::default()
    });
    world.insert_resource(UiDrawList::new());
    world.insert_resource(UiOverlayDrawList::new());
    world.insert_resource(UiScreenCameraDrawList::new());
    world.insert_resource(UiWorldSpaceDrawList::new());
    let mut preview = UiScreenCameraAuthoringPreview::default();
    preview.set_main_target(camera, [120, 80, 600, 280], [1920, 896], 2.0);
    world.insert_resource(preview);

    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    ui_paint_system(&mut world);

    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).expect("canvas should exist");
    assert_eq!(state.last_layout_size, Some([960.0, 448.0]));

    let overlay_draw_list = world.resource::<UiOverlayDrawList>();
    let overlay_entries = &overlay_draw_list.entries;
    assert_eq!(overlay_entries.len(), 1);
    assert_eq!(overlay_entries[0].screen_rect, Some([120, 80, 600, 280]));
    assert_eq!(overlay_entries[0].layout_size, [960.0, 448.0]);
    assert_eq!(overlay_entries[0].target_camera, None);
}

#[test]
fn screen_space_camera_scaled_canvas_uses_authoring_preview_rect() {
    let document = crate::parse_ui_document(
        r#"<style>#root { width: 100%; height: 100%; background-color: #00ff00; }</style><div id="root"></div>"#,
    );
    let mut world = acacia_ecs::World::new();
    let entity = world.spawn();
    let camera = world.spawn();
    let mut store = UiDocumentStore::new();
    store.insert(
        entity,
        build_canvas_state_from_doc(
            &document,
            None,
            UICanvasBuildConfig {
                mode: RenderMode::ScreenSpaceCamera,
                scale_mode: CanvasScaleMode::ScaleWithScreenSize,
                target_window: PRIMARY_WINDOW_ID,
                sort_order: 0,
                target_camera: Some(camera),
                world_placement: None,
                reference_resolution: [960.0, 448.0],
                screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
                match_width_or_height: 0.5,
                pixels_per_unit: 100.0,
                world_size: [1.0, 1.0],
                depth_test: false,
                face_camera: false,
            },
        ),
    );
    world.insert_resource(store);
    world.insert_resource(WindowState {
        width: 600,
        height: 280,
        scale_factor: 1.0,
        ..WindowState::default()
    });
    world.insert_resource(UiDrawList::new());
    world.insert_resource(UiOverlayDrawList::new());
    world.insert_resource(UiScreenCameraDrawList::new());
    world.insert_resource(UiWorldSpaceDrawList::new());
    let mut preview = UiScreenCameraAuthoringPreview::default();
    preview.set_main_target(entity, [0, 0, 600, 280], [600, 280], 1.0);
    world.insert_resource(preview);

    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    ui_paint_system(&mut world);

    let camera_entries = &world.resource::<UiScreenCameraDrawList>().entries;
    assert_eq!(camera_entries.len(), 1);
    assert_eq!(camera_entries[0].screen_rect, Some([0, 0, 600, 280]));
    assert_eq!(camera_entries[0].target_camera, Some(camera));
}

#[test]
fn screen_space_camera_authoring_preview_layout_uses_target_size() {
    let document = crate::parse_ui_document(
        r#"<style>#root { width: 100%; height: 100%; background-color: #00ff00; }</style><div id="root"></div>"#,
    );
    let mut world = acacia_ecs::World::new();
    let entity = world.spawn();
    let camera = world.spawn();
    let mut store = UiDocumentStore::new();
    store.insert(
        entity,
        build_canvas_state_from_doc(
            &document,
            None,
            UICanvasBuildConfig {
                mode: RenderMode::ScreenSpaceCamera,
                scale_mode: CanvasScaleMode::ScaleWithScreenSize,
                target_window: PRIMARY_WINDOW_ID,
                sort_order: 0,
                target_camera: Some(camera),
                world_placement: None,
                reference_resolution: [960.0, 448.0],
                screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
                match_width_or_height: 0.5,
                pixels_per_unit: 100.0,
                world_size: [1.0, 1.0],
                depth_test: false,
                face_camera: false,
            },
        ),
    );
    world.insert_resource(store);
    world.insert_resource(WindowState {
        width: 1280,
        height: 720,
        scale_factor: 1.0,
        ..WindowState::default()
    });
    world.insert_resource(UiDrawList::new());
    world.insert_resource(UiOverlayDrawList::new());
    world.insert_resource(UiScreenCameraDrawList::new());
    world.insert_resource(UiWorldSpaceDrawList::new());
    let mut preview = UiScreenCameraAuthoringPreview::default();
    preview.set_main_target(camera, [120, 80, 600, 280], [1920, 896], 2.0);
    world.insert_resource(preview);

    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    ui_paint_system(&mut world);

    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).expect("canvas should exist");
    assert_eq!(state.last_layout_size, Some([960.0, 448.0]));

    let camera_draw_list = world.resource::<UiScreenCameraDrawList>();
    let camera_entries = &camera_draw_list.entries;
    assert_eq!(camera_entries.len(), 1);
    assert_eq!(camera_entries[0].screen_rect, Some([120, 80, 600, 280]));
    assert_eq!(camera_entries[0].layout_size, [960.0, 448.0]);
    assert_eq!(camera_entries[0].target_camera, Some(camera));
}
