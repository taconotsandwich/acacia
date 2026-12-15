//! The MIDI Sampler window: the deck that authors a sampler document, and the
//! controls that audition it through the runtime's own sampler.
//!
//! Opening a document plays nothing. A sampler plays from Load until Close, the
//! document closing, the game starting, or the window closing, and each of those
//! lets go of the notes it holds.

use acacia_audio_event_model::schema::midi_sampler::MidiSamplerDocument;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use acacia_editor_rs::{EditorContext, EditorGui, EditorWindow, WindowHandle, editor_window};

pub use self::rig::{AuditionStatus, MidiRender, MidiStatus};
use self::rig::{MidiCommand, MidiLoad, MidiRig, RenderPlan, spawn_sampler};
pub use self::{document::MIDI_SAMPLER_DATA_TYPE, document::sampler_template};
use super::controls::{Bindings, not_a_number, number, on_click, on_field};
use super::input::project_mixer;
use super::worker::Worker;
use acacia_audio_session_editor::document::{DocumentDeck, create_asset, host};
use acacia_audio_session_editor::output::{follow_play, preview_output};

#[cfg(any(test, feature = "benchmarks"))]
#[doc(hidden)]
pub mod close_workload;
mod document;
#[cfg(any(test, feature = "benchmarks"))]
mod fixture;
mod panel;
mod rig;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    document::register_document_check(registry);
    panel::register_audio_panel(registry);
}

acacia_editor_rs::package_asset!("media/midi-home.html");

const HOME: &str = "package://acacia-audio/media/midi-home.html";
const NOTE_ON: u8 = 0x90;
const NOTE_OFF: u8 = 0x80;
const CONTROL_CHANGE: u8 = 0xb0;
const PROGRAM_CHANGE: u8 = 0xc0;
const SUSTAIN: u8 = 64;
const PEDAL_DOWN: u8 = 127;

/// What the playing controls hold until a button uses it. An empty field means
/// channel 1, middle C, velocity 100, program 0 and two seconds.
#[derive(Debug, Default)]
pub(super) struct Keyboard {
    channel: String,
    key: String,
    velocity: String,
    program: String,
    seconds: String,
}

fn data_byte(text: &str, default: u8) -> Result<u8, String> {
    match number(text, default)? {
        byte @ 0..=127 => Ok(byte),
        _ => Err(not_a_number(text)),
    }
}

impl Keyboard {
    fn channel(&self) -> Result<u8, String> {
        match number(&self.channel, 1_u8)? {
            channel @ 1..=16 => Ok(channel - 1),
            _ => Err(format!("'{}' is not a channel from 1 to 16.", self.channel.trim())),
        }
    }

    fn note_on(&self) -> Result<Vec<u8>, String> {
        Ok(vec![
            NOTE_ON | self.channel()?,
            data_byte(&self.key, 60)?,
            data_byte(&self.velocity, 100)?,
        ])
    }

    fn note_off(&self) -> Result<Vec<u8>, String> {
        Ok(vec![NOTE_OFF | self.channel()?, data_byte(&self.key, 60)?, 0])
    }

    fn sustain(&self, down: bool) -> Result<Vec<u8>, String> {
        Ok(vec![
            CONTROL_CHANGE | self.channel()?,
            SUSTAIN,
            if down { PEDAL_DOWN } else { 0 },
        ])
    }

    fn program_change(&self) -> Result<Vec<u8>, String> {
        Ok(vec![PROGRAM_CHANGE | self.channel()?, data_byte(&self.program, 0)?])
    }

    fn seconds(&self) -> Result<f64, String> {
        match number(&self.seconds, 2.0_f64)? {
            seconds if seconds > 0.0 && seconds <= 600.0 => Ok(seconds),
            _ => Err(format!(
                "'{}' is not a length from 0 to 600 seconds.",
                self.seconds.trim()
            )),
        }
    }
}

/// The file a reference names, which the sampler reads with no asset database.
fn referenced_file(reference: &str) -> Result<PathBuf, String> {
    let info = match reference.strip_prefix("project://") {
        Some(key) => host::asset_at_path(key.split('#').next().unwrap_or(key)).map_err(|error| error.to_string())?,
        None if reference.contains("://") => {
            return Err(format!("'{reference}' cannot be auditioned here."));
        }
        None => host::asset(reference).map_err(|error| error.to_string())?,
    };
    let info = info.ok_or_else(|| format!("'{reference}' names no asset in this project."))?;
    let context = EditorContext::current().map_err(|error| error.to_string())?;
    let root = context.project_root().ok_or("No project is open")?;
    Ok(root.join(info.path))
}

/// Everything the document shows.
pub(super) fn lines(status: &MidiStatus, port: Option<&str>, note: &str) -> Vec<(&'static str, String)> {
    let audition = status.audition.as_ref();
    let state = audition.map_or("Not loaded.".to_owned(), |audition| {
        format!(
            "Playing on {}: {} samples, {} instruments, {} bytes decoded.",
            audition.bus, audition.samples, audition.instruments, audition.decoded_bytes
        )
    });
    let notes = audition.map_or(String::new(), |audition| {
        format!(
            "{} notes sounding, at frame {}.",
            audition.sampler.active_notes, audition.sampler.position_frames
        )
    });
    let counters = audition.map_or(String::new(), |audition| {
        let sampler = audition.sampler;
        format!(
            "Messages: {}. Unmapped notes: {}. Stolen: {}. Dropped: {}. Rejected: {}. Late: {}. Malformed: {}.",
            sampler.messages,
            sampler.unmapped_notes,
            sampler.stolen_notes,
            sampler.dropped_notes,
            sampler.rejected_messages,
            sampler.late_messages,
            sampler.malformed_messages,
        )
    });
    let routed = audition.and_then(|audition| audition.routed.as_deref());
    let route = match (routed, port) {
        (Some(routed), _) => format!("Routed from {routed}."),
        (None, Some(port)) => format!("Not routed. Next: {port}."),
        (None, None) if !status.inputs_note.is_empty() => {
            format!("No MIDI inputs: {}", status.inputs_note)
        }
        (None, None) => format!("Not routed. {} MIDI inputs here.", status.inputs.len()),
    };
    let rendered = status.rendered.as_ref().map_or(String::new(), |render| {
        format!(
            "Rendered {} frames: peak {:.3}, digest {:016x}.",
            render.frames, render.peak, render.digest
        )
    });
    vec![
        ("midi-state", state),
        ("midi-notes", notes),
        ("midi-counters", counters),
        ("midi-route-state", route),
        ("midi-render-state", rendered),
        (
            "midi-message",
            if note.is_empty() {
                status.message.clone()
            } else {
                note.to_owned()
            },
        ),
    ]
}

#[derive(Default)]
pub struct MidiSamplerWindow {
    gui: Option<EditorGui<Self>>,
    deck: DocumentDeck,
    worker: Option<Worker<MidiRig>>,
    playing: Arc<AtomicBool>,
    play_subscription: Option<u64>,
    new_name: String,
    keyboard: Keyboard,
    /// The port Route takes, by its id.
    port: Option<String>,
    /// The document the rig was loaded from.
    loaded: Option<String>,
    /// Why what was typed will not do.
    note: String,
    bindings: Bindings,
}

#[editor_window(
    id = "acacia-audio.midi-sampler",
    title = "MIDI Sampler",
    category = "Audio",
    opens = [("acacia.audio.midisampler", "acaciadata", 0)]
)]
impl EditorWindow for MidiSamplerWindow {
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.gui = Some(gui.clone());
        gui.load(HOME)?;
        self.deck.attach(gui, Some(HOME), |window| &mut window.deck)?;
        on_field(gui, "midi-new-name", |window| &mut window.new_name)?;
        on_click(gui, "midi-new", Self::create_document)?;
        on_click(gui, "midi-load", Self::load)?;
        on_click(gui, "midi-close", |window| {
            window.loaded = None;
            window.send(MidiCommand::Close);
        })?;
        // After the deck's own handler, which may have refused to close.
        on_click(gui, "audio-doc-close", Self::follow_open_document)?;
        on_click(gui, "midi-note-on", |window| {
            window.play(Keyboard::note_on);
        })?;
        on_click(gui, "midi-note-off", |window| {
            window.play(Keyboard::note_off);
        })?;
        on_click(gui, "midi-pedal-down", |window| {
            window.play(|keyboard| keyboard.sustain(true));
        })?;
        on_click(gui, "midi-pedal-up", |window| {
            window.play(|keyboard| keyboard.sustain(false));
        })?;
        on_click(gui, "midi-program-send", |window| {
            window.play(Keyboard::program_change);
        })?;
        on_click(gui, "midi-input-next", Self::next_port)?;
        on_click(gui, "midi-route", Self::route)?;
        on_click(gui, "midi-unroute", |window| {
            window.send(MidiCommand::Unroute);
        })?;
        on_click(gui, "midi-render", Self::render)?;
        on_field(gui, "midi-channel", |window| &mut window.keyboard.channel)?;
        on_field(gui, "midi-key", |window| &mut window.keyboard.key)?;
        on_field(gui, "midi-velocity", |window| &mut window.keyboard.velocity)?;
        on_field(gui, "midi-program-value", |window| &mut window.keyboard.program)?;
        on_field(gui, "midi-render-seconds", |window| &mut window.keyboard.seconds)?;
        self.play_subscription = Some(follow_play(&self.playing)?);
        self.worker = Some(spawn_sampler(self.playing.clone())?);
        self.send(MidiCommand::Refresh);
        Ok(())
    }

    fn on_asset_opened(
        &mut self,
        _window: &WindowHandle,
        asset: &str,
        path: &str,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let gui = self.gui.clone().ok_or("The MIDI sampler window has no GUI")?;
        self.deck.open_asset(&gui, asset, path)?;
        Ok(())
    }

    fn on_update(&mut self, window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let Some(gui) = self.gui.clone() else {
            return Ok(());
        };
        self.deck.update(&gui, window)?;
        self.follow_open_document();
        let status = self.status();
        let port = self.port.as_ref().map(|id| {
            status
                .inputs
                .iter()
                .find(|port| port.id == *id)
                .map_or(id.as_str(), |port| port.name.as_str())
        });
        let now = lines(&status, port, &self.note);
        self.bindings.show(&gui, now)?;
        Ok(())
    }

    fn save_changes(&mut self, window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.deck.save_changes()?;
        window.properties_mut()?.has_unsaved_changes = self.deck.is_dirty();
        Ok(())
    }

    fn on_closed(&mut self, _window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.worker = None;
        if let Some(subscription) = self.play_subscription.take() {
            EditorContext::current()?.events.unsubscribe(subscription);
        }
        self.deck.detach()?;
        Ok(())
    }
}

impl MidiSamplerWindow {
    fn status(&self) -> MidiStatus {
        self.worker.as_ref().map(Worker::status).unwrap_or_default()
    }

    fn send(&mut self, command: MidiCommand) {
        self.note.clear();
        if let Some(worker) = &self.worker {
            worker.send(command);
        }
    }

    /// A document that is no longer the open one stops playing.
    fn follow_open_document(&mut self) {
        let open = self.deck.session().map(|session| session.path().to_owned());
        if self.loaded.is_some() && self.loaded != open {
            self.loaded = None;
            self.send(MidiCommand::Close);
        }
    }

    fn play(&mut self, message: impl FnOnce(&Keyboard) -> Result<Vec<u8>, String>) {
        match message(&self.keyboard) {
            Ok(bytes) => self.send(MidiCommand::Send(bytes)),
            Err(error) => self.note = error,
        }
    }

    fn create_document(&mut self) {
        let name = self.new_name.trim().to_owned();
        let opened = create_asset(&name, &sampler_template(&name), "New MIDI Sampler")
            .map_err(|error| error.to_string())
            .and_then(|(id, path)| {
                let gui = self.gui.clone().ok_or("The MIDI sampler window has no GUI")?;
                self.deck
                    .open_asset(&gui, &id, &path)
                    .map_err(|error| error.to_string())
            });
        self.note = opened.err().unwrap_or_default();
    }

    /// The open document as it stands, saved or not, and the files it names.
    fn current(&self) -> Result<MidiLoad, String> {
        let session = self.deck.session().ok_or("Open a MIDI sampler document first.")?;
        let document: MidiSamplerDocument = session.read().map_err(|error| error.to_string())?;
        let samples = document
            .samples
            .iter()
            .map(|sample| referenced_file(sample))
            .collect::<Result<_, _>>()?;
        let midi_file = document.midi_file.as_deref().map(referenced_file).transpose()?;
        Ok(MidiLoad {
            document,
            samples,
            midi_file,
            mixer: project_mixer()?,
        })
    }

    fn load(&mut self) {
        match self.current() {
            Ok(load) => {
                self.loaded = self.deck.session().map(|session| session.path().to_owned());
                self.send(MidiCommand::Load {
                    load: Box::new(load),
                    output: preview_output(),
                });
            }
            Err(error) => self.note = error,
        }
    }

    fn next_port(&mut self) {
        self.send(MidiCommand::Refresh);
        let inputs = self.status().inputs;
        let mut ids = inputs.iter().map(|port| &port.id);
        self.port = match &self.port {
            None => ids.next().cloned(),
            Some(current) => ids.find(|id| *id == current).and(ids.next()).cloned(),
        };
    }

    fn route(&mut self) {
        match self.port.clone() {
            Some(port) => self.send(MidiCommand::Route(port)),
            None => self.note = "Choose a MIDI input first.".to_owned(),
        }
    }

    /// With no file to play, the render plays the note the fields say for the
    /// first half of its length.
    fn render(&mut self) {
        let rendered = self.current().and_then(|load| {
            let seconds = self.keyboard.seconds()?;
            let messages = if load.midi_file.is_some() {
                Vec::new()
            } else {
                vec![
                    (0.0, self.keyboard.note_on()?),
                    (seconds / 2.0, self.keyboard.note_off()?),
                ]
            };
            Ok(MidiCommand::Render {
                load: Box::new(load),
                plan: RenderPlan { seconds, messages },
            })
        });
        match rendered {
            Ok(command) => self.send(command),
            Err(error) => self.note = error,
        }
    }
}

#[cfg(test)]
#[path = "../tests/media/midi.rs"]
mod tests;
