use std::collections::VecDeque;
use std::sync::Mutex;

use acacia_audio::{
    AudioBackend, AudioDeviceInfo, AudioDeviceKind, AudioMixerSettings, AudioOutputFormat, AudioStreamBuffering,
};

use crate::mixer::OutputHostError;
use crate::mixer::output::{
    OutputChoice, OutputEntry, OutputHost, Trial, actual_text, buffering_text, devices_text, fallback_text,
    plan_output_settings, requested_text, try_output,
};
use acacia_audio_session_editor::catalog::load_mixer;
use acacia_audio_session_editor::document::FieldEdit;

const MIXER: &str = "type = \"acacia.audio.audiomixersettings\"\n\n[[buses]]\nname = \"Music\"\nid = 1\n";

/// A host that answers each open from a script and remembers what it was asked.
#[derive(Default)]
struct Scripted {
    opens: Mutex<VecDeque<Result<AudioOutputFormat, String>>>,
    asked: Mutex<Vec<AudioMixerSettings>>,
}

impl Scripted {
    fn answering(opens: impl IntoIterator<Item = Result<AudioOutputFormat, String>>) -> Self {
        Self {
            opens: Mutex::new(opens.into_iter().collect()),
            asked: Mutex::default(),
        }
    }

    fn asked(&self) -> usize {
        self.asked.lock().unwrap().len()
    }
}

impl OutputHost for Scripted {
    fn devices(&self) -> Result<Vec<AudioDeviceInfo>, OutputHostError> {
        Ok(devices())
    }

    fn open(&self, config: &AudioMixerSettings) -> Result<AudioOutputFormat, OutputHostError> {
        self.asked.lock().unwrap().push(config.clone());
        self.opens
            .lock()
            .unwrap()
            .pop_front()
            .unwrap()
            .map_err(OutputHostError::Scripted)
    }
}

fn devices() -> Vec<AudioDeviceInfo> {
    let device = |id: &str, name: &str, is_default| AudioDeviceInfo {
        id: id.to_string(),
        backend: AudioBackend::CoreAudio,
        name: name.to_string(),
        kind: AudioDeviceKind::Output,
        is_default,
        channels: Some(2),
        sample_rate: Some(48_000),
    };
    vec![
        device("coreaudio:speakers", "Speakers", true),
        device("coreaudio:headset", "Headset", false),
    ]
}

fn format(id: &str, name: &str) -> AudioOutputFormat {
    AudioOutputFormat {
        buffering: AudioStreamBuffering {
            requested_frames: Some(512),
            callback_frames: Some(480),
            device_latency_nanos: Some(5_000_000),
            ..AudioStreamBuffering::default()
        },
        backend: AudioBackend::CoreAudio,
        device_id: id.to_string(),
        device_name: name.to_string(),
        sample_rate: 48_000,
        channels: 2,
    }
}

fn config() -> AudioMixerSettings {
    load_mixer(MIXER).unwrap()
}

fn choosing(device: &str) -> OutputChoice {
    OutputEntry {
        device: Some(device.to_string()),
        ..OutputEntry::default()
    }
    .choice(&config())
    .unwrap()
}

#[test]
fn the_default_selection_opens_and_leaves_the_settings_alone() {
    let host = Scripted::answering([Ok(format("coreaudio:speakers", "Speakers"))]);
    let choice = OutputEntry::default().choice(&config()).unwrap();
    assert_eq!(choice.device, None);

    let trial = try_output(&host, &config(), &choice);
    assert!(matches!(trial, Trial::Opened(_)), "{trial:?}");
    assert_eq!(trial.refusal(), None);
    assert!(plan_output_settings(MIXER, &choice).unwrap().is_empty());

    assert!(requested_text(&choice).contains("the default device"));
    let actual = actual_text(Some(&trial));
    assert!(actual.contains("Speakers") && actual.contains("48000 Hz") && actual.contains("stereo"));
    assert!(devices_text(&devices(), &choice).contains("Speakers (default) [coreaudio:speakers]"));
}

#[test]
fn an_unavailable_device_is_named_and_the_output_that_stood_in_refused() {
    let choice = choosing("coreaudio:gone");
    assert!(devices_text(&devices(), &choice).contains("Unavailable: coreaudio:gone"));

    let host = Scripted::answering([Ok(format("coreaudio:speakers", "Speakers"))]);
    let trial = try_output(&host, &config(), &choice);
    assert!(matches!(trial, Trial::Moved(_)), "{trial:?}");
    let refusal = trial.refusal().unwrap();
    assert!(refusal.contains("Speakers"), "{refusal}");
    assert!(actual_text(Some(&trial)).contains("Speakers"));
}

#[test]
fn a_failed_switch_reports_the_device_error_and_a_retry_recovers() {
    let host = Scripted::answering([
        Err("device unplugged".to_string()),
        Ok(format("coreaudio:headset", "Headset")),
    ]);
    let choice = choosing("coreaudio:headset");

    let failed = try_output(&host, &config(), &choice);
    assert_eq!(failed, Trial::Failed("device unplugged".to_string()));
    assert!(failed.refusal().unwrap().contains("device unplugged"));
    assert_eq!(actual_text(Some(&failed)), "Actual: nothing opened");
    assert!(buffering_text(Some(&failed)).contains("unknown"));

    let recovered = try_output(&host, &config(), &choice);
    assert!(matches!(recovered, Trial::Opened(_)), "{recovered:?}");
    assert_eq!(recovered.refusal(), None);
    let edits = plan_output_settings(MIXER, &choice).unwrap();
    assert_eq!(edits.len(), 1, "{edits:?}");
    assert_eq!(host.asked(), 2);
    assert_eq!(
        host.asked.lock().unwrap()[1].output_device.as_deref(),
        Some("coreaudio:headset")
    );
}

#[test]
fn a_rejected_choice_reaches_neither_the_device_nor_the_file() {
    let entry = OutputEntry {
        device: Some("wasapi:speakers".to_string()),
        backend: Some("coreaudio".to_string()),
        ..OutputEntry::default()
    };
    let choice = entry.choice(&config()).unwrap();
    let host = Scripted::default();

    let trial = try_output(&host, &config(), &choice);
    assert!(matches!(&trial, Trial::Failed(reason) if reason.contains("does not belong")));
    assert_eq!(host.asked(), 0);
    assert!(plan_output_settings(MIXER, &choice).is_err());

    let unknown = OutputEntry {
        backend: Some("glass".to_string()),
        ..OutputEntry::default()
    };
    assert!(matches!(
        unknown.choice(&config()),
        Err(OutputHostError::UnknownBackend { ref value }) if value == "glass"
    ));
    let rate = OutputEntry {
        sample_rate: Some("fast".to_string()),
        ..OutputEntry::default()
    };
    assert!(matches!(
        rate.choice(&config()),
        Err(OutputHostError::InvalidFrames { ref value, .. }) if value == "fast"
    ));
}

#[test]
fn a_blank_device_means_the_default_and_a_blank_backend_takes_the_key_out() {
    let text = MIXER.replacen("[[buses]]", "output_backend = \"coreaudio\"\n\n[[buses]]", 1);
    let authored = load_mixer(&text).unwrap();
    assert_eq!(authored.output_backend, Some(AudioBackend::CoreAudio));

    let blank = OutputEntry {
        device: Some("  ".to_string()),
        ..OutputEntry::default()
    }
    .choice(&authored)
    .unwrap();
    assert_eq!(blank.device, None);

    let cleared = OutputEntry {
        backend: Some(String::new()),
        ..OutputEntry::default()
    }
    .choice(&authored)
    .unwrap();
    assert_eq!(
        plan_output_settings(&text, &cleared).unwrap(),
        vec![FieldEdit::set("output_backend", "")]
    );
}

#[test]
fn buffering_and_latency_come_from_what_opened() {
    let trial = Trial::Opened(format("coreaudio:speakers", "Speakers"));
    let text = buffering_text(Some(&trial));
    assert!(text.contains("480 frames a callback"), "{text}");
    assert!(text.contains("512 requested"), "{text}");
    assert!(text.contains("about 15.0 ms"), "{text}");
    assert!(text.contains("10.0 ms a callback"), "{text}");
    assert!(text.contains("5.0 ms in the device"), "{text}");

    let mut wide = format("coreaudio:rig", "Rig");
    wide.channels = 8;
    wide.buffering = AudioStreamBuffering::default();
    let trial = Trial::Opened(wide);
    assert!(actual_text(Some(&trial)).contains("8 discrete channels"));
    assert!(buffering_text(Some(&trial)).contains("Latency: unknown"));
}

#[test]
fn the_fallback_policy_reads_in_the_order_an_open_tries() {
    let choice = OutputChoice {
        device: Some("coreaudio:headset".to_string()),
        backend: None,
        fallback: Some(AudioBackend::Jack),
        sample_rate: 48_000,
        buffer_size: 512,
    };
    assert_eq!(
        fallback_text(&choice),
        "Fallback: coreaudio:headset, then the default device of coreaudio, then the default \
         device of jack, then an error"
    );

    let same = OutputChoice {
        fallback: Some(AudioBackend::CoreAudio),
        ..choice.clone()
    };
    assert!(!fallback_text(&same).ends_with("of coreaudio, then the default device of coreaudio"));

    let plain = OutputChoice {
        device: None,
        fallback: None,
        ..choice
    };
    assert_eq!(fallback_text(&plain), "Fallback: the default device, then an error");
}

/// Apply on the output page writes only an output that a trial opened: with
/// no trial, it refuses and says why.
#[test]
fn applying_an_untested_output_is_refused() {
    use std::sync::Arc;

    use acacia_audio_session_editor::catalog::{MIXER_CATEGORY, MIXER_DATA_TYPE};
    use acacia_audio_session_editor::document::{DocumentSession, MIXER_SETTINGS_PATH};

    use crate::editor::{Action, Assets, Editor, act_on, panel};
    use crate::mixer::set_output_host;

    let editor = Editor::over(&Assets::default())
        .with_file(MIXER_SETTINGS_PATH, MIXER)
        .with_panel_window();
    let diagnostics = editor.inside(|| {
        set_output_host(Arc::new(Scripted::default()));
        let mut document =
            DocumentSession::open_settings(MIXER_CATEGORY, MIXER_SETTINGS_PATH, MIXER_DATA_TYPE).unwrap();
        let actions = [Action::clicked("mixer-output-apply")];
        act_on(
            &mut *panel(MIXER_DATA_TYPE, "acacia-audio.mixer.output"),
            &mut document,
            &actions,
        )
        .unwrap();
        document
            .diagnostics()
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
    });
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert!(
        diagnostics[0].contains("Test this output before applying it. The settings have not changed."),
        "{diagnostics:?}"
    );
}
