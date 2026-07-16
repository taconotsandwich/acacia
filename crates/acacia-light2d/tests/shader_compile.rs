//! Headless GPU shader-compile sanity test for `shaders/light2d/light2d.wgsl`.
//!
//! `cargo check` does not validate WGSL — the shader is fed directly to
//! `wgpu::ShaderSource::Wgsl` at runtime, and a malformed shader silently
//! aborts the pass each frame. This test catches that by running naga on the
//! shader through `device.create_shader_module`.
//!
//! Skips gracefully on hosts without a wgpu adapter.

use std::sync::{Mutex, OnceLock};

use acacia_gpu::GpuDevice;

fn try_init_gpu() -> Option<&'static GpuDevice> {
    static GPU: OnceLock<Option<GpuDevice>> = OnceLock::new();
    GPU.get_or_init(|| match GpuDevice::new(None) {
        Ok(device) => Some(device),
        Err(_) => {
            eprintln!("skipping light2d shader-compile test: no adapter available");
            None
        }
    })
    .as_ref()
}

const LIGHT2D_WGSL: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/light2d/light2d.wgsl"));
const SHADOW2D_WGSL: &str =
    include_str!(concat!(env!("OUT_DIR"), "/shaders/light2d/shadow2d.wgsl"));

/// Compile `src` through `create_shader_module`, surfacing a validation failure
/// as a test failure rather than a silent log message.
///
/// wgpu error scopes are a device-global LIFO stack, and wgpu 28 enforces
/// reverse-order popping. Both tests share one device (`try_init_gpu`) and run
/// in parallel, so the push/pop region is serialized to keep their error scopes
/// from interleaving across threads.
fn assert_shader_compiles(gpu: &GpuDevice, label: &str, src: &str) {
    static SCOPE_LOCK: Mutex<()> = Mutex::new(());
    let _guard = SCOPE_LOCK.lock().unwrap();

    let device = gpu.device();
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let _module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(src.into()),
    });
    let err = pollster::block_on(scope.pop());
    assert!(
        err.is_none(),
        "{label} failed to compile: {err:?}\n\nshader source:\n{src}"
    );
}

#[test]
fn light2d_shader_compiles_without_panicking() {
    let Some(gpu) = try_init_gpu() else { return };
    assert_shader_compiles(gpu, "light2d.wgsl", LIGHT2D_WGSL);
}

#[test]
fn shadow2d_shader_compiles_without_panicking() {
    let Some(gpu) = try_init_gpu() else { return };
    assert_shader_compiles(gpu, "shadow2d.wgsl", SHADOW2D_WGSL);
}
