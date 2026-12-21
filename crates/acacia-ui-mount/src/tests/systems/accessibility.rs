// What the platform is told a window means, and what it may ask back.
//
// These drive a real canvas through the ordinary frame and then read the
// exchange in acacia-window, the way a backend reads it. Nothing here reaches
// past that boundary: what a screen reader would be handed is what is asserted,
// and a request is made the way a backend makes one.

use acacia_window::WindowAccessibilityRole;

#[test]
fn a_window_is_one_tree_with_its_canvases_under_it() {
    let (mut world, entity) = accessible_canvas(CANVAS_DOC, 200, 100, 1.0);
    let update = publish(&mut world).expect("a window carrying a canvas has something to say");

    // The window itself is the root a reader lands on, sized as the platform
    // measures it.
    let root = update.root.expect("a published window has a root");
    let window = stated(&update, root);
    assert_eq!(window.role, WindowAccessibilityRole::Window);
    assert_eq!(window.bounds, [0.0, 0.0, 200.0, 100.0]);

    // The canvas hangs under it with a published opaque id distinct from the
    // window root, and is a group rather than a second window.
    let canvas_root = canvas(&world, entity)
        .semantics()
        .root
        .expect("a mounted canvas has a semantic root");
    let canvas_id = platform_id_for(&world, canvas_root);
    assert_ne!(canvas_id, root);
    assert_eq!(window.children, vec![canvas_id]);
    assert_eq!(
        stated(&update, canvas_id).role,
        WindowAccessibilityRole::Group
    );

    // Everything the canvas means is in the same tree.
    let greeting = stated(&update, platform_id(&world, entity, "greeting"));
    assert_eq!(greeting.role, WindowAccessibilityRole::Label);
    assert_eq!(greeting.name.as_deref(), Some("Hello"));
}

#[test]
fn a_box_is_stated_in_the_pixels_the_platform_measures_in() {
    let (mut world, entity) = accessible_canvas(CANVAS_DOC, 400, 200, 2.0);
    let update = publish(&mut world).expect("a window carrying a canvas has something to say");

    // A canvas states its boxes in its own layout space. The platform is told
    // the same box in physical window pixels, which on a 2x display is twice
    // as far along and twice as big.
    let tree = canvas(&world, entity).semantics().clone();
    let greeting = named(&tree, "Hello");
    assert_eq!(greeting.bounds[2], 80.0, "80 logical pixels wide");

    let on_window = stated(&update, platform_id_for(&world, greeting.id));
    assert_eq!(
        on_window.bounds,
        [
            greeting.bounds[0] * 2.0,
            greeting.bounds[1] * 2.0,
            160.0,
            40.0,
        ]
    );
    assert_eq!(
        stated_root_size(&update),
        [400.0, 200.0],
        "the window is stated in the same pixels"
    );
}

#[test]
fn recycled_collection_rows_issue_fresh_opaque_ids_and_retire_old_ones() {
    let markup = concat!(
        "<!DOCTYPE html><html><head><style>",
        "html, body { margin: 0; width: 300px; height: 200px; }",
        ".row { width: 200px; height: 24px; }",
        "</style><template name=\"row\">",
        "<button id=\"row\" class=\"row\" acacia-item-key=\"$key\" acacia-bind-text=\"$item.label\"></button>",
        "</template></head><body>",
        "<acacia-list-view id=\"list\" acacia-items=\"items\" acacia-item-template=\"row\"></acacia-list-view>",
        "</body></html>",
    );
    let collection = acacia_ui_api::UICollectionId::from_name("items");
    let label = acacia_ui_api::UICollectionFieldId::from_name("label");
    let key = |id: i64| crate::mounted::UISelectionKey::Integer(id);
    let make = |id: i64, text: &str| {
        crate::mounted::UICollectionRecord::new(key(id), vec![(label, crate::UIBindingValue::text(text.to_owned()))])
    };

    let (mut world, entity) = accessible_canvas(markup, 300, 200, 1.0);
    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        crate::replace_presentation_collection(world, state, collection, vec![make(1, "Alpha"), make(2, "Beta")])
            .unwrap();
    });
    let update = publish(&mut world).expect("first publish");
    let list_id = canvas(&world, entity).element_handle(&world, "list").unwrap();
    let old_beta = canvas(&world, entity)
        .collection_item_handle(&world, list_id, &key(2), "row")
        .unwrap();
    let old_beta_platform = platform_id_for(&world, old_beta);
    assert_eq!(stated(&update, old_beta_platform).name.as_deref(), Some("Beta"));
    assert_eq!(
        crate::systems::accessibility::resolve_accessibility_node(
            &world.resource::<UIDocumentStore>(),
            old_beta_platform,
        ),
        Some((entity, old_beta))
    );

    // Park Beta's copy, then reuse that pooled slot for Gamma.
    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        crate::replace_presentation_collection(world, state, collection, vec![make(1, "Alpha")]).unwrap();
    });
    publish(&mut world).expect("shrinking removes Beta");
    assert_eq!(
        crate::systems::accessibility::resolve_accessibility_node(
            &world.resource::<UIDocumentStore>(),
            old_beta_platform,
        ),
        None,
        "released row id must be retired"
    );

    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        crate::replace_presentation_collection(world, state, collection, vec![make(1, "Alpha"), make(3, "Gamma")])
            .unwrap();
    });
    let recycled_update = publish(&mut world).expect("recycled row publishes");
    let gamma = canvas(&world, entity)
        .collection_item_handle(&world, list_id, &key(3), "row")
        .unwrap();
    assert_eq!(gamma.index(), old_beta.index(), "Gamma reused Beta's pooled slot");
    assert_ne!(gamma.generation(), old_beta.generation());
    let gamma_platform = platform_id_for(&world, gamma);
    assert_ne!(gamma_platform, old_beta_platform);
    assert_eq!(stated(&recycled_update, gamma_platform).name.as_deref(), Some("Gamma"));
    assert_eq!(
        crate::systems::accessibility::resolve_accessibility_node(
            &world.resource::<UIDocumentStore>(),
            gamma_platform,
        ),
        Some((entity, gamma))
    );
    assert_eq!(
        crate::systems::accessibility::resolve_accessibility_node(
            &world.resource::<UIDocumentStore>(),
            old_beta_platform,
        ),
        None
    );
}

#[test]
fn only_what_a_node_offers_is_advertised_to_the_platform() {
    let (mut world, entity) = accessible_canvas(PLATFORM_DOC, 300, 200, 1.0);
    let update = publish(&mut world).expect("the first frame states everything");

    let mute = stated(&update, platform_id(&world, entity, "mute")).actions;
    assert!(mute.invoke && !mute.set_value && !mute.set_text);
    assert!(
        !mute.focus,
        "keyboard focus never seats on a toggle, so it is not offered"
    );

    let volume = stated(&update, platform_id(&world, entity, "volume")).actions;
    assert!(volume.focus && volume.set_value && !volume.set_text);

    let name = stated(&update, platform_id(&world, entity, "name"));
    assert_eq!(name.role, WindowAccessibilityRole::TextInput);
    assert!(name.actions.set_text && !name.actions.set_value);

    let off = stated(&update, platform_id(&world, entity, "off"));
    assert!(off.disabled, "a disabled control says so");
    assert!(
        off.actions.is_empty(),
        "and offers nothing, because nothing would happen"
    );
}

#[test]
fn text_input_and_textarea_publish_text_runs_character_positions_and_selection() {
    let markup = concat!(
        "<!DOCTYPE html><html><head><style>",
        "html, body { margin: 0; padding: 0; width: 300px; height: 200px; }",
        "input, textarea { width: 200px; height: 40px; font-size: 16px; }",
        "</style></head><body>",
        "<input id='single' value='hello' placeholder='hint'>",
        "<input id='empty' placeholder='placeholder only'>",
        "<textarea id='multi'>ab\ncd</textarea>",
        "<input id='secret' type='password' value='pw'>",
        "</body></html>",
    );
    let (mut world, entity) = accessible_canvas(markup, 300, 200, 2.0);
    let update = publish(&mut world).expect("first publish");

    // Single-line text input publishes a TextRun child with character layout
    // and selection, and advertises text selection + replace actions.
    let single_id = platform_id(&world, entity, "single");
    let single = stated(&update, single_id);
    assert_eq!(single.role, WindowAccessibilityRole::TextInput);
    assert!(single.actions.set_text_selection);
    assert!(single.actions.replace_selected_text);
    assert_eq!(single.children.len(), 1);
    let run_id = single.children[0];
    let run = stated(&update, run_id);
    assert_eq!(run.role, WindowAccessibilityRole::TextRun);
    assert_eq!(
        run.value,
        acacia_window::WindowAccessibilityValue::Text("hello".into())
    );
    let metrics = run.text_run.as_ref().expect("text run metrics");
    assert_eq!(metrics.character_lengths, vec![1, 1, 1, 1, 1]);
    assert_eq!(metrics.character_positions.len(), 5);
    assert_eq!(metrics.character_widths.len(), 5);
    let single_node = node_index(&world, entity, "#single");
    assert!(
        canvas(&world, entity).shaped_text(&world, single_node).is_some(),
        "single-line input text was shaped"
    );
    assert!(
        metrics.character_widths.iter().all(|&w| w > 0.0),
        "shaped glyphs report positive advance widths: {:?}",
        metrics.character_widths
    );
    assert!(
        metrics.character_positions.windows(2).all(|pair| pair[1] > pair[0]),
        "shaped character positions strictly advance in LTR: {:?}",
        metrics.character_positions
    );
    assert!(run.bounds[2] > 0.0 && run.bounds[3] > 0.0);
    let initial_sel = single.text_selection.expect("text selection published");
    assert_eq!(initial_sel.anchor.node, run_id);
    assert_eq!(initial_sel.focus.node, run_id);

    // Updating text updates the published TextRun and character layout.
    let single_handle = canvas(&world, entity).element_handle(&world, "single").unwrap();
    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        crate::set_presentation_text(world, state, single_handle, "hi!").unwrap();
    });
    let text_update = publish(&mut world).expect("text change publishes");
    let updated_run = stated(&text_update, run_id);
    assert_eq!(
        updated_run.value,
        acacia_window::WindowAccessibilityValue::Text("hi!".into())
    );
    let updated_metrics = updated_run.text_run.as_ref().unwrap();
    assert_eq!(updated_metrics.character_lengths, vec![1, 1, 1]);
    assert_eq!(updated_metrics.character_positions.len(), 3);
    assert!(updated_metrics.character_positions.windows(2).all(|pair| pair[1] > pair[0]));

    // Moving the selection updates only the field's text selection.
    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        crate::set_presentation_text_selection(world, state, single_handle, 1, 3).unwrap();
    });
    let sel_update = publish(&mut world).expect("selection change publishes");
    let updated_single = stated(&sel_update, single_id);
    assert_eq!(
        updated_single.text_selection,
        Some(acacia_window::WindowAccessibilityTextSelection {
            anchor: acacia_window::WindowAccessibilityTextPosition {
                node: run_id,
                character_index: 1,
            },
            focus: acacia_window::WindowAccessibilityTextPosition {
                node: run_id,
                character_index: 3,
            },
        })
    );

    // Empty input publishes an empty TextRun (never its placeholder).
    let empty_id = platform_id(&world, entity, "empty");
    let empty = stated(&update, empty_id);
    assert_eq!(empty.children.len(), 1);
    let empty_run = stated(&update, empty.children[0]);
    assert_eq!(
        empty_run.value,
        acacia_window::WindowAccessibilityValue::Text(String::new())
    );
    assert!(empty_run.text_run.as_ref().unwrap().character_lengths.is_empty());

    // Textarea publishes MultilineTextInput with one TextRun per line and maps
    // multi-line selection across runs.
    let multi_id = platform_id(&world, entity, "multi");
    let multi = stated(&update, multi_id);
    assert_eq!(multi.role, WindowAccessibilityRole::MultilineTextInput);
    assert_eq!(multi.children.len(), 2);
    let line0 = stated(&update, multi.children[0]);
    let line1 = stated(&update, multi.children[1]);
    assert_eq!(
        line0.value,
        acacia_window::WindowAccessibilityValue::Text("ab\n".into())
    );
    assert_eq!(line0.text_run.as_ref().unwrap().character_lengths, vec![1, 1, 1]);
    assert_eq!(
        line1.value,
        acacia_window::WindowAccessibilityValue::Text("cd".into())
    );
    assert_eq!(line1.text_run.as_ref().unwrap().character_lengths, vec![1, 1]);

    let multi_handle = canvas(&world, entity).element_handle(&world, "multi").unwrap();
    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        crate::set_presentation_text_selection(world, state, multi_handle, 1, 4).unwrap();
    });
    let multi_sel_update = publish(&mut world).expect("textarea selection update");
    assert_eq!(
        stated(&multi_sel_update, multi_id).text_selection,
        Some(acacia_window::WindowAccessibilityTextSelection {
            anchor: acacia_window::WindowAccessibilityTextPosition {
                node: multi.children[0],
                character_index: 1,
            },
            focus: acacia_window::WindowAccessibilityTextPosition {
                node: multi.children[1],
                character_index: 1,
            },
        })
    );

    // Password input masks its TextRun value instead of exposing plaintext.
    let secret_id = platform_id(&world, entity, "secret");
    let secret = stated(&update, secret_id);
    let secret_run = stated(&update, secret.children[0]);
    assert_eq!(
        secret_run.value,
        acacia_window::WindowAccessibilityValue::Text(acacia_text::mask_text("pw"))
    );
    assert_eq!(secret_run.text_run.as_ref().unwrap().character_lengths, vec![3, 3]);
}

#[test]
fn html_aam_dialog_role_and_modality_follow_popup_state() {
    use crate::popup::{UIPopupAnchor, UIPopupBehavior};

    let (mut world, entity) = accessible_canvas(
        r#"<button id="background">Behind</button><dialog id="dialog" open><button id="inside">OK</button></dialog>"#,
        200, 100, 1.0,
    );
    let node = node_index(&world, entity, "#dialog");
    let open = |world: &mut World, behavior| {
        crate::test_support::systems::with_canvas_mut(world, entity, |world, state| {
            state.open_popup(
                world,
                node,
                UIPopupAnchor::Point([0.0, 0.0]),
                acacia_ui_api::UIPopupPlacement {
                    side: acacia_ui_api::UIPopupSide::Bottom,
                    alignment: acacia_ui_api::UIPopupAlignment::Start,
                    offset: acacia_ui_api::UILengthPercentage::ZERO,
                },
                behavior,
            );
        });
    };
    open(&mut world, UIPopupBehavior::menu());
    let initial = publish(&mut world).unwrap();
    let dialog_id = platform_id(&world, entity, "dialog");
    let dialog = stated(&initial, dialog_id);
    assert_eq!(dialog.role, WindowAccessibilityRole::Dialog);
    assert!(!dialog.modal);

    open(&mut world, UIPopupBehavior::modal());
    let modal = publish(&mut world).unwrap();
    assert!(stated(&modal, dialog_id).modal);

    open(&mut world, UIPopupBehavior::menu());
    let menu = publish(&mut world).unwrap();
    assert!(!stated(&menu, dialog_id).modal);
}

#[test]
fn a_modal_popup_leaves_its_background_out_of_the_tree() {
    use crate::popup::{UIPopupAnchor, UIPopupBehavior};

    let (mut world, entity) = accessible_canvas(
        r#"<button id="background">Behind</button><dialog id="dialog" open><button id="inside">OK</button></dialog>"#,
        200, 100, 1.0,
    );
    let node = node_index(&world, entity, "#dialog");
    let open = |world: &mut World, behavior| {
        crate::test_support::systems::with_canvas_mut(world, entity, |world, state| {
            state.open_popup(
                world,
                node,
                UIPopupAnchor::Point([0.0, 0.0]),
                acacia_ui_api::UIPopupPlacement {
                    side: acacia_ui_api::UIPopupSide::Bottom,
                    alignment: acacia_ui_api::UIPopupAlignment::Start,
                    offset: acacia_ui_api::UILengthPercentage::ZERO,
                },
                behavior,
            );
        });
    };
    open(&mut world, UIPopupBehavior::menu());
    publish(&mut world).unwrap();
    let dialog_id = platform_id(&world, entity, "dialog");
    let background_id = platform_id(&world, entity, "background");
    let inside_id = platform_id(&world, entity, "inside");

    open(&mut world, UIPopupBehavior::modal());
    let modal = publish(&mut world).unwrap();
    assert_eq!(stated(&modal, dialog_id).children, [inside_id]);
    assert!(modal.removed.contains(&background_id));

    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        state.close_popup(world, node);
    });
    let closed = publish(&mut world).unwrap();
    assert_eq!(stated(&closed, background_id).role, WindowAccessibilityRole::Button);
}

#[test]
fn a_modal_popup_under_an_inert_ancestor_is_inert_too() {
    use crate::popup::{UIPopupAnchor, UIPopupBehavior};

    let (mut world, entity) = accessible_canvas(
        r#"<button id="background">Behind</button>
        <div id="shelf" inert><dialog id="dialog" open><button id="inside">OK</button></dialog></div>"#,
        200,
        100,
        1.0,
    );
    let dialog = node_index(&world, entity, "#dialog");
    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        state.open_popup(
            world,
            dialog,
            UIPopupAnchor::Point([0.0, 0.0]),
            acacia_ui_api::UIPopupPlacement {
                side: acacia_ui_api::UIPopupSide::Bottom,
                alignment: acacia_ui_api::UIPopupAlignment::Start,
                offset: acacia_ui_api::UILengthPercentage::ZERO,
            },
            UIPopupBehavior::modal(),
        );
    });
    publish(&mut world);
    assert!(
        canvas(&world, entity).derive_semantics(&world).root.is_none(),
        "the modal popup is the whole tree, and it is inert"
    );

    let shelf = node_index(&world, entity, "#shelf");
    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        state.set_value_slot(world, shelf, "inert", "false");
    });
    publish(&mut world);
    let tree = canvas(&world, entity).derive_semantics(&world);
    assert!(tree.iter().any(|node| node.name.as_deref() == Some("OK")));
    assert!(tree.iter().all(|node| node.name.as_deref() != Some("Behind")));
}
