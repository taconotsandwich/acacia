# The behavior contract, one step per promise. Each step names one test exactly, so a test
# that is gone or ignored runs nothing and fails its step. crates/acacia-dev-catalog pins the list.

# Behavior lifecycle: a running task that succeeds
[private]
[group("behavior"), group("any")]
[metadata("id=behavior.lifecycle.success", "timeout=600", "host=any", "kind=libtest")]
behavior-lifecycle-success:
    cargo test --locked -p acacia-behavior --lib vm::tests::lifecycle::a_running_task_that_succeeds_exits_once_with_its_status -- --exact

# Behavior lifecycle: a task that fails
[private]
[group("behavior"), group("any")]
[metadata("id=behavior.lifecycle.failure", "timeout=600", "host=any", "kind=libtest")]
behavior-lifecycle-failure:
    cargo test --locked -p acacia-behavior --lib vm::tests::lifecycle::a_failing_task_exits_once_and_fails_its_parent -- --exact

# Behavior lifecycle: a task that completes on entry
[private]
[group("behavior"), group("any")]
[metadata("id=behavior.lifecycle.immediate-completion", "timeout=600", "host=any", "kind=libtest")]
behavior-lifecycle-immediate-completion:
    cargo test --locked -p acacia-behavior --lib vm::tests::lifecycle::immediate_success_exits_once_before_the_parent_continues -- --exact

# Behavior lifecycle: cancellation
[private]
[group("behavior"), group("any")]
[metadata("id=behavior.lifecycle.cancellation", "timeout=600", "host=any", "kind=libtest")]
behavior-lifecycle-cancellation:
    cargo test --locked -p acacia-behavior --lib vm::tests::lifecycle::stop_is_idempotent_and_rejects_causes_it_does_not_own -- --exact

# Behavior lifecycle: nested teardown
[private]
[group("behavior"), group("any")]
[metadata("id=behavior.lifecycle.nested-teardown", "timeout=600", "host=any", "kind=libtest")]
behavior-lifecycle-nested-teardown:
    cargo test --locked -p acacia-behavior --lib vm::tests::lifecycle::nested_cancellation_tears_down_children_before_parents -- --exact

# Behavior lifecycle: teardown of parallel regions
[private]
[group("behavior"), group("any")]
[metadata("id=behavior.lifecycle.parallel-teardown", "timeout=600", "host=any", "kind=libtest")]
behavior-lifecycle-parallel-teardown:
    cargo test --locked -p acacia-behavior --lib vm::tests::parallel_regions::stop_tears_both_regions_down_child_first_with_one_exit_per_activation -- --exact

# Behavior lifecycle: reset
[private]
[group("behavior"), group("any")]
[metadata("id=behavior.lifecycle.reset", "timeout=600", "host=any", "kind=libtest")]
behavior-lifecycle-reset:
    cargo test --locked -p acacia-behavior --lib vm::tests::lifecycle::restart_tears_down_and_creates_new_identities -- --exact

# Behavior lifecycle: replacement
[private]
[group("behavior"), group("any")]
[metadata("id=behavior.lifecycle.replacement", "timeout=600", "host=any", "kind=libtest")]
behavior-lifecycle-replacement:
    cargo test --locked -p acacia-behavior --lib vm::tests::lifecycle::replacement_tears_down_under_the_old_revision_before_the_new_graph_activates -- --exact

# Behavior lifecycle: root repetition
[private]
[group("behavior"), group("any")]
[metadata("id=behavior.lifecycle.root-repetition", "timeout=600", "host=any", "kind=libtest")]
behavior-lifecycle-root-repetition:
    cargo test --locked -p acacia-behavior --lib vm::tests::lifecycle::repeat_policy_keeps_evaluating_after_the_root_completes -- --exact

# Behavior lifecycle: owner destruction
[private]
[group("behavior"), group("any")]
[metadata("id=behavior.lifecycle.owner-destruction", "timeout=600", "host=any", "kind=libtest")]
behavior-lifecycle-owner-destruction:
    cargo test --locked -p acacia-behavior --lib vm::tests::lifecycle::owner_release_ends_active_tasks_and_skips_managed_code -- --exact

# Behavior lifecycle: owner destruction of a component
[private]
[group("behavior"), group("any")]
[metadata("id=behavior.lifecycle.owner-component", "timeout=600", "host=any", "kind=libtest")]
behavior-lifecycle-owner-component:
    cargo test --locked -p acacia-behavior --lib ecs::tests::owner_teardown_releases_active_tasks_without_managed_code -- --exact

# Behavior scheduling: frame and fixed ownership
[private]
[group("behavior"), group("any")]
[metadata("id=behavior.scheduling.ownership", "timeout=600", "host=any", "kind=libtest")]
behavior-scheduling-ownership:
    cargo test --locked -p acacia-behavior --lib vm::tests::clock::an_automatic_execution_refuses_every_other_source_without_evaluating -- --exact

# Behavior scheduling: feedback ordering
[private]
[group("behavior"), group("any")]
[metadata("id=behavior.scheduling.feedback-order", "timeout=600", "host=any", "kind=libtest")]
behavior-scheduling-feedback-order:
    cargo test --locked -p acacia-behavior --lib vm::tests::feedback::outcomes_arrive_in_order_before_the_next_evaluation -- --exact

# Behavior scheduling: duplicate advancement
[private]
[group("behavior"), group("any")]
[metadata("id=behavior.scheduling.duplicate-advance", "timeout=600", "host=any", "kind=libtest")]
behavior-scheduling-duplicate-advance:
    cargo test --locked -p acacia-behavior --lib vm::tests::clock::one_step_advances_an_execution_at_most_once -- --exact

# Behavior scheduling through the native ABI
[private]
[group("behavior"), group("host")]
[metadata("id=behavior.scheduling.native-abi", "timeout=900", "host=per-host", "kind=libtest")]
behavior-scheduling-native-abi:
    cargo test --locked -p acacia-scripting-ffi --lib --features acacia-behavior ffi::behavior::tests::clock::native_abi_owns_the_clock_and_queues_feedback -- --exact

# Behavior scheduling through the script lifecycle
[private]
[group("behavior"), group("host")]
[metadata("id=behavior.scheduling.script-lifecycle", "timeout=1800", "host=per-host", "kind=libtest", "resource=dotnet-output", "needs=dotnet")]
behavior-scheduling-script-lifecycle:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-script-cs --features dotnet,acacia-behavior --test script_lifecycle behavior_lifecycle::agent_brain_owns_its_clock_and_feedback_through_the_script_lifecycle -- --exact --test-threads=1

# Behavior identity: re-entered nodes
[private]
[group("behavior"), group("any")]
[metadata("id=behavior.identity.reentry", "timeout=600", "host=any", "kind=libtest")]
behavior-identity-reentry:
    cargo test --locked -p acacia-behavior --lib vm::tests::lifecycle::reentering_a_task_creates_a_new_execution_while_running_keeps_it -- --exact

# Behavior identity: stale completion after restart
[private]
[group("behavior"), group("any")]
[metadata("id=behavior.identity.stale-completion", "timeout=600", "host=any", "kind=libtest")]
behavior-identity-stale-completion:
    cargo test --locked -p acacia-behavior --lib vm::tests::feedback::outcomes_for_ended_or_unknown_activations_are_refused -- --exact

# Behavior identity: a command for another graph revision
[private]
[group("behavior"), group("any")]
[metadata("id=behavior.identity.graph-revision", "timeout=600", "host=any", "kind=libtest")]
behavior-identity-graph-revision:
    cargo test --locked -p acacia-behavior-inspection --lib tests::a_command_for_another_revision_is_refused_and_changes_nothing -- --exact

# Behavior identity: an inspection row of an older revision
[private]
[group("behavior"), group("any")]
[metadata("id=behavior.identity.inspection-revision", "timeout=600", "host=any", "kind=libtest")]
behavior-identity-inspection-revision:
    cargo test --locked -p acacia-graph-editor --features behavior --lib behavior_inspector::tests::a_row_of_an_older_revision_moves_nothing -- --exact

# Behavior identity: invalidated handles
[private]
[group("behavior"), group("any")]
[metadata("id=behavior.identity.invalidated-handle", "timeout=600", "host=any", "kind=libtest")]
behavior-identity-invalidated-handle:
    cargo test --locked -p acacia-behavior --lib ecs::tests::stale_instance_id_cannot_reach_reused_slot -- --exact

# Behavior native and managed: matching results
[private]
[group("behavior"), group("host")]
[metadata("id=behavior.native-managed.matching-results", "timeout=1800", "host=per-host", "kind=libtest", "resource=dotnet-output", "needs=dotnet")]
behavior-native-managed-matching-results:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-script-cs --features dotnet,acacia-behavior --test script_lifecycle behavior_lifecycle::behavior_regions::agent_brain_matches_a_natively_driven_execution -- --exact --test-threads=1

# Behavior native and managed: failing callbacks and lost owners
[private]
[group("behavior"), group("host")]
[metadata("id=behavior.native-managed.failing-callbacks", "timeout=1800", "host=per-host", "kind=libtest", "resource=dotnet-output", "needs=dotnet")]
behavior-native-managed-failing-callbacks:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-script-cs --features dotnet,acacia-behavior --test script_lifecycle behavior_lifecycle::agent_brain_follows_the_execution_contract_through_the_script_lifecycle -- --exact --test-threads=1

# Behavior native and managed: parallel regions
[private]
[group("behavior"), group("host")]
[metadata("id=behavior.native-managed.parallel-regions", "timeout=1800", "host=per-host", "kind=libtest", "resource=dotnet-output", "needs=dotnet")]
behavior-native-managed-parallel-regions:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-script-cs --features dotnet,acacia-behavior --test script_lifecycle behavior_lifecycle::behavior_regions::agent_brain_runs_gameplay_and_body_regions_in_parallel -- --exact --test-threads=1

# Behavior native and managed: owner cleanup through the ABI
[private]
[group("behavior"), group("host")]
[metadata("id=behavior.native-managed.owner-cleanup", "timeout=900", "host=per-host", "kind=libtest")]
behavior-native-managed-owner-cleanup:
    cargo test --locked -p acacia-scripting-ffi --lib --features acacia-behavior ffi::behavior::tests::owner_cleanup_removes_exact_instances_and_empty_component -- --exact

# Behavior native and managed: stop, pause and cleanup through the ABI
[private]
[group("behavior"), group("host")]
[metadata("id=behavior.native-managed.abi-contract", "timeout=900", "host=per-host", "kind=libtest")]
behavior-native-managed-abi-contract:
    cargo test --locked -p acacia-scripting-ffi --lib --features acacia-behavior ffi::behavior::tests::lifecycle::native_abi_stop_pause_and_cleanup_follow_the_execution_contract -- --exact

# Behavior native and managed: task exits across the ABI
[private]
[group("behavior"), group("host")]
[metadata("id=behavior.native-managed.task-exit", "timeout=900", "host=per-host", "kind=libtest")]
behavior-native-managed-task-exit:
    cargo test --locked -p acacia-scripting-ffi --lib --features acacia-behavior ffi::behavior::tests::task_exit_yield_carries_identity_status_and_cause -- --exact

# Behavior authored in the editor runs in a brain
[private]
[group("behavior"), group("host")]
[metadata("id=behavior.editor.authored-graph-runs", "timeout=1800", "host=per-host", "kind=libtest", "resource=dotnet-output", "needs=dotnet")]
behavior-editor-authored-graph-runs:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-script-cs --features dotnet,acacia-behavior --test script_lifecycle behavior_lifecycle::behavior_authored::agent_brain_runs_a_graph_authored_from_the_editor_schema -- --exact --test-threads=1
