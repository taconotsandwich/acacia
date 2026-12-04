use crate::control_path::ControlPathInterner;
use crate::hash::HashSet;
use crate::mapping::candidates::ControlValues;
use crate::mapping::{BindingSource, CompositeBinding};
use crate::raw::RawDeviceState;

#[test]
fn two_modifier_binding_requires_every_control_to_be_available() {
    let paths = ["Keyboard/ControlLeft", "Keyboard/ShiftLeft", "Keyboard/Space"];
    let source = BindingSource::Composite(CompositeBinding::TwoModifier {
        modifier1: paths[0].into(),
        modifier2: paths[1].into(),
        binding: paths[2].into(),
    });
    let raw = RawDeviceState::default();
    let interner = ControlPathInterner::new();
    for blocked_path in [None, Some(paths[0]), Some(paths[1]), Some(paths[2])] {
        let blocked: HashSet<String> = blocked_path.into_iter().map(str::to_owned).collect();
        let controls = ControlValues {
            raw_state: &raw,
            devices: None,
            interner: &interner,
            blocked: &blocked,
            blocks_keyboard: false,
            block_text_edit_keys: false,
            allow_arrow_keys: false,
        };
        assert_eq!(
            controls.inputs(&source).len(),
            usize::from(blocked_path.is_none()),
            "{blocked_path:?}"
        );
    }
}
