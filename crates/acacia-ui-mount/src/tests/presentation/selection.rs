// -----------------------------------------------------------------------
// Selection: the mode an element declares decides what it offers
// -----------------------------------------------------------------------

/// A single-selection element holds one selection with two spellings. Writing
/// the position clears the key and writing the key clears the position, so the
/// element never reports a position and a key that disagree.
#[test]
fn a_single_selection_holds_one_spelling_at_a_time() {
    let (mut world, mut state) = controls_state();
    let menu = handle(&world, &state, "menu");

    assert_eq!(presentation_selected_index(&world, &state, menu), Ok(None));
    assert_eq!(presentation_selected_key(&world, &state, menu), Ok(None));

    assert_eq!(
        set_presentation_selected_index(&mut world, &mut state, menu, Some(2)),
        Ok(true)
    );
    assert_eq!(presentation_selected_index(&world, &state, menu), Ok(Some(2)));
    assert_eq!(presentation_selected_key(&world, &state, menu), Ok(None));
    assert_eq!(
        set_presentation_selected_index(&mut world, &mut state, menu, Some(2)),
        Ok(false)
    );

    let key = UISelectionKey::Text("second".to_owned());
    assert_eq!(
        set_presentation_selected_key(&mut world, &mut state, menu, Some(key.clone())),
        Ok(true)
    );
    assert_eq!(presentation_selected_key(&world, &state, menu), Ok(Some(key)));
    assert_eq!(
        presentation_selected_index(&world, &state, menu),
        Ok(None),
        "a key was written, so there is no position to report"
    );

    assert_eq!(
        set_presentation_selected_key(&mut world, &mut state, menu, None),
        Ok(true)
    );
    assert_eq!(presentation_selected_key(&world, &state, menu), Ok(None));
}

/// A position before the first record names nothing, and nothing is what
/// selecting nothing is spelled with.
#[test]
fn a_negative_position_is_refused_rather_than_stored() {
    let (mut world, mut state) = controls_state();
    let menu = handle(&world, &state, "menu");
    assert_eq!(
        set_presentation_selected_index(&mut world, &mut state, menu, Some(3)),
        Ok(true)
    );
    assert_eq!(
        set_presentation_selected_index(&mut world, &mut state, menu, Some(-1)),
        Err(UICommandError::WrongValueKind)
    );
    assert_eq!(
        presentation_selected_index(&world, &state, menu),
        Ok(Some(3)),
        "a refused write keeps what was selected"
    );
}

/// A multiple-selection element holds a set of keys, in the order it was given
/// them, and the same key twice is not a set.
#[test]
fn a_multiple_selection_holds_the_keys_it_was_given() {
    let (mut world, mut state) = controls_state();
    let tags = handle(&world, &state, "tags");
    let keys = [UISelectionKey::Integer(4), UISelectionKey::Integer(9)];

    assert_eq!(presentation_selected_keys(&world, &state, tags), Ok(Vec::new()));
    assert_eq!(
        set_presentation_selected_keys(&mut world, &mut state, tags, &keys),
        Ok(true)
    );
    assert_eq!(
        presentation_selected_keys(&world, &state, tags),
        Ok(keys.to_vec())
    );
    assert_eq!(
        set_presentation_selected_keys(&mut world, &mut state, tags, &keys),
        Ok(false)
    );

    let repeated = [UISelectionKey::Integer(4), UISelectionKey::Integer(4)];
    assert_eq!(
        set_presentation_selected_keys(&mut world, &mut state, tags, &repeated),
        Err(UICommandError::WrongValueKind)
    );
    assert_eq!(
        presentation_selected_keys(&world, &state, tags),
        Ok(keys.to_vec()),
        "a refused write keeps what was selected"
    );
}

/// The mode an element declares is the whole rule: it offers exactly the
/// facets that mode names, and an element that declares no mode offers none.
#[test]
fn the_declared_mode_decides_which_selection_facets_exist() {
    let (mut world, mut state) = controls_state();
    let menu = handle(&world, &state, "menu");
    let tags = handle(&world, &state, "tags");
    let plain = handle(&world, &state, "plain");
    let keys = [UISelectionKey::Integer(1)];

    assert_eq!(
        presentation_selected_keys(&world, &state, menu),
        Err(UICommandError::WrongValueKind),
        "an element that selects one record has no set of keys"
    );
    assert_eq!(
        set_presentation_selected_keys(&mut world, &mut state, menu, &keys),
        Err(UICommandError::PropertyNotWritable)
    );
    assert_eq!(
        presentation_selected_index(&world, &state, tags),
        Err(UICommandError::WrongValueKind),
        "an element that selects several records has no single position"
    );
    assert_eq!(
        set_presentation_selected_index(&mut world, &mut state, tags, Some(0)),
        Err(UICommandError::PropertyNotWritable)
    );
    assert_eq!(
        presentation_selected_key(&world, &state, tags),
        Err(UICommandError::WrongValueKind)
    );

    for refusal in [
        presentation_selected_index(&world, &state, plain).err(),
        presentation_selected_key(&world, &state, plain).err(),
        presentation_selected_keys(&world, &state, plain).err(),
    ] {
        assert_eq!(refusal, Some(UICommandError::WrongValueKind));
    }
    assert_eq!(
        set_presentation_selected_index(&mut world, &mut state, plain, Some(0)),
        Err(UICommandError::PropertyNotWritable)
    );
    assert_eq!(
        set_presentation_selected_key(&mut world, &mut state, plain, None),
        Err(UICommandError::PropertyNotWritable)
    );
    assert_eq!(
        set_presentation_selected_keys(&mut world, &mut state, plain, &keys),
        Err(UICommandError::PropertyNotWritable)
    );
}

#[test]
fn single_select_selection_accepts_valid_positions_and_rejects_past_end() {
    let (mut world, mut state) = mounted(concat!(
        r#"<!DOCTYPE html><html><body><select id="pick">"#,
        r#"<option value="a">A</option><option value="b">B</option>"#,
        r#"</select></body></html>"#,
    ));
    let pick = handle(&world, &state, "pick");
    assert_eq!(
        set_presentation_selected_index(&mut world, &mut state, pick, Some(1)),
        Ok(true)
    );
    assert_eq!(presentation_selected_index(&world, &state, pick), Ok(Some(1)));
    assert_eq!(
        set_presentation_selected_index(&mut world, &mut state, pick, Some(2)),
        Err(UICommandError::WrongValueKind)
    );
}
