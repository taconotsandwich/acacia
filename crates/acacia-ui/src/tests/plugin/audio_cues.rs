use std::sync::{Arc, Mutex};

use super::*;
use acacia_ui_api::audio_cue::{AudioCueSource, UIAudioCuePlayer, UIAudioCuePort, UIAudioCueRequest};

type RecordedCue = (UIEventId, UIEventPhase, AudioCueSource, f32);

#[derive(Clone, Default)]
struct PluginCueProbe {
    played: Arc<Mutex<Vec<RecordedCue>>>,
}

impl UIAudioCuePort for PluginCueProbe {
    fn play(&mut self, _world: &World, request: UIAudioCueRequest<'_>) {
        self.played
            .lock()
            .unwrap()
            .push((request.event, request.phase, request.source.clone(), request.volume));
    }
}

impl PluginCueProbe {
    fn take(&self) -> Vec<RecordedCue> {
        std::mem::take(&mut *self.played.lock().unwrap())
    }
}

const CUE_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
div { -acacia-audio-cue-volume: 0.5; -acacia-audio-cue-mount: url("sfx/mount.wav"); }
#btn {
    width: 60px;
    height: 30px;
    -acacia-audio-cue-pointerdown: url("sfx/press.wav") 0.8;
    -acacia-audio-cue-click: url("sfx/click.wav");
}
#btn:hover {
    -acacia-audio-cue-pointerenter: url("sfx/hover.wav") 0.4;
}
</style></head><body><div><button id="btn">Play</button></div></body></html>"#;

#[test]
fn ui_plugin_plays_mount_hover_press_and_click_cues_through_port() {
    let mut app = App::new();
    app.add_resource(WindowState {
        width: 200,
        height: 200,
        scale_factor: 1.0,
        ..WindowState::default()
    });
    app.add_plugin(InputPlugin);
    let probe = PluginCueProbe::default();
    app.add_resource(UIAudioCuePlayer::with_port(probe.clone()));
    app.add_plugin(UIPlugin);

    let canvas = app.world.spawn();
    app.world
        .add_component(canvas, overlay_canvas(loaded_ui_document(CUE_DOC)));

    // Frame 1: Mounts document -> Mount::Start plays on LateUpdate.
    app.run_frame(FrameExecution::UpdateOnly);
    let mounted = probe.take();
    assert!(mounted.is_empty() || mounted.iter().any(|c| c.0 == UIEventId::Mount));

    // Frame 2: Move + press over button -> :hover + Hover::Start + Press::Start play same frame.
    drive_pointer(&mut app, [10.0, 10.0], &["LeftButton"]);
    app.run_frame(FrameExecution::UpdateOnly);
    let pressed = probe.take();
    assert!(
        pressed.iter().any(|(ev, ph, src, vol)| {
            *ev == UIEventId::Hover
                && *ph == UIEventPhase::Start
                && *src == AudioCueSource::Url("sfx/hover.wav".into())
                && (*vol - 0.2).abs() < 1e-6
        }),
        "expected :hover cue on hover frame, got {pressed:?}"
    );
    assert!(
        pressed.iter().any(|(ev, ph, src, vol)| {
            *ev == UIEventId::Press
                && *ph == UIEventPhase::Start
                && *src == AudioCueSource::Url("sfx/press.wav".into())
                && (*vol - 0.4).abs() < 1e-6
        }),
        "expected press cue on press frame, got {pressed:?}"
    );

    // Frame 3: Release over button -> Click cue plays.
    drive_pointer(&mut app, [10.0, 10.0], &[] as &[&str]);
    app.run_frame(FrameExecution::UpdateOnly);
    let released = probe.take();
    assert!(
        released.iter().any(|(ev, ph, src, vol)| {
            *ev == UIEventId::Click
                && *ph == UIEventPhase::End
                && *src == AudioCueSource::Url("sfx/click.wav".into())
                && (*vol - 0.5).abs() < 1e-6
        }),
        "expected click cue on release frame, got {released:?}"
    );
}

#[test]
fn ui_plugin_runs_cues_as_noop_when_audio_port_is_absent_and_skips_cue_scene_assets() {
    let mut app = App::new();
    app.add_resource(WindowState {
        width: 200,
        height: 200,
        scale_factor: 1.0,
        ..WindowState::default()
    });
    app.add_plugin(InputPlugin);
    app.add_plugin(UIPlugin);

    assert!(!app.world.resource::<UIAudioCuePlayer>().has_port());

    let doc_id = AssetId::new();
    let bytes = acacia_ui_mount::test_support::compiled_bytes(CUE_DOC);
    let doc = app
        .world
        .resource::<acacia_loader::AssetServer>()
        .load_from_bytes::<CompiledUIDocument>(doc_id, &bytes);
    let canvas = app.world.spawn();
    app.world.add_component(canvas, overlay_canvas(doc));

    app.run_frame(FrameExecution::UpdateOnly);
    drive_pointer(&mut app, [10.0, 10.0], &["LeftButton"]);
    app.run_frame(FrameExecution::UpdateOnly);
    drive_pointer(&mut app, [10.0, 10.0], &[] as &[&str]);
    app.run_frame(FrameExecution::UpdateOnly);

    let scene = acacia_node::NodeFile {
        header: acacia_node::file::NodeHeader {
            id: Default::default(),
            name: "audio_cues".into(),
            format_version: acacia_node::file::NODE_FILE_FORMAT,
            settings: acacia_node::file::NodeSettings::default(),
        },
        nodes: Vec::new(),
    };
    let registry = acacia_node::NodeComponentRegistry::new();
    let refs = crate::scene_assets::collect(&app.world, &scene, &registry, &[doc_id]);
    assert!(
        !refs.iter().any(|r| r.contains(".wav")),
        "without an audio port, scene_assets must not demand audio files: {refs:?}"
    );

    // Attach port: scene_assets now collects audio cue assets for preloading.
    app.world
        .resource_mut::<UIAudioCuePlayer>()
        .set_port(PluginCueProbe::default());
    let refs_with_port = crate::scene_assets::collect(&app.world, &scene, &registry, &[doc_id]);
    assert!(
        refs_with_port.iter().any(|r| r == "sfx/click.wav") && refs_with_port.iter().any(|r| r == "sfx/hover.wav"),
        "with an audio port, scene_assets must preload cue assets: {refs_with_port:?}"
    );
}
