//! How the boxes of a canvas stack is kept through marks that cannot restack
//! it, and planned again after every change that can.

use super::landing::{ON_FIRST_ROW, ON_PANEL, PAGE, STACK, ask, planned, rest, walked, world_of};
use super::*;
use crate::components::{UIComputedStyle, UILayoutState, UIMarkCounts};
use crate::engine::document_from_world;
use crate::popup::{UIPopupAnchor, UIPopupBehavior};
use crate::systems::geometry::reads::{STACKING_READS, differ};
use crate::systems::scroll::scroll_to;
use crate::systems::window_hit::UICanvasTarget;
use crate::test_support::systems::keyed::{collection, fill, key, markup};
use crate::test_support::systems::{BELOW, SECOND_WINDOW, settle_documents, with_canvas_mut};
use crate::{UICollectionChange, UICollectionRecord, apply_presentation_collection_diff};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_paint::UIImageSource;
use acacia_ui_style::{
    ComputedStyle, GeneratedContent, Overflow, OverflowAxes, PseudoElement, ZIndex, descriptor_by_name,
};
use acacia_window::{WindowState, Windows};
use std::sync::Arc;

/// A positioned panel whose borders are drawn at no width, a box in the
/// flow, and a box that is moved by a translation.
const BOXES: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#panel { position: absolute; left: 10px; top: 10px; width: 100px; height: 60px; border: 0 solid; }
#flow { width: 50px; height: 5px; }
#moved { position: absolute; left: 0; top: 90px; width: 5px; height: 5px; translate: 150px 0px; }
</style></head><body><div id="flow"></div><div id="panel"></div><div id="moved"></div></body></html>"#;

/// A value for each longhand the plan reads that is not the one `BOXES`
/// gives the element named.
const WRITES: [(&str, &str, &str); 50] = [
    ("display", "panel", "flex"),
    ("position", "panel", "fixed"),
    ("float", "flow", "left"),
    ("order", "flow", "2"),
    ("z-index", "panel", "5"),
    ("visibility", "panel", "hidden"),
    ("opacity", "panel", "0.5"),
    ("pointer-events", "panel", "none"),
    ("-acacia-hit-test-alpha", "panel", "0.5"),
    ("transform", "panel", "translateX(5px)"),
    ("transform-origin", "panel", "left top"),
    ("translate", "panel", "5px 0px"),
    ("scale", "panel", "2 2"),
    ("rotate", "panel", "10deg"),
    ("perspective", "panel", "100px"),
    ("perspective-origin", "panel", "right 50%"),
    ("backface-visibility", "panel", "hidden"),
    ("filter", "panel", "blur(2px)"),
    ("backdrop-filter", "panel", "blur(4px)"),
    ("mask-image", "panel", "linear-gradient(to right, white, transparent)"),
    ("mix-blend-mode", "panel", "multiply"),
    ("isolation", "panel", "isolate"),
    ("clip-path", "panel", "circle(50px at 50px 50px)"),
    ("-acacia-material", "panel", "url(\"glow.material\")"),
    ("overflow-x", "panel", "hidden"),
    ("overflow-y", "panel", "hidden"),
    ("border-top-left-radius", "panel", "5px"),
    ("border-top-right-radius", "panel", "5px"),
    ("border-bottom-right-radius", "panel", "5px"),
    ("border-bottom-left-radius", "panel", "5px"),
    ("border-top-width", "panel", "3px"),
    ("border-right-width", "panel", "3px"),
    ("border-bottom-width", "panel", "3px"),
    ("border-left-width", "panel", "3px"),
    ("border-top-style", "panel", "dashed"),
    ("border-right-style", "panel", "dashed"),
    ("border-bottom-style", "panel", "dashed"),
    ("border-left-style", "panel", "dashed"),
    ("padding-top", "panel", "4px"),
    ("padding-right", "panel", "4px"),
    ("padding-bottom", "panel", "4px"),
    ("padding-left", "panel", "4px"),
    ("top", "panel", "7px"),
    ("right", "panel", "7px"),
    ("bottom", "panel", "7px"),
    ("left", "panel", "7px"),
    ("font-size", "panel", "20px"),
    ("line-height", "panel", "30px"),
    ("scrollbar-width", "panel", "none"),
    ("scrollbar-gutter", "panel", "stable"),
];

fn style_of(world: &World, canvas: acacia_core::Entity, id: &str) -> ComputedStyle {
    let node = node_index(world, canvas, &format!("#{id}"));
    let store = world.resource::<UIDocumentStore>();
    store.get(canvas).expect("mounted").style(world, node).clone()
}

/// Write `value` to the longhand `name` of the element `id` and resolve it,
/// leaving the marks the change made for the passes that follow.
fn write(world: &mut World, canvas: acacia_core::Entity, id: &str, name: &str, value: &str) {
    let written = document_from_world(world, canvas)
        .get_element_by_id(id)
        .expect("mounted")
        .style()
        .set_property(name, value);
    assert_eq!(written, Ok(true), "{name}: {value}");
    settle_documents(world);
}

#[test]
fn every_longhand_the_plan_reads_is_written_here() {
    let written: Vec<&str> = WRITES.iter().map(|(name, _, _)| *name).collect();
    assert_eq!(written, STACKING_READS);
}

#[test]
fn a_longhand_the_plan_reads_has_the_canvas_planned_again_when_it_changes() {
    let mut kept = Vec::new();
    for (name, id, value) in WRITES {
        let (mut world, canvas) = world_of(BOXES);
        ask(&world, canvas, ON_PANEL);
        assert_eq!(planned(), 1);
        let before = style_of(&world, canvas, id);

        write(&mut world, canvas, id, name, value);

        if !differ(&before, &style_of(&world, canvas, id)) {
            kept.push(format!("{name}: the styles are not told apart"));
        }
        ask(&world, canvas, [61.0, 50.0]);
        ask(&world, canvas, [62.0, 50.0]);
        if planned() != 1 {
            kept.push(format!("{name}: the canvas was not planned once more"));
        }
    }
    assert_eq!(kept, Vec::<String>::new());
}

#[test]
fn a_longhand_the_plan_does_not_read_keeps_the_plan_through_its_change() {
    for (name, value) in [
        ("background-color", "red"),
        ("color", "red"),
        ("outline-color", "red"),
        ("cursor", "pointer"),
    ] {
        let (mut world, canvas) = world_of(BOXES);
        let panel = node_index(&world, canvas, "#panel");
        assert_eq!(ask(&world, canvas, ON_PANEL), Some(UICanvasTarget::Element(panel)));
        assert_eq!(planned(), 1);
        let before = style_of(&world, canvas, "panel");

        write(&mut world, canvas, "panel", name, value);

        let after = style_of(&world, canvas, "panel");
        assert_ne!(before, after, "{name} changed");
        assert!(!differ(&before, &after), "{name}");
        assert_eq!(ask(&world, canvas, [61.0, 50.0]), Some(UICanvasTarget::Element(panel)));
        assert_eq!(planned(), 0, "{name} is waited for and stacks nothing");

        rest(&mut world, canvas);
        assert_eq!(ask(&world, canvas, [62.0, 50.0]), Some(UICanvasTarget::Element(panel)));
        assert_eq!(planned(), 0, "the frame that took {name} moved no box");
    }
}

#[test]
fn a_mark_that_cannot_restack_keeps_the_plan_and_the_scrolling_boxes() {
    for flag in [
        DirtyFlags::STYLE_DIRTY,
        DirtyFlags::PAINT_DIRTY,
        DirtyFlags::SEMANTICS_DIRTY,
    ] {
        let (mut world, canvas) = world_of(PAGE);
        let panel = node_index(&world, canvas, "#panel");
        ask(&world, canvas, ON_PANEL);
        assert_eq!((planned(), walked()), (1, 1));

        with_canvas_mut(&mut world, canvas, |world, state| {
            state.mark_local(world, panel, flag);
        });
        assert_eq!(ask(&world, canvas, [61.0, 50.0]), Some(UICanvasTarget::Element(panel)));
        assert_eq!(ask(&world, canvas, [62.0, 50.0]), Some(UICanvasTarget::Element(panel)));
        assert_eq!((planned(), walked()), (0, 0), "{flag:?} waits and stacks nothing");

        rest(&mut world, canvas);
        assert_eq!(ask(&world, canvas, [63.0, 50.0]), Some(UICanvasTarget::Element(panel)));
        assert_eq!(
            (planned(), walked()),
            (0, 0),
            "the frame that took {flag:?} moved no box"
        );
    }
}

#[test]
fn a_plan_kept_across_a_paint_mark_is_not_kept_past_a_box_raised_in_the_same_step() {
    let (mut world, canvas) = world_of(STACK);
    let under = node_index(&world, canvas, "#under");
    let over = node_index(&world, canvas, "#over");
    assert_eq!(ask(&world, canvas, [20.0, 20.0]), Some(UICanvasTarget::Element(over)));
    assert_eq!(planned(), 1);

    with_canvas_mut(&mut world, canvas, |world, state| {
        state.mark_local(world, over, DirtyFlags::PAINT_DIRTY);
    });
    assert_eq!(ask(&world, canvas, [21.0, 20.0]), Some(UICanvasTarget::Element(over)));
    assert_eq!(planned(), 0, "the paint mark keeps the plan");

    write(&mut world, canvas, "under", "z-index", "3");

    assert_eq!(
        ask(&world, canvas, [22.0, 20.0]),
        Some(UICanvasTarget::Element(under)),
        "the paint mark still waits"
    );
    assert_eq!(planned(), 1);
}

#[test]
fn a_box_put_out_of_reach_or_off_the_canvas_is_not_landed_on_through_a_kept_plan() {
    for (name, value) in [
        ("pointer-events", "none"),
        ("display", "none"),
        ("visibility", "hidden"),
    ] {
        let (mut world, canvas) = world_of(STACK);
        let under = node_index(&world, canvas, "#under");
        let over = node_index(&world, canvas, "#over");
        assert_eq!(ask(&world, canvas, [20.0, 20.0]), Some(UICanvasTarget::Element(over)));
        planned();

        write(&mut world, canvas, "over", name, value);

        assert_eq!(
            ask(&world, canvas, [21.0, 20.0]),
            Some(UICanvasTarget::Element(under)),
            "{name}: {value}"
        );
        assert_eq!(planned(), 1, "{name}");
    }
}

#[test]
fn a_scroll_that_moves_boxes_has_the_canvas_planned_again_before_any_pass() {
    let (mut world, canvas) = world_of(PAGE);
    let scroller = node_index(&world, canvas, "#scroller");
    let spacer = node_index(&world, canvas, "#spacer");
    let inner = node_index(&world, canvas, "#inner");
    assert_eq!(ask(&world, canvas, ON_FIRST_ROW), Some(UICanvasTarget::Element(spacer)));
    assert_eq!((planned(), walked()), (1, 1));

    let moved = with_canvas_mut(&mut world, canvas, |world, state| {
        scroll_to(world, state, scroller, [0.0, 40.0])
    });
    assert_eq!(moved, Some([0.0, 40.0]));

    assert_eq!(ask(&world, canvas, [151.0, 20.0]), Some(UICanvasTarget::Element(inner)));
    assert_eq!(ask(&world, canvas, [152.0, 20.0]), Some(UICanvasTarget::Element(inner)));
    assert_eq!((planned(), walked()), (1, 1), "once for where the rows are now");
}

#[test]
fn a_translation_an_animation_writes_moves_what_the_next_point_lands_on() {
    let (mut world, canvas) = world_of(BOXES);
    let panel = node_index(&world, canvas, "#panel");
    assert_eq!(ask(&world, canvas, ON_PANEL), Some(UICanvasTarget::Element(panel)));
    assert_eq!(planned(), 1);
    let row = descriptor_by_name("translate").expect("a longhand");
    let sampled = row
        .keyframe_value(&style_of(&world, canvas, "moved"))
        .expect("a translation can be sampled");

    world
        .get_component_mut::<UIComputedStyle>(panel)
        .expect("styled")
        .set_keyframe_value(row, &sampled);
    with_canvas_mut(&mut world, canvas, |world, state| {
        state.mark_local(world, panel, DirtyFlags::PAINT_DIRTY);
    });

    assert_ne!(
        ask(&world, canvas, [61.0, 50.0]),
        Some(UICanvasTarget::Element(panel)),
        "the panel is 150 to the right"
    );
    assert_eq!(ask(&world, canvas, [180.0, 50.0]), Some(UICanvasTarget::Element(panel)));
    assert_eq!(planned(), 1, "one plan for where the animation left the panel");
}

#[test]
fn an_opacity_an_animation_writes_has_the_canvas_planned_again() {
    let (mut world, canvas) = world_of(BOXES);
    let panel = node_index(&world, canvas, "#panel");
    ask(&world, canvas, ON_PANEL);
    assert_eq!(planned(), 1);
    let row = descriptor_by_name("opacity").expect("a longhand");

    world
        .get_component_mut::<UIComputedStyle>(panel)
        .expect("styled")
        .set_keyframe_value(row, &acacia_value::Value::Float(0.5));
    with_canvas_mut(&mut world, canvas, |world, state| {
        state.mark_local(world, panel, DirtyFlags::PAINT_DIRTY);
    });

    ask(&world, canvas, [61.0, 50.0]);
    assert_eq!(planned(), 1, "an opacity under one makes a stacking context");
}

#[test]
fn rows_put_in_and_taken_out_are_what_the_points_land_on_before_the_frame_ends() {
    let (mut world, canvas) = input_canvas(&markup("false"), 300, 300);
    with_canvas_mut(&mut world, canvas, |world, state| fill(world, state, 3));
    rest(&mut world, canvas);
    planned();
    // Rows are 20 tall from the top of the list.
    let row_at = |world: &World, at: [f32; 2]| {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(canvas).expect("mounted");
        let list = state.element_handle(world, "list").expect("the list");
        let Some(UICanvasTarget::Element(hit)) = ask(world, canvas, at) else {
            panic!("no row at {at:?}");
        };
        (0..4).find(|&record| {
            state
                .collection_item_handle(world, list, &key(record), "row")
                .and_then(|row| state.resolve(world, row).ok())
                == Some(hit)
        })
    };
    let change = |world: &mut World, change: UICollectionChange| {
        with_canvas_mut(world, canvas, |world, state| {
            apply_presentation_collection_diff(world, state, collection(), &[change]).expect("the change is taken");
        });
        settle_documents(world);
    };
    assert_eq!(row_at(&world, [150.0, 10.0]), Some(0));
    assert_eq!(planned(), 1);

    change(
        &mut world,
        UICollectionChange::Insert {
            after: None,
            record: UICollectionRecord::new(key(3), vec![]),
        },
    );
    assert_eq!(row_at(&world, [151.0, 10.0]), Some(3), "a row put in first");
    assert_eq!(row_at(&world, [151.0, 30.0]), Some(0));
    assert_eq!(planned(), 1, "one plan for the rows as they are now");

    change(&mut world, UICollectionChange::Remove { key: key(3) });
    assert_eq!(row_at(&world, [152.0, 10.0]), Some(0), "and taken out again");
    assert_eq!(planned(), 1);

    change(
        &mut world,
        UICollectionChange::Move {
            key: key(0),
            after: Some(key(1)),
        },
    );
    assert_eq!(
        row_at(&world, [153.0, 10.0]),
        Some(1),
        "the first row moved under the second"
    );
    assert_eq!(planned(), 1);
}

#[test]
fn a_window_of_another_size_or_scale_has_the_canvas_planned_again() {
    let (mut world, canvas) = world_of(PAGE);
    ask(&world, canvas, ON_PANEL);
    assert_eq!(planned(), 1);
    let window = |id, width, scale_factor| WindowState {
        id,
        width,
        height: 100,
        scale_factor,
        ..WindowState::default()
    };
    let set = |world: &mut World, width, scale_factor| {
        let mut windows = Windows::from_primary(window(PRIMARY_WINDOW_ID, width, scale_factor));
        windows.insert(window(SECOND_WINDOW, 200, 1.0));
        world.insert_resource(windows);
        world.insert_resource(window(PRIMARY_WINDOW_ID, width, scale_factor));
        rest(world, canvas);
    };

    set(&mut world, 300, 1.0);
    ask(&world, canvas, [61.0, 50.0]);
    assert_eq!(planned(), 1, "a wider window");

    set(&mut world, 300, 2.0);
    ask(&world, canvas, [62.0, 50.0]);
    assert_eq!(planned(), 1, "a denser screen");

    ask(&world, canvas, [63.0, 50.0]);
    assert_eq!(planned(), 0, "and the plan is kept again");
}

#[test]
fn a_canvas_moved_to_a_window_of_another_size_is_planned_again_before_any_pass() {
    let (mut world, canvas) = world_of(PAGE);
    let window = |id, width| WindowState {
        id,
        width,
        height: 100,
        scale_factor: 1.0,
        ..WindowState::default()
    };
    let mut windows = Windows::from_primary(window(PRIMARY_WINDOW_ID, 200));
    windows.insert(window(SECOND_WINDOW, 300));
    world.insert_resource(windows);
    rest(&mut world, canvas);
    ask(&world, canvas, ON_PANEL);
    planned();

    with_canvas_mut(&mut world, canvas, |_, state| state.target_window = SECOND_WINDOW);

    ask(&world, canvas, [61.0, 50.0]);
    ask(&world, canvas, [62.0, 50.0]);
    assert_eq!(planned(), 1);
}

#[test]
fn a_popup_is_landed_on_where_it_was_last_placed_and_not_once_closed() {
    let (mut world, canvas) = world_of(
        r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#tip { width: 40px; height: 20px; }
</style></head><body><div id="tip"></div></body></html>"#,
    );
    let tip = Some(UICanvasTarget::Element(node_index(&world, canvas, "#tip")));
    let open_at = |world: &mut World, at: [f32; 2]| {
        with_canvas_mut(world, canvas, |world, state| {
            let node = state.query_selector(world, "#tip").expect("mounted");
            assert!(state.open_popup(world, node, UIPopupAnchor::Point(at), BELOW, UIPopupBehavior::default()));
        });
    };

    open_at(&mut world, [60.0, 10.0]);
    rest(&mut world, canvas);
    with_canvas_mut(&mut world, canvas, |world, state| state.place_open_popups(world));
    assert_eq!(ask(&world, canvas, [70.0, 20.0]), tip);
    planned();

    open_at(&mut world, [120.0, 50.0]);
    assert_ne!(ask(&world, canvas, [70.0, 20.0]), tip, "it left that place");
    assert_eq!(planned(), 1, "a popup given another anchor has no place yet");

    with_canvas_mut(&mut world, canvas, |world, state| state.place_open_popups(world));
    assert_eq!(ask(&world, canvas, [130.0, 60.0]), tip);
    assert_eq!(planned(), 1);

    with_canvas_mut(&mut world, canvas, |world, state| {
        let node = state.query_selector(world, "#tip").expect("mounted");
        assert!(state.close_popup(world, node));
    });
    assert_ne!(ask(&world, canvas, [131.0, 60.0]), tip);
    assert_eq!(planned(), 1);
}

#[test]
fn a_derived_box_that_changes_has_the_canvas_planned_again() {
    let (mut world, canvas) = world_of(
        r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#panel { width: 100px; height: 60px; }
#panel::before { content: "x"; position: absolute; z-index: 1; }
</style></head><body><div id="panel"></div></body></html>"#,
    );
    let panel = node_index(&world, canvas, "#panel");
    ask(&world, canvas, ON_PANEL);
    assert_eq!(planned(), 1);
    let reconcile = |world: &mut World, change: fn(&mut ComputedStyle)| {
        with_canvas_mut(world, canvas, |world, state| {
            let derived = state.generated.get(panel, PseudoElement::Before).expect("derived");
            let mut style = derived.computed_style.clone();
            change(&mut style);
            state.reconcile_generated_box(world, panel, PseudoElement::Before, Some(style))
        })
    };

    assert!(!reconcile(&mut world, |_| {}));
    ask(&world, canvas, [61.0, 50.0]);
    assert_eq!(planned(), 0, "the same box as before");

    assert!(reconcile(&mut world, |style| style.z_index = ZIndex::Integer(-1)));
    ask(&world, canvas, [62.0, 50.0]);
    assert_eq!(planned(), 1, "another z-index");

    assert!(reconcile(&mut world, |style| {
        style.content = GeneratedContent::Text("longer".to_owned());
    }));
    ask(&world, canvas, [63.0, 50.0]);
    assert_eq!(planned(), 1, "another text");
}

#[test]
fn an_input_that_becomes_a_field_has_the_canvas_planned_again() {
    let (mut world, canvas) = world_of(
        r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
</style></head><body><input id="control" type="button" value="x"></body></html>"#,
    );
    let control = node_index(&world, canvas, "#control");
    ask(&world, canvas, ON_PANEL);
    assert_eq!(planned(), 1);

    with_canvas_mut(&mut world, canvas, |world, state| {
        assert!(state.set_value_slot(world, control, "type", "text"));
    });

    ask(&world, canvas, [61.0, 50.0]);
    ask(&world, canvas, [62.0, 50.0]);
    assert_eq!(planned(), 1, "a field clips its text, a button does not");
}

#[test]
fn an_inline_box_that_starts_or_stops_showing_an_image_has_the_canvas_planned_again() {
    let (mut world, canvas) = world_of(
        r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
</style></head><body><span id="badge">badge</span></body></html>"#,
    );
    let badge = node_index(&world, canvas, "#badge");
    ask(&world, canvas, ON_PANEL);
    assert_eq!(planned(), 1);
    let show = |world: &mut World, source: Option<&str>| {
        with_canvas_mut(world, canvas, |world, state| {
            let source = source.map(|key| UIImageSource::Key(key.to_owned()));
            assert!(state.set_image_source_slot(world, badge, source));
        });
    };

    show(&mut world, Some("a.png"));
    ask(&world, canvas, [61.0, 50.0]);
    assert_eq!(planned(), 1, "an image is one atomic box");

    show(&mut world, Some("b.png"));
    ask(&world, canvas, [62.0, 50.0]);
    assert_eq!(planned(), 0, "another image is the same box");

    show(&mut world, None);
    ask(&world, canvas, [63.0, 50.0]);
    assert_eq!(planned(), 1);
}

#[test]
fn other_fonts_have_the_canvas_planned_again() {
    let (mut world, canvas) = world_of(PAGE);
    ask(&world, canvas, ON_PANEL);
    assert_eq!(planned(), 1);
    let fonts = acacia_text::FontSystem::new().metrics_source();
    let measure_in = |world: &mut World| {
        with_canvas_mut(world, canvas, |world, state| {
            crate::systems::style::restyle_font_metric_readers(world, state, &fonts);
        });
    };

    measure_in(&mut world);
    ask(&world, canvas, [61.0, 50.0]);
    assert_eq!(planned(), 1, "a field is clipped to a line of its font");

    measure_in(&mut world);
    ask(&world, canvas, [62.0, 50.0]);
    assert_eq!(planned(), 0, "the same fonts");
}

#[test]
fn rows_moved_twice_before_a_pass_have_the_canvas_planned_for_each() {
    let (mut world, canvas) = input_canvas(&markup("false"), 300, 300);
    with_canvas_mut(&mut world, canvas, |world, state| fill(world, state, 3));
    rest(&mut world, canvas);
    planned();

    for (step, after) in [(0, 1), (1, 2)] {
        let moved = UICollectionChange::Move {
            key: key(0),
            after: Some(key(after)),
        };
        with_canvas_mut(&mut world, canvas, |world, state| {
            apply_presentation_collection_diff(world, state, collection(), &[moved]).expect("the change is taken");
        });
        ask(&world, canvas, [150.0 + step as f32, 10.0]);
        assert_eq!(planned(), 1, "move {step}");
    }
}

#[test]
fn a_style_counts_a_restack_exactly_when_a_longhand_the_plan_reads_is_written() {
    let counts = Arc::new(UIMarkCounts::default());
    let mut style = UIComputedStyle::new(Arc::clone(&counts));
    let row = |name| descriptor_by_name(name).expect("a longhand");
    let declared = |name| {
        row(name)
            .computed_declaration(&ComputedStyle::default())
            .expect("declared")
    };
    let mut seen = counts.restacks();
    let mut restacked = || {
        let before = std::mem::replace(&mut seen, counts.restacks());
        seen - before
    };

    style.set_computed(ComputedStyle::default());
    assert_eq!(restacked(), 0, "the same style");
    style.set_computed(ComputedStyle {
        z_index: ZIndex::Integer(2),
        ..ComputedStyle::default()
    });
    assert_eq!(restacked(), 1);

    style.apply_longhand(row("color"), &declared("color"));
    assert_eq!(restacked(), 0);
    style.apply_longhand(row("z-index"), &declared("z-index"));
    assert_eq!(restacked(), 1);
    assert_eq!(style.computed().z_index, ZIndex::Auto);

    style.set_keyframe_value(row("opacity"), &acacia_value::Value::Float(0.5));
    assert_eq!(restacked(), 1);
    assert_eq!(style.computed().opacity, 0.5);

    let hidden = OverflowAxes {
        x: Overflow::Hidden,
        y: Overflow::Hidden,
    };
    style.set_overflow(hidden);
    assert_eq!(restacked(), 1);
    style.set_overflow(hidden);
    assert_eq!(restacked(), 0);
    assert_eq!(style.computed().overflow(), hidden);

    style.set_root_font(20.0, 30.0);
    style.set_material_property("glow", Some(acacia_value::Value::Float(1.0)));
    style.set_material_property("glow", None);
    assert_eq!(restacked(), 0, "the plan reads none of them");
    assert_eq!(
        (style.computed().root_font_size, style.computed().root_line_height),
        (20.0, 30.0)
    );
}

#[test]
fn an_entity_counts_a_restack_when_it_scrolls_is_copied_or_goes() {
    let counts = Arc::new(UIMarkCounts::default());
    let mut layout = UILayoutState::new(Arc::clone(&counts));
    layout.clear(DirtyFlags::all());
    let mut seen = counts.restacks();
    let mut restacked = || {
        let before = std::mem::replace(&mut seen, counts.restacks());
        seen - before
    };

    layout.set_scroll_offset([0.0, 4.0]);
    assert_eq!(restacked(), 1);
    layout.set_scroll_offset([0.0, 4.0]);
    assert_eq!(restacked(), 0, "it is there already");

    let copy = layout.clone();
    assert_eq!(copy.scroll_offset(), [0.0, 4.0]);
    assert_eq!(restacked(), 1);
    drop(copy);
    assert_eq!(restacked(), 1);
}

#[test]
fn a_popup_written_as_open_that_opens_while_its_box_waits_for_layout_is_planned_for() {
    let (mut world, canvas) = world_of(
        r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#tip { width: 40px; height: 20px; }
</style></head><body><div id="tip" open="true"></div></body></html>"#,
    );
    let tip = node_index(&world, canvas, "#tip");
    with_canvas_mut(&mut world, canvas, |world, state| {
        state.mark_dirty_slot(world, tip, DirtyFlags::all());
    });
    ask(&world, canvas, ON_PANEL);
    assert_eq!(planned(), 1);

    with_canvas_mut(&mut world, canvas, |world, state| {
        let anchor = UIPopupAnchor::Point([60.0, 10.0]);
        assert!(state.open_popup(world, tip, anchor, BELOW, UIPopupBehavior::default()));
    });

    ask(&world, canvas, [61.0, 50.0]);
    assert_eq!(planned(), 1, "nothing it wrote or marked was new, and it left the flow");
}
