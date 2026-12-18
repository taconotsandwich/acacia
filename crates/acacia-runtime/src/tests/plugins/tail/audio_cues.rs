use acacia_app::{App, MinimalPlugins};
use acacia_audio::{AudioClip, AudioMixerSettings, AudioOutputMode, AudioState};
use acacia_core::{Asset, AssetId};
use acacia_input::InputResource;
use acacia_loader::AssetServer;
use acacia_loader::catalog::TomlCatalog;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_ui_api::audio_cue::UIAudioCuePlayer;
use acacia_ui_core::{CompiledUIDocument, CompiledUIDocumentLoader};
use acacia_ui_mount::{CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas};
use acacia_window::{PRIMARY_WINDOW_ID, WindowInputFrames, WindowState};

use crate::RuntimeConfig;
use crate::plugins::base::{add_platform_plugins_before_gpu, start_audio_output};
use crate::plugins::tail::add_platform_tail_plugins;

fn pcm_wav(sample_rate: u32, sample: i16, frames: usize) -> Vec<u8> {
    let data_bytes = (frames * 2) as u32;
    let riff_size = 36 + data_bytes;
    let mut bytes = Vec::with_capacity(44 + data_bytes as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&riff_size.to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&sample_rate.to_le_bytes());
    bytes.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_bytes.to_le_bytes());
    for _ in 0..frames {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    bytes
}

fn compile_doc(markup: &str) -> acacia_loader::Handle<CompiledUIDocument> {
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[]).unwrap();
    let bytes = acacia_ui_compiler::compile_ui_document("audio_cues.html", markup, &manifest)
        .unwrap()
        .to_bytes();
    let id = AssetId::new();
    let doc = CompiledUIDocumentLoader
        .load(&bytes, &mut LoadContext::new(id))
        .unwrap();
    let handle = acacia_loader::Handle::new(id);
    assert!(handle.set_loading());
    assert!(handle.set_loaded(doc));
    handle
}

fn build_catalog(entries: &[(&str, AssetId, &str)]) -> TomlCatalog {
    let schema = acacia_loader::catalog::TOML_CATALOG_SCHEMA;
    let mut toml = format!("schema = {schema}\n");
    for (key, id, type_name) in entries {
        toml.push_str(&format!(
            "[[entries]]\nasset_id = \"{id}\"\ntype_name = \"{type_name}\"\n\
             content_group = 0\noffset = 0\ncompressed_size = 0\n\
             uncompressed_size = 0\nkeys = [\"{key}\"]\n",
        ));
    }
    TomlCatalog::from_toml(&toml).unwrap()
}

#[test]
fn ui_hover_and_click_cues_play_through_acacia_audio_and_render_pcm_samples() {
    let config = RuntimeConfig {
        engine_packages: [
            "acacia-core",
            "acacia-input",
            "acacia-window",
            "acacia-ui",
            "acacia-audio",
        ]
        .map(str::to_owned)
        .to_vec(),
        ..RuntimeConfig::default()
    };
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_resource(WindowState {
        width: 200,
        height: 200,
        scale_factor: 1.0,
        ..WindowState::default()
    });
    if app.world.get_resource::<InputResource>().is_none() {
        app.add_resource(InputResource::new());
    }
    add_platform_plugins_before_gpu(&mut app, &config);
    app.world.resource_mut::<AudioMixerSettings>().output_mode = AudioOutputMode::Manual;
    start_audio_output(&mut app, &config);
    add_platform_tail_plugins(&mut app, &config);

    assert!(app.world.resource::<UIAudioCuePlayer>().has_port());

    let hover_id = AssetId::new();
    let click_id = AssetId::new();
    let catalog = build_catalog(&[
        ("project://sfx/hover.wav", hover_id, <AudioClip as Asset>::TYPE_NAME),
        ("project://sfx/click.wav", click_id, <AudioClip as Asset>::TYPE_NAME),
    ]);
    app.world.resource_mut::<AssetServer>().add_catalog(catalog);

    let _handles = {
        let server = app.world.resource::<AssetServer>();
        [
            server.load_from_bytes::<AudioClip>(hover_id, &pcm_wav(48_000, 16_384, 4_096)),
            server.load_from_bytes::<AudioClip>(click_id, &pcm_wav(48_000, 24_576, 4_096)),
        ]
    };

    let markup = format!(
        r#"<!DOCTYPE html><html><head><style>
            html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }}
            #btn {{
                width: 80px;
                height: 40px;
                -acacia-audio-cue-volume: 0.5;
                -acacia-audio-cue-click: url("asset:{click_id}");
            }}
            #btn:hover {{
                -acacia-audio-cue-pointerenter: url("project://sfx/hover.wav") 0.8;
            }}
        </style></head><body><button id="btn">Play</button></body></html>"#
    );
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        UICanvas {
            document: compile_doc(&markup),
            mode: RenderMode::ScreenSpaceOverlay,
            scale_mode: CanvasScaleMode::ConstantPixelSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_layer: 1,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution: [200.0, 200.0],
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: false,
            face_camera: false,
            clock: None,
        },
    );

    // Frame 1: Mount document, no pointer events -> silent audio mix.
    app.run_once();
    let baseline = app.world.resource::<AudioState>().render(256).unwrap();
    assert!(baseline.iter().all(|s| s.abs() < 1e-6), "no cue should play yet");

    // Frame 2: Move + press pointer over button -> :hover cue triggers same frame!
    {
        let frames = app.world.resource_mut::<WindowInputFrames>();
        frames.begin_frame();
        frames.drive_pointer(PRIMARY_WINDOW_ID, [12.0, 12.0], &["LeftButton"]);
    }
    app.run_once();
    let hover_mix = app.world.resource::<AudioState>().render(512).unwrap();
    let hover_peak = hover_mix.iter().copied().fold(0.0f32, |a, s| a.max(s.abs()));
    assert!(hover_peak > 0.01, "expected audible hover cue, peak={hover_peak}");

    // Drain hover clip, then release pointer to trigger Click::End (asset UUID).
    for _ in 0..10 {
        let _ = app.world.resource::<AudioState>().render(512).unwrap();
    }
    {
        let frames = app.world.resource_mut::<WindowInputFrames>();
        frames.begin_frame();
        frames.drive_pointer(PRIMARY_WINDOW_ID, [12.0, 12.0], &[] as &[&str]);
    }
    app.run_once();
    let click_mix = app.world.resource::<AudioState>().render(512).unwrap();
    let click_peak = click_mix.iter().copied().fold(0.0f32, |a, s| a.max(s.abs()));
    assert!(click_peak > 0.01, "expected audible click cue, peak={click_peak}");
}
