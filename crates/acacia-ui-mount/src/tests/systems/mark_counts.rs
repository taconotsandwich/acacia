//! A canvas counts the marks its entities carry, and the count is none
//! exactly when no entity of it carries one.

use std::sync::Arc;

use super::*;
use crate::components::{UIComputedStyle, UILayoutState, UIMarkCounts};
use crate::ecs_dom::collect_pre_order;
use crate::systems::scroll::bar::{BarHover, Part, hover};
use crate::systems::ui_semantics_system;
use crate::test_support::systems::keyed::{collection, fill, key, markup};
use crate::test_support::systems::{settle_documents, with_canvas_mut};
use crate::{UICollectionChange, UICollectionRecord, apply_presentation_collection_diff};
use acacia_ui_layout::DirtyFlags;

const EACH: [DirtyFlags; 4] = [
    DirtyFlags::STYLE_DIRTY,
    DirtyFlags::LAYOUT_DIRTY,
    DirtyFlags::PAINT_DIRTY,
    DirtyFlags::SEMANTICS_DIRTY,
];

/// The marks `counts` holds any of.
fn counted(counts: &UIMarkCounts) -> DirtyFlags {
    EACH.into_iter()
        .filter(|&flag| counts.any(flag))
        .fold(DirtyFlags::empty(), |all, flag| all | flag)
}

#[test]
fn an_entity_is_counted_for_the_marks_it_carries_and_no_longer_when_it_goes() {
    let counts = Arc::new(UIMarkCounts::default());
    assert_eq!(counted(&counts), DirtyFlags::empty());

    let mut first = UILayoutState::new(Arc::clone(&counts));
    assert_eq!(first.dirty(), DirtyFlags::all(), "no pass has seen a new entity");
    assert_eq!(counted(&counts), DirtyFlags::all());

    first.clear(DirtyFlags::all());
    assert_eq!(counted(&counts), DirtyFlags::empty());
    first.clear(DirtyFlags::PAINT_DIRTY);
    first.mark_exactly(DirtyFlags::empty());
    assert_eq!(
        counted(&counts),
        DirtyFlags::empty(),
        "a mark not carried is not taken twice"
    );

    first.mark_exactly(DirtyFlags::PAINT_DIRTY);
    first.mark_exactly(DirtyFlags::PAINT_DIRTY);
    assert_eq!(counted(&counts), DirtyFlags::PAINT_DIRTY);
    first.clear(DirtyFlags::PAINT_DIRTY);
    assert_eq!(
        counted(&counts),
        DirtyFlags::empty(),
        "a mark made twice is carried once"
    );

    first.mark(DirtyFlags::LAYOUT_DIRTY);
    assert_eq!(first.dirty(), DirtyFlags::LAYOUT_DIRTY | DirtyFlags::SEMANTICS_DIRTY);
    let second = first.clone();
    first.clear(DirtyFlags::all());
    assert_eq!(
        counted(&counts),
        DirtyFlags::LAYOUT_DIRTY | DirtyFlags::SEMANTICS_DIRTY,
        "the copy carries what the original did"
    );
    drop(second);
    assert_eq!(
        counted(&counts),
        DirtyFlags::empty(),
        "an entity that is gone carries nothing"
    );

    first.mark(DirtyFlags::STYLE_DIRTY);
    drop(first);
    assert_eq!(counted(&counts), DirtyFlags::empty());
}

/// Whether the canvas says it waits for `flags`, checked against a walk of
/// its document.
fn waits(world: &World, canvas: acacia_core::Entity, flags: DirtyFlags) -> bool {
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).expect("mounted");
    let says = state.any_dirty(world, flags);
    let walked = collect_pre_order(world, state.root()).into_iter().any(|node| {
        world
            .get::<UILayoutState>(node)
            .is_some_and(|layout| layout.dirty().intersects(flags))
    });
    assert_eq!(says, walked, "the canvas and its entities disagree about {flags:?}");
    says
}

/// Bring `canvas` to where a frame leaves it.
fn rest(world: &mut World, canvas: acacia_core::Entity) {
    settle_documents(world);
    ui_semantics_system(world);
    with_canvas_mut(world, canvas, |world, state| {
        for node in collect_pre_order(world, state.root()) {
            state.clear_dirty(world, node, DirtyFlags::PAINT_DIRTY);
        }
    });
}

#[test]
fn a_canvas_at_rest_counts_no_mark_and_each_mark_is_counted_until_taken() {
    let (mut world, canvas) = input_canvas(&markup("false"), 300, 300);
    with_canvas_mut(&mut world, canvas, |world, state| fill(world, state, 3));
    assert!(waits(&world, canvas, DirtyFlags::all()), "nothing has run yet");
    rest(&mut world, canvas);
    let store = world.resource::<UIDocumentStore>();
    assert_eq!(
        counted(&store.get(canvas).expect("mounted").marks),
        DirtyFlags::empty(),
        "every entity made for the canvas was seen by every pass"
    );
    drop(store);
    let root = world.resource::<UIDocumentStore>().get(canvas).expect("mounted").root();

    for flag in EACH {
        with_canvas_mut(&mut world, canvas, |world, state| {
            state.mark_local(world, root, flag);
        });
        assert!(waits(&world, canvas, flag));
        assert!(
            waits(&world, canvas, DirtyFlags::SEMANTICS_DIRTY),
            "every mark stales the meaning"
        );
        with_canvas_mut(&mut world, canvas, |world, state| {
            state.clear_dirty(world, root, DirtyFlags::all());
        });
        assert!(!waits(&world, canvas, DirtyFlags::all()));
    }
}

#[test]
fn a_bar_hovered_marks_its_box_for_paint_alone() {
    let (mut world, canvas) = input_canvas(&markup("false"), 300, 300);
    with_canvas_mut(&mut world, canvas, |world, state| fill(world, state, 3));
    rest(&mut world, canvas);
    let root = world.resource::<UIDocumentStore>().get(canvas).expect("mounted").root();

    with_canvas_mut(&mut world, canvas, |world, state| {
        let over = BarHover {
            axis: 1,
            part: Part::Thumb,
            pressed: None,
        };
        hover(world, state, Some((root, over)));
    });
    assert!(waits(&world, canvas, DirtyFlags::PAINT_DIRTY));
    assert!(!waits(&world, canvas, DirtyFlags::all() - DirtyFlags::PAINT_DIRTY));
}

#[test]
fn rows_put_in_and_taken_out_leave_no_mark_counted_after_their_frame() {
    let (mut world, canvas) = input_canvas(&markup("false"), 300, 300);
    with_canvas_mut(&mut world, canvas, |world, state| fill(world, state, 3));
    rest(&mut world, canvas);
    let change = |world: &mut World, change: UICollectionChange| {
        with_canvas_mut(world, canvas, |world, state| {
            apply_presentation_collection_diff(world, state, collection(), &[change]).expect("the change is taken");
        });
    };

    change(
        &mut world,
        UICollectionChange::Insert {
            after: None,
            record: UICollectionRecord::new(key(3), vec![]),
        },
    );
    assert!(
        waits(&world, canvas, DirtyFlags::STYLE_DIRTY),
        "a new row waits for every pass"
    );
    rest(&mut world, canvas);
    assert!(!waits(&world, canvas, DirtyFlags::all()));

    change(&mut world, UICollectionChange::Remove { key: key(3) });
    assert!(waits(&world, canvas, DirtyFlags::LAYOUT_DIRTY));
    rest(&mut world, canvas);
    let store = world.resource::<UIDocumentStore>();
    assert_eq!(
        counted(&store.get(canvas).expect("mounted").marks),
        DirtyFlags::empty(),
        "a row taken out carries nothing into the count"
    );
}

#[test]
fn an_opacity_the_compositor_carries_is_counted_until_taken_back_or_its_entity_goes() {
    let counts = Arc::new(UIMarkCounts::default());
    let mut first = UIComputedStyle::new(Arc::clone(&counts));
    assert!(!counts.composited());

    first.set_compositor_opacity(Some(0.5));
    first.set_compositor_opacity(Some(0.25));
    assert_eq!(first.compositor_opacity(), Some(0.25));
    assert!(counts.composited());
    first.set_compositor_opacity(None);
    first.set_compositor_opacity(None);
    assert!(!counts.composited(), "an opacity that moved is carried once");

    first.set_compositor_opacity(Some(0.5));
    let second = first.clone();
    first.set_compositor_opacity(None);
    assert!(counts.composited(), "the copy carries what the original did");
    drop(second);
    assert!(!counts.composited(), "an entity that is gone carries nothing");

    first.set_compositor_opacity(Some(0.5));
    drop(first);
    assert!(!counts.composited());
}

#[test]
fn a_canvas_says_whether_the_compositor_carries_an_opacity_on_it() {
    let (mut world, canvas) = input_canvas(&markup("false"), 300, 300);
    settle_documents(&mut world);
    let root = with_canvas_mut(&mut world, canvas, |_, state| {
        assert!(!state.any_composited());
        state.root()
    });

    world
        .get_component_mut::<UIComputedStyle>(root)
        .expect("styled")
        .set_compositor_opacity(Some(0.5));
    with_canvas_mut(&mut world, canvas, |_, state| assert!(state.any_composited()));

    world
        .get_component_mut::<UIComputedStyle>(root)
        .expect("styled")
        .set_compositor_opacity(None);
    with_canvas_mut(&mut world, canvas, |_, state| assert!(!state.any_composited()));
}
