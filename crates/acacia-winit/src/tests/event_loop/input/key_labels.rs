//! The winit keyboard names each key by the label the keyboard layout in
//! use prints on it.

use super::*;

fn provider() -> (SharedInputQueue, WinitInputProvider) {
    let queue = SharedInputQueue::default();
    (queue.clone(), WinitInputProvider::new(queue))
}

fn key_name(provider: &WinitInputProvider, key: &str) -> Option<String> {
    provider
        .display_name(DeviceId(0), &format!("Keyboard/{key}"))
        .map(Cow::into_owned)
}

#[test]
fn key_display_name_falls_back_to_the_us_label() {
    let (_, provider) = provider();
    assert_eq!(key_name(&provider, "Backquote").as_deref(), Some("`"));
    assert_eq!(key_name(&provider, "KeyW").as_deref(), Some("W"));
    assert_eq!(key_name(&provider, "NotAKey"), None);
}

#[test]
fn installed_labels_win_over_the_us_table() {
    let (queue, mut provider) = provider();
    queue
        .lock()
        .unwrap()
        .install_key_labels(KeyLabels::new([("KeyW".to_owned(), "Z".to_owned())]));
    provider.poll(
        &mut Vec::new(),
        &mut Vec::new(),
        &mut ControlPathInterner::new(),
    );
    assert_eq!(key_name(&provider, "KeyW").as_deref(), Some("Z"));
    assert_eq!(
        key_name(&provider, "KeyQ").as_deref(),
        Some("Q"),
        "a key the layout gives no label keeps its US one"
    );
}
