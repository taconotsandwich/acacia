//! A raw poll in steady state builds no strings: a control reaches device
//! state as an interned id, not as its path. A string is counted as an
//! allocation of a byte-aligned buffer, which is what `String` and `Box<str>`
//! allocate; the pipeline's other buffers are word-aligned. The action-map
//! layer is not measured: its binding candidates are still keyed by path.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::thread::LocalKey;

use acacia_input::control_path::{ControlId, ControlPathInterner, InputDeviceId};
use acacia_input::plugin::InputResource;
use acacia_input::provider::{ControlInfo, InputDeviceDescription, InputProvider, RawInputEvent};
use acacia_input::raw::TextInputEvent;
use acacia_input::types::{InputControlBindingKind, InputValue};

struct StringCountingAllocator;

/// Whether this thread counts strings, and how many it has counted.
struct StringCount {
    counting: Cell<bool>,
    strings: Cell<usize>,
}

fn string_count() -> &'static LocalKey<StringCount> {
    // Declared in a function: the test inventory models no item macros
    // but its own.
    thread_local! {
        static COUNT: StringCount = const {
            StringCount {
                counting: Cell::new(false),
                strings: Cell::new(0),
            }
        };
    }
    &COUNT
}

fn record(layout: Layout) {
    if layout.align() == 1 {
        let _ = string_count().try_with(|count| {
            if count.counting.get() {
                count.strings.set(count.strings.get() + 1);
            }
        });
    }
}

// SAFETY: every call forwards the caller's arguments to `System` unchanged.
unsafe impl GlobalAlloc for StringCountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record(layout);
        // SAFETY: `layout` is passed to `System.alloc` unchanged, under the same non-zero-size
        // `GlobalAlloc::alloc` contract this method was called with; `record` above only bumps a
        // thread-local counter.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record(layout);
        // SAFETY: `System.alloc_zeroed` receives the caller's `layout` unchanged, so the
        // non-zero-size requirement this method was called under is exactly the one it needs.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: Every block this allocator returns comes from `System`, so the caller's `ptr` and
        // `layout` describe a live `System` allocation, which is what `System.dealloc` requires.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        record(layout);
        // SAFETY: `ptr` is a live `System` block allocated with `layout`, and the caller's
        // `GlobalAlloc::realloc` contract makes `new_size` non-zero and valid for `layout.align()`;
        // all three are forwarded as given.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: StringCountingAllocator = StringCountingAllocator;

/// How many strings `run` allocated on this thread.
fn strings_during(run: impl FnOnce()) -> usize {
    string_count().with(|count| {
        count.strings.set(0);
        count.counting.set(true);
    });
    run();
    string_count().with(|count| {
        count.counting.set(false);
        count.strings.get()
    })
}

/// A keyboard whose W key repeats while held and a pad whose left stick
/// moves every frame.
struct HeldKeyAndMovingStick {
    devices: Vec<InputDeviceDescription>,
    frame: u32,
}

impl HeldKeyAndMovingStick {
    fn new() -> Self {
        let device = |id, layout: &'static str, controls| InputDeviceDescription {
            id: InputDeviceId(id),
            layout: layout.into(),
            name: layout.to_owned(),
            platform_user: None,
            controls,
        };
        Self {
            devices: vec![
                device(
                    0,
                    "Keyboard",
                    vec![ControlInfo::new("KeyW", InputControlBindingKind::Button)],
                ),
                device(
                    1,
                    "Gamepad",
                    vec![
                        ControlInfo::new("LeftStickX", InputControlBindingKind::Axis),
                        ControlInfo::new("LeftStickY", InputControlBindingKind::Axis),
                    ],
                ),
            ],
            frame: 0,
        }
    }
}

impl InputProvider for HeldKeyAndMovingStick {
    fn poll(
        &mut self,
        events: &mut Vec<RawInputEvent>,
        _text: &mut Vec<TextInputEvent>,
        controls: &mut ControlPathInterner,
    ) {
        self.frame += 1;
        let angle = self.frame as f32 * 0.1;
        for (device, path, value) in [
            (0, "Keyboard/KeyW", InputValue::Bool(true)),
            (1, "Gamepad/LeftStickX", InputValue::Axis(angle.cos())),
            (1, "Gamepad/LeftStickY", InputValue::Axis(angle.sin())),
        ] {
            events.push(RawInputEvent {
                device_id: InputDeviceId(device),
                control: ControlId(controls.intern(path)),
                value,
            });
        }
    }

    fn devices(&self) -> &[InputDeviceDescription] {
        &self.devices
    }

    fn set_haptics(&mut self, _device: InputDeviceId, _low: f32, _high: f32, _duration: f32) {}

    fn stop_haptics(&mut self, _device: InputDeviceId) {}
}

#[test]
fn steady_state_raw_poll_allocates_no_strings() {
    let mut input = InputResource::new();
    input.set_provider(Box::new(HeldKeyAndMovingStick::new()));
    for _ in 0..10 {
        input.poll_tick(1.0 / 60.0).unwrap();
    }

    let strings = strings_during(|| {
        for _ in 0..100 {
            input.poll_tick(1.0 / 60.0).unwrap();
        }
    });

    let control = |path| ControlId(input.interner.lookup(path).unwrap());
    assert!(input.raw_state.keyboard.is_held(control("Keyboard/KeyW")));
    let pad = input
        .raw_state
        .gamepads
        .iter()
        .find(|pad| pad.device_id == InputDeviceId(1))
        .expect("the pad is connected");
    assert_eq!(pad.axis(control("Gamepad/LeftStickY")), (110.0f32 * 0.1).sin());
    assert_eq!(strings, 0, "100 steady-state polls allocated {strings} strings");
}
