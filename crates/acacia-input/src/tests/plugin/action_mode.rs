/// What a test provider was handed, and what it hands over at the next poll.
#[derive(Default)]
struct ProviderLog {
    controls: Vec<QueuedInputEvent>,
    actions: Vec<crate::provider::ProviderActionEvent>,
    reports: Vec<(crate::InputUser, Vec<DeviceId>, Vec<crate::MapId>)>,
    panels: Vec<crate::InputUser>,
}

type SharedProviderLog = std::sync::Arc<std::sync::Mutex<ProviderLog>>;

/// One pad, in the given resolution mode; in action mode it has a binding
/// panel.
struct ModeProvider {
    devices: Vec<DeviceInfo>,
    resolution: crate::provider::InputResolution,
    log: SharedProviderLog,
}

impl crate::provider::InputProvider for ModeProvider {
    fn poll(
        &mut self,
        events: &mut Vec<crate::RawInputEvent>,
        _text_events: &mut Vec<crate::raw::TextInputEvent>,
        controls: &mut crate::ControlPathInterner,
    ) {
        let mut log = self.log.lock().unwrap();
        events.extend(log.controls.drain(..).map(|event| event.intern(controls)));
    }

    fn devices(&self) -> &[DeviceInfo] {
        &self.devices
    }

    fn set_haptics(&mut self, _device_id: DeviceId, _low: f32, _high: f32, _duration_secs: f32) {}

    fn stop_haptics(&mut self, _device_id: DeviceId) {}

    fn resolution(&self, _device_id: DeviceId) -> crate::provider::InputResolution {
        self.resolution
    }

    fn poll_actions(&mut self, actions: &mut Vec<crate::provider::ProviderActionEvent>) {
        actions.append(&mut self.log.lock().unwrap().actions);
    }

    fn active_maps_changed(&mut self, user: crate::InputUser, devices: &[DeviceId], maps: &[crate::MapId]) {
        self.log
            .lock()
            .unwrap()
            .reports
            .push((user, devices.to_vec(), maps.to_vec()));
    }

    fn open_binding_panel(&mut self, user: crate::InputUser, devices: &[DeviceId]) -> bool {
        let opens = self.resolution == crate::provider::InputResolution::Actions
            && devices.iter().any(|device| self.devices[0].id == *device);
        if opens {
            self.log.lock().unwrap().panels.push(user);
        }
        opens
    }
}

fn mode_provider(
    id: u32,
    resolution: crate::provider::InputResolution,
) -> (Box<ModeProvider>, SharedProviderLog) {
    let log = SharedProviderLog::default();
    let provider = ModeProvider {
        devices: vec![DeviceInfo {
            id: DeviceId(id),
            layout: "Gamepad".into(),
            name: "Test pad".into(),
            platform_user: None,
            controls: Vec::new(),
        }],
        resolution,
        log: log.clone(),
    };
    (Box::new(provider), log)
}

/// Pad 10 binds; pad 30 comes from a provider in action mode.
fn action_mode_fixture() -> (InputResource, SharedProviderLog, SharedProviderLog) {
    let mut input = users_fixture();
    let (pad, pad_log) = mode_provider(10, crate::provider::InputResolution::Bindings);
    let (steam, steam_log) = mode_provider(30, crate::provider::InputResolution::Actions);
    input.set_provider(pad);
    input.add_provider(steam);
    (input, pad_log, steam_log)
}

fn write_control(log: &SharedProviderLog, device: u32, path: &'static str, value: ActionValue) {
    log.lock().unwrap().controls.push(QueuedInputEvent {
        device_id: DeviceId(device),
        control_path: path.into(),
        value,
    });
}

fn write_action(log: &SharedProviderLog, user: crate::InputUser, action: crate::ActionId, value: ActionValue) {
    log.lock()
        .unwrap()
        .actions
        .push(crate::provider::ProviderActionEvent {
            user,
            action,
            value,
        });
}

#[test]
fn action_mode_provider_writes_actions_and_bindings_are_skipped() {
    let (mut input, pad, steam) = action_mode_fixture();
    let first = input.add_user().unwrap();
    let second = input.add_user().unwrap();
    input.pair(first, DeviceId(30)).unwrap();
    input.pair(second, DeviceId(10)).unwrap();
    let movement = input.action_maps.maps["Gameplay"].actions["Move"].action_id;
    let fire = input.action_maps.maps["Gameplay"].actions["Fire"].action_id;

    write_control(&steam, 30, "Gamepad/LeftStickX", ActionValue::Axis(0.5));
    write_control(&steam, 30, "Gamepad/South", ActionValue::Bool(true));
    write_action(&steam, first, fire, ActionValue::Bool(true));
    write_control(&pad, 10, "Gamepad/South", ActionValue::Bool(true));
    input.poll_tick(0.125).unwrap();
    let log = &input.user(first).unwrap().intent_log;
    assert!(log.is_pressed(fire), "the provider's press");
    assert!(
        !log.current_value(movement).as_bool(),
        "no binding reads the action-mode pad's stick"
    );
    assert!(
        input.user(second).unwrap().intent_log.is_pressed(fire),
        "a pad in bindings mode still binds"
    );

    // South stays held on the action-mode pad; the provider's release wins.
    write_action(&steam, first, fire, ActionValue::Bool(false));
    input.poll_tick(0.125).unwrap();
    assert!(!input.user(first).unwrap().intent_log.is_pressed(fire));

    assert_eq!(input.open_binding_panel(first), Ok(true));
    assert_eq!(input.open_binding_panel(second), Ok(false));
    assert_eq!(steam.lock().unwrap().panels, [first]);
}

#[test]
fn pushing_a_context_reports_the_users_active_maps() {
    let (mut input, _pad, steam) = action_mode_fixture();
    let primary = input.primary_user();
    let first = input.add_user().unwrap();
    input.pair(first, DeviceId(30)).unwrap();
    let gameplay = input.action_maps.map_id("Gameplay").unwrap();
    let menu = input.action_maps.map_id("Menu").unwrap();
    let take_reports = || std::mem::take(&mut steam.lock().unwrap().reports);

    input.poll_tick(0.125).unwrap();
    assert_eq!(
        take_reports(),
        [
            (primary, vec![DeviceId(10)], vec![gameplay]),
            (first, vec![DeviceId(30)], vec![gameplay]),
        ]
    );

    input
        .user_mut(first)
        .unwrap()
        .context_stack
        .push(crate::InputContextDescriptor {
            name: "Menu".into(),
            priority: 1,
            map: "Menu".into(),
            blocking: crate::InputBlocking::None,
        })
        .unwrap();
    input.poll_tick(0.125).unwrap();
    assert_eq!(
        take_reports(),
        [(first, vec![DeviceId(30)], vec![menu, gameplay])]
    );

    input.poll_tick(0.125).unwrap();
    assert!(take_reports().is_empty(), "nothing changed");
}
