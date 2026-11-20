use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use wasm_bindgen::{JsCast, closure::Closure};
use web_sys::{AudioContextState, MediaStreamTrackState};

use acacia_audio_mixer::input::ring::CaptureShared;

/// Every interruption changes the processor generation. Queued messages and
/// partially collected chunks from the previous generation are discarded.
pub(super) struct Gate {
    context: web_sys::AudioContext,
    tracks: Vec<web_sys::MediaStreamTrack>,
    port: web_sys::MessagePort,
    shared: Arc<CaptureShared>,
    active: Cell<bool>,
    epoch: Cell<u32>,
    capture_epoch: Cell<u64>,
}

impl Gate {
    fn sync(&self, event: bool) {
        let ended = self
            .tracks
            .iter()
            .any(|track| track.ready_state() == MediaStreamTrackState::Ended);
        let closed = self.context.state() == AudioContextState::Closed;
        if ended || closed {
            self.shared.report_lost(if closed {
                "microphone AudioContext closed".into()
            } else {
                "microphone track ended".into()
            });
        }
        let active = !ended
            && !self.shared.suspended()
            && self.context.state() == AudioContextState::Running
            && self
                .tracks
                .iter()
                .all(|track| !track.muted() && track.enabled());
        let capture_epoch = self.shared.capture_epoch();
        let changed = self.capture_epoch.replace(capture_epoch) != capture_epoch;
        if active != self.active.replace(active) || event || changed {
            let epoch = self.epoch.get().wrapping_add(1);
            self.epoch.set(epoch);
            if self.port.post_message(&epoch.into()).is_err() {
                self.shared
                    .report_lost("capture processor reset failed".into());
            }
            self.shared.report_discontinuity(false);
        }
    }

    pub(super) fn accepts(&self, epoch: Option<f64>) -> bool {
        // State may already have changed while its DOM event is still queued.
        self.sync(false);
        self.active.get() && epoch == Some(f64::from(self.epoch.get()))
    }
}

type Listener = (
    web_sys::EventTarget,
    &'static str,
    Closure<dyn FnMut(web_sys::Event)>,
);

pub(super) struct Lifecycle {
    pub(super) gate: Rc<Gate>,
    listeners: Vec<Listener>,
}

impl Lifecycle {
    test_access! {
        pub(super) fn new(
            context: &web_sys::AudioContext,
            stream: &web_sys::MediaStream,
            port: &web_sys::MessagePort,
            shared: Arc<CaptureShared>,
        ) -> Result<Self, String> {
            let tracks = super::tracks(stream);
            if tracks.is_empty() {
                return Err("microphone stream has no audio track".into());
            }
            let mut owned = Self {
                gate: Rc::new(Gate {
                    context: context.clone(),
                    tracks: tracks.clone(),
                    port: port.clone(),
                    shared,
                    active: Cell::new(false),
                    epoch: Cell::new(0),
                    capture_epoch: Cell::new(0),
                }),
                listeners: Vec::new(),
            };
            owned.listen(context.as_ref(), "statechange")?;
            for track in tracks {
                for event in ["mute", "unmute", "ended"] {
                    owned.listen(track.as_ref(), event)?;
                }
            }
            owned.gate.sync(false);
            Ok(owned)
        }
    }

    fn listen(&mut self, target: &web_sys::EventTarget, event: &'static str) -> Result<(), String> {
        let gate = Rc::downgrade(&self.gate);
        let listener = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
            if let Some(gate) = gate.upgrade() {
                // Both events of a short interruption can be queued before
                // either listener runs; the current state alone loses the gap.
                gate.sync(true);
            }
        });
        target
            .add_event_listener_with_callback(event, listener.as_ref().unchecked_ref())
            .map_err(|error| format!("capture {event} listener: {}", super::describe(&error)))?;
        self.listeners.push((target.clone(), event, listener));
        Ok(())
    }
}

impl Drop for Lifecycle {
    fn drop(&mut self) {
        for (target, event, listener) in &self.listeners {
            let _ = target
                .remove_event_listener_with_callback(event, listener.as_ref().unchecked_ref());
        }
    }
}
