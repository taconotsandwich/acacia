use super::*;
fn capable() -> HostGpu {
    HostGpu {
        name: "fixture".into(),
        driver: "fixture".into(),
        backend: "Vulkan",
        class: "Software",
        bindless: true,
        arrays: 64,
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        av1: Ok(false),
    }
}
#[test]
fn bindless_requires_both_descriptor_features_and_sampled_image_capacity() {
    assert_eq!(
        bindless_preflight(Ok(capable())),
        CapabilityPreflight::Ready
    );
    let mut gpu = capable();
    gpu.arrays = 16;
    let CapabilityPreflight::Unavailable(reason) = bindless_preflight(Ok(gpu)) else {
        panic!("undersized array must be unavailable");
    };
    assert!(reason.contains("requires 64"));
    assert!(reason.contains("=16"));
    let mut gpu = capable();
    gpu.bindless = false;
    assert!(matches!(
        bindless_preflight(Ok(gpu)),
        CapabilityPreflight::Unavailable(_)
    ));
}
#[test]
fn adapter_open_failures_keep_their_probe_classification() {
    for class in ["adapter-unavailable", "device-request-failed"] {
        let failure = Failure::new(class, "fixture failure");
        assert_eq!(
            bindless_preflight(Err(failure.clone())),
            classify_gpu_adapter(Err(failure))
        );
    }
}
