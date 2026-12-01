use super::blocking::control_paths;
use super::control::{masked_control_value, resolve_composite_with};
use super::{BindingSource, CompositeBinding};
use crate::ActionValue;
use crate::control_path::ControlPathInterner;
use crate::devices::{PhysicalDevice, SourceAssignment, SourceDevice};
use crate::hash::{HashMap, HashSet};
use crate::raw::{GamepadState, RawDeviceState};
use crate::raw_control::{resolve_control_value, resolve_gamepad_control_value, stick_axes};

pub(crate) struct DeviceView<'a> {
    pub key: SourceDevice,
    pub state: &'a PhysicalDevice,
    pub suppressed: Option<&'a HashSet<String>>,
}

pub(super) struct ControlValues<'a> {
    pub raw_state: &'a RawDeviceState,
    pub devices: Option<&'a [DeviceView<'a>]>,
    pub interner: &'a ControlPathInterner,
    pub blocked: &'a HashSet<String>,
    pub blocks_keyboard: bool,
    pub block_text_edit_keys: bool,
    pub allow_arrow_keys: bool,
}

#[derive(Clone)]
pub(super) struct BindingInput {
    pub devices: Vec<SourceAssignment>,
    pub values: HashMap<String, ActionValue>,
    /// The control a usage binding reads on this input's device.
    pub path: Option<String>,
    available: HashSet<String>,
    blocked: HashSet<String>,
}

impl BindingInput {
    pub fn source_device(&self, controls: &ControlValues<'_>, prefer_actuated: bool) -> Option<crate::DeviceId> {
        let has_actuated = prefer_actuated
            && self
                .values
                .keys()
                .any(|path| !self.path_unavailable(path) && self.control(path).as_bool());
        self.devices
            .iter()
            .filter_map(|assignment| {
                let device = controls
                    .devices
                    .and_then(|devices| devices.iter().find(|device| device.key == assignment.device));
                let sequence = self
                    .values
                    .keys()
                    .filter(|path| {
                        !self.path_unavailable(path)
                            && (!has_actuated || self.control(path).as_bool())
                            && path
                                .split_once('/')
                                .is_some_and(|(layout, _)| layout == assignment.layout)
                    })
                    .map(|path| device.map_or(0, |device| device.state.control_sequence(path, controls.interner)))
                    .max()?;
                Some((assignment.device.id, sequence))
            })
            .max_by_key(|(device, sequence)| (*sequence, std::cmp::Reverse(device.0)))
            .map(|(device, _)| device)
    }

    pub fn captured_values(&self) -> HashMap<String, ActionValue> {
        self.values
            .iter()
            .map(|(path, value)| {
                (
                    path.clone(),
                    if self.blocked.contains(path) {
                        ActionValue::None
                    } else {
                        value.clone()
                    },
                )
            })
            .collect()
    }

    pub fn changed_from_capture(&self) -> bool {
        self.values.keys().any(|path| self.path_unavailable(path))
    }

    fn path_unavailable(&self, path: &str) -> bool {
        !self.available.contains(path)
            || self.blocked.contains(path)
            || stick_axes(path).is_some_and(|axes| axes.iter().all(|axis| self.blocked.contains(*axis)))
    }

    pub fn unavailable(&self, source: &BindingSource) -> bool {
        match source {
            BindingSource::Simple { path } => self.path_unavailable(path),
            BindingSource::Usage { .. } => self.path.as_deref().is_none_or(|path| self.path_unavailable(path)),
            BindingSource::Composite(CompositeBinding::OneModifier { modifier, binding }) => {
                self.path_unavailable(modifier) || self.path_unavailable(binding)
            }
            BindingSource::Composite(CompositeBinding::TwoModifier {
                modifier1,
                modifier2,
                binding,
            }) => {
                self.path_unavailable(modifier1) || self.path_unavailable(modifier2) || self.path_unavailable(binding)
            }
            _ => control_paths(source).iter().all(|path| self.path_unavailable(path)),
        }
    }

    pub fn source(&self, source: &BindingSource) -> ActionValue {
        match source {
            BindingSource::Simple { path } => self.control(path),
            BindingSource::Usage { .. } => self
                .path
                .as_deref()
                .map_or(ActionValue::None, |path| self.control(path)),
            BindingSource::Composite(composite) => resolve_composite_with(composite, |path| self.control(path)),
        }
    }

    fn control(&self, path: &str) -> ActionValue {
        masked_control_value(path, &self.blocked, |name| {
            if self.available.contains(name) {
                self.values.get(name).cloned().unwrap_or_default()
            } else {
                ActionValue::None
            }
        })
    }
}

#[derive(Clone, Copy)]
enum DeviceRead<'a> {
    State(&'a RawDeviceState),
    Gamepad(&'a GamepadState),
}

#[derive(Clone, Copy)]
struct DeviceChoice<'a> {
    key: Option<SourceDevice>,
    read: DeviceRead<'a>,
}

impl ControlValues<'_> {
    fn path_blocked_by_policy(&self, path: &str) -> bool {
        if self.blocks_keyboard && crate::text_edit_keys::is_keyboard_control_path(path) {
            return true;
        }
        if self.block_text_edit_keys
            && !(self.allow_arrow_keys && crate::text_edit_keys::is_arrow_key_path(path))
            && crate::text_edit_keys::is_non_rebindable_text_edit_key(path, false)
        {
            return true;
        }
        false
    }

    fn source_blocked_by_policy(&self, source: &BindingSource) -> bool {
        if !self.block_text_edit_keys {
            return false;
        }
        match source {
            BindingSource::Composite(CompositeBinding::OneModifier { modifier, binding }) => {
                crate::text_edit_keys::is_primary_modifier_path(modifier)
                    && crate::text_edit_keys::is_non_rebindable_text_edit_key(binding, true)
            }
            BindingSource::Composite(CompositeBinding::TwoModifier {
                modifier1,
                modifier2,
                binding,
            }) => {
                (crate::text_edit_keys::is_primary_modifier_path(modifier1)
                    || crate::text_edit_keys::is_primary_modifier_path(modifier2))
                    && crate::text_edit_keys::is_non_rebindable_text_edit_key(binding, true)
            }
            _ => false,
        }
    }

    pub fn unavailable(&self, source: &BindingSource) -> bool {
        self.inputs(source).is_empty()
    }

    pub fn retained_input(
        &self,
        values: &HashMap<String, ActionValue>,
        devices: &[SourceAssignment],
        path: Option<&str>,
    ) -> BindingInput {
        let available = values
            .keys()
            .filter(|path| {
                let assignment = path
                    .split_once('/')
                    .and_then(|(layout, _)| devices.iter().find(|assignment| assignment.layout == layout));
                match assignment {
                    Some(assignment) => self.contains_device(assignment.device),
                    None => self.devices.is_none(),
                }
            })
            .cloned()
            .collect();
        let mut blocked = self.blocked.clone();
        for path in values.keys() {
            if self.path_blocked_by_policy(path) {
                blocked.insert(path.clone());
            }
        }
        for assignment in devices {
            if let Some(paths) = self
                .devices
                .and_then(|views| views.iter().find(|view| view.key == assignment.device))
                .and_then(|view| view.suppressed)
            {
                blocked.extend(paths.iter().cloned());
            }
        }
        BindingInput {
            devices: devices.to_vec(),
            values: values.clone(),
            path: path.map(str::to_owned),
            available,
            blocked,
        }
    }

    pub fn contains_device(&self, key: SourceDevice) -> bool {
        match self.devices {
            Some(devices) => devices.iter().any(|device| device.key == key),
            None => self
                .raw_state
                .gamepads
                .iter()
                .any(|pad| pad.device_id == key.id && pad.connected),
        }
    }

    pub fn inputs(&self, source: &BindingSource) -> Vec<BindingInput> {
        if let BindingSource::Usage { usage } = source {
            return self.usage_inputs(source, usage);
        }
        let paths = control_paths(source);
        let mut layouts = paths
            .iter()
            .filter_map(|path| path.split_once('/').map(|(layout, _)| layout))
            .collect::<Vec<_>>();
        layouts.sort_unstable();
        layouts.dedup();
        let mut assignments: Vec<Vec<(&str, Option<DeviceChoice<'_>>)>> = vec![Vec::new()];
        for layout in layouts {
            let mut choices = self.choices(layout).into_iter().map(Some).collect::<Vec<_>>();
            if choices.is_empty() {
                choices.push(None);
            }
            assignments = assignments
                .into_iter()
                .flat_map(|assignment| {
                    choices.iter().map(move |choice| {
                        let mut next = assignment.clone();
                        next.push((layout, *choice));
                        next
                    })
                })
                .collect();
        }
        assignments
            .into_iter()
            .filter_map(|assignment| {
                let mut input = BindingInput {
                    devices: Vec::new(),
                    values: HashMap::default(),
                    path: None,
                    available: HashSet::default(),
                    blocked: self.blocked.clone(),
                };
                for (layout, choice) in &assignment {
                    if let Some(key) = choice.and_then(|choice| choice.key) {
                        input.devices.push(SourceAssignment {
                            layout: (*layout).to_owned(),
                            device: key,
                        });
                        if let Some(paths) = self
                            .devices
                            .and_then(|views| views.iter().find(|view| view.key == key))
                            .and_then(|view| view.suppressed)
                        {
                            input.blocked.extend(paths.iter().cloned());
                        }
                    }
                }
                if self.source_blocked_by_policy(source) {
                    return None;
                }
                for path in &paths {
                    if self.path_blocked_by_policy(path) {
                        input.blocked.insert((*path).to_owned());
                    }
                    let choice = path.split_once('/').and_then(|(layout, _)| {
                        assignment
                            .iter()
                            .find(|(name, _)| *name == layout)
                            .and_then(|(_, choice)| *choice)
                    });
                    if let Some(choice) = choice {
                        input.available.insert((*path).to_owned());
                        input.values.insert((*path).to_owned(), self.read(choice.read, path));
                    }
                }
                (!input.unavailable(source)).then_some(input)
            })
            .collect()
    }

    /// One input per device that fills `usage`, reading the control the
    /// device gives it. Without device views no device fills a usage.
    fn usage_inputs(&self, source: &BindingSource, usage: &str) -> Vec<BindingInput> {
        let Some(devices) = self.devices else {
            return Vec::new();
        };
        devices
            .iter()
            .filter_map(|device| {
                let path = device.state.usages.get(usage)?;
                let (layout, _) = path.split_once('/')?;
                if self.path_blocked_by_policy(path) {
                    return None;
                }
                let mut blocked = self.blocked.clone();
                if let Some(paths) = device.suppressed {
                    blocked.extend(paths.iter().cloned());
                }
                let reads = std::iter::once(path.as_str())
                    .chain(stick_axes(path).into_iter().flatten())
                    .map(|control| {
                        let value = resolve_control_value(control, &device.state.raw, self.interner);
                        (control.to_owned(), value)
                    });
                let values: HashMap<String, ActionValue> = reads.collect();
                let input = BindingInput {
                    devices: vec![SourceAssignment {
                        layout: layout.to_owned(),
                        device: device.key,
                    }],
                    available: values.keys().cloned().collect(),
                    values,
                    path: Some(path.clone()),
                    blocked,
                };
                (!input.unavailable(source)).then_some(input)
            })
            .collect()
    }

    fn choices(&self, layout: &str) -> Vec<DeviceChoice<'_>> {
        match self.devices {
            Some(devices) => devices
                .iter()
                .filter(|device| device.state.layouts.contains(layout))
                .map(|device| DeviceChoice {
                    key: Some(device.key),
                    read: DeviceRead::State(&device.state.raw),
                })
                .collect(),
            None if layout == "Gamepad" => self
                .raw_state
                .gamepads
                .iter()
                .filter(|pad| pad.connected)
                .map(|pad| DeviceChoice {
                    key: Some(SourceDevice {
                        id: pad.device_id,
                        connection: 0,
                        ownership: 0,
                    }),
                    read: DeviceRead::Gamepad(pad),
                })
                .collect(),
            None => vec![DeviceChoice {
                key: None,
                read: DeviceRead::State(self.raw_state),
            }],
        }
    }

    fn read(&self, reader: DeviceRead<'_>, path: &str) -> ActionValue {
        match reader {
            DeviceRead::State(state) => resolve_control_value(path, state, self.interner),
            DeviceRead::Gamepad(pad) => resolve_gamepad_control_value(path, pad, self.interner),
        }
    }
}
