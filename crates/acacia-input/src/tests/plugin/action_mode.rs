/// What a test provider was handed, and what it hands over at the next poll.
#[derive(Default)]
struct ProviderLog {
    devices: Vec<InputDeviceId>,
    controls: Vec<QueuedInputEvent>,
    actions: Vec<crate::provider::ProviderActionEvent>,
    reports: Vec<(crate::InputUser, Vec<InputDeviceId>, Vec<crate::MapId>)>,
    panels: Vec<crate::InputUser>,
}

type SharedProviderLog = std::sync::Arc<std::sync::Mutex<ProviderLog>>;

/// One pad, in the given resolution mode; in action mode it has a binding
/// panel.
struct ModeProvider {
    devices: Vec<InputDeviceDescription>,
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

    fn devices(&self) -> &[InputDeviceDescription] {
        &self.devices
    }

    fn set_haptics(&mut self, _device_id: InputDeviceId, _low: f32, _high: f32, _duration_secs: f32) {}

    fn stop_haptics(&mut self, _device_id: InputDeviceId) {}

    fn resolution(&self, _device_id: InputDeviceId) -> crate::provider::InputResolution {
        self.resolution
    }

    fn poll_actions(&mut self, actions: &mut Vec<crate::provider::ProviderActionEvent>) {
        actions.append(&mut self.log.lock().unwrap().actions);
    }

    fn active_maps_changed(&mut self, user: crate::InputUser, devices: &[InputDeviceId], maps: &[crate::MapId]) {
        self.log
            .lock()
            .unwrap()
            .reports
            .push((user, devices.to_vec(), maps.to_vec()));
    }

    fn binding_panel(&mut self, user: crate::InputUser, devices: &[InputDeviceId]) -> Option<crate::provider::InputBindingPanel> {
        let opens = self.resolution == crate::provider::InputResolution::Actions
            && devices.iter().any(|device| self.devices[0].id == *device);
        let log = self.log.clone();
        opens.then(|| crate::provider::InputBindingPanel::new(move || {
            log.lock().unwrap().panels.push(user);
            true
        }))
    }
}

fn mode_provider(
    id: u32,
    resolution: crate::provider::InputResolution,
) -> (Box<ModeProvider>, SharedProviderLog) {
    let log = SharedProviderLog::default();
    log.lock().unwrap().devices.push(InputDeviceId(id));
    let provider = ModeProvider {
        devices: vec![InputDeviceDescription {
            id: InputDeviceId(id),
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
fn action_mode_fixture() -> (InputState, SharedProviderLog, SharedProviderLog) {
    let mut input = users_fixture();
    let (pad, pad_log) = mode_provider(10, crate::provider::InputResolution::Bindings);
    let (steam, steam_log) = mode_provider(30, crate::provider::InputResolution::Actions);
    input.set_provider(pad);
    input.add_provider(steam);
    (input, pad_log, steam_log)
}

fn write_control(log: &SharedProviderLog, device: u32, path: &'static str, value: InputValue) {
    log.lock().unwrap().controls.push(QueuedInputEvent {
        device_id: InputDeviceId(device),
        control_path: path.into(),
        value,
    });
}

fn write_action(log: &SharedProviderLog, user: crate::InputUser, action: crate::ActionId, value: InputValue) {
    let mut log = log.lock().unwrap();
    let devices = log.devices.clone();
    log.actions.push(crate::provider::ProviderActionEvent {
            devices,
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
    input.pair(first, InputDeviceId(30)).unwrap();
    input.pair(second, InputDeviceId(10)).unwrap();
    let movement = input.action_maps.maps["Gameplay"].actions["Move"].action_id;
    let fire = input.action_maps.maps["Gameplay"].actions["Fire"].action_id;

    write_control(&steam, 30, "Gamepad/LeftStickX", InputValue::Axis(0.5));
    write_control(&steam, 30, "Gamepad/South", InputValue::Button(true));
    write_action(&steam, first, fire, InputValue::Button(true));
    write_control(&pad, 10, "Gamepad/South", InputValue::Button(true));
    input.poll_tick(0.125).unwrap();
    let log = &input.user(first).unwrap().intent_log;
    assert!(log.is_pressed(fire), "the provider's press");
    assert!(
        !log.current_value(movement).button(),
        "no binding reads the action-mode pad's stick"
    );
    assert!(
        input.user(second).unwrap().intent_log.is_pressed(fire),
        "a pad in bindings mode still binds"
    );

    // South stays held on the action-mode pad; the provider's release wins.
    write_action(&steam, first, fire, InputValue::Button(false));
    input.poll_tick(0.125).unwrap();
    assert!(!input.user(first).unwrap().intent_log.is_pressed(fire));

    let panel = input.binding_panel(first).unwrap().unwrap();
    assert!(steam.lock().unwrap().panels.is_empty(), "preparation does not open the panel");
    assert!(panel.open());
    assert!(input.binding_panel(second).unwrap().is_none());
    assert_eq!(steam.lock().unwrap().panels, [first]);
}

#[test]
fn a_script_opens_the_binding_panel_of_its_users_devices() {
    let (mut input, _pad, steam) = action_mode_fixture();
    let first = input.add_user().unwrap();
    let second = input.add_user().unwrap();
    input.pair(first, InputDeviceId(30)).unwrap();
    input.pair(second, InputDeviceId(10)).unwrap();
    input.poll_tick(0.125).unwrap();
    let mut input = input.into_input();

    assert_eq!(input.open_binding_panel(first), Ok(true));
    assert_eq!(steam.lock().unwrap().panels, [first]);
    assert_eq!(input.open_binding_panel(second), Ok(false));
    assert!(input.user_is_valid(second));
    let missing = crate::InputUser::from_index(9).unwrap();
    assert!(!input.user_is_valid(missing));
    assert_eq!(
        input.open_binding_panel(missing),
        Err(crate::InputUserError::InvalidUser)
    );
}

#[test]
fn pushing_a_context_reports_the_users_active_maps() {
    let (mut input, _pad, steam) = action_mode_fixture();
    let primary = input.primary_user();
    let first = input.add_user().unwrap();
    input.pair(first, InputDeviceId(30)).unwrap();
    let gameplay = input.action_maps.map_id("Gameplay").unwrap();
    let menu = input.action_maps.map_id("Menu").unwrap();
    let take_reports = || std::mem::take(&mut steam.lock().unwrap().reports);

    input.poll_tick(0.125).unwrap();
    assert_eq!(
        take_reports(),
        [
            (primary, vec![InputDeviceId(10)], vec![gameplay]),
            (first, vec![InputDeviceId(30)], vec![gameplay]),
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
        [(first, vec![InputDeviceId(30)], vec![menu, gameplay])]
    );

    input.poll_tick(0.125).unwrap();
    assert!(take_reports().is_empty(), "nothing changed");
}
