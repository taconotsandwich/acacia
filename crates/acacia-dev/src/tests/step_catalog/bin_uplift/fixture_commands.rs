//! The existing fixture command selects one canonical build and publishes it;
//! its publication destinations are not executables that the command starts.

use super::effects::{Build, Effects, Env, Reader, Slot};
use crate::fixtures::{Fixture, FIXTURE_DEBUGINFO_ENV};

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
        if slot.bin != "acacia-dev"
            || self
                .analysis
                .workspace
                .bins
                .get(&slot.bin)
                .map(String::as_str)
                != Some("acacia-dev")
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
        child_env.insert(FIXTURE_DEBUGINFO_ENV.to_owned(), Some("0".to_owned()));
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
    use super::{catalog_step, findings, Live};
    use crate::fixtures::{FIXTURE_TARGET, TARGET_DEVICE_RUNNER};

    let live = Live::load();
    let producer = catalog_step(
        "stage",
        None,
        &[
            "cargo",
            "run",
            "-p",
            "acacia-dev",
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
        ["target/debug/acacia-dev"]
    );
    let child = format!("{FIXTURE_TARGET}/debug/acacia-target-device-runner");
    let expected = std::collections::BTreeSet::from([
        "target/debug/acacia-dev".to_owned(),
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
            "acacia-dev",
        ],
    );
    let steps = [producer, changed_build];
    let (effects, errors) = live.effects(&steps);
    assert!(errors.is_empty(), "{errors:?}");
    assert!(findings(&steps, &effects, true)
        .contains(&"stage and different-dev-build: target/debug/acacia-dev".to_owned()));

    let reader = Reader {
        root: &live.root,
        inventory: &live.inventory,
        dump: Some(&live.dump),
        analysis: &live.analysis,
    };
    let outer = Slot::target("target/debug/acacia-dev").unwrap();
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
