use super::{AudioOutputStream, AUDIO_ERROR_FLAG};
use cpal::traits::StreamTrait;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use wasm_bindgen::{closure::Closure, JsCast};

struct WebAudioOutputLifetime {
    _output: Rc<AudioOutputStream>,
    _activation_listeners: Vec<Closure<dyn FnMut(web_sys::Event)>>,
    _clock_observer: Closure<dyn FnMut()>,
}

pub(super) fn install_process_lifetime(output: AudioOutputStream) {
    let output = Rc::new(output);
    let mut activation_listeners = Vec::new();
    let observed_output = Rc::clone(&output);
    let mut previous = output._stream.now();
    let clock_observer = Closure::<dyn FnMut()>::new(move || {
        if super::observe_web_output_clock(
            &mut previous,
            observed_output._stream.now(),
            &observed_output.web_autoplay_resumed,
        ) {
            web_sys::console::info_1(
                &"web audio output active: AudioContext clock advancing".into(),
            );
        }
    });

    if let Some(window) = web_sys::window() {
        for event_name in ["pointerdown", "keydown"] {
            let output_for_event = Rc::clone(&output);
            let listener = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
                // CPAL returns after requesting resume, before the browser resolves it.
                // Only the AudioContext clock observer publishes activation.
                if let Err(err) = output_for_event._stream.play() {
                    web_sys::console::error_1(
                        &format!("failed to activate web audio output: {err}").into(),
                    );
                    AUDIO_ERROR_FLAG.store(true, Ordering::Release);
                }
            });
            if window
                .add_event_listener_with_callback(event_name, listener.as_ref().unchecked_ref())
                .is_ok()
            {
                activation_listeners.push(listener);
            }
        }
        if let Err(err) = window.set_interval_with_callback_and_timeout_and_arguments_0(
            clock_observer.as_ref().unchecked_ref(),
            100,
        ) {
            web_sys::console::error_2(&"failed to observe web audio activation".into(), &err);
            AUDIO_ERROR_FLAG.store(true, Ordering::Release);
        }
    }

    let _ = Box::leak(Box::new(WebAudioOutputLifetime {
        _output: output,
        _activation_listeners: activation_listeners,
        _clock_observer: clock_observer,
    }));
}
