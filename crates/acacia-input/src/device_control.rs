//! A device's controls as a script names them: control paths, the controls a
//! device lists, and the usages a control fills.

use std::borrow::Cow;

use crate::device::{InputDevice, InputDeviceLayout};
use crate::gamepad::{GamepadAxis, GamepadButton};
use crate::mouse::MouseButton;
use crate::pen::PenButton;
use crate::provider::ControlInfo;
use crate::raw::Key;
use crate::types::{GamepadStick, InputControlBindingKind, InputValue, InputValueKind};
use crate::{ControlId, Input};

/// A control's `Layout/control` path, such as `Gamepad/South`. The default
/// path names no control.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct InputControlPath {
    path: Cow<'static, str>,
}

impl InputControlPath {
    /// The path that names no control.
    pub const NONE: Self = Self::builtin("");
    pub const MOUSE_POSITION: Self = Self::builtin("Mouse/Position");
    pub const MOUSE_DELTA: Self = Self::builtin("Mouse/Delta");
    pub const MOUSE_SCROLL: Self = Self::builtin("Mouse/ScrollDelta");

    const fn builtin(path: &'static str) -> Self {
        Self {
            path: Cow::Borrowed(path),
        }
    }

    pub(crate) fn from_path(path: String) -> Self {
        Self { path: Cow::Owned(path) }
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.path
    }

    /// Whether the path names no control.
    pub fn is_none(&self) -> bool {
        self.path.is_empty()
    }

    /// The layout the path's control belongs to; invalid for the path that
    /// names none.
    pub fn layout(&self) -> InputDeviceLayout {
        self.path
            .split_once('/')
            .map_or_else(InputDeviceLayout::default, |(layout, _)| {
                InputDeviceLayout::declared(layout)
            })
    }

    /// The control's name within its layout: `South` of `Gamepad/South`.
    pub fn control_name(&self) -> &str {
        self.path.split_once('/').map_or("", |(_, control)| control)
    }

    /// The path `text` names, when a layout declares its control.
    pub fn parse(input: &Input, text: &str) -> Option<Self> {
        input
            .state
            .layouts()
            .control(text)
            .is_some()
            .then(|| Self::from_path(text.to_owned()))
    }

    /// The key's path; [`Self::NONE`] for [`Key::None`].
    pub fn of_key(key: Key) -> Self {
        Self::builtin(key.path())
    }

    pub fn of_mouse_button(button: MouseButton) -> Self {
        Self::builtin(button.path())
    }

    pub fn of_gamepad_button(button: GamepadButton) -> Self {
        Self::builtin(button.path())
    }

    pub fn of_gamepad_axis(axis: GamepadAxis) -> Self {
        Self::builtin(axis.path())
    }

    pub fn of_pen_button(button: PenButton) -> Self {
        Self::builtin(button.path())
    }

    pub fn of_gamepad_stick(stick: GamepadStick) -> Self {
        Self::builtin(match stick {
            GamepadStick::Left => "Gamepad/LeftStick",
            GamepadStick::Right => "Gamepad/RightStick",
        })
    }

    /// The control's id, while some provider has reported it.
    pub(crate) fn control(&self, input: &Input) -> Option<ControlId> {
        input.state.interner.lookup(&self.path).map(ControlId)
    }
}

impl std::fmt::Display for InputControlPath {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.path)
    }
}

/// One control a device lists.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct InputControl {
    device: InputDevice,
    path: InputControlPath,
    value_kind: InputValueKind,
    binding_kind: InputControlBindingKind,
    custom_schema_hash: u64,
}

impl InputControl {
    pub(crate) fn new(
        device: InputDevice,
        path: InputControlPath,
        info: &ControlInfo,
        custom_schema_hash: u64,
    ) -> Self {
        Self {
            device,
            path,
            value_kind: info.value_type.clone(),
            binding_kind: info.binding_kind,
            custom_schema_hash,
        }
    }

    pub fn path(&self) -> &InputControlPath {
        &self.path
    }

    pub fn name(&self) -> &str {
        self.path.control_name()
    }

    pub fn device(&self) -> &InputDevice {
        &self.device
    }

    pub fn value_kind(&self) -> &InputValueKind {
        &self.value_kind
    }

    pub fn binding_kind(&self) -> InputControlBindingKind {
        self.binding_kind
    }

    /// Whether a binding may name the control.
    pub fn is_rebindable(&self) -> bool {
        self.binding_kind != InputControlBindingKind::None
    }

    /// The id of a custom value's type; 0 for a built-in kind.
    pub fn custom_type_id(&self) -> u64 {
        acacia_input_core::engine::input_value_kind_type_id(&self.value_kind)
    }

    /// The schema hash of a custom value's type; 0 for a built-in kind.
    pub fn custom_schema_hash(&self) -> u64 {
        self.custom_schema_hash
    }

    /// The control's value in the latest frame.
    pub fn value(&self, input: &Input) -> InputValue {
        if !self.device.layout().is_valid() || self.path.is_none() {
            return InputValue::None;
        }
        let state = &input.state;
        state.validated_control_value(state.device_path_value(self.device.id(), self.path.as_str()))
    }

    /// Whether the control's value is away from rest.
    pub fn is_actuated(&self, input: &Input) -> bool {
        self.value(input).button()
    }

    /// Whether the button went down this frame; `None` for a control that is
    /// not a button.
    pub fn started_this_frame(&self, input: &Input) -> Option<bool> {
        self.edge(input, true)
    }

    /// Whether the button went up this frame; `None` for a control that is
    /// not a button.
    pub fn canceled_this_frame(&self, input: &Input) -> Option<bool> {
        self.edge(input, false)
    }

    /// The usages the control fills on its device.
    pub fn usages(&self, input: &Input) -> Vec<InputUsage> {
        input
            .state
            .control_usages(self.device.id(), self.path.as_str())
            .into_iter()
            .map(|usage| InputUsage::from_name(usage.to_owned()))
            .collect()
    }

    fn edge(&self, input: &Input, started: bool) -> Option<bool> {
        if self.value_kind != InputValueKind::Button {
            return None;
        }
        Some(
            self.path
                .control(input)
                .is_some_and(|control| input.state.device_control_edge(self.device.id(), control, started)),
        )
    }
}

/// A role a control fills whatever its name, such as `Submit`. The default
/// usage names none.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct InputUsage {
    name: Cow<'static, str>,
}

impl InputUsage {
    /// The usage that names none.
    pub const NONE: Self = Self::builtin("");

    const fn builtin(name: &'static str) -> Self {
        Self {
            name: Cow::Borrowed(name),
        }
    }

    fn from_name(name: String) -> Self {
        Self { name: Cow::Owned(name) }
    }

    /// Whether the usage names none.
    pub fn is_none(&self) -> bool {
        self.name.is_empty()
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// The usage `name` names, when a layout declares it.
    pub fn parse(input: &Input, name: &str) -> Option<Self> {
        input
            .state
            .layouts()
            .layouts()
            .any(|layout| layout.usage(name).is_some())
            .then(|| Self::from_name(name.to_owned()))
    }
}

/// The usages the built-in layouts declare.
pub struct InputUsages;

impl InputUsages {
    pub const SUBMIT: InputUsage = InputUsage::builtin("Submit");
    pub const CANCEL: InputUsage = InputUsage::builtin("Cancel");
    pub const NAVIGATE: InputUsage = InputUsage::builtin("Navigate");
    pub const MENU: InputUsage = InputUsage::builtin("Menu");
}
