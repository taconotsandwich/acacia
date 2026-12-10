//! Every production compute pipeline the particle executor, GPU culling and
//! volumetric lighting build validates on a device limited to four storage
//! buffers per stage, and a fifth buffer is rejected.

use std::borrow::Cow;
use std::collections::BTreeSet;

use acacia_gpu_test_support::{GpuRequirement, gpu_requirement};
use acacia_shader::{ShaderVariantSet, compose_variant};

const STORAGE_BUFFER_LIMIT: u32 = 4;

const FIVE_STORAGE_BUFFER_CONTROL: &str = r#"
@group(0) @binding(0)
var<storage, read_write> first: array<u32>;
@group(0) @binding(1)
var<storage, read_write> second: array<u32>;
@group(0) @binding(2)
var<storage, read_write> third: array<u32>;
@group(0) @binding(3)
var<storage, read_write> fourth: array<u32>;
@group(0) @binding(4)
var<storage, read_write> fifth: array<u32>;

@compute @workgroup_size(1)
fn cs_main() {
    first[0] = first[0] + 1u;
    second[0] = second[0] + first[0];
    third[0] = third[0] + second[0];
    fourth[0] = fourth[0] + third[0];
    fifth[0] = fifth[0] + fourth[0];
}
"#;

struct PipelineContract {
    label: String,
    wgsl: String,
    entry_points: Vec<&'static str>,
}

#[test]
fn four_storage_buffer_limit_accepts_every_shaped_pipeline_and_rejects_five() {
    let requirement = gpu_requirement();
    let device = match downlevel_device() {
        Ok(device) => device,
        Err(error) => match requirement {
            GpuRequirement::Optional => {
                eprintln!("skip: {error}");
                return;
            }
            GpuRequirement::Required => panic!("{error}"),
        },
    };
    assert_eq!(
        device.limits().max_storage_buffers_per_shader_stage,
        STORAGE_BUFFER_LIMIT,
        "the validation device did not accept the requested downlevel limit"
    );

    for contract in production_pipeline_contracts() {
        for entry_point in contract.entry_points {
            assert_pipeline_valid(&device, &contract.label, &contract.wgsl, entry_point);
        }
    }

    let error = pipeline_validation_error(
        &device,
        "five-storage-buffer-negative-control",
        FIVE_STORAGE_BUFFER_CONTROL,
        "cs_main",
    )
    .expect("five storage buffers must exceed the four-buffer device limit");
    let message = error.to_string();
    assert!(
        message.contains("StorageBuffers") && message.contains("limit is 4") && message.contains("count was 5"),
        "negative control failed for an unexpected reason: {message}"
    );
}

fn production_pipeline_contracts() -> Vec<PipelineContract> {
    let post_sets = acacia_post::shader_registry::VARIANT_SETS;
    let clustered = defines(&["CLUSTERED_LIGHTS"]);
    let mut contracts = vec![
        PipelineContract {
            label: "volumetric-cluster-params-copy-prepass".to_string(),
            wgsl: composed(post_sets, "volumetric_cluster_params", &BTreeSet::new()),
            entry_points: vec!["cs_main"],
        },
        PipelineContract {
            label: "volumetric-clustered-scatter-uniform-params".to_string(),
            wgsl: composed(post_sets, "volumetric_scatter", &clustered),
            entry_points: vec!["cs_main"],
        },
        PipelineContract {
            label: "keyed-sort".to_string(),
            wgsl: composed(
                acacia_render::shader_registry::VARIANT_SETS,
                "keyed_sort",
                &BTreeSet::new(),
            ),
            entry_points: vec!["cs_step"],
        },
    ];
    contracts.extend(gpu_cull_pipeline_contracts());
    contracts.extend(vfx_pipeline_contracts());
    contracts
}

/// Every particle compute kernel the GPU executor builds.
fn vfx_pipeline_contracts() -> Vec<PipelineContract> {
    let kernels: [(&str, &[&'static str]); 6] = [
        ("vfx_particle_spawn", &["cs_main", "cs_commit"]),
        ("vfx_particle_sim", &["cs_main"]),
        ("vfx_particle_compact", &["cs_reset", "cs_main", "cs_clear"]),
        ("vfx_particle_events", &["cs_release", "cs_commit"]),
        ("vfx_particle_sort", &["cs_keys", "cs_write"]),
        ("vfx_particle_collision", &["cs_main"]),
    ];
    kernels
        .into_iter()
        .map(|(name, entry_points)| PipelineContract {
            label: name.replace('_', "-"),
            wgsl: composed(acacia_vfx::unstable::SHADER_VARIANT_SETS, name, &BTreeSet::new()),
            entry_points: entry_points.to_vec(),
        })
        .collect()
}

fn gpu_cull_pipeline_contracts() -> Vec<PipelineContract> {
    let variants = acacia_render3d::shader_registry::GPU_CULL_VARIANTS;
    variants
        .define_sets
        .iter()
        .map(|names| {
            let defines = defines(names);
            let entry_point = if defines.contains("PHASE2") {
                "cs_phase2"
            } else if defines.contains("TWO_PHASE") {
                "cs_phase1"
            } else {
                "cs_main"
            };
            let suffix = if defines.is_empty() {
                "default".to_string()
            } else {
                defines
                    .iter()
                    .map(|name| name.to_ascii_lowercase())
                    .collect::<Vec<_>>()
                    .join("-")
            };
            PipelineContract {
                label: format!("gpu-cull-{suffix}"),
                wgsl: compose_variant(&variants, &defines)
                    .unwrap_or_else(|error| panic!("{error}"))
                    .wgsl,
                entry_points: vec![entry_point],
            }
        })
        .collect()
}

fn composed(sets: &[ShaderVariantSet], name: &str, defines: &BTreeSet<String>) -> String {
    let set = sets
        .iter()
        .find(|set| set.name == name)
        .unwrap_or_else(|| panic!("missing production shader variant set `{name}`"));
    compose_variant(set, defines)
        .unwrap_or_else(|error| panic!("{error}"))
        .wgsl
}

fn defines(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_string()).collect()
}

fn downlevel_device() -> Result<wgpu::Device, String> {
    let policy = acacia_gpu_test_support::gpu_test_adapter_policy();
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::PRIMARY,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapters = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::PRIMARY));
    let observed = adapters
        .iter()
        .map(|adapter| {
            let info = adapter.get_info();
            format!(
                "{} ({:?}, max_storage_buffers_per_shader_stage={})",
                info.name,
                info.device_type,
                adapter.limits().max_storage_buffers_per_shader_stage
            )
        })
        .collect::<Vec<_>>();
    let adapter = adapters
        .into_iter()
        .find(|adapter| {
            let software = adapter.get_info().device_type == wgpu::DeviceType::Cpu;
            let admitted = match policy {
                acacia_core::SoftwareAdapterPolicy::Forbid => !software,
                acacia_core::SoftwareAdapterPolicy::Require => software,
                acacia_core::SoftwareAdapterPolicy::Allow => true,
            };
            admitted && adapter.limits().max_storage_buffers_per_shader_stage >= STORAGE_BUFFER_LIMIT
        })
        .ok_or_else(|| {
            let expected = match policy {
                acacia_core::SoftwareAdapterPolicy::Forbid => "hardware",
                acacia_core::SoftwareAdapterPolicy::Require => "software",
                acacia_core::SoftwareAdapterPolicy::Allow => "any",
            };
            format!(
                "required {expected} wgpu adapter with four storage buffers unavailable; \
                 observed: [{}]",
                observed.join(", ")
            )
        })?;
    let info = adapter.get_info();

    let mut required_limits = wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits());
    required_limits.max_storage_buffers_per_shader_stage = STORAGE_BUFFER_LIMIT;
    let device = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("acacia four-storage-buffer validation"),
        required_features: wgpu::Features::empty(),
        required_limits,
        ..Default::default()
    }))
    .map_err(|error| format!("request four-storage-buffer device: {error}"))?
    .0;
    eprintln!(
        "ACACIA_GPU_PROBE_V1 outcome=available backend=wgpu adapter={:?} \
         device_type={:?} requested_storage_buffers_per_shader_stage={STORAGE_BUFFER_LIMIT}",
        info.name, info.device_type
    );
    Ok(device)
}

fn assert_pipeline_valid(device: &wgpu::Device, label: &str, wgsl: &str, entry_point: &str) {
    let error = pipeline_validation_error(device, label, wgsl, entry_point);
    assert!(
        error.is_none(),
        "{label}::{entry_point} failed downlevel wgpu validation: {error:?}"
    );
}

fn pipeline_validation_error(device: &wgpu::Device, label: &str, wgsl: &str, entry_point: &str) -> Option<wgpu::Error> {
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(wgsl)),
    });
    let _pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some(label),
        layout: None,
        module: &module,
        entry_point: Some(entry_point),
        compilation_options: wgpu::PipelineCompilationOptions::default(),
        cache: None,
    });
    pollster::block_on(scope.pop())
}
