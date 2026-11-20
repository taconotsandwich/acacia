use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use wasm_bindgen::{JsCast, JsValue, closure::Closure};

struct Playback {
    context: web_sys::AudioContext,
    render: super::Render,
    samples: Vec<f32>,
    channel: Vec<f32>,
    channel_js: js_sys::Float32Array,
    channels: usize,
    nodes: VecDeque<(web_sys::AudioBufferSourceNode, f64)>,
    end: f64,
    failed: bool,
}

pub(super) struct Main {
    window: web_sys::Window,
    interval: i32,
    _callback: Closure<dyn FnMut()>,
    playback: Rc<RefCell<Playback>>,
}

impl Main {
    pub(super) fn open(
        context: &web_sys::AudioContext,
        config: cpal::StreamConfig,
        render: impl FnMut(&mut [f32]) + Send + 'static,
        failure: super::Failure,
    ) -> Result<Self, cpal::Error> {
        let window = web_sys::window().ok_or_else(|| super::error("no browser window".into()))?;
        let frames = match config.buffer_size {
            cpal::BufferSize::Fixed(frames) => frames as usize,
            cpal::BufferSize::Default => 2048,
        }
        .max(128);
        let channels = usize::from(config.channels);
        let playback = Rc::new(RefCell::new(Playback {
            context: context.clone(),
            render: Box::new(render),
            samples: vec![0.0; frames * channels],
            channel: vec![0.0; frames],
            channel_js: js_sys::Float32Array::new_with_length(frames as u32),
            channels,
            nodes: VecDeque::with_capacity(3),
            end: 0.0,
            failed: false,
        }));
        let state = playback.clone();
        let callback = Closure::<dyn FnMut()>::new(move || {
            let mut state = state.borrow_mut();
            if state.failed || state.context.state() != web_sys::AudioContextState::Running {
                return;
            }
            if let Err(error) = state.pump() {
                state.failed = true;
                (failure.borrow_mut())(super::error(error));
            }
        });
        let interval = window
            .set_interval_with_callback_and_timeout_and_arguments_0(
                callback.as_ref().unchecked_ref(),
                ((frames as f64 / f64::from(config.sample_rate) * 500.0) as i32).max(1),
            )
            .map_err(super::error)?;
        Ok(Self {
            window,
            interval,
            _callback: callback,
            playback,
        })
    }
}

impl Playback {
    fn pump(&mut self) -> Result<(), JsValue> {
        let now = self.context.current_time();
        while self.nodes.front().is_some_and(|(_, end)| *end <= now) {
            if let Some((node, _)) = self.nodes.pop_front() {
                node.disconnect()?;
            }
        }
        self.end = self.end.max(now);
        // Bound both scheduling latency and retained browser buffers, including
        // after background-tab throttling. No catch-up loop over elapsed time.
        while self.nodes.len() < 3 {
            (self.render)(&mut self.samples);
            let frames = self.channel.len();
            let buffer = self.context.create_buffer(
                self.channels as u32,
                frames as u32,
                self.context.sample_rate(),
            )?;
            for channel in 0..self.channels {
                for (frame, value) in self.channel.iter_mut().enumerate() {
                    *value = self.samples[frame * self.channels + channel];
                }
                // Web Audio rejects typed arrays backed by shared WASM memory.
                // Reuse an ordinary JS buffer for both kinds of WASM build.
                self.channel_js.copy_from(&self.channel);
                buffer.copy_to_channel_with_f32_array(&self.channel_js, channel as i32)?;
            }
            let node = self.context.create_buffer_source()?;
            node.set_buffer(Some(&buffer));
            node.connect_with_audio_node(&self.context.destination())?;
            node.start_with_when(self.end)?;
            self.end += frames as f64 / f64::from(self.context.sample_rate());
            self.nodes.push_back((node, self.end));
        }
        Ok(())
    }
}

impl Drop for Main {
    fn drop(&mut self) {
        self.window.clear_interval_with_handle(self.interval);
        let mut playback = self.playback.borrow_mut();
        for (node, _) in playback.nodes.drain(..) {
            let _ = node
                .unchecked_ref::<web_sys::AudioScheduledSourceNode>()
                .stop();
            let _ = node.disconnect();
        }
        super::close_context(&playback.context);
    }
}
