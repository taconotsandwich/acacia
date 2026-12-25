use super::*;
use acacia_audio_core::AudioError;
use acacia_audio_device::notices::{AudioOutputDeviceChanged, AudioOutputDeviceFailed};
use acacia_audio_mixer::AudioOutputMode;
use acacia_ecs::{Command, World};

/// Apply an output-mode request. `false` means the browser worker or callback
/// is still handing ownership back; the plugin retries on the next frame.
pub fn switch_audio_output_mode(world: &mut World, mode: AudioOutputMode) -> Result<bool, AudioError> {
    let (control, generation, config, current, format) = {
        let audio = world
            .get_resource::<Audio>()
            .ok_or_else(|| AudioError::Device("audio is not installed".into()))?;
        let state = AudioState::of(&audio);
        let (control, generation) = state
            .runtime_lifecycle()
            .ok_or_else(|| AudioError::Device("audio has no output runtime".into()))?;
        (
            control,
            generation,
            state.runtime_config().clone(),
            state.output_mode(),
            state.output_format().cloned(),
        )
    };
    let result = if current == Some(mode) {
        if mode == AudioOutputMode::Realtime
            && let Some(access) = control.output_access()
        {
            access.cancel_manual_request();
        }
        Ok(Some(acacia_audio_io::output::OutputModeChange { format }))
    } else if let Some(runtime) = world.get_resource::<ApplicationAudioRuntime>() {
        runtime
            .output
            .as_ref()
            .ok_or_else(|| "audio output owner stopped".to_owned())
            .and_then(|output| output.set_mode(mode, &config).map_err(|error| error.to_string()))
    } else {
        process::set_output_mode(&control, generation, mode, &config)
    };
    #[cfg(not(target_arch = "wasm32"))]
    if matches!(result, Ok(Some(_)))
        && let Some(mut runtime) = world.get_resource_mut::<ApplicationAudioRuntime>()
    {
        runtime.recovery.get_mut().expect("audio recovery").reset();
    }
    let mut audio = world.resource_mut::<Audio>();
    let state = AudioState::of_mut(&mut audio);
    match result {
        Ok(Some(change)) => {
            state.set_output_format(change.format);
            state.set_output_error(None);
            state.finish_output_mode(mode, true);
            Ok(true)
        }
        Ok(None) => {
            state.set_output_mode(mode)?;
            Ok(false)
        }
        Err(error) => {
            state.finish_output_mode(mode, false);
            state.set_output_error(Some(error.clone()));
            Err(AudioError::Device(error))
        }
    }
}

pub(super) struct SwitchOutputMode(pub(super) AudioOutputMode);

impl Command for SwitchOutputMode {
    fn apply(self: Box<Self>, world: &mut World) {
        match switch_audio_output_mode(world, self.0) {
            Ok(true) => world.send_event(AudioOutputDeviceChanged),
            Ok(false) => {}
            Err(_) => world.send_event(AudioOutputDeviceFailed),
        }
    }
}

#[cfg(test)]
#[path = "../tests/plugin/output_mode.rs"]
pub(crate) mod tests;
