disputed_given!(
    managed_editor_assembly,
    "the provenance-recorded real editor Acacia.Engine assembly"
);
disputed_when!(
    initialize_coreclr,
    "managed play initializes through the CoreCLR adapter"
);
disputed_then!(
    managed_abi_marker,
    "the public handshake reports exactly MANAGED_ABI_V1 = 1"
);
disputed_then!(managed_session_ready, "the managed session reports ready");
disputed_then!(
    managed_assembly_identity,
    "the resolved Acacia.Engine assembly path, length, and digest exactly match the recorded producer artifact"
);
disputed_given!(
    managed_lifecycle_recorder,
    "one real managed lifecycle recorder whose script destroys itself after its second update"
);
disputed_when!(
    run_managed_lifecycle,
    "managed play runs exactly 2 fixed frames"
);
disputed_then!(
    managed_lifecycle_trace,
    "the lifecycle trace is exactly Awake, OnEnable, Start, Update(1), Update(2), OnDisable, OnDestroy"
);
disputed_then!(
    managed_attachment_count,
    "exactly 1 managed attachment is consumed"
);
disputed_then!(
    managed_teardown_order,
    "the managed session tears down before the fixture workspace is removed"
);
disputed_given!(
    managed_reviewed_fields,
    "reviewed scalar and string fields on a real managed script"
);
disputed_when!(
    attach_managed_script,
    "the managed script attaches through the exported transactional registration boundary"
);
disputed_then!(
    managed_field_projection,
    "the public managed result and native world contain the exact reviewed script identity, field identities, layout, and values"
);
disputed_then!(
    managed_negative_controls,
    "the wrong-layout, swapped-field-identity, and missing-export controls each reject before native mutation"
);

disputed_given!(
    native_self_destroy_script,
    "one real native script whose second update despawns its entity"
);
disputed_when!(
    run_native_lifecycle,
    "the fixture runs exactly 2 fixed frames through the runtime-play adapter"
);
disputed_then!(
    native_lifecycle_trace,
    "the native trace is exactly Attach, Update(1), Update(2), Destroy"
);
disputed_then!(native_entity_absent, "the scripted entity is absent");
disputed_then!(no_native_failure, "no native script failure is observed");
disputed_given!(
    unroutable_native_script,
    "authored script Game.Renamed has no registered script type"
);
disputed_given!(sentinel_system, "a later sentinel system begins at 0");
disputed_when!(
    run_unroutable_script,
    "the fixture runs exactly 3 fixed frames"
);
disputed_then!(
    unroutable_script_diagnostic,
    "exactly 1 structured unroutable-script diagnostic names Game.Renamed"
);
disputed_then!(sentinel_system_value, "the sentinel value is exactly 3");
disputed_then!(
    authored_script_preserved,
    "the authored script field remains present"
);
disputed_given!(
    first_attachment_failure,
    "native attachment returns ColumnNotRegistered on its first attempt"
);
disputed_given!(
    register_required_column,
    "the required column becomes registered before the next frame"
);
disputed_when!(
    run_attachment_retry,
    "the fixture runs exactly 2 fixed frames"
);
disputed_then!(
    typed_attachment_failure,
    "exactly 1 typed attachment failure is reported"
);
disputed_then!(
    native_retry_attachment,
    "the second attempt attaches exactly 1 native script instance"
);
disputed_then!(
    native_retry_update,
    "that instance receives exactly 1 update"
);
disputed_then!(
    attachment_state_consumption,
    "pending attachment state is consumed only after the successful attachment"
);

disputed_given!(
    frame_partition_fixture,
    "the falling_body fixture and its reviewed frame-zero authored projection"
);
disputed_when!(
    run_frame_partitions,
    "one fresh session runs 60 fixed frames and another fresh session runs 30 then 30 fixed frames"
);
disputed_then!(
    frame_partition_projection,
    "the two frame-60 canonical public node projections are bit-identical"
);
disputed_then!(
    frame_partition_non_vacuous,
    "both frame-60 projections differ from the frame-zero authored transform"
);
disputed_given!(
    zero_gravity_body,
    "a reviewed free dynamic body with zero gravity and no authored motion source"
);
disputed_given!(
    zero_gravity_authored_transform,
    "its reviewed authored position, rotation, and scale"
);
disputed_when!(
    run_zero_gravity_body,
    "I run the body for 60 fixed frames through the runtime-play adapter"
);
disputed_then!(
    zero_gravity_projection,
    "its position, rotation, and scale remain bit-identical to their authored values"
);

disputed_given!(shared_core_sample, "the shared sample project core");
disputed_given!(
    reviewed_core_projection,
    "the reviewed core projection for this fixture contains world main with exactly the root node Root"
);
disputed_when!(
    run_core_sample,
    "I run the project for 5 fixed frames through the runtime-play adapter"
);
disputed_then!(
    core_sample_projection,
    "the observed world and root-node projection exactly matches the reviewed core projection"
);
disputed_then!(
    core_fixture_identity,
    "the fixture source digest remains unchanged"
);
disputed_given!(
    reviewed_falling_body,
    "the reviewed authored FallingBody projection"
);
disputed_given!(
    advanced_play_session,
    "an active play session has advanced 60 fixed frames"
);
disputed_when!(
    reenter_play_mode,
    "I exit play mode and enter a fresh play session"
);
disputed_then!(fresh_session_frame, "the fresh session begins at frame 0");
disputed_then!(
    fresh_session_projection,
    "its public node projection exactly matches the reviewed authored FallingBody projection"
);
disputed_then!(
    prior_session_absent,
    "the prior session's changed frame-60 FallingBody position projection is absent"
);
disputed_given!(
    runtime_lifecycle_fixture,
    "the runtime_lifecycle fixture and its reviewed authored and frame-three projections"
);
disputed_when!(
    run_complete_lifecycle,
    "I execute one enter, three-fixed-frame, and exit lifecycle through the runtime-play adapter"
);
disputed_then!(
    runtime_state_sequence,
    "the public state sequence is inactive, active at frame 0, active at frame 3, and inactive"
);
disputed_then!(
    runtime_frame_three_projection,
    "the frame-three projection exactly matches the reviewed frame-three projection"
);
disputed_then!(
    runtime_fixture_unchanged,
    "the authored fixture bytes remain unchanged"
);
