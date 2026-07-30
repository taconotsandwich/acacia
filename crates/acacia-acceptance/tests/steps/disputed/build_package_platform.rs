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
