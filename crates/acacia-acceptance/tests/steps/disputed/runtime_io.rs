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
