//! The routing page: every edit lands in the mixer's settings, reads back after
//! a reopen, and renders with the routing it names. Invalid routing never
//! reaches the file.

use std::sync::Arc;

use acacia_audio_editor::audio::{
    AudioClip, AudioMixer, AudioPlugin, AudioState, PlayOptions, SpeakerLayout,
};
use acacia_audio_editor::mixer::load_mixer;

use super::{DIAGNOSTICS, MIXER_PATH, MIXER_WINDOW, REDO, UNDO};
use crate::audio_documents::Documents;
use crate::managed_session_turn;

const PAGE: &str = "mixer-routing-tree";
const CHECK: &str = "mixer-routing-check";
const SENDS: &str = "mixer-routing-sends";
const REMOVAL: &str = "mixer-routing-removal";

const MIXER: &str = "type = \"AudioMixerSettings\"\n\n[master]\nvolume_db = 0.0\n\n[[buses]]\nname = \"Music\"\nid = 1\n\n[[buses]]\nname = \"Stems\"\nid = 2\nparent = \"Music\"\nvolume_db = -6.0206\n\n[[buses]]\nname = \"Return\"\nid = 3\n";

/// The routing page on a project whose mixer holds `text`.
fn routing_page(text: &'static str) -> Documents {
    let write = move |session: &mut acacia_editor::session::EditorSession| {
        let path = std::path::Path::new(session.project_path()).join(MIXER_PATH);
        std::fs::write(path, text).unwrap();
    };
    let mut editor = Documents::package_window(MIXER_WINDOW, write);
    editor.open_panel(PAGE);
    editor.settle("the page shows the buses", |editor| {
        editor.shown(PAGE).contains("Stems")
    });
    editor
}

fn add_send(editor: &mut Documents, level: &str, tap: &str) {
    editor.type_into("mixer-send-source", "Stems");
    editor.type_into("mixer-send-target", "Return");
    editor.type_into("mixer-send-level", level);
    editor.type_into("mixer-send-tap", tap);
    editor.click("mixer-send-add");
    editor.settle("the send shows", |editor| {
        editor.shown(SENDS).contains("Stems -> Return")
    });
}

/// The last sample of a constant clip on Stems through the mixer `text` holds.
/// Only the routing comes from the file: mono, so that a sample is the sum of
/// what reaches Master.
fn rendered(text: &str) -> f32 {
    const AMPLITUDE: f32 = 0.25;
    const FRAMES: usize = 4_096;
    let mut config = load_mixer(text).unwrap();
    config.mix_layout = Some(SpeakerLayout::mono());
    config.sample_rate = 1_000;
    config.buffer_size = 4;
    let mut app = acacia_app::App::new();
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_resource(config);
    app.add_plugin(AudioPlugin::without_output());
    let bus = app
        .world
        .resource::<AudioMixer>()
        .find_bus("Stems")
        .unwrap();
    let samples: Arc<[f32]> = vec![AMPLITUDE; FRAMES].into();
    let clip = AudioClip::buffered(samples, 1_000, 1, FRAMES as u64, FRAMES as f64 / 1_000.0);
    let state = app.world.resource_mut::<AudioState>();
    state
        .play(
            &clip,
            &PlayOptions {
                bus,
                volume: 1.0,
                ..Default::default()
            },
        )
        .unwrap();
    let frames = state.render(512).unwrap();
    *frames.last().unwrap()
}

#[test]
fn invalid_routing_is_shown_and_refused_and_never_reaches_the_file() {
    let _turn = managed_session_turn();
    let mut editor = routing_page(MIXER);

    editor.type_into("mixer-route-bus", "Music");
    editor.type_into("mixer-route-parent", "Nowhere");
    editor.settle("the check names the bus before any click", |editor| {
        editor.shown(CHECK).contains("Nowhere")
    });
    editor.click("mixer-route-set-parent");
    editor.settle("the refusal shows", |editor| {
        editor.shown(DIAGNOSTICS).contains("Nowhere")
    });
    assert_eq!(editor.disk(MIXER_PATH), MIXER);

    editor.type_into("mixer-route-parent", "Stems");
    editor.settle("the check names the cycle", |editor| {
        editor.shown(CHECK).contains("cycle")
    });
    editor.click("mixer-route-set-parent");
    editor.settle("the cycle is refused", |editor| {
        editor.shown(DIAGNOSTICS).contains("cycle")
    });
    assert_eq!(editor.disk(MIXER_PATH), MIXER);

    editor.type_into("mixer-route-bus", "Return");
    editor.type_into("mixer-route-parent", "Music");
    editor.settle("the check accepts it", |editor| {
        editor.shown(CHECK).contains("valid")
    });
    editor.click("mixer-route-set-parent");
    editor.settle("the tree moves the bus", |editor| {
        editor.shown(PAGE).contains("    Return")
    });
    assert!(
        editor
            .disk(MIXER_PATH)
            .contains("name = \"Return\"\nid = 3\nparent = \"Music\"")
    );
    editor.stop();
}

#[test]
fn a_send_saves_reopens_and_renders_with_its_tap_and_one_undo_takes_it_back() {
    let _turn = managed_session_turn();
    let mut editor = routing_page(MIXER);

    add_send(&mut editor, "0.5", "PostFader");
    let post_fader = editor.disk(MIXER_PATH);
    assert!(post_fader.contains("[[sends]]"), "{post_fader}");
    assert!(post_fader.contains("tap = \"PostFader\""), "{post_fader}");

    editor.type_into("mixer-send-index", "0");
    editor.type_into("mixer-send-tap", "PreFader");
    editor.click("mixer-send-set");
    editor.settle("the send changes tap", |editor| {
        editor.shown(SENDS).contains("PreFader")
    });
    let pre_fader = editor.disk(MIXER_PATH);
    assert!(pre_fader.contains("tap = \"PreFader\""), "{pre_fader}");

    editor.click(UNDO);
    editor.settle("undo takes the tap back", |editor| {
        editor.shown(SENDS).contains("PostFader")
    });
    assert_eq!(editor.disk(MIXER_PATH), post_fader);
    editor.click(REDO);
    editor.settle("redo gives it again", |editor| {
        editor.shown(SENDS).contains("PreFader")
    });
    assert_eq!(editor.disk(MIXER_PATH), pre_fader);
    editor.stop();

    let saved: &'static str = Box::leak(pre_fader.clone().into_boxed_str());
    let reopened = routing_page(saved);
    assert!(
        reopened
            .shown(SENDS)
            .contains("Stems -> Return at 0.5 PreFader")
    );
    reopened.stop();

    // Stems is at half gain. A post-fader send hears the fader, a pre-fader
    // send does not.
    let close = |actual: f32, expected: f32| {
        assert!(
            (actual - expected).abs() < 0.001,
            "{actual} is not {expected}"
        );
    };
    close(rendered(MIXER), 0.125);
    close(rendered(&post_fader), 0.125 + 0.0625);
    close(rendered(&pre_fader), 0.125 + 0.125);
}

#[test]
fn sidechain_and_vca_edits_write_and_clear_their_keys() {
    let _turn = managed_session_turn();
    let mut editor = routing_page(MIXER);

    editor.type_into("mixer-vca-name", "Group");
    editor.type_into("mixer-vca-volume", "-3");
    editor.click("mixer-vca-add");
    editor.settle("the VCA shows", |editor| {
        editor.shown("mixer-routing-vcas").contains("Group -3 dB")
    });
    assert!(editor.disk(MIXER_PATH).contains("[[vcas]]"));

    editor.type_into("mixer-route-bus", "Stems");
    editor.type_into("mixer-route-vca", "Group");
    editor.click("mixer-route-set-vca");
    editor.settle("the bus joins", |editor| {
        editor.shown(PAGE).contains("Stems [VCA Group]")
    });
    let joined = editor.disk(MIXER_PATH);

    editor.click("mixer-vca-remove");
    editor.settle("a VCA with a member stays", |editor| {
        editor.shown(DIAGNOSTICS).contains("still controls")
    });
    assert_eq!(editor.disk(MIXER_PATH), joined);

    editor.type_into("mixer-route-vca", "");
    editor.click("mixer-route-set-vca");
    editor.settle("the bus leaves", |editor| {
        !editor.shown(PAGE).contains("[VCA")
    });
    assert!(!editor.disk(MIXER_PATH).contains("vca = "));

    editor.type_into("mixer-route-bus", "Music");
    editor.type_into("mixer-sidechain-key", "Return");
    editor.click("mixer-sidechain-set");
    editor.settle("the sidechain shows", |editor| {
        editor
            .shown("mixer-routing-sidechains")
            .contains("Music ducked by Return")
    });
    let keyed = editor.disk(MIXER_PATH);
    assert!(keyed.contains("key_bus = \"Return\""), "{keyed}");
    load_mixer(&keyed).unwrap();

    editor.click("mixer-sidechain-clear");
    editor.settle("the sidechain goes", |editor| {
        editor.shown("mixer-routing-sidechains") == "None"
    });
    let cleared = editor.disk(MIXER_PATH);
    assert!(!cleared.contains("sidechain"), "{cleared}");
    editor.click(UNDO);
    editor.settle("undo brings the sidechain back", |editor| {
        editor
            .shown("mixer-routing-sidechains")
            .contains("Music ducked by Return")
    });
    assert_eq!(editor.disk(MIXER_PATH), keyed);
    editor.stop();
}

#[test]
fn removing_a_bus_shows_what_it_takes_before_it_goes() {
    let _turn = managed_session_turn();
    let mut editor = routing_page(MIXER);

    editor.type_into("mixer-route-bus", "Music");
    editor.click("mixer-route-show-removal");
    editor.settle("the consequences show", |editor| {
        editor.shown(REMOVAL).contains("Its id 1 is retired")
    });
    let shown = editor.shown(REMOVAL);
    assert!(shown.contains("the parent of 'Stems'"), "{shown}");
    assert!(
        shown.contains("underwater.acaciadata sets its volume"),
        "{shown}"
    );
    assert_eq!(editor.disk(MIXER_PATH), MIXER, "showing changes nothing");

    editor.click("mixer-route-remove");
    editor.settle("the removal is refused", |editor| {
        editor.shown(DIAGNOSTICS).contains("still named")
    });
    assert_eq!(editor.disk(MIXER_PATH), MIXER);

    editor.type_into("mixer-route-bus", "Return");
    editor.click("mixer-route-show-removal");
    editor.settle("the next bus's consequences show", |editor| {
        editor.shown(REMOVAL).contains("Its id 3 is retired")
    });
    editor.click("mixer-route-remove");
    editor.settle("the bus goes", |editor| {
        !editor.shown(PAGE).contains("Return")
    });
    let removed = editor.disk(MIXER_PATH);
    assert!(removed.contains("[[retired_buses]]"), "{removed}");
    assert!(removed.contains("id = 3"), "{removed}");
    assert!(
        editor
            .shown("mixer-routing-retired")
            .contains("id 3 Return -> Master")
    );
    load_mixer(&removed).unwrap();
    editor.stop();
}
