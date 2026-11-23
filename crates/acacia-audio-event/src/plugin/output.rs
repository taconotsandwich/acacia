//! Moving the process output to another device while the clock keeps
//! counting.

use super::*;
use acacia_audio_core::AudioError;
use acacia_audio_device::AudioNotice;
use acacia_audio_device::state::output::objects::AudioStateInternal as _;
use acacia_audio_device::state::output::secondary::AudioStateInternal as _;
use acacia_audio_device::state::output::validate_device_request;
use acacia_audio_mixer::backend::AudioBackend;
use acacia_ecs::{Command, Commands, ResMut, World};

/// Move the output to `device`, an `AudioDeviceInfo::id`, or to the host
/// default. Live voices, taps, effects, mixer settings and the clock survive
/// a device change. Replacement formats are converted from the fixed mixer
/// format. When the device cannot open, the previous
/// output keeps running and the error names the one that failed; without a previous device there
/// is no output until the next request. `AudioState::output_error` keeps
/// the error.
/// Browser requests complete asynchronously and report their result through
/// output notices; returning `Ok` means the request was accepted.
pub fn switch_audio_output_device(
    world: &mut World,
    device: Option<&str>,
    backend: Option<AudioBackend>,
) -> Result<(), AudioError> {
    let result = switch_output(world, device, backend);
    if let Some(state) = world.get_resource_mut::<AudioState>() {
        state.set_output_error(result.as_ref().err().map(ToString::to_string));
    }
    result
}

#[cfg(target_arch = "wasm32")]
fn switch_output(
    world: &mut World,
    device: Option<&str>,
    backend: Option<AudioBackend>,
) -> Result<(), AudioError> {
    validate_device_request(device, backend)?;
    let state = world
        .get_resource::<AudioState>()
        .ok_or_else(|| AudioError::Device("audio is not installed".into()))?;
    let (control, generation) = state
        .runtime_lifecycle()
        .ok_or_else(|| AudioError::Device("audio has no output runtime".into()))?;
    if !state.output_device_selection_supported() {
        return Err(acacia_audio_device::state::output::web_error());
    }
    let name = device
        .and_then(|id| {
            world
                .get_resource::<acacia_audio_device::AudioDevices>()?
                .find(acacia_audio_device::AudioDeviceKind::Output, id)
        })
        .map(|entry| entry.name)
        .unwrap_or_else(|| device.unwrap_or("Default audio output").to_owned());
    if let Some(runtime) = world.get_resource::<ApplicationAudioRuntime>() {
        runtime
            .output
            .as_ref()
            .ok_or_else(|| AudioError::Device("audio output owner stopped".into()))?
            .select_device(generation, device.map(str::to_owned), name)
            .map_err(AudioError::Device)
    } else {
        process::select_web_output(&control, generation, device.map(str::to_owned), name)
            .map_err(AudioError::Device)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn switch_output(
    world: &mut World,
    device: Option<&str>,
    backend: Option<AudioBackend>,
) -> Result<(), AudioError> {
    validate_device_request(device, backend)?;
    let (control, generation, mut config, clock, previous) = {
        let Some(state) = world.get_resource::<AudioState>() else {
            return Err(AudioError::Device("audio is not installed".into()));
        };
        let Some((control, generation)) = state.runtime_lifecycle() else {
            return Err(AudioError::Device("audio has no output runtime".into()));
        };
        let previous = state.output_format().cloned();
        if let (Some(requested), Some(current)) = (device, &previous)
            && requested == current.device_id
            && state.runtime_config().output_device.as_deref() == Some(requested)
            && backend.is_none_or(|backend| backend == current.backend)
            && !acacia_audio_device::audio_has_error()
        {
            return Ok(());
        }
        let config = state.runtime_config().clone();
        (control, generation, config, state.clock_handle(), previous)
    };
    config.output_device = device.map(str::to_owned);
    config.output_backend = backend;
    let application_result = world
        .get_resource::<ApplicationAudioRuntime>()
        .map(|runtime| {
            runtime
                .output
                .as_ref()
                .ok_or_else(|| AudioError::Device("audio output owner stopped".into()))?
                .switch_device(&config)
                .map_err(AudioError::Device)
        });
    if let Some(result) = application_result {
        let format = result?;
        world
            .resource_mut::<ApplicationAudioRuntime>()
            .recovery
            .get_mut()
            .expect("audio recovery")
            .reset();
        let state = world.resource_mut::<AudioState>();
        state.set_output_device(config.output_device, format.backend);
        state.set_output_format(Some(format));
        state.finish_output_mode(acacia_audio_mixer::AudioOutputMode::Realtime, true);
        return Ok(());
    }
    let existing = process::has_runtime(&control, generation);
    config.output_device = device.map(str::to_owned);
    config.output_backend = backend;
    config.output_mode = acacia_audio_mixer::AudioOutputMode::Realtime;
    let opened = process::reopen_output(&control, generation, &config, Arc::clone(&clock));
    let (handles, requested_error) = match opened {
        Ok(handles) => (handles, None),
        Err(error) => {
            if existing {
                let current = process::current_output(&control, generation);
                if let Some(state) = world.get_resource_mut::<AudioState>() {
                    if let Some(current) = current {
                        state.set_output_device(current.device, current.format.backend);
                        state.set_output_format(Some(current.format));
                    } else {
                        state.set_output_format(None);
                    }
                }
                return Err(AudioError::Device(error));
            }
            let fallback = previous
                .as_ref()
                .map(|format| format.device_id.as_str())
                .filter(|id| !id.is_empty() && Some(*id) != device);
            let Some(fallback) = fallback else {
                return fail(world, error);
            };
            config.output_device = Some(fallback.to_owned());
            config.output_backend = previous.as_ref().map(|format| format.backend);
            match process::reopen_output(&control, generation, &config, clock) {
                Ok(handles) => (handles, Some(error)),
                Err(fallback_error) => {
                    return fail(
                        world,
                        format!("{error}; the previous output failed too: {fallback_error}"),
                    );
                }
            }
        }
    };
    if handles.runtime_control.is_same_runtime(&control) && handles.generation == generation {
        if let Some(state) = world.get_resource_mut::<AudioState>() {
            if let Some(format) = &handles.output {
                state.set_output_device(config.output_device, format.backend);
            }
            state.set_output_format(handles.output);
            state.set_output_error(None);
        }
    } else {
        stop_active_audio_voices(world);
        install(world, handles);
    }
    match requested_error {
        None => Ok(()),
        Some(error) => Err(AudioError::Device(error)),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn fail(world: &mut World, error: String) -> Result<(), AudioError> {
    if let Some(state) = world.get_resource_mut::<AudioState>() {
        state.set_output_format(None);
    }
    Err(AudioError::Device(error))
}

/// Put the reopened runtime behind the state, the lifecycle guard, and the
/// mixer controls; the clock is the one the state already holds.
#[cfg(not(target_arch = "wasm32"))]
fn install(world: &mut World, handles: AudioRuntimeHandles) {
    let effective_config = handles.effective_config.clone();
    if let Some(state) = world.get_resource_mut::<AudioState>() {
        state.replace_runtime(
            handles.command_tx,
            Arc::clone(&handles.clock),
            handles.diagnostics,
            handles.reclaim_rx,
            handles.runtime_control.clone(),
            handles.generation,
            true,
            &effective_config,
        );
        state.set_output_format(handles.output);
        state.set_output_error(handles.output_error);
    }
    if let Some(lifecycle) = world.get_resource_mut::<ProcessAudioRuntimeLifecycle>() {
        lifecycle.control = handles.runtime_control;
        lifecycle.generation = handles.generation;
    } else {
        world.insert_resource(ProcessAudioRuntimeLifecycle {
            control: handles.runtime_control,
            generation: handles.generation,
        });
    }
    refresh_audio_mixer_state_with_config(world, &effective_config);
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    {
        spatial_systems::clear_source_instances(world);
        if let Some(cache) =
            world.get_resource_mut::<acacia_audio_device::state::AudioSourceVelocityCache>()
        {
            cache.voice_updates_internal().clear();
        }
    }
}

/// Apply the request `AudioState::switch_output_device` queued, before the
/// frame's update.
pub(crate) fn audio_output_switch(
    state: Option<ResMut<'_, AudioState>>,
    mut commands: Commands<'_>,
) {
    if let Some(mut state) = state {
        #[cfg(target_arch = "wasm32")]
        commands.add(PollWebSelection);
        if let Some(mode) = state.requested_output_mode() {
            commands.add(super::output_mode::SwitchOutputMode(mode));
        } else if let Some(request) = state.take_output_request() {
            commands.add(SwitchOutputDevice(request));
        } else {
            commands.add(PollOutputRoute);
            #[cfg(not(target_arch = "wasm32"))]
            commands.add(super::recovery::PollOutputRecovery);
        }
    }
}

struct PollOutputRoute;

impl Command for PollOutputRoute {
    fn apply(self: Box<Self>, world: &mut World) {
        let changed = world
            .get_resource::<AudioState>()
            .filter(|state| {
                !acacia_audio_device::session::Session::for_clock(&state.clock_handle()).suspended()
            })
            .and_then(|state| state.output_access().ok())
            .is_some_and(|output| output.take_route_change());
        if changed {
            #[cfg(not(target_arch = "wasm32"))]
            refresh_output_route(world);
            world.send_event(AudioNotice::OutputDeviceChanged);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn refresh_output_route(world: &mut World) {
    let format = if let Some(runtime) = world.get_resource::<ApplicationAudioRuntime>() {
        let route = runtime
            .output
            .as_ref()
            .and_then(OutputLifetime::current_route);
        route.and_then(|route| {
            let mut format = world.get_resource::<AudioState>()?.output_format()?.clone();
            format.device_id = route.id;
            format.device_name = route.name;
            format.buffering = route.buffering;
            Some(format)
        })
    } else {
        world
            .get_resource::<AudioState>()
            .and_then(|state| state.runtime_lifecycle())
            .and_then(|(control, generation)| process::refresh_output_route(&control, generation))
    };
    if let Some(format) = format {
        world
            .resource_mut::<AudioState>()
            .set_output_format(Some(format));
    }
}

struct SwitchOutputDevice(acacia_audio_device::state::output::OutputRequest);

impl Command for SwitchOutputDevice {
    fn apply(self: Box<Self>, world: &mut World) {
        match switch_audio_output_device(world, self.0.device.as_deref(), self.0.backend) {
            Ok(()) => {
                #[cfg(not(target_arch = "wasm32"))]
                world.send_event(AudioNotice::OutputDeviceChanged);
            }
            Err(_) => {
                world.send_event(AudioNotice::OutputDeviceFailed);
            }
        };
    }
}

#[cfg(target_arch = "wasm32")]
struct PollWebSelection;

#[cfg(target_arch = "wasm32")]
impl Command for PollWebSelection {
    fn apply(self: Box<Self>, world: &mut World) {
        let Some((control, generation)) = world
            .get_resource::<AudioState>()
            .and_then(|state| state.runtime_lifecycle())
        else {
            return;
        };
        let completion = if let Some(runtime) = world.get_resource::<ApplicationAudioRuntime>() {
            runtime
                .output
                .as_ref()
                .and_then(OutputLifetime::take_selection)
        } else {
            process::poll_web_selection(&control, generation)
        };
        let Some(completion) = completion else {
            return;
        };
        let state = world.resource_mut::<AudioState>();
        state.set_output_format(completion.format);
        state.set_output_device(completion.device, AudioBackend::WebAudio);
        if completion.generation == generation {
            let notice = if completion.error.is_some() {
                AudioNotice::OutputDeviceFailed
            } else {
                AudioNotice::OutputDeviceChanged
            };
            state.set_output_error(completion.error);
            world.send_event(notice);
        }
    }
}

pub(super) fn install_output(app: &mut App) {
    app.add_system(acacia_ecs::Phase::LateUpdate, audio_secondary_outputs);
    app.add_system(acacia_ecs::Phase::LateUpdate, audio_object_ranking);
}

fn audio_secondary_outputs(state: Option<acacia_ecs::ResMut<'_, AudioState>>) {
    if let Some(mut state) = state {
        state.service_secondary_outputs();
    }
}

fn audio_object_ranking(state: Option<acacia_ecs::ResMut<'_, AudioState>>) {
    if let Some(mut state) = state {
        state.service_audio_objects();
    }
}

#[cfg(test)]
#[path = "../tests/plugin/output.rs"]
pub(crate) mod tests;
