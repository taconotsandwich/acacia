use super::*;
use acacia_shader_groups::ShaderRegistry;

const SOURCE: &str = r#"
#import "../shaders/common/gbuffer_codec.wgsl"
@group(0) @binding(0) var<uniform> colors: array<vec4<f32>, 4>;
@vertex fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32(i32(i & 1u) * 4 - 1), f32(i32(i & 2u) * 2 - 1), 0.0, 1.0);
}
struct Outputs {
    @location(0) albedo: vec4<u32>,
    @location(1) normal: vec4<u32>,
    @location(2) mr: vec2<u32>,
};
@fragment fn fs_main() -> Outputs {
    return Outputs(gbuffer_pack_albedo(colors[0], 0u),
        gbuffer_pack_normal(colors[1].xyz, vec2<f32>(0.0)),
        gbuffer_pack_mr(colors[2].xy, colors[1].w));
}
"#;

pub(super) fn packed_inputs(fixture: &Fixture, colors: [[u8; 4]; 4]) -> [api::TextureView; 4] {
    let gpu = &fixture.gpu;
    let registry = ShaderRegistry {
        registries: vec![(
            "deferred-fixture",
            &[acacia_shader::ShaderVariantSet {
                name: "deferred_fixture_inputs",
                root_path: "tests/deferred_fixture_inputs.wgsl",
                root_source: SOURCE,
                includes: acacia_material::shader_registry::PBR_GBUFFER.includes,
                define_sets: &[&[]],
            }],
        )],
        groups: Vec::new(),
    };
    let library = acacia_shader_test_support::shared_library(
        &registry,
        acacia_shader_test_support::shader_backend(gpu),
    );
    let shader = gpu
        .create_shader_module(&api::ShaderModuleDescriptor {
            label: Some("deferred_fixture_inputs"),
            package: library
                .package(&acacia_shader::VariantKey::new(
                    "deferred_fixture_inputs",
                    Default::default(),
                ))
                .unwrap(),
        })
        .unwrap();
    let layout = gpu
        .create_bind_group_layout(&api::BindGroupLayoutDescriptor {
            label: Some("deferred_fixture_inputs"),
            entries: &[api::BindGroupLayoutEntry {
                binding: 0,
                visibility: api::ShaderStages::FRAGMENT,
                ty: api::BindingType::Buffer {
                    ty: api::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        })
        .unwrap();
    let values = colors.map(|color| color.map(|value| f32::from(value) / 255.0));
    let uniform = gpu
        .create_buffer_init(&api::BufferInitDescriptor {
            label: Some("deferred_fixture_inputs"),
            contents: bytemuck::bytes_of(&values),
            usage: api::BufferUsages::UNIFORM,
        })
        .unwrap();
    let group = gpu
        .create_bind_group(&api::BindGroupDescriptor {
            label: Some("deferred_fixture_inputs"),
            layout: &layout,
            entries: &[api::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            }],
        })
        .unwrap();
    let pipeline_layout = gpu
        .create_pipeline_layout(&api::PipelineLayoutDescriptor {
            label: Some("deferred_fixture_inputs"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        })
        .unwrap();
    let formats = [
        api::TextureFormat::Rgba16Uint,
        api::TextureFormat::Rgba16Uint,
        api::TextureFormat::Rg16Uint,
    ];
    let targets = formats.map(|format| {
        Some(api::ColorTargetState {
            format,
            blend: None,
            write_mask: api::ColorWrites::ALL,
        })
    });
    let pipeline = gpu
        .create_render_pipeline(&api::RenderPipelineDescriptor {
            label: Some("deferred_fixture_inputs"),
            layout: Some(&pipeline_layout),
            vertex: api::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(api::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &targets,
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        })
        .unwrap();
    let views = formats.map(|format| {
        gpu.create_texture(&api::TextureDescriptor {
            label: Some("deferred_fixture_inputs"),
            size: api::Extent3d {
                width: geometry::SIZE,
                height: geometry::SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: api::TextureDimension::D2,
            format,
            usage: api::TextureUsages::RENDER_ATTACHMENT | api::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .unwrap()
        .create_view(&Default::default())
    });
    let attachments = views.each_ref().map(|view| {
        Some(api::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: api::Operations {
                load: api::LoadOp::Clear(api::Color::BLACK),
                store: api::StoreOp::Store,
            },
        })
    });
    let mut encoder = gpu.create_command_encoder(&api::CommandEncoderDescriptor {
        label: Some("deferred_fixture_inputs"),
    });
    {
        let mut pass = encoder.begin_render_pass(&api::RenderPassDescriptor {
            color_attachments: &attachments,
            ..Default::default()
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
    }
    gpu.submit(encoder.finish()).unwrap();
    let [albedo, normal, mr] = views;
    [
        albedo,
        normal,
        mr,
        scene::sampled_texture(gpu, colors[3]).create_view(&Default::default()),
    ]
}
