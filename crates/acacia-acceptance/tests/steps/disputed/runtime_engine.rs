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
