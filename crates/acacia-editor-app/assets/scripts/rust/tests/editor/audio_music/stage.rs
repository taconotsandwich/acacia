//! What a music test reads from the engine of [`audio_event`]'s stage: which frame
//! of a clip plays at each sample, a block at a time as a device would ask for it,
//! and the markers that fired.
//!
//! [`audio_event`]: crate::audio_authoring::audio_event

use std::f32::consts::FRAC_1_SQRT_2;

use acacia_audio_editor::audio::{AudioEventId, AudioEvents, AudioNotice, AudioState, BeatClock};

use crate::audio_authoring::audio_event::stage::{Stage as Engine, wave};

const BLOCK: usize = 256;

/// A mono 16-bit clip whose every sample holds its own frame, so the output says
/// which frame of the clip played at each sample.
pub(in crate::audio_authoring) fn ramp(frames: u32) -> Vec<u8> {
    assert!(frames <= i16::MAX as u32);
    wave(&(0..frames).map(|frame| frame as i16).collect::<Vec<_>>())
}

pub(in crate::audio_authoring) struct Stage {
    pub(in crate::audio_authoring) engine: Engine,
    /// The clip frame heard at each rendered sample.
    pub(in crate::audio_authoring) heard: Vec<u32>,
    /// Each marker's document index and the sample it fired on.
    pub(in crate::audio_authoring) markers: Vec<(u32, u64)>,
}

impl Stage {
    pub(in crate::audio_authoring) fn new() -> Self {
        Self {
            engine: Engine::new(),
            heard: Vec::new(),
            markers: Vec::new(),
        }
    }

    /// Load `file` into the stage's bank, and the reference an event names it by.
    pub(in crate::audio_authoring) fn clip_of(&self, name: &str, file: &[u8]) -> String {
        self.engine.sound(name, file)
    }

    pub(in crate::audio_authoring) fn clip(&self, name: &str, frames: u32) -> String {
        self.clip_of(name, &ramp(frames))
    }

    /// An event in the stage's bank, and the reference that names it.
    pub(in crate::audio_authoring) fn event(&self, name: &str, text: &str) -> String {
        self.engine.event(name, text)
    }

    pub(in crate::audio_authoring) fn events(&mut self) -> &mut AudioEvents {
        self.engine.events()
    }

    pub(in crate::audio_authoring) fn set_bpm(&mut self, bpm: f64) {
        self.engine
            .app
            .world
            .resource_mut::<BeatClock>()
            .set_bpm(bpm)
            .unwrap();
    }

    pub(in crate::audio_authoring) fn voices(&self) -> usize {
        self.engine.voices().len()
    }

    /// Start what the document saved, at the engine's first sample.
    pub(in crate::audio_authoring) fn play(&mut self, saved: &str) -> AudioEventId {
        self.engine.start(saved, 1)
    }

    /// Run a frame of the app, without rendering, and collect its notices.
    pub(in crate::audio_authoring) fn update(&mut self) {
        self.engine.app.update();
        let Some(notices) = self.engine.app.world.read_events::<AudioNotice>() else {
            return;
        };
        for notice in notices.iter() {
            if let AudioNotice::Marker {
                marker, dsp_sample, ..
            } = notice
            {
                self.markers.push((*marker, *dsp_sample));
            }
        }
    }

    /// Render `frames` a block at a time, reading each block as clip frames.
    pub(in crate::audio_authoring) fn render(&mut self, frames: usize) {
        let output = self.output(frames);
        self.heard.extend(
            output
                .as_chunks::<2>()
                .0
                .iter()
                .map(|frame| (frame[0] / FRAC_1_SQRT_2 * 32768.0).round() as u32),
        );
    }

    /// Render `frames` a block at a time, and the interleaved stereo they make.
    pub(in crate::audio_authoring) fn output(&mut self, frames: usize) -> Vec<f32> {
        let mut output = Vec::with_capacity(frames * 2);
        let mut left = frames;
        while left > 0 {
            let block = left.min(BLOCK);
            let rendered = self
                .engine
                .app
                .world
                .resource::<AudioState>()
                .render(block)
                .unwrap();
            output.extend_from_slice(&rendered);
            self.update();
            left -= block;
        }
        // A notice written in one frame is read in the next.
        self.update();
        output
    }

    /// The sample where playback stopped following the clip, and where it went.
    pub(in crate::audio_authoring) fn first_jump(&self, after: usize) -> (usize, u32) {
        (after + 1..self.heard.len())
            .find(|sample| self.heard[*sample] != self.heard[*sample - 1] + 1)
            .map(|sample| (sample, self.heard[sample]))
            .expect("playback followed the clip")
    }
}
