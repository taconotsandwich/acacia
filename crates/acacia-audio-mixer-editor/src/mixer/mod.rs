//! The mixer: the buses project settings declare, edited through the settings
//! journal. No bus state lives outside `settings/project/audio_mixer.acaciadata`.

mod bus_bindings;
mod bus_bindings_panel;
mod bus_bindings_view;
pub mod bus_scope;
mod concurrency;
mod concurrency_panel;
mod console;
mod console_panel;
mod error;
mod hdr;
mod hdr_panel;
mod live_rack;
mod output;
mod output_panel;
mod panel;
mod plans;
mod rack;
mod rack_panel;
mod routing;
mod routing_panel;
mod snapshot_mix;
mod snapshot_panel;
mod state_group;
mod state_group_panel;
mod voice_rack;
mod voice_rack_panel;

use acacia_editor_rs::{EditorGui, EditorWindow, WindowHandle, editor_window};

use acacia_audio_session_editor::document::{DocumentDeck, MIXER_SETTINGS_PATH};

pub use bus_bindings::{
    continuous_parameter, parse_points, parse_scope, parse_shape, parse_target, plan_remove_binding,
    plan_remove_binding_parameter, plan_remove_meter, plan_set_binding, plan_set_binding_parameter, plan_set_meter,
};
pub use bus_bindings_view::{binding_problems, bindings_text, global_conflicts, live_bindings_text, send_bindings};
pub use concurrency::{
    event_group_problems, group_problems, group_settings, groups_text, parse_ducking_mode, parse_rule,
    parse_steal_shape, plan_remove_group, plan_set_group,
};
pub use console::{BusSwitch, Console, LiveMix, MixSource, Strip};
pub use console_panel::set_mix_source;
pub use error::{LiveMixError, MixerDocumentError, MixerPlanError, OutputHostError};
pub use hdr::{
    WindowPoint, live_window_text, parse_release_mode, plan_remove_window, plan_set_window, send_window, window_of,
    window_view, window_view_text, windows_text,
};
pub use live_rack::{LiveRack, LiveTarget, live_chain_text, processors_text};
pub use output::{OutputChoice, OutputEntry, OutputHost, SystemOutputHost, Trial};
pub use output_panel::set_output_host;
pub use plans::{plan_add_bus, plan_remove_bus, plan_rename_bus, plan_set_vca_volume, plan_set_volume};
pub use rack::{
    BusChain, ParamPlace, bus_chain, descriptors_text, effect_kind, effect_kinds, kinds_text, param_place,
    plan_add_effect, plan_move_effect, plan_remove_effect, plan_set_parameter,
};
pub use routing::{
    BusUse, Routing, SendChoice, parse_tap, plan_add_send, plan_add_vca, plan_clear_sidechain, plan_remove_send,
    plan_remove_vca, plan_set_parent, plan_set_send, plan_set_sidechain, plan_set_vca_member, removal_consequences,
    routing_problems,
};
pub use snapshot_mix::{
    BusChange, Layer, audition, audition_text, entries_text, plan_remove_bus_volume, plan_remove_effect_value,
    plan_set_bus_volume, plan_set_effect_value,
};
pub use state_group::{
    parse_fade, plan_add_state, plan_map_snapshot, plan_remove_state, plan_remove_transition, plan_rename_state,
    plan_set_default_state, plan_set_default_transition, plan_set_transition, states_text, transitions_text,
};

pub use voice_rack::{
    voice_add_builtin, voice_add_registered, voice_chain_text, voice_move, voice_remove, voice_set_bypass,
    voice_set_parameter,
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(bus_scope::AUDIO_BUS_NAME_SCOPE);
    bus_bindings_panel::register_audio_panel(registry);
    concurrency_panel::register_audio_panel(registry);
    console_panel::register_audio_panel(registry);
    hdr_panel::register_audio_panel(registry);
    output_panel::register_audio_panel(registry);
    panel::register_audio_panel(registry);
    rack_panel::register_audio_panel(registry);
    routing_panel::register_audio_panel(registry);
    snapshot_panel::register_audio_panel(registry);
    state_group_panel::register_audio_panel(registry);
    voice_rack_panel::register_audio_panel(registry);
}

use acacia_audio_session_editor::catalog::{MIXER_CATEGORY, MIXER_DATA_TYPE};

/// The mixer window: the deck, open on the project's mixer settings.
#[derive(Default)]
pub struct AudioMixerWindow {
    gui: Option<EditorGui<Self>>,
    deck: DocumentDeck,
}

#[editor_window(id = "acacia-audio.mixer", title = "Audio Mixer", category = "Audio")]
impl EditorWindow for AudioMixerWindow {
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.gui = Some(gui.clone());
        self.deck.attach(gui, None, |window| &mut window.deck)?;
        self.deck
            .open_settings(gui, MIXER_CATEGORY, MIXER_SETTINGS_PATH, MIXER_DATA_TYPE)?;
        Ok(())
    }

    fn on_update(&mut self, window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if let Some(gui) = self.gui.clone() {
            self.deck.update(&gui, window)?;
            output_panel::update(&gui)?;
            console_panel::update(&gui)?;
            rack_panel::update(&gui)?;
        }
        Ok(())
    }

    fn on_became_invisible(&mut self, _window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        rack_panel::out_of_view();
        console_panel::out_of_view()?;
        Ok(())
    }

    fn on_closed(&mut self, _window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        rack_panel::out_of_view();
        console_panel::out_of_view()?;
        self.deck.detach()?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/mixer.rs"]
mod tests;
