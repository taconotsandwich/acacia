use acacia_app::{App, MinimalPlugins};
use acacia_ui_api::audio_cue::UIAudioCuePlayer;

use super::*;

#[test]
fn omitting_audio_package_from_runtime_config_leaves_ui_cue_port_unwired() {
    let config = RuntimeConfig {
        engine_packages: ["acacia-core", "acacia-input", "acacia-window", "acacia-ui"]
            .map(str::to_owned)
            .to_vec(),
        ..RuntimeConfig::default()
    };
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    add_platform_tail_plugins(&mut app, &config);
    assert!(!app.world.resource::<UIAudioCuePlayer>().has_port());
}
