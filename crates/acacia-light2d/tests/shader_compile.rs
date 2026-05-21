//! Headless GPU shader-compile sanity test for `shaders/light2d/light2d.wgsl`.
//!
//! `cargo check` does not validate WGSL — the shader is fed directly to
//! `wgpu::ShaderSource::Wgsl` at runtime, and a malformed shader silently
//! aborts the pass each frame. This test catches that by running naga on the
//! shader through `device.create_shader_module`.
//!
//! Skips gracefully on hosts without a wgpu adapter.

use std::sync::OnceLock;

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

const LIGHT2D_WGSL: &str = include_str!("../../../shaders/light2d/light2d.wgsl");
const SHADOW2D_WGSL: &str = include_str!("../../../shaders/light2d/shadow2d.wgsl");

#[test]
fn light2d_shader_compiles_without_panicking() {
    let Some(gpu) = try_init_gpu() else { return };
    let device = gpu.device();

    // Push errors into a scope so a shader-compile failure surfaces as a
    // test failure rather than a silent log message.
    device.push_error_scope(wgpu::ErrorFilter::Validation);
    let _module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("light2d.wgsl test"),
        source: wgpu::ShaderSource::Wgsl(LIGHT2D_WGSL.into()),
    });
    let err = pollster::block_on(device.pop_error_scope());
    assert!(
        err.is_none(),
        "light2d.wgsl failed to compile: {err:?}\n\nshader source:\n{LIGHT2D_WGSL}"
    );
}

#[test]
fn shadow2d_shader_compiles_without_panicking() {
    let Some(gpu) = try_init_gpu() else { return };
    let device = gpu.device();

    device.push_error_scope(wgpu::ErrorFilter::Validation);
    let _module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("shadow2d.wgsl test"),
        source: wgpu::ShaderSource::Wgsl(SHADOW2D_WGSL.into()),
    });
    let err = pollster::block_on(device.pop_error_scope());
    assert!(
        err.is_none(),
        "shadow2d.wgsl failed to compile: {err:?}\n\nshader source:\n{SHADOW2D_WGSL}"
    );
}
