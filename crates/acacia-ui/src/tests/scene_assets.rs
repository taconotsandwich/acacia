use acacia_app::{App, Plugin};
use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_loader::AssetServer;
use acacia_node::{NodeComponentRegistry, NodeFile};
use acacia_ui_api::audio_cue::{UIAudioCuePlayer, UIAudioCuePort, UIAudioCueRequest};
use acacia_ui_core::CompiledUIDocument;

use super::collect;

struct SilentPort;

impl UIAudioCuePort for SilentPort {
    fn play(&mut self, _world: &World, _request: UIAudioCueRequest<'_>) {}
}

fn ui_app() -> App {
    let mut app = App::new();
    crate::UIPlugin.build(&mut app);
    app
}

fn empty_scene() -> NodeFile {
    NodeFile {
        header: acacia_node::file::NodeHeader {
            id: Default::default(),
            name: "ui".into(),
            format_version: acacia_node::file::NODE_FILE_FORMAT,
            settings: acacia_node::file::NodeSettings::default(),
        },
        nodes: Vec::new(),
    }
}

/// What a scene showing `markup` refers to, sorted.
fn references(app: &App, markup: &str) -> Vec<String> {
    let id = AssetId::new();
    let document = app
        .world
        .resource::<AssetServer>()
        .load_from_bytes::<CompiledUIDocument>(id, &acacia_ui_mount::test_support::compiled_bytes(markup));
    assert!(document.get().is_some());
    let mut references = collect(&app.world, &empty_scene(), &NodeComponentRegistry::new(), &[id]);
    references.sort();
    references
}

#[test]
fn media_attributes_name_assets_and_no_other_attribute_does() {
    let app = ui_app();
    let markup = r##"<!DOCTYPE html><html><body>
        <div id="panel" class="card" data-hint="materials/hint.mat"></div>
        <img src="images/a.png">
        <img src="$image">
        <img src="#local">
    </body></html>"##;
    assert_eq!(references(&app, markup), ["images/a.png"].map(String::from));
}

#[test]
fn inline_audio_cue_declarations_name_assets_only_while_an_audio_port_is_attached() {
    let mut app = ui_app();
    let cue = AssetId::new();
    let markup = format!(
        r#"<!DOCTYPE html><html><body>
        <button id="go" data-hint="sfx/hint.wav"
            style='-acacia-audio-cue-click: url("sfx/click.wav") 0.5;
                   -acacia-audio-cue-pointerenter: url("asset:{cue}");
                   -acacia-audio-cue-pointerdown: none'>Go</button>
    </body></html>"#
    );
    assert_eq!(references(&app, &markup), Vec::<String>::new());

    app.world.resource_mut::<UIAudioCuePlayer>().set_port(SilentPort);
    let mut expected = vec!["sfx/click.wav".to_string(), cue.to_string()];
    expected.sort();
    assert_eq!(references(&app, &markup), expected);
}

#[test]
fn style_declarations_name_their_urls_and_material() {
    let mut app = ui_app();
    let mat_id = AssetId::new();
    let bg_id = AssetId::new();
    let markup = format!(
        r#"<!DOCTYPE html><html><head><style>
        .a {{ -acacia-material: "materials/rule.mat"; }}
        .b {{ -acacia-material: none; }}
        .c {{ background-image: url("images/bg.png"); }}
        .d {{ --icon: wrap(url("images/nested.png")); }}
        .e {{ font-family: "Display Face"; }}
        .f {{ -acacia-audio-cue-click: url("sfx/rule.wav"); }}
        .g {{ -acacia-material: url("asset:{mat_id}"); background-image: url("asset:{bg_id}"); }}
    </style></head><body>
        <div class="a b c d e f g" style="border-image-source: url(images/border.png)"></div>
    </body></html>"#
    );
    let mut silent = vec![
        bg_id.to_string(),
        "images/bg.png".to_owned(),
        "images/border.png".to_owned(),
        "images/nested.png".to_owned(),
        mat_id.to_string(),
        "materials/rule.mat".to_owned(),
    ];
    silent.sort();
    assert_eq!(references(&app, &markup), silent);

    app.world.resource_mut::<UIAudioCuePlayer>().set_port(SilentPort);
    let mut heard = silent;
    heard.push("sfx/rule.wav".to_owned());
    heard.sort();
    assert_eq!(references(&app, &markup), heard);
}

#[test]
fn stylesheet_font_face_without_base_path_still_collects_nonempty_src() {
    let app = ui_app();
    let sheet_id = AssetId::new();
    let _sheet = app
        .world
        .resource::<AssetServer>()
        .load_from_bytes::<acacia_ui_core::CascadingStyleSheets>(
            sheet_id,
            br#"@font-face { font-family: "Test"; src: url("fonts/test.ttf"); }"#,
        );
    let refs = collect(&app.world, &empty_scene(), &NodeComponentRegistry::new(), &[sheet_id]);
    assert_eq!(refs, vec!["fonts/test.ttf".to_string()]);
}
