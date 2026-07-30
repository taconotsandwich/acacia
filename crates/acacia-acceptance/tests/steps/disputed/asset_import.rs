disputed_given!(
    packed_diamond_graph,
    "a reviewed packed diamond dependency graph"
);
disputed_when!(
    load_parent_two_ways,
    "independent asset servers load its parent synchronously and asynchronously"
);
disputed_then!(
    exact_asset_projection,
    "each exact graph, payload, handle-state, and dependency projection matches the reviewed projection"
);
disputed_then!(
    asset_routes_match,
    "the synchronous and asynchronous projections exactly match each other"
);
disputed_given!(
    distinguishable_suffix_loaders,
    "suffix-A and suffix-B loaders with distinguishable reviewed payloads"
);
disputed_given!(
    catalogued_sound_loaded,
    "catalogued asset sound.b is loaded from bytes that produce b:old"
);
disputed_when!(
    reload_catalogued_sound,
    "I reload sound.b from bytes that produce b:new"
);
disputed_then!(
    reloaded_sound_payload,
    "its handle remains loaded with the exact payload b:new"
);
disputed_then!(
    successful_reload_events,
    "exactly 1 Reloaded event and 0 ReloadFailed events are observed"
);
disputed_given!(loaded_text_asset, "a loaded TextAsset containing old");
disputed_when!(
    incompatible_reload,
    "a reload attempts to replace it through an incompatible asset type"
);
disputed_then!(
    typed_reload_mismatch,
    "the typed mismatch names the asset, TextAsset, and the incompatible replacement type"
);
disputed_then!(
    original_asset_preserved,
    "the original handle remains loaded with old"
);
disputed_then!(
    failed_reload_events,
    "exactly 1 ReloadFailed event and 0 Reloaded events are observed"
);

disputed_given!(
    textured_gltf,
    "a textured glTF with reviewed geometry, image, and dependency bytes"
);
disputed_when!(
    import_through_worker,
    "I import it through the real worker process"
);
disputed_then!(
    imported_paths_and_digests,
    "source and staged dependency paths and digests exactly match the hand-authored projection"
);
disputed_then!(
    imported_mesh_projection,
    "hierarchy, mesh fields, material binding, and texture key exactly match the hand-authored projection"
);
disputed_then!(
    imported_registry_projection,
    "the registry dependency graph and every published object digest exactly match the hand-authored projection"
);
disputed_given_regex!(
    rejected_model_input,
    r"^(?:an isolated Unix editor project and the reviewed <input> model input|an isolated Unix editor project and the reviewed unsupported file extension model input|an isolated Unix editor project and the reviewed malformed glTF model input|an isolated Unix editor project and the reviewed glTF with one missing buffer model input)$",
    "an isolated Unix editor project and the reviewed <input> model input"
);
disputed_when!(
    submit_import_worker_input,
    "I submit the input through the real import worker process"
);
disputed_then_regex!(
    typed_import_failure,
    r"^(?:the typed import failure has phase <phase> and kind <kind>|the typed import failure has phase Preparation and kind InvalidInput|the typed import failure has phase Analysis and kind ImporterRejected)$",
    "the typed import failure has phase <phase> and kind <kind>"
);
disputed_then_regex!(
    rejected_source_context,
    r"^(?:its source context exactly matches <source_context>|its source context exactly matches no source key, asset ID, or importer identity|its source context exactly matches malformed source key, asset ID, and gltf importer|its source context exactly matches source key, asset ID, and gltf importer)$",
    "its source context exactly matches <source_context>"
);
disputed_then!(
    no_import_publication,
    "no registry, manifest, object, imported source, dependency, or staging publication is created"
);
disputed_given!(
    current_terrain_import,
    "terrain is current after import with tile_world_size 1"
);
disputed_when!(
    change_terrain_settings,
    "I change tile_world_size to 8 and run reimport through the worker process"
);
disputed_then!(
    terrain_asset_identity,
    "the source asset ID remains unchanged"
);
disputed_then!(
    terrain_output_setting,
    "the decoded terrain output reports tile_world_size 8"
);
disputed_then!(
    terrain_digests_change,
    "the action digest and object digest both change"
);
disputed_then!(
    terrain_not_stale,
    "the asset is absent from the stale set after publication"
);
disputed_given!(
    recorded_terrain_publication,
    "a current terrain import with recorded generation SHA, project-import HEAD bytes, artifact projection, and empty stale set"
);
disputed_when!(
    unchanged_terrain_reimport,
    "I run reimport without changing source, settings, target, or importer"
);
disputed_then!(
    skipped_terrain_reimport,
    "the product import result is Skipped"
);
disputed_then!(
    terrain_generation_unchanged,
    "the generation SHA and project-import HEAD bytes remain exactly unchanged"
);
disputed_then!(no_changed_asset, "the changed asset ID set is empty");
disputed_then!(
    terrain_artifacts_unchanged,
    "every artifact identity, dependency, and object digest remains exactly unchanged"
);
disputed_then!(stale_set_empty, "the stale set remains empty");
