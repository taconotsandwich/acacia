use std::sync::{Arc, Mutex};

use super::*;
use acacia_input::cursor::{CursorIcon, CursorRequest};
use acacia_input::mapping::{ActionDef, ActionMap, Binding, BindingSource};
use acacia_input::provider::{ControlInfo, InputDeviceDescription, InputProvider, MockProvider};
use acacia_input::types::{ActionType, InputControlBindingKind, InputValueKind};
use acacia_input::{ActionId, InputDeviceId, InputResource, InputValue, QueuedInputEvent};
use acacia_window::{WindowCommand, WindowCommands, WindowEvent, WindowEventKind, WindowInputFrames};

struct SharedMockProvider {
    devices: Vec<InputDeviceDescription>,
    queue: Arc<Mutex<Vec<QueuedInputEvent>>>,
}

impl InputProvider for SharedMockProvider {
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

fn gamepad_devices() -> Vec<InputDeviceDescription> {
    vec![InputDeviceDescription {
        id: InputDeviceId(2),
        layout: "Gamepad".into(),
        name: "Gamepad".to_owned(),
        platform_user: None,
        controls: vec![
            ControlInfo::new("DpadDown", InputControlBindingKind::Button),
            ControlInfo::new("South", InputControlBindingKind::Button),
            ControlInfo::new("East", InputControlBindingKind::Button),
        ],
    }]
}

#[test]
fn ui_key_event_id_14_publishes_start_end_and_focus_loss_cancel() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#btn { width: 80px; height: 30px; }
</style></head><body><button id="btn">Click</button></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 100);
    let btn = node_index(&world, entity, "#btn");
    {
        let store = world.resource_mut::<UIDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        let el = state.identify(btn);
        acacia_ui_mount::try_presentation_focus(state, None, entity, el).unwrap();
    }

    // Frame 1: KeyG down -> UIEventId::Key Start
    world.resource_mut::<WindowInputFrames>().begin_frame();
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    world.resource_mut::<WindowInputFrames>().ingest(&WindowEvent {
        id: PRIMARY_WINDOW_ID,
        kind: WindowEventKind::KeyboardInput {
            control_path: "Keyboard/KeyG".into(),
            pressed: true,
        },
    });
    step_ui_input(&mut world);

    let stream = world.resource::<acacia_events::EngineEventQueue>();
    let actions = stream.ui_actions_with_arena();
    let starts: Vec<_> = actions
        .iter()
        .filter(|(r, _)| r.event.what() == (UIEventId::Key, UIEventPhase::Start))
        .collect();
    assert_eq!(starts.len(), 1);
    assert_eq!(starts[0].0.node, btn);
    assert_eq!(
        starts[0].0.event.subject,
        UIEventKey::key("KeyG", UIEventPhase::Start).subject
    );
    let UIActionPayloadData::Value(val) = starts[0].0.event.payload.data().expect("valid payload") else {
        panic!("UIEventId::Key payload must be Value(Text)");
    };
    let acacia_ui_api::UIValueData::Text(text_ref) = val.data().expect("valid value") else {
        panic!("UIEventId::Key value must be Text");
    };
    let start_byte = text_ref.offset as usize;
    let end_byte = start_byte + text_ref.byte_len as usize;
    assert_eq!(
        std::str::from_utf8(&starts[0].1[start_byte..end_byte]).ok(),
        Some("KeyG"),
        "UIEventId::Key payload carries the key name"
    );
    drop(stream);

    // Frame 2: Focus lost -> active KeyG receives UIEventId::Key Cancel
    world.resource_mut::<WindowInputFrames>().begin_frame();
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    world.resource_mut::<WindowInputFrames>().ingest(&WindowEvent {
        id: PRIMARY_WINDOW_ID,
        kind: WindowEventKind::Focused(false),
    });
    step_ui_input(&mut world);
    let cancels: Vec<_> = world
        .resource::<acacia_events::EngineEventQueue>()
        .current_frame_ui_actions()
        .into_iter()
        .filter(|r| r.event.what() == (UIEventId::Key, UIEventPhase::Cancel))
        .collect();
    assert_eq!(cancels.len(), 1);
    assert_eq!(
        cancels[0].event.subject,
        UIEventKey::key("KeyG", UIEventPhase::Cancel).subject
    );

    // Frame 3: KeyH down & up in same frame -> Start then End
    world.resource_mut::<WindowInputFrames>().begin_frame();
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    for pressed in [true, false] {
        world.resource_mut::<WindowInputFrames>().ingest(&WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind: WindowEventKind::KeyboardInput {
                control_path: "Keyboard/KeyH".into(),
                pressed,
            },
        });
    }
    step_ui_input(&mut world);
    let phases: Vec<_> = world
        .resource::<acacia_events::EngineEventQueue>()
        .current_frame_ui_actions()
        .into_iter()
        .filter(|r| r.event.event == UIEventId::Key)
        .map(|r| (r.event.phase, r.event.subject))
        .collect();
    assert_eq!(
        phases,
        vec![
            (
                UIEventPhase::Start,
                UIEventKey::key("KeyH", UIEventPhase::Start).subject
            ),
            (UIEventPhase::End, UIEventKey::key("KeyH", UIEventPhase::End).subject),
        ]
    );
}

#[test]
fn pointer_click_count_advances_on_multi_tap_and_resets_after_timeout() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#btn { width: 100px; height: 60px; }
</style></head><body><button id="btn">Hit</button></body></html>"#;
    let (mut world, _entity) = input_canvas(doc, 200, 100);
    world.insert_resource(acacia_app::Time::new());

    let mut run_click = |dt_ms: u64, pos: [f32; 2]| -> u32 {
        for buttons in [&["LeftButton"][..], &[]] {
            world
                .resource_mut::<acacia_app::Time>()
                .advance_before_schedule(std::time::Duration::from_millis(dt_ms));
            world.resource_mut::<WindowInputFrames>().begin_frame();
            world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
            world
                .resource_mut::<WindowInputFrames>()
                .drive_pointer(PRIMARY_WINDOW_ID, pos, buttons);
            step_ui_input(&mut world);
        }
        world
            .resource::<acacia_events::EngineEventQueue>()
            .current_frame_ui_actions()
            .into_iter()
            .find_map(|r| match (r.event.what(), r.event.payload.data().ok()?) {
                ((UIEventId::Click, UIEventPhase::End), UIActionPayloadData::Pointer(facts)) => Some(facts.click_count),
                _ => None,
            })
            .expect("Click::End expected")
    };

    assert_eq!(run_click(16, [25.0, 20.0]), 1);
    assert_eq!(run_click(100, [26.0, 21.0]), 2);
    assert_eq!(run_click(100, [26.0, 21.0]), 3);
    assert_eq!(run_click(700, [26.0, 21.0]), 1);
}

#[test]
fn gamepad_ui_actions_navigate_submit_and_cancel_without_pointer_activity() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; flex-direction: column; }
button { width: 120px; height: 24px; }
#popup { position: absolute; left: 20px; top: 20px; width: 100px; height: 40px; }
</style></head><body>
<button id="first">One</button>
<button id="second" command="--launch">Two</button>
<div id="popup"><button id="inside">Inner</button></div>
</body></html>"#;
    let (mut world, entity) = input_canvas(doc, 240, 140);
    let first = node_index(&world, entity, "#first");
    let second = node_index(&world, entity, "#second");
    let popup = node_index(&world, entity, "#popup");
    {
        let store = world.resource_mut::<UIDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        let el = state.identify(first);
        acacia_ui_mount::try_presentation_focus(state, None, entity, el).unwrap();
    }

    // Clear window pointer frames so ZERO pointer activity exists!
    world.remove_resource::<WindowInputFrames>();
    let queue = Arc::new(Mutex::new(vec![QueuedInputEvent {
        device_id: InputDeviceId(2),
        control_path: "Gamepad/DpadDown".into(),
        value: InputValue::Bool(true),
    }]));
    let mut input = InputResource::new();
    input.set_provider(Box::new(SharedMockProvider {
        devices: gamepad_devices(),
        queue: Arc::clone(&queue),
    }));
    input.enable_ui_actions();
    world.insert_resource(input);
    world.insert_resource(UIInputPort::default());
    // Flush initial UI focus claim onto InputResource context stack before Frame 1.
    publish_ui_context_claims(&mut world);
    acacia_input::sync_world_ui_context_and_cursor(&mut world);

    // Frame 1: Gamepad/DpadDown navigates focus from #first to #second
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    acacia_input::sync_world_ui_input_port(&mut world);
    ui_input_system(&mut world);
    acacia_input::sync_world_ui_context_and_cursor(&mut world);
    assert_eq!(focused(&world, entity), Some(second));

    // Frame 2: release Dpad, press Gamepad/South -> invokes #second ("launch")
    {
        let mut guard = queue.lock().unwrap();
        guard.push(QueuedInputEvent {
            device_id: InputDeviceId(2),
            control_path: "Gamepad/DpadDown".into(),
            value: InputValue::Bool(false),
        });
        guard.push(QueuedInputEvent {
            device_id: InputDeviceId(2),
            control_path: "Gamepad/South".into(),
            value: InputValue::Bool(true),
        });
    }
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    acacia_input::sync_world_ui_input_port(&mut world);
    ui_input_system(&mut world);
    acacia_input::sync_world_ui_context_and_cursor(&mut world);
    assert!(
        world
            .resource::<acacia_events::EngineEventQueue>()
            .current_frame_ui_actions()
            .iter()
            .any(|r| r.node == second && r.event.what() == (UIEventId::Command, UIEventPhase::End)),
        "Gamepad South must activate the focused UI button via UI/Submit"
    );

    // Frame 3: open dismissible menu popup, press Gamepad/East -> UI/Cancel closes popup
    {
        let store = world.resource_mut::<UIDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        state.open_popup(
            popup,
            acacia_ui_mount::popup::UIPopupAnchor::Element(second),
            BELOW,
            acacia_ui_mount::popup::UIPopupBehavior::menu(),
        );
    }
    settle_documents(&mut world);
    acacia_ui_mount::systems::popup::ui_popup_placement_system(&mut world);
    assert!(canvas(&world, entity).popups.is_open(popup));
    {
        let mut guard = queue.lock().unwrap();
        guard.push(QueuedInputEvent {
            device_id: InputDeviceId(2),
            control_path: "Gamepad/South".into(),
            value: InputValue::Bool(false),
        });
        guard.push(QueuedInputEvent {
            device_id: InputDeviceId(2),
            control_path: "Gamepad/East".into(),
            value: InputValue::Bool(true),
        });
    }
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    acacia_input::sync_world_ui_input_port(&mut world);
    ui_input_system(&mut world);
    acacia_input::sync_world_ui_context_and_cursor(&mut world);
    assert!(!canvas(&world, entity).popups.is_open(popup));
}

#[test]
fn cursor_ownership_preserves_script_cursor_over_auto_ui_and_yields_to_explicit_and_modal() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 200px; height: 200px; position: relative; }
#auto { position: absolute; left: 0; top: 0; width: 60px; height: 60px; }
#link { position: absolute; left: 80px; top: 0; width: 60px; height: 60px; cursor: pointer; }
#dialog { position: absolute; left: 10px; top: 80px; width: 100px; height: 60px; }
</style></head><body>
<div id="auto"></div>
<div id="link"></div>
<div id="dialog"></div>
</body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let dialog = node_index(&world, entity, "#dialog");

    let mut input = InputResource::new();
    input.set_script_cursor_request(PRIMARY_WINDOW_ID.0, Some(CursorRequest::Icon(CursorIcon::Crosshair)));
    world.insert_resource(input);

    let settle = |world: &mut World| -> Vec<CursorIcon> {
        let cmds = std::mem::take(&mut world.resource_mut::<WindowCommands>().queue);
        let state = world.resource_mut::<WindowState>();
        let mut icons = Vec::new();
        for cmd in &cmds {
            state.record_pointer_command(cmd);
            if let WindowCommand::SetCursorIcon { icon, .. } = cmd {
                icons.push(*icon);
            }
        }
        icons
    };

    // 1. Hover plain `cursor: auto` UI -> Script's Crosshair must NOT be overwritten!
    drive_window_pointer(&mut world, [20.0, 20.0], &[]);
    route_frame(&mut world);
    assert_eq!(settle(&mut world), vec![CursorIcon::Crosshair]);
    drive_window_pointer(&mut world, [25.0, 25.0], &[]);
    route_frame(&mut world);
    assert!(settle(&mut world).is_empty());

    // 2. Move onto `cursor: pointer` -> UI overrides Script with Pointer
    drive_window_pointer(&mut world, [100.0, 20.0], &[]);
    route_frame(&mut world);
    assert_eq!(settle(&mut world), vec![CursorIcon::Pointer]);

    // 3. Move back onto `cursor: auto` -> Script's Crosshair returns
    drive_window_pointer(&mut world, [20.0, 20.0], &[]);
    route_frame(&mut world);
    assert_eq!(settle(&mut world), vec![CursorIcon::Crosshair]);

    // 4. Open modal popup -> modal claims pointer with None -> falls back to Default
    {
        let store = world.resource_mut::<UIDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        state.open_popup(
            dialog,
            acacia_ui_mount::popup::UIPopupAnchor::Point([10.0, 80.0]),
            BELOW,
            acacia_ui_mount::popup::UIPopupBehavior::modal(),
        );
    }
    settle_documents(&mut world);
    acacia_ui_mount::systems::popup::ui_popup_placement_system(&mut world);
    drive_window_pointer(&mut world, [20.0, 20.0], &[]);
    route_frame(&mut world);
    assert_eq!(settle(&mut world), vec![CursorIcon::Default]);
}

#[test]
fn gameplay_and_ui_keyboard_arbitration_switches_with_text_input_focus() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 200px; height: 100px; position: relative; }
#other { position: absolute; left: 0; top: 0; width: 80px; height: 40px; }
#field { position: absolute; left: 0; top: 50px; width: 160px; height: 30px; }
</style></head><body><div id="other" tabindex="0"></div><input id="field" type="text"></input></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 100);
    let mut input = InputResource::new();
    let dash_key = "gameplay/Dash";
    let dash_id_def = ActionId::from_key(dash_key);
    let mut gameplay_map = ActionMap::new("gameplay");
    gameplay_map.actions.insert(
        "Dash".to_owned(),
        ActionDef {
            name: "Dash".to_owned(),
            key: dash_key.to_owned(),
            action_type: ActionType::Button,
            value_type: InputValueKind::Button,
            action_id: dash_id_def,
        },
    );
    gameplay_map.bindings.insert(
        dash_id_def,
        vec![Binding {
            id: Some("kb".to_owned()),
            source: BindingSource::Simple {
                path: "Keyboard/KeyF".to_owned(),
            },
            scheme: String::new(),
            processors: Vec::new(),
            interaction: None,
        }],
    );
    input.action_maps.maps.insert("gameplay".to_owned(), gameplay_map);
    input
        .primary_mut()
        .context_stack
        .push(acacia_input::InputContextDescriptor {
            name: "gameplay".to_owned(),
            priority: 0,
            map: "gameplay".to_owned(),
            blocking: acacia_input::InputBlocking::None,
        })
        .expect("gameplay context should fit");
    let dash_id = input.action_maps.action_id("gameplay/Dash").unwrap();
    let base = MockProvider::with_keyboard_and_mouse();
    let devices = base.devices().to_vec();
    let queue = Arc::new(Mutex::new(Vec::new()));
    input.set_provider(Box::new(SharedMockProvider {
        devices,
        queue: Arc::clone(&queue),
    }));
    world.insert_resource(input);

    let is_dash_pressed = |world: &World| -> bool {
        let input = world.resource::<InputResource>();
        input.primary().intent_log.was_pressed_this_frame(dash_id, input.frame)
    };

    // 1. No field focused: pressing KeyF triggers gameplay Dash!
    queue.lock().unwrap().push(QueuedInputEvent {
        device_id: InputDeviceId(0),
        control_path: "Keyboard/KeyF".into(),
        value: InputValue::Bool(true),
    });
    drive_window_pointer(&mut world, [10.0, 10.0], &[]);
    route_frame(&mut world);
    assert!(is_dash_pressed(&world));

    // Click to focus #field -> settles UITextInput context on frame end
    queue.lock().unwrap().push(QueuedInputEvent {
        device_id: InputDeviceId(0),
        control_path: "Keyboard/KeyF".into(),
        value: InputValue::Bool(false),
    });
    drive_window_pointer(&mut world, [20.0, 65.0], &["LeftButton"]);
    route_frame(&mut world);
    drive_window_pointer(&mut world, [20.0, 65.0], &[]);
    route_frame(&mut world);

    // 2. While #field has focus: KeyF + committed "f" go ONLY to field, NOT gameplay Dash!
    queue.lock().unwrap().push(QueuedInputEvent {
        device_id: InputDeviceId(0),
        control_path: "Keyboard/KeyF".into(),
        value: InputValue::Bool(true),
    });
    drive_window_pointer(&mut world, [20.0, 65.0], &[]);
    window_keys(&mut world, PRIMARY_WINDOW_ID, &["KeyF"]);
    window_text(
        &mut world,
        PRIMARY_WINDOW_ID,
        acacia_window::WindowTextEvent::Committed("f".into()),
    );
    route_frame(&mut world);
    assert!(!is_dash_pressed(&world));
    let field = node_index(&world, entity, "#field");
    assert_eq!(canvas(&world, entity).direct_text_content(field).as_deref(), Some("f"));

    // Click away from #field -> releases UITextInput claim; Dash works again!
    queue.lock().unwrap().push(QueuedInputEvent {
        device_id: InputDeviceId(0),
        control_path: "Keyboard/KeyF".into(),
        value: InputValue::Bool(false),
    });
    drive_window_pointer(&mut world, [10.0, 10.0], &["LeftButton"]);
    route_frame(&mut world);
    drive_window_pointer(&mut world, [10.0, 10.0], &[]);
    route_frame(&mut world);

    queue.lock().unwrap().push(QueuedInputEvent {
        device_id: InputDeviceId(0),
        control_path: "Keyboard/KeyF".into(),
        value: InputValue::Bool(true),
    });
    drive_window_pointer(&mut world, [10.0, 10.0], &[]);
    window_keys(&mut world, PRIMARY_WINDOW_ID, &["KeyF"]);
    route_frame(&mut world);
    assert!(is_dash_pressed(&world));
}
