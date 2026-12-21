use std::sync::{Arc, Mutex};

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_loader::AssetServer;
use acacia_ui_api::motion::{UIKeyframeTrackInput, UIMotionHost, UIMotionPort, UITransitionCandidate};
use acacia_ui_api::{UICollectionFieldId, UICollectionId, UIElementId};
use acacia_ui_style::LengthPercentageAuto;
use tracing::field::{Field, Visit};
use tracing::subscriber::set_default;
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context, SubscriberExt};

use crate::css_loader::CascadingStyleSheets;
use crate::ecs_dom::UIWorldViews;
use crate::mounted::{MountedUIInstance, UICollectionRecord, UIDocumentStore, UIHandleRefusal, UISelectionKey};
use crate::systems::UIFontAssets;
use crate::systems::layout::ui_layout_system;
use crate::systems::popup::ui_popup_state_system;
use crate::systems::style::{ui_css_restyle_system, ui_style_resolution_system};
use crate::systems::text::{ui_font_asset_sync_system, ui_text_shaping_system};
use crate::systems::{replace_canvas_state_document, ui_frame_context_system};
use crate::test_support::systems::{canvas, input_canvas, node_index, with_canvas_mut};
use crate::test_support::{Work, take};
use crate::{UIBindingValue, replace_presentation_collection, try_presentation_focus};

#[derive(Default)]
struct WarningBuffer {
    messages: Arc<Mutex<Vec<String>>>,
}

struct MessageVisitor {
    text: String,
}

impl Visit for MessageVisitor {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.text = format!("{value:?}");
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.text = value.to_owned();
        }
    }
}

struct CssWarnLayer {
    messages: Arc<Mutex<Vec<String>>>,
}

impl<S: Subscriber> Layer<S> for CssWarnLayer {
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        let meta = event.metadata();
        if *meta.level() <= Level::WARN && meta.target() == "acacia_ui::css" {
            let mut visitor = MessageVisitor { text: String::new() };
            event.record(&mut visitor);
            self.messages.lock().unwrap().push(visitor.text);
        }
    }
}

fn capture_css_warnings<R>(run: impl FnOnce() -> R) -> (R, Vec<String>) {
    let buffer = WarningBuffer::default();
    let layer = CssWarnLayer {
        messages: Arc::clone(&buffer.messages),
    };
    let subscriber = tracing_subscriber::registry().with(layer);
    let _guard = set_default(subscriber);
    let result = run();
    let warnings = buffer.messages.lock().unwrap().clone();
    (result, warnings)
}

fn collection() -> UICollectionId {
    UICollectionId::from_name("items")
}

fn key(id: i64) -> UISelectionKey {
    UISelectionKey::Integer(id)
}

fn settle(world: &mut World) {
    ui_frame_context_system(world);
    ui_popup_state_system(world);
    ui_style_resolution_system(world);
    ui_layout_system(world);
    ui_text_shaping_system(world);
}

fn despawned_work(work: &[Work], despawned: &[Entity]) -> Vec<Work> {
    work.iter()
        .copied()
        .filter(|event| match *event {
            Work::Style(idx)
            | Work::Layout(idx)
            | Work::LayoutNode(idx)
            | Work::Children(idx)
            | Work::Shape(idx)
            | Work::InlineKey(idx)
            | Work::Placement(idx)
            | Work::StructuralProbe(idx) => despawned.contains(&idx),
            Work::Structure(_) | Work::Scaffold => false,
        })
        .collect()
}

#[test]
fn themed_collection_shrink_stay_grow_isolates_despawned_items_and_applies_new_theme() {
    let markup = concat!(
        "<!DOCTYPE html><html><head><style>",
        "html { --row-width: 80px; --row-color: #112233; }",
        "@media (prefers-color-scheme: dark) { html { --row-width: 140px; --row-color: #ddeeff; } }",
        "html, body { margin: 0; width: 400px; height: 300px; }",
        ".row { width: var(--row-width); height: 24px; color: var(--row-color); }",
        ".row.broken { width: var(--does-not-exist); }",
        "</style><template name=\"row\">",
        "<div id=\"row\" class=\"row\" acacia-item-key=\"$key\" acacia-bind-text=\"$item.label\"></div>",
        "</template></head><body>",
        "<div id=\"list\" acacia-items=\"items\" acacia-item-template=\"row\"></div>",
        "</body></html>",
    );
    let label = UICollectionFieldId::from_name("label");
    let make =
        |id: i64, text: &str| UICollectionRecord::new(key(id), vec![(label, UIBindingValue::text(text.to_owned()))]);

    let (mut world, entity) = input_canvas(markup, 400, 300);
    let base_nodes = canvas(&world, entity).node_count(&world);
    with_canvas_mut(&mut world, entity, |world, state| {
        replace_presentation_collection(
            world,
            state,
            collection(),
            vec![make(1, "one"), make(2, "two"), make(3, "three"), make(4, "four")],
        )
        .unwrap();
    });
    let (_, initial_warnings) = capture_css_warnings(|| settle(&mut world));
    assert!(
        initial_warnings.is_empty(),
        "initial mount should emit no warnings: {initial_warnings:?}"
    );

    let list_id = canvas(&world, entity).element_handle(&world, "list").unwrap();
    let list_entity = canvas(&world, entity).resolve(&world, list_id).unwrap();
    let old_handles: Vec<UIElementId> = (1..=4)
        .map(|id| {
            canvas(&world, entity)
                .collection_item_handle(&world, list_id, &key(id), "row")
                .unwrap()
        })
        .collect();
    let row_entities: Vec<Entity> = old_handles
        .iter()
        .map(|&id| canvas(&world, entity).resolve(&world, id).unwrap())
        .collect();
    let light_color = canvas(&world, entity).style(&world, row_entities[0]).color;
    assert_eq!(canvas(&world, entity).node_count(&world), base_nodes + 4);
    for &row in &row_entities {
        assert!(world.is_alive(row));
        assert_eq!(
            canvas(&world, entity).style(&world, row).width,
            LengthPercentageAuto::Px(80.0)
        );
        assert_eq!(canvas(&world, entity).style(&world, row).color, light_color);
    }

    // Shrink from 4 rows to 1: rows 2..=4 are despawned.
    take();
    let (_, shrink_warnings) = capture_css_warnings(|| {
        with_canvas_mut(&mut world, entity, |world, state| {
            replace_presentation_collection(world, state, collection(), vec![make(1, "one")]).unwrap();
        });
        settle(&mut world);
    });
    let shrink_work = take();
    let despawned = &row_entities[1..];
    assert!(
        shrink_warnings.is_empty(),
        "removing rows must not trigger unresolved var() warnings: {shrink_warnings:?}"
    );
    assert!(
        despawned_work(&shrink_work, despawned).is_empty(),
        "despawned items must receive zero work on shrink: {:?}",
        despawned_work(&shrink_work, despawned),
    );
    assert!(
        !shrink_work.contains(&Work::Scaffold),
        "steady-state collection shrink must not rebuild the layout scaffold"
    );
    {
        let state = canvas(&world, entity);
        let views = UIWorldViews::new(&world);
        let view = views.tree(&state);
        assert_eq!(state.collections.projection(0).unwrap().mounted.len(), 1);
        assert_eq!(view.element_children(list_entity).count(), 1);
        assert_eq!(state.node_count(&world), base_nodes + 1);
        for (&row, &old_id) in despawned.iter().zip(&old_handles[1..]) {
            assert!(!world.is_alive(row), "removed row entity {row:?} must be despawned");
            assert!(world.is_stale_entity(row), "removed row entity {row:?} must be stale");
            assert!(!view.is_live(row), "despawned row {row:?} is not live in tree view");
            assert_eq!(state.resolve(&world, old_id), Err(UIHandleRefusal::Stale));
            assert!(state.shaped_text(&world, row).is_none());
            assert!(state.shaped_text_key(&world, row).is_none());
            assert!(!state.inline_layout.contexts.contains_key(&row));
            assert!(state.measure_cache.keys().all(|key| key.entity != row));
        }
    }

    // Stay shrunk across a theme switch (light -> dark): zero style visits or warnings on despawned items.
    take();
    let (_, theme_warnings) = capture_css_warnings(|| {
        world.resource_mut::<acacia_window::WindowState>().theme = acacia_window::WindowTheme::Dark;
        settle(&mut world);
    });
    let theme_work = take();
    assert!(
        theme_warnings.is_empty(),
        "theme change after shrink must not emit warnings: {theme_warnings:?}"
    );
    assert!(
        despawned_work(&theme_work, despawned).is_empty(),
        "theme change must do zero work on despawned items: {:?}",
        despawned_work(&theme_work, despawned),
    );
    let dark_color = canvas(&world, entity).style(&world, row_entities[0]).color;
    assert_ne!(dark_color, light_color);
    assert_eq!(
        canvas(&world, entity).style(&world, row_entities[0]).width,
        LengthPercentageAuto::Px(140.0),
    );

    // Grow back to 4 rows: new items spawn fresh live entities under the view and adopt the dark theme cleanly.
    take();
    let (_, grow_warnings) = capture_css_warnings(|| {
        with_canvas_mut(&mut world, entity, |world, state| {
            replace_presentation_collection(
                world,
                state,
                collection(),
                vec![make(1, "one"), make(10, "ten"), make(11, "eleven"), make(12, "twelve")],
            )
            .unwrap();
        });
        settle(&mut world);
    });
    let grow_work = take();
    assert!(
        grow_warnings.is_empty(),
        "growing rows under the new theme must not warn: {grow_warnings:?}"
    );
    assert!(
        !grow_work.contains(&Work::Scaffold),
        "steady-state collection grow must not rebuild the layout scaffold"
    );
    {
        let state = canvas(&world, entity);
        let views = UIWorldViews::new(&world);
        let view = views.tree(&state);
        assert_eq!(state.collections.projection(0).unwrap().mounted.len(), 4);
        assert_eq!(view.element_children(list_entity).count(), 4);
        assert_eq!(state.node_count(&world), base_nodes + 4);
        for &old_id in &old_handles[1..] {
            assert_eq!(state.resolve(&world, old_id), Err(UIHandleRefusal::Stale));
        }
        for id in [10, 11, 12] {
            let handle = state.collection_item_handle(&world, list_id, &key(id), "row").unwrap();
            let row = state.resolve(&world, handle).unwrap();
            assert!(world.is_alive(row));
            assert!(!despawned.contains(&row), "new row {id} spawns a fresh live entity");
            assert_eq!(view.parent(row), Some(list_entity));
            assert_eq!(state.style(&world, row).width, LengthPercentageAuto::Px(140.0));
            assert_eq!(state.style(&world, row).color, dark_color);
        }
    }

    // Live positive control: an invalid var() declaration on a live mounted row DOES warn.
    let (_, positive_warnings) = capture_css_warnings(|| {
        with_canvas_mut(&mut world, entity, |world, state| {
            state.write_class_slot(world, row_entities[0], "broken", true);
        });
        settle(&mut world);
    });
    assert!(
        !positive_warnings.is_empty(),
        "live positive control must record a real unresolved var() warning"
    );
}

#[test]
fn despawned_items_are_isolated_from_resize_popups_tooltips_focus_fonts_and_stylesheet_reload() {
    let markup = concat!(
        "<!DOCTYPE html><html><head><style>",
        "html, body { margin: 0; width: 100%; height: 100%; }",
        "#list { container-type: inline-size; width: 100%; height: 100%; }",
        ".row { display: flex; width: 10vw; height: 24px; }",
        ".row::before { content: \"tag\"; }",
        "@container (min-width: 500px) { .row { height: 40px; } }",
        "</style><template name=\"row\">",
        "<div id=\"row\" class=\"row\" tabindex=\"0\" title=\"Row hint\" acacia-item-key=\"$key\">",
        "<span id=\"label\" acacia-bind-text=\"$item.label\"></span>",
        "<div id=\"pop\" popover=\"auto\" open=\"true\">Popup</div>",
        "</div></template></head><body>",
        "<div id=\"list\" acacia-items=\"items\" acacia-item-template=\"row\"></div>",
        "</body></html>",
    );
    let label = UICollectionFieldId::from_name("label");
    let make =
        |id: i64, text: &str| UICollectionRecord::new(key(id), vec![(label, UIBindingValue::text(text.to_owned()))]);

    let (mut world, entity) = input_canvas(markup, 400, 300);
    with_canvas_mut(&mut world, entity, |world, state| {
        replace_presentation_collection(world, state, collection(), vec![make(1, "keep"), make(2, "drop")]).unwrap();
    });
    settle(&mut world);

    let list_id = canvas(&world, entity).element_handle(&world, "list").unwrap();
    let row2_id = canvas(&world, entity)
        .collection_item_handle(&world, list_id, &key(2), "row")
        .unwrap();
    let pop2_id = canvas(&world, entity)
        .collection_item_handle(&world, list_id, &key(2), "pop")
        .unwrap();
    let row2 = canvas(&world, entity).resolve(&world, row2_id).unwrap();
    let pop2 = canvas(&world, entity).resolve(&world, pop2_id).unwrap();
    let hint2 = canvas(&world, entity)
        .tooltip_node(&world, row2)
        .expect("row with title creates a tooltip hint");
    with_canvas_mut(&mut world, entity, |world, state| {
        assert_eq!(try_presentation_focus(world, state, None, entity, row2_id), Ok(true));
    });
    assert_eq!(canvas(&world, entity).focused_node, Some(row2));
    assert!(canvas(&world, entity).popups.is_open(pop2));
    assert!(
        canvas(&world, entity)
            .generated
            .get(row2, acacia_ui_style::PseudoElement::Before)
            .is_some()
    );

    // Remove row 2: popup, tooltip hint, generated box, and focus are all cleaned up.
    with_canvas_mut(&mut world, entity, |world, state| {
        replace_presentation_collection(world, state, collection(), vec![make(1, "keep")]).unwrap();
    });
    settle(&mut world);
    let despawned_entities = [row2, pop2, hint2];
    {
        let state = canvas(&world, entity);
        let views = UIWorldViews::new(&world);
        let view = views.tree(&state);
        assert!(state.focused_node.is_none(), "focus must leave a despawned item");
        assert!(
            !state.popups.is_open(pop2),
            "authored open popup in despawned row must stay closed"
        );
        for &ent in &despawned_entities {
            assert!(
                !world.is_alive(ent),
                "despawned item entity {ent:?} must not stay alive"
            );
            assert!(
                world.is_stale_entity(ent),
                "despawned item entity {ent:?} must be stale"
            );
            assert!(!view.is_live(ent));
        }
        assert_eq!(state.resolve(&world, row2_id), Err(UIHandleRefusal::Stale));
        assert_eq!(state.resolve(&world, pop2_id), Err(UIHandleRefusal::Stale));
        assert!(state.tooltip_node(&world, row2).is_none());
        assert!(
            state
                .generated
                .get(row2, acacia_ui_style::PseudoElement::Before)
                .is_none(),
            "generated boxes of despawned row are dropped"
        );
    }

    // Viewport + container resize, popup reconcile, font sync, and stylesheet-only reload.
    let mut server = AssetServer::new();
    server.register_loader(crate::css_loader::CssLoader);
    server.register_loader(acacia_text::FontLoader);
    let css_id = acacia_core::AssetId::new();
    let css_handle = server.load_from_bytes::<CascadingStyleSheets>(css_id, b".row { opacity: 0.9; }");
    let font_id = acacia_core::AssetId::new();
    let font_handle = server.load_from_bytes::<acacia_text::Font>(
        font_id,
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../acacia-text/fonts/JetBrainsMono-Regular.ttf"
        )),
    );
    let mut fonts = UIFontAssets::new();
    fonts.catalog_scanned = true;
    fonts.handles.insert(font_id, font_handle);
    world.insert_resource(server);
    world.insert_resource(fonts);
    world
        .resource_mut::<UIDocumentStore>()
        .get_mut(entity)
        .unwrap()
        .css_handles
        .push(css_handle);

    take();
    let (_, warnings) = capture_css_warnings(|| {
        {
            let win = world.resource_mut::<acacia_window::WindowState>();
            win.width = 640;
            win.height = 480;
        }
        ui_css_restyle_system(&mut world);
        ui_font_asset_sync_system(&mut world);
        settle(&mut world);
    });
    let work = take();
    assert!(warnings.is_empty(), "isolated passes must not warn: {warnings:?}");
    assert!(
        despawned_work(&work, &despawned_entities).is_empty(),
        "resize/popup/font/restyle passes must do zero work on despawned items: {:?}",
        despawned_work(&work, &despawned_entities),
    );
    assert!(
        !canvas(&world, entity).popups.is_open(pop2),
        "popup reconcile must never reopen an authored open popup in a despawned row"
    );
    assert!(
        !world.is_alive(row2),
        "stylesheet-only reload keeps removed items despawned"
    );
}

#[test]
fn reconcile_spawns_fresh_entity_for_new_key_and_keeps_surviving_shapes() {
    let markup = concat!(
        "<!DOCTYPE html><html><head><style>",
        "html, body { margin: 0; width: 400px; height: 200px; }",
        ".row { width: 180px; height: 24px; }",
        "</style><template name=\"row\">",
        "<div id=\"row\" class=\"row\" acacia-item-key=\"$key\" acacia-bind-text=\"$item.label\"></div>",
        "</template></head><body>",
        "<div id=\"list\" acacia-items=\"items\" acacia-item-template=\"row\"></div>",
        "</body></html>",
    );
    let label = UICollectionFieldId::from_name("label");
    let make =
        |id: i64, text: &str| UICollectionRecord::new(key(id), vec![(label, UIBindingValue::text(text.to_owned()))]);

    let (mut world, entity) = input_canvas(markup, 400, 200);
    with_canvas_mut(&mut world, entity, |world, state| {
        replace_presentation_collection(world, state, collection(), vec![make(1, "same"), make(2, "keep")]).unwrap();
    });
    settle(&mut world);

    let list_id = canvas(&world, entity).element_handle(&world, "list").unwrap();
    let row1_id = canvas(&world, entity)
        .collection_item_handle(&world, list_id, &key(1), "row")
        .unwrap();
    let row2_id = canvas(&world, entity)
        .collection_item_handle(&world, list_id, &key(2), "row")
        .unwrap();
    let row1 = canvas(&world, entity).resolve(&world, row1_id).unwrap();
    let row2 = canvas(&world, entity).resolve(&world, row2_id).unwrap();
    assert!(canvas(&world, entity).shaped_text(&world, row1).is_some());
    assert!(canvas(&world, entity).shaped_text(&world, row2).is_some());

    // Replace row 1 with row 3 while keeping row 2: row 1 despawns, row 2 keeps its shape, row 3 spawns fresh.
    take();
    with_canvas_mut(&mut world, entity, |world, state| {
        replace_presentation_collection(world, state, collection(), vec![make(2, "keep"), make(3, "same")]).unwrap();
    });
    settle(&mut world);
    let work = take();
    let row3_id = canvas(&world, entity)
        .collection_item_handle(&world, list_id, &key(3), "row")
        .unwrap();
    let row3 = canvas(&world, entity).resolve(&world, row3_id).unwrap();
    assert!(!world.is_alive(row1));
    assert!(world.is_stale_entity(row1));
    assert_eq!(
        canvas(&world, entity).resolve(&world, row1_id),
        Err(UIHandleRefusal::Stale)
    );
    assert_eq!(
        canvas(&world, entity).collection_item_handle(&world, list_id, &key(2), "row"),
        Some(row2_id)
    );
    assert_eq!(canvas(&world, entity).resolve(&world, row2_id), Ok(row2));
    assert!(world.is_alive(row3));
    assert_ne!(row3, row1);
    assert_ne!(row3_id, row1_id);
    assert!(
        !work.contains(&Work::Shape(row2)),
        "surviving unchanged row must keep its shape"
    );
    assert!(
        work.contains(&Work::Shape(row3)),
        "newly spawned row must shape its text"
    );
    assert!(!work.contains(&Work::Scaffold));

    // Reordering surviving rows with unchanged text performs zero shaping and zero scaffold work.
    take();
    with_canvas_mut(&mut world, entity, |world, state| {
        replace_presentation_collection(world, state, collection(), vec![make(3, "same"), make(2, "keep")]).unwrap();
    });
    settle(&mut world);
    let work = take();
    assert_eq!(
        work.iter().filter(|event| matches!(event, Work::Shape(_))).count(),
        0,
        "reordering surviving rows with unchanged text keeps their shapes"
    );
    assert!(!work.contains(&Work::Scaffold));

    // Updating row 3's text reshapes only row 3.
    take();
    with_canvas_mut(&mut world, entity, |world, state| {
        replace_presentation_collection(
            world,
            state,
            collection(),
            vec![make(2, "keep"), make(3, "different text")],
        )
        .unwrap();
    });
    settle(&mut world);
    let work = take();
    assert!(
        work.contains(&Work::Shape(row3)),
        "changed text reshapes the updated row"
    );
    assert!(
        !work.contains(&Work::Shape(row2)),
        "unchanged sibling row does not reshape"
    );
    assert!(!work.contains(&Work::Scaffold));
}

#[test]
fn stale_handles_stay_invalid_across_repeated_cycles_and_document_reload() {
    let markup = concat!(
        "<!DOCTYPE html><html><head><style>.row { width: 40px; height: 20px; }</style>",
        "<template name=\"row\"><div id=\"row\" class=\"row\" acacia-item-key=\"$key\"></div></template>",
        "</head><body><div id=\"list\" acacia-items=\"items\" acacia-item-template=\"row\"></div></body></html>",
    );
    let mut world = World::new();
    let canvas_entity = world.spawn();
    let mut state = MountedUIInstance::mount(
        &mut world,
        canvas_entity,
        Arc::new(crate::test_support::document(markup)),
        None,
    );
    let list_id = state.element_handle(&world, "list").unwrap();
    let rec = |id: i64| UICollectionRecord::new(key(id), vec![]);

    let mut seen_handles = Vec::new();
    let mut highest_gen = 0u32;
    for step in 0..5 {
        replace_presentation_collection(&mut world, &mut state, collection(), vec![rec(step)]).unwrap();
        let handle = state
            .collection_item_handle(&world, list_id, &key(step), "row")
            .unwrap();
        highest_gen = highest_gen.max(handle.generation);
        seen_handles.push(handle);
        replace_presentation_collection(&mut world, &mut state, collection(), vec![]).unwrap();
    }
    assert!(
        highest_gen > seen_handles[0].generation,
        "repeated spawn/despawn cycles advance ECS entity generations"
    );
    for &handle in &seen_handles {
        assert_eq!(state.resolve(&world, handle), Err(UIHandleRefusal::Stale));
    }

    // Reload with a different document: despawns old entities and advances mount generation.
    let prev_mount_gen = state.generation();
    let updated_markup = markup.replace("width: 40px;", "width: 60px;");
    let updated = crate::test_support::document(&updated_markup);
    let _ = replace_canvas_state_document(&mut world, &mut state, &updated);
    assert!(
        state.generation() > prev_mount_gen,
        "mount generation {} must advance past {}",
        state.generation(),
        prev_mount_gen,
    );
    assert_eq!(state.resolve(&world, list_id), Err(UIHandleRefusal::Stale));
    for handle in &seen_handles {
        assert_eq!(
            state.resolve(&world, *handle),
            Err(UIHandleRefusal::Stale),
            "pre-reload handle must remain stale after reload"
        );
    }
    let new_list_id = state.element_handle(&world, "list").unwrap();
    replace_presentation_collection(&mut world, &mut state, collection(), vec![rec(99)]).unwrap();
    let fresh_handle = state
        .collection_item_handle(&world, new_list_id, &key(99), "row")
        .unwrap();
    assert!(!seen_handles.contains(&fresh_handle));
    assert!(state.resolve(&world, fresh_handle).is_ok());
}

#[test]
fn scaffold_rebuild_skips_despawned_items_and_new_items_lay_out_cleanly() {
    let markup = concat!(
        "<!DOCTYPE html><html><head><style>",
        "html, body { margin: 0; width: 300px; height: 200px; }",
        ".row { width: 100px; height: 25px; }",
        "</style><template name=\"row\"><div id=\"row\" class=\"row\" acacia-item-key=\"$key\"></div></template>",
        "</head><body><div id=\"list\" acacia-items=\"items\" acacia-item-template=\"row\"></div></body></html>",
    );
    let rec = |id: i64| UICollectionRecord::new(key(id), vec![]);
    let (mut world, entity) = input_canvas(markup, 300, 200);
    with_canvas_mut(&mut world, entity, |world, state| {
        replace_presentation_collection(world, state, collection(), vec![rec(1), rec(2)]).unwrap();
    });
    settle(&mut world);

    let list_id = canvas(&world, entity).element_handle(&world, "list").unwrap();
    let row2_id = canvas(&world, entity)
        .collection_item_handle(&world, list_id, &key(2), "row")
        .unwrap();
    let row2_entity = canvas(&world, entity).resolve(&world, row2_id).unwrap();

    // Remove row 2, then rebuild the layout scaffold.
    with_canvas_mut(&mut world, entity, |world, state| {
        replace_presentation_collection(world, state, collection(), vec![rec(1)]).unwrap();
    });
    settle(&mut world);
    assert!(!world.is_alive(row2_entity));
    assert!(world.is_stale_entity(row2_entity));
    take();
    with_canvas_mut(&mut world, entity, |world, state| {
        state.rebuild_layout_scaffold(world);
    });
    let rebuild_work = take();
    assert!(
        despawned_work(&rebuild_work, &[row2_entity]).is_empty(),
        "scaffold rebuild must not create layout nodes for despawned items: {:?}",
        despawned_work(&rebuild_work, &[row2_entity]),
    );

    // Mount a fresh row after the scaffold epoch advanced.
    with_canvas_mut(&mut world, entity, |world, state| {
        replace_presentation_collection(world, state, collection(), vec![rec(1), rec(3)]).unwrap();
    });
    settle(&mut world);
    let state = canvas(&world, entity);
    let row3_id = state.collection_item_handle(&world, list_id, &key(3), "row").unwrap();
    let row3_entity = state.resolve(&world, row3_id).unwrap();
    assert!(world.is_alive(row3_entity));
    assert_ne!(row3_entity, row2_entity);
    assert_eq!(state.resolve(&world, row2_id), Err(UIHandleRefusal::Stale));
    let rect = state
        .layout_rect(&world, row3_entity)
        .expect("new row laid out after scaffold rebuild");
    assert_eq!([rect.width, rect.height], [100.0, 25.0]);
}

#[test]
fn replacement_and_regrown_rows_suppress_transitions_and_start_keyframes_fresh() {
    #[derive(Default)]
    struct Recorded {
        transitions: Vec<UIElementId>,
        animations: Vec<(UIElementId, String)>,
    }

    struct RecordingHost(&'static Mutex<Recorded>);
    static RECORDED: Mutex<Recorded> = Mutex::new(Recorded {
        transitions: Vec::new(),
        animations: Vec::new(),
    });
    static HOST: RecordingHost = RecordingHost(&RECORDED);

    impl UIMotionHost for RecordingHost {
        fn collect_canvas_transition_elements(&self, _world: &World, _canvas: Entity, out: &mut Vec<UIElementId>) {
            out.clear();
        }
        fn reconcile_element_transitions(
            &self,
            _world: &mut World,
            _canvas: Entity,
            _clock: acacia_core::ClockId,
            element: UIElementId,
            _reduced_motion: bool,
            candidates: &[UITransitionCandidate],
        ) {
            if !candidates.is_empty() {
                self.0.lock().unwrap().transitions.push(element);
            }
        }
        fn reconcile_element_animations(
            &self,
            _world: &mut World,
            _canvas: Entity,
            _clock: acacia_core::ClockId,
            element: UIElementId,
            _reduced_motion: bool,
            inputs: &[UIKeyframeTrackInput],
        ) {
            for input in inputs {
                self.0.lock().unwrap().animations.push((element, input.name.clone()));
            }
        }
        fn flush_restyled_elements(
            &self,
            _world: &mut World,
            _canvas: Entity,
            _clock: acacia_core::ClockId,
            _elements: &[UIElementId],
        ) {
        }
        fn sync_canvas_clock(&self, _world: &mut World, _canvas: Entity, _clock: acacia_core::ClockId) {}
        fn clear_canvas(&self, _world: &mut World, _canvas: Entity) {}
        fn prune_element(&self, _world: &mut World, _canvas: Entity, _element: UIElementId) {}
        fn has_moving_tracks(&self, _world: &World, _canvas: Entity) -> bool {
            false
        }
    }

    let markup = concat!(
        "<!DOCTYPE html><html><head><style>",
        "@keyframes pulse { from { opacity: 0.2; } to { opacity: 1; } }",
        ".row { width: 40px; height: 20px; opacity: 1; transition: opacity 1s linear; }",
        ".row.dim { opacity: 0.25; }",
        ".row.anim { animation: pulse 1s linear; }",
        "</style><template name=\"row\">",
        "<div id=\"row\" class=\"row\" acacia-item-key=\"$key\" ",
        "acacia-bind-class=\"$item.cls\"></div>",
        "</template></head><body>",
        "<div id=\"list\" acacia-items=\"items\" acacia-item-template=\"row\"></div>",
        "</body></html>",
    );
    let cls = UICollectionFieldId::from_name("cls");
    let make = |id: i64, classes: &str| {
        UICollectionRecord::new(key(id), vec![(cls, UIBindingValue::text(classes.to_owned()))])
    };

    *RECORDED.lock().unwrap() = Recorded::default();
    let (mut world, entity) = input_canvas(markup, 300, 200);
    world.insert_resource(UIMotionPort::new(&HOST));

    // Mount row 1 with opacity 0.25.
    with_canvas_mut(&mut world, entity, |world, state| {
        replace_presentation_collection(world, state, collection(), vec![make(1, "dim")]).unwrap();
    });
    settle(&mut world);
    let list_id = canvas(&world, entity).element_handle(&world, "list").unwrap();
    let row1_id = canvas(&world, entity)
        .collection_item_handle(&world, list_id, &key(1), "row")
        .unwrap();
    let row1 = canvas(&world, entity).resolve(&world, row1_id).unwrap();

    // Replace row 1 with row 2 (opacity 1 + anim): must NOT admit a transition from row 1,
    // and @keyframes starts fresh under row 2's new UIElementId.
    *RECORDED.lock().unwrap() = Recorded::default();
    with_canvas_mut(&mut world, entity, |world, state| {
        replace_presentation_collection(world, state, collection(), vec![make(2, "anim")]).unwrap();
    });
    settle(&mut world);
    let row2_id = canvas(&world, entity)
        .collection_item_handle(&world, list_id, &key(2), "row")
        .unwrap();
    let row2 = canvas(&world, entity).resolve(&world, row2_id).unwrap();
    assert!(!world.is_alive(row1));
    assert_eq!(
        canvas(&world, entity).resolve(&world, row1_id),
        Err(UIHandleRefusal::Stale)
    );
    assert!(world.is_alive(row2));
    assert_ne!(row2, row1);
    assert_ne!(row2_id, row1_id);
    {
        let rec = RECORDED.lock().unwrap();
        assert!(
            !rec.transitions.contains(&row2_id),
            "replacing a row must not start a transition from the previous row"
        );
        assert!(
            rec.animations.contains(&(row2_id, "pulse".to_owned())),
            "keyframes must start fresh under the replacement row's new id"
        );
    }

    // Despawn row 2, settle, then regrow row 3 (opacity 0.25 + anim): no transition admitted.
    with_canvas_mut(&mut world, entity, |world, state| {
        replace_presentation_collection(world, state, collection(), vec![]).unwrap();
    });
    settle(&mut world);
    assert!(!world.is_alive(row2));
    *RECORDED.lock().unwrap() = Recorded::default();
    let row3_id = with_canvas_mut(&mut world, entity, |world, state| {
        replace_presentation_collection(world, state, collection(), vec![make(3, "dim")]).unwrap();
        let row3_id = state.collection_item_handle(world, list_id, &key(3), "row").unwrap();
        let row3 = state.resolve(world, row3_id).unwrap();
        state.write_class_slot(world, row3, "anim", true);
        row3_id
    });
    settle(&mut world);
    let row3 = canvas(&world, entity).resolve(&world, row3_id).unwrap();
    assert!(world.is_alive(row3));
    assert_ne!(row3, row2);
    assert_ne!(row3_id, row2_id);
    {
        let rec = RECORDED.lock().unwrap();
        assert!(
            !rec.transitions.contains(&row3_id),
            "regrown row must not start a transition from a previous row"
        );
        assert!(
            rec.animations.contains(&(row3_id, "pulse".to_owned())),
            "keyframes must start fresh under the regrown row's new id"
        );
    }

    // Positive control: mutating the SAME live row 3 DOES admit a transition.
    *RECORDED.lock().unwrap() = Recorded::default();
    with_canvas_mut(&mut world, entity, |world, state| {
        replace_presentation_collection(world, state, collection(), vec![make(3, "anim")]).unwrap();
    });
    settle(&mut world);
    assert!(
        RECORDED.lock().unwrap().transitions.contains(&row3_id),
        "updating a live row must still admit transitions"
    );
}

#[test]
fn entity_order_child_order_and_css_order_stay_independent() {
    let markup = concat!(
        "<!DOCTYPE html><html><head><style>",
        "html, body { margin: 0; width: 400px; height: 100px; }",
        "#list { display: flex; flex-direction: row; width: 300px; height: 40px; }",
        ".row { width: 100px; height: 40px; flex-shrink: 0; }",
        ".row.first { order: -1; }",
        "</style><template name=\"row\"><div id=\"row\" class=\"row\" acacia-item-key=\"$key\"></div></template>",
        "</head><body><div id=\"list\" acacia-items=\"items\" acacia-item-template=\"row\"></div></body></html>",
    );
    let rec = |id: i64| UICollectionRecord::new(key(id), vec![]);
    let (mut world, entity) = input_canvas(markup, 400, 100);
    with_canvas_mut(&mut world, entity, |world, state| {
        replace_presentation_collection(world, state, collection(), vec![rec(1), rec(2), rec(3)]).unwrap();
    });
    settle(&mut world);

    let list_idx = node_index(&world, entity, "#list");
    let list_id = canvas(&world, entity).identify(list_idx);
    let entity_of = |world: &World, id: i64| {
        let state = canvas(world, entity);
        let handle = state.collection_item_handle(world, list_id, &key(id), "row").unwrap();
        state.resolve(world, handle).unwrap()
    };
    let e1 = entity_of(&world, 1);
    let e2 = entity_of(&world, 2);
    let e3 = entity_of(&world, 3);
    assert_ne!(e1, e2);
    assert_ne!(e2, e3);
    assert_ne!(e1, e3);

    // Reorder collection to [3, 1, 2]: surviving entities keep identity while DOM child order updates.
    with_canvas_mut(&mut world, entity, |world, state| {
        replace_presentation_collection(world, state, collection(), vec![rec(3), rec(1), rec(2)]).unwrap();
    });
    settle(&mut world);
    {
        let state = canvas(&world, entity);
        let views = UIWorldViews::new(&world);
        let view = views.tree(&state);
        let children: Vec<Entity> = view.element_children(list_idx).collect();
        assert_eq!(children, vec![e3, e1, e2]);
        let pre_order: Vec<Entity> = view.pre_order().collect();
        assert_eq!(pre_order.len(), state.node_count(&world));
        for (pos, &node) in pre_order.iter().enumerate() {
            assert!(world.is_alive(node));
            if let Some(parent) = view.parent(node) {
                let parent_pos = pre_order.iter().position(|&known| known == parent).unwrap();
                assert!(parent_pos < pos, "parent must precede child in pre-order traversal");
            }
        }
        assert_eq!(state.layout_rect(&world, e3).unwrap().x, 0.0);
        assert_eq!(state.layout_rect(&world, e1).unwrap().x, 100.0);
        assert_eq!(state.layout_rect(&world, e2).unwrap().x, 200.0);
    }

    // Apply CSS `order: -1` to e2: visual/layout order puts e2 first without changing DOM child order.
    with_canvas_mut(&mut world, entity, |world, state| {
        assert!(state.write_class_slot(world, e2, "first", true));
    });
    settle(&mut world);
    {
        let state = canvas(&world, entity);
        let views = UIWorldViews::new(&world);
        let view = views.tree(&state);
        let dom_children: Vec<Entity> = view.element_children(list_idx).collect();
        assert_eq!(
            dom_children,
            vec![e3, e1, e2],
            "CSS order leaves DOM child order unchanged"
        );
        assert_eq!(view.visual_children(list_idx), &[e2, e3, e1]);
        assert_eq!(state.layout_rect(&world, e2).unwrap().x, 0.0);
        assert_eq!(state.layout_rect(&world, e3).unwrap().x, 100.0);
        assert_eq!(state.layout_rect(&world, e1).unwrap().x, 200.0);
    }
}
