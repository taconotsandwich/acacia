/// Two pads, where the provider moves Submit to East on pad 100 only.
struct MovedSubmitProvider(crate::provider::MockProvider);

impl InputProvider for MovedSubmitProvider {
    fn poll(
        &mut self,
        events: &mut Vec<RawInputEvent>,
        text: &mut Vec<crate::raw::TextInputEvent>,
        controls: &mut ControlPathInterner,
    ) {
        self.0.poll(events, text, controls);
    }

    fn devices(&self) -> &[InputDeviceDescription] {
        self.0.devices()
    }

    fn usage_control(&self, device_id: InputDeviceId, usage: &str) -> Option<&str> {
        (device_id == InputDeviceId(100) && usage == "Submit").then_some("Gamepad/East")
    }

    fn set_haptics(&mut self, _: InputDeviceId, _: f32, _: f32, _: f32) {}
    fn stop_haptics(&mut self, _: InputDeviceId) {}
}

#[test]
fn submit_usage_binds_the_control_the_provider_assigns() {
    let asset = crate::config::InputConfig::from_asset_toml(
        r#"
[maps.Menu]
default = true
[maps.Menu.actions.Confirm]
type = "Button"
[[maps.Menu.actions.Confirm.bindings]]
usage = "Submit"
"#,
    )
    .unwrap();
    let mut input = crate::tests::resource_from_asset(&asset).unwrap();
    let confirm = input.action_maps.maps["Menu"].actions["Confirm"].action_id;
    let mut poll = |events: &[(u32, &str, bool)]| {
        let mut provider = MovedSubmitProvider(MockProvider::with_devices(
            [100, 101]
                .map(|id| InputDeviceDescription {
                    id: InputDeviceId(id),
                    layout: "Gamepad".into(),
                    name: format!("Pad {id}"),
                    platform_user: None,
                    controls: Vec::new(),
                })
                .to_vec(),
        ));
        for &(device, path, pressed) in events {
            provider.0.enqueue(QueuedInputEvent {
                device_id: InputDeviceId(device),
                control_path: path.to_owned().into(),
                value: InputValue::Button(pressed),
            });
        }
        input.set_provider(Box::new(provider));
        input.poll_tick(1.0 / 60.0).unwrap();
        input.primary().intent_log.is_pressed(confirm)
    };

    assert!(!poll(&[]));
    assert!(
        !poll(&[(100, "Gamepad/South", true)]),
        "pad 100 gives Submit to East, so South does not confirm"
    );
    assert!(poll(&[(100, "Gamepad/South", false), (100, "Gamepad/East", true)]));
    assert!(!poll(&[(100, "Gamepad/East", false)]));
    assert!(
        poll(&[(101, "Gamepad/South", true)]),
        "pad 101 keeps the layout's Submit, South"
    );
}
