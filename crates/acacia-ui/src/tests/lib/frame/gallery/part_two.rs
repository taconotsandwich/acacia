use crate::plugin::UiPlugin;
use acacia_app::App;
use acacia_core::AssetId;
use acacia_input::{InputPlugin, InputResource};
use acacia_loader::Handle;
use acacia_ui_api::input_port::{
    UiInputDeviceKind, UiInputKeyStep, UiInputPointerStep, UiInputPort, UiInputWindowFrame, UiTextInputPurpose,
};
use acacia_ui_api::motion::{UiAnimTarget, UiPropertyBackend, UiPropertyPort, UiPropertyValueShape};
use acacia_ui_core::CompiledUiDocument;
use acacia_ui_mount::screen_flow::{UiKeyboardInsets, UiScreenDescriptor, UiScreenStack};
use acacia_ui_mount::{
    CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas, UiDocumentAssets, UiDocumentStore,
    try_presentation_focus,
};
use acacia_window::{PRIMARY_WINDOW_ID, TextInputPurpose, WindowState};

fn compiled_gallery_handle(app: &mut App, markup: &str) -> Handle<CompiledUiDocument> {
    let doc = acacia_ui_mount::test_support::document(markup);
    let id = AssetId::new();
    app.world.resource_mut::<UiDocumentAssets>().insert(id, doc);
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
    app.add_plugin(UiPlugin);
    if !app.world.resources().contains::<UiInputPort>() {
        app.add_resource(UiInputPort::default());
    }
    app
}

fn spawn_gallery_canvas(app: &mut App, markup: &str) -> acacia_core::Entity {
    let handle = compiled_gallery_handle(app, markup);
    let entity = app.world.spawn();
    app.world.insert(
        entity,
        UICanvas {
            document: handle,
            mode: RenderMode::ScreenSpaceOverlay,
            scale_mode: CanvasScaleMode::ConstantPixelSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_layer: 1,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution: [960.0, 540.0],
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: true,
            face_camera: false,
            clock: None,
        },
    );
    entity
}

#[test]
fn part_two_gallery_widget_timeline_drives_and_yields_to_script_and_css() {
    let mut app = gallery_app();
    let entity = spawn_gallery_canvas(
        &mut app,
        r#"<html><head><style>
            #badge { width: 120px; height: 40px; opacity: 0.25; }
        </style></head><body><div id="badge">Timeline Target</div></body></html>"#,
    );
    app.update();

    let (elem, node_idx) = {
        let store = app.world.resource::<UiDocumentStore>();
        let state = store.get(entity).unwrap();
        let idx = state.dom().query_selector("#badge").unwrap();
        assert_eq!(state.style(idx).opacity, 0.25);
        (state.identify(idx), idx)
    };

    let opacity = acacia_ui_style::longhand_id("opacity").unwrap();
    let target = UiAnimTarget::Longhand(opacity);
    let backend: &'static dyn UiPropertyBackend = app.world.resource::<UiPropertyPort>().backend();
    backend
        .write_script_value(
            &mut app.world,
            entity,
            elem,
            opacity,
            UiPropertyValueShape::Number,
            acacia_value::Value::Float(0.5),
        )
        .unwrap();
    app.update();
    assert_eq!(
        app.world
            .resource::<UiDocumentStore>()
            .get(entity)
            .unwrap()
            .style(node_idx)
            .opacity,
        0.5
    );

    backend.set_timeline_override(&mut app.world, entity, elem, &target, true);
    backend
        .write_layer_value(
            &mut app.world,
            entity,
            elem,
            &target,
            acacia_value::Value::Float(0.9),
            true,
        )
        .unwrap();
    app.update();
    assert_eq!(
        app.world
            .resource::<UiDocumentStore>()
            .get(entity)
            .unwrap()
            .style(node_idx)
            .opacity,
        0.9,
        "Timeline write layer must override Script and CSS base styles"
    );

    backend.set_timeline_override(&mut app.world, entity, elem, &target, false);
    backend
        .write_script_value(
            &mut app.world,
            entity,
            elem,
            opacity,
            UiPropertyValueShape::Number,
            acacia_value::Value::Float(0.4),
        )
        .unwrap();
    app.update();
    assert_eq!(
        app.world
            .resource::<UiDocumentStore>()
            .get(entity)
            .unwrap()
            .style(node_idx)
            .opacity,
        0.4,
        "releasing Timeline override yields cleanly back to Script layer"
    );
}

#[test]
fn part_two_gallery_screen_flow_and_input_prompt() {
    use acacia_input::{
        ControlPathInterner, DeviceId, InputProvider, RawInputEvent,
        mapping::ControlScheme,
        provider::{DeviceInfo, MockProvider},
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
        fn devices(&self) -> &[DeviceInfo] {
            self.inner.devices()
        }
        fn display_name(&self, _device_id: DeviceId, control: &str) -> Option<std::borrow::Cow<'_, str>> {
            (control == "Gamepad/South").then_some(std::borrow::Cow::Borrowed("Cross"))
        }
        fn glyph(&self, _device_id: DeviceId, control: &str) -> Option<AssetId> {
            (control == "Gamepad/South").then_some(self.glyph)
        }
        fn set_haptics(&mut self, _: DeviceId, _: f32, _: f32, _: f32) {}
        fn stop_haptics(&mut self, _: DeviceId) {}
    }

    let mut app = gallery_app();
    let ps_glyph = AssetId::new();
    {
        let input = app.world.resource_mut::<InputResource>();
        input.enable_ui_actions();
        input.action_maps.schemes = vec![
            ControlScheme {
                name: "KeyboardMouse".to_owned(),
                requires: vec!["Keyboard".to_owned(), "Mouse".to_owned()],
                default: true,
            },
            ControlScheme {
                name: "PlayStation".to_owned(),
                requires: vec!["Gamepad".to_owned()],
                default: false,
            },
        ];
        input.set_provider(Box::new(MockProvider::with_keyboard_and_mouse()));
        input.add_provider(Box::new(PlayStationProvider {
            inner: MockProvider::with_devices(vec![DeviceInfo {
                id: DeviceId(77),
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
        r#"<html><body>
            <button id="play" autofocus>Play</button>
            <kbd id="prompt-submit" acacia-input-action="UI/Submit"></kbd>
            <kbd id="prompt-ps" acacia-input-action="UI/Submit" acacia-input-scheme="PlayStation"></kbd>
        </body></html>"#,
    );
    let modal = spawn_gallery_canvas(
        &mut app,
        r#"<html><body>
            <button id="resume" autofocus>Resume</button>
        </body></html>"#,
    );
    app.update();

    // Active KeyboardMouse scheme shows Enter while scheme="PlayStation" shows Cross + glyph.
    {
        let store = app.world.resource::<UiDocumentStore>();
        let base_st = store.get(base).unwrap();
        let prompt = base_st.dom().query_selector("#prompt-submit").unwrap();
        let ps = base_st.dom().query_selector("#prompt-ps").unwrap();
        assert_eq!(base_st.direct_text_content(prompt).as_deref(), Some("Enter"));
        assert_eq!(base_st.direct_text_content(ps).as_deref(), Some("Cross"));
    }

    // Seed focus on #play, switch active scheme to PlayStation, push modal screen.
    let play = {
        let store = app.world.resource_mut::<UiDocumentStore>();
        let st = store.get_mut(base).unwrap();
        let play = st.dom().query_selector("#play").unwrap();
        let play_elem = st.identify(play);
        try_presentation_focus(st, None, base, play_elem).unwrap();
        play
    };
    {
        let input = app.world.resource_mut::<InputResource>();
        let user = input.primary_user();
        input.set_scheme(user, "PlayStation").unwrap();
    }

    UiScreenStack::push_screen(&mut app.world, UiScreenDescriptor::new(modal));
    app.update();

    {
        let store = app.world.resource::<UiDocumentStore>();
        let base_st = store.get(base).unwrap();
        let prompt = base_st.dom().query_selector("#prompt-submit").unwrap();
        assert_eq!(base_st.direct_text_content(prompt).as_deref(), Some("Cross"));
        assert_eq!(base_st.focused_node, None);
        let modal_st = store.get(modal).unwrap();
        let resume = modal_st.dom().query_selector("#resume").unwrap();
        assert_eq!(modal_st.focused_node, Some(resume));
    }

    // Deliver UI/Cancel through UiInputPort and verify screen stack pop + focus restore onto #play.
    app.world.resource_mut::<UiInputPort>().frames = vec![UiInputWindowFrame {
        window: PRIMARY_WINDOW_ID.0,
        scale_factor: 1.0,
        focus_lost: false,
        held_modifiers: acacia_ui_api::UiActionModifiers::EMPTY,
        start: UiInputPointerStep::new(Vec::new()),
        pointer_steps: vec![UiInputPointerStep::new(Vec::new())],
        key_steps: vec![UiInputKeyStep {
            cancel: true,
            ..Default::default()
        }],
        active_device_kind: UiInputDeviceKind::Gamepad,
        active_scheme: Some("PlayStation".to_owned()),
    }];
    acacia_ui_input::ui_input_system(&mut app.world);

    assert_eq!(app.world.resource::<UiScreenStack>().depth(PRIMARY_WINDOW_ID), 0);
    assert_eq!(
        app.world.resource::<UiDocumentStore>().get(base).unwrap().focused_node,
        Some(play)
    );
}

#[test]
fn part_two_gallery_on_screen_keyboard_and_keyboard_inset_env() {
    let mut app = gallery_app();
    let entity = spawn_gallery_canvas(
        &mut app,
        r#"<html><head><style>
            html, body { margin: 0; padding: 0; width: 960px; height: 540px; }
            #hud { width: 400px; padding-bottom: env(keyboard-inset-bottom, 0px); }
            #email { width: 240px; height: 32px; }
        </style></head><body><div id="hud">
            <input id="email" type="email" inputmode="email" value="hi">
        </div></body></html>"#,
    );
    app.update();

    let (hud, email, email_elem) = {
        let store = app.world.resource::<UiDocumentStore>();
        let st = store.get(entity).unwrap();
        (
            st.dom().query_selector("#hud").unwrap(),
            st.dom().query_selector("#email").unwrap(),
            st.identify(st.dom().query_selector("#email").unwrap()),
        )
    };
    try_presentation_focus(
        app.world.resource_mut::<UiDocumentStore>().get_mut(entity).unwrap(),
        None,
        entity,
        email_elem,
    )
    .unwrap();

    // Focus claim reports Email purpose & gamepad UI/Submit opens modal OSK with env(keyboard-inset-bottom).
    app.world.resource_mut::<UiInputPort>().frames = vec![UiInputWindowFrame {
        window: PRIMARY_WINDOW_ID.0,
        scale_factor: 1.0,
        focus_lost: false,
        held_modifiers: acacia_ui_api::UiActionModifiers::EMPTY,
        start: UiInputPointerStep::new(Vec::new()),
        pointer_steps: vec![UiInputPointerStep::new(Vec::new())],
        key_steps: vec![UiInputKeyStep {
            submit: true,
            submit_activate: true,
            ..Default::default()
        }],
        active_device_kind: UiInputDeviceKind::Gamepad,
        active_scheme: Some("Xbox".to_owned()),
    }];
    acacia_ui_input::ui_input_system(&mut app.world);
    assert_eq!(
        app.world.resource::<WindowState>().text_input_purpose,
        TextInputPurpose::Email
    );
    assert_eq!(
        app.world.resource::<UiInputPort>().reports[0].text_input_purpose,
        UiTextInputPurpose::Email
    );
    assert_eq!(app.world.resource::<UiScreenStack>().depth(PRIMARY_WINDOW_ID), 1);

    // Next frame update computes #hud padding-bottom from env(keyboard-inset-bottom).
    app.update();
    assert_eq!(
        app.world
            .resource::<UiDocumentStore>()
            .get(entity)
            .unwrap()
            .style(hud)
            .padding
            .bottom,
        acacia_ui_style::LengthPercentage::Px(acacia_ui_input::osk::OSK_KEYBOARD_INSET_HEIGHT)
    );
    assert_eq!(
        app.world
            .resource::<UiKeyboardInsets>()
            .0
            .get(&PRIMARY_WINDOW_ID)
            .copied(),
        Some(acacia_ui_input::osk::OSK_KEYBOARD_INSET_HEIGHT)
    );

    acacia_ui_input::osk::invoke_key(&mut app.world, PRIMARY_WINDOW_ID, "char:@");
    acacia_ui_input::osk::invoke_key(&mut app.world, PRIMARY_WINDOW_ID, "done");
    app.update();
    let store = app.world.resource::<UiDocumentStore>();
    let st = store.get(entity).unwrap();
    assert_eq!(st.direct_text_content(email).as_deref(), Some("hi@"));
    assert_eq!(st.style(hud).padding.bottom, acacia_ui_style::LengthPercentage::Px(0.0));
}
