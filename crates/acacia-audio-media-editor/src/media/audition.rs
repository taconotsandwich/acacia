//! The Clip Audition window: the waveform and the transport of the clip the
//! Asset Preview panel has open.
//!
//! The window drives the preview's one engine and shows what it reports. The
//! panel opens the clip, so it has to be showing for there to be one, which is
//! what the window says when there is not.

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use acacia_audio::{TimeStretchOptions, TimeStretchQuality};
use acacia_editor_rs::{EditorContext, EditorEventKind, EditorGui, EditorWindow, WindowHandle, editor_window};

use super::controls::{on_click, on_field};
use super::waveform::{Peaks, WaveformView, Waveforms};
use crate::preview::{Audition, AuditionClip, AuditionStatus, NO_CLIP, Transport, audition, audition_status};

acacia_editor_rs::package_asset!("media/audition.html");

const DOCUMENT: &str = "package://acacia-audio/media/audition.html";
/// The size of the authored surface the paths draw on.
const WIDTH: f32 = 640.0;
const HEIGHT: f32 = 160.0;

/// Where a field's text waits to be applied.
type Field = fn(&mut ClipAuditionWindow) -> &mut String;

#[derive(Default)]
pub struct ClipAuditionWindow {
    gui: Option<EditorGui<Self>>,
    waveforms: Waveforms,
    /// The clip the waveform belongs to, by the preview that opened it.
    clip: Option<u64>,
    peaks: Option<Arc<Peaks>>,
    view: WaveformView,
    /// The path of `peaks` through `view`, until either changes.
    wave: Option<String>,
    /// The part of the clip to loop.
    selection: Option<Range<f32>>,
    /// Why the waveform or a field's text will not do.
    note: String,
    assets_changed: Rc<Cell<bool>>,
    subscription: Option<u64>,
    /// The document instance `shown` was written to.
    instance: Option<acacia_editor_rs::ui::UIDocumentInstanceId>,
    shown: Shown,
    seek_at: String,
    from: String,
    to: String,
    rate: String,
    tempo: String,
    transpose: String,
    quality: TimeStretchQuality,
}

/// The text of every binding in the document.
#[derive(Default)]
struct Shown {
    clip: String,
    format: String,
    position: String,
    message: String,
    selection: String,
    wave: String,
    playhead: String,
    channel: String,
    quality: String,
}

#[editor_window(id = "acacia-audio.clip-audition", title = "Clip Audition", category = "Audio")]
impl EditorWindow for ClipAuditionWindow {
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.gui = Some(gui.clone());
        gui.load(DOCUMENT)?;
        for (id, action) in [
            ("audition-play", Audition::Play),
            ("audition-pause", Audition::Pause),
            ("audition-stop", Audition::Stop),
        ] {
            on_click(gui, id, move |window| {
                window.ask(action.clone());
            })?;
        }
        on_click(gui, "audition-loop", Self::toggle_loop)?;
        on_click(gui, "audition-zoom-in", |window| {
            window.change_view(WaveformView::zoom_in);
        })?;
        on_click(gui, "audition-zoom-out", |window| {
            window.change_view(WaveformView::zoom_out);
        })?;
        on_click(gui, "audition-fit", |window| {
            window.change_view(WaveformView::fit);
        })?;
        on_click(gui, "audition-earlier", |window| {
            window.change_view(|view| view.scroll(false));
        })?;
        on_click(gui, "audition-later", |window| {
            window.change_view(|view| view.scroll(true));
        })?;
        on_click(gui, "audition-channel", |window| {
            window.change_view(WaveformView::next_channel);
        })?;
        on_click(gui, "audition-seek", Self::seek)?;
        on_click(gui, "audition-select", Self::select)?;
        on_click(gui, "audition-select-all", |window| {
            window.set_selection(None);
        })?;
        on_click(gui, "audition-rate", Self::set_rate)?;
        on_click(gui, "audition-quality", Self::next_quality)?;
        on_click(gui, "audition-stretch", Self::set_stretch)?;
        let fields: [(&str, Field); 6] = [
            ("audition-seek-at", |window| &mut window.seek_at),
            ("audition-from", |window| &mut window.from),
            ("audition-to", |window| &mut window.to),
            ("audition-rate-value", |window| &mut window.rate),
            ("audition-tempo", |window| &mut window.tempo),
            ("audition-transpose", |window| &mut window.transpose),
        ];
        for (id, field) in fields {
            on_field(gui, id, field)?;
        }
        let changed = self.assets_changed.clone();
        self.subscription = Some(
            EditorContext::current()?
                .events
                .subscribe(EditorEventKind::AssetsChanged, move |_| changed.set(true))?,
        );
        Ok(())
    }

    fn on_update(&mut self, _window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let status = audition_status();
        self.follow(status.clip.as_ref());
        match self.waveforms.poll() {
            Some(Ok(peaks)) => {
                self.view.follow(&peaks);
                self.peaks = Some(peaks);
                self.wave = None;
                self.note.clear();
            }
            Some(Err(error)) => {
                self.peaks = None;
                self.wave = None;
                self.note = error.to_string();
            }
            None => {}
        }
        self.present(&status)?;
        Ok(())
    }

    fn on_closed(&mut self, _window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.waveforms.cancel();
        if let Some(subscription) = self.subscription.take() {
            EditorContext::current()?.events.unsubscribe(subscription);
        }
        Ok(())
    }
}

impl ClipAuditionWindow {
    /// Work out the waveform of a clip the window has not seen, and again when
    /// the project has changed, which finds the same peaks if its bytes have not.
    fn follow(&mut self, clip: Option<&AuditionClip>) {
        let request = clip.map(|clip| clip.request);
        let changed = self.assets_changed.take();
        if request == self.clip && !changed {
            return;
        }
        if request != self.clip {
            self.peaks = None;
            self.wave = None;
            self.selection = None;
            self.view = WaveformView::default();
            if clip.is_some() {
                self.note.clear();
            }
        }
        self.clip = request;
        match clip {
            Some(clip) => {
                if let Err(error) = self.waveforms.request(&clip.file) {
                    self.note = error.to_string();
                }
            }
            None => self.waveforms.cancel(),
        }
    }

    fn change_view(&mut self, change: impl FnOnce(&mut WaveformView)) {
        change(&mut self.view);
        self.wave = None;
    }

    fn ask(&mut self, action: Audition) {
        let stop = matches!(action, Audition::Stop);
        if audition(action) || (stop && self.clip.is_none()) {
            self.note.clear();
        } else {
            self.note = if self.clip.is_some() {
                "The audio preview stopped unexpectedly.".to_owned()
            } else {
                NO_CLIP.to_owned()
            };
        }
    }

    fn toggle_loop(&mut self) {
        let status = audition_status();
        let Some(clip) = status.clip else {
            self.note = if status.message.is_empty() {
                NO_CLIP.to_owned()
            } else {
                status.message
            };
            return;
        };
        self.ask(Audition::Loop(match status.settings.looped {
            Some(_) => None,
            None => Some(self.selection.clone().unwrap_or(0.0..clip.duration as f32)),
        }));
    }

    fn seek(&mut self) {
        match self.seek_at.trim().parse() {
            Ok(seconds) => {
                self.ask(Audition::Seek(seconds));
            }
            Err(_) => self.note = format!("'{}' is not a time.", self.seek_at),
        }
    }

    fn select(&mut self) {
        match (self.from.trim().parse(), self.to.trim().parse()) {
            (Ok(from), Ok(to)) if from < to => {
                self.note.clear();
                self.set_selection(Some(from..to));
            }
            _ => self.note = format!("'{}' to '{}' is not a selection.", self.from, self.to),
        }
    }

    /// Keep the selection, and move a loop that is already running to it.
    fn set_selection(&mut self, selection: Option<Range<f32>>) {
        self.selection = selection.clone();
        let status = audition_status();
        if let (Some(_), Some(clip)) = (status.settings.looped, status.clip) {
            self.ask(Audition::Loop(Some(selection.unwrap_or(0.0..clip.duration as f32))));
        }
    }

    fn set_rate(&mut self) {
        match self.rate.trim().parse() {
            Ok(rate) => {
                self.ask(Audition::Rate(rate));
            }
            Err(_) => self.note = format!("'{}' is not a rate.", self.rate),
        }
    }

    fn next_quality(&mut self) {
        self.quality = match self.quality {
            TimeStretchQuality::LowLatency => TimeStretchQuality::Balanced,
            TimeStretchQuality::Balanced => TimeStretchQuality::HighQuality,
            TimeStretchQuality::HighQuality => TimeStretchQuality::LowLatency,
        };
    }

    fn set_stretch(&mut self) {
        match (self.tempo.trim().parse(), self.transpose.trim().parse()) {
            (Ok(tempo), Ok(transpose_semitones)) => {
                self.ask(Audition::Stretch(TimeStretchOptions {
                    tempo,
                    transpose_semitones,
                    quality: self.quality,
                }));
            }
            _ => {
                self.note = format!(
                    "A tempo of '{}' and '{}' semitones is not a time stretch.",
                    self.tempo, self.transpose
                );
            }
        }
    }

    /// Write what has changed. A document mounted again starts with nothing.
    fn present(&mut self, status: &AuditionStatus) -> Result<(), acacia_editor_rs::EditorGuiError> {
        let Some(gui) = self.gui.clone() else {
            return Ok(());
        };
        let Some(presentation) = gui.presentation()? else {
            return Ok(());
        };
        let Ok(Some(instance)) = presentation.document_instance() else {
            return Ok(());
        };
        if self.instance != Some(instance) {
            self.instance = Some(instance);
            self.shown = Shown::default();
        }
        let now = self.shown_for(status);
        let bindings = [
            ("audition-clip", &now.clip, &self.shown.clip),
            ("audition-format", &now.format, &self.shown.format),
            ("audition-position", &now.position, &self.shown.position),
            ("audition-message", &now.message, &self.shown.message),
            ("audition-selection", &now.selection, &self.shown.selection),
            ("audition-wave", &now.wave, &self.shown.wave),
            ("audition-playhead", &now.playhead, &self.shown.playhead),
            ("audition-channel-shown", &now.channel, &self.shown.channel),
            ("audition-quality-shown", &now.quality, &self.shown.quality),
        ];
        let mut changed = false;
        for (binding, value, before) in bindings {
            if value != before {
                changed |= presentation.set_binding(binding, value.as_str()).is_ok();
            }
        }
        self.shown = now;
        if changed {
            let _ = gui.request_repaint();
        }
        Ok(())
    }

    fn shown_for(&mut self, status: &AuditionStatus) -> Shown {
        let channel = self.view.channel_label();
        let quality = format!("{:?}", self.quality);
        let message = if status.message.is_empty() {
            self.note.clone()
        } else {
            status.message.clone()
        };
        let Some(clip) = &status.clip else {
            return Shown {
                clip: NO_CLIP.to_owned(),
                message,
                channel,
                quality,
                ..Shown::default()
            };
        };
        let settings = &status.settings;
        let transport = match status.transport {
            Transport::Stopped => "Stopped",
            Transport::Playing => "Playing",
            Transport::Paused => "Paused",
        };
        let looped = match &settings.looped {
            Some(seconds) => format!(", looping {:.3} to {:.3} s", seconds.start, seconds.end),
            None => String::new(),
        };
        let frame = |seconds: f64| (seconds * f64::from(clip.sample_rate)).round() as u64;
        let selection = self.selection.as_ref().map(|seconds| {
            let frames = frame(f64::from(seconds.start))..frame(f64::from(seconds.end));
            self.view.selection_path(&frames, WIDTH, HEIGHT)
        });
        let (view, peaks) = (&self.view, &self.peaks);
        let wave = peaks.as_ref().map(|peaks| {
            self.wave
                .get_or_insert_with(|| view.wave_path(peaks, WIDTH, HEIGHT))
                .clone()
        });
        Shown {
            clip: clip.path.clone(),
            format: format!(
                "{}, {:.3} s, {} Hz, {} channel{}, rate {}, tempo {}, transpose {}",
                clip.format,
                clip.duration,
                clip.sample_rate,
                clip.channels,
                if clip.channels == 1 { "" } else { "s" },
                settings.rate,
                settings.stretch.tempo,
                settings.stretch.transpose_semitones,
            ),
            position: format!("{transport} at {:.3} s{looped}", status.position),
            message,
            selection: selection.unwrap_or_default(),
            wave: wave.unwrap_or_default(),
            playhead: self.view.playhead_path(frame(status.position), WIDTH, HEIGHT),
            channel,
            quality,
        }
    }
}

#[cfg(test)]
#[path = "../tests/media/audition.rs"]
mod tests;
