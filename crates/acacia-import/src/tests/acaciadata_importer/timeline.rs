use super::*;
use crate::TIMELINE_ASSET_TYPE;
use crate::acaciadata_importer::timeline::TIMELINE_IMPORTER_ACTION;
use acacia_asset::{
    AssetKey, ImportActionIdentity, ImportAssetDependency, ImportPrimaryInput, ImportTarget, ImporterActionIdentity,
    ImporterImplementation, ImporterSettings, hash_file,
};
use acacia_import_core::source::AcaciaDataSource;
use acacia_import_core::typed::bake_typed_acaciadata;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

const CUE: &str = "project://audio/cue.wav";
const MUSIC: &str = "project://audio/music.ogg";
const GLOW: &str = "project://textures/glow.png";

const AUDIO: &str = r#"type = "acacia.timeline.timeline"
schema = "acacia.timeline"
duration = 4
markers = []

[[bindings]]
id = "Speaker"
kind = "Entity"
required = true

[[tracks]]
id = "track-cue"
name = "Cue"
type = "Audio"
binding = "Speaker"

[[tracks.clips]]
id = "clip-cue"
start = 0.0
duration = 1.0
sound = "project://audio/cue.wav"
fade_out = 0.25

[[tracks.clips]]
id = "clip-silent"
start = 1.0
duration = 1.0
sound = ""

[[tracks]]
id = "track-music"
name = "Music"
type = "Audio"
binding = "Speaker"

[[tracks.clips]]
id = "clip-music"
start = 0.0
duration = 4.0
sound = "project://audio/music.ogg"

[[groups]]
id = "group-music"
name = "Music"
tracks = ["track-music"]
"#;

const PLAIN: &str = r#"type = "acacia.timeline.timeline"
schema = "acacia.timeline"
duration = 4

[[bindings]]
id = "Cube"
kind = "Entity"
required = true

[[tracks]]
id = "track-position"
name = "Position"
type = "Transform3DPosition"
binding = "Cube"
muted = false
locked = false

[[tracks.clips]]
id = "clip-move"
start = 0.0
duration = 2.0
interpolation = "Linear"
keyframes = [{ time = 0.0, value = [0.0, 0.0, 0.0] }, { time = 2.0, value = [0.0, 2.0, 0.0] }]

[[tracks]]
id = "track-mode"
name = "Mode"
type = "Acacia.Engine.Tests.LampModeTrack"
binding = "Cube"

[[tracks.clips]]
id = "clip-mode"
start = 0.0
duration = 2.0
keyframes = [{ time = 0.0, value = "On" }, { time = 1.0, value = "" }]

[[tracks]]
id = "track-cue"
name = "Cue"
type = "Audio"
binding = "Cube"

[[tracks.clips]]
id = "clip-silent"
start = 0.0
duration = 1.0
sound = " "

[[markers]]
id = "marker-door"
type = "Signal"
time = 1.5
binding = "Cube"
payload = { cue = "door" }

[[groups]]
id = "group-cube"
name = "Cube"
tracks = ["track-position", "track-mode"]
"#;

fn keyframes(spark: &str) -> String {
    format!(
        r#"type = "acacia.timeline.timeline"
schema = "acacia.timeline"
duration = 2

[[bindings]]
id = "Lamp"
kind = "Entity"
required = true

[[tracks]]
id = "track-glow"
name = "Glow"
type = "Acacia.Engine.Tests.LampGlowTrack"
binding = "Lamp"

[[tracks.clips]]
id = "clip-glow"
start = 0.0
duration = 2.0
keyframes = [
    {{ time = 0.0, value = "{GLOW}" }},
    {{ time = 1.0, value = "" }},
    {{ time = 1.5, value = "{spark}" }},
]

[[tracks]]
id = "track-mode"
name = "Mode"
type = "Acacia.Engine.Tests.LampModeTrack"
binding = "Lamp"

[[tracks.clips]]
id = "clip-mode"
start = 0.0
duration = 2.0
keyframes = [{{ time = 0.0, value = "On" }}, {{ time = 1.0, value = "Blinking" }}]
"#
    )
}

struct Fixture {
    _dir: tempfile::TempDir,
    asset_root: PathBuf,
    source: PathBuf,
    timeline_id: AssetId,
    timeline_key: AssetKey,
}

impl Fixture {
    fn new(document: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let asset_root = dir.path().canonicalize().unwrap();
        let source = asset_root.join("intro.acaciadata");
        fs::write(&source, document).unwrap();
        Self {
            _dir: dir,
            asset_root,
            source,
            timeline_id: AssetId::new(),
            timeline_key: AssetKey::project("assets/intro.acaciadata").unwrap(),
        }
    }

    fn source_path(&self) -> String {
        self.source.to_string_lossy().into_owned()
    }

    fn analyze(&self, assets: &[(&str, AssetId)]) -> Result<ImportAnalysis, AssetRegistryError> {
        let mut known = BTreeMap::from([(self.timeline_key.clone(), self.timeline_id)]);
        known.extend(
            assets
                .iter()
                .map(|&(key, asset_id)| (AssetKey::parse(key).unwrap(), asset_id)),
        );
        let request = ImportAnalyzeRequest::new(
            self.timeline_id,
            self.timeline_key.clone(),
            self.source_path(),
            self.asset_root.to_string_lossy().into_owned(),
            ImporterSettings::empty(),
            ImportTarget::default(),
            known,
        )
        .unwrap();
        AcaciaDataImporter::test_default().analyze(&request)
    }

    /// Import with the action the pipeline builds from `analysis`.
    fn execute(&self, analysis: &ImportAnalysis) -> ImportResult {
        AcaciaDataImporter::test_default()
            .execute(&self.execute_request(analysis), &mut ())
            .unwrap()
    }

    fn execute_request(&self, analysis: &ImportAnalysis) -> ImportExecuteRequest {
        let mut references = HashMap::<AssetId, Vec<String>>::new();
        for (reference, asset_id) in analysis.resolved_asset_references() {
            references.entry(*asset_id).or_default().push(reference.clone());
        }
        let dependencies = references
            .into_iter()
            .map(|(asset_id, references)| ImportAssetDependency::new(asset_id, None, references).unwrap())
            .collect();
        let primary = ImportPrimaryInput::new(
            self.timeline_id,
            self.timeline_key.clone(),
            hash_file(&self.source).unwrap(),
        )
        .unwrap();
        let importer = ImporterActionIdentity::new(
            "acaciadata",
            ACACIADATA_IMPORTER_ALGORITHM,
            analysis.action_variant().to_string(),
            "acacia-import",
            "test-engine",
            ImporterImplementation::BuiltIn,
        )
        .unwrap();
        let identity = ImportActionIdentity::new(
            primary,
            Vec::new(),
            dependencies,
            ImporterSettings::empty(),
            ImportTarget::default(),
            importer,
        )
        .unwrap();
        ImportExecuteRequest::new(
            identity,
            self.source_path(),
            self.asset_root.join("cache").to_string_lossy().into_owned(),
            self.asset_root.to_string_lossy().into_owned(),
        )
        .unwrap()
    }
}

fn output_bytes(result: &ImportResult) -> Vec<u8> {
    assert_eq!(result.outputs.len(), 1);
    assert_eq!(result.outputs[0].type_name, TIMELINE_ASSET_TYPE);
    fs::read(&result.outputs[0].output_path).unwrap()
}

fn output_dependencies(result: &ImportResult) -> HashSet<AssetId> {
    result.outputs[0].dependencies.iter().copied().collect()
}

fn analysis_dependencies(analysis: &ImportAnalysis) -> HashSet<AssetId> {
    analysis.asset_dependencies().iter().copied().collect()
}

/// The runtime reads a baked reference with `AssetId.TryParse`: a hyphenated lowercase UUID.
fn assert_runtime_asset_id(value: &acacia_binary::Value, asset_id: AssetId) {
    let text = value.as_str().unwrap();
    assert_eq!(text, asset_id.to_string());
    assert_eq!(text.len(), 36);
    assert!(
        text.char_indices().all(|(index, character)| match index {
            8 | 13 | 18 | 23 => character == '-',
            _ => matches!(character, '0'..='9' | 'a'..='f'),
        }),
        "{text}"
    );
}

#[test]
fn audio_clip_sounds_bake_as_asset_ids_and_dependencies() {
    let fixture = Fixture::new(AUDIO);
    let cue = AssetId::new();
    let music = AssetId::new();
    let analysis = fixture.analyze(&[(CUE, cue), (MUSIC, music)]).unwrap();

    assert_eq!(
        analysis.action_variant(),
        format!("{ACACIADATA_IMPORTER_ALGORITHM}|{TIMELINE_IMPORTER_ACTION}")
    );
    assert_eq!(analysis_dependencies(&analysis), HashSet::from([cue, music]));
    assert_eq!(
        analysis.resolved_asset_references(),
        &BTreeMap::from([(CUE.to_string(), cue), (MUSIC.to_string(), music)])
    );

    let result = fixture.execute(&analysis);

    assert_eq!(output_dependencies(&result), HashSet::from([cue, music]));
    let bytes = output_bytes(&result);
    let baked = acacia_binary::binary_value::decode(&bytes).unwrap();
    assert_runtime_asset_id(&baked["tracks"][0]["clips"][0]["sound"], cue);
    assert_runtime_asset_id(&baked["tracks"][1]["clips"][0]["sound"], music);
    let mut expected: acacia_binary::Value = toml::from_str(AUDIO).unwrap();
    expected["tracks"][0]["clips"][0]["sound"] = cue.to_string().into();
    expected["tracks"][1]["clips"][0]["sound"] = music.to_string().into();
    assert_eq!(bytes, acacia_binary::binary_value::encode(&expected).unwrap());
}

#[test]
fn keyframe_asset_references_bake_as_ids_and_enum_names_pass_through() {
    let glow = AssetId::new();
    let spark = AssetId::new();
    let spark_reference = spark.to_string().replace('-', "");
    let document = keyframes(&spark_reference);
    let fixture = Fixture::new(&document);
    let analysis = fixture
        .analyze(&[(GLOW, glow), ("project://textures/spark.png", spark)])
        .unwrap();

    assert_eq!(analysis_dependencies(&analysis), HashSet::from([glow, spark]));
    assert_eq!(
        analysis.resolved_asset_references(),
        &BTreeMap::from([(GLOW.to_string(), glow), (spark_reference, spark)])
    );

    let result = fixture.execute(&analysis);

    assert_eq!(output_dependencies(&result), HashSet::from([glow, spark]));
    let bytes = output_bytes(&result);
    let baked = acacia_binary::binary_value::decode(&bytes).unwrap();
    let mode = &baked["tracks"][1]["clips"][0]["keyframes"];
    assert_eq!(mode[0]["value"].as_str(), Some("On"));
    assert_eq!(mode[1]["value"].as_str(), Some("Blinking"));
    let mut expected: acacia_binary::Value = toml::from_str(&document).unwrap();
    let glow_keys = &mut expected["tracks"][0]["clips"][0]["keyframes"];
    glow_keys[0]["value"] = glow.to_string().into();
    glow_keys[2]["value"] = spark.to_string().into();
    assert_eq!(bytes, acacia_binary::binary_value::encode(&expected).unwrap());
}

#[test]
fn dangling_references_fail_naming_their_field() {
    let fixture = Fixture::new(AUDIO);
    let error = fixture.analyze(&[(MUSIC, AssetId::new())]).unwrap_err().to_string();
    let names_the_sound = |error: &str| error.contains(".sound: ") && error.contains(&format!("'{CUE}'"));
    assert!(names_the_sound(&error), "{error}");

    let context = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        fixture.source_path(),
        fixture.asset_root.join("cache").to_string_lossy().into_owned(),
        ImporterSettings::empty(),
    );
    let error = match AcaciaDataImporter::test_default().execute(&context, &mut ()) {
        Err(error) => error.to_string(),
        Ok(_) => panic!("an undeclared timeline reference must fail the import"),
    };
    assert!(names_the_sound(&error), "{error}");

    let unknown = AssetId::new().to_string();
    let fixture = Fixture::new(&keyframes(&unknown));
    let error = fixture.analyze(&[(GLOW, AssetId::new())]).unwrap_err().to_string();
    assert!(
        error.contains(".keyframes[2].value: ") && error.contains(&format!("'{unknown}'")),
        "{error}"
    );
}

#[test]
fn timelines_without_references_bake_like_generic_typed_data() {
    let fixture = Fixture::new(PLAIN);
    let analysis = fixture.analyze(&[]).unwrap();

    assert_eq!(
        analysis.action_variant(),
        format!("{ACACIADATA_IMPORTER_ALGORITHM}|{TIMELINE_IMPORTER_ACTION}")
    );
    assert!(analysis.asset_dependencies().is_empty());
    assert!(analysis.resolved_asset_references().is_empty());

    let execute = fixture.execute_request(&analysis);
    let path = fixture.source_path();
    let source = AcaciaDataSource::parse(&path, PLAIN).unwrap();
    let generic = bake_typed_acaciadata(&execute, TIMELINE_ASSET_TYPE.to_string(), source).unwrap();
    let generic = output_bytes(&generic);
    let result = AcaciaDataImporter::test_default().execute(&execute, &mut ()).unwrap();

    assert!(result.outputs[0].dependencies.is_empty());
    assert_eq!(output_bytes(&result), generic);
}

#[test]
fn timeline_clip_arrays_other_than_keyframes_are_not_scanned_as_references() {
    let source = r#"type = "acacia.timeline.timeline"
schema = "acacia.timeline"
duration = 4

[[bindings]]
id = "Cube"
kind = "Entity"
required = true

[[tracks]]
id = "track-position"
name = "Position"
type = "Transform3DPosition"

[[tracks.clips]]
id = "clip-main"
notes = [{ value = "project://assets/missing.txt" }]
"#;
    let fixture = Fixture::new(source);
    let analysis = fixture.analyze(&[]).unwrap();

    assert!(analysis.resolved_asset_references().is_empty());
}

#[test]
fn retired_ui_property_track_beside_valid_tracks_fails_analysis_and_execution() {
    let document = r##"type = "acacia.timeline.timeline"
schema = "acacia.timeline"
duration = 4

[[bindings]]
id = "Cube"
kind = "Entity"
required = true

[[tracks]]
id = "track-pos"
name = "Position"
type = "Transform3DPosition"
binding = "Cube"

[[tracks.clips]]
id = "clip-pos"
start = 0.0
duration = 2.0
keyframes = [{ time = 0.0, value = [0.0, 0.0, 0.0] }]

[[tracks]]
id = "track-cue"
name = "Cue"
type = "Audio"
binding = "Cube"

[[tracks.clips]]
id = "clip-cue"
start = 0.0
duration = 1.0
sound = "project://audio/unresolved.wav"

[[tracks]]
id = "track-16"
name = "Opacity"
type = "UiProperty"
binding = "Cube"
element = "#panel"
property = "opacity"
muted = true
locked = true

[[tracks.clips]]
id = "clip-16"
start = 0.0
duration = 1.0
keyframes = [{ time = 0.0, value = 0.0 }, { time = 1.0, value = 1.0 }]

[[tracks.clips]]
id = "clip-17"
start = 1.0
duration = 1.0
keyframes = [{ time = 0.0, value = 1.0 }]
"##;
    let fixture = Fixture::new(document);
    let expected = "acacia.timeline.timeline intro.acaciadata: track 'track-16', \
        clip 'clip-16' (tracks[2].clips[0]), clip 'clip-17' (tracks[2].clips[1]): \
        UiProperty clips were removed. Animate the element in CSS.";

    let analyze_err = fixture.analyze(&[]).unwrap_err().to_string();
    assert!(analyze_err.contains(expected), "{analyze_err}");

    let execute_req = acacia_import_test_support::requests::execute_request(
        fixture.timeline_id,
        fixture.source_path(),
        fixture.asset_root.join("cache").to_string_lossy().into_owned(),
        ImporterSettings::empty(),
    );
    let execute_err = AcaciaDataImporter::test_default()
        .execute(&execute_req, &mut ())
        .unwrap_err()
        .to_string();
    assert!(execute_err.contains(expected), "{execute_err}");
}

#[test]
fn empty_and_unnamed_retired_ui_property_tracks_report_explicit_diagnostics() {
    let document = r#"type = "acacia.timeline.timeline"
schema = "acacia.timeline"
duration = 2

[[tracks]]
id = "track-empty"
type = "UiProperty"
clips = []

[[tracks]]
type = "UiProperty"

[[tracks]]
type = "UiProperty"

[[tracks.clips]]
start = 0.0
duration = 1.0
"#;
    let fixture = Fixture::new(document);
    let err = fixture.analyze(&[]).unwrap_err().to_string();
    assert!(
        err.contains("track 'track-empty' (tracks[0]): empty track; UiProperty tracks were removed."),
        "{err}"
    );
    assert!(
        err.contains("tracks[1]: empty track; UiProperty tracks were removed."),
        "{err}"
    );
    assert!(
        err.contains("tracks[2].clips[0]: UiProperty clips were removed. Animate the element in CSS."),
        "{err}"
    );
}

#[test]
fn timeline_action_variant_invalidates_older_cached_timeline_imports_only() {
    let fixture = Fixture::new(PLAIN);
    let analysis = fixture.analyze(&[]).unwrap();
    let legacy_variant = format!("{ACACIADATA_IMPORTER_ALGORITHM}|type:acacia.timeline.timeline");
    assert_ne!(analysis.action_variant(), legacy_variant);

    let other_source = fixture.asset_root.join("other.acaciadata");
    fs::write(&other_source, "type = \"CustomData\"\nvalue = 1\n").unwrap();
    let other_id = AssetId::new();
    let other_key = AssetKey::project("assets/other.acaciadata").unwrap();
    let req = ImportAnalyzeRequest::new(
        other_id,
        other_key.clone(),
        other_source.to_string_lossy().into_owned(),
        fixture.asset_root.to_string_lossy().into_owned(),
        ImporterSettings::empty(),
        ImportTarget::default(),
        BTreeMap::from([(other_key, other_id)]),
    )
    .unwrap();
    let other_analysis = AcaciaDataImporter::test_default().analyze(&req).unwrap();
    assert_eq!(
        other_analysis.action_variant(),
        format!("{ACACIADATA_IMPORTER_ALGORITHM}|type:CustomData")
    );
}

#[test]
fn the_catalog_lists_the_timeline_asset_type_under_the_timeline_package() {
    let timeline = acacia_engine_packages::package_spec("acacia-timeline").unwrap();

    assert!(timeline.asset_types.contains(&TIMELINE_ASSET_TYPE));
}
