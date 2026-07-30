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
