//! The acacia-audio package's editor. Each module holds one part of the audio
//! editor, and its documents live under `editor-assets/<module>/`, loaded as
//! `package://acacia-audio/<module>/<document>`.
//!
//! [`document`] is the host they share: a module mounts a panel with
//! `audio_panel!` and checks a document with `document_check!`, from its own
//! files.

pub mod delivery;
pub mod document;
pub mod event;
#[cfg(feature = "graph")]
pub mod graph;
pub mod live;
pub mod media;
pub mod mixer;
pub mod music;
pub mod preview;
pub mod remote;
pub mod spatial;
pub mod sync;
#[cfg(feature = "timeline")]
pub mod timeline;
#[cfg(any(test, feature = "benchmarks"))]
#[doc(hidden)]
pub use live::workloads;

use acacia_editor_rs::ui::{UiEventId, UiEventPhase};
use acacia_editor_rs::{EditorGui, EditorWindow, EditorWindows, WindowHandle, editor_window};

use document::{DocumentDeck, create_asset};
use live::{LiveLink, LiveStatus};

/// The engine this editor is built on, for its tests in other crates.
#[doc(hidden)]
pub use acacia_audio as audio;

acacia_editor_rs::package_asset!("audio.html");

const HOME: &str = "package://acacia-audio/audio.html";
const HUB_NAME: &str = "audio-new-name";
const HUB_STATUS: &str = "audio-hub-status";
const HUB_LIVE: &str = "audio-live-status";

/// The audio window: the hub that creates documents, and the deck that shows
/// the one the asset browser or the hub opened in it.
#[derive(Default)]
struct AudioWindow {
    gui: Option<EditorGui<Self>>,
    deck: DocumentDeck,
    new_name: String,
    live: Option<LiveLink>,
}

#[editor_window(
    id = "acacia-audio.window",
    title = "Audio",
    category = "Audio",
    opens = [
        ("acacia.audio.audioevent", "acaciadata", 0),
        ("acacia.audio.audiosnapshot", "acaciadata", 0),
        ("acacia.audio.audiostategroup", "acaciadata", 0),
        ("acacia.audio.audiosurfacematerial", "acaciadata", 0),
        ("acacia.audio.audioconversionprofile", "acaciadata", 0)
    ]
)]
impl EditorWindow for AudioWindow {
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), String> {
        self.gui = Some(gui.clone());
        gui.load(HOME)?;
        self.deck
            .attach(gui, Some(HOME), |window| &mut window.deck)?;
        gui.on_action(HUB_NAME, |window, _, action| {
            if let Some(text) = document::action_text(&action)? {
                window.new_name = text;
            }
            Ok(())
        })?;
        hub_button(gui, "audio-new-event", |window, gui| {
            window.create_document(gui, "New Audio Event", event::event_template)
        })?;
        hub_button(gui, "audio-new-snapshot", |window, gui| {
            window.create_document(gui, "New Audio Snapshot", event::snapshot_template)
        })?;
        graph_buttons(gui)?;
        hub_opens::<mixer::AudioMixerWindow>(gui, "audio-open-mixer")?;
        hub_opens::<sync::GameSyncWindow>(gui, "audio-open-game-syncs")?;
        hub_opens::<spatial::SpatialWindow>(gui, "audio-open-spatial")?;
        hub_opens::<delivery::AudioDeliveryWindow>(gui, "audio-open-delivery")?;
        hub_opens::<delivery::AudioBanksWindow>(gui, "audio-open-banks")?;
        hub_opens::<live::views::analysis::AudioAnalysisWindow>(gui, "audio-open-analysis")?;
        hub_opens::<live::views::profiler::AudioProfilerWindow>(gui, "audio-open-profiler")?;
        hub_opens::<live::views::voice_graph::AudioVoiceGraphWindow>(
            gui,
            "audio-open-voice-graph",
        )?;
        hub_opens::<live::views::recording::AudioCaptureWindow>(gui, "audio-open-capture")?;
        hub_opens::<media::ClipAuditionWindow>(gui, "audio-open-clip-audition")?;
        hub_opens::<media::AudioInputWindow>(gui, "audio-open-input")?;
        hub_opens::<media::RecordingWindow>(gui, "audio-open-recording")?;
        hub_opens::<media::MidiSamplerWindow>(gui, "audio-open-midi")?;
        hub_opens::<remote::AudioRemoteWindow>(gui, "audio-open-remote")?;
        self.live = Some(LiveLink::shared()?);
        Ok(())
    }

    fn on_asset_opened(
        &mut self,
        _window: &WindowHandle,
        asset: &str,
        path: &str,
    ) -> Result<(), String> {
        let gui = self.gui.clone().ok_or("The audio window has no GUI")?;
        self.deck.open_asset(&gui, asset, path)
    }

    fn on_update(&mut self, window: &WindowHandle) -> Result<(), String> {
        if let Some(gui) = self.gui.clone() {
            self.deck.update(&gui, window);
            self.show_live(&gui);
        }
        Ok(())
    }

    fn save_changes(&mut self, window: &WindowHandle) -> Result<(), String> {
        self.deck.save_changes()?;
        window.properties_mut()?.has_unsaved_changes = self.deck.is_dirty();
        Ok(())
    }

    fn on_closed(&mut self, _window: &WindowHandle) -> Result<(), String> {
        self.live = None;
        self.deck.detach()
    }
}

impl AudioWindow {
    /// Say how the game's audio stands, while the hub is what the window shows.
    fn show_live(&self, gui: &EditorGui<Self>) {
        let (Some(live), Ok(presentation)) = (&self.live, gui.presentation()) else {
            return;
        };
        live.update();
        if let Ok(Some(line)) = presentation.find_element(HUB_LIVE) {
            let _ = presentation.set_text(line, &live_line(live));
        }
    }

    fn create_document(
        &mut self,
        gui: &EditorGui<Self>,
        label: &str,
        template: fn(&str) -> String,
    ) -> Result<(), String> {
        let name = self.new_name.trim().to_string();
        let (id, path) = create_asset(&name, &template(&name), label)?;
        self.deck.open_asset(gui, &id, &path)
    }
}

fn live_line(live: &LiveLink) -> String {
    let connecting = || "Connecting to the game's audio.".to_owned();
    match live.status() {
        None => "Not playing.".to_owned(),
        Some(LiveStatus::Waiting {
            reason: Some(reason),
        }) => reason,
        Some(LiveStatus::Waiting { reason: None } | LiveStatus::Connecting) => connecting(),
        Some(LiveStatus::Connected { .. }) => live.observation().map_or_else(connecting, |seen| {
            format!("Live: {} voices", seen.snapshot.voices.len())
        }),
        Some(LiveStatus::Stalled { .. }) => "The game's audio is not answering.".to_owned(),
        Some(LiveStatus::Refused { message }) => message,
    }
}

/// The hub's Audio Graph buttons.
#[cfg(feature = "graph")]
fn graph_buttons(gui: &EditorGui<AudioWindow>) -> Result<(), String> {
    hub_button(gui, "audio-new-graph", |window, _| {
        graph::create_graph(window.new_name.trim()).map(|_| ())
    })?;
    hub_button(gui, "audio-new-empty-graph", |window, _| {
        graph::create_empty_graph(window.new_name.trim()).map(|_| ())
    })?;
    hub_opens::<graph::AudioGraphWindow>(gui, "audio-open-graph")
}

/// An editor built without the acacia-graph package has no Audio Graph window,
/// so the hub's graph buttons say why instead.
#[cfg(not(feature = "graph"))]
fn graph_buttons(gui: &EditorGui<AudioWindow>) -> Result<(), String> {
    for id in [
        "audio-new-graph",
        "audio-new-empty-graph",
        "audio-open-graph",
    ] {
        hub_button(gui, id, |_, _| {
            Err("Audio graphs need an editor built with the Graph package.".to_owned())
        })?;
    }
    Ok(())
}

/// A hub button that opens the window `W`, or brings it forward.
fn hub_opens<W: EditorWindow>(gui: &EditorGui<AudioWindow>, id: &str) -> Result<(), String> {
    hub_button(gui, id, |_, _| EditorWindows::open::<W>().map(|_| ()))
}

/// A hub button whose failure shows in the hub's status line.
fn hub_button(
    gui: &EditorGui<AudioWindow>,
    id: &str,
    run: fn(&mut AudioWindow, &EditorGui<AudioWindow>) -> Result<(), String>,
) -> Result<(), String> {
    gui.on_action(id, move |window, gui, action| {
        if action.event.what() != (UiEventId::Click, UiEventPhase::End) {
            return Ok(());
        }
        let message = run(window, gui).err().unwrap_or_default();
        let presentation = gui.presentation()?;
        if let Some(status) = presentation.find_element(HUB_STATUS)? {
            presentation.set_text(status, &message)?;
        }
        Ok(())
    })
}
