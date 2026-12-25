use acacia_app::{App, SortLayer, SortOrder};
use acacia_core::AssetId;
use acacia_loader::{AssetEvent, Handle};
use acacia_node::{NodeAsset, NodeAssetLoader, NodeComponentRegistry, NodePlugin};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_paint::{
    UIDrawList, UIGpuBuffers, UIOverlayDrawList, UIScreenCameraAuthoringPreview,
    UIScreenCameraDrawList, UIWorldSpaceDrawList,
};
use acacia_ui_style::{MediaEnvironment, StyleContext, StyleResolver, parse_stylesheet};
use acacia_text::{FontSystem, GlyphAtlas};
use acacia_window::{PRIMARY_WINDOW_ID, WindowState};

use acacia_ui_mount::canvas::{CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas};
use acacia_ui_mount::canvas_state::UIFontAssets;
use acacia_ui_mount::geometry_cache::NodeGeometry;
use acacia_ui_mount::mounted::UIDocumentStore;
use crate::plugin::UIPlugin;
use {
    acacia_ui_mount::systems::canvas_sync::UICanvasBuildConfig,
    acacia_ui_mount::systems::canvas_sync::build_canvas_state_from_doc,
    acacia_ui_mount::systems::canvas_sync::ui_canvas_sync_system,
    acacia_ui_mount::systems::layout::ui_layout_system,
    acacia_ui_mount::systems::style::ui_style_resolution_system,
    acacia_ui_mount::systems::ui_frame_context_system,
    acacia_ui_draw::ui_paint_system,
};
use acacia_ui_core::UINodeDocument;

#[test]
fn document_exposes_ids_classes_and_text() {
    let dom = acacia_ui_mount::test_support::fixture_dom(&acacia_ui_mount::test_support::document(
        r#"<div id="a"><span class="b">hello</span></div>"#,
    ));

    // The compiled document is the authored body, so the authored elements
    // are the tree the runtime mounts.
    let div = dom.query_selector("#a").expect("should find div#a");
    let div_node = dom.node(div);
    assert_eq!(div_node.tag, "div");
    assert_eq!(div_node.id.as_deref(), Some("a"));

    let span = dom.query_selector(".b").expect("should find span.b");
    let span_node = dom.node(span);
    assert_eq!(span_node.tag, "span");
    assert!(span_node.classes.iter().any(|i| i == "b"));
    assert_eq!(dom.direct_text_content(span).as_deref(), Some("hello"));
}

#[test]
fn sibling_elements_stay_siblings() {
    let dom = acacia_ui_mount::test_support::fixture_dom(&acacia_ui_mount::test_support::document(
        r#"<div id="a"></div><div id="b"></div>"#,
    ));
    let a = dom.query_selector("#a").expect("should find div#a");
    let b = dom.query_selector("#b").expect("should find div#b");

    assert_eq!(
        dom.node(a).parent,
        dom.node(b).parent,
        "adjacent elements should remain siblings"
    );
}

#[test]
fn mixed_content_stays_in_source_order() {
    let dom = acacia_ui_mount::test_support::fixture_dom(&acacia_ui_mount::test_support::document(
        r#"<div id="mixed">before<span id="middle">middle</span>after</div>"#,
    ));
    let mixed = dom.query_selector("#mixed").expect("mixed element");
    let middle = dom.query_selector("#middle").expect("middle element");
    let children = &dom.node(mixed).children;

    assert_eq!(children.len(), 3);
    assert_eq!(dom.node(children[0]).text(), Some("before"));
    assert_eq!(children[1], middle);
    assert!(dom.node(children[1]).is_element());
    assert_eq!(dom.node(children[2]).text(), Some("after"));
    assert_eq!(
        dom.element_children(mixed).collect::<Vec<_>>(),
        vec![middle]
    );
    assert!(
        dom.query_selector("").is_none(),
        "text nodes are not query results"
    );
}

#[test]
fn structural_selectors_ignore_text_nodes_but_empty_observes_them() {
    let mut world = acacia_ecs::World::new();
    let canvas = world.spawn();
    let state = acacia_ui_mount::mounted::MountedUIInstance::mount(
        &mut world,
        canvas,
        std::sync::Arc::new(acacia_ui_mount::test_support::document(
            r#"<div id="mixed">before<span id="only"></span>after</div><div id="text-only">content</div>"#,
        )),
        None,
    );
    let views = acacia_ui_mount::UIWorldViews::new(&world);
    let view = views.tree(&state);
    let only = view.query_selector("#only").expect("only element child");
    let text_only = view.query_selector("#text-only").expect("text-only element");
    let sheet = parse_stylesheet(
        "#only:first-child:last-child { opacity: 0.25; } #text-only:empty { opacity: 0.5; }",
    )
    .expect("valid stylesheet");

    let only_style = StyleResolver::resolve(
        &view,
        only,
        None,
        std::slice::from_ref(&sheet),
        StyleContext::on(MediaEnvironment::default()),
    );
    let text_only_style = StyleResolver::resolve(
        &view,
        text_only,
        None,
        &[sheet],
        StyleContext::on(MediaEnvironment::default()),
    );

    assert_eq!(only_style.opacity, 0.25);
    assert_eq!(text_only_style.opacity, 1.0);
}

#[test]
fn empty_selector_respects_runtime_text_slots() {
    let mut world = acacia_ecs::World::new();
    let canvas = world.spawn();
    let mut state = acacia_ui_mount::mounted::MountedUIInstance::mount(
        &mut world,
        canvas,
        std::sync::Arc::new(acacia_ui_mount::test_support::document(
            r#"<!DOCTYPE html><html><body><div id="slot"></div></body></html>"#,
        )),
        None,
    );
    let slot = state.query_selector(&world, "#slot").expect("slot element");
    let sheet = parse_stylesheet("#slot:empty { opacity: 0.25; }").expect("valid stylesheet");

    let resolve_slot = |world: &acacia_ecs::World, state: &acacia_ui_mount::MountedUIInstance| {
        let views = acacia_ui_mount::UIWorldViews::new(world);
        StyleResolver::resolve(
            &views.tree(state),
            slot,
            None,
            std::slice::from_ref(&sheet),
            StyleContext::on(MediaEnvironment::default()),
        )
    };

    assert_eq!(resolve_slot(&world, &state).opacity, 0.25);
    assert_eq!(state.write_text_slot(&mut world, slot, "filled"), Ok(true));
    assert_eq!(resolve_slot(&world, &state).opacity, 1.0);
    assert_eq!(state.write_text_slot(&mut world, slot, ""), Ok(true));
    assert_eq!(resolve_slot(&world, &state).opacity, 0.25);
    assert!(state.set_runtime_text_slot(&mut world, slot, Some("runtime")));
    assert_eq!(resolve_slot(&world, &state).opacity, 1.0);
}

#[test]
fn query_selector_by_tag() {
    let dom = acacia_ui_mount::test_support::fixture_dom(&acacia_ui_mount::test_support::document("<div><p>text</p></div>"));
    let p = dom.query_selector("p");
    assert!(p.is_some());
    let p_node = dom.node(p.unwrap());
    assert_eq!(p_node.tag, "p");
}

#[test]
fn query_selector_by_id() {
    let dom = acacia_ui_mount::test_support::fixture_dom(&acacia_ui_mount::test_support::document(r#"<div id="foo">test</div>"#));
    let found = dom.query_selector("#foo");
    assert!(found.is_some());
    assert_eq!(dom.node(found.unwrap()).tag, "div");
}

#[test]
fn query_selector_by_class() {
    let dom = acacia_ui_mount::test_support::fixture_dom(&acacia_ui_mount::test_support::document(
        r#"<span class="bar baz">test</span>"#,
    ));
    let found = dom.query_selector(".bar");
    assert!(found.is_some());
    let found_baz = dom.query_selector(".baz");
    assert!(found_baz.is_some());
}

#[test]
fn query_selector_not_found() {
    let dom = acacia_ui_mount::test_support::fixture_dom(&acacia_ui_mount::test_support::document("<div>hello</div>"));
    assert!(dom.query_selector("#nonexistent").is_none());
    assert!(dom.query_selector(".nonexistent").is_none());
    assert!(dom.query_selector("button").is_none());
}

#[test]
fn css_extraction_from_style_tag() {
    use acacia_core::AssetId;
    use acacia_loader::loader::{AssetLoader, LoadContext};

    let bytes = acacia_ui_mount::test_support::compiled_bytes(
        r#"<!DOCTYPE html>
<html><head><style>.x { color: red; }</style></head><body><div class="x">test</div></body></html>"#,
    );
    let loader = NodeAssetLoader;
    let mut ctx = LoadContext::new(AssetId::new());
    let asset = loader.load(&bytes, &mut ctx).unwrap();
    let doc = UINodeDocument::from_node_asset(&asset).unwrap();
    assert!(
        !doc.styles.is_empty(),
        "should extract at least one stylesheet from <style> tag"
    );
    assert!(
        !doc.parse_inline_stylesheets().is_empty(),
        "stylesheet should contain parsed rules"
    );
}

#[test]
fn document_loader_accepts_node_extension() {
    use acacia_loader::loader::AssetLoader;

    let loader = NodeAssetLoader;

    assert_eq!(loader.extensions(), &["acacia"]);
}

#[test]
fn plugin_registers_resources() {
    let mut app = App::new();
    app.add_plugin(UIPlugin);

    assert!(
        app.world.get_resource::<UIDocumentStore>().is_some(),
        "UIDocumentStore should be registered"
    );
    assert!(
        app.world.get_resource::<UIDrawList>().is_some(),
        "UIDrawList should be registered"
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
        app.world.get_resource::<UIFontAssets>().is_some(),
        "UIFontAssets should be registered"
    );
    assert!(
        app.world.get_resource::<UIGpuBuffers>().is_some(),
        "UIGpuBuffers should be registered"
    );
}

#[test]
fn plugin_registers_ui_document_loader() {
    use acacia_loader::AssetServer;
    use acacia_core::AssetState;

    let mut app = App::new();
    app.add_plugin(UIPlugin);

    let server = app
        .world
        .get_resource::<AssetServer>()
        .expect("AssetServer should be inserted by UIPlugin");

    let bytes = acacia_ui_mount::test_support::compiled_bytes(r#"<!DOCTYPE html>
<html><body><div id="a">hi</div></body></html>"#);
    let id = AssetId::new();
    let handle = server.load_from_bytes::<NodeAsset>(id, &bytes);

    assert_eq!(
        handle.state(),
        AssetState::Loaded,
        "NodeAssetLoader should hydrate compiled UI node document bytes synchronously"
    );
    let doc = handle
        .get()
        .expect("NodeAsset should be available");
    assert!(
        acacia_ui_mount::test_support::fixture_dom(&doc)
            .query_selector("#a")
            .is_some(),
        "loader output should expose the parsed DOM"
    );
}
