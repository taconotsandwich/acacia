use acacia_audio_device::{Audio, AudioState};
use acacia_audio_spatial::schema::AudioReflectSettings;
use std::path::Path;

use acacia_asset::encode_asset_group;
use acacia_core::{Asset, AssetId, PackCompression};
use acacia_loader::{
    AssetError, AssetServer, BinaryCatalog, Catalog, CatalogEntry, GroupDescriptor, GroupId, LocalProvider,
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
        compression: PackCompression::None,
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
        keys: vec![format!(
            "project://{}",
            acacia_audio_spatial::engine::REFLECT_SETTINGS_PATH
        )],
        labels: Vec::new(),
    };
    let mut provider = MemoryProvider::new();
    provider.insert(id, bytes);
    let mut server = app.world.resource_mut::<AssetServer>();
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

/// Pack the document as a build does, then mount the result as a shipped game
/// does: a catalog and a group file under the game's data directory.
fn ship(app: &mut App, data: &Path, text: &str) {
    let id = AssetId::new();
    let bytes = baked(text);
    let packed = encode_asset_group(PackCompression::None, &[(id, bytes.as_slice())]).unwrap();
    let record = &packed.records()[0];
    let group = GroupDescriptor {
        id: GroupId(1),
        file: "groups/default.group".into(),
        compression: PackCompression::None,
        always_loaded: false,
    };
    let entry = CatalogEntry {
        asset_id: id,
        type_name: AudioReflectSettings::TYPE_NAME.into(),
        content_group: group.id,
        offset: record.offset,
        compressed_size: record.compressed_size,
        uncompressed_size: bytes.len() as u32,
        dependencies: Vec::new(),
        keys: vec![format!(
            "project://{}",
            acacia_audio_spatial::engine::REFLECT_SETTINGS_PATH
        )],
        labels: Vec::new(),
    };
    std::fs::create_dir_all(data.join("groups")).unwrap();
    std::fs::write(data.join(&group.file), packed.as_bytes()).unwrap();
    let catalog = BinaryCatalog::encode(&[entry], &[group]).unwrap();
    std::fs::write(data.join("catalog.bin"), catalog).unwrap();

    let catalog = std::fs::read(data.join("catalog.bin")).unwrap();
    let mut server = app.world.resource_mut::<AssetServer>();
    server.add_catalog(BinaryCatalog::from_bytes(&catalog).unwrap());
    server.add_provider(LocalProvider::new(data));
}

fn change_file(app: &App, id: AssetId, text: &str) -> Result<(), AssetError> {
    app.world.resource::<AssetServer>().perform_reload(id, &baked(text))
}

/// Run frames until `done`, since a document loads off the frame.
fn run_until(app: &mut App, what: &str, done: impl Fn(&AudioState) -> bool) {
    crate::workloads::wait::wait_until(what, None, || {
        app.run_once();
        if done(AudioState::of(&app.world.resource::<Audio>())) {
            return Some(());
        }

        None
    })
}

fn level(level_db: f32) -> f32 {
    10f32.powf(level_db / 20.0)
}

fn heard_at(app: &App, voice: AudioVoiceId, level_db: f32) -> bool {
    let gains = tap_gains(app, voice);
    gains.len() == WALLS && gains.iter().all(|gain| (gain - level(level_db)).abs() < 1e-5)
}

/// A voice in a walled room, in a project whose settings are all still to come.
fn scene() -> (App, AudioVoiceId) {
    let mut app = offline_app();
    set_listener(&app, LISTENER);
    spawn_walled(&mut app, room("Hall"), HALL);
    let voice = play_at(&mut app, SOURCE);
    (app, voice)
}

fn wait_heard_at(app: &mut App, voice: AudioVoiceId, level_db: f32) {
    crate::workloads::wait::wait_until(&format!("voice did not reach {level_db} dB"), None, || {
        if heard_at(app, voice, level_db) {
            return Some(());
        }

        app.run_once();

        None
    });
}

/// The settled mean of each output channel. The voice is constant, so what it
/// and its reflections put there adds up sample for sample.
fn rendered(app: &mut App) -> [f32; 2] {
    app.run_once();
    render(app, 19_200);
    let samples = render(app, 4_800);
    [0, 1].map(|channel| {
        let sum: f32 = samples.iter().skip(channel).step_by(2).sum();
        sum / 4_800.0
    })
}

/// What a game shipped with the document at `level_db` renders.
fn shipped_at(level_db: f32) -> [f32; 2] {
    let data = tempfile::tempdir().unwrap();
    let (mut app, voice) = scene();
    ship(&mut app, data.path(), &file(level_db));
    wait_heard_at(&mut app, voice, level_db);
    rendered(&mut app)
}

#[test]
fn a_shipped_game_renders_the_reflections_its_packed_file_was_edited_to() {
    let (mut app, _) = scene();
    let plain = rendered(&mut app);

    let before = shipped_at(-6.0);
    let after = shipped_at(-18.0);
    for channel in 0..2 {
        let reflected = before[channel] - plain[channel];
        assert!(reflected.abs() > 1e-3, "channel {channel}: {reflected}");
        let edited = (after[channel] - plain[channel]) / reflected;
        let expected = level(-18.0) / level(-6.0);
        assert!(
            (edited - expected).abs() < 1e-3,
            "channel {channel}: {edited} != {expected}"
        );
    }
}

#[test]
fn a_project_without_the_document_keeps_the_defaults_and_says_nothing() {
    let (mut app, voice) = scene();
    for _ in 0..5 {
        app.run_once();
    }
    let audio_audio = app.world.resource::<Audio>();
    let audio = AudioState::of(&audio_audio);
    assert_eq!(*audio.reflection_settings(), AudioReflectSettings::default());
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
        AudioState::of(&app.world.resource::<Audio>())
            .reflection_settings()
            .level_db,
        -6.0
    );

    change_file(&app, id, &file(-12.0)).unwrap();
    wait_heard_at(&mut app, voice, -12.0);
    assert_eq!(
        AudioState::of(&app.world.resource::<Audio>()).reflection_settings_issue(),
        None
    );
}

#[test]
fn an_invalid_file_keeps_the_last_good_settings_and_says_why() {
    let (mut app, voice) = scene();
    let id = mount(&mut app, &file(-6.0));
    wait_heard_at(&mut app, voice, -6.0);
    let good = *AudioState::of(&app.world.resource::<Audio>()).reflection_settings();

    change_file(&app, id, "enabled = true\nmax_order = 9\nlevel_db = -30.0\n").unwrap_err();
    run_until(&mut app, "the refusal is said", |audio| {
        audio.reflection_settings_issue().is_some()
    });
    // The failure's event lasts a frame, and what it said lasts past that.
    for _ in 0..5 {
        app.run_once();
    }
    {
        let audio_audio = app.world.resource::<Audio>();
        let audio = AudioState::of(&audio_audio);
        let issue = audio.reflection_settings_issue().unwrap();
        assert!(issue.contains("max_order: must be between 1 and 4"), "{issue}");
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
fn a_change_that_follows_a_refused_one_before_the_next_frame_takes_the_refusal_back() {
    let (mut app, voice) = scene();
    let id = mount(&mut app, &file(-6.0));
    wait_heard_at(&mut app, voice, -6.0);

    // The good change is in force at the next frame; the refusal and the
    // reload that replaced it are read, in that order, a frame later.
    change_file(&app, id, "enabled = true\nmax_order = 9\nlevel_db = -30.0\n").unwrap_err();
    change_file(&app, id, &file(-12.0)).unwrap();
    wait_heard_at(&mut app, voice, -12.0);
    for _ in 0..5 {
        app.run_once();
    }
    let audio_audio = app.world.resource::<Audio>();
    let audio = AudioState::of(&audio_audio);
    assert_eq!(audio.reflection_settings().level_db, -12.0);
    assert_eq!(audio.reflection_settings_issue(), None);
}

#[test]
fn an_invalid_file_at_startup_leaves_the_defaults_and_says_why() {
    let (mut app, voice) = scene();
    mount(&mut app, "enabled = true\nmax_distance = -1.0\n");
    run_until(&mut app, "the refusal is said", |audio| {
        audio.reflection_settings_issue().is_some()
    });
    let audio_audio = app.world.resource::<Audio>();
    let audio = AudioState::of(&audio_audio);
    let issue = audio.reflection_settings_issue().unwrap();
    assert!(issue.contains("max_distance: must be finite and positive"), "{issue}");
    assert_eq!(*audio.reflection_settings(), AudioReflectSettings::default());
    assert!(audio.voice_reflections(voice).is_empty());
}

#[test]
fn a_file_of_another_type_at_the_path_says_why() {
    let (mut app, _) = scene();
    mount_as(&mut app, "acacia.audio.audioevent", &file(-6.0));
    run_until(&mut app, "the refusal is said", |audio| {
        audio.reflection_settings_issue().is_some()
    });
    let audio_audio = app.world.resource::<Audio>();
    let audio = AudioState::of(&audio_audio);
    assert_eq!(*audio.reflection_settings(), AudioReflectSettings::default());
}

#[test]
fn a_live_edit_holds_until_the_file_next_changes() {
    let (mut app, voice) = scene();
    let id = mount(&mut app, &file(-6.0));
    wait_heard_at(&mut app, voice, -6.0);

    let live = AudioReflectSettings {
        level_db: -3.0,
        ..*AudioState::of(&app.world.resource::<Audio>()).reflection_settings()
    };
    AudioState::of_mut(&mut app.world.resource_mut::<Audio>())
        .set_reflection_settings(live)
        .unwrap();
    for _ in 0..5 {
        app.run_once();
    }
    assert!(heard_at(&app, voice, -3.0));

    change_file(&app, id, &file(-12.0)).unwrap();
    wait_heard_at(&mut app, voice, -12.0);
}
