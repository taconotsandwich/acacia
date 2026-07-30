disputed_given!(
    empty_build_output,
    "an isolated project and an empty output location"
);
disputed_when_regex!(
    invalid_build_request,
    r"^(?:the build CLI receives target <target> and profile <profile>|the build CLI receives target switch-2 and profile release|the build CLI receives target web and profile shipping)$",
    "the build CLI receives target <target> and profile <profile>"
);
disputed_then_regex!(
    typed_build_rejection,
    r"^(?:the typed build rejection is <error_class> with exact message <error_message>|the typed build rejection is unknown-platform with exact message unknown target platform 'switch-2'\. Valid targets: windows, linux, macos, steamos, fedora, ubuntu, android, ios, ios-sim, web|the typed build rejection is unknown-profile with exact message unknown profile 'shipping'\. Valid profiles: dev, release)$",
    "the typed build rejection is <error_class> with exact message <error_message>"
);
disputed_then!(
    build_inputs_unchanged,
    "the project inventory and output location remain byte-for-byte unchanged"
);
disputed_then!(
    no_build_publication,
    "no artifact, manifest, lockfile, or partial staging tree is published"
);
disputed_given!(
    retained_android_producers,
    "all retained producer artifacts come from the same Android arm64 release build"
);
disputed_when!(
    build_android_bundle,
    "the platform-build adapter builds and bundles the isolated Android project"
);
disputed_then!(
    exact_gradle_project,
    "the Gradle project has the exact reviewed settings, manifest, sources, and assets"
);
disputed_then!(
    android_native_artifact,
    "arm64-v8a/libacacia_runtime.so is the independently inspected AArch64 producer artifact"
);
disputed_then!(
    android_staged_producers,
    "every producer-derived staged runtime, data, and script file exactly matches its retained producer artifact"
);
disputed_given!(
    isolated_web_project,
    "an isolated Web project with the reviewed public sentinel and no managed scripts"
);
disputed_when!(
    build_web_bundle,
    "the platform-build adapter builds and bundles its Web release"
);
disputed_then!(
    webassembly_export,
    "the real WebAssembly artifact exports the function acacia_runtime_run_web"
);
disputed_then!(
    javascript_export,
    "the generated JavaScript directly exports a function whose body contains a call to that exact WebAssembly member"
);
disputed_then!(
    web_bundle_projection,
    "index.html, main.js, asset-manifest.json, data files, file references, and digests match the reviewed producer projection"
);
disputed_then!(no_managed_boot_script, "no managed boot script is present");

disputed_given!(
    immutable_diamond_registry,
    "an immutable local registry where c11-alpha and c11-beta depend on compatible c11-shared releases"
);
disputed_when!(
    resolve_package_diamond,
    "the package CLI resolves, locks, caches, and checks out the diamond"
);
disputed_then!(
    shared_package_lock,
    "the graph and canonical lockfile contain exactly 1 reviewed highest-compatible c11-shared entry"
);
disputed_then!(
    package_graph_identities,
    "every source identity, version, tag, commit, and dependency edge matches the reviewed graph"
);
disputed_then!(
    package_cache_identities,
    "every owned cache and read-only checkout matches the reviewed files and commit identity"
);
disputed_given!(
    cyclic_local_packages,
    "local packages c11-cycle-a and c11-cycle-b form the directed cycle A to B to A"
);
disputed_when!(
    resolve_package_cycle,
    "the package resolver resolves the cycle through the package CLI boundary"
);
disputed_then!(
    package_cycle_error,
    "a typed circular-dependency error names exactly c11-cycle-a, c11-cycle-b, c11-cycle-a"
);
disputed_then!(
    no_package_publication,
    "no lockfile, cache, checkout, or build artifact is created"
);
disputed_then!(
    package_inputs_unchanged,
    "the project and immutable registry inventories remain byte-for-byte unchanged"
);

disputed_given!(
    windows_runtime_probe,
    "the packaged Windows runtime fixture contains the reviewed semantic probe"
);
disputed_when!(
    launch_windows_runtime,
    "it launches on an actual Windows target and runs exactly 3 controlled frames"
);
disputed_then!(
    target_probe_projection,
    "the target probe emits the exact reviewed frame and world projection"
);
disputed_then!(
    launched_producer_identities,
    "the launched package and executable identities exactly match their retained producer artifacts"
);
disputed_then!(
    target_device_lease,
    "the execution target and device identity exactly match the retained target-device capability lease"
);
disputed_given!(
    ios_runtime_probe,
    "the packaged iOS runtime fixture contains the reviewed semantic probe"
);
disputed_when!(
    launch_ios_runtime,
    "it launches on an actual iOS target and runs exactly 3 controlled frames"
);
disputed_given!(
    android_runtime_probe,
    "the packaged Android runtime fixture contains the reviewed semantic probe"
);
disputed_when!(
    launch_android_runtime,
    "it launches on an actual Android target and runs exactly 3 controlled frames"
);
