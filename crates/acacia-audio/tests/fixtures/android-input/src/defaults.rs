use acacia_app::App;
use acacia_audio::{
    AudioClock, AudioConfig, AudioDevices, AudioInput, AudioInputOptions, AudioPlugin, AudioState,
};

pub(super) fn check(env: &mut jni::Env<'_>) -> Result<String, String> {
    let devices = AudioDevices::new();
    devices.refresh().map_err(|error| error.to_string())?;
    let input = devices
        .default_input()
        .ok_or("default input missing from enumeration")?;
    let output = devices
        .default_output()
        .ok_or("default output missing from enumeration")?;
    if devices
        .inputs()
        .iter()
        .filter(|device| device.is_default)
        .count()
        != 1
        || devices
            .outputs()
            .iter()
            .filter(|device| device.is_default)
            .count()
            != 1
    {
        return Err("default direction is duplicated".into());
    }
    let mut app = App::new();
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_resource(AudioConfig {
        output_device: Some(output.id.clone()),
        ..Default::default()
    });
    app.add_plugin(AudioPlugin);
    crate::wait::wait_until("default output did not open", None, || {
        app.update();
        app.world
            .resource::<AudioState>()
            .output_format()
            .is_some()
            .then_some(())
    })?;
    let state = app.world.resource::<AudioState>();
    let format = state.output_format().ok_or_else(|| {
        state
            .output_error()
            .unwrap_or("default output did not open")
            .to_owned()
    })?;
    if format.device_id != output.id {
        return Err(format!("output identity changed: {format:?}"));
    }
    drop(state);
    let clock = AudioClock(app.world.resource::<AudioClock>().0.clone());
    let memory = app.world.resource::<acacia_audio::AudioState>().memory();
    let mut capture = app
        .world
        .resource_mut::<AudioInput>()
        .open(
            &AudioInputOptions {
                device: Some(input.id.clone()),
                ..Default::default()
            },
            &clock,
            &memory,
        )
        .map_err(|error| error.to_string())?;
    let frames = super::read_audio(&mut capture)?;
    require_clock_advance(&clock)?;
    super::focus::check(
        env,
        &clock,
        app.world.resource_mut::<AudioInput>(),
        &mut capture,
    )?;
    require_clock_advance(&clock)?;
    drop(capture);
    Ok(format!(
        "defaults input={} output={}; explicit input captured {frames} frames and explicit output clock advanced before and after focus recovery",
        input.id, output.id
    ))
}

fn require_clock_advance(clock: &AudioClock) -> Result<(), String> {
    let before = clock.0.current_samples();
    crate::wait::wait_until("selected default output did not advance", None, || {
        (clock.0.current_samples() > before).then_some(())
    })
}
