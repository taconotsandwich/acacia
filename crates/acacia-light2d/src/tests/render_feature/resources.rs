use super::*;
use crate::render_feature::resources::LightDrawResources2D;
use acacia_gpu::api as gpu;

struct Fixture {
    gpu: acacia_gpu::GpuDevice,
    library: acacia_shader::ShaderLibrary,
    light_layout: gpu::BindGroupLayout,
    color: gpu::TextureView,
    normal: gpu::TextureView,
    shadow: gpu::TextureView,
}

impl Fixture {
    fn new(gpu: acacia_gpu::GpuDevice) -> Self {
        let library = acacia_shader_aot::build_shader_library(
            &[("acacia-light2d", crate::shader_registry::VARIANT_SETS)],
            &[acacia_core::ShaderBackend::native_for_target_os(std::env::consts::OS)],
        )
        .unwrap();
        let light_layout = light_layout(&gpu, acacia_rhi::ShaderStages::FRAGMENT);
        let view = |format| {
            gpu.create_texture(
                &acacia_rhi::TextureDescriptor::new(
                    acacia_rhi::Extent3d {
                        width: 4,
                        height: 4,
                        depth_or_array_layers: 1,
                    },
                    acacia_rhi::TextureDimension::D2,
                    format,
                    acacia_rhi::TextureUsages::TEXTURE_BINDING,
                )
                .with_label("light draw resource fixture"),
            )
            .unwrap()
            .create_view(&acacia_rhi::TextureViewDescriptor::default())
        };
        let color = view(acacia_rhi::TextureFormat::Rgba8Unorm);
        let normal = view(acacia_rhi::TextureFormat::Rgba16Float);
        let shadow = view(acacia_rhi::TextureFormat::R32Float);
        Self {
            gpu,
            library,
            light_layout,
            color,
            normal,
            shadow,
        }
    }

    fn draw(
        &self,
        feature: &AcaciaLightRenderFeature2D,
        encoded: bool,
        background: Option<acacia_rhi::Color>,
        format: acacia_rhi::TextureFormat,
        camera: [f32; 4],
    ) -> LightDrawResources2D {
        let key = acacia_shader::VariantKey::new("light2d", light2d_defines(encoded));
        let background_uniform = background.map_or([0.0; 4], |color| {
            [color.r as f32, color.g as f32, color.b as f32, color.a as f32]
        });
        let view_buffer = self
            .gpu
            .create_buffer_init(&gpu::BufferInitDescriptor {
                label: Some("light draw fixture view"),
                contents: bytemuck::bytes_of(&[camera, background_uniform]),
                usage: acacia_rhi::BufferUsages::UNIFORM,
            })
            .unwrap();
        build_draw_resources(
            &self.gpu,
            self.library.package(&key).unwrap(),
            &self.light_layout,
            &self.color,
            &self.normal,
            &self.shadow,
            &view_buffer,
            background,
            format,
            &mut feature.resources.lock().expect("light pipeline cache poisoned"),
        )
        .unwrap()
    }
}

fn light_layout(gpu: &acacia_gpu::GpuDevice, visibility: acacia_rhi::ShaderStages) -> gpu::BindGroupLayout {
    gpu.create_bind_group_layout(
        &acacia_rhi::BindGroupLayoutDescriptor::new(vec![acacia_rhi::BindGroupLayoutEntry {
            binding: 0,
            visibility,
            ty: acacia_rhi::BindingType::Buffer {
                ty: acacia_rhi::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }])
        .with_label("light draw fixture storage"),
    )
    .unwrap()
}

#[test]
fn repeated_light_draws_reuse_the_pipeline_with_fresh_view_and_texture_bindings() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let fixture = Fixture::new(gpu);
    let feature = AcaciaLightRenderFeature2D::new();
    let first = fixture.draw(
        &feature,
        false,
        Some(acacia_rhi::Color::BLACK),
        acacia_rhi::TextureFormat::Rgba8UnormSrgb,
        [0.0; 4],
    );
    let second = fixture.draw(
        &feature,
        false,
        Some(acacia_rhi::Color::WHITE),
        acacia_rhi::TextureFormat::Rgba8UnormSrgb,
        [1.0; 4],
    );
    assert!(
        first.pipeline == second.pipeline,
        "reuse the static light pipeline across camera draws"
    );
    assert!(
        first.view_bind_group != second.view_bind_group,
        "each camera keeps its own uniform binding"
    );
    assert!(
        first.sprite_bind_group != second.sprite_bind_group,
        "resolve the current graph textures for each draw"
    );
}

#[test]
fn light_pipeline_reuse_respects_format_blending_package_and_light_layout() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut fixture = Fixture::new(gpu);
    let feature = AcaciaLightRenderFeature2D::new();
    let draw =
        |fixture: &Fixture, encoded, background, format| fixture.draw(&feature, encoded, background, format, [0.0; 4]);
    let first = draw(
        &fixture,
        false,
        Some(acacia_rhi::Color::BLACK),
        acacia_rhi::TextureFormat::Rgba8UnormSrgb,
    );
    let plain = draw(
        &fixture,
        false,
        Some(acacia_rhi::Color::BLACK),
        acacia_rhi::TextureFormat::Rgba8Unorm,
    );
    let encoded = draw(
        &fixture,
        true,
        Some(acacia_rhi::Color::BLACK),
        acacia_rhi::TextureFormat::Rgba8Unorm,
    );
    let loading = draw(&fixture, false, None, acacia_rhi::TextureFormat::Rgba8UnormSrgb);
    assert!(first.pipeline != plain.pipeline);
    assert!(plain.pipeline != encoded.pipeline);
    assert!(first.pipeline != loading.pipeline);
    let repeated = draw(
        &fixture,
        false,
        Some(acacia_rhi::Color::BLACK),
        acacia_rhi::TextureFormat::Rgba8UnormSrgb,
    );
    assert!(
        first.pipeline == repeated.pipeline,
        "retain the matching pipeline across other output variants"
    );
    fixture.light_layout = light_layout(&fixture.gpu, acacia_rhi::ShaderStages::FRAGMENT);
    let rebound = draw(
        &fixture,
        false,
        Some(acacia_rhi::Color::BLACK),
        acacia_rhi::TextureFormat::Rgba8UnormSrgb,
    );
    assert!(
        first.pipeline == rebound.pipeline,
        "structurally identical light layouts share the cached pipeline"
    );
    fixture.light_layout = light_layout(
        &fixture.gpu,
        acacia_rhi::ShaderStages::VERTEX | acacia_rhi::ShaderStages::FRAGMENT,
    );
    let changed = draw(
        &fixture,
        false,
        Some(acacia_rhi::Color::BLACK),
        acacia_rhi::TextureFormat::Rgba8UnormSrgb,
    );
    assert!(
        first.pipeline != changed.pipeline,
        "a structurally different light layout requires its own pipeline"
    );
}
