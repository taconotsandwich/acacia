//! Steps whose tests play a project in the staged Play child.

use super::*;
use crate::{
    step_catalog::{CatalogStep, full_catalog_steps},
    test_support::fixture_inventory,
};

/// A step whose own command needs no engine package.
fn step(packages: &[&str]) -> CatalogStep {
    let mut step = catalog_step(
        "fixture.play",
        Some("libtest"),
        &["cargo", "test", "-p", "fixture", "--locked"],
    );
    step.play_packages = owned(packages);
    step
}

fn outcome(step: &CatalogStep, packages: &[&str]) -> RewriteOutcome {
    let profile = resolve_editor_engine_packages(packages.iter().copied()).unwrap();
    rewrite_step(step, &fixture_inventory(Vec::new()), &profile)
}

#[test]
fn a_step_is_left_out_when_the_profile_lacks_a_package_its_play_child_needs() {
    let step = step(&["acacia-behavior", "acacia-animation3d"]);
    for (packages, lacks) in [
        (&[][..], "acacia-behavior acacia-animation3d"),
        (&["acacia-ui"], "acacia-behavior acacia-animation3d"),
        (&["acacia-behavior"], "acacia-animation3d"),
        (&["acacia-animation3d"], "acacia-behavior"),
    ] {
        let reason = format!("outside profile: its Play child lacks {lacks}");
        assert_eq!(
            outcome(&step, packages),
            RewriteOutcome::LeftOut(reason),
            "{packages:?}"
        );
    }
}

#[test]
fn a_step_runs_when_the_profile_has_every_package_its_play_child_needs() {
    let step = step(&["acacia-behavior", "acacia-rendering2d"]);
    for packages in [
        &["acacia-behavior", "acacia-rendering2d"][..],
        &["acacia-behavior", "acacia-rendering2d", "acacia-ui"],
        &["acacia-behavior", "acacia-animation2d"],
    ] {
        assert_eq!(outcome(&step, packages), RewriteOutcome::Unchanged, "{packages:?}");
    }
    assert_eq!(
        rewrite_step(&step, &fixture_inventory(Vec::new()), &bundled("full")),
        RewriteOutcome::Unchanged
    );
}

/// The steps that start the staged Play child for projects every profile that
/// runs them can play.
const PLAYS_AT_ANY_PROFILE: &[&str] = &[
    "breadth.acacia-cli.editor-sessions",
    "breadth.acacia-editor-cli",
    "breadth.acacia-editor-host",
    "breadth.acacia-play-child",
    "editor.cli-session",
    "editor.declaration-reload",
    "fast.editor-host-tests",
    "fast.editor-play-tests",
    "fast.editor-runtime-tests",
    "fast.play-child-server-tests",
    "fast.play-child-tests",
];

#[test]
fn a_workspace_step_with_the_play_child_runs_only_where_its_projects_can_play() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let mut steps = full_catalog_steps(&root).unwrap();
    steps.retain(|step| step.env.contains_key("ACACIA_PLAY_CHILD_PATH"));
    let ids = |keep: fn(&CatalogStep) -> bool| {
        let kept = steps.iter().filter(|step| keep(step)).map(|step| step.id.as_str());
        kept.collect::<BTreeSet<_>>()
    };
    assert_eq!(
        ids(|step| step.play_packages.is_empty() && !step.profile_full),
        PLAYS_AT_ANY_PROFILE.iter().copied().collect::<BTreeSet<_>>(),
        "a step whose Play child needs engine packages names them in `play-packages`"
    );

    steps.retain(|step| !step.play_packages.is_empty());
    assert!(!steps.is_empty());
    for step in &steps {
        let own = step.play_packages.iter().map(String::as_str).collect::<Vec<_>>();
        let reason = format!("outside profile: its Play child lacks {}", own.join(" "));
        assert_eq!(outcome(step, &[]), RewriteOutcome::LeftOut(reason), "{}", step.id);
        assert_eq!(outcome(step, &own), RewriteOutcome::Unchanged, "{}", step.id);
    }
}
