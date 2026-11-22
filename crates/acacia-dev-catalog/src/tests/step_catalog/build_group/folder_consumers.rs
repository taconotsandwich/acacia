use super::*;

#[test]
fn published_folders_include_their_producers_and_every_consumer() {
    let mut made = step(
        "made",
        &[
            "cargo",
            "run",
            "-p",
            "acacia-dev-fixtures",
            "--",
            "fixture",
            "import-worker",
        ],
    );
    made.tiers = owned(&["first"]);
    let early = with_env(
        step("early", &["true"]),
        "WORKER",
        EnvValue::Workspace("target/acacia-dev/import-fixture-worker/debug/worker".to_owned()),
    );
    let mut late = with_env(
        step("late", &["true"]),
        "WORKER",
        EnvValue::Literal(format!(
            "{ROOT}/target/acacia-dev/import-fixture-worker/debug/worker"
        )),
    );
    late.tiers = owned(&["second"]);
    late.env.insert(
        "CHILD".to_owned(),
        EnvValue::Workspace("target/acacia-dev/play-child-fixture/debug/child".to_owned()),
    );
    let mut implicit = step("implicit", &["true"]);
    implicit.dependencies.push("made".to_owned());
    let steps = [
        made,
        early,
        step("unrelated", &["true"]),
        late,
        implicit,
        step("quality.coverage-floor", &["just", "coverage", "check"]),
    ];
    let groups = build_groups(Path::new(ROOT), &inventory(), &steps, &|_| None);
    let members = |folder: &str| {
        groups
            .iter()
            .filter(|group| group.folders.contains(&format!("{ROOT}/{folder}")))
            .map(|group| group.id.as_str())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        members("target/acacia-dev/import-fixture-worker"),
        ["made", "early", "late", "implicit"]
    );
    assert_eq!(members("target/acacia-dev/play-child-fixture"), ["late"]);
    assert_eq!(members("target/coverage"), ["quality.coverage-floor"]);
}

pub(super) fn assert_workspace_consumers(root: &Path, steps: &[CatalogStep], groups: &[StepGroup]) {
    let folders = groups
        .iter()
        .map(|group| (group.id.as_str(), &group.folders))
        .collect::<BTreeMap<_, _>>();
    let has = |id: &str, folder: &str| {
        folders
            .get(id)
            .is_some_and(|folders| folders.contains(&root.join(folder).display().to_string()))
    };
    for fixture in acacia_dev_fixtures::fixtures::FIXTURES {
        let folder = Path::new(fixture.published)
            .components()
            .take(3)
            .collect::<std::path::PathBuf>()
            .display()
            .to_string();
        let producer = steps
            .iter()
            .find(|step| step.command.last().is_some_and(|arg| arg == fixture.name))
            .unwrap();
        assert!(has(&producer.id, &folder), "{}: {folder}", producer.id);
        for step in steps {
            if step.dependencies.contains(&producer.id)
                || crate::step_catalog::build_folder::mentions(root, step, &folder)
            {
                assert!(has(&step.id, &folder), "{}: {folder}", step.id);
            }
        }
    }
    for folder in [
        "target/coverage",
        "target/acacia-dev/import-fixture-worker",
        "target/acacia-dev/play-child-fixture",
        "target/acacia-dev/acceptance-cli",
        "target/acacia-dev/acceptance-editor-driver",
        "target/acacia-dev/acceptance-test-worker",
    ] {
        assert!(has("quality.coverage-floor", folder), "coverage: {folder}");
    }
    for (id, folder) in [
        (
            "fast.managed-package-contract",
            "target/acacia-dev/managed-contract/tool",
        ),
        (
            "fast.managed-native-ffi",
            "target/acacia-dev/managed-native-ffi",
        ),
        (
            "net.managed-native-ffi",
            "target/acacia-dev/managed-network-ffi",
        ),
        (
            "dogfood.backend-conformance",
            "target/acacia-dev/backend-conformance-cli",
        ),
        (
            "net.impairment",
            "target/acacia-dev/backend-conformance-cli",
        ),
        (
            "video.packed-lifecycle",
            "target/acacia-video/packed-lifecycle-cli",
        ),
        (
            "web.audio-input-state",
            "target/acacia-dev/audio-web-input-check",
        ),
        (
            "web.audio-output-state",
            "target/acacia-dev/audio-web-output-check",
        ),
    ] {
        assert!(has(id, folder), "{id}: {folder}");
    }
}
