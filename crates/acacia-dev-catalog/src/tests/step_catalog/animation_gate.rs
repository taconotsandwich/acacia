//! Every promise of the animation contract has a step, and that step can pass only by running the
//! one test that keeps the promise: its runner kind fails a run that ran no test, so a test that
//! is gone or ignored fails it, and an exact name keeps another test from standing in.

use super::*;

const PROMISES: &[&str] = &[
    // Playback.
    "animation.playback.finite-completion.sprite",
    "animation.playback.finite-completion.montage",
    "animation.playback.finite-completion.state",
    "animation.playback.looping.sprite",
    "animation.playback.looping.montage",
    "animation.playback.looping.state",
    "animation.playback.interruption.sprite",
    "animation.playback.interruption.montage",
    "animation.playback.interruption.state",
    "animation.playback.slot-replacement.blend-out",
    "animation.playback.slot-replacement.cut",
    "animation.playback.slot-replacement.reject",
    "animation.playback.cancel-during-blend.montage",
    "animation.playback.cancel-during-blend.state",
    "animation.playback.target-loss.sprite",
    "animation.playback.target-loss.montage",
    "animation.playback.target-loss.state",
    "animation.playback.retained-results.core",
    "animation.playback.retained-results.sprite",
    "animation.playback.retained-results.montage",
    "animation.playback.retained-results.state",
    // Scheduling.
    "animation.scheduling.frame-fixed.fixed-clock",
    "animation.scheduling.frame-fixed.render-frame",
    "animation.scheduling.feedback.play-waits",
    "animation.scheduling.feedback.follow-on",
    "animation.scheduling.feedback.call-order",
    "animation.scheduling.feedback.after-managed",
    "animation.scheduling.feedback.managed-observes",
    "animation.scheduling.no-duplicate-advance.redraw",
    "animation.scheduling.no-duplicate-advance.registration",
    // Identity.
    "animation.identity.re-entered.restart",
    "animation.identity.re-entered.entry",
    "animation.identity.re-entered.nested",
    "animation.identity.stale-completion.passed-over",
    "animation.identity.stale-completion.reset",
    "animation.identity.stale-completion.managed-key",
    "animation.identity.graph-revision.changed",
    "animation.identity.graph-revision.same-channel",
    "animation.identity.graph-revision.node-identity",
    "animation.identity.invalidated-handle.sprite",
    "animation.identity.invalidated-handle.montage",
    "animation.identity.invalidated-handle.foreign",
    "animation.identity.invalidated-handle.checkpoint",
    "animation.identity.invalidated-handle.managed-sprite",
    "animation.identity.invalidated-handle.managed-pose",
    // Native and managed.
    "animation.native-managed.results.native-values",
    "animation.native-managed.results.managed-values",
    "animation.native-managed.results.sprite-round-trip",
    "animation.native-managed.results.sprite-tick",
    "animation.native-managed.results.pose-round-trip",
    "animation.native-managed.callback-failure.stop",
    "animation.native-managed.callback-failure.tick",
    "animation.native-managed.owner-gone.sprite-release",
    "animation.native-managed.owner-gone.sprite-target",
    "animation.native-managed.owner-gone.montage-owner",
    "animation.native-managed.owner-gone.montage-target",
    "animation.native-managed.owner-gone.managed-sprite-release",
    "animation.native-managed.owner-gone.managed-sprite-stop",
    "animation.native-managed.owner-gone.managed-pose-stop",
    "animation.native-managed.owner-gone.managed-target",
    // Assets.
    "animation.assets.save-reopen.montage",
    "animation.assets.save-reopen.timeline",
    "animation.assets.references.broken-row",
    "animation.assets.references.used-by",
    "animation.assets.references.clip-dependencies",
    "animation.assets.references.managed-binding",
    "animation.assets.reimport.montage",
    "animation.assets.reimport.timeline",
    "animation.assets.reimport.clip-copy",
    "animation.assets.invalid.sprite-preview",
    "animation.assets.invalid.skeleton",
    "animation.assets.invalid.clip-loader",
    "animation.assets.invalid.graph-target",
    // Editor transactions.
    "animation.transactions.graph",
    "animation.transactions.frame",
    "animation.transactions.section",
    "animation.transactions.binding.task",
    "animation.transactions.binding.ik",
    "animation.transactions.key.timeline",
    "animation.transactions.key.clip",
    "animation.transactions.drag",
    // Preview.
    "animation.preview.isolation.source",
    "animation.preview.isolation.settings",
    "animation.preview.scrub.state",
    "animation.preview.scrub.silent-seek",
    "animation.preview.scrub.montage",
    "animation.preview.graph-replacement.document",
    "animation.preview.graph-replacement.clip",
    "animation.preview.close.graph",
    "animation.preview.close.montage",
    "animation.preview.close.panel",
    "animation.preview.play-exit.every-preview",
    "animation.preview.play-exit.dead-run",
    "animation.preview.play-exit.clip",
    "animation.preview.play-exit.draft",
    // Workflow.
    "animation.workflow.sprite",
    // Layers.
    "animation.layers.ordering",
    "animation.layers.mask-weights",
    "animation.layers.mask-needs-skeleton",
    "animation.layers.affected-bones",
    "animation.layers.masked-blend.extremes",
    "animation.layers.masked-blend.partial",
    "animation.layers.additive-blend",
    "animation.layers.round-trip.layer",
    "animation.layers.round-trip.additive",
    "animation.layers.round-trip.mask",
    "animation.layers.mask-survives-lod",
    // Inspection: playback.
    "animation.inspection.playback.row",
    "animation.inspection.playback.looping",
    "animation.inspection.playback.queued",
    "animation.inspection.playback.montage",
    "animation.inspection.playback.sprite-row",
    "animation.inspection.playback.sprite-direct",
    "animation.inspection.playback.sprite-paused",
    "animation.inspection.playback.sprite-replaced",
    "animation.inspection.playback.table-entries",
    "animation.inspection.playback.table-released",
    // Inspection: blending.
    "animation.inspection.blending.fade",
    "animation.inspection.blending.interruption",
    "animation.inspection.blending.no-false-interruption",
    "animation.inspection.blending.outgoing-montage",
    // Inspection: pose graph.
    "animation.inspection.pose-graph.active-nodes",
    "animation.inspection.pose-graph.parameters",
    "animation.inspection.pose-graph.revision",
    "animation.inspection.pose-graph.revision-follows-evaluation",
    "animation.inspection.pose-graph.late-install",
    "animation.inspection.pose-graph.read-only",
    "animation.inspection.pose-graph.document-revision",
    "animation.inspection.pose-graph.revision-by-content",
    // Inspection: history.
    "animation.inspection.history.start-and-end",
    "animation.inspection.history.ended-at-once",
    "animation.inspection.history.unknown-end",
    "animation.inspection.history.teardown",
    "animation.inspection.history.bounded",
    "animation.inspection.history.graph",
    "animation.inspection.history.graph-teardown",
    "animation.inspection.history.sprite",
    "animation.inspection.history.sprite-teardown",
    // Inspection: navigation.
    "animation.inspection.navigation.node-id",
    "animation.inspection.navigation.preview-entry",
    "animation.inspection.navigation.asset-entry",
    "animation.inspection.navigation.leaving-the-graph",
    "animation.inspection.navigation.unknown-node",
    "animation.inspection.navigation.game-row",
    // Inspection: preview sessions.
    "animation.inspection.preview.runtime-reading",
    "animation.inspection.preview.explicit-clock",
    "animation.inspection.preview.plays-through",
    "animation.inspection.preview.never-imported",
    "animation.inspection.preview.unmountable-assets",
    "animation.inspection.preview.missing-skeleton",
    "animation.inspection.preview.held-by-editor",
    "animation.inspection.preview.session-import",
    "animation.inspection.preview.session-clock",
    "animation.inspection.preview.no-project",
    "animation.inspection.preview.cannot-run-keeps-open",
    "animation.inspection.preview.waits-for-game",
    "animation.inspection.preview.teardown.close",
    "animation.inspection.preview.teardown.replacement",
    "animation.inspection.preview.teardown.project-change",
    "animation.inspection.preview.teardown.play-mode",
    "animation.inspection.preview.teardown.reimport",
    "animation.inspection.preview.teardown.edit",
    // Inspection: stale data.
    "animation.inspection.stale.source-changed",
    "animation.inspection.stale.old-revision-node",
    "animation.inspection.stale.earlier-session",
    "animation.inspection.stale.panel-source",
    "animation.inspection.stale.panel-selection",
    // Inspection: a running game.
    "animation.inspection.play.both-packages",
    "animation.inspection.play.one-package",
    "animation.inspection.play.no-animation",
    "animation.inspection.play.refusal",
    "animation.inspection.play.unreadable-record",
    "animation.inspection.play.compiled-child",
    "animation.inspection.play.session-playback",
    "animation.inspection.play.nothing-animating",
    "animation.inspection.play.child-navigation",
    // Inspection: the panel.
    "animation.inspection.panel.opens",
    "animation.inspection.panel.preview-routes",
    "animation.inspection.panel.close",
    "animation.inspection.panel.columns",
    "animation.inspection.panel.row-target",
    "animation.inspection.panel.not-yet-run",
    "animation.inspection.panel.refused-row",
    "animation.inspection.panel.nowhere-to-lead",
    "animation.inspection.panel.preview-states",
    "animation.inspection.panel.refused-command",
    "animation.inspection.panel.unreadable",
    "animation.inspection.panel.document-lines",
    // Authored assets in the editor panels.
    "animation.assets.sprite-clip.frames",
    "animation.assets.save-reopen.sprite-clip",
    "animation.assets.pose-graph.preview-channel",
    // Inspection: a sprite preview.
    "animation.inspection.sprite-preview.stepped-time",
    "animation.inspection.sprite-preview.zero-step",
    "animation.inspection.sprite-preview.stays-cancelled",
    "animation.inspection.sprite-preview.completion",
    "animation.inspection.sprite-preview.isolated-world",
    "animation.inspection.sprite-preview.reading",
    "animation.inspection.sprite-preview.interrupt",
    "animation.inspection.sprite-preview.interrupt-none",
    "animation.inspection.sprite-preview.row-target",
    "animation.inspection.sprite-preview.edit-followed",
    "animation.inspection.sprite-preview.teardown.close",
    "animation.inspection.sprite-preview.teardown.replacement",
    "animation.inspection.sprite-preview.teardown.play-mode",
    "animation.inspection.sprite-preview.teardown.project-change",
    // The milestones, run in CoreCLR Play.
    "coreclr.skeletal-milestone",
    "coreclr.sprite-milestone",
];

/// The tiers the dev hosts run.
const GATHERED: &[&str] = &["any", "host", "dev-only-host"];

/// Whether the words name one test, for the runner of `kind`.
fn names_one_test(kind: &str, args: &[&str]) -> bool {
    match kind {
        "dotnet" => args
            .windows(2)
            .any(|pair| pair[0] == "--filter" && pair[1].starts_with("FullyQualifiedName=")),
        _ => args.contains(&"--exact"),
    }
}

fn unenforced(steps: &[CatalogStep]) -> Vec<String> {
    let mut problems: Vec<String> = PROMISES
        .iter()
        .filter_map(|id| {
            let Some(step) = steps.iter().find(|step| step.id == *id) else {
                return Some(format!("{id}: no step keeps it"));
            };
            let kind = step.kind.as_deref();
            let problem = if !matches!(kind, Some("libtest" | "dotnet")) {
                "its step can pass without running a test"
            } else if !names_one_test(kind.unwrap_or_default(), &step.args()) {
                "its step does not name one test exactly"
            } else if kind == Some("dotnet")
                && step.env.get("ACACIA_REQUIRE_NATIVE_FFI")
                    != Some(&EnvValue::Literal("1".to_owned()))
            {
                "its test can return early without the native library"
            } else if !step
                .tiers
                .iter()
                .any(|tier| GATHERED.contains(&tier.as_str()))
            {
                "no gathered tier runs its step"
            } else {
                return None;
            };
            Some(format!("{id}: {problem}"))
        })
        .collect();
    problems.extend(
        steps
            .iter()
            .filter(|step| step.tiers.iter().any(|tier| tier == "animation"))
            .filter(|step| !PROMISES.contains(&step.id.as_str()))
            .map(|step| format!("{}: its test is not a promise", step.id)),
    );
    problems
}

#[test]
fn every_animation_promise_has_a_step_that_must_run_its_test() {
    assert_eq!(unenforced(&live_catalog_steps()), Vec::<String>::new());
}

#[test]
fn a_promise_whose_step_is_gone_or_can_pass_without_its_test_is_named() {
    let steps = live_catalog_steps();
    let changed = |id: &str, change: fn(&mut CatalogStep)| {
        let mut steps = steps.clone();
        change(steps.iter_mut().find(|step| step.id == id).unwrap());
        unenforced(&steps)
    };
    let native = "animation.playback.finite-completion.sprite";
    let managed = "animation.native-managed.results.pose-round-trip";

    let gone: Vec<CatalogStep> = steps
        .iter()
        .filter(|step| step.id != native)
        .cloned()
        .collect();
    assert_eq!(unenforced(&gone), [format!("{native}: no step keeps it")]);

    assert_eq!(
        changed(native, |step| step.kind = None),
        [format!(
            "{native}: its step can pass without running a test"
        )]
    );
    assert_eq!(
        changed(native, |step| step.command.retain(|word| word != "--exact")),
        [format!("{native}: its step does not name one test exactly")]
    );
    assert_eq!(
        changed(managed, |step| {
            for word in &mut step.command {
                if word.starts_with("FullyQualifiedName=") {
                    *word = word.replacen('=', "~", 1);
                }
            }
        }),
        [format!(
            "{managed}: its step does not name one test exactly"
        )]
    );
    assert_eq!(
        changed(managed, |step| {
            step.env.remove("ACACIA_REQUIRE_NATIVE_FFI");
        }),
        [format!(
            "{managed}: its test can return early without the native library"
        )]
    );
    assert_eq!(
        changed(native, |step| step.tiers = vec!["animation".to_owned()]),
        [format!("{native}: no gathered tier runs its step")]
    );

    let mut unpinned = steps.clone();
    let mut extra = steps.iter().find(|step| step.id == native).unwrap().clone();
    extra.id = "animation.playback.unlisted".to_owned();
    unpinned.push(extra);
    assert_eq!(
        unenforced(&unpinned),
        ["animation.playback.unlisted: its test is not a promise"]
    );
}
