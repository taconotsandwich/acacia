// -----------------------------------------------------------------------
// Text ranges: runs of a field's value a script draws in classes of their own
// -----------------------------------------------------------------------

/// A field holding "aéb" under a sheet with one class a range may take and
/// one it may not, next to an element that is not a field.
fn ranged_state() -> (World, MountedUIInstance) {
    mounted(concat!(
        r#"<!DOCTYPE html><html><head><style>"#,
        r#".kw { color: #00ff00; font-weight: 700; } "#,
        r#".pad { color: #00ff00; padding: 2px; }"#,
        r#"</style></head><body>"#,
        r#"<input id="f" type="text" value="aéb"></input>"#,
        r#"<div id="plain">aéb</div>"#,
        r#"</body></html>"#,
    ))
}

fn stored_ranges(world: &World, state: &MountedUIInstance, element: UIElementId) -> Vec<(usize, usize)> {
    let node = element_of(world, state, element).unwrap();
    world
        .get::<crate::components::UIControlState>(node)
        .unwrap()
        .text_ranges
        .iter()
        .map(|range| (range.source.start, range.source.end))
        .collect()
}

/// A range is stored with what its class resolved to, and writing the same
/// list again changes nothing.
#[test]
fn text_ranges_are_stored_with_their_resolved_class() {
    let (mut world, mut state) = ranged_state();
    let field = handle(&world, &state, "f");

    assert_eq!(
        set_presentation_text_ranges(&mut world, &mut state, field, &[(1..3, "kw")]),
        Ok(true)
    );
    let node = element_of(&world, &state, field).unwrap();
    {
        let control = world.get::<crate::components::UIControlState>(node).unwrap();
        let stored = &control.text_ranges;
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].source, 1..3);
        assert_eq!(stored[0].class.font_weight, Some(700));
        assert!(stored[0].class.color.is_some());
    }
    assert!(
        world
            .get::<crate::components::UILayoutState>(node)
            .unwrap()
            .dirty
            .contains(DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY),
        "a range can change the weight, so the field is shaped again"
    );
    assert_eq!(
        set_presentation_text_ranges(&mut world, &mut state, field, &[(1..3, "kw")]),
        Ok(false)
    );
    assert_eq!(
        set_presentation_text_ranges(&mut world, &mut state, field, &[]),
        Ok(true)
    );
    assert!(stored_ranges(&world, &state, field).is_empty());
}

/// Anything wrong with one range refuses the whole list and keeps what the
/// field had, so a field never draws part of what was asked.
#[test]
fn a_text_range_list_with_anything_wrong_is_refused_whole() {
    let (mut world, mut state) = ranged_state();
    let field = handle(&world, &state, "f");
    assert_eq!(
        set_presentation_text_ranges(&mut world, &mut state, field, &[(0..1, "kw")]),
        Ok(true)
    );

    // Written as a struct, since a reversed range literal is what it tests.
    let reversed = std::ops::Range { start: 2, end: 1 };
    let refused: [&[(std::ops::Range<usize>, &str)]; 6] = [
        &[(0..1, "kw"), (1..2, "missing")],
        &[(0..1, "pad")],
        &[(reversed, "kw")],
        &[(0..2, "kw")],
        &[(0..9, "kw")],
        &[(1..3, "kw"), (0..1, "kw")],
    ];
    for ranges in refused {
        assert_eq!(
            set_presentation_text_ranges(&mut world, &mut state, field, ranges),
            Err(UICommandError::WrongValueKind),
            "{ranges:?}"
        );
        assert_eq!(stored_ranges(&world, &state, field), [(0, 1)], "{ranges:?}");
    }
    assert_eq!(
        set_presentation_text_ranges(&mut world, &mut state, field, &[(0..1, "kw"), (1..3, "kw")]),
        Ok(true),
        "ranges may touch"
    );
}

/// Only a field draws ranges: an element whose text is laid out as a document
/// is not a run of one value.
#[test]
fn text_ranges_are_not_writable_off_a_text_field() {
    let (mut world, mut state) = ranged_state();
    let plain = handle(&world, &state, "plain");
    assert_eq!(
        set_presentation_text_ranges(&mut world, &mut state, plain, &[(0..1, "kw")]),
        Err(UICommandError::PropertyNotWritable)
    );
}
