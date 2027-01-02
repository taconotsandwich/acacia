use acacia_audio::engine::RawId as _;
#[cfg(feature = "acacia-audio")]
use acacia_audio::engine::AudioMixerInternal as _;
#[test]

fn import_preserves_preassigned_asset_ids() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();
    let fixed_id = AssetId::from_uuid(uuid::Uuid::from_u128(0x11111111_2222_3333_4444_555555555555));

    std::fs::create_dir_all(project_dir.join("assets/data")).unwrap();
    std::fs::write(project_dir.join("assets/data/payload.txt"), b"payload").unwrap();
    write_project_registry(
        project_dir,
        &format!(
            r#"
schema = {FIXTURE_REGISTRY_SCHEMA}

[[assets]]
id = "{fixed_id}"
path = "assets/data/payload.txt"
key = "project://assets/data/payload.txt"
type_name = "acacia.loader.text"
labels = []

[assets.importer]
importer_id = "copy"

[assets.importer.settings]
"#
        ),
    );
    std::fs::write(
        project_dir.join("test.acaprj"),
        r#"
[project]
[engine]
version = "0.1.0"

[engine.packages]
enabled = []
"#,
    )
    .unwrap();

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_import(&ctx).unwrap();

    let target = ctx.import_target().unwrap();
    let store = acacia_asset::ProjectImportStore::open(project_dir).unwrap();
    let import_manifest = store.manifest(&target).unwrap();
    let output = import_manifest
        .output(fixed_id)
        .expect("import manifest records the preassigned asset output");
    assert_eq!(output.asset_id, fixed_id);
    assert!(
        store
            .output_path(&target, fixed_id)
            .unwrap()
            .expect("verified output path")
            .is_file()
    );
    assert!(store.registry().lookup(fixed_id).is_some());
}

#[test]
fn import_output_index_reads_the_selected_target_manifest() {
    let dir = tempfile::tempdir().unwrap();
    let id = AssetId::new();
    let web_target = acacia_asset::ImportTarget::standard("web", ImportRole::Client).unwrap();
    let linux_target = acacia_asset::ImportTarget::standard("linux", ImportRole::Client).unwrap();

    let web_path = write_import_output(dir.path(), &web_target, id, "web-texture.ktx2", b"web");
    write_import_output(dir.path(), &linux_target, id, "linux-texture.dds", b"linux");

    let index = ImportOutputIndex::load(dir.path(), &web_target).unwrap();
    assert_eq!(index.read(id).unwrap().as_deref(), Some(b"web".as_slice()));
    assert_eq!(std::fs::read(web_path).unwrap(), b"web");
}

/// The generator compiles whatever ids the file declares; only the build
/// refuses a graph whose ids are wrong, so a project that would ship the
/// Master bus under a non-zero id has to fail here or nowhere.
#[test]
fn build_step_validates_the_project_audio_bus_graph() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    std::fs::create_dir_all(project_dir.join("settings/project")).unwrap();
    std::fs::write(
        project_dir.join("test-game.acaprj"),
        r#"
[project]
[engine]
version = "0.1.0"

[engine.packages]
enabled = []
"#,
    )
    .unwrap();
    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();

    // A project with no mixer settings has nothing to validate.
    step_validate_project_audio_buses(&ctx).unwrap();

    let config = project_dir.join(acacia_project::scaffold::PROJECT_AUDIO_MIXER_CONFIG);
    std::fs::write(
        &config,
        r#"
type = "acacia.audio.audiomixersettings"

[[buses]]
name = "Music"
id = 1
"#,
    )
    .unwrap();
    step_validate_project_audio_buses(&ctx).unwrap();

    // The root is implicit, and the runtime refuses to load a declared one.
    std::fs::write(
        &config,
        r#"
type = "acacia.audio.audiomixersettings"

[[buses]]
name = "Master"
id = 0

[[buses]]
name = "Music"
id = 1
"#,
    )
    .unwrap();
    let error = step_validate_project_audio_buses(&ctx).unwrap_err();
    assert!(
        matches!(
            error,
            BuildError::AudioBusConfig(ref inner)
                if matches!(**inner, acacia_bindgen::audio_bus_gen::AudioBusGenError::ReservedMasterBusName)
        ),
        "unexpected validation error: {error:?}"
    );
}

/// `ProjectAudioBuses` constants are compiled from what `audio_bus_gen` reads, so
/// each must name the bus the runtime mixer builds from the same document, for
/// auto ids, retired ids, the defaults, and what a new project is scaffolded with.
#[cfg(feature = "acacia-audio")]
#[test]
fn generated_bus_ids_match_the_runtime_mixer() {
    fn assert_agreement(document: &str, expected: &[(&str, u32)]) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("audio_mixer.acaciadata");
        std::fs::write(&path, document).unwrap();
        let generated = acacia_bindgen::audio_bus_gen::load_audio_bus_config(&path)
            .unwrap()
            .into_iter()
            .map(|bus| (bus.name, bus.id))
            .collect::<Vec<_>>();
        let expected = expected
            .iter()
            .map(|(name, id)| (name.to_string(), *id))
            .collect::<Vec<_>>();
        assert_eq!(generated, expected);

        let table = toml::from_str::<acacia_binary::Table>(document).unwrap();
        let config =
            <acacia_audio::AudioMixerSettings as acacia_app::SettingsProvider>::from_value_table(&table).unwrap();
        let mut app = acacia_app::App::new();
        app.world.insert_resource(config);
        app.add_plugin(acacia_loader::AssetLoaderPlugin);
        app.add_plugin(acacia_audio::AudioPlugin::without_output());
        let mixer = app.world.resource::<acacia_audio::AudioMixer>();
        for (name, id) in &generated {
            assert_eq!(
                mixer.find_bus(name),
                Some(acacia_audio::AudioBusId::from_raw(*id)),
                "generated constant {name} = {id} disagrees with the runtime mixer"
            );
        }
    }

    let defaults = [("Master", 0), ("Music", 1), ("SFX", 2), ("Voice", 3), ("UI", 4)];

    // Auto ids around an explicit id, a child path, and a retired id neither
    // side may hand out.
    assert_agreement(
        r#"
type = "acacia.audio.audiomixersettings"

[[retired_buses]]
id = 2
name = "Ambience"
replacement = "SFX"

[[buses]]
name = "Music"
id = 1

[[buses]]
name = "SFX"

[[buses]]
name = "SFX/Foley"

[[buses]]
name = "UI"
id = 7
"#,
        &[("Master", 0), ("Music", 1), ("SFX", 3), ("SFX/Foley", 4), ("UI", 7)],
    );

    // Settings that never name a bus run on the runtime defaults.
    assert_agreement("type = \"acacia.audio.audiomixersettings\"\n", &defaults);

    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("audio-buses");
    acacia_project::scaffold::create_project_with_packages(
        &project_dir,
        "audio-buses",
        acacia_project::scaffold::PackageScaffoldOptions {
            engine_packages: ["acacia-rendering3d", "acacia-audio", "acacia-script-cs"]
                .iter()
                .map(|package| package.to_string())
                .collect(),
            skip_git_init: true,
            ..Default::default()
        },
    )
    .unwrap();
    let scaffolded =
        std::fs::read_to_string(project_dir.join(acacia_project::scaffold::PROJECT_AUDIO_MIXER_CONFIG)).unwrap();
    assert_agreement(&scaffolded, &defaults);
}

#[test]
fn scaffold_project_registry_and_world_refs_are_valid() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-3d-minimal");
    let fixture = acacia_project::scaffold::sample_project_path("sample-3d-minimal").unwrap();
    copy_dir_recursive(&fixture, &project_dir).unwrap();

    let store = acacia_asset::ProjectImportStore::open(&project_dir).unwrap();
    let registry = store.registry();

    for entry in registry.all_entries() {
        let asset_path = project_dir.join(entry.path());
        assert!(
            asset_path.exists(),
            "missing scaffold project asset {} for {}",
            asset_path.display(),
            entry.id()
        );
    }

    let worlds_dir = project_dir.join("assets/worlds");
    for world_path in walk_files(&worlds_dir, WalkOptions::default()).unwrap() {
        if world_path.extension().and_then(|ext| ext.to_str()) != Some("acacia") {
            continue;
        }
        let source = std::fs::read_to_string(&world_path).unwrap();
        let value = toml::from_str::<toml::Value>(&source).unwrap();
        let mut refs = Vec::new();
        collect_asset_ids_from_toml(&value, &mut refs);
        for asset_id in refs {
            assert!(
                registry.lookup(asset_id).is_some(),
                "scaffold project world {} references unregistered asset {}",
                world_path.display(),
                asset_id
            );
        }
    }
}

fn collect_asset_ids_from_toml(value: &toml::Value, out: &mut Vec<AssetId>) {
    match value {
        toml::Value::String(value) => {
            if let Ok(id) = AssetId::from_str(value) {
                out.push(id);
            }
        }
        toml::Value::Array(values) => {
            for value in values {
                collect_asset_ids_from_toml(value, out);
            }
        }
        toml::Value::Table(values) => {
            for (key, value) in values {
                // `id`/`parent` carry node-identity UUIDs, not asset refs.
                if key == "id" || key == "parent" {
                    continue;
                }
                collect_asset_ids_from_toml(value, out);
            }
        }
        _ => {}
    }
}

#[cfg(all(feature = "acacia-rendering3d", feature = "acacia-physics3d"))]
#[test]
fn pack_complex_tree_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path();

    std::fs::create_dir_all(project_dir.join("assets/worlds")).unwrap();
    std::fs::write(
        project_dir.join("test.acaprj"),
        r#"
[project]
[engine]
version = "0.1.0"

[engine.packages]
enabled = ["acacia-rendering3d", "acacia-physics3d"]
"#,
    )
    .unwrap();

    std::fs::create_dir_all(project_dir.join("assets/node-assets")).unwrap();
    let node_asset_toml = &*format!(
        r#"[node_file]
id = "00000000-0000-0000-0000-000000000101"
name = "enemy-grunt"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-000000000110"
name = "EnemyGrunt"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components.PointLight3D]
color = [1.0, 1.0, 1.0]
intensity = 1.0
range = 10.0
casts_shadows = true
contact_shadows = false
source_radius = 0.0
shadow_resolution = 1024
"#
    );
    std::fs::write(
        project_dir.join("assets/node-assets/enemy_grunt.acacia"),
        node_asset_toml,
    )
    .unwrap();

    let tree_toml = &*format!(
        r#"[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "complex-tree"
format_version = {NODE_FORMAT}

[node_file.settings]

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "environment"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[[node]]
id = "00000000-0000-0000-0000-000000000020"
name = "player"
order = 1
dimension = "3d"
parent = "00000000-0000-0000-0000-000000000010"

[node.transform_3d]
position = [5.0, 0.0, 3.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components.MeshRenderer]
Material = "00000000-0000-0000-0000-000000000000"
ShadowCastingMode = "On"
ReceiveShadows = true

[node.components.Rigidbody3D]
body_type = "Dynamic"
gravity_scale = 1.0
linear_damping = 0.0
angular_damping = 0.05
freeze_rotation = [false, false, false]
freeze_position = [false, false, false]
ccd_enabled = false
mass_override = 80.0

[[node]]
id = "00000000-0000-0000-0000-000000000030"
name = "enemy-instance"
order = 2
dimension = "3d"
instance = "assets/node-assets/enemy_grunt.acacia"

[node.transform_3d]
position = [10.0, 0.0, -5.0]
rotation = [0.0, 0.7071, 0.0, 0.7071]
scale = [1.0, 1.0, 1.0]

[node.overrides]
schema = {FIXTURE_REGISTRY_SCHEMA}

[node.overrides.components.PointLight3D]
intensity = 50.0
"#
    );
    std::fs::write(project_dir.join("assets/worlds/complex.acacia"), tree_toml).unwrap();

    let ctx = BuildContext::new(
        project_dir,
        BuildProfile::Dev,
        TargetPlatform::Linux,
        RuntimeRole::Client,
        None,
    )
    .unwrap();
    step_pack_nodes(&ctx).unwrap();

    let bin_path = ctx.paths.product_dir().join("data/worlds/complex.bin");
    assert!(bin_path.exists());

    let bin_data = std::fs::read(&bin_path).unwrap();
    let roundtrip = acacia_node::binary::read::read_binary(&bin_data).unwrap();
    assert_eq!(roundtrip.header.name, "complex-tree");
    assert_eq!(roundtrip.nodes.len(), 3);

    assert_eq!(roundtrip.nodes[0].name, "environment".into());
    assert!(roundtrip.nodes[0].parent.is_none());

    // Packing rewrites authored component names to descriptor-id keys, so the
    // round-trip carries the stable ids the players decode, not the names.
    let authoring = acacia_import::authoring_components();
    let registry = authoring.registry();
    let mesh_renderer = registry.get_by_name("MeshRenderer").unwrap();
    let rigidbody = registry.get_by_name("Rigidbody3D").unwrap();
    let point_light = registry.get_by_name("PointLight3D").unwrap();
    let mesh_key = acacia_node::file::component_storage_key(mesh_renderer.descriptor.id);
    let rigidbody_key = acacia_node::file::component_storage_key(rigidbody.descriptor.id);
    let light_key = acacia_node::file::component_storage_key(point_light.descriptor.id);

    assert_eq!(roundtrip.nodes[1].name, "player".into());
    assert!(roundtrip.nodes[1].parent.is_some());
    assert!(roundtrip.nodes[1].components.contains_key(mesh_key.as_str()));
    assert!(roundtrip.nodes[1].components.contains_key(rigidbody_key.as_str()));

    assert_eq!(roundtrip.nodes[2].name, "enemy-instance".into());
    assert!(roundtrip.nodes[2].instance.is_none());
    assert!(roundtrip.nodes[2].overrides.is_none());
    let light_payload = &roundtrip.nodes[2].components[light_key.as_str()];
    let decoded = acacia_node::file::try_decode_component_payload(&light_key, light_payload)
        .expect("packed component payloads follow the stable fields schema");
    let fields =
        acacia_node::file::decode_component_fields(&point_light.component_descriptor, &decoded.fields).unwrap();
    assert_eq!(fields.get("intensity"), Some(&acacia_binary::Value::Float(50.0)));
}

#[test]
fn step_import_reports_ellipsis_only_when_more_than_three_unbound_assets_are_skipped() {
    const CASE: &str = "ACACIA_BUILD_SKIPPED_IMPORT_COUNT";
    if let Ok(count) = std::env::var(CASE) {
        let count: usize = count.parse().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let project_dir = dir.path();
        std::fs::create_dir_all(project_dir.join("assets/audio")).unwrap();
        let mut entries = Vec::new();
        for index in 0..count {
            let path = format!("audio/clip_{index}.wav");
            std::fs::write(project_dir.join("assets").join(&path), b"RIFF").unwrap();
            entries.push((AssetId::new(), path));
        }
        let borrowed: Vec<(AssetId, &str)> = entries.iter().map(|(id, path)| (*id, path.as_str())).collect();
        write_project_registry(project_dir, &write_registry_toml(&borrowed));
        std::fs::write(
            project_dir.join("test.acaprj"),
            r#"
[project]
[engine]
version = "0.1.0"

[engine.packages]
enabled = []

[build.host]
default = "shell"

[build.host.shell]
kind = "no-std"
"#,
        )
        .unwrap();
        let ctx = BuildContext::new(
            project_dir,
            BuildProfile::Dev,
            TargetPlatform::Linux,
            RuntimeRole::Client,
            None,
        )
        .unwrap();
        step_import(&ctx).unwrap();
        return;
    }

    let name = std::thread::current().name().unwrap().to_owned();
    for (count, expect_ellipsis) in [(3usize, false), (4usize, true)] {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &name, "--nocapture", "--test-threads=1"])
            .env(CASE, count.to_string())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "count={count} stderr={}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains(&format!("skipped {count} assets")),
            "count={count} stderr={stderr}"
        );
        assert_eq!(
            stderr.contains("    ...\n"),
            expect_ellipsis,
            "count={count} stderr={stderr}"
        );
    }
}
