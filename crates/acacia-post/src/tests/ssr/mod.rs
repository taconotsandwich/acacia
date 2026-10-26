use super::*;
use acacia_gpu::TextureHandle;
use acacia_render::debug::compiled_pass_names;
use acacia_render::feature::PipelineSlot;
use encase::ShaderSize;

#[test]
fn ssr_requires_correct_inputs() {
    let feature = SsrFeature::new();
    let requires = feature.requires();
    assert_eq!(requires.len(), 4);
    assert!(requires.contains(&PipelineSlot::Color("hdr".into())));
    assert!(requires.contains(&PipelineSlot::Color("depth_linear".into())));
    assert!(requires.contains(&PipelineSlot::Color("normal".into())));
    assert!(requires.contains(&PipelineSlot::Color("metallic_roughness".into())));
}

#[test]
fn ssr_produces_ssr_result() {
    let feature = SsrFeature::new();
    let produces = feature.produces();
    assert_eq!(produces.len(), 1);
    assert!(produces.contains(&PipelineSlot::Color("ssr_result".into())));
}

#[test]
fn ssr_id_and_name() {
    let feature = SsrFeature::new();
    assert_eq!(feature.id(), "acacia::ssr");
    assert_eq!(feature.name(), "Screen-Space Reflections");
    assert!(!feature.description().is_empty());
}

#[test]
fn ssr_params_gpu_layout_matches_shader() {
    // 4x mat4x4 (256) + vec2 (8) + u32 (4) + f32*3 (12) + u32 (4)
    // = 288 bytes, 16-byte aligned for std140 / WGSL uniform layout.
    // The trailing u32 hiz_mip_count replaces the former f32 padding,
    // keeping the struct size and vec4 alignment unchanged.
    assert_eq!(SsrParamsGpu::SHADER_SIZE.get(), 288);
    assert_eq!(SsrParamsGpu::SHADER_SIZE.get() % 16, 0);
}

/// Spec requirement: for a flat mirror with normal (0,0,-1) in view space,
/// the reflected ray of view direction (0,0,-1) equals (0,0,1).
#[test]
fn ssr_ray_direction_flat_mirror() {
    let view_dir = glam::Vec3::new(0.0, 0.0, -1.0);
    let normal = glam::Vec3::new(0.0, 0.0, -1.0);
    // reflect(I, N) = I - 2 * dot(I, N) * N
    let reflected = view_dir - 2.0 * view_dir.dot(normal) * normal;
    let expected = glam::Vec3::new(0.0, 0.0, 1.0);
    assert!(
        (reflected - expected).length() < 1e-6,
        "expected {expected}, got {reflected}"
    );
}

#[test]
fn ssr_builds_three_passes() {
    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();

    // Provide the inputs that SSR reads
    graph.add_pass("deferred_lighting", |b| {
        b.write_color("hdr", acacia_gpu::TextureFormat::Rgba16Float);
    });
    graph.add_compute_pass("depth_copy", |b| {
        b.write_color("depth_linear", acacia_gpu::TextureFormat::R32Float);
    });
    graph.add_pass("gbuffer", |b| {
        b.write_color("normal", acacia_gpu::TextureFormat::Rgba16Float);
        b.write_color("metallic_roughness", acacia_gpu::TextureFormat::Rg8Unorm);
    });

    let before = graph.pass_count();
    SsrFeature::new().build(&mut graph, &world);
    // ssr_hiz (pyramid build) + ssr (trace) + ssr_composite.
    assert_eq!(graph.pass_count(), before + 3);
}

#[test]
fn ssr_appears_in_compiled_graph() {
    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();

    // GBuffer writes normal + metallic_roughness
    graph.add_pass("gbuffer", |b| {
        b.write_color("normal", acacia_gpu::TextureFormat::Rgba16Float);
        b.write_color("metallic_roughness", acacia_gpu::TextureFormat::Rg8Unorm);
        b.write_color("emissive", acacia_gpu::TextureFormat::Rgba16Float);
    });

    // Depth copy
    graph.add_compute_pass("depth_copy", |b| {
        b.read("emissive");
        b.write_color("depth_linear", acacia_gpu::TextureFormat::R32Float);
    });

    // Deferred lighting writes HDR
    graph.add_pass("deferred_lighting", |b| {
        b.read("normal");
        b.read("metallic_roughness");
        b.read("depth_linear");
        b.write_color("hdr", acacia_gpu::TextureFormat::Rgba16Float);
    });

    // SSR
    SsrFeature::new().build(&mut graph, &world);

    // Terminal consumer reads hdr (after ssr_composite has written to it)
    graph.add_pass("tonemap", |b| {
        b.read("hdr");
        b.write_color("ldr", acacia_gpu::TextureFormat::Rgba8UnormSrgb);
    });

    graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
    graph.add_pass("blit", |b| {
        b.read("ldr");
        b.write_to("swapchain");
    });
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("graph should compile");
    let names = compiled_pass_names(&graph, &compiled);
    assert!(names.contains(&"ssr_hiz"));
    assert!(names.contains(&"ssr"));
    assert!(names.contains(&"ssr_composite"));

    // Verify ordering: deferred_lighting before ssr, depth_copy -> ssr_hiz
    // -> ssr -> ssr_composite.
    let dl_pos = names
        .iter()
        .position(|&n| n == "deferred_lighting")
        .unwrap();
    let dc_pos = names.iter().position(|&n| n == "depth_copy").unwrap();
    let hiz_pos = names.iter().position(|&n| n == "ssr_hiz").unwrap();
    let ssr_pos = names.iter().position(|&n| n == "ssr").unwrap();
    let comp_pos = names.iter().position(|&n| n == "ssr_composite").unwrap();
    assert!(dl_pos < ssr_pos, "deferred_lighting must come before ssr");
    assert!(dc_pos < hiz_pos, "depth_copy must come before ssr_hiz");
    assert!(hiz_pos < ssr_pos, "ssr_hiz must come before ssr");
    assert!(ssr_pos < comp_pos, "ssr must come before ssr_composite");
}

#[test]
fn reflections_read_and_composite_the_published_scene_colour() {
    let mut graph = RenderGraph::new(32, 32);
    graph.add_pass("scene", |b| {
        b.write_color("hdr", TextureFormat::Rgba16Float);
        b.write_color("depth_linear", TextureFormat::R32Float);
        b.write_color("normal", TextureFormat::Rgba16Float);
        b.write_color("metallic_roughness", TextureFormat::Rg8Unorm);
    });
    graph.add_pass("diffusion", |b| {
        b.read("hdr");
        b.write_color("sss_hdr", TextureFormat::Rgba16Float);
        b.publish_scene_color("sss_hdr");
    });
    SsrFeature::new().build(&mut graph, &World::new());
    graph.set_output("sss_hdr");
    let compiled = graph.compile().unwrap();
    assert_eq!(
        compiled_pass_names(&graph, &compiled),
        ["scene", "diffusion", "ssr_hiz", "ssr", "ssr_composite"]
    );
}
