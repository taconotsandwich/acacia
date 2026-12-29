use super::*;
use acacia_render3d::{InstanceData, InstanceTable};

const INSTANCE_DATA_SIZE: u64 = std::mem::size_of::<InstanceData>() as u64;
const MAX_INSTANCES: u64 = 8;
const INSTANCE_BYTES: u64 = 16 + MAX_INSTANCES * INSTANCE_DATA_SIZE;

pub(super) const INSTANCE_PROBE_SHADER: ShaderVariantSet = ShaderVariantSet {
    name: "lighting_generic_instance_probe",
    root_path: "tests/lighting_generic_instance_probe.wgsl",
    root_source: "
@group(0) @binding(0) var<storage, read> source: array<u32>;
@group(0) @binding(1) var<storage, read_write> output: array<u32>;

@compute @workgroup_size(64, 1, 1)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x == 0u {
        output[0] = arrayLength(&source) / 44u;
    }
    if id.x < min(arrayLength(&source), 8u * 44u) {
        output[4u + id.x] = source[id.x];
    }
}
",
    includes: &[],
    define_sets: &[&[]],
};

/// Opt-in readback of the instance table's GPU buffer, through Readback's
/// existing shader/pipeline/staging path. It adds nothing to other scenes.
#[derive(Clone)]
pub(in crate::lighting) struct InstanceProbe(Readback);

impl Resource for InstanceProbe {}

impl InstanceProbe {
    pub(in crate::lighting) fn new(gpu: &GpuDevice, shaders: &ShaderLibrary) -> Self {
        Self(Readback::new(
            gpu,
            shaders,
            INSTANCE_PROBE_SHADER.name,
            &[storage(0, true), storage(1, false)],
            INSTANCE_BYTES,
        ))
    }

    pub(in crate::lighting) fn records(&self, gpu: &GpuDevice) -> Vec<InstanceData> {
        let bytes = self.0.read(gpu, INSTANCE_BYTES);
        let count = u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize;
        assert!(
            count > 0 && count <= MAX_INSTANCES as usize,
            "instance table slot count must be nonempty and fit the diagnostic: {count}"
        );
        bytes[16..16 + count * INSTANCE_DATA_SIZE as usize]
            .as_chunks::<{ INSTANCE_DATA_SIZE as usize }>()
            .0
            .iter()
            .map(|record| bytemuck::pod_read_unaligned(record))
            .collect()
    }
}

pub(in crate::lighting) struct InstanceProbeFeature;

impl AcaciaRenderFeature for InstanceProbeFeature {
    fn id(&self) -> &'static str {
        "test::lighting_generic_instance_probe"
    }

    fn name(&self) -> &str {
        "Generic instance readback"
    }

    fn in_capture(&self) -> bool {
        false
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let readback = world.resource::<InstanceProbe>().0.clone();
            graph.add_compute_pass("lighting_generic_instance_probe", |builder| {
                builder.read_scene_color();
                builder.keep();
                builder.set_compute_execute_with_world(move |context, world, resources| {
                    let table = world.resource::<InstanceTable>();
                    let source = resources.buffers.get(table.buffer().unwrap()).unwrap();
                    let bytes = table.len().max(1) as u64 * INSTANCE_DATA_SIZE;
                    let group = resources
                        .gpu
                        .create_bind_group(&BindGroupDescriptor {
                            lifetime: acacia_rhi::BindGroupLifetime::Transient,
                            label: Some("lighting_generic_instance_probe"),
                            layout: &readback.layout,
                            entries: &[
                                BindGroupEntry {
                                    binding: 0,
                                    resource: BindingResource::Buffer(BufferBinding {
                                        buffer: source,
                                        offset: 0,
                                        size: (bytes > 0).then_some(bytes),
                                    }),
                                },
                                whole(1, &readback.buffer),
                            ],
                        })
                        .unwrap();
                    let pass = context.pass();
                    pass.set_pipeline(&readback.pipeline);
                    pass.set_bind_group(0, &group, &[]);
                    pass.dispatch_workgroups((MAX_INSTANCES as u32 * 44).div_ceil(64), 1, 1);
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for InstanceProbeFeature {}
