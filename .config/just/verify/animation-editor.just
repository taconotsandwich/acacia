# The animation contract in the editor, one step per promise. Each step names one test exactly, so a
# test that is gone or ignored runs nothing and fails its step. crates/acacia-dev-catalog pins the
# list.

# Animation assets: a montage applies, imports and keeps its source
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.assets.save-reopen.montage", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-assets-save-reopen-montage: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::montage_preview::applying_imports_the_authored_settings_and_keeps_the_source_comments -- --exact --test-threads=1

# Animation assets: a timeline's tracks and clips read back from its source
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.assets.save-reopen.timeline", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-assets-save-reopen-timeline: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib project::tests::timeline_add_track_and_clip_round_trip -- --exact --test-threads=1

# Animation assets: a broken asset reference is located on its row
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.assets.references.broken-row", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("LP_NUM_THREADS", "0")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-assets-references-broken-row: import-fixture-worker
    env -u CARGO_BUILD_TARGET -u ACACIA_ENGINE_DIR cargo test --locked -p acacia-editor-host --features import-worker-fixtures --lib editor_services::extensions::behavior_animation_binding_tests::a_referenced_asset_that_is_gone_or_of_another_type_is_located_on_its_row -- --exact --test-threads=1

# Animation assets: an asset lists the graph that references it
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.assets.references.used-by", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("LP_NUM_THREADS", "0")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-assets-references-used-by: import-fixture-worker
    env -u CARGO_BUILD_TARGET -u ACACIA_ENGINE_DIR cargo test --locked -p acacia-editor-host --features import-worker-fixtures --lib editor_services::extensions::behavior_animation_binding_tests::an_asset_lists_the_behavior_graph_that_references_it -- --exact --test-threads=1

# Animation assets: a montage preview keeps its time and requests through a reimport
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.assets.reimport.montage", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-assets-reimport-montage: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::montage_preview::reimporting_keeps_the_time_and_the_requests -- --exact --test-threads=1

# Animation assets: timeline edits survive watcher reimports
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.assets.reimport.timeline", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-assets-reimport-timeline: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib project::tests::timeline_edits_publish_before_journaling_and_survive_watcher_reimports -- --exact --test-threads=1

# Animation assets: a reimport leaves a clip's copy until it is refreshed
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.assets.reimport.clip-copy", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-assets-reimport-clip-copy: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::clip_source::a_reimport_leaves_the_copy_until_someone_refreshes_it -- --exact --test-threads=1

# Animation assets: a clip that cannot play says why
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.assets.invalid.sprite-preview", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-assets-invalid-sprite-preview: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib presentation::sprite_preview::tests::a_clip_that_cannot_play_says_why_and_recovers_when_fixed -- --exact --test-threads=1

# Animation assets: an unreadable skeleton shows as an issue
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.assets.invalid.skeleton", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-assets-invalid-skeleton: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::animation::ik::tests::a_skeleton_that_will_not_read_shows_as_an_issue_and_undoes_away -- --exact --test-threads=1

# Animation assets: an unnamable target fails the import on its row
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.assets.invalid.graph-target", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("LP_NUM_THREADS", "0")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-assets-invalid-graph-target: import-fixture-worker
    env -u CARGO_BUILD_TARGET -u ACACIA_ENGINE_DIR cargo test --locked -p acacia-editor-host --features import-worker-fixtures --lib editor_services::extensions::behavior_animation_binding_tests::a_target_no_runtime_id_can_name_fails_the_import_on_its_row -- --exact --test-threads=1

# Animation editor transactions: a graph edit undoes and redoes to exact bytes
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.transactions.graph", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-transactions-graph: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::graphs::tests::properties::graph_edit_journals_exact_bytes_and_reloads_undo_redo_session -- --exact --test-threads=1

# Animation editor transactions: a sprite frame timing edit undoes
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.transactions.frame", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-transactions-frame: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::settings_animation::session_sprite_animation_clip_timing_edit_rewrites_asset_and_refreshes_surfaces -- --exact --test-threads=1

# Animation editor transactions: a section edit undoes and redoes, and an invalid one is reported
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.transactions.section", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-transactions-section: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::montage_preview::an_invalid_draft_is_reported_and_cannot_be_applied -- --exact --test-threads=1

# Animation editor transactions: a task's parameter binding undoes and redoes
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.transactions.binding.task", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("LP_NUM_THREADS", "0")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-transactions-binding-task: import-fixture-worker
    env -u CARGO_BUILD_TARGET -u ACACIA_ENGINE_DIR cargo test --locked -p acacia-editor-host --features import-worker-fixtures --lib editor_services::extensions::behavior_animation_binding_tests::a_parameter_is_picked_from_the_graph_the_task_references_and_reaches_the_runtime -- --exact --test-threads=1

# Animation editor transactions: an IK binding and its variable undo together
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.transactions.binding.ik", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-transactions-binding-ik: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::animation::ik::tests::a_new_variable_and_its_binding_undo_together_and_keep_every_name_unique -- --exact --test-threads=1

# Animation editor transactions: a timeline key edit undoes
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.transactions.key.timeline", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-transactions-key-timeline: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::timeline_authoring::keys_run_in_the_clip_own_time_and_stay_in_order -- --exact --test-threads=1

# Animation editor transactions: a clip key edit undoes
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.transactions.key.clip", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-transactions-key-clip: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::clip_source::the_keys_of_a_copy_move_and_a_curve_keeps_its_last -- --exact --test-threads=1

# Animation editor transactions: a timeline drag commits one edit that undoes and redoes
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.transactions.drag", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-transactions-drag: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::timeline_gestures::timeline_gestures_preview_without_writes_and_commit_one_undoable_edit -- --exact --test-threads=1

# Animation preview: nothing a preview does writes its source
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.preview.isolation.source", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-preview-isolation-source: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::preview_rules::nothing_a_preview_does_writes_its_source -- --exact --test-threads=1

# Animation preview: preview search settings are not saved
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.preview.isolation.settings", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-preview-isolation-settings: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::motion_database::preview::search_settings_change_what_the_preview_finds_and_are_not_saved -- --exact --test-threads=1

# Animation preview: scrubbing back undoes a previewed interruption
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.preview.scrub.montage", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-preview-scrub-montage: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::montage_preview::an_interruption_blends_the_old_playback_out_and_scrubbing_back_undoes_it -- --exact --test-threads=1

# Animation preview: opening another graph closes the previous document
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.preview.graph-replacement.document", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-preview-graph-replacement-document: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::preview_sessions::assets::graph_documents::opening_another_graph_closes_the_previous_document_but_reopening_does_not -- --exact --test-threads=1

# Animation preview: a changed clip plays under the running playback
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.preview.graph-replacement.clip", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-preview-graph-replacement-clip: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib presentation::sprite_preview::tests::a_changed_clip_plays_under_the_running_playback_and_keeps_its_place -- --exact --test-threads=1

# Animation preview: closing a graph tears down its previews
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.preview.close.graph", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-preview-close-graph: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::preview_sessions::assets::graph_documents::closing_a_graph_tears_down_the_previews_of_that_document -- --exact --test-threads=1

# Animation preview: deleting a montage closes its preview
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.preview.close.montage", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-preview-close-montage: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::montage_preview::deleting_a_clean_montage_closes_its_preview -- --exact --test-threads=1

# Animation preview: closing a graph ends its IK panel
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.preview.close.panel", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-preview-close-panel: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::animation::ik::tests::closing_the_graph_ends_the_panel_and_play_does_not -- --exact --test-threads=1

# Animation preview: entering and leaving Play reach every preview
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.preview.play-exit.every-preview", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-preview-play-exit-every-preview: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::preview_sessions::play::entering_and_leaving_play_reach_every_preview -- --exact --test-threads=1

# Animation preview: a run that dies counts as leaving Play
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.preview.play-exit.dead-run", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-preview-play-exit-dead-run: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::preview_sessions::play::a_run_that_dies_inside_a_step_counts_as_leaving_play -- --exact --test-threads=1

# Animation preview: a clip preview opens again once Play stops
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.preview.play-exit.clip", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-preview-play-exit-clip: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::clip_preview::play_closes_the_preview_and_it_opens_again_once_play_stops -- --exact --test-threads=1

# Animation preview: a dirty montage draft outlives Play
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.preview.play-exit.draft", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-preview-play-exit-draft: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::montage_preview::a_dirty_draft_outlives_entering_and_leaving_play -- --exact --test-threads=1

# Animation workflow: a sprite clip played by an authored graph, interrupted and kept across a reopen
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.workflow.sprite", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("LP_NUM_THREADS", "0")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-workflow-sprite: import-fixture-worker
    env -u CARGO_BUILD_TARGET -u ACACIA_ENGINE_DIR cargo test --locked -p acacia-editor-host --features import-worker-fixtures --lib editor_services::extensions::sprite_milestone_tests::a_sprite_clip_is_played_by_an_authored_graph_interrupted_and_kept_across_a_reopen -- --exact --test-threads=1
