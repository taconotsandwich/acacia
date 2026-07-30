disputed_given!(
    neutral_input_bindings,
    "Space is bound to Jump, Enter is bound to Unrelated, and input state is neutral"
);
disputed_when!(
    drive_input_frames,
    "I drive neutral, Space press, Space held, Space release, and neutral across frames 1 through 5"
);
disputed_then!(
    jump_phase_sequence,
    "Jump phases are exactly Waiting, Started, Performed, Canceled, and Waiting"
);
disputed_then!(
    jump_event_frames,
    "Jump emits events exactly on frames 2, 3, and 4 with the reviewed values"
);
disputed_then!(
    unrelated_input_unchanged,
    "Unrelated remains Waiting and emits no event on every frame"
);
disputed_given!(
    recorded_custom_input,
    "a recorded input projection for the HandJoint custom value schema"
);
disputed_when!(
    malformed_custom_input,
    "I submit a HandJoint payload with a mismatched schema hash"
);
disputed_then!(
    malformed_input_error,
    "a typed malformed-input error is returned"
);
disputed_then!(
    malformed_input_rollback,
    "devices, actions, pending events, frame number, and snapshot history remain exactly unchanged"
);
disputed_given_regex!(
    semantic_ui_projection,
    r"^(?:the hand-authored <setup> semantic UI projection|the hand-authored clipped overflowing child above a background semantic UI projection|the hand-authored high and low controls with overlapping geometry semantic UI projection|the hand-authored disabled control and one enabled peer semantic UI projection|the hand-authored two independently positioned focusable text inputs semantic UI projection)$",
    "the hand-authored <setup> semantic UI projection"
);
disputed_when_regex!(
    semantic_ui_input,
    r"^(?:I inject the reviewed <input> input sequence|I inject the reviewed click at point 60,10 input sequence|I inject the reviewed click at point 10,10 input sequence|I inject the reviewed click disabled control then click enabled peer input sequence|I inject the reviewed type A in first then type B in second input sequence)$",
    "I inject the reviewed <input> input sequence"
);
disputed_then_regex!(
    semantic_ui_dispatch,
    r"^(?:the exact reviewed dispatch result is <result>|the exact reviewed dispatch result is background receives exactly 1 activation|the exact reviewed dispatch result is high control receives exactly 1 activation|the exact reviewed dispatch result is enabled peer receives exactly 1 activation|the exact reviewed dispatch result is first contains A and second contains B)$",
    "the exact reviewed dispatch result is <result>"
);
disputed_then_regex!(
    semantic_ui_exclusion,
    r"^(?:every ineligible element satisfies <exclusion>|every ineligible element satisfies overflowing child receives no activation|every ineligible element satisfies low control receives no activation|every ineligible element satisfies disabled control receives none and receives no focus|every ineligible element satisfies neither input receives the other input's text)$",
    "every ineligible element satisfies <exclusion>"
);

disputed_given!(
    reviewed_live_persistence_values,
    "exact reviewed live values for level, score, health, and inventory"
);
disputed_given!(empty_save_slot, "an empty scenario-owned save slot");
disputed_when!(save_live_state, "I save the live state to that slot");
disputed_then!(
    inspect_acsv_artifact,
    "an independent ACSV artifact inspector reports the exact typed fields and container metadata"
);
disputed_then!(
    live_state_unchanged,
    "the live state remains exactly unchanged"
);
disputed_given!(
    independently_authored_save,
    "an independently authored approved save with the reviewed typed projection"
);
disputed_given!(
    sentinel_live_state,
    "live state contains distinct sentinel values"
);
disputed_when!(load_approved_save, "I load the approved save");
disputed_then!(
    loaded_save_projection,
    "the live typed state exactly matches the reviewed save projection"
);
disputed_given!(
    recorded_live_state,
    "live state has a recorded typed projection"
);
disputed_given!(
    corrupt_save_slot,
    "the save slot contains a corrupt payload with recorded digest D"
);
disputed_when!(load_corrupt_save, "I load the corrupt save slot");
disputed_then!(invalid_save_error, "a typed invalid-data error is returned");
disputed_then!(
    failed_load_state_unchanged,
    "the live state exactly matches its recorded projection"
);
disputed_then!(failed_load_slot_unchanged, "the save slot digest remains D");
disputed_given!(
    unsupported_schema_save_slot,
    "the save slot contains a structurally valid schema-2 container with recorded digest D"
);
disputed_when!(
    load_unsupported_schema_save,
    "I load the unsupported-schema save slot"
);
disputed_then!(
    unsupported_schema_error,
    "a typed unsupported-schema error identifies schema version 2"
);

disputed_given!(
    sub_unit_navigation_graph,
    "a reviewed two-route navigation graph whose passable area costs are below one"
);
disputed_when!(
    public_navigation_query,
    "I request a path through the public navigation query boundary"
);
disputed_then!(
    dijkstra_route,
    "its selected route equals the independently reconstructed Dijkstra route"
);
disputed_then!(
    dijkstra_cost,
    "its independently accumulated traversal cost equals the Dijkstra minimum"
);

disputed_given!(
    mapped_network_entities,
    "one mapped server and client entity with an exact Health component"
);
disputed_when!(
    deterministic_loopback_tick,
    "the server changes Health and I pump exactly 1 deterministic loopback tick"
);
disputed_then!(
    client_entity_mapping,
    "the client retains exactly 1 entity mapping"
);
disputed_then!(
    replicated_health,
    "the client contains the exact changed Health component"
);
disputed_then!(
    no_unrelated_network_message,
    "no unrelated applied message is observed"
);

disputed_given!(
    quadrant_gpu_textures,
    "four reviewed 4-by-3 solid RGBA8 source textures and an empty 8-by-6 TextureStore target"
);
disputed_when!(
    copy_gpu_quadrants,
    "the GPU adapter copies the sources into four target quadrants and captures tight and 256-byte-row readbacks"
);
disputed_then!(
    gpu_readback_layout,
    "both readbacks report the exact reviewed width, height, and row layout"
);
disputed_then!(
    gpu_pixels_match,
    "every active RGBA8 pixel matches the independent CPU quadrant reference"
);
disputed_then!(
    gpu_padding_intact,
    "the tight readback has no trailing byte and every padding byte in each padded row retains the sentinel value"
);
disputed_given!(
    recorded_gpu_target,
    "a live 4-by-3 TextureStore target cleared red with recorded tight and padded readbacks"
);
disputed_when!(
    replace_gpu_target,
    "I release its handle, allocate a distinct 7-by-2 target, clear it blue, and capture tight and padded readbacks"
);
disputed_then!(
    replacement_gpu_identity,
    "the released handle remains invalid and the replacement handle has a distinct identity"
);
disputed_then!(
    replacement_gpu_pixels,
    "the replacement readbacks contain exactly 7 by 2 blue pixels"
);
disputed_then!(
    no_stale_gpu_bytes,
    "no old row, red pixel, or tight tail is observed, and every padding byte retains the staging sentinel"
);
