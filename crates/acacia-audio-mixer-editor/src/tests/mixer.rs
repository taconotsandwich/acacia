//! Mixer commands as plans, which need no editor. `audio_documents` applies
//! them through the settings journal.

use acacia_bindgen::audio_bus_gen::AudioBusEntry;

use crate::mixer::{MixerPlanError, plan_add_bus, plan_remove_bus, plan_rename_bus, plan_set_volume};
use acacia_audio_session_editor::catalog::load_mixer;
use acacia_audio_session_editor::document::FieldEdit;

#[path = "mixer/bus_bindings.rs"]
mod bus_bindings;
#[path = "mixer/bus_scope.rs"]
mod bus_scope;
#[path = "mixer/concurrency.rs"]
mod concurrency;
#[path = "mixer/console.rs"]
mod console;
#[path = "mixer/hdr.rs"]
mod hdr;
#[path = "mixer/output.rs"]
mod output;
#[path = "mixer/rack.rs"]
mod rack;
#[path = "mixer/routing.rs"]
mod routing;
#[path = "mixer/snapshot.rs"]
mod snapshot;
#[path = "mixer/state_group.rs"]
mod state_group;

const MIXER: &str = r#"type = "acacia.audio.audiomixersettings"

[master]
volume_db = 0.0

[[buses]]
name = "Music"
id = 1

[[buses]]
name = "Stems"
id = 2
parent = "Music"

[[buses]]
name = "SFX"
id = 3

[[sends]]
source = "SFX"
target = "Music"
level = 0.5
"#;

fn set(path: &str, value: &str) -> FieldEdit {
    FieldEdit::set(path, value)
}

fn resolved() -> Vec<AudioBusEntry> {
    [("Master", 0), ("Music", 1), ("Stems", 2), ("SFX", 3)]
        .into_iter()
        .map(|(name, id)| AudioBusEntry {
            name: name.to_string(),
            id,
        })
        .collect()
}

#[test]
fn a_new_bus_takes_an_unused_id_under_master() {
    assert_eq!(
        plan_add_bus(MIXER, "Voice").unwrap(),
        vec![
            FieldEdit::Add { path: "buses".into() },
            set("buses[3].name", "Voice"),
            set("buses[3].id", "4"),
            set("buses[3].parent", "Master"),
        ]
    );
}

#[test]
fn a_new_bus_cannot_take_a_name_the_mixer_refuses() {
    assert!(
        plan_add_bus(MIXER, "Music")
            .unwrap_err()
            .to_string()
            .contains("duplicate")
    );
    assert!(
        plan_add_bus(MIXER, "Master")
            .unwrap_err()
            .to_string()
            .contains("reserved")
    );
    assert!(plan_add_bus(MIXER, "").unwrap_err().to_string().contains("empty"));
}

#[test]
fn a_file_without_buses_refuses_rather_than_writing_an_inline_array() {
    let bare = "type = \"acacia.audio.audiomixersettings\"\n";
    assert!(matches!(
        plan_add_bus(bare, "Voice"),
        Err(MixerPlanError::NoBusesDeclared)
    ));
    assert!(matches!(
        plan_rename_bus(bare, "Music", "Score"),
        Err(MixerPlanError::NoBusesDeclared)
    ));
    assert!(load_mixer(bare).is_ok());
}

#[test]
fn volume_goes_to_the_named_bus_or_to_master() {
    assert_eq!(
        plan_set_volume(MIXER, "SFX", -6.0).unwrap(),
        vec![set("buses[2].volume_db", "-6")]
    );
    assert_eq!(
        plan_set_volume(MIXER, "Master", -3.0).unwrap(),
        vec![set("master.volume_db", "-3")]
    );
    assert!(matches!(
        plan_set_volume(MIXER, "Nope", 0.0),
        Err(MixerPlanError::MissingBus { ref bus }) if bus == "Nope"
    ));
    assert!(
        plan_set_volume(MIXER, "SFX", f32::NAN)
            .unwrap_err()
            .to_string()
            .contains("finite")
    );
}

#[test]
fn a_rename_reaches_every_field_of_the_mixer_that_names_the_bus() {
    assert_eq!(
        plan_rename_bus(MIXER, "Music", "Score").unwrap(),
        vec![
            set("buses[0].name", "Score"),
            set("buses[1].parent", "Score"),
            set("sends[0].target", "Score"),
        ]
    );
    assert!(
        plan_rename_bus(MIXER, "Music", "SFX")
            .unwrap_err()
            .to_string()
            .contains("duplicate")
    );
}

#[test]
fn a_removed_bus_retires_its_id_to_where_it_fed() {
    let text = format!("{MIXER}\n[[buses]]\nname = \"Solo\"\nid = 4\nparent = \"SFX\"\n");
    let mut buses = resolved();
    buses.push(AudioBusEntry {
        name: "Solo".to_string(),
        id: 4,
    });
    assert_eq!(
        plan_remove_bus(&text, &buses, "Solo").unwrap(),
        vec![
            FieldEdit::Remove {
                path: "buses".into(),
                index: 3,
            },
            FieldEdit::Add {
                path: "retired_buses".into(),
            },
            set("retired_buses[0].id", "4"),
            set("retired_buses[0].name", "Solo"),
            set("retired_buses[0].replacement", "SFX"),
        ]
    );
}

#[test]
fn a_bus_still_named_elsewhere_in_the_mixer_is_not_removed() {
    let buses = resolved();
    assert!(matches!(
        plan_remove_bus(MIXER, &buses, "Music"),
        Err(MixerPlanError::BusStillNamed { ref by, .. }) if by.contains("the parent of 'Stems'")
    ));
    assert!(matches!(
        plan_remove_bus(MIXER, &buses, "SFX"),
        Err(MixerPlanError::BusStillNamed { ref by, .. }) if by.contains("a send")
    ));
    assert!(matches!(
        plan_remove_bus(MIXER, &buses, "Master"),
        Err(MixerPlanError::MissingBus { ref bus }) if bus == "Master"
    ));
}

mod window_tests {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::{Arc, Mutex, mpsc};

    use acacia_audio::{AudioBackend, AudioDeviceInfo, AudioDeviceKind, AudioLiveEdit, AudioOutputFormat};
    use acacia_audio_session_editor::catalog::{MIXER_CATEGORY, MIXER_DATA_TYPE};
    use acacia_audio_session_editor::document::{DocumentSession, MIXER_SETTINGS_PATH};
    use acacia_audio_session_editor::live::LiveObservation;
    use acacia_editor_protocol::routes::api;
    use acacia_editor_rs::json;

    use super::MIXER;
    use crate::editor::{Action, Assets, Editor, act_on, panel, with_panel_gui};
    use crate::mixer::console::MixSource;
    use crate::mixer::output::OutputHost;
    use crate::mixer::{LiveMixError, OutputHostError, console_panel, output_panel};

    struct StubMix;

    impl MixSource for StubMix {
        fn update(&self) {}
        fn observation(&self) -> Option<Arc<LiveObservation>> {
            None
        }
        fn send(&self, _edit: AudioLiveEdit) -> Result<(), LiveMixError> {
            Ok(())
        }
        fn refusal(&self) -> Option<String> {
            None
        }
    }

    struct ExitSignal(Option<mpsc::Sender<()>>);

    impl Drop for ExitSignal {
        fn drop(&mut self) {
            if let Some(sender) = self.0.take() {
                let _ = sender.send(());
            }
        }
    }

    thread_local! {
        // OutputBench's worker sends its answer and then exits, so dropping
        // this guard fires only after the answer is readable in update().
        static WORKER_EXIT: RefCell<Option<ExitSignal>> = const { RefCell::new(None) };
    }

    struct SignaledHost {
        ran: Mutex<mpsc::Sender<()>>,
    }

    impl OutputHost for SignaledHost {
        fn devices(&self) -> Result<Vec<AudioDeviceInfo>, OutputHostError> {
            let sender = self.ran.lock().unwrap().clone();
            WORKER_EXIT.with_borrow_mut(|slot| *slot = Some(ExitSignal(Some(sender))));
            Ok(vec![AudioDeviceInfo {
                id: "coreaudio:speakers".into(),
                backend: AudioBackend::CoreAudio,
                name: "Speakers".into(),
                kind: AudioDeviceKind::Output,
                is_default: true,
                channels: Some(2),
                sample_rate: Some(48_000),
            }])
        }

        fn open(&self, _config: &acacia_audio::AudioMixerSettings) -> Result<AudioOutputFormat, OutputHostError> {
            Err(OutputHostError::Scripted("unused".into()))
        }
    }

    #[test]
    fn mixer_window_on_update_presents_document_status() {
        let editor = Editor::new(|route, _| match route {
            api::EDITOR_SESSION_SETTINGS_PAGE_GET_REVISION => Ok(json!("r1")),
            api::EDITOR_SESSION_ASSETS_SEARCH => Ok(json!({ "assets": [] })),
            api::EDITOR_SESSION_APPLICATION_PLAY_MODE_STATE => Ok(json!({ "playing": false })),
            _ => Err(format!("No route '{route}'")),
        })
        .with_file(MIXER_SETTINGS_PATH, MIXER)
        .with_presenting();

        let window = "acacia-audio.mixer";
        editor.call("windowOpen", json!(window));
        editor.call("windowVisibility", json!([window]));
        editor.call("windowPresent", json!({ window: 1 }));
        assert_eq!(editor.shown("audio-doc-status"), None);
        editor.call("windowUpdate", json!(0.0));
        editor.call("windowUpdate", json!(200.0));
        assert_eq!(editor.shown("audio-doc-status").as_deref(), Some("Saved"));
    }

    #[test]
    fn console_panel_update_writes_meters_and_propagates_refusal() {
        let editor = Editor::over(&Assets::default())
            .with_file(MIXER_SETTINGS_PATH, MIXER)
            .with_panel_window();
        editor.inside(|| {
            console_panel::set_mix_source(Rc::new(StubMix) as Rc<dyn MixSource>);
            let _ = console_panel::out_of_view();
            with_panel_gui(console_panel::update).unwrap();
        });
        assert!(
            editor.shown("mixer-console-meters").is_some(),
            "console_panel::update writes mixer-console-meters"
        );

        editor.refuse_text(Some("mixer-console-meters"));
        let result = editor.inside(|| {
            console_panel::out_of_view().unwrap();
            with_panel_gui(console_panel::update)
        });
        assert!(result.is_err(), "console_panel::update propagates set_text error");
    }

    #[test]
    fn output_panel_update_collects_devices_and_propagates_refusal() {
        let (ran_tx, ran_rx) = mpsc::channel();
        let editor = Editor::over(&Assets::default())
            .with_file(MIXER_SETTINGS_PATH, MIXER)
            .with_panel_window();
        let mut out_panel = editor.inside(|| {
            output_panel::set_output_host(Arc::new(SignaledHost {
                ran: Mutex::new(ran_tx),
            }));
            let mut document =
                DocumentSession::open_settings(MIXER_CATEGORY, MIXER_SETTINGS_PATH, MIXER_DATA_TYPE).unwrap();
            let mut out = panel(MIXER_DATA_TYPE, "acacia-audio.mixer.output");
            crate::editor::with_host(&mut document, |host| out.present(host)).unwrap();
            (document, out)
        });

        ran_rx.recv().unwrap();
        editor.inside(|| {
            with_panel_gui(output_panel::update).unwrap();
        });
        assert!(
            editor
                .shown("mixer-output-devices")
                .is_some_and(|text| text.contains("Speakers")),
            "output_panel::update writes devices once worker finishes"
        );

        editor.inside(move || {
            act_on(
                &mut *out_panel.1,
                &mut out_panel.0,
                &[Action::clicked("mixer-output-refresh")],
            )
            .unwrap();
        });
        ran_rx.recv().unwrap();
        editor.refuse_text(Some("mixer-output-devices"));
        let refusal = editor.inside(|| with_panel_gui(output_panel::update));
        assert!(refusal.is_err(), "output_panel::update propagates set_text error");
    }
}
