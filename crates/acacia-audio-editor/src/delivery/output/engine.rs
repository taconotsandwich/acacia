//! The rows on the engine. An engine with no output opens them as a game would,
//! so what the panel lets through is what the engine takes.

use acacia_app::App;
use acacia_audio::config::{BusConfig, SecondaryOutputRow};
use acacia_audio::{
    AudioBackend, AudioConfig, AudioMixer, AudioPlugin, AudioState, SecondaryOutputConfig,
};
use acacia_loader::AssetLoaderPlugin;

/// An engine with the file's buses. What a bus does to the sound stays out, as
/// no row reads it and it can name what the stage has not loaded.
pub(super) fn stage(config: &AudioConfig) -> App {
    let buses = config.buses.iter().cloned().map(|bus| BusConfig {
        vca: None,
        effects: Vec::new(),
        sidechain: None,
        ..bus
    });
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(AudioConfig {
        sample_rate: config.sample_rate,
        buffer_size: config.buffer_size,
        buses: buses.collect(),
        ..AudioConfig::default()
    });
    app.add_plugin(AudioPlugin::without_output());
    app
}

/// Open every row, and say which one the engine refused and why.
pub(super) fn open_rows(app: &App, config: &AudioConfig) -> Result<(), String> {
    check_order(config)?;
    if config.audio_objects.len() > 1 {
        return Err(format!(
            "The engine takes one audio objects row, and the file has {}.",
            config.audio_objects.len()
        ));
    }
    let resources = app.world.resources();
    let mut state = resources
        .borrow_mut::<AudioState>()
        .ok_or("The engine has no audio state.")?;
    let mut mixer = resources
        .borrow_mut::<AudioMixer>()
        .ok_or("The engine has no mixer.")?;
    for row in &config.secondary_outputs {
        secondary_config(row)
            .and_then(|output| {
                state
                    .open_secondary_output(&mut mixer, &output)
                    .map_err(|error| error.to_string())
            })
            .map_err(|error| format!("Secondary output '{}': {error}", row.name))?;
    }
    for row in &config.audio_objects {
        state
            .set_audio_objects(&mixer, row)
            .map_err(|error| format!("Audio objects on '{}': {error}", row.bus))?;
    }
    for row in &config.haptic_buses {
        state
            .start_haptic_bus(
                &mut mixer,
                &row.bus,
                row.device,
                row.low_gain,
                row.high_gain,
                &row.envelope,
            )
            .map_err(|error| format!("Haptic bus '{}': {error}", row.bus))?;
    }
    Ok(())
}

fn check_order(config: &AudioConfig) -> Result<(), String> {
    config
        .ambisonic_order
        .validate()
        .map_err(|error| format!("Ambisonic order: {error}"))
}

/// What the engine's API takes for a row: blank is the default device or backend.
pub(super) fn secondary_config(row: &SecondaryOutputRow) -> Result<SecondaryOutputConfig, String> {
    let backend = match row.backend.as_str() {
        "" => None,
        id => Some(
            AudioBackend::ALL
                .into_iter()
                .find(|backend| backend.id() == id)
                .ok_or_else(|| format!("'{id}' is not an audio backend."))?,
        ),
    };
    Ok(SecondaryOutputConfig {
        name: row.name.clone(),
        bus: row.bus.clone(),
        device: (!row.device.is_empty()).then(|| row.device.clone()),
        backend,
        volume_db: row.volume_db,
    })
}

/// Whether the engine takes every row of the file. A file with none needs no
/// engine.
pub(super) fn check_rows(config: &AudioConfig) -> Result<(), String> {
    if config.secondary_outputs.is_empty()
        && config.audio_objects.is_empty()
        && config.haptic_buses.is_empty()
    {
        return check_order(config);
    }
    open_rows(&stage(config), config)
}
