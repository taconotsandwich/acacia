use super::InputState;
use crate::provider::InputDeviceDescription;
use crate::raw::RawDeviceState;
use crate::{ControlId, InputDeviceId, InputProvider, InputValue};
use acacia_core::{Quaternion, Vector2, Vector3};

impl InputState {
    /// Whether a provider lists a device of `layout`.
    pub fn has_device(&self, layout: &str) -> bool {
        self.providers.devices().iter().any(|device| device.layout == layout)
    }

    pub fn device_raw_state(&self, device: InputDeviceId) -> Option<&RawDeviceState> {
        self.physical.get(device).map(|device| &device.raw)
    }

    /// The device a provider lists under `device`.
    pub fn device_description(&self, device: InputDeviceId) -> Option<&InputDeviceDescription> {
        self.providers
            .devices()
            .iter()
            .find(|description| description.id == device)
    }

    /// The first device whose layout is or extends `TouchScreen`.
    pub fn touchscreen(&self) -> Option<&InputDeviceDescription> {
        self.providers
            .devices()
            .iter()
            .find(|device| self.layouts.is(&device.layout, "TouchScreen"))
    }

    /// The user `device` is paired with.
    #[cfg(feature = "action-maps")]
    pub fn device_user(&self, device: InputDeviceId) -> Option<crate::InputUser> {
        self.users().find(|user| {
            self.user(*user)
                .is_ok_and(|state| state.paired_devices().any(|id| id == device))
        })
    }

    /// The name `device`'s provider shows for the control at `path`, or the
    /// path's control name when it shows none.
    pub fn control_display_name(&self, device: Option<InputDeviceId>, path: &str) -> String {
        device
            .and_then(|device| self.providers.display_name(device, path))
            .map_or_else(
                || path.split_once('/').map_or("", |(_, control)| control).to_owned(),
                |name| name.into_owned(),
            )
    }

    /// The usages the control at `path` fills on `device`: those its layout
    /// gives the control, less any the provider moved to another control,
    /// plus those the provider moved to it.
    pub fn control_usages(&self, device: InputDeviceId, path: &str) -> Vec<&str> {
        let Some(info) = self.device_description(device) else {
            return Vec::new();
        };
        let Some(layout) = self.layouts.get(&info.layout) else {
            return Vec::new();
        };
        layout
            .usages()
            .into_iter()
            .filter(|(usage, default)| {
                self.providers
                    .usage_control(info.id, usage)
                    .map_or_else(|| default.path() == path, |moved| moved == path)
            })
            .map(|(usage, _)| usage)
            .collect()
    }

    /// The control at `path` on `device`, in the latest frame. A control the
    /// device has not reported reads as its layout's rest value.
    pub fn device_path_value(&self, device: InputDeviceId, path: &str) -> InputValue {
        let value = self.device_raw_state(device).map_or(InputValue::None, |raw| {
            crate::raw_control::resolve_control_value(path, raw, &self.interner)
        });
        let kind = self.layouts.control(path).map(|control| control.control.value);
        match (kind, value) {
            (Some(crate::layout::LayoutValue::Axis), InputValue::Button(false)) => InputValue::Axis(0.0),
            (Some(kind), InputValue::None) => match kind {
                crate::layout::LayoutValue::Button => InputValue::Button(false),
                crate::layout::LayoutValue::Axis => InputValue::Axis(0.0),
                crate::layout::LayoutValue::Vector2 => InputValue::Vector2(Vector2::ZERO),
                crate::layout::LayoutValue::Vector3 => InputValue::Vector3(Vector3::ZERO),
                crate::layout::LayoutValue::Quaternion => InputValue::Quaternion(Quaternion::IDENTITY),
                crate::layout::LayoutValue::Pose => InputValue::Pose {
                    position: Vector3::ZERO,
                    rotation: Quaternion::IDENTITY,
                },
            },
            (_, value) => value,
        }
    }

    /// A control's value as scripts read it: a custom value whose payload
    /// does not match its registered schema reads as no value.
    pub fn validated_control_value(&self, value: InputValue) -> InputValue {
        #[cfg(feature = "action-maps")]
        {
            let value = self.action_maps.normalize_action_value(value);
            match &value {
                InputValue::Custom {
                    type_id,
                    schema_hash,
                    bytes,
                    ..
                } if !self.action_maps.validate_custom_payload(*type_id, *schema_hash, bytes) => InputValue::None,
                _ => value,
            }
        }
        #[cfg(not(feature = "action-maps"))]
        {
            value
        }
    }

    /// An action's value as scripts read it: a value of another type than
    /// the action declares reads as no value.
    #[cfg(feature = "action-maps")]
    pub fn validated_action_value(&self, action: crate::ActionId, value: InputValue) -> InputValue {
        let value = self.action_maps.normalize_action_value(value);
        let Some(value_type) = self.action_maps.action_value_type(action) else {
            return self.validated_control_value(value);
        };
        if self.action_maps.validate_action_value(value_type, &value) {
            value
        } else {
            InputValue::None
        }
    }

    /// The platform account of the first device `user` holds that has one.
    #[cfg(feature = "action-maps")]
    pub fn user_platform_user(&self, user: crate::InputUser) -> Option<crate::provider::PlatformUserId> {
        self.user(user)
            .ok()?
            .paired_devices()
            .find_map(|device| self.device_description(device)?.platform_user)
    }

    /// The name the slot's bound device shows for its control.
    #[cfg(feature = "action-maps")]
    pub fn binding_display_name(&self, slot: &crate::InputBindingSlot) -> Result<String, crate::BindingError> {
        let path = self.binding_path(slot)?;
        Ok(self.control_display_name(self.binding_device(slot)?, path))
    }

    /// The texture the slot's bound device shows for its control.
    #[cfg(feature = "action-maps")]
    pub fn binding_glyph(&self, slot: &crate::InputBindingSlot) -> Option<acacia_core::AssetId> {
        let device = self.binding_device(slot).ok()??;
        self.providers.glyph(device, self.binding_path(slot).ok()?)
    }

    /// The schema hash of a custom value type; 0 for a built-in kind.
    pub fn control_schema_hash(&self, value_type: &crate::InputValueKind) -> u64 {
        #[cfg(feature = "action-maps")]
        {
            self.action_maps.value_type_schema_hash(value_type)
        }
        #[cfg(not(feature = "action-maps"))]
        {
            let _ = value_type;
            0
        }
    }

    pub fn device_control_value(&self, device: InputDeviceId, control: ControlId) -> InputValue {
        self.interner
            .resolve(control.0)
            .map_or(InputValue::None, |path| self.device_path_value(device, path))
    }

    pub fn device_control_edge(&self, device: InputDeviceId, control: ControlId, started: bool) -> bool {
        let Some(raw) = self.device_raw_state(device) else {
            return false;
        };
        let Some((layout, _)) = self.interner.resolve(control.0).and_then(|path| path.split_once('/')) else {
            return false;
        };
        match layout {
            "Keyboard" => {
                if started {
                    raw.keyboard.is_down(control)
                } else {
                    raw.keyboard.is_up(control)
                }
            }
            "Mouse" => {
                if started {
                    raw.mouse.is_down(control)
                } else {
                    raw.mouse.is_up(control)
                }
            }
            "Gamepad" => raw.gamepads.iter().any(|pad| {
                if started {
                    pad.is_down(control)
                } else {
                    pad.is_up(control)
                }
            }),
            _ => {
                if started {
                    raw.generic_started.contains(&control)
                } else {
                    raw.generic_canceled.contains(&control)
                }
            }
        }
    }
}
