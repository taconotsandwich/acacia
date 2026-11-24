//! The existing fixture command selects one canonical build and publishes it;
//! its publication destinations are not executables that the command starts.

use super::effects::{Build, Effects, Env, Reader, Slot};
use super::{before, beside};
use crate::step_catalog::live_catalog_steps;
use acacia_dev_fixtures::fixtures::{FIXTURE_DEBUGINFO_ENV, Fixture};

impl Reader<'_> {
    /// Read a fully known fixture invocation from its runtime metadata. Other
    /// arguments keep the ordinary conservative source analysis.
    pub(super) fn fixture_command(
        &self,
        slot: &Slot,
        words: &[String],
        env: &Env,
        effects: &mut Effects,
        depth: usize,
    ) -> bool {
        if slot.bin != "acacia-dev-fixtures"
            || self
                .analysis
                .workspace
                .bins
                .get(&slot.bin)
                .map(String::as_str)
                != Some("acacia-dev-fixtures")
        {
            return false;
        }
        let [command, name] = words else {
            return false;
        };
        if command != "fixture" {
            return false;
        }
        let Some(fixture) = Fixture::named(name) else {
            return false;
        };
        let mut child_env = env.clone();
        child_env.extend(
            fixture
                .build_env()
                .map(|(name, value)| (name.to_owned(), Some(value.to_owned()))),
        );
        let mut args = fixture
            .build_args()
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        args.push("--message-format=json-render-diagnostics".to_owned());
        self.cargo(&args, &child_env, effects, depth + 1);
        match Slot::target(fixture.published) {
            Some(published) => {
                effects.writes.insert((
                    published,
                    Build::Opaque(format!("fixture `{}` publication", fixture.name)),
                ));
            }
            None => effects.errors.push(format!(
                "fixture `{}` publishes outside the target folder",
                fixture.name
            )),
        }
        true
    }
}

#[test]
fn a_selected_fixture_keeps_its_build_publication_and_real_conflicts() {
    use super::{Live, catalog_step, findings};
    use acacia_dev_fixtures::fixtures::{FIXTURE_TARGET, TARGET_DEVICE_RUNNER};

    let live = Live::load();
    let producer = catalog_step(
        "stage",
        None,
        &[
            "cargo",
            "run",
            "-p",
            "acacia-dev-fixtures",
            "--",
            "fixture",
            TARGET_DEVICE_RUNNER.name,
        ],
    );
    let (effects, errors) = live.effects(std::slice::from_ref(&producer));
    assert!(errors.is_empty(), "{errors:?}");
    let selected = &effects[0];
    assert_eq!(
        selected
            .uses
            .keys()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        ["target/debug/acacia-dev-fixtures"]
    );
    let child = format!("{FIXTURE_TARGET}/debug/acacia-target-device-runner");
    let expected = std::collections::BTreeSet::from([
        "target/debug/acacia-dev-fixtures".to_owned(),
        child.clone(),
        TARGET_DEVICE_RUNNER.published.to_owned(),
    ]);
    assert_eq!(
        selected
            .writes
            .iter()
            .map(|(slot, _)| slot.to_string())
            .collect::<std::collections::BTreeSet<_>>(),
        expected
    );
    assert!(selected.writes.iter().any(|(slot, build)| {
        slot.to_string() == child
            && matches!(build, Build::Cargo { env, .. }
                if env.contains(&format!("{FIXTURE_DEBUGINFO_ENV}=0")))
    }));

    let consumer = catalog_step("published-reader", None, &[TARGET_DEVICE_RUNNER.published]);
    let mut steps = [producer.clone(), consumer];
    let (effects, errors) = live.effects(&steps);
    assert!(errors.is_empty(), "{errors:?}");
    assert!(findings(&steps, &effects, true).contains(&format!(
        "published-reader and stage: {}",
        TARGET_DEVICE_RUNNER.published
    )));
    steps[1].dependencies.push(producer.id.clone());
    assert!(findings(&steps, &effects, true).is_empty());

    let changed_build = catalog_step(
        "different-dev-build",
        None,
        &[
            "env",
            "CARGO_PROFILE_DEV_DEBUG=0",
            "cargo",
            "build",
            "-p",
            "acacia-dev-fixtures",
        ],
    );
    let steps = [producer, changed_build];
    let (effects, errors) = live.effects(&steps);
    assert!(errors.is_empty(), "{errors:?}");
    assert!(
        findings(&steps, &effects, true).contains(
            &"stage and different-dev-build: target/debug/acacia-dev-fixtures".to_owned()
        )
    );

    let reader = Reader {
        root: &live.root,
        inventory: &live.inventory,
        dump: Some(&live.dump),
        analysis: &live.analysis,
    };
    let outer = Slot::target("target/debug/acacia-dev-fixtures").unwrap();
    for args in [
        vec![],
        vec!["fixture"],
        vec!["fixture", "unknown"],
        vec!["fixture", TARGET_DEVICE_RUNNER.name, "extra"],
        vec!["other", TARGET_DEVICE_RUNNER.name],
    ] {
        let words = args.into_iter().map(str::to_owned).collect::<Vec<_>>();
        assert!(!reader.fixture_command(&outer, &words, &Env::new(), &mut Effects::default(), 0,));
    }
}

#[test]
fn host_breadth_waits_for_the_compiled_child_it_executes() {
    let steps = live_catalog_steps();
    let host = steps
        .iter()
        .find(|step| step.id == "breadth.acacia-editor-host")
        .unwrap();
    let producer = steps
        .iter()
        .find(|step| step.id == "editor.play-child-fixture")
        .unwrap();
    assert!(host.dependencies.contains(&producer.id));
    assert!(
        host.dependencies
            .iter()
            .any(|id| id == "import.fixture-worker")
    );
    assert_eq!(host.probes, ["gpu-adapter-hardware"]);
    assert!(host.resources.iter().any(|resource| resource == "gpu"));
    assert_eq!(
        host.env.get("ACACIA_PLAY_CHILD_PATH"),
        Some(&crate::step_catalog::EnvValue::Workspace(
            acacia_dev_fixtures::fixtures::PLAY_CHILD
                .published
                .to_owned()
        ))
    );
    assert_eq!(beside(host, producer, &before(&steps)), (false, false));

    // Removing this real producer edge restores overlap on both hosts.
    let mut missing = steps.clone();
    let host_at = missing.iter().position(|step| step.id == host.id).unwrap();
    missing[host_at]
        .dependencies
        .retain(|id| id != &producer.id);
    assert_eq!(
        beside(&missing[host_at], producer, &before(&missing)),
        (true, true)
    );
}

#[test]
fn cli_breadth_waits_for_the_play_child_its_tests_launch() {
    let steps = live_catalog_steps();
    let cli = steps
        .iter()
        .find(|step| step.id == "breadth.acacia-editor-cli")
        .unwrap();
    for producer in ["import.fixture-worker", "editor.play-child-fixture"] {
        assert!(cli.dependencies.iter().any(|id| id == producer));
    }
    assert_eq!(
        cli.env.get("ACACIA_PLAY_CHILD_PATH"),
        Some(&crate::step_catalog::EnvValue::Workspace(
            acacia_dev_fixtures::fixtures::PLAY_CHILD
                .published
                .to_owned()
        ))
    );
}

#[test]
fn cli_session_breadth_waits_for_the_managed_editor_its_sessions_load() {
    use crate::step_catalog::EnvValue;

    let steps = live_catalog_steps();
    let sessions = steps
        .iter()
        .find(|step| step.id == "breadth.acacia-cli.editor-sessions")
        .unwrap();
    for producer in [
        "import.fixture-worker",
        "editor.play-child-fixture",
        "editor.managed-declarations",
    ] {
        assert!(sessions.dependencies.iter().any(|id| id == producer));
    }
    assert_eq!(
        sessions.env.get("ACACIA_EDITOR_DOTNET_DIR"),
        Some(&EnvValue::Workspace(
            "target/acacia-dev/editor-declarations/bin/Acacia.Editor/debug".to_owned()
        ))
    );
    assert!(
        sessions
            .resources
            .iter()
            .any(|resource| resource == "dotnet-output")
    );
}

#[test]
fn ui_breadth_waits_for_the_worker_and_managed_editor_its_tests_read() {
    use crate::step_catalog::EnvValue;

    let steps = live_catalog_steps();
    for ui in steps.iter().filter(|step| {
        step.id == "breadth.acacia-editor-ui" || step.id.starts_with("breadth.acacia-editor-ui.")
    }) {
        for producer in ["import.fixture-worker", "editor.managed-declarations"] {
            assert!(ui.dependencies.iter().any(|id| id == producer));
        }
        assert_eq!(
            ui.env.get("ACACIA_IMPORT_FIXTURE_WORKER_PATH"),
            Some(&EnvValue::Workspace(
                acacia_dev_fixtures::fixtures::IMPORT_WORKER
                    .published
                    .to_owned()
            ))
        );
        assert_eq!(
            ui.env.get("ACACIA_EDITOR_DOTNET_DIR"),
            Some(&EnvValue::Workspace(
                "target/acacia-dev/editor-declarations/bin/Acacia.Editor/debug".to_owned()
            ))
        );
        assert_eq!(
        ui.env.get("ACACIA_EDITOR_SOURCE_GENERATOR_PATH"),
        Some(&EnvValue::Workspace(
            "target/acacia-dev/editor-declarations/bin/Acacia.SourceGenerator/debug/Acacia.SourceGenerator.dll".to_owned()
        ))
    );
        // The declarations step removes the output these tests load while it
        // rebuilds it, and the tests start dotnet builds of their own.
        assert!(
            ui.resources
                .iter()
                .any(|resource| resource == "dotnet-output")
        );
    }
}
