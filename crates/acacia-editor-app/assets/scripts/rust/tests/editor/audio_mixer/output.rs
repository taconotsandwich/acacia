//! The output page against an injected backend: a device that will not open
//! never reaches the file, and one that recovers writes it as one undo step.

use std::sync::{Arc, Mutex};

use acacia_audio_editor::audio::{
    AudioBackend, AudioConfig, AudioDeviceInfo, AudioDeviceKind, AudioOutputFormat,
    AudioStreamBuffering,
};
use acacia_audio_editor::mixer::{OutputHost, set_output_host};

use super::{DIAGNOSTICS, MIXER_PATH, UNDO, click, disk, mixer_editor, show_panel, type_into};
use crate::managed_session_turn;

const ACTUAL: &str = "mixer-output-actual";
const BUFFERING: &str = "mixer-output-buffering";
const DEVICES: &str = "mixer-output-devices";
const DEVICE: &str = "mixer-output-device";
const ERROR: &str = "mixer-output-error";
const REQUESTED: &str = "mixer-output-requested";
const RESTART: &str = "mixer-output-restart";
const TEST: &str = "mixer-output-test";
const APPLY: &str = "mixer-output-apply";

/// A backend whose headset fails until it is plugged in.
#[derive(Default)]
struct Backend {
    plugged_in: Mutex<bool>,
}

impl OutputHost for Backend {
    fn devices(&self) -> Result<Vec<AudioDeviceInfo>, String> {
        Ok(vec![AudioDeviceInfo {
            id: "coreaudio:speakers".to_string(),
            backend: AudioBackend::CoreAudio,
            name: "Speakers".to_string(),
            kind: AudioDeviceKind::Output,
            is_default: true,
            channels: Some(2),
            sample_rate: Some(48_000),
        }])
    }

    fn open(&self, config: &AudioConfig) -> Result<AudioOutputFormat, String> {
        if !*self.plugged_in.lock().unwrap() {
            return Err("the headset is unplugged".to_string());
        }
        Ok(AudioOutputFormat {
            buffering: AudioStreamBuffering {
                callback_frames: Some(480),
                ..AudioStreamBuffering::default()
            },
            backend: AudioBackend::CoreAudio,
            device_id: config.output_device.clone().unwrap_or_default(),
            device_name: "Headset".to_string(),
            sample_rate: 44_100,
            channels: 2,
        })
    }
}

#[test]
fn a_rejected_output_keeps_the_working_file_and_a_recovered_one_writes_it() {
    let _turn = managed_session_turn();
    let mut editor = mixer_editor();
    let backend = Arc::new(Backend::default());
    let host: Arc<dyn OutputHost> = backend.clone();
    editor
        .thread
        .handle()
        .with_services(move |_| set_output_host(host))
        .unwrap();
    show_panel(&mut editor, REQUESTED);
    let working = disk(&editor, MIXER_PATH);

    editor.settle("the devices show", |editor| {
        editor
            .shown(DEVICES)
            .contains("Speakers (default) [coreaudio:speakers]")
    });
    assert!(editor.shown(RESTART).contains("sample rate"));
    assert!(editor.shown(REQUESTED).contains("the default device"));
    assert_eq!(editor.shown(ACTUAL), "Actual: not tried yet");

    type_into(&mut editor, DEVICE, "coreaudio:headset");
    click(&mut editor, APPLY);
    editor.settle("an untested output is refused", |editor| {
        editor.shown(DIAGNOSTICS).contains("Test this output")
    });
    assert_eq!(disk(&editor, MIXER_PATH), working);
    assert!(
        editor
            .shown(DEVICES)
            .contains("Unavailable: coreaudio:headset")
    );

    click(&mut editor, TEST);
    editor.settle("the failure shows", |editor| {
        editor.shown(ERROR).contains("the headset is unplugged")
    });
    assert_eq!(editor.shown(ACTUAL), "Actual: nothing opened");
    click(&mut editor, APPLY);
    editor.settle("a failed output is refused", |editor| {
        editor.shown(DIAGNOSTICS).contains("did not open")
    });
    assert_eq!(disk(&editor, MIXER_PATH), working);

    *backend.plugged_in.lock().unwrap() = true;
    click(&mut editor, TEST);
    editor.settle("the recovered output shows", |editor| {
        editor.shown(ACTUAL).contains("Headset") && editor.shown(ERROR).is_empty()
    });
    assert!(editor.shown(ACTUAL).contains("44100 Hz"));
    assert!(editor.shown(BUFFERING).contains("480 frames a callback"));
    assert!(editor.shown(REQUESTED).contains("coreaudio:headset"));
    click(&mut editor, APPLY);
    editor.settle("the output is written", |editor| {
        disk(editor, MIXER_PATH).contains("output_device = \"coreaudio:headset\"")
    });
    editor.settle("the page follows the file", |editor| {
        editor.shown(REQUESTED).contains("coreaudio:headset") && editor.shown(ERROR).is_empty()
    });

    click(&mut editor, UNDO);
    editor.settle("undo restores the working output", |editor| {
        disk(editor, MIXER_PATH) == working
    });
    editor.settle("the page follows the undo", |editor| {
        editor.shown(REQUESTED).contains("the default device")
    });
    editor.stop();
}
