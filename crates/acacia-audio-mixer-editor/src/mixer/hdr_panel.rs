//! The HDR page: the mixer's windows, what one holds a level to, and what it
//! does to the game.

use acacia_audio_mixer::event::automation::MASTER_BUS;
use std::rc::Rc;

use acacia_audio::HdrConfig;
use acacia_editor_rs::ui::presentation::UiActionEvent;

use acacia_audio_session_editor::audio_panel;
use acacia_audio_session_editor::document::{
    AudioPanel, DocumentSession, FormAudioPanel, FormInputs, PanelError, PanelHost, form_action,
};

use super::console::MixSource;
use super::console_panel::page_source;
use super::hdr::{
    NO_GAME, live_window_text, parse_release_mode, plan_remove_window, plan_set_window, send_window, window_of,
    window_view_text, windows_text,
};
use acacia_audio_session_editor::catalog::MIXER_DATA_TYPE;
use acacia_audio_session_editor::catalog::load_mixer;

const WINDOWS: &str = "mixer-hdr-windows";
const VIEW_TEXT: &str = "mixer-hdr-view-text";
const LIVE: &str = "mixer-hdr-live";

const BUS: &str = "mixer-hdr-bus";
const THRESHOLD: &str = "mixer-hdr-threshold";
const RATIO: &str = "mixer-hdr-ratio";
const ATTACK: &str = "mixer-hdr-attack";
const RELEASE: &str = "mixer-hdr-release";
const MODE: &str = "mixer-hdr-mode";

const SET: &str = "mixer-hdr-set";
const REMOVE: &str = "mixer-hdr-remove";
const VIEW: &str = "mixer-hdr-view";
const SEND: &str = "mixer-hdr-send";
const CHECK: &str = "mixer-hdr-check";

acacia_editor_rs::package_asset!("mixer/hdr.html");

audio_panel! {
    id: "acacia-audio.mixer.hdr",
    title: "HDR",
    data_type: MIXER_DATA_TYPE,
    document: "package://acacia-audio/mixer/hdr.html",
    landmark: WINDOWS,
    order: 5,
    actions: &[
        BUS, THRESHOLD, RATIO, ATTACK, RELEASE, MODE, SET, REMOVE, VIEW, SEND, CHECK,
    ],
    make: || Box::<HdrPanel>::default(),
}

#[derive(Default)]
struct HdrPanel {
    inputs: FormInputs,
    view: String,
    live: String,
    source: Option<Rc<dyn MixSource>>,
}

impl HdrPanel {
    fn typed(&self, id: &str) -> &str {
        self.inputs.typed(id)
    }

    fn bus(&self) -> &str {
        match self.typed(BUS) {
            "" => MASTER_BUS,
            bus => bus,
        }
    }

    fn overlay(&self, id: &str, value: &mut f32) -> Result<(), String> {
        self.inputs.overlay_f32(id, value).map_err(|error| error.to_string())
    }

    /// The bus's window with what is typed over it. A field left blank keeps
    /// what the file holds, or the runtime's default.
    fn candidate(&self, text: &str) -> Result<HdrConfig, String> {
        let mut window = window_of(&load_mixer(text).map_err(|error| error.to_string())?, self.bus())
            .map_err(|error| error.to_string())?
            .unwrap_or_default();
        self.overlay(THRESHOLD, &mut window.threshold_db)?;
        self.overlay(RATIO, &mut window.ratio)?;
        self.overlay(ATTACK, &mut window.attack_seconds)?;
        self.overlay(RELEASE, &mut window.release_seconds)?;
        if !self.typed(MODE).is_empty() {
            window.release_mode = parse_release_mode(self.typed(MODE)).map_err(|error| error.to_string())?;
        }
        Ok(window)
    }

    fn check_game(&mut self) -> Result<(), String> {
        let source = page_source(&mut self.source)?;
        source.update();
        self.live = source
            .observation()
            .map_or(NO_GAME.to_string(), |seen| live_window_text(&seen.snapshot, self.bus()));
        source.refusal().map_or(Ok(()), Err)
    }

    fn command(&mut self, document: &mut DocumentSession, id: &str) -> Result<(), String> {
        let bus = self.bus().to_string();
        match id {
            SET => {
                let window = self.candidate(document.text())?;
                let edits = plan_set_window(document.text(), &bus, &window).map_err(|error| error.to_string())?;
                document
                    .edit_fields(&format!("Set the HDR window of {bus}"), &edits)
                    .map_err(|error| error.to_string())?;
                self.view = window_view_text(&window).map_err(|error| error.to_string())?;
            }
            REMOVE => {
                let edits = plan_remove_window(document.text(), &bus).map_err(|error| error.to_string())?;
                document
                    .edit_fields(&format!("Remove the HDR window of {bus}"), &edits)
                    .map_err(|error| error.to_string())?;
            }
            VIEW => {
                self.view = window_view_text(&self.candidate(document.text())?).map_err(|error| error.to_string())?;
            }
            SEND => {
                let source = page_source(&mut self.source)?;
                send_window(&*source, document.text(), &bus).map_err(|error| error.to_string())?;
                self.live = format!("Sent the window of {bus} to the game.");
            }
            CHECK => self.check_game()?,
            _ => {}
        }
        Ok(())
    }
}

impl AudioPanel for HdrPanel {
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), PanelError> {
        host.set_text(WINDOWS, &windows_text(host.document.text()))?;
        host.set_text(VIEW_TEXT, &self.view)?;
        host.set_text(LIVE, &self.live)
    }

    fn action(&mut self, host: &mut PanelHost<'_>, action: UiActionEvent<'_>) -> Result<(), PanelError> {
        form_action(self, host, action)
    }
}

impl FormAudioPanel for HdrPanel {
    fn form_input(&mut self, _host: &mut PanelHost<'_>, id: &str, value: String) -> Result<bool, PanelError> {
        self.inputs.insert(id.to_owned(), value);
        Ok(false)
    }

    fn form_command(&mut self, host: &mut PanelHost<'_>, id: &str) -> Result<(), PanelError> {
        self.command(host.document, id).map_err(PanelError::InvalidInput)
    }
}
