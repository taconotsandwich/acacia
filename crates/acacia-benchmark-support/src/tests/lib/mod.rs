use super::*;

pub(crate) mod riff;

#[derive(Default)]
struct FakeGroup {
    ids: Vec<&'static str>,
    setup_values: Vec<u32>,
}

struct FakeBencher;

impl FakeGroup {
    fn bench_function(&mut self, id: &'static str, mut routine: impl FnMut(&mut FakeBencher)) {
        self.ids.push(id);
        routine(&mut FakeBencher);
    }

    fn bench_with_input<T>(&mut self, id: &'static str, input: &T, mut routine: impl FnMut(&mut FakeBencher, &T)) {
        self.ids.push(id);
        routine(&mut FakeBencher, input);
    }
}

#[test]
fn case_macros_register_every_literal_id() {
    let mut group = FakeGroup::default();
    criterion_case!(group, "core.single", |_bencher| {});
    criterion_parameterized_cases!(
        group,
        [("core.small", 1_u32), ("core.large", 100_u32)],
        |_bencher, _value| {},
    );
    criterion_parameterized_cases_with_setup!(
        group,
        [("core.setup", 7_u32)],
        |case_group: &mut FakeGroup, &value| case_group.setup_values.push(value),
        |_bencher, _value| {},
    );
    assert_eq!(group.ids, ["core.single", "core.small", "core.large", "core.setup"]);
    assert_eq!(group.setup_values, [7]);
}

#[test]
fn rejects_relative_or_unknown_sample_paths() {
    let error = validate_sample("sample-core", Path::new("samples/sample-core")).unwrap_err();
    assert!(matches!(
        &error,
        BenchmarkSampleError::NonAbsolutePath { id } if id == "sample-core"
    ));
    assert_eq!(
        error.to_string(),
        "benchmark sample 'sample-core' path must be absolute"
    );
    let values = BTreeMap::from([("unknown".to_string(), "/tmp/unknown".to_string())]);
    assert!(matches!(
        validate_keys(&values, &["sample-core"]),
        Err(BenchmarkSampleError::SampleSetMismatch { .. })
    ));
}

#[test]
fn requires_the_target_sample_set_exactly() {
    let values = BTreeMap::from([
        ("sample-core".to_string(), "/tmp/sample-core".to_string()),
        ("sample-3d-minimal".to_string(), "/tmp/sample-3d-minimal".to_string()),
    ]);
    assert!(validate_keys(&values, &["sample-core", "sample-3d-minimal"]).is_ok());
    assert!(validate_keys(&values, &["sample-core"]).is_err());
    assert!(validate_requested_ids(&["sample-core", "sample-core"]).is_err());
}

#[test]
fn accepts_registry_selected_sample_ids_without_an_allowlist() {
    assert!(validate_requested_ids(&["sample-new-workload"]).is_ok());
    let values = BTreeMap::from([(
        "sample-new-workload".to_string(),
        "/tmp/sample-new-workload".to_string(),
    )]);
    assert!(validate_keys(&values, &["sample-new-workload"]).is_ok());
    for id in ["", "../sample", "sample/subdir", "Sample"] {
        assert!(validate_requested_ids(&[id]).is_err(), "{id}");
    }
}

const MANIFEST: &str = "[build]\nstartup_world = \"worlds/main.world\"\n";
fn world_source(version: i64) -> String {
    format!("[node_file]\nformat_version = {version}\n")
}

/// A sample project the way `acacia-bench` stages one: a manifest, a startup
/// world and an active import generation, in a directory named after its id.
fn write_sample(parent: &Path, id: &str, world: &str) -> PathBuf {
    let root = parent.join(id);
    fs::create_dir_all(root.join("worlds")).unwrap();
    fs::write(root.join(format!("{id}.acaprj")), MANIFEST).unwrap();
    fs::write(root.join("worlds/main.world"), world).unwrap();
    ProjectImportStore::begin_write(&root).unwrap().commit().unwrap();
    root
}

fn canonical_temp_dir() -> (tempfile::TempDir, PathBuf) {
    let directory = tempfile::tempdir().unwrap();
    let parent = fs::canonicalize(directory.path()).unwrap();
    (directory, parent)
}

#[test]
fn a_staged_sample_seeds_its_workload_from_its_project_files() {
    let (_directory, parent) = canonical_temp_dir();
    let root = write_sample(&parent, "sample-core", &world_source(NODE_FILE_FORMAT));
    let registry = ProjectImportStore::open(&root).unwrap().registry().to_toml().unwrap();

    let seed = validate_sample("sample-core", &root).unwrap();

    let texts = [MANIFEST.to_string(), registry, world_source(NODE_FILE_FORMAT)];
    assert_eq!(seed, workload_seed("sample-core", &texts));
}

#[test]
fn an_absolute_path_is_checked_on_disk() {
    let (_directory, parent) = canonical_temp_dir();
    let error = validate_sample("sample-core", &parent.join("sample-core")).unwrap_err();
    assert!(matches!(
        &error,
        BenchmarkSampleError::CanonicalizeSample { id, .. } if id == "sample-core"
    ));
    assert!(
        error
            .to_string()
            .starts_with("canonicalize benchmark sample 'sample-core' "),
        "{error}"
    );
}

#[test]
fn a_sample_must_be_named_by_its_canonical_directory() {
    let (_directory, parent) = canonical_temp_dir();
    let root = write_sample(&parent, "sample-core", &world_source(NODE_FILE_FORMAT));
    let indirect = parent.join("worlds").join("..").join("sample-core");
    fs::create_dir(parent.join("worlds")).unwrap();
    let error = validate_sample("sample-core", &indirect).unwrap_err();
    assert!(matches!(
        &error,
        BenchmarkSampleError::NonCanonicalPath { id, .. } if id == "sample-core"
    ));
    let error = validate_sample("sample-other", &root).unwrap_err();
    assert!(matches!(
        &error,
        BenchmarkSampleError::DirectoryNameMismatch { id, .. } if id == "sample-other"
    ));
}

#[test]
fn a_startup_world_must_use_the_node_file_format() {
    let (_directory, parent) = canonical_temp_dir();
    let root = write_sample(&parent, "sample-core", &world_source(NODE_FILE_FORMAT + 1));
    let error = validate_sample("sample-core", &root).unwrap_err();
    assert!(matches!(
        &error,
        BenchmarkSampleError::InvalidNodeFileFormat {
            expected,
            actual: Some(actual),
            ..
        } if *expected == NODE_FILE_FORMAT && *actual == NODE_FILE_FORMAT + 1
    ));
}

#[test]
fn workload_seed_is_fnv1a_over_the_id_then_each_text() {
    assert_eq!(workload_seed("foo", &["bar".to_string()]), 0x8594_4171_f739_67e8);
    assert_eq!(
        workload_seed("fo", &["o".to_string(), "bar".to_string()]),
        0x8594_4171_f739_67e8
    );
}

#[test]
fn workload_seed_answers_only_required_samples() {
    let samples = BenchmarkSamples {
        workload_seeds: BTreeMap::from([("sample-core".to_string(), 0x5eed)]),
    };
    assert_eq!(samples.workload_seed("sample-core").unwrap(), 0x5eed);
    let error = samples.workload_seed("sample-other").unwrap_err();
    assert!(matches!(
        &error,
        BenchmarkSampleError::SampleNotRequired { id } if id == "sample-other"
    ));
    assert_eq!(
        error.to_string(),
        "sample 'sample-other' was not required during benchmark setup"
    );
}

#[test]
fn read_text_returns_the_file_and_refuses_a_blank_one() {
    let directory = tempfile::tempdir().unwrap();
    let text = directory.path().join("text.toml");
    fs::write(&text, "key = 1\n").unwrap();
    assert_eq!(read_text(&text, "project manifest").unwrap(), "key = 1\n");
    let blank = directory.path().join("blank.toml");
    fs::write(&blank, " \n\t\n").unwrap();
    let error = read_text(&blank, "project manifest").unwrap_err();
    assert!(matches!(
        &error,
        BenchmarkSampleError::EmptyFile { label, .. } if *label == "project manifest"
    ));
}
