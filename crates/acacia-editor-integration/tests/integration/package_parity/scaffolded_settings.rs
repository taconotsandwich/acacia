//! The engine and the C# classes of a package read the same settings files,
//! which spans every package that has settings.

use std::cell::RefCell;
use std::collections::BTreeMap;

use acacia_binary::{Table, Value};
use acacia_core::AssetId;
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_scripting_core::data_dispatch::DataDispatcher;
use acacia_scripting_core::data_store::DataAssetStore;

const PACKAGES: &[&str] = &[
    "acacia-input",
    "acacia-audio",
    "acacia-physics2d",
    "acacia-physics3d",
    "acacia-rendering3d",
];

/// The settings files a project with [`PACKAGES`] starts with that a game
/// loads, and the C# class that reads each one.
const CLASSES: [(&str, &str); 10] = [
    ("audio_mixer", "acacia.audio.audiomixersettings"),
    ("collision", "acacia.app.collisionsettings"),
    ("input", "acacia.input.inputsettings"),
    ("physics2d", "acacia.physics2d.physicssettings2d"),
    ("physics3d", "acacia.physics3d.physicssettings3d"),
    ("player", "acacia.app.playersettings"),
    ("render_layers", "acacia.app.renderlayersettings"),
    ("render_pipeline", "acacia.render.renderpipeline"),
    ("sort_layers", "acacia.render.sortlayersettings"),
    ("tags", "acacia.app.tagsettings"),
];

thread_local! {
    static MANAGED: RefCell<BTreeMap<String, Table>> = const { RefCell::new(BTreeMap::new()) };
}

unsafe extern "C" fn load_managed(
    asset_id: *const u8,
    asset_id_len: i32,
    _type_id: u64,
    payload: *const u8,
    payload_len: i32,
) -> i32 {
    // SAFETY: the data asset loader passes both pointers readable for
    // their lengths.
    let (asset_id, payload) = unsafe {
        (
            std::slice::from_raw_parts(asset_id, asset_id_len as usize),
            std::slice::from_raw_parts(payload, payload_len as usize),
        )
    };
    let Ok(Value::Table(table)) = acacia_binary::binary_value::decode(payload) else {
        return 1;
    };
    let asset_id = String::from_utf8_lossy(asset_id).into_owned();
    MANAGED.with_borrow_mut(|managed| managed.insert(asset_id, table));
    0
}

/// The settings files a new project starts with load into the native
/// settings and into the C# classes, and the physics ones hold every
/// field the engine reads.
#[test]
fn a_new_project_s_settings_load_through_both_readers() {
    crate::initialize_editor_registry();
    let directory = tempfile::tempdir().unwrap();
    let project = directory.path().join("scaffolded-settings");
    acacia_project::scaffold::create_project_with_packages(
        &project,
        "scaffolded-settings",
        acacia_project::scaffold::PackageScaffoldOptions {
            force: false,
            engine_packages: PACKAGES.iter().map(|package| (*package).to_owned()).collect(),
            skip_git_init: true,
        },
    )
    .unwrap();
    acacia_gpu_test_support::play_project_on_linked_gpu(&project);
    let mut app = RuntimePlayBackend::build_scripting_app();
    RuntimePlayBackend::apply_project_engine_packages(&mut app, &project, PACKAGES).unwrap();
    let settings = acacia_app::load_authored_runtime_settings(
        &mut app.world,
        &project,
        |_| true,
        acacia_app::UnownedProjectSettings::Reject,
    )
    .unwrap_or_else(|report| panic!("{}", report.summary()));
    let mut keys: Vec<&str> = settings.iter().map(|file| file.key.as_str()).collect();
    keys.sort_unstable();
    assert_eq!(keys, CLASSES.map(|(key, _)| key));

    let mut classes = DataAssetStore::new();
    for (type_id, (_, class)) in (1..).zip(CLASSES) {
        classes.register_type(type_id, class.to_owned());
    }
    app.world.insert_resource(classes);
    app.world.insert_resource(DataDispatcher {
        load: Some(load_managed),
        evict: None,
        reload: None,
    });
    let setting_entries: Vec<acacia_app::SettingsEntry> =
        settings.iter().map(acacia_app::SettingsEntry::from).collect();
    let cached =
        acacia_scripting_ffi::ffi::data_asset::pre_cache_settings_tables(&mut app.world, &setting_entries, &[])
            .unwrap();
    assert_eq!(cached, CLASSES.len());
    let managed = MANAGED.take();
    for (key, class) in CLASSES {
        let id = AssetId::from_stable_name(&format!("settings://{key}")).to_string();
        assert_eq!(managed[&id]["type"].as_str(), Some(class), "{key}");
    }

    let metadata = acacia_editor_manifest::project_settings_metadata();
    for key in ["physics2d", "physics3d"] {
        let fields = &metadata.iter().find(|category| category.key == key).unwrap().defaults;
        let file = settings.iter().find(|file| file.key == key).unwrap();
        let written: Vec<&String> = file
            .data
            .keys()
            .filter(|name| *name != "type" && *name != acacia_app::settings::SETTINGS_TABLE_ORDER_KEY)
            .collect();
        assert_eq!(written, fields.keys().collect::<Vec<_>>(), "{key}");
    }
}
