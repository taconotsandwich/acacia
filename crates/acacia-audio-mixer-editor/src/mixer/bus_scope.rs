//! `ZoneNameScopeProvider` registration for project mixer bus names (`"audio.bus"`).

use std::path::Path;

use acacia_audio_session_editor::document::MIXER_SETTINGS_PATH;
use acacia_bindgen::audio_bus_gen::load_audio_bus_config;
use acacia_zone_editor::name_scope::{ZoneNameChoice, ZoneNameScopeProvider};

/// Zone name-reference scope identifier matching `AudioReverbSend::bus`.
pub const AUDIO_BUS_SCOPE: &str = "audio.bus";

/// Registers authored project mixer bus names under the `"audio.bus"` scope.
pub const AUDIO_BUS_NAME_SCOPE: ZoneNameScopeProvider = ZoneNameScopeProvider {
    package: "acacia-audio",
    scope: AUDIO_BUS_SCOPE,
    choices: project_audio_bus_choices,
};

/// Enumerates authored project mixer buses for `project_root` (always including `"Master"`).
pub fn project_audio_bus_choices(project_root: &Path) -> Vec<ZoneNameChoice> {
    let config_path = project_root.join(MIXER_SETTINGS_PATH);
    if !config_path.is_file() {
        return default_master_choice();
    }
    let Ok(entries) = load_audio_bus_config(&config_path) else {
        return default_master_choice();
    };
    entries
        .into_iter()
        .map(|entry| {
            let detail = if entry.id == 0 {
                "bus 0 (root mixer bus)".to_string()
            } else {
                format!("bus {}", entry.id)
            };
            ZoneNameChoice::new(entry.name.clone(), entry.name).with_detail(detail)
        })
        .collect()
}

fn default_master_choice() -> Vec<ZoneNameChoice> {
    vec![ZoneNameChoice::new("Master", "Master").with_detail("bus 0 (root mixer bus)")]
}
