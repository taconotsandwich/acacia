use crate::control_path::{ControlId, ControlPathInterner, DeviceId};
use crate::hash::{HashMap, HashSet};
use crate::layout::LayoutTable;
use crate::plugin::process_raw_event;
use crate::provider::{DeviceInfo, RawInputEvent};
use crate::raw::{GamepadState, RawDeviceState};
use crate::types::GamepadModel;

#[cfg(feature = "action-maps")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct SourceDevice {
    pub id: DeviceId,
    pub connection: u64,
    pub ownership: u64,
}

#[cfg(feature = "action-maps")]
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct SourceAssignment {
    pub layout: String,
    pub device: SourceDevice,
}

pub(crate) struct PhysicalDevice {
    pub raw: RawDeviceState,
    pub layouts: HashSet<String>,
    #[cfg(feature = "action-maps")]
    pub connection: u64,
    /// Each usage the device fills, with the control that fills it.
    #[cfg(feature = "action-maps")]
    pub usages: HashMap<String, String>,
    sequence: HashMap<ControlId, u64>,
    last_event: u64,
}

impl PhysicalDevice {
    fn add_layout(&mut self, layout: &str) {
        if !self.layouts.contains(layout) {
            self.layouts.insert(layout.to_owned());
        }
    }

    #[cfg(feature = "action-maps")]
    pub fn control_sequence(&self, path: &str, interner: &ControlPathInterner) -> u64 {
        let direct = interner
            .lookup(path)
            .and_then(|id| self.sequence.get(&ControlId(id)))
            .copied()
            .unwrap_or(0);
        let Some((layout, control)) = path.split_once('/') else {
            return direct;
        };
        let control = match layout {
            "Mouse" => match control.rsplit('/').next().unwrap_or(control) {
                name @ ("Position" | "Delta" | "ScrollDelta") => name,
                _ => return direct,
            },
            "Gamepad" => control.strip_prefix("axis/").unwrap_or(control),
            _ => return direct,
        };
        [
            format!("{layout}/{control}"),
            format!("{layout}/axis/{control}"),
        ]
        .iter()
        .filter_map(|path| interner.lookup(path))
        .filter_map(|id| self.sequence.get(&ControlId(id)))
        .copied()
        .fold(direct, u64::max)
    }

    pub fn raw_buttons(&self, layout: &str) -> &HashSet<ControlId> {
        match layout {
            "Keyboard" => &self.raw.keyboard.held,
            "Mouse" => &self.raw.mouse.held,
            _ => unreachable!("virtual buttons require a keyboard or mouse layout"),
        }
    }
}

/// The control that fills each usage of `layout`: the one the provider
/// moves it to, else the one the layout gives it.
#[cfg(feature = "action-maps")]
pub(crate) fn usage_controls<'a>(
    layouts: &LayoutTable,
    layout: &str,
    moved: impl Fn(&str) -> Option<&'a str>,
) -> HashMap<String, String> {
    let Some(layout) = layouts.get(layout) else {
        return HashMap::default();
    };
    layout
        .usages()
        .into_iter()
        .map(|(usage, control)| {
            let path = moved(usage).map_or_else(|| control.path(), str::to_owned);
            (usage.to_owned(), path)
        })
        .collect()
}

#[derive(Default)]
pub(crate) struct PhysicalDevices {
    devices: HashMap<DeviceId, PhysicalDevice>,
    virtual_devices: HashSet<DeviceId>,
    /// Pads whose device went away. Each stays in the aggregate, disconnected
    /// and with its held buttons released, until the device returns.
    unplugged_gamepads: Vec<GamepadState>,
    #[cfg(feature = "action-maps")]
    next_connection: u64,
    sequence: u64,
}

impl PhysicalDevices {
    #[cfg(feature = "action-maps")]
    pub fn event_sequence(&self) -> u64 {
        self.sequence
    }

    fn ensure(&mut self, id: DeviceId) -> &mut PhysicalDevice {
        self.devices.entry(id).or_insert_with(|| {
            #[cfg(feature = "action-maps")]
            {
                self.next_connection = self
                    .next_connection
                    .checked_add(1)
                    .expect("input connection sequence exhausted");
            }
            PhysicalDevice {
                raw: RawDeviceState::new(),
                layouts: HashSet::default(),
                #[cfg(feature = "action-maps")]
                connection: self.next_connection,
                #[cfg(feature = "action-maps")]
                usages: HashMap::default(),
                sequence: HashMap::default(),
                last_event: 0,
            }
        })
    }

    pub fn begin_frame(&mut self) {
        for device in self.devices.values_mut() {
            device.raw.begin_frame();
        }
        for gamepad in &mut self.unplugged_gamepads {
            gamepad.begin_frame();
        }
    }

    /// Registers a virtual device; true the first time.
    pub fn register_virtual(&mut self, id: DeviceId, layout: &str) -> bool {
        self.ensure(id).layouts.insert(layout.to_owned());
        self.virtual_devices.insert(id)
    }

    #[cfg(feature = "action-maps")]
    pub fn set_usages(&mut self, id: DeviceId, usages: HashMap<String, String>) {
        if let Some(device) = self.devices.get_mut(&id) {
            device.usages = usages;
        }
    }

    #[cfg(feature = "action-maps")]
    pub fn refresh_usages<'a>(
        &mut self,
        id: DeviceId,
        layouts: &LayoutTable,
        layout: &str,
        moved: impl Fn(&str) -> Option<&'a str>,
    ) {
        let (Some(device), Some(layout)) = (self.devices.get_mut(&id), layouts.get(layout)) else {
            return;
        };
        for (usage, path) in &mut device.usages {
            if let Some(next) = moved(usage) {
                if path != next {
                    next.clone_into(path);
                }
            } else if let Some(control) = layout.usage(usage) {
                if path.split_once('/') != Some((control.layout, control.control.name.as_str())) {
                    *path = control.path();
                }
            }
        }
    }

    pub fn sync(&mut self, current: &[DeviceInfo], layouts: &LayoutTable) {
        let unplugged = &mut self.unplugged_gamepads;
        self.devices.retain(|id, device| {
            if self.virtual_devices.contains(id) || current.iter().any(|info| info.id == *id) {
                return true;
            }
            for mut gamepad in device.raw.gamepads.drain(..) {
                gamepad.disconnect();
                unplugged.push(gamepad);
            }
            false
        });
        self.unplugged_gamepads
            .retain(|gamepad| !current.iter().any(|info| info.id == gamepad.device_id));
        for info in current {
            let device = self.ensure(info.id);
            match layouts.get(&info.layout) {
                Some(layout) => {
                    for layout in layout.chain() {
                        device.add_layout(layout.name());
                    }
                }
                None => device.add_layout(&info.layout),
            }
        }
    }

    /// Gives a newly connected pad its name and model before its first input.
    pub fn connect_gamepad(&mut self, id: DeviceId, name: String, model: GamepadModel) {
        if let Some(device) = self.devices.get_mut(&id) {
            device.raw.connect_gamepad(id, name, model);
        }
    }

    pub fn process(&mut self, event: &RawInputEvent, interner: &ControlPathInterner) -> bool {
        let Some(device) = self.devices.get_mut(&event.device_id) else {
            return false;
        };
        self.sequence = self
            .sequence
            .checked_add(1)
            .expect("input event sequence exhausted");
        let sequence = self.sequence;
        let control = event.control;
        if let Some((layout, _)) = interner
            .resolve(control.0)
            .and_then(|path| path.split_once('/'))
        {
            device.add_layout(layout);
        }
        device.sequence.insert(control, sequence);
        device.last_event = sequence;
        process_raw_event(event, &mut device.raw, interner);
        true
    }

    pub fn iter(&self) -> impl Iterator<Item = (DeviceId, &PhysicalDevice)> {
        let mut devices = self
            .devices
            .iter()
            .map(|(id, state)| (*id, state))
            .collect::<Vec<_>>();
        devices.sort_by_key(|(id, _)| id.0);
        devices.into_iter()
    }

    pub fn get(&self, id: DeviceId) -> Option<&PhysicalDevice> {
        self.devices.get(&id)
    }

    pub fn get_mut(&mut self, id: DeviceId) -> Option<&mut PhysicalDevice> {
        self.devices.get_mut(&id)
    }

    /// Each virtual device with each of its layouts.
    #[cfg(feature = "action-maps")]
    pub fn virtual_devices(&self) -> impl Iterator<Item = (DeviceId, &'static str)> + '_ {
        self.iter()
            .filter(|(id, _)| self.virtual_devices.contains(id))
            .flat_map(|(id, device)| {
                ["Keyboard", "Mouse"]
                    .into_iter()
                    .filter(move |layout| device.layouts.contains(*layout))
                    .map(move |layout| (id, layout))
            })
    }

    pub fn aggregate(&self, output: &mut RawDeviceState, interner: &ControlPathInterner) {
        let old_keyboard = std::mem::take(&mut output.keyboard);
        let previous_keys = old_keyboard.held.clone();
        let previous_buttons = output.mouse.held.clone();
        let mouse_down = std::mem::take(&mut output.mouse.down_this_frame);
        let mouse_up = std::mem::take(&mut output.mouse.up_this_frame);
        let locked = output.mouse.locked;
        let visible = output.mouse.visible;
        let mut old_gamepads = std::mem::take(&mut output.gamepads).into_iter();
        *output = RawDeviceState::new();
        output.keyboard = old_keyboard;
        output.keyboard.held.clear();
        output.mouse.down_this_frame = mouse_down;
        output.mouse.up_this_frame = mouse_up;
        output.mouse.locked = locked;
        output.mouse.visible = visible;
        let mut generic_sequence = HashMap::<ControlId, u64>::default();
        let mut position_sequence = 0;
        let mut touch_sequence = 0;
        let position_id = interner.lookup("Mouse/Position").map(ControlId);
        for (_, device) in self.iter() {
            let raw = &device.raw;
            output.keyboard.held.extend(&raw.keyboard.held);
            output.mouse.held.extend(&raw.mouse.held);
            for axis in 0..2 {
                output.mouse.delta[axis] += raw.mouse.delta[axis];
                output.mouse.scroll_delta[axis] += raw.mouse.scroll_delta[axis];
            }
            if let Some(sequence) = position_id.and_then(|id| device.sequence.get(&id)) {
                if *sequence > position_sequence {
                    position_sequence = *sequence;
                    output.mouse.position = raw.mouse.position;
                }
            }
            if device.layouts.contains("TouchScreen") && device.last_event >= touch_sequence {
                touch_sequence = device.last_event;
                output.touch = raw.touch.clone();
            }
            for (control, value) in &raw.generic_controls {
                let sequence = device.sequence.get(control).copied().unwrap_or_default();
                if sequence >= generic_sequence.get(control).copied().unwrap_or_default() {
                    generic_sequence.insert(*control, sequence);
                    output.generic_controls.insert(*control, value.clone());
                }
            }
        }
        // Last poll's pads are refreshed in place, so a steady poll copies
        // each pad into buffers it already owns instead of allocating.
        output.gamepads = self
            .iter()
            .flat_map(|(_, device)| &device.raw.gamepads)
            .chain(&self.unplugged_gamepads)
            .map(|pad| match old_gamepads.next() {
                Some(mut slot) => {
                    slot.clone_from(pad);
                    slot
                }
                None => pad.clone(),
            })
            .collect();
        output.gamepads.sort_by_key(|gamepad| gamepad.device_id.0);
        output
            .keyboard
            .down_this_frame
            .extend(output.keyboard.held.difference(&previous_keys));
        output
            .keyboard
            .up_this_frame
            .extend(previous_keys.difference(&output.keyboard.held));
        output
            .mouse
            .down_this_frame
            .extend(output.mouse.held.difference(&previous_buttons));
        output
            .mouse
            .up_this_frame
            .extend(previous_buttons.difference(&output.mouse.held));
    }
}
