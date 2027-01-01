// A split view's separator is a handle along the whole of its length: a press
// anywhere on it takes hold, and the drag that follows moves it by as much as
// the pointer moved.

use super::*;

const PAGE: &str = concat!(
    r#"<!DOCTYPE html><html><head><style>
html, body { width: 100%; height: 100%; margin: 0; padding: 0; }
acacia-split-view { width: 200px; height: 80px; }
#first { min-width: 60px; max-width: 120px; }
#second { min-width: 80px; }
</style></head><body><acacia-split-view id="split" value="0.5">"#,
    r#"<div id="first"></div><div id="second"></div></acacia-split-view></body></html>"#,
);

fn first_width(world: &World, entity: acacia_core::Entity) -> f32 {
    let first = node_index(world, entity, "#first");
    canvas(world, entity)
        .layout_rect(world, first)
        .expect("the first pane is laid out")
        .width()
}

#[test]
fn a_press_anywhere_along_the_separator_drags_it() {
    for y in [10.0, 40.0, 70.0] {
        let (mut world, entity) = navigation_world(PAGE);
        assert_eq!(first_width(&world, entity), 97.0);
        let x = 97.0 + controls::split::THICKNESS / 2.0;

        report_pointer(&mut world, PRIMARY_WINDOW_ID, [x, y], &["LeftButton"]);
        report_pointer(&mut world, PRIMARY_WINDOW_ID, [x + 10.0, y], &["LeftButton"]);
        report_pointer(&mut world, PRIMARY_WINDOW_ID, [x + 10.0, y], &[]);
        settle_documents(&mut world);

        let width = first_width(&world, entity);
        assert!(
            (width - 107.0).abs() < 0.01,
            "a press {y} pixels down the separator drags it 10 pixels, to {width}"
        );
    }
}

#[test]
fn non_split_containers_and_disabled_splits_do_not_start_a_separator_drag() {
    let non_split = r#"<!DOCTYPE html><html><head><style>
html, body { width: 100%; height: 100%; margin: 0; padding: 0; }
#pair { display: flex; gap: 6px; width: 200px; height: 80px; }
#first, #second { width: 97px; height: 80px; }
</style></head><body><div id="pair"><div id="first"></div><div id="second"></div></div></body></html>"#;
    let (mut world, entity) = navigation_world(non_split);
    assert_eq!(first_width(&world, entity), 97.0);
    let x = 97.0 + controls::split::THICKNESS / 2.0;
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [x, 40.0], &["LeftButton"]);
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [x + 10.0, 40.0], &["LeftButton"]);
    assert!(
        addressed(&world, (UIEventId::Input, UIEventPhase::End)).is_empty(),
        "a non-split container must not emit Input from a gap drag"
    );
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [x + 10.0, 40.0], &[]);
    assert!(
        addressed_change(&world, UIPropertyId::VALUE).is_empty(),
        "a non-split container must not emit Change on release"
    );

    let (mut world, entity) = navigation_world(PAGE);
    let set_enabled = |world: &mut World, enabled: bool| {
        let handle = canvas(world, entity).element_handle(world, "split").unwrap();
        with_canvas_mut(world, entity, |world, state| {
            assert_eq!(
                acacia_ui_mount::set_presentation_enabled(world, state, handle, enabled),
                Ok(true)
            );
        });
        settle_documents(world);
    };
    set_enabled(&mut world, false);
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [x, 40.0], &["LeftButton"]);
    set_enabled(&mut world, true);
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [x + 10.0, 40.0], &["LeftButton"]);
    assert!(
        addressed(&world, (UIEventId::Input, UIEventPhase::End)).is_empty(),
        "re-enabling a split mid-hold must not revive a press that happened while disabled"
    );
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [x + 10.0, 40.0], &[]);
    settle_documents(&mut world);
    assert_eq!(first_width(&world, entity), 97.0);
}

#[test]
fn a_scaled_split_view_separator_drags_by_the_pointer_delta() {
    let (mut world, entity) = navigation_world(PAGE);
    world.insert_resource(acacia_ui_mount::UIMediaPreferences::default());
    world
        .resource_mut::<acacia_ui_mount::UIMediaPreferences>()
        .set_text_scale(2.0)
        .unwrap();
    settle_documents(&mut world);

    // At 2x text scale the 0.375em separator gap is 12px, leaving 188px split 50/50.
    assert_eq!(first_width(&world, entity), 94.0);
    let x = 94.0 + 6.0;
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [x, 40.0], &["LeftButton"]);
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [x + 10.0, 40.0], &["LeftButton"]);
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [x + 10.0, 40.0], &[]);
    settle_documents(&mut world);

    let width = first_width(&world, entity);
    assert!(
        (width - 104.0).abs() < 0.01,
        "dragging a scaled separator by 10px moves the pane to 104px, got {width}"
    );
}
