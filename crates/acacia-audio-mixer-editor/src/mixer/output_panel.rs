//! The output page. Opening a device takes as long as the device likes, so a
//! trial runs on its own thread and the window's update collects the answer;
//! nothing touches a device on a frame.

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};

use acacia_audio::AudioDeviceInfo;
use acacia_editor_rs::ui::presentation::UIActionEvent;
use acacia_editor_rs::{EditorGui, EditorWindow};

use acacia_audio_session_editor::audio_panel;
use acacia_audio_session_editor::document::{AudioPanel, FormAudioPanel, PanelError, PanelHost, form_action};

use super::output::{
    OutputChoice, OutputEntry, OutputHost, RESTART_TEXT, SystemOutputHost, Trial, actual_text, buffering_text,
    devices_text, fallback_text, plan_output_settings, requested_text, try_output,
};
use acacia_audio_session_editor::catalog::MIXER_DATA_TYPE;
use acacia_audio_session_editor::catalog::load_mixer;

const REQUESTED: &str = "mixer-output-requested";
const ACTUAL: &str = "mixer-output-actual";
const BUFFERING: &str = "mixer-output-buffering";
const FALLBACK_POLICY: &str = "mixer-output-fallback-policy";
const DEVICES: &str = "mixer-output-devices";
const ERROR: &str = "mixer-output-error";
const RESTART: &str = "mixer-output-restart";
const DEVICE: &str = "mixer-output-device";
const BACKEND: &str = "mixer-output-backend";
const FALLBACK: &str = "mixer-output-fallback";
const SAMPLE_RATE: &str = "mixer-output-sample-rate";
const BUFFER_SIZE: &str = "mixer-output-buffer-size";
const REFRESH: &str = "mixer-output-refresh";
const TEST: &str = "mixer-output-test";
const APPLY: &str = "mixer-output-apply";

acacia_editor_rs::package_asset!("mixer/output.html");

audio_panel! {
    id: "acacia-audio.mixer.output",
    title: "Output",
    data_type: MIXER_DATA_TYPE,
    document: "package://acacia-audio/mixer/output.html",
    landmark: REQUESTED,
    order: 1,
    actions: &[DEVICE, BACKEND, FALLBACK, SAMPLE_RATE, BUFFER_SIZE, REFRESH, TEST, APPLY],
    make: || Box::<OutputPanel>::default(),
}

enum Answer {
    Devices(Result<Vec<AudioDeviceInfo>, String>),
    Trial(OutputChoice, Trial),
}

/// What this session has learnt about its outputs. It outlives any one panel:
/// a panel goes when another mounts, and the answer it asked for still arrives.
#[derive(Default)]
struct OutputBench {
    host: Option<Arc<dyn OutputHost>>,
    waiting: Option<Receiver<Answer>>,
    devices: Option<Result<Vec<AudioDeviceInfo>, String>>,
    trial: Option<(OutputChoice, Trial)>,
    /// What the page asks for now: a trial of anything else is out of date.
    shown: Option<OutputChoice>,
}

thread_local! {
    static BENCH: RefCell<OutputBench> = RefCell::default();
}

/// Answer this session's output page from `host`. Call on the session thread.
pub fn set_output_host(host: Arc<dyn OutputHost>) {
    BENCH.with_borrow_mut(|bench| bench.host = Some(host));
}

impl OutputBench {
    fn host(&self) -> Arc<dyn OutputHost> {
        self.host.clone().unwrap_or_else(|| Arc::new(SystemOutputHost))
    }

    fn run(&mut self, job: impl FnOnce(&dyn OutputHost) -> Answer + Send + 'static) {
        let host = self.host();
        let (reply, answer) = mpsc::channel();
        self.waiting = Some(answer);
        let spawned = std::thread::Builder::new()
            .name("audio-output-trial".into())
            .spawn(move || {
                let _ = reply.send(job(&*host));
            });
        if let Err(error) = spawned {
            self.waiting = None;
            self.devices = Some(Err(error.to_string()));
        }
    }

    /// Take the answer, when one has come, and say whether it did.
    fn collect(&mut self) -> bool {
        let Some(waiting) = &self.waiting else {
            return false;
        };
        let answer = match waiting.try_recv() {
            Ok(answer) => answer,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => {
                Answer::Devices(Err("The output trial stopped without an answer.".into()))
            }
        };
        self.waiting = None;
        match answer {
            Answer::Devices(devices) => self.devices = Some(devices),
            Answer::Trial(choice, trial) => self.trial = Some((choice, trial)),
        }
        true
    }

    fn trial_of(&self, choice: &OutputChoice) -> Option<&Trial> {
        self.trial
            .as_ref()
            .filter(|(tried, _)| tried == choice)
            .map(|(_, trial)| trial)
    }

    /// What the page's result elements say about the choice on show.
    fn lines(&self) -> [(&'static str, String); 4] {
        let trial = self.shown.as_ref().and_then(|shown| self.trial_of(shown));
        let error = trial.and_then(Trial::refusal).or_else(|| match &self.devices {
            Some(Err(reason)) => Some(format!("The device list could not be read: {reason}")),
            _ => None,
        });
        let devices = match (&self.devices, &self.shown) {
            (Some(Ok(devices)), Some(shown)) => devices_text(devices, shown),
            (Some(Err(_)), _) => "No device list".to_string(),
            _ => "Reading devices".to_string(),
        };
        [
            (ACTUAL, actual_text(trial)),
            (BUFFERING, buffering_text(trial)),
            (DEVICES, devices),
            (ERROR, error.unwrap_or_default()),
        ]
    }
}

/// Show an answer that has arrived on the page, when the page is what shows.
pub(super) fn update<T: EditorWindow>(gui: &EditorGui<T>) -> Result<(), acacia_editor_rs::UIPresentationError> {
    let lines = BENCH.with_borrow_mut(|bench| bench.collect().then(|| bench.lines()));
    let Some(lines) = lines else {
        return Ok(());
    };
    let Some(presentation) = gui.presentation()? else {
        return Ok(());
    };
    for (id, text) in lines {
        let Some(element) = presentation.find_element(id)? else {
            return Ok(());
        };
        presentation.set_text(element, &text)?;
    }
    Ok(())
}

#[derive(Default)]
struct OutputPanel {
    entry: OutputEntry,
}

impl AudioPanel for OutputPanel {
    fn present(&mut self, host: &mut PanelHost<'_>) -> Result<(), PanelError> {
        let config = load_mixer(host.document.text())?;
        let choice = self.entry.choice(&config);
        let shown = choice.as_ref().cloned().unwrap_or_else(|_| OutputChoice::of(&config));
        host.set_text(REQUESTED, &requested_text(&shown))?;
        host.set_text(FALLBACK_POLICY, &fallback_text(&shown))?;
        host.set_text(RESTART, RESTART_TEXT)?;
        let lines = BENCH.with_borrow_mut(|bench| {
            bench.shown = Some(shown);
            if bench.devices.is_none() && bench.waiting.is_none() {
                bench.run(|host| Answer::Devices(host.devices().map_err(|error| error.to_string())));
            }
            bench.lines()
        });
        for (id, text) in lines {
            host.set_text(id, &text)?;
        }
        if let Err(reason) = choice {
            host.set_text(ERROR, &reason.to_string())?;
        }
        Ok(())
    }

    fn action(&mut self, host: &mut PanelHost<'_>, action: UIActionEvent<'_>) -> Result<(), PanelError> {
        form_action(self, host, action)
    }
}

impl FormAudioPanel for OutputPanel {
    fn form_input(&mut self, _host: &mut PanelHost<'_>, id: &str, text: String) -> Result<bool, PanelError> {
        match id {
            DEVICE => self.entry.device = Some(text),
            BACKEND => self.entry.backend = Some(text),
            FALLBACK => self.entry.fallback = Some(text),
            SAMPLE_RATE => self.entry.sample_rate = Some(text),
            BUFFER_SIZE => self.entry.buffer_size = Some(text),
            _ => {}
        }
        Ok(false)
    }

    fn form_command(&mut self, host: &mut PanelHost<'_>, id: &str) -> Result<(), PanelError> {
        self.command(host, id).map_err(PanelError::InvalidInput)
    }
}

impl OutputPanel {
    fn command(&mut self, host: &mut PanelHost<'_>, id: &str) -> Result<(), String> {
        let text = host.document.text().to_string();
        let config = load_mixer(&text).map_err(|error| error.to_string())?;
        match id {
            REFRESH => BENCH.with_borrow_mut(|bench| {
                bench.run(|host| Answer::Devices(host.devices().map_err(|error| error.to_string())));
            }),
            TEST => {
                let choice = self.entry.choice(&config).map_err(|error| error.to_string())?;
                BENCH.with_borrow_mut(|bench| {
                    bench.run(move |host| {
                        let trial = try_output(host, &config, &choice);
                        Answer::Trial(choice, trial)
                    });
                });
            }
            APPLY => {
                let choice = self.entry.choice(&config).map_err(|error| error.to_string())?;
                refuse_unproven(&choice)?;
                let edits = plan_output_settings(&text, &choice).map_err(|error| error.to_string())?;
                if edits.is_empty()
                    || host
                        .document
                        .edit_fields("Set audio output", &edits)
                        .map_err(|error| error.to_string())?
                {
                    self.entry = OutputEntry::default();
                }
            }
            _ => {}
        }
        Ok(())
    }
}

/// A choice reaches the settings only after it has opened: a rejected edit
/// leaves the file on the configuration that last worked.
fn refuse_unproven(choice: &OutputChoice) -> Result<(), String> {
    BENCH.with_borrow(|bench| match bench.trial_of(choice) {
        None => Err("Test this output before applying it. The settings have not changed.".into()),
        Some(trial) => match trial.refusal() {
            None => Ok(()),
            Some(refusal) => Err(format!("{refusal} The settings have not changed.")),
        },
    })
}
