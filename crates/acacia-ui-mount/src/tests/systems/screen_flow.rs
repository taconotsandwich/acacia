#[test]
fn screen_stack_push_replace_pop_restores_focus_and_visibility() {
    use crate::screen_flow::{UIScreenDescriptor, UIScreenStack};

    let base_doc = crate::test_support::document(
        r#"<!DOCTYPE html><html><body>
            <button id="play">Play</button>
            <button id="opts">Options</button>
        </body></html>"#,
    );
    let modal_doc = crate::test_support::document(
        r#"<!DOCTYPE html><html><body>
            <button id="resume" autofocus>Resume</button>
            <button id="quit">Quit</button>
        </body></html>"#,
    );
    let sub_doc = crate::test_support::document(
        r#"<!DOCTYPE html><html><body>
            <button id="apply" autofocus>Apply</button>
        </body></html>"#,
    );

    let mut world = World::new();
    world.insert_resource(UIDocumentStore::new());
    world.insert_resource(acacia_events::EngineEventQueue::new());
    let base = world.spawn();
    let modal = world.spawn();
    let sub = world.spawn();
    {
        let store = world.resource_mut::<UIDocumentStore>();
        store.insert(base, build_test_state(&base_doc, None));
        store.insert(modal, build_test_state(&modal_doc, None));
        store.insert(sub, build_test_state(&sub_doc, None));
    }

    // Seed focus on base #opts before pushing modal screen.
    let opts = element(world.resource::<UIDocumentStore>().get(base).unwrap(), "#opts");
    crate::systems::focus::seat_focus(
        world.resource_mut::<UIDocumentStore>().get_mut(base).unwrap(),
        Some(opts),
        crate::systems::focus::UIFocusModality::Keyboard,
    );
    assert_eq!(world.resource::<UIDocumentStore>().get(base).unwrap().focused_node, Some(opts));

    // Push modal screen with manage_visibility: focus leaves base & seats #resume on modal.
    let mut modal_desc = UIScreenDescriptor::new(modal);
    modal_desc.manage_visibility = true;
    modal_desc.name = Some("pause".to_owned());
    let _modal_id = UIScreenStack::push_screen(&mut world, modal_desc);

    {
        let store = world.resource::<UIDocumentStore>();
        let resume = element(store.get(modal).unwrap(), "#resume");
        assert_eq!(store.get(base).unwrap().focused_node, None);
        assert_eq!(store.get(modal).unwrap().focused_node, Some(resume));
        assert!(store.get(modal).unwrap().is_visible_at(store.get(modal).unwrap().root()));
        assert!(world.resource::<UIScreenStack>().is_canvas_covered(PRIMARY_WINDOW_ID, base, &store));
        assert!(!world.resource::<UIScreenStack>().is_canvas_covered(PRIMARY_WINDOW_ID, modal, &store));
    }

    // Replace modal with sub-screen: inherits base saved focus, hides replaced modal.
    let mut sub_desc = UIScreenDescriptor::new(sub);
    sub_desc.manage_visibility = true;
    sub_desc.name = Some("settings".to_owned());
    let _sub_id = UIScreenStack::replace_screen(&mut world, sub_desc);

    {
        let store = world.resource::<UIDocumentStore>();
        let apply = element(store.get(sub).unwrap(), "#apply");
        assert!(!store.get(modal).unwrap().is_visible_at(store.get(modal).unwrap().root()));
        assert_eq!(store.get(modal).unwrap().focused_node, None);
        assert_eq!(store.get(sub).unwrap().focused_node, Some(apply));
        assert_eq!(world.resource::<UIScreenStack>().depth(PRIMARY_WINDOW_ID), 1);
    }

    // Pop sub-screen: hides sub-screen and restores focus directly onto base #opts.
    let popped = UIScreenStack::pop_screen(&mut world, PRIMARY_WINDOW_ID).expect("top screen popped");
    assert_eq!(popped.name, "settings");
    let store = world.resource::<UIDocumentStore>();
    assert!(!store.get(sub).unwrap().is_visible_at(store.get(sub).unwrap().root()));
    assert_eq!(store.get(base).unwrap().focused_node, Some(opts));
    assert_eq!(world.resource::<UIScreenStack>().depth(PRIMARY_WINDOW_ID), 0);
}

#[test]
fn input_prompt_sync_keeps_one_glyph_image_child_across_devices() {
    use acacia_ui_api::input_port::{UIInputDeviceKind, UIInputPort, UIInputPromptInfo};
    let doc = crate::test_support::document(
        r#"<!DOCTYPE html><html><body>
            <kbd id="active" acacia-input-action="UI/Submit"></kbd>
            <kbd id="ps" acacia-input-action="UI/Submit" acacia-input-scheme="PlayStation"></kbd>
            <p>Press <kbd id="plain">Enter</kbd></p>
        </body></html>"#,
    );
    let mut world = World::new();
    world.insert_resource(UIDocumentStore::new());
    world.insert_resource(UIInputPort::default());
    let canvas_entity = world.spawn();
    world
        .resource_mut::<UIDocumentStore>()
        .insert(canvas_entity, build_test_state(&doc, None));

    let xbox_glyph = uuid::Uuid::new_v4();
    let ps_glyph = uuid::Uuid::new_v4();
    world.resource_mut::<UIInputPort>().set_prompts(
        Some("Xbox".to_owned()),
        UIInputDeviceKind::Gamepad,
        vec![
            UIInputPromptInfo {
                action: "UI/Submit".to_owned(),
                scheme: None,
                active_scheme: Some("Xbox".to_owned()),
                device_id: Some(1),
                display_name: "A".to_owned(),
                control_path: Some("Gamepad/South".to_owned()),
                glyph_asset_id: Some(*xbox_glyph.as_bytes()),
                device_kind: UIInputDeviceKind::Gamepad,
            },
            UIInputPromptInfo {
                action: "UI/Submit".to_owned(),
                scheme: Some("PlayStation".to_owned()),
                active_scheme: Some("PlayStation".to_owned()),
                device_id: Some(2),
                display_name: "Cross".to_owned(),
                control_path: Some("Gamepad/South".to_owned()),
                glyph_asset_id: Some(*ps_glyph.as_bytes()),
                device_kind: UIInputDeviceKind::Gamepad,
            },
        ],
    );

    crate::systems::prompt::ui_input_prompt_sync_system(&mut world);

    let (active_node, ps_node, active_image, ps_image) = {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(canvas_entity).unwrap();
        let active_node = element(state, "#active");
        let ps_node = element(state, "#ps");
        let active_image = only_image_child(state, active_node);
        assert_eq!(state.direct_text_content(active_node), None);
        assert_eq!(state.view().value(active_node, "data-device-kind"), Some("gamepad"));
        assert_eq!(state.view().value(active_node, "data-glyph"), Some(xbox_glyph.to_string().as_str()));
        assert_eq!(state.view().value(active_image, "src"), Some(xbox_glyph.to_string().as_str()));
        assert_eq!(state.view().value(active_image, "alt"), Some("A"));
        assert!(state.is_visible_at(active_image));
        assert_eq!(state.view().image_source(active_node), None);
        let ps_image = only_image_child(state, ps_node);
        assert_eq!(state.direct_text_content(ps_node), None);
        assert_eq!(state.view().value(ps_image, "src"), Some(ps_glyph.to_string().as_str()));
        assert_eq!(state.view().value(ps_image, "alt"), Some("Cross"));
        let plain_node = element(state, "#plain");
        assert_eq!(state.direct_text_content(plain_node).as_deref(), Some("Enter"));
        assert_eq!(state.view().element_children(plain_node).count(), 0);
        assert_eq!(state.view().value(plain_node, "data-device-kind"), None);
        (active_node, ps_node, active_image, ps_image)
    };

    // Switch active device to KeyboardMouse -> #active updates live to Enter, while #ps keeps Cross.
    world.resource_mut::<UIInputPort>().set_prompts(
        Some("KeyboardMouse".to_owned()),
        UIInputDeviceKind::KeyboardMouse,
        vec![
            UIInputPromptInfo {
                action: "UI/Submit".to_owned(),
                scheme: None,
                active_scheme: Some("KeyboardMouse".to_owned()),
                device_id: Some(3),
                display_name: "Enter".to_owned(),
                control_path: Some("Keyboard/Enter".to_owned()),
                glyph_asset_id: None,
                device_kind: UIInputDeviceKind::KeyboardMouse,
            },
            UIInputPromptInfo {
                action: "UI/Submit".to_owned(),
                scheme: Some("PlayStation".to_owned()),
                active_scheme: Some("PlayStation".to_owned()),
                device_id: Some(2),
                display_name: "Cross".to_owned(),
                control_path: Some("Gamepad/South".to_owned()),
                glyph_asset_id: Some(*ps_glyph.as_bytes()),
                device_kind: UIInputDeviceKind::Gamepad,
            },
        ],
    );

    crate::systems::prompt::ui_input_prompt_sync_system(&mut world);

    {
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas_entity).unwrap();
    assert_eq!(state.direct_text_content(active_node).as_deref(), Some("Enter"));
    assert_eq!(state.view().value(active_node, "data-device-kind"), Some("keyboard"));
    assert_eq!(state.view().value(active_node, "data-glyph"), Some(""));
    assert_eq!(state.view().element_children(active_node).count(), 1);
    assert!(!state.is_visible_at(active_image), "no glyph hides the image");
    assert_eq!(state.view().value(active_image, "src"), None);
    assert_eq!(state.direct_text_content(ps_node), None);
    assert_eq!(only_image_child(state, ps_node), ps_image);
    assert_eq!(state.view().value(ps_image, "src"), Some(ps_glyph.to_string().as_str()));
    }

    // A glyph again shows the same child, now for the new binding.
    let next_glyph = uuid::Uuid::new_v4();
    world.resource_mut::<UIInputPort>().set_prompts(
        Some("Xbox".to_owned()),
        UIInputDeviceKind::Gamepad,
        vec![UIInputPromptInfo {
            action: "UI/Submit".to_owned(),
            display_name: "B".to_owned(),
            glyph_asset_id: Some(*next_glyph.as_bytes()),
            device_kind: UIInputDeviceKind::Gamepad,
            ..UIInputPromptInfo::default()
        }],
    );
    crate::systems::prompt::ui_input_prompt_sync_system(&mut world);
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas_entity).unwrap();
    assert_eq!(only_image_child(state, active_node), active_image);
    assert!(state.is_visible_at(active_image));
    assert_eq!(state.view().value(active_image, "src"), Some(next_glyph.to_string().as_str()));
    assert_eq!(state.view().value(active_image, "alt"), Some("B"));
    assert_eq!(state.direct_text_content(active_node), None);
}

fn only_image_child(state: &crate::MountedUIInstance, kbd: u32) -> u32 {
    let children: Vec<u32> = state.view().element_children(kbd).collect();
    assert_eq!(children.len(), 1, "a prompt holds one child");
    assert_eq!(state.view().node(children[0]).tag, "img");
    children[0]
}
