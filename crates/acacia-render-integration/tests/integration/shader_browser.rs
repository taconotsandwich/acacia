//! The engine's shader corpus in the browser that web games run in.
//!
//! naga accepts WGSL that Chrome refuses, such as an implicit-derivative
//! sample in varying control flow, so only the browser can judge what a web
//! game draws with.

use std::fs;
use std::time::Duration;

use acacia_browser_test_support::{Browser, HARDWARE_WEBGPU_ARGS, Launch, chrome_for_testing};
use acacia_web_bundle_server::{WebBundleServer, WebBundleServerOptions};

/// Defines `refusal`, which compiles the module of a file and gives the
/// browser's errors about it, empty where it takes the module. The device has
/// the one language feature the engine asks a browser's device for.
const PAGE_SCRIPT: &str = r#"
const device = navigator.gpu
  ?.requestAdapter()
  .then((adapter) => adapter.requestDevice({ requiredFeatures: ["shader-f16"] }));
globalThis.refusal = async (file) => {
  const response = await fetch(file);
  if (!response.ok) throw new Error(`${file}: ${response.status}`);
  const module = (await device).createShaderModule({ code: await response.text() });
  const { messages } = await module.getCompilationInfo();
  return messages
    .filter(({ type }) => type === "error")
    .map(({ lineNum, message }) => `line ${lineNum}: ${message}`)
    .join("\n");
};
"#;

/// A sample whose derivatives depend on a branch that differs between pixels.
const VARYING_SAMPLE: &str = "
@group(0) @binding(0) var image: texture_2d<f32>;
@group(0) @binding(1) var image_sampler: sampler;
@fragment fn fs_main(@location(0) uv: vec2<f32>) -> @location(0) vec4<f32> {
    if (uv.x > 0.5) {
        return textureSample(image, image_sampler, uv);
    }
    return vec4<f32>(0.0);
}
";

/// A project's sprite shader, which the compiler gives its lit entry points.
const PROJECT_SPRITE: &str = r#"
#import "@acacia/render2d/sprite_material.wgsl"

@vertex
fn vs_sprite(input: AcaciaSpriteVertexInput) -> AcaciaSpriteVertexOutput {
    return acacia_sprite_vertex(input);
}

@diagnostic(off, derivative_uniformity)
@fragment
fn fs_sprite(input: AcaciaSpriteVertexOutput) -> @location(0) vec4<f32> {
    if (input.tint.a > 0.5) {
        return textureSample(acacia_sprite_texture, acacia_sprite_sampler, input.uv);
    }
    return acacia_sprite_output(input, input.tint);
}
"#;

/// A project's lit surface shader.
const PROJECT_SURFACE: &str = r#"
#import "@acacia/render/surface.wgsl"
#import "@acacia/render/lighting.wgsl"

@vertex
fn vs_surface(
    input: AcaciaSurfaceVertexInput,
    @builtin(instance_index) instance_index: u32,
) -> AcaciaSurfaceVertexOutput {
    return acacia_surface_vertex(input, instance_index);
}

@fragment
fn fs_surface(input: AcaciaSurfaceVertexOutput) -> @location(0) vec4<f32> {
    let light = acacia_primary_directional_light(input.layer_mask);
    return vec4<f32>(light.color * light.weight, 1.0);
}
"#;

/// Whether the shader uses what WebGPU does not have: a language extension of
/// wgpu's own, such as binding arrays, or multiview rendering. A player asks
/// for such a variant only on a device with the native feature behind it.
fn is_native_only(wgsl: &str) -> bool {
    wgsl.contains("enable wgpu_") || wgsl.contains("@builtin(view_index)")
}

#[test]
#[ignore = "compiles the engine's shaders in the pinned Chrome for Testing"]
fn chrome_compiles_every_engine_shader_a_web_game_can_use() {
    let chrome = chrome_for_testing().unwrap_or_else(|missing| panic!("{missing}"));
    let registry = crate::package_shaders::registry();
    let project = [("sprite", PROJECT_SPRITE), ("surface", PROJECT_SURFACE)].map(|(name, source)| {
        acacia_shader_aot::ProjectShaderSource {
            surface: None,
            library_key: format!("project://{name}"),
            virtual_path: format!("assets/shaders/{name}.wgsl"),
            source: source.to_owned(),
        }
    });
    let (library, _) = acacia_shader_aot::build_player_shader_library(
        &registry.registries,
        &project,
        &[],
        &[acacia_core::ShaderBackend::Wgpu],
        None,
        &|| false,
    )
    .unwrap();

    let site = tempfile::tempdir().unwrap();
    fs::write(site.path().join("index.html"), "<!doctype html><title>shaders</title>").unwrap();
    fs::write(site.path().join("control.wgsl"), VARYING_SAMPLE).unwrap();
    let mut names = Vec::new();
    for (key, package) in library.iter() {
        let artifact = package.artifact(acacia_rhi::BackendId::WGPU).unwrap();
        let wgsl = std::str::from_utf8(&artifact.artifact.payload).unwrap();
        if !is_native_only(wgsl) {
            fs::write(site.path().join(format!("{}.wgsl", names.len())), wgsl).unwrap();
            names.push(format!("{} {:?}", key.shader, key.defines));
        }
    }
    let native_only = library.len() - names.len();

    let server = WebBundleServer::start(site.path(), WebBundleServerOptions::default()).unwrap();
    let args = [&["--enable-unsafe-webgpu"], HARDWARE_WEBGPU_ARGS].concat();
    let mut browser = Browser::launch(
        &chrome,
        Launch {
            args: &args,
            init_script: Some(PAGE_SCRIPT),
            ..Launch::default()
        },
    );
    browser.navigate(&server.url());
    browser.wait_for("typeof refusal === 'function'", Duration::from_secs(10));
    let mut refusal = |file: &str| {
        let errors = browser.evaluate(&format!("refusal('/{file}.wgsl')"));
        errors.as_str().expect("the browser's errors").to_owned()
    };

    let control = refusal("control");
    assert!(
        control.contains("uniform control flow"),
        "the browser must refuse a sample in varying control flow, or its verdicts say nothing: {control:?}"
    );
    let refused: Vec<String> = names
        .iter()
        .enumerate()
        .map(|(index, name)| (name, refusal(&index.to_string())))
        .filter(|(_, errors)| !errors.is_empty())
        .map(|(name, errors)| format!("{name}\n{errors}"))
        .collect();
    println!(
        "{} shader variants compiled, {} refused, {native_only} native only",
        names.len(),
        refused.len()
    );
    assert!(!names.is_empty(), "the corpus has shaders for the web");
    assert!(refused.is_empty(), "the browser refused:\n{}", refused.join("\n\n"));
}
