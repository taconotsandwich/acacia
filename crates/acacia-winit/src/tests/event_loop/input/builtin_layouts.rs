//! The winit provider declares its keyboard and mouse by the layout files
//! shipped with acacia-input.

use super::*;
use acacia_input_core::layout::{LayoutFile, LayoutTable};

// Embedded as bytes, as acacia-input embeds them: data the layout parser
// reads, not text a test inspects.
const LAYOUTS: [&[u8]; 2] = [
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../acacia-input/layouts/Keyboard.acaciadata"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../acacia-input/layouts/Mouse.acaciadata"
    )),
];

#[test]
fn keyboard_and_mouse_are_declared_by_their_layouts() {
    let files = LAYOUTS
        .iter()
        .map(|bytes| {
            let source = std::str::from_utf8(bytes).expect("a built-in layout is UTF-8");
            LayoutFile::parse(source).expect("a built-in layout parses")
        })
        .collect();
    let table = LayoutTable::new(files).expect("the built-in layouts resolve");
    let queue = std::sync::Arc::new(std::sync::Mutex::new(WinitInputQueue::default()));
    let provider = WinitInputProvider::new(queue);

    let layouts: Vec<&str> = provider
        .devices()
        .iter()
        .map(|device| device.layout.as_ref())
        .collect();
    assert_eq!(layouts, ["Keyboard", "Mouse"]);
    for device in provider.devices() {
        let layout = table.get(&device.layout).expect("a built-in layout");
        assert_eq!(layout.declaration_errors(device), Vec::<String>::new());
    }
}
