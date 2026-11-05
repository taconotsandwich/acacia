use std::time::{Duration, Instant};

use acacia_core::{Asset, AssetId};
use acacia_loader::{
    AssetError, AssetServer, Catalog, CatalogEntry, Compression, GroupDescriptor, GroupId,
    MemoryProvider,
};

use super::*;

const WALLS: usize = 6;

struct DocumentCatalog {
    entries: [CatalogEntry; 1],
    group: GroupDescriptor,
}

impl Catalog for DocumentCatalog {
    fn resolve_id(&self, id: AssetId) -> Option<&CatalogEntry> {
        self.entries.iter().find(|entry| entry.asset_id == id)
    }

    fn resolve_key(&self, key: &str) -> Option<&CatalogEntry> {
        self.entries
            .iter()
            .find(|entry| entry.keys.iter().any(|known| known == key))
    }

    fn resolve_label(&self, _label: &str) -> Vec<&CatalogEntry> {
        Vec::new()
    }

    fn group_descriptor(&self, id: GroupId) -> Option<&GroupDescriptor> {
        (self.group.id == id).then_some(&self.group)
    }

    fn all_entries(&self) -> &[CatalogEntry] {
        &self.entries
    }
}

fn file(level_db: f32) -> String {
    format!("enabled = true\nmax_reflections = 32\nmax_distance = 200.0\nlevel_db = {level_db:?}\n")
}

/// What an import writes for a file with this text.
fn baked(text: &str) -> Vec<u8> {
    let source = format!("type = \"{}\"\n{text}", AudioReflectSettings::TYPE_NAME);
    let value: acacia_binary::Value = toml::from_str(&source).unwrap();
    acacia_binary::binary_value::encode(&value).unwrap()
}

/// Mount the document where a project's import puts it, as `type_name`.
fn mount_as(app: &mut App, type_name: &str, text: &str) -> AssetId {
    let id = AssetId::new();
    let bytes = baked(text);
    let group = GroupDescriptor {
        id: GroupId(0),
        file: "reflections".into(),
        compression: Compression::None,
        always_loaded: false,
    };
    let entry = CatalogEntry {
        asset_id: id,
        type_name: type_name.into(),
        content_group: group.id,
        offset: 0,
        compressed_size: bytes.len() as u32,
        uncompressed_size: bytes.len() as u32,
        dependencies: Vec::new(),
        keys: vec![format!("project://{}", AudioReflectSettings::DOCUMENT_PATH)],
        labels: Vec::new(),
    };
    let mut provider = MemoryProvider::new();
    provider.insert(id, bytes);
    let server = app.world.resource_mut::<AssetServer>();
    server.add_catalog(DocumentCatalog {
        entries: [entry],
        group,
    });
    server.add_provider(provider);
    id
}

fn mount(app: &mut App, text: &str) -> AssetId {
    mount_as(app, AudioReflectSettings::TYPE_NAME, text)
}

fn change_file(app: &App, id: AssetId, text: &str) -> Result<(), AssetError> {
    app.world
        .resource::<AssetServer>()
        .perform_reload(id, &baked(text))
}

/// Run frames until `done`, since a document loads off the frame.
fn run_until(app: &mut App, what: &str, done: impl Fn(&AudioState) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        app.run_once();
        if done(&app.world.resource::<AudioState>()) {
            return;
        }
        assert!(Instant::now() < deadline, "never: {what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn level(level_db: f32) -> f32 {
    10f32.powf(level_db / 20.0)
}

fn heard_at(app: &App, voice: VoiceId, level_db: f32) -> bool {
    let gains = tap_gains(app, voice);
    gains.len() == WALLS
        && gains
            .iter()
            .all(|gain| (gain - level(level_db)).abs() < 1e-5)
}

/// A voice in a walled room, in a project whose settings are all still to come.
fn scene() -> (App, VoiceId) {
    let mut app = offline_app();
    set_listener(&app, LISTENER);
    spawn(&mut app, walled(HALL));
    let voice = play_at(&mut app, SOURCE);
    (app, voice)
}

fn wait_heard_at(app: &mut App, voice: VoiceId, level_db: f32) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !heard_at(app, voice, level_db) {
        assert!(
            Instant::now() < deadline,
            "never heard at {level_db} dB: {:?}",
            tap_gains(app, voice)
        );
        app.run_once();
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_project_without_the_document_keeps_the_defaults_and_says_nothing() {
    let (mut app, voice) = scene();
    for _ in 0..5 {
        app.run_once();
    }
    let audio = app.world.resource::<AudioState>();
    assert_eq!(
        *audio.reflection_settings(),
        AudioReflectSettings::default()
    );
    assert_eq!(audio.reflection_settings_issue(), None);
    assert!(audio.voice_reflections(voice).is_empty());
}

#[test]
fn the_file_sets_the_reflections_at_startup_and_when_it_changes() {
    let (mut app, voice) = scene();
    app.run_once();
    assert!(tap_gains(&app, voice).is_empty());

    // The catalog mounts after the plugin has built and run.
    let id = mount(&mut app, &file(-6.0));
    wait_heard_at(&mut app, voice, -6.0);
    assert_eq!(
        app.world
            .resource::<AudioState>()
            .reflection_settings()
            .level_db,
        -6.0
    );

    change_file(&app, id, &file(-12.0)).unwrap();
    wait_heard_at(&mut app, voice, -12.0);
    assert_eq!(
        app.world
            .resource::<AudioState>()
            .reflection_settings_issue(),
        None
    );
}

#[test]
fn an_invalid_file_keeps_the_last_good_settings_and_says_why() {
    let (mut app, voice) = scene();
    let id = mount(&mut app, &file(-6.0));
    wait_heard_at(&mut app, voice, -6.0);
    let good = *app.world.resource::<AudioState>().reflection_settings();

    change_file(
        &app,
        id,
        "enabled = true\nmax_order = 9\nlevel_db = -30.0\n",
    )
    .unwrap_err();
    run_until(&mut app, "the refusal is said", |audio| {
        audio.reflection_settings_issue().is_some()
    });
    // The failure's event lasts a frame, and what it said lasts past that.
    for _ in 0..5 {
        app.run_once();
    }
    {
        let audio = app.world.resource::<AudioState>();
        let issue = audio.reflection_settings_issue().unwrap();
        assert!(
            issue.contains("max_order: must be between 1 and 4"),
            "{issue}"
        );
        assert_eq!(*audio.reflection_settings(), good);
    }
    assert!(heard_at(&app, voice, -6.0));

    change_file(&app, id, &file(-12.0)).unwrap();
    wait_heard_at(&mut app, voice, -12.0);
    run_until(&mut app, "the refusal is taken back", |audio| {
        audio.reflection_settings_issue().is_none()
    });
}

#[test]
fn an_invalid_file_at_startup_leaves_the_defaults_and_says_why() {
    let (mut app, voice) = scene();
    mount(&mut app, "enabled = true\nmax_distance = -1.0\n");
    run_until(&mut app, "the refusal is said", |audio| {
        audio.reflection_settings_issue().is_some()
    });
    let audio = app.world.resource::<AudioState>();
    let issue = audio.reflection_settings_issue().unwrap();
    assert!(
        issue.contains("max_distance: must be finite and positive"),
        "{issue}"
    );
    assert_eq!(
        *audio.reflection_settings(),
        AudioReflectSettings::default()
    );
    assert!(audio.voice_reflections(voice).is_empty());
}

#[test]
fn a_file_of_another_type_at_the_path_says_why() {
    let (mut app, _) = scene();
    mount_as(&mut app, "acacia.audio.audioevent", &file(-6.0));
    run_until(&mut app, "the refusal is said", |audio| {
        audio.reflection_settings_issue().is_some()
    });
    let audio = app.world.resource::<AudioState>();
    assert_eq!(
        *audio.reflection_settings(),
        AudioReflectSettings::default()
    );
}

#[test]
fn a_live_edit_holds_until_the_file_next_changes() {
    let (mut app, voice) = scene();
    let id = mount(&mut app, &file(-6.0));
    wait_heard_at(&mut app, voice, -6.0);

    let live = AudioReflectSettings {
        level_db: -3.0,
        ..*app.world.resource::<AudioState>().reflection_settings()
    };
    app.world
        .resource_mut::<AudioState>()
        .set_reflection_settings(live)
        .unwrap();
    for _ in 0..5 {
        app.run_once();
    }
    assert!(heard_at(&app, voice, -3.0));

    change_file(&app, id, &file(-12.0)).unwrap();
    wait_heard_at(&mut app, voice, -12.0);
}
