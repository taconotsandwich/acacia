fn platform_user(value: u64) -> Option<crate::provider::PlatformUserId> {
    crate::provider::PlatformUserId::new(value)
}

fn platform_pads(
    pad10: Option<crate::provider::PlatformUserId>,
    pad11: Option<crate::provider::PlatformUserId>,
) -> Vec<InputDeviceDescription> {
    [(10, pad10), (11, pad11)]
        .into_iter()
        .map(|(id, platform_user)| InputDeviceDescription {
            id: InputDeviceId(id),
            layout: "Gamepad".into(),
            name: "Test pad".into(),
            platform_user,
            controls: Vec::new(),
        })
        .collect()
}

fn platform_poll(input: &mut InputState, devices: Vec<InputDeviceDescription>, pressed: &[u32]) {
    let mut provider = MockProvider::with_devices(devices);
    for device in pressed {
        provider.enqueue(QueuedInputEvent {
            device_id: InputDeviceId(*device),
            control_path: "Gamepad/South".into(),
            value: InputValue::Button(true),
        });
    }
    input.set_provider(Box::new(provider));
    input.poll_tick(0.125).unwrap();
}

fn platform_fixture(devices: &[InputDeviceDescription]) -> InputState {
    let mut input = users_fixture();
    input.set_provider(Box::new(MockProvider::with_devices(devices.to_vec())));
    input
}

fn paired(input: &InputState, user: crate::InputUser) -> Vec<InputDeviceId> {
    input.user(user).unwrap().paired_devices().collect()
}

fn unpaired_uses(input: &InputState) -> Vec<InputDeviceId> {
    input
        .pending_unpaired_device_uses
        .iter()
        .map(|used| used.device.id())
        .collect()
}

fn fire_pressed(input: &InputState, user: crate::InputUser) -> bool {
    let fire = input.action_maps.maps["Gameplay"].actions["Fire"].action_id;
    input.user(user).unwrap().intent_log.is_pressed(fire)
}

#[test]
fn device_with_a_known_platform_user_joins_that_user() {
    let devices = platform_pads(platform_user(7), platform_user(7));
    let mut input = platform_fixture(&devices);
    let user = input.add_user().unwrap();
    input.pair(user, InputDeviceId(10)).unwrap();

    platform_poll(&mut input, devices, &[11]);

    assert_eq!(paired(&input, user), vec![InputDeviceId(10), InputDeviceId(11)]);
    assert!(unpaired_uses(&input).is_empty());
    assert!(fire_pressed(&input, user));
    assert!(!fire_pressed(&input, input.primary_user()));
}

#[test]
fn device_without_a_platform_user_still_reports_unpaired_use() {
    let devices = platform_pads(None, None);
    let mut input = platform_fixture(&devices);
    let user = input.add_user().unwrap();
    input.pair(user, InputDeviceId(10)).unwrap();

    platform_poll(&mut input, devices, &[11]);

    assert_eq!(paired(&input, user), vec![InputDeviceId(10)]);
    let device = crate::device::InputDevice::of(input.layouts(), input.device_description(InputDeviceId(11)).unwrap());
    assert_eq!(
        input.pending_unpaired_device_uses,
        vec![crate::InputUnpairedDeviceUse {
            device,
            control: crate::device_control::InputControlPath::of_gamepad_button(crate::gamepad::GamepadButton::South),
        }]
    );
    assert!(!fire_pressed(&input, user));
    assert!(fire_pressed(&input, input.primary_user()));
}

#[test]
fn platform_grouping_never_takes_a_device_another_user_paired() {
    let devices = platform_pads(platform_user(7), platform_user(7));
    let mut input = platform_fixture(&devices);
    let first = input.add_user().unwrap();
    let second = input.add_user().unwrap();
    input.pair(first, InputDeviceId(10)).unwrap();
    input.pair(second, InputDeviceId(11)).unwrap();

    platform_poll(&mut input, devices, &[11]);

    assert_eq!(paired(&input, first), vec![InputDeviceId(10)]);
    assert_eq!(paired(&input, second), vec![InputDeviceId(11)]);
    assert!(!fire_pressed(&input, first));
    assert!(fire_pressed(&input, second));
    assert!(unpaired_uses(&input).is_empty());
}

#[test]
fn unpaired_device_skips_platform_grouping_until_it_reconnects() {
    let devices = platform_pads(platform_user(7), platform_user(7));
    let mut input = platform_fixture(&devices);
    let user = input.add_user().unwrap();
    input.pair(user, InputDeviceId(10)).unwrap();
    platform_poll(&mut input, devices.clone(), &[]);
    assert_eq!(paired(&input, user), vec![InputDeviceId(10), InputDeviceId(11)]);

    input.unpair(user, InputDeviceId(11)).unwrap();
    platform_poll(&mut input, devices.clone(), &[11]);
    assert_eq!(paired(&input, user), vec![InputDeviceId(10)]);
    assert_eq!(unpaired_uses(&input), vec![InputDeviceId(11)]);

    platform_poll(&mut input, devices[..1].to_vec(), &[]);
    platform_poll(&mut input, devices, &[11]);
    assert_eq!(paired(&input, user), vec![InputDeviceId(10), InputDeviceId(11)]);
    assert!(unpaired_uses(&input).is_empty());
}

#[test]
fn removed_users_devices_do_not_join_another_user_of_their_platform_user() {
    let devices = platform_pads(platform_user(7), platform_user(7));
    let mut input = platform_fixture(&devices);
    let removed = input.add_user().unwrap();
    let survivor = input.add_user().unwrap();
    input.pair(removed, InputDeviceId(10)).unwrap();
    input.pair(survivor, InputDeviceId(11)).unwrap();
    input.remove_user(removed).unwrap();

    platform_poll(&mut input, devices, &[10]);

    assert_eq!(paired(&input, survivor), vec![InputDeviceId(11)]);
    assert!(input.primary().paired_devices().next().is_none());
    assert_eq!(unpaired_uses(&input), vec![InputDeviceId(10)]);
    assert!(!fire_pressed(&input, survivor));
}

struct PlatformUserUpdateProvider {
    devices: Vec<InputDeviceDescription>,
    update: Option<Option<crate::provider::PlatformUserId>>,
    events: Vec<QueuedInputEvent>,
}

impl crate::provider::InputProvider for PlatformUserUpdateProvider {
    fn poll(
        &mut self,
        events: &mut Vec<RawInputEvent>,
        _text_events: &mut Vec<crate::raw::TextInputEvent>,
        controls: &mut ControlPathInterner,
    ) {
        if let Some(platform_user) = self.update.take() {
            self.devices[1].platform_user = platform_user;
        }
        events.extend(self.events.drain(..).map(|event| event.intern(controls)));
    }

    fn devices(&self) -> &[InputDeviceDescription] {
        &self.devices
    }

    fn set_haptics(&mut self, _device_id: InputDeviceId, _low: f32, _high: f32, _duration_secs: f32) {}

    fn stop_haptics(&mut self, _device_id: InputDeviceId) {}
}

#[test]
fn device_joins_when_its_provider_reports_the_platform_user_later() {
    let mut input = users_fixture();
    input.set_provider(Box::new(PlatformUserUpdateProvider {
        devices: platform_pads(platform_user(7), None),
        update: Some(platform_user(7)),
        events: vec![QueuedInputEvent {
            device_id: InputDeviceId(11),
            control_path: "Gamepad/South".into(),
            value: InputValue::Button(true),
        }],
    }));
    let user = input.add_user().unwrap();
    input.pair(user, InputDeviceId(10)).unwrap();

    input.poll_tick(0.125).unwrap();

    assert_eq!(paired(&input, user), vec![InputDeviceId(10), InputDeviceId(11)]);
    assert!(unpaired_uses(&input).is_empty());
    assert!(fire_pressed(&input, user));
}
