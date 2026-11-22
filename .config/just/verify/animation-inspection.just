# Animation layers and inspection in the runtime, one step per promise. Each step names one test
# exactly, so a test that is gone or ignored runs nothing and fails its step.
# crates/acacia-dev-catalog pins the list.

# Animation layers: a mask weight of 0 keeps the base and 1 takes the layer
[private]
[group("animation"), group("any")]
[metadata("id=animation.layers.masked-blend.extremes", "timeout=1800", "host=any", "kind=libtest")]
animation-layers-masked-blend-extremes:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib blend::tests::test_masked_blend_extremes -- --exact

# Animation layers: a partial mask weight blends between them
[private]
[group("animation"), group("any")]
[metadata("id=animation.layers.masked-blend.partial", "timeout=1800", "host=any", "kind=libtest")]
animation-layers-masked-blend-partial:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib blend::tests::test_masked_blend_partial -- --exact

# Animation layers: an additive layer adds its difference from rest
[private]
[group("animation"), group("any")]
[metadata("id=animation.layers.additive-blend", "timeout=1800", "host=any", "kind=libtest")]
animation-layers-additive-blend:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib blend::tests::test_additive_blend_translation -- --exact

# Animation layers: an authored layer compiles and reads back
[private]
[group("animation"), group("any")]
[metadata("id=animation.layers.round-trip.layer", "timeout=1800", "host=any", "kind=libtest")]
animation-layers-round-trip-layer:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib graph::authoring::tests::nodes_basic::layer_blend_round_trips -- --exact

# Animation layers: an authored additive layer compiles and reads back
[private]
[group("animation"), group("any")]
[metadata("id=animation.layers.round-trip.additive", "timeout=1800", "host=any", "kind=libtest")]
animation-layers-round-trip-additive:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib graph::authoring::tests::nodes_basic::additive_blend_round_trips -- --exact

# Animation layers: a layer keeps its mask through its encoding
[private]
[group("animation"), group("any")]
[metadata("id=animation.layers.round-trip.mask", "timeout=1800", "host=any", "kind=libtest")]
animation-layers-round-trip-mask:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib graph::descriptor::encode::tests::layer_blend_round_trips_with_and_without_bone_mask -- --exact

# Animation layers: a mask addresses bones, not the slots a level of detail compacts them to
[private]
[group("animation"), group("any")]
[metadata("id=animation.layers.mask-survives-lod", "timeout=1800", "host=any", "kind=libtest")]
animation-layers-mask-survives-lod:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib systems::lod_tests::constraints::layer_masks_address_original_bones_not_compact_slots -- --exact

# Animation inspection: a row says who plays what and how far
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.playback.row", "timeout=1800", "host=any", "kind=libtest")]
animation-inspection-playback-row:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib inspection::tests::a_row_says_who_plays_what_and_how_far -- --exact

# Animation inspection: a looping row counts each pass from zero
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.playback.looping", "timeout=1800", "host=any", "kind=libtest")]
animation-inspection-playback-looping:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib inspection::tests::a_looping_playback_counts_each_pass_from_zero -- --exact

# Animation inspection: a queued row names what it will play
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.playback.queued", "timeout=1800", "host=any", "kind=libtest")]
animation-inspection-playback-queued:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib inspection::tests::a_queued_playback_names_what_it_will_play -- --exact

# Animation inspection: a montage row shows its blend and section progress
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.playback.montage", "timeout=1800", "host=any", "kind=libtest")]
animation-inspection-playback-montage:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib inspection::tests::montages::a_montage_row_shows_its_blend_and_its_section_progress -- --exact

# Animation inspection: a sprite row reads its owner, clip, time and result
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.playback.sprite-row", "timeout=900", "host=any", "kind=libtest")]
animation-inspection-playback-sprite-row:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation2d --features authoring --lib inspection::tests::an_owned_play_reads_its_owner_clip_time_and_result -- --exact

# Animation inspection: a direct sprite play reads under the invalid handle
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.playback.sprite-direct", "timeout=900", "host=any", "kind=libtest")]
animation-inspection-playback-sprite-direct:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation2d --features authoring --lib inspection::tests::a_direct_play_reads_under_the_invalid_handle -- --exact

# Animation inspection: a paused sprite reads as paused
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.playback.sprite-paused", "timeout=900", "host=any", "kind=libtest")]
animation-inspection-playback-sprite-paused:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation2d --features authoring --lib inspection::tests::a_paused_play_reads_as_paused -- --exact

# Animation inspection: a replaced sprite play keeps what it last showed
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.playback.sprite-replaced", "timeout=900", "host=any", "kind=libtest")]
animation-inspection-playback-sprite-replaced:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation2d --features authoring --lib inspection::tests::a_replaced_play_keeps_what_it_last_showed -- --exact

# Animation inspection: the table lists what it remembers in handle order
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.playback.table-entries", "timeout=600", "host=any", "kind=libtest")]
animation-inspection-playback-table-entries:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-core --lib playback::tests::entries_list_what_the_table_remembers_in_handle_order -- --exact

# Animation inspection: a released playback lists until it ends
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.playback.table-released", "timeout=600", "host=any", "kind=libtest")]
animation-inspection-playback-table-released:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-core --lib playback::tests::a_released_playback_lists_until_it_ends -- --exact

# Animation inspection: a fade shows who contributes and how far along
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.blending.fade", "timeout=1800", "host=any", "kind=libtest")]
animation-inspection-blending-fade:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib inspection::tests::a_fade_shows_who_contributes_and_how_far_along -- --exact

# Animation inspection: a play during a fade reads as interrupted
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.blending.interruption", "timeout=1800", "host=any", "kind=libtest")]
animation-inspection-blending-interruption:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib inspection::tests::a_play_during_a_fade_reads_as_interrupted -- --exact

# Animation inspection: a state restarting itself from rest is no interruption
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.blending.no-false-interruption", "timeout=1800", "host=any", "kind=libtest")]
animation-inspection-blending-no-false-interruption:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib inspection::tests::a_state_restarting_itself_from_rest_is_no_interruption -- --exact

# Animation inspection: a replaced montage reads as outgoing with its weight
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.blending.outgoing-montage", "timeout=1800", "host=any", "kind=libtest")]
animation-inspection-blending-outgoing-montage:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib inspection::tests::montages::a_replaced_montage_reads_as_outgoing_with_its_weight -- --exact

# Animation inspection: active nodes are those of the states that ran
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.pose-graph.active-nodes", "timeout=1800", "host=any", "kind=libtest")]
animation-inspection-pose-graph-active-nodes:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib inspection::tests::active_nodes_are_those_of_the_states_that_ran -- --exact

# Animation inspection: a reading carries parameter values by name
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.pose-graph.parameters", "timeout=1800", "host=any", "kind=libtest")]
animation-inspection-pose-graph-parameters:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib inspection::tests::a_reading_carries_parameter_values_by_name -- --exact

# Animation inspection: a reading names the graph and the revision it ran
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.pose-graph.revision", "timeout=1800", "host=any", "kind=libtest")]
animation-inspection-pose-graph-revision:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib inspection::tests::a_reading_names_the_graph_and_the_revision_it_ran -- --exact

# Animation inspection: a graph revision follows what evaluation reads
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.pose-graph.revision-follows-evaluation", "timeout=1800", "host=any", "kind=libtest")]
animation-inspection-pose-graph-revision-follows-evaluation:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib inspection::tests::a_graph_revision_follows_what_evaluation_reads -- --exact

# Animation inspection: an animator running before the install is read
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.pose-graph.late-install", "timeout=1800", "host=any", "kind=libtest")]
animation-inspection-pose-graph-late-install:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib inspection::tests::an_animator_already_running_at_the_install_is_read -- --exact

# Animation inspection: reading an animator does not change it
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.pose-graph.read-only", "timeout=1800", "host=any", "kind=libtest")]
animation-inspection-pose-graph-read-only:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib inspection::tests::reading_an_animator_does_not_change_it -- --exact

# Animation inspection: a document has the revision of its loaded output
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.pose-graph.document-revision", "timeout=1800", "host=any", "kind=libtest")]
animation-inspection-pose-graph-document-revision:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib graph::authoring::tests::revision::a_document_has_the_revision_of_its_loaded_output -- --exact

# Animation inspection: another clip is another revision
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.pose-graph.revision-by-content", "timeout=1800", "host=any", "kind=libtest")]
animation-inspection-pose-graph-revision-by-content:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib graph::authoring::tests::revision::another_clip_is_another_revision -- --exact

# Animation inspection: a history records a start and one end
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.history.start-and-end", "timeout=600", "host=any", "kind=libtest")]
animation-inspection-history-start-and-end:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-core --lib playback::tests::a_history_records_a_start_and_one_end -- --exact

# Animation inspection: a playback seen ended at once records both
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.history.ended-at-once", "timeout=600", "host=any", "kind=libtest")]
animation-inspection-history-ended-at-once:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-core --lib playback::tests::a_playback_seen_ended_at_once_records_both -- --exact

# Animation inspection: a running playback that stops listing ends unknown
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.history.unknown-end", "timeout=600", "host=any", "kind=libtest")]
animation-inspection-history-unknown-end:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-core --lib playback::tests::a_running_playback_that_stops_listing_ends_unknown -- --exact

# Animation inspection: an animator leaving records its teardown
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.history.teardown", "timeout=600", "host=any", "kind=libtest")]
animation-inspection-history-teardown:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-core --lib playback::tests::an_animator_leaving_loses_what_it_ran_and_tears_down -- --exact

# Animation inspection: a history keeps only its newest entries
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.history.bounded", "timeout=600", "host=any", "kind=libtest")]
animation-inspection-history-bounded:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-core --lib playback::tests::a_history_keeps_only_its_newest_entries -- --exact

# Animation inspection: history tells how each playback went
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.history.graph", "timeout=1800", "host=any", "kind=libtest")]
animation-inspection-history-graph:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib inspection::tests::history::history_tells_how_each_playback_went -- --exact

# Animation inspection: an animator leaving the world tears its reading down
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.history.graph-teardown", "timeout=1800", "host=any", "kind=libtest")]
animation-inspection-history-graph-teardown:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib inspection::tests::history::an_animator_leaving_the_world_tears_its_reading_down -- --exact

# Animation inspection: history tells how each sprite play went
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.history.sprite", "timeout=900", "host=any", "kind=libtest")]
animation-inspection-history-sprite:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation2d --features authoring --lib inspection::tests::history_tells_how_each_play_went -- --exact

# Animation inspection: a sprite animator leaving the world tears its reading down
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.history.sprite-teardown", "timeout=900", "host=any", "kind=libtest")]
animation-inspection-history-sprite-teardown:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation2d --features authoring --lib inspection::tests::an_animator_leaving_the_world_tears_its_reading_down -- --exact

# Animation inspection: a running node id resolves to its authored node
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.navigation.node-id", "timeout=1800", "host=any", "kind=libtest")]
animation-inspection-navigation-node-id:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib graph::authoring::tests::revision::a_running_node_id_resolves_to_its_authored_node -- --exact

# Animation inspection: a preview says which revision of which graph it runs
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.preview.runtime-reading", "timeout=1800", "host=any", "kind=libtest")]
animation-inspection-preview-runtime-reading:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib inspection::tests::preview::a_preview_says_which_revision_of_which_graph_it_runs -- --exact

# Animation inspection: a previewed graph moves only when stepped
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.preview.explicit-clock", "timeout=1800", "host=any", "kind=libtest")]
animation-inspection-preview-explicit-clock:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib inspection::tests::preview::a_previewed_graph_moves_only_when_stepped -- --exact

# Animation inspection: a preview runs what it is told to play through to its end
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.preview.plays-through", "timeout=1800", "host=any", "kind=libtest")]
animation-inspection-preview-plays-through:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib inspection::tests::preview::a_preview_runs_what_it_is_told_to_play_through_to_its_end -- --exact

# Animation inspection: a graph never imported has no preview
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.preview.never-imported", "timeout=1800", "host=any", "kind=libtest")]
animation-inspection-preview-never-imported:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib inspection::tests::preview::a_graph_that_was_never_imported_has_no_preview -- --exact

# Animation inspection: assets that cannot be mounted are reported
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.preview.unmountable-assets", "timeout=1800", "host=any", "kind=libtest")]
animation-inspection-preview-unmountable-assets:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib inspection::tests::preview::assets_that_cannot_be_mounted_are_reported -- --exact

# Animation inspection: a graph without its skeleton says which asset is missing
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.preview.missing-skeleton", "timeout=1800", "host=any", "kind=libtest")]
animation-inspection-preview-missing-skeleton:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib inspection::tests::preview::a_graph_without_its_skeleton_says_which_asset_is_missing -- --exact

# Animation inspection: an editor can hold a preview
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.preview.held-by-editor", "timeout=1800", "host=any", "kind=libtest")]
animation-inspection-preview-held-by-editor:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation3d --features runtime-render,graph-authoring,physics --lib inspection::tests::preview::an_editor_can_hold_a_preview -- --exact

# Animation inspection: what an earlier source showed goes with it
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.stale.panel-source", "timeout=1800", "host=any", "kind=libtest")]
animation-inspection-stale-panel-source:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-graph-editor --features animation3d --lib animation_inspector::tests::what_an_earlier_source_showed_goes_with_it -- --exact

# Animation inspection: selecting a row asks where it leads as of its source
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.stale.panel-selection", "timeout=1800", "host=any", "kind=libtest")]
animation-inspection-stale-panel-selection:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-graph-editor --features animation3d --lib animation_inspector::tests::selecting_a_row_asks_for_where_it_leads_as_of_its_source -- --exact

# Animation inspection: every column of a reading reaches a line
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.panel.columns", "timeout=1800", "host=any", "kind=libtest")]
animation-inspection-panel-columns:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-graph-editor --features animation3d --lib animation_inspector::tests::every_column_of_a_reading_reaches_a_line -- --exact

# Animation inspection: a row leads to its node, else to its asset
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.panel.row-target", "timeout=1800", "host=any", "kind=libtest")]
animation-inspection-panel-row-target:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-graph-editor --features animation3d --lib animation_inspector::tests::a_row_leads_to_its_node_while_it_has_one_and_else_to_its_asset -- --exact

# Animation inspection: a graph that has not run gives a row its asset
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.panel.not-yet-run", "timeout=1800", "host=any", "kind=libtest")]
animation-inspection-panel-not-yet-run:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-graph-editor --features animation3d --lib animation_inspector::tests::a_graph_that_has_not_run_gives_a_row_its_asset -- --exact

# Animation inspection: a refused row says why in the words of the panel
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.panel.refused-row", "timeout=1800", "host=any", "kind=libtest")]
animation-inspection-panel-refused-row:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-graph-editor --features animation3d --lib animation_inspector::tests::a_refused_row_says_why_in_the_words_of_the_panel -- --exact

# Animation inspection: a row with nowhere to lead asks nothing
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.panel.nowhere-to-lead", "timeout=1800", "host=any", "kind=libtest")]
animation-inspection-panel-nowhere-to-lead:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-graph-editor --features animation3d --lib animation_inspector::tests::a_row_with_nowhere_to_lead_asks_nothing -- --exact

# Animation inspection: only a preview offers its states to play
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.panel.preview-states", "timeout=1800", "host=any", "kind=libtest")]
animation-inspection-panel-preview-states:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-graph-editor --features animation3d --lib animation_inspector::tests::only_a_preview_offers_its_states_to_play -- --exact

# Animation inspection: a refused command says why and outlasts the reading after it
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.panel.refused-command", "timeout=1800", "host=any", "kind=libtest")]
animation-inspection-panel-refused-command:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-graph-editor --features animation3d --lib animation_inspector::tests::a_refused_command_says_why_and_outlasts_the_reading_after_it -- --exact

# Animation inspection: a reading it cannot take says why and shows no rows
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.panel.unreadable", "timeout=1800", "host=any", "kind=libtest")]
animation-inspection-panel-unreadable:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-graph-editor --features animation3d --lib animation_inspector::tests::a_reading_it_cannot_take_says_why_and_shows_no_rows -- --exact

# Animation inspection: the embedded document holds a line for every line the window draws
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.panel.document-lines", "timeout=1800", "host=any", "kind=libtest")]
animation-inspection-panel-document-lines:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-graph-editor --features animation3d --lib animation_inspector::tests::the_document_holds_a_line_for_every_line_the_window_draws -- --exact

# Animation inspection: in a sprite preview, time moves only when stepped and the reading says how far
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.sprite-preview.stepped-time", "timeout=900", "host=any", "kind=libtest")]
animation-inspection-sprite-preview-stepped-time:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation2d --features authoring --lib inspection::preview::tests::time_moves_only_when_stepped_and_the_reading_says_how_far -- --exact

# Animation inspection: in a sprite preview, a step of no time moves nothing and reads what was asked
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.sprite-preview.zero-step", "timeout=900", "host=any", "kind=libtest")]
animation-inspection-sprite-preview-zero-step:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation2d --features authoring --lib inspection::preview::tests::a_step_of_no_time_moves_nothing_and_reads_what_was_asked -- --exact

# Animation inspection: in a sprite preview, a stopped playback stays cancelled however long the preview runs
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.sprite-preview.stays-cancelled", "timeout=900", "host=any", "kind=libtest")]
animation-inspection-sprite-preview-stays-cancelled:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation2d --features authoring --lib inspection::preview::tests::a_stopped_playback_stays_cancelled_however_long_the_preview_runs -- --exact

# Animation inspection: in a sprite preview, a finite clip completes through the tick and a lost one reads lost
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.sprite-preview.completion", "timeout=900", "host=any", "kind=libtest")]
animation-inspection-sprite-preview-completion:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation2d --features authoring --lib inspection::preview::tests::a_finite_clip_completes_through_the_tick_and_a_lost_one_reads_lost -- --exact

# Animation inspection: in a sprite preview, opening a preview touches no other world and costs no asset server
[private]
[group("animation"), group("any")]
[metadata("id=animation.inspection.sprite-preview.isolated-world", "timeout=900", "host=any", "kind=libtest")]
animation-inspection-sprite-preview-isolated-world:
    env -u CARGO_BUILD_TARGET cargo test --locked -p acacia-animation2d --features authoring --lib inspection::preview::tests::opening_a_preview_touches_no_other_world_and_costs_no_asset_server -- --exact
