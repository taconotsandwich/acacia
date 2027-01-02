use crate::plugin::UIPlugin;
use acacia_app::{App, SortLayer, SortOrder};
use acacia_core::{AssetId, Entity, Vector2};
use acacia_ecs::World;
use acacia_input::{Input, InputPlugin, engine::InputState};
use acacia_input_core::raw::TextInputPurpose;
use acacia_loader::Handle;
use acacia_node::NodeAsset;
use acacia_ui_mount::engine::UICanvasDocumentHandle;
use acacia_ui_mount::{
    CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas, UIDocumentAssets, UIDocumentStore, UIWorldViews,
    set_presentation_class, try_presentation_focus,
};
use acacia_window::{PRIMARY_WINDOW_ID, WindowState};

fn compiled_gallery_handle(app: &mut App, markup: &str) -> Handle<NodeAsset> {
    let doc = acacia_ui_mount::test_support::document(markup);
    let id = AssetId::new();
    app.world.resource_mut::<UIDocumentAssets>().insert(id, doc);
    Handle::new(id)
}

fn gallery_app() -> App {
    let mut app = App::new();
    app.add_resource(WindowState {
        width: 960,
        height: 540,
        scale_factor: 1.0,
        ..WindowState::default()
    });
    app.add_plugin(InputPlugin);
    app.add_plugin(UIPlugin);
    app
}

fn spawn_gallery_canvas(app: &mut App, markup: &str) -> acacia_core::Entity {
    let handle = compiled_gallery_handle(app, markup);
    let entity = app.world.spawn();
    app.world.insert(
        entity,
        UICanvas::default()
            .with_document_id_handle(handle)
            .with_mode(RenderMode::ScreenSpaceOverlay)
            .with_scale_mode(CanvasScaleMode::ConstantPixelSize)
            .with_target_window(PRIMARY_WINDOW_ID)
            .with_sort_layer(SortLayer::new(1))
            .with_sort_order(SortOrder::new(0))
            .with_reference_resolution(Vector2::new(960.0, 540.0))
            .with_screen_match_mode(CanvasScreenMatchMode::MatchWidthOrHeight)
            .with_match_width_or_height(0.5)
            .with_pixels_per_unit(100.0)
            .with_world_size(Vector2::new(1.0, 1.0))
            .with_depth_test(true)
            .with_face_camera(false),
    );
    entity
}

#[test]
fn part_two_gallery_widget_css_classes_drive_and_revert_opacity() {
    let mut app = gallery_app();
    let entity = spawn_gallery_canvas(
        &mut app,
        r#"<!DOCTYPE html><html><head><style>
            #badge { width: 120px; height: 40px; opacity: 0.25; }
            #badge.dim { opacity: 0.5; }
            #badge.featured { opacity: 0.9; }
        </style></head><body><div id="badge">Gallery Target</div></body></html>"#,
    );
    app.update();

    let node_idx = {
        let store = app.world.resource::<UIDocumentStore>();
        let state = store.get(entity).unwrap();
        let idx = state.query_selector(&app.world, "#badge").unwrap();
        assert_eq!(state.style(&app.world, idx).opacity, 0.25);
        idx
    };

    UIDocumentStore::with_instance_mut(&mut app.world, entity, |world, state| {
        set_presentation_class(world, state, node_idx, "dim", true).unwrap();
    })
    .unwrap();
    app.update();
    assert_eq!(
        app.world
            .resource::<UIDocumentStore>()
            .get(entity)
            .unwrap()
            .style(&app.world, node_idx)
            .opacity,
        0.5
    );

    UIDocumentStore::with_instance_mut(&mut app.world, entity, |world, state| {
        set_presentation_class(world, state, node_idx, "featured", true).unwrap();
    })
    .unwrap();
    app.update();
    assert_eq!(
        app.world
            .resource::<UIDocumentStore>()
            .get(entity)
            .unwrap()
            .style(&app.world, node_idx)
            .opacity,
        0.9
    );

    UIDocumentStore::with_instance_mut(&mut app.world, entity, |world, state| {
        set_presentation_class(world, state, node_idx, "featured", false).unwrap();
    })
    .unwrap();
    app.update();
    assert_eq!(
        app.world
            .resource::<UIDocumentStore>()
            .get(entity)
            .unwrap()
            .style(&app.world, node_idx)
            .opacity,
        0.5
    );

    UIDocumentStore::with_instance_mut(&mut app.world, entity, |world, state| {
        set_presentation_class(world, state, node_idx, "dim", false).unwrap();
    })
    .unwrap();
    app.update();
    assert_eq!(
        app.world
            .resource::<UIDocumentStore>()
            .get(entity)
            .unwrap()
            .style(&app.world, node_idx)
            .opacity,
        0.25
    );
}

#[test]
fn part_two_gallery_input_prompt() {
    fn prompt_image_alt(world: &World, state: &acacia_ui_mount::MountedUIInstance, kbd: Entity) -> Option<String> {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        let mut children = view.element_children(kbd);
        let image = children.next().filter(|&child| view.tag(child) == "img")?;
        assert!(children.next().is_none(), "a prompt holds one child");
        view.value(image, "alt").map(str::to_owned)
    }

    use acacia_input::{
        ControlPathInterner, InputDeviceId, InputProvider, RawInputEvent,
        provider::{InputDeviceDescription, MockProvider},
        raw::TextInputEvent,
    };

    struct PlayStationProvider {
        inner: MockProvider,
        glyph: AssetId,
    }

    impl InputProvider for PlayStationProvider {
        fn poll(
            &mut self,
            events: &mut Vec<RawInputEvent>,
            text_events: &mut Vec<TextInputEvent>,
            controls: &mut ControlPathInterner,
        ) {
            self.inner.poll(events, text_events, controls);
        }
        fn devices(&self) -> &[InputDeviceDescription] {
            self.inner.devices()
        }
        fn display_name(&self, _device_id: InputDeviceId, control: &str) -> Option<std::borrow::Cow<'_, str>> {
            (control == "Gamepad/South").then_some(std::borrow::Cow::Borrowed("Cross"))
        }
        fn glyph(&self, _device_id: InputDeviceId, control: &str) -> Option<AssetId> {
            (control == "Gamepad/South").then_some(self.glyph)
        }
        fn set_haptics(&mut self, _: InputDeviceId, _: f32, _: f32, _: f32) {}
        fn stop_haptics(&mut self, _: InputDeviceId) {}
    }

    let mut app = gallery_app();
    let ps_glyph = AssetId::new();
    {
        let mut input = app.world.resource_mut::<Input>();
        let input = InputState::of_mut(&mut input);
        input.enable_ui_actions();
        input.action_maps.schemes = vec![
            acacia_input::engine::control_scheme_new(
                "KeyboardMouse",
                vec!["Keyboard".to_owned(), "Mouse".to_owned()],
                true,
            ),
            acacia_input::engine::control_scheme_new("PlayStation", vec!["Gamepad".to_owned()], false),
        ];
        input.set_provider(Box::new(MockProvider::with_keyboard_and_mouse()));
        input.add_provider(Box::new(PlayStationProvider {
            inner: MockProvider::with_devices(vec![InputDeviceDescription {
                id: InputDeviceId(77),
                layout: "Gamepad".into(),
                name: "DualSense".to_owned(),
                platform_user: None,
                controls: Vec::new(),
            }]),
            glyph: ps_glyph,
        }));
    }

    let base = spawn_gallery_canvas(
        &mut app,
        r#"<!DOCTYPE html><html><body>
            <button id="play" autofocus>Play</button>
            <kbd id="prompt-submit" acacia-input-action="UI/Submit"></kbd>
            <kbd id="prompt-ps" acacia-input-action="UI/Submit" acacia-input-scheme="PlayStation"></kbd>
        </body></html>"#,
    );
    app.update();

    // Active KeyboardMouse scheme shows Enter while scheme="PlayStation" shows Cross + glyph.
    {
        let store = app.world.resource::<UIDocumentStore>();
        let base_st = store.get(base).unwrap();
        let prompt = base_st.query_selector(&app.world, "#prompt-submit").unwrap();
        let ps = base_st.query_selector(&app.world, "#prompt-ps").unwrap();
        assert_eq!(
            base_st.direct_text_content(&app.world, prompt).as_deref(),
            Some("Enter")
        );
        assert_eq!(base_st.direct_text_content(&app.world, ps), None);
        assert_eq!(prompt_image_alt(&app.world, base_st, ps).as_deref(), Some("Cross"));
    }

    // Switch active scheme to PlayStation and verify the prompt switches to Cross + glyph.
    {
        let mut input = app.world.resource_mut::<Input>();
        let input = InputState::of_mut(&mut input);
        let user = input.primary_user();
        input.set_scheme(user, "PlayStation").unwrap();
    }
    app.update();

    {
        let store = app.world.resource::<UIDocumentStore>();
        let base_st = store.get(base).unwrap();
        let prompt = base_st.query_selector(&app.world, "#prompt-submit").unwrap();
        assert_eq!(base_st.direct_text_content(&app.world, prompt), None);
        assert_eq!(prompt_image_alt(&app.world, base_st, prompt).as_deref(), Some("Cross"));
    }
}

#[test]
fn part_two_gallery_on_screen_keyboard_and_keyboard_inset_env() {
    use std::sync::{Arc, Mutex};

    use acacia_input::provider::{ControlInfo, InputDeviceDescription, InputProvider};
    use acacia_input::types::InputControlBindingKind;
    use acacia_input::{InputDeviceId, InputValue, QueuedInputEvent};

    struct PadProvider {
        devices: Vec<InputDeviceDescription>,
        queue: Arc<Mutex<Vec<QueuedInputEvent>>>,
    }

    impl InputProvider for PadProvider {
        fn poll(
            &mut self,
            events: &mut Vec<acacia_input::RawInputEvent>,
            _text_events: &mut Vec<acacia_input::raw::TextInputEvent>,
            controls: &mut acacia_input::ControlPathInterner,
        ) {
            let mut guard = self.queue.lock().unwrap();
            events.extend(guard.drain(..).map(|ev| ev.intern(controls)));
        }
        fn devices(&self) -> &[InputDeviceDescription] {
            &self.devices
        }
        fn set_haptics(&mut self, _: InputDeviceId, _: f32, _: f32, _: f32) {}
        fn stop_haptics(&mut self, _: InputDeviceId) {}
    }

    let mut app = gallery_app();
    let queue = Arc::new(Mutex::new(Vec::<QueuedInputEvent>::new()));
    InputState::of_mut(&mut app.world.resource_mut::<Input>()).set_provider(Box::new(PadProvider {
        devices: vec![InputDeviceDescription {
            id: InputDeviceId(2),
            layout: "Gamepad".into(),
            name: "Gamepad".to_owned(),
            platform_user: None,
            controls: vec![ControlInfo::new("South", InputControlBindingKind::Button)],
        }],
        queue: Arc::clone(&queue),
    }));
    let entity = spawn_gallery_canvas(
        &mut app,
        r#"<!DOCTYPE html><html><head><style>
            html, body { margin: 0; padding: 0; width: 960px; height: 540px; }
            #hud { width: 400px; padding-bottom: env(keyboard-inset-bottom, 0px); }
            #email { width: 240px; height: 32px; }
        </style></head><body><div id="hud">
            <input id="email" type="email" inputmode="email" value="hi">
        </div></body></html>"#,
    );
    app.update();

    let (hud, email) = {
        let store = app.world.resource::<UIDocumentStore>();
        let st = store.get(entity).unwrap();
        let email = st.query_selector(&app.world, "#email").unwrap();
        (st.query_selector(&app.world, "#hud").unwrap(), email)
    };
    UIDocumentStore::with_instance_mut(&mut app.world, entity, |world, state| {
        try_presentation_focus(world, state, None, entity, email).unwrap();
    })
    .unwrap();
    app.update();
    assert_eq!(
        app.world.resource::<WindowState>().text_input_purpose,
        TextInputPurpose::Email,
        "the window takes text for the focused field"
    );

    // Gamepad UI/Submit opens the modal keyboard for that kind of text, and the
    // window takes none for the field while the keyboard types into it.
    queue.lock().unwrap().push(QueuedInputEvent {
        device_id: InputDeviceId(2),
        control_path: "Gamepad/South".into(),
        value: InputValue::Button(true),
    });
    app.update();
    {
        let keyboard = app.world.resource::<acacia_ui_input::UIOnScreenKeyboard>();
        assert!(keyboard.is_open_on(PRIMARY_WINDOW_ID));
        assert_eq!(
            keyboard.active_purpose(PRIMARY_WINDOW_ID),
            Some(TextInputPurpose::Email)
        );
    }
    assert_eq!(
        app.world.resource::<WindowState>().text_input_purpose,
        TextInputPurpose::Text
    );

    // Next frame update computes #hud padding-bottom from env(keyboard-inset-bottom).
    queue.lock().unwrap().push(QueuedInputEvent {
        device_id: InputDeviceId(2),
        control_path: "Gamepad/South".into(),
        value: InputValue::Button(false),
    });
    app.update();
    assert_eq!(
        app.world
            .resource::<UIDocumentStore>()
            .get(entity)
            .unwrap()
            .style(&app.world, hud)
            .padding
            .bottom,
        acacia_ui_style::LengthPercentage::Px(acacia_ui_input::osk::OSK_KEYBOARD_INSET_HEIGHT)
    );
    assert_eq!(
        app.world.resource::<WindowState>().keyboard_inset_bottom,
        acacia_ui_input::osk::OSK_KEYBOARD_INSET_HEIGHT
    );

    acacia_ui_input::osk::invoke_key(&mut app.world, PRIMARY_WINDOW_ID, "char:@");
    acacia_ui_input::osk::invoke_key(&mut app.world, PRIMARY_WINDOW_ID, "done");
    app.update();
    let store = app.world.resource::<UIDocumentStore>();
    let st = store.get(entity).unwrap();
    assert_eq!(st.direct_text_content(&app.world, email).as_deref(), Some("hi@"));
    assert_eq!(
        st.style(&app.world, hud).padding.bottom,
        acacia_ui_style::LengthPercentage::Px(0.0)
    );
}
