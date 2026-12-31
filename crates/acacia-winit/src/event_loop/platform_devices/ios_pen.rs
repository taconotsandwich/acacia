//! iOS Apple Pencil bridge via a passive `UIGestureRecognizer` attached to
//! winit's `UIView`.

use std::cell::RefCell;
use std::collections::HashMap;

use acacia_input_core::provider::PEN_DEVICE_ID;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, Message, define_class, msg_send};
use objc2_foundation::{NSObjectProtocol, NSSet};
use objc2_ui_kit::{UIEvent, UIGestureRecognizer, UITouch, UITouchType, UIView};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

use super::super::input::SharedInputQueue;
use super::super::pen_and_sensors::pen::{pen_device_description, pen_sample_from_ios_pencil};

thread_local! {
    static PEN_QUEUES: RefCell<HashMap<usize, SharedInputQueue>> = RefCell::new(HashMap::new());
}

fn view_key(view: &UIView) -> usize {
    (view as *const UIView) as usize
}

define_class!(
    // SAFETY: `UIGestureRecognizer` supports subclassing on the main thread
    // and this class does not implement `Drop`.
    #[unsafe(super(UIGestureRecognizer))]
    #[thread_kind = MainThreadOnly]
    #[name = "AcaciaPencilRecognizer"]
    struct AcaciaPencilRecognizer;

    // SAFETY: inherits `NSObjectProtocol` from `UIGestureRecognizer`.
    unsafe impl NSObjectProtocol for AcaciaPencilRecognizer {}

    impl AcaciaPencilRecognizer {
        #[unsafe(method(touchesBegan:withEvent:))]
        fn touches_began(&self, touches: &NSSet<UITouch>, _event: Option<&UIEvent>) {
            self.handle_touches(touches, true);
        }

        #[unsafe(method(touchesMoved:withEvent:))]
        fn touches_moved(&self, touches: &NSSet<UITouch>, _event: Option<&UIEvent>) {
            self.handle_touches(touches, true);
        }

        #[unsafe(method(touchesEnded:withEvent:))]
        fn touches_ended(&self, touches: &NSSet<UITouch>, _event: Option<&UIEvent>) {
            self.handle_touches(touches, false);
        }

        #[unsafe(method(touchesCancelled:withEvent:))]
        fn touches_cancelled(&self, touches: &NSSet<UITouch>, _event: Option<&UIEvent>) {
            self.handle_touches(touches, false);
        }
    }
);

impl AcaciaPencilRecognizer {
    fn handle_touches(&self, touches: &NSSet<UITouch>, in_contact: bool) {
        let Some(view) = self.view() else {
            return;
        };
        let scale = view.contentScaleFactor() as f32;
        for touch in touches {
            if touch.r#type() != UITouchType::Pencil {
                continue;
            }
            let location = touch.locationInView(Some(&view));
            let position = [location.x as f32 * scale, location.y as f32 * scale];
            let force = touch.force() as f32;
            let max_force = touch.maximumPossibleForce() as f32;
            let altitude = touch.altitudeAngle() as f32;
            let azimuth = touch.azimuthAngleInView(Some(&view)) as f32;
            let sample = pen_sample_from_ios_pencil(position, force, max_force, altitude, azimuth, in_contact, false);
            let key = view_key(&view);
            PEN_QUEUES.with_borrow(|queues| {
                if let Some(input_queue) = queues.get(&key)
                    && let Ok(mut queue) = input_queue.lock()
                {
                    queue.ensure_device(PEN_DEVICE_ID, pen_device_description);
                    queue.push_pen_sample(sample);
                }
            });
        }
    }
}

/// Passive Apple Pencil recognizer attached to the primary `UIView`. Detaches
/// itself when dropped.
pub(in super::super) struct IosPenHook {
    view: Retained<UIView>,
    recognizer: Retained<AcaciaPencilRecognizer>,
}

impl IosPenHook {
    pub(in super::super) fn install(window: &Window, input_queue: SharedInputQueue) -> Option<Self> {
        let _mtm = MainThreadMarker::new()?;
        let handle = window.window_handle().ok()?;
        let RawWindowHandle::UiKit(uikit) = handle.as_raw() else {
            return None;
        };
        // SAFETY: winit's `RawWindowHandle::UiKit` points to a live `UIView`
        // on the main thread for the lifetime of `window`.
        let view = unsafe { uikit.ui_view.cast::<UIView>().as_ref() }.retain();
        let key = view_key(&view);
        PEN_QUEUES.with_borrow_mut(|queues| {
            queues.insert(key, input_queue);
        });
        // SAFETY: `[[AcaciaPencilRecognizer alloc] init]` creates a retained
        // gesture recognizer on the main thread.
        let recognizer: Retained<AcaciaPencilRecognizer> = unsafe {
            let alloc = AcaciaPencilRecognizer::alloc(_mtm);
            msg_send![alloc, init]
        };
        recognizer.setCancelsTouchesInView(false);
        recognizer.setDelaysTouchesBegan(false);
        recognizer.setDelaysTouchesEnded(false);
        view.addGestureRecognizer(&recognizer);
        Some(Self { view, recognizer })
    }
}

impl Drop for IosPenHook {
    fn drop(&mut self) {
        self.view.removeGestureRecognizer(&self.recognizer);
        let key = view_key(&self.view);
        PEN_QUEUES.with_borrow_mut(|queues| {
            queues.remove(&key);
        });
    }
}
