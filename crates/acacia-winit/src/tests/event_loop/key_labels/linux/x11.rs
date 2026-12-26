//! Queue installation for X11 key labels.

use std::borrow::Cow;

use acacia_input_core::control_path::{ControlPathInterner, InputDeviceId};
use acacia_input_core::provider::InputProvider;

use super::super::super::super::input::WinitInputProvider;
use super::*;

fn key_name(provider: &WinitInputProvider, key: &str) -> Option<String> {
    provider
        .display_name(InputDeviceId(0), &format!("Keyboard/{key}"))
        .map(Cow::into_owned)
}

#[test]
fn install_key_labels_updates_queue_when_present_and_preserves_existing_on_none() {
    let queue = SharedInputQueue::default();
    let mut provider = WinitInputProvider::new(queue.clone());

    install_key_labels(&queue, None);
    provider.poll(&mut Vec::new(), &mut Vec::new(), &mut ControlPathInterner::new());
    assert_eq!(key_name(&provider, "KeyW").as_deref(), Some("W"));

    install_key_labels(&queue, Some(KeyLabels::new([("KeyW".to_owned(), "Z".to_owned())])));
    provider.poll(&mut Vec::new(), &mut Vec::new(), &mut ControlPathInterner::new());
    assert_eq!(key_name(&provider, "KeyW").as_deref(), Some("Z"));
    assert_eq!(key_name(&provider, "KeyQ").as_deref(), Some("Q"));

    install_key_labels(&queue, None);
    provider.poll(&mut Vec::new(), &mut Vec::new(), &mut ControlPathInterner::new());
    assert_eq!(
        key_name(&provider, "KeyW").as_deref(),
        Some("Z"),
        "None leaves previously installed labels intact"
    );
}
