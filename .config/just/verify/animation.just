# The animation contract, one step per promise. Each step names one test exactly, so a test that is
# gone or ignored runs nothing and fails its step. crates/acacia-dev-catalog pins the list.

# Animation playback: a finite sprite clip completes
[private]
[group("animation"), group("any")]
[metadata("id=animation.playback.finite-completion.sprite", "timeout=900", "host=any", "kind=libtest")]
animation-playback-finite-completion-sprite:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation2d --features authoring --lib animator::tests::playback::a_finite_clip_reads_completed_after_its_pulse_has_gone -- --exact

# Animation playback: a finite montage completes before its fade ends
[private]
[group("animation"), group("any")]
[metadata("id=animation.playback.finite-completion.montage", "timeout=1800", "host=any", "kind=libtest")]
animation-playback-finite-completion-montage:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib components::playback::tests::normal_completion_ends_the_result_before_the_fade_ends_the_contribution -- --exact

# Animation playback: a finite state completes and stays shown
[private]
[group("animation"), group("any")]
[metadata("id=animation.playback.finite-completion.state", "timeout=1800", "host=any", "kind=libtest")]
animation-playback-finite-completion-state:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib systems::tests::state_playback::follow_ons::a_clip_with_nothing_to_follow_completes_and_stays_shown -- --exact

# Animation playback: a looping sprite clip runs until stopped
[private]
[group("animation"), group("any")]
[metadata("id=animation.playback.looping.sprite", "timeout=900", "host=any", "kind=libtest")]
animation-playback-looping-sprite:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation2d --features authoring --lib animator::tests::playback::an_indefinite_clip_runs_until_stopped -- --exact

# Animation playback: a section linked to itself loops
[private]
[group("animation"), group("any")]
[metadata("id=animation.playback.looping.montage", "timeout=1800", "host=any", "kind=libtest")]
animation-playback-looping-montage:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib systems::timing_tests::montage_events::a_section_linked_to_itself_fires_its_marker_every_loop -- --exact

# Animation playback: a looping state keeps its follow-on waiting
[private]
[group("animation"), group("any")]
[metadata("id=animation.playback.looping.state", "timeout=1800", "host=any", "kind=libtest")]
animation-playback-looping-state:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib systems::tests::state_playback::follow_ons::a_looping_state_keeps_its_follow_on_waiting -- --exact

# Animation playback: a new sprite request interrupts the old one
[private]
[group("animation"), group("any")]
[metadata("id=animation.playback.interruption.sprite", "timeout=900", "host=any", "kind=libtest")]
animation-playback-interruption-sprite:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation2d --features authoring --lib animator::tests::playback::a_new_request_interrupts_what_it_replaces_and_withdraws_its_frame -- --exact

# Animation playback: an interrupted montage stays under its replacement
[private]
[group("animation"), group("any")]
[metadata("id=animation.playback.interruption.montage", "timeout=1800", "host=any", "kind=libtest")]
animation-playback-interruption-montage:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib systems::tests::an_outgoing_montage_stays_in_the_pose_under_its_replacement -- --exact

# Animation playback: a play during a fade leaves the old playback outgoing
[private]
[group("animation"), group("any")]
[metadata("id=animation.playback.interruption.state", "timeout=1800", "host=any", "kind=libtest")]
animation-playback-interruption-state:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib systems::tests::state_playback::a_play_during_a_played_fade_leaves_the_old_playback_outgoing -- --exact

# Animation playback: a blended replacement keeps the old pose under the new one
[private]
[group("animation"), group("any")]
[metadata("id=animation.playback.slot-replacement.blend-out", "timeout=1800", "host=any", "kind=libtest")]
animation-playback-slot-replacement-blend-out:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib components::playback::tests::blend_out_replacement_keeps_the_old_pose_under_the_new_one_without_authority -- --exact

# Animation playback: a cut replacement drops the old pose at once
[private]
[group("animation"), group("any")]
[metadata("id=animation.playback.slot-replacement.cut", "timeout=1800", "host=any", "kind=libtest")]
animation-playback-slot-replacement-cut:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib components::playback::tests::cut_replacement_drops_the_old_pose_at_once -- --exact

# Animation playback: a rejecting slot keeps what holds it
[private]
[group("animation"), group("any")]
[metadata("id=animation.playback.slot-replacement.reject", "timeout=1800", "host=any", "kind=libtest")]
animation-playback-slot-replacement-reject:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib components::playback::tests::reject_keeps_the_playback_holding_the_slot -- --exact

# Animation playback: a cancelled montage contributes until its fade ends
[private]
[group("animation"), group("any")]
[metadata("id=animation.playback.cancel-during-blend.montage", "timeout=1800", "host=any", "kind=libtest")]
animation-playback-cancel-during-blend-montage:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib systems::tests::a_cancelled_montage_keeps_contributing_until_its_fade_ends -- --exact

# Animation playback: a stopped state lets its running fade finish
[private]
[group("animation"), group("any")]
[metadata("id=animation.playback.cancel-during-blend.state", "timeout=1800", "host=any", "kind=libtest")]
animation-playback-cancel-during-blend-state:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib systems::tests::state_playback::endings::stop_lets_a_running_fade_finish -- --exact

# Animation playback: a missing clip loses its sprite playback
[private]
[group("animation"), group("any")]
[metadata("id=animation.playback.target-loss.sprite", "timeout=900", "host=any", "kind=libtest")]
animation-playback-target-loss-sprite:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation2d --features authoring --lib animator::tests::playback::a_missing_clip_loses_the_playback -- --exact

# Animation playback: a failed montage asset reads target lost
[private]
[group("animation"), group("any")]
[metadata("id=animation.playback.target-loss.montage", "timeout=1800", "host=any", "kind=libtest")]
animation-playback-target-loss-montage:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib systems::tests::a_failed_montage_asset_ends_its_playback_as_target_lost -- --exact

# Animation playback: a reload without the state loses its playback
[private]
[group("animation"), group("any")]
[metadata("id=animation.playback.target-loss.state", "timeout=1800", "host=any", "kind=libtest")]
animation-playback-target-loss-state:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib systems::tests::state_playback::endings::a_reload_without_the_state_loses_its_playback_on_the_next_evaluation -- --exact

# Animation playback: results stay until retention is exceeded
[private]
[group("animation"), group("any")]
[metadata("id=animation.playback.retained-results.core", "timeout=600", "host=any", "kind=libtest")]
animation-playback-retained-results-core:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-core --lib playback::tests::results_stay_until_retention_is_exceeded_then_read_unknown_oldest_first -- --exact

# Animation playback: sprite results are bounded
[private]
[group("animation"), group("any")]
[metadata("id=animation.playback.retained-results.sprite", "timeout=900", "host=any", "kind=libtest")]
animation-playback-retained-results-sprite:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation2d --features authoring --lib animator::tests::playback::results_are_bounded -- --exact

# Animation playback: montage results outlive updates until released
[private]
[group("animation"), group("any")]
[metadata("id=animation.playback.retained-results.montage", "timeout=1800", "host=any", "kind=libtest")]
animation-playback-retained-results-montage:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib components::playback::tests::results_outlive_many_updates_and_release_reclaims_them -- --exact

# Animation playback: a stop after the end keeps the state's result
[private]
[group("animation"), group("any")]
[metadata("id=animation.playback.retained-results.state", "timeout=1800", "host=any", "kind=libtest")]
animation-playback-retained-results-state:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib systems::tests::state_playback::endings::stop_after_a_playback_ended_keeps_its_result -- --exact

# Animation scheduling: the fixed clock owns its ticks and a frame only interpolates
[private]
[group("animation"), group("any")]
[metadata("id=animation.scheduling.frame-fixed.fixed-clock", "timeout=1800", "host=any", "kind=libtest")]
animation-scheduling-frame-fixed-fixed-clock:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib systems::timing_tests::fixed_clock_runs_exact_ticks_and_interpolates_without_mutating_pose -- --exact

# Animation scheduling: a render frame advances nothing
[private]
[group("animation"), group("any")]
[metadata("id=animation.scheduling.frame-fixed.render-frame", "timeout=1800", "host=any", "kind=libtest")]
animation-scheduling-frame-fixed-render-frame:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib systems::timing_tests::state_playback::a_render_frame_applies_no_request_and_advances_nothing -- --exact

# Animation scheduling: a play waits for the next evaluation
[private]
[group("animation"), group("any")]
[metadata("id=animation.scheduling.feedback.play-waits", "timeout=1800", "host=any", "kind=libtest")]
animation-scheduling-feedback-play-waits:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib systems::tests::state_playback::a_play_waits_for_the_next_evaluation -- --exact

# Animation scheduling: a follow-on starts on the update its clip ends
[private]
[group("animation"), group("any")]
[metadata("id=animation.scheduling.feedback.follow-on", "timeout=1800", "host=any", "kind=libtest")]
animation-scheduling-feedback-follow-on:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib systems::tests::state_playback::follow_ons::a_follow_on_starts_on_the_update_the_clip_ends -- --exact

# Animation scheduling: deferred plays keep their handles in call order
[private]
[group("animation"), group("host")]
[metadata("id=animation.scheduling.feedback.call-order", "timeout=1800", "host=per-host", "kind=libtest")]
animation-scheduling-feedback-call-order:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-scripting-ffi --features acacia-animation2d,acacia-animation3d,acacia-behavior --lib ffi::animation::playback::tests::deferred_plays_keep_their_own_handles_in_call_order -- --exact

# Animation scheduling: animation runs after managed callbacks
[private]
[group("animation"), group("host")]
[metadata("id=animation.scheduling.feedback.after-managed", "timeout=1800", "host=per-host", "kind=libtest")]
animation-scheduling-feedback-after-managed:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-scripting-ffi --features acacia-animation2d,acacia-animation3d,acacia-behavior --lib lifecycle_graph::tests::animation_runs_after_managed_callbacks_across_reconciliation -- --exact

# Animation scheduling: a managed observer sees the finish on its own frame
[private]
[group("animation"), group("host")]
[metadata("id=animation.scheduling.feedback.managed-observes", "timeout=1800", "host=per-host", "resource=dotnet-output", "kind=dotnet", "needs=dotnet")]
[env("ACACIA_REQUIRE_NATIVE_FFI", "1")]
[env("DOTNET_CLI_UI_LANGUAGE", "en-US")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
[env("AcaciaWorkspaceTargetDir", justfile_directory() / "target/acacia-dev/managed-native-ffi")]
animation-scheduling-feedback-managed-observes: fast-managed-native-ffi
    dotnet test dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj --nologo -p:AcaciaEditor=true -p:VSTestNoBuild=false --filter FullyQualifiedName=Acacia.Engine.Tests.SpriteTaskTests.ObservingTheFinishSeesTheFrameItHappensOn --logger 'console;verbosity=detailed'

# Animation scheduling: repeated redraws advance nothing
[private]
[group("animation"), group("any")]
[metadata("id=animation.scheduling.no-duplicate-advance.redraw", "timeout=1800", "host=any", "kind=libtest")]
animation-scheduling-no-duplicate-advance-redraw:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib systems::timing_tests::repeated_redraws_do_not_advance_or_reapply_simulation -- --exact

# Animation scheduling: registering twice does not double the ticks
[private]
[group("animation"), group("any")]
[metadata("id=animation.scheduling.no-duplicate-advance.registration", "timeout=1800", "host=any", "kind=libtest")]
animation-scheduling-no-duplicate-advance-registration:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib systems::timing_tests::repeated_runtime_plugin_registration_does_not_duplicate_ticks -- --exact

# Animation identity: restart enters a state again and continue keeps its clock
[private]
[group("animation"), group("any")]
[metadata("id=animation.identity.re-entered.restart", "timeout=1800", "host=any", "kind=libtest")]
animation-identity-re-entered-restart:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib systems::tests::state_playback::restart_enters_the_state_again_and_continue_keeps_its_clock -- --exact

# Animation identity: a looping state restarts on each entry
[private]
[group("animation"), group("any")]
[metadata("id=animation.identity.re-entered.entry", "timeout=1800", "host=any", "kind=libtest")]
animation-identity-re-entered-entry:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib graph::eval::tests::playback_channel::entry::a_looping_state_restarts_on_each_entry -- --exact

# Animation identity: entering a state restarts its nested channel
[private]
[group("animation"), group("any")]
[metadata("id=animation.identity.re-entered.nested", "timeout=1800", "host=any", "kind=libtest")]
animation-identity-re-entered-nested:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib graph::eval::tests::playback_channel::nested::entering_a_state_restarts_its_nested_channel -- --exact

# Animation identity: a handle passed over reads unknown
[private]
[group("animation"), group("any")]
[metadata("id=animation.identity.stale-completion.passed-over", "timeout=600", "host=any", "kind=libtest")]
animation-identity-stale-completion-passed-over:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-core --lib playback::tests::a_queued_handle_passed_over_by_a_later_begin_reads_unknown -- --exact

# Animation identity: resetting the graph state loses what played on it
[private]
[group("animation"), group("any")]
[metadata("id=animation.identity.stale-completion.reset", "timeout=1800", "host=any", "kind=libtest")]
animation-identity-stale-completion-reset:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib systems::tests::state_playback::endings::resetting_the_graph_state_loses_what_played_on_it -- --exact

# Animation identity: a new play on a key releases what it held
[private]
[group("animation"), group("host")]
[metadata("id=animation.identity.stale-completion.managed-key", "timeout=1800", "host=per-host", "resource=dotnet-output", "kind=dotnet", "needs=dotnet")]
[env("ACACIA_REQUIRE_NATIVE_FFI", "1")]
[env("DOTNET_CLI_UI_LANGUAGE", "en-US")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
[env("AcaciaWorkspaceTargetDir", justfile_directory() / "target/acacia-dev/managed-native-ffi")]
animation-identity-stale-completion-managed-key: fast-managed-native-ffi
    dotnet test dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj --nologo -p:AcaciaEditor=true -p:VSTestNoBuild=false --filter FullyQualifiedName=Acacia.Engine.Tests.PlaybackTaskTests.ANewPlayOnAKeyReleasesWhatItHeld --logger 'console;verbosity=detailed'

# Animation identity: changing the graph loses what played on it
[private]
[group("animation"), group("any")]
[metadata("id=animation.identity.graph-revision.changed", "timeout=1800", "host=any", "kind=libtest")]
animation-identity-graph-revision-changed:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib systems::tests::state_playback::endings::changing_the_graph_loses_what_played_on_it -- --exact

# Animation identity: a reload of the same channel keeps what plays
[private]
[group("animation"), group("any")]
[metadata("id=animation.identity.graph-revision.same-channel", "timeout=1800", "host=any", "kind=libtest")]
animation-identity-graph-revision-same-channel:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib systems::tests::state_playback::endings::a_reload_of_the_same_channel_keeps_what_plays -- --exact

# Animation identity: hot reload matches nodes by identity
[private]
[group("animation"), group("any")]
[metadata("id=animation.identity.graph-revision.node-identity", "timeout=1800", "host=any", "kind=libtest")]
animation-identity-graph-revision-node-identity:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib graph::hot_reload::tests::test_transfer_state_matches_node_identity_not_offsets -- --exact

# Animation identity: an invalid sprite handle reads unknown
[private]
[group("animation"), group("host")]
[metadata("id=animation.identity.invalidated-handle.sprite", "timeout=1800", "host=per-host", "kind=libtest")]
animation-identity-invalidated-handle-sprite:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-scripting-ffi --features acacia-animation2d,acacia-animation3d,acacia-behavior --lib ffi::animator2d::tests::owned::an_invalid_handle_reads_unknown -- --exact

# Animation identity: an empty montage handle reads unknown
[private]
[group("animation"), group("host")]
[metadata("id=animation.identity.invalidated-handle.montage", "timeout=1800", "host=per-host", "kind=libtest")]
animation-identity-invalidated-handle-montage:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-scripting-ffi --features acacia-animation2d,acacia-animation3d,acacia-behavior --lib ffi::animation::playback::tests::an_empty_handle_reads_unknown_even_on_a_gone_target -- --exact

# Animation identity: begin refuses handles it did not issue
[private]
[group("animation"), group("any")]
[metadata("id=animation.identity.invalidated-handle.foreign", "timeout=600", "host=any", "kind=libtest")]
animation-identity-invalidated-handle-foreign:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-core --lib playback::tests::begin_refuses_handles_it_did_not_issue_or_already_saw -- --exact

# Animation identity: handles replay from a restored checkpoint
[private]
[group("animation"), group("any")]
[metadata("id=animation.identity.invalidated-handle.checkpoint", "timeout=1800", "host=any", "kind=libtest")]
animation-identity-invalidated-handle-checkpoint:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib components::state::tests::a_handle_issued_after_a_checkpoint_is_issued_again_after_restore -- --exact

# Animation identity: an invalid managed sprite handle reads unknown
[private]
[group("animation"), group("host")]
[metadata("id=animation.identity.invalidated-handle.managed-sprite", "timeout=1800", "host=per-host", "resource=dotnet-output", "kind=dotnet", "needs=dotnet")]
[env("ACACIA_REQUIRE_NATIVE_FFI", "1")]
[env("DOTNET_CLI_UI_LANGUAGE", "en-US")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
[env("AcaciaWorkspaceTargetDir", justfile_directory() / "target/acacia-dev/managed-native-ffi")]
animation-identity-invalidated-handle-managed-sprite: fast-managed-native-ffi
    dotnet test dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj --nologo -p:AcaciaEditor=true -p:VSTestNoBuild=false --filter FullyQualifiedName=Acacia.Engine.Tests.SpritePlaybackTests.AnInvalidHandleReadsUnknownWithoutCrossingToNative --logger 'console;verbosity=detailed'

# Animation identity: an invalid managed pose handle reads unknown
[private]
[group("animation"), group("host")]
[metadata("id=animation.identity.invalidated-handle.managed-pose", "timeout=1800", "host=per-host", "resource=dotnet-output", "kind=dotnet", "needs=dotnet")]
[env("ACACIA_REQUIRE_NATIVE_FFI", "1")]
[env("DOTNET_CLI_UI_LANGUAGE", "en-US")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
[env("AcaciaWorkspaceTargetDir", justfile_directory() / "target/acacia-dev/managed-native-ffi")]
animation-identity-invalidated-handle-managed-pose: fast-managed-native-ffi
    dotnet test dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj --nologo -p:AcaciaEditor=true -p:VSTestNoBuild=false --filter FullyQualifiedName=Acacia.Engine.Tests.AnimationPlaybackTests.AnInvalidHandleReadsUnknownWithoutCrossingToNative --logger 'console;verbosity=detailed'

# Animation native and managed: native results carry the managed values
[private]
[group("animation"), group("host")]
[metadata("id=animation.native-managed.results.native-values", "timeout=1800", "host=per-host", "kind=libtest")]
animation-native-managed-results-native-values:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-scripting-ffi --features acacia-animation2d,acacia-animation3d,acacia-behavior --lib ffi::animation::playback::tests::numeric_results_are_the_managed_contract -- --exact

# Animation native and managed: managed results carry the native values
[private]
[group("animation"), group("host")]
[metadata("id=animation.native-managed.results.managed-values", "timeout=1800", "host=per-host", "resource=dotnet-output", "kind=dotnet", "needs=dotnet")]
[env("ACACIA_REQUIRE_NATIVE_FFI", "1")]
[env("DOTNET_CLI_UI_LANGUAGE", "en-US")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
[env("AcaciaWorkspaceTargetDir", justfile_directory() / "target/acacia-dev/managed-native-ffi")]
animation-native-managed-results-managed-values: fast-managed-native-ffi
    dotnet test dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj --nologo -p:AcaciaEditor=true -p:VSTestNoBuild=false --filter FullyQualifiedName=Acacia.Engine.Tests.AnimationPlaybackTests.EnumValuesMatchTheNativeContract --logger 'console;verbosity=detailed'

# Animation native and managed: sprite plays round trip through native
[private]
[group("animation"), group("host")]
[metadata("id=animation.native-managed.results.sprite-round-trip", "timeout=1800", "host=per-host", "resource=dotnet-output", "kind=dotnet", "needs=dotnet")]
[env("ACACIA_REQUIRE_NATIVE_FFI", "1")]
[env("DOTNET_CLI_UI_LANGUAGE", "en-US")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
[env("AcaciaWorkspaceTargetDir", justfile_directory() / "target/acacia-dev/managed-native-ffi")]
animation-native-managed-results-sprite-round-trip: fast-managed-native-ffi
    dotnet test dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj --nologo -p:AcaciaEditor=true -p:VSTestNoBuild=false --filter FullyQualifiedName=Acacia.Engine.Tests.SpritePlaybackTests.TrackedPlaysRoundTripTheirResultsThroughNative --logger 'console;verbosity=detailed'

# Animation native and managed: a sprite play completes through the native tick
[private]
[group("animation"), group("host")]
[metadata("id=animation.native-managed.results.sprite-tick", "timeout=1800", "host=per-host", "resource=dotnet-output", "kind=dotnet", "needs=dotnet")]
[env("ACACIA_REQUIRE_NATIVE_FFI", "1")]
[env("DOTNET_CLI_UI_LANGUAGE", "en-US")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
[env("AcaciaWorkspaceTargetDir", justfile_directory() / "target/acacia-dev/managed-native-ffi")]
animation-native-managed-results-sprite-tick: fast-managed-native-ffi
    dotnet test dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj --nologo -p:AcaciaEditor=true -p:VSTestNoBuild=false --filter FullyQualifiedName=Acacia.Engine.Tests.SpritePlaybackTests.ATrackedPlayCompletesThroughTheNativeTickAndStaysReadable --logger 'console;verbosity=detailed'

# Animation native and managed: pose plays round trip through native
[private]
[group("animation"), group("host")]
[metadata("id=animation.native-managed.results.pose-round-trip", "timeout=1800", "host=per-host", "resource=dotnet-output", "kind=dotnet", "needs=dotnet")]
[env("ACACIA_REQUIRE_NATIVE_FFI", "1")]
[env("DOTNET_CLI_UI_LANGUAGE", "en-US")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
[env("AcaciaWorkspaceTargetDir", justfile_directory() / "target/acacia-dev/managed-native-ffi")]
animation-native-managed-results-pose-round-trip: fast-managed-native-ffi
    dotnet test dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj --nologo -p:AcaciaEditor=true -p:VSTestNoBuild=false --filter FullyQualifiedName=Acacia.Engine.Tests.PoseTaskTests.DirectPlayThenAndSeekRoundTripThroughNative --logger 'console;verbosity=detailed'

# Animation native and managed: a throwing exit still stops every clip
[private]
[group("animation"), group("host")]
[metadata("id=animation.native-managed.callback-failure.stop", "timeout=1800", "host=per-host", "resource=dotnet-output", "kind=dotnet", "needs=dotnet")]
[env("ACACIA_REQUIRE_NATIVE_FFI", "1")]
[env("DOTNET_CLI_UI_LANGUAGE", "en-US")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
[env("AcaciaWorkspaceTargetDir", justfile_directory() / "target/acacia-dev/managed-native-ffi")]
animation-native-managed-callback-failure-stop: fast-managed-native-ffi
    dotnet test dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj --nologo -p:AcaciaEditor=true -p:VSTestNoBuild=false --filter FullyQualifiedName=Acacia.Engine.Tests.TimelineCallbackFailureTests.StopWithAnExitThatThrows_StillStopsAndExitsEveryClip --logger 'console;verbosity=detailed'

# Animation native and managed: a throwing tick still moves the head
[private]
[group("animation"), group("host")]
[metadata("id=animation.native-managed.callback-failure.tick", "timeout=1800", "host=per-host", "resource=dotnet-output", "kind=dotnet", "needs=dotnet")]
[env("ACACIA_REQUIRE_NATIVE_FFI", "1")]
[env("DOTNET_CLI_UI_LANGUAGE", "en-US")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
[env("AcaciaWorkspaceTargetDir", justfile_directory() / "target/acacia-dev/managed-native-ffi")]
animation-native-managed-callback-failure-tick: fast-managed-native-ffi
    dotnet test dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj --nologo -p:AcaciaEditor=true -p:VSTestNoBuild=false --filter FullyQualifiedName=Acacia.Engine.Tests.TimelineCallbackFailureTests.TickThatThrows_StillMovesTheHead_AndTheNextTickNeitherRepeatsNorThrows --logger 'console;verbosity=detailed'

# Animation native and managed: releasing a sprite owner stops and reclaims
[private]
[group("animation"), group("host")]
[metadata("id=animation.native-managed.owner-gone.sprite-release", "timeout=1800", "host=per-host", "kind=libtest")]
animation-native-managed-owner-gone-sprite-release:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-scripting-ffi --features acacia-animation2d,acacia-animation3d,acacia-behavior --lib ffi::animator2d::tests::owned::releasing_the_owner_stops_and_reclaims -- --exact

# Animation native and managed: a gone sprite target reads target lost and cleans up
[private]
[group("animation"), group("host")]
[metadata("id=animation.native-managed.owner-gone.sprite-target", "timeout=1800", "host=per-host", "kind=libtest")]
animation-native-managed-owner-gone-sprite-target:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-scripting-ffi --features acacia-animation2d,acacia-animation3d,acacia-behavior --lib ffi::animator2d::tests::owned::a_target_that_is_gone_reads_target_lost_and_cleanup_succeeds -- --exact

# Animation native and managed: an ending owner stops its montage as authored
[private]
[group("animation"), group("host")]
[metadata("id=animation.native-managed.owner-gone.montage-owner", "timeout=1800", "host=per-host", "kind=libtest")]
animation-native-managed-owner-gone-montage-owner:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-scripting-ffi --features acacia-animation2d,acacia-animation3d,acacia-behavior --lib ffi::animation::playback::tests::an_owner_ending_stops_its_playback_as_the_montage_authored -- --exact

# Animation native and managed: a gone montage target reads target lost and cleans up
[private]
[group("animation"), group("host")]
[metadata("id=animation.native-managed.owner-gone.montage-target", "timeout=1800", "host=per-host", "kind=libtest")]
animation-native-managed-owner-gone-montage-target:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-scripting-ffi --features acacia-animation2d,acacia-animation3d,acacia-behavior --lib ffi::animation::playback::tests::a_gone_target_reads_target_lost_and_cleanup_still_succeeds -- --exact

# Animation native and managed: a managed owner releases through native
[private]
[group("animation"), group("host")]
[metadata("id=animation.native-managed.owner-gone.managed-sprite-release", "timeout=1800", "host=per-host", "resource=dotnet-output", "kind=dotnet", "needs=dotnet")]
[env("ACACIA_REQUIRE_NATIVE_FFI", "1")]
[env("DOTNET_CLI_UI_LANGUAGE", "en-US")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
[env("AcaciaWorkspaceTargetDir", justfile_directory() / "target/acacia-dev/managed-native-ffi")]
animation-native-managed-owner-gone-managed-sprite-release: fast-managed-native-ffi
    dotnet test dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj --nologo -p:AcaciaEditor=true -p:VSTestNoBuild=false --filter FullyQualifiedName=Acacia.Engine.Tests.SpritePlaybackTests.ReleasingAnOwnerStopsAndReclaimsThroughNative --logger 'console;verbosity=detailed'

# Animation native and managed: stopping a behavior releases its sprite playback
[private]
[group("animation"), group("host")]
[metadata("id=animation.native-managed.owner-gone.managed-sprite-stop", "timeout=1800", "host=per-host", "resource=dotnet-output", "kind=dotnet", "needs=dotnet")]
[env("ACACIA_REQUIRE_NATIVE_FFI", "1")]
[env("DOTNET_CLI_UI_LANGUAGE", "en-US")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
[env("AcaciaWorkspaceTargetDir", justfile_directory() / "target/acacia-dev/managed-native-ffi")]
animation-native-managed-owner-gone-managed-sprite-stop: fast-managed-native-ffi
    dotnet test dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj --nologo -p:AcaciaEditor=true -p:VSTestNoBuild=false --filter FullyQualifiedName=Acacia.Engine.Tests.SpriteTaskTests.StoppingTheBehaviorStopsAndReleasesThePlayback --logger 'console;verbosity=detailed'

# Animation native and managed: stopping a behavior takes its montage out of the slot
[private]
[group("animation"), group("host")]
[metadata("id=animation.native-managed.owner-gone.managed-pose-stop", "timeout=1800", "host=per-host", "resource=dotnet-output", "kind=dotnet", "needs=dotnet")]
[env("ACACIA_REQUIRE_NATIVE_FFI", "1")]
[env("DOTNET_CLI_UI_LANGUAGE", "en-US")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
[env("AcaciaWorkspaceTargetDir", justfile_directory() / "target/acacia-dev/managed-native-ffi")]
animation-native-managed-owner-gone-managed-pose-stop: fast-managed-native-ffi
    dotnet test dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj --nologo -p:AcaciaEditor=true -p:VSTestNoBuild=false --filter FullyQualifiedName=Acacia.Engine.Tests.PoseTaskTests.StoppingTheBehaviorTakesTheMontageOutOfItsSlot --logger 'console;verbosity=detailed'

# Animation native and managed: a target destroyed mid-play fails and exits cleanly
[private]
[group("animation"), group("host")]
[metadata("id=animation.native-managed.owner-gone.managed-target", "timeout=1800", "host=per-host", "resource=dotnet-output", "kind=dotnet", "needs=dotnet")]
[env("ACACIA_REQUIRE_NATIVE_FFI", "1")]
[env("DOTNET_CLI_UI_LANGUAGE", "en-US")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
[env("AcaciaWorkspaceTargetDir", justfile_directory() / "target/acacia-dev/managed-native-ffi")]
animation-native-managed-owner-gone-managed-target: fast-managed-native-ffi
    dotnet test dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj --nologo -p:AcaciaEditor=true -p:VSTestNoBuild=false --filter FullyQualifiedName=Acacia.Engine.Tests.PlaybackTaskTests.ATargetDestroyedMidPlayFailsAndExitsCleanly --logger 'console;verbosity=detailed'

# Animation assets: a sprite clip records what it depends on
[private]
[group("animation"), group("any")]
[metadata("id=animation.assets.references.clip-dependencies", "timeout=900", "host=any", "kind=libtest")]
animation-assets-references-clip-dependencies:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation2d --features authoring --lib loader::tests::sprite_animation_clip_loader_resolves_handles_and_records_dependencies -- --exact

# Animation assets: an unknown asset is refused at managed binding
[private]
[group("animation"), group("host")]
[metadata("id=animation.assets.references.managed-binding", "timeout=1800", "host=per-host", "resource=dotnet-output", "kind=dotnet", "needs=dotnet")]
[env("ACACIA_REQUIRE_NATIVE_FFI", "1")]
[env("DOTNET_CLI_UI_LANGUAGE", "en-US")]
[env("MSBUILDDISABLENODEREUSE", "1")]
[env("UseSharedCompilation", "false")]
[env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")]
[env("AcaciaWorkspaceTargetDir", justfile_directory() / "target/acacia-dev/managed-native-ffi")]
animation-assets-references-managed-binding: fast-managed-native-ffi
    dotnet test dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj --nologo -p:AcaciaEditor=true -p:VSTestNoBuild=false --filter FullyQualifiedName=Acacia.Engine.Tests.AnimationTaskBindingTests.AnAssetNothingKnowsIsRefusedAtBinding --logger 'console;verbosity=detailed'

# Animation assets: a clip with mismatched durations is rejected
[private]
[group("animation"), group("any")]
[metadata("id=animation.assets.invalid.clip-loader", "timeout=900", "host=any", "kind=libtest")]
animation-assets-invalid-clip-loader:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation2d --features authoring --lib loader::tests::sprite_animation_clip_loader_rejects_mismatched_frame_durations -- --exact

# Animation preview: scrubbing a state fires nothing and playback after it does
[private]
[group("animation"), group("any")]
[metadata("id=animation.preview.scrub.state", "timeout=1800", "host=any", "kind=libtest")]
animation-preview-scrub-state:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib systems::timing_tests::state_playback::scrubbing_fires_nothing_and_playback_after_it_does -- --exact

# Animation preview: a silent seek fires nothing
[private]
[group("animation"), group("any")]
[metadata("id=animation.preview.scrub.silent-seek", "timeout=1800", "host=any", "kind=libtest")]
animation-preview-scrub-silent-seek:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib systems::timing_tests::state_playback::a_silent_seek_fires_nothing_and_a_range_it_lands_in_still_ends -- --exact
