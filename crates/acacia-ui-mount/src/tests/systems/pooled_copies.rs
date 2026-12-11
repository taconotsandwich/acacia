use std::sync::{Arc, Mutex};

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_loader::AssetServer;
use acacia_ui_api::motion::{UiAnimTarget, UiKeyframeTrackInput, UiMotionHost, UiMotionPort, UiTransitionCandidate};
use acacia_ui_api::{UiCollectionFieldId, UiCollectionId, UiElementId};
use acacia_ui_style::LengthPercentageAuto;
use tracing::field::{Field, Visit};
use tracing::subscriber::set_default;
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context, SubscriberExt};

use crate::css_loader::CascadingStyleSheets;
use crate::mounted::{MountedUiInstance, UiCollectionRecord, UiDocumentStore, UiHandleRefusal, UiSelectionKey};
use crate::systems::UiFontAssets;
use crate::systems::layout::ui_layout_system;
use crate::systems::popup::ui_popup_state_system;
use crate::systems::style::{ui_css_restyle_system, ui_style_resolution_system};
use crate::systems::text::{ui_font_asset_sync_system, ui_text_shaping_system};
use crate::systems::{replace_canvas_state_document, ui_frame_context_system};
use crate::test_support::systems::{canvas, input_canvas, node_index};
use crate::test_support::{Work, take};
use crate::{UiBindingValue, replace_presentation_collection};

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

fn collection() -> UiCollectionId {
    UiCollectionId::from_name("items")
}

fn key(id: i64) -> UiSelectionKey {
    UiSelectionKey::Integer(id)
}

fn state_mut(world: &mut World, entity: Entity) -> &mut MountedUiInstance {
    world.resource_mut::<UiDocumentStore>().get_mut(entity).unwrap()
}

fn settle(world: &mut World) {
    ui_frame_context_system(world);
    ui_popup_state_system(world);
    ui_style_resolution_system(world);
    ui_layout_system(world);
    ui_text_shaping_system(world);
}

fn parked_work(work: &[Work], parked: &[u32]) -> Vec<Work> {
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
            | Work::StructuralProbe(idx) => parked.contains(&idx),
            Work::Structure(_) | Work::Scaffold => false,
        })
        .collect()
}

#[test]
fn themed_collection_shrink_stay_grow_isolates_parked_slots_and_applies_new_theme() {
    let markup = concat!(
        "<html><head><style>",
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
    let label = UiCollectionFieldId::from_name("label");
    let make =
        |id: i64, text: &str| UiCollectionRecord::new(key(id), vec![(label, UiBindingValue::text(text.to_owned()))]);

    let (mut world, entity) = input_canvas(markup, 400, 300);
    replace_presentation_collection(
        state_mut(&mut world, entity),
        collection(),
        vec![make(1, "one"), make(2, "two"), make(3, "three"), make(4, "four")],
    )
    .unwrap();
    let (_, initial_warnings) = capture_css_warnings(|| settle(&mut world));
    assert!(
        initial_warnings.is_empty(),
        "initial mount should emit no warnings: {initial_warnings:?}"
    );

    let list_id = canvas(&world, entity).element_handle("list").unwrap();
    let old_handles: Vec<UiElementId> = (1..=4)
        .map(|id| {
            canvas(&world, entity)
                .collection_item_handle(list_id, &key(id), "row")
                .unwrap()
        })
        .collect();
    let row_slots: Vec<u32> = old_handles
        .iter()
        .map(|&id| canvas(&world, entity).resolve(id).unwrap())
        .collect();
    let light_color = canvas(&world, entity).style(row_slots[0]).color;
    for &slot in &row_slots {
        assert_eq!(canvas(&world, entity).style(slot).width, LengthPercentageAuto::Px(80.0));
        assert_eq!(canvas(&world, entity).style(slot).color, light_color);
    }

    // Shrink from 4 rows to 1: slots 1..4 are parked.
    take();
    let (_, shrink_warnings) = capture_css_warnings(|| {
        replace_presentation_collection(state_mut(&mut world, entity), collection(), vec![make(1, "one")]).unwrap();
        settle(&mut world);
    });
    let shrink_work = take();
    let parked = &row_slots[1..];
    assert!(
        shrink_warnings.is_empty(),
        "parking rows must not trigger unresolved var() warnings: {shrink_warnings:?}"
    );
    assert!(
        parked_work(&shrink_work, parked).is_empty(),
        "parked slots must receive zero work on shrink: {:?}",
        parked_work(&shrink_work, parked),
    );
    {
        let state = canvas(&world, entity);
        for (&slot, &old_id) in parked.iter().zip(&old_handles[1..]) {
            assert!(state.view().live_node(slot).is_none(), "parked slot {slot} is not live");
            assert_eq!(state.identify(slot), UiElementId::NONE);
            assert_eq!(state.resolve(old_id), Err(UiHandleRefusal::Stale));
            assert!(!state.shaped_text.contains_key(&slot));
            assert!(!state.shaped_text_keys.contains_key(&slot));
            assert!(!state.inline_layout.contexts.contains_key(&slot));
            assert!(state.measure_cache.keys().all(|key| key.node_index != slot));
        }
    }
    for &slot in parked {
        assert!(state_mut(&mut world, entity).live_node_mut(slot).is_none());
    }

    // Stay shrunk across a theme switch (light -> dark): zero style visits or warnings on parked slots.
    take();
    let (_, theme_warnings) = capture_css_warnings(|| {
        world.resource_mut::<acacia_window::WindowState>().theme = acacia_window::WindowTheme::Dark;
        settle(&mut world);
    });
    let theme_work = take();
    assert!(
        theme_warnings.is_empty(),
        "theme change while parked must not emit warnings: {theme_warnings:?}"
    );
    assert!(
        parked_work(&theme_work, parked).is_empty(),
        "theme change must do zero work on parked slots: {:?}",
        parked_work(&theme_work, parked),
    );
    let dark_color = canvas(&world, entity).style(row_slots[0]).color;
    assert_ne!(dark_color, light_color);
    assert_eq!(
        canvas(&world, entity).style(row_slots[0]).width,
        LengthPercentageAuto::Px(140.0),
    );

    // Grow back to 4 rows: parked copies reuse and adopt the active dark theme cleanly.
    take();
    let (_, grow_warnings) = capture_css_warnings(|| {
        replace_presentation_collection(
            state_mut(&mut world, entity),
            collection(),
            vec![make(1, "one"), make(10, "ten"), make(11, "eleven"), make(12, "twelve")],
        )
        .unwrap();
        settle(&mut world);
    });
    assert!(
        grow_warnings.is_empty(),
        "reusing pooled rows under the new theme must not warn: {grow_warnings:?}"
    );
    {
        let state = canvas(&world, entity);
        for &old_id in &old_handles[1..] {
            assert_eq!(state.resolve(old_id), Err(UiHandleRefusal::Stale));
        }
        for id in [10, 11, 12] {
            let handle = state.collection_item_handle(list_id, &key(id), "row").unwrap();
            let slot = state.resolve(handle).unwrap();
            assert!(parked.contains(&slot), "reused row {id} should reuse a pooled slot");
            assert_eq!(state.style(slot).width, LengthPercentageAuto::Px(140.0));
            assert_eq!(state.style(slot).color, dark_color);
        }
    }

    // Live positive control: an invalid var() declaration on a live mounted row DOES warn.
    let (_, positive_warnings) = capture_css_warnings(|| {
        state_mut(&mut world, entity)
            .live_node_mut(row_slots[0])
            .unwrap()
            .write_class("broken", true);
        settle(&mut world);
    });
    assert!(
        !positive_warnings.is_empty(),
        "live positive control must record a real unresolved var() warning"
    );
}

#[test]
fn parked_slots_are_isolated_from_resize_popups_tooltips_fonts_and_stylesheet_reload() {
    let markup = concat!(
        "<html><head><style>",
        "html, body { margin: 0; width: 100%; height: 100%; }",
        "#list { container-type: inline-size; width: 100%; height: 100%; }",
        ".row { display: flex; width: 10vw; height: 24px; }",
        ".row::before { content: \"tag\"; }",
        "@container (min-width: 500px) { .row { height: 40px; } }",
        "</style><template name=\"row\">",
        "<div id=\"row\" class=\"row\" title=\"Row hint\" acacia-item-key=\"$key\">",
        "<span id=\"label\" acacia-bind-text=\"$item.label\"></span>",
        "<div id=\"pop\" popover=\"auto\" open=\"true\">Popup</div>",
        "</div></template></head><body>",
        "<div id=\"list\" acacia-items=\"items\" acacia-item-template=\"row\"></div>",
        "</body></html>",
    );
    let label = UiCollectionFieldId::from_name("label");
    let make =
        |id: i64, text: &str| UiCollectionRecord::new(key(id), vec![(label, UiBindingValue::text(text.to_owned()))]);

    let (mut world, entity) = input_canvas(markup, 400, 300);
    replace_presentation_collection(
        state_mut(&mut world, entity),
        collection(),
        vec![make(1, "keep"), make(2, "park")],
    )
    .unwrap();
    settle(&mut world);

    let list_id = canvas(&world, entity).element_handle("list").unwrap();
    let row2_id = canvas(&world, entity)
        .collection_item_handle(list_id, &key(2), "row")
        .unwrap();
    let pop2_id = canvas(&world, entity)
        .collection_item_handle(list_id, &key(2), "pop")
        .unwrap();
    let row2 = canvas(&world, entity).resolve(row2_id).unwrap();
    let pop2 = canvas(&world, entity).resolve(pop2_id).unwrap();
    let hint2 = canvas(&world, entity)
        .tooltip_node(row2)
        .expect("row with title creates a tooltip hint");
    assert!(canvas(&world, entity).popups.is_open(pop2));
    assert!(
        canvas(&world, entity)
            .generated
            .get(row2, acacia_ui_style::PseudoElement::Before)
            .is_some()
    );

    // Park row 2.
    replace_presentation_collection(state_mut(&mut world, entity), collection(), vec![make(1, "keep")]).unwrap();
    settle(&mut world);
    let parked_slots = [row2, pop2, hint2];
    {
        let state = canvas(&world, entity);
        assert!(
            !state.popups.is_open(pop2),
            "authored open popup in parked row must stay closed"
        );
        assert!(
            state.view().live_node(hint2).is_none(),
            "tooltip hint of parked row is parked"
        );
        assert_eq!(state.identify(hint2), UiElementId::NONE);
        assert!(state.tooltip_node(row2).is_none());
        assert!(
            state
                .generated
                .get(row2, acacia_ui_style::PseudoElement::Before)
                .is_none(),
            "generated boxes of parked row are dropped"
        );
    }

    // Viewport + container resize, popup reconcile, font sync, and stylesheet-only reload.
    let mut server = AssetServer::new();
    server.register_loader(crate::css_loader::CssLoader);
    server.register_loader(acacia_ui_text::FontLoader);
    let css_id = acacia_core::AssetId::new();
    let css_handle = server.load_from_bytes::<CascadingStyleSheets>(css_id, b".row { opacity: 0.9; }");
    let font_id = acacia_core::AssetId::new();
    let font_handle = server.load_from_bytes::<acacia_ui_text::Font>(
        font_id,
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../acacia-ui-text/fonts/JetBrainsMono-Regular.ttf"
        )),
    );
    let mut fonts = UiFontAssets::new();
    fonts.catalog_scanned = true;
    fonts.handles.insert(font_id, font_handle);
    world.insert_resource(server);
    world.insert_resource(fonts);
    state_mut(&mut world, entity).css_handles.push(css_handle);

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
        parked_work(&work, &parked_slots).is_empty(),
        "resize/popup/font/restyle passes must do zero work on parked slots: {:?}",
        parked_work(&work, &parked_slots),
    );
    assert!(
        !canvas(&world, entity).popups.is_open(pop2),
        "popup reconcile must never reopen an authored open popup in a pooled row"
    );
    assert!(
        canvas(&world, entity).view().live_node(row2).is_none(),
        "stylesheet-only reload keeps the pool parked"
    );
}

#[test]
fn direct_rebind_within_reconcile_advances_identity_and_keeps_matching_shapes() {
    let markup = concat!(
        "<html><head><style>",
        "html, body { margin: 0; width: 400px; height: 200px; }",
        ".row { width: 180px; height: 24px; }",
        "</style><template name=\"row\">",
        "<div id=\"row\" class=\"row\" acacia-item-key=\"$key\" acacia-bind-text=\"$item.label\"></div>",
        "</template></head><body>",
        "<div id=\"list\" acacia-items=\"items\" acacia-item-template=\"row\"></div>",
        "</body></html>",
    );
    let label = UiCollectionFieldId::from_name("label");
    let make =
        |id: i64, text: &str| UiCollectionRecord::new(key(id), vec![(label, UiBindingValue::text(text.to_owned()))]);

    let (mut world, entity) = input_canvas(markup, 400, 200);
    replace_presentation_collection(
        state_mut(&mut world, entity),
        collection(),
        vec![make(1, "same"), make(2, "keep")],
    )
    .unwrap();
    settle(&mut world);

    let list_id = canvas(&world, entity).element_handle("list").unwrap();
    let old_id = canvas(&world, entity)
        .collection_item_handle(list_id, &key(1), "row")
        .unwrap();
    let slot = canvas(&world, entity).resolve(old_id).unwrap();
    assert!(canvas(&world, entity).shaped_text.contains_key(&slot));

    // Rebind row 1 -> row 3 with identical text in one reconcile call.
    take();
    replace_presentation_collection(
        state_mut(&mut world, entity),
        collection(),
        vec![make(2, "keep"), make(3, "same")],
    )
    .unwrap();
    settle(&mut world);
    let work = take();
    let rebound_id = canvas(&world, entity)
        .collection_item_handle(list_id, &key(3), "row")
        .unwrap();
    assert_eq!(canvas(&world, entity).resolve(old_id), Err(UiHandleRefusal::Stale));
    assert_eq!(canvas(&world, entity).resolve(rebound_id), Ok(slot));
    assert!(rebound_id.generation > old_id.generation);
    assert_eq!(
        work.iter().filter(|event| matches!(event, Work::Shape(_))).count(),
        0,
        "direct rebind with identical inputs keeps its shape"
    );

    // Rebind row 3 -> row 4 with different text: reshapes.
    take();
    replace_presentation_collection(
        state_mut(&mut world, entity),
        collection(),
        vec![make(2, "keep"), make(4, "different text")],
    )
    .unwrap();
    settle(&mut world);
    let work = take();
    assert_eq!(canvas(&world, entity).resolve(rebound_id), Err(UiHandleRefusal::Stale));
    assert!(
        work.iter()
            .any(|event| matches!(event, Work::Shape(idx) if *idx == slot)),
        "changed text on direct rebind reshapes"
    );
}

#[test]
fn generation_high_water_mark_survives_pool_drop_on_document_reload() {
    let markup = concat!(
        "<html><head><style>.row { width: 40px; height: 20px; }</style>",
        "<template name=\"row\"><div id=\"row\" class=\"row\" acacia-item-key=\"$key\"></div></template>",
        "</head><body><div id=\"list\" acacia-items=\"items\" acacia-item-template=\"row\"></div></body></html>",
    );
    let mut state = MountedUiInstance::new(Arc::new(crate::test_support::document(markup)), None);
    let list_id = state.element_handle("list").unwrap();
    let rec = |id: i64| UiCollectionRecord::new(key(id), vec![]);

    let mut seen_handles = Vec::new();
    let mut highest_gen = state.generation();
    for step in 0..5 {
        replace_presentation_collection(&mut state, collection(), vec![rec(step)]).unwrap();
        let handle = state.collection_item_handle(list_id, &key(step), "row").unwrap();
        highest_gen = highest_gen.max(handle.generation);
        seen_handles.push(handle);
        replace_presentation_collection(&mut state, collection(), vec![]).unwrap();
    }
    assert!(highest_gen > state.generation());

    // Reload with a different document: drops the pool and adopts identity using the high-water mark.
    let updated_markup = markup.replace("width: 40px;", "width: 60px;");
    let updated = crate::test_support::document(&updated_markup);
    replace_canvas_state_document(&mut state, &updated);
    assert!(
        state.generation() > highest_gen,
        "adopted generation {} must exceed highest recycled generation {}",
        state.generation(),
        highest_gen,
    );
    assert_eq!(state.resolve(list_id), Err(UiHandleRefusal::Stale));
    for handle in seen_handles {
        assert!(
            state.resolve(handle).is_err(),
            "pre-reload recycled handle must not resolve after reload"
        );
    }
}

#[test]
fn scaffold_rebuild_skips_parked_slots_and_reuse_rebuilds_cleanly() {
    let markup = concat!(
        "<html><head><style>",
        "html, body { margin: 0; width: 300px; height: 200px; }",
        ".row { width: 100px; height: 25px; }",
        "</style><template name=\"row\"><div id=\"row\" class=\"row\" acacia-item-key=\"$key\"></div></template>",
        "</head><body><div id=\"list\" acacia-items=\"items\" acacia-item-template=\"row\"></div></body></html>",
    );
    let rec = |id: i64| UiCollectionRecord::new(key(id), vec![]);
    let (mut world, entity) = input_canvas(markup, 300, 200);
    replace_presentation_collection(state_mut(&mut world, entity), collection(), vec![rec(1), rec(2)]).unwrap();
    settle(&mut world);

    let list_id = canvas(&world, entity).element_handle("list").unwrap();
    let row2_slot = canvas(&world, entity)
        .resolve(
            canvas(&world, entity)
                .collection_item_handle(list_id, &key(2), "row")
                .unwrap(),
        )
        .unwrap();

    // Park row 2, then rebuild the layout scaffold.
    replace_presentation_collection(state_mut(&mut world, entity), collection(), vec![rec(1)]).unwrap();
    settle(&mut world);
    take();
    state_mut(&mut world, entity).rebuild_layout_scaffold();
    let rebuild_work = take();
    assert!(
        parked_work(&rebuild_work, &[row2_slot]).is_empty(),
        "scaffold rebuild must not create layout nodes for parked slots: {:?}",
        parked_work(&rebuild_work, &[row2_slot]),
    );

    // Reuse the parked copy after the scaffold epoch advanced.
    replace_presentation_collection(state_mut(&mut world, entity), collection(), vec![rec(1), rec(3)]).unwrap();
    settle(&mut world);
    let state = canvas(&world, entity);
    let row3_id = state.collection_item_handle(list_id, &key(3), "row").unwrap();
    assert_eq!(state.resolve(row3_id), Ok(row2_slot));
    let rect = state
        .layout_rect(row2_slot)
        .expect("reused row laid out after scaffold rebuild");
    assert_eq!([rect.width, rect.height], [100.0, 25.0]);
}

#[test]
fn reused_and_rebound_rows_suppress_transitions_and_start_keyframes_fresh() {
    #[derive(Default)]
    struct Recorded {
        transitions: Vec<UiElementId>,
        animations: Vec<(UiElementId, String)>,
    }

    struct RecordingHost(&'static Mutex<Recorded>);
    static RECORDED: Mutex<Recorded> = Mutex::new(Recorded {
        transitions: Vec::new(),
        animations: Vec::new(),
    });
    static HOST: RecordingHost = RecordingHost(&RECORDED);

    impl UiMotionHost for RecordingHost {
        fn collect_canvas_transition_elements(&self, _world: &World, _canvas: Entity, out: &mut Vec<UiElementId>) {
            out.clear();
        }
        fn reconcile_element_transitions(
            &self,
            _world: &mut World,
            _canvas: Entity,
            _clock: acacia_core::ClockId,
            element: UiElementId,
            _reduced_motion: bool,
            _suppressed: &[UiAnimTarget],
            candidates: &[UiTransitionCandidate],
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
            element: UiElementId,
            _reduced_motion: bool,
            inputs: &[UiKeyframeTrackInput],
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
            _elements: &[UiElementId],
        ) {
        }
        fn sync_canvas_clock(&self, _world: &mut World, _canvas: Entity, _clock: acacia_core::ClockId) {}
        fn clear_canvas(&self, _world: &mut World, _canvas: Entity) {}
        fn prune_element(&self, _world: &mut World, _canvas: Entity, _element: UiElementId) {}
        fn has_moving_tracks(&self, _world: &World, _canvas: Entity) -> bool {
            false
        }
        fn set_timeline_override(
            &self,
            _world: &mut World,
            _canvas: Entity,
            _element: UiElementId,
            _target: &UiAnimTarget,
            _active: bool,
        ) {
        }
    }

    let markup = concat!(
        "<html><head><style>",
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
    let cls = UiCollectionFieldId::from_name("cls");
    let make = |id: i64, classes: &str| {
        UiCollectionRecord::new(key(id), vec![(cls, UiBindingValue::text(classes.to_owned()))])
    };

    *RECORDED.lock().unwrap() = Recorded::default();
    let (mut world, entity) = input_canvas(markup, 300, 200);
    world.insert_resource(UiMotionPort::new(&HOST));

    // Mount row 1 with opacity 0.25.
    replace_presentation_collection(state_mut(&mut world, entity), collection(), vec![make(1, "dim")]).unwrap();
    settle(&mut world);
    let list_id = canvas(&world, entity).element_handle("list").unwrap();
    let row1_id = canvas(&world, entity)
        .collection_item_handle(list_id, &key(1), "row")
        .unwrap();
    let slot = canvas(&world, entity).resolve(row1_id).unwrap();

    // Direct rebind row 1 -> row 2 (opacity 1 + anim): must NOT admit a transition from row 1,
    // and @keyframes starts fresh under row 2's new UiElementId.
    *RECORDED.lock().unwrap() = Recorded::default();
    replace_presentation_collection(state_mut(&mut world, entity), collection(), vec![make(2, "anim")]).unwrap();
    settle(&mut world);
    let row2_id = canvas(&world, entity)
        .collection_item_handle(list_id, &key(2), "row")
        .unwrap();
    assert_eq!(canvas(&world, entity).resolve(row2_id), Ok(slot));
    assert_ne!(row2_id, row1_id);
    {
        let rec = RECORDED.lock().unwrap();
        assert!(
            !rec.transitions.contains(&row2_id),
            "direct rebind must not start a transition from the previous row"
        );
        assert!(
            rec.animations.contains(&(row2_id, "pulse".to_owned())),
            "keyframes must start fresh under the rebound row's new id"
        );
    }

    // Park row 2 into pool, settle, then reuse for row 3 (opacity 0.25 + anim): no transition admitted.
    replace_presentation_collection(state_mut(&mut world, entity), collection(), vec![]).unwrap();
    settle(&mut world);
    *RECORDED.lock().unwrap() = Recorded::default();
    replace_presentation_collection(state_mut(&mut world, entity), collection(), vec![make(3, "dim")]).unwrap();
    state_mut(&mut world, entity)
        .live_node_mut(slot)
        .unwrap()
        .write_class("anim", true);
    settle(&mut world);
    let row3_id = canvas(&world, entity)
        .collection_item_handle(list_id, &key(3), "row")
        .unwrap();
    assert_eq!(canvas(&world, entity).resolve(row3_id), Ok(slot));
    assert_ne!(row3_id, row2_id);
    {
        let rec = RECORDED.lock().unwrap();
        assert!(
            !rec.transitions.contains(&row3_id),
            "reused pooled copy must not start a transition from the previous row"
        );
        assert!(
            rec.animations.contains(&(row3_id, "pulse".to_owned())),
            "keyframes must start fresh under the reused row's new id"
        );
    }

    // Positive control: mutating the SAME live row 3 DOES admit a transition.
    *RECORDED.lock().unwrap() = Recorded::default();
    replace_presentation_collection(state_mut(&mut world, entity), collection(), vec![make(3, "anim")]).unwrap();
    settle(&mut world);
    assert!(
        RECORDED.lock().unwrap().transitions.contains(&row3_id),
        "updating a live row must still admit transitions"
    );
}

#[test]
fn slot_order_child_order_and_css_order_stay_independent() {
    let markup = concat!(
        "<html><head><style>",
        "html, body { margin: 0; width: 400px; height: 100px; }",
        "#list { display: flex; flex-direction: row; width: 300px; height: 40px; }",
        ".row { width: 100px; height: 40px; flex-shrink: 0; }",
        "</style><template name=\"row\"><div id=\"row\" class=\"row\" acacia-item-key=\"$key\"></div></template>",
        "</head><body><div id=\"list\" acacia-items=\"items\" acacia-item-template=\"row\"></div></body></html>",
    );
    let rec = |id: i64| UiCollectionRecord::new(key(id), vec![]);
    let (mut world, entity) = input_canvas(markup, 400, 100);
    replace_presentation_collection(
        state_mut(&mut world, entity),
        collection(),
        vec![rec(1), rec(2), rec(3)],
    )
    .unwrap();
    settle(&mut world);

    let list_idx = node_index(&world, entity, "#list");
    let list_id = canvas(&world, entity).identify(list_idx);
    let slot_of = |world: &World, id: i64| {
        let state = canvas(world, entity);
        let handle = state.collection_item_handle(list_id, &key(id), "row").unwrap();
        state.resolve(handle).unwrap()
    };
    let s1 = slot_of(&world, 1);
    let s2 = slot_of(&world, 2);
    let s3 = slot_of(&world, 3);
    assert!(s1 < s2 && s2 < s3);

    // Reorder collection to [3, 1, 2]: child order moves while live_nodes stays in ascending slot order.
    replace_presentation_collection(
        state_mut(&mut world, entity),
        collection(),
        vec![rec(3), rec(1), rec(2)],
    )
    .unwrap();
    settle(&mut world);
    {
        let state = canvas(&world, entity);
        let children: Vec<u32> = state.view().element_children(list_idx).collect();
        assert_eq!(children, vec![s3, s1, s2]);
        let live_slots: Vec<u32> = state.live_nodes().map(|n| n.index()).collect();
        assert!(live_slots.windows(2).all(|pair| pair[0] < pair[1]));
        for live in state.live_nodes() {
            if let Some(parent) = live.parent() {
                assert!(parent < live.index());
            }
        }
        assert_eq!(state.layout_rect(s3).unwrap().x, 0.0);
        assert_eq!(state.layout_rect(s1).unwrap().x, 100.0);
        assert_eq!(state.layout_rect(s2).unwrap().x, 200.0);
    }

    // Apply CSS `order: -1` to s2: visual/layout order puts s2 first without changing DOM child order or slot order.
    let order_prop = acacia_ui_style::longhand_id("order").expect("order longhand");
    let neg_one = crate::UiPropertyValue::new(crate::UiPropertyValueData::Integer(-1));
    state_mut(&mut world, entity)
        .live_node_mut(s2)
        .unwrap()
        .write_style(order_prop, &neg_one, &[])
        .unwrap();
    settle(&mut world);
    {
        let state = canvas(&world, entity);
        let dom_children: Vec<u32> = state.view().element_children(list_idx).collect();
        assert_eq!(
            dom_children,
            vec![s3, s1, s2],
            "CSS order leaves DOM child order unchanged"
        );
        assert_eq!(state.view().visual_children(list_idx), &[s2, s3, s1]);
        assert_eq!(state.layout_rect(s2).unwrap().x, 0.0);
        assert_eq!(state.layout_rect(s3).unwrap().x, 100.0);
        assert_eq!(state.layout_rect(s1).unwrap().x, 200.0);
        let live_slots: Vec<u32> = state.live_nodes().map(|n| n.index()).collect();
        assert!(live_slots.windows(2).all(|pair| pair[0] < pair[1]));
    }
}
