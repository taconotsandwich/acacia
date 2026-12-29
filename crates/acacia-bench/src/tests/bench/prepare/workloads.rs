use super::*;

fn write(path: &Path, contents: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}

fn source_tree() -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    let status = Command::new("git")
        .args(["init", "--quiet"])
        .arg(directory.path())
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .status()
        .unwrap();
    assert!(status.success());
    write(
        &directory.path().join("Cargo.toml"),
        "[workspace]\nresolver='3'\nmembers=[]\n",
    );
    write(&directory.path().join(".gitignore"), "target/\nfixture.txt\n");
    directory
}

fn target() -> BenchmarkTarget {
    crate::test_support::registry(
        r#"
sets = ["fixture-set"]
[[targets]]
id = "shell-workload"
sets = ["fixture-set"]
runner = "command"
source = "workload"
command = ["sh", "{output}/workload/main.sh"]
metric = "count"
cases = ["fixture.shell"]
"#,
    )
    .unwrap()
    .targets
    .into_values()
    .next()
    .unwrap()
}

fn helper(root: &Path, name: &str, program: &str) {
    let directory = root.join("helpers").join(name);
    write(
        &directory.join("Cargo.toml"),
        &format!("[package]\nname='{name}'\nversion='0.1.0'\nedition='2024'\n"),
    );
    write(&directory.join("src/main.rs"), program);
}

fn fixture_tools(root: &Path) {
    write(
        &root.join("Cargo.toml"),
        "[workspace]\nresolver='3'\nmembers=['helpers/*']\n",
    );
    helper(
        root,
        "acacia-dev-fixtures",
        "fn main() { std::fs::write(std::env::args().nth(1).unwrap(), b\"fixture-data\\n\").unwrap(); }\n",
    );
    write(
        &root.join("Cargo.lock"),
        "version = 4\n[[package]]\nname = 'acacia-dev-fixtures'\nversion = '0.1.0'\n",
    );
}

fn collect(target: &BenchmarkTarget, program: &Program, raw: &Path) -> Result<super::super::execute::Batch, String> {
    super::super::execute::collect(target, program, Some(&target.cases[0]), raw)
}

#[test]
fn command_directories_receive_copied_samples_and_built_fixtures() {
    let root = source_tree();
    fixture_tools(root.path());
    let workspace_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let registry = acacia_bench::registry::BenchmarkRegistry::load(&workspace_root).unwrap();
    let sample_id = registry
        .targets
        .values()
        .find_map(|target| target.samples.first())
        .unwrap()
        .clone();
    let sample_source = super::super::registry::sample_path(&workspace_root, &sample_id).unwrap();
    copy_fixture(&sample_source, &root.path().join("samples").join(&sample_id), true).unwrap();
    let sample_manifest = format!("{sample_id}.acaprj");
    let mut target = target();
    target.samples = vec![sample_id.clone()];
    target.fixtures = vec!["input".into()];
    write(
        &root.path().join("workload/main.sh"),
        &r#"set -eu
sample=${ACACIA_BENCH_SAMPLES#*:'"'}
sample=${sample%'"}'}
IFS= read -r manifest_line < "$sample/__SAMPLE_MANIFEST__"
test -n "$manifest_line"
IFS= read -r fixture < "$ACACIA_COMMAND_FIXTURE"
test "$fixture" = fixture-data
IFS= read -r value < "$PWD/workload/inputs/value"
printf '{"case":"fixture.shell","metric":"count","value":%s}\n' "$value" > "$ACACIA_BENCH_OUTPUT"
"#
        .replace("__SAMPLE_MANIFEST__", &sample_manifest),
    );
    write(&root.path().join("workload/inputs/value"), "17\n");
    write(&root.path().join("workload/target/input"), "target is a workload input");
    write(&root.path().join("workload/.git/input"), "git is a workload input");
    let selection = BenchmarkSelection {
        targets: vec![target.clone()],
        fixtures: BTreeMap::from([(
            "input".into(),
            acacia_bench::registry::Fixture {
                build: vec!["fixture.txt".into()],
                output: "fixture.txt".into(),
                destination: "fixture-input".into(),
                environment: "ACACIA_COMMAND_FIXTURE".into(),
            },
        )]),
        ..Default::default()
    };
    let temporary = tempfile::tempdir().unwrap();
    let home = crate::test_support::namespace(temporary.path());
    build_at(root.path(), &selection, "fixture-set", None, &home).unwrap();
    let artifact = build_at(root.path(), &selection, "fixture-set", None, &home).unwrap();
    let program = &artifact.programs[0];
    assert!(!program.environment.contains_key("ACACIA_BENCH_PREPARATION_FAILED"));
    assert_eq!(
        fs::read(program.working_directory.join("workload/inputs/value")).unwrap(),
        b"17\n"
    );
    for input in ["target/input", ".git/input"] {
        assert!(!program.working_directory.join("workload").join(input).exists());
    }
    let samples: BTreeMap<String, std::path::PathBuf> = serde_json::from_str(
        program.environment["ACACIA_BENCH_SAMPLES"]
            .render()
            .unwrap()
            .to_str()
            .unwrap(),
    )
    .unwrap();
    assert!(samples[&sample_id].starts_with(&artifact.directory));
    assert_eq!(
        fs::read(samples[&sample_id].join(&sample_manifest)).unwrap(),
        fs::read(sample_source.join(&sample_manifest)).unwrap()
    );
    let batch = collect(&target, program, &home.join("raw/directory-workload")).unwrap();
    assert_eq!(batch.samples[0].id, target.cases[0]);
    assert_eq!(batch.samples[0].values, [17.0]);
    write(&root.path().join("workload/target/input"), "changed ignored input");
    let refreshed = build_at(root.path(), &selection, "fixture-set", None, &home).unwrap();
    assert_eq!(refreshed.provenance, artifact.provenance);
    assert!(
        !refreshed.programs[0]
            .working_directory
            .join("workload/target/input")
            .exists()
    );
    write(&root.path().join("workload/inputs/value"), "18\n");
    let changed = build_at(root.path(), &selection, "fixture-set", None, &home).unwrap();
    assert_ne!(changed.provenance, artifact.provenance);
    assert_eq!(
        collect(&target, &changed.programs[0], &home.join("raw/changed"))
            .unwrap()
            .samples[0]
            .values,
        [18.0]
    );
}

#[test]
fn command_output_protocol_is_enforced_when_the_program_runs() {
    for (script, expected) in [
        ("printf 'ordinary stdout\\n'\n", "no measurement records"),
        (
            "printf '%s\\n' '{\"case\":\"fixture.shell\",\"metric\":\"unregistered\",\"value\":1}' > \"$ACACIA_BENCH_OUTPUT\"\n",
            "unknown benchmark metric unregistered",
        ),
    ] {
        let root = source_tree();
        write(&root.path().join("workload/main.sh"), script);
        let target = target();
        let selection = BenchmarkSelection {
            targets: vec![target.clone()],
            ..Default::default()
        };
        let temporary = tempfile::tempdir().unwrap();
        let home = crate::test_support::namespace(temporary.path());
        let artifact = build_at(root.path(), &selection, "fixture-set", None, &home).unwrap();
        let error = match collect(&target, &artifact.programs[0], &home.join("raw/protocol")) {
            Ok(_) => panic!("invalid command protocol was accepted"),
            Err(error) => error,
        };
        assert!(error.contains(&target.id), "{error}");
        assert!(error.contains("sh"), "{error}");
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn a_failed_preparation_keeps_successful_target_caches_for_the_retry() {
    let root = source_tree();
    let script =
        "printf '%s\\n' '{\"case\":\"fixture.shell\",\"metric\":\"count\",\"value\":1}' > \"$ACACIA_BENCH_OUTPUT\"\n";
    write(&root.path().join("workload/main.sh"), script);
    write(
        &root.path().join("broken/main.sh"),
        &script.replace("fixture.shell", "fixture.recovered"),
    );
    let external = tempfile::tempdir().unwrap();
    let stamp = external.path().join("build-stamp");
    let mut complete = target();
    complete.build = Some(vec![
        "sh".into(),
        "-c".into(),
        "printf 'prepared\\n' >> \"$1\"".into(),
        "record-build".into(),
        stamp.to_str().unwrap().into(),
    ]);
    let mut broken = target();
    broken.id = "failed-preparation".into();
    broken.cases = vec!["fixture.recovered".into()].into();
    broken.source = Some("broken".into());
    broken.command = Some(vec!["sh".into(), "{output}/broken/main.sh".into()]);
    broken.build = Some(vec!["unavailable-build-command".into()]);
    let mut selection = BenchmarkSelection {
        targets: vec![broken.clone(), complete.clone()],
        ..Default::default()
    };
    let temporary = tempfile::tempdir().unwrap();
    let home = crate::test_support::namespace(temporary.path());
    let prepared = build_at(root.path(), &selection, "fixture-set", None, &home).unwrap();
    let failure = prepared
        .programs
        .iter()
        .find(|program| program.target == broken.id)
        .unwrap();
    assert!(
        failure.environment["ACACIA_BENCH_PREPARATION_FAILED"]
            .to_string()
            .contains("unavailable-build-command")
    );
    let successful = prepared
        .programs
        .iter()
        .find(|program| program.target == complete.id)
        .unwrap();
    assert_eq!(
        collect(&complete, successful, &home.join("raw/first")).unwrap().samples[0].values,
        [1.0]
    );
    let cache_path = cache::path(&home, &format!("target-{}", complete.id));
    let cached: cache::Prepared = storage::read(&cache_path).unwrap();
    assert_eq!(fs::read_to_string(&stamp).unwrap(), "prepared\n");

    selection.targets[0].build = None;
    let retried = build_at(root.path(), &selection, "fixture-set", None, &home).unwrap();
    let reused: cache::Prepared = storage::read(&cache_path).unwrap();
    assert_eq!(reused.artifact.id, cached.artifact.id);
    assert_eq!(fs::read_to_string(&stamp).unwrap(), "prepared\n");
    for target in &selection.targets {
        let program = retried
            .programs
            .iter()
            .find(|program| program.target == target.id)
            .unwrap();
        assert!(!program.environment.contains_key("ACACIA_BENCH_PREPARATION_FAILED"));
        assert_eq!(
            collect(target, program, &home.join("raw").join(&target.id))
                .unwrap()
                .samples[0]
                .values,
            [1.0]
        );
    }
}

#[test]
fn source_inventory_errors_are_not_replaced_with_a_cache_identity() {
    let root = tempfile::tempdir().unwrap();
    let error = super::super::provenance::source(root.path()).unwrap_err();
    assert!(error.contains("git ls-files failed"), "{error}");
    assert!(error.contains(root.path().to_str().unwrap()), "{error}");
}

#[test]
fn instruction_runners_build_with_the_callgrind_shim() {
    let registry = crate::test_support::registry(
        r#"
sets = ["core"]
[[targets]]
id = "cargo-instructions"
sets = ["core"]
runner = "cargo-instructions"
package = "package"
bench = "bench"
cases = ["core.instructions"]
[[targets]]
id = "callgrind"
sets = ["core"]
runner = "cargo-callgrind"
package = "package"
bench = "bench"
cases = ["core.callgrind"]
[[targets]]
id = "criterion"
sets = ["core"]
runner = "cargo-criterion"
package = "package"
bench = "bench"
metric = "nanoseconds"
cases = ["core.criterion"]
"#,
    )
    .unwrap();
    let features = |id: &str| {
        let mut target = registry.targets[id].clone();
        target.features = vec!["required".to_owned()];
        cargo_features(&target)
    };
    for id in ["cargo-instructions", "callgrind"] {
        assert_eq!(features(id), ["required", "acacia-benchmark-support/callgrind"], "{id}");
    }
    assert_eq!(features("criterion"), ["required"]);
}

#[test]
fn a_managed_benchmark_publishes_into_an_output_root_of_its_own() {
    let root = Path::new("workspace");
    let first = managed_output_root_argument(root, "audio-mix");
    let second = managed_output_root_argument(root, "ui-layout");

    assert_eq!(
        first,
        format!(
            "-p:AcaciaDotnetOutputRoot={}",
            root.join("target/acacia-dev/managed-bench/audio-mix").display()
        )
    );
    assert_ne!(first, second);
}
