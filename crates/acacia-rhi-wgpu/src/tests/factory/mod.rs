use crate::headless_tests::block_on;

use super::base_instance_flags;
#[cfg(not(target_arch = "wasm32"))]
use super::{WgpuBackendFactory, instance_flags};

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn instance_flags_omit_debug_until_wgpu_debug_requests_it() {
    if let Ok(mode) = std::env::var("ACACIA_TEST_WGPU_INSTANCE_FLAGS_MODE") {
        let flags = instance_flags();
        let expected_validation = cfg!(all(debug_assertions, not(target_os = "android")));
        match mode.as_str() {
            "unset" | "zero" => {
                assert!(!flags.contains(wgpu::InstanceFlags::DEBUG));
                assert_eq!(flags.contains(wgpu::InstanceFlags::VALIDATION), expected_validation);
            }
            "one" => {
                assert!(flags.contains(wgpu::InstanceFlags::DEBUG));
                assert_eq!(flags.contains(wgpu::InstanceFlags::VALIDATION), expected_validation);
            }
            other => panic!("unexpected mode: {other}"),
        }
        return;
    }

    let test_name = format!(
        "{}::instance_flags_omit_debug_until_wgpu_debug_requests_it",
        module_path!()
            .strip_prefix("acacia_rhi_wgpu::")
            .expect("test module path starts with crate name"),
    );
    let executable = std::env::current_exe().expect("locate current test executable");
    for (mode, wgpu_debug) in [("unset", None), ("zero", Some("0")), ("one", Some("1"))] {
        let mut command = std::process::Command::new(&executable);
        command
            .args(["--exact", &test_name, "--nocapture"])
            .env("ACACIA_TEST_WGPU_INSTANCE_FLAGS_MODE", mode);
        match wgpu_debug {
            Some(value) => command.env("WGPU_DEBUG", value),
            None => command.env_remove("WGPU_DEBUG"),
        };
        let output = command.output().expect("spawn instance_flags subprocess");
        assert!(
            output.status.success(),
            "mode={mode} failed:\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
        );
    }
}

#[test]
fn wgpu_validation_errors_keep_resource_labels_without_debug_flag() {
    let flags = base_instance_flags();
    assert!(!flags.contains(wgpu::InstanceFlags::DEBUG));

    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::NOOP,
        flags,
        backend_options: wgpu::BackendOptions {
            noop: wgpu::NoopBackendOptions {
                enable: true,
                ..Default::default()
            },
            ..Default::default()
        },
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("noop backend provides an adapter");
    let (device, queue) =
        block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).expect("noop adapter opens a device");

    let label = "acacia-missing-copy-src-buffer";
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let source = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: 16,
        usage: wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let destination = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("acacia-copy-destination"),
        size: 16,
        usage: wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("acacia-label-check-encoder"),
    });
    encoder.copy_buffer_to_buffer(&source, 0, &destination, 0, 16);
    queue.submit([encoder.finish()]);

    let error = block_on(scope.pop()).expect("missing COPY_SRC triggers a wgpu validation error");
    let message = error.to_string();
    assert!(
        message.contains(label),
        "validation error lost the wgpu buffer label `{label}`: {message}"
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn native_factories_share_one_instance_with_independent_enumeration_caches() {
    let first = WgpuBackendFactory::new();
    let second = WgpuBackendFactory::new();
    assert_eq!(first.data.instance, second.data.instance);
    assert_eq!(first.data.instance, super::shared_instance());
    assert!(!std::ptr::eq(
        &first.data.last_enumeration,
        &second.data.last_enumeration
    ));
}
