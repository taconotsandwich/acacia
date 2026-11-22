# Animation layers and inspection in the editor, one step per promise. Each step names one test
# exactly, so a test that is gone or ignored runs nothing and fails its step.
# crates/acacia-dev-catalog pins the list.

# Animation layers: the stack lists its layers, with additive ones, and moves them as one edit
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.layers.ordering", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-layers-ordering: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor-ui --test integration graph::pose::layers::a_stack_lists_its_layers_and_moves_them_as_one_edit -- --exact

# Animation layers: bones and weights written from the panel reach the running preview
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.layers.mask-weights", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-layers-mask-weights: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor-ui --test integration graph::pose::layers::a_mask_written_from_the_panel_reaches_the_running_preview -- --exact

# Animation layers: a mask without a skeleton says what it needs
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.layers.mask-needs-skeleton", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-layers-mask-needs-skeleton: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor-ui --test integration graph::pose::layers::a_mask_without_a_skeleton_says_what_it_needs -- --exact

# Animation layers: the preview colours each bone by what its mask lets through
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.layers.affected-bones", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("LP_NUM_THREADS", "0")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-layers-affected-bones: import-fixture-worker
    env -u CARGO_BUILD_TARGET -u ACACIA_ENGINE_DIR cargo test --locked -p acacia-editor-host --features import-worker-fixtures --lib viewport::skeleton_preview::tests::bone_weights_colour_each_bone_and_keep_the_selected_one_marked -- --exact --test-threads=1

# Animation inspection: a preview row leads to where it was authored
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.navigation.preview-entry", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-inspection-navigation-preview-entry: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::animation_inspection::a_preview_lists_what_it_was_told_to_play_and_where_it_was_authored -- --exact --test-threads=1

# Animation inspection: an asset entry selects the asset
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.navigation.asset-entry", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-inspection-navigation-asset-entry: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::animation_inspection::an_asset_entry_selects_the_asset -- --exact --test-threads=1

# Animation inspection: following an asset out of the graph leaves the preview running
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.navigation.leaving-the-graph", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-inspection-navigation-leaving-the-graph: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::animation_inspection::following_an_asset_entry_out_of_the_graph_leaves_the_preview_running -- --exact --test-threads=1

# Animation inspection: a node the document never made leads nowhere
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.navigation.unknown-node", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-inspection-navigation-unknown-node: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::animation_inspection::a_node_the_document_never_made_leads_nowhere -- --exact --test-threads=1

# Animation inspection: a row of a game leads to its authored node while it runs that revision
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.navigation.game-row", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-inspection-navigation-game-row: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::animation_inspection::play::a_row_of_a_game_leads_to_its_authored_node_while_it_runs_that_revision -- --exact --test-threads=1

# Animation inspection: a session preview reads the graph it loaded from its import
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.preview.session-import", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-inspection-preview-session-import: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::animation_inspection::a_preview_reads_the_graph_it_loaded_from_its_import -- --exact --test-threads=1

# Animation inspection: a session preview moves only when it is stepped
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.preview.session-clock", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-inspection-preview-session-clock: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::animation_inspection::a_preview_moves_only_when_it_is_stepped -- --exact --test-threads=1

# Animation inspection: a preview with no project says so
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.preview.no-project", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-inspection-preview-no-project: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::animation_inspection::a_preview_with_no_project_says_so -- --exact --test-threads=1

# Animation inspection: a graph that cannot run leaves the open preview running
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.preview.cannot-run-keeps-open", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-inspection-preview-cannot-run-keeps-open: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::animation_inspection::a_graph_that_cannot_run_leaves_the_open_preview_running -- --exact --test-threads=1

# Animation inspection: a preview waits for a running game to end
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.preview.waits-for-game", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-inspection-preview-waits-for-game: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::animation_inspection::play::a_preview_waits_for_a_running_game_to_end -- --exact --test-threads=1

# Animation inspection: a closed preview cannot be read or navigated from
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.preview.teardown.close", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-inspection-preview-teardown-close: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::animation_inspection::a_closed_preview_cannot_be_read_or_navigated_from -- --exact --test-threads=1

# Animation inspection: a new preview replaces the open one
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.preview.teardown.replacement", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-inspection-preview-teardown-replacement: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::animation_inspection::a_new_preview_replaces_the_open_one -- --exact --test-threads=1

# Animation inspection: a project switch ends a preview
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.preview.teardown.project-change", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-inspection-preview-teardown-project-change: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::animation_inspection::a_project_switch_ends_a_preview -- --exact --test-threads=1

# Animation inspection: entering Play ends a preview
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.preview.teardown.play-mode", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-inspection-preview-teardown-play-mode: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::animation_inspection::play::entering_play_ends_a_preview -- --exact --test-threads=1

# Animation inspection: reimporting the graph ends its preview
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.preview.teardown.reimport", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-inspection-preview-teardown-reimport: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::animation_inspection::reimporting_the_graph_ends_its_preview -- --exact --test-threads=1

# Animation inspection: an edit of the open graph ends its preview
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.preview.teardown.edit", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-inspection-preview-teardown-edit: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::animation_inspection::an_edit_of_the_open_graph_ends_its_preview -- --exact --test-threads=1

# Animation inspection: a source changed on disk makes the preview stale
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.stale.source-changed", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-inspection-stale-source-changed: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::animation_inspection::a_source_changed_on_disk_makes_what_the_preview_shows_stale -- --exact --test-threads=1

# Animation inspection: a node of a revision the document has left is refused
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.stale.old-revision-node", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-inspection-stale-old-revision-node: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::animation_inspection::play::a_node_of_a_revision_the_document_has_left_is_refused -- --exact --test-threads=1

# Animation inspection: a reading of an earlier session is refused
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.stale.earlier-session", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-inspection-stale-earlier-session: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::animation_inspection::play::a_reading_of_an_earlier_session_is_refused -- --exact --test-threads=1

# Animation inspection: a reading of a game gathers both animation packages
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.play.both-packages", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-inspection-play-both-packages: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::animation_inspection::play::a_reading_of_a_game_gathers_what_both_animation_packages_answer -- --exact --test-threads=1

# Animation inspection: a game with one animation package still reads
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.play.one-package", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-inspection-play-one-package: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::animation_inspection::play::a_game_with_one_animation_package_still_reads -- --exact --test-threads=1

# Animation inspection: a game without animation says so
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.play.no-animation", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-inspection-play-no-animation: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::animation_inspection::play::a_game_without_animation_says_so -- --exact --test-threads=1

# Animation inspection: a refusal from the game is passed on
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.play.refusal", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-inspection-play-refusal: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::animation_inspection::play::a_refusal_from_the_game_is_passed_on -- --exact --test-threads=1

# Animation inspection: a record this editor cannot read is reported
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.play.unreadable-record", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-inspection-play-unreadable-record: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::animation_inspection::play::a_record_this_editor_cannot_read_is_reported -- --exact --test-threads=1

# Animation inspection: a compiled play child says what its animators are doing
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.play.compiled-child", "timeout=1800", "host=dev-only-host", "resource=acacia-play-child-bin", "kind=libtest")]
[env("ACACIA_PLAY_CHILD_PATH", justfile_directory() / "target/acacia-dev/play-child-fixture/debug/acacia-play-child")]
animation-inspection-play-compiled-child: editor-play-child-fixture
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-play-child --test integration animation_inspection::a_compiled_play_child_says_what_its_animators_are_doing -- --exact

# Animation inspection: a session lists a playback from its start to its end
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.play.session-playback", "timeout=1800", "host=dev-only-host", "resource=acacia-play-child-bin", "kind=libtest")]
animation-inspection-play-session-playback:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-play-child --test integration animation_inspection::a_session_lists_a_playback_from_its_start_to_its_end -- --exact

# Animation inspection: a session with nothing animating answers with no rows
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.play.nothing-animating", "timeout=1800", "host=dev-only-host", "resource=acacia-play-child-bin", "kind=libtest")]
animation-inspection-play-nothing-animating:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-play-child --test integration animation_inspection::a_session_with_nothing_animating_answers_with_no_rows -- --exact

# Animation inspection: a compiled child answers the inspector and its rows lead to what was authored
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.play.child-navigation", "timeout=2400", "host=dev-only-host", "probe=gpu-adapter-any", "resource=gpu", "kind=libtest")]
[env("ACACIA_REQUIRE_GPU", "1")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
[env("LP_NUM_THREADS", "0")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
[env("ACACIA_PLAY_CHILD_PATH", justfile_directory() / "target/acacia-dev/play-child-fixture/debug/acacia-play-child")]
animation-inspection-play-child-navigation: import-fixture-worker editor-play-child-fixture
    env -u CARGO_BUILD_TARGET -u ACACIA_ENGINE_DIR cargo test --locked -p acacia-editor-host --features import-worker-fixtures --lib editor_services::extensions::animation_inspection_tests::a_compiled_child_answers_the_inspector_and_its_rows_lead_to_what_was_authored -- --exact --test-threads=1

# Animation inspection: the inspector opens on the document its package embeds
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.panel.opens", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("LP_NUM_THREADS", "0")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-inspection-panel-opens: import-fixture-worker
    env -u CARGO_BUILD_TARGET -u ACACIA_ENGINE_DIR cargo test --locked -p acacia-editor-host --features import-worker-fixtures --lib editor_services::extensions::animation_inspection_tests::the_inspector_opens_on_the_document_its_package_embeds -- --exact --test-threads=1

# Animation inspection: a preview answers the inspector and its rows lead to what was authored
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.panel.preview-routes", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("LP_NUM_THREADS", "0")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-inspection-panel-preview-routes: import-fixture-worker
    env -u CARGO_BUILD_TARGET -u ACACIA_ENGINE_DIR cargo test --locked -p acacia-editor-host --features import-worker-fixtures --lib editor_services::extensions::animation_inspection_tests::a_preview_answers_the_inspector_and_its_rows_lead_to_what_was_authored -- --exact --test-threads=1

# Animation inspection: closing the preview from the inspector ends it
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.panel.close", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("LP_NUM_THREADS", "0")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-inspection-panel-close: import-fixture-worker
    env -u CARGO_BUILD_TARGET -u ACACIA_ENGINE_DIR cargo test --locked -p acacia-editor-host --features import-worker-fixtures --lib editor_services::extensions::animation_inspection_tests::closing_the_preview_from_the_inspector_ends_it -- --exact --test-threads=1

# Animation assets: frames reorder and are added and removed with undo and redo
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.assets.sprite-clip.frames", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-assets-sprite-clip-frames: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor-ui --test integration animation_sprite::authoring::frames_reorder_and_are_added_and_removed_with_undo_and_redo -- --exact

# Animation assets: sprite clip edits survive saving and reopening the project
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.assets.save-reopen.sprite-clip", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-assets-save-reopen-sprite-clip: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor-ui --test integration animation_sprite::authoring::edits_survive_saving_and_reopening_the_project -- --exact

# Animation assets: a playback channel plays its states from the preview panel
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.assets.pose-graph.preview-channel", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-assets-pose-graph-preview-channel: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor-ui --test integration graph::pose::preview::a_playback_channel_plays_its_states_from_the_preview_panel -- --exact

# Animation inspection: in a sprite preview, a reading names the playback, its owner, its clip and how far it got
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.sprite-preview.reading", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-inspection-sprite-preview-reading: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::sprite_preview_inspection::a_reading_names_the_playback_its_owner_its_clip_and_how_far_it_got -- --exact --test-threads=1

# Animation inspection: in a sprite preview, an interrupted preview stays open and reads cancelled
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.sprite-preview.interrupt", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-inspection-sprite-preview-interrupt: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::sprite_preview_inspection::an_interrupted_preview_stays_open_and_reads_cancelled -- --exact --test-threads=1

# Animation inspection: in a sprite preview, nothing is interrupted without a preview
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.sprite-preview.interrupt-none", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-inspection-sprite-preview-interrupt-none: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::sprite_preview_inspection::nothing_is_interrupted_without_a_preview -- --exact --test-threads=1

# Animation inspection: in a sprite preview, a row leads to its clip
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.sprite-preview.row-target", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-inspection-sprite-preview-row-target: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::sprite_preview_inspection::a_row_leads_to_its_clip -- --exact --test-threads=1

# Animation inspection: in a sprite preview, an edit of the clip is followed under the same playback
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.sprite-preview.edit-followed", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-inspection-sprite-preview-edit-followed: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::sprite_preview_inspection::an_edit_of_the_clip_is_followed_under_the_same_playback -- --exact --test-threads=1

# Animation inspection: in a sprite preview, closing ends the preview and another of the same clip is not the one read
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.sprite-preview.teardown.close", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-inspection-sprite-preview-teardown-close: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::sprite_preview_inspection::closing_ends_the_preview_and_another_of_the_same_clip_is_not_the_one_read -- --exact --test-threads=1

# Animation inspection: in a sprite preview, another clip replaces the preview
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.sprite-preview.teardown.replacement", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-inspection-sprite-preview-teardown-replacement: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::sprite_preview_inspection::another_clip_replaces_the_preview -- --exact --test-threads=1

# Animation inspection: in a sprite preview, entering Play ends the preview and none opens until Play stops
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.sprite-preview.teardown.play-mode", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-inspection-sprite-preview-teardown-play-mode: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::sprite_preview_inspection::entering_play_ends_the_preview_and_none_opens_until_play_stops -- --exact --test-threads=1

# Animation inspection: in a sprite preview, a project switch ends the preview
[private]
[group("animation"), group("dev-only-host")]
[metadata("id=animation.inspection.sprite-preview.teardown.project-change", "timeout=2400", "host=dev-only-host", "kind=libtest")]
[env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", justfile_directory() / "target/acacia-dev/import-fixture-worker/debug/acacia-import-worker")]
animation-inspection-sprite-preview-teardown-project-change: import-fixture-worker
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-editor --features import-worker-fixtures,editor-package-acacia-rendering3d,editor-package-acacia-ui,editor-package-acacia-animation3d,editor-package-acacia-timeline,editor-package-acacia-navigation3d --lib session::tests::sprite_preview_inspection::a_project_switch_ends_the_preview -- --exact --test-threads=1
