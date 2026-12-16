#[derive(Debug, PartialEq)]
enum UserRumbleCall { Start(InputDeviceId, f32, f32, f32), Stop(InputDeviceId) }

struct UserRumbleProvider {
    inner: MockProvider,
    calls: std::sync::Arc<std::sync::Mutex<Vec<UserRumbleCall>>>,
}

impl InputProvider for UserRumbleProvider {
    fn poll(&mut self, events: &mut Vec<RawInputEvent>, text: &mut Vec<crate::raw::TextInputEvent>, controls: &mut ControlPathInterner) {
        self.inner.poll(events, text, controls);
    }
    fn devices(&self) -> &[InputDeviceDescription] { self.inner.devices() }
    fn set_haptics(&mut self, id: InputDeviceId, low: f32, high: f32, duration: f32) {
        self.calls.lock().unwrap().push(UserRumbleCall::Start(id, low, high, duration));
    }
    fn stop_haptics(&mut self, id: InputDeviceId) { self.calls.lock().unwrap().push(UserRumbleCall::Stop(id)); }
}

#[test]
fn user_rumble_stops_at_play_exit_and_rejects_invalid_intensity() {
    let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut input = InputResource::new();
    input.set_provider(Box::new(UserRumbleProvider { inner: MockProvider::with_devices(user_test_devices()), calls: calls.clone() }));
    let user = input.primary_user();
    input.pair(user, InputDeviceId(10)).unwrap();
    assert_eq!(input.rumble(user, f32::NAN, 0.5, std::time::Duration::ZERO), Err(crate::InputRumbleError::InvalidIntensity));
    assert!(calls.lock().unwrap().is_empty());
    input.rumble(user, 0.25, 0.75, std::time::Duration::from_millis(500)).unwrap();
    input.end_play();
    assert_eq!(*calls.lock().unwrap(), vec![UserRumbleCall::Start(InputDeviceId(10), 0.25, 0.75, 0.5), UserRumbleCall::Stop(InputDeviceId(10))]);
    input.stop_rumble(user).unwrap();
    assert_eq!(calls.lock().unwrap().len(), 2);
}
