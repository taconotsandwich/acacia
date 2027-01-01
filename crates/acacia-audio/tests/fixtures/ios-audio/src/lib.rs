use acacia_audio::engine::AudioClipInternal;
use acacia_audio::engine::AudioClockInternal as _;
use acacia_app::App;
use acacia_audio::{
    AudioBackend, AudioClip, AudioClock, AudioInput, AudioInputOptions, AudioInputSession, AudioMixerSettings,
    AudioPlayOptions, AudioPlugin, Audio, engine::AudioState, AudioVoiceId,
};
use acacia_loader::AssetLoaderPlugin;

mod wait;

mod devices;

pub struct Probe {
    app: App,
    backend: AudioBackend,
    voice: AudioVoiceId,
    input: AudioInputSession,
    secondary: Option<AudioInputSession>,
    read_source_frame: u64,
}

fn processing_status(input: &AudioInputSession) -> i32 {
    let Some(status) = input.processing_status() else {
        return -1;
    };
    status.echo_cancellation as i32
        | (status.noise_suppression as i32) << 8
        | (status.automatic_gain_control as i32) << 16
}

#[no_mangle]
pub unsafe extern "C" fn audio_probe_processing_status(probe: *mut Probe, secondary: i32) -> i32 {
    let probe = unsafe { &*probe };
    if secondary == 0 {
        processing_status(&probe.input)
    } else {
        probe.secondary.as_ref().map_or(-1, processing_status)
    }
}

#[no_mangle]
pub unsafe extern "C" fn audio_probe_voice_processing(
    probe: *mut Probe,
    echo: i32,
    noise: i32,
    gain: i32,
    keep: i32,
) -> i32 {
    use acacia_audio::{AudioInputProcessingMode as Mode, AudioInputProcessingOptions};
    let mode = |value| match value {
        1 => Mode::Preferred,
        2 => Mode::Required,
        3 => Mode::RequireDisabled,
        _ => Mode::Disabled,
    };
    let probe = unsafe { &mut *probe };
    let clock = AudioClock::from_dsp(probe.app.world.resource::<AudioClock>().dsp().clone());
    let memory = acacia_audio::engine::AudioState::of(&probe.app.world.resource::<acacia_audio::Audio>()).memory();
    match probe.app.world.resource_mut::<AudioInput>().open(
        &AudioInputOptions {
            processing: AudioInputProcessingOptions {
                echo_cancellation: mode(echo),
                noise_suppression: mode(noise),
                automatic_gain_control: mode(gain),
            },
            ..Default::default()
        },
        &clock,
        &memory,
    ) {
        Ok(input) => {
            let status = processing_status(&input);
            if keep != 0 {
                probe.secondary = Some(input);
            }
            status
        }
        Err(error) => {
            eprintln!("voice processing request: {error}");
            -1
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn audio_probe_processing(probe: *mut Probe, mode: i32) -> i32 {
    use acacia_audio::{AudioInputProcessingMode as Mode, AudioInputProcessingOptions};
    let probe = unsafe { &mut *probe };
    if mode < 0 {
        let capabilities = AudioInput::processing_capabilities().unwrap();
        return i32::from(capabilities.echo_cancellation) << 8
            | probe.input.processing_status().unwrap().echo_cancellation as i32;
    }
    let clock = AudioClock::from_dsp(probe.app.world.resource::<AudioClock>().dsp().clone());
    let memory = acacia_audio::engine::AudioState::of(&probe.app.world.resource::<acacia_audio::Audio>()).memory();
    let mode = match mode {
        1 => Mode::Preferred,
        2 => Mode::Required,
        3 => Mode::RequireDisabled,
        _ => Mode::Disabled,
    };
    match probe.app.world.resource_mut::<AudioInput>().open(
        &AudioInputOptions {
            processing: AudioInputProcessingOptions {
                echo_cancellation: mode,
                ..Default::default()
            },
            ..Default::default()
        },
        &clock,
        &memory,
    ) {
        Ok(input) => {
            let status = input.processing_status().unwrap().echo_cancellation as i32;
            probe.secondary = Some(input);
            status
        }
        Err(error) => {
            eprintln!("processing request: {error}");
            -1
        }
    }
}

#[no_mangle]
pub extern "C" fn audio_probe_create() -> *mut Probe {
    let backend = match std::env::var("ACACIA_AUDIO_PROBE_BACKEND").as_deref() {
        Ok("phase") => AudioBackend::Phase,
        Ok("coreaudio") | Err(std::env::VarError::NotPresent) => AudioBackend::CoreAudio,
        value => {
            eprintln!("FAIL unknown iOS probe backend: {value:?}");
            return std::ptr::null_mut();
        }
    };
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(AudioMixerSettings {
        output_backend: Some(backend),
        ..Default::default()
    });
    app.add_plugin(AudioPlugin);
    {
        let state_audio = app.world.resource::<Audio>();
        let output = AudioState::of(&state_audio).output_format();
        eprintln!("Requested backend: {backend:?}; output format: {output:?}");
        if !output.is_some_and(|format| format.backend == backend) {
            eprintln!("FAIL requested iOS output backend did not open");
            return std::ptr::null_mut();
        }
    }
    let clip = AudioClip::buffered(vec![0.0; 48_000].into(), 48_000, 1, 48_000, 1.0);
    let voice = AudioState::of_mut(&mut app
        .world.resource_mut::<Audio>())
        .play(
            &clip,
            &AudioPlayOptions {
                looping: true,
                ..Default::default()
            },
        )
        .unwrap();
    let clock = AudioClock::from_dsp(app.world.resource::<AudioClock>().dsp().clone());
    let memory = acacia_audio::engine::AudioState::of(&app.world.resource::<acacia_audio::Audio>()).memory();
    let input = match app
        .world
        .resource_mut::<AudioInput>()
        .open(&AudioInputOptions::default(), &clock, &memory)
    {
        Ok(input) => input,
        Err(error) => {
            eprintln!("FAIL iOS capture: {error}");
            return std::ptr::null_mut();
        }
    };
    eprintln!("Capture format: {:?}", input.format());
    Box::into_raw(Box::new(Probe {
        app,
        backend,
        voice,
        input,
        secondary: None,
        read_source_frame: 0,
    }))
}

#[no_mangle]
pub unsafe extern "C" fn audio_probe_secondary(probe: *mut Probe, rate: i32) -> i32 {
    let probe = unsafe { &mut *probe };
    if rate == 0 {
        probe.secondary.take();
        return 0;
    }
    if rate > 0 {
        let clock = AudioClock::from_dsp(probe.app.world.resource::<AudioClock>().dsp().clone());
        let memory = acacia_audio::engine::AudioState::of(&probe.app.world.resource::<acacia_audio::Audio>()).memory();
        match probe.app.world.resource_mut::<AudioInput>().open(
            &AudioInputOptions {
                sample_rate: Some(rate as u32),
                channels: 1,
                ..Default::default()
            },
            &clock,
            &memory,
        ) {
            Ok(input) => {
                probe.secondary = Some(input);
                return 0;
            }
            Err(error) => {
                eprintln!("secondary capture: {error}");
                return -1;
            }
        }
    }
    let Some(input) = &mut probe.secondary else {
        return -1;
    };
    match input.read(&mut [0.0; 512]) {
        Ok(read) => read.frames as i32,
        Err(error) => {
            eprintln!("secondary read: {error}");
            -1
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn audio_probe_switch(probe: *mut Probe) -> i32 {
    let probe = unsafe { &mut *probe };
    if let Err(error) = AudioState::of_mut(&mut probe
        .app
        .world.resource_mut::<Audio>())
        .switch_output_device(None, Some(probe.backend))
    {
        eprintln!("output replacement: {error}");
        return -1;
    }
    probe.app.update();
    if let Some(error) = AudioState::of(&probe.app.world.resource::<Audio>()).output_error() {
        eprintln!("output replacement: {error}");
        return -1;
    }
    let state_audio = probe.app.world.resource::<Audio>();
    let state = AudioState::of(&state_audio);
    let output = state.output_format();
    eprintln!("Replacement output format: {output:?}");
    if !output.is_some_and(|format| format.backend == probe.backend) {
        eprintln!("FAIL output replacement changed the requested backend");
        return -1;
    }
    0
}

/// # Safety
/// Every function below receives the live, exclusively held handle returned by create.
#[no_mangle]
pub unsafe extern "C" fn audio_probe_state(probe: *mut Probe) -> u32 {
    AudioState::of(&unsafe { &*probe }.app.world.resource::<Audio>()).session_state() as u32
}

#[no_mangle]
pub unsafe extern "C" fn audio_probe_samples(probe: *mut Probe) -> u64 {
    unsafe { &*probe }
        .app
        .world
        .resource::<AudioClock>()
        .dsp()
        .current_samples()
}

#[no_mangle]
pub unsafe extern "C" fn audio_probe_paused(probe: *mut Probe, value: i32) -> i32 {
    let mut audio = unsafe { &mut *probe }.app.world.resource_mut::<Audio>();
    let state = AudioState::of_mut(&mut audio);
    if value >= 0 {
        state.set_paused(value != 0).unwrap();
    }
    i32::from(state.paused())
}

#[no_mangle]
pub unsafe extern "C" fn audio_probe_resume(probe: *mut Probe) -> i32 {
    let state_audio = unsafe { &*probe }.app.world.resource::<Audio>();
    let state = AudioState::of(&state_audio);
    match state.resume_session() {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("session resume: {error}");
            -1
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn audio_probe_read(probe: *mut Probe) -> i32 {
    let probe = unsafe { &mut *probe };
    let mut samples = [0.0; 512];
    match probe.input.read(&mut samples) {
        Ok(read) => {
            probe.read_source_frame = read.source_frame;
            read.frames as i32 | if read.discontinuous { 1 << 24 } else { 0 }
        }
        Err(error) => {
            eprintln!("capture read: {error}");
            -1
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn audio_probe_captured(probe: *mut Probe) -> u64 {
    let input = &unsafe { &*probe }.input;
    input.position().captured + input.diagnostics().overflow_frames
}

#[no_mangle]
pub unsafe extern "C" fn audio_probe_read_source_frame(probe: *mut Probe) -> u64 {
    unsafe { &*probe }.read_source_frame
}

#[no_mangle]
pub unsafe extern "C" fn audio_probe_update(probe: *mut Probe) {
    unsafe { &mut *probe }.app.update();
}

#[no_mangle]
pub unsafe extern "C" fn audio_probe_alive(probe: *mut Probe) -> i32 {
    let probe = unsafe { &*probe };
    let state_audio = probe.app.world.resource::<Audio>();
    let state = AudioState::of(&state_audio);
    let Some(format) = state.output_format() else {
        return 0;
    };
    if format.backend != probe.backend {
        eprintln!(
            "FAIL recovery changed output backend: expected {:?}, got {:?}",
            probe.backend, format.backend
        );
        return 0;
    }
    i32::from(state.voice_state(probe.voice) == acacia_audio::AudioPlaybackState::Playing)
}

#[no_mangle]
pub unsafe extern "C" fn audio_probe_destroy(probe: *mut Probe) {
    drop(unsafe { Box::from_raw(probe) });
}
