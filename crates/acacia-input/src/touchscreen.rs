//! The touchscreen read finger by finger, without an action map.

use acacia_core::Vector2;

use crate::Input;
use crate::PointerId;
use crate::device::{InputDevice, InputLayouts};
use crate::raw::touch::{TouchPhase, TouchState};

/// One finger on the touchscreen.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct Touch {
    /// The finger's pointer, the one a gesture of the same finger names.
    pub finger_id: PointerId,
    pub phase: TouchPhase,
    pub position: Vector2,
    pub delta: Vector2,
    pub pressure: f32,
    pub radius: f32,
}

/// The touchscreen, read finger by finger without an action map.
pub struct Touchscreen;

impl Touchscreen {
    /// The first touchscreen a provider lists, as of the latest frame.
    pub fn current(input: &Input) -> TouchscreenDevice<'_> {
        TouchscreenDevice { input }
    }
}

/// The fingers on the touchscreen in the latest frame.
#[derive(Clone, Copy)]
pub struct TouchscreenDevice<'a> {
    input: &'a Input,
}

impl TouchscreenDevice<'_> {
    /// Whether a touchscreen is connected.
    pub fn is_available(&self) -> bool {
        self.input.state.touchscreen().is_some()
    }

    /// The first touchscreen a provider lists.
    pub fn device(&self) -> Option<InputDevice> {
        self.input.first_device(&InputLayouts::TOUCHSCREEN)
    }

    /// How many fingers are on the screen.
    pub fn touch_count(&self) -> usize {
        self.state().map_or(0, |touch| touch.active_touches().count())
    }

    /// The finger at `index`, in the order the fingers touched down.
    pub fn get_touch(&self, index: usize) -> Option<Touch> {
        let finger = self.state()?.active_touches().nth(index)?;
        finger.phase.map(|phase| Touch {
            finger_id: finger.pointer(),
            phase,
            position: Vector2::from(finger.position),
            delta: Vector2::from(finger.delta),
            pressure: finger.pressure,
            radius: finger.radius,
        })
    }

    /// The first finger on the screen.
    pub fn get_primary(&self) -> Option<Touch> {
        self.get_touch(0)
    }

    fn state(&self) -> Option<&TouchState> {
        let state = &self.input.state;
        Some(&state.device_raw_state(state.touchscreen()?.id)?.touch)
    }
}
