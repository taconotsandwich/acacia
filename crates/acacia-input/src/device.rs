//! The devices a script reads: the providers' device list, each device's
//! layout and controls, and the change events.

use std::borrow::Cow;

use crate::device_control::{InputControl, InputControlPath};
use crate::layout::LayoutTable;
use crate::provider::{InputDeviceDescription, PlatformUserId};
use crate::{Input, InputDeviceId, InputProvider};
use acacia_core::AssetId;

/// A device layout: a built-in one such as `Keyboard`, or one a layout file
/// declares. The default layout names none and is not valid.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct InputDeviceLayout {
    name: Cow<'static, str>,
}

impl InputDeviceLayout {
    const fn builtin(name: &'static str) -> Self {
        Self {
            name: Cow::Borrowed(name),
        }
    }

    /// The layout of a path a layout file declared.
    pub(crate) fn declared(name: &str) -> Self {
        Self {
            name: Cow::Owned(name.to_owned()),
        }
    }

    /// The layout named `name`, or the invalid layout when no layout file
    /// declares it.
    pub(crate) fn named(layouts: &LayoutTable, name: &str) -> Self {
        match layouts.get(name) {
            Some(layout) => Self {
                name: Cow::Owned(layout.name().to_owned()),
            },
            None => Self::default(),
        }
    }

    /// Whether the layout names one a layout file declares.
    pub fn is_valid(&self) -> bool {
        !self.name.is_empty()
    }

    /// `"Gamepad"`: the name layout files and control paths use.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The layout this one extends, or the invalid layout for one that
    /// extends none.
    pub fn base(&self, input: &Input) -> InputDeviceLayout {
        let layouts = input.state.layouts();
        layouts
            .get(&self.name)
            .and_then(|layout| layout.base())
            .map_or_else(Self::default, |base| Self::named(layouts, base.name()))
    }

    /// Whether this layout is `layout` or extends it.
    pub fn is(&self, input: &Input, layout: &InputDeviceLayout) -> bool {
        self.is_valid() && layout.is_valid() && input.state.layouts().is(&self.name, &layout.name)
    }
}

/// The built-in layouts.
pub struct InputLayouts;

impl InputLayouts {
    pub const KEYBOARD: InputDeviceLayout = InputDeviceLayout::builtin("Keyboard");
    pub const MOUSE: InputDeviceLayout = InputDeviceLayout::builtin("Mouse");
    pub const GAMEPAD: InputDeviceLayout = InputDeviceLayout::builtin("Gamepad");
    pub const TOUCHSCREEN: InputDeviceLayout = InputDeviceLayout::builtin("TouchScreen");
    pub const PEN: InputDeviceLayout = InputDeviceLayout::builtin("Pen");
    pub const GYROSCOPE: InputDeviceLayout = InputDeviceLayout::builtin("Gyroscope");
    pub const ACCELEROMETER: InputDeviceLayout = InputDeviceLayout::builtin("Accelerometer");
    pub const ATTITUDE_SENSOR: InputDeviceLayout = InputDeviceLayout::builtin("AttitudeSensor");
}

/// A device a provider lists, as it was when read. Two devices are equal
/// when they have the same id and both have a valid layout or neither does.
#[derive(Debug, Clone)]
pub struct InputDevice {
    id: InputDeviceId,
    layout: InputDeviceLayout,
    name: String,
    platform_user: Option<PlatformUserId>,
}

impl InputDevice {
    pub(crate) fn new(
        layouts: &LayoutTable,
        id: InputDeviceId,
        layout: &str,
        name: &str,
        platform_user: Option<PlatformUserId>,
    ) -> Self {
        Self {
            id,
            layout: InputDeviceLayout::named(layouts, layout),
            name: name.to_owned(),
            platform_user,
        }
    }

    pub(crate) fn of(layouts: &LayoutTable, device: &InputDeviceDescription) -> Self {
        Self::new(layouts, device.id, &device.layout, &device.name, device.platform_user)
    }

    pub fn id(&self) -> InputDeviceId {
        self.id
    }

    /// The device's layout; invalid for a device whose layout no layout file
    /// declares.
    pub fn layout(&self) -> &InputDeviceLayout {
        &self.layout
    }

    /// Whether the device's layout is `layout` or extends it.
    pub fn is(&self, input: &Input, layout: &InputDeviceLayout) -> bool {
        self.layout.is(input, layout)
    }

    /// The name the provider reports for the device.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The platform account the device belongs to, if the platform has one.
    pub fn platform_user(&self) -> Option<PlatformUserId> {
        self.platform_user
    }

    /// Whether a provider still lists the device.
    pub fn is_connected(&self, input: &Input) -> bool {
        self.layout.is_valid() && input.state.device_description(self.id).is_some()
    }

    /// The input user the device is paired with.
    #[cfg(feature = "action-maps")]
    pub fn get_user(&self, input: &Input) -> Option<crate::InputUser> {
        if self.layout.is_valid() {
            input.state.device_user(self.id)
        } else {
            None
        }
    }

    /// The controls the provider lists for the device, empty once it is gone.
    pub fn controls(&self, input: &Input) -> Vec<InputControl> {
        if !self.layout.is_valid() {
            return Vec::new();
        }
        let state = &input.state;
        let Some(description) = state.device_description(self.id) else {
            return Vec::new();
        };
        description
            .controls
            .iter()
            .map(|control| {
                let path = state
                    .layouts()
                    .get(&description.layout)
                    .and_then(|layout| layout.control(&control.name))
                    .map_or(InputControlPath::NONE, |resolved| {
                        InputControlPath::from_path(resolved.path())
                    });
                InputControl::new(
                    self.clone(),
                    path,
                    control,
                    state.control_schema_hash(&control.value_type),
                )
            })
            .collect()
    }

    /// The name the device's provider shows for the control at `path`, or the
    /// path's control name when it shows none.
    pub fn display_name(&self, input: &Input, path: &InputControlPath) -> String {
        if path.is_none() {
            return String::new();
        }
        input.state.control_display_name(Some(self.id), path.as_str())
    }

    /// The texture the device's provider shows for the control at `path`.
    pub fn glyph(&self, input: &Input, path: &InputControlPath) -> Option<AssetId> {
        if !self.layout.is_valid() || path.is_none() {
            return None;
        }
        input.state.providers.glyph(self.id, path.as_str())
    }
}

impl PartialEq for InputDevice {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id && self.layout.is_valid() == other.layout.is_valid()
    }
}

impl Eq for InputDevice {}

impl std::hash::Hash for InputDevice {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.id.hash(state);
        self.layout.is_valid().hash(state);
    }
}

/// Whether a device came or went.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InputDeviceChangeKind {
    Connected,
    Disconnected,
}

/// A device a provider started or stopped listing this frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputDeviceChange {
    pub device: InputDevice,
    pub kind: InputDeviceChangeKind,
}

impl acacia_ecs::Event for InputDeviceChange {}

impl Input {
    /// Every device a provider lists, in the providers' order.
    pub fn devices(&self) -> Vec<InputDevice> {
        let state = &self.state;
        state
            .providers
            .devices()
            .iter()
            .map(|device| InputDevice::of(state.layouts(), device))
            .collect()
    }

    /// The time the latest input frame covered.
    pub fn frame_time(&self) -> std::time::Duration {
        std::time::Duration::try_from_secs_f64(self.state.frame_delta).unwrap_or_default()
    }

    /// The first device whose layout is or extends `layout`.
    pub(crate) fn first_device(&self, layout: &InputDeviceLayout) -> Option<InputDevice> {
        self.devices().into_iter().find(|device| device.is(self, layout))
    }
}

// Without `action-maps` no layout files load, so every device layout reads
// as invalid.
#[cfg(all(test, feature = "action-maps"))]
#[path = "tests/device.rs"]
mod tests;
