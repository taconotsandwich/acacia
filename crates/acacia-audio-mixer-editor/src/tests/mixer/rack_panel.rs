//! What the rack page sends a playing game.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use acacia_app::App;
use acacia_audio::{
    Audio, AudioEffectKind, AudioInspection, AudioLiveEdit, AudioMixer, AudioPlugin, engine::AudioState,
};
use acacia_audio_session_editor::catalog::load_mixer;
use acacia_audio_session_editor::live::LiveObservation;
use acacia_loader::AssetLoaderPlugin;

use super::{LIVE_ADD, LIVE_KIND, LIVE_TARGET, RackPanel};
use crate::mixer::{LiveMixError, MixSource, set_mix_source};

const MIXER: &str = "type = \"acacia.audio.audiomixersettings\"\n\n[[buses]]\nname = \"Music\"\nid = 1\n";

/// A game playing `MIXER` that keeps every edit it is sent.
struct Recorder {
    seen: Arc<LiveObservation>,
    sent: RefCell<Vec<AudioLiveEdit>>,
}

impl Recorder {
    fn new() -> Self {
        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);
        app.add_resource(load_mixer(MIXER).unwrap());
        app.add_plugin(AudioPlugin::without_output());
        let state = AudioState::from_audio(app.world.remove_resource::<Audio>().unwrap());
        let mixer = app.world.remove_resource::<AudioMixer>().unwrap();
        let snapshot = Box::new(AudioInspection::capture(&state, &mixer, None, None));
        Self {
            seen: Arc::new(LiveObservation {
                sequence: 0,
                runtime: 0,
                received_at: Instant::now(),
                snapshot,
            }),
            sent: RefCell::default(),
        }
    }
}

impl MixSource for Recorder {
    fn update(&self) {}

    fn observation(&self) -> Option<Arc<LiveObservation>> {
        Some(self.seen.clone())
    }

    fn send(&self, edit: AudioLiveEdit) -> Result<(), LiveMixError> {
        self.sent.borrow_mut().push(edit);
        Ok(())
    }

    fn refusal(&self) -> Option<String> {
        None
    }
}

#[test]
fn a_live_add_sends_the_kind_typed_to_the_game() {
    let game = Rc::new(Recorder::new());
    set_mix_source(game.clone());
    let mut panel = RackPanel::default();
    panel.inputs.insert(LIVE_TARGET.to_string(), "Music".to_string());
    panel.inputs.insert(LIVE_KIND.to_string(), "Gain".to_string());
    panel.live(LIVE_ADD).unwrap();
    let sent = game.sent.borrow();
    assert_eq!(sent.len(), 1);
    assert!(
        matches!(&sent[0], AudioLiveEdit::EffectAdd { config, .. } if config.kind() == AudioEffectKind::Gain),
        "{:?}",
        sent[0]
    );
}

/// While the page shows, the window's update reads the game onto it.
#[test]
fn the_window_update_reads_the_game_onto_the_page() {
    use super::{PROCESSORS, processors_text, update};
    use crate::editor::{Editor, with_panel_gui};

    let game = Rc::new(Recorder::new());
    let processors = processors_text(game.seen.snapshot.processors.as_ref());
    let editor = Editor::new(|route, _| Err(format!("No route '{route}' in this editor"))).with_panel_window();
    editor.inside(move || {
        set_mix_source(game);
        with_panel_gui(update).unwrap();
    });
    assert_eq!(editor.shown(PROCESSORS), Some(processors));
}
